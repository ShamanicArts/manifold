use super::*;

#[test]
fn live_midi_chain_retains_original_note_ownership_and_resets_rewired_voices() {
    let description = |offset: NodeId, bypass: bool| GraphDescription {
        nodes: vec![
            node(3, NodeKind::Output),
            node(4 + offset, NodeKind::MidiInput),
            node(5 + offset, NodeKind::MidiTranspose { semitones: 7.0 }),
            node(6 + offset, NodeKind::VoiceSynth),
        ],
        connections: vec![
            edge(4 + offset, 5 + offset, 0),
            edge(if bypass { 4 + offset } else { 5 + offset }, 6 + offset, 0),
            edge(6 + offset, 3, 0),
        ],
    };
    let input = [0.0; 128];
    let render = |plan: &mut ExecutionPlan, events: &[TimedEvent]| {
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        plan.process_with_events([&input, &input], [&mut left, &mut right], events)
            .unwrap();
        [left, right]
    };
    let mut old = description(0, false)
        .compile_patchable(48_000.0, 128)
        .unwrap();
    let on = EventKind::NoteOn {
        channel: 2,
        note: 60,
        velocity: 100,
    };
    render(
        &mut old,
        &[
            TimedEvent {
                node: 4,
                offset: 32,
                kind: on,
            },
            TimedEvent {
                node: 4,
                offset: 97,
                kind: EventKind::PitchBend {
                    channel: 2,
                    value: 10000,
                },
            },
        ],
    );
    for _ in 0..4 {
        render(&mut old, &[]);
    }
    let identity = [(3, 3), (14, 4), (15, 5), (16, 6)];
    let mut next = description(10, false)
        .compile_patchable(48_000.0, 128)
        .unwrap();
    assert_eq!(next.transfer_live_state_by_ids(&mut old, &identity), 2);
    for _ in 0..4 {
        assert_eq!(render(&mut next, &[]), render(&mut old, &[]));
    }
    // Explicit candidate transposition keeps held original keys and emits
    // the same off/on remap as editing the sounding reference at this point.
    let mut changed = description(20, false)
        .compile_patchable(48_000.0, 128)
        .unwrap();
    assert!(changed.set_parameter(25, 0, -12.0));
    assert_eq!(
        changed.transfer_live_state_by_ids(&mut next, &[(3, 3), (24, 14), (25, 15), (26, 16)]),
        2
    );
    assert!(next.set_parameter(15, 0, -12.0));
    for _ in 0..4 {
        assert_eq!(render(&mut changed, &[]), render(&mut next, &[]));
    }
    let off = EventKind::NoteOff {
        channel: 2,
        note: 60,
    };
    assert_eq!(
        render(
            &mut changed,
            &[TimedEvent {
                node: 24,
                offset: 73,
                kind: off
            }]
        ),
        render(
            &mut next,
            &[TimedEvent {
                node: 14,
                offset: 73,
                kind: off
            }]
        )
    );
    for _ in 0..100 {
        assert_eq!(render(&mut changed, &[]), render(&mut next, &[]));
    }
    assert!(
        render(&mut changed, &[])
            .iter()
            .flatten()
            .all(|value| *value == 0.0)
    );

    render(
        &mut old,
        &[TimedEvent {
            node: 4,
            offset: 0,
            kind: on,
        }],
    );
    let mut rewired = description(10, true)
        .compile_patchable(48_000.0, 128)
        .unwrap();
    assert_eq!(rewired.transfer_live_state_by_ids(&mut old, &identity), 1);
    assert!(
        render(&mut rewired, &[])
            .iter()
            .flatten()
            .all(|value| *value == 0.0)
    );
    let attack = render(
        &mut rewired,
        &[TimedEvent {
            node: 14,
            offset: 127,
            kind: on,
        }],
    );
    assert!(attack[0][..127].iter().all(|value| *value == 0.0));
    assert!(
        render(&mut rewired, &[])
            .iter()
            .flatten()
            .any(|value| *value != 0.0)
    );
    render(
        &mut rewired,
        &[TimedEvent {
            node: 14,
            offset: 0,
            kind: off,
        }],
    );
    for _ in 0..100 {
        render(&mut rewired, &[]);
    }
    assert!(
        render(&mut rewired, &[])
            .iter()
            .flatten()
            .all(|value| *value == 0.0)
    );
}

#[test]
fn scalar_live_records_continue_renamed_gain() {
    // Pack nodes carry live history through `transfer_live_state_*`
    // (CustomNode::transfer_state_from); records cover core scalar state.
    assert_eq!(std::mem::size_of::<LiveStateRecord>(), 48);
    let description = |gain_id, gain| GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(3, NodeKind::Output),
            node(gain_id, NodeKind::Gain { gain }),
        ],
        connections: vec![edge(1, gain_id, 0), edge(gain_id, 3, 0)],
    };
    let mut old = description(5, 0.7).compile(48_000.0, 128).unwrap();
    assert!(old.set_parameter(5, 0, 0.2));
    let input_left = [0.4; 128];
    let input_right = [-0.1; 128];
    for _ in 0..2 {
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        old.process([&input_left, &input_right], [&mut left, &mut right]);
    }
    let mut records = [LiveStateRecord::default(); 128];
    let count = old.export_live_state_records(&mut records);
    assert_eq!(count, 1);
    records[0].node_id = 15;
    let mut next = description(15, 0.2).compile(48_000.0, 128).unwrap();
    assert_eq!(next.import_live_state_records(&records[..count]), 1);
    let mut old_left = [0.0; 128];
    let mut old_right = [0.0; 128];
    let mut next_left = [0.0; 128];
    let mut next_right = [0.0; 128];
    old.process([&input_left, &input_right], [&mut old_left, &mut old_right]);
    next.process(
        [&input_left, &input_right],
        [&mut next_left, &mut next_right],
    );
    assert_eq!(old_left, next_left);
    assert_eq!(old_right, next_right);
    let mut wrong_rate = description(15, 0.2).compile(44_100.0, 128).unwrap();
    assert_eq!(wrong_rate.import_live_state_records(&records[..count]), 0);
}

#[test]
fn dense_continuous_events_coalesce_around_sample_accurate_events() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::MidiInput),
            node(2, NodeKind::MidiOutput),
            node(3, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0)],
    };
    let mut plan = graph.compile(48_000.0, 128).unwrap();
    let silence = [0.0; 128];

    let mut dense = Vec::with_capacity(128);
    for offset in 0..128 {
        let kind = if offset % 2 == 0 {
            EventKind::PitchBend {
                channel: (offset % 16) as u8,
                value: (8192 + offset * 16) as u16,
            }
        } else {
            EventKind::NoteExpression {
                channel: (offset % 16) as u8,
                note: 60,
                expression_id: crate::events::note_expression::TUNING,
                value: offset as f64 * 0.1,
            }
        };
        dense.push(TimedEvent {
            offset,
            node: 1,
            kind,
        });
    }

    let mut position = 0;
    let mut event_index = 0;
    let mut splits = 0;
    while position < 128 {
        let external = plan.next_event_split_offset(&dense, event_index, position, 128);
        let at = external.min(128);
        position = at;
        while event_index < dense.len() && dense[event_index].offset <= at {
            event_index += 1;
        }
        splits += 1;
    }
    assert_eq!(event_index, dense.len());
    assert!(
        splits <= 5,
        "dense continuous stream split into {splits} spans"
    );
    assert!(splits < 128);

    let mut left = [0.0; 128];
    let mut right = [0.0; 128];
    plan.process_with_events([&silence, &silence], [&mut left, &mut right], &dense)
        .unwrap();
    let output = plan.midi_output_events();
    assert_eq!(output.len(), dense.len());
    for (observed, expected) in output.iter().zip(&dense) {
        assert_eq!(observed.kind, expected.kind);
        assert_eq!(observed.node, 2);
        assert!(
            observed.offset < 128,
            "coalesced MidiOutput offset {} must stay within 0..frames",
            observed.offset
        );
        assert!(
            observed.offset % CONTROL_EVENT_QUANTUM == 0 || observed.offset == 127,
            "unexpected coalesced offset {}",
            observed.offset
        );
    }
    assert_eq!(output[0].offset, 0);

    let discrete = [
        TimedEvent {
            offset: 7,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        },
        TimedEvent {
            offset: 13,
            node: 1,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        },
        TimedEvent {
            offset: 17,
            node: 1,
            kind: EventKind::Panic,
        },
        TimedEvent {
            offset: 23,
            node: 1,
            kind: EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 127,
            },
        },
        TimedEvent {
            offset: 25,
            node: 1,
            kind: EventKind::ControlChange {
                channel: 0,
                controller: 66,
                value: 127,
            },
        },
        TimedEvent {
            offset: 27,
            node: 1,
            kind: EventKind::ControlChange {
                channel: 0,
                controller: 120,
                value: 0,
            },
        },
        TimedEvent {
            offset: 29,
            node: 1,
            kind: EventKind::ControlChange {
                channel: 0,
                controller: 123,
                value: 0,
            },
        },
    ];
    plan.process_with_events([&silence, &silence], [&mut left, &mut right], &discrete)
        .unwrap();
    let output = plan.midi_output_events();
    assert_eq!(output.len(), discrete.len());
    for (observed, expected) in output.iter().zip(&discrete) {
        assert_eq!(observed.kind, expected.kind);
        assert_eq!(observed.offset, expected.offset);
    }
}

#[test]
fn continuous_cc_before_note_on_dispatches_in_order_at_note_offset() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::MidiInput),
            node(2, NodeKind::MidiOutput),
            node(3, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0)],
    };
    let mut plan = graph.compile(48_000.0, 64).unwrap();
    let silence = [0.0; 64];
    let cc1 = EventKind::ControlChange {
        channel: 0,
        controller: 1,
        value: 42,
    };
    let cc2 = EventKind::ControlChange {
        channel: 0,
        controller: 1,
        value: 84,
    };
    let note_on = EventKind::NoteOn {
        channel: 0,
        note: 60,
        velocity: 100,
    };
    // Dense continuous CCs (offsets 3 and 5) before NoteOn(7) coalesce to offset 7 in order.
    let dense_events = [
        TimedEvent {
            offset: 3,
            node: 1,
            kind: cc1,
        },
        TimedEvent {
            offset: 5,
            node: 1,
            kind: cc2,
        },
        TimedEvent {
            offset: 7,
            node: 1,
            kind: note_on,
        },
    ];
    let mut left = [0.0; 64];
    let mut right = [0.0; 64];
    plan.process_with_events([&silence, &silence], [&mut left, &mut right], &dense_events)
        .unwrap();
    let output = plan.midi_output_events();
    assert_eq!(output.len(), 3);
    assert_eq!(output[0].kind, cc1);
    assert_eq!(output[1].kind, cc2);
    assert_eq!(output[2].kind, note_on);
    assert_eq!(output[0].offset, 7);
    assert_eq!(output[1].offset, 7);
    assert_eq!(output[2].offset, 7);

    // An isolated continuous event before a NoteOn keeps its exact original offset.
    let isolated_events = [
        TimedEvent {
            offset: 3,
            node: 1,
            kind: cc1,
        },
        TimedEvent {
            offset: 7,
            node: 1,
            kind: note_on,
        },
    ];
    plan.process_with_events(
        [&silence, &silence],
        [&mut left, &mut right],
        &isolated_events,
    )
    .unwrap();
    let output = plan.midi_output_events();
    assert_eq!(output.len(), 2);
    assert_eq!(output[0].kind, cc1);
    assert_eq!(output[1].kind, note_on);
    assert_eq!(output[0].offset, 3);
    assert_eq!(output[1].offset, 7);

    // Simultaneous isolated controls sharing one timestamp must keep their exact offset.
    let simultaneous = [
        TimedEvent {
            offset: 7,
            node: 1,
            kind: EventKind::PitchBend {
                channel: 0,
                value: 9000,
            },
        },
        TimedEvent {
            offset: 7,
            node: 1,
            kind: EventKind::ChannelPressure {
                channel: 0,
                pressure: 64,
            },
        },
    ];
    plan.process_with_events([&silence, &silence], [&mut left, &mut right], &simultaneous)
        .unwrap();
    let output = plan.midi_output_events();
    assert_eq!(output.len(), 2);
    assert_eq!(output[0].offset, 7);
    assert_eq!(output[1].offset, 7);
}

#[test]
fn live_state_transfer_by_resolver_scales_across_1024_nodes() {
    const NODE_COUNT: usize = 1024;
    const NEW_ID_OFFSET: NodeId = 10_000;
    let build = |id_offset: NodeId, distinct_gains: bool| {
        let mut nodes = Vec::with_capacity(NODE_COUNT);
        let mut connections = Vec::with_capacity(NODE_COUNT - 1);
        for index in 0..NODE_COUNT - 1 {
            let id = id_offset + index as NodeId + 1;
            let gain = if distinct_gains {
                (index as f32 + 1.0) / 2048.0
            } else {
                0.25
            };
            nodes.push(node(id, NodeKind::Gain { gain }));
        }
        let output_id = id_offset + NODE_COUNT as NodeId;
        nodes.push(node(output_id, NodeKind::Output));
        for index in 0..NODE_COUNT - 1 {
            let from = id_offset + index as NodeId + 1;
            connections.push(edge(from, from + 1, 0));
        }
        GraphDescription { nodes, connections }
    };
    let mut old = build(0, true).compile(48_000.0, 64).unwrap();
    let mut next = build(NEW_ID_OFFSET, false).compile(48_000.0, 64).unwrap();
    let mut next_again = build(NEW_ID_OFFSET, false).compile(48_000.0, 64).unwrap();
    assert_eq!(old.node_count(), NODE_COUNT);
    assert_eq!(next.node_count(), NODE_COUNT);

    let resolver = |id: NodeId| {
        id.checked_sub(NEW_ID_OFFSET)
            .filter(|old_id| (1..=NODE_COUNT as NodeId).contains(old_id))
    };
    assert_eq!(
        next.transfer_live_state_by_resolver(&mut old, resolver),
        1023
    );
    assert_eq!(
        next_again.transfer_live_state_by_resolver(&mut old, resolver),
        1023
    );

    let mut expected = Vec::with_capacity(1023);
    for entry in &old.nodes {
        if let Kernel::Gain {
            current, current_r, ..
        } = &entry.kernel
        {
            expected.push((entry.id, *current, *current_r));
        }
    }
    assert_eq!(expected.len(), 1023);
    for (old_id, current, current_r) in expected {
        for plan in [&next, &next_again] {
            let index = plan.find_node(old_id + NEW_ID_OFFSET).unwrap();
            let Kernel::Gain {
                current: next_current,
                current_r: next_current_r,
                ..
            } = &plan.nodes[index].kernel
            else {
                panic!("expected gain kernel");
            };
            assert_eq!(*next_current, current);
            assert_eq!(*next_current_r, current_r);
        }
    }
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

#[test]
fn lfo_output_ports_render_distinct_cv_and_reject_invalid_routes() {
    let description = |output_port| GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(
                2,
                NodeKind::Lfo {
                    waveform: 0,
                    rate: 5.0,
                },
            ),
            node(
                3,
                NodeKind::ModulatedGain {
                    base: 0.5,
                    depth: 0.5,
                },
            ),
            node(4, NodeKind::Output),
        ],
        connections: vec![
            edge(1, 3, 0),
            Connection {
                from: 2,
                output_port,
                to: 3,
                input_port: 1,
            },
            edge(3, 4, 0),
        ],
    };
    assert_eq!(
        NodeKind::Lfo {
            waveform: 0,
            rate: 5.0
        }
        .output_port_count(),
        4
    );
    assert_eq!(
        NodeKind::Lfo {
            waveform: 0,
            rate: 5.0
        }
        .output_port_signal(2),
        Some(SignalKind::Control)
    );
    assert_eq!(
        NodeKind::Lfo {
            waveform: 0,
            rate: 5.0
        }
        .output_port_signal(3),
        Some(SignalKind::Control)
    );
    assert_eq!(
        description(4).compile(1_000.0, 16).err(),
        Some(GraphError::InvalidOutputPort(2, 4))
    );

    let input = [1.0; 16];
    let mut normal = description(0).compile(1_000.0, 16).unwrap();
    let mut inverted = description(1).compile(1_000.0, 16).unwrap();
    let mut unipolar = description(2).compile(1_000.0, 16).unwrap();
    let a = process(&mut normal, &input, &input)[0].clone();
    let b = process(&mut inverted, &input, &input)[0].clone();
    let c = process(&mut unipolar, &input, &input)[0].clone();
    assert_eq!(a[0], 0.5);
    assert_eq!(b[0], 0.5);
    assert_eq!(c[0], 0.75);
    assert!(a[1] > a[0] && b[1] < b[0] && c[1] > c[0]);
    assert!((a[1] + b[1] - 1.0).abs() < 1e-6);

    let mut patchable = description(0).compile_patchable(1_000.0, 16).unwrap();
    assert_eq!(
        patchable.set_route_from(3, 1, Some((2, 4))),
        Err(GraphError::InvalidOutputPort(2, 4))
    );
    assert!(patchable.set_route_from(3, 1, Some((2, 1))).is_ok());
    assert_eq!(process(&mut patchable, &input, &input)[0], b);
}

fn process(plan: &mut ExecutionPlan, left: &[f32], right: &[f32]) -> [Vec<f32>; 2] {
    let mut out_left = vec![0.0; left.len()];
    let mut out_right = vec![0.0; right.len()];
    plan.process([left, right], [&mut out_left, &mut out_right]);
    [out_left, out_right]
}

#[test]
fn host_input_has_no_implicit_output_route() {
    let description = GraphDescription {
        nodes: vec![node(1, NodeKind::InputRaw), node(2, NodeKind::Output)],
        connections: vec![],
    };
    let mut plan = description.compile(48_000.0, 8).unwrap();
    assert_eq!(plan.node_count(), 1); // input is unreachable and pruned
    assert_eq!(
        process(&mut plan, &[1.0; 8], &[0.5; 8]),
        [vec![0.0; 8], vec![0.0; 8]]
    );
}

#[test]
fn monitor_input_is_an_explicit_gain_controlled_route() {
    let description = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::InputMonitor { gain: 0.0 }),
            node(3, NodeKind::Output),
        ],
        connections: vec![edge(2, 3, 0)],
    };
    let mut plan = description.compile(48_000.0, 4).unwrap();
    assert_eq!(plan.node_count(), 2); // raw input is not part of the audible path
    assert_eq!(
        process(&mut plan, &[0.5; 4], &[1.0; 4]),
        [vec![0.0; 4], vec![0.0; 4]]
    );
    assert!(plan.set_parameter(2, 0, 0.25));
    assert_eq!(
        process(&mut plan, &[0.5; 4], &[1.0; 4]),
        [vec![0.125; 4], vec![0.25; 4]]
    );
}

#[test]
fn gain_filter_chain_matches_standalone_filter() {
    let description = GraphDescription {
        nodes: vec![
            node(9, NodeKind::Output),
            node(3, NodeKind::Svf),
            node(2, NodeKind::Gain { gain: 0.5 }),
            node(1, NodeKind::InputRaw),
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 9, 0)],
    };
    let mut plan = description.compile(48_000.0, 256).unwrap();
    assert_eq!(plan.node_count(), 4);
    assert!(plan.set_parameter(3, 0, 2.0));
    assert!(plan.set_parameter(3, 1, 1500.0));
    assert!(!plan.set_parameter(999, 0, 1.0));
    let left: Vec<_> = (0..256).map(|i| (i as f32 * 0.21).sin()).collect();
    let right: Vec<_> = (0..256).map(|i| (i as f32 * 0.09).cos()).collect();
    let actual = process(&mut plan, &left, &right);
    let scaled_left: Vec<_> = left.iter().map(|value| value * 0.5).collect();
    let scaled_right: Vec<_> = right.iter().map(|value| value * 0.5).collect();
    let mut expected_left = vec![0.0; 256];
    let mut expected_right = vec![0.0; 256];
    let mut filter = Filter::new(48_000.0);
    filter.set_parameter(0, 2.0);
    filter.set_parameter(1, 1500.0);
    filter.process_planar(
        [&scaled_left, &scaled_right],
        [&mut expected_left, &mut expected_right],
    );
    assert_eq!(actual, [expected_left, expected_right]);
}

#[test]
fn gain_smooths_parameter_and_mute_changes() {
    let description = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::Gain { gain: 1.0 }),
            node(3, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0)],
    };
    let mut plan = description.compile(48_000.0, 128).unwrap();
    assert!(plan.set_parameter(2, 0, -1.0)); // legacy Gain clamps to zero
    let [left, right] = process(&mut plan, &[1.0; 128], &[0.5; 128]);
    assert!(left[0] < 1.0 && left[0] > left[127] && left[127] > 0.0);
    assert_eq!(right[0], left[0] * 0.5);
    assert!(plan.set_parameter(2, 0, 1.0));
    let [recovered, _] = process(&mut plan, &[1.0; 128], &[1.0; 128]);
    assert!(recovered[0] > left[127] && recovered[127] > recovered[0]);
    assert!(plan.set_parameter(2, 1, 1.0));
    let [muted, _] = process(&mut plan, &[1.0; 128], &[1.0; 128]);
    assert!(muted[127] < muted[0]);
}

#[test]
fn gain_smoothing_reaches_the_requested_value_instead_of_stalling() {
    let description = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::Gain { gain: 1.0 }),
            node(3, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0)],
    };
    let mut plan = description.compile(48_000., 128).unwrap();
    let target = 0.5_f32.powf(1.0 / 580.0);
    assert!(plan.set_parameter(2, 0, target));
    let mut settled = 1.0;
    for _ in 0..400 {
        settled = process(&mut plan, &[1.0; 128], &[1.0; 128])[0][127];
    }
    assert_eq!(settled, target);
}

#[test]
fn branch_sum_and_linear_blend_route_explicit_sources() {
    let description = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::Gain { gain: 0.5 }),
            node(3, NodeKind::Constant { value: 0.25 }),
            node(
                4,
                NodeKind::Sum2 {
                    gain_a: 1.0,
                    gain_b: 1.0,
                },
            ),
            node(5, NodeKind::LinearBlend { mix: 0.5 }),
            node(6, NodeKind::Output),
        ],
        connections: vec![
            edge(1, 2, 0),
            edge(2, 4, 0),
            edge(3, 4, 1),
            edge(4, 5, 0),
            edge(1, 5, 1),
            edge(5, 6, 0),
        ],
    };
    let mut plan = description.compile(48_000.0, 4).unwrap();
    assert_eq!(
        process(&mut plan, &[1.0; 4], &[0.0; 4]),
        [vec![0.875; 4], vec![0.125; 4]]
    );
    assert!(plan.set_parameter(5, 0, 1.0));
    let [mut out_l, mut out_r] = process(&mut plan, &[1.0; 4], &[0.0; 4]);
    assert!(
        out_l[0] > 0.875 && out_l[0] < 0.9,
        "LinearBlend mix should glide smoothly from 0.875, got {}",
        out_l[0]
    );
    for _ in 0..2500 {
        [out_l, out_r] = process(&mut plan, &[1.0; 4], &[0.0; 4]);
    }
    assert!(
        out_l.iter().all(|&v| (v - 1.0).abs() < 1e-5) && out_r.iter().all(|&v| v.abs() < 1e-5),
        "LinearBlend should settle to [1.0, 0.0], got [{:?}, {:?}]",
        out_l,
        out_r
    );
}

#[test]
fn crossfader_uses_stereo_sources_and_smooths_position() {
    let description = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::Constant { value: 0.25 }),
            node(
                3,
                NodeKind::Crossfader {
                    position: -1.0,
                    curve: 0.0,
                    mix: 1.0,
                },
            ),
            node(4, NodeKind::Output),
        ],
        connections: vec![edge(1, 3, 0), edge(2, 3, 1), edge(3, 4, 0)],
    };
    let mut plan = description.compile(48_000.0, 128).unwrap();
    assert_eq!(
        process(&mut plan, &[1.0; 128], &[0.5; 128]),
        [vec![1.0; 128], vec![0.5; 128]]
    );
    assert!(plan.set_parameter(3, 0, 1.0));
    let [left, right] = process(&mut plan, &[1.0; 128], &[0.5; 128]);
    assert!(left[0] > left[127] && left[127] > 0.25);
    assert!(right[0] > right[127] && right[127] > 0.25);
    assert!(!plan.set_parameter(3, 3, 0.5));
}

#[test]
fn mixer_routes_first_and_last_of_thirty_two_stereo_busses() {
    let mut gains = vec![0.0; 32];
    gains[0] = 1.0;
    gains[31] = 1.0;
    let mut pans = vec![0.0; 32];
    pans[0] = -1.0;
    pans[31] = 1.0;
    let description = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::Constant { value: 0.25 }),
            node(
                3,
                NodeKind::Mixer {
                    inputs: 32,
                    gains,
                    pans,
                    master: 1.0,
                },
            ),
            node(4, NodeKind::Output),
        ],
        connections: vec![edge(1, 3, 0), edge(2, 3, 31), edge(3, 4, 0)],
    };
    let mut plan = description.compile(48_000.0, 4).unwrap();
    let [left, right] = process(&mut plan, &[1.0; 4], &[0.5; 4]);
    assert!(left.iter().all(|value| (value - 1.0).abs() < 1e-6));
    assert!(right.iter().all(|value| (value - 0.25).abs() < 1e-6));
    assert!(plan.set_parameter(3, 64, 0.0));
    assert!(!plan.set_parameter(3, 65, 0.0)); // linked depth requires exactly two buses

    // Port 32 is the master-gain parameter port of a 32-input mixer; the
    // first port past every signal and parameter port is invalid.
    let mut invalid = description;
    let beyond = invalid.nodes[2].kind.input_count();
    invalid.connections.push(edge(1, 3, beyond));
    assert!(matches!(
        invalid.compile(48_000.0, 4),
        Err(GraphError::InvalidPort(3, port)) if port == beyond
    ));
}

#[test]
fn two_bus_mixer_links_depth_and_restores_independent_gains() {
    let description = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::Constant { value: 0.25 }),
            node(
                3,
                NodeKind::Mixer {
                    inputs: 2,
                    gains: vec![0.25, 0.75],
                    pans: vec![0.0, 0.0],
                    master: 1.0,
                },
            ),
            node(4, NodeKind::Output),
        ],
        connections: vec![edge(1, 3, 0), edge(2, 3, 1), edge(3, 4, 0)],
    };
    let mut plan = description.compile(48_000.0, 128).unwrap();
    let input = [1.0; 128];
    let settle = |plan: &mut ExecutionPlan| {
        let mut output = [Vec::new(), Vec::new()];
        for _ in 0..128 {
            output = process(plan, &input, &input);
        }
        output[0][127]
    };
    let independent = settle(&mut plan);
    assert!((independent - (0.25 + 0.75 * 0.25) * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
    assert!(plan.set_parameter(3, 65, 0.0));
    assert!(plan.set_parameter(3, 66, 1.0));
    let base = settle(&mut plan);
    assert!(
        (base - std::f32::consts::FRAC_1_SQRT_2).abs() < 5e-5,
        "base {base}"
    );
    assert!(plan.set_parameter(3, 65, 1.0));
    let additive = settle(&mut plan);
    assert!((additive - 0.25 * std::f32::consts::FRAC_1_SQRT_2).abs() < 5e-5);
    assert!(plan.set_parameter(3, 1, 0.4));
    assert!(plan.set_parameter(3, 2, 0.6));
    assert!((settle(&mut plan) - additive).abs() < 5e-5);
    assert!(plan.set_parameter(3, 66, 0.0));
    assert!(
        (settle(&mut plan) - (0.4 + 0.6 * 0.25) * std::f32::consts::FRAC_1_SQRT_2).abs() < 5e-5
    );
    assert!(!plan.set_parameter(3, 67, 0.5));
}

#[test]
fn note_events_take_effect_at_sample_offsets() {
    let description = GraphDescription {
        nodes: vec![node(1, NodeKind::VoiceSynth), node(2, NodeKind::Output)],
        connections: vec![edge(1, 2, 0)],
    };
    let mut plan = description.compile(48_000.0, 128).unwrap();
    plan.set_parameter(1, 1, 0.001);
    plan.set_parameter(1, 4, 0.001);
    let mut left = [0.0; 128];
    let mut right = [0.0; 128];
    let input = [0.0; 128];
    let events = [
        TimedEvent {
            offset: 10,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 69,
                velocity: 127,
            },
        },
        TimedEvent {
            offset: 40,
            node: 1,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 69,
            },
        },
    ];
    plan.process_with_events([&input, &input], [&mut left, &mut right], &events)
        .unwrap();
    assert!(left[..10].iter().all(|value| *value == 0.0));
    assert_eq!(left[10], 0.0); // phase and envelope both start at zero
    assert!(left[12..40].iter().any(|value| value.abs() > 0.001));
    assert!(left[90..].iter().all(|value| *value == 0.0));
    assert_eq!(left, right);

    let invalid = [TimedEvent {
        offset: 128,
        node: 1,
        kind: EventKind::AllNotesOff,
    }];
    assert_eq!(
        plan.process_with_events([&input, &input], [&mut left, &mut right], &invalid),
        Err(EventError::OffsetOutOfRange)
    );
}

#[test]
fn typed_midi_chain_matches_direct_timed_voice_events_and_held_remap() {
    let routed = GraphDescription {
        nodes: vec![
            node(1, NodeKind::MidiInput),
            node(2, NodeKind::MidiTranspose { semitones: 7.0 }),
            node(3, NodeKind::VoiceSynth),
            node(4, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 4, 0)],
    };
    let direct = GraphDescription {
        nodes: vec![node(3, NodeKind::VoiceSynth), node(4, NodeKind::Output)],
        connections: vec![edge(3, 4, 0)],
    };
    let mut routed = routed.compile(48_000.0, 128).unwrap();
    let mut direct = direct.compile(48_000.0, 128).unwrap();
    let silence = [0.0; 128];
    let mut routed_audio = [0.0; 128];
    let mut routed_right = [0.0; 128];
    let mut direct_audio = [0.0; 128];
    let mut direct_right = [0.0; 128];
    for (plan, target, note, left, right) in [
        (&mut routed, 1, 60, &mut routed_audio, &mut routed_right),
        (&mut direct, 3, 67, &mut direct_audio, &mut direct_right),
    ] {
        plan.process_with_events(
            [&silence, &silence],
            [left, right],
            &[TimedEvent {
                offset: 10,
                node: target,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note,
                    velocity: 100,
                },
            }],
        )
        .unwrap();
    }
    assert_eq!(routed_audio, direct_audio);
    assert_eq!(routed_right, direct_right);

    assert!(routed.set_parameter(2, 0, 12.0));
    let remap = [
        TimedEvent {
            offset: 0,
            node: 3,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 67,
            },
        },
        TimedEvent {
            offset: 0,
            node: 3,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 72,
                velocity: 100,
            },
        },
    ];
    direct
        .process_with_events(
            [&silence, &silence],
            [&mut direct_audio, &mut direct_right],
            &remap,
        )
        .unwrap();
    routed.process([&silence, &silence], [&mut routed_audio, &mut routed_right]);
    assert_eq!(routed_audio, direct_audio);

    let wrong_type = GraphDescription {
        nodes: vec![node(1, NodeKind::MidiInput), node(2, NodeKind::Output)],
        connections: vec![edge(1, 2, 0)],
    };
    assert!(matches!(
        wrong_type.compile(48_000.0, 128),
        Err(GraphError::SignalTypeMismatch(1, 2, 0))
    ));
}

#[test]
fn arpeggiator_deadlines_and_audio_do_not_depend_on_block_size() {
    fn run(block: usize) -> (Vec<f32>, Vec<(usize, EventKind)>) {
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::MidiInput),
                node(
                    2,
                    NodeKind::MidiArpeggiator {
                        rate: 8.0,
                        mode: 0.0,
                    },
                ),
                node(3, NodeKind::VoiceSynth),
                node(4, NodeKind::Output),
            ],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 4, 0)],
        };
        let mut plan = graph.compile(48_000.0, block).unwrap();
        let silence = vec![0.0; block];
        let mut audio = Vec::with_capacity(12_288);
        let mut trace = Vec::new();
        let mut last_sequence = 0;
        for start in (0..12_288).step_by(block) {
            let mut events = Vec::new();
            for (frame, kind) in [
                (
                    0,
                    EventKind::NoteOn {
                        channel: 0,
                        note: 60,
                        velocity: 90,
                    },
                ),
                (
                    480,
                    EventKind::NoteOn {
                        channel: 0,
                        note: 64,
                        velocity: 100,
                    },
                ),
                (9500, EventKind::AllNotesOff),
            ] {
                if (start..start + block).contains(&frame) {
                    events.push(TimedEvent {
                        offset: frame - start,
                        node: 1,
                        kind,
                    });
                }
            }
            let mut left = vec![0.0; block];
            let mut right = vec![0.0; block];
            plan.process_with_events([&silence, &silence], [&mut left, &mut right], &events)
                .unwrap();
            audio.extend_from_slice(&left);
            for index in 0..plan.midi_trace_count() {
                let entry = plan.midi_trace_entry(index).unwrap();
                if entry.sequence > last_sequence {
                    assert!(
                        entry.offset < block,
                        "trace offset must belong to this block"
                    );
                    trace.push((start + entry.offset, entry.kind));
                    last_sequence = entry.sequence;
                }
            }
        }
        (audio, trace)
    }
    let expected = vec![
        (
            1440,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 90,
            },
        ),
        (
            5040,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (
            7440,
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100,
            },
        ),
        (
            9500,
            EventKind::NoteOff {
                channel: 0,
                note: 64,
            },
        ),
    ];
    let (audio, trace) = run(64);
    assert_eq!(trace, expected);
    assert!(audio[1500..4500].iter().any(|sample| sample.abs() > 0.001));
    for block in [128, 256] {
        let (other_audio, other_trace) = run(block);
        assert_eq!(other_trace, expected);
        assert_eq!(other_audio, audio);
    }
}

#[test]
fn midi_trace_distinguishes_suppressed_and_emitted_notes_at_their_offsets() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::MidiInput),
            node(
                2,
                NodeKind::MidiNoteFilter {
                    low: 36.0,
                    high: 96.0,
                    mode: 0,
                },
            ),
            node(3, NodeKind::VoiceSynth),
            node(4, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 4, 0)],
    };
    let mut plan = graph.compile(48_000.0, 128).unwrap();
    let silence = [0.0; 128];
    let mut left = [0.0; 128];
    let mut right = [0.0; 128];
    let events = [
        TimedEvent {
            offset: 7,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 20,
                velocity: 90,
            },
        },
        TimedEvent {
            offset: 9,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        },
    ];
    plan.process_with_events([&silence, &silence], [&mut left, &mut right], &events)
        .unwrap();
    assert_eq!(plan.midi_trace_count(), 2);
    assert_eq!(
        plan.midi_trace_entry(0),
        Some(MidiTraceEntry {
            sequence: 1,
            node: 2,
            offset: 7,
            kind: events[0].kind,
            emitted: false,
        })
    );
    assert_eq!(
        plan.midi_trace_entry(1),
        Some(MidiTraceEntry {
            sequence: 2,
            node: 2,
            offset: 9,
            kind: events[1].kind,
            emitted: true,
        })
    );
    assert!(plan.set_parameter(2, 2, 1.0));
    assert_eq!(
        plan.midi_trace_entry(2).unwrap().kind,
        EventKind::NoteOff {
            channel: 0,
            note: 60
        }
    );
    assert_eq!(
        plan.midi_trace_entry(3).unwrap().kind,
        EventKind::NoteOn {
            channel: 0,
            note: 20,
            velocity: 90
        }
    );
    assert_eq!(plan.midi_trace_entry(4), None);
    for mode in (0..20).map(|index| (index % 2) as f32) {
        assert!(plan.set_parameter(2, 2, mode));
    }
    assert_eq!(plan.midi_trace_count(), MIDI_TRACE_CAPACITY);
    assert_eq!(plan.midi_trace_entry(0).unwrap().sequence, 13);
    assert_eq!(
        plan.midi_trace_entry(MIDI_TRACE_CAPACITY - 1)
            .unwrap()
            .sequence,
        44
    );
}

#[test]
fn oscillator_phase_continues_across_block_boundaries() {
    let description = GraphDescription {
        nodes: vec![
            node(
                1,
                NodeKind::Oscillator {
                    frequency: 440.0,
                    amplitude: 0.5,
                    waveform: 0,
                },
            ),
            node(2, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0)],
    };
    let mut whole = description.compile(48_000.0, 128).unwrap();
    let mut split = description.compile(48_000.0, 128).unwrap();
    let silence = [0.0; 128];
    let [expected, _] = process(&mut whole, &silence, &silence);
    let [first, _] = process(&mut split, &silence[..64], &silence[..64]);
    let [second, _] = process(&mut split, &silence[..64], &silence[..64]);
    assert_eq!(expected, [first, second].concat());
}

#[test]
fn control_ports_are_typed_and_modulate_audio_per_sample() {
    let nodes = vec![
        node(1, NodeKind::Constant { value: 1.0 }),
        node(
            2,
            NodeKind::Lfo {
                waveform: 0,
                rate: 10.0,
            },
        ),
        node(
            3,
            NodeKind::ModulatedGain {
                base: 0.5,
                depth: 0.4,
            },
        ),
        node(4, NodeKind::Output),
    ];
    let wrong = GraphDescription {
        nodes: nodes.clone(),
        connections: vec![edge(2, 4, 0)],
    };
    assert!(matches!(
        wrong.compile(1_000.0, 100),
        Err(GraphError::SignalTypeMismatch(2, 4, 0))
    ));
    let graph = GraphDescription {
        nodes,
        connections: vec![edge(1, 3, 0), edge(2, 3, 1), edge(3, 4, 0)],
    };
    let mut plan = graph.compile(1_000.0, 100).unwrap();
    let input = [0.0; 100];
    let [left, right] = process(&mut plan, &input, &input);
    assert_eq!(left, right);
    assert!((left[0] - 0.5).abs() < 1e-6);
    assert!((left[25] - 0.9).abs() < 1e-5);
    assert!((left[75] - 0.1).abs() < 1e-5);
}

#[test]
fn slew_control_preserves_cv_type_and_changes_modulation_shape() {
    let make_graph = |up, down| GraphDescription {
        nodes: vec![
            node(1, NodeKind::Constant { value: 0.5 }),
            node(
                2,
                NodeKind::Lfo {
                    waveform: 2,
                    rate: 20.0,
                },
            ),
            node(3, NodeKind::SlewControl { up, down }),
            node(
                4,
                NodeKind::ModulatedGain {
                    base: 0.5,
                    depth: 0.5,
                },
            ),
            node(5, NodeKind::Output),
        ],
        connections: vec![edge(1, 4, 0), edge(2, 3, 0), edge(3, 4, 1), edge(4, 5, 0)],
    };
    let mut direct = make_graph(1.0, 1.0).compile(1_000.0, 100).unwrap();
    let mut smoothed = make_graph(12.0, 40.0).compile(1_000.0, 100).unwrap();
    let silence = [0.0; 100];
    let [dry, _] = process(&mut direct, &silence, &silence);
    let [slewed, _] = process(&mut smoothed, &silence, &silence);
    assert!(
        dry.iter()
            .zip(slewed.iter())
            .any(|(a, b)| (a - b).abs() > 0.02)
    );
    let mut invalid = make_graph(12.0, 40.0);
    invalid.connections[1] = edge(1, 3, 0);
    assert!(matches!(
        invalid.compile(1_000.0, 100),
        Err(GraphError::SignalTypeMismatch(1, 3, 0))
    ));
}

#[test]
fn scalar_cv_chain_routes_hold_transform_and_four_input_mix() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::Constant { value: 0.5 }),
            node(
                2,
                NodeKind::Lfo {
                    waveform: 1,
                    rate: 5.0,
                },
            ),
            node(
                3,
                NodeKind::Lfo {
                    waveform: 2,
                    rate: 10.0,
                },
            ),
            node(4, NodeKind::SampleHold { mode: 0 }),
            node(
                5,
                NodeKind::AttenuverterBias {
                    amount: -0.5,
                    bias: 0.2,
                },
            ),
            node(
                6,
                NodeKind::CvMix {
                    levels: [0.8, 0.2, 0.0, 0.0],
                    offset: 0.1,
                },
            ),
            node(
                7,
                NodeKind::ModulatedGain {
                    base: 0.5,
                    depth: 0.5,
                },
            ),
            node(8, NodeKind::Output),
        ],
        connections: vec![
            edge(1, 7, 0),
            edge(2, 4, 0),
            edge(3, 4, 1),
            edge(4, 5, 0),
            edge(5, 6, 0),
            edge(2, 6, 1),
            edge(6, 7, 1),
            edge(7, 8, 0),
        ],
    };
    let mut plan = graph.clone().compile(1_000.0, 100).unwrap();
    let silence = [0.0; 100];
    let [left, right] = process(&mut plan, &silence, &silence);
    assert_eq!(left, right);
    assert!(left.iter().all(|sample| sample.is_finite()));
    assert!(plan.node_meter(4, 0).unwrap().abs() <= 1.0);
    assert!(plan.node_meter(5, 0).unwrap().abs() <= 1.0);
    assert!(plan.node_meter(6, 0).unwrap().abs() <= 1.0);
    assert!((0.0..=2.0).contains(&plan.node_meter(7, 0).unwrap()));
    let mut invalid = graph;
    invalid.connections[3] = edge(1, 5, 0);
    assert!(matches!(
        invalid.compile(1_000.0, 100),
        Err(GraphError::SignalTypeMismatch(1, 5, 0))
    ));
}

#[test]
fn compare_and_range_use_control_block_ticks_and_distinct_trigger_port() {
    let graph = |output_port| GraphDescription {
        nodes: vec![
            node(1, NodeKind::Constant { value: 1.0 }),
            node(
                2,
                NodeKind::Lfo {
                    waveform: 0,
                    rate: 1.0,
                },
            ),
            node(3, NodeKind::CvCompare),
            node(4, NodeKind::CvRange),
            node(
                5,
                NodeKind::ModulatedGain {
                    base: 0.0,
                    depth: 1.0,
                },
            ),
            node(6, NodeKind::Output),
        ],
        connections: vec![
            edge(2, 3, 0),
            Connection {
                from: 3,
                output_port,
                to: 4,
                input_port: 0,
            },
            edge(4, 5, 1),
            edge(1, 5, 0),
            edge(5, 6, 0),
        ],
    };
    let mut gate = graph(0).compile(1_000.0, 10).unwrap();
    let mut trigger = graph(1).compile(1_000.0, 10).unwrap();
    for plan in [&mut gate, &mut trigger] {
        assert!(plan.set_parameter(4, 0, 0.2));
        assert!(plan.set_parameter(4, 1, 0.7));
        assert!(plan.set_parameter(4, 2, 1.0));
    }
    let silence = [0.0; 10];
    for pulse in [1.0, 1.0, 0.0] {
        let [gate_audio, _] = process(&mut gate, &silence, &silence);
        let [trigger_audio, _] = process(&mut trigger, &silence, &silence);
        assert_eq!(gate.node_meter(3, 0), Some(1.0));
        assert_eq!(trigger.node_meter(3, 1), Some(pulse));
        assert_eq!(gate.node_meter(4, 0), Some(0.7));
        assert_eq!(
            trigger.node_meter(4, 0),
            Some(if pulse > 0.0 { 0.7 } else { 0.2 })
        );
        assert!(gate_audio.last().unwrap() > trigger_audio.last().unwrap() || pulse > 0.0);
    }
    assert!(matches!(
        GraphDescription {
            connections: vec![edge(1, 3, 0)],
            ..graph(0)
        }
        .compile(1_000.0, 10),
        Err(GraphError::SignalTypeMismatch(1, 3, 0))
    ));
}

#[test]
fn patchable_routes_preserve_kernels_and_recompute_reachability() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::Constant { value: 0.5 }),
            node(
                2,
                NodeKind::Lfo {
                    waveform: 0,
                    rate: 2.0,
                },
            ),
            node(
                3,
                NodeKind::AttenuverterBias {
                    amount: 1.0,
                    bias: 0.0,
                },
            ),
            node(
                4,
                NodeKind::ModulatedGain {
                    base: 0.5,
                    depth: 0.5,
                },
            ),
            node(5, NodeKind::Output),
            node(
                6,
                NodeKind::Lfo {
                    waveform: 1,
                    rate: 3.0,
                },
            ),
        ],
        connections: vec![edge(1, 4, 0), edge(2, 3, 0), edge(3, 4, 1), edge(4, 5, 0)],
    };
    let mut plan = graph.compile_patchable(1_000.0, 100).unwrap();
    assert_eq!(plan.node_count(), 6);
    assert!(!plan.nodes.iter().find(|node| node.id == 6).unwrap().active);
    let silence = [0.0; 100];
    process(&mut plan, &silence, &silence);
    let scaled = plan.node_meter(3, 0).unwrap();
    assert!(plan.set_route(4, 1, None).is_ok());
    assert!(!plan.nodes.iter().find(|node| node.id == 3).unwrap().active);
    assert_eq!(plan.node_meter(3, 0), Some(scaled));
    assert!(plan.set_route(4, 1, Some(6)).is_ok());
    assert!(plan.nodes.iter().find(|node| node.id == 6).unwrap().active);
    assert!(!plan.nodes.iter().find(|node| node.id == 3).unwrap().active);
    assert_eq!(
        plan.set_route(4, 1, Some(1)),
        Err(GraphError::SignalTypeMismatch(1, 4, 1))
    );
    assert_eq!(
        plan.set_route(4, 0, Some(2)),
        Err(GraphError::SignalTypeMismatch(2, 4, 0))
    );
    assert_eq!(plan.set_route(3, 0, Some(3)), Err(GraphError::Cycle));
    let [left, right] = process(&mut plan, &silence, &silence);
    assert_eq!(left, right);
    assert!(left.iter().all(|value| value.is_finite()));
    assert_eq!(plan.node_meter(3, 0), Some(scaled));
    assert_eq!(plan.node_active(3), Some(false));
    assert!(plan.set_route(4, 1, Some(3)).is_ok());
    process(&mut plan, &silence, &silence);
    assert_ne!(plan.node_meter(3, 0), Some(scaled));
    assert_eq!(plan.node_active(3), Some(true));
    let mut fixed = graph.compile(1_000.0, 100).unwrap();
    assert_eq!(
        fixed.set_route(4, 1, Some(2)),
        Err(GraphError::RouteChangeUnavailable)
    );
}

#[test]
fn patchable_route_reorders_later_source_and_rejects_a_real_cycle() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::Gain { gain: 0.5 }),
            node(3, NodeKind::Output),
            node(4, NodeKind::Gain { gain: 0.8 }),
            node(5, NodeKind::Gain { gain: 0.5 }),
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(1, 4, 0), edge(4, 5, 0)],
    };
    let mut plan = graph.compile_patchable(48_000.0, 128).unwrap();
    let target = plan.nodes.iter().position(|node| node.id == 2).unwrap();
    let source = plan.nodes.iter().position(|node| node.id == 5).unwrap();
    assert!(source > target);
    let input = [1.0; 128];
    let before = process(&mut plan, &input, &input);
    assert!((before[0][127] - 0.5).abs() < 1e-6);
    plan.set_route(2, 0, Some(5)).unwrap();
    let after = process(&mut plan, &input, &input);
    assert!((after[0][127] - 0.2).abs() < 1e-6);
    assert_eq!(plan.nodes[plan.output_index.unwrap()].id, 3);
    assert_eq!(plan.nodes.last().unwrap().id, 3);
    assert_eq!(plan.set_route(5, 0, Some(2)), Err(GraphError::Cycle));
    assert_eq!(process(&mut plan, &input, &input), after);
}

#[test]
fn route_reorder_keeps_oscillator_phase_when_reactivated() {
    let graph = GraphDescription {
        nodes: vec![
            node(
                1,
                NodeKind::Oscillator {
                    frequency: 440.0,
                    amplitude: 1.0,
                    waveform: 0,
                },
            ),
            node(2, NodeKind::Gain { gain: 1.0 }),
            node(3, NodeKind::Output),
            node(
                4,
                NodeKind::Oscillator {
                    frequency: 220.0,
                    amplitude: 1.0,
                    waveform: 0,
                },
            ),
            node(5, NodeKind::Gain { gain: 1.0 }),
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(4, 5, 0)],
    };
    let mut switched = graph.compile_patchable(48_000.0, 128).unwrap();
    let mut reference = graph.compile_patchable(48_000.0, 128).unwrap();
    let silence = [0.0; 128];
    assert_eq!(
        process(&mut switched, &silence, &silence),
        process(&mut reference, &silence, &silence)
    );
    let source = switched.nodes.iter().position(|node| node.id == 5).unwrap();
    let target = switched.nodes.iter().position(|node| node.id == 2).unwrap();
    assert!(source > target);
    switched.set_route(2, 0, Some(5)).unwrap();
    process(&mut switched, &silence, &silence);
    switched.set_route(2, 0, Some(1)).unwrap();
    assert_eq!(
        process(&mut switched, &silence, &silence),
        process(&mut reference, &silence, &silence)
    );
}

#[test]
fn patchable_ring_audio_route_switches_modulator_and_resumes_phase() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(
                2,
                NodeKind::RingModulator {
                    params: [180.0, 1.0, 1.0, 0.0, 1.0],
                },
            ),
            node(3, NodeKind::Output),
            node(
                4,
                NodeKind::Lfo {
                    waveform: 0,
                    rate: 2.0,
                },
            ),
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0)],
    };
    let mut switched = graph.clone().compile_patchable(48_000.0, 128).unwrap();
    let mut internal = graph.compile_patchable(48_000.0, 128).unwrap();
    let carrier = [0.5; 128];
    let first = process(&mut switched, &carrier, &carrier);
    assert_eq!(first, process(&mut internal, &carrier, &carrier));
    assert!(switched.set_route(2, 1, Some(1)).is_ok());
    assert_eq!(
        switched.set_route(2, 1, Some(4)),
        Err(GraphError::SignalTypeMismatch(4, 2, 1))
    );
    assert_eq!(switched.set_route(2, 1, Some(2)), Err(GraphError::Cycle));
    let [left, right] = process(&mut switched, &carrier, &carrier);
    assert!(
        left.iter()
            .chain(right.iter())
            .all(|sample| (*sample - 0.25).abs() < 1e-6)
    );
    assert!(switched.set_route(2, 1, None).is_ok());
    assert_eq!(
        process(&mut switched, &carrier, &carrier),
        process(&mut internal, &carrier, &carrier)
    );
}

#[test]
fn envelope_control_routes_audio_detector_to_cv_without_host_messages() {
    let nodes = vec![
        node(1, NodeKind::InputRaw),
        node(
            2,
            NodeKind::EnvelopeControl {
                attack_ms: 0.1,
                release_ms: 20.0,
                sensitivity: 1.0,
                highpass_hz: 5.0,
                mode: 0,
            },
        ),
        node(
            3,
            NodeKind::ModulatedGain {
                base: 1.0,
                depth: -1.0,
            },
        ),
        node(4, NodeKind::Output),
    ];
    let description = GraphDescription {
        nodes: nodes.clone(),
        connections: vec![edge(1, 2, 0), edge(1, 3, 0), edge(2, 3, 1), edge(3, 4, 0)],
    };
    let mut plan = description.compile(48_000.0, 256).unwrap();
    let [left, right] = process(&mut plan, &[0.6; 256], &[0.4; 256]);
    assert!(left[255] < left[0]);
    assert!(right[255] < right[0]);
    assert!(plan.node_meter(2, 0).unwrap() > 0.0);
    let bad = GraphDescription {
        nodes,
        connections: vec![edge(1, 2, 0), edge(2, 4, 0)],
    };
    assert_eq!(
        bad.compile(48_000.0, 256).err(),
        Some(GraphError::SignalTypeMismatch(2, 4, 0))
    );
}

#[test]
fn rejects_cycles_and_duplicate_input_ports() {
    let nodes = vec![
        node(1, NodeKind::Gain { gain: 1.0 }),
        node(2, NodeKind::Gain { gain: 1.0 }),
        node(3, NodeKind::Output),
    ];
    let cyclic = GraphDescription {
        nodes: nodes.clone(),
        connections: vec![edge(1, 2, 0), edge(2, 1, 0), edge(2, 3, 0)],
    };
    assert!(matches!(
        cyclic.compile(48_000.0, 128),
        Err(GraphError::Cycle)
    ));
    let double = GraphDescription {
        nodes,
        connections: vec![edge(1, 3, 0), edge(2, 3, 0)],
    };
    assert!(matches!(
        double.compile(48_000.0, 128),
        Err(GraphError::OccupiedPort(3, 0))
    ));
    let invalid_output = GraphDescription {
        nodes: vec![
            node(1, NodeKind::Output),
            node(2, NodeKind::Gain { gain: 1.0 }),
        ],
        connections: vec![edge(1, 2, 0)],
    };
    assert!(matches!(
        invalid_output.compile(48_000.0, 128),
        Err(GraphError::OutputAsSource(1))
    ));
}

#[test]
fn every_catalog_parameter_reads_back_its_target() {
    // Prepared hosts read every initial parameter back after preparation;
    // a kind without readback cannot start in Studio.
    for spec in crate::node_catalog::WORKSPACE_TYPES.iter() {
        let Some(kind) = NodeKind::from_abi_code(spec.code, spec.a as f32, spec.b as f32) else {
            continue;
        };
        if matches!(
            kind,
            NodeKind::Output | NodeKind::InputRaw | NodeKind::InputSidechain | NodeKind::MidiInput
        ) {
            continue;
        }
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, kind.clone()),
                node(3, NodeKind::Output),
            ],
            connections: if kind.input_count() > 0
                && kind.input_signal(0) == SignalKind::Audio
                && kind.output_port_signal(0) == Some(SignalKind::Audio)
            {
                vec![edge(1, 2, 0), edge(2, 3, 0)]
            } else if kind.output_port_signal(0) == Some(SignalKind::Audio) {
                vec![edge(2, 3, 0)]
            } else {
                vec![edge(1, 3, 0)]
            },
        };
        let plan = match graph.compile(48_000.0, 64) {
            Ok(plan) => plan,
            Err(error) => panic!("{} failed to compile: {error:?}", spec.id),
        };
        if !plan.nodes.iter().any(|entry| entry.id == 2) {
            continue; // pruned: not on an audible path and not a root
        }
        for parameter in crate::parameter_catalog::workspace_parameters(spec.id) {
            assert!(
                plan.parameter_target(2, parameter.id)
                    .is_some_and(f32::is_finite),
                "{} parameter {} has no target readback",
                spec.id,
                parameter.id
            );
        }
    }
}

#[test]
fn utility_kinds_declare_their_ports() {
    let control = [
        NodeKind::CvMath {
            operation: 0,
            constant: 0.0,
        },
        NodeKind::CvCurve {
            shape: 0,
            amount: 1.0,
        },
        NodeKind::CvSelect { index: 0 },
        NodeKind::CvConvert { mode: 0 },
        NodeKind::Clock {
            tempo: 120.0,
            division: 2,
        },
        NodeKind::Ramp {
            duration_ms: 100.0,
            mode: 0,
        },
        NodeKind::EdgeDetector {
            threshold: 0.5,
            hold_ms: 0.0,
        },
    ];
    for kind in control {
        for port in 0..kind.input_count() {
            assert_eq!(
                kind.input_signal(port),
                SignalKind::Control,
                "{kind:?} in {port}"
            );
            assert!(kind.input_port_name(port).is_some());
        }
        for port in 0..kind.output_port_count() {
            assert_eq!(kind.output_port_signal(port), Some(SignalKind::Control));
            assert!(kind.output_port_name(port).is_some());
        }
    }
    let select = NodeKind::CvSelect { index: 0 };
    assert_eq!(select.signal_input_count(), 9);
    assert_eq!(select.input_port_name(8).as_deref(), Some("select"));
    let switch = NodeKind::AudioSwitch { select: 0 };
    assert_eq!(switch.input_signal(0), SignalKind::Audio);
    assert_eq!(switch.input_signal(1), SignalKind::Audio);
    assert_eq!(switch.input_signal(2), SignalKind::Control);
    let analysis = NodeKind::SignalAnalysis {
        params: signal_analysis::DEFAULTS,
    };
    assert_eq!(analysis.input_signal(0), SignalKind::Audio);
    assert_eq!(analysis.output_port_count(), 4);
    assert!((0..4).all(|port| analysis.output_port_signal(port) == Some(SignalKind::Control)));
    assert_eq!(analysis.output_port_name(2), Some("pitch"));
}

#[test]
fn link_clock_gate_pulses_at_the_session_tempo_and_follows_control_events() {
    use crate::events::{EventKind, TimedEvent};
    // link-clock.gate -> modulated-gain cv on a constant -> output.
    let port = |from, output_port, to, input_port| Connection {
        from,
        output_port,
        to,
        input_port,
    };
    assert_eq!(
        NodeKind::LinkClock { params: [4.0] }.output_port_name(3),
        Some("gate")
    );
    let graph = GraphDescription {
        nodes: vec![
            node(3, NodeKind::Output),
            node(4, NodeKind::LinkClock { params: [4.0] }),
            node(10, NodeKind::Constant { value: 1.0 }),
            node(
                20,
                NodeKind::ModulatedGain {
                    base: 0.0,
                    depth: 1.0,
                },
            ),
        ],
        connections: vec![port(4, 3, 20, 1), edge(10, 20, 0), edge(20, 3, 0)],
    };
    let mut plan = graph.compile(8_000.0, 100).unwrap();
    let silence = [0.0; 100];
    let rising = |plan: &mut ExecutionPlan, blocks: usize| {
        let (mut edges, mut high) = (0, false);
        for _ in 0..blocks {
            let [left, _] = process(plan, &silence, &silence);
            for value in left {
                if !high && value > 0.5 {
                    high = true;
                    edges += 1;
                } else if high && value < 0.5 {
                    high = false;
                }
            }
        }
        edges
    };
    // Default 120 BPM: 10 s of 100-frame blocks at 8 kHz hold 20 beats
    // (plus the gate already high at beat 0).
    let edges = rising(&mut plan, 800);
    assert!((20..=21).contains(&edges), "120 BPM: {edges} beats in 10 s");
    let tempo = TimedEvent {
        node: 4,
        offset: 0,
        kind: EventKind::Control {
            index: 0,
            value: 60.0,
        },
    };
    let mut out = [vec![0.0; 100], vec![0.0; 100]];
    let [l, r] = &mut out;
    plan.process_with_events([&silence, &silence], [l, r], &[tempo])
        .unwrap();
    let edges = rising(&mut plan, 800);
    assert!(
        (9..=11).contains(&edges),
        "60 BPM after a tempo event: {edges} beats in 10 s"
    );
}

#[test]
fn voice_lanes_drive_oscillator_pitch_and_envelope_gates_through_parameter_ports() {
    use crate::events::{EventKind, TimedEvent};
    // midi -> allocator(2); lane k: pitch -> osc frequency port, gate -> adsr gate port,
    // osc -> adsr -> mixer -> output; adsr level -> allocator level-k.
    let allocator = NodeKind::VoiceAllocator { voices: 2 };
    let osc = NodeKind::Oscillator {
        frequency: 100.0,
        amplitude: 0.5,
        waveform: 0,
    };
    let port = |from, output_port, to, input_port| Connection {
        from,
        output_port,
        to,
        input_port,
    };
    let frequency_port = osc.signal_input_count()
        + osc
            .parameter_port_ids()
            .iter()
            .position(|id| *id == 1)
            .unwrap();
    let gate_port = NodeKind::AdsrEnvelope.signal_input_count()
        + NodeKind::AdsrEnvelope
            .parameter_port_ids()
            .iter()
            .position(|id| *id == 4)
            .unwrap();
    assert_eq!(
        osc.input_port_name(frequency_port).as_deref(),
        Some("parameter:1")
    );
    assert_eq!(allocator.input_port_name(2).as_deref(), Some("level-2"));
    assert_eq!(allocator.output_port_name(6), Some("pitch"));
    let graph = GraphDescription {
        nodes: vec![
            node(2, NodeKind::MidiInput),
            node(3, NodeKind::Output),
            node(4, allocator),
            node(10, osc.clone()),
            node(11, osc.clone()),
            node(20, NodeKind::AdsrEnvelope),
            node(21, NodeKind::AdsrEnvelope),
            node(
                30,
                NodeKind::Mixer {
                    inputs: 2,
                    gains: vec![1.0; 2],
                    pans: vec![0.0; 2],
                    master: 1.0,
                },
            ),
            node(40, NodeKind::CvFeedback),
            node(41, NodeKind::CvFeedback),
        ],
        connections: vec![
            edge(2, 4, 0),
            port(4, 2, 10, frequency_port), // pitch-1
            port(4, 6, 11, frequency_port), // pitch-2
            port(4, 0, 20, gate_port),      // gate-1
            port(4, 4, 21, gate_port),      // gate-2
            edge(10, 20, 0),
            edge(11, 21, 0),
            // Envelope levels feed back one block late through cv-feedback.
            port(20, 1, 40, 0),
            port(21, 1, 41, 0),
            port(40, 0, 4, 1), // level-1
            port(41, 0, 4, 2), // level-2
            port(20, 0, 30, 0),
            port(21, 0, 30, 1),
            edge(30, 3, 0),
        ],
    };
    let mut plan = graph.compile(8_000.0, 200).unwrap();
    // Readback reports the authored value, not the modulated one.
    assert_eq!(plan.parameter_target(10, 1), Some(100.0));
    let silence = [0.0; 200];
    let [quiet, _] = process(&mut plan, &silence, &silence);
    assert!(quiet.iter().all(|v| v.abs() < 1e-6), "gates closed: silent");
    let on = |note| TimedEvent {
        node: 2,
        offset: 0,
        kind: EventKind::NoteOn {
            channel: 0,
            note,
            velocity: 100,
        },
    };
    let mut out = [vec![0.0; 200], vec![0.0; 200]];
    let [l, r] = &mut out;
    plan.process_with_events([&silence, &silence], [l, r], &[on(69)])
        .unwrap();
    for _ in 0..3 {
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[])
            .unwrap();
    }
    // Lane 1 holds A4: the oscillator was retuned from 100 Hz to 440 Hz.
    let zero_crossings = out[0]
        .windows(2)
        .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
        .count();
    assert!(
        (10..=12).contains(&zero_crossings),
        "440 Hz over 200 frames at 8 kHz: {zero_crossings}"
    );
    assert_eq!(
        plan.parameter_target(10, 1),
        Some(100.0),
        "authored value survives modulation"
    );
    let energy = |buffer: &[f32]| buffer.iter().map(|v| v * v).sum::<f32>() / buffer.len() as f32;
    let one_voice = energy(&out[0]);
    // A second note lands on lane 2 and sounds alongside the first.
    let [l, r] = &mut out;
    plan.process_with_events([&silence, &silence], [l, r], &[on(57)])
        .unwrap();
    for _ in 0..3 {
        let [l, r] = &mut out;
        plan.process_with_events([&silence, &silence], [l, r], &[])
            .unwrap();
    }
    let two_voices = energy(&out[0]);
    assert!(
        two_voices > one_voice * 1.5,
        "two voices carry more energy: {one_voice} -> {two_voices}"
    );
    // Without the feedback node the same loop is a cycle.
    let mut direct = graph.clone();
    direct.connections.retain(|c| c.to != 40 && c.from != 40);
    direct.connections.push(port(20, 1, 4, 1));
    assert!(matches!(
        direct.compile(8_000.0, 200),
        Err(GraphError::Cycle)
    ));
    // Unplugging the level feedback is a live route change on a patchable plan.
    let mut patchable = graph.compile_patchable(8_000.0, 200).unwrap();
    assert!(patchable.set_route_from(4, 1, None).is_ok());
    assert!(
        patchable.set_route_from(40, 0, Some((21, 1))).is_ok(),
        "feedback can take any source"
    );
    assert!(patchable.set_route_from(10, frequency_port, None).is_ok());
    assert!(
        matches!(
            patchable.set_route_from(10, frequency_port, Some((10, 0))),
            Err(GraphError::SignalTypeMismatch(..))
        ),
        "audio cannot drive a parameter port"
    );
}

#[test]
fn signal_analysis_runs_with_nothing_downstream() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(3, NodeKind::Output),
            node(
                4,
                NodeKind::SignalAnalysis {
                    params: signal_analysis::DEFAULTS,
                },
            ),
        ],
        connections: vec![edge(1, 4, 0), edge(1, 3, 0)],
    };
    let mut plan = graph.compile(48_000.0, 480).unwrap();
    for block in 0..100 {
        let signal: Vec<f32> = (0..480)
            .map(|n| {
                let t = (block * 480 + n) as f64 / 48_000.0;
                0.5 * (std::f64::consts::TAU * 440.0 * t).sin() as f32
            })
            .collect();
        process(&mut plan, &signal, &signal);
    }
    let rms = plan.node_meter(4, 0).unwrap();
    let pitch = plan.node_meter(4, 2).unwrap();
    assert!((rms - 0.5 / 2f32.sqrt()).abs() < 0.02, "rms {rms}");
    assert!((pitch - 440.0).abs() < 2.0, "pitch {pitch}");
}

#[test]
fn universal_idle_sleep_skips_dry_fx_branch_and_wakes_on_mix() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::Svf),
            node(3, NodeKind::LinearBlend { mix: 0.0 }),
            node(4, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0), edge(1, 3, 0), edge(2, 3, 1), edge(3, 4, 0)],
    };
    let mut plan = graph.compile(48_000.0, 128).unwrap();
    let tone: Vec<f32> = (0..128)
        .map(|i| (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * 0.5)
        .collect();

    // Off by default: zero nodes sleep.
    assert!(!plan.idle_sleep());
    let [dry_default, _] = process(&mut plan, &tone, &tone);
    assert_eq!(plan.sleeping_node_count(), 0);

    // Enable universal opt-in idle sleep: SVF wet branch (mix=0) sleeps at 0% CPU.
    plan.set_idle_sleep(true);
    let [dry_sleep, _] = process(&mut plan, &tone, &tone);
    assert_eq!(plan.sleeping_node_count(), 1);
    for (a, b) in dry_default.iter().zip(dry_sleep.iter()) {
        assert!((a - b).abs() < 1e-6);
    }

    // Raise blend mix > 0: SVF wakes immediately on the same block and glides into filtered audio.
    assert!(plan.set_parameter(2, 0, 200.0)); // low cutoff so filtered != dry
    assert!(plan.set_parameter(3, 0, 1.0));
    let [mut wet, _] = process(&mut plan, &tone, &tone);
    assert_eq!(plan.sleeping_node_count(), 0);
    for _ in 0..20 {
        [wet, _] = process(&mut plan, &tone, &tone);
    }
    let diff: f32 = wet
        .iter()
        .zip(tone.iter())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        diff > 0.05,
        "wet branch should wake and filter (diff={diff})"
    );
}

#[test]
fn universal_idle_sleep_skips_silent_finite_tail_fx_and_wakes_on_audio() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::Svf),
            node(3, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0), edge(2, 3, 0)],
    };
    let mut plan = graph.compile(48_000.0, 128).unwrap();
    plan.set_idle_sleep(true);
    let silence = [0.0f32; 128];
    process(&mut plan, &silence, &silence);
    process(&mut plan, &silence, &silence);
    assert!(
        plan.sleeping_node_count() >= 1,
        "silent finite-tail FX should sleep"
    );

    let tone: Vec<f32> = (0..128)
        .map(|i| (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * 0.5)
        .collect();
    let [out, _] = process(&mut plan, &tone, &tone);
    assert_eq!(plan.sleeping_node_count(), 0);
    let peak = out.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    assert!(
        peak > 0.1,
        "FX should wake immediately on non-silent audio (peak={peak})"
    );
}

#[test]
fn idle_sleep_preserves_cv_only_adsr_envelope_across_blocks() {
    // CV-only ADSR (inputs.audio unwired, outputs.level -> ModulatedGain.cv)
    // must NEVER sleep or reset between blocks when idle_sleep is enabled.
    let gate_port = NodeKind::AdsrEnvelope.signal_input_count()
        + NodeKind::AdsrEnvelope
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 4)
            .unwrap();
    let build = || {
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, NodeKind::ControlValue { value: 1.0 }),
                node(3, NodeKind::AdsrEnvelope),
                node(
                    4,
                    NodeKind::ModulatedGain {
                        base: 0.0,
                        depth: 1.0,
                    },
                ),
                node(5, NodeKind::Output),
            ],
            connections: vec![
                edge(2, 3, gate_port),
                Connection {
                    from: 3,
                    output_port: 1, // level (Control)
                    to: 4,
                    input_port: 1, // cv
                },
                edge(1, 4, 0),
                edge(4, 5, 0),
            ],
        };
        let mut plan = graph.compile(48_000.0, 128).unwrap();
        assert!(plan.set_parameter(3, 0, 0.15)); // 150 ms slow attack
        assert!(plan.set_parameter(3, 2, 0.9)); // sustain 0.9
        plan
    };

    let mut plan_off = build();
    let mut plan_on = build();
    plan_on.set_idle_sleep(true);

    let dc = [1.0f32; 128];
    let mut last_off = 0.0f32;
    let mut last_on = 0.0f32;
    for _ in 0..80 {
        let [out_off, _] = process(&mut plan_off, &dc, &dc);
        let [out_on, _] = process(&mut plan_on, &dc, &dc);
        for (a, b) in out_off.iter().zip(out_on.iter()) {
            assert!(
                (a - b).abs() < 1e-6,
                "CV-only ADSR diverged under idle_sleep: off={a}, on={b}"
            );
        }
        last_off = out_off[127];
        last_on = out_on[127];
    }
    assert!(
        last_on > 0.85 && (last_on - last_off).abs() < 1e-6,
        "slow-attack CV-only ADSR must climb cleanly under idle_sleep: on={last_on}, off={last_off}"
    );
}

#[test]
fn idle_sleep_keeps_cv_modulated_linear_blend_and_mixer_branches_active() {
    let blend_kind = NodeKind::LinearBlend { mix: 0.0 };
    let blend_mix_port = blend_kind.signal_input_count()
        + blend_kind
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 0)
            .unwrap();
    let mixer_kind = NodeKind::Mixer {
        inputs: 2,
        gains: vec![0.0; 2],
        pans: vec![0.0; 2],
        master: 1.0,
    };
    let mix_gain_port = mixer_kind.signal_input_count()
        + mixer_kind
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 1)
            .unwrap();
    let build = || {
        let graph = GraphDescription {
            nodes: vec![
                node(1, NodeKind::InputRaw),
                node(2, NodeKind::Svf),
                node(3, NodeKind::ControlValue { value: 1.0 }),
                node(4, NodeKind::LinearBlend { mix: 0.0 }),
                node(5, mixer_kind.clone()),
                node(6, NodeKind::Output),
            ],
            connections: vec![
                edge(1, 2, 0),
                edge(1, 4, 0),
                edge(2, 4, 1),
                edge(3, 4, blend_mix_port),
                edge(4, 5, 0),
                edge(3, 5, mix_gain_port),
                edge(5, 6, 0),
            ],
        };
        let mut plan = graph.compile(48_000.0, 128).unwrap();
        assert!(plan.set_parameter(2, 0, 220.0)); // lowpass cutoff
        assert!(plan.set_parameter(5, 1, 0.0)); // static input1Gain = 0, overridden by CV
        plan
    };

    let mut plan_off = build();
    let mut plan_on = build();
    plan_on.set_idle_sleep(true);

    let tone: Vec<f32> = (0..128)
        .map(|i| (std::f32::consts::TAU * 880.0 * i as f32 / 48_000.0).sin() * 0.5)
        .collect();
    let mut last_on = vec![0.0f32; 128];
    for _ in 0..4 {
        let [out_off, _] = process(&mut plan_off, &tone, &tone);
        let [out_on, _] = process(&mut plan_on, &tone, &tone);
        for (a, b) in out_off.iter().zip(out_on.iter()) {
            assert!(
                (a - b).abs() < 1e-6,
                "CV-modulated blend/mixer branch diverged under idle_sleep: off={a}, on={b}"
            );
        }
        last_on = out_on;
    }
    let peak = last_on.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    assert!(
        peak > 0.02,
        "CV-modulated blend/mixer branch must stay awake and audible (peak={peak})"
    );
}

#[test]
fn idle_sleep_never_leaks_aliased_scratch_from_sleeping_nodes() {
    // Non-patchable `compile()` shares scratch slots across non-overlapping live ranges.
    // Sleeping nodes must zero their scratch slot on EVERY sleeping block so upstream
    // writes into an aliased slot never leak downstream.
    let build = || {
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Svf,
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Delay { max_delay_ms: 20.0 },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Gain { gain: 0.21 },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::LinearBlend { mix: 0.0 },
                },
                NodeSpec {
                    id: 6,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                edge(1, 2, 0),
                edge(2, 3, 0),
                edge(3, 4, 0),
                edge(4, 5, 0),
                edge(1, 5, 1),
                edge(5, 6, 0),
            ],
        };
        graph.compile(48_000.0, 128).unwrap()
    };

    let mut plan_off = build();
    let mut plan_on = build();
    plan_on.set_idle_sleep(true);

    let input = [0.35_f32; 128];
    let zeros = [0.0_f32; 128];
    for blk in 0..64 {
        let src = if blk < 8 { &zeros } else { &input };
        let [out_off, _] = process(&mut plan_off, src, src);
        let [out_on, _] = process(&mut plan_on, src, src);
        for (i, (a, b)) in out_off.iter().zip(out_on.iter()).enumerate() {
            assert!(
                (a - b).abs() < 1e-6,
                "aliased scratch leak under idle_sleep at blk={blk} sample={i}: off={a} on={b}"
            );
        }
    }
}

#[test]
fn idle_sleep_sleeps_idle_poly_voices_behind_modulated_gain_and_wakes_on_note_on() {
    // 6-voice poly synth where each voice mixes a pitch-owned oscillator with an
    // unowned noise generator (breaking strict `voice_owner` propagation on the voice
    // mixer/filter) and terminates at `modulatedGain(base=0, depth=1, cv=adsr.level)`,
    // plus an active LFO modulation route and live UI telemetry (`telemetry_active`).
    let gate_port = NodeKind::AdsrEnvelope.signal_input_count()
        + NodeKind::AdsrEnvelope
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 4)
            .unwrap();
    let osc_kind = NodeKind::Oscillator {
        waveform: 1,
        frequency: 220.0,
        amplitude: 0.5,
    };
    let osc_freq_port = osc_kind.signal_input_count()
        + osc_kind
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 1)
            .unwrap();

    let build = || {
        let mut nodes = vec![
            node(1, NodeKind::MidiInput),
            node(2, NodeKind::VoiceAllocator { voices: 6 }),
            node(
                3,
                NodeKind::Lfo {
                    rate: 2.0,
                    waveform: 0,
                },
            ),
            node(
                4,
                NodeKind::Mixer {
                    inputs: 6,
                    gains: vec![1.0; 6],
                    pans: vec![0.0; 6],
                    master: 1.0,
                },
            ),
            node(5, NodeKind::Output),
        ];
        let mut connections = vec![edge(1, 2, 0), edge(4, 5, 0)];
        let mut osc_ids = Vec::new();
        let mut filter_ids = Vec::new();
        let mut noise_ids = Vec::new();
        let mut adsr_ids = Vec::new();
        for v in 0..6u64 {
            let base = 100 + v * 10;
            let osc = base;
            let noise = base + 1;
            let vmix = base + 2;
            let filt = base + 3;
            let adsr = base + 4;
            let mgain = base + 5;
            osc_ids.push(osc);
            noise_ids.push(noise);
            filter_ids.push(filt);
            adsr_ids.push(adsr);
            nodes.push(node(
                osc,
                NodeKind::Oscillator {
                    frequency: 220.0,
                    waveform: 1,
                    amplitude: 0.5,
                },
            ));
            nodes.push(node(
                noise,
                NodeKind::NoiseGenerator {
                    color: 0.0,
                    level: 0.05,
                },
            ));
            nodes.push(node(
                vmix,
                NodeKind::Mixer {
                    inputs: 2,
                    gains: vec![1.0, 1.0],
                    pans: vec![0.0, 0.0],
                    master: 1.0,
                },
            ));
            nodes.push(node(filt, NodeKind::Svf));
            nodes.push(node(adsr, NodeKind::AdsrEnvelope));
            nodes.push(node(
                mgain,
                NodeKind::ModulatedGain {
                    base: 0.0,
                    depth: 1.0,
                },
            ));
            // VoiceAllocator outputs: 4*v + 0 = gate, 4*v + 2 = pitch
            connections.push(Connection {
                from: 2,
                output_port: (v as usize) * 4 + 2,
                to: osc,
                input_port: osc_freq_port,
            });
            connections.push(Connection {
                from: 2,
                output_port: (v as usize) * 4,
                to: adsr,
                input_port: gate_port,
            });
            connections.push(edge(osc, vmix, 0));
            connections.push(edge(noise, vmix, 1));
            connections.push(edge(vmix, filt, 0));
            connections.push(edge(filt, mgain, 0));
            connections.push(Connection {
                from: adsr,
                output_port: 1, // adsr.level
                to: mgain,
                input_port: 1, // modulatedGain.cv
            });
            connections.push(edge(mgain, 4, v as usize));
        }
        let graph = GraphDescription { nodes, connections };
        let mut plan = graph.compile_patchable(48_000.0, 128).unwrap();
        for &adsr in &adsr_ids {
            assert!(plan.set_parameter(adsr, 0, 0.005));
            assert!(plan.set_parameter(adsr, 1, 0.01));
            assert!(plan.set_parameter(adsr, 2, 0.8));
            assert!(plan.set_parameter(adsr, 3, 0.01));
        }
        // Register global LFO as mod source + route LFO -> every voice filter cutoff,
        // and enable UI telemetry (exactly like a live browser synth face).
        assert!(plan.register_mod_source(&ModSourceSpec {
            slot: 0,
            reduction: ModReduction::First,
            bipolar: true,
            lanes: vec![(3, 0)],
        }));
        plan.set_mod_telemetry_active(true);
        for (slot, &filt) in filter_ids.iter().enumerate() {
            assert!(plan.set_mod_route(&ModRouteSpec {
                slot,
                active: true,
                bypass: false,
                bipolar: true,
                stereo: false,
                src_slot: 0,
                dst_node: filt,
                dst_param: 0,
                amount: 200.0,
                power: 0.0,
                scale: ModScale::Linear,
                min: 20.0,
                max: 20_000.0,
                aux_src_slot: None,
                aux_amount: 1.0,
            }));
        }
        (plan, osc_ids, noise_ids, filter_ids)
    };

    let (mut plan_off, _, _, _) = build();
    let (mut plan_on, osc_ids, noise_ids, filter_ids) = build();
    plan_on.set_idle_sleep(true);

    let zeros = [0.0_f32; 128];
    let is_sleeping = |plan: &ExecutionPlan, node_id: u64| -> bool {
        let idx = plan.nodes.iter().position(|n| n.id == node_id).unwrap();
        plan.node_sleeping[idx]
    };

    // 1. At 0 notes, ALL 6 voices (osc, noise, filter) MUST sleep immediately despite
    //    active mod routes and telemetry_active = true!
    let [mut off_l, mut off_r] = [[0.0_f32; 128], [0.0_f32; 128]];
    let [mut on_l, mut on_r] = [[0.0_f32; 128], [0.0_f32; 128]];
    for _ in 0..4 {
        plan_off
            .process_with_events([&zeros, &zeros], [&mut off_l, &mut off_r], &[])
            .unwrap();
        plan_on
            .process_with_events([&zeros, &zeros], [&mut on_l, &mut on_r], &[])
            .unwrap();
    }
    for v in 0..6 {
        assert!(
            is_sleeping(&plan_on, osc_ids[v]),
            "idle voice {v} oscillator must sleep at 0 notes"
        );
        assert!(
            is_sleeping(&plan_on, noise_ids[v]),
            "idle voice {v} noise must sleep at 0 notes"
        );
        assert!(
            is_sleeping(&plan_on, filter_ids[v]),
            "idle voice {v} filter must sleep at 0 notes"
        );
    }

    // 2. NoteOn wakes ONLY voice 0 on sample 0; voices 1..5 remain asleep.
    let note_on = [TimedEvent {
        offset: 0,
        node: 1,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        },
    }];
    plan_off
        .process_with_events([&zeros, &zeros], [&mut off_l, &mut off_r], &note_on)
        .unwrap();
    plan_on
        .process_with_events([&zeros, &zeros], [&mut on_l, &mut on_r], &note_on)
        .unwrap();
    assert!(
        !is_sleeping(&plan_on, osc_ids[0]),
        "active voice 0 osc must wake on sample 0"
    );
    assert!(
        !is_sleeping(&plan_on, filter_ids[0]),
        "active voice 0 filter must wake on sample 0"
    );
    for v in 1..6 {
        assert!(
            is_sleeping(&plan_on, osc_ids[v]),
            "unused voice {v} osc must remain asleep while voice 0 plays"
        );
        assert!(
            is_sleeping(&plan_on, filter_ids[v]),
            "unused voice {v} filter must remain asleep while voice 0 plays"
        );
    }
    let rms_on: f32 = (on_l.iter().map(|s| s * s).sum::<f32>() / on_l.len() as f32).sqrt();
    assert!(
        rms_on > 1e-3,
        "voice 0 must produce immediate audible attack on note-on block, got rms={rms_on}"
    );

    // 3. NoteOff keeps voice 0 awake through release, then sleeps voice 0 again once ADSR reaches Off.
    let note_off = [TimedEvent {
        offset: 0,
        node: 1,
        kind: EventKind::NoteOff {
            channel: 0,
            note: 60,
        },
    }];
    plan_on
        .process_with_events([&zeros, &zeros], [&mut on_l, &mut on_r], &note_off)
        .unwrap();
    assert!(
        !is_sleeping(&plan_on, osc_ids[0]),
        "voice 0 must stay awake during release tail"
    );
    for _ in 0..16 {
        plan_on
            .process_with_events([&zeros, &zeros], [&mut on_l, &mut on_r], &[])
            .unwrap();
    }
    assert!(
        is_sleeping(&plan_on, osc_ids[0]),
        "voice 0 osc must go back to sleep once ADSR release completes"
    );
    assert!(
        is_sleeping(&plan_on, filter_ids[0]),
        "voice 0 filter must go back to sleep once ADSR release completes"
    );
}

#[test]
fn idle_sleep_telemetry_wakes_unrouted_modulator_only_on_active_voice() {
    // PC-041b: When telemetry_active is true under idle_sleep, an unrouted per-voice
    // modulator (e.g. voice-owned ADSR2) must stay asleep while its voice is idle
    // and wake cleanly while its owning voice is active.
    let gate_port = NodeKind::AdsrEnvelope.signal_input_count()
        + NodeKind::AdsrEnvelope
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 4)
            .unwrap();
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::MidiInput),
            node(2, NodeKind::VoiceAllocator { voices: 2 }),
            node(10, NodeKind::AdsrEnvelope), // voice 0 unrouted mod env
            node(11, NodeKind::AdsrEnvelope), // voice 1 unrouted mod env
            node(20, NodeKind::Output),
        ],
        connections: vec![
            edge(1, 2, 0),
            Connection {
                from: 2,
                output_port: 0, // voice 0 gate
                to: 10,
                input_port: gate_port,
            },
            Connection {
                from: 2,
                output_port: 4, // voice 1 gate
                to: 11,
                input_port: gate_port,
            },
        ],
    };
    let mod_cfg = ModulationConfig {
        sources: vec![ModSourceSpec {
            slot: 0,
            reduction: ModReduction::First,
            bipolar: false,
            lanes: vec![(10, 1), (11, 1)],
        }],
        routes: Vec::new(),
        telemetry_active: true,
    };
    let mut plan = graph
        .compile_with_modulation(
            48_000.0,
            128,
            true,
            None,
            &manifold_node::NodeRegistry::new(),
            &mod_cfg,
        )
        .unwrap();
    assert!(plan.set_parameter(10, 0, 0.005));
    assert!(plan.set_parameter(11, 0, 0.005));
    plan.set_idle_sleep(true);

    let zeros = [0.0_f32; 128];
    let [mut l, mut r] = [[0.0_f32; 128], [0.0_f32; 128]];
    let idx10 = plan.nodes.iter().position(|n| n.id == 10).unwrap();
    let idx11 = plan.nodes.iter().position(|n| n.id == 11).unwrap();

    plan.process_with_events([&zeros, &zeros], [&mut l, &mut r], &[])
        .unwrap();
    assert!(
        plan.node_sleeping[idx10],
        "unrouted voice 0 mod env must sleep at 0 notes"
    );
    assert!(
        plan.node_sleeping[idx11],
        "unrouted voice 1 mod env must sleep at 0 notes"
    );

    let note_on = [TimedEvent {
        offset: 0,
        node: 1,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        },
    }];
    plan.process_with_events([&zeros, &zeros], [&mut l, &mut r], &note_on)
        .unwrap();
    assert!(
        !plan.node_sleeping[idx10],
        "active voice 0 unrouted mod env must wake for telemetry"
    );
    assert!(
        plan.node_sleeping[idx11],
        "idle voice 1 unrouted mod env must stay asleep"
    );
}

struct SpyStereoNode {
    gain_l: f32,
    gain_r: f32,
    mono_calls: Arc<AtomicUsize>,
    stereo_calls: Arc<AtomicUsize>,
    process_calls: Arc<AtomicUsize>,
    last_l_bits: Arc<std::sync::atomic::AtomicU32>,
    last_r_bits: Arc<std::sync::atomic::AtomicU32>,
}

impl CustomNode for SpyStereoNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        self.process_calls.fetch_add(1, Ordering::Relaxed);
        let frames = ctx.frames();
        let [in_l, in_r] = ctx.input_audio(0).unwrap();
        let [out_l, out_r] = ctx.output_audio(0).unwrap();
        for i in 0..frames {
            out_l[i] = in_l[i] * self.gain_l;
            out_r[i] = in_r[i] * self.gain_r;
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == 0 && value.is_finite() {
            self.gain_l = value;
            self.gain_r = value;
            self.mono_calls.fetch_add(1, Ordering::Relaxed);
            self.last_l_bits.store(value.to_bits(), Ordering::Relaxed);
            self.last_r_bits.store(value.to_bits(), Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        if id == 0 && left.is_finite() && right.is_finite() {
            self.gain_l = left;
            self.gain_r = right;
            self.stereo_calls.fetch_add(1, Ordering::Relaxed);
            self.last_l_bits.store(left.to_bits(), Ordering::Relaxed);
            self.last_r_bits.store(right.to_bits(), Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == 0).then_some(0.5 * (self.gain_l + self.gain_r))
    }

    fn tail_samples(&self) -> Option<u32> {
        Some(0)
    }
}

struct SpyStereoFactory {
    spec: CustomNodeSpec,
    mono_calls: Arc<AtomicUsize>,
    stereo_calls: Arc<AtomicUsize>,
    process_calls: Arc<AtomicUsize>,
    last_l_bits: Arc<std::sync::atomic::AtomicU32>,
    last_r_bits: Arc<std::sync::atomic::AtomicU32>,
}

impl crate::custom_node::CustomNodeFactory for SpyStereoFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            supports_stereo_params: true,
            ..NodeCapabilities::NONE
        }
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(SpyStereoNode {
            gain_l: 0.5,
            gain_r: 0.5,
            mono_calls: self.mono_calls.clone(),
            stereo_calls: self.stereo_calls.clone(),
            process_calls: self.process_calls.clone(),
            last_l_bits: self.last_l_bits.clone(),
            last_r_bits: self.last_r_bits.clone(),
        }))
    }
}

#[derive(Clone)]
struct SpyCounters {
    mono_calls: Arc<AtomicUsize>,
    stereo_calls: Arc<AtomicUsize>,
    process_calls: Arc<AtomicUsize>,
    last_l_bits: Arc<std::sync::atomic::AtomicU32>,
    last_r_bits: Arc<std::sync::atomic::AtomicU32>,
}

fn make_spy_factory(type_id: &str) -> (SpyStereoFactory, SpyCounters) {
    let counters = SpyCounters {
        mono_calls: Arc::new(AtomicUsize::new(0)),
        stereo_calls: Arc::new(AtomicUsize::new(0)),
        process_calls: Arc::new(AtomicUsize::new(0)),
        last_l_bits: Arc::new(std::sync::atomic::AtomicU32::new(0.5f32.to_bits())),
        last_r_bits: Arc::new(std::sync::atomic::AtomicU32::new(0.5f32.to_bits())),
    };
    let spec = CustomNodeSpec {
        type_id: type_id.into(),
        display_name: "Spy Stereo".into(),
        version: "0.1.0".into(),
        inputs: vec![crate::custom_node::CustomPortSpec::audio("audio")],
        outputs: vec![crate::custom_node::CustomPortSpec::audio("out")],
        parameters: vec![crate::custom_node::CustomParamSpec::float(
            0, "gain", "Gain", 0.0, 2.0, 0.5, "x",
        )],
    };
    let factory = SpyStereoFactory {
        spec,
        mono_calls: counters.mono_calls.clone(),
        stereo_calls: counters.stereo_calls.clone(),
        process_calls: counters.process_calls.clone(),
        last_l_bits: counters.last_l_bits.clone(),
        last_r_bits: counters.last_r_bits.clone(),
    };
    (factory, counters)
}

#[test]
fn pc058ab_deduplicates_static_params_and_syncs_changes_stereo_and_wake() {
    use std::sync::atomic::Ordering;
    let (spy_cv_factory, cv_spy) = make_spy_factory("test/spy-cv");
    let (spy_mod_factory, mod_spy) = make_spy_factory("test/spy-mod");
    let (cv_mono, cv_stereo, cv_l, cv_r) = (
        cv_spy.mono_calls,
        cv_spy.stereo_calls,
        cv_spy.last_l_bits,
        cv_spy.last_r_bits,
    );
    let (mod_mono, mod_stereo, mod_l, mod_r) = (
        mod_spy.mono_calls,
        mod_spy.stereo_calls,
        mod_spy.last_l_bits,
        mod_spy.last_r_bits,
    );
    let cv_spec = Arc::new(spy_cv_factory.spec.clone());
    let mod_spec = Arc::new(spy_mod_factory.spec.clone());
    let mut registry = NodeRegistry::new();
    registry.register(spy_cv_factory).unwrap();
    registry.register(spy_mod_factory).unwrap();

    // Node 1: InputRaw
    // Node 2: ControlValue(0.4) -> CV-wired to Node 4 (SpyCv) param 0
    // Node 3: ControlValue(0.5) -> ModulationTable source 0
    // Node 4: SpyCv (CV-wired param 0, also targeted by ModTable route 0)
    // Node 5: SpyMod (unwired param 0, targeted by ModTable route 1, behind LinearBlend)
    // Node 6: LinearBlend(mix=1.0): port 0 = SpyCv, port 1 = SpyMod
    // Node 7: Output
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::ControlValue { value: 0.4 }),
            node(3, NodeKind::ControlValue { value: 0.5 }),
            node(
                4,
                NodeKind::Custom {
                    spec: cv_spec,
                    config: CustomNodeConfig::default(),
                },
            ),
            node(
                5,
                NodeKind::Custom {
                    spec: mod_spec,
                    config: CustomNodeConfig::default(),
                },
            ),
            node(6, NodeKind::LinearBlend { mix: 1.0 }),
            node(7, NodeKind::Output),
        ],
        connections: vec![
            edge(1, 4, 0),
            edge(2, 4, 1), // param 0 of SpyCv
            edge(1, 5, 0),
            edge(4, 6, 0),
            edge(5, 6, 1),
            edge(6, 7, 0),
        ],
    };
    let mod_cfg = ModulationConfig {
        sources: vec![ModSourceSpec {
            slot: 0,
            reduction: ModReduction::First,
            bipolar: false,
            lanes: vec![(3, 0)],
        }],
        routes: vec![ModRouteSpec {
            slot: 0,
            active: true,
            bypass: false,
            bipolar: false,
            stereo: false,
            src_slot: 0,
            dst_node: 5,
            dst_param: 0,
            amount: 0.2,
            power: 0.0,
            scale: ModScale::Linear,
            min: 0.0,
            max: 2.0,
            aux_src_slot: None,
            aux_amount: 1.0,
        }],
        telemetry_active: true,
    };
    let mut plan = graph
        .compile_with_modulation(48_000.0, 128, true, None, &registry, &mod_cfg)
        .unwrap();
    plan.set_idle_sleep(true);
    // Keep both branches awake initially (mix = 0.5).
    assert!(plan.set_parameter(6, 0, 0.5));

    let inp = [1.0f32; 128];
    // Block 1 (4x32 sub-blocks):
    // - SpyCv sees CV = 0.4 on sub-block 1, then unchanged on sub-blocks 2..4 -> 1 mono call total!
    // - SpyMod sees latch = 0.0 on sub-block 1 (eff = 0.5), then latch = 0.5 on sub-block 2 (eff = 0.7),
    //   then unchanged on sub-blocks 3..4 -> 2 mono calls total!
    process(&mut plan, &inp, &inp);
    assert_eq!(cv_mono.load(Ordering::Relaxed), 1);
    assert_eq!(cv_stereo.load(Ordering::Relaxed), 0);
    assert!((f32::from_bits(cv_l.load(Ordering::Relaxed)) - 0.4).abs() < 1e-6);
    assert_eq!(mod_mono.load(Ordering::Relaxed), 2);
    assert!((f32::from_bits(mod_l.load(Ordering::Relaxed)) - 0.7).abs() < 1e-6);

    // Subsequent 5 blocks (20 sub-blocks) with unchanged controls: ZERO extra set_parameter calls!
    for _ in 0..5 {
        process(&mut plan, &inp, &inp);
    }
    assert_eq!(cv_mono.load(Ordering::Relaxed), 1);
    assert_eq!(mod_mono.load(Ordering::Relaxed), 2);

    // Moving CV ControlValue dispatches exactly 1 new call with exact new value.
    assert!(plan.set_parameter(2, 0, 0.75));
    process(&mut plan, &inp, &inp);
    assert_eq!(cv_mono.load(Ordering::Relaxed), 2);
    assert!((f32::from_bits(cv_l.load(Ordering::Relaxed)) - 0.75).abs() < 1e-6);

    // Mono -> Stereo transition on CV-wired SpyCv via ModulationTable (O(1) target lookup).
    assert!(plan.set_mod_route(&ModRouteSpec {
        slot: 1,
        active: true,
        bypass: false,
        bipolar: false,
        stereo: true,
        src_slot: 0,
        dst_node: 4,
        dst_param: 0,
        amount: 0.1,
        power: 0.0,
        scale: ModScale::Linear,
        min: 0.0,
        max: 2.0,
        aux_src_slot: None,
        aux_amount: 1.0,
    }));
    process(&mut plan, &inp, &inp);
    let stereo_after_add = cv_stereo.load(Ordering::Relaxed);
    assert_eq!(stereo_after_add, 1, "mono->stereo must dispatch once");
    let eff_l = f32::from_bits(cv_l.load(Ordering::Relaxed));
    let eff_r = f32::from_bits(cv_r.load(Ordering::Relaxed));
    assert!((eff_l - 0.85).abs() < 1e-5, "left={eff_l}");
    assert!((eff_r - 0.65).abs() < 1e-5, "right={eff_r}");
    // Repeated blocks with unchanged stereo mod produce zero additional stereo calls.
    process(&mut plan, &inp, &inp);
    process(&mut plan, &inp, &inp);
    assert_eq!(cv_stereo.load(Ordering::Relaxed), stereo_after_add);

    // Stereo -> Mono transition: remove stereo route, verify SpyCv returns cleanly to 0.75 L/R.
    assert!(plan.remove_mod_route(1));
    process(&mut plan, &inp, &inp);
    assert!((f32::from_bits(cv_l.load(Ordering::Relaxed)) - 0.75).abs() < 1e-5);
    assert!((f32::from_bits(cv_r.load(Ordering::Relaxed)) - 0.75).abs() < 1e-5);

    // Sleep SpyMod (LinearBlend mix = 0.0 -> port 1 bypassed once smoothing settles)
    // and change mod source while asleep.
    assert!(plan.set_parameter(6, 0, 0.0));
    for _ in 0..80 {
        process(&mut plan, &inp, &inp);
    }
    let mod_calls_at_sleep = mod_mono.load(Ordering::Relaxed);
    assert!(plan.set_parameter(3, 0, 1.0)); // would push eff = 0.5 + 0.4 = 0.9 if awake
    for _ in 0..4 {
        process(&mut plan, &inp, &inp);
    }
    assert_eq!(
        mod_mono.load(Ordering::Relaxed),
        mod_calls_at_sleep,
        "sleeping ModTable target must skip set_parameter dispatches while asleep"
    );

    // Wake SpyMod (mix = 1.0): must immediately receive the latest modulated value (0.9),
    // while LinearBlend glides smoothly into port 1 without a single-sample pop!
    assert!(plan.set_parameter(6, 0, 1.0));
    let [mut out_l, mut out_r] = process(&mut plan, &inp, &inp);
    assert_eq!(mod_mono.load(Ordering::Relaxed), mod_calls_at_sleep + 1);
    assert!((f32::from_bits(mod_l.load(Ordering::Relaxed)) - 0.9).abs() < 1e-5);
    assert!((f32::from_bits(mod_r.load(Ordering::Relaxed)) - 0.9).abs() < 1e-5);
    assert!(
        (out_l[0] - 0.75).abs() < 0.02,
        "LinearBlend wake should glide smoothly from dry (0.75), got {}",
        out_l[0]
    );
    for _ in 0..80 {
        [out_l, out_r] = process(&mut plan, &inp, &inp);
    }
    assert!(
        (out_l[127] - 0.9).abs() < 1e-4,
        "settled out_l={}",
        out_l[127]
    );
    assert!(
        (out_r[127] - 0.9).abs() < 1e-4,
        "settled out_r={}",
        out_r[127]
    );
    assert_eq!(mod_stereo.load(Ordering::Relaxed), 0);
}

#[test]
fn linear_blend_mix_step_glides_click_free_and_sleeps_after_settle() {
    use std::f32::consts::TAU;
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::FixedGain { gain: -1.0 }),
            node(3, NodeKind::LinearBlend { mix: 0.0 }),
            node(4, NodeKind::Output),
        ],
        connections: vec![edge(1, 2, 0), edge(1, 3, 0), edge(2, 3, 1), edge(3, 4, 0)],
    };
    let mut plan = graph.compile(48_000.0, 128).unwrap();
    plan.set_idle_sleep(true);

    let mut sample_idx = 0usize;
    let mut make_block = || {
        let mut buf = [0.0_f32; 128];
        for s in &mut buf {
            *s = 0.8 * (TAU * 220.0 * sample_idx as f32 / 48_000.0).sin();
            sample_idx += 1;
        }
        buf
    };

    // Warm up at mix = 0.0
    let inp = make_block();
    let [out_l, _] = process(&mut plan, &inp, &inp);
    let mut prev = out_l[127];
    let mut max_d1 = 0.0_f32;

    // Step mix 0.0 -> 0.8 -> 0.0 and measure single-sample discontinuity.
    assert!(plan.set_parameter(3, 0, 0.8));
    for _ in 0..30 {
        let b = make_block();
        let [ol, _] = process(&mut plan, &b, &b);
        for &s in &ol {
            max_d1 = max_d1.max((s - prev).abs());
            prev = s;
        }
    }
    assert!(plan.set_parameter(3, 0, 0.0));
    for _ in 0..80 {
        let b = make_block();
        let [ol, _] = process(&mut plan, &b, &b);
        for &s in &ol {
            max_d1 = max_d1.max((s - prev).abs());
            prev = s;
        }
    }
    // Unsmoothed 220 Hz sine (0.8 amp) inverted by mix 0->0.8 jumps d1 > 0.40;
    // with 10 ms smoothing, d1 stays near the sine's natural slope (~0.023).
    assert!(
        max_d1 < 0.05,
        "LinearBlend mix step clicked instead of smoothing (max_d1={max_d1:.4})"
    );
}

#[test]
fn pc058c_idle_sleep_skips_redundant_scratch_zeroing_and_demand_recompute() {
    use std::sync::atomic::Ordering;
    let gate_port = NodeKind::AdsrEnvelope.signal_input_count()
        + NodeKind::AdsrEnvelope
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 4)
            .unwrap();
    let osc_freq_port = NodeKind::Oscillator {
        frequency: 440.0,
        amplitude: 0.5,
        waveform: 0,
    }
    .signal_input_count()
        + NodeKind::Oscillator {
            frequency: 440.0,
            amplitude: 0.5,
            waveform: 0,
        }
        .parameter_port_ids()
        .iter()
        .position(|&id| id == 0)
        .unwrap();

    // 4-voice poly synth with LFO modulation so each 128-sample block splits into 4x32 sub-blocks.
    let voices = 4usize;
    let mut nodes = vec![
        node(1, NodeKind::MidiInput),
        node(2, NodeKind::VoiceAllocator { voices }),
        node(
            3,
            NodeKind::Lfo {
                waveform: 0,
                rate: 2.0,
            },
        ),
        node(
            50,
            NodeKind::Mixer {
                inputs: voices,
                gains: vec![0.5; voices],
                pans: vec![0.0; voices],
                master: 1.0,
            },
        ),
        node(60, NodeKind::Output),
    ];
    let mut connections = vec![edge(1, 2, 0), edge(50, 60, 0)];
    for v in 0..voices {
        let osc = 10 + v as u64 * 3;
        let env = osc + 1;
        let fb = osc + 2;
        nodes.push(node(
            osc,
            NodeKind::Oscillator {
                frequency: 440.0,
                amplitude: 0.5,
                waveform: 0,
            },
        ));
        nodes.push(node(env, NodeKind::AdsrEnvelope));
        nodes.push(node(fb, NodeKind::CvFeedback));
        connections.push(Connection {
            from: 2,
            output_port: v * 4 + 2, // pitch
            to: osc,
            input_port: osc_freq_port,
        });
        connections.push(edge(osc, env, 0));
        connections.push(Connection {
            from: 2,
            output_port: v * 4, // gate
            to: env,
            input_port: gate_port,
        });
        connections.push(Connection {
            from: env,
            output_port: 1, // level
            to: fb,
            input_port: 0,
        });
        connections.push(edge(fb, 2, 1 + v));
        connections.push(edge(env, 50, v));
    }
    let graph = GraphDescription { nodes, connections };
    let mod_cfg = ModulationConfig {
        sources: vec![ModSourceSpec {
            slot: 0,
            reduction: ModReduction::First,
            bipolar: true,
            lanes: vec![(3, 0)],
        }],
        routes: vec![ModRouteSpec {
            slot: 0,
            active: true,
            bypass: false,
            bipolar: true,
            stereo: false,
            src_slot: 0,
            dst_node: 50,
            dst_param: 0,
            amount: 0.05,
            power: 0.0,
            scale: ModScale::Linear,
            min: 0.0,
            max: 2.0,
            aux_src_slot: None,
            aux_amount: 1.0,
        }],
        telemetry_active: true,
    };
    let mut plan = graph
        .compile_with_modulation(48_000.0, 128, true, None, &NodeRegistry::new(), &mod_cfg)
        .unwrap();
    for v in 0..voices {
        let env = 10 + v as u64 * 3 + 1;
        assert!(plan.set_parameter(env, 0, 0.002));
        assert!(plan.set_parameter(env, 3, 0.005));
    }
    plan.set_idle_sleep(true);

    let zeros = [0.0f32; 128];
    let [mut l, mut r] = [[0.0f32; 128], [0.0f32; 128]];
    plan.process_with_events([&zeros, &zeros], [&mut l, &mut r], &[])
        .unwrap();
    assert!(l.iter().all(|&s| s == 0.0) && r.iter().all(|&s| s == 0.0));
    assert_eq!(
        plan.demand_recompute_count, 1,
        "4-sub-block idle block must only compute demand_active once (skipping sub-blocks 2..4)"
    );
    let zeros_after_first = plan.scratch_zero_count.load(Ordering::Relaxed);
    assert!(zeros_after_first > 0);

    // Next 8 idle blocks (32 sub-blocks): zero additional scratch zeroes and zero demand recomputes!
    for _ in 0..8 {
        plan.process_with_events([&zeros, &zeros], [&mut l, &mut r], &[])
            .unwrap();
        assert!(l.iter().all(|&s| s == 0.0) && r.iter().all(|&s| s == 0.0));
    }
    assert_eq!(
        plan.scratch_zero_count.load(Ordering::Relaxed),
        zeros_after_first,
        "sleeping nodes with unique scratch slots must not be re-zeroed across idle blocks"
    );
    assert_eq!(
        plan.demand_recompute_count, 1,
        "idle blocks with no events/mutations must not re-run compute_demand_active"
    );

    // NoteOn wakes voice 0 immediately with clean non-silent audio!
    let note_on = [TimedEvent {
        offset: 0,
        node: 1,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 69,
            velocity: 120,
        },
    }];
    plan.process_with_events([&zeros, &zeros], [&mut l, &mut r], &note_on)
        .unwrap();
    let peak = l.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    assert!(
        peak > 0.05,
        "voice 0 must wake cleanly on NoteOn (peak={peak})"
    );
    assert!(plan.demand_recompute_count >= 2);
}

#[test]
fn pc058d_const_control_value_and_cv_math_prune_bypassed_branches_and_wake() {
    use std::sync::atomic::Ordering;
    let (f_blend, s_blend_c) = make_spy_factory("test/pc058d-blend");
    let (f_gain, s_gain_c) = make_spy_factory("test/pc058d-gain");
    let (f_mix, s_mix_c) = make_spy_factory("test/pc058d-mix");
    let (f_math, s_math_c) = make_spy_factory("test/pc058d-math");
    let (proc_blend, proc_gain, proc_mix, proc_math) = (
        s_blend_c.process_calls,
        s_gain_c.process_calls,
        s_mix_c.process_calls,
        s_math_c.process_calls,
    );
    let s_blend = Arc::new(f_blend.spec.clone());
    let s_gain = Arc::new(f_gain.spec.clone());
    let s_mix = Arc::new(f_mix.spec.clone());
    let s_math = Arc::new(f_math.spec.clone());
    let mut registry = NodeRegistry::new();
    registry.register(f_blend).unwrap();
    registry.register(f_gain).unwrap();
    registry.register(f_mix).unwrap();
    registry.register(f_math).unwrap();

    let blend_mix_port = NodeKind::LinearBlend { mix: 0.5 }.signal_input_count();
    let gain_lvl_port = NodeKind::Gain { gain: 0.0 }.signal_input_count();
    let mixer_kind = NodeKind::Mixer {
        inputs: 4,
        gains: vec![1.0, 1.0, 0.0, 0.0],
        pans: vec![0.0; 4],
        master: 1.0,
    };
    let mixer_gain3_port = mixer_kind.signal_input_count()
        + mixer_kind
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 3)
            .unwrap();
    let mixer_gain4_port = mixer_kind.signal_input_count()
        + mixer_kind
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 4)
            .unwrap();

    // 4 parallel branches summed into Mixer(4) -> Output:
    // - Port 0: LinearBlend(mix=0.5) with mix CV-wired to ControlValue(0.0) -> SpyBlend on wet port 1
    // - Port 1: Gain(0.0) with level CV-wired to ControlValue(0.0) -> SpyGain upstream
    // - Port 2: SpyMix -> Mixer port 2 with input3Gain CV-wired to ControlValue(0.0)
    // - Port 3: SpyMath -> Mixer port 3 with input4Gain CV-wired to CvMath(Sub, ControlValue(0.5), Constant(0.5)) == 0.0
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(
                10,
                NodeKind::Custom {
                    spec: s_blend,
                    config: CustomNodeConfig::default(),
                },
            ),
            node(11, NodeKind::ControlValue { value: 0.0 }),
            node(12, NodeKind::LinearBlend { mix: 0.5 }),
            node(
                20,
                NodeKind::Custom {
                    spec: s_gain,
                    config: CustomNodeConfig::default(),
                },
            ),
            node(21, NodeKind::ControlValue { value: 0.0 }),
            node(22, NodeKind::Gain { gain: 0.0 }),
            node(
                30,
                NodeKind::Custom {
                    spec: s_mix,
                    config: CustomNodeConfig::default(),
                },
            ),
            node(31, NodeKind::ControlValue { value: 0.0 }),
            node(
                40,
                NodeKind::Custom {
                    spec: s_math,
                    config: CustomNodeConfig::default(),
                },
            ),
            node(41, NodeKind::ControlValue { value: 0.5 }),
            node(42, NodeKind::ControlValue { value: 0.5 }),
            node(
                43,
                NodeKind::CvMath {
                    operation: 1, // a - b
                    constant: 0.0,
                },
            ),
            node(50, mixer_kind),
            node(60, NodeKind::Output),
        ],
        connections: vec![
            // Branch 0: LinearBlend wet pruned by ControlValue(0.0)
            edge(1, 10, 0),
            edge(1, 12, 0),
            edge(10, 12, 1),
            edge(11, 12, blend_mix_port),
            edge(12, 50, 0),
            // Branch 1: Gain pruned by ControlValue(0.0)
            edge(1, 20, 0),
            edge(20, 22, 0),
            edge(21, 22, gain_lvl_port),
            edge(22, 50, 1),
            // Branch 2: Mixer input 2 pruned by ControlValue(0.0)
            edge(1, 30, 0),
            edge(30, 50, 2),
            edge(31, 50, mixer_gain3_port),
            // Branch 3: Mixer input 3 pruned by CvMath(0.5 - 0.5 == 0.0)
            edge(1, 40, 0),
            edge(40, 50, 3),
            edge(41, 43, 0),
            edge(42, 43, 1),
            edge(43, 50, mixer_gain4_port),
            edge(50, 60, 0),
        ],
    };

    let mut plan = graph
        .compile_with_registry(48_000.0, 128, true, None, &registry)
        .unwrap();
    plan.set_idle_sleep(true);

    let inp = [0.5f32; 128];
    for _ in 0..4 {
        process(&mut plan, &inp, &inp);
    }
    assert_eq!(
        proc_blend.load(Ordering::Relaxed),
        0,
        "LinearBlend wet branch with ControlValue(0.0) must be pruned"
    );
    assert_eq!(
        proc_gain.load(Ordering::Relaxed),
        0,
        "Gain upstream with ControlValue(0.0) must be pruned"
    );
    assert_eq!(
        proc_mix.load(Ordering::Relaxed),
        0,
        "Mixer input with ControlValue(0.0) must be pruned"
    );
    assert_eq!(
        proc_math.load(Ordering::Relaxed),
        0,
        "Mixer input with constant CvMath(0.5 - 0.5 == 0.0) must be pruned"
    );

    // Moving each ControlValue off 0.0 wakes its upstream custom node immediately!
    assert!(plan.set_parameter(11, 0, 0.5));
    assert!(plan.set_parameter(21, 0, 0.5));
    assert!(plan.set_parameter(31, 0, 0.5));
    assert!(plan.set_parameter(41, 0, 1.0)); // 1.0 - 0.5 = 0.5
    process(&mut plan, &inp, &inp);
    assert!(proc_blend.load(Ordering::Relaxed) > 0);
    assert!(proc_gain.load(Ordering::Relaxed) > 0);
    assert!(proc_mix.load(Ordering::Relaxed) > 0);
    assert!(proc_math.load(Ordering::Relaxed) > 0);
}

#[test]
fn pc061_overload_tier_caps_poly_voices_cleanly_and_recovers_at_tier_zero() {
    let voices = 6usize;
    let gate_port = NodeKind::AdsrEnvelope.signal_input_count()
        + NodeKind::AdsrEnvelope
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 4)
            .unwrap();
    let osc_freq_port = NodeKind::Oscillator {
        frequency: 440.0,
        amplitude: 0.4,
        waveform: 0,
    }
    .signal_input_count()
        + NodeKind::Oscillator {
            frequency: 440.0,
            amplitude: 0.4,
            waveform: 0,
        }
        .parameter_port_ids()
        .iter()
        .position(|&id| id == 0)
        .unwrap();

    let mut nodes = vec![
        node(1, NodeKind::MidiInput),
        node(2, NodeKind::VoiceAllocator { voices }),
        node(
            50,
            NodeKind::Mixer {
                inputs: voices,
                gains: vec![0.25; voices],
                pans: vec![0.0; voices],
                master: 1.0,
            },
        ),
        node(60, NodeKind::Output),
    ];
    let mut connections = vec![edge(1, 2, 0), edge(50, 60, 0)];
    for v in 0..voices {
        let osc = 10 + v as u64 * 3;
        let env = osc + 1;
        let fb = osc + 2;
        nodes.push(node(
            osc,
            NodeKind::Oscillator {
                frequency: 440.0,
                amplitude: 0.4,
                waveform: 0,
            },
        ));
        nodes.push(node(env, NodeKind::AdsrEnvelope));
        nodes.push(node(fb, NodeKind::CvFeedback));
        connections.push(Connection {
            from: 2,
            output_port: v * 4 + 2,
            to: osc,
            input_port: osc_freq_port,
        });
        connections.push(edge(osc, env, 0));
        connections.push(Connection {
            from: 2,
            output_port: v * 4,
            to: env,
            input_port: gate_port,
        });
        connections.push(Connection {
            from: env,
            output_port: 1,
            to: fb,
            input_port: 0,
        });
        connections.push(edge(fb, 2, 1 + v));
        connections.push(edge(env, 50, v));
    }
    let mut plan = GraphDescription { nodes, connections }
        .compile_patchable(48_000.0, 128)
        .unwrap();
    for v in 0..voices {
        let env = 10 + v as u64 * 3 + 1;
        assert!(plan.set_parameter(env, 0, 0.001));
        assert!(plan.set_parameter(env, 3, 0.5));
    }
    plan.set_idle_sleep(true);
    assert_eq!(plan.overload_tier(), 0);

    let zeros = [0.0f32; 128];
    let [mut l, mut r] = [[0.0f32; 128], [0.0f32; 128]];
    let active_voices = |p: &ExecutionPlan| -> usize {
        let idx = p.find_node(2).unwrap();
        match &p.nodes[idx].kernel {
            Kernel::VoiceAllocator(alloc) => alloc.active_voice_count(),
            _ => unreachable!(),
        }
    };

    // Prime level feedback, then trigger all 6 notes.
    plan.process_with_events([&zeros, &zeros], [&mut l, &mut r], &[])
        .unwrap();
    let six_notes: Vec<TimedEvent> = (0..6u8)
        .map(|i| TimedEvent {
            offset: 0,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60 + i,
                velocity: 100,
            },
        })
        .collect();
    plan.process_with_events([&zeros, &zeros], [&mut l, &mut r], &six_notes)
        .unwrap();
    plan.process_with_events([&zeros, &zeros], [&mut l, &mut r], &[])
        .unwrap();
    assert_eq!(active_voices(&plan), 6);

    // Tier 1 caps 6 voices to max(2, 6 - 2) = 4, leaving shed voices sleeping cleanly.
    plan.set_overload_tier(1);
    assert_eq!(plan.overload_tier(), 1);
    assert_eq!(active_voices(&plan), 4);
    plan.process_with_events([&zeros, &zeros], [&mut l, &mut r], &[])
        .unwrap();
    let peak_t1 = l.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    assert!(peak_t1 > 0.05, "remaining 4 voices must stay audible");

    // Tier 2 caps 6 voices to max(2, 6 / 2) = 3; new note stays audible without exceeding 3.
    plan.set_overload_tier(2);
    assert_eq!(plan.overload_tier(), 2);
    assert_eq!(active_voices(&plan), 3);
    plan.process_with_events(
        [&zeros, &zeros],
        [&mut l, &mut r],
        &[TimedEvent {
            offset: 0,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 72,
                velocity: 110,
            },
        }],
    )
    .unwrap();
    assert_eq!(active_voices(&plan), 3);
    let peak_t2 = l.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    assert!(
        peak_t2 > 0.05,
        "newly played note at tier 2 must be audible"
    );

    // Return to tier 0: full 6-voice polyphony is restored cleanly.
    plan.set_overload_tier(0);
    assert_eq!(plan.overload_tier(), 0);
    let three_more: Vec<TimedEvent> = (0..3u8)
        .map(|i| TimedEvent {
            offset: 0,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 76 + i,
                velocity: 100,
            },
        })
        .collect();
    plan.process_with_events([&zeros, &zeros], [&mut l, &mut r], &three_more)
        .unwrap();
    assert_eq!(active_voices(&plan), 6);
}

#[test]
fn pc064_quality_mode_offline_studio_restore_and_custom_node_tier() {
    use crate::custom_node::{CustomNodeFactory, CustomParamSpec, CustomPortSpec};
    use std::sync::atomic::AtomicU8;

    struct TierProbeNode {
        gain: f32,
        observed_tier: Arc<AtomicU8>,
    }

    impl CustomNode for TierProbeNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            self.observed_tier
                .store(ctx.quality_tier(), Ordering::Relaxed);
            let frames = ctx.frames();
            let [in_l, in_r] = ctx.input_audio(0).unwrap();
            let [out_l, out_r] = ctx.output_audio(0).unwrap();
            for i in 0..frames {
                out_l[i] = in_l[i] * self.gain;
                out_r[i] = in_r[i] * self.gain;
            }
        }
        fn set_parameter(&mut self, id: u32, value: f32) -> bool {
            if id == 0 && value.is_finite() && (0.0..=4.0).contains(&value) {
                self.gain = value;
                true
            } else {
                false
            }
        }
        fn parameter_target(&self, id: u32) -> Option<f32> {
            (id == 0).then_some(self.gain)
        }
    }

    struct TierProbeFactory {
        spec: CustomNodeSpec,
        observed_tier: Arc<AtomicU8>,
    }

    impl CustomNodeFactory for TierProbeFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }
        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sr: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(TierProbeNode {
                gain: 1.0,
                observed_tier: self.observed_tier.clone(),
            }))
        }
    }

    let observed_tier = Arc::new(AtomicU8::new(255));
    let spec = CustomNodeSpec {
        type_id: "test/tier-probe".into(),
        display_name: "Tier Probe".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![CustomParamSpec::float(
            0, "gain", "Gain", 0.0, 4.0, 1.0, "x",
        )],
    };
    let mut registry = NodeRegistry::new();
    registry
        .register(TierProbeFactory {
            spec: spec.clone(),
            observed_tier: observed_tier.clone(),
        })
        .unwrap();

    let voices = 6usize;
    let gate_port = NodeKind::AdsrEnvelope.signal_input_count()
        + NodeKind::AdsrEnvelope
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 4)
            .unwrap();
    let mut nodes = vec![
        node(1, NodeKind::MidiInput),
        node(2, NodeKind::VoiceAllocator { voices }),
        node(
            50,
            NodeKind::Mixer {
                inputs: voices,
                gains: vec![0.25; voices],
                pans: vec![0.0; voices],
                master: 1.0,
            },
        ),
        node(
            55,
            NodeKind::Custom {
                spec: Arc::new(spec),
                config: CustomNodeConfig::new(),
            },
        ),
        node(60, NodeKind::Output),
    ];
    let mut connections = vec![edge(1, 2, 0), edge(50, 55, 0), edge(55, 60, 0)];
    for v in 0..voices {
        let osc = 10 + v as u64 * 3;
        let env = osc + 1;
        let fb = osc + 2;
        nodes.push(node(
            osc,
            NodeKind::Oscillator {
                frequency: 220.0 + v as f32 * 55.0,
                amplitude: 0.3,
                waveform: 0,
            },
        ));
        nodes.push(node(env, NodeKind::AdsrEnvelope));
        nodes.push(node(fb, NodeKind::CvFeedback));
        connections.push(edge(osc, env, 0));
        connections.push(Connection {
            from: 2,
            output_port: v * 4,
            to: env,
            input_port: gate_port,
        });
        connections.push(Connection {
            from: env,
            output_port: 1,
            to: fb,
            input_port: 0,
        });
        connections.push(edge(fb, 2, 1 + v));
        connections.push(edge(env, 50, v));
    }
    let mut plan = GraphDescription { nodes, connections }
        .compile_with_registry(48_000.0, 64, false, None, &registry)
        .unwrap();

    let zeros = [0.0f32; 64];
    let [mut l, mut r] = [[0.0f32; 64], [0.0f32; 64]];
    let voice_cap = |p: &ExecutionPlan| -> usize {
        let idx = p.find_node(2).unwrap();
        match &p.nodes[idx].kernel {
            Kernel::VoiceAllocator(alloc) => alloc.effective_voice_cap(),
            _ => unreachable!(),
        }
    };

    // Default: Auto + online + overload_tier 0 => Studio (0), full voices.
    assert_eq!(plan.quality_mode(), QualityMode::Auto);
    assert!(!plan.is_offline_rendering());
    assert_eq!(plan.effective_quality_tier(), QualityTier::Studio);
    assert_eq!(
        plan.quality_report(),
        QualityReport {
            mode: QualityMode::Auto,
            effective_tier: QualityTier::Studio,
            offline: false,
            overload_tier: 0,
            voice_cap_active: false,
            degradation_flags: 0,
        }
    );
    plan.process([&zeros, &zeros], [&mut l, &mut r]);
    assert_eq!(observed_tier.load(Ordering::Relaxed), 0);

    // Overload tier 2 under Auto degrades to Eco (2) and caps voices.
    plan.set_overload_tier(2);
    assert_eq!(plan.effective_quality_tier(), QualityTier::Eco);
    assert_eq!(voice_cap(&plan), 3);
    assert_eq!(
        plan.quality_report(),
        QualityReport {
            mode: QualityMode::Auto,
            effective_tier: QualityTier::Eco,
            offline: false,
            overload_tier: 2,
            voice_cap_active: true,
            degradation_flags: QUALITY_FLAG_VOICE_CAP | QUALITY_FLAG_NODE_SCALING,
        }
    );
    plan.process([&zeros, &zeros], [&mut l, &mut r]);
    assert_eq!(observed_tier.load(Ordering::Relaxed), 2);

    // Offline bounce under Auto forces Studio (0) and restores full voice ceiling even at overload_tier == 2.
    plan.set_offline_rendering(true);
    assert!(plan.is_offline_rendering());
    assert_eq!(plan.effective_quality_tier(), QualityTier::Studio);
    assert_eq!(voice_cap(&plan), 6);
    assert_eq!(
        plan.quality_report(),
        QualityReport {
            mode: QualityMode::Auto,
            effective_tier: QualityTier::Studio,
            offline: true,
            overload_tier: 2,
            voice_cap_active: false,
            degradation_flags: 0,
        }
    );
    plan.process([&zeros, &zeros], [&mut l, &mut r]);
    assert_eq!(observed_tier.load(Ordering::Relaxed), 0);

    // Leaving offline rendering restores adaptive Eco (2) tier cleanly.
    plan.set_offline_rendering(false);
    assert_eq!(plan.effective_quality_tier(), QualityTier::Eco);
    assert_eq!(voice_cap(&plan), 3);
    plan.process([&zeros, &zeros], [&mut l, &mut r]);
    assert_eq!(observed_tier.load(Ordering::Relaxed), 2);

    // Explicit QualityMode::Studio overrides overload_tier == 2 while online.
    plan.set_quality_mode(QualityMode::Studio.as_u8());
    assert_eq!(plan.quality_mode(), QualityMode::Studio);
    assert_eq!(plan.effective_quality_tier(), QualityTier::Studio);
    assert_eq!(voice_cap(&plan), 6);
    plan.process([&zeros, &zeros], [&mut l, &mut r]);
    assert_eq!(observed_tier.load(Ordering::Relaxed), 0);

    // Explicit QualityMode::Live pins tier 1 even when overload_tier == 0 and offline == true.
    plan.set_overload_tier(0);
    plan.set_offline_rendering(true);
    plan.set_quality_mode(QualityMode::Live.as_u8());
    assert_eq!(plan.effective_quality_tier(), QualityTier::Live);
    assert_eq!(voice_cap(&plan), 4);
    plan.process([&zeros, &zeros], [&mut l, &mut r]);
    assert_eq!(observed_tier.load(Ordering::Relaxed), 1);

    // Explicit QualityMode::Eco pins tier 2 even when overload_tier == 0 and offline == true.
    plan.set_quality_mode(QualityMode::Eco.as_u8());
    assert_eq!(plan.effective_quality_tier(), QualityTier::Eco);
    assert_eq!(voice_cap(&plan), 3);
    plan.process([&zeros, &zeros], [&mut l, &mut r]);
    assert_eq!(observed_tier.load(Ordering::Relaxed), 2);
}

#[test]
fn pc063c_per_voice_note_id_resolution_and_non_destructive_param_offsets() {
    use crate::custom_node::{CustomNodeFactory, CustomParamSpec, CustomPortSpec};

    struct CustomScaleNode {
        gain: f32,
    }
    impl CustomNode for CustomScaleNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let frames = ctx.frames();
            let [in_l, in_r] = ctx.input_audio(0).unwrap();
            let [out_l, out_r] = ctx.output_audio(0).unwrap();
            for i in 0..frames {
                out_l[i] = in_l[i] * self.gain;
                out_r[i] = in_r[i] * self.gain;
            }
        }
        fn set_parameter(&mut self, id: u32, value: f32) -> bool {
            if id == 0 && value.is_finite() && (0.0..=4.0).contains(&value) {
                self.gain = value;
                true
            } else {
                false
            }
        }
        fn parameter_target(&self, id: u32) -> Option<f32> {
            (id == 0).then_some(self.gain)
        }
    }
    struct CustomScaleFactory(CustomNodeSpec);
    impl CustomNodeFactory for CustomScaleFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }
        fn prepare(
            &self,
            _cfg: &CustomNodeConfig,
            _sr: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(CustomScaleNode { gain: 1.0 }))
        }
    }

    let custom_spec = CustomNodeSpec {
        type_id: "test/voice-scale".into(),
        display_name: "Voice Scale".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![CustomParamSpec::float(
            0, "gain", "Gain", 0.0, 4.0, 1.0, "x",
        )],
    };
    let mut registry = NodeRegistry::new();
    registry
        .register(CustomScaleFactory(custom_spec.clone()))
        .unwrap();

    // Two isolated voice lanes:
    // Voice 0 -> Gain(10) -> CustomScale(11) -> Mixer(50, in 0) -> Output(60)
    // Voice 1 -> Gain(20) -> CustomScale(21) -> Mixer(50, in 1) -> Output(60)
    // Voice gates drive AdsrEnvelopes (12, 22) feeding CvFeedback levels back to VoiceAllocator(2).
    let gate_port = NodeKind::AdsrEnvelope.signal_input_count()
        + NodeKind::AdsrEnvelope
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 4)
            .unwrap();
    let const_val_port = NodeKind::Constant { value: 0.25 }.signal_input_count();
    let custom_arc = Arc::new(custom_spec);
    let nodes = vec![
        node(1, NodeKind::MidiInput),
        node(2, NodeKind::VoiceAllocator { voices: 2 }),
        // Voice 0 chain (velocity -> Constant(14) -> Adsr(12) -> Gain(10) -> CustomScale(11))
        node(14, NodeKind::Constant { value: 0.25 }),
        node(12, NodeKind::AdsrEnvelope),
        node(10, NodeKind::Gain { gain: 1.0 }),
        node(
            11,
            NodeKind::Custom {
                spec: custom_arc.clone(),
                config: CustomNodeConfig::new(),
            },
        ),
        node(13, NodeKind::CvFeedback),
        // Voice 1 chain (velocity -> Constant(24) -> Adsr(22) -> Gain(20) -> CustomScale(21))
        node(24, NodeKind::Constant { value: 0.25 }),
        node(22, NodeKind::AdsrEnvelope),
        node(20, NodeKind::Gain { gain: 1.0 }),
        node(
            21,
            NodeKind::Custom {
                spec: custom_arc,
                config: CustomNodeConfig::new(),
            },
        ),
        node(23, NodeKind::CvFeedback),
        node(
            50,
            NodeKind::Mixer {
                inputs: 2,
                gains: vec![1.0, 1.0],
                pans: vec![-1.0, 1.0], // Voice 0 hard left, Voice 1 hard right!
                master: 1.0,
            },
        ),
        node(60, NodeKind::Output),
    ];
    let connections = vec![
        edge(1, 2, 0),
        // Voice 0
        Connection {
            from: 2,
            output_port: 3, // voice 0 velocity (0.25)
            to: 14,
            input_port: const_val_port,
        },
        edge(14, 12, 0),
        Connection {
            from: 2,
            output_port: 0,
            to: 12,
            input_port: gate_port,
        },
        edge(12, 10, 0),
        edge(10, 11, 0),
        edge(11, 50, 0),
        Connection {
            from: 12,
            output_port: 1,
            to: 13,
            input_port: 0,
        },
        edge(13, 2, 1),
        // Voice 1
        Connection {
            from: 2,
            output_port: 7, // voice 1 velocity (0.25)
            to: 24,
            input_port: const_val_port,
        },
        edge(24, 22, 0),
        Connection {
            from: 2,
            output_port: 4,
            to: 22,
            input_port: gate_port,
        },
        edge(22, 20, 0),
        edge(20, 21, 0),
        edge(21, 50, 1),
        Connection {
            from: 22,
            output_port: 1,
            to: 23,
            input_port: 0,
        },
        edge(23, 2, 2),
        edge(50, 60, 0),
    ];

    let mut plan = GraphDescription { nodes, connections }
        .compile_with_registry(48_000.0, 128, false, None, &registry)
        .unwrap();

    // Instant attack, full sustain on both envelopes (0=attack, 1=decay, 2=sustain, 3=release).
    for env in [12u64, 22u64] {
        assert!(plan.set_parameter(env, 0, 0.0001));
        assert!(plan.set_parameter(env, 2, 1.0));
    }

    // Verify voice ownership tagging on per-voice nodes.
    assert_eq!(plan.node_voice_lane(10), Some((2, 0)));
    assert_eq!(plan.node_voice_lane(11), Some((2, 0)));
    assert_eq!(plan.node_voice_lane(20), Some((2, 1)));
    assert_eq!(plan.node_voice_lane(21), Some((2, 1)));

    let zeros = [0.0f32; 128];
    let [mut l, mut r] = [[0.0f32; 128], [0.0f32; 128]];

    // Trigger both voices with distinct CLAP note_ids.
    plan.process_with_events(
        [&zeros, &zeros],
        [&mut l, &mut r],
        &[
            TimedEvent {
                offset: 0,
                node: 1,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: 501,
                    velocity: 0.25,
                },
            },
            TimedEvent {
                offset: 0,
                node: 1,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 64,
                    note_id: 502,
                    velocity: 0.25,
                },
            },
        ],
    )
    .unwrap();
    assert_eq!(plan.voice_for_note_id(501), Some(0));
    assert_eq!(plan.voice_for_note_id(502), Some(1));
    assert_eq!(plan.voice_for_note_id(-1), None);

    // Let envelopes and smoothers settle to steady state (0.25 on both L and R).
    for _ in 0..8 {
        plan.process([&zeros, &zeros], [&mut l, &mut r]);
    }
    let base_l = l[127];
    let base_r = r[127];
    assert!((base_l - 0.25).abs() < 1e-3, "base_l={base_l}");
    assert!((base_r - 0.25).abs() < 1e-3, "base_r={base_r}");

    // Apply per-voice additive offsets ONLY to Voice 0's built-in Gain (10) and CustomNode (11).
    assert!(plan.set_node_param_offset(10, 0, 1.0)); // effective 1.0 + 1.0 = 2.0
    assert!(plan.set_node_param_offset(11, 0, 1.0)); // effective 1.0 + 1.0 = 2.0 -> total 4x on L!
    assert_eq!(plan.node_param_offset(10, 0), 1.0);
    assert_eq!(plan.node_param_offset(11, 0), 1.0);
    assert_eq!(plan.node_param_offset(20, 0), 0.0);

    // Authored base values remain completely non-destructive!
    assert_eq!(plan.parameter_target(10, 0), Some(1.0));
    assert_eq!(plan.parameter_target(11, 0), Some(1.0));
    assert_eq!(plan.parameter_target(20, 0), Some(1.0));

    for _ in 0..40 {
        plan.process([&zeros, &zeros], [&mut l, &mut r]);
    }
    assert!(
        (l[127] - 1.0).abs() < 1e-3,
        "Voice 0 (L) must reflect 2x * 2x = 4x (1.0), got {}",
        l[127]
    );
    assert!(
        (r[127] - 0.25).abs() < 1e-3,
        "Sibling Voice 1 (R) must stay completely untouched (0.25), got {}",
        r[127]
    );

    // Automating base value while offset is active preserves the offset and rejects invalid custom bases.
    assert!(!plan.set_parameter(11, 0, 99.0));
    assert_eq!(plan.parameter_target(11, 0), Some(1.0));
    assert!(plan.set_parameter(10, 0, 0.5)); // effective 0.5 + 1.0 = 1.5
    assert_eq!(plan.parameter_target(10, 0), Some(0.5));
    for _ in 0..40 {
        plan.process([&zeros, &zeros], [&mut l, &mut r]);
    }
    assert!(
        (l[127] - 0.75).abs() < 1e-3,
        "Voice 0 (L) must reflect (0.5 + 1.0) * 2.0 * 0.25 = 0.75, got {}",
        l[127]
    );
    assert!((r[127] - 0.25).abs() < 1e-3);

    // Clearing a single offset restores that node's base cleanly without affecting other offsets.
    assert!(plan.clear_node_param_offset(11, 0));
    assert_eq!(plan.node_param_offset(11, 0), 0.0);
    assert_eq!(plan.node_param_offset(10, 0), 1.0);
    for _ in 0..40 {
        plan.process([&zeros, &zeros], [&mut l, &mut r]);
    }
    assert!(
        (l[127] - 0.375).abs() < 1e-3,
        "Voice 0 (L) after clearing node 11 offset must be 1.5 * 1.0 * 0.25 = 0.375, got {}",
        l[127]
    );

    // Clearing all offsets restores exact authored base (0.5 * 1.0 * 0.25 = 0.125).
    plan.clear_node_param_offsets();
    assert_eq!(plan.node_param_offset(10, 0), 0.0);
    for _ in 0..40 {
        plan.process([&zeros, &zeros], [&mut l, &mut r]);
    }
    assert!(
        (l[127] - 0.125).abs() < 1e-3,
        "Voice 0 (L) after clearing all offsets must restore base 0.125, got {}",
        l[127]
    );

    // Per-node offset also composes additively onto a CV-wired parameter (Constant 14 param 0).
    assert!(plan.set_node_param_offset(14, 0, 0.25)); // CV 0.25 + 0.25 = 0.5 -> 0.5 * 0.5 = 0.25
    for _ in 0..4 {
        plan.process([&zeros, &zeros], [&mut l, &mut r]);
    }
    assert!(
        (l[127] - 0.25).abs() < 1e-3,
        "CV-wired node 14 with +0.25 offset must produce 0.25, got {}",
        l[127]
    );
    assert!((r[127] - 0.25).abs() < 1e-3);
    assert!(plan.clear_node_param_offset(14, 0));
    for _ in 0..4 {
        plan.process([&zeros, &zeros], [&mut l, &mut r]);
    }
    assert!(
        (l[127] - 0.125).abs() < 1e-3,
        "clearing CV-wired offset must restore 0.125, got {}",
        l[127]
    );

    // Test record_note_on_id + clear_note_id.
    plan.clear_note_id(501);
    assert_eq!(plan.voice_for_note_id(501), None);
    assert_eq!(plan.record_note_on_id(0, 60, 777), Some(0));
    assert_eq!(plan.voice_for_note_id(777), Some(0));
}

#[test]
fn unconnected_optional_midi_input_preserves_voice_owner_while_connected_midi_breaks_it() {
    use crate::custom_node::{
        CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
        CustomProcessCtx, NodeRegistry,
    };
    use std::sync::Arc;

    struct OptionalMidiGen;
    impl CustomNode for OptionalMidiGen {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let trig = ctx
                .input_control(1)
                .and_then(|c| c.first().copied())
                .unwrap_or(0.0);
            if let Some([l, r]) = ctx.output_audio(0) {
                l.fill(trig);
                r.fill(trig);
            }
        }
        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            false
        }
        fn parameter_target(&self, _id: u32) -> Option<f32> {
            None
        }
        fn reset(&mut self) {}
    }

    struct OptionalMidiGenFactory(CustomNodeSpec);
    impl CustomNodeFactory for OptionalMidiGenFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }
        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(OptionalMidiGen))
        }
    }

    let spec = CustomNodeSpec {
        type_id: "test/optional-midi-gen".to_owned(),
        display_name: "Optional Midi Gen".to_owned(),
        version: "1.0.0".to_owned(),
        inputs: vec![
            CustomPortSpec {
                name: "midi".to_owned(),
                signal: SignalKind::Midi,
            },
            CustomPortSpec {
                name: "trigger".to_owned(),
                signal: SignalKind::Control,
            },
        ],
        outputs: vec![CustomPortSpec {
            name: "audio".to_owned(),
            signal: SignalKind::Audio,
        }],
        parameters: vec![],
    };
    let mut reg = NodeRegistry::new();
    reg.register(OptionalMidiGenFactory(spec.clone())).unwrap();

    let build = |wire_midi: bool| {
        let nodes = vec![
            node(1, NodeKind::MidiInput),
            node(2, NodeKind::VoiceAllocator { voices: 2 }),
            node(
                10,
                NodeKind::Oscillator {
                    waveform: 0,
                    frequency: 220.0,
                    amplitude: 0.5,
                },
            ),
            node(
                11,
                NodeKind::Custom {
                    spec: Arc::new(spec.clone()),
                    config: CustomNodeConfig::default(),
                },
            ),
            node(
                12,
                NodeKind::Mixer {
                    inputs: 2,
                    gains: vec![0.5, 0.5],
                    pans: vec![0.0, 0.0],
                    master: 1.0,
                },
            ),
            node(20, NodeKind::Output),
        ];
        // Voice 0 pitch -> osc freq; Voice 0 gate (port 1) -> optional-midi-gen trigger (port 1).
        let osc_freq_port = nodes[2].kind.signal_input_count()
            + nodes[2]
                .kind
                .parameter_port_ids()
                .iter()
                .position(|&id| id == 1)
                .unwrap();
        let mut connections = vec![
            edge(1, 2, 0),
            Connection {
                from: 2,
                output_port: 0,
                to: 10,
                input_port: osc_freq_port,
            },
            Connection {
                from: 2,
                output_port: 1,
                to: 11,
                input_port: 1,
            },
            edge(10, 12, 0),
            edge(11, 12, 1),
            edge(12, 20, 0),
        ];
        if wire_midi {
            connections.push(edge(1, 11, 0));
        }
        let desc = GraphDescription { nodes, connections };
        desc.compile_with_registry(48_000.0, 128, false, None, &reg)
            .unwrap()
    };

    // Unconnected MIDI port: custom node AND downstream mixer inherit voice lane (2, 0).
    let plan_unwired = build(false);
    assert_eq!(plan_unwired.node_voice_lane(11), Some((2, 0)));
    assert_eq!(plan_unwired.node_voice_lane(12), Some((2, 0)));

    // Connected MIDI port: custom node stays unowned and protects shared mixer from voice sleep.
    let plan_wired = build(true);
    assert_eq!(plan_wired.node_voice_lane(11), None);
    assert_eq!(plan_wired.node_voice_lane(12), None);
}

#[test]
fn non_patchable_idle_sleep_never_rezeros_sleeping_nodes_and_gates_demand_dirty() {
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(
                2,
                NodeKind::Oscillator {
                    frequency: 220.0,
                    amplitude: 0.5,
                    waveform: 0,
                },
            ),
            node(3, NodeKind::Svf),
            node(4, NodeKind::Gain { gain: 0.5 }),
            node(5, NodeKind::LinearBlend { mix: 0.0 }),
            node(
                6,
                NodeKind::Mixer {
                    inputs: 32,
                    gains: vec![1.0; 32],
                    pans: vec![0.0; 32],
                    master: 1.0,
                },
            ),
            node(7, NodeKind::Output),
        ],
        connections: vec![
            edge(1, 5, 0),
            edge(2, 3, 0),
            edge(3, 4, 0),
            edge(4, 5, 1),
            edge(5, 6, 0),
            edge(6, 7, 0),
        ],
    };
    // Production non-patchable (`patchable = false`) with shared scratch slots!
    let mut plan = graph
        .compile_with_registry(48_000.0, 128, false, None, &NodeRegistry::new())
        .unwrap();
    plan.set_idle_sleep(true);

    let inp = [0.25_f32; 128];
    let [mut l, mut r] = [[0.0_f32; 128], [0.0_f32; 128]];
    plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
        .unwrap();
    let zeros_first = plan.scratch_zero_count.load(Ordering::Relaxed);
    let demand_first = plan.demand_recompute_count;
    assert_eq!(demand_first, 1);

    // Non-gating DSP parameter updates (osc freq, svf cutoff, interior Gain 0.5 -> 0.6,
    // Mixer pan) must NOT set `demand_dirty` or re-zero sleeping nodes in `patchable = false`!
    for step in 0..8 {
        assert!(plan.set_parameter(2, 0, 220.0 + step as f32 * 10.0));
        assert!(plan.set_parameter(3, 1, 800.0 + step as f32 * 50.0));
        assert!(plan.set_parameter(4, 0, 0.5 + step as f32 * 0.02));
        plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
            .unwrap();
    }
    assert_eq!(
        plan.scratch_zero_count.load(Ordering::Relaxed),
        zeros_first,
        "patchable=false sleeping nodes must not re-zero on subsequent idle blocks"
    );
    assert_eq!(
        plan.demand_recompute_count, demand_first,
        "non-gating DSP parameter updates must not trigger compute_demand_active()"
    );

    // Moving LinearBlend mix off 0.0 -> 0.5 MUST raise demand_dirty immediately and wake branch!
    assert!(plan.set_parameter(5, 0, 0.5));
    plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
        .unwrap();
    assert_eq!(plan.demand_recompute_count, demand_first + 1);

    // Interior LinearBlend move (0.5 -> 0.6) must NOT trigger another demand recompute!
    assert!(plan.set_parameter(5, 0, 0.6));
    plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
        .unwrap();
    assert_eq!(plan.demand_recompute_count, demand_first + 1);
}

#[test]
fn mixer_gliding_pan_matches_equal_power_and_skips_muted_buses() {
    // 4-bus mixer:
    // - bus 0: active DC=1.0, pan glides -1.0 -> +1.0
    // - bus 1: active DC=0.5, steady pan 0.25
    // - bus 2: muted (gain=0.0), pan changes -1.0 -> +1.0 while muted, then unmutes
    // - bus 3: unconnected
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::Constant { value: 1.0 }),
            node(2, NodeKind::Constant { value: 0.5 }),
            node(3, NodeKind::Constant { value: 0.25 }),
            node(
                4,
                NodeKind::Mixer {
                    inputs: 4,
                    gains: vec![1.0, 1.0, 0.0, 1.0],
                    pans: vec![-1.0, 0.25, -1.0, 0.0],
                    master: 1.0,
                },
            ),
            node(5, NodeKind::Output),
        ],
        connections: vec![edge(1, 4, 0), edge(2, 4, 1), edge(3, 4, 2), edge(4, 5, 0)],
    };
    let sr = 48_000.0;
    let mut plan = graph.compile(sr, 128).unwrap();
    // Pan parameter IDs for inputs 0..2:
    let pan0 = crate::parameter_catalog::mixer_input_parameter(0, true).unwrap();
    let pan2 = crate::parameter_catalog::mixer_input_parameter(2, true).unwrap();
    let gain2 = crate::parameter_catalog::mixer_input_parameter(2, false).unwrap();

    // Start gliding bus 0 pan (-1 -> +1) and muted bus 2 pan (-1 -> +1).
    assert!(plan.set_parameter(4, pan0, 1.0));
    assert!(plan.set_parameter(4, pan2, 1.0));

    let s = ((1.0 - (-1.0 / (0.010 * sr as f64)).exp()) as f32).clamp(0.0001, 1.0);
    let mut ref_p0 = -1.0f32;
    let t1 = 0.5 * (0.25f32 + 1.0);
    let (pr1, pl1) = (0.5 * std::f32::consts::PI * t1).sin_cos();

    let inp = [0.0f32; 128];
    let mut l = [0.0f32; 128];
    let mut r = [0.0f32; 128];
    let mut max_err = 0.0f32;
    let mut max_d1 = 0.0f32;
    let mut prev_l: Option<f32> = None;
    for _ in 0..8 {
        plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
            .unwrap();
        for frame in 0..128 {
            ref_p0 += (1.0 - ref_p0) * s;
            let t0 = 0.5 * (ref_p0.clamp(-1.0, 1.0) + 1.0);
            let (pr0, pl0) = (0.5 * std::f32::consts::PI * t0).sin_cos();
            let exp_l = pl0 + 0.5 * pl1;
            let exp_r = pr0 + 0.5 * pr1;
            max_err = max_err
                .max((l[frame] - exp_l).abs())
                .max((r[frame] - exp_r).abs());
            if let Some(pl) = prev_l {
                max_d1 = max_d1.max((l[frame] - pl).abs());
            }
            prev_l = Some(l[frame]);
        }
    }
    assert!(
        max_err < 2e-3,
        "chunked equal-power pan interpolation drifted too far from exact sin_cos (max_err={max_err})"
    );
    assert!(
        max_d1 < 0.01,
        "gliding pan produced a discontinuity (max_d1={max_d1})"
    );

    // Let bus 2's muted pan finish tracking to +1.0, then unmute bus 2:
    // bus 2 should already be hard-right (+1.0) with ~0 contribution to left.
    for _ in 0..24 {
        plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
            .unwrap();
    }
    let settled_l_before = l[127];
    let settled_r_before = r[127];
    assert!(plan.set_parameter(4, gain2, 1.0));
    for _ in 0..32 {
        plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
            .unwrap();
    }
    assert!(
        (l[127] - settled_l_before).abs() < 1e-3,
        "muted bus 2 pan must track to +1.0 while muted (left delta={})",
        (l[127] - settled_l_before).abs()
    );
    assert!(
        ((r[127] - settled_r_before) - 0.25).abs() < 1e-3,
        "unmuted bus 2 at pan=+1.0 must add +0.25 to right (right delta={})",
        r[127] - settled_r_before
    );
}

#[test]
fn pc058d_control_domain_cv_select_and_cv_math_multiply_demand_gating() {
    use std::sync::atomic::Ordering;

    struct ControlSpyNode {
        calls: Arc<AtomicUsize>,
        value: f32,
    }
    impl CustomNode for ControlSpyNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            self.calls.fetch_add(1, Ordering::Relaxed);
            if let Some(out) = ctx.output_control(0) {
                out.fill(self.value);
            }
        }
        fn set_parameter(&mut self, id: u32, value: f32) -> bool {
            if id == 0 && value.is_finite() {
                self.value = value;
                true
            } else {
                false
            }
        }
        fn parameter_target(&self, id: u32) -> Option<f32> {
            (id == 0).then_some(self.value)
        }
        fn reset(&mut self) {}
    }
    struct ControlSpyFactory {
        spec: CustomNodeSpec,
        calls: Arc<AtomicUsize>,
        value: f32,
    }
    impl crate::custom_node::CustomNodeFactory for ControlSpyFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }
        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(ControlSpyNode {
                calls: self.calls.clone(),
                value: self.value,
            }))
        }
    }
    let make_ctrl_spy = |type_id: &str, value: f32| -> (ControlSpyFactory, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let spec = CustomNodeSpec {
            type_id: type_id.into(),
            display_name: "Control Spy".into(),
            version: "0.1.0".into(),
            inputs: vec![],
            outputs: vec![crate::custom_node::CustomPortSpec::control("cv")],
            parameters: vec![crate::custom_node::CustomParamSpec::float(
                0, "value", "Value", -10.0, 10.0, value, "",
            )],
        };
        (
            ControlSpyFactory {
                spec,
                calls: calls.clone(),
                value,
            },
            calls,
        )
    };

    // Part 1: CvSelect static select + CvMath(Multiply) static zero + Slew re-sleep.
    let (f_sel0, c_sel0) = make_ctrl_spy("test/ctrl-spy-sel0", 0.25);
    let (f_sel1, c_sel1) = make_ctrl_spy("test/ctrl-spy-sel1", 0.75);
    let (f_side, c_side) = make_ctrl_spy("test/ctrl-spy-side", 0.5);
    let (f_slew_src, c_slew_src) = make_ctrl_spy("test/ctrl-spy-slew-src", 0.4);
    let s_sel0 = Arc::new(f_sel0.spec.clone());
    let s_sel1 = Arc::new(f_sel1.spec.clone());
    let s_side = Arc::new(f_side.spec.clone());
    let s_slew_src = Arc::new(f_slew_src.spec.clone());

    let mut registry = NodeRegistry::new();
    registry.register(f_sel0).unwrap();
    registry.register(f_sel1).unwrap();
    registry.register(f_side).unwrap();
    registry.register(f_slew_src).unwrap();

    let gain_lvl_port = NodeKind::Gain { gain: 0.0 }.signal_input_count();
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::Constant { value: 1.0 }),
            // Branch A (Chimera pattern): [sel0, sel1] -> CvSelect(select=cv_sel) -> CvMath(Mul, pwr) -> GainA
            node(
                10,
                NodeKind::Custom {
                    spec: s_sel0,
                    config: CustomNodeConfig::default(),
                },
            ),
            node(
                11,
                NodeKind::Custom {
                    spec: s_sel1,
                    config: CustomNodeConfig::default(),
                },
            ),
            node(12, NodeKind::ControlValue { value: 0.0 }), // select
            node(13, NodeKind::CvSelect { index: 0 }),
            node(14, NodeKind::ControlValue { value: 1.0 }), // pwr
            node(
                15,
                NodeKind::CvMath {
                    operation: 2,
                    constant: 0.0,
                },
            ),
            node(16, NodeKind::Gain { gain: 0.0 }),
            // Branch B (True-Q/CurveBox pattern): side -> CvMath(Mul, range=0) -> GainB
            node(
                20,
                NodeKind::Custom {
                    spec: s_side,
                    config: CustomNodeConfig::default(),
                },
            ),
            node(21, NodeKind::ControlValue { value: 0.0 }), // range
            node(
                22,
                NodeKind::CvMath {
                    operation: 2,
                    constant: 0.0,
                },
            ),
            node(23, NodeKind::Gain { gain: 0.0 }),
            // Branch C (Slewed mix pattern): slew_src -> CvMath(Mul, Slew(mix=0)) -> GainC
            node(
                30,
                NodeKind::Custom {
                    spec: s_slew_src,
                    config: CustomNodeConfig::default(),
                },
            ),
            node(31, NodeKind::ControlValue { value: 0.0 }),
            node(
                32,
                NodeKind::SlewControl {
                    up: 0.001,
                    down: 0.001,
                },
            ),
            node(
                33,
                NodeKind::CvMath {
                    operation: 2,
                    constant: 0.0,
                },
            ),
            node(34, NodeKind::Gain { gain: 0.0 }),
            node(
                40,
                NodeKind::Mixer {
                    inputs: 3,
                    gains: vec![1.0, 1.0, 1.0],
                    pans: vec![0.0; 3],
                    master: 1.0,
                },
            ),
            node(50, NodeKind::Output),
        ],
        connections: vec![
            // Branch A
            edge(10, 13, 0),
            edge(11, 13, 1),
            edge(12, 13, SELECT_INPUTS),
            edge(13, 15, 0),
            edge(14, 15, 1),
            edge(1, 16, 0),
            edge(15, 16, gain_lvl_port),
            edge(16, 40, 0),
            // Branch B
            edge(20, 22, 0),
            edge(21, 22, 1),
            edge(1, 23, 0),
            edge(22, 23, gain_lvl_port),
            edge(23, 40, 1),
            // Branch C
            edge(30, 33, 0),
            edge(31, 32, 0),
            edge(32, 33, 1),
            edge(1, 34, 0),
            edge(33, 34, gain_lvl_port),
            edge(34, 40, 2),
            edge(40, 50, 0),
        ],
    };

    let mut plan = graph
        .compile_with_registry(48_000.0, 128, false, None, &registry)
        .unwrap();
    plan.set_idle_sleep(true);

    let inp = [0.0f32; 128];
    let mut l = [0.0f32; 128];
    let mut r = [0.0f32; 128];

    // Run 8 blocks: select=0, pwr=1, range=0, slew_mix=0.
    for _ in 0..8 {
        plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
            .unwrap();
    }
    assert!(
        c_sel0.load(Ordering::Relaxed) > 0,
        "selected input 0 must run"
    );
    assert_eq!(
        c_sel1.load(Ordering::Relaxed),
        0,
        "unselected CvSelect input 1 must sleep"
    );
    assert_eq!(
        c_side.load(Ordering::Relaxed),
        0,
        "CvMath(Multiply) branch with static-zero operand must sleep"
    );
    assert_eq!(
        c_slew_src.load(Ordering::Relaxed),
        0,
        "CvMath(Multiply) branch with silent slewed operand must sleep"
    );

    // Flip CvSelect select -> 1.0: sel1 wakes immediately, sel0 stops running.
    let sel0_before = c_sel0.load(Ordering::Relaxed);
    assert!(plan.set_parameter(12, 0, 1.0));
    plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
        .unwrap();
    assert_eq!(
        c_sel0.load(Ordering::Relaxed),
        sel0_before,
        "deselected CvSelect input 0 must sleep immediately"
    );
    assert!(
        c_sel1.load(Ordering::Relaxed) > 0,
        "newly selected CvSelect input 1 must wake immediately"
    );

    // Zero pwr -> 0.0: BOTH sel0 and sel1 sleep behind CvMath(Multiply).
    let sel1_before = c_sel1.load(Ordering::Relaxed);
    assert!(plan.set_parameter(14, 0, 0.0));
    plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
        .unwrap();
    assert_eq!(
        c_sel1.load(Ordering::Relaxed),
        sel1_before,
        "pwr=0 on CvMath(Multiply) must put upstream CvSelect + inputs to sleep"
    );

    // Raise Branch B range -> 1.0: sidechain wakes immediately, then re-sleeps at 0.0.
    assert!(plan.set_parameter(21, 0, 1.0));
    plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
        .unwrap();
    let side_after_wake = c_side.load(Ordering::Relaxed);
    assert!(
        side_after_wake > 0,
        "raising range must wake sidechain on sample 0"
    );
    assert!(plan.set_parameter(21, 0, 0.0));
    plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
        .unwrap();
    assert_eq!(
        c_side.load(Ordering::Relaxed),
        side_after_wake,
        "returning range to 0.0 must re-sleep sidechain immediately"
    );

    // Raise Branch C slewed mix -> 1.0 (wakes), then return -> 0.0 (re-sleeps once slew settles).
    assert!(plan.set_parameter(31, 0, 1.0));
    for _ in 0..4 {
        plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
            .unwrap();
    }
    assert!(
        c_slew_src.load(Ordering::Relaxed) > 0,
        "slewed mix > 0 must wake upstream branch"
    );
    assert!(plan.set_parameter(31, 0, 0.0));
    for _ in 0..24 {
        plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
            .unwrap();
    }
    let slew_settled = c_slew_src.load(Ordering::Relaxed);
    for _ in 0..4 {
        plan.process_with_events([&inp, &inp], [&mut l, &mut r], &[])
            .unwrap();
    }
    assert_eq!(
        c_slew_src.load(Ordering::Relaxed),
        slew_settled,
        "once slewed mix settles to 0.0, upstream branch must re-sleep"
    );

    // Part 2: Non-zero constant on CvMath(Multiply) with b = -constant and shared `a`
    // must keep `b` awake so `a * (b + constant) == 0.0` (not `a * constant`)!
    let graph_const = GraphDescription {
        nodes: vec![
            node(1, NodeKind::Constant { value: 1.0 }),
            node(9, NodeKind::Constant { value: 0.0 }),
            node(2, NodeKind::ControlValue { value: 0.8 }), // shared `a`
            node(3, NodeKind::ControlValue { value: -1.0 }), // `b` = -constant
            node(
                4,
                NodeKind::CvMath {
                    operation: 2,
                    constant: 1.0,
                },
            ),
            node(5, NodeKind::Gain { gain: 0.0 }), // driven by `CvMath` (must stay 0.0!)
            node(6, NodeKind::Gain { gain: 0.0 }), // keeps shared `a` awake while outputting 0 audio
            node(
                7,
                NodeKind::Mixer {
                    inputs: 2,
                    gains: vec![1.0, 1.0],
                    pans: vec![0.0, 0.0],
                    master: 1.0,
                },
            ),
            node(8, NodeKind::Output),
        ],
        connections: vec![
            edge(2, 4, 0),
            edge(3, 4, 1),
            edge(1, 5, 0),
            edge(4, 5, gain_lvl_port),
            edge(9, 6, 0),
            edge(2, 6, gain_lvl_port),
            edge(5, 7, 0),
            edge(6, 7, 1),
            edge(7, 8, 0),
        ],
    };
    let mut plan_const = graph_const.compile(48_000.0, 128).unwrap();
    plan_const.set_idle_sleep(true);
    for _ in 0..4 {
        plan_const
            .process_with_events([&inp, &inp], [&mut l, &mut r], &[])
            .unwrap();
    }
    let peak = l.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    assert!(
        peak <= 1e-6,
        "CvMath(Multiply, constant=1.0) with b=-1.0 must output 0.0 even when `a` is awake (peak={peak})"
    );
}

#[test]
fn midi_arpeggiator_cv_modulated_parameters_update_timing_and_flush_note_off() {
    let arp_kind = NodeKind::MidiArpeggiator {
        rate: 4.0,
        mode: 0.0,
    };
    let port_for = |param_id: u32| -> usize {
        arp_kind.signal_input_count()
            + arp_kind
                .parameter_port_ids()
                .iter()
                .position(|&id| id == param_id)
                .expect("midi-arpeggiator parameter port")
    };
    let gate_port = port_for(3);
    let tempo_port = port_for(7);
    let enabled_port = port_for(9);

    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::MidiInput),
            node(2, arp_kind),
            node(3, NodeKind::MidiOutput),
            node(10, NodeKind::ControlValue { value: 240.0 }), // tempo CV
            node(11, NodeKind::ControlValue { value: 0.5 }),   // gate CV
            node(12, NodeKind::ControlValue { value: 1.0 }),   // enabled CV
            node(4, NodeKind::Output),
        ],
        connections: vec![
            edge(1, 2, 0),
            edge(2, 3, 0),
            edge(10, 2, tempo_port),
            edge(11, 2, gate_port),
            edge(12, 2, enabled_port),
        ],
    };

    let block = 128;
    let mut plan = graph.compile(48_000.0, block).unwrap();
    // Tempo-synced 1/16 steps (`sync=1`, `division=4` -> 0.25 beats per step).
    // At 240 BPM (0.25s/beat), a 1/16 step is 0.0625s = 3,000 samples (vs 6,000 at default 120 BPM).
    assert!(plan.set_parameter(2, 5, 1.0));
    assert!(plan.set_parameter(2, 6, 4.0));

    let silence = vec![0.0; block];
    let mut left = vec![0.0; block];
    let mut right = vec![0.0; block];
    let mut note_ons = Vec::new();
    let mut note_offs = Vec::new();
    let mut last_seq = 0u32;

    // Hold C4 + E4 at sample 0, render 12,800 samples so CV-driven 240 BPM produces multiple steps.
    for start in (0..12_800).step_by(block) {
        let mut events = Vec::new();
        if start == 0 {
            events.push(TimedEvent {
                offset: 0,
                node: 1,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                },
            });
            events.push(TimedEvent {
                offset: 0,
                node: 1,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 64,
                    velocity: 100,
                },
            });
        }
        plan.process_with_events([&silence, &silence], [&mut left, &mut right], &events)
            .unwrap();
        for idx in 0..plan.midi_trace_count() {
            let entry = plan.midi_trace_entry(idx).unwrap();
            if entry.sequence > last_seq {
                last_seq = entry.sequence;
                match entry.kind {
                    EventKind::NoteOn { note, .. } => note_ons.push((start + entry.offset, note)),
                    EventKind::NoteOff { note, .. } => note_offs.push((start + entry.offset, note)),
                    _ => {}
                }
            }
        }
    }

    let arp_idx = plan.find_node(2).expect("midi-arpeggiator node");
    assert!(
        (plan.nodes[arp_idx].kernel.target_parameter(7).unwrap() - 240.0).abs() < 1e-3,
        "CV-wired tempo must update MidiArpeggiator tempo parameter (got {:?})",
        plan.nodes[arp_idx].kernel.target_parameter(7)
    );
    assert!(
        (plan.nodes[arp_idx].kernel.target_parameter(3).unwrap() - 0.5).abs() < 1e-3,
        "CV-wired gate must update MidiArpeggiator gate parameter (got {:?})",
        plan.nodes[arp_idx].kernel.target_parameter(3)
    );
    assert!(
        note_ons.len() >= 3 && !note_offs.is_empty(),
        "expected >= 3 arpeggiated NoteOn and >= 1 NoteOff at 240 BPM, got ons={note_ons:?} offs={note_offs:?}"
    );
    let step_delta = note_ons[1].0 - note_ons[0].0;
    assert!(
        (2800..=3200).contains(&step_delta),
        "CV-driven 240 BPM 1/16 step must be ~3000 samples (got {step_delta}, note_ons={note_ons:?})"
    );
    let gate_delta = note_offs[0].0.saturating_sub(note_ons[0].0);
    assert!(
        (1350..=1650).contains(&gate_delta),
        "CV-driven 0.5 gate at 3000-sample step must be ~1500 samples (got {gate_delta})"
    );

    // Now drop `enabled` CV to 0.0 mid-note (when a lane is active) and confirm NoteOff flushes cleanly.
    // Advance until right after a NoteOn so an active lane is definitely open.
    let mut open_note: Option<u8> = None;
    for _ in (12_800..20_000).step_by(block) {
        plan.process_with_events([&silence, &silence], [&mut left, &mut right], &[])
            .unwrap();
        for idx in 0..plan.midi_trace_count() {
            let entry = plan.midi_trace_entry(idx).unwrap();
            if entry.sequence > last_seq {
                last_seq = entry.sequence;
                match entry.kind {
                    EventKind::NoteOn { note, .. } => open_note = Some(note),
                    EventKind::NoteOff { note, .. } if open_note == Some(note) => open_note = None,
                    _ => {}
                }
            }
        }
        if open_note.is_some() {
            break;
        }
    }
    let expected_off = open_note.expect("expected an active arpeggiated note before CV disable");

    assert!(plan.set_parameter(12, 0, 0.0));
    let mut flushed = false;
    for _ in 0..4 {
        plan.process_with_events([&silence, &silence], [&mut left, &mut right], &[])
            .unwrap();
        for idx in 0..plan.midi_trace_count() {
            let entry = plan.midi_trace_entry(idx).unwrap();
            if entry.sequence > last_seq {
                last_seq = entry.sequence;
                if matches!(entry.kind, EventKind::NoteOff { note, .. } if note == expected_off) {
                    flushed = true;
                }
            }
        }
    }
    assert!(
        flushed,
        "dropping enabled CV to 0.0 must flush NoteOff for sounding note {expected_off}"
    );
}

#[test]
fn idle_tail_fx_stays_asleep_without_reset_thrash_and_sleeping_voice_enables_full_block() {
    use crate::custom_node::{CustomNodeFactory, CustomPortSpec};
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    struct CountingSeriesFx {
        process_calls: Arc<AtomicUsize>,
        reset_calls: Arc<AtomicUsize>,
    }
    impl CustomNode for CountingSeriesFx {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            self.process_calls.fetch_add(1, Ordering::Relaxed);
            if let (Some([il, ir]), Some([ol, or])) = (ctx.input_audio(0), ctx.output_audio(0)) {
                ol.copy_from_slice(il);
                or.copy_from_slice(ir);
            }
        }
        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            false
        }
        fn parameter_target(&self, _id: u32) -> Option<f32> {
            None
        }
        fn reset(&mut self) {
            self.reset_calls.fetch_add(1, Ordering::Relaxed);
        }
        fn tail_samples(&self) -> Option<u32> {
            Some(64)
        }
    }
    struct CountingSeriesFxFactory {
        spec: CustomNodeSpec,
        process_calls: Arc<AtomicUsize>,
        reset_calls: Arc<AtomicUsize>,
    }
    impl CustomNodeFactory for CountingSeriesFxFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }
        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(CountingSeriesFx {
                process_calls: Arc::clone(&self.process_calls),
                reset_calls: Arc::clone(&self.reset_calls),
            }))
        }
    }

    let fx_proc = Arc::new(AtomicUsize::new(0));
    let fx_resets = Arc::new(AtomicUsize::new(0));
    let fx_spec = CustomNodeSpec {
        type_id: "test/counting-series-fx".to_string(),
        display_name: "Counting Series FX".to_string(),
        version: "1.0.0".to_string(),
        inputs: vec![CustomPortSpec::audio("in")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![],
    };
    let mut registry = NodeRegistry::new();
    registry
        .register(CountingSeriesFxFactory {
            spec: fx_spec.clone(),
            process_calls: Arc::clone(&fx_proc),
            reset_calls: Arc::clone(&fx_resets),
        })
        .unwrap();

    let osc_kind = NodeKind::Oscillator {
        frequency: 220.0,
        amplitude: 0.5,
        waveform: 0,
    };
    let frequency_port = osc_kind.signal_input_count()
        + osc_kind
            .parameter_port_ids()
            .iter()
            .position(|id| *id == 1)
            .unwrap();
    let gate_port = NodeKind::AdsrEnvelope.signal_input_count()
        + NodeKind::AdsrEnvelope
            .parameter_port_ids()
            .iter()
            .position(|id| *id == 4)
            .unwrap();
    let decay_port = NodeKind::AdsrEnvelope.signal_input_count()
        + NodeKind::AdsrEnvelope
            .parameter_port_ids()
            .iter()
            .position(|id| *id == 1)
            .unwrap();

    // Polyphonic synth with an unused InputRaw, an idle MidiArpeggiator, an LFO
    // modulating a voice ADSR decay, and a series FX with finite tail on the master bus.
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::InputRaw),
            node(2, NodeKind::MidiInput),
            node(
                3,
                NodeKind::MidiArpeggiator {
                    rate: 8.0,
                    mode: 0.0,
                },
            ),
            node(4, NodeKind::VoiceAllocator { voices: 2 }),
            node(5, osc_kind),
            node(6, NodeKind::AdsrEnvelope),
            node(
                7,
                NodeKind::ModulatedGain {
                    base: 0.0,
                    depth: 1.0,
                },
            ),
            node(
                8,
                NodeKind::Lfo {
                    waveform: 0,
                    rate: 2.0,
                },
            ),
            node(
                9,
                NodeKind::Custom {
                    spec: fx_spec.into(),
                    config: CustomNodeConfig::default(),
                },
            ),
            node(10, NodeKind::Output),
            node(11, NodeKind::CvFeedback),
        ],
        connections: vec![
            Connection {
                from: 2,
                output_port: 0,
                to: 3,
                input_port: 0,
            },
            Connection {
                from: 3,
                output_port: 0,
                to: 4,
                input_port: 0,
            },
            // Voice 0 gate (port 0) -> ADSR gate, ADSR level (port 1) -> ModulatedGain CV & CvFeedback -> VoiceAllocator level-0
            Connection {
                from: 4,
                output_port: 0,
                to: 6,
                input_port: gate_port,
            },
            Connection {
                from: 6,
                output_port: 1,
                to: 7,
                input_port: 1,
            },
            Connection {
                from: 6,
                output_port: 1,
                to: 11,
                input_port: 0,
            },
            Connection {
                from: 11,
                output_port: 0,
                to: 4,
                input_port: 1,
            },
            Connection {
                from: 5,
                output_port: 0,
                to: 7,
                input_port: 0,
            },
            Connection {
                from: 4,
                output_port: 2,
                to: 5,
                input_port: frequency_port,
            },
            Connection {
                from: 8,
                output_port: 2,
                to: 6,
                input_port: decay_port,
            },
            Connection {
                from: 7,
                output_port: 0,
                to: 9,
                input_port: 0,
            },
            Connection {
                from: 9,
                output_port: 0,
                to: 10,
                input_port: 0,
            },
        ],
    };

    let mut plan = graph
        .compile_with_registry(48_000.0, 256, false, None, &registry)
        .unwrap();
    plan.set_idle_sleep(true);
    // Bypass arp so notes pass directly to VoiceAllocator; fast ADSR release.
    assert!(plan.set_parameter(3, 9, 0.0));
    assert!(plan.set_parameter(6, 0, 0.001));
    assert!(plan.set_parameter(6, 1, 0.001));
    assert!(plan.set_parameter(6, 2, 1.0));
    assert!(plan.set_parameter(6, 3, 0.002));

    let silence = [0.0f32; 256];
    let mut left = [0.0f32; 256];
    let mut right = [0.0f32; 256];

    // Play a note, then release it and let the voice + FX tail settle to silence.
    let note_on = [TimedEvent {
        offset: 0,
        node: 2,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        },
    }];
    plan.process_with_events([&silence, &silence], [&mut left, &mut right], &note_on)
        .unwrap();
    let active_peak = left.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    assert!(
        active_peak > 0.1,
        "expected audible note, peak={active_peak}"
    );

    let note_off = [TimedEvent {
        offset: 0,
        node: 2,
        kind: EventKind::NoteOff {
            channel: 0,
            note: 60,
        },
    }];
    plan.process_with_events([&silence, &silence], [&mut left, &mut right], &note_off)
        .unwrap();
    for _ in 0..16 {
        plan.process([&silence, &silence], [&mut left, &mut right]);
    }

    // After release + tail, series FX must be asleep and idle full-block must be active.
    let fx_idx = plan.find_node(9).unwrap();
    assert!(
        plan.node_sleeping[fx_idx],
        "series FX should enter idle-tail sleep after voice finishes"
    );
    assert!(
        plan.can_use_idle_full_block(),
        "idle poly synth with silent output, unused InputRaw, and idle arp must use full-block spans"
    );

    let proc_before = fx_proc.load(Ordering::Relaxed);
    let resets_before = fx_resets.load(Ordering::Relaxed);
    for _ in 0..40 {
        plan.process([&silence, &silence], [&mut left, &mut right]);
    }
    assert_eq!(
        fx_proc.load(Ordering::Relaxed),
        proc_before,
        "idle-tail sleeping series FX must not wake/thrash on silent blocks"
    );
    assert_eq!(
        fx_resets.load(Ordering::Relaxed),
        resets_before,
        "idle-tail sleeping series FX must never thrash reset_processing()"
    );

    // Next NoteOn must wake the series FX on sample 0 with real audio and no reset spike.
    plan.process_with_events([&silence, &silence], [&mut left, &mut right], &note_on)
        .unwrap();
    let wake_peak = left.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
    assert!(
        wake_peak > 0.1,
        "woken note must pass through FX, peak={wake_peak}"
    );
    assert_eq!(
        fx_resets.load(Ordering::Relaxed),
        resets_before,
        "waking from idle-tail sleep must not call reset_processing()"
    );
}

#[test]
fn custom_node_input_port_demanded_sleeps_and_wakes_fm_source() {
    use crate::custom_node::{CustomNodeFactory, CustomParamSpec, CustomPortSpec};
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    struct CountingModSource {
        calls: Arc<AtomicUsize>,
    }
    impl CustomNode for CountingModSource {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            self.calls.fetch_add(1, Ordering::Relaxed);
            if let Some([ol, or]) = ctx.output_audio(0) {
                ol.fill(0.5);
                or.fill(0.5);
            }
        }
        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            false
        }
        fn parameter_target(&self, _id: u32) -> Option<f32> {
            None
        }
    }
    struct CountingModSourceFactory {
        spec: CustomNodeSpec,
        calls: Arc<AtomicUsize>,
    }
    impl CustomNodeFactory for CountingModSourceFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }
        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(CountingModSource {
                calls: Arc::clone(&self.calls),
            }))
        }
    }

    struct PmCarrier {
        pm_index: f32,
    }
    impl CustomNode for PmCarrier {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let pm = ctx.input_audio(0);
            if let Some([ol, or]) = ctx.output_audio(0) {
                for i in 0..ol.len() {
                    let m = pm.map_or(0.0, |[l, _]| l[i]);
                    let v = 0.25 + m * self.pm_index;
                    ol[i] = v;
                    or[i] = v;
                }
            }
        }
        fn set_parameter(&mut self, id: u32, value: f32) -> bool {
            if id == 0 && value.is_finite() {
                self.pm_index = value.clamp(0.0, 4.0);
                true
            } else {
                false
            }
        }
        fn parameter_target(&self, id: u32) -> Option<f32> {
            (id == 0).then_some(self.pm_index)
        }
        fn input_port_demanded(&self, port: usize) -> bool {
            if port == 0 {
                self.pm_index > 1e-4
            } else {
                true
            }
        }
        fn param_affects_demand(&self, id: u32) -> bool {
            id == 0
        }
    }
    struct PmCarrierFactory(CustomNodeSpec);
    impl CustomNodeFactory for PmCarrierFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }
        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(PmCarrier { pm_index: 0.0 }))
        }
    }

    let mod_calls = Arc::new(AtomicUsize::new(0));
    let mod_spec = CustomNodeSpec {
        type_id: "test/fm-mod".to_string(),
        display_name: "FM Mod".to_string(),
        version: "1.0.0".to_string(),
        inputs: vec![],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![],
    };
    let carrier_spec = CustomNodeSpec {
        type_id: "test/pm-carrier".to_string(),
        display_name: "PM Carrier".to_string(),
        version: "1.0.0".to_string(),
        inputs: vec![CustomPortSpec::audio("pm")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![CustomParamSpec::float(
            0, "pmIndex", "PM Index", 0.0, 4.0, 0.0, "",
        )],
    };
    let mut registry = NodeRegistry::new();
    registry
        .register(CountingModSourceFactory {
            spec: mod_spec.clone(),
            calls: Arc::clone(&mod_calls),
        })
        .unwrap();
    registry
        .register(PmCarrierFactory(carrier_spec.clone()))
        .unwrap();

    // ControlValue (id 1) -> PmCarrier.pmIndex (param port 1); FmMod (id 2) -> PmCarrier.pm (audio port 0).
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::ControlValue { value: 0.0 }),
            node(
                2,
                NodeKind::Custom {
                    spec: mod_spec.into(),
                    config: CustomNodeConfig::default(),
                },
            ),
            node(
                3,
                NodeKind::Custom {
                    spec: carrier_spec.into(),
                    config: CustomNodeConfig::default(),
                },
            ),
            node(4, NodeKind::Output),
        ],
        connections: vec![
            Connection {
                from: 2,
                output_port: 0,
                to: 3,
                input_port: 0,
            },
            Connection {
                from: 1,
                output_port: 0,
                to: 3,
                input_port: 1,
            },
            Connection {
                from: 3,
                output_port: 0,
                to: 4,
                input_port: 0,
            },
        ],
    };

    let mut plan = graph
        .compile_with_registry(48_000.0, 128, false, None, &registry)
        .unwrap();
    plan.set_idle_sleep(true);

    let silence = [0.0f32; 128];
    let mut left = [0.0f32; 128];
    let mut right = [0.0f32; 128];

    // With pmIndex == 0, FM modulator must never execute.
    for _ in 0..8 {
        plan.process([&silence, &silence], [&mut left, &mut right]);
    }
    assert_eq!(mod_calls.load(Ordering::Relaxed), 0);
    assert!((left[0] - 0.25).abs() < 1e-6);

    // Raising ControlValue -> pmIndex = 1.0 wakes FM modulator on sample 0 of that very block!
    assert!(plan.set_parameter(1, 0, 1.0));
    plan.process([&silence, &silence], [&mut left, &mut right]);
    assert!(mod_calls.load(Ordering::Relaxed) >= 1);
    assert!(
        (left[0] - 0.75).abs() < 1e-5,
        "woken FM modulator must contribute on sample 0, got {}",
        left[0]
    );

    // Returning ControlValue -> pmIndex = 0.0 puts FM modulator back to sleep.
    assert!(plan.set_parameter(1, 0, 0.0));
    plan.process([&silence, &silence], [&mut left, &mut right]);
    let settled = mod_calls.load(Ordering::Relaxed);
    for _ in 0..8 {
        plan.process([&silence, &silence], [&mut left, &mut right]);
    }
    assert_eq!(
        mod_calls.load(Ordering::Relaxed),
        settled,
        "FM modulator must go back to sleep once pmIndex returns to 0"
    );
}

#[test]
fn rivet_41_post_vca_tail_propagates_to_downstream_nodes_while_pre_vca_svf_still_sleeps() {
    // 1-voice poly chain:
    //   osc (10) -> pre_svf (11) -> vca (12, gated by env 13) -> post_svf (14) -> dc (15) -> trim (16) -> out (99)
    // Pre-VCA `pre_svf` (11) and `vca` (12) may sleep post-release, while post-VCA
    // `post_svf` (14), `dc` (15), and downstream `trim` (16) MUST NOT sleep post-release.
    let osc_kind = NodeKind::Oscillator {
        waveform: 1,
        frequency: 220.0,
        amplitude: 0.5,
    };
    let osc_freq_port = osc_kind.signal_input_count();
    let adsr_gate_port = NodeKind::AdsrEnvelope.signal_input_count()
        + NodeKind::AdsrEnvelope
            .parameter_port_ids()
            .iter()
            .position(|&id| id == 4)
            .unwrap();
    let graph = GraphDescription {
        nodes: vec![
            node(1, NodeKind::MidiInput),
            node(2, NodeKind::VoiceAllocator { voices: 1 }),
            node(10, osc_kind),
            node(11, NodeKind::Svf),
            node(
                12,
                NodeKind::ModulatedGain {
                    base: 0.0,
                    depth: 1.0,
                },
            ),
            node(13, NodeKind::AdsrEnvelope),
            node(14, NodeKind::Svf),
            node(15, NodeKind::DcBlocker { cutoff_hz: 15.0 }),
            node(16, NodeKind::Gain { gain: 0.9 }),
            node(17, NodeKind::CvFeedback),
            node(99, NodeKind::Output),
        ],
        connections: vec![
            Connection {
                from: 1,
                output_port: 0,
                to: 2,
                input_port: 0,
            },
            // Voice 0 pitch -> osc, gate -> env
            Connection {
                from: 2,
                output_port: 0,
                to: 10,
                input_port: osc_freq_port,
            },
            Connection {
                from: 2,
                output_port: 1,
                to: 13,
                input_port: adsr_gate_port,
            },
            // env.level -> CvFeedback -> VoiceAllocator level-1 (port 1) & env.level -> vca.cv (port 1)
            Connection {
                from: 13,
                output_port: 1,
                to: 17,
                input_port: 0,
            },
            Connection {
                from: 17,
                output_port: 0,
                to: 2,
                input_port: 1,
            },
            Connection {
                from: 13,
                output_port: 1,
                to: 12,
                input_port: 1,
            },
            // Audio chain
            Connection {
                from: 10,
                output_port: 0,
                to: 11,
                input_port: 0,
            },
            Connection {
                from: 11,
                output_port: 0,
                to: 12,
                input_port: 0,
            },
            Connection {
                from: 12,
                output_port: 0,
                to: 14,
                input_port: 0,
            },
            Connection {
                from: 14,
                output_port: 0,
                to: 15,
                input_port: 0,
            },
            Connection {
                from: 15,
                output_port: 0,
                to: 16,
                input_port: 0,
            },
            Connection {
                from: 16,
                output_port: 0,
                to: 99,
                input_port: 0,
            },
        ],
    };
    let plan = graph.compile(48_000.0, 128).unwrap();
    let sleep_flag = |id: u64| {
        let idx = plan.nodes.iter().position(|n| n.id == id).unwrap();
        (
            plan.nodes[idx].voice_owner.is_some(),
            plan.nodes[idx].voice_sleep_post_release,
        )
    };
    assert_eq!(
        sleep_flag(10),
        (true, true),
        "pre-VCA osc sleeps post-release"
    );
    assert_eq!(
        sleep_flag(11),
        (true, true),
        "pre-VCA svf sleeps post-release"
    );
    assert_eq!(
        sleep_flag(12),
        (true, true),
        "zero-gated VCA sleeps post-release"
    );
    assert_eq!(
        sleep_flag(13),
        (true, true),
        "voice ADSR sleeps post-release"
    );
    assert_eq!(
        sleep_flag(14),
        (true, false),
        "post-VCA svf must stay awake for tail"
    );
    assert_eq!(
        sleep_flag(15),
        (true, false),
        "post-VCA dcBlocker must stay awake for tail"
    );
    assert_eq!(
        sleep_flag(16),
        (true, false),
        "downstream gain must stay awake so it never hard-chops upstream tails"
    );
}
