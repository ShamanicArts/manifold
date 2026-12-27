//! Windows (`HWND`) zero-WebView presenter for CLAP and VST3 plug-ins.
//!
//! Creates a child Win32 window inside the host's parent `HWND`, drives
//! `ManifoldGui` (`PluginView` + CPU rasterizer) on the UI thread via
//! `WM_TIMER`, mouse/wheel/keyboard/focus messages, exposes native Windows
//! UI Automation via `accesskit_windows::Adapter`, and blits BGRA32 pixels
//! with `StretchDIBits` — zero WebView2, zero Direct3D/OpenGL context conflicts.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use egui::Key;
use egui::accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use windows_sys::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, InvalidateRect,
    PAINTSTRUCT, SRCCOPY, StretchDIBits,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleHandleExW, GetModuleHandleW,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT,
    TrackMouseEvent, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT,
    VK_MENU, VK_NEXT, VK_OEM_1, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_OWNDC, CreateWindowExW, DLGC_WANTALLKEYS, DLGC_WANTARROWS, DLGC_WANTTAB, DefWindowProcW,
    DestroyWindow, GWLP_USERDATA, GetClientRect, GetWindowLongPtrW, IDC_ARROW, KillTimer,
    LoadCursorW, PostMessageW, RegisterClassW, SetTimer, SetWindowLongPtrW, UnregisterClassW,
    WHEEL_DELTA, WM_APP, WM_CHAR, WM_GETDLGCODE, WM_GETOBJECT, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETFOCUS, WM_SIZE, WM_TIMER, WNDCLASSW, WS_CHILD,
    WS_CLIPSIBLINGS, WS_TABSTOP, WS_VISIBLE,
};

const MK_SHIFT: u32 = 0x0004;
const MK_CONTROL: u32 = 0x0008;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_APP_ACCESSKIT_ACTION: u32 = WM_APP + 1;

use crate::ffi::ManifoldGui;

const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 33;

/// Window class registered for this loaded plug-in DLL, shared by every
/// `Win32Editor` created from this module and unregistered when the last one
/// closes.
struct RegisteredWindowClass {
    name: Vec<u16>,
    hmodule: HMODULE,
}

struct WindowClassState {
    ref_count: usize,
    name: Vec<u16>,
    /// Stored as `usize` so `Mutex<Option<WindowClassState>>` is `Send + Sync`
    /// (`HMODULE` is `*mut c_void` in `windows-sys 0.61`).
    hmodule: usize,
}

static WINDOW_CLASS_STATE: Mutex<Option<WindowClassState>> = Mutex::new(None);

fn this_module_handle() -> HMODULE {
    let mut hmodule: HMODULE = null_mut();
    let ok = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            wnd_proc as *const () as *const u16,
            &mut hmodule,
        )
    };
    if ok != 0 && !hmodule.is_null() {
        hmodule
    } else {
        unsafe { GetModuleHandleW(null()) }
    }
}

fn acquire_window_class() -> Result<RegisteredWindowClass, String> {
    let mut guard = WINDOW_CLASS_STATE
        .lock()
        .map_err(|_| "window class state lock poisoned".to_string())?;
    if let Some(state) = guard.as_mut()
        && state.ref_count > 0
    {
        state.ref_count += 1;
        return Ok(RegisteredWindowClass {
            name: state.name.clone(),
            hmodule: state.hmodule as HMODULE,
        });
    }

    let hmodule = this_module_handle();
    let name: Vec<u16> = format!("ManifoldNativeGuiView_{:016x}\0", hmodule as usize)
        .encode_utf16()
        .collect();
    let class = WNDCLASSW {
        style: CS_OWNDC,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hmodule,
        hIcon: null_mut(),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: name.as_ptr(),
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err(format!(
            "RegisterClassW failed for ManifoldNativeGuiView_{:016x}",
            hmodule as usize
        ));
    }
    *guard = Some(WindowClassState {
        ref_count: 1,
        name: name.clone(),
        hmodule: hmodule as usize,
    });
    Ok(RegisteredWindowClass { name, hmodule })
}

fn release_window_class(class: RegisteredWindowClass) {
    let Ok(mut guard) = WINDOW_CLASS_STATE.lock() else {
        return;
    };
    let Some(state) = guard.as_mut() else {
        return;
    };
    if state.hmodule != class.hmodule as usize || state.name != class.name {
        return;
    }
    if state.ref_count > 1 {
        state.ref_count -= 1;
        return;
    }
    unsafe {
        UnregisterClassW(state.name.as_ptr(), state.hmodule as HMODULE);
    }
    *guard = None;
}

fn window_dpi_scale(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi >= 48 {
        (dpi as f32 / 96.0).clamp(0.5, 4.0)
    } else {
        1.0
    }
}

struct WinActionHandler {
    hwnd: usize,
    pending: Arc<Mutex<VecDeque<ActionRequest>>>,
}

impl ActionHandler for WinActionHandler {
    fn do_action(&mut self, request: ActionRequest) {
        if let Ok(mut queue) = self.pending.lock() {
            queue.push_back(request);
        }
        unsafe {
            PostMessageW(self.hwnd as HWND, WM_APP_ACCESSKIT_ACTION, 0, 0);
        }
    }
}

struct WinViewState {
    gui: ManifoldGui,
    rgba: Vec<u8>,
    bgra: Vec<u8>,
    width: u32,
    height: u32,
    scale: f32,
    start: Instant,
    tracking_leave: bool,
    outbound: VecDeque<String>,
}

/// Shared window state owned by `Win32Editor`.
///
/// Every mutable field uses tightly-scoped interior mutability (`RefCell` /
/// `Mutex`) so re-entrant Win32 calls (`SetFocus`, `WM_GETOBJECT`,
/// `QueuedEvents::raise()`, `DefWindowProcW`) NEVER alias an active `&mut`.
struct WindowState {
    view: RefCell<WinViewState>,
    adapter: RefCell<accesskit_windows::Adapter>,
    pending_actions: Arc<Mutex<VecDeque<ActionRequest>>>,
    on_tick: Box<dyn Fn() + 'static>,
}

struct WinActivation<'a> {
    state: &'a WindowState,
}

impl ActivationHandler for WinActivation<'_> {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let Ok(mut view) = self.state.view.try_borrow_mut() else {
            return None;
        };
        if let Some(tree) = view.gui.clone_last_accesskit_update() {
            return Some(tree);
        }
        let elapsed = view.start.elapsed().as_secs_f64();
        let mut scratch = std::mem::take(&mut view.rgba);
        let painted = view.gui.render_into(elapsed, true, &mut scratch);
        view.rgba = scratch;
        if painted {
            while let Some(line) = view.gui.pop_outbound() {
                view.outbound.push_back(line);
            }
        }
        view.gui.clone_last_accesskit_update()
    }
}

impl WinViewState {
    fn resize(&mut self, width: u32, height: u32, scale: f32) {
        let w = width.clamp(320, 4096);
        let h = height.clamp(160, 2560);
        let s = scale.clamp(0.5, 4.0);
        if w != self.width || h != self.height || (s - self.scale).abs() > 1e-3 {
            self.width = w;
            self.height = h;
            self.scale = s;
            let bytes = (w as usize) * (h as usize) * 4;
            self.rgba.resize(bytes, 0);
            self.bgra.resize(bytes, 0);
            self.gui.resize(w as usize, h as usize, s);
        }
    }

    fn render_frame(&mut self, force: bool) -> (bool, Option<TreeUpdate>) {
        let elapsed = self.start.elapsed().as_secs_f64();
        let mut rgba = std::mem::take(&mut self.rgba);
        let painted = self.gui.render_into(elapsed, force, &mut rgba);
        self.rgba = rgba;
        let tree_update = if painted {
            for (dst, src) in self
                .bgra
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(self.rgba.as_chunks::<4>().0.iter())
            {
                *dst = [src[2], src[1], src[0], src[3]];
            }
            self.gui.clone_last_accesskit_update()
        } else {
            None
        };
        while let Some(line) = self.gui.pop_outbound() {
            self.outbound.push_back(line);
        }
        (painted, tree_update)
    }
}

/// Paint a frame (if needed), push any AccessKit tree update to UIA, and raise
/// queued UIA events ONLY AFTER all `RefCell` borrows are dropped.
fn paint_and_sync(state: &WindowState, hwnd: HWND, force: bool) {
    let (painted, tree_update) = {
        let Ok(mut view) = state.view.try_borrow_mut() else {
            return;
        };
        view.render_frame(force)
    };
    if let Some(update) = tree_update {
        let queued = state
            .adapter
            .try_borrow_mut()
            .ok()
            .and_then(|mut a| a.update_if_active(|| update));
        if let Some(events) = queued {
            events.raise();
        }
    }
    if painted {
        unsafe {
            InvalidateRect(hwnd, null(), 0);
        }
    }
}

fn pointer_xy(lparam: LPARAM, scale: f32) -> (f32, f32) {
    let inv = 1.0 / scale.max(0.5);
    let x = (lparam & 0xFFFF) as i16 as f32 * inv;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as f32 * inv;
    (x, y)
}

fn pointer_modifiers(wparam: WPARAM) -> u32 {
    let mut bits = 0u32;
    if (wparam as u32) & MK_SHIFT != 0 {
        bits |= 1;
    }
    if (wparam as u32) & MK_CONTROL != 0 {
        bits |= 2;
    }
    bits
}

fn key_modifiers() -> u32 {
    let mut bits = 0u32;
    unsafe {
        if (GetKeyState(i32::from(VK_SHIFT)) as u16) & 0x8000 != 0 {
            bits |= 1;
        }
        if (GetKeyState(i32::from(VK_CONTROL)) as u16) & 0x8000 != 0 {
            bits |= 2;
        }
        if (GetKeyState(i32::from(VK_MENU)) as u16) & 0x8000 != 0 {
            bits |= 4;
        }
    }
    bits
}

fn translate_vk(vk: u16) -> Option<Key> {
    match vk {
        x if x == VK_TAB => Some(Key::Tab),
        x if x == VK_RETURN => Some(Key::Enter),
        x if x == VK_SPACE => Some(Key::Space),
        x if x == VK_ESCAPE => Some(Key::Escape),
        x if x == VK_BACK => Some(Key::Backspace),
        x if x == VK_DELETE => Some(Key::Delete),
        x if x == VK_LEFT => Some(Key::ArrowLeft),
        x if x == VK_RIGHT => Some(Key::ArrowRight),
        x if x == VK_UP => Some(Key::ArrowUp),
        x if x == VK_DOWN => Some(Key::ArrowDown),
        x if x == VK_HOME => Some(Key::Home),
        x if x == VK_END => Some(Key::End),
        x if x == VK_PRIOR => Some(Key::PageUp),
        x if x == VK_NEXT => Some(Key::PageDown),
        x if x == VK_OEM_1 => Some(Key::Semicolon),
        0x41..=0x5A => crate::ffi::decode_key_code(u32::from(vk)),
        0x30..=0x39 => crate::ffi::decode_key_code(u32::from(vk)),
        _ => None,
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state = unsafe { &*ptr };
    match msg {
        WM_GETOBJECT => {
            let result = {
                let Ok(mut adapter) = state.adapter.try_borrow_mut() else {
                    return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
                };
                let mut activation = WinActivation { state };
                adapter
                    .handle_wm_getobject(
                        accesskit_windows::WPARAM(wparam),
                        accesskit_windows::LPARAM(lparam),
                        &mut activation,
                    )
                    .map(Into::<accesskit_windows::LRESULT>::into)
            };
            if let Some(res) = result {
                res.0
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_GETDLGCODE => (DLGC_WANTARROWS | DLGC_WANTTAB | DLGC_WANTALLKEYS) as LRESULT,
        WM_SETFOCUS | WM_KILLFOCUS => {
            let focused = msg == WM_SETFOCUS;
            if let Ok(mut view) = state.view.try_borrow_mut() {
                view.gui.set_focused(focused);
            }
            paint_and_sync(state, hwnd, true);
            let queued = state
                .adapter
                .try_borrow_mut()
                .ok()
                .and_then(|mut a| a.update_window_focus_state(focused));
            if let Some(events) = queued {
                events.raise();
            }
            0
        }
        WM_APP_ACCESSKIT_ACTION => {
            let drained: Vec<ActionRequest> = state
                .pending_actions
                .lock()
                .map(|mut q| q.drain(..).collect())
                .unwrap_or_default();
            if !drained.is_empty() {
                let wants_focus = drained
                    .iter()
                    .any(|req| req.action == egui::accesskit::Action::Focus);
                if wants_focus && unsafe { GetFocus() } != hwnd {
                    // Move real Win32 keyboard focus into the embedded child HWND
                    // outside any RefCell borrow so screen-reader focus actions work
                    // seamlessly inside DAW wrapper windows.
                    unsafe { SetFocus(hwnd) };
                }
                if let Ok(mut view) = state.view.try_borrow_mut() {
                    for req in drained {
                        view.gui.handle_accesskit_action(req);
                    }
                }
                paint_and_sync(state, hwnd, true);
                (state.on_tick)();
            }
            0
        }
        WM_SIZE => {
            let w = (lparam & 0xFFFF) as u32;
            let h = ((lparam >> 16) & 0xFFFF) as u32;
            if w > 0 && h > 0 {
                let scale = window_dpi_scale(hwnd);
                if let Ok(mut view) = state.view.try_borrow_mut() {
                    view.resize(w, h, scale);
                }
                paint_and_sync(state, hwnd, true);
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_ID {
                paint_and_sync(state, hwnd, false);
                (state.on_tick)();
            }
            0
        }
        WM_KEYDOWN | WM_KEYUP => {
            let pressed = msg == WM_KEYDOWN;
            let repeat = pressed && ((lparam >> 30) & 1) != 0;
            if let Some(key) = translate_vk((wparam & 0xFFFF) as u16) {
                let mods = key_modifiers();
                if let Ok(mut view) = state.view.try_borrow_mut() {
                    view.gui.key_event(key, pressed, repeat, mods);
                }
                paint_and_sync(state, hwnd, true);
                (state.on_tick)();
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CHAR => {
            let ch = (wparam & 0xFFFF) as u32;
            if (0x20..0x7F).contains(&ch)
                && let Some(c) = char::from_u32(ch)
            {
                if let Ok(mut view) = state.view.try_borrow_mut() {
                    view.gui.text_event(&c.to_string());
                }
                paint_and_sync(state, hwnd, true);
                return 0;
            }
            0
        }
        WM_MOUSEMOVE => {
            let need_track = state
                .view
                .try_borrow_mut()
                .map(|mut v| {
                    let prev = v.tracking_leave;
                    v.tracking_leave = true;
                    let (x, y) = pointer_xy(lparam, v.scale);
                    v.gui.pointer_move(x, y);
                    !prev
                })
                .unwrap_or(false);
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe { TrackMouseEvent(&mut tme) };
            }
            paint_and_sync(state, hwnd, false);
            0
        }
        WM_MOUSELEAVE => {
            if let Ok(mut view) = state.view.try_borrow_mut() {
                view.tracking_leave = false;
                view.gui.pointer_gone();
            }
            paint_and_sync(state, hwnd, false);
            0
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            let button = match msg {
                WM_LBUTTONDOWN => 0,
                WM_RBUTTONDOWN => 1,
                _ => 2,
            };
            // Call SetFocus / SetCapture OUTSIDE any RefCell borrow to stay re-entrancy-safe.
            unsafe {
                SetFocus(hwnd);
                SetCapture(hwnd);
            }
            if let Ok(mut view) = state.view.try_borrow_mut() {
                let (x, y) = pointer_xy(lparam, view.scale);
                view.gui
                    .pointer_button(x, y, button, true, pointer_modifiers(wparam));
            }
            paint_and_sync(state, hwnd, true);
            (state.on_tick)();
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let button = match msg {
                WM_LBUTTONUP => 0,
                WM_RBUTTONUP => 1,
                _ => 2,
            };
            unsafe { ReleaseCapture() };
            if let Ok(mut view) = state.view.try_borrow_mut() {
                let (x, y) = pointer_xy(lparam, view.scale);
                view.gui
                    .pointer_button(x, y, button, false, pointer_modifiers(wparam));
            }
            paint_and_sync(state, hwnd, true);
            (state.on_tick)();
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as i16) as f32 / WHEEL_DELTA as f32 * 24.0;
            if let Ok(mut view) = state.view.try_borrow_mut() {
                view.gui.scroll(0.0, delta, pointer_modifiers(wparam));
            }
            paint_and_sync(state, hwnd, true);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if !hdc.is_null()
                && let Ok(view) = state.view.try_borrow()
                && !view.bgra.is_empty()
            {
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: view.width as i32,
                        // Negative height = top-down DIB matching egui row 0 at top.
                        biHeight: -(view.height as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        biSizeImage: 0,
                        biXPelsPerMeter: 0,
                        biYPelsPerMeter: 0,
                        biClrUsed: 0,
                        biClrImportant: 0,
                    },
                    bmiColors: [unsafe { std::mem::zeroed() }],
                };
                unsafe {
                    StretchDIBits(
                        hdc,
                        0,
                        0,
                        view.width as i32,
                        view.height as i32,
                        0,
                        0,
                        view.width as i32,
                        view.height as i32,
                        view.bgra.as_ptr().cast(),
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                }
            }
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Embedded zero-WebView Windows `HWND` editor session.
pub struct Win32Editor {
    hwnd: HWND,
    state: *mut WindowState,
    class: Option<RegisteredWindowClass>,
}

unsafe impl Send for Win32Editor {}

impl Win32Editor {
    /// Embed a zero-WebView egui face inside `parent_hwnd`.
    ///
    /// # Safety
    /// Must be called on the UI thread with a live Win32 `HWND`.
    pub unsafe fn open(
        parent_hwnd: usize,
        width: u32,
        height: u32,
        on_tick: impl Fn() + 'static,
    ) -> Result<Self, String> {
        if parent_hwnd == 0 {
            return Err("null parent HWND".into());
        }
        let class = acquire_window_class()?;
        let parent = parent_hwnd as HWND;
        let mut rect: RECT = unsafe { std::mem::zeroed() };
        let (w, h) = if unsafe { GetClientRect(parent, &mut rect) } != 0
            && rect.right > rect.left
            && rect.bottom > rect.top
        {
            (
                (rect.right - rect.left) as u32,
                (rect.bottom - rect.top) as u32,
            )
        } else {
            (width.max(320), height.max(160))
        };
        let w = w.clamp(320, 4096);
        let h = h.clamp(160, 2560);
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.name.as_ptr(),
                null(),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_TABSTOP,
                0,
                0,
                w as i32,
                h as i32,
                parent,
                null_mut(),
                class.hmodule,
                null(),
            )
        };
        if hwnd.is_null() {
            release_window_class(class);
            return Err("CreateWindowExW failed for ManifoldNativeGuiView".into());
        }
        let scale = window_dpi_scale(hwnd);
        let bytes = (w as usize) * (h as usize) * 4;
        let mut gui = ManifoldGui::new(w as usize, h as usize, scale);
        gui.set_focused(false);
        let mut outbound = VecDeque::new();
        while let Some(line) = gui.pop_outbound() {
            outbound.push_back(line);
        }
        let pending_actions = Arc::new(Mutex::new(VecDeque::new()));
        let adapter = accesskit_windows::Adapter::new(
            accesskit_windows::HWND(hwnd as _),
            false,
            WinActionHandler {
                hwnd: hwnd as usize,
                pending: Arc::clone(&pending_actions),
            },
        );
        let state = Box::into_raw(Box::new(WindowState {
            view: RefCell::new(WinViewState {
                gui,
                rgba: vec![0; bytes],
                bgra: vec![0; bytes],
                width: w,
                height: h,
                scale,
                start: Instant::now(),
                tracking_leave: false,
                outbound,
            }),
            adapter: RefCell::new(adapter),
            pending_actions,
            on_tick: Box::new(on_tick),
        }));
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
            SetTimer(hwnd, TIMER_ID, TIMER_MS, None);
            paint_and_sync(&*state, hwnd, true);
        }
        Ok(Self {
            hwnd,
            state,
            class: Some(class),
        })
    }

    pub fn hwnd(&self) -> usize {
        self.hwnd as usize
    }

    /// Forward host view focus changes (e.g. VST3 `IPlugView::onFocus`) to the
    /// embedded Win32 child `HWND` so keyboard navigation works without needing
    /// an extra mouse click inside the plug-in frame.
    pub fn set_focus(&self, focused: bool) {
        if focused && !self.hwnd.is_null() && unsafe { GetFocus() } != self.hwnd {
            unsafe { SetFocus(self.hwnd) };
        }
    }

    /// Handle a key event forwarded by a host wrapper (such as VST3
    /// `IPlugView::onKeyDown` / `onKeyUp` in Ableton Live) before the DAW
    /// consumes keys like `Tab` or arrows as global shortcuts.
    ///
    /// Returns `true` when the key was consumed by the native editor.
    /// The caller should invoke its host tick right after releasing any outer
    /// session lock so outbound parameter gestures flush immediately.
    pub fn handle_host_key(
        &self,
        key_code: u32,
        text: Option<char>,
        pressed: bool,
        modifier_bits: u32,
    ) -> bool {
        if self.state.is_null() || self.hwnd.is_null() {
            return false;
        }
        // Merge live Win32 modifier state because some VST3 hosts (e.g. Ableton Live)
        // pass `modifiers = 0` on `IPlugView::onKeyDown` even while Shift is held.
        let mods = modifier_bits | key_modifiers();
        // Leave Alt chords (e.g. Alt+F4, host menus) to Windows / the DAW.
        if mods & 4 != 0 {
            return false;
        }
        let has_cmd = mods & (2 | 8) != 0;
        let is_nav_key = matches!(key_code, 1..=14) && !has_cmd;
        let state = unsafe { &*self.state };
        let wants_text = state
            .view
            .try_borrow()
            .map(|v| v.gui.wants_keyboard_input())
            .unwrap_or(false);
        if !is_nav_key && !wants_text {
            return false;
        }
        if pressed && unsafe { GetFocus() } != self.hwnd {
            unsafe { SetFocus(self.hwnd) };
        }
        let mut delivered = false;
        if let Ok(mut view) = state.view.try_borrow_mut() {
            if pressed && !view.gui.is_focused() {
                view.gui.set_focused(true);
            }
            if let Some(key) = crate::ffi::decode_key_code(key_code) {
                view.gui.key_event(key, pressed, false, mods);
                delivered = true;
            }
            if pressed
                && wants_text
                && !has_cmd
                && let Some(ch) = text
                && !ch.is_control()
            {
                view.gui.text_event(&ch.to_string());
                delivered = true;
            }
        }
        if delivered {
            paint_and_sync(state, self.hwnd, true);
        }
        delivered
    }

    pub fn send(&mut self, line: &str) -> bool {
        if self.state.is_null() {
            return false;
        }
        let state = unsafe { &*self.state };
        let redraw = state
            .view
            .try_borrow_mut()
            .map(|mut v| !matches!(v.gui.receive_line(line), crate::view::Inbound::Ignored))
            .unwrap_or(false);
        if redraw {
            paint_and_sync(state, self.hwnd, false);
        }
        true
    }

    pub fn poll(&self) -> Vec<String> {
        if self.state.is_null() {
            return Vec::new();
        }
        let state = unsafe { &*self.state };
        let Ok(mut view) = state.view.try_borrow_mut() else {
            return Vec::new();
        };
        while let Some(line) = view.gui.pop_outbound() {
            view.outbound.push_back(line);
        }
        view.outbound.drain(..).collect()
    }

    pub fn stop(mut self) {
        self.teardown();
    }

    fn teardown(&mut self) {
        if !self.hwnd.is_null() {
            unsafe {
                KillTimer(self.hwnd, TIMER_ID);
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                DestroyWindow(self.hwnd);
            }
            self.hwnd = null_mut();
        }
        if !self.state.is_null() {
            unsafe { drop(Box::from_raw(self.state)) };
            self.state = null_mut();
        }
        if let Some(class) = self.class.take() {
            release_window_class(class);
        }
    }
}

impl Drop for Win32Editor {
    fn drop(&mut self) {
        self.teardown();
    }
}
