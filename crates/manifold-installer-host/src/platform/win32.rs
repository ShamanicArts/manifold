//! Windows top-level zero-WebView Win32 GDI presenter for [`NativeHostRunner`].
//!
//! Uses a unique per-invocation window class name unregistered on exit so
//! multiple distinct [`NativeInstallerApp`] types can safely run sequentially
//! in the same process. Supports pointer capture and native `Ctrl+V` clipboard paste.

use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use manifold_native_gui::egui::{
    Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, TouchPhase, Vec2,
};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, InvalidateRect,
    PAINTSTRUCT, SRCCOPY, StretchDIBits,
};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_HOME, VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, IDC_ARROW, KillTimer,
    LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SW_SHOW, SetTimer, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, UnregisterClassW, WHEEL_DELTA, WM_CAPTURECHANGED, WM_CHAR,
    WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};

use crate::host::{NativeHostRunner, NativeInstallerApp};

const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 25;
const CF_UNICODETEXT: u32 = 13;
static CLASS_SEQ: AtomicU64 = AtomicU64::new(1);

struct ClassRegGuard {
    class_name: Vec<u16>,
    hinstance: HINSTANCE,
}

impl Drop for ClassRegGuard {
    fn drop(&mut self) {
        unsafe {
            UnregisterClassW(self.class_name.as_ptr(), self.hinstance);
        }
    }
}

struct WinState<A: NativeInstallerApp> {
    runner: NativeHostRunner<A>,
    start: Instant,
    events: Vec<Event>,
    bgra: Vec<u8>,
    last_pos: Pos2,
    left_down: bool,
    right_down: bool,
}

pub fn run<A: NativeInstallerApp>(runner: NativeHostRunner<A>) -> Result<(), String> {
    let cfg = runner.window_config().clone();
    let hinstance = unsafe { GetModuleHandleW(null()) };
    let seq = CLASS_SEQ.fetch_add(1, Ordering::Relaxed);
    let class_str = format!("ManifoldInstallerHost_{}_{}\0", std::process::id(), seq);
    let class_name: Vec<u16> = class_str.encode_utf16().collect();
    let title_w: Vec<u16> = cfg.title.encode_utf16().chain(std::iter::once(0)).collect();

    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(wnd_proc::<A>),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: null_mut(),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class_name.as_ptr(),
    };
    let atom = unsafe { RegisterClassW(&wc) };
    if atom == 0 {
        return Err("Win32 RegisterClassW failed".into());
    }
    let _class_guard = ClassRegGuard {
        class_name: class_name.clone(),
        hinstance,
    };

    let mut style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    if cfg.resizable {
        style |= WS_THICKFRAME | WS_MAXIMIZEBOX;
    }
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: cfg.width as i32,
        bottom: cfg.height as i32,
    };
    unsafe {
        AdjustWindowRectEx(&mut rect, style, 0, 0);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title_w.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        )
    };
    if hwnd.is_null() {
        return Err("Win32 CreateWindowExW failed".into());
    }

    let state = Box::new(WinState {
        runner,
        start: Instant::now(),
        events: Vec::new(),
        bgra: Vec::with_capacity((cfg.width * cfg.height * 4) as usize),
        last_pos: Pos2::ZERO,
        left_down: false,
        right_down: false,
    });
    let state_ptr = Box::into_raw(state);

    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        ShowWindow(hwnd, SW_SHOW);
        SetTimer(hwnd, TIMER_ID, TIMER_MS, None);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        KillTimer(hwnd, TIMER_ID);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let mut boxed = Box::from_raw(state_ptr);
        boxed.runner.on_close();
    }

    Ok(())
}

unsafe extern "system" fn wnd_proc<A: NativeInstallerApp>(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WinState<A>;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state = unsafe { &mut *ptr };

    match msg {
        WM_CLOSE => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        WM_SIZE => {
            let w = (lparam & 0xffff) as u32;
            let h = ((lparam >> 16) & 0xffff) as u32;
            if w > 0 && h > 0 {
                state.runner.resize(w, h);
            }
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = unpack_xy(lparam);
            let pos = Pos2::new(x, y);
            state.last_pos = pos;
            state.events.push(Event::PointerMoved(pos));
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP => {
            let (x, y) = unpack_xy(lparam);
            let pos = Pos2::new(x, y);
            state.last_pos = pos;
            let is_left = msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP;
            let button = if is_left {
                PointerButton::Primary
            } else {
                PointerButton::Secondary
            };
            let pressed = msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN;
            if is_left {
                state.left_down = pressed;
            } else {
                state.right_down = pressed;
            }
            unsafe {
                if pressed {
                    SetCapture(hwnd);
                } else if !state.left_down && !state.right_down {
                    ReleaseCapture();
                }
            }
            state.events.push(Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: current_modifiers(),
            });
            unsafe { InvalidateRect(hwnd, null(), 0) };
            0
        }
        WM_CAPTURECHANGED => {
            let mods = current_modifiers();
            if state.left_down {
                state.left_down = false;
                state.events.push(Event::PointerButton {
                    pos: state.last_pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: mods,
                });
            }
            if state.right_down {
                state.right_down = false;
                state.events.push(Event::PointerButton {
                    pos: state.last_pos,
                    button: PointerButton::Secondary,
                    pressed: false,
                    modifiers: mods,
                });
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as i16) as f32 / WHEEL_DELTA as f32;
            state.events.push(Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                delta: Vec2::new(0.0, delta * 2.5),
                phase: TouchPhase::Move,
                modifiers: current_modifiers(),
            });
            0
        }
        WM_KEYDOWN | WM_KEYUP => {
            let pressed = msg == WM_KEYDOWN;
            let vk = wparam as u16;
            let mods = current_modifiers();
            if pressed && mods.ctrl && !mods.alt && vk == 0x56 {
                if let Some(text) = read_win32_clipboard(hwnd) {
                    state.events.push(Event::Paste(text));
                }
                return 0;
            }
            if let Some(key) = vk_to_egui_key(vk) {
                state.events.push(Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: mods,
                });
            }
            0
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam as u32)
                && !ch.is_control()
            {
                state.events.push(Event::Text(ch.to_string()));
            }
            0
        }
        WM_TIMER => {
            unsafe { InvalidateRect(hwnd, null(), 0) };
            0
        }
        WM_PAINT => {
            let elapsed = state.start.elapsed().as_secs_f64();
            let evs = std::mem::take(&mut state.events);
            state.runner.step_frame(evs, elapsed);
            let w = state.runner.width() as i32;
            let h = state.runner.height() as i32;
            state.bgra.clear();
            for px in state.runner.rgba() {
                state.bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }

            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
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
                    w,
                    h,
                    0,
                    0,
                    w,
                    h,
                    state.bgra.as_ptr().cast(),
                    &bmi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
                EndPaint(hwnd, &ps);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn read_win32_clipboard(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd) == 0 {
            return None;
        }
        let mut out = None;
        let handle = GetClipboardData(CF_UNICODETEXT);
        if !handle.is_null() {
            let ptr = GlobalLock(handle) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while len < 65_536 && *ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(ptr, len);
                let text = String::from_utf16_lossy(slice);
                if !text.is_empty() {
                    out = Some(text);
                }
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        out
    }
}

fn unpack_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam & 0xffff) as i16 as f32;
    let y = ((lparam >> 16) & 0xffff) as i16 as f32;
    (x, y)
}

fn current_modifiers() -> Modifiers {
    unsafe {
        let shift = (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
        let ctrl = (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
        let alt = (GetKeyState(VK_MENU as i32) as u16 & 0x8000) != 0;
        Modifiers {
            alt,
            ctrl,
            shift,
            mac_cmd: false,
            command: ctrl,
        }
    }
}

fn vk_to_egui_key(vk: u16) -> Option<Key> {
    match vk {
        x if x == VK_BACK => Some(Key::Backspace),
        x if x == VK_TAB => Some(Key::Tab),
        x if x == VK_RETURN => Some(Key::Enter),
        x if x == VK_ESCAPE => Some(Key::Escape),
        x if x == VK_DELETE => Some(Key::Delete),
        x if x == VK_LEFT => Some(Key::ArrowLeft),
        x if x == VK_UP => Some(Key::ArrowUp),
        x if x == VK_RIGHT => Some(Key::ArrowRight),
        x if x == VK_DOWN => Some(Key::ArrowDown),
        x if x == VK_HOME => Some(Key::Home),
        x if x == VK_END => Some(Key::End),
        x if x == VK_SPACE => Some(Key::Space),
        0x31 => Some(Key::Num1),
        0x32 => Some(Key::Num2),
        0x33 => Some(Key::Num3),
        0x34 => Some(Key::Num4),
        0x41 => Some(Key::A),
        0x43 => Some(Key::C),
        0x50 => Some(Key::P),
        0x56 => Some(Key::V),
        0x58 => Some(Key::X),
        _ => None,
    }
}
