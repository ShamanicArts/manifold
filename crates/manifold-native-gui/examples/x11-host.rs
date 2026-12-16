//! Stand-in for a DAW on X11: open a parent window, attach the native editor
//! with `X11Editor::open` exactly as CLAP `gui.set_parent` / VST3 `attached`
//! do, read back what it drew, then drag a slider with X button/motion events
//! addressed to the editor window and print the protocol lines it emitted.
//!
//! `cargo run -p manifold-native-gui --example x11-host -- <device.json|package.json> <out.ppm>`
//! Run it against a private X server (e.g. weston --backend=headless --xwayland).

#[cfg(target_os = "linux")]
fn main() {
    use std::io::Write;
    use std::time::Duration;

    use manifold_native_gui::x11::X11Editor;
    use serde_json::{Value, json};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        ButtonPressEvent, ConnectionExt as _, CreateWindowAux, EventMask, ImageFormat,
        MotionNotifyEvent, WindowClass,
    };

    let arguments: Vec<String> = std::env::args().collect();
    let source: Value = serde_json::from_slice(&std::fs::read(&arguments[1]).unwrap()).unwrap();
    let device = if source["format"] == "manifold.package" {
        json!({"name": source["name"], "presentation": source["presentation"],
            "endpoints": source["state"]["endpoints"],
            "initialParameters": source["state"]["signal"]["initialParameters"]})
    } else {
        source
    };
    let controls: Vec<Value> = device["endpoints"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .map(|(index, e)| {
            json!({"id": 1_000_000 + index, "nodeId": e["nodeId"], "parameterId": e["id"],
                "min": e["min"], "max": e["max"], "discrete": e["discrete"], "normalized": 0.25})
        })
        .collect();

    let (connection, screen) = x11rb::connect(None).expect("X display");
    let root = connection.setup().roots[screen].root;
    let host = connection.generate_id().unwrap();
    connection
        .create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            host,
            root,
            0,
            0,
            800,
            600,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().background_pixel(0x00ff00ff),
        )
        .unwrap();
    connection.map_window(host).unwrap();
    connection.flush().unwrap();
    std::thread::sleep(Duration::from_millis(300));

    let (outbound, lines) = std::sync::mpsc::channel();
    let editor = X11Editor::open(host, 800, 600, outbound).expect("editor opens in host window");
    let document = json!({"controls": controls, "device": device});
    editor.send(&json!({"kind": "state", "document": document}).to_string());
    std::thread::sleep(Duration::from_millis(500));

    let child = connection
        .query_tree(host)
        .unwrap()
        .reply()
        .unwrap()
        .children[0];
    let image = connection
        .get_image(ImageFormat::Z_PIXMAP, host, 0, 0, 800, 600, !0)
        .unwrap()
        .reply()
        .unwrap();
    let mut file = std::fs::File::create(&arguments[2]).unwrap();
    write!(file, "P6\n800 600\n255\n").unwrap();
    for pixel in image.data.as_chunks::<4>().0 {
        file.write_all(&[pixel[2], pixel[1], pixel[0]]).unwrap();
    }
    let magenta = image
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[2] == 0xff && p[1] == 0 && p[0] == 0xff)
        .count();
    println!("editor window {child:#x} in host {host:#x}; host background visible in {magenta} px");

    // Drag across the first slider row (y from the face layout: first control row).
    let y: i16 = arguments.get(3).and_then(|v| v.parse().ok()).unwrap_or(118);
    let send_button = |press: bool, x: i16| {
        let event = ButtonPressEvent {
            response_type: if press { 4 } else { 5 },
            detail: 1,
            sequence: 0,
            time: 0,
            root,
            event: child,
            child: 0,
            root_x: x,
            root_y: y,
            event_x: x,
            event_y: y,
            state: Default::default(),
            same_screen: true,
        };
        connection
            .send_event(false, child, EventMask::NO_EVENT, event)
            .unwrap();
    };
    let send_motion = |x: i16| {
        let event = MotionNotifyEvent {
            response_type: 6,
            detail: Default::default(),
            sequence: 0,
            time: 0,
            root,
            event: child,
            child: 0,
            root_x: x,
            root_y: y,
            event_x: x,
            event_y: y,
            state: Default::default(),
            same_screen: true,
        };
        connection
            .send_event(false, child, EventMask::NO_EVENT, event)
            .unwrap();
    };
    send_motion(60);
    send_button(true, 60);
    connection.flush().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    send_motion(250);
    connection.flush().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    send_motion(330);
    send_button(false, 330);
    connection.flush().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    for line in lines.try_iter() {
        println!("editor -> host: {line}");
    }
    editor.stop();
    let remaining = connection
        .query_tree(host)
        .unwrap()
        .reply()
        .unwrap()
        .children
        .len();
    println!("after stop: {remaining} child windows remain in host");
}

#[cfg(not(target_os = "linux"))]
fn main() {}
