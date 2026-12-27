//! X11 presenter: a child window of the host's plug-in window, owned by its
//! own UI thread and its own X connection (the host's connection and event
//! loop are never touched), painting `PluginView` frames with `PutImage` and
//! publishing live AT-SPI2 accessibility trees via `accesskit_unix`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use egui::accesskit::{ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event as XEvent;
use x11rb::protocol::xproto::{
    ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, ImageFormat,
    ImageOrder, InputFocus, KeyButMask, Keysym, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

use crate::view::{Inbound, PluginView};

/// Idle wake-up while visible and recently active (within [`ACTIVITY_WINDOW`]).
const ACTIVE_IDLE: Duration = Duration::from_millis(8);
/// Idle wake-up while visible but quiet (~60 Hz responsive input).
const QUIET_IDLE: Duration = Duration::from_millis(16);
/// Idle wake-up while hidden (host `Show`/`HostLine` messages still wake immediately).
const HIDDEN_IDLE: Duration = Duration::from_millis(100);
/// Window after the last activity during which a visible editor stays on the active cadence.
const ACTIVITY_WINDOW: Duration = Duration::from_millis(250);

fn idle_wait_duration(
    visible: bool,
    needs_frame: bool,
    next_frame: Option<Instant>,
    last_activity: Instant,
    now: Instant,
) -> Duration {
    if !visible {
        return HIDDEN_IDLE;
    }
    if needs_frame {
        return Duration::ZERO;
    }
    let idle = if now.saturating_duration_since(last_activity) < ACTIVITY_WINDOW {
        ACTIVE_IDLE
    } else {
        QUIET_IDLE
    };
    match next_frame {
        Some(at) => idle.min(at.saturating_duration_since(now)),
        None => idle,
    }
}

enum UiMessage {
    HostLine(String),
    AccessKitActivate,
    AccessKitDeactivate,
    AccessKitAction(ActionRequest),
}

struct UnixActivationHandler {
    tx: Sender<UiMessage>,
}

impl ActivationHandler for UnixActivationHandler {
    fn request_initial_tree(&mut self) -> Option<egui::accesskit::TreeUpdate> {
        let _ = self.tx.send(UiMessage::AccessKitActivate);
        None
    }
}

struct UnixActionHandler {
    tx: Sender<UiMessage>,
}

impl ActionHandler for UnixActionHandler {
    fn do_action(&mut self, request: ActionRequest) {
        let _ = self.tx.send(UiMessage::AccessKitAction(request));
    }
}

struct UnixDeactivationHandler {
    tx: Sender<UiMessage>,
}

impl DeactivationHandler for UnixDeactivationHandler {
    fn deactivate_accessibility(&mut self) {
        let _ = self.tx.send(UiMessage::AccessKitDeactivate);
    }
}

/// A running native editor attached to an X11 parent window.
pub struct X11Editor {
    inbound: Sender<UiMessage>,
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
        let tx_for_a11y = inbound.clone();
        let running = Arc::new(AtomicBool::new(true));
        let (opened, result) = mpsc::sync_channel(1);
        let flag = Arc::clone(&running);
        let thread = std::thread::Builder::new()
            .name("manifold-native-editor".into())
            .spawn(move || {
                run(
                    parent,
                    width,
                    height,
                    lines,
                    tx_for_a11y,
                    outbound,
                    flag,
                    opened,
                )
            })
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
        self.inbound
            .send(UiMessage::HostLine(line.to_owned()))
            .is_ok()
    }

    /// Destroy the child window and join the UI thread.
    pub fn stop(mut self) {
        self.running.store(false, Ordering::Release);
        let _ = self
            .inbound
            .send(UiMessage::HostLine(r#"{"kind":"quit"}"#.to_owned()));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Surface {
    connection: RustConnection,
    root: Window,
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
    let width = width.max(1);
    let height = height.max(1);
    let fail = |error: &dyn std::fmt::Display| error.to_string();
    let (connection, screen_num) = x11rb::connect(None).map_err(|e| fail(&e))?;
    let root = connection.setup().roots[screen_num].root;
    let window = connection.generate_id().map_err(|e| fail(&e))?;
    let mask = EventMask::EXPOSURE
        | EventMask::BUTTON_PRESS
        | EventMask::BUTTON_RELEASE
        | EventMask::POINTER_MOTION
        | EventMask::LEAVE_WINDOW
        | EventMask::KEY_PRESS
        | EventMask::KEY_RELEASE
        | EventMask::FOCUS_CHANGE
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
        root,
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
    fn screen_bounds(&self) -> Option<egui::accesskit::Rect> {
        let geom = self
            .connection
            .get_geometry(self.window)
            .ok()?
            .reply()
            .ok()?;
        let pos = self
            .connection
            .translate_coordinates(self.window, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        let x0 = f64::from(pos.dst_x);
        let y0 = f64::from(pos.dst_y);
        Some(egui::accesskit::Rect {
            x0,
            y0,
            x1: x0 + f64::from(geom.width),
            y1: y0 + f64::from(geom.height),
        })
    }

    fn present(&mut self, view: &PluginView) -> Result<(), String> {
        let (width, height) = view.size();
        if width == 0 || height == 0 {
            return Ok(());
        }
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

    fn keysym(&self, keycode: u8, shift: bool) -> Keysym {
        let base = keycode.saturating_sub(self.min_keycode) as usize * self.keysyms_per_code;
        if shift && self.keysyms_per_code > 1 {
            let shifted = self.keysyms.get(base + 1).copied().unwrap_or(0);
            if shifted != 0 {
                return shifted;
            }
        }
        self.keysyms.get(base).copied().unwrap_or(0)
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

/// Keys supported by the native plug-in face (navigation, sliders, on-screen keyboard).
fn key(keysym: Keysym) -> Option<(Key, bool)> {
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
    let digit = |offset: u32| {
        const DIGITS: [Key; 10] = [
            Key::Num0,
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        DIGITS.get(offset as usize).copied()
    };
    match keysym {
        0x61..=0x7a => letter(keysym - 0x61).map(|k| (k, false)),
        0x41..=0x5a => letter(keysym - 0x41).map(|k| (k, false)),
        0x30..=0x39 => digit(keysym - 0x30).map(|k| (k, false)),
        0x2d => Some((Key::Minus, false)),
        0x2e => Some((Key::Period, false)),
        0x3b => Some((Key::Semicolon, false)),
        0x20 => Some((Key::Space, false)),
        0xff09 => Some((Key::Tab, false)),
        0xfe20 => Some((Key::Tab, true)), // XK_ISO_Left_Tab (Shift+Tab on X11)
        0xff08 => Some((Key::Backspace, false)),
        0xff0d => Some((Key::Enter, false)),
        0xff1b => Some((Key::Escape, false)),
        0xff50 => Some((Key::Home, false)),
        0xff51 => Some((Key::ArrowLeft, false)),
        0xff52 => Some((Key::ArrowUp, false)),
        0xff53 => Some((Key::ArrowRight, false)),
        0xff54 => Some((Key::ArrowDown, false)),
        0xff55 => Some((Key::PageUp, false)),
        0xff56 => Some((Key::PageDown, false)),
        0xff57 => Some((Key::End, false)),
        0xffff => Some((Key::Delete, false)),
        _ => None,
    }
}

fn translate(
    surface: &Surface,
    event: XEvent,
    view: &mut PluginView,
    adapter: &mut Option<accesskit_unix::Adapter>,
) -> bool {
    let inv_scale = 1.0 / view.scale().max(0.5);
    match event {
        XEvent::Expose(_) => view.mark_dirty(),
        XEvent::FocusIn(_) => {
            view.set_focused(true);
            if let Some(a) = adapter.as_mut() {
                a.update_window_focus_state(true);
            }
        }
        XEvent::FocusOut(_) => {
            view.set_focused(false);
            if let Some(a) = adapter.as_mut() {
                a.update_window_focus_state(false);
            }
        }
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
            let mut mods = modifiers(press.state);
            let keysym = surface.keysym(press.detail, mods.shift);
            if let Some((k, force_shift)) = key(keysym) {
                if force_shift {
                    mods.shift = true;
                }
                view.push_event(Event::Key {
                    key: k,
                    physical_key: Some(k),
                    pressed,
                    repeat: false,
                    modifiers: mods,
                });
            }
            if pressed
                && (0x20..0x7f).contains(&keysym)
                && !mods.ctrl
                && !mods.alt
                && let Some(text) = char::from_u32(keysym)
            {
                view.push_event(Event::Text(text.to_string()));
            }
        }
        XEvent::ConfigureNotify(ev) => {
            if ev.width > 0 && ev.height > 0 {
                view.resize(ev.width as usize, ev.height as usize);
            }
            if let (Some(a), Some(bounds)) = (adapter.as_mut(), surface.screen_bounds()) {
                a.set_root_window_bounds(bounds, bounds);
            }
        }
        XEvent::DestroyNotify(_) => return false,
        _ => {}
    }
    true
}

fn create_unix_adapter(tx: Sender<UiMessage>) -> Option<accesskit_unix::Adapter> {
    // Headless Linux environments without D-Bus/AT-SPI must never panic X11Editor.
    let has_bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|v| !v.is_empty())
        || std::env::var_os("AT_SPI_BUS_ADDRESS").is_some_and(|v| !v.is_empty());
    if !has_bus {
        return None;
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        accesskit_unix::Adapter::new(
            UnixActivationHandler { tx: tx.clone() },
            UnixActionHandler { tx: tx.clone() },
            UnixDeactivationHandler { tx },
        )
    }))
    .ok()
}

#[allow(clippy::too_many_arguments)] // X11 presenter thread entrypoint carries channels + window geometry
fn run(
    parent: u32,
    width: u16,
    height: u16,
    lines: Receiver<UiMessage>,
    tx_for_a11y: Sender<UiMessage>,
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
    view.set_focused(false);
    let mut adapter = create_unix_adapter(tx_for_a11y);
    if let (Some(a), Some(bounds)) = (adapter.as_mut(), surface.screen_bounds()) {
        a.set_root_window_bounds(bounds, bounds);
    }
    let started = Instant::now();
    let mut last_activity = started;
    let mut visible = true;
    let mut next_frame: Option<Instant> = None;
    'ui: while running.load(Ordering::Acquire) {
        loop {
            match surface.connection.poll_for_event() {
                Ok(Some(event)) => {
                    last_activity = Instant::now();
                    if !translate(&surface, event, &mut view, &mut adapter) {
                        break 'ui;
                    }
                }
                Ok(None) => break,
                Err(_) => break 'ui,
            }
        }
        let wait = idle_wait_duration(
            visible,
            view.needs_frame(),
            next_frame,
            last_activity,
            Instant::now(),
        );
        let mut pending = match lines.recv_timeout(wait) {
            Ok(msg) => vec![msg],
            Err(RecvTimeoutError::Timeout) => Vec::new(),
            Err(RecvTimeoutError::Disconnected) => break,
        };
        pending.extend(lines.try_iter());
        for msg in pending {
            match msg {
                UiMessage::AccessKitActivate => {
                    last_activity = Instant::now();
                    view.enable_accesskit();
                    view.mark_dirty();
                }
                UiMessage::AccessKitDeactivate => {
                    view.disable_accesskit();
                }
                UiMessage::AccessKitAction(request) => {
                    last_activity = Instant::now();
                    view.enable_accesskit();
                    view.handle_accesskit_action(request);
                }
                UiMessage::HostLine(line) => match view.receive_line(&line) {
                    Inbound::Quit => break 'ui,
                    Inbound::Show => {
                        visible = true;
                        last_activity = Instant::now();
                        let _ = surface.connection.map_window(surface.window);
                        let _ = surface.connection.flush();
                        if let (Some(a), Some(bounds)) = (adapter.as_mut(), surface.screen_bounds())
                        {
                            a.set_root_window_bounds(bounds, bounds);
                        }
                    }
                    Inbound::Hide => {
                        visible = false;
                        let _ = surface.connection.unmap_window(surface.window);
                        let _ = surface.connection.flush();
                    }
                    Inbound::Resize { width, height } => {
                        last_activity = Instant::now();
                        let w = (width as u32).max(1);
                        let h = (height as u32).max(1);
                        let _ = surface.connection.configure_window(
                            surface.window,
                            &ConfigureWindowAux::new().width(w).height(h),
                        );
                        let _ = surface.connection.flush();
                        if let (Some(a), Some(bounds)) = (adapter.as_mut(), surface.screen_bounds())
                        {
                            a.set_root_window_bounds(bounds, bounds);
                        }
                    }
                    Inbound::Scale(_) | Inbound::Redraw | Inbound::Ignored => {}
                },
            }
        }
        let due = next_frame.is_some_and(|at| Instant::now() >= at);
        if visible && (view.needs_frame() || due) {
            let frame = view.frame(started.elapsed().as_secs_f64());
            next_frame = frame.repaint_after.map(|delay| Instant::now() + delay);
            if let (Some(a), Some(update)) = (adapter.as_mut(), frame.accesskit_update) {
                if let Some(bounds) = surface.screen_bounds() {
                    a.set_root_window_bounds(bounds, bounds);
                }
                a.update_if_active(|| update);
            }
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
    drop(adapter);
    surface.close();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_wait_is_immediate_when_a_frame_is_needed() {
        let now = Instant::now();
        assert_eq!(
            idle_wait_duration(true, true, None, now, now),
            Duration::ZERO
        );
        let pending = now + Duration::from_millis(50);
        assert_eq!(
            idle_wait_duration(true, true, Some(pending), now, now),
            Duration::ZERO
        );
    }

    #[test]
    fn idle_wait_backs_off_from_active_to_quiet_to_hidden() {
        let now = Instant::now();
        let active = now - Duration::from_millis(100);
        assert_eq!(
            idle_wait_duration(true, false, None, active, now),
            ACTIVE_IDLE
        );
        let quiet = now - ACTIVITY_WINDOW;
        assert_eq!(
            idle_wait_duration(true, false, None, quiet, now),
            QUIET_IDLE
        );
        assert_eq!(
            idle_wait_duration(false, false, None, active, now),
            HIDDEN_IDLE
        );
        // A stale repaint deadline while hidden must not defeat the hidden backoff.
        let stale = now - Duration::from_millis(10);
        assert_eq!(
            idle_wait_duration(false, false, Some(stale), active, now),
            HIDDEN_IDLE
        );
    }

    #[test]
    fn idle_wait_clamps_to_an_earlier_frame_deadline() {
        let now = Instant::now();
        let active = now - Duration::from_millis(50);
        let due = now + Duration::from_millis(4);
        assert_eq!(
            idle_wait_duration(true, false, Some(due), active, now),
            Duration::from_millis(4)
        );
        let quiet_due = now + Duration::from_millis(12);
        let quiet = now - Duration::from_millis(500);
        assert_eq!(
            idle_wait_duration(true, false, Some(quiet_due), quiet, now),
            Duration::from_millis(12)
        );
        let far = now + Duration::from_millis(80);
        assert_eq!(
            idle_wait_duration(true, false, Some(far), active, now),
            ACTIVE_IDLE
        );
    }
}
