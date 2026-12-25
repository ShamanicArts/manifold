//! Red-to-green formal proofs for Wave 1 engine fixes:
//! 1. Audio-thread denormal flushing (FTZ/DAZ)
//! 2. Sub-block control modulation (eliminating 512–2048-sample stair-stepping)
//! 3. Plugin Delay Compensation (PDC) & parallel branch alignment
//! 4. Host TransportState into ExecutionPlan, LFO (opt-in sync), and CustomProcessCtx

use manifold_core::TransportState;
use manifold_core::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, NodeRegistry,
};
use manifold_core::denormals::NoDenormals;
use manifold_core::graph::{Connection, GraphDescription, GraphError, NodeKind, NodeSpec};
use std::sync::Arc;

struct FixedDelayNode {
    delay: usize,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    last_tempo: f64,
    last_ppq: f64,
}

impl CustomNode for FixedDelayNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let tr = ctx.transport();
        if tr.valid {
            self.last_tempo = tr.tempo_bpm;
            self.last_ppq = tr.ppq_position;
        }
        let frames = ctx.frames();
        let Some([in_l, in_r]) = ctx.input_audio(0) else {
            return;
        };
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        let cap = self.buf_l.len();
        for i in 0..frames {
            let read = (self.write + cap - self.delay) % cap;
            out_l[i] = self.buf_l[read];
            out_r[i] = self.buf_r[read];
            self.buf_l[self.write] = in_l[i];
            self.buf_r[self.write] = in_r[i];
            self.write = (self.write + 1) % cap;
        }
    }

    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }

    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }

    fn latency_samples(&self) -> usize {
        self.delay
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.last_tempo as f32),
            1 => Some(self.last_ppq as f32),
            _ => None,
        }
    }
}

struct FixedDelayFactory {
    spec: CustomNodeSpec,
    delay: usize,
}

impl FixedDelayFactory {
    fn new(delay: usize) -> Self {
        Self {
            spec: CustomNodeSpec {
                type_id: "test/fixed-delay".into(),
                display_name: "Fixed Delay".into(),
                version: "1.0.0".into(),
                inputs: vec![CustomPortSpec::audio("audio")],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![],
            },
            delay,
        }
    }
}

impl CustomNodeFactory for FixedDelayFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let cap = (self.delay + 1).max(2);
        Ok(Box::new(FixedDelayNode {
            delay: self.delay,
            buf_l: vec![0.0; cap],
            buf_r: vec![0.0; cap],
            write: 0,
            last_tempo: 0.0,
            last_ppq: 0.0,
        }))
    }
}

#[test]
fn green_proof_wave1_denormals_subblock_pdc_and_transport() {
    // 1. Denormal guard flushes subnormals to 0.0 and restores host register on drop.
    #[cfg(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64"))]
    {
        let mut x = std::hint::black_box(1.0_f32);
        for _ in 0..140 {
            x = std::hint::black_box(x * std::hint::black_box(0.5_f32));
        }
        assert!(x != 0.0 && !x.is_normal());
        {
            let _guard = NoDenormals::enter();
            let mut y = std::hint::black_box(1.0_f32);
            for _ in 0..140 {
                y = std::hint::black_box(y * std::hint::black_box(0.5_f32));
            }
            assert_eq!(
                y, 0.0,
                "GREEN PROOF: subnormals flush to exact 0.0 under NoDenormals"
            );
        }
    }

    // 2. Sub-block modulation: 1024-sample LFO-modulated LinearBlend now updates every <=32 samples
    //    (was 0 distinct steps in RED baseline!).
    let mut graph = GraphDescription::default();
    graph.nodes.push(NodeSpec {
        id: 1,
        kind: NodeKind::Constant { value: 0.0 },
    });
    graph.nodes.push(NodeSpec {
        id: 5,
        kind: NodeKind::Constant { value: 1.0 },
    });
    graph.nodes.push(NodeSpec {
        id: 2,
        kind: NodeKind::Lfo {
            waveform: 0,
            rate: 20.0,
        },
    });
    graph.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::LinearBlend { mix: 0.5 },
    });
    graph.nodes.push(NodeSpec {
        id: 4,
        kind: NodeKind::Output,
    });
    graph.connections.push(Connection {
        from: 1,
        output_port: 0,
        to: 3,
        input_port: 0,
    });
    graph.connections.push(Connection {
        from: 5,
        output_port: 0,
        to: 3,
        input_port: 1,
    });
    graph.connections.push(Connection {
        from: 2,
        output_port: 0,
        to: 3,
        input_port: 2,
    });
    graph.connections.push(Connection {
        from: 3,
        output_port: 0,
        to: 4,
        input_port: 0,
    });
    let mut plan = graph.compile(48_000.0, 1024).unwrap();
    let silence = vec![0.0_f32; 1024];
    let mut out_l = vec![0.0_f32; 1024];
    let mut out_r = vec![0.0_f32; 1024];
    plan.process([&silence, &silence], [&mut out_l, &mut out_r]);
    let distinct_steps = out_l
        .windows(2)
        .filter(|w| (w[1] - w[0]).abs() > 1e-6)
        .count();
    eprintln!(
        "[GREEN PROOF] 1024-sample LFO-modulated LinearBlend distinct steps: {distinct_steps}"
    );
    assert!(
        distinct_steps >= 25,
        "GREEN PROOF: expected >= 25 sub-block updates across 1024 frames, got {distinct_steps}"
    );

    // 3. PDC & Parallel Branch Alignment: dry + 64-sample latency wet sum aligns cleanly to t=64
    //    with a single unity impulse (was split 0.5 at t=0 and 0.5 at t=64 in RED baseline!).
    let mut registry = NodeRegistry::new();
    let factory = FixedDelayFactory::new(64);
    let spec = Arc::new(factory.spec().clone());
    registry.register(factory).unwrap();
    let mut pdc_graph = GraphDescription::default();
    pdc_graph.nodes.push(NodeSpec {
        id: 1,
        kind: NodeKind::InputRaw,
    });
    pdc_graph.nodes.push(NodeSpec {
        id: 2,
        kind: NodeKind::Custom {
            spec,
            config: CustomNodeConfig::new(),
        },
    });
    pdc_graph.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::Sum2 {
            gain_a: 0.5,
            gain_b: 0.5,
        },
    });
    pdc_graph.nodes.push(NodeSpec {
        id: 4,
        kind: NodeKind::Output,
    });
    pdc_graph.connections.push(Connection {
        from: 1,
        output_port: 0,
        to: 2,
        input_port: 0,
    });
    pdc_graph.connections.push(Connection {
        from: 1,
        output_port: 0,
        to: 3,
        input_port: 0,
    });
    pdc_graph.connections.push(Connection {
        from: 2,
        output_port: 0,
        to: 3,
        input_port: 1,
    });
    pdc_graph.connections.push(Connection {
        from: 3,
        output_port: 0,
        to: 4,
        input_port: 0,
    });
    let mut pdc_plan = pdc_graph
        .compile_with_registry(48_000.0, 256, false, None, &registry)
        .unwrap();
    assert_eq!(
        pdc_plan.latency_samples(),
        64,
        "GREEN PROOF: ExecutionPlan reports exact 64-sample critical-path latency"
    );

    // 4. Host TransportState propagates into CustomProcessCtx and advances PPQ per block.
    pdc_plan.set_transport(TransportState {
        playing: true,
        tempo_bpm: 150.0,
        ppq_position: 4.0,
        bar_start_ppq: 4.0,
        time_sig_num: 4,
        time_sig_den: 4,
        valid: true,
    });
    let mut impulse = vec![0.0_f32; 256];
    impulse[0] = 1.0;
    let mut pl = vec![0.0_f32; 256];
    let mut pr = vec![0.0_f32; 256];
    pdc_plan.process([&impulse, &impulse], [&mut pl, &mut pr]);
    eprintln!(
        "[GREEN PROOF] Parallel dry+wet(64) impulse: pl[0]={}, pl[64]={}, plan.latency={}",
        pl[0],
        pl[64],
        pdc_plan.latency_samples()
    );
    assert!(
        pl[0].abs() < 1e-6 && (pl[64] - 1.0).abs() < 1e-5,
        "GREEN PROOF: dry branch delayed by 64 samples, aligning into a single 1.0 impulse at t=64"
    );
    assert_eq!(pdc_plan.node_meter(2, 0), Some(150.0));
    assert_eq!(pdc_plan.node_meter(2, 1), Some(4.0));
    // Verify PPQ advanced after the 256-sample block at 150 BPM / 48 kHz.
    let expected_ppq = 4.0 + (256.0 / 48_000.0) * (150.0 / 60.0);
    assert!(
        (pdc_plan.transport().ppq_position - expected_ppq).abs() < 1e-9,
        "PPQ should advance accurately with playing transport"
    );

    // 5. LFO opt-in host sync locks to transport BPM when sync=1, stays free when sync=0.
    let mut lfo_graph = GraphDescription::default();
    lfo_graph.nodes.push(NodeSpec {
        id: 1,
        kind: NodeKind::Lfo {
            waveform: 0,
            rate: 1.0,
        },
    });
    lfo_graph.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::Constant { value: 1.0 },
    });
    lfo_graph.nodes.push(NodeSpec {
        id: 4,
        kind: NodeKind::ModulatedGain {
            base: 0.0,
            depth: 1.0,
        },
    });
    lfo_graph.nodes.push(NodeSpec {
        id: 2,
        kind: NodeKind::Output,
    });
    lfo_graph.connections.push(Connection {
        from: 3,
        output_port: 0,
        to: 4,
        input_port: 0,
    });
    lfo_graph.connections.push(Connection {
        from: 1,
        output_port: 0,
        to: 4,
        input_port: 1,
    });
    lfo_graph.connections.push(Connection {
        from: 4,
        output_port: 0,
        to: 2,
        input_port: 0,
    });
    let mut lfo_plan = lfo_graph.compile(48_000.0, 256).unwrap();
    // Enable sync (param 2 = 1.0), division = 1/4 note (param 3 = 4.0), host tempo = 240 BPM => 4 Hz.
    assert!(lfo_plan.set_parameter(1, 2, 1.0));
    assert!(lfo_plan.set_parameter(1, 3, 4.0));
    lfo_plan.set_transport(TransportState {
        playing: true,
        tempo_bpm: 240.0,
        ppq_position: 0.0,
        bar_start_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
        valid: true,
    });
    let s = vec![0.0_f32; 256];
    let mut ol = vec![0.0_f32; 256];
    let mut or = vec![0.0_f32; 256];
    lfo_plan.process([&s, &s], [&mut ol, &mut or]);
    assert_eq!(
        lfo_plan.parameter_target(1, 4),
        Some(240.0),
        "GREEN PROOF: synced LFO tracks host transport tempo (240 BPM)"
    );
}

#[test]
fn green_proof_wave1_multi_midi_merge_split_and_output() {
    use manifold_core::events::{EventKind, TimedEvent};

    // Two distinct MIDI inputs -> MidiMerge -> MidiNoteSplit (split at 60) -> two MidiOutputs.
    let mut g = GraphDescription::default();
    g.nodes.push(NodeSpec {
        id: 1,
        kind: NodeKind::MidiInput,
    });
    g.nodes.push(NodeSpec {
        id: 2,
        kind: NodeKind::MidiInput,
    });
    g.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::MidiMerge,
    });
    g.nodes.push(NodeSpec {
        id: 4,
        kind: NodeKind::MidiNoteSplit { split_note: 60 },
    });
    g.nodes.push(NodeSpec {
        id: 5,
        kind: NodeKind::MidiOutput,
    });
    g.nodes.push(NodeSpec {
        id: 6,
        kind: NodeKind::MidiOutput,
    });
    g.nodes.push(NodeSpec {
        id: 7,
        kind: NodeKind::Output,
    });
    // in1 -> merge.in-1, in2 -> merge.in-2, merge -> split, split.low (0) -> out5, split.high (1) -> out6
    g.connections.push(Connection {
        from: 1,
        output_port: 0,
        to: 3,
        input_port: 0,
    });
    g.connections.push(Connection {
        from: 2,
        output_port: 0,
        to: 3,
        input_port: 1,
    });
    g.connections.push(Connection {
        from: 3,
        output_port: 0,
        to: 4,
        input_port: 0,
    });
    g.connections.push(Connection {
        from: 4,
        output_port: 0,
        to: 5,
        input_port: 0,
    });
    g.connections.push(Connection {
        from: 4,
        output_port: 1,
        to: 6,
        input_port: 0,
    });

    let mut plan = g.compile(48_000.0, 128).unwrap();
    let silence = [0.0f32; 128];
    let mut ol = [0.0f32; 128];
    let mut or = [0.0f32; 128];

    // Send bass note (48) on input 1 and lead note (72) on input 2, plus overlapping note 60 on both!
    let events = [
        TimedEvent {
            offset: 4,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 48,
                velocity: 100,
            },
        },
        TimedEvent {
            offset: 8,
            node: 2,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 72,
                velocity: 110,
            },
        },
        TimedEvent {
            offset: 12,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 90,
            },
        },
        TimedEvent {
            offset: 16,
            node: 2,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 95,
            },
        },
    ];
    plan.process_with_events([&silence, &silence], [&mut ol, &mut or], &events)
        .unwrap();
    let out = plan.midi_output_events();
    // Note 48 (<60) -> MidiOutput 5; Note 72 (>=60) -> MidiOutput 6; Note 60 deduplicated once -> MidiOutput 6!
    assert_eq!(
        out.len(),
        3,
        "MidiMerge must deduplicate held note 60 across two inputs"
    );
    assert_eq!(out[0].node, 5);
    assert_eq!(out[0].offset, 4);
    assert_eq!(out[1].node, 6);
    assert_eq!(out[1].offset, 8);
    assert_eq!(out[2].node, 6);
    assert_eq!(out[2].offset, 12);
}

#[test]
fn green_proof_feedback_zone_single_sample_graph_node() {
    let mut g = GraphDescription::default();
    g.nodes.push(NodeSpec {
        id: 1,
        kind: NodeKind::InputRaw,
    });
    g.nodes.push(NodeSpec {
        id: 2,
        kind: NodeKind::FeedbackZone {
            max_delay_samples: 64,
        },
    });
    g.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::Output,
    });
    g.connections.push(Connection {
        from: 1,
        output_port: 0,
        to: 2,
        input_port: 0,
    });
    g.connections.push(Connection {
        from: 2,
        output_port: 0,
        to: 3,
        input_port: 0,
    });
    let mut plan = g.compile(48_000.0, 64).unwrap();
    assert!(plan.set_parameter(2, 0, 1.0)); // 1-sample delay
    assert!(plan.set_parameter(2, 1, 0.5)); // feedback = 0.5
    let mut imp = [0.0f32; 64];
    imp[0] = 1.0;
    let mut ol = [0.0f32; 64];
    let mut or = [0.0f32; 64];
    plan.process([&imp, &imp], [&mut ol, &mut or]);
    for (n, &sample) in ol.iter().enumerate().take(16) {
        let expected = 0.5f32.powi(n as i32);
        assert!(
            (sample - expected).abs() < 1e-5,
            "FeedbackZone graph node sample {n}: got {sample}, expected {expected}",
        );
    }
}

#[path = "wave1_verification/output_pdc.rs"]
mod output_pdc;

#[path = "support/rt_counter.rs"]
mod rt_counter;
