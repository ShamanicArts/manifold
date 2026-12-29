use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::AudioBlock;
use manifold_native::project::NativeProject;

#[test]
fn native_project_parses_modulation_renders_stereo_split_and_exports_telemetry() {
    let mut registry = NodeRegistry::new();
    manifold_native::packs::register_official_packs(&mut registry).expect("register packs");
    let registry = Arc::new(registry);

    let doc = serde_json::json!({
        "format": "manifold.project",
        "schemaVersion": 1,
        "projectId": "manifold.graph-workspace",
        "signal": {
            "inputs": 2,
            "outputs": 2,
            "idleSleep": true,
            "nodes": [
                { "id": 1, "type": "input.raw" },
                { "id": 3, "type": "output" },
                { "id": 4, "type": "manifold/analog-filter", "config": {} },
                { "id": 5, "type": "lfo", "a": 2.0 }
            ],
            "connections": [
                { "from": 1, "outputPort": 0, "to": 4, "inputPort": 0 },
                { "from": 4, "outputPort": 0, "to": 3, "inputPort": 0 }
            ],
            "initialParameters": [
                { "nodeId": 4, "id": 0, "value": 0.0 },
                { "nodeId": 4, "id": 1, "value": 1000.0 },
                { "nodeId": 4, "id": 2, "value": 0.35 },
                { "nodeId": 4, "id": 3, "value": 0.0 },
                { "nodeId": 4, "id": 4, "value": 0.35 },
                { "nodeId": 4, "id": 5, "value": 0.0 },
                { "nodeId": 4, "id": 6, "value": 0.0 },
                { "nodeId": 4, "id": 7, "value": 1.0 },
                { "nodeId": 5, "id": 0, "value": 0.0 },
                { "nodeId": 5, "id": 1, "value": 4.0 }
            ]
        },
        "presets": [
            {
                "name": "Wide",
                "values": {},
                "modRoutes": [
                    {
                        "slot": 0,
                        "srcSlot": 0,
                        "dstNodeId": 4,
                        "dstParamId": 1,
                        "amount": 0.5,
                        "bipolar": true,
                        "stereo": true,
                        "scale": "log"
                    }
                ]
            }
        ],
        "modulation": {
            "sources": [
                {
                    "slot": 0,
                    "key": "lfo1",
                    "bipolar": true,
                    "reduction": "first",
                    "lanes": [{ "nodeId": 5, "outputPort": 0 }]
                }
            ],
            "routes": [
                {
                    "slot": 0,
                    "id": "lfo1->cutoff",
                    "srcSlot": 0,
                    "dstNodeId": 4,
                    "dstParamId": 1,
                    "amount": 0.5,
                    "bipolar": true,
                    "stereo": true,
                    "scale": "log",
                    "min": 20.0,
                    "max": 20000.0
                }
            ]
        }
    });

    let bytes = serde_json::to_vec(&doc).expect("serialize project");
    let project = NativeProject::parse_with_registry(&bytes, &registry).expect("parse project");
    assert!(project.modulation().is_some());
    assert_eq!(project.preset_mod_routes("Wide").map(|r| r.len()), Some(1));

    let mut proc = project
        .prepare_with_registry(48_000.0, 128, &registry)
        .expect("prepare project");
    assert!(
        proc.idle_sleep(),
        "NativeProject::prepare must apply signal.idleSleep=true from the project document"
    );
    assert_eq!(proc.mod_route_count(), 1);

    let mut in_l = [0.0f32; 128];
    let mut in_r = [0.0f32; 128];
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    let mut diff_sq = 0.0f64;

    for block in 0..40usize {
        for i in 0..128 {
            let t = (block * 128 + i) as f32 / 48_000.0;
            let saw = ((110.0 * t).fract() * 2.0 - 1.0) * 0.25;
            in_l[i] = saw;
            in_r[i] = saw;
        }
        proc.process(AudioBlock {
            main: Some([&in_l, &in_r]),
            sidechain: None,
            output: [&mut out_l, &mut out_r],
            events: &[],
        })
        .expect("process block");
        if block >= 10 {
            for i in 0..128 {
                let d = f64::from(out_l[i] - out_r[i]);
                diff_sq += d * d;
            }
        }
    }
    let lr_diff_rms = (diff_sq / (30.0 * 128.0)).sqrt();
    assert!(
        lr_diff_rms > 0.005,
        "expected stereo L/R filter divergence on native analog-filter, got {lr_diff_rms}"
    );

    let mut meta = [0.0f32; 4];
    let mut data = [0.0f32; 16];
    let (meta_len, data_len) = proc
        .export_mod_telemetry(&mut meta, &mut data)
        .expect("telemetry export");
    assert_eq!(meta_len, 4);
    assert_eq!(meta[0], 1.0);
    assert_eq!(meta[1], 1.0);
    assert_eq!(meta[2], 1.0);
    assert_eq!(meta[3], 1.0);
    assert_eq!(data_len, 5);
    assert!((data[3] - data[4]).abs() > 50.0);
}
