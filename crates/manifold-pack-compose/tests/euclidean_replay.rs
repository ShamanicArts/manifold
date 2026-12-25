use manifold_node::{EventKind, TempoMap, TransportState};
use manifold_pack_compose::euclidean_seq::{
    EuclideanSeq, PARAM_GATE, PARAM_PLAY, PARAM_PROBABILITY, PARAM_PULSES, PARAM_SEED, PARAM_STEPS,
};

const SR: f64 = 48_000.0;
const STEP: usize = 6000; // 120 BPM, 1/16

fn sequence(seed: u16) -> EuclideanSeq {
    let mut seq = EuclideanSeq::new(SR as f32);
    for (id, value) in [
        (PARAM_STEPS, 8.0),
        (PARAM_PULSES, 8.0),
        (PARAM_PROBABILITY, 0.5),
        (PARAM_GATE, 0.5),
        (PARAM_SEED, f32::from(seed)),
    ] {
        assert!(seq.set_parameter(id, value));
    }
    seq
}

// Compare actual sample addresses and ensure gate, velocity and MIDI agree.
fn attacks(seq: &mut EuclideanSeq, start: usize, stop: usize, partition: &[usize]) -> Vec<usize> {
    let map = TempoMap::constant(120.0, 4, 4).unwrap();
    let mut at = STEP * start;
    let mut hits = Vec::new();
    let mut gate = [0.0; 512];
    let mut velocity = [0.0; 512];
    let mut out = [(0, EventKind::AllNotesOff); 16];
    let mut sounding = false;
    for &frames in partition.iter().cycle() {
        let n = frames.min(STEP * stop - at);
        if n == 0 {
            break;
        }
        let span = map.span_for_block(at as u64, n, SR, None);
        seq.process_block_with_span(n, span, Some(&mut gate[..n]), Some(&mut velocity[..n]));
        let count = seq.drain_midi_output_with_offsets(&mut out);
        let mut events = out[..count].iter().peekable();
        for i in 0..n {
            if let Some(&&(offset, event)) = events.peek()
                && offset == i
            {
                sounding = matches!(event, EventKind::NoteOn { .. });
                if sounding {
                    assert_eq!((at + i) % STEP, 0);
                    hits.push(at + i);
                } else {
                    assert_eq!(Some(&(at + i - STEP / 2)), hits.last());
                }
                events.next();
            }
            assert_eq!(gate[i] > 0.0, sounding);
            assert_eq!(velocity[i] > 0.0, sounding);
        }
        assert!(events.next().is_none());
        at += n;
    }
    assert!(!sounding);
    hits
}

#[test]
fn fresh_and_reset_streams_match_across_block_boundaries() {
    for seed in [0, 1, 65_535] {
        let mut seq = sequence(seed);
        let expected = attacks(&mut seq, 0, 64, &[128]);
        if seed == 0 {
            assert_eq!(expected.len(), 31);
        }
        assert!(!expected.is_empty() && expected.len() < 64);
        seq.reset();
        assert_eq!(attacks(&mut seq, 0, 64, &[113]), expected);
        seq.reset();
        assert_eq!(attacks(&mut seq, 0, 64, &[1, 17, 512, 63]), expected);
    }
}

#[test]
fn positive_seed_keys_chance_to_grid_even_after_skips_and_rewinds() {
    let mut seq = sequence(2026);
    let expected = attacks(&mut seq, 0, 64, &[128]);
    let tail: Vec<_> = expected
        .iter()
        .copied()
        .filter(|t| *t >= STEP * 32)
        .collect();
    assert_eq!(attacks(&mut seq, 32, 64, &[113]), tail);
    let mut edited = sequence(2026);
    edited.set_parameter(PARAM_PULSES, 0.0);
    assert!(attacks(&mut edited, 0, 32, &[128]).is_empty());
    edited.set_parameter(PARAM_PULSES, 8.0);
    assert_eq!(attacks(&mut edited, 32, 64, &[113]), tail);
    assert_ne!(attacks(&mut sequence(2027), 0, 64, &[128]), expected);
    for (probability, count) in [(0.0, 0), (1.0, 8)] {
        seq.set_parameter(PARAM_PROBABILITY, probability);
        assert_eq!(attacks(&mut seq, 0, 8, &[257]).len(), count);
    }
}

#[test]
fn reset_discards_stale_events_but_play_stop_emits_a_release() {
    let mut seq = sequence(4);
    let mut out = [(0, EventKind::AllNotesOff); 16];
    seq.set_parameter(PARAM_PROBABILITY, 1.0);
    seq.process_block(32, TransportState::inactive(), None, None);
    seq.reset();
    assert_eq!(seq.drain_midi_output_with_offsets(&mut out), 0);
    assert_eq!(seq.target_parameter(PARAM_SEED), Some(4.0));
    seq.process_block(32, TransportState::inactive(), None, None);
    seq.set_parameter(PARAM_PLAY, 0.0);
    seq.process_block(32, TransportState::inactive(), None, None);
    assert_eq!(seq.drain_midi_output(&mut out), 2);
    assert!(matches!(out[0].1, EventKind::NoteOn { note: 60, .. }));
    assert!(matches!(out[1].1, EventKind::NoteOff { note: 60, .. }));
}

#[test]
fn reset_after_partial_drain_releases_only_the_delivered_note() {
    let mut seq = sequence(0);
    seq.set_parameter(PARAM_PROBABILITY, 1.0);
    seq.process_block(32, TransportState::inactive(), None, None);
    seq.set_parameter(PARAM_PLAY, 0.0);
    seq.process_block(32, TransportState::inactive(), None, None);
    let mut out = [(0, EventKind::AllNotesOff); 4];
    assert_eq!(seq.drain_midi_output(&mut out[..1]), 1);
    assert!(matches!(out[0].1, EventKind::NoteOn { note: 60, .. }));
    seq.reset();
    assert_eq!(seq.drain_midi_output_with_offsets(&mut out), 1);
    assert!(matches!(out[0], (0, EventKind::NoteOff { note: 60, .. })));
    seq.reset();
    assert_eq!(seq.drain_midi_output(&mut out), 0);
}
