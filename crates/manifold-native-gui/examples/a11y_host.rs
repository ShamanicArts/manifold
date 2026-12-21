//! Real OS accessibility verification host for `manifold-native-gui`.
//!
//! Creates a real host window on Linux (X11), Windows (`HWND`), or macOS
//! (`NSWindow` + `NSView`), embeds the zero-WebView native plug-in editor with
//! a representative Manifold device face, and prints every outbound host
//! protocol line (`editor-ready`, `gesture-begin`, `parameter`, `gesture-end`)
//! to stdout so external OS screen-reader / accessibility clients (AT-SPI2 on
//! Linux, UI Automation on Windows, NSAccessibility on macOS) can query the
//! live tree and invoke real actions end-to-end.

use serde_json::json;

const SLOT: u64 = 2_000_001;

fn sample_state_line() -> String {
    json!({"kind": "state", "document": {
        "controls": [
            {"id": SLOT, "nodeId": 4, "parameterId": 0, "min": 0.0, "max": 2.0,
             "discrete": false, "normalized": 0.25},
            {"id": SLOT + 1, "nodeId": 4, "parameterId": 1, "min": 20.0, "max": 20000.0,
             "discrete": false, "normalized": 0.5},
            {"id": SLOT + 2, "nodeId": 5, "parameterId": 0, "min": 0.0, "max": 1.0,
             "discrete": true, "normalized": 0.0},
            {"id": SLOT + 3, "nodeId": 5, "parameterId": 1, "min": 0.0, "max": 2.0,
             "discrete": true, "normalized": 0.0},
            {"id": SLOT + 4, "nodeId": 5, "parameterId": 2, "min": 0.0, "max": 2.0,
             "discrete": true, "normalized": 0.0},
            {"id": SLOT + 5, "nodeId": 6, "parameterId": 0, "min": 40.0, "max": 240.0,
             "discrete": true, "normalized": 0.4},
            {"id": SLOT + 6, "nodeId": 6, "parameterId": 1, "min": 0.001, "max": 2.0,
             "discrete": false, "normalized": 0.1},
            {"id": SLOT + 7, "nodeId": 6, "parameterId": 2, "min": 0.001, "max": 2.0,
             "discrete": false, "normalized": 0.2},
            {"id": SLOT + 8, "nodeId": 6, "parameterId": 3, "min": 0.0, "max": 1.0,
             "discrete": false, "normalized": 0.65},
            {"id": SLOT + 9, "nodeId": 6, "parameterId": 4, "min": 0.005, "max": 4.0,
             "discrete": false, "normalized": 0.15},
            {"id": SLOT + 10, "nodeId": 7, "parameterId": 0, "min": 20.0, "max": 20000.0,
             "discrete": false, "normalized": 0.3},
            {"id": SLOT + 11, "nodeId": 7, "parameterId": 1, "min": -18.0, "max": 18.0,
             "discrete": false, "normalized": 0.5},
            {"id": SLOT + 12, "nodeId": 8, "parameterId": 0, "min": 0.0, "max": 1.0,
             "discrete": false, "normalized": 0.5},
            {"id": SLOT + 13, "nodeId": 8, "parameterId": 1, "min": 0.0, "max": 1.0,
             "discrete": false, "normalized": 0.5},
            {"id": SLOT + 14, "nodeId": 9, "parameterId": 0, "min": 0.0, "max": 1.0,
             "discrete": true, "normalized": 0.0},
            {"id": SLOT + 15, "nodeId": 9, "parameterId": 1, "min": 0.0, "max": 1.0,
             "discrete": true, "normalized": 0.0}
        ],
        "device": {
            "name": "Manifold A11y Host",
            "presets": [
                {"name": "Init", "values": {}},
                {"name": "Warm Tape", "values": {}}
            ],
            "presentation": {"view": [
                {"id": "tabs", "type": "tabs", "label": "Pages", "defaultTab": "tone", "tabs": [
                    {"id": "tone", "label": "Tone", "children": [
                        {"id": "grp_tone", "type": "group", "label": "Tone Controls", "children": [
                            {"id": "drive", "type": "parameter", "label": "Drive", "path": "/fx/drive",
                             "hint": "Saturation amount"},
                            {"id": "cutoff", "type": "parameter", "label": "Cutoff", "path": "/fx/cutoff",
                             "widget": "knob", "scale": "log", "unit": "Hz"},
                            {"id": "sync", "type": "parameter", "label": "Host Sync", "path": "/fx/sync",
                             "widget": "toggle"},
                            {"id": "topo", "type": "parameter", "label": "Topology", "path": "/fx/topo",
                             "widget": "segmented", "choices": ["Ladder", "Diode", "SEM"]},
                            {"id": "mode", "type": "parameter", "label": "Mode", "path": "/fx/mode",
                             "choices": ["Soft", "Hard", "Fold"]}
                        ]}
                    ]},
                    {"id": "rich", "label": "Rich", "children": [
                        {"id": "bpm", "type": "parameter", "label": "Tempo", "path": "/rich/bpm",
                         "widget": "numberbox", "unit": "BPM"},
                        {"id": "env", "type": "adsr", "label": "Amp Env",
                         "attackPath": "/rich/a", "decayPath": "/rich/d",
                         "sustainPath": "/rich/s", "releasePath": "/rich/r"},
                        {"id": "eq", "type": "eq", "label": "Master EQ", "bands": [
                            {"label": "1", "freqPath": "/rich/eq_f", "gainPath": "/rich/eq_g", "type": "bell"}
                        ]},
                        {"id": "xy", "type": "xypad", "label": "Morph",
                         "xPath": "/rich/x", "yPath": "/rich/y"},
                        {"id": "seq", "type": "step-grid", "label": "Drum Seq", "steps": 4,
                         "rows": ["KD"], "stepPaths": ["/rich/st0", "/rich/st1"]},
                        {"id": "chords", "type": "chord-pads", "label": "Chords",
                         "root": "C", "scale": "natural-minor", "chordSet": "dub-9ths", "octave": 3}
                    ]}
                ]}
            ]},
            "endpoints": [
                {"path": "/fx/drive", "nodeId": 4, "id": 0, "min": 0, "max": 2, "default": 0.5},
                {"path": "/fx/cutoff", "nodeId": 4, "id": 1, "min": 20, "max": 20000, "default": 1200},
                {"path": "/fx/sync", "nodeId": 5, "id": 0, "min": 0, "max": 1, "default": 0},
                {"path": "/fx/topo", "nodeId": 5, "id": 1, "min": 0, "max": 2, "default": 0},
                {"path": "/fx/mode", "nodeId": 5, "id": 2, "min": 0, "max": 2, "default": 0},
                {"path": "/rich/bpm", "nodeId": 6, "id": 0, "min": 40, "max": 240, "default": 120},
                {"path": "/rich/a", "nodeId": 6, "id": 1, "min": 0.001, "max": 2.0, "default": 0.02},
                {"path": "/rich/d", "nodeId": 6, "id": 2, "min": 0.001, "max": 2.0, "default": 0.25},
                {"path": "/rich/s", "nodeId": 6, "id": 3, "min": 0.0, "max": 1.0, "default": 0.65},
                {"path": "/rich/r", "nodeId": 6, "id": 4, "min": 0.005, "max": 4.0, "default": 0.6},
                {"path": "/rich/eq_f", "nodeId": 7, "id": 0, "min": 20, "max": 20000, "default": 200},
                {"path": "/rich/eq_g", "nodeId": 7, "id": 1, "min": -18, "max": 18, "default": 0},
                {"path": "/rich/x", "nodeId": 8, "id": 0, "min": 0, "max": 1, "default": 0.5},
                {"path": "/rich/y", "nodeId": 8, "id": 1, "min": 0, "max": 1, "default": 0.5},
                {"path": "/rich/st0", "nodeId": 9, "id": 0, "min": 0, "max": 1, "default": 0},
                {"path": "/rich/st1", "nodeId": 9, "id": 1, "min": 0, "max": 1, "default": 0}
            ],
            "initialParameters": []
        }
    }})
    .to_string()
}

#[cfg(target_os = "linux")]
fn main() {
    use std::io::Write;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use manifold_native_gui::x11::X11Editor;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt as _, CreateWindowAux, WindowClass};

    let duration_secs: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);

    let (conn, screen_num) = x11rb::connect(None).expect("connect X11 display");
    let screen = &conn.setup().roots[screen_num];
    let parent = conn.generate_id().expect("xid");
    // Place parent at a non-zero screen offset (120, 90) so screen-relative
    // AT-SPI2 coordinate translation is genuinely exercised.
    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        parent,
        screen.root,
        120,
        90,
        760,
        520,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().background_pixel(screen.black_pixel),
    )
    .expect("create parent window")
    .check()
    .expect("parent window check");
    conn.map_window(parent).expect("map parent");
    conn.flush().expect("flush parent");

    let (tx, rx) = mpsc::channel();
    let editor = X11Editor::open(parent, 760, 520, tx).expect("open X11Editor");
    assert!(editor.send(&sample_state_line()));
    assert!(editor.send(r#"{"kind":"show"}"#));
    println!(
        "HOST_READY pid={} parent=0x{:x}",
        std::process::id(),
        parent
    );
    let _ = std::io::stdout().flush();

    let deadline = Instant::now() + Duration::from_secs(duration_secs);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => {
                println!("OUTBOUND {line}");
                let _ = std::io::stdout().flush();
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    editor.stop();
    let _ = conn.destroy_window(parent);
    let _ = conn.flush();
}

#[cfg(target_os = "windows")]
fn main() {
    use std::io::Write;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};

    use manifold_native_gui::win32::Win32Editor;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, IDC_ARROW, LoadCursorW,
        MSG, PM_REMOVE, PeekMessageW, RegisterClassW, SW_SHOW, ShowWindow, TranslateMessage,
        WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    unsafe extern "system" fn host_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    let duration_secs: u64 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);

    let class_name: Vec<u16> = "ManifoldA11yHostParent\0".encode_utf16().collect();
    let title: Vec<u16> = "Manifold A11y Host Parent\0".encode_utf16().collect();
    let hinst = unsafe { GetModuleHandleW(null()) };
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(host_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: null_mut(),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: class_name.as_ptr(),
    };
    unsafe { RegisterClassW(&wc) };

    let parent = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            120,
            90,
            780,
            560,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        )
    };
    assert!(!parent.is_null(), "CreateWindowExW failed");
    unsafe { ShowWindow(parent, SW_SHOW) };

    let mut editor =
        unsafe { Win32Editor::open(parent as usize, 760, 520, || {}) }.expect("open Win32Editor");
    assert!(editor.send(&sample_state_line()));
    assert!(editor.send(r#"{"kind":"show"}"#));
    println!(
        "HOST_READY pid={} parent={} child={}",
        std::process::id(),
        parent as usize,
        editor.hwnd()
    );
    let _ = std::io::stdout().flush();

    let deadline = Instant::now() + Duration::from_secs(duration_secs);
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while Instant::now() < deadline {
        unsafe {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        for line in editor.poll() {
            println!("OUTBOUND {line}");
            let _ = std::io::stdout().flush();
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    editor.stop();
    unsafe { DestroyWindow(parent) };
}

#[cfg(target_os = "macos")]
fn main() {
    let code = manifold_native_gui::macos::run_a11y_selftest(&sample_state_line());
    assert_eq!(code, 0, "macOS NSAccessibility live self-test failed");
    println!("MACOS_A11Y_SELFTEST_PASSED");
}
