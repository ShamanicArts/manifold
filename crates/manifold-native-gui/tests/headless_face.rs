//! The native face renders a real host `state` document to pixels and turns a
//! pointer drag into one host gesture, without any window or WebView.

use egui::{Event, Modifiers, PointerButton, Pos2};
use manifold_native_gui::PluginView;
use serde_json::{Value, json};

const SLOT: u64 = 1_000_001;

fn state(normalized: f64) -> String {
    json!({"kind": "state", "document": {
        "controls": [
            {"id": SLOT, "nodeId": 4, "parameterId": 0, "min": 0.0, "max": 2.0,
             "discrete": false, "normalized": normalized},
            {"id": SLOT + 1, "nodeId": 5, "parameterId": 0, "min": 0.0, "max": 3.0,
             "discrete": true, "normalized": 0.0}
        ],
        "device": {
            "name": "Native Face",
            "presentation": {"view": [
                {"id": "drive", "type": "parameter", "label": "Drive", "path": "/fx/drive",
                 "group": "Tone", "style": {"accent": "#38bdf8"}},
                {"id": "mode", "type": "parameter", "label": "Mode", "path": "/fx/mode",
                 "group": "Tone", "choices": ["Soft", "Hard", "Fold", "Clip"]}
            ]},
            "endpoints": [
                {"path": "/fx/drive", "nodeId": 4, "id": 0, "min": 0, "max": 2, "default": 1},
                {"path": "/fx/mode", "nodeId": 5, "id": 0, "min": 0, "max": 3, "default": 0}
            ],
            "initialParameters": []
        }
    }})
    .to_string()
}

fn lines(view: &mut PluginView) -> Vec<Value> {
    view.take_outbound()
        .iter()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn renders_pixels_and_a_drag_is_one_host_gesture() {
    let mut view = PluginView::new(800, 600);
    assert_eq!(lines(&mut view)[0]["kind"], "editor-ready");
    view.receive_line(&state(0.25));
    view.frame(0.0);

    // Something other than the cleared background was painted, including
    // the slider's accent colour.
    let background = [11, 17, 27, 255];
    let painted = view.rgba().filter(|pixel| *pixel != background).count();
    assert!(painted > 10_000, "only {painted} painted pixels");
    let accent = view
        .rgba()
        .filter(|[r, g, b, _]| *r < 90 && *g > 150 && *b > 200)
        .count();
    assert!(accent > 100, "slider fill missing ({accent} accent pixels)");

    let slider = view
        .control_geometry()
        .iter()
        .find(|control| control["path"] == "/fx/drive")
        .expect("drive slider drawn")["rect"]
        .clone();
    let rect: Vec<f32> = serde_json::from_value(slider).unwrap();
    let y = rect[1] + rect[3] / 2.0;
    let at = |fraction: f32| Pos2::new(rect[0] + rect[2] * fraction, y);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    view.push_event(Event::PointerMoved(at(0.2)));
    view.push_event(button(at(0.2), true));
    view.frame(0.1);
    view.push_event(Event::PointerMoved(at(0.6)));
    view.frame(0.2);
    view.push_event(Event::PointerMoved(at(0.9)));
    view.push_event(button(at(0.9), false));
    view.frame(0.3);
    view.frame(0.4);

    let sent = lines(&mut view);
    let kinds: Vec<&str> = sent.iter().map(|l| l["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds.first(), Some(&"gesture-begin"));
    assert_eq!(kinds.last(), Some(&"gesture-end"));
    assert_eq!(kinds.iter().filter(|k| **k == "gesture-begin").count(), 1);
    assert_eq!(kinds.iter().filter(|k| **k == "gesture-end").count(), 1);
    assert!(
        sent.iter()
            .all(|line| line["id"] == SLOT && line["version"] == 1)
    );
    let values: Vec<f64> = sent
        .iter()
        .filter_map(|line| line["value"].as_f64())
        .collect();
    assert!(
        values.windows(2).all(|pair| pair[1] >= pair[0]),
        "{values:?}"
    );
    let last = *values.last().unwrap();
    assert!((0.8..=1.0).contains(&last), "dragged to {last}");

    // The host's accepted value comes back as the next state and is drawn.
    view.receive_line(&state(last));
    view.frame(0.5);
    assert!(lines(&mut view).is_empty());
}

#[test]
fn theme_protocol_switches_native_canvas_between_dark_eurorack_and_daylight_lab() {
    let rich_state = json!({"kind": "state", "document": {
        "controls": [
            {"id": SLOT, "nodeId": 4, "parameterId": 0, "min": 20.0, "max": 20000.0,
             "discrete": false, "normalized": 0.42},
            {"id": SLOT + 1, "nodeId": 4, "parameterId": 1, "min": 0.0, "max": 1.0,
             "discrete": false, "normalized": 0.65},
            {"id": SLOT + 2, "nodeId": 5, "parameterId": 0, "min": 0.0, "max": 2.0,
             "discrete": true, "normalized": 0.5},
            {"id": SLOT + 3, "nodeId": 5, "parameterId": 1, "min": 0.0, "max": 1.0,
             "discrete": true, "normalized": 1.0}
        ],
        "device": {
            "name": "Manifold Native Synth",
            "presets": [
                {"name": "Buchla Glass Hall", "values": {}},
                {"name": "Acid Fold Echo", "values": {}}
            ],
            "presentation": {"view": [
                {"id": "cut", "type": "parameter", "label": "Cutoff", "path": "/flt/cutoff",
                 "group": "Filter", "style": {"accent": "#38bdf8"}},
                {"id": "res", "type": "parameter", "label": "Resonance", "path": "/flt/res",
                 "group": "Filter", "style": {"accent": "#22d3ee"}},
                {"id": "mode", "type": "parameter", "label": "Topology", "path": "/flt/mode",
                 "group": "Filter", "widget": "segmented", "choices": ["Ladder", "Diode", "SEM"]},
                {"id": "sync", "type": "parameter", "label": "Host Sync", "path": "/lfo/sync",
                 "group": "Modulation", "widget": "toggle"}
            ]},
            "endpoints": [
                {"path": "/flt/cutoff", "nodeId": 4, "id": 0, "min": 20, "max": 20000, "default": 1800},
                {"path": "/flt/res", "nodeId": 4, "id": 1, "min": 0, "max": 1, "default": 0.35},
                {"path": "/flt/mode", "nodeId": 5, "id": 0, "min": 0, "max": 2, "default": 0},
                {"path": "/lfo/sync", "nodeId": 5, "id": 1, "min": 0, "max": 1, "default": 0}
            ],
            "initialParameters": []
        }
    }})
    .to_string();

    let mut view = PluginView::new(560, 340);
    view.receive_line(&rich_state);

    let mut avg_luma = Vec::new();
    for (idx, theme) in ["manifold-slate", "eurorack", "daylight-lab", "phosphor"]
        .iter()
        .enumerate()
    {
        view.receive_line(&json!({"kind": "theme", "theme": theme}).to_string());
        view.frame(idx as f64 * 0.1);
        view.frame(idx as f64 * 0.1 + 0.016);
        let pixels: Vec<[u8; 4]> = view.rgba().collect();
        let mean_r = pixels.iter().map(|p| f64::from(p[0])).sum::<f64>() / pixels.len() as f64;
        avg_luma.push((*theme, mean_r));

        if let Ok(dir) = std::env::var("MANIFOLD_DUMP_NATIVE_PPM_DIR") {
            let _ = std::fs::create_dir_all(&dir);
            let (w, h) = view.size();
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            for p in &pixels {
                ppm.extend_from_slice(&p[..3]);
            }
            let _ = std::fs::write(format!("{dir}/native-{theme}.ppm"), ppm);
        }
    }

    // Daylight Lab must be dramatically brighter than dark themes (Slate, Eurorack, Phosphor).
    let slate = avg_luma[0].1;
    let daylight = avg_luma[2].1;
    let phosphor = avg_luma[3].1;
    assert!(
        daylight > slate + 120.0 && daylight > phosphor + 150.0,
        "expected Daylight Lab canvas much brighter than dark themes: {avg_luma:?}"
    );
}

#[test]
fn accesskit_exposes_sliders_and_accepts_set_value() {
    use egui::accesskit::{Action, ActionData, ActionRequest, Role};

    let mut view = PluginView::new(800, 600);
    let _ = lines(&mut view);
    view.receive_line(&state(0.25));
    let frame = view.frame(0.0);

    let update = frame
        .accesskit_update
        .expect("expected PluginView::frame() to emit an AccessKit TreeUpdate");

    let (drive_id, drive_node) = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Slider && node.label() == Some("Drive"))
        .expect("expected an AccessKit Role::Slider node labeled 'Drive'");
    assert_eq!(drive_node.min_numeric_value(), Some(0.0));
    assert_eq!(drive_node.max_numeric_value(), Some(2.0));
    assert!(
        (drive_node.numeric_value().unwrap_or(-1.0) - 0.5).abs() < 1e-3,
        "expected initial Drive value 0.5, got {:?}",
        drive_node.numeric_value()
    );
    assert!(drive_node.supports_action(Action::SetValue));
    assert!(drive_node.supports_action(Action::Increment));

    // Dispatch a screen-reader SetValue action directly into PluginView and verify
    // it emits a real host parameter gesture for Drive (1.5 / 2.0 = 0.75 normalized).
    view.handle_accesskit_action(ActionRequest {
        action: Action::SetValue,
        target_tree: egui::accesskit::TreeId::ROOT,
        target_node: *drive_id,
        data: Some(ActionData::NumericValue(1.5)),
    });
    let _ = view.frame(0.05);
    let out = lines(&mut view);
    let set_msg = out
        .iter()
        .find(|msg| msg["kind"] == "parameter-set" || msg["kind"] == "parameter")
        .expect("expected AccessKit SetValue to emit a host parameter gesture");
    let norm = set_msg["normalized"]
        .as_f64()
        .or_else(|| set_msg["value"].as_f64())
        .expect("expected numeric parameter payload");
    assert!(
        (norm - 0.75).abs() < 0.05,
        "expected normalized ~0.75 from SetValue(1.5), got {set_msg:?}"
    );
}
