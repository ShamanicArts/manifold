//! PC-058d verification: CV-gated Gain and LinearBlend skip upstream audio
//! processing when their wired CV source is provably silent (e.g.,
//! VoiceAllocator gate == 0), and wake instantaneously when the gate turns on.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use manifold_core::events::{EventKind, TimedEvent};
use manifold_core::graph::{Connection, GraphDescription, GraphError, NodeKind, NodeSpec};
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, NodeRegistry,
};

struct CountingTone {
    calls: Arc<AtomicUsize>,
    value: f32,
}

impl CustomNode for CountingTone {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if let Some([l, r]) = ctx.output_audio(0) {
            l.fill(self.value);
            r.fill(self.value);
        }
    }
    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }
    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }
}

struct CountingToneFactory {
    spec: CustomNodeSpec,
    calls: Arc<AtomicUsize>,
    value: f32,
}

impl CustomNodeFactory for CountingToneFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(CountingTone {
            calls: Arc::clone(&self.calls),
            value: self.value,
        }))
    }
}

fn make_spec(type_id: &str) -> CustomNodeSpec {
    CustomNodeSpec {
        type_id: type_id.into(),
        display_name: "Counting Tone".into(),
        version: "0.1.0".into(),
        inputs: vec![],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![],
    }
}

#[test]
fn cv_gated_gain_and_linear_blend_skip_upstream_when_voice_gate_is_silent() {
    let gain_calls = Arc::new(AtomicUsize::new(0));
    let blend_a_calls = Arc::new(AtomicUsize::new(0));
    let blend_b_calls = Arc::new(AtomicUsize::new(0));

    let gain_spec = make_spec("test/gain-src");
    let blend_a_spec = make_spec("test/blend-a");
    let blend_b_spec = make_spec("test/blend-b");

    let mut reg = NodeRegistry::new();
    reg.register(CountingToneFactory {
        spec: gain_spec.clone(),
        calls: Arc::clone(&gain_calls),
        value: 0.5,
    })
    .unwrap();
    reg.register(CountingToneFactory {
        spec: blend_a_spec.clone(),
        calls: Arc::clone(&blend_a_calls),
        value: 0.25,
    })
    .unwrap();
    reg.register(CountingToneFactory {
        spec: blend_b_spec.clone(),
        calls: Arc::clone(&blend_b_calls),
        value: 0.75,
    })
    .unwrap();

    let gain_level_port = 1u32;
    assert_eq!(
        NodeKind::Gain { gain: 0.0 }.parameter_port(gain_level_port as usize),
        Some(0)
    );
    let blend_mix_port = 2u32;
    assert_eq!(
        NodeKind::LinearBlend { mix: 0.0 }.parameter_port(blend_mix_port as usize),
        Some(0)
    );

    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::MidiInput,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::VoiceAllocator { voices: 2 },
            },
            NodeSpec {
                id: 10,
                kind: NodeKind::Custom {
                    spec: Arc::new(gain_spec),
                    config: CustomNodeConfig::default(),
                },
            },
            NodeSpec {
                id: 11,
                kind: NodeKind::Gain { gain: 0.0 },
            },
            NodeSpec {
                id: 12,
                kind: NodeKind::Custom {
                    spec: Arc::new(blend_a_spec),
                    config: CustomNodeConfig::default(),
                },
            },
            NodeSpec {
                id: 13,
                kind: NodeKind::Custom {
                    spec: Arc::new(blend_b_spec),
                    config: CustomNodeConfig::default(),
                },
            },
            NodeSpec {
                id: 14,
                kind: NodeKind::LinearBlend { mix: 0.0 },
            },
            NodeSpec {
                id: 15,
                kind: NodeKind::Sum2 {
                    gain_a: 1.0,
                    gain_b: 1.0,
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
                to: 11,
                input_port: gain_level_port as usize,
            },
            Connection {
                from: 2,
                output_port: 0,
                to: 14,
                input_port: blend_mix_port as usize,
            },
            Connection {
                from: 10,
                output_port: 0,
                to: 11,
                input_port: 0,
            },
            Connection {
                from: 12,
                output_port: 0,
                to: 14,
                input_port: 0,
            },
            Connection {
                from: 13,
                output_port: 0,
                to: 14,
                input_port: 1,
            },
            Connection {
                from: 11,
                output_port: 0,
                to: 15,
                input_port: 0,
            },
            Connection {
                from: 14,
                output_port: 0,
                to: 15,
                input_port: 1,
            },
            Connection {
                from: 15,
                output_port: 0,
                to: 3,
                input_port: 0,
            },
        ],
    };

    let mut plan = graph
        .compile_with_registry(48_000.0, 128, false, None, &reg)
        .expect("compile graph");
    plan.set_idle_sleep(true);
    let zeros = [0.0f32; 128];
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];

    // Idle: voice 0 gate is 0 -> Gain(11) skips node 10, LinearBlend(14) skips node 13 (input B)
    for _ in 0..8 {
        plan.process_with_events([&zeros, &zeros], [&mut out_l, &mut out_r], &[])
            .unwrap();
    }
    assert_eq!(
        gain_calls.load(Ordering::Relaxed),
        0,
        "idle CV-gated Gain must skip upstream node"
    );
    assert_eq!(
        blend_b_calls.load(Ordering::Relaxed),
        0,
        "idle CV-gated LinearBlend(mix=0) must skip input B"
    );
    assert!(
        blend_a_calls.load(Ordering::Relaxed) > 0,
        "LinearBlend(mix=0) must still run input A"
    );
    assert!(
        (out_l[127] - 0.25).abs() < 1e-4,
        "idle output should equal blend A (0.25), got {}",
        out_l[127]
    );

    // NoteOn wakes voice 0 gate -> both node 10 and node 13 wake immediately!
    let note_on = [TimedEvent {
        offset: 0,
        node: 1,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        },
    }];
    plan.process_with_events([&zeros, &zeros], [&mut out_l, &mut out_r], &note_on)
        .unwrap();
    for _ in 0..24 {
        plan.process_with_events([&zeros, &zeros], [&mut out_l, &mut out_r], &[])
            .unwrap();
    }
    assert!(
        gain_calls.load(Ordering::Relaxed) > 0,
        "NoteOn must wake CV-gated Gain upstream node"
    );
    assert!(
        blend_b_calls.load(Ordering::Relaxed) > 0,
        "NoteOn must wake CV-gated LinearBlend input B"
    );
    // Settled output: Gain(0.5 * 1.0) + LinearBlend(mix=1.0 -> 0.75) = 1.25
    assert!(
        (out_l[127] - 1.25).abs() < 0.02,
        "active output should be ~1.25, got {}",
        out_l[127]
    );

    // NoteOff returns gate to 0 -> after Gain smoothing settles, node 10 & 13 sleep again!
    let note_off = [TimedEvent {
        offset: 0,
        node: 1,
        kind: EventKind::NoteOff {
            channel: 0,
            note: 60,
        },
    }];
    plan.process_with_events([&zeros, &zeros], [&mut out_l, &mut out_r], &note_off)
        .unwrap();
    for _ in 0..80 {
        plan.process_with_events([&zeros, &zeros], [&mut out_l, &mut out_r], &[])
            .unwrap();
    }
    let gain_after_settle = gain_calls.load(Ordering::Relaxed);
    let blend_b_after_settle = blend_b_calls.load(Ordering::Relaxed);
    for _ in 0..8 {
        plan.process_with_events([&zeros, &zeros], [&mut out_l, &mut out_r], &[])
            .unwrap();
    }
    assert_eq!(
        gain_calls.load(Ordering::Relaxed),
        gain_after_settle,
        "CV-gated Gain must return to sleep after NoteOff settles"
    );
    assert_eq!(
        blend_b_calls.load(Ordering::Relaxed),
        blend_b_after_settle,
        "CV-gated LinearBlend input B must sleep after NoteOff"
    );
}
