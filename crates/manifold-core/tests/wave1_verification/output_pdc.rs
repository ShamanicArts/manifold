use super::*;
use manifold_core::graph::ExecutionPlan;
use manifold_core::io::{AudioBus, InputBinding, InputChannel, IoLayout, OutputChannel};

fn bus(id: &str, channels: usize) -> AudioBus {
    AudioBus {
        id: id.into(),
        name: id.into(),
        channels,
        optional: false,
    }
}

// One source is tapped directly and also passes through a processor with
// 37 frames of declared latency. A third independent monitor stays raw.
fn split() -> (GraphDescription, IoLayout, NodeRegistry) {
    let mut registry = NodeRegistry::new();
    let factory = FixedDelayFactory::new(37);
    let spec = Arc::new(factory.spec().clone());
    registry.register(factory).unwrap();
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
        ],
        connections: vec![Connection {
            from: 1,
            to: 2,
            output_port: 0,
            input_port: 0,
        }],
    };
    let lane = |node| {
        Some(OutputChannel {
            node,
            port: 0,
            channel: 0,
        })
    };
    let layout = IoLayout {
        version: 1,
        inputs: vec![bus("mic", 1)],
        outputs: vec![bus("pair", 2), bus("cue", 2)],
        input_bindings: vec![InputBinding {
            node: 1,
            channels: [Some(InputChannel { bus: 0, channel: 0 }), None],
        }],
        output_bindings: vec![lane(1), lane(2), lane(1), None],
    };
    (graph, layout, registry)
}

fn block(plan: &mut ExecutionPlan, frames: usize, first: f32) -> Vec<Vec<f32>> {
    let mut input = vec![0.; frames];
    input[0] = first;
    let mut out = vec![f32::NAN; 4 * frames];
    plan.process_io_planar(&input, &mut out, frames, frames, &[])
        .unwrap();
    out.chunks_exact(frames).map(<[f32]>::to_vec).collect()
}

#[test]
fn explicit_pair_aligns_across_unequal_callbacks_and_keeps_raw_monitor() {
    let (graph, layout, registry) = split();
    let mut plan = graph
        .compile_with_registry(48000., 64, false, Some(&layout), &registry)
        .unwrap();
    assert_eq!(plan.latency_samples(), 37);
    let early = block(&mut plan, 11, 1.);
    assert_eq!(early[2][0], 1.);
    assert!(
        early[0].iter().all(|&v| v == 0.),
        "fast path leaked before frame 37"
    );
    assert!(early[1].iter().all(|&v| v == 0.));
    assert!(early[3].iter().all(|&v| v == 0.));
    let late = block(&mut plan, 49, 0.);
    let mut impulse = vec![0.; 49];
    impulse[26] = 1.;
    assert_eq!(late[0], impulse);
    assert_eq!(late[1], impulse);
    assert!(late[2..].iter().flatten().all(|&v| v == 0.));
}

#[test]
fn align_across_buses_or_opt_out_of_compensation() {
    let (graph, layout, registry) = split();
    let grouped = |groups: &[Option<usize>]| {
        graph.compile_with_output_groups(
            48000.,
            64,
            false,
            &layout,
            &registry,
            Default::default(),
            &Default::default(),
            groups,
        )
    };
    let mut linked = grouped(&[Some(usize::MAX); 2]).unwrap();
    let out = block(&mut linked, 64, 1.);
    assert_eq!(out[0], out[1]);
    assert_eq!(out[2], out[1]);
    assert_eq!(out[2][37], 1.);
    assert!(out[3].iter().all(|&v| v == 0.));
    let mut raw = grouped(&[None, Some(3)]).unwrap();
    let out = block(&mut raw, 64, 1.);
    assert_eq!(out[0][0], 1.);
    assert_eq!(out[1][37], 1.);
    assert_eq!(raw.pdc_buffer_bytes(), 0);
    assert!(matches!(grouped(&[None]), Err(GraphError::InvalidIo(_))));
}

#[test]
fn output_rings_share_the_existing_plan_budget() {
    use manifold_core::graph::CompileLimits;
    let (mut graph, mut layout, registry) = split();
    graph.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::Sum2 {
            gain_a: 0.5,
            gain_b: 0.5,
        },
    });
    for (input_port, from) in [1, 2].into_iter().enumerate() {
        graph.connections.push(Connection {
            from,
            to: 3,
            output_port: 0,
            input_port,
        });
    }
    layout.output_bindings[1].as_mut().unwrap().node = 3;
    // The sum needs an internal stereo aligner and the paired output needs one lane.
    let required = (37 + 1 + 64) * 3 * std::mem::size_of::<f32>();
    let prepare = |limit| {
        graph.compile_with_limits(
            48000.,
            64,
            false,
            Some(&layout),
            &registry,
            CompileLimits {
                max_pdc_bytes: Some(limit),
            },
        )
    };
    assert!(
        matches!(prepare(required-1),Err(GraphError::PdcBudgetExceeded{required_bytes,..}) if required_bytes==required)
    );
    let mut plan = prepare(required).unwrap();
    assert_eq!(plan.pdc_buffer_bytes(), required);
    let out = block(&mut plan, 64, 1.);
    assert_eq!(out[0], out[1]);
}

#[test]
fn transfer_pending_output_history_then_reset_in_place() {
    let (graph, layout, registry) = split();
    let prepare = || {
        graph
            .compile_with_registry(48000., 64, true, Some(&layout), &registry)
            .unwrap()
    };
    let mut original = prepare();
    block(&mut original, 9, 1.);
    let mut next = prepare();
    next.transfer_live_state_from(&mut original);
    let delivered = block(&mut next, 31, 0.);
    assert_eq!(delivered[0][28], 1.);
    block(&mut next, 7, 0.5);
    next.reset_processing();
    assert!(block(&mut next, 64, 0.)[0].iter().all(|&v| v == 0.));
}

#[test]
fn rejected_edit_preserves_routing_and_pending_audio() {
    let (mut graph, mut layout, registry) = split();
    graph.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::FixedGain { gain: 1. },
    });
    graph.connections.push(Connection {
        from: 1,
        to: 3,
        output_port: 0,
        input_port: 0,
    });
    layout.output_bindings[1].as_mut().unwrap().node = 3;
    let mut plan = graph
        .compile_with_registry(48000., 64, true, Some(&layout), &registry)
        .unwrap();
    assert_eq!(
        plan.set_route(3, 0, Some(2)),
        Err(GraphError::RouteChangeUnavailable)
    );
    assert_eq!(plan.latency_samples(), 0);
    let out = block(&mut plan, 64, 1.);
    assert_eq!(out[0][0], 1.);
    assert_eq!(out[0], out[1]);
}

#[test]
fn intentional_delay_does_not_move_the_reference_but_the_ring_extends_its_tail() {
    let (mut graph, mut layout, registry) = split();
    graph.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::Delay { max_delay_ms: 100. },
    });
    graph.connections.push(Connection {
        from: 1,
        to: 3,
        output_port: 0,
        input_port: 0,
    });
    layout.output_bindings[0].as_mut().unwrap().node = 3;
    let mut plan = graph
        .compile_with_registry(48000., 64, true, Some(&layout), &registry)
        .unwrap();
    assert_eq!(plan.latency_samples(), 37);
    assert_eq!(plan.tail_samples(), Some(4 * 4800 + 37));
    plan.set_route(3, 0, Some(2)).unwrap();
    assert_eq!(plan.latency_samples(), 37);
    assert_eq!(plan.tail_samples(), Some(4 * 4800 + 37));
    plan.set_route(3, 0, Some(1)).unwrap();
    assert_eq!(plan.tail_samples(), Some(4 * 4800 + 37));
}

#[test]
fn output_alignment_and_live_edits_never_allocate_or_free() {
    use super::rt_counter::{ALLOCATIONS, DEALLOCATIONS};
    let (mut graph, mut layout, registry) = split();
    graph.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::FixedGain { gain: 1. },
    });
    graph.connections.push(Connection {
        from: 1,
        to: 3,
        output_port: 0,
        input_port: 0,
    });
    layout.output_bindings[0].as_mut().unwrap().node = 3;
    let prepare = || {
        graph
            .compile_with_registry(48000., 64, true, Some(&layout), &registry)
            .unwrap()
    };
    let mut old = prepare();
    let mut plan = prepare();
    let mut out = [0.; 4 * 64];
    let input = [0.25; 64];
    DEALLOCATIONS.with(|n| n.set(0));
    ALLOCATIONS.with(|n| n.set(Some(0)));
    plan.transfer_live_state_from(&mut old);
    for _ in 0..32 {
        for source in [2, 1] {
            plan.set_route(3, 0, Some(source)).unwrap();
            plan.process_io_planar(&input, &mut out, 64, 64, &[])
                .unwrap();
            assert_eq!(out[63], 0.25);
            assert_eq!(out[127], 0.25);
        }
        plan.reset_processing();
    }
    let alloc = ALLOCATIONS.with(|n| n.replace(None).unwrap());
    let free = DEALLOCATIONS.with(|n| n.get());
    assert_eq!((alloc, free), (0, 0));
}

#[test]
fn a_changed_input_binding_must_not_adopt_a_stale_output_ring() {
    let (graph, mut layout, registry) = split();
    let mut old = graph
        .compile_with_registry(48000., 64, true, Some(&layout), &registry)
        .unwrap();
    block(&mut old, 9, 1.);
    layout.input_bindings[0].channels.swap(0, 1);
    let mut plan = graph
        .compile_with_registry(48000., 64, true, Some(&layout), &registry)
        .unwrap();
    plan.transfer_live_state_from(&mut old);
    assert!(block(&mut plan, 64, 0.)[0].iter().all(|&v| v == 0.));
}

#[test]
fn disconnect_drops_pending_samples_on_the_affected_lane() {
    let (mut graph, mut layout, registry) = split();
    graph.nodes.push(NodeSpec {
        id: 3,
        kind: NodeKind::FixedGain { gain: 1. },
    });
    graph.connections.push(Connection {
        from: 1,
        to: 3,
        output_port: 0,
        input_port: 0,
    });
    layout.output_bindings[0].as_mut().unwrap().node = 3;
    let mut plan = graph
        .compile_with_registry(48000., 64, true, Some(&layout), &registry)
        .unwrap();
    block(&mut plan, 9, 1.);
    plan.set_route(3, 0, None).unwrap();
    let out = block(&mut plan, 64, 0.);
    assert!(out[0].iter().all(|&v| v == 0.));
    assert_eq!(out[1][28], 1.);
}
