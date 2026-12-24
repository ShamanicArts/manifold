//! Wave 1 `w1-pack-sync` behavioral tests for compose pack nodes driven by
//! sub-block `TransportSpan`s.

use manifold_node::{EventKind, TempoCurve, TempoMap, TempoPoint};
use manifold_pack_compose::euclidean_seq::{
    EuclideanSeq, PARAM_ACCENT, PARAM_DIVISION, PARAM_GATE, PARAM_PLAY, PARAM_PROBABILITY,
    PARAM_PULSES, PARAM_ROTATION, PARAM_STEPS, PARAM_SWING,
};
use manifold_pack_compose::step_sequencer::{
    CMD_SET_STEPS, PARAM_DIRECTION as STEP_DIRECTION, PARAM_DIVISION as STEP_DIVISION,
    PARAM_LENGTH as STEP_LENGTH, PARAM_PLAY as STEP_PLAY, PARAM_SWING as STEP_SWING, StepSequencer,
};
use manifold_pack_compose::turing_machine::{
    PARAM_DIVISION as TURING_DIVISION, PARAM_GATE as TURING_GATE, PARAM_LENGTH as TURING_LENGTH,
    PARAM_LOCK, PARAM_PLAY as TURING_PLAY, TuringMachine,
};

const SR: f64 = 48_000.0;

fn temp_ramp_map() -> TempoMap {
    TempoMap::new(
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
    .unwrap()
}

fn irregular() -> [usize; 6] {
    [17, 64, 113, 29, 128, 161]
}

type DrainFn<'a> = &'a mut dyn FnMut(&mut [(usize, EventKind)]) -> usize;

fn collect_events(drain: DrainFn<'_>, offset: u64, out: &mut Vec<(usize, EventKind)>) {
    let mut buf = [(0usize, EventKind::AllNotesOff); 16];
    loop {
        let n = drain(&mut buf);
        if n == 0 {
            break;
        }
        for &(event_offset, event) in &buf[..n] {
            out.push((offset as usize + event_offset, event));
        }
        if n < buf.len() {
            break;
        }
    }
}

fn assert_no_stuck(events: &[(usize, EventKind)], label: &str) {
    let ons = events
        .iter()
        .filter(|(_, ev)| matches!(ev, EventKind::NoteOn { .. }))
        .count();
    let offs = events
        .iter()
        .filter(|(_, ev)| matches!(ev, EventKind::NoteOff { .. }))
        .count();
    assert!(ons > 0, "{label}: expected notes");
    assert_eq!(ons, offs, "{label}: note_on != note_off: {events:?}");
}

fn configure_euclidean() -> EuclideanSeq {
    let mut seq = EuclideanSeq::new(SR as f32);
    seq.set_parameter(PARAM_PLAY, 1.0);
    seq.set_parameter(PARAM_STEPS, 8.0);
    seq.set_parameter(PARAM_PULSES, 8.0);
    seq.set_parameter(PARAM_ROTATION, 0.0);
    seq.set_parameter(PARAM_ACCENT, 0.0);
    seq.set_parameter(PARAM_GATE, 0.05);
    seq.set_parameter(PARAM_PROBABILITY, 1.0);
    seq.set_parameter(PARAM_SWING, 0.0);
    seq.set_parameter(PARAM_DIVISION, 5.0);
    seq
}

fn run_euclidean(
    map: &TempoMap,
    start_sample: u64,
    total: usize,
    partition: &[usize],
) -> (Vec<(usize, EventKind)>, Vec<f32>, Vec<f32>) {
    let mut seq = configure_euclidean();
    let mut events = Vec::new();
    let mut gate_out = Vec::new();
    let mut vel_out = Vec::new();
    let mut offset = start_sample;
    let mut remaining = total;
    let mut p_index = 0usize;
    while remaining > 0 {
        let frames = partition[p_index % partition.len()].min(remaining);
        let span = map.span_for_block(offset, frames, SR, None);
        let mut gate = vec![0.0f32; frames];
        let mut vel = vec![0.0f32; frames];
        seq.process_block_with_span(frames, span, Some(&mut gate), Some(&mut vel));
        collect_events(
            &mut |buf| seq.drain_midi_output_with_offsets(buf),
            offset,
            &mut events,
        );
        gate_out.extend_from_slice(&gate);
        vel_out.extend_from_slice(&vel);
        offset += frames as u64;
        remaining -= frames;
        p_index += 1;
    }
    (events, gate_out, vel_out)
}

#[test]
fn euclidean_tempo_ramp_offsets_and_cv_are_partition_invariant() {
    let map = temp_ramp_map();
    let start_sample = map.ppq_to_sample(0.122, SR).round() as u64;
    let single = [1usize; 512];
    let (base_events, base_gate, base_vel) = run_euclidean(&map, start_sample, 512, &single);
    assert_no_stuck(&base_events, "euclidean ramp");
    assert!(
        base_events
            .iter()
            .any(|(offset, ev)| *offset > 0 && matches!(ev, EventKind::NoteOn { .. }))
    );

    for partition in [&[512usize][..], &irregular()[..]] {
        let (events, gate, vel) = run_euclidean(&map, start_sample, 512, partition);
        assert_eq!(events, base_events, "partition {partition:?}");
        assert_no_stuck(&events, "euclidean ramp");
        assert_eq!(gate.len(), base_gate.len());
        assert_eq!(vel.len(), base_vel.len());
        assert!(
            gate.iter()
                .zip(&base_gate)
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
        assert!(vel.iter().zip(&base_vel).all(|(a, b)| (a - b).abs() < 1e-6));
    }
}

#[test]
fn euclidean_loop_wrap_fires_loop_start_note_at_exact_wrap_offset() {
    let map = TempoMap::constant(120.0, 4, 4).unwrap();
    let loop_bounds = Some((0.0, 4.0));
    let start_sample = 96_000 - 73;
    let span = map.span_for_block(start_sample, 128, SR, loop_bounds);
    assert_eq!(span.loop_wrap_sample, 73);

    let mut seq = EuclideanSeq::new(SR as f32);
    seq.set_parameter(PARAM_PLAY, 1.0);
    seq.set_parameter(PARAM_STEPS, 4.0);
    seq.set_parameter(PARAM_PULSES, 1.0);
    seq.set_parameter(PARAM_ROTATION, 1.0); // single hit lands on step 0
    seq.set_parameter(PARAM_ACCENT, 0.0);
    seq.set_parameter(PARAM_GATE, 0.05);
    seq.set_parameter(PARAM_PROBABILITY, 1.0);
    seq.set_parameter(PARAM_DIVISION, 0.0); // 1 beat steps
    let mut gate = vec![0.0f32; 128];
    let mut vel = vec![0.0f32; 128];
    seq.process_block_with_span(128, span, Some(&mut gate), Some(&mut vel));
    let mut events = Vec::new();
    collect_events(
        &mut |buf| seq.drain_midi_output_with_offsets(buf),
        start_sample,
        &mut events,
    );
    let rel: Vec<_> = events
        .iter()
        .map(|&(abs, ev)| (abs - start_sample as usize, ev))
        .collect();
    assert!(
        rel.contains(&(
            73,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            }
        )),
        "expected loop-start hit at wrap offset 73, got {rel:?}"
    );
    assert_eq!(
        rel.iter()
            .filter(|(_, ev)| matches!(ev, EventKind::NoteOn { .. }))
            .count(),
        1,
        "no pre-wrap hit expected: {rel:?}"
    );
    assert_eq!(gate[73], 1.0);
    assert_eq!(gate[72], 0.0);

    // Run through the gate duration (0.05 beats at 120 BPM = 1200 samples).
    let mut offset = start_sample + 128;
    for _ in 0..12 {
        let tail_span = map.span_for_block(offset, 128, SR, loop_bounds);
        let mut gate = vec![0.0f32; 128];
        let mut vel = vec![0.0f32; 128];
        seq.process_block_with_span(128, tail_span, Some(&mut gate), Some(&mut vel));
        collect_events(
            &mut |buf| seq.drain_midi_output_with_offsets(buf),
            offset,
            &mut events,
        );
        offset += 128;
    }
    assert_no_stuck(&events, "euclidean loop wrap");
}

fn configure_step() -> StepSequencer {
    let mut seq = StepSequencer::new(SR as f32);
    seq.set_parameter(STEP_PLAY, 1.0);
    seq.set_parameter(STEP_DIVISION, 5.0);
    seq.set_parameter(STEP_SWING, 0.0);
    seq.set_parameter(STEP_DIRECTION, 0.0);
    let mut args = Vec::new();
    for i in 0..8 {
        args.extend_from_slice(&[48.0 + i as f32, 100.0, 0.05, 1.0, 1.0]);
    }
    assert!(seq.apply_command(CMD_SET_STEPS, &args));
    assert!(seq.set_parameter(STEP_LENGTH, 8.0));
    seq
}

fn run_step(
    map: &TempoMap,
    start_sample: u64,
    total: usize,
    partition: &[usize],
) -> Vec<(usize, EventKind)> {
    let mut seq = configure_step();
    let mut events = Vec::new();
    let mut offset = start_sample;
    let mut remaining = total;
    let mut p_index = 0usize;
    while remaining > 0 {
        let frames = partition[p_index % partition.len()].min(remaining);
        let span = map.span_for_block(offset, frames, SR, None);
        let mut pitch = vec![0.0f32; frames];
        let mut gate = vec![0.0f32; frames];
        seq.process_block_with_span(frames, span, Some(&mut pitch), Some(&mut gate));
        collect_events(
            &mut |buf| seq.drain_midi_output_with_offsets(buf),
            offset,
            &mut events,
        );
        offset += frames as u64;
        remaining -= frames;
        p_index += 1;
    }
    events
}

#[test]
fn step_sequencer_tempo_ramp_offsets_are_partition_invariant() {
    let map = temp_ramp_map();
    let start_sample = map.ppq_to_sample(0.122, SR).round() as u64;
    let base = run_step(&map, start_sample, 512, &[1; 512]);
    assert_no_stuck(&base, "step ramp");
    assert!(
        base.iter()
            .any(|(offset, ev)| *offset > 0 && matches!(ev, EventKind::NoteOn { .. }))
    );
    for partition in [&[512usize][..], &irregular()[..]] {
        let events = run_step(&map, start_sample, 512, partition);
        assert_eq!(events, base, "partition {partition:?}");
        assert_no_stuck(&events, "step ramp");
    }
}

fn configure_turing() -> TuringMachine {
    let mut seq = TuringMachine::new(SR as f32);
    seq.set_parameter(TURING_PLAY, 1.0);
    seq.set_parameter(PARAM_LOCK, 1.0);
    seq.set_parameter(TURING_LENGTH, 8.0);
    seq.set_parameter(TURING_DIVISION, 5.0);
    seq.set_parameter(TURING_GATE, 0.1);
    seq
}

fn run_turing(
    map: &TempoMap,
    start_sample: u64,
    total: usize,
    partition: &[usize],
) -> Vec<(usize, EventKind)> {
    let mut seq = configure_turing();
    let mut events = Vec::new();
    let mut offset = start_sample;
    let mut remaining = total;
    let mut p_index = 0usize;
    while remaining > 0 {
        let frames = partition[p_index % partition.len()].min(remaining);
        let span = map.span_for_block(offset, frames, SR, None);
        let mut pitch = vec![0.0f32; frames];
        let mut gate = vec![0.0f32; frames];
        seq.process_block_with_span(frames, span, Some(&mut pitch), Some(&mut gate));
        collect_events(
            &mut |buf| seq.drain_midi_output_with_offsets(buf),
            offset,
            &mut events,
        );
        offset += frames as u64;
        remaining -= frames;
        p_index += 1;
    }
    events
}

#[test]
fn turing_machine_tempo_ramp_offsets_are_partition_invariant() {
    let map = temp_ramp_map();
    let start_sample = map.ppq_to_sample(0.122, SR).round() as u64;
    let base = run_turing(&map, start_sample, 512, &[1; 512]);
    assert_no_stuck(&base, "turing ramp");
    assert!(
        base.iter()
            .any(|(offset, ev)| *offset > 0 && matches!(ev, EventKind::NoteOn { .. }))
    );
    for partition in [&[512usize][..], &irregular()[..]] {
        let events = run_turing(&map, start_sample, 512, partition);
        assert_eq!(events, base, "partition {partition:?}");
        assert_no_stuck(&events, "turing ramp");
    }
}

#[test]
fn step_sequencer_loop_wrap_fires_loop_start_note_at_exact_wrap_offset() {
    let map = TempoMap::constant(120.0, 4, 4).unwrap();
    let loop_bounds = Some((0.0, 4.0));
    let start_sample = 96_000 - 73;
    let span = map.span_for_block(start_sample, 128, SR, loop_bounds);
    assert_eq!(span.loop_wrap_sample, 73);

    let mut seq = StepSequencer::new(SR as f32);
    seq.set_parameter(STEP_PLAY, 1.0);
    seq.set_parameter(STEP_DIVISION, 0.0);
    seq.set_parameter(STEP_SWING, 0.0);
    seq.set_parameter(STEP_DIRECTION, 0.0);
    let args = [
        48.0, 100.0, 0.05, 1.0, 1.0, // step 0 active
        60.0, 0.0, 0.05, 1.0, 1.0, // steps 1..3 inactive (velocity 0)
        60.0, 0.0, 0.05, 1.0, 1.0, 60.0, 0.0, 0.05, 1.0, 1.0,
    ];
    assert!(seq.apply_command(CMD_SET_STEPS, &args));
    let mut pitch = vec![0.0f32; 128];
    let mut gate = vec![0.0f32; 128];
    seq.process_block_with_span(128, span, Some(&mut pitch), Some(&mut gate));
    let mut events = Vec::new();
    collect_events(
        &mut |buf| seq.drain_midi_output_with_offsets(buf),
        start_sample,
        &mut events,
    );
    let rel: Vec<_> = events
        .iter()
        .map(|&(abs, ev)| (abs - start_sample as usize, ev))
        .collect();
    assert!(
        rel.contains(&(
            73,
            EventKind::NoteOn {
                channel: 0,
                note: 48,
                velocity: 100,
            }
        )),
        "expected step loop-start NoteOn at 73, got {rel:?}"
    );
    assert_eq!(gate[72], 0.0);
    assert_eq!(gate[73], 1.0);

    let mut offset = start_sample + 128;
    for _ in 0..12 {
        let tail_span = map.span_for_block(offset, 128, SR, loop_bounds);
        let mut pitch = vec![0.0f32; 128];
        let mut gate = vec![0.0f32; 128];
        seq.process_block_with_span(128, tail_span, Some(&mut pitch), Some(&mut gate));
        collect_events(
            &mut |buf| seq.drain_midi_output_with_offsets(buf),
            offset,
            &mut events,
        );
        offset += 128;
    }
    assert_no_stuck(&events, "step loop wrap");
}

#[test]
fn turing_machine_loop_wrap_fires_loop_start_note_at_exact_wrap_offset() {
    let map = TempoMap::constant(120.0, 4, 4).unwrap();
    let loop_bounds = Some((0.0, 4.0));
    let start_sample = 96_000 - 73;
    let span = map.span_for_block(start_sample, 128, SR, loop_bounds);
    assert_eq!(span.loop_wrap_sample, 73);

    let mut seq = configure_turing();
    seq.set_parameter(TURING_DIVISION, 0.0);
    let mut pitch = vec![0.0f32; 128];
    let mut gate = vec![0.0f32; 128];
    seq.process_block_with_span(128, span, Some(&mut pitch), Some(&mut gate));
    let mut events = Vec::new();
    collect_events(
        &mut |buf| seq.drain_midi_output_with_offsets(buf),
        start_sample,
        &mut events,
    );
    let rel: Vec<_> = events
        .iter()
        .map(|&(abs, ev)| (abs - start_sample as usize, ev))
        .collect();
    assert!(
        rel.iter()
            .any(|(offset, ev)| *offset == 73 && matches!(ev, EventKind::NoteOn { .. })),
        "expected turing loop-start NoteOn at 73, got {rel:?}"
    );
    assert_eq!(gate[73], 1.0);

    let mut offset = start_sample + 128;
    for _ in 0..20 {
        let tail_span = map.span_for_block(offset, 128, SR, loop_bounds);
        let mut pitch = vec![0.0f32; 128];
        let mut gate = vec![0.0f32; 128];
        seq.process_block_with_span(128, tail_span, Some(&mut pitch), Some(&mut gate));
        collect_events(
            &mut |buf| seq.drain_midi_output_with_offsets(buf),
            offset,
            &mut events,
        );
        offset += 128;
    }
    assert_no_stuck(&events, "turing loop wrap");
}
