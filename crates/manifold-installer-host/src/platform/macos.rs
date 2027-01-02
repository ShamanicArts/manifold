//! macOS Cocoa top-level zero-WebView presenter for [`NativeHostRunner`].
//!
//! Verifies main-thread entry, tracks Retina backing scale & logical resize,
//! closes cleanly via `NSWindowDelegate` (never on minimize), forwards full
//! modifier flags + navigation keys, and supports native `Cmd+V` paste.

use std::ffi::{CStr, CString, c_char, c_void};
use std::time::Instant;

use manifold_native_gui::egui::{
    Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, TouchPhase, Vec2,
};

use crate::host::{NativeHostRunner, NativeInstallerApp};

type RenderCallback = extern "C" fn(*mut c_void, *mut u8, usize);
type ResizeCallback = extern "C" fn(*mut c_void, u32, u32, f32);
type MouseCallback = extern "C" fn(*mut c_void, f32, f32, i32, i32, u32);
type ScrollCallback = extern "C" fn(*mut c_void, f32, u32);
type KeyCallback = extern "C" fn(*mut c_void, u16, u32, u32, bool);
type PasteCallback = extern "C" fn(*mut c_void, *const c_char);

unsafe extern "C" {
    fn manifold_installer_host_macos_run(
        title: *const c_char,
        width: u32,
        height: u32,
        resizable: bool,
        ctx: *mut c_void,
        on_render: RenderCallback,
        on_resize: ResizeCallback,
        on_mouse: MouseCallback,
        on_scroll: ScrollCallback,
        on_key: KeyCallback,
        on_paste: PasteCallback,
    ) -> i32;
}

struct MacState<A: NativeInstallerApp> {
    runner: NativeHostRunner<A>,
    start: Instant,
    events: Vec<Event>,
}

fn decode_mac_mods(mask: u32) -> Modifiers {
    let shift = (mask & 1) != 0;
    let ctrl = (mask & 2) != 0;
    let alt = (mask & 4) != 0;
    let cmd = (mask & 8) != 0;
    Modifiers {
        alt,
        ctrl,
        shift,
        mac_cmd: cmd,
        command: cmd,
    }
}

extern "C" fn on_resize<A: NativeInstallerApp>(
    ctx: *mut c_void,
    logical_w: u32,
    logical_h: u32,
    scale: f32,
) {
    let state = unsafe { &mut *(ctx as *mut MacState<A>) };
    state
        .runner
        .set_scale_and_logical_size(logical_w, logical_h, scale);
}

extern "C" fn on_render<A: NativeInstallerApp>(
    ctx: *mut c_void,
    out_rgba: *mut u8,
    out_len: usize,
) {
    let state = unsafe { &mut *(ctx as *mut MacState<A>) };
    let elapsed = state.start.elapsed().as_secs_f64();
    let evs = std::mem::take(&mut state.events);
    state.runner.step_frame(evs, elapsed);
    let slice = unsafe { std::slice::from_raw_parts_mut(out_rgba, out_len) };
    for (dst, px) in slice
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(state.runner.rgba())
    {
        *dst = px;
    }
}

extern "C" fn on_mouse<A: NativeInstallerApp>(
    ctx: *mut c_void,
    x: f32,
    y: f32,
    kind: i32,
    button: i32,
    mods_mask: u32,
) {
    let state = unsafe { &mut *(ctx as *mut MacState<A>) };
    let pos = Pos2::new(x, y);
    let modifiers = decode_mac_mods(mods_mask);
    match kind {
        0 => state.events.push(Event::PointerMoved(pos)),
        1 | 2 => {
            let btn = if button == 1 {
                PointerButton::Secondary
            } else {
                PointerButton::Primary
            };
            state.events.push(Event::PointerButton {
                pos,
                button: btn,
                pressed: kind == 1,
                modifiers,
            });
        }
        _ => {}
    }
}

extern "C" fn on_scroll<A: NativeInstallerApp>(ctx: *mut c_void, dy: f32, mods_mask: u32) {
    let state = unsafe { &mut *(ctx as *mut MacState<A>) };
    state.events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: Vec2::new(0.0, dy),
        phase: TouchPhase::Move,
        modifiers: decode_mac_mods(mods_mask),
    });
}

extern "C" fn on_key<A: NativeInstallerApp>(
    ctx: *mut c_void,
    keycode: u16,
    unicode_ch: u32,
    mods_mask: u32,
    pressed: bool,
) {
    let state = unsafe { &mut *(ctx as *mut MacState<A>) };
    let modifiers = decode_mac_mods(mods_mask);
    let key = match keycode {
        51 => Some(Key::Backspace),
        117 => Some(Key::Delete),
        48 => Some(Key::Tab),
        36 | 76 => Some(Key::Enter),
        53 => Some(Key::Escape),
        123 => Some(Key::ArrowLeft),
        124 => Some(Key::ArrowRight),
        125 => Some(Key::ArrowDown),
        126 => Some(Key::ArrowUp),
        115 => Some(Key::Home),
        119 => Some(Key::End),
        49 => Some(Key::Space),
        18 => Some(Key::Num1),
        19 => Some(Key::Num2),
        20 => Some(Key::Num3),
        21 => Some(Key::Num4),
        0 => Some(Key::A),
        8 => Some(Key::C),
        35 => Some(Key::P),
        9 => Some(Key::V),
        7 => Some(Key::X),
        _ => None,
    };
    if let Some(key) = key {
        state.events.push(Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        });
    }
    // Suppress text when Command/Ctrl is held or for Cocoa private-use function keys (U+F700..=U+F8FF).
    if pressed
        && !modifiers.mac_cmd
        && !modifiers.ctrl
        && !(0xF700..=0xF8FF).contains(&unicode_ch)
        && let Some(ch) = char::from_u32(unicode_ch)
        && !ch.is_control()
    {
        state.events.push(Event::Text(ch.to_string()));
    }
}

extern "C" fn on_paste<A: NativeInstallerApp>(ctx: *mut c_void, utf8: *const c_char) {
    if utf8.is_null() {
        return;
    }
    let state = unsafe { &mut *(ctx as *mut MacState<A>) };
    if let Ok(text) = unsafe { CStr::from_ptr(utf8) }.to_str()
        && !text.is_empty()
    {
        state.events.push(Event::Paste(text.to_owned()));
    }
}

pub fn run<A: NativeInstallerApp>(runner: NativeHostRunner<A>) -> Result<(), String> {
    let cfg = runner.window_config().clone();
    let title = CString::new(cfg.title.as_str()).map_err(|e| e.to_string())?;
    let mut state = Box::new(MacState {
        runner,
        start: Instant::now(),
        events: Vec::new(),
    });
    let rc = unsafe {
        manifold_installer_host_macos_run(
            title.as_ptr(),
            cfg.width,
            cfg.height,
            cfg.resizable,
            (&mut *state as *mut MacState<A>).cast(),
            on_render::<A>,
            on_resize::<A>,
            on_mouse::<A>,
            on_scroll::<A>,
            on_key::<A>,
            on_paste::<A>,
        )
    };
    state.runner.on_close();
    if rc == 0 {
        Ok(())
    } else if rc == 2 {
        Err("macOS native window must be launched from the main thread".into())
    } else {
        Err(format!("macOS native window exited with status {rc}"))
    }
}
