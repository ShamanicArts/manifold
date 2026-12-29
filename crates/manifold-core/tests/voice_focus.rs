use manifold_core::custom_node::NodeRegistry;
use manifold_core::graph::{
    Connection, ExecutionPlan, GraphDescription, ModReduction, ModRouteSpec, ModScale,
    ModSourceSpec, ModulationConfig, NodeKind, NodeSpec,
};
use manifold_node::{EventKind, TimedEvent, graph_cmd, resource};

fn plan() -> ExecutionPlan {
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
                id: 3,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 4,
                kind: NodeKind::Output,
            },
            NodeSpec {
                id: 6,
                kind: NodeKind::Gain { gain: 0.0 },
            },
            NodeSpec {
                id: 5,
                kind: NodeKind::Constant { value: 0.9 },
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
                from: 3,
                output_port: 0,
                to: 6,
                input_port: 0,
            },
            Connection {
                from: 6,
                output_port: 0,
                to: 4,
                input_port: 0,
            },
        ],
    };
    let modulation = ModulationConfig {
        sources: vec![
            ModSourceSpec {
                slot: 0,
                reduction: ModReduction::Newest,
                bipolar: false,
                lanes: vec![(2, 3), (2, 7)],
            },
            ModSourceSpec {
                slot: 1,
                reduction: ModReduction::Last,
                bipolar: false,
                lanes: vec![(2, 3), (2, 7)],
            },
            ModSourceSpec {
                slot: 2,
                reduction: ModReduction::Newest,
                bipolar: false,
                lanes: vec![(2, 8), (2, 10)],
            },
        ],
        routes: vec![ModRouteSpec {
            slot: 0,
            active: true,
            bypass: false,
            bipolar: false,
            stereo: false,
            src_slot: 0,
            dst_node: 6,
            dst_param: 0,
            amount: 1.0,
            power: 0.0,
            scale: ModScale::Linear,
            min: 0.0,
            max: 1.0,
            aux_src_slot: None,
            aux_amount: 1.0,
        }],
        telemetry_active: true,
    };
    graph
        .compile_with_modulation(48000.0, 128, false, None, &NodeRegistry::new(), &modulation)
        .unwrap()
}

fn process(plan: &mut ExecutionPlan, kind: EventKind) {
    let events = [TimedEvent {
        offset: 0,
        node: 1,
        kind,
    }];
    plan.process_with_events(
        [&[0.0; 128], &[0.0; 128]],
        [&mut [0.0; 128], &mut [0.0; 128]],
        &events,
    )
    .unwrap();
}

fn attack(note_id: i32, velocity: f32) -> EventKind {
    EventKind::NoteOnId {
        channel: note_id as u8 & 15,
        note: 60,
        note_id,
        velocity,
    }
}

#[test]
fn last_nonzero_and_newest_are_distinct_even_for_zero_velocity_and_expression() {
    let mut plan = plan();
    process(&mut plan, attack(1, 0.25));
    process(&mut plan, attack(2, 0.75));
    process(&mut plan, attack(3, 0.0));
    assert_eq!(plan.mod_source_value(0), Some(0.0));
    assert_eq!(plan.mod_source_value(1), Some(0.75));
    let pressure = |id, value| EventKind::NoteExpression {
        channel: id,
        note: 60,
        expression_id: manifold_node::events::note_expression::PRESSURE,
        value,
    };
    process(&mut plan, pressure(2, 0.625));
    for p in [0.25, 0.0, 0.75, 0.0] {
        process(&mut plan, pressure(3, p));
        assert_eq!(plan.mod_source_value(2), Some(p as f32));
    }
    process(
        &mut plan,
        EventKind::NoteOffId {
            channel: 3,
            note: 60,
            note_id: 3,
        },
    );
    assert_eq!(plan.mod_source_value(0), Some(0.75));
    assert_eq!(plan.mod_source_value(2), Some(0.625));
    process(&mut plan, EventKind::Panic);
    assert_eq!(plan.mod_source_value(0), Some(0.0));
}

#[test]
fn full_note_ids_and_generation_survive_offset_reads_and_reset() {
    let mut plan = plan();
    process(&mut plan, attack(i32::MAX, 0.25));
    process(&mut plan, attack(i32::MAX - 1, 0.75));
    let snapshot = |plan: &ExecutionPlan| {
        let mut meta = [0.0; 3];
        let mut data = [0.0; 20];
        assert_eq!(
            plan.export_node_resource(2, 0, resource::VOICE_TELEMETRY, 0, &mut [], &mut []),
            Some((3, 20))
        );
        assert_eq!(
            plan.export_node_resource(2, 0, resource::VOICE_TELEMETRY, 0, &mut meta, &mut data),
            Some((3, 20))
        );
        assert_eq!(meta, [1.0, 2.0, 0.0]);
        let mut tail = [0.0; 12];
        assert_eq!(
            plan.export_node_resource(2, 0, resource::VOICE_TELEMETRY, 9, &mut [], &mut tail),
            Some((0, 11))
        );
        assert_eq!(tail[..11], data[9..]);
        data
    };
    let data = snapshot(&plan);
    assert_eq!(&data[2..5], &[65535.0, 32767.0, 11.0]);
    assert_eq!(&data[12..15], &[65534.0, 32767.0, 11.0]);
    assert_eq!((data[6], data[16]), (1.0, 2.0));
    plan.reset_processing();
    process(&mut plan, attack(i32::MAX, 0.25));
    assert_eq!(snapshot(&plan)[6], 3.0);
}

#[test]
fn unowned_sources_cannot_replace_an_existing_chronological_source() {
    let mut plan = plan();
    assert!(!plan.apply_node_command(
        0,
        graph_cmd::MOD_REGISTER_SOURCE,
        &[0.0, 6.0, 0.0, 5.0, 0.0]
    ));
    process(&mut plan, attack(1, 0.125));
    assert_eq!(plan.mod_source_value(0), Some(0.125));
}

#[test]
fn a_note_on_the_boundary_does_not_relabel_the_previous_quantum() {
    let mut plan = plan();
    process(&mut plan, attack(1, 0.75));
    let note = TimedEvent {
        node: 1,
        offset: 0,
        kind: attack(2, 0.25),
    };
    let quantum = manifold_core::graph::ACTIVE_MOD_SUB_BLOCK;
    let zero = vec![0.0; quantum];
    let mut out_l = vec![0.0; quantum];
    let mut out_r = vec![0.0; quantum];
    plan.process_with_events([&zero, &zero], [&mut out_l, &mut out_r], &[note])
        .unwrap();
    assert_eq!(plan.mod_target_effective(6, 0), Some((0.75, 0.75)));
    plan.process([&[0.0; 1], &[0.0; 1]], [&mut [0.0; 1], &mut [0.0; 1]]);
    assert_eq!(plan.mod_target_effective(6, 0), Some((0.25, 0.25)));
}
