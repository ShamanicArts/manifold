//! macOS Cocoa (`NSView`) zero-WebView presenter for CLAP and VST3 plug-ins.
//!
//! Attaches a flipped child `NSView` inside the host's parent `NSView`,
//! paints `PluginView` RGBA8 frames via CoreGraphics, and exposes native
//! NSAccessibility / VoiceOver trees via `accesskit_macos::SubclassingAdapter`.
//! Speaks the exact same `send`/`poll`/`stop` surface as `manifold_editor::NativeView`.

use std::ffi::{CStr, CString, c_char, c_void};

use egui::accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};

use crate::ffi::ManifoldGui;

type TickFn = extern "C" fn(*mut c_void);
type ActionCallbackFn = extern "C" fn(*mut c_void);

unsafe extern "C" {
    fn manifold_macos_view_open(
        parent_nsview: *mut c_void,
        width: u32,
        height: u32,
        tick_fn: TickFn,
        tick_ctx: *mut c_void,
    ) -> *mut c_void;
    fn manifold_macos_view_send(handle: *mut c_void, line: *const c_char) -> bool;
    fn manifold_macos_view_poll_one(
        handle: *mut c_void,
        out_buf: *mut c_char,
        out_cap: usize,
    ) -> usize;
    fn manifold_macos_view_set_focus(handle: *mut c_void, focused: bool);
    fn manifold_macos_view_handle_host_key(
        handle: *mut c_void,
        key_code: u32,
        unicode_ch: u32,
        pressed: bool,
        modifiers: u32,
    ) -> bool;
    fn manifold_macos_view_close(handle: *mut c_void);
    fn manifold_macos_run_a11y_selftest(state_json: *const c_char) -> std::ffi::c_int;
}

/// Run the live Cocoa + `accesskit_macos::SubclassingAdapter` self-test inside
/// an embedded `NSView` hosted in an `NSWindow`, returning `0` on pass.
pub fn run_a11y_selftest(state_json: &str) -> i32 {
    let Ok(cstate) = CString::new(state_json) else {
        return 1;
    };
    unsafe { manifold_macos_run_a11y_selftest(cstate.as_ptr()) }
}

struct MacosActivationHandler {
    gui: *mut ManifoldGui,
}

impl ActivationHandler for MacosActivationHandler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        if self.gui.is_null() {
            return None;
        }
        let gui = unsafe { &mut *self.gui };
        if let Some(tree) = gui.clone_last_accesskit_update() {
            return Some(tree);
        }
        let (w, h) = gui.view().size();
        let mut scratch = vec![0u8; w.saturating_mul(h).saturating_mul(4)];
        let _ = gui.render_into(0.0, true, &mut scratch);
        gui.clone_last_accesskit_update()
    }
}

struct MacosActionHandler {
    gui: *mut ManifoldGui,
    on_action: ActionCallbackFn,
    on_action_ctx: *mut c_void,
}

impl ActionHandler for MacosActionHandler {
    fn do_action(&mut self, request: ActionRequest) {
        if !self.gui.is_null() {
            unsafe { &mut *self.gui }.handle_accesskit_action(request);
            (self.on_action)(self.on_action_ctx);
        }
    }
}

/// Opaque bridge owned by `ManifoldEmbeddedNSView` and torn down before
/// `removeFromSuperview` / `dealloc`.
pub struct MacosA11y {
    adapter: accesskit_macos::SubclassingAdapter,
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_macos_a11y_attach(
    nsview: *mut c_void,
    gui: *mut ManifoldGui,
    on_action: ActionCallbackFn,
    on_action_ctx: *mut c_void,
) -> *mut MacosA11y {
    if nsview.is_null() || gui.is_null() {
        return std::ptr::null_mut();
    }
    let adapter = unsafe {
        accesskit_macos::SubclassingAdapter::new(
            nsview,
            MacosActivationHandler { gui },
            MacosActionHandler {
                gui,
                on_action,
                on_action_ctx,
            },
        )
    };
    Box::into_raw(Box::new(MacosA11y { adapter }))
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_macos_a11y_update(a11y: *mut MacosA11y, gui: *mut ManifoldGui) {
    if a11y.is_null() || gui.is_null() {
        return;
    }
    // Clone the latest TreeUpdate and drop the `gui` reference BEFORE calling
    // into `accesskit_macos` or raising Cocoa notifications, preventing any
    // re-entrant `&mut ManifoldGui` aliasing UB.
    let update = {
        let gui_ref = unsafe { &*gui };
        gui_ref.clone_last_accesskit_update()
    };
    let Some(update) = update else {
        return;
    };
    let queued = {
        let a11y_ref = unsafe { &mut *a11y };
        a11y_ref.adapter.update_if_active(|| update)
    };
    if let Some(events) = queued {
        events.raise();
    }
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_macos_a11y_set_focus(a11y: *mut MacosA11y, focused: bool) {
    if a11y.is_null() {
        return;
    }
    let queued = {
        let a11y_ref = unsafe { &mut *a11y };
        a11y_ref.adapter.update_view_focus_state(focused)
    };
    if let Some(events) = queued {
        events.raise();
    }
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_macos_a11y_detach(a11y: *mut MacosA11y) {
    if !a11y.is_null() {
        unsafe { drop(Box::from_raw(a11y)) };
    }
}

struct TickState {
    cb: Box<dyn Fn() + 'static>,
}

extern "C" fn trampoline(ctx: *mut c_void) {
    if !ctx.is_null() {
        let state = unsafe { &*(ctx as *const TickState) };
        (state.cb)();
    }
}

/// Embedded zero-WebView macOS `NSView` editor session.
pub struct MacosEditor {
    handle: *mut c_void,
    tick_state: *mut TickState,
}

// Host Cocoa APIs run on the main thread; EditorLink holds the session behind
// a Mutex across CLAP/VST3 entry points just like `manifold_editor::NativeView`.
unsafe impl Send for MacosEditor {}

impl MacosEditor {
    /// Embed a zero-WebView egui face inside `parent_nsview`.
    ///
    /// # Safety
    /// Must be called on the macOS main thread with a live `NSView *`.
    pub unsafe fn open(
        parent_nsview: usize,
        width: u32,
        height: u32,
        on_tick: impl Fn() + 'static,
    ) -> Result<Self, String> {
        if parent_nsview == 0 {
            return Err("null parent NSView".into());
        }
        let tick_state = Box::into_raw(Box::new(TickState {
            cb: Box::new(on_tick),
        }));
        let handle = unsafe {
            manifold_macos_view_open(
                parent_nsview as *mut c_void,
                width,
                height,
                trampoline,
                tick_state as *mut c_void,
            )
        };
        if handle.is_null() {
            unsafe { drop(Box::from_raw(tick_state)) };
            return Err("failed to create ManifoldEmbeddedNSView".into());
        }
        Ok(Self { handle, tick_state })
    }

    pub fn view_ptr(&self) -> *mut c_void {
        self.handle
    }

    pub fn set_focus(&self, focused: bool) {
        if !self.handle.is_null() {
            unsafe { manifold_macos_view_set_focus(self.handle, focused) };
        }
    }

    pub fn handle_host_key(
        &self,
        key_code: u32,
        text: Option<char>,
        pressed: bool,
        modifier_bits: u32,
    ) -> bool {
        if self.handle.is_null() {
            return false;
        }
        let unicode_ch = text.map_or(0u32, u32::from);
        unsafe {
            manifold_macos_view_handle_host_key(
                self.handle,
                key_code,
                unicode_ch,
                pressed,
                modifier_bits,
            )
        }
    }

    pub fn send(&mut self, line: &str) -> bool {
        let Ok(cstr) = CString::new(line) else {
            return false;
        };
        unsafe { manifold_macos_view_send(self.handle, cstr.as_ptr()) }
    }

    pub fn poll(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut buf = [0 as c_char; 4096];
        loop {
            let len =
                unsafe { manifold_macos_view_poll_one(self.handle, buf.as_mut_ptr(), buf.len()) };
            if len == 0 {
                break;
            }
            if let Ok(text) = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str() {
                out.push(text.to_owned());
            }
        }
        out
    }

    pub fn stop(mut self) {
        if !self.handle.is_null() {
            unsafe { manifold_macos_view_close(self.handle) };
            self.handle = std::ptr::null_mut();
        }
        if !self.tick_state.is_null() {
            unsafe { drop(Box::from_raw(self.tick_state)) };
            self.tick_state = std::ptr::null_mut();
        }
    }
}

impl Drop for MacosEditor {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { manifold_macos_view_close(self.handle) };
            self.handle = std::ptr::null_mut();
        }
        if !self.tick_state.is_null() {
            unsafe { drop(Box::from_raw(self.tick_state)) };
            self.tick_state = std::ptr::null_mut();
        }
    }
}
