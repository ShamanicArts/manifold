//! Pure-Rust X11 top-level CPU-framebuffer presenter via `x11rb`.
//!
//! Zero `libX11`, zero GTK, zero WebKitGTK, zero OpenGL/Vulkan driver required.
//! Honors consumer-chosen `(width, height, resizable, title)` and supports
//! native X11 `CLIPBOARD` paste (`Ctrl+V`).

use std::time::{Duration, Instant};

use manifold_native_gui::egui::{
    Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, TouchPhase, Vec2,
};
use x11rb::CURRENT_TIME;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event as XEvent;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, ImageFormat, ImageOrder,
    KeyButMask, Keysym, PropMode, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

use crate::host::{NativeHostRunner, NativeInstallerApp};

pub fn run<A: NativeInstallerApp>(mut runner: NativeHostRunner<A>) -> Result<(), String> {
    let fail = |e: &dyn std::fmt::Display| e.to_string();
    let cfg = runner.window_config().clone();
    let (conn, screen_num) = x11rb::connect(None).map_err(|e| fail(&e))?;
    let setup = conn.setup();
    let screen = &setup.roots[screen_num];
    let root = screen.root;
    let depth = screen.root_depth;

    let bpp = setup
        .pixmap_formats
        .iter()
        .find(|f| f.depth == depth)
        .map(|f| f.bits_per_pixel)
        .unwrap_or(0);
    if (depth != 24 && depth != 32) || bpp != 32 {
        return Err(format!(
            "unsupported X11 root pixmap format (depth={depth}, bpp={bpp}; expected 24/32-bit 32bpp)"
        ));
    }
    let root_visual = screen
        .allowed_depths
        .iter()
        .flat_map(|d| d.visuals.iter())
        .find(|v| v.visual_id == screen.root_visual);
    if let Some(vis) = root_visual
        && (vis.red_mask != 0x00ff_0000
            || vis.green_mask != 0x0000_ff00
            || vis.blue_mask != 0x0000_00ff)
    {
        return Err(format!(
            "unsupported X11 root visual RGB masks ({:#x}/{:#x}/{:#x})",
            vis.red_mask, vis.green_mask, vis.blue_mask
        ));
    }
    let bgr = setup.image_byte_order == ImageOrder::LSB_FIRST;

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
        cfg.width as u16,
        cfg.height as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .background_pixel(screen.black_pixel)
            .event_mask(mask),
    )
    .map_err(|e| fail(&e))?;

    let intern = |name: &[u8]| -> u32 {
        conn.intern_atom(false, name)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.atom)
            .unwrap_or(0)
    };

    let _ = conn.change_property8(
        PropMode::REPLACE,
        window,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        cfg.title.as_bytes(),
    );
    let net_wm_name = intern(b"_NET_WM_NAME");
    let utf8_string = intern(b"UTF8_STRING");
    if net_wm_name != 0 && utf8_string != 0 {
        let _ = conn.change_property8(
            PropMode::REPLACE,
            window,
            net_wm_name,
            utf8_string,
            cfg.title.as_bytes(),
        );
    }

    if !cfg.resizable {
        // Lock min == max geometry via ICCCM WM_NORMAL_HINTS (PMinSize | PMaxSize)
        let mut size_hints = [0u32; 18];
        size_hints[0] = (1 << 4) | (1 << 5);
        size_hints[5] = cfg.width;
        size_hints[6] = cfg.height;
        size_hints[7] = cfg.width;
        size_hints[8] = cfg.height;
        let _ = conn.change_property32(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_NORMAL_HINTS,
            AtomEnum::WM_SIZE_HINTS,
            &size_hints,
        );
    }

    let wm_protocols = intern(b"WM_PROTOCOLS");
    let wm_delete = intern(b"WM_DELETE_WINDOW");
    let clipboard_atom = intern(b"CLIPBOARD");
    let paste_prop = intern(b"MANIFOLD_INSTALLER_PASTE");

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

    let min_kc = setup.min_keycode;
    let max_kc = setup.max_keycode;
    let km = conn
        .get_keyboard_mapping(min_kc, max_kc.saturating_sub(min_kc).saturating_add(1))
        .map_err(|e| fail(&e))?
        .reply()
        .map_err(|e| fail(&e))?;
    let keysyms_per_code = km.keysyms_per_keycode.max(1) as usize;
    let keysyms = km.keysyms;

    conn.map_window(window).map_err(|e| fail(&e))?;
    conn.flush().map_err(|e| fail(&e))?;

    let max_req_bytes = conn.maximum_request_bytes().saturating_sub(64).max(4096);
    let start = Instant::now();
    let mut pixel_scratch = Vec::with_capacity((cfg.width * cfg.height * 4) as usize);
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
                XEvent::DestroyNotify(_) => running = false,
                XEvent::ConfigureNotify(cn) => {
                    if cfg.resizable {
                        runner.resize(cn.width as u32, cn.height as u32);
                    }
                }
                XEvent::SelectionNotify(sn) => {
                    if sn.property != 0
                        && sn.property == paste_prop
                        && let Ok(cookie) =
                            conn.get_property(true, window, paste_prop, AtomEnum::ANY, 0, 16 * 1024)
                        && let Ok(reply) = cookie.reply()
                        && let Ok(text) = String::from_utf8(reply.value)
                        && !text.is_empty()
                    {
                        events.push(Event::Paste(text));
                    }
                }
                XEvent::MotionNotify(m) => {
                    events.push(Event::PointerMoved(Pos2::new(
                        m.event_x as f32,
                        m.event_y as f32,
                    )));
                }
                XEvent::LeaveNotify(_) => events.push(Event::PointerGone),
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
                    let idx = (k.detail.saturating_sub(min_kc) as usize) * keysyms_per_code;
                    let sym = if mods.shift && idx + 1 < keysyms.len() && keysyms[idx + 1] != 0 {
                        keysyms[idx + 1]
                    } else if idx < keysyms.len() {
                        keysyms[idx]
                    } else {
                        0
                    };
                    if pressed
                        && mods.ctrl
                        && !mods.alt
                        && (sym == 0x0076 || sym == 0x0056)
                        && clipboard_atom != 0
                        && utf8_string != 0
                        && paste_prop != 0
                    {
                        let _ = conn.convert_selection(
                            window,
                            clipboard_atom,
                            utf8_string,
                            paste_prop,
                            CURRENT_TIME,
                        );
                        continue;
                    }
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
        runner.step_frame(std::mem::take(&mut events), elapsed);

        let w = runner.width() as usize;
        let h = runner.height() as usize;
        pixel_scratch.clear();
        for px in runner.rgba() {
            if bgr {
                pixel_scratch.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            } else {
                pixel_scratch.extend_from_slice(&[px[3], px[0], px[1], px[2]]);
            }
        }
        let row_bytes = (w * 4).max(4);
        let band_rows = (max_req_bytes / row_bytes).clamp(1, 64);
        let mut y = 0usize;
        while y < h {
            let bh = band_rows.min(h - y);
            let slice = &pixel_scratch[y * row_bytes..(y + bh) * row_bytes];
            conn.put_image(
                ImageFormat::Z_PIXMAP,
                window,
                gc,
                w as u16,
                bh as u16,
                0,
                y as i16,
                0,
                depth,
                slice,
            )
            .map_err(|e| fail(&e))?;
            y += bh;
        }
        conn.flush().map_err(|e| fail(&e))?;
        std::thread::sleep(Duration::from_millis(20));
    }

    runner.on_close();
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
        0x0070 | 0x0050 => Some(Key::P),
        0x0076 | 0x0056 => Some(Key::V),
        0x0078 | 0x0058 => Some(Key::X),
        _ => None,
    }
}
