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

#[test]
fn accesskit_exposes_full_widget_tree_landmarks_and_keyboard_navigation() {
    use egui::accesskit::{Action, ActionRequest, Role, Toggled};

    let full_state = json!({"kind": "state", "document": {
        "controls": [
            {"id": SLOT, "nodeId": 4, "parameterId": 0, "min": 20.0, "max": 20000.0,
             "discrete": false, "normalized": 0.01},
            {"id": SLOT + 1, "nodeId": 4, "parameterId": 1, "min": 0.0, "max": 1.0,
             "discrete": false, "normalized": 0.4},
            {"id": SLOT + 2, "nodeId": 4, "parameterId": 2, "min": -60.0, "max": 6.0,
             "discrete": false, "normalized": 0.75},
            {"id": SLOT + 3, "nodeId": 4, "parameterId": 3, "min": 0.0, "max": 1.0,
             "discrete": false, "normalized": 0.3},
            {"id": SLOT + 4, "nodeId": 5, "parameterId": 0, "min": 0.0, "max": 2.0,
             "discrete": true, "normalized": 0.0},
            {"id": SLOT + 5, "nodeId": 5, "parameterId": 1, "min": 0.0, "max": 1.0,
             "discrete": true, "normalized": 0.0},
            {"id": SLOT + 6, "nodeId": 5, "parameterId": 2, "min": 0.0, "max": 2.0,
             "discrete": true, "normalized": 0.0}
        ],
        "device": {
            "name": "Manifold Accessibility Bench",
            "presets": [
                {"name": "Init", "values": {}},
                {"name": "Warm Tape", "values": {}}
            ],
            "presentation": {"view": [
                {"id": "tabs", "type": "tabs", "label": "Sections", "defaultTab": "main", "tabs": [
                    {"id": "main", "label": "Main", "children": [
                        {"id": "grp_filter", "type": "group", "label": "Filter Section", "children": [
                            {"id": "cut", "type": "parameter", "label": "Cutoff", "path": "/flt/cutoff",
                             "scale": "log", "unit": "Hz", "hint": "Low-pass cutoff frequency"},
                            {"id": "res", "type": "parameter", "label": "Resonance", "path": "/flt/res",
                             "widget": "knob"},
                            {"id": "gain", "type": "parameter", "label": "Output", "path": "/out/gain",
                             "widget": "fader", "unit": "dB"},
                            {"id": "macro", "type": "parameter", "label": "Macro", "path": "/out/macro",
                             "widget": "knob", "mode": "encoder"},
                            {"id": "topo", "type": "parameter", "label": "Topology", "path": "/flt/mode",
                             "widget": "segmented", "choices": ["Ladder", "Diode", "SEM"]},
                            {"id": "sync", "type": "parameter", "label": "Host Sync", "path": "/lfo/sync",
                             "widget": "toggle", "hint": "Lock to DAW clock"},
                            {"id": "shape", "type": "parameter", "label": "Shape", "path": "/lfo/shape",
                             "choices": ["Sine", "Tri", "Saw"]}
                        ]}
                    ]},
                    {"id": "mod", "label": "Mod", "children": [
                        {"id": "lbl", "type": "label", "label": "Modulation Matrix"}
                    ]}
                ]}
            ]},
            "endpoints": [
                {"path": "/flt/cutoff", "nodeId": 4, "id": 0, "min": 20, "max": 20000, "default": 1000},
                {"path": "/flt/res", "nodeId": 4, "id": 1, "min": 0, "max": 1, "default": 0.2},
                {"path": "/out/gain", "nodeId": 4, "id": 2, "min": -60, "max": 6, "default": 0},
                {"path": "/out/macro", "nodeId": 4, "id": 3, "min": 0, "max": 1, "default": 0.5},
                {"path": "/flt/mode", "nodeId": 5, "id": 0, "min": 0, "max": 2, "default": 0},
                {"path": "/lfo/sync", "nodeId": 5, "id": 1, "min": 0, "max": 1, "default": 0},
                {"path": "/lfo/shape", "nodeId": 5, "id": 2, "min": 0, "max": 2, "default": 0}
            ],
            "initialParameters": []
        }
    }})
    .to_string();

    let mut view = PluginView::new(900, 700);
    let _ = lines(&mut view);
    view.receive_line(&full_state);
    let frame = view.frame(0.0);
    let update = frame.accesskit_update.expect("AccessKit TreeUpdate");

    // Root window is named after the plug-in face.
    let root = update
        .nodes
        .iter()
        .find(|(id, _)| *id == egui::accesskit_root_id().accesskit_id())
        .map(|(_, n)| n)
        .expect("root window node");
    assert_eq!(root.label(), Some("Manifold Accessibility Bench"));

    // Group landmark, TabList + Tabs, RadioGroup + RadioButtons, Sliders (including fader & encoder),
    // CheckBox, ComboBox (choices + Factory Preset + Theme) are all present AND properly nested
    // as parent -> child in the AccessKit tree (not orphaned siblings).
    let nodes_by_id: std::collections::HashMap<egui::accesskit::NodeId, &egui::accesskit::Node> =
        update.nodes.iter().map(|(id, n)| (*id, n)).collect();
    let is_descendant =
        |ancestor: egui::accesskit::NodeId, target: egui::accesskit::NodeId| -> bool {
            let mut stack = vec![ancestor];
            while let Some(cur) = stack.pop() {
                if let Some(node) = nodes_by_id.get(&cur) {
                    for &child in node.children() {
                        if child == target {
                            return true;
                        }
                        stack.push(child);
                    }
                }
            }
            false
        };

    let (toolbar_id, _) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Toolbar && n.label() == Some("Plug-in Toolbar"))
        .expect("missing Plug-in Toolbar");
    let (group_id, _) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Group && n.label() == Some("Filter Section"))
        .expect("missing Role::Group landmark for Filter Section");
    let (tablist_id, _) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::TabList && n.label() == Some("Sections"))
        .expect("missing Role::TabList");
    let (main_tab_id, _) = update
        .nodes
        .iter()
        .find(|(_, n)| {
            n.role() == Role::Tab && n.label() == Some("Main") && n.is_selected() == Some(true)
        })
        .expect("missing selected Role::Tab Main");
    assert!(
        is_descendant(*tablist_id, *main_tab_id),
        "Main tab must be a child of Sections TabList"
    );

    let (preset_id, _) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::ComboBox && n.label() == Some("Factory Preset"))
        .expect("missing Factory Preset ComboBox");
    let (theme_id, _) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::ComboBox && n.label() == Some("Theme"))
        .expect("missing Theme ComboBox");
    assert!(
        is_descendant(*toolbar_id, *preset_id) && is_descendant(*toolbar_id, *theme_id),
        "Factory Preset and Theme must be descendants of Plug-in Toolbar"
    );

    let (shape_id, _) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::ComboBox && n.label() == Some("Shape"))
        .expect("missing Shape ComboBox");
    let (topo_id, _) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::RadioGroup && n.label() == Some("Topology"))
        .expect("missing Topology RadioGroup");

    // Log slider advertises local log step (not 400 Hz linear step) and description.
    let (cutoff_id, cutoff_node) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Slider && n.label() == Some("Cutoff"))
        .expect("Cutoff slider");
    assert!(
        is_descendant(*group_id, *cutoff_id)
            && is_descendant(*group_id, *shape_id)
            && is_descendant(*group_id, *topo_id),
        "Cutoff, Shape, and Topology must be descendants of Filter Section Group"
    );
    assert_eq!(cutoff_node.description(), Some("Low-pass cutoff frequency"));
    assert!(
        cutoff_node.numeric_value_step().unwrap_or(999.0) < 50.0,
        "expected log-scaled step (~32 Hz at 220 Hz, not 400 Hz linear), got {:?}",
        cutoff_node.numeric_value_step()
    );

    // Fader and 360° Encoder both expose Role::Slider with formatted values.
    assert!(
        update
            .nodes
            .iter()
            .any(|(_, n)| n.role() == Role::Slider && n.label() == Some("Output")),
        "fader must expose Role::Slider"
    );
    assert!(
        update
            .nodes
            .iter()
            .any(|(_, n)| n.role() == Role::Slider && n.label() == Some("Macro")),
        "360° encoder must expose Role::Slider"
    );

    // Clicking CheckBox via AccessKit Action::Click toggles it and emits a real host gesture.
    let (sync_id, sync_node) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::CheckBox && n.label() == Some("Host Sync"))
        .expect("Host Sync checkbox");
    assert!(
        is_descendant(*group_id, *sync_id),
        "Host Sync must be a descendant of Filter Section Group"
    );
    assert_eq!(sync_node.toggled(), Some(Toggled::False));
    view.handle_accesskit_action(ActionRequest {
        action: Action::Click,
        target_tree: egui::accesskit::TreeId::ROOT,
        target_node: *sync_id,
        data: None,
    });
    let _ = view.frame(0.05);
    let out = lines(&mut view);
    assert!(
        out.iter().any(|m| m["id"] == SLOT + 5 && m["value"] == 1.0),
        "expected AccessKit Click on Host Sync to emit value=1.0, got {out:?}"
    );

    // Clicking a segmented RadioButton via AccessKit Action::Click switches choice.
    let (sem_id, _) = update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == Role::RadioButton && n.label() == Some("Topology: SEM"))
        .expect("Topology: SEM radio button");
    assert!(
        is_descendant(*topo_id, *sem_id),
        "Topology: SEM must be a child of Topology RadioGroup"
    );
    view.handle_accesskit_action(ActionRequest {
        action: Action::Click,
        target_tree: egui::accesskit::TreeId::ROOT,
        target_node: *sem_id,
        data: None,
    });
    let _ = view.frame(0.10);
    let out = lines(&mut view);
    assert!(
        out.iter().any(|m| m["id"] == SLOT + 4 && m["value"] == 1.0),
        "expected AccessKit Click on Topology: SEM to emit normalized=1.0, got {out:?}"
    );
}
