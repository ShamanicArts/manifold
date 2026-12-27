//! End-to-end graph tests for composable `MidiArpeggiator` seams inside `ExecutionPlan`:
//! - External `trigger` (Clock -> arp.trigger) + external `select` (CV -> arp.select)
//! - Control outputs (`phase`, `step`) driving downstream control nodes
//! - `enabled` glitch-free bypass & `HostGrid` PPQ lock inside `ExecutionPlan`.

use manifold_core::events::{EventKind, TimedEvent};
use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
use manifold_core::midi_arpeggiator::{
    DIR_CHORD, OCTAVE_STACK, PARAM_DIRECTION, PARAM_ENABLED, PARAM_OCTAVE_MODE, PARAM_OCTAVES,
    PARAM_SYNC, SYNC_HOST_GRID,
};
use manifold_node::TransportState;

fn node(id: u64, kind: NodeKind) -> NodeSpec {
    NodeSpec { id, kind }
}

fn connect(from: u64, output_port: usize, to: u64, input_port: usize) -> Connection {
    Connection {
        from,
        output_port,
        to,
        input_port,
    }
}

#[test]
fn external_clock_and_select_cv_drive_arp_and_emit_phase_step_outputs_in_graph() {
    let mut graph = GraphDescription::default();
    let midi_in = 1u64;
    let clock = 2u64;
    let sel_cv = 3u64;
    let arp = 4u64;
    let midi_out = 5u64;
    let step_probe = 6u64;
    let out = 7u64;
    let one = 8u64;

    graph.nodes.push(node(midi_in, NodeKind::MidiInput));
    // 120 BPM, 1/4 note = 500 frames at 1 kHz
    graph.nodes.push(node(
        clock,
        NodeKind::Clock {
            tempo: 120.0,
            division: 2,
        },
    ));
    graph
        .nodes
        .push(node(sel_cv, NodeKind::ControlValue { value: 0.8 }));
    graph.nodes.push(node(
        arp,
        NodeKind::MidiArpeggiator {
            rate: 8.0,
            mode: 0.0,
        },
    ));
    graph.nodes.push(node(midi_out, NodeKind::MidiOutput));
    graph
        .nodes
        .push(node(one, NodeKind::Constant { value: 1.0 }));
    graph.nodes.push(node(
        step_probe,
        NodeKind::ModulatedGain {
            base: 0.0,
            depth: 1.0,
        },
    ));
    graph.nodes.push(node(out, NodeKind::Output));

    graph.connections.push(connect(midi_in, 0, arp, 0));
    // clock port 1 (`tick`) -> arp port 1 (`trigger`)
    graph.connections.push(connect(clock, 1, arp, 1));
    // sel_cv port 0 -> arp port 2 (`select`)
    graph.connections.push(connect(sel_cv, 0, arp, 2));
    // arp port 0 (`out` MIDI) -> midi_out
    graph.connections.push(connect(arp, 0, midi_out, 0));
    // 1.0 audio * arp port 2 (`step` CV) -> out (proving control port is real & live)
    graph.connections.push(connect(one, 0, step_probe, 0));
    graph.connections.push(connect(arp, 2, step_probe, 1));
    graph.connections.push(connect(step_probe, 0, out, 0));

    let mut plan = graph.compile(1000.0, 256).unwrap();
    let in_l = [0.0f32; 256];
    let in_r = [0.0f32; 256];
    let mut out_l = [0.0f32; 256];
    let mut out_r = [0.0f32; 256];

    // Hold a 4-note chord [60, 64, 67, 72] at frame 0; select = 0.8 picks index 3 (72)!
    let init_events = [
        TimedEvent {
            offset: 0,
            node: midi_in,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        },
        TimedEvent {
            offset: 0,
            node: midi_in,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100,
            },
        },
        TimedEvent {
            offset: 0,
            node: midi_in,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 100,
            },
        },
        TimedEvent {
            offset: 0,
            node: midi_in,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 72,
                velocity: 100,
            },
        },
    ];

    let mut fired_notes = Vec::new();
    let mut max_step_cv = 0.0f32;
    for block in 0..4 {
        let evs = if block == 0 { &init_events[..] } else { &[] };
        plan.process_with_events([&in_l, &in_r], [&mut out_l, &mut out_r], evs)
            .unwrap();
        for ev in plan.midi_output_events() {
            if let EventKind::NoteOn { note, .. } = ev.kind {
                fired_notes.push(note);
            }
        }
        for &s in &out_l {
            max_step_cv = max_step_cv.max(s);
        }
    }

    assert!(
        !fired_notes.is_empty(),
        "external Clock tick -> arp.trigger must fire MIDI NoteOns"
    );
    assert!(
        fired_notes.iter().all(|&n| n == 72),
        "external select=0.8 over [60,64,67,72] must pick note 72, got {fired_notes:?}"
    );
    assert!(
        max_step_cv > 0.9,
        "arp.step CV output must reflect normalized step index (got {max_step_cv})"
    );
}

#[test]
fn chord_stack_host_grid_and_bypass_work_end_to_end_in_execution_plan() {
    let mut graph = GraphDescription::default();
    let midi_in = 1u64;
    let arp = 2u64;
    let midi_out = 3u64;
    let out = 4u64;

    graph.nodes.push(node(midi_in, NodeKind::MidiInput));
    graph.nodes.push(node(
        arp,
        NodeKind::MidiArpeggiator {
            rate: 8.0,
            mode: 0.0,
        },
    ));
    graph.nodes.push(node(midi_out, NodeKind::MidiOutput));
    graph.nodes.push(node(out, NodeKind::Output));

    graph.connections.push(connect(midi_in, 0, arp, 0));
    graph.connections.push(connect(arp, 0, midi_out, 0));

    let mut plan = graph.compile(1000.0, 256).unwrap();
    assert!(plan.set_parameter(arp, PARAM_DIRECTION, f32::from(DIR_CHORD)));
    assert!(plan.set_parameter(arp, PARAM_OCTAVES, 2.0));
    assert!(plan.set_parameter(arp, PARAM_OCTAVE_MODE, f32::from(OCTAVE_STACK)));
    assert!(plan.set_parameter(arp, PARAM_SYNC, f32::from(SYNC_HOST_GRID)));
    assert!(plan.set_parameter(arp, 6, 2.0)); // 1/4 note = 500 frames at 120 BPM, 1 kHz

    plan.set_transport(TransportState {
        valid: true,
        playing: true,
        tempo_bpm: 120.0,
        ppq_position: 0.0,
        bar_start_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
    });

    let in_l = [0.0f32; 256];
    let in_r = [0.0f32; 256];
    let mut out_l = [0.0f32; 256];
    let mut out_r = [0.0f32; 256];

    // Press C-E dyad at frame 0 -> HostGrid beat 0 fires all 4 stacked notes [60, 64, 72, 76]!
    let evs = [
        TimedEvent {
            offset: 0,
            node: midi_in,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        },
        TimedEvent {
            offset: 0,
            node: midi_in,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100,
            },
        },
    ];
    plan.process_with_events([&in_l, &in_r], [&mut out_l, &mut out_r], &evs)
        .unwrap();
    let ons: Vec<u8> = plan
        .midi_output_events()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::NoteOn { note, .. } => Some(note),
            _ => None,
        })
        .collect();
    assert_eq!(ons, vec![60, 64, 72, 76]);

    // Bypass mid-note -> flushes all 4 lanes with NoteOff cleanly!
    assert!(plan.set_parameter(arp, PARAM_ENABLED, 0.0));
    let offs: Vec<u8> = plan
        .midi_output_events()
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::NoteOff { note, .. } => Some(note),
            _ => None,
        })
        .collect();
    assert_eq!(offs.len(), 4);
}
