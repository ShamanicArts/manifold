//! Pure-Rust X11 top-level fixed-size (`680x420`) presenter via `x11rb`.
//!
//! Zero `libX11`, zero GTK, zero WebKitGTK, zero OpenGL/Vulkan driver required.
//! Locks window size with `WM_NORMAL_HINTS` (`PMinSize | PMaxSize`, `min = max = 680x420`).

use std::time::{Duration, Instant};

use manifold_native_gui::egui::{
    Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, TouchPhase, Vec2,
};
use x11rb::connection::Connection;
use x11rb::protocol::Event as XEvent;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, ImageFormat, ImageOrder,
    KeyButMask, Keysym, PropMode, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

use crate::ui::{InstallerApp, WINDOW_HEIGHT, WINDOW_WIDTH};

pub fn run(mut app: InstallerApp) -> Result<(), String> {
    let fail = |e: &dyn std::fmt::Display| e.to_string();
    let (conn, screen_num) = x11rb::connect(None).map_err(|e| fail(&e))?;
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let depth = screen.root_depth;
    let bgr = conn.setup().image_byte_order == ImageOrder::LSB_FIRST;

    let window = conn.generate_id().map_err(|e| fail(&e))?;
    let mask = EventMask::EXPOSURE
        | EventMask::BUTTON_PRESS
        | EventMask::BUTTON_RELEASE
        | EventMask::POINTER_MOTION
        | EventMask::LEAVE_WINDOW
        | EventMask::KEY_PRESS
        | EventMask::KEY_RELEASE
        | EventMask::STRUCTURE_NOTIFY;

    conn.create_window(
        depth,
        window,
        root,
        120,
        120,
        WINDOW_WIDTH as u16,
        WINDOW_HEIGHT as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .background_pixel(screen.black_pixel)
            .event_mask(mask),
    )
    .map_err(|e| fail(&e))?;

    // Set window title (WM_NAME + _NET_WM_NAME)
    let title = app.window_title().to_owned();
    let _ = conn.change_property8(
        PropMode::REPLACE,
        window,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        title.as_bytes(),
    );
    if let (Some(net_wm_name), Some(utf8_string)) = (
        conn.intern_atom(false, b"_NET_WM_NAME")
            .ok()
            .and_then(|c| c.reply().ok()),
        conn.intern_atom(false, b"UTF8_STRING")
            .ok()
            .and_then(|c| c.reply().ok()),
    ) {
        let _ = conn.change_property8(
            PropMode::REPLACE,
            window,
            net_wm_name.atom,
            utf8_string.atom,
            title.as_bytes(),
        );
    }

    // Lock exact 680x420 non-resizable geometry via WM_NORMAL_HINTS (ICCCM XSizeHints, 18 u32s)
    // Flags: PMinSize (1 << 4) | PMaxSize (1 << 5) = 0x30
    let mut size_hints = [0u32; 18];
    size_hints[0] = (1 << 4) | (1 << 5);
    size_hints[5] = WINDOW_WIDTH; // min_width
    size_hints[6] = WINDOW_HEIGHT; // min_height
    size_hints[7] = WINDOW_WIDTH; // max_width
    size_hints[8] = WINDOW_HEIGHT; // max_height
    let _ = conn.change_property32(
        PropMode::REPLACE,
        window,
        AtomEnum::WM_NORMAL_HINTS,
        AtomEnum::WM_SIZE_HINTS,
        &size_hints,
    );

    // Subscribe to WM_DELETE_WINDOW so closing the title bar exits cleanly
    let wm_protocols = conn
        .intern_atom(false, b"WM_PROTOCOLS")
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.atom)
        .unwrap_or(0);
    let wm_delete = conn
        .intern_atom(false, b"WM_DELETE_WINDOW")
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.atom)
        .unwrap_or(0);
    if wm_protocols != 0 && wm_delete != 0 {
        let _ = conn.change_property32(
            PropMode::REPLACE,
            window,
            wm_protocols,
            AtomEnum::ATOM,
            &[wm_delete],
        );
    }

    let gc = conn.generate_id().map_err(|e| fail(&e))?;
    conn.create_gc(gc, window, &CreateGCAux::new())
        .map_err(|e| fail(&e))?;

    let min_kc = conn.setup().min_keycode;
    let max_kc = conn.setup().max_keycode;
    let km = conn
        .get_keyboard_mapping(min_kc, max_kc.saturating_sub(min_kc).saturating_add(1))
        .map_err(|e| fail(&e))?
        .reply()
        .map_err(|e| fail(&e))?;
    let keysyms_per_code = km.keysyms_per_keycode.max(1) as usize;
    let keysyms = km.keysyms;

    conn.map_window(window).map_err(|e| fail(&e))?;
    conn.flush().map_err(|e| fail(&e))?;

    let start = Instant::now();
    let mut pixel_scratch = vec![0u8; (WINDOW_WIDTH * WINDOW_HEIGHT * 4) as usize];
    let mut events = Vec::new();
    let mut running = true;

    while running {
        while let Some(ev) = conn.poll_for_event().map_err(|e| fail(&e))? {
            match ev {
                XEvent::ClientMessage(msg) => {
                    if msg.type_ == wm_protocols && msg.data.as_data32()[0] == wm_delete {
                        running = false;
                    }
                }
                XEvent::DestroyNotify(_) => {
                    running = false;
                }
                XEvent::MotionNotify(m) => {
                    events.push(Event::PointerMoved(Pos2::new(
                        m.event_x as f32,
                        m.event_y as f32,
                    )));
                }
                XEvent::LeaveNotify(_) => {
                    events.push(Event::PointerGone);
                }
                XEvent::ButtonPress(b) => {
                    let pos = Pos2::new(b.event_x as f32, b.event_y as f32);
                    let mods = x_modifiers(b.state);
                    match b.detail {
                        1 => events.push(Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: mods,
                        }),
                        2 => events.push(Event::PointerButton {
                            pos,
                            button: PointerButton::Middle,
                            pressed: true,
                            modifiers: mods,
                        }),
                        3 => events.push(Event::PointerButton {
                            pos,
                            button: PointerButton::Secondary,
                            pressed: true,
                            modifiers: mods,
                        }),
                        4 => events.push(Event::MouseWheel {
                            unit: MouseWheelUnit::Line,
                            delta: Vec2::new(0.0, 2.5),
                            phase: TouchPhase::Move,
                            modifiers: mods,
                        }),
                        5 => events.push(Event::MouseWheel {
                            unit: MouseWheelUnit::Line,
                            delta: Vec2::new(0.0, -2.5),
                            phase: TouchPhase::Move,
                            modifiers: mods,
                        }),
                        _ => {}
                    }
                }
                XEvent::ButtonRelease(b) => {
                    let pos = Pos2::new(b.event_x as f32, b.event_y as f32);
                    let mods = x_modifiers(b.state);
                    let button = match b.detail {
                        1 => Some(PointerButton::Primary),
                        2 => Some(PointerButton::Middle),
                        3 => Some(PointerButton::Secondary),
                        _ => None,
                    };
                    if let Some(button) = button {
                        events.push(Event::PointerButton {
                            pos,
                            button,
                            pressed: false,
                            modifiers: mods,
                        });
                    }
                }
                XEvent::KeyPress(k) | XEvent::KeyRelease(k) => {
                    let pressed = matches!(ev, XEvent::KeyPress(_));
                    let mods = x_modifiers(k.state);
                    let shift = mods.shift;
                    let idx = (k.detail.saturating_sub(min_kc) as usize) * keysyms_per_code;
                    let sym = if shift && idx + 1 < keysyms.len() && keysyms[idx + 1] != 0 {
                        keysyms[idx + 1]
                    } else if idx < keysyms.len() {
                        keysyms[idx]
                    } else {
                        0
                    };
                    if let Some(key) = keysym_to_egui_key(sym) {
                        events.push(Event::Key {
                            key,
                            physical_key: None,
                            pressed,
                            repeat: false,
                            modifiers: mods,
                        });
                    }
                    if pressed
                        && !mods.ctrl
                        && !mods.alt
                        && (0x20..=0x7e).contains(&sym)
                        && let Some(ch) = char::from_u32(sym)
                    {
                        events.push(Event::Text(ch.to_string()));
                    }
                }
                _ => {}
            }
        }

        if !running {
            break;
        }

        let elapsed = start.elapsed().as_secs_f64();
        app.step_frame(std::mem::take(&mut events), elapsed);

        // Convert RGBA -> BGRA/ARGB and blit to X11 window via PutImage (banded to stay under max request size)
        pixel_scratch.clear();
        for px in app.raster.rgba() {
            if bgr {
                pixel_scratch.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            } else {
                pixel_scratch.extend_from_slice(&[px[3], px[0], px[1], px[2]]);
            }
        }
        let row_bytes = (WINDOW_WIDTH as usize) * 4;
        let band_rows = 64usize;
        let mut y = 0usize;
        while y < WINDOW_HEIGHT as usize {
            let h = band_rows.min(WINDOW_HEIGHT as usize - y);
            let slice = &pixel_scratch[y * row_bytes..(y + h) * row_bytes];
            let _ = conn.put_image(
                ImageFormat::Z_PIXMAP,
                window,
                gc,
                WINDOW_WIDTH as u16,
                h as u16,
                0,
                y as i16,
                0,
                depth,
                slice,
            );
            y += h;
        }
        let _ = conn.flush();
        std::thread::sleep(Duration::from_millis(20));
    }

    let _ = conn.free_gc(gc);
    let _ = conn.destroy_window(window);
    let _ = conn.flush();
    Ok(())
}

fn x_modifiers(state: KeyButMask) -> Modifiers {
    let bits = u16::from(state);
    Modifiers {
        alt: (bits & u16::from(KeyButMask::MOD1)) != 0,
        ctrl: (bits & u16::from(KeyButMask::CONTROL)) != 0,
        shift: (bits & u16::from(KeyButMask::SHIFT)) != 0,
        mac_cmd: false,
        command: (bits & u16::from(KeyButMask::CONTROL)) != 0,
    }
}

fn keysym_to_egui_key(sym: Keysym) -> Option<Key> {
    match sym {
        0xff08 => Some(Key::Backspace),
        0xff09 => Some(Key::Tab),
        0xff0d => Some(Key::Enter),
        0xff1b => Some(Key::Escape),
        0xffff => Some(Key::Delete),
        0xff51 => Some(Key::ArrowLeft),
        0xff52 => Some(Key::ArrowUp),
        0xff53 => Some(Key::ArrowRight),
        0xff54 => Some(Key::ArrowDown),
        0xff50 => Some(Key::Home),
        0xff57 => Some(Key::End),
        0x0020 => Some(Key::Space),
        0x0031 => Some(Key::Num1),
        0x0032 => Some(Key::Num2),
        0x0033 => Some(Key::Num3),
        0x0034 => Some(Key::Num4),
        0x0061 | 0x0041 => Some(Key::A),
        0x0063 | 0x0043 => Some(Key::C),
        0x0076 | 0x0056 => Some(Key::V),
        0x0078 | 0x0058 => Some(Key::X),
        _ => None,
    }
}
