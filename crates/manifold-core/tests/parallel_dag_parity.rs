//! Wave 2 parallel DAG parity suite:
//! - bit-exact `to_bits()` parity between sequential `process()` and
//!   `ExecutionPlan::process_parallel` / `process_parallel_with_events`
//!   across 1, 2, 4, and 8 worker threads
//! - PDC, FeedbackSend/FeedbackReturn, CvFeedback, VoiceAllocator voice lanes,
//!   idle_sleep, and live `set_route_from()` route edits
//! - real wall-clock multi-core speedup on a wide 64-track graph in release

use std::sync::Arc;
use std::time::Instant;

use manifold_core::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, NodeRegistry,
};
use manifold_core::events::{EventError, EventKind, TimedEvent};
use manifold_core::graph::{
    AudioWorkerPool, Connection, GraphDescription, GraphError, NodeKind, NodeSpec,
};
use manifold_core::io::{
    AudioBus, InputBinding, InputBuffers, InputChannel, IoError, IoLayout, OutputBuffers,
    OutputChannel,
};

fn connect(from: u64, from_port: usize, to: u64, to_port: usize) -> Connection {
    Connection {
        from,
        output_port: from_port,
        to,
        input_port: to_port,
    }
}

fn node(id: u64, kind: NodeKind) -> NodeSpec {
    NodeSpec { id, kind }
}

fn assert_bit_exact(reference: &[Vec<f32>], candidate: &[Vec<f32>], label: &str) {
    assert_eq!(reference.len(), candidate.len(), "{label}: channel count");
    let mut max_abs_diff = 0.0f32;
    for (ch, (expected, actual)) in reference.iter().zip(candidate).enumerate() {
        assert_eq!(expected.len(), actual.len(), "{label}: channel {ch} length");
        for (index, (&a, &b)) in expected.iter().zip(actual).enumerate() {
            if a.to_bits() != b.to_bits() {
                panic!(
                    "{label}: bit mismatch at channel {ch} sample {index}: seq={a} ({:#010x}) par={b} ({:#010x})",
                    a.to_bits(),
                    b.to_bits()
                );
            }
            max_abs_diff = max_abs_diff.max((a - b).abs());
        }
    }
    assert_eq!(max_abs_diff, 0.0, "{label}: max_abs_diff must be zero");
}

fn build_64_track_graph() -> GraphDescription {
    const TRACKS: usize = 64;
    let mut graph = GraphDescription::default();
    for track in 0..TRACKS {
        let base = 1000 + track as u64 * 4;
        graph.nodes.push(node(
            base,
            NodeKind::Oscillator {
                frequency: 55.0 + track as f32 * 7.3,
                amplitude: 0.8,
                waveform: (track % 4) as u32,
            },
        ));
        graph.nodes.push(node(base + 1, NodeKind::Svf));
        graph
            .nodes
            .push(node(base + 2, NodeKind::Delay { max_delay_ms: 80.0 }));
        graph
            .nodes
            .push(node(base + 3, NodeKind::FixedGain { gain: 0.35 }));
        graph.connections.push(connect(base, 0, base + 1, 0));
        graph.connections.push(connect(base + 1, 0, base + 2, 0));
        graph.connections.push(connect(base + 2, 0, base + 3, 0));
    }
    let mixer_id = 5000;
    graph.nodes.push(node(
        mixer_id,
        NodeKind::Mixer {
            inputs: TRACKS,
            gains: vec![0.035; TRACKS],
            pans: (0..TRACKS)
                .map(|track| ((track as f32 / TRACKS as f32) * 2.0 - 1.0) * 0.8)
                .collect(),
            master: 1.0,
        },
    ));
    for track in 0..TRACKS {
        let base = 1000 + track as u64 * 4;
        graph
            .connections
            .push(connect(base + 3, 0, mixer_id, track));
    }
    let output = 6000;
    graph.nodes.push(node(output, NodeKind::Output));
    graph.connections.push(connect(mixer_id, 0, output, 0));
    graph
}

fn configure_64_track_plan(plan: &mut manifold_core::graph::ExecutionPlan) {
    for track in 0..64u64 {
        let delay = 1000 + track * 4 + 2;
        assert!(plan.set_parameter(delay, 0, 2.0));
    }
}

#[test]
fn parallel_64_track_mix_is_bit_exact_across_1_2_4_8_workers() {
    const FRAMES: usize = 256;
    const BLOCKS: usize = 32;
    let graph = build_64_track_graph();
    let input = vec![0.0f32; FRAMES];

    let mut sequential = graph.compile(48_000.0, FRAMES).unwrap();
    configure_64_track_plan(&mut sequential);
    let mut seq_channels = [vec![0.0f32; FRAMES * BLOCKS], vec![0.0f32; FRAMES * BLOCKS]];
    for block in 0..BLOCKS {
        let start = block * FRAMES;
        let [seq_left, seq_right] = &mut seq_channels;
        sequential.process(
            [&input, &input],
            [
                &mut seq_left[start..start + FRAMES],
                &mut seq_right[start..start + FRAMES],
            ],
        );
    }
    let rms = |samples: &[f32]| -> f32 {
        (samples.iter().map(|value| value * value).sum::<f32>() / samples.len() as f32).sqrt()
    };
    let seq_rms = rms(&seq_channels[0]).max(rms(&seq_channels[1]));
    assert!(
        seq_rms > 0.01,
        "64-track master mix must be non-silent, got rms {seq_rms}"
    );

    for workers in [1usize, 2, 4, 8] {
        let mut parallel = graph.compile(48_000.0, FRAMES).unwrap();
        configure_64_track_plan(&mut parallel);
        let pool = AudioWorkerPool::new(workers);
        let mut par_channels = [vec![0.0f32; FRAMES * BLOCKS], vec![0.0f32; FRAMES * BLOCKS]];
        for block in 0..BLOCKS {
            let start = block * FRAMES;
            let [par_left, par_right] = &mut par_channels;
            parallel.process_parallel(
                &pool,
                [&input, &input],
                [
                    &mut par_left[start..start + FRAMES],
                    &mut par_right[start..start + FRAMES],
                ],
                FRAMES,
            );
        }
        assert_bit_exact(
            &seq_channels,
            &par_channels,
            &format!("64-track {workers}T"),
        );
    }
}

fn build_polyphonic_graph() -> GraphDescription {
    let voices = 4usize;
    let mut graph = GraphDescription::default();
    graph.nodes.push(node(1, NodeKind::MidiInput));
    graph
        .nodes
        .push(node(2, NodeKind::VoiceAllocator { voices }));
    graph.nodes.push(node(3, NodeKind::VoiceSynth));
    graph.connections.push(connect(1, 0, 2, 0));
    graph.connections.push(connect(1, 0, 3, 0));
    for voice in 0..voices {
        let base = 100 + voice as u64 * 10;
        graph.nodes.push(node(
            base,
            NodeKind::Oscillator {
                frequency: 110.0,
                amplitude: 0.5,
                waveform: 0,
            },
        ));
        graph.nodes.push(node(base + 1, NodeKind::Svf));
        graph.nodes.push(node(base + 2, NodeKind::AdsrEnvelope));
        graph.nodes.push(node(base + 3, NodeKind::CvFeedback));
        graph.connections.push(connect(base + 2, 1, base + 3, 0));
        graph.connections.push(connect(base + 3, 0, 2, 1 + voice));
    }
    graph.nodes.push(node(
        50,
        NodeKind::Mixer {
            inputs: voices,
            gains: vec![0.25; voices],
            pans: vec![0.0; voices],
            master: 1.0,
        },
    ));
    graph.nodes.push(node(
        51,
        NodeKind::Sum2 {
            gain_a: 1.0,
            gain_b: 0.5,
        },
    ));
    graph.nodes.push(node(52, NodeKind::Output));
    let osc_port = NodeKind::Oscillator {
        frequency: 110.0,
        amplitude: 0.5,
        waveform: 0,
    };
    let signal_inputs = |kind: &NodeKind| kind.input_port_count() - kind.parameter_port_count();
    let frequency_port = signal_inputs(&osc_port)
        + osc_port
            .parameter_port_ids()
            .iter()
            .position(|id| *id == 1)
            .unwrap();
    let adsr = NodeKind::AdsrEnvelope;
    let gate_port = signal_inputs(&adsr)
        + adsr
            .parameter_port_ids()
            .iter()
            .position(|id| *id == 4)
            .unwrap();
    for voice in 0..voices {
        let base = 100 + voice as u64 * 10;
        let lane = voice * 4;
        graph
            .connections
            .push(connect(2, lane + 2, base, frequency_port));
        graph
            .connections
            .push(connect(2, lane, base + 2, gate_port));
        graph.connections.push(connect(base, 0, base + 1, 0));
        graph.connections.push(connect(base + 1, 0, base + 2, 0));
        graph.connections.push(connect(base + 2, 0, 50, voice));
    }
    graph.connections.push(connect(50, 0, 51, 0));
    graph.connections.push(connect(3, 0, 51, 1));
    graph.connections.push(connect(51, 0, 52, 0));
    graph
}

fn configure_polyphonic_plan(plan: &mut manifold_core::graph::ExecutionPlan) {
    for voice in 0..4u64 {
        let base = 100 + voice * 10;
        let adsr = base + 2;
        assert!(plan.set_parameter(adsr, 0, 0.002));
        assert!(plan.set_parameter(adsr, 1, 0.03));
        assert!(plan.set_parameter(adsr, 2, 0.6));
        assert!(plan.set_parameter(adsr, 3, 0.01));
    }
}

#[test]
fn polyphonic_voice_lanes_midi_irregular_partitions_are_bit_exact() {
    let graph = build_polyphonic_graph();
    let block_sizes = [17usize, 64, 113, 29, 128];
    let max_frames = 128usize;
    let schedule: Vec<(u64, EventKind)> = vec![
        (
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 48,
                velocity: 100,
            },
        ),
        (
            22,
            EventKind::NoteOn {
                channel: 0,
                note: 55,
                velocity: 90,
            },
        ),
        (
            31,
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 110,
            },
        ),
        (
            88,
            EventKind::NoteOff {
                channel: 0,
                note: 48,
            },
        ),
        (
            140,
            EventKind::NoteOn {
                channel: 0,
                note: 72,
                velocity: 95,
            },
        ),
        (230, EventKind::AllNotesOff),
    ];
    let total_frames: usize = 900;
    let events_for = |block_start: usize, block_frames: usize| -> Vec<TimedEvent> {
        schedule
            .iter()
            .filter(|(frame, _)| {
                (*frame as usize) >= block_start && (*frame as usize) < block_start + block_frames
            })
            .map(|(frame, kind)| TimedEvent {
                offset: *frame as usize - block_start,
                node: 1,
                kind: *kind,
            })
            .collect()
    };

    let mut sequential = graph.compile(48_000.0, max_frames).unwrap();
    configure_polyphonic_plan(&mut sequential);
    let mut seq_l = Vec::new();
    let mut seq_r = Vec::new();
    let mut start = 0usize;
    let mut partition = 0usize;
    while start < total_frames {
        let frames = block_sizes[partition % block_sizes.len()].min(total_frames - start);
        partition += 1;
        let input = vec![0.0f32; frames];
        let mut left = vec![0.0f32; frames];
        let mut right = vec![0.0f32; frames];
        let events = events_for(start, frames);
        sequential
            .process_with_events([&input, &input], [&mut left, &mut right], &events)
            .unwrap();
        seq_l.extend_from_slice(&left);
        seq_r.extend_from_slice(&right);
        start += frames;
    }
    let seq_channels = vec![seq_l, seq_r];
    let peak = seq_channels[0]
        .iter()
        .chain(&seq_channels[1])
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    assert!(
        peak > 0.01,
        "polyphonic graph must produce audio, peak {peak}"
    );

    for workers in [1usize, 2, 4] {
        let mut parallel = graph.compile(48_000.0, max_frames).unwrap();
        configure_polyphonic_plan(&mut parallel);
        let pool = AudioWorkerPool::new(workers);
        let mut par_l = Vec::new();
        let mut par_r = Vec::new();
        let mut start = 0usize;
        let mut partition = 0usize;
        while start < total_frames {
            let frames = block_sizes[partition % block_sizes.len()].min(total_frames - start);
            partition += 1;
            let input = vec![0.0f32; frames];
            let mut left = vec![0.0f32; frames];
            let mut right = vec![0.0f32; frames];
            let events = events_for(start, frames);
            parallel
                .process_parallel_with_events(
                    &pool,
                    [&input, &input],
                    [&mut left, &mut right],
                    &events,
                    frames,
                )
                .unwrap();
            par_l.extend_from_slice(&left);
            par_r.extend_from_slice(&right);
            start += frames;
        }
        assert_bit_exact(
            &seq_channels,
            &[par_l, par_r],
            &format!("polyphonic {workers}T"),
        );
    }
}

struct FixedDelayNode {
    delay: usize,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
}

impl CustomNode for FixedDelayNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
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
}

struct FixedDelayFactory {
    spec: CustomNodeSpec,
    delay: usize,
}

impl FixedDelayFactory {
    fn new(delay: usize) -> Self {
        Self {
            spec: delay_spec(),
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
    ) -> Result<Box<dyn CustomNode>, manifold_node::GraphError> {
        let cap = (self.delay + 1).max(2);
        Ok(Box::new(FixedDelayNode {
            delay: self.delay,
            buf_l: vec![0.0; cap],
            buf_r: vec![0.0; cap],
            write: 0,
        }))
    }
}

fn delay_spec() -> CustomNodeSpec {
    CustomNodeSpec {
        type_id: "test/parallel-fixed-delay".into(),
        display_name: "Fixed Delay".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![],
    }
}

fn build_pdc_feedback_idle_graph() -> GraphDescription {
    let spec = Arc::new(delay_spec());
    let mut graph = GraphDescription::default();
    graph.nodes.push(node(1, NodeKind::InputRaw));
    graph.nodes.push(node(
        2,
        NodeKind::Custom {
            spec: spec.clone(),
            config: CustomNodeConfig::new(),
        },
    ));
    graph.nodes.push(node(3, NodeKind::FixedGain { gain: 0.5 }));
    graph.nodes.push(node(
        4,
        NodeKind::Sum2 {
            gain_a: 0.5,
            gain_b: 0.5,
        },
    ));
    graph.nodes.push(node(
        5,
        NodeKind::FeedbackReturn {
            bus_id: 0,
            max_delay_ms: 200.0,
        },
    ));
    graph.nodes.push(node(
        6,
        NodeKind::FeedbackSend {
            bus_id: 0,
            max_delay_ms: 200.0,
        },
    ));
    graph.nodes.push(node(
        7,
        NodeKind::Sum2 {
            gain_a: 0.7,
            gain_b: 0.5,
        },
    ));
    graph.nodes.push(node(8, NodeKind::CvFeedback));
    graph.nodes.push(node(
        9,
        NodeKind::Lfo {
            waveform: 0,
            rate: 5.0,
        },
    ));
    graph.nodes.push(node(
        10,
        NodeKind::ModulatedGain {
            base: 0.6,
            depth: 0.25,
        },
    ));
    graph
        .nodes
        .push(node(11, NodeKind::FixedGain { gain: 0.8 }));
    graph
        .nodes
        .push(node(12, NodeKind::FixedGain { gain: 0.3 }));
    graph
        .nodes
        .push(node(13, NodeKind::LinearBlend { mix: 0.65 }));
    graph.nodes.push(node(14, NodeKind::Output));
    graph.nodes.push(node(15, NodeKind::Gain { gain: 1.0 }));
    graph
        .nodes
        .push(node(16, NodeKind::LinearBlend { mix: 0.0 }));
    graph.connections.push(connect(1, 0, 2, 0));
    graph.connections.push(connect(1, 0, 3, 0));
    graph.connections.push(connect(2, 0, 4, 0));
    graph.connections.push(connect(3, 0, 4, 1));
    graph.connections.push(connect(7, 0, 6, 0));
    graph.connections.push(connect(4, 0, 7, 0));
    graph.connections.push(connect(5, 0, 7, 1));
    graph.connections.push(connect(9, 0, 8, 0));
    graph.connections.push(connect(7, 0, 10, 0));
    graph.connections.push(connect(8, 0, 10, 1));
    graph.connections.push(connect(10, 0, 11, 0));
    graph.connections.push(connect(10, 0, 12, 0));
    graph.connections.push(connect(11, 0, 13, 0));
    graph.connections.push(connect(12, 0, 13, 1));
    graph.connections.push(connect(1, 0, 15, 0));
    graph.connections.push(connect(13, 0, 16, 0));
    graph.connections.push(connect(15, 0, 16, 1));
    graph.connections.push(connect(16, 0, 14, 0));
    graph
}

#[test]
fn pdc_feedback_cvfeedback_and_idle_sleep_match_bit_exact() {
    let mut registry = NodeRegistry::new();
    registry.register(FixedDelayFactory::new(7)).unwrap();
    let graph = build_pdc_feedback_idle_graph();
    let compile = |registry: &NodeRegistry| {
        graph
            .compile_with_registry(48_000.0, 64, false, None, registry)
            .unwrap()
    };
    let configure = |plan: &mut manifold_core::graph::ExecutionPlan| {
        plan.set_idle_sleep(true);
        assert!(plan.set_parameter(5, 0, 1.0));
        assert!(plan.set_parameter(5, 1, 0.7));
        assert!(plan.set_parameter(6, 0, 0.8));
    };
    const FRAMES: usize = 64;
    const BLOCKS: usize = 24;
    let total = FRAMES * BLOCKS;
    let input: Vec<f32> = (0..total)
        .map(|index| {
            if index == 0 {
                1.0
            } else {
                (index as f32 * 0.037).sin() * 0.25
            }
        })
        .collect();
    let mut sequential = compile(&registry);
    configure(&mut sequential);
    let mut seq_channels = [vec![0.0f32; total], vec![0.0f32; total]];
    for block in 0..BLOCKS {
        let start = block * FRAMES;
        let [left, right] = &mut seq_channels;
        sequential.process(
            [&input[start..start + FRAMES], &input[start..start + FRAMES]],
            [
                &mut left[start..start + FRAMES],
                &mut right[start..start + FRAMES],
            ],
        );
    }

    for workers in [1usize, 2, 4] {
        let mut parallel = compile(&registry);
        configure(&mut parallel);
        let pool = AudioWorkerPool::new(workers);
        let mut par_channels = [vec![0.0f32; total], vec![0.0f32; total]];
        for block in 0..BLOCKS {
            let start = block * FRAMES;
            let [left, right] = &mut par_channels;
            parallel.process_parallel(
                &pool,
                [&input[start..start + FRAMES], &input[start..start + FRAMES]],
                [
                    &mut left[start..start + FRAMES],
                    &mut right[start..start + FRAMES],
                ],
                FRAMES,
            );
        }
        assert_bit_exact(
            &seq_channels,
            &par_channels,
            &format!("pdc/feedback/idle {workers}T"),
        );
    }
}

#[test]
fn live_set_route_from_mid_stream_keeps_parallel_parity() {
    let mut graph = GraphDescription::default();
    graph.nodes.push(node(1, NodeKind::InputRaw));
    graph.nodes.push(node(
        2,
        NodeKind::Oscillator {
            frequency: 220.0,
            amplitude: 0.7,
            waveform: 0,
        },
    ));
    graph.nodes.push(node(3, NodeKind::FixedGain { gain: 0.5 }));
    graph
        .nodes
        .push(node(4, NodeKind::FixedGain { gain: 0.25 }));
    graph.nodes.push(node(
        5,
        NodeKind::Sum2 {
            gain_a: 1.0,
            gain_b: 1.0,
        },
    ));
    graph.nodes.push(node(6, NodeKind::Output));
    graph.connections.push(connect(1, 0, 3, 0));
    graph.connections.push(connect(1, 0, 4, 0));
    graph.connections.push(connect(3, 0, 5, 0));
    graph.connections.push(connect(4, 0, 5, 1));
    graph.connections.push(connect(5, 0, 6, 0));

    let mut sequential = graph.compile_patchable(48_000.0, 64).unwrap();
    let mut parallel = graph.compile_patchable(48_000.0, 64).unwrap();
    assert!(parallel.parallel_dag_max_width() > 1);
    let pool = AudioWorkerPool::new(4);
    const FRAMES: usize = 64;
    let input: Vec<f32> = (0..4096)
        .map(|index| (index as f32 * 0.021).sin() * 0.4)
        .collect();
    let mut offset = 0usize;
    let mut seq_l = Vec::new();
    let mut seq_r = Vec::new();
    let mut par_l = Vec::new();
    let mut par_r = Vec::new();
    let mut run_blocks = |blocks: usize,
                          seq: &mut manifold_core::graph::ExecutionPlan,
                          par: &mut manifold_core::graph::ExecutionPlan| {
        for _ in 0..blocks {
            let frames = FRAMES;
            let slice = &input[offset..offset + frames];
            let mut sl = vec![0.0f32; frames];
            let mut sr = vec![0.0f32; frames];
            let mut pl = vec![0.0f32; frames];
            let mut pr = vec![0.0f32; frames];
            seq.process([slice, slice], [&mut sl, &mut sr]);
            par.process_parallel(&pool, [slice, slice], [&mut pl, &mut pr], frames);
            assert_eq!(sl, pl);
            assert_eq!(sr, pr);
            seq_l.extend_from_slice(&sl);
            seq_r.extend_from_slice(&sr);
            par_l.extend_from_slice(&pl);
            par_r.extend_from_slice(&pr);
            offset += frames;
        }
    };
    run_blocks(3, &mut sequential, &mut parallel);
    assert!(parallel.set_route(5, 1, Some(2)).is_ok());
    assert!(sequential.set_route(5, 1, Some(2)).is_ok());
    assert!(parallel.parallel_dag_max_width() > 1);
    run_blocks(3, &mut sequential, &mut parallel);
    assert!(parallel.set_route(3, 0, None).is_ok());
    assert!(sequential.set_route(3, 0, None).is_ok());
    run_blocks(2, &mut sequential, &mut parallel);
    assert!(parallel.set_route(5, 1, Some(4)).is_ok());
    assert!(sequential.set_route(5, 1, Some(4)).is_ok());
    assert!(parallel.set_route(6, 0, Some(3)).is_ok());
    assert!(sequential.set_route(6, 0, Some(3)).is_ok());
    run_blocks(2, &mut sequential, &mut parallel);
    let width_before = parallel.parallel_dag_max_width();
    assert!(matches!(
        parallel.set_route_from(3, 0, Some((5, 0))),
        Err(GraphError::Cycle)
    ));
    assert!(matches!(
        sequential.set_route_from(3, 0, Some((5, 0))),
        Err(GraphError::Cycle)
    ));
    assert_eq!(parallel.parallel_dag_max_width(), width_before);
    assert!(matches!(
        parallel.set_route_from(999, 0, None),
        Err(GraphError::MissingNode(999))
    ));
    assert!(matches!(
        sequential.set_route_from(999, 0, None),
        Err(GraphError::MissingNode(999))
    ));
    assert_eq!(parallel.parallel_dag_max_width(), width_before);
    run_blocks(2, &mut sequential, &mut parallel);
    assert_eq!(seq_l, par_l);
    assert_eq!(seq_r, par_r);
    assert_bit_exact(
        &[seq_l, seq_r],
        &[par_l, par_r],
        "live set_route_from parity",
    );
}

fn build_heavy_64_track_graph() -> GraphDescription {
    const TRACKS: usize = 64;
    let mut graph = GraphDescription::default();
    for track in 0..TRACKS {
        let base = 1000 + track as u64 * 8;
        graph.nodes.push(node(
            base,
            NodeKind::Oscillator {
                frequency: 55.0 + track as f32 * 5.1,
                amplitude: 0.8,
                waveform: (track % 3) as u32,
            },
        ));
        graph.nodes.push(node(base + 1, NodeKind::Svf));
        graph.nodes.push(node(base + 2, NodeKind::Svf));
        graph
            .nodes
            .push(node(base + 3, NodeKind::Delay { max_delay_ms: 60.0 }));
        graph.nodes.push(node(base + 4, NodeKind::Svf));
        graph
            .nodes
            .push(node(base + 5, NodeKind::Delay { max_delay_ms: 40.0 }));
        graph.nodes.push(node(
            base + 6,
            NodeKind::ModulatedGain {
                base: 0.5,
                depth: 0.4,
            },
        ));
        graph
            .nodes
            .push(node(base + 7, NodeKind::FixedGain { gain: 0.04 }));
        graph.connections.push(connect(base, 0, base + 1, 0));
        graph.connections.push(connect(base + 1, 0, base + 2, 0));
        graph.connections.push(connect(base + 2, 0, base + 3, 0));
        graph.connections.push(connect(base + 3, 0, base + 4, 0));
        graph.connections.push(connect(base + 4, 0, base + 5, 0));
        graph.connections.push(connect(base + 5, 0, base + 6, 0));
        graph.connections.push(connect(base + 6, 0, base + 7, 0));
    }
    // Per-track slow LFO into the ModulatedGain CV port, built in a second pass
    // so each track's DSP chain remains wide and independent.
    for track in 0..TRACKS {
        let base = 1000 + track as u64 * 8;
        let lfo_id = 3000 + track as u64;
        graph.nodes.push(node(
            lfo_id,
            NodeKind::Lfo {
                waveform: 0,
                rate: 0.5 + track as f32 * 0.13,
            },
        ));
        graph.connections.push(connect(lfo_id, 0, base + 6, 1));
    }
    let mixer_id = 5000;
    graph.nodes.push(node(
        mixer_id,
        NodeKind::Mixer {
            inputs: TRACKS,
            gains: vec![0.03; TRACKS],
            pans: (0..TRACKS)
                .map(|track| ((track as f32 / TRACKS as f32) * 2.0 - 1.0) * 0.8)
                .collect(),
            master: 1.0,
        },
    ));
    for track in 0..TRACKS {
        let base = 1000 + track as u64 * 8;
        graph
            .connections
            .push(connect(base + 7, 0, mixer_id, track));
    }
    graph.nodes.push(node(6000, NodeKind::Output));
    graph.connections.push(connect(mixer_id, 0, 6000, 0));
    graph
}

#[test]
fn process_parallel_sidechain_and_io_match_sequential_bit_exact() {
    let mut graph = GraphDescription::default();
    graph.nodes.push(node(1, NodeKind::InputRaw));
    graph.nodes.push(node(2, NodeKind::InputSidechain));
    graph.nodes.push(node(3, NodeKind::FixedGain { gain: 0.6 }));
    graph
        .nodes
        .push(node(4, NodeKind::FixedGain { gain: 0.25 }));
    graph.nodes.push(node(
        5,
        NodeKind::Sum2 {
            gain_a: 0.8,
            gain_b: 1.0,
        },
    ));
    graph.nodes.push(node(6, NodeKind::Output));
    graph.connections.push(connect(1, 0, 3, 0));
    graph.connections.push(connect(2, 0, 4, 0));
    graph.connections.push(connect(3, 0, 5, 0));
    graph.connections.push(connect(4, 0, 5, 1));
    graph.connections.push(connect(5, 0, 6, 0));
    const FRAMES: usize = 96;
    let input: Vec<f32> = (0..FRAMES).map(|i| (i as f32 * 0.07).sin() * 0.5).collect();
    let sidechain: Vec<f32> = (0..FRAMES).map(|i| (i as f32 * 0.11).cos() * 0.3).collect();
    let mut sequential = graph.compile(48_000.0, FRAMES).unwrap();
    let mut parallel = graph.compile(48_000.0, FRAMES).unwrap();
    let pool = AudioWorkerPool::new(4);
    let mut seq_l = vec![0.0f32; FRAMES];
    let mut seq_r = vec![0.0f32; FRAMES];
    let mut par_l = vec![0.0f32; FRAMES];
    let mut par_r = vec![0.0f32; FRAMES];
    for block in 0..6 {
        let phase = block as f32 * 0.17;
        let in_buf: Vec<f32> = input.iter().map(|v| v + phase).collect();
        let sc_buf: Vec<f32> = sidechain.iter().map(|v| v - phase * 0.5).collect();
        sequential.process_with_sidechain(
            [&in_buf, &in_buf],
            [&sc_buf, &sc_buf],
            [&mut seq_l, &mut seq_r],
        );
        parallel.process_parallel_with_sidechain(
            &pool,
            [&in_buf, &in_buf],
            [&sc_buf, &sc_buf],
            [&mut par_l, &mut par_r],
            FRAMES,
        );
        assert_bit_exact(
            &[seq_l.clone(), seq_r.clone()],
            &[par_l.clone(), par_r.clone()],
            "sidechain",
        );
    }

    let layout = IoLayout {
        version: 1,
        inputs: vec![AudioBus {
            id: "in".into(),
            name: "In".into(),
            channels: 2,
            optional: false,
        }],
        outputs: vec![AudioBus {
            id: "out".into(),
            name: "Out".into(),
            channels: 2,
            optional: false,
        }],
        input_bindings: vec![
            InputBinding {
                node: 1,
                channels: [
                    Some(InputChannel { bus: 0, channel: 0 }),
                    Some(InputChannel { bus: 0, channel: 1 }),
                ],
            },
            InputBinding {
                node: 2,
                channels: [
                    Some(InputChannel { bus: 0, channel: 0 }),
                    Some(InputChannel { bus: 0, channel: 1 }),
                ],
            },
        ],
        output_bindings: vec![
            Some(OutputChannel {
                node: 5,
                port: 0,
                channel: 0,
            }),
            Some(OutputChannel {
                node: 5,
                port: 0,
                channel: 1,
            }),
        ],
    };
    let mut seq_io = graph
        .compile_with_io(48_000.0, FRAMES, false, &layout)
        .unwrap();
    let mut par_io = graph
        .compile_with_io(48_000.0, FRAMES, false, &layout)
        .unwrap();
    let mut planar_in = vec![0.0f32; FRAMES * 2];
    for (frame, value) in input.iter().enumerate() {
        planar_in[frame] = *value;
        planar_in[FRAMES + frame] = -value * 0.5;
    }
    let mut seq_planar = vec![0.0f32; FRAMES * 2];
    let mut par_planar = vec![0.0f32; FRAMES * 2];
    seq_io
        .process_io_planar(&planar_in, &mut seq_planar, FRAMES, FRAMES, &[])
        .unwrap();
    let inputs = InputBuffers::Planar {
        samples: &planar_in,
        stride: FRAMES,
    };
    let mut outputs = OutputBuffers::Planar {
        samples: &mut par_planar,
        stride: FRAMES,
    };
    par_io
        .process_io_parallel(&pool, &inputs, &mut outputs, &[], FRAMES)
        .unwrap();
    assert_bit_exact(
        &[seq_planar.clone()],
        &[par_planar.clone()],
        "process_io_parallel",
    );
}

#[test]
fn subnormal_feedback_decay_is_bit_exact_with_worker_ftz_daz() {
    const TRACKS: usize = 16;
    const FRAMES: usize = 128;
    const BLOCKS: usize = 24;
    let mut graph = GraphDescription::default();
    graph.nodes.push(node(1, NodeKind::InputRaw));
    let mixer = 100u64;
    let output = 101u64;
    graph.nodes.push(node(
        mixer,
        NodeKind::Mixer {
            inputs: TRACKS,
            gains: vec![0.05; TRACKS],
            pans: vec![0.0; TRACKS],
            master: 0.5,
        },
    ));
    graph.nodes.push(node(output, NodeKind::Output));
    graph.connections.push(connect(mixer, 0, output, 0));
    for track in 0..TRACKS {
        let zone = 10 + track as u64;
        graph.nodes.push(node(
            zone,
            NodeKind::FeedbackZone {
                max_delay_samples: 64,
            },
        ));
        graph.connections.push(connect(1, 0, zone, 0));
        graph.connections.push(connect(zone, 0, mixer, track));
    }
    let configure = |plan: &mut manifold_core::graph::ExecutionPlan| {
        for track in 0..TRACKS {
            let zone = 10 + track as u64;
            assert!(plan.set_parameter(zone, 0, 1.0));
            assert!(plan.set_parameter(zone, 1, 0.85 + track as f32 * 0.005));
            assert!(plan.set_parameter(zone, 2, 24_000.0));
        }
    };
    let total = FRAMES * BLOCKS;
    let mut input = vec![0.0f32; total];
    input[0] = 1.0;
    let mut sequential = graph.compile(48_000.0, FRAMES).unwrap();
    configure(&mut sequential);
    let mut seq_channels = [vec![0.0f32; total], vec![0.0f32; total]];
    for block in 0..BLOCKS {
        let start = block * FRAMES;
        let [left, right] = &mut seq_channels;
        sequential.process(
            [&input[start..start + FRAMES], &input[start..start + FRAMES]],
            [
                &mut left[start..start + FRAMES],
                &mut right[start..start + FRAMES],
            ],
        );
    }
    let early_peak = seq_channels[0][..FRAMES]
        .iter()
        .fold(0.0f32, |peak, value| peak.max(value.abs()));
    assert!(early_peak > 0.01, "impulse must excite the zones");
    let tail_peak = seq_channels[0][total - FRAMES..]
        .iter()
        .fold(0.0f32, |peak, value| peak.max(value.abs()));
    assert_eq!(tail_peak, 0.0, "FTZ/DAZ tail must decay to exact silence");

    for workers in [1usize, 4] {
        let mut parallel = graph.compile(48_000.0, FRAMES).unwrap();
        configure(&mut parallel);
        let pool = AudioWorkerPool::new(workers);
        let mut par_channels = [vec![0.0f32; total], vec![0.0f32; total]];
        for block in 0..BLOCKS {
            let start = block * FRAMES;
            let [left, right] = &mut par_channels;
            parallel.process_parallel(
                &pool,
                [&input[start..start + FRAMES], &input[start..start + FRAMES]],
                [
                    &mut left[start..start + FRAMES],
                    &mut right[start..start + FRAMES],
                ],
                FRAMES,
            );
        }
        assert_bit_exact(
            &seq_channels,
            &par_channels,
            &format!("subnormal FTZ/DAZ {workers}T"),
        );
    }
}

#[test]
fn parallel_event_and_io_errors_are_returned_without_corrupting_output() {
    const FRAMES: usize = 64;
    // Event validation errors must be returned before touching output/state.
    let mut event_graph = GraphDescription::default();
    event_graph.nodes.push(node(1, NodeKind::MidiInput));
    event_graph.nodes.push(node(2, NodeKind::VoiceSynth));
    event_graph.nodes.push(node(3, NodeKind::Output));
    event_graph.connections.push(connect(1, 0, 2, 0));
    event_graph.connections.push(connect(2, 0, 3, 0));
    let mut plan = event_graph.compile(48_000.0, FRAMES).unwrap();
    let pool = AudioWorkerPool::new(4);
    let input = vec![0.0f32; FRAMES];
    let mut left = vec![123.0f32; FRAMES];
    let mut right = vec![-456.0f32; FRAMES];
    let unsorted = [
        TimedEvent {
            offset: 10,
            node: 1,
            kind: EventKind::AllNotesOff,
        },
        TimedEvent {
            offset: 5,
            node: 1,
            kind: EventKind::AllNotesOff,
        },
    ];
    assert_eq!(
        plan.process_parallel_with_events(
            &pool,
            [&input, &input],
            [&mut left, &mut right],
            &unsorted,
            FRAMES
        ),
        Err(EventError::Unsorted)
    );
    assert!(left.iter().all(|&value| value == 123.0));
    assert!(right.iter().all(|&value| value == -456.0));
    let out_of_range = [TimedEvent {
        offset: FRAMES,
        node: 1,
        kind: EventKind::AllNotesOff,
    }];
    assert_eq!(
        plan.process_parallel_with_events(
            &pool,
            [&input, &input],
            [&mut left, &mut right],
            &out_of_range,
            FRAMES
        ),
        Err(EventError::OffsetOutOfRange)
    );
    assert!(left.iter().all(|&value| value == 123.0));
    assert!(right.iter().all(|&value| value == -456.0));
    let unknown_target = [TimedEvent {
        offset: 0,
        node: 999,
        kind: EventKind::AllNotesOff,
    }];
    assert_eq!(
        plan.process_parallel_with_events(
            &pool,
            [&input, &input],
            [&mut left, &mut right],
            &unknown_target,
            FRAMES
        ),
        Err(EventError::UnknownTarget)
    );
    assert!(left.iter().all(|&value| value == 123.0));
    assert!(right.iter().all(|&value| value == -456.0));

    // Bad I/O shapes and invalid events return Err and preserve output storage.
    let mut io_graph = GraphDescription::default();
    io_graph.nodes.push(node(1, NodeKind::InputRaw));
    io_graph
        .nodes
        .push(node(2, NodeKind::FixedGain { gain: 0.5 }));
    io_graph.nodes.push(node(3, NodeKind::VoiceSynth));
    io_graph.nodes.push(node(4, NodeKind::MidiInput));
    io_graph.nodes.push(node(
        5,
        NodeKind::Sum2 {
            gain_a: 1.0,
            gain_b: 1.0,
        },
    ));
    io_graph.nodes.push(node(6, NodeKind::Output));
    io_graph.connections.push(connect(1, 0, 2, 0));
    io_graph.connections.push(connect(4, 0, 3, 0));
    io_graph.connections.push(connect(2, 0, 5, 0));
    io_graph.connections.push(connect(3, 0, 5, 1));
    io_graph.connections.push(connect(5, 0, 6, 0));
    let layout = IoLayout {
        version: 1,
        inputs: vec![AudioBus {
            id: "in".into(),
            name: "In".into(),
            channels: 2,
            optional: false,
        }],
        outputs: vec![AudioBus {
            id: "out".into(),
            name: "Out".into(),
            channels: 2,
            optional: false,
        }],
        input_bindings: vec![InputBinding {
            node: 1,
            channels: [
                Some(InputChannel { bus: 0, channel: 0 }),
                Some(InputChannel { bus: 0, channel: 1 }),
            ],
        }],
        output_bindings: vec![
            Some(OutputChannel {
                node: 5,
                port: 0,
                channel: 0,
            }),
            Some(OutputChannel {
                node: 5,
                port: 0,
                channel: 1,
            }),
        ],
    };
    let mut io_plan = io_graph
        .compile_with_io(48_000.0, FRAMES, false, &layout)
        .unwrap();
    let valid_input = vec![0.0f32; FRAMES * 2];
    let mut bad_output = vec![9.0f32; 8];
    let inputs = InputBuffers::Planar {
        samples: &valid_input,
        stride: FRAMES,
    };
    let mut outputs = OutputBuffers::Planar {
        samples: &mut bad_output,
        stride: FRAMES,
    };
    assert!(matches!(
        io_plan.process_io_parallel(&pool, &inputs, &mut outputs, &[], FRAMES),
        Err(IoError::BlockTooLarge)
    ));
    assert!(bad_output.iter().all(|&value| value == 9.0));

    let bad_input = vec![0.0f32; 8];
    let inputs = InputBuffers::Planar {
        samples: &bad_input,
        stride: FRAMES,
    };
    let mut good_output = vec![7.0f32; FRAMES * 2];
    let mut outputs = OutputBuffers::Planar {
        samples: &mut good_output,
        stride: FRAMES,
    };
    assert!(matches!(
        io_plan.process_io_parallel(&pool, &inputs, &mut outputs, &[], FRAMES),
        Err(IoError::BlockTooLarge)
    ));
    assert!(good_output.iter().all(|&value| value == 7.0));

    let inputs = InputBuffers::Planar {
        samples: &valid_input,
        stride: FRAMES,
    };
    let mut outputs = OutputBuffers::Planar {
        samples: &mut good_output,
        stride: FRAMES,
    };
    let unsorted_io = [
        TimedEvent {
            offset: 8,
            node: 4,
            kind: EventKind::AllNotesOff,
        },
        TimedEvent {
            offset: 2,
            node: 4,
            kind: EventKind::AllNotesOff,
        },
    ];
    assert_eq!(
        io_plan.process_io_parallel(&pool, &inputs, &mut outputs, &unsorted_io, FRAMES),
        Err(IoError::Event(EventError::Unsorted))
    );
    assert!(good_output.iter().all(|&value| value == 7.0));
}

#[test]
fn release_64_track_graph_shows_real_multi_core_speedup() {
    const FRAMES: usize = 256;
    const BLOCKS: usize = 512;
    let graph = build_heavy_64_track_graph();
    let mut sequential = graph.compile(48_000.0, FRAMES).unwrap();
    let mut parallel = graph.compile(48_000.0, FRAMES).unwrap();
    for track in 0..64u64 {
        let base = 1000 + track * 8;
        assert!(sequential.set_parameter(base + 3, 0, 2.0));
        assert!(parallel.set_parameter(base + 3, 0, 2.0));
        assert!(sequential.set_parameter(base + 5, 0, 1.5));
        assert!(parallel.set_parameter(base + 5, 0, 1.5));
    }
    let pool = AudioWorkerPool::new(4);
    let input = vec![0.0f32; FRAMES];
    let mut seq_l = vec![0.0f32; FRAMES];
    let mut seq_r = vec![0.0f32; FRAMES];
    let mut par_l = vec![0.0f32; FRAMES];
    let mut par_r = vec![0.0f32; FRAMES];
    // Warm both paths/workers without contaminating measured wall time.
    for _ in 0..16 {
        sequential.process([&input, &input], [&mut seq_l, &mut seq_r]);
        parallel.process_parallel(&pool, [&input, &input], [&mut par_l, &mut par_r], FRAMES);
    }
    let start = Instant::now();
    for _ in 0..BLOCKS {
        sequential.process([&input, &input], [&mut seq_l, &mut seq_r]);
    }
    std::hint::black_box((&seq_l, &seq_r));
    let seq_elapsed = start.elapsed();

    let start = Instant::now();
    for _ in 0..BLOCKS {
        parallel.process_parallel(&pool, [&input, &input], [&mut par_l, &mut par_r], FRAMES);
    }
    std::hint::black_box((&par_l, &par_r));
    let par_elapsed = start.elapsed();
    let speedup = seq_elapsed.as_secs_f64() / par_elapsed.as_secs_f64();
    eprintln!(
        "[PARALLEL SPEEDUP] 64-track heavy graph, {BLOCKS}x{FRAMES}: 1T sequential={seq_elapsed:?}, 4-worker={par_elapsed:?}, speedup={speedup:.2}x"
    );
    if !cfg!(debug_assertions)
        && std::thread::available_parallelism().map_or(1, |cores| cores.get()) >= 4
    {
        assert!(
            speedup > 1.5,
            "expected >1.5x multi-core speedup on 64-track graph, got {speedup:.2}x"
        );
    }
}
