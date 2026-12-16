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
