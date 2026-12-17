//! macOS Cocoa (`NSView`) zero-WebView presenter for CLAP and VST3 plug-ins.
//!
//! Attaches a flipped child `NSView` inside the host's parent `NSView` and
//! paints `PluginView` RGBA8 frames via CoreGraphics. Speaks the exact same
//! `send`/`poll`/`stop` surface as `manifold_editor::NativeView`.

use std::ffi::{CStr, CString, c_char, c_void};

type TickFn = extern "C" fn(*mut c_void);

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
    fn manifold_macos_view_close(handle: *mut c_void);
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
