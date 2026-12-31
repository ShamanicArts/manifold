#![cfg(feature = "pack-ydsp")]

use std::sync::Arc;
use std::time::{Duration, Instant};

use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
use manifold_native::packs;
use manifold_node::custom_node::{CustomNodeConfig, NodeRegistry};
use manifold_ydsp::{RESOURCE_YDSP_SOURCE, RESOURCE_YDSP_STATUS, official_ydsp_spec};

const LIVE_OSC_YDSP: &str = r#"
processor LiveOsc {
    output stream outL, outR;
    input parameter float freq = 440.0 [[ name: "Freq", min: 200.0, max: 1000.0, unit: "Hz" ]];
    input parameter float gain = 0.5 [[ name: "Gain", min: 0.0, max: 1.0 ]];
    output parameter float level;
    state float phase [[ role: "persistent" ]];

    process {
        float s = sin (phase * 2.0 * pi) * gain;
        outL = s;
        outR = s;
        level = abs (s);
        phase = phase + freq * samplePeriod;
        if (phase >= 1.0) { phase = phase - 1.0; }
    }
}

graph Main {
    output stream outL, outR;
    output parameter float level;
    input parameter float freq = 440.0 [[ name: "Freq", min: 200.0, max: 1000.0, unit: "Hz" ]];
    input parameter float gain = 0.5 [[ name: "Gain", min: 0.0, max: 1.0 ]];

    node osc = LiveOsc;
    connection {
        freq -> osc.freq;
        gain -> osc.gain;
        osc.outL -> outL;
        osc.outR -> outR;
        osc.level -> level;
    }
}
"#;

fn estimate_hz(samples: &[f32], rate: f32) -> f32 {
    let mut crossings = Vec::new();
    for i in 1..samples.len() {
        let a = samples[i - 1];
        let b = samples[i];
        if a <= 0.0 && b > 0.0 {
            crossings.push((i - 1) as f32 + (-a / (b - a)));
        }
    }
    assert!(crossings.len() >= 4, "expected >=4 rising crossings");
    let span = crossings.last().unwrap() - crossings.first().unwrap();
    rate * (crossings.len() - 1) as f32 / span
}

#[test]
fn official_manifold_ydsp_pack_resolves_compiles_exports_status_and_modulates_dynamic_slots() {
    let spec = Arc::new(official_ydsp_spec());
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Custom {
                    spec,
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 1,
                output_port: 0,
                to: 2,
                input_port: 0,
            },
            Connection {
                from: 2,
                output_port: 0,
                to: 3,
                input_port: 0,
            },
        ],
    };

    // Empty caller registry: `manifold_native::packs::compile` auto-resolves `manifold/ydsp`!
    let empty_registry = NodeRegistry::new();
    let mut plan = packs::compile(&graph, 48_000.0, 256, false, None, &empty_registry)
        .expect("official manifold/ydsp pack auto-resolves");

    // 1. Default passthrough passes stereo input untouched.
    let in_l = [0.25f32; 64];
    let in_r = [-0.5f32; 64];
    let mut out_l = [0.0f32; 64];
    let mut out_r = [0.0f32; 64];
    plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
    assert!((out_l[10] - 0.25).abs() < 1e-5);
    assert!((out_r[10] + 0.5).abs() < 1e-5);

    // 2. Push real `.ydsp` source via generic manifold-node-v1 resource channel!
    let encoded: Vec<f32> = LIVE_OSC_YDSP.bytes().map(f32::from).collect();
    assert!(plan.load_node_resource(2, 0, RESOURCE_YDSP_SOURCE, &[], &encoded));

    let deadline = Instant::now() + Duration::from_secs(10);
    let zeros = [0.0f32; 256];
    let mut l256 = [0.0f32; 256];
    let mut r256 = [0.0f32; 256];
    let status_json = loop {
        plan.process([&zeros, &zeros], [&mut l256, &mut r256]);
        let mut meta = [0.0f32; 4];
        let mut data = vec![0.0f32; 8192];
        if let Some((_, written)) =
            plan.export_node_resource(2, 0, RESOURCE_YDSP_STATUS, 0, &mut meta, &mut data)
        {
            let bytes: Vec<u8> = data[..written].iter().map(|&v| v as u8).collect();
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes)
                && v["generation"].as_u64() == Some(1)
            {
                break v;
            }
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for live YDSP compile"
        );
        std::thread::sleep(Duration::from_millis(5));
    };

    assert_eq!(status_json["backend"], "yup-dsp-jit");
    assert_eq!(status_json["params"].as_array().unwrap().len(), 2);
    assert_eq!(status_json["params"][0]["name"], "freq");
    assert_eq!(status_json["params"][1]["name"], "gain");

    // 3. Modulate dynamic normalized slot p0 -> 0.85 (200 + 0.85 * 800 = 880 Hz!)
    assert!(plan.set_parameter(2, 0, 0.85));
    let mut rendered = Vec::with_capacity(2048);
    for _ in 0..8 {
        plan.process([&zeros, &zeros], [&mut l256, &mut r256]);
        rendered.extend_from_slice(&l256);
    }
    let hz = estimate_hz(&rendered, 48_000.0);
    assert!(
        (hz - 880.0).abs() < 3.0,
        "expected ~880 Hz after modulating dynamic slot p0=0.85, got {hz:.2} Hz"
    );
}
