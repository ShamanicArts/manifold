//! Attack timing across continuous gates and irregular, non-transport clocks.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, EventKind, MAX_CUSTOM_PORTS,
    NodeRegistry, SignalKind, TempoMap, TransportSpan,
};
use manifold_pack_compose::{
    AttackGate, EventCounter, pack, register_all,
    step_sequencer::{CMD_SET_STEPS, PARAM_SWING, StepSequencer},
};

const RATE: f32 = 48_000.0;
const ROW: [f32; 5] = [72.0, 96.0, 0.95, 1.0, 1.0];

#[test]
fn trigger_survives_legato_and_zero_width_notes() {
    let mut lane = AttackGate::default();
    assert_eq!(lane.tick(), (false, false));
    lane.attack();
    assert_eq!(lane.tick(), (true, true));
    assert_eq!(lane.tick(), (false, true));
    lane.attack();
    assert_eq!(lane.tick(), (true, true));
    lane.attack();
    lane.release();
    assert_eq!(lane.tick(), (true, false));
    lane.attack();
    lane.reset();
    assert_eq!(lane.tick(), (false, false));
}

fn counter_block(node: &mut dyn CustomNode, clock: &[f32], reset: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let n = clock.len();
    let mut inputs = [&[][..]; MAX_CUSTOM_PORTS];
    inputs[0] = clock;
    inputs[1] = reset;
    let signals = [SignalKind::Control; MAX_CUSTOM_PORTS];
    let mut indices = vec![f32::NAN; n];
    let mut extra = [vec![f32::NAN; n]];
    let mut ctx = CustomProcessCtx::new(
        n,
        RATE,
        n,
        2,
        signals,
        inputs,
        inputs,
        2,
        signals,
        &mut indices,
        &mut [],
        &mut extra,
    );
    node.process(&mut ctx);
    let [wraps] = extra;
    (indices, wraps)
}

#[test]
fn counter_clock_is_independent_of_render_partitions() {
    let attacks = [
        0, 3, 46, 49, 63, 66, 96, 113, 126, 128, 133, 144, 164, 191, 235, 238,
    ];
    let mut signal = [0.0; 256];
    for i in attacks {
        signal[i] = 0.5;
    }
    // A high gate spanning a slice boundary contributes a single edge.
    signal[64] = 1.0;
    let mut expected = [0.0; 256];
    for (ordinal, &i) in attacks.iter().enumerate() {
        if ordinal % 2 == 1 {
            expected[i] = 1.0;
        }
    }
    for size in [1, 47, 64, 97, 128] {
        let mut node = pack::event_counter_factory()
            .prepare(&CustomNodeConfig::new(), RATE, size)
            .unwrap();
        assert!(node.set_parameter(0, 2.0));
        let mut wraps = vec![];
        let mut indices = vec![];
        for clock in signal.chunks(size) {
            let (index, wrap) = counter_block(node.as_mut(), clock, &[0.0; 128][..clock.len()]);
            indices.extend(index);
            wraps.extend(wrap);
        }
        assert_eq!(wraps, expected, "slice {size}");
        for (i, &index) in indices.iter().enumerate() {
            assert_eq!(index, (attacks.partition_point(|&at| at <= i) % 2) as f32);
        }
    }
}

#[test]
fn counter_resets_win_ties_without_retriggering_the_held_clock() {
    let mut c = EventCounter::new(2);
    let (indices, wraps) = counter_block(
        &mut c,
        &[1.0, 0.0, 1.0, 1.0, 0.0, 1.0, f32::NAN, 0.5],
        &[0.0, 0.0, 0.5, 1.0, 1.0, 1.0, f32::INFINITY, -1.0],
    );
    assert_eq!(indices, [1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0]);
    assert_eq!(wraps, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    assert!(!c.set_parameter(0, f32::NAN));
    assert!(!c.set_parameter(2, 3.0));
    assert_eq!(c.length(), 2);
    assert!(c.set_parameter(1, f32::MAX));
    assert_eq!(c.step(), EventCounter::LIMIT);
    c.set_length(0);
    assert_eq!(c.advance(), (0, true));
    c.set_length(u32::MAX);
    assert_eq!(c.length(), EventCounter::LIMIT);
    c.set_step(7);
    assert_eq!(c.advance(), (7, false));
    c.set_length(3);
    assert_eq!(c.tick(false, false), (1, false));
    assert_eq!(c.advance(), (2, true));
}

#[test]
fn hot_swap_keeps_edge_history_and_adopts_new_parameters() {
    let factory = pack::event_counter_factory();
    assert!(factory.capabilities().transfers_live_state);
    let make = || {
        factory
            .prepare(&CustomNodeConfig::new(), RATE, 128)
            .unwrap()
    };
    let mut old = make();
    let mut next = make();
    counter_block(old.as_mut(), &[1.0, 0.0, 1.0, 0.0, 1.0], &[0.0; 5]);
    assert!(next.set_parameter(0, 2.0));
    assert!(next.transfer_state_from(old.as_mut(), &[]));
    assert_eq!(next.parameter_target(0), Some(2.0));
    let (indices, wraps) = counter_block(next.as_mut(), &[1.0, 0.0, 1.0], &[0.0; 3]);
    assert_eq!(indices, [1.0, 1.0, 0.0]);
    assert_eq!(wraps, [0.0, 0.0, 1.0]);
    next.reset();
    assert_eq!(counter_block(next.as_mut(), &[1.0], &[0.0]).0, [1.0]);
}

fn render_step(block: usize, transport: bool, swing: f32) -> (Vec<usize>, usize) {
    let total = 96_000;
    let map = TempoMap::constant(120.0, 4, 4).unwrap();
    let mut step = StepSequencer::new(RATE);
    assert!(step.apply_command(CMD_SET_STEPS, &ROW));
    assert!(step.set_parameter(PARAM_SWING, swing));
    let mut midi_attacks = vec![];
    let mut triggers = vec![f32::NAN; total];
    let mut gate = vec![f32::NAN; total];
    for base in (0..total).step_by(block) {
        let end = total.min(base + block);
        let span = if transport {
            map.span_for_block(base as u64, end - base, RATE as f64, None)
        } else {
            TransportSpan::inactive()
        };
        step.process_block_with_triggers(
            end - base,
            span,
            None,
            Some(&mut gate[base..end]),
            Some(&mut triggers[base..end]),
        );
        let mut events = [(0usize, EventKind::AllNotesOff); 64];
        let count = step.drain_midi_output_with_offsets(&mut events);
        for &(offset, event) in &events[..count] {
            if matches!(event, EventKind::NoteOn { .. }) {
                midi_attacks.push(base + offset);
            }
        }
    }
    assert!(triggers.iter().chain(&gate).all(|&v| v == 0.0 || v == 1.0));
    let trigger_offsets: Vec<_> = triggers
        .iter()
        .enumerate()
        .filter_map(|(i, &v)| (v == 1.0).then_some(i))
        .collect();
    assert_eq!(midi_attacks, trigger_offsets);
    let gate_rises = gate
        .iter()
        .enumerate()
        .filter(|&(i, &v)| v == 1.0 && (i == 0 || gate[i - 1] == 0.0))
        .count();
    (trigger_offsets, gate_rises)
}

#[test]
fn swung_retriggers_survive_overlapping_gates() {
    let (straight, rises) = render_step(128, true, 0.0);
    assert_eq!(straight.len(), 16);
    assert_eq!(rises, 16);
    for transport in [true, false] {
        let (swung, rises) = render_step(128, transport, 0.75);
        assert_eq!(swung.len(), 16);
        assert_eq!(rises, 9);
        for block in [47, 97, 4096, 96_000] {
            let (other, other_rises) = render_step(block, transport, 0.75);
            assert_eq!(other_rises, rises);
            assert_eq!(other, swung, "block {block} host transport {transport}");
        }
    }
}
#[test]
fn step_v2_adds_a_trigger_without_invalidating_saved_step_patches() {
    let mut registry = NodeRegistry::new();
    register_all(&mut registry).unwrap();
    let legacy = registry.get("manifold/step-sequencer").unwrap().spec();
    let v2 = registry.get("manifold/step-sequencer-v2").unwrap();
    assert_eq!(legacy.outputs.len(), 3);
    assert_eq!(&v2.spec().outputs[..3], &legacy.outputs);
    assert_eq!(v2.spec().outputs[3].name, "trigger");
    assert_eq!(v2.spec().outputs[3].signal, SignalKind::Control);
    assert_eq!(v2.spec().parameters, legacy.parameters);
    assert!(registry.contains("manifold/event-counter"));

    // Larger than the old 2,048-frame stack buffers. The MIDI output
    // and all three CV lanes should still agree on the attack offsets.
    let frames = 16_384;
    let mut node = v2.prepare(&CustomNodeConfig::new(), RATE, frames).unwrap();
    assert!(node.apply_command(CMD_SET_STEPS, &ROW));
    assert!(node.set_parameter(PARAM_SWING, 0.75));
    let mut signals = [SignalKind::Control; MAX_CUSTOM_PORTS];
    for (dst, port) in signals.iter_mut().zip(&v2.spec().outputs) {
        *dst = port.signal;
    }
    let empty = [&[][..]; MAX_CUSTOM_PORTS];
    let mut extra = vec![vec![f32::NAN; frames]; 3];
    let mut ctx = CustomProcessCtx::new(
        frames,
        RATE,
        frames,
        0,
        signals,
        empty,
        empty,
        4,
        signals,
        &mut [],
        &mut [],
        &mut extra,
    );
    node.process(&mut ctx);
    let mut events = [(0, 0, EventKind::AllNotesOff); 64];
    let count = node.drain_midi_output_timed(&mut events);
    let mut attacks = vec![];
    for &(port, offset, event) in &events[..count] {
        assert_eq!(v2.spec().outputs[port].signal, SignalKind::Midi);
        if matches!(event, EventKind::NoteOn { .. }) {
            attacks.push(offset);
        }
    }
    assert_eq!(attacks, [0, 8025, 12000]);
    assert!(extra[0].iter().all(|&p| p == 1.0));
    assert_eq!(extra[1][11999], 1.0);
    assert_eq!(extra[1][12000], 1.0);
    for (i, &v) in extra[2].iter().enumerate() {
        assert_eq!(v, f32::from(attacks.contains(&i)));
    }
    let mut divider = EventCounter::new(3);
    let (_, wraps) = counter_block(&mut divider, &extra[2], &vec![0.0; frames]);
    assert_eq!(wraps[12_000], 1.0);
    assert_eq!(wraps.iter().sum::<f32>(), 1.0);
}

#[test]
fn stop_rests_and_rejected_steps_emit_no_stale_triggers() {
    let mut step = StepSequencer::new(RATE);
    let mut trigger = [1.0; 128];
    let stopped = TransportSpan {
        valid: true,
        ..TransportSpan::inactive()
    };
    step.process_block_with_triggers(128, stopped, None, None, Some(&mut trigger));
    assert_eq!(trigger, [0.0; 128]);
    for row in [[72.0, 0.0, 0.95, 1.0, 1.0], [72.0, 96.0, 0.95, 0.0, 1.0]] {
        step.reset();
        assert!(step.apply_command(CMD_SET_STEPS, &row));
        trigger.fill(1.0);
        step.process_block_with_triggers(
            128,
            TransportSpan::inactive(),
            None,
            None,
            Some(&mut trigger),
        );
        assert_eq!(trigger, [0.0; 128]);
    }
}
fn repeated(count: f32) -> StepSequencer {
    let mut seq = StepSequencer::new(RATE);
    let mut row = ROW;
    row[4] = count;
    assert!(seq.apply_command(CMD_SET_STEPS, &row));
    seq
}

fn render_attacks(
    seq: &mut StepSequencer,
    map: &TempoMap,
    size: usize,
    total: usize,
    loops: Option<(f64, f64)>,
) -> Vec<usize> {
    let mut attacks = vec![];
    let mut events = [(0, EventKind::AllNotesOff); 64];
    for base in (0..total).step_by(size) {
        let n = size.min(total - base);
        let span = map.span_for_block(base as u64, n, RATE as f64, loops);
        let mut track = vec![0.0; n];
        seq.process_block_with_triggers(n, span, None, None, Some(&mut track));
        let count = seq.drain_midi_output_with_offsets(&mut events);
        let mut observed = vec![];
        for &(at, event) in &events[..count] {
            if matches!(event, EventKind::NoteOn { .. }) {
                observed.push(at);
                attacks.push(base + at);
            }
        }
        let pulses: Vec<_> = track
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| (v == 1.0).then_some(i))
            .collect();
        assert_eq!(observed, pulses);
    }
    assert_eq!(seq.dropped_midi_attacks(), 0);
    attacks
}

#[test]
fn v2_ratchets_divide_the_swung_cell_and_legacy_stays_single() {
    let map = TempoMap::constant(120.0, 4, 4).unwrap();
    for (count, expected) in [(0.0, 1), (1.0, 1), (2.0, 2), (3.0, 3), (4.0, 4), (999.0, 4)] {
        let mut seq = repeated(count);
        let strikes = render_attacks(&mut seq, &map, 128, 6000, None);
        let target: Vec<_> = (0..expected).map(|i| i * 6000 / expected).collect();
        assert_eq!(strikes, target);
    }
    let mut legacy = repeated(4.0);
    legacy.process_block_with_span(
        6000,
        map.span_for_block(0, 6000, RATE as f64, None),
        None,
        None,
    );
    let mut events = [(0usize, EventKind::AllNotesOff); 64];
    assert_eq!(legacy.drain_midi_output_with_offsets(&mut events), 2);
    // The long and short cells last 8,025 and 3,975 frames. A fractional
    // subdivision lands on the first sample at or after its exact boundary.
    for size in [1, 47, 97, 128, 12000] {
        let mut seq = repeated(4.0);
        seq.set_parameter(PARAM_SWING, 0.75);
        assert_eq!(
            render_attacks(&mut seq, &map, size, 12000, None),
            [0, 2007, 4013, 6019, 8025, 9019, 10013, 11007]
        );
    }
}

#[test]
fn ratchets_follow_tempo_integrals_and_restart_at_loop_wrap() {
    use manifold_node::{TempoCurve, TempoPoint};
    let ramp = TempoMap::new(
        vec![
            TempoPoint {
                ppq: 0.0,
                bpm: 100.0,
                curve: TempoCurve::Linear,
            },
            TempoPoint {
                ppq: 4.0,
                bpm: 160.0,
                curve: TempoCurve::Step,
            },
        ],
        vec![],
    )
    .unwrap();
    let total = ramp.ppq_to_sample(1.0, RATE as f64).ceil() as usize;
    let wanted: Vec<_> = (0..16)
        .map(|i| ramp.ppq_to_sample(i as f64 / 16.0, RATE as f64).ceil() as usize)
        .collect();
    for size in [47, 128, 2048] {
        assert_eq!(
            render_attacks(&mut repeated(4.0), &ramp, size, total, None),
            wanted
        );
    }
    let map = TempoMap::constant(120.0, 4, 4).unwrap();
    // Loop at 4,800 frames, before the next quarter-beat step.
    let attacks = render_attacks(&mut repeated(4.0), &map, 128, 5800, Some((0.0, 0.2)));
    assert_eq!(attacks, [0, 1500, 3000, 4500, 4800]);
}

#[test]
fn overload_keeps_cv_running_and_reserves_midi_ends() {
    let mut seq = repeated(4.0);
    let mut events = [(0usize, EventKind::AllNotesOff); 64];
    // Start with a held note. Its release leaves an odd number of slots.
    seq.process_block_with_triggers(1, TransportSpan::inactive(), None, None, None);
    assert_eq!(seq.drain_midi_output_with_offsets(&mut events), 1);
    let mut triggers = vec![0.0; 95_999];
    seq.process_block_with_triggers(
        triggers.len(),
        TransportSpan::inactive(),
        None,
        None,
        Some(&mut triggers),
    );
    assert_eq!(triggers.iter().sum::<f32>(), 63.0);
    // One old release + 31 new pairs. No attack in the unpaired last slot.
    assert_eq!(seq.dropped_midi_attacks(), 32);
    let n = seq.drain_midi_output_with_offsets(&mut events);
    assert_eq!(n, 63);
    for (i, &(_, ev)) in events[..n].iter().enumerate() {
        assert_eq!(matches!(ev, EventKind::NoteOff { .. }), i % 2 == 0);
    }
    seq.reset();
    assert_eq!(seq.dropped_midi_attacks(), 0);
}

#[test]
fn v2_rejects_bad_pattern_resources_and_commands_before_mutating() {
    let kind = manifold_node::resource::OPAQUE_STATE;
    let mut v2 = pack::step_sequencer_v2_factory()
        .prepare(&CustomNodeConfig::new(), RATE, 128)
        .unwrap();
    let mut legacy = pack::step_sequencer_factory()
        .prepare(&CustomNodeConfig::new(), RATE, 128)
        .unwrap();
    assert!(!legacy.receive_resource(0, kind, &[1.0], &ROW));
    assert!(v2.receive_resource(0, kind, &[1.0], &ROW.repeat(3)));
    assert!(!v2.receive_resource(1, kind, &[1.0], &ROW));
    assert!(!v2.receive_resource(0, kind, &[2.0], &ROW));
    assert!(!v2.receive_resource(0, kind, &[1.0], &ROW[..4]));
    assert!(!v2.receive_resource(0, kind, &[1.0], &ROW.repeat(17)));
    let mut invalid = ROW.repeat(2);
    invalid[6] = f32::NAN;
    assert!(!v2.apply_command(CMD_SET_STEPS, &invalid));
    assert_eq!(
        v2.parameter_target(manifold_pack_compose::step_sequencer::PARAM_LENGTH),
        Some(3.0)
    );
}
