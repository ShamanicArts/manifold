//! Windows (`HWND`) zero-WebView presenter for CLAP and VST3 plug-ins.
//!
//! Creates a child Win32 window inside the host's parent `HWND`, drives
//! `ManifoldGui` (`PluginView` + CPU rasterizer) on the UI thread via
//! `WM_TIMER` + mouse/wheel messages, and blits BGRA32 pixels with
//! `StretchDIBits` — zero WebView2, zero Direct3D/OpenGL context conflicts.

use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use std::time::Instant;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, InvalidateRect,
    PAINTSTRUCT, SRCCOPY, StretchDIBits,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_OWNDC, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, IDC_ARROW, KillTimer, LoadCursorW, RegisterClassW, SetTimer,
    SetWindowLongPtrW, WHEEL_DELTA, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SIZE, WM_TIMER,
    WNDCLASSW, WS_CHILD, WS_CLIPSIBLINGS, WS_VISIBLE,
};

const MK_SHIFT: u32 = 0x0004;
const MK_CONTROL: u32 = 0x0008;
const WM_MOUSELEAVE: u32 = 0x02A3;

use crate::ffi::ManifoldGui;

const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 33;

fn wide_class_name() -> &'static [u16] {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    NAME.get_or_init(|| "ManifoldNativeGuiView\0".encode_utf16().collect())
}

fn ensure_window_class() -> Result<(), String> {
    static REGISTERED: OnceLock<Result<(), String>> = OnceLock::new();
    REGISTERED
        .get_or_init(|| unsafe {
            let hinstance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                style: CS_OWNDC,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: wide_class_name().as_ptr(),
            };
            if RegisterClassW(&class) == 0 {
                // Already registered by another plug-in instance in the same process is fine.
            }
            Ok(())
        })
        .clone()
}

struct WindowState {
    gui: ManifoldGui,
    rgba: Vec<u8>,
    bgra: Vec<u8>,
    width: u32,
    height: u32,
    start: Instant,
    tracking_leave: bool,
    outbound: VecDeque<String>,
    on_tick: Box<dyn Fn() + 'static>,
}

impl WindowState {
    fn resize(&mut self, width: u32, height: u32) {
        let w = width.clamp(320, 4096);
        let h = height.clamp(160, 2560);
        if w != self.width || h != self.height {
            self.width = w;
            self.height = h;
            let bytes = (w as usize) * (h as usize) * 4;
            self.rgba.resize(bytes, 0);
            self.bgra.resize(bytes, 0);
            self.gui.resize(w as usize, h as usize, 1.0);
        }
    }

    fn paint(&mut self, hwnd: HWND, force: bool) {
        let elapsed = self.start.elapsed().as_secs_f64();
        if self.gui.render_into(elapsed, force, &mut self.rgba) {
            for (dst, src) in self
                .bgra
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(self.rgba.as_chunks::<4>().0.iter())
            {
                *dst = [src[2], src[1], src[0], src[3]];
            }
            unsafe {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        while let Some(line) = self.gui.pop_outbound() {
            self.outbound.push_back(line);
        }
    }
}

fn pointer_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam & 0xFFFF) as i16 as f32;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as f32;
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

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WindowState;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state = unsafe { &mut *ptr };
    match msg {
        WM_SIZE => {
            let w = (lparam & 0xFFFF) as u32;
            let h = ((lparam >> 16) & 0xFFFF) as u32;
            if w > 0 && h > 0 {
                state.resize(w, h);
                state.paint(hwnd, true);
            }
            0
        }
        WM_TIMER => {
            if wparam == TIMER_ID {
                state.paint(hwnd, false);
                (state.on_tick)();
            }
            0
        }
        WM_MOUSEMOVE => {
            if !state.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe { TrackMouseEvent(&mut tme) };
                state.tracking_leave = true;
            }
            let (x, y) = pointer_xy(lparam);
            state.gui.pointer_move(x, y);
            state.paint(hwnd, false);
            0
        }
        WM_MOUSELEAVE => {
            state.tracking_leave = false;
            state.gui.pointer_gone();
            state.paint(hwnd, false);
            0
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            let button = match msg {
                WM_LBUTTONDOWN => 0,
                WM_RBUTTONDOWN => 1,
                _ => 2,
            };
            unsafe { SetCapture(hwnd) };
            let (x, y) = pointer_xy(lparam);
            state
                .gui
                .pointer_button(x, y, button, true, pointer_modifiers(wparam));
            state.paint(hwnd, true);
            0
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let button = match msg {
                WM_LBUTTONUP => 0,
                WM_RBUTTONUP => 1,
                _ => 2,
            };
            unsafe { ReleaseCapture() };
            let (x, y) = pointer_xy(lparam);
            state
                .gui
                .pointer_button(x, y, button, false, pointer_modifiers(wparam));
            state.paint(hwnd, true);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as i16) as f32 / WHEEL_DELTA as f32 * 24.0;
            state.gui.scroll(0.0, delta, pointer_modifiers(wparam));
            state.paint(hwnd, true);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            if !hdc.is_null() && !state.bgra.is_empty() {
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: state.width as i32,
                        // Negative height = top-down DIB matching egui row 0 at top.
                        biHeight: -(state.height as i32),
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
                        state.width as i32,
                        state.height as i32,
                        0,
                        0,
                        state.width as i32,
                        state.height as i32,
                        state.bgra.as_ptr().cast(),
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
        ensure_window_class()?;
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
        let bytes = (w as usize) * (h as usize) * 4;
        let mut gui = ManifoldGui::new(w as usize, h as usize, 1.0);
        let mut outbound = VecDeque::new();
        while let Some(line) = gui.pop_outbound() {
            outbound.push_back(line);
        }
        let state = Box::into_raw(Box::new(WindowState {
            gui,
            rgba: vec![0; bytes],
            bgra: vec![0; bytes],
            width: w,
            height: h,
            start: Instant::now(),
            tracking_leave: false,
            outbound,
            on_tick: Box::new(on_tick),
        }));
        let hinstance = unsafe { GetModuleHandleW(null()) };
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide_class_name().as_ptr(),
                null(),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                0,
                0,
                w as i32,
                h as i32,
                parent,
                null_mut(),
                hinstance,
                null(),
            )
        };
        if hwnd.is_null() {
            unsafe { drop(Box::from_raw(state)) };
            return Err("CreateWindowExW failed for ManifoldNativeGuiView".into());
        }
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);
            SetTimer(hwnd, TIMER_ID, TIMER_MS, None);
            (*state).paint(hwnd, true);
        }
        Ok(Self { hwnd, state })
    }

    pub fn send(&mut self, line: &str) -> bool {
        if self.state.is_null() {
            return false;
        }
        let state = unsafe { &mut *self.state };
        let inbound = state.gui.receive_line(line);
        if !matches!(inbound, crate::view::Inbound::Ignored) {
            state.paint(self.hwnd, false);
        }
        true
    }

    pub fn poll(&self) -> Vec<String> {
        if self.state.is_null() {
            return Vec::new();
        }
        let state = unsafe { &mut *self.state };
        while let Some(line) = state.gui.pop_outbound() {
            state.outbound.push_back(line);
        }
        state.outbound.drain(..).collect()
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
    }
}

impl Drop for Win32Editor {
    fn drop(&mut self) {
        self.teardown();
    }
}
