//! P50a: Existing `StepSequencer` (`manifold-pack-compose`) musical A/B variation example
//! preserving downbeat (`step 0`) and 4/4 meter with deterministic recall.
//!
//! Uses existing `StepSequencer` (`CMD_SET_STEPS`, `process_block`, `drain_midi_output`,
//! `reset`, host `TransportState` PPQ sync) with zero production changes.

use manifold_node::{EventKind, TransportState};
use manifold_pack_compose::step_sequencer::{
    CMD_SET_STEPS, PARAM_DIVISION, PARAM_LENGTH, PARAM_TEMPO, StepSequencer,
};

/// Build a 16-step (one 4/4 bar of 16th notes) `CMD_SET_STEPS` payload:
/// `[note, velocity (0 = rest), gate, probability, ratchet]` per step.
fn encode_16_steps(steps: &[(u8, u8, f32, bool); 16]) -> Vec<f32> {
    let mut args = Vec::with_capacity(16 * 5);
    for &(note, vel, gate, active) in steps {
        args.push(note as f32);
        args.push(if active { vel as f32 } else { 0.0 });
        args.push(gate);
        args.push(1.0); // deterministic probability = 1.0
        args.push(1.0); // 1x ratchet
    }
    args
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SeqNoteOn {
    bar_tick: usize,
    note: u8,
    velocity: u8,
}

fn render_two_bars_16th(
    pattern_a: &[f32],
    pattern_b: &[f32],
    bpm: f64,
) -> (Vec<SeqNoteOn>, Vec<SeqNoteOn>) {
    const SR: f32 = 48_000.0;
    const BLOCK: usize = 64;
    let mut seq = StepSequencer::new(SR);
    assert!(seq.set_parameter(PARAM_LENGTH, 16.0));
    assert!(seq.set_parameter(PARAM_DIVISION, 3.0)); // 1/16 note = 0.25 beat (let's verify actual division!)
    assert!(seq.set_parameter(PARAM_TEMPO, bpm as f32));

    let run_one_bar =
        |seq: &mut StepSequencer, args: &[f32], bar_offset_beats: f64| -> Vec<SeqNoteOn> {
            assert!(seq.apply_command(CMD_SET_STEPS, args));
            let mut events = Vec::new();
            let mut midi_buf = [(0usize, EventKind::AllNotesOff); 16];
            let frames_per_beat = (SR as f64) * 60.0 / bpm;
            let bar_frames = (frames_per_beat * 4.0).round() as usize;
            let mut cursor = 0usize;
            while cursor < bar_frames {
                let n = BLOCK.min(bar_frames - cursor);
                let ppq = bar_offset_beats + (cursor as f64 / frames_per_beat);
                let transport = TransportState {
                    valid: true,
                    playing: true,
                    tempo_bpm: bpm,
                    ppq_position: ppq,
                    bar_start_ppq: bar_offset_beats,
                    time_sig_num: 4,
                    time_sig_den: 4,
                };
                seq.process_block(n, transport, None, None);
                let count = seq.drain_midi_output(&mut midi_buf);
                for &(_, ev) in &midi_buf[..count] {
                    if let EventKind::NoteOn { note, velocity, .. } = ev {
                        let step_in_bar = (((ppq - bar_offset_beats) / 0.25).floor() as usize) % 16;
                        events.push(SeqNoteOn {
                            bar_tick: step_in_bar,
                            note,
                            velocity,
                        });
                    }
                }
                cursor += n;
            }
            events
        };

    // Bar 0 = Pattern A, Bar 1 = Pattern B.
    let bar_a = run_one_bar(&mut seq, pattern_a, 0.0);
    let bar_b = run_one_bar(&mut seq, pattern_b, 4.0);
    (bar_a, bar_b)
}

#[test]
fn p50a_step_sequencer_musical_ab_variation_preserves_downbeat_meter_and_recall() {
    // D-minor 4/4 16th-note groove (16 steps = 4 beats):
    // - Pattern A: anchored downbeat on step 0 (D3=50, accent vel=118), beats 1..2 shared motif,
    //   calm resolution on beats 3..4.
    // - Pattern B: IDENTICAL downbeat (step 0: D3=50, vel=118) and shared beats 1..2 anchor
    //   (steps 0..7), musically related octave/fifth turnaround fill on beats 3..4 (steps 8..15).
    let pattern_a_steps: [(u8, u8, f32, bool); 16] = [
        (50, 118, 0.60, true), // Beat 1.1 DOWNBEAT (D3)
        (50, 80, 0.40, false), // rest
        (57, 94, 0.50, true),  // Beat 1.3 (A3)
        (53, 86, 0.45, true),  // Beat 1.4 (F3)
        (50, 108, 0.55, true), // Beat 2.1 (D3)
        (50, 80, 0.40, false), // rest
        (60, 96, 0.50, true),  // Beat 2.3 (C4)
        (57, 88, 0.45, true),  // Beat 2.4 (A3)
        (53, 104, 0.55, true), // Beat 3.1 (F3)
        (50, 80, 0.40, false), // rest
        (57, 92, 0.50, true),  // Beat 3.3 (A3)
        (50, 80, 0.40, false), // rest
        (55, 102, 0.55, true), // Beat 4.1 (G3)
        (50, 80, 0.40, false), // rest
        (53, 90, 0.45, true),  // Beat 4.3 (F3)
        (50, 80, 0.40, false), // rest
    ];
    let mut pattern_b_steps = pattern_a_steps;
    // Variation B keeps steps 0..8 identical (preserving downbeat & half-bar motif)
    // and introduces an upward syncopated fill on steps 8..16:
    pattern_b_steps[8] = (53, 108, 0.55, true); // Beat 3.1 (F3)
    pattern_b_steps[10] = (62, 104, 0.50, true); // Beat 3.3 (D4 octave leap!)
    pattern_b_steps[11] = (60, 92, 0.45, true); // Beat 3.4 (C4 syncopation!)
    pattern_b_steps[12] = (57, 110, 0.55, true); // Beat 4.1 (A3)
    pattern_b_steps[14] = (60, 98, 0.45, true); // Beat 4.3 (C4)
    pattern_b_steps[15] = (62, 106, 0.40, true); // Beat 4.4 (D4 pickup into next bar's downbeat!)

    let args_a = encode_16_steps(&pattern_a_steps);
    let args_b = encode_16_steps(&pattern_b_steps);

    // Run twice to prove 100% deterministic recall of both A and B!
    let (run1_a, run1_b) = render_two_bars_16th(&args_a, &args_b, 120.0);
    let (run2_a, run2_b) = render_two_bars_16th(&args_a, &args_b, 120.0);
    assert_eq!(run1_a, run2_a, "Pattern A recall must be exact");
    assert_eq!(run1_b, run2_b, "Pattern B recall must be exact");

    // Verify exact downbeat preservation (step 0 = D3=50, vel=118) and shared first half-bar (steps 0..8):
    assert!(!run1_a.is_empty() && !run1_b.is_empty());
    assert_eq!(
        run1_a[0],
        SeqNoteOn {
            bar_tick: 0,
            note: 50,
            velocity: 118
        }
    );
    assert_eq!(
        run1_b[0],
        SeqNoteOn {
            bar_tick: 0,
            note: 50,
            velocity: 118
        }
    );
    let first_half_a: Vec<&SeqNoteOn> = run1_a.iter().filter(|e| e.bar_tick < 8).collect();
    let first_half_b: Vec<&SeqNoteOn> = run1_b.iter().filter(|e| e.bar_tick < 8).collect();
    assert_eq!(
        first_half_a, first_half_b,
        "A and B variations must preserve the shared first half-bar groove identically"
    );

    // Verify second half-bar diverges musically (Pattern B carries the extra D4/C4 turnaround fill):
    let second_half_a: Vec<&SeqNoteOn> = run1_a.iter().filter(|e| e.bar_tick >= 8).collect();
    let second_half_b: Vec<&SeqNoteOn> = run1_b.iter().filter(|e| e.bar_tick >= 8).collect();
    assert_ne!(second_half_a, second_half_b);
    assert!(second_half_b.len() > second_half_a.len());
    assert!(
        second_half_b
            .iter()
            .any(|e| e.note == 62 && e.bar_tick == 15)
    );
}
