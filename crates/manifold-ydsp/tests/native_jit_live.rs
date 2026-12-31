#![cfg(feature = "native-jit")]

use std::sync::Arc;

use manifold_core::events::TimedEvent;
use manifold_core::graph::{Connection, ExecutionPlan, GraphDescription, NodeKind, NodeSpec};
use manifold_node::NodeId;
use manifold_node::custom_node::{CustomNodeConfig, CustomNodeFactory, NodeRegistry};
use manifold_node::events::EventKind;
use manifold_ydsp::{
    RESOURCE_YDSP_SOURCE, YdspCompileOptions, YdspLiveHandle, YdspNodeConfig, YdspNodeFactory,
    YupYdspBackend,
};

const NODE_ID: NodeId = 2;

const SINE_V1: &str = r#"
processor SineOsc {
    output stream outL, outR;
    input parameter float freq = 440.0 [[ name: "Freq", min: 20.0, max: 16000.0, unit: "Hz" ]];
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
    input parameter float freq = 440.0 [[ name: "Freq", min: 20.0, max: 16000.0, unit: "Hz" ]];
    input parameter float gain = 0.5 [[ name: "Gain", min: 0.0, max: 1.0 ]];

    node osc = SineOsc;

    connection {
        freq -> osc.freq;
        gain -> osc.gain;
        osc.outL -> outL;
        osc.outR -> outR;
        osc.level -> level;
    }
}
"#;

const SINE_V2_DOUBLED: &str = r#"
processor SineOsc {
    output stream outL, outR;
    input parameter float freq = 880.0 [[ name: "Freq", min: 20.0, max: 16000.0, unit: "Hz" ]];
    input parameter float gain = 0.8 [[ name: "Gain", min: 0.0, max: 1.0 ]];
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
    input parameter float freq = 880.0 [[ name: "Freq", min: 20.0, max: 16000.0, unit: "Hz" ]];
    input parameter float gain = 0.8 [[ name: "Gain", min: 0.0, max: 1.0 ]];

    node osc = SineOsc;

    connection {
        freq -> osc.freq;
        gain -> osc.gain;
        osc.outL -> outL;
        osc.outR -> outR;
        osc.level -> level;
    }
}
"#;

const STEREO_DRIVE_FX: &str = r#"
processor Drive {
    input stream inL, inR;
    output stream outL, outR;
    input parameter float drive = 2.0 [[ name: "Drive", min: 0.1, max: 10.0 ]];

    process {
        outL = tanh (inL * drive);
        outR = tanh (inR * drive);
    }
}

graph Main {
    input stream inL, inR;
    output stream outL, outR;
    input parameter float drive = 2.0 [[ name: "Drive", min: 0.1, max: 10.0 ]];

    node fx = Drive;

    connection {
        inL -> fx.inL;
        inR -> fx.inR;
        drive -> fx.drive;
        fx.outL -> outL;
        fx.outR -> outR;
    }
}
"#;

const MIDI_SYNTH: &str = r#"
processor Voice {
    input event midi;
    output stream outL, outR;
    output parameter float level;

    state float pitch = 69.0;
    state float gate = 0.0;
    state float phase = 0.0;

    event midi (e: noteOn) {
        pitch = e.pitch;
        gate = e.velocity;
    }

    event midi (e: noteOff) {
        gate = 0.0;
    }

    process {
        float freq = 440.0 * pow (2.0, (pitch - 69.0) / 12.0);
        float s = sin (phase * 2.0 * pi) * gate * 0.5;
        outL = s;
        outR = s;
        level = abs (s);
        phase = phase + freq * samplePeriod;
        if (phase >= 1.0) { phase = phase - 1.0; }
    }
}

graph Main {
    input event midi;
    output stream outL, outR;
    output parameter float level;

    node v = Voice;

    connection {
        midi -> v.midi;
        v.outL -> outL;
        v.outR -> outR;
        v.level -> level;
    }
}
"#;

fn estimate_frequency_hz(samples: &[f32], sample_rate: f32) -> f32 {
    let mut crossings = Vec::new();
    for i in 1..samples.len() {
        let a = samples[i - 1];
        let b = samples[i];
        if a <= 0.0 && b > 0.0 {
            let frac = -a / (b - a);
            crossings.push((i - 1) as f32 + frac);
        }
    }
    assert!(
        crossings.len() >= 4,
        "expected >= 4 rising zero-crossings, got {}",
        crossings.len()
    );
    let span = crossings.last().unwrap() - crossings.first().unwrap();
    let periods = (crossings.len() - 1) as f32;
    sample_rate * periods / span
}

fn build_plan(
    source: &str,
    audio_inputs: usize,
    audio_outputs: usize,
    enable_midi: bool,
) -> (ExecutionPlan, YdspLiveHandle) {
    let backend = Arc::new(YupYdspBackend::new().expect("create YupYdspBackend"));
    let (factory, handle) = YdspNodeFactory::new(
        backend,
        YdspNodeConfig {
            type_id: "ydsp/native-test".into(),
            display_name: "YDSP Native JIT Test".into(),
            initial_source: source.into(),
            compile_options: YdspCompileOptions {
                fast_math: true,
                sample_rate: 48_000.0,
                max_block_size: 256,
                ..Default::default()
            },
            audio_inputs,
            audio_outputs,
            enable_midi,
            ..Default::default()
        },
    )
    .expect("compile initial YDSP source with native AsmJit");

    let spec = Arc::new(factory.spec().clone());
    let mut registry = NodeRegistry::new();
    registry.register(factory).expect("register factory");

    let mut nodes = vec![
        NodeSpec {
            id: NODE_ID,
            kind: NodeKind::Custom {
                spec: spec.clone(),
                config: CustomNodeConfig::new(),
            },
        },
        NodeSpec {
            id: 3,
            kind: NodeKind::Output,
        },
    ];
    let mut connections = vec![Connection {
        from: NODE_ID,
        output_port: 0,
        to: 3,
        input_port: 0,
    }];

    if audio_inputs > 0 {
        nodes.insert(
            0,
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
        );
        connections.insert(
            0,
            Connection {
                from: 1,
                output_port: 0,
                to: NODE_ID,
                input_port: 0,
            },
        );
    } else if enable_midi {
        let midi_port = spec
            .inputs
            .iter()
            .position(|p| p.name == "midi")
            .expect("midi input port");
        nodes.insert(
            0,
            NodeSpec {
                id: 1,
                kind: NodeKind::MidiInput,
            },
        );
        connections.insert(
            0,
            Connection {
                from: 1,
                output_port: 0,
                to: NODE_ID,
                input_port: midi_port,
            },
        );
    }

    let plan = GraphDescription { nodes, connections }
        .compile_with_registry(48_000.0, 256, false, None, &registry)
        .expect("compile Manifold ExecutionPlan with native YDSP node");
    (plan, handle)
}

#[test]
fn native_jit_compiles_renders_live_hotswaps_preserves_phase_and_survives_errors() {
    let (mut plan, handle) = build_plan(SINE_V1, 0, 2, false);

    // 1. Render 2048 samples of live AsmJit-compiled 440 Hz sine.
    let mut buf_v1 = Vec::with_capacity(2048);
    let zeros = [0.0f32; 256];
    let mut out_l = [0.0f32; 256];
    let mut out_r = [0.0f32; 256];
    for _ in 0..8 {
        plan.process([&zeros, &zeros], [&mut out_l, &mut out_r]);
        assert_eq!(out_l, out_r);
        buf_v1.extend_from_slice(&out_l);
    }
    let hz_v1 = estimate_frequency_hz(&buf_v1, 48_000.0);
    let peak_v1 = buf_v1.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
    assert!(
        (hz_v1 - 440.0).abs() < 2.0,
        "expected ~440 Hz from native JIT v1, got {hz_v1:.2} Hz"
    );
    assert!(
        (peak_v1 - 0.5).abs() < 0.02,
        "expected ~0.5 peak from native JIT v1, got {peak_v1:.4}"
    );
    assert!(
        plan.node_meter(NODE_ID, 0).unwrap_or(0.0) > 0.0,
        "expected live YDSP output meter reading"
    );

    // 2. Host edits gain to 0.25 (must survive hot-swap; untouched freq adopts 880 Hz!).
    assert!(plan.set_parameter(NODE_ID, 1, 0.25));
    plan.process([&zeros, &zeros], [&mut out_l, &mut out_r]);
    let last_before_swap = out_l[255];

    // 3. LIVE JIT RECOMPILE mid-playback to v2 (880 Hz + persistent phase slot).
    let status = handle
        .compile_source(SINE_V2_DOUBLED)
        .expect("live JIT compile v2");
    assert_eq!(status.last_error, None);

    let mut buf_v2 = Vec::with_capacity(2048);
    for _ in 0..8 {
        plan.process([&zeros, &zeros], [&mut out_l, &mut out_r]);
        buf_v2.extend_from_slice(&out_l);
    }
    assert_eq!(handle.active_generation(), 1);
    let hz_v2 = estimate_frequency_hz(&buf_v2, 48_000.0);
    let peak_v2 = buf_v2.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
    assert!(
        (hz_v2 - 880.0).abs() < 3.0,
        "expected ~880 Hz after live JIT swap, got {hz_v2:.2} Hz"
    );
    assert!(
        (peak_v2 - 0.25).abs() < 0.02,
        "expected host-edited gain 0.25 to survive swap, got {peak_v2:.4}"
    );
    // Persistent phase continuity: max sample-to-sample step for 0.25 * sin(2*pi*880*t) is
    // 0.25 * 2*pi*880/48000 ≈ 0.0288 — a phase reset to 0 would jump by |last_before_swap|.
    let boundary_jump = (buf_v2[0] - last_before_swap).abs();
    assert!(
        boundary_jump < 0.06,
        "expected click-free persistent phase handoff across live JIT swap (last={last_before_swap:.4}, next={:.4}, jump={boundary_jump:.4})",
        buf_v2[0]
    );

    // 4. Broken YDSP syntax fails with real diagnostics while v2 keeps playing uninterrupted!
    let err = handle
        .compile_source("processor Broken { this is not valid ydsp !!! }")
        .expect_err("broken YDSP must fail");
    assert!(!err.summary.is_empty());
    assert!(handle.status().last_error.is_some());

    let mut buf_after_err = Vec::with_capacity(2048);
    for _ in 0..8 {
        plan.process([&zeros, &zeros], [&mut out_l, &mut out_r]);
        buf_after_err.extend_from_slice(&out_l);
    }
    let hz_after_err = estimate_frequency_hz(&buf_after_err, 48_000.0);
    assert!(
        (hz_after_err - 880.0).abs() < 3.0,
        "expected previous JIT kernel to keep playing at 880 Hz after compile error, got {hz_after_err:.2} Hz"
    );

    // 5. Resource-driven live reload via manifold-node-v1 receive_resource back to v1 (440 Hz).
    let encoded: Vec<f32> = SINE_V1.bytes().map(f32::from).collect();
    assert!(plan.load_node_resource(NODE_ID, 0, RESOURCE_YDSP_SOURCE, &[], &encoded));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while handle.status().compile_attempts < 3 {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for async native JIT resource compile"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut buf_reloaded = Vec::with_capacity(2048);
    for _ in 0..8 {
        plan.process([&zeros, &zeros], [&mut out_l, &mut out_r]);
        buf_reloaded.extend_from_slice(&out_l);
    }
    let hz_reloaded = estimate_frequency_hz(&buf_reloaded, 48_000.0);
    assert!(
        (hz_reloaded - 440.0).abs() < 2.0,
        "expected resource-reloaded native JIT back at 440 Hz, got {hz_reloaded:.2} Hz"
    );
}

#[test]
fn native_jit_stereo_effect_and_midi_synth_match_expected_dsp() {
    // Stereo tanh drive effect
    let (mut fx_plan, _) = build_plan(STEREO_DRIVE_FX, 2, 2, false);
    let in_l = [0.25f32; 64];
    let in_r = [-0.4f32; 64];
    let mut out_l = [0.0f32; 64];
    let mut out_r = [0.0f32; 64];
    fx_plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
    assert!(
        (out_l[32] - (0.25f32 * 2.0).tanh()).abs() < 1e-3,
        "expected tanh(0.5), got {}",
        out_l[32]
    );
    assert!(
        (out_r[32] - (-0.4f32 * 2.0).tanh()).abs() < 1e-3,
        "expected tanh(-0.8), got {}",
        out_r[32]
    );

    // MIDI-triggered synth (NoteOn A4 = 440 Hz, then NoteOff -> silence)
    let (mut synth_plan, _) = build_plan(MIDI_SYNTH, 0, 2, true);
    let zeros = [0.0f32; 256];
    let mut s_out_l = [0.0f32; 256];
    let mut s_out_r = [0.0f32; 256];
    let note_on = TimedEvent {
        node: 1,
        offset: 0,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 69,
            velocity: 127,
        },
    };
    let mut active_buf = Vec::with_capacity(2048);
    synth_plan
        .process_with_events([&zeros, &zeros], [&mut s_out_l, &mut s_out_r], &[note_on])
        .unwrap();
    active_buf.extend_from_slice(&s_out_l);
    for _ in 0..7 {
        synth_plan.process([&zeros, &zeros], [&mut s_out_l, &mut s_out_r]);
        active_buf.extend_from_slice(&s_out_l);
    }
    let hz = estimate_frequency_hz(&active_buf, 48_000.0);
    assert!(
        (hz - 440.0).abs() < 2.0,
        "expected 440 Hz MIDI NoteOn A4 from native JIT synth, got {hz:.2} Hz"
    );
    assert!(synth_plan.node_meter(NODE_ID, 0).unwrap_or(0.0) > 0.0);

    let note_off = TimedEvent {
        node: 1,
        offset: 0,
        kind: EventKind::NoteOff {
            channel: 0,
            note: 69,
        },
    };
    synth_plan
        .process_with_events([&zeros, &zeros], [&mut s_out_l, &mut s_out_r], &[note_off])
        .unwrap();
    let peak_off = s_out_l.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
    assert!(
        peak_off < 1e-6,
        "expected silence after NoteOff, got {peak_off}"
    );
}
