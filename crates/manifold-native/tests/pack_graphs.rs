//! Graph behaviour of official pack nodes (fx, spectral, sampler, looper) as
//! `NodeKind::Custom` nodes through the `manifold-node-v1` port. These lived
//! beside the core graph tests while the packs were statically compiled into
//! `manifold-core`; the behaviour they pin is unchanged.

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_core::graph::{
    Connection, ExecutionPlan, GraphDescription, GraphError, NodeId, NodeKind, NodeSpec, SignalKind,
};
use manifold_core::node_catalog::{WORKSPACE_TYPES, workspace_type};
use manifold_native::{PackPort, packs};
use manifold_pack_spectral::sine_bank::{Partial, PartialSet};

/// An official pack node with explicit catalog constructor args.
fn pack_with(id: &str, a: f32, b: f32) -> NodeKind {
    let kind = workspace_type(id)
        .and_then(|entry| entry.node_kind(a, b, packs::official_registry()))
        .unwrap_or_else(|| panic!("unknown pack node {id}"));
    assert!(
        matches!(kind, NodeKind::Custom { .. }),
        "{id} is a pack node"
    );
    kind
}

/// An official pack node at its catalog constructor defaults.
fn pack(id: &str) -> NodeKind {
    let entry = workspace_type(id).unwrap();
    pack_with(id, entry.a as f32, entry.b as f32)
}

fn compile(
    graph: &GraphDescription,
    sample_rate: f32,
    frames: usize,
) -> Result<ExecutionPlan, GraphError> {
    packs::compile(
        graph,
        sample_rate,
        frames,
        false,
        None,
        &NodeRegistry::new(),
    )
}

/// Initial targets are the audible state at sample zero (what the built-in
/// kinds took as constructor arguments): apply them, then settle smoothing.
fn settle(plan: &mut ExecutionPlan, node: NodeId, parameters: &[(u32, f32)]) {
    for &(id, value) in parameters {
        assert!(
            plan.set_parameter(node, id, value),
            "node {node} parameter {id}"
        );
    }
    plan.reset_processing();
}

fn node(id: NodeId, kind: NodeKind) -> NodeSpec {
    NodeSpec { id, kind }
}

fn edge(from: NodeId, to: NodeId, input_port: usize) -> Connection {
    Connection {
        from,
        to,
        input_port,
        output_port: 0,
    }
}

fn port(from: NodeId, output_port: usize, to: NodeId, input_port: usize) -> Connection {
    Connection {
        from,
        output_port,
        to,
        input_port,
    }
}

fn process(plan: &mut ExecutionPlan, left: &[f32], right: &[f32]) -> [Vec<f32>; 2] {
    let mut out_left = vec![0.0; left.len()];
    let mut out_right = vec![0.0; right.len()];
    plan.process([left, right], [&mut out_left, &mut out_right]);
    [out_left, out_right]
}

fn signal_inputs(kind: &NodeKind) -> usize {
    kind.input_port_count() - kind.parameter_port_count()
}

#[test]
fn live_identity_transfer_continues_oscillator_lfo_mixer_and_distortion() {
    let description = |offset: NodeId, waveform: u32| GraphDescription {
        nodes: vec![
            node(3, NodeKind::Output),
            node(
                4 + offset,
                NodeKind::ExtendedOscillator {
                    frequency: 223.0,
                    amplitude: 0.4,
                    waveform,
                },
            ),
            node(
                5 + offset,
                NodeKind::Lfo {
                    rate: 3.7,
                    waveform: 0,
                },
            ),
            node(
                6 + offset,
                NodeKind::ModulatedGain {
                    base: 0.7,
                    depth: 0.2,
                },
            ),
            node(
                7 + offset,
                NodeKind::Mixer {
                    inputs: 9,
                    gains: vec![1.0; 9],
                    pans: vec![0.0; 9],
                    master: 0.8,
                },
            ),
            node(8 + offset, pack("distortion")),
        ],
        connections: vec![
            edge(4 + offset, 6 + offset, 0),
            edge(5 + offset, 6 + offset, 1),
            edge(6 + offset, 7 + offset, 0),
            edge(7 + offset, 8 + offset, 0),
            edge(8 + offset, 3, 0),
        ],
    };
    let prepared = |offset: NodeId, waveform: u32, rate: f32| {
        let mut plan = compile(&description(offset, waveform), rate, 128).unwrap();
        settle(&mut plan, 8 + offset, &[(0, 2.0), (1, 0.3), (2, 1.0)]);
        plan
    };
    let input = [0.0; 128];
    // Exercise each waveform (including RNG), all unison history, and
    // additive transitions while smoothing remains in flight.
    for waveform in 0..=7 {
        let mut old = prepared(0, waveform, 48_000.0);
        let controls = [
            (10, 8.0),
            (11, 61.0),
            (12, 0.8),
            (13, 1.0),
            (15, 0.2),
            (16, 0.3),
        ];
        for (id, value) in controls {
            assert!(old.set_parameter(4, id, value));
        }
        for _ in 0..7 {
            process(&mut old, &input, &input);
        }
        let mut next = prepared(10, waveform, 48_000.0);
        for (id, value) in controls {
            assert!(next.set_parameter(14, id, value));
        }
        // Candidate controls remain authoritative while sounding history
        // continues. Compare to making those same edits on the old plan.
        for (node, id, value) in [
            (4, 1, 391.0),
            (4, 2, 0.2),
            (4, 10, 3.0),
            (4, 13, 0.0),
            (5, 1, 5.3),
            (6, 0, 0.4),
            (7, 0, 0.5),
            (7, 33, 0.5),
            (8, 0, 6.0),
        ] {
            assert!(old.set_parameter(node, id, value));
            assert!(next.set_parameter(node + 10, id, value));
            assert_eq!(
                next.parameter_target(node + 10, id),
                old.parameter_target(node, id)
            );
        }
        let identity = [(14, 4), (15, 5), (16, 6), (17, 7), (18, 8)];
        assert_eq!(next.transfer_live_state_by_ids(&mut old, &identity), 5);
        let mut reset = prepared(10, waveform, 48_000.0);
        assert_eq!(reset.transfer_live_state_by_ids(&mut old, &[]), 0);
        let fresh = process(&mut reset, &input, &input);
        let continued = process(&mut old, &input, &input);
        assert_eq!(
            process(&mut next, &input, &input),
            continued,
            "waveform {waveform}"
        );
        assert_ne!(fresh, continued, "negative control waveform {waveform}");
        for _ in 0..4 {
            assert_eq!(
                process(&mut next, &input, &input),
                process(&mut old, &input, &input)
            );
        }
        let mut wrong_rate = prepared(10, waveform, 44_100.0);
        assert_eq!(
            wrong_rate.transfer_live_state_by_ids(&mut old, &identity),
            0
        );
    }
}

#[test]
fn renamed_widener_and_eq8_continue_their_filter_history() {
    let description = |eq_id, width_id| GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(3, NodeKind::Output),
            node(eq_id, pack("eq8")),
            node(width_id, pack("stereo-widener")),
        ],
        connections: vec![
            edge(1, eq_id, 0),
            edge(eq_id, width_id, 0),
            edge(width_id, 3, 0),
        ],
    };
    // A low band boost and a wide image: both keep filter memories.
    let voice = |plan: &mut ExecutionPlan, eq: NodeId, width: NodeId| {
        settle(
            plan,
            eq,
            &[(0, 1.0), (1, 1.0), (2, 120.0), (3, 9.0), (4, 2.0)],
        );
        settle(plan, width, &[(0, 1.8)]);
    };
    let mut old = compile(&description(5, 6), 48_000.0, 128).unwrap();
    voice(&mut old, 5, 6);
    let left: Vec<f32> = (0..128).map(|n| (n as f32 * 0.07).sin() * 0.4).collect();
    let right: Vec<f32> = (0..128).map(|n| (n as f32 * 0.11).cos() * -0.1).collect();
    for _ in 0..6 {
        process(&mut old, &left, &right);
    }
    let mut next = compile(&description(15, 16), 48_000.0, 128).unwrap();
    voice(&mut next, 15, 16);
    let mut fresh = compile(&description(15, 16), 48_000.0, 128).unwrap();
    voice(&mut fresh, 15, 16);
    assert_eq!(
        next.transfer_live_state_by_ids(&mut old, &[(15, 5), (16, 6)]),
        2
    );
    let continued = process(&mut old, &left, &right);
    assert_eq!(process(&mut next, &left, &right), continued);
    assert_ne!(
        process(&mut fresh, &left, &right),
        continued,
        "history matters"
    );
}

#[test]
fn stopped_loop_take_publishes_to_running_instrument() {
    let description = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(3, NodeKind::Output),
            node(4, NodeKind::MidiInput),
            node(5, pack("sample-instrument")),
            node(6, pack_with("loop-capture", 0.05, 1.0)),
            node(
                7,
                NodeKind::Sum2 {
                    gain_a: 1.0,
                    gain_b: 1.0,
                },
            ),
        ],
        connections: vec![
            edge(1, 6, 0),
            edge(4, 5, 0),
            edge(6, 7, 0),
            edge(5, 7, 1),
            edge(7, 3, 0),
        ],
    };
    let mut plan = compile(&description, 8_000.0, 16).unwrap();
    assert!(plan.load_sample_stereo(5, vec![1.0; 32], 8_000.0));
    assert!(plan.set_parameter(5, 2, 1.0));
    assert!(plan.set_parameter(5, 10, 0.0));
    assert!(!plan.publish_capture_to_instrument(6, 5));
    assert!(plan.set_parameter(6, 0, 1.0));
    let input = [0.25; 16];
    process(&mut plan, &input, &input);
    assert!(!plan.publish_capture_to_instrument(6, 5));
    assert!(plan.set_parameter(6, 0, 0.0));
    assert_eq!(plan.capture_length(6), Some(16));
    assert!(!plan.publish_capture_to_instrument(6, 3));
    assert!(plan.publish_capture_to_instrument(6, 5));
    let on = TimedEvent {
        offset: 0,
        node: 4,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        },
    };
    let silence = [0.0; 16];
    let mut left = [0.0; 16];
    let mut right = [0.0; 16];
    plan.process_with_events([&silence, &silence], [&mut left, &mut right], &[on])
        .unwrap();
    assert!(left.iter().all(|value| (value - 0.25).abs() < 1e-6));
    assert_eq!(right, left);
}

#[test]
fn sidechain_capture_reads_only_the_second_stereo_bus() {
    let description = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::InputSidechain),
            node(3, NodeKind::Output),
            node(6, pack_with("loop-capture", 0.05, 1.0)),
        ],
        connections: vec![edge(2, 6, 0), edge(6, 3, 0)],
    };
    let mut plan = compile(&description, 8_000.0, 16).unwrap();
    let main = [0.25; 16];
    let side_left = [0.75; 16];
    let side_right = [-0.5; 16];
    assert!(plan.set_parameter(6, 0, 1.0));
    let mut left = [0.0; 16];
    let mut right = [0.0; 16];
    plan.process_with_sidechain(
        [&main, &main],
        [&side_left, &side_right],
        [&mut left, &mut right],
    );
    assert_eq!(left, side_left);
    assert_eq!(right, side_right);
    assert!(plan.set_parameter(6, 0, 0.0));
    let mut copied = [0.0; 32];
    assert_eq!(plan.copy_capture_interleaved(6, 0, &mut copied), 16);
    assert_eq!(&copied[..4], &[0.75, -0.5, 0.75, -0.5]);
    let silent = process(&mut plan, &main, &main);
    assert_eq!(silent[0], vec![0.0; 16]);
}

#[test]
fn disconnected_retrospective_root_records_without_audible_input() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(3, NodeKind::Output),
            node(6, pack_with("retrospective-capture", 1.0, 0.0)),
        ],
        connections: vec![edge(1, 6, 0)],
    };
    let mut plan = compile(&graph, 100.0, 8).unwrap();
    assert_eq!(plan.node_count(), 3);
    assert_eq!(
        process(&mut plan, &[1., 2., 3.], &[4., 5., 6.]),
        [vec![0.; 3], vec![0.; 3]]
    );
    assert!(plan.begin_capture_staging(6, 5));
    assert_eq!(
        process(&mut plan, &[7.; 3], &[8.; 3]),
        [vec![0.; 3], vec![0.; 3]]
    );
    let mut stereo = [0.; 10];
    assert_eq!(plan.copy_capture_staged_interleaved(6, 0, &mut stereo), 5);
    assert_eq!(stereo, [0., 0., 0., 0., 1., 4., 2., 5., 3., 6.]);
}

#[test]
fn prepared_graph_reset_discards_reverb_tail_and_preserves_route() {
    let description = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, pack("reverb")),
            node(3, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0)],
    };
    let mut plan = compile(&description, 8_000.0, 128).unwrap();
    let mut fresh = compile(&description, 8_000.0, 128).unwrap();
    let mut impulse = [0.0; 128];
    impulse[0] = 1.0;
    process(&mut plan, &impulse, &impulse);
    let silence = [0.0; 128];
    let mut tail = false;
    for _ in 0..30 {
        let [left, _] = process(&mut plan, &silence, &silence);
        tail |= left.iter().any(|sample| sample.abs() > 0.000001);
    }
    assert!(tail);
    plan.reset_processing();
    assert_eq!(
        process(&mut plan, &silence, &silence),
        process(&mut fresh, &silence, &silence)
    );
    assert_eq!(
        process(&mut plan, &impulse, &impulse),
        process(&mut fresh, &impulse, &impulse)
    );
}

#[test]
fn quantized_looper_composes_from_record_state_quantizer_and_loop_layer() {
    // input -> loop-layer -> output; record-state take -> quantizer -> commit.
    // 1 kHz, 120 bpm: 2,000 frames per bar. A 1,120-frame take snaps to
    // the 1/16-bar grid (125 frames): 1,125 frames.
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, pack_with("loop-layer", 4.0, 0.0)),
            node(3, NodeKind::Output),
            node(4, NodeKind::ControlValue { value: 0.0 }),
            node(5, pack("record-state")),
            node(6, pack("musical-quantizer")),
        ],
        connections: vec![
            edge(1, 2, 0),
            edge(2, 3, 0),
            edge(4, 5, 0),
            port(5, 2, 6, 0),
            port(6, 1, 2, 1),
        ],
    };
    let mut plan = compile(&graph, 1_000.0, 100).unwrap();
    assert_eq!(plan.node_meter(2, 1), Some(0.0));
    // Arm recording through the control value feeding record-state.
    assert!(plan.set_parameter(4, 0, 1.0));
    let signal = [0.5; 100];
    process(&mut plan, &signal, &signal);
    assert_eq!(plan.node_meter(5, 0), Some(1.0));
    for _ in 0..10 {
        process(&mut plan, &signal, &signal);
    }
    // 1,100 frames recorded; drop the arm and re-raise to end the take,
    // which happens 20 frames into the next block.
    assert!(plan.set_parameter(4, 0, 0.0));
    let silence = [0.0; 20];
    process(&mut plan, &silence, &silence);
    assert!(plan.set_parameter(4, 0, 1.0));
    let [left, _] = process(&mut plan, &silence, &silence);
    assert_eq!(plan.node_meter(5, 0), Some(0.0), "take finished");
    assert_eq!(
        plan.node_meter(6, 0),
        Some(1_125.0),
        "quantized to the 1/16 grid"
    );
    // The loop layer commits on the same block and begins playback next block.
    assert!(
        left.iter().all(|sample| *sample == 0.0),
        "nothing audible yet"
    );
    let [left, _] = process(&mut plan, &silence, &silence);
    assert_eq!(plan.node_meter(2, 3), Some(1_125.0));
    assert_eq!(plan.node_meter(2, 1), Some(0.5625));
    assert_eq!(plan.node_meter(2, 2), Some(1.0), "commit starts playback");
    // The take ran 1,121 frames and quantized to 1,125, so the loop holds a
    // few frames of pre-roll before the recorded signal.
    let recorded = left
        .iter()
        .filter(|sample| (**sample - 0.5).abs() < 1e-6)
        .count();
    assert!(recorded >= 15 && recorded + 5 >= left.len(), "{left:?}");
    assert!(plan.node_meter(2, 0).unwrap() > 0.0);
}

#[test]
fn looper_control_kinds_declare_control_ports_and_reject_audio_sources() {
    for id in [
        "transport-state",
        "record-state",
        "record-mode-policy",
        "musical-quantizer",
        "tempo-inference",
        "forward-commit-scheduler",
    ] {
        let kind = pack(id);
        for port in 0..kind.input_port_count() {
            assert_eq!(
                kind.input_port_signal(port),
                Some(SignalKind::Control),
                "{id} in {port}"
            );
            assert!(kind.input_port_name(port).is_some());
        }
        for port in 0..kind.output_port_count() {
            assert_eq!(kind.output_port_signal(port), Some(SignalKind::Control));
            assert!(kind.output_port_label(port).is_some());
        }
    }
    let layer = pack_with("loop-layer", 1.0, 0.0);
    assert_eq!(layer.input_port_signal(0), Some(SignalKind::Audio));
    assert!((1..5).all(|port| layer.input_port_signal(port) == Some(SignalKind::Control)));
    assert_eq!(layer.output_port_signal(0), Some(SignalKind::Audio));
    assert!((1..4).all(|port| layer.output_port_signal(port) == Some(SignalKind::Control)));
    let gate = pack("playback-gate");
    assert_eq!(gate.input_port_signal(0), Some(SignalKind::Audio));
    assert_eq!(gate.input_port_signal(1), Some(SignalKind::Control));
    let invalid = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, pack("record-state")),
            node(3, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0)],
    };
    assert!(matches!(
        compile(&invalid, 1_000.0, 16),
        Err(GraphError::SignalTypeMismatch(1, 2, 0))
    ));
}

#[test]
fn pack_utility_kinds_declare_audio_ports() {
    for kind in [
        pack_with("mid-side", 0.0, 1.0),
        pack_with("comb", 50.0, 0.0),
        pack_with("allpass", 10.0, 0.0),
        pack("frequency-shift"),
    ] {
        assert_eq!(signal_inputs(&kind), 1);
        assert_eq!(kind.input_port_signal(0), Some(SignalKind::Audio));
        assert_eq!(kind.output_port_signal(0), Some(SignalKind::Audio));
    }
}

#[test]
fn every_pack_catalog_parameter_reads_back_its_target() {
    // Prepared hosts read every initial parameter back after preparation;
    // a kind without readback cannot start in Studio.
    for spec in WORKSPACE_TYPES.iter() {
        if NodeKind::from_abi_code(spec.code, spec.a as f32, spec.b as f32).is_some() {
            continue; // core kinds: covered in manifold-core
        }
        let kind = spec
            .node_kind(spec.a as f32, spec.b as f32, packs::official_registry())
            .unwrap_or_else(|| panic!("{} has no pack factory", spec.id));
        let audio_in =
            signal_inputs(&kind) > 0 && kind.input_port_signal(0) == Some(SignalKind::Audio);
        let audio_out = kind.output_port_signal(0) == Some(SignalKind::Audio);
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, kind),
                node(3, NodeKind::Output),
            ],
            connections: if audio_in && audio_out {
                vec![edge(1, 2, 0), edge(2, 3, 0)]
            } else if audio_out {
                vec![edge(2, 3, 0)]
            } else {
                vec![edge(1, 3, 0)]
            },
        };
        let plan = match compile(&graph, 48_000.0, 64) {
            Ok(plan) => plan,
            Err(error) => panic!("{} failed to compile: {error:?}", spec.id),
        };
        if plan.node_active(2).is_none() {
            continue; // pruned: not on an audible path and not a root
        }
        let param_ids: Vec<u32> = if let Some(factory) =
            manifold_native::packs::official_registry().get(&format!("manifold/{}", spec.id))
        {
            factory.spec().parameters.iter().map(|p| p.id).collect()
        } else {
            manifold_core::parameter_catalog::workspace_parameters(spec.id)
                .iter()
                .map(|p| p.id)
                .collect()
        };
        for param_id in param_ids {
            assert!(
                plan.parameter_target(2, param_id)
                    .is_some_and(f32::is_finite),
                "{} parameter {} has no target readback",
                spec.id,
                param_id
            );
        }
    }
}

#[test]
fn partial_sets_flow_through_a_morph_and_a_temporal_table_into_sine_banks() {
    let single = |frequency: f32| {
        let mut set = PartialSet {
            fundamental: 220.0,
            count: 1,
            ..PartialSet::default()
        };
        set.partials[0] = Partial {
            frequency,
            amplitude: 1.0,
            phase: 0.0,
            decay_rate: 0.0,
        };
        set
    };
    // Play the sets at their reference fundamental; the bank's default amplitude is silent.
    let bank_voice = [(0, 220.0), (1, 0.5)];
    let bank = pack("sine-bank");
    assert_eq!(bank.input_port_name(1).as_deref(), Some("partials"));
    assert_eq!(bank.input_port_signal(1), Some(SignalKind::Partials));
    assert_eq!(
        pack("partial-morph").output_port_signal(0),
        Some(SignalKind::Partials)
    );
    // A partials output cannot feed an audio input.
    let bad = GraphDescription {
        nodes: vec![node(3, NodeKind::Output), node(10, pack("partial-set"))],
        connections: vec![edge(10, 3, 0)],
    };
    assert!(matches!(
        compile(&bad, 8_000.0, 200),
        Err(GraphError::SignalTypeMismatch(10, 3, 0))
    ));
    // set A -> morph.a, set B -> morph.b, morph -> bank.partials -> output.
    let graph = GraphDescription {
        nodes: vec![
            node(3, NodeKind::Output),
            node(10, pack("partial-set")),
            node(11, pack("partial-set")),
            node(12, pack("partial-morph")),
            node(13, bank.clone()),
        ],
        connections: vec![
            port(10, 0, 12, 0),
            port(11, 0, 12, 1),
            port(12, 0, 13, 1),
            edge(13, 3, 0),
        ],
    };
    let mut plan = compile(&graph, 8_000.0, 200).unwrap();
    settle(&mut plan, 13, &bank_voice);
    assert!(plan.load_partials_target(10, 0, single(220.0)));
    assert!(plan.load_partials_target(11, 0, single(660.0)));
    assert!(
        !plan.load_partials_target(10, 1, single(220.0)),
        "a set source has one target"
    );
    let silence = [0.0; 200];
    let crossings = |buffer: &[f32]| {
        buffer
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count()
    };
    let mut out = [vec![0.0; 200], vec![0.0; 200]];
    for _ in 0..8 {
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[])
            .unwrap();
    }
    assert!(
        (5..=6).contains(&crossings(&out[0])),
        "morph at A plays 220 Hz: {}",
        crossings(&out[0])
    );
    assert!(plan.set_parameter(12, 0, 1.0), "morph position to B");
    for _ in 0..12 {
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[])
            .unwrap();
    }
    assert!(
        (16..=17).contains(&crossings(&out[0])),
        "morph at B plays 660 Hz: {}",
        crossings(&out[0])
    );
    // A temporal table swept by a constant position through cv-math.
    let temporal = GraphDescription {
        nodes: vec![
            node(3, NodeKind::Output),
            node(
                20,
                NodeKind::CvMath {
                    operation: 0,
                    constant: 0.0,
                },
            ),
            node(21, pack("temporal-resynth")),
            node(22, bank),
        ],
        connections: vec![port(20, 0, 21, 0), port(21, 0, 22, 1), edge(22, 3, 0)],
    };
    let mut plan = compile(&temporal, 8_000.0, 200).unwrap();
    settle(&mut plan, 22, &bank_voice);
    for (index, frequency) in [220.0, 440.0, 880.0].into_iter().enumerate() {
        assert!(plan.load_partials_target(21, index as u32, single(frequency)));
    }
    assert!(plan.set_parameter(21, 0, 0.0), "no smoothing: frames step");
    for _ in 0..8 {
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[])
            .unwrap();
    }
    assert!(
        (5..=6).contains(&crossings(&out[0])),
        "position 0 plays frame 0: {}",
        crossings(&out[0])
    );
    assert!(
        plan.set_parameter(20, 1, 0.5),
        "cv-math constant moves the position to the middle frame"
    );
    for _ in 0..12 {
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[])
            .unwrap();
    }
    assert!(
        (10..=12).contains(&crossings(&out[0])),
        "position 0.5 plays frame 1: {}",
        crossings(&out[0])
    );
}

#[test]
fn keytrack_ratio_and_motion_retrigger_drive_a_sample_region_through_ports() {
    use manifold_core::pitch_nodes::MOTION_DEFAULTS;
    // midi -> allocator(1) -> keytrack(sample mode, root 69) -> ratio -> region speed port;
    // midi -> region; region -> output. A 400-frame 8 kHz ramp sample.
    let region = pack("sample-region");
    let speed_port = signal_inputs(&region)
        + region
            .parameter_port_ids()
            .iter()
            .position(|id| *id == 0)
            .unwrap();
    assert_eq!(region.input_port_name(1).as_deref(), Some("trigger"));
    assert_eq!(region.input_port_signal(1), Some(SignalKind::Control));
    let keytrack = NodeKind::Keytrack {
        params: [69.0, 0.0, 1.0],
    };
    assert_eq!(keytrack.output_port_name(1), Some("ratio"));
    let graph = GraphDescription {
        nodes: vec![
            node(2, NodeKind::MidiInput),
            node(3, NodeKind::Output),
            node(4, NodeKind::VoiceAllocator { voices: 1 }),
            node(5, keytrack),
            node(6, region.clone()),
        ],
        connections: vec![
            edge(2, 4, 0),
            port(4, 2, 5, 0), // pitch-1 -> keytrack.pitch
            port(5, 1, 6, speed_port),
            edge(2, 6, 0),
            edge(6, 3, 0),
        ],
    };
    let mut plan = compile(&graph, 8_000.0, 100).unwrap();
    // One cycle of a 20 Hz sine over 400 frames: at speed 1 it lasts four blocks.
    let sample: Vec<f32> = (0..400)
        .flat_map(|n| {
            let v = (n as f32 / 400.0 * std::f32::consts::TAU).sin();
            [v, v]
        })
        .collect();
    assert!(plan.load_sample_stereo(6, sample.clone(), 8_000.0));
    assert!(plan.set_parameter(6, 2, 1.0), "one-shot");
    let silence = [0.0; 100];
    let on = |note| TimedEvent {
        node: 2,
        offset: 0,
        kind: EventKind::NoteOn {
            channel: 0,
            note,
            velocity: 100,
        },
    };
    let off = |note| TimedEvent {
        node: 2,
        offset: 0,
        kind: EventKind::NoteOff { channel: 0, note },
    };
    let play = |plan: &mut ExecutionPlan, events: &[TimedEvent]| {
        let mut out = [vec![0.0; 100], vec![0.0; 100]];
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], events)
            .unwrap();
        out[0].iter().map(|v| v * v).sum::<f32>()
    };
    // A4 is the root: speed 1, the sample is still sounding in its fourth block.
    play(&mut plan, &[on(69)]);
    play(&mut plan, &[]);
    play(&mut plan, &[]);
    assert!(play(&mut plan, &[]) > 1e-3, "speed 1: four blocks long");
    assert!(play(&mut plan, &[]) < 1e-9, "then finished");
    // A5 doubles the speed: the one-shot is over after two blocks.
    play(&mut plan, &[off(69), on(81)]);
    assert!(play(&mut plan, &[]) > 1e-3, "speed 2: second block sounds");
    assert!(play(&mut plan, &[]) < 1e-9, "speed 2: third block silent");
    // Sync motion retriggers the region at the voice frequency through the trigger input.
    let motion = GraphDescription {
        nodes: vec![
            node(3, NodeKind::Output),
            node(7, NodeKind::ControlValue { value: 80.0 }),
            node(
                8,
                NodeKind::PitchMotion {
                    params: MOTION_DEFAULTS,
                },
            ),
            node(9, region),
        ],
        connections: vec![port(7, 0, 8, 0), port(8, 3, 9, 1), edge(9, 3, 0)],
    };
    let mut plan = compile(&motion, 8_000.0, 100).unwrap();
    assert!(plan.load_sample_stereo(9, sample, 8_000.0));
    assert!(plan.set_parameter(9, 2, 1.0), "one-shot");
    assert!(plan.set_parameter(8, 0, 2.0), "sync mode");
    // 80 Hz retriggers every 100 frames: the region never finishes.
    let mut energy = 0.0;
    for _ in 0..20 {
        energy += play(&mut plan, &[]);
    }
    assert!(energy > 1e-2, "retriggered sample keeps sounding: {energy}");
    assert!(plan.set_parameter(8, 0, 0.0), "motion off");
    for _ in 0..6 {
        play(&mut plan, &[]);
    }
    assert!(
        play(&mut plan, &[]) < 1e-9,
        "without retriggers the one-shot ends"
    );
}

#[test]
fn sample_region_playhead_outputs_drive_level_and_gate_downstream() {
    // midi -> region (one-shot); region.position -> osc level port;
    // region.playing -> modulated-gain cv; osc -> gain -> output.
    let osc = NodeKind::Oscillator {
        frequency: 400.0,
        amplitude: 1.0,
        waveform: 0,
    };
    let level_port = signal_inputs(&osc)
        + osc
            .parameter_port_ids()
            .iter()
            .position(|id| *id == 2)
            .unwrap();
    let region = pack("sample-region");
    assert_eq!(region.output_port_label(1).as_deref(), Some("position"));
    assert_eq!(region.output_port_label(2).as_deref(), Some("playing"));
    assert_eq!(region.output_port_signal(1), Some(SignalKind::Control));
    assert_eq!(region.output_port_signal(0), Some(SignalKind::Audio));
    let graph = GraphDescription {
        nodes: vec![
            node(2, NodeKind::MidiInput),
            node(3, NodeKind::Output),
            node(5, region),
            node(10, osc),
            node(
                20,
                NodeKind::ModulatedGain {
                    base: 0.0,
                    depth: 1.0,
                },
            ),
        ],
        connections: vec![
            edge(2, 5, 0),
            port(5, 1, 10, level_port),
            port(5, 2, 20, 1),
            edge(10, 20, 0),
            edge(20, 3, 0),
        ],
    };
    let mut plan = compile(&graph, 8_000.0, 100).unwrap();
    // A 400-frame silent sample: the playhead is what matters here.
    assert!(plan.load_sample_stereo(5, vec![0.0; 800], 8_000.0));
    assert!(plan.set_parameter(5, 2, 1.0), "one-shot");
    let silence = [0.0; 100];
    let energy = |buffer: &[f32]| buffer.iter().map(|v| v * v).sum::<f32>() / buffer.len() as f32;
    let [before, _] = process(&mut plan, &silence, &silence);
    assert!(energy(&before) < 1e-9, "gate closed before a trigger");
    let on = TimedEvent {
        node: 2,
        offset: 0,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        },
    };
    let mut out = [vec![0.0; 100], vec![0.0; 100]];
    let [l, r] = &mut out;
    plan.process_with_events([&silence, &silence], [l, r], &[on])
        .unwrap();
    let mut levels = vec![energy(&out[0])];
    for _ in 0..3 {
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[])
            .unwrap();
        levels.push(energy(&out[0]));
    }
    // Level follows the playhead from 0 towards 1 across the four blocks.
    assert!(
        levels.windows(2).all(|w| w[1] > w[0] * 1.2),
        "rising: {levels:?}"
    );
    assert!(levels[3] > 0.05, "near full level at the end: {levels:?}");
    // The one-shot ends: playing drops and the gate closes again.
    for _ in 0..2 {
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[])
            .unwrap();
    }
    assert!(energy(&out[0]) < 1e-9, "gate closed after the one-shot");
}

#[test]
fn loop_layer_take_survives_save_and_reload() {
    // Commit a take, copy it out as a host would on save, load it into a
    // fresh plan and hear the same loop play back from the start.
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, pack_with("loop-layer", 2.0, 0.0)),
            node(3, NodeKind::Output),
            node(4, NodeKind::ControlValue { value: 0.0 }),
            node(5, NodeKind::ControlValue { value: 0.0 }),
        ],
        connections: vec![
            edge(1, 2, 0),
            edge(2, 3, 0),
            port(4, 0, 2, 1),
            port(5, 0, 2, 2),
        ],
    };
    let mut plan = compile(&graph, 1_000.0, 100).unwrap();
    // Ten blocks of a ramp, then commit one bar (2,000 frames at 120 bpm
    // is more than captured; commit 0.5 bar = 1,000 frames).
    for block in 0..10 {
        let signal: Vec<f32> = (0..100)
            .map(|n| ((block * 100 + n) % 250) as f32 / 250.0)
            .collect();
        process(&mut plan, &signal, &signal);
    }
    assert!(plan.set_parameter(4, 0, 0.5));
    let silence = [0.0; 100];
    process(&mut plan, &silence, &silence);
    assert!(plan.set_parameter(4, 0, 0.0));
    process(&mut plan, &silence, &silence);
    let frames = plan
        .stable_capture_length(2)
        .expect("committed loop is stable");
    assert_eq!(frames, 1_000);
    let revision = plan.capture_revision(2).unwrap();
    let mut saved = vec![0.0; frames * 2];
    assert_eq!(plan.copy_capture_interleaved(2, 0, &mut saved), frames);
    assert_eq!(plan.capture_revision(2), Some(revision));
    assert!(
        saved.iter().any(|v: &f32| v.abs() > 0.1),
        "saved take carries audio"
    );

    let mut reopened = compile(&graph, 1_000.0, 100).unwrap();
    assert!(reopened.load_sample_stereo(2, saved.clone(), 1_000.0));
    assert_eq!(reopened.stable_capture_length(2), Some(frames));
    assert_eq!(
        reopened.node_meter(2, 2),
        Some(0.0),
        "reopened transport is stopped"
    );
    assert!(reopened.set_parameter(5, 0, 1.0)); // play gate
    let [left, _] = process(&mut reopened, &silence, &silence);
    let expected: Vec<f32> = saved.iter().step_by(2).take(100).copied().collect();
    // The first block of playback is the start of the saved take.
    for (frame, (got, want)) in left.iter().zip(&expected).enumerate().skip(1) {
        assert!((got - want).abs() < 1e-4, "frame {frame}: {got} vs {want}");
    }
    // A resampled load lands within capacity and keeps its duration.
    let mut other_rate = compile(&graph, 2_000.0, 100).unwrap();
    assert!(other_rate.load_sample_stereo(2, saved, 1_000.0));
    assert_eq!(other_rate.stable_capture_length(2), Some(2_000));
}

#[test]
fn clock_edge_and_ramp_compose_into_a_tempo_synced_sweep() {
    // clock tick -> edge-detector rise -> ramp trigger; the ramp restarts
    // every quarter note. 1 kHz, 120 bpm: 500-frame cycles, 200 ms ramp.
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(3, NodeKind::Output),
            node(
                4,
                NodeKind::Clock {
                    tempo: 120.0,
                    division: 2,
                },
            ),
            node(
                5,
                NodeKind::EdgeDetector {
                    threshold: 0.5,
                    hold_ms: 0.0,
                },
            ),
            node(
                6,
                NodeKind::Ramp {
                    duration_ms: 200.0,
                    mode: 0,
                },
            ),
            node(7, pack_with("mid-side", 0.0, 1.0)),
            node(
                8,
                NodeKind::ModulatedGain {
                    base: 0.0,
                    depth: 1.0,
                },
            ),
        ],
        connections: vec![
            port(4, 1, 5, 0),
            port(5, 0, 6, 0),
            port(6, 0, 8, 1),
            edge(1, 8, 0),
            edge(8, 7, 0),
            edge(7, 3, 0),
        ],
    };
    let mut plan = compile(&graph, 1_000.0, 100).unwrap();
    let signal = [0.5; 100];
    let mut ramps = Vec::new();
    for _ in 0..12 {
        process(&mut plan, &signal, &signal);
        ramps.push(plan.node_meter(6, 0).unwrap());
    }
    // Blocks 0..2 climb to 1 and hold; block 5 restarts after the second tick.
    assert!(ramps[0] > 0.0 && ramps[0] < 1.0, "{ramps:?}");
    assert_eq!(ramps[2], 1.0, "{ramps:?}");
    assert_eq!(ramps[4], 1.0, "{ramps:?}");
    assert!(ramps[5] < 1.0 && ramps[5] > 0.0, "{ramps:?}");
    assert_eq!(ramps[7], 1.0, "{ramps:?}");
    // The ramp drives the gain and the mid/side encoder sits on the audio
    // path: with the ramp held at 1, equal channels give a mid of 0.5·√2
    // and no side.
    let [left, right] = process(&mut plan, &signal, &signal);
    assert!(
        (left[50] - 0.5 * std::f32::consts::SQRT_2).abs() < 1e-3,
        "{}",
        left[50]
    );
    assert!(right[50].abs() < 1e-5);
}

#[test]
fn transfer_stereo_pcm_slice_harvests_retrospective_audio_into_sample_slicer() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, pack_with("retrospective-capture", 2.0, 0.0)),
            node(3, pack("sample-slicer")),
            node(4, NodeKind::Output),
            node(5, NodeKind::MidiInput),
        ],
        connections: vec![edge(1, 2, 0), edge(5, 3, 0), edge(3, 4, 0)],
    };
    let mut plan = compile(&graph, 48_000.0, 128).unwrap();
    // Feed 0.25s (12,000 frames) of distinct stereo tone into retrospective-capture.
    let mut phase = 0.0f32;
    for _ in 0..96 {
        let mut in_l = [0.0f32; 128];
        let mut in_r = [0.0f32; 128];
        for i in 0..128 {
            let s = (phase * std::f32::consts::TAU).sin() * 0.6;
            in_l[i] = s;
            in_r[i] = -s;
            phase = (phase + 440.0 / 48_000.0).fract();
        }
        process(&mut plan, &in_l, &in_r);
    }

    // Zero-copy Rust-memory transfer from retrospective-capture (node 2) into sample-slicer (node 3),
    // harvesting the most recent 8,192 frames and auto-slicing into 4 slices.
    assert!(plan.apply_node_command(
        0,
        manifold_node::graph_cmd::TRANSFER_STEREO_PCM_SLICE,
        &[2.0, 3.0, 0.0, 8_192.0, 4.0],
    ));

    // Trigger slice 0 via MIDI note 60 (default baseNote) through MidiInput (node 5).
    let silence = [0.0f32; 128];
    let on = TimedEvent {
        offset: 0,
        node: 5,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 110,
        },
    };
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    plan.process_with_events([&silence, &silence], [&mut out_l, &mut out_r], &[on])
        .unwrap();
    let e_l: f32 = out_l.iter().map(|s| s * s).sum();
    let e_r: f32 = out_r.iter().map(|s| s * s).sum();
    assert!(
        e_l > 0.01 && e_r > 0.01,
        "expected audible transferred slice playback, got e_l={e_l} e_r={e_r}"
    );
}
