//! macOS Cocoa top-level zero-WebView presenter for [`NativeHostRunner`].

use std::ffi::{CString, c_char, c_void};
use std::time::Instant;

use manifold_native_gui::egui::{
    Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, TouchPhase, Vec2,
};

use crate::host::{NativeHostRunner, NativeInstallerApp};

type RenderCallback = extern "C" fn(*mut c_void, *mut u8, usize);
type MouseCallback = extern "C" fn(*mut c_void, f32, f32, i32, i32);
type ScrollCallback = extern "C" fn(*mut c_void, f32);
type KeyCallback = extern "C" fn(*mut c_void, u16, u32, bool);

unsafe extern "C" {
    fn manifold_installer_host_macos_run(
        title: *const c_char,
        width: u32,
        height: u32,
        resizable: bool,
        ctx: *mut c_void,
        on_render: RenderCallback,
        on_mouse: MouseCallback,
        on_scroll: ScrollCallback,
        on_key: KeyCallback,
    ) -> i32;
}

struct MacState<A: NativeInstallerApp> {
    runner: NativeHostRunner<A>,
    start: Instant,
    events: Vec<Event>,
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
) {
    let state = unsafe { &mut *(ctx as *mut MacState<A>) };
    let pos = Pos2::new(x, y);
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
                modifiers: Modifiers::NONE,
            });
        }
        _ => {}
    }
}

extern "C" fn on_scroll<A: NativeInstallerApp>(ctx: *mut c_void, dy: f32) {
    let state = unsafe { &mut *(ctx as *mut MacState<A>) };
    state.events.push(Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: Vec2::new(0.0, dy),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
}

extern "C" fn on_key<A: NativeInstallerApp>(
    ctx: *mut c_void,
    keycode: u16,
    unicode_ch: u32,
    pressed: bool,
) {
    let state = unsafe { &mut *(ctx as *mut MacState<A>) };
    let key = match keycode {
        51 => Some(Key::Backspace),
        36 => Some(Key::Enter),
        53 => Some(Key::Escape),
        18 => Some(Key::Num1),
        19 => Some(Key::Num2),
        20 => Some(Key::Num3),
        21 => Some(Key::Num4),
        35 => Some(Key::P),
        _ => None,
    };
    if let Some(key) = key {
        state.events.push(Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
    }
    if pressed
        && let Some(ch) = char::from_u32(unicode_ch)
        && !ch.is_control()
    {
        state.events.push(Event::Text(ch.to_string()));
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
            on_mouse::<A>,
            on_scroll::<A>,
            on_key::<A>,
        )
    };
    state.runner.on_close();
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("macOS native window exited with status {rc}"))
    }
}
