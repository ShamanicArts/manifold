//! Windows top-level strictly non-resizable `680x420` Win32 GDI presenter.
//!
//! Zero WebView2, zero Direct3D/OpenGL required. Blits CPU `Raster` pixels via
//! `StretchDIBits` into a `WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX`
//! window (strictly no `WS_THICKFRAME` / `WS_MAXIMIZEBOX`).

use std::ptr::{null, null_mut};
use std::time::Instant;

use manifold_native_gui::egui::{
    Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, TouchPhase, Vec2,
};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, InvalidateRect,
    PAINTSTRUCT, SRCCOPY, StretchDIBits,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT,
    VK_MENU, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, IDC_ARROW, KillTimer,
    LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SW_SHOW, SetTimer, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, WHEEL_DELTA, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_KEYUP,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};

use crate::ui::{InstallerApp, WINDOW_HEIGHT, WINDOW_WIDTH};

const TIMER_ID: usize = 1;
const TIMER_MS: u32 = 25;

struct WinState {
    app: InstallerApp,
    start: Instant,
    events: Vec<Event>,
    bgra: Vec<u8>,
}

pub fn run(app: InstallerApp) -> Result<(), String> {
    let hinstance = unsafe { GetModuleHandleW(null()) };
    let class_name: Vec<u16> = "ManifoldInstallerWindow\0".encode_utf16().collect();
    let title_w: Vec<u16> = app
        .window_title()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: null_mut(),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class_name.as_ptr(),
    };
    unsafe {
        RegisterClassW(&wc);
    }

    // Strictly non-resizable fixed window style (no WS_THICKFRAME, no WS_MAXIMIZEBOX)
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: WINDOW_WIDTH as i32,
        bottom: WINDOW_HEIGHT as i32,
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
        app,
        start: Instant::now(),
        events: Vec::new(),
        bgra: vec![0u8; (WINDOW_WIDTH * WINDOW_HEIGHT * 4) as usize],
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
        drop(Box::from_raw(state_ptr));
    }

    Ok(())
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut WinState;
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
        WM_MOUSEMOVE => {
            let (x, y) = unpack_xy(lparam);
            state.events.push(Event::PointerMoved(Pos2::new(x, y)));
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP => {
            let (x, y) = unpack_xy(lparam);
            let button = if msg == WM_LBUTTONDOWN || msg == WM_LBUTTONUP {
                PointerButton::Primary
            } else {
                PointerButton::Secondary
            };
            let pressed = msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN;
            state.events.push(Event::PointerButton {
                pos: Pos2::new(x, y),
                button,
                pressed,
                modifiers: current_modifiers(),
            });
            unsafe { InvalidateRect(hwnd, null(), 0) };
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
            if let Some(key) = vk_to_egui_key(wparam as u16) {
                state.events.push(Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: current_modifiers(),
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
            state.app.step_frame(evs, elapsed);
            state.bgra.clear();
            for px in state.app.raster.rgba() {
                state.bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }

            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: WINDOW_WIDTH as i32,
                    biHeight: -(WINDOW_HEIGHT as i32), // top-down DIB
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
                    WINDOW_WIDTH as i32,
                    WINDOW_HEIGHT as i32,
                    0,
                    0,
                    WINDOW_WIDTH as i32,
                    WINDOW_HEIGHT as i32,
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
        _ => None,
    }
}
