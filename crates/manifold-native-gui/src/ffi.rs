//! C-callable bridge around [`PluginView`] for embedding the zero-WebView
//! native egui face inside Objective-C++ (`NSView` / AUv3 `AUViewController`),
//! Win32, or any C/C++/Swift host without linking a WebView or GPU driver.

use std::collections::VecDeque;
use std::ffi::{CStr, c_char};

use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, TouchPhase, Vec2};

use crate::view::{Inbound, PluginView};

/// Opaque native-view handle owned by a C/ObjC++/Swift presenter.
pub struct ManifoldGui {
    view: PluginView,
    outbound: VecDeque<String>,
    last_accesskit_update: Option<egui::accesskit::TreeUpdate>,
}

/// Portable C-ABI key codes shared by macOS (`macos_nsview.mm`), AUv3, and Win32.
pub fn decode_key_code(code: u32) -> Option<Key> {
    match code {
        1 => Some(Key::Tab),
        2 => Some(Key::Enter),
        3 => Some(Key::Space),
        4 => Some(Key::Escape),
        5 => Some(Key::Backspace),
        6 => Some(Key::Delete),
        7 => Some(Key::ArrowLeft),
        8 => Some(Key::ArrowRight),
        9 => Some(Key::ArrowUp),
        10 => Some(Key::ArrowDown),
        11 => Some(Key::Home),
        12 => Some(Key::End),
        13 => Some(Key::PageUp),
        14 => Some(Key::PageDown),
        15 => Some(Key::Semicolon),
        65..=90 => {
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
            LETTERS.get((code - 65) as usize).copied()
        }
        48..=57 => {
            const NUMS: [Key; 10] = [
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
            NUMS.get((code - 48) as usize).copied()
        }
        _ => None,
    }
}

fn decode_modifiers(bits: u32) -> Modifiers {
    Modifiers {
        shift: bits & 1 != 0,
        ctrl: bits & 2 != 0,
        alt: bits & 4 != 0,
        mac_cmd: bits & 8 != 0,
        command: (bits & 8 != 0) || (bits & 2 != 0),
    }
}

fn decode_button(button: i32) -> Option<PointerButton> {
    match button {
        0 => Some(PointerButton::Primary),
        1 => Some(PointerButton::Secondary),
        2 => Some(PointerButton::Middle),
        _ => None,
    }
}

impl ManifoldGui {
    pub fn new(width: usize, height: usize, scale: f32) -> Self {
        let mut view = PluginView::new(width.max(320), height.max(160));
        if scale.is_finite() && scale > 0.0 {
            view.set_scale(scale);
        }
        let outbound = view.take_outbound().into();
        Self {
            view,
            outbound,
            last_accesskit_update: None,
        }
    }

    pub fn view(&self) -> &PluginView {
        &self.view
    }

    pub fn view_mut(&mut self) -> &mut PluginView {
        &mut self.view
    }

    pub fn receive_line(&mut self, line: &str) -> Inbound {
        self.view.receive_line(line)
    }

    pub fn resize(&mut self, width: usize, height: usize, scale: f32) {
        self.view.resize(width, height);
        if scale.is_finite() && scale > 0.0 {
            self.view.set_scale(scale);
        }
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.view.push_event(Event::PointerMoved(Pos2::new(x, y)));
    }

    pub fn pointer_gone(&mut self) {
        self.view.push_event(Event::PointerGone);
    }

    pub fn pointer_button(
        &mut self,
        x: f32,
        y: f32,
        button: i32,
        pressed: bool,
        modifier_bits: u32,
    ) {
        let Some(button) = decode_button(button) else {
            return;
        };
        self.view.push_event(Event::PointerButton {
            pos: Pos2::new(x, y),
            button,
            pressed,
            modifiers: decode_modifiers(modifier_bits),
        });
    }

    pub fn scroll(&mut self, dx: f32, dy: f32, modifier_bits: u32) {
        self.view.push_event(Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: Vec2::new(dx, dy),
            phase: TouchPhase::Move,
            modifiers: decode_modifiers(modifier_bits),
        });
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.view.set_focused(focused);
    }

    pub fn is_focused(&self) -> bool {
        self.view.is_focused()
    }

    pub fn wants_keyboard_input(&self) -> bool {
        self.view.wants_keyboard_input()
    }

    pub fn key_event(&mut self, key: Key, pressed: bool, repeat: bool, modifier_bits: u32) {
        self.view.push_event(Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat,
            modifiers: decode_modifiers(modifier_bits),
        });
    }

    pub fn text_event(&mut self, text: &str) {
        if !text.is_empty() {
            self.view.push_event(Event::Text(text.to_owned()));
        }
    }

    pub fn handle_accesskit_action(&mut self, request: egui::accesskit::ActionRequest) {
        self.view.handle_accesskit_action(request);
    }

    pub fn take_accesskit_update(&mut self) -> Option<egui::accesskit::TreeUpdate> {
        self.last_accesskit_update.take()
    }

    pub fn clone_last_accesskit_update(&self) -> Option<egui::accesskit::TreeUpdate> {
        self.last_accesskit_update.clone()
    }

    /// Paint a frame when dirty (or `force` is true) and write tightly-packed
    /// premultiplied RGBA8 pixels into `out_rgba`. Returns `true` if `out_rgba`
    /// was written.
    pub fn render_into(&mut self, time_secs: f64, force: bool, out_rgba: &mut [u8]) -> bool {
        if !force && !self.view.needs_frame() {
            return false;
        }
        let (width, height) = self.view.size();
        let needed = width.saturating_mul(height).saturating_mul(4);
        if out_rgba.len() < needed {
            return false;
        }
        let frame = self.view.frame(time_secs);
        if frame.accesskit_update.is_some() {
            self.last_accesskit_update = frame.accesskit_update;
        }
        self.outbound.extend(self.view.take_outbound());
        for (dst, px) in out_rgba[..needed]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.view.rgba())
        {
            *dst = px;
        }
        true
    }

    pub fn pop_outbound(&mut self) -> Option<String> {
        self.outbound.pop_front()
    }
}

/// Create a new native egui plug-in view of `width` x `height` physical pixels
/// at `scale` pixels-per-point.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_new(width: u32, height: u32, scale: f32) -> *mut ManifoldGui {
    Box::into_raw(Box::new(ManifoldGui::new(
        width as usize,
        height as usize,
        scale,
    )))
}

/// Destroy a view returned by [`manifold_gui_new`].
#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_free(gui: *mut ManifoldGui) {
    if !gui.is_null() {
        unsafe { drop(Box::from_raw(gui)) };
    }
}

/// Deliver one NUL-terminated host-to-editor JSON protocol line.
/// Returns 1 if a redraw is needed, 0 if ignored/no redraw, -1 on error.
#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_receive_line(gui: *mut ManifoldGui, line: *const c_char) -> i32 {
    if gui.is_null() || line.is_null() {
        return -1;
    }
    let Ok(text) = unsafe { CStr::from_ptr(line) }.to_str() else {
        return -1;
    };
    let gui = unsafe { &mut *gui };
    match gui.receive_line(text) {
        Inbound::Redraw | Inbound::Show | Inbound::Resize { .. } | Inbound::Scale(_) => 1,
        Inbound::Hide | Inbound::Quit | Inbound::Ignored => 0,
    }
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_resize(gui: *mut ManifoldGui, width: u32, height: u32, scale: f32) {
    if gui.is_null() {
        return;
    }
    unsafe { &mut *gui }.resize(width as usize, height as usize, scale);
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_pointer_move(gui: *mut ManifoldGui, x: f32, y: f32) {
    if gui.is_null() {
        return;
    }
    unsafe { &mut *gui }.pointer_move(x, y);
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_pointer_gone(gui: *mut ManifoldGui) {
    if gui.is_null() {
        return;
    }
    unsafe { &mut *gui }.pointer_gone();
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_pointer_button(
    gui: *mut ManifoldGui,
    x: f32,
    y: f32,
    button: i32,
    pressed: bool,
    modifiers: u32,
) {
    if gui.is_null() {
        return;
    }
    unsafe { &mut *gui }.pointer_button(x, y, button, pressed, modifiers);
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_scroll(gui: *mut ManifoldGui, dx: f32, dy: f32, modifiers: u32) {
    if gui.is_null() {
        return;
    }
    unsafe { &mut *gui }.scroll(dx, dy, modifiers);
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_set_focus(gui: *mut ManifoldGui, focused: bool) {
    if gui.is_null() {
        return;
    }
    unsafe { &mut *gui }.set_focused(focused);
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_wants_keyboard_input(gui: *const ManifoldGui) -> bool {
    if gui.is_null() {
        return false;
    }
    unsafe { &*gui }.wants_keyboard_input()
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_key(
    gui: *mut ManifoldGui,
    key_code: u32,
    pressed: bool,
    repeat: bool,
    modifiers: u32,
) {
    if gui.is_null() {
        return;
    }
    if let Some(key) = decode_key_code(key_code) {
        unsafe { &mut *gui }.key_event(key, pressed, repeat, modifiers);
    }
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_text(gui: *mut ManifoldGui, text: *const c_char) {
    if gui.is_null() || text.is_null() {
        return;
    }
    if let Ok(s) = unsafe { CStr::from_ptr(text) }.to_str() {
        unsafe { &mut *gui }.text_event(s);
    }
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_frame(
    gui: *mut ManifoldGui,
    time_secs: f64,
    force: bool,
    out_rgba: *mut u8,
    out_len: usize,
) -> bool {
    if gui.is_null() || out_rgba.is_null() {
        return false;
    }
    let gui = unsafe { &mut *gui };
    let slice = unsafe { std::slice::from_raw_parts_mut(out_rgba, out_len) };
    gui.render_into(time_secs, force, slice)
}

/// Pop the next outbound editor-to-host JSON line into `out_buf` (NUL-terminated).
/// Returns byte length written (excluding NUL), or 0 when the queue is empty.
#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_take_outbound(
    gui: *mut ManifoldGui,
    out_buf: *mut c_char,
    out_cap: usize,
) -> usize {
    if gui.is_null() || out_buf.is_null() || out_cap < 2 {
        return 0;
    }
    let gui = unsafe { &mut *gui };
    let Some(line) = gui.pop_outbound() else {
        return 0;
    };
    let bytes = line.as_bytes();
    let copy_len = bytes.len().min(out_cap - 1);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf as *mut u8, copy_len);
        *out_buf.add(copy_len) = 0;
    }
    copy_len
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_gui_preferred_size(
    gui: *const ManifoldGui,
    out_width: *mut u32,
    out_height: *mut u32,
) -> bool {
    if gui.is_null() || out_width.is_null() || out_height.is_null() {
        return false;
    }
    let gui = unsafe { &*gui };
    let Some((w, h)) = gui.view().preferred_size() else {
        return false;
    };
    unsafe {
        *out_width = w;
        *out_height = h;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn ffi_bridge_emits_ready_and_renders_rgba() {
        let gui = manifold_gui_new(400, 240, 1.0);
        assert!(!gui.is_null());

        let mut buf = [0 as c_char; 512];
        let len = manifold_gui_take_outbound(gui, buf.as_mut_ptr(), buf.len());
        assert!(len > 0);
        let ready = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str().unwrap();
        assert!(ready.contains("editor-ready"), "got: {ready}");

        let state = CString::new(r#"{"kind":"theme","theme":"eurorack"}"#).unwrap();
        assert_eq!(manifold_gui_receive_line(gui, state.as_ptr()), 1);

        let mut rgba = vec![0u8; 400 * 240 * 4];
        assert!(manifold_gui_frame(
            gui,
            0.0,
            true,
            rgba.as_mut_ptr(),
            rgba.len()
        ));
        // Non-zero pixels rendered (Eurorack canvas fill is opaque)
        assert!(rgba.iter().any(|&b| b != 0));

        manifold_gui_free(gui);
    }
}
