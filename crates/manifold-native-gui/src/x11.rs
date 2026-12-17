//! X11 presenter: a child window of the host's plug-in window, owned by its
//! own UI thread and its own X connection (the host's connection and event
//! loop are never touched), painting `PluginView` frames with `PutImage`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event as XEvent;
use x11rb::protocol::xproto::{
    ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, ImageFormat,
    ImageOrder, InputFocus, KeyButMask, Keysym, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

use crate::view::{Inbound, PluginView};

/// Idle wake-up while waiting on X events and host lines.
const IDLE: Duration = Duration::from_millis(8);

/// A running native editor attached to an X11 parent window.
pub struct X11Editor {
    inbound: Sender<String>,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl X11Editor {
    /// Open the editor inside X11 window `parent`. Lines for the host arrive
    /// on `outbound`; the first is `editor-ready`. Fails (without a thread
    /// left behind) if the display or window cannot be opened.
    pub fn open(
        parent: u32,
        width: u16,
        height: u16,
        outbound: Sender<String>,
    ) -> Result<Self, String> {
        let (inbound, lines) = mpsc::channel();
        let running = Arc::new(AtomicBool::new(true));
        let (opened, result) = mpsc::sync_channel(1);
        let flag = Arc::clone(&running);
        let thread = std::thread::Builder::new()
            .name("manifold-native-editor".into())
            .spawn(move || run(parent, width, height, lines, outbound, flag, opened))
            .map_err(|error| error.to_string())?;
        match result.recv() {
            Ok(Ok(())) => Ok(Self {
                inbound,
                running,
                thread: Some(thread),
            }),
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => {
                let _ = thread.join();
                Err("native editor thread exited during startup".into())
            }
        }
    }

    /// Deliver one host-to-editor protocol line.
    pub fn send(&self, line: &str) -> bool {
        self.inbound.send(line.to_owned()).is_ok()
    }

    /// Destroy the child window and join the UI thread.
    pub fn stop(mut self) {
        self.running.store(false, Ordering::Release);
        let _ = self.inbound.send(r#"{"kind":"quit"}"#.to_owned());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Surface {
    connection: RustConnection,
    window: Window,
    gc: u32,
    depth: u8,
    bgr: bool,
    keysyms: Vec<Keysym>,
    keysyms_per_code: usize,
    min_keycode: u8,
    pixel_scratch: Vec<u8>,
}

fn open_surface(parent: u32, width: u16, height: u16) -> Result<Surface, String> {
    let fail = |error: &dyn std::fmt::Display| error.to_string();
    let (connection, _) = x11rb::connect(None).map_err(|e| fail(&e))?;
    let window = connection.generate_id().map_err(|e| fail(&e))?;
    let mask = EventMask::EXPOSURE
        | EventMask::BUTTON_PRESS
        | EventMask::BUTTON_RELEASE
        | EventMask::POINTER_MOTION
        | EventMask::LEAVE_WINDOW
        | EventMask::KEY_PRESS
        | EventMask::KEY_RELEASE
        | EventMask::STRUCTURE_NOTIFY;
    connection
        .create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            parent,
            0,
            0,
            width,
            height,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().event_mask(mask).background_pixel(0),
        )
        .map_err(|e| fail(&e))?
        .check()
        .map_err(|e| fail(&e))?;
    let gc = connection.generate_id().map_err(|e| fail(&e))?;
    connection
        .create_gc(gc, window, &CreateGCAux::new())
        .map_err(|e| fail(&e))?;
    let depth = connection
        .get_geometry(window)
        .map_err(|e| fail(&e))?
        .reply()
        .map_err(|e| fail(&e))?
        .depth;
    let setup = connection.setup();
    let bits = setup
        .pixmap_formats
        .iter()
        .find(|format| format.depth == depth)
        .map(|format| format.bits_per_pixel);
    if bits != Some(32) {
        let _ = connection.destroy_window(window);
        return Err(format!("unsupported X11 pixel format for depth {depth}"));
    }
    let bgr = setup.image_byte_order == ImageOrder::LSB_FIRST;
    let (min_keycode, max_keycode) = (setup.min_keycode, setup.max_keycode);
    let mapping = connection
        .get_keyboard_mapping(min_keycode, max_keycode - min_keycode + 1)
        .map_err(|e| fail(&e))?
        .reply()
        .map_err(|e| fail(&e))?;
    connection.map_window(window).map_err(|e| fail(&e))?;
    connection.flush().map_err(|e| fail(&e))?;
    Ok(Surface {
        connection,
        window,
        gc,
        depth,
        bgr,
        keysyms_per_code: mapping.keysyms_per_keycode.max(1) as usize,
        keysyms: mapping.keysyms,
        min_keycode,
        pixel_scratch: Vec::with_capacity(width as usize * height as usize * 4),
    })
}

impl Surface {
    fn present(&mut self, view: &PluginView) -> Result<(), String> {
        let (width, height) = view.size();
        let needed = width * height * 4;
        self.pixel_scratch.clear();
        if self.pixel_scratch.capacity() < needed {
            self.pixel_scratch
                .reserve(needed - self.pixel_scratch.capacity());
        }
        for [r, g, b, _] in view.rgba() {
            if self.bgr {
                self.pixel_scratch.extend_from_slice(&[b, g, r, 0xff]);
            } else {
                self.pixel_scratch.extend_from_slice(&[0xff, r, g, b]);
            }
        }
        let bytes = &self.pixel_scratch;
        // Stay under the server's request limit: send whole-row strips.
        let budget = self.connection.maximum_request_bytes().saturating_sub(64);
        let rows = (budget / (width * 4)).clamp(1, height.max(1));
        for top in (0..height).step_by(rows) {
            let count = rows.min(height - top);
            self.connection
                .put_image(
                    ImageFormat::Z_PIXMAP,
                    self.window,
                    self.gc,
                    width as u16,
                    count as u16,
                    0,
                    top as i16,
                    0,
                    self.depth,
                    &bytes[top * width * 4..(top + count) * width * 4],
                )
                .map_err(|e| e.to_string())?;
        }
        self.connection.flush().map_err(|e| e.to_string())
    }

    fn keysym(&self, keycode: u8) -> Keysym {
        let index = keycode.saturating_sub(self.min_keycode) as usize * self.keysyms_per_code;
        self.keysyms.get(index).copied().unwrap_or(0)
    }

    fn close(self) {
        let _ = self.connection.destroy_window(self.window);
        let _ = self.connection.flush();
    }
}

fn modifiers(state: KeyButMask) -> Modifiers {
    Modifiers {
        alt: state.contains(KeyButMask::MOD1),
        ctrl: state.contains(KeyButMask::CONTROL),
        shift: state.contains(KeyButMask::SHIFT),
        mac_cmd: false,
        command: state.contains(KeyButMask::CONTROL),
    }
}

/// The keys the standard face uses (on-screen keyboard row, navigation).
fn key(keysym: Keysym) -> Option<Key> {
    let letter = |offset: u32| {
        const LETTERS: [Key; 26] = [
            Key::A,
            Key::B,
            Key::C,
            Key::D,
            Key::E,
            Key::F,
            Key::G,
            Key::H,
            Key::I,
            Key::J,
            Key::K,
            Key::L,
            Key::M,
            Key::N,
            Key::O,
            Key::P,
            Key::Q,
            Key::R,
            Key::S,
            Key::T,
            Key::U,
            Key::V,
            Key::W,
            Key::X,
            Key::Y,
            Key::Z,
        ];
        LETTERS.get(offset as usize).copied()
    };
    match keysym {
        0x61..=0x7a => letter(keysym - 0x61),
        0x41..=0x5a => letter(keysym - 0x41),
        0x3b => Some(Key::Semicolon),
        0x20 => Some(Key::Space),
        0xff09 => Some(Key::Tab),
        0xff08 => Some(Key::Backspace),
        0xff0d => Some(Key::Enter),
        0xff1b => Some(Key::Escape),
        0xff51 => Some(Key::ArrowLeft),
        0xff52 => Some(Key::ArrowUp),
        0xff53 => Some(Key::ArrowRight),
        0xff54 => Some(Key::ArrowDown),
        _ => None,
    }
}

fn translate(surface: &Surface, event: XEvent, view: &mut PluginView) -> bool {
    let inv_scale = 1.0 / view.scale().max(0.5);
    match event {
        XEvent::Expose(_) => view.push_event(Event::WindowFocused(true)),
        XEvent::MotionNotify(motion) => view.push_event(Event::PointerMoved(Pos2::new(
            motion.event_x as f32 * inv_scale,
            motion.event_y as f32 * inv_scale,
        ))),
        XEvent::LeaveNotify(_) => view.push_event(Event::PointerGone),
        XEvent::ButtonPress(press) | XEvent::ButtonRelease(press) => {
            let pressed = press.response_type & 0x7f == x11rb::protocol::xproto::BUTTON_PRESS_EVENT;
            let pos = Pos2::new(
                press.event_x as f32 * inv_scale,
                press.event_y as f32 * inv_scale,
            );
            let button = match press.detail {
                1 => Some(PointerButton::Primary),
                2 => Some(PointerButton::Middle),
                3 => Some(PointerButton::Secondary),
                4 | 5 if pressed => {
                    let y = if press.detail == 4 { 1.0 } else { -1.0 };
                    view.push_event(Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: Vec2::new(0.0, y),
                        modifiers: modifiers(press.state),
                        phase: egui::TouchPhase::Move,
                    });
                    None
                }
                _ => None,
            };
            if pressed {
                // Plug-in windows only get keys once they ask for focus.
                let _ = surface.connection.set_input_focus(
                    InputFocus::PARENT,
                    surface.window,
                    x11rb::CURRENT_TIME,
                );
            }
            if let Some(button) = button {
                view.push_event(Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: modifiers(press.state),
                });
            }
        }
        XEvent::KeyPress(press) | XEvent::KeyRelease(press) => {
            let pressed = press.response_type & 0x7f == x11rb::protocol::xproto::KEY_PRESS_EVENT;
            let keysym = surface.keysym(press.detail);
            if let Some(key) = key(keysym) {
                view.push_event(Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed,
                    repeat: false,
                    modifiers: modifiers(press.state),
                });
            }
            if pressed
                && (0x20..0x7f).contains(&keysym)
                && let Some(text) = char::from_u32(keysym)
            {
                view.push_event(Event::Text(text.to_string()));
            }
        }
        XEvent::ConfigureNotify(ev) => {
            if ev.width > 0 && ev.height > 0 {
                view.resize(ev.width as usize, ev.height as usize);
            }
        }
        XEvent::DestroyNotify(_) => return false,
        _ => {}
    }
    true
}

fn run(
    parent: u32,
    width: u16,
    height: u16,
    lines: Receiver<String>,
    outbound: Sender<String>,
    running: Arc<AtomicBool>,
    opened: SyncSender<Result<(), String>>,
) {
    let mut surface = match open_surface(parent, width, height) {
        Ok(surface) => surface,
        Err(error) => {
            let _ = opened.send(Err(error));
            return;
        }
    };
    let _ = opened.send(Ok(()));
    let mut view = PluginView::new(width as usize, height as usize);
    let started = Instant::now();
    let mut visible = true;
    let mut next_frame: Option<Instant> = None;
    'ui: while running.load(Ordering::Acquire) {
        loop {
            match surface.connection.poll_for_event() {
                Ok(Some(event)) => {
                    if !translate(&surface, event, &mut view) {
                        break 'ui;
                    }
                }
                Ok(None) => break,
                Err(_) => break 'ui,
            }
        }
        let wait = next_frame
            .map(|at| at.saturating_duration_since(Instant::now()).min(IDLE))
            .unwrap_or(IDLE);
        let mut pending = match lines.recv_timeout(if view.needs_frame() {
            Duration::ZERO
        } else {
            wait
        }) {
            Ok(line) => vec![line],
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => break,
        };
        pending.extend(lines.try_iter());
        for line in pending {
            match view.receive_line(&line) {
                Inbound::Quit => break 'ui,
                Inbound::Show => {
                    visible = true;
                    let _ = surface.connection.map_window(surface.window);
                }
                Inbound::Hide => {
                    visible = false;
                    let _ = surface.connection.unmap_window(surface.window);
                }
                Inbound::Resize { width, height } => {
                    let _ = surface.connection.configure_window(
                        surface.window,
                        &ConfigureWindowAux::new()
                            .width(width as u32)
                            .height(height as u32),
                    );
                    let _ = surface.connection.flush();
                }
                Inbound::Scale(_) | Inbound::Redraw | Inbound::Ignored => {}
            }
        }
        let due = next_frame.is_some_and(|at| Instant::now() >= at);
        if visible && (view.needs_frame() || due) {
            let frame = view.frame(started.elapsed().as_secs_f64());
            next_frame = frame.repaint_after.map(|delay| Instant::now() + delay);
            if frame.painted && surface.present(&view).is_err() {
                break;
            }
        }
        for line in view.take_outbound() {
            if outbound.send(line).is_err() {
                break 'ui;
            }
        }
    }
    surface.close();
}
