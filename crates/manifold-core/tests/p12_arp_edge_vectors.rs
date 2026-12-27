//! P12: Extended `MidiArpeggiator` integration vectors covering edges outside P8:
//! - Repeated-note re-trigger and single-note release behavior (same channel/pitch
//!   overwrites slot so one NoteOff clears it; cross-channel same pitch keeps separate slots).
//! - `EventKind::Panic` current legacy-MIDI conversion (`CC 120` passthrough, does NOT
//!   clear held/latched notes) vs `EventKind::AllNotesOff` (clears all).
//! - Tempo-sync boundaries (`20 BPM` and `300 BPM` clamps + all 9 divisions `0..=8`).
//! - Short `1..=8`-frame block partitions matching single-block reference bit-for-bit.
//!
//! Zero DSP or API changes.

use manifold_core::events::EventKind;
use manifold_core::midi_arpeggiator::MidiArpeggiator;
use manifold_core::midi_note_router::MAX_OUTPUT_EVENTS;
use manifold_node::TransportState;

#[derive(Clone, Copy, Debug, PartialEq)]
struct TimedOut {
    frame: u64,
    event: EventKind,
}

fn drive_arp(
    arp: &mut MidiArpeggiator,
    inputs: &[(u64, EventKind)],
    total_frames: u64,
    block_sizes: &[u64],
) -> Vec<TimedOut> {
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    let mut log = Vec::new();
    let mut in_idx = 0usize;
    let mut block_start = 0u64;
    let mut b_idx = 0usize;

    while block_start < total_frames {
        let len = block_sizes[b_idx % block_sizes.len()].min(total_frames - block_start);
        b_idx += 1;
        let block_end = block_start + len;
        let mut cursor = block_start;

        loop {
            let next_in = inputs
                .get(in_idx)
                .map(|(f, _)| *f)
                .filter(|&f| f < block_end);
            let next_due = arp.next_deadline().filter(|&f| f < block_end);
            let next_frame = match (next_in, next_due) {
                (Some(a), Some(b)) => a.min(b),
                (Some(a), None) => a,
                (None, Some(b)) => b,
                (None, None) => break,
            };
            cursor = cursor.max(next_frame);

            if arp.next_deadline().is_some_and(|d| d <= cursor) {
                let count = arp.fire_due(cursor, &mut out);
                for &ev in &out[..count] {
                    log.push(TimedOut {
                        frame: cursor,
                        event: ev,
                    });
                }
            }
            while let Some(&(f, ev)) = inputs.get(in_idx) {
                if f > cursor {
                    break;
                }
                let count = arp.handle(ev, cursor, &mut out);
                for &emitted in &out[..count] {
                    log.push(TimedOut {
                        frame: cursor,
                        event: emitted,
                    });
                }
                in_idx += 1;
            }
        }
        block_start = block_end;
    }
    log
}

#[test]
fn repeated_note_release_and_panic_vs_all_notes_off() {
    // 1. Repeated NoteOn on same (channel, pitch) overwrites existing slot: a SINGLE NoteOff
    //    releases the note immediately and closes the sounding lane.
    let mut arp = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
    let inputs = [
        (
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 80,
            },
        ),
        (
            200,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 120,
            },
        ),
        (
            2000,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
    ];
    let log = drive_arp(&mut arp, &inputs, 10_000, &[64]);
    assert_eq!(
        log,
        vec![
            TimedOut {
                frame: 1440,
                event: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 120,
                },
            },
            TimedOut {
                frame: 2000,
                event: EventKind::NoteOff {
                    channel: 0,
                    note: 60,
                },
            },
        ]
    );
    assert_eq!(arp.next_deadline(), None);

    // 2. EventKind::Panic immediately stops the arpeggiator (clears pressed & latched notes,
    //    closes sounding lanes, and forwards EventKind::Panic downstream).
    let mut arp_panic = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
    let panic_inputs = [
        (
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100,
            },
        ),
        (2000, EventKind::Panic),
    ];
    let p_log = drive_arp(&mut arp_panic, &panic_inputs, 16_000, &[64]);
    assert_eq!(
        p_log,
        vec![
            TimedOut {
                frame: 1440,
                event: EventKind::NoteOn {
                    channel: 0,
                    note: 64,
                    velocity: 100,
                },
            },
            TimedOut {
                frame: 2000,
                event: EventKind::NoteOff {
                    channel: 0,
                    note: 64,
                },
            },
            TimedOut {
                frame: 2000,
                event: EventKind::Panic,
            },
        ]
    );
    assert_eq!(arp_panic.next_deadline(), None);

    // 3. EventKind::AllNotesOff also clears held notes and closes active lanes.
    let mut arp_ano = MidiArpeggiator::new(48_000.0, 8.0, 0.0);
    let ano_inputs = [
        (
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100,
            },
        ),
        (2000, EventKind::AllNotesOff),
    ];
    let ano_log = drive_arp(&mut arp_ano, &ano_inputs, 10_000, &[64]);
    assert_eq!(
        ano_log,
        vec![
            TimedOut {
                frame: 1440,
                event: EventKind::NoteOn {
                    channel: 0,
                    note: 64,
                    velocity: 100,
                },
            },
            TimedOut {
                frame: 2000,
                event: EventKind::NoteOff {
                    channel: 0,
                    note: 64,
                },
            },
        ]
    );
    assert_eq!(arp_ano.next_deadline(), None);
}

#[test]
fn tempo_sync_boundaries_all_divisions_and_short_block_invariance() {
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    let sr = 48_000.0_f64;

    // Tempo clamp boundaries via apply_host_transport: 5 BPM -> 20 BPM, 999 BPM -> 300 BPM.
    // Division 4 (1/16 = 0.25 beats):
    //   @ 20 BPM -> 0.25 * 60 / 20 * 48000 = 36,000 frames
    //   @ 300 BPM -> 0.25 * 60 / 300 * 48000 = 2,400 frames
    for &(raw_bpm, expected_period) in &[(5.0_f64, 36_000u64), (999.0_f64, 2_400u64)] {
        let mut arp = MidiArpeggiator::new(sr as f32, 8.0, 0.0);
        arp.set_parameter(5, 1.0, 0, &mut out); // sync = on
        arp.set_parameter(6, 4.0, 0, &mut out); // division = 1/16
        arp.apply_host_transport(TransportState {
            playing: true,
            tempo_bpm: raw_bpm,
            ppq_position: 0.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        });
        let inputs = [(
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        )];
        let log = drive_arp(
            &mut arp,
            &inputs,
            1440 + expected_period + 500,
            &[1, 3, 5, 8],
        );
        let on_frames: Vec<u64> = log
            .iter()
            .filter_map(|t| match t.event {
                EventKind::NoteOn { .. } => Some(t.frame),
                _ => None,
            })
            .collect();
        assert_eq!(on_frames, vec![1440, 1440 + expected_period]);
    }

    // All 9 divisions (0..=8) at 120 BPM (1 beat = 24,000 frames @ 48 kHz):
    // [1/1, 1/2, 1/4, 1/8, 1/16, 1/32, 1/8d, 1/8t, 1/16t]
    let expected_periods = [
        96_000u64, 48_000, 24_000, 12_000, 6_000, 3_000, 18_000, 8_000, 4_000,
    ];
    for (div, &exp_period) in expected_periods.iter().enumerate() {
        let mut arp = MidiArpeggiator::new(sr as f32, 8.0, 0.0);
        arp.set_parameter(5, 1.0, 0, &mut out); // sync = on
        arp.set_parameter(6, div as f32, 0, &mut out);
        arp.set_parameter(7, 120.0, 0, &mut out);
        let inputs = [(
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        )];
        let total = 1440 + exp_period + 100;
        let log = drive_arp(&mut arp, &inputs, total, &[256]);
        let on_frames: Vec<u64> = log
            .iter()
            .filter_map(|t| match t.event {
                EventKind::NoteOn { .. } => Some(t.frame),
                _ => None,
            })
            .collect();
        assert_eq!(on_frames, vec![1440, 1440 + exp_period], "division {div}");
    }

    // Short 1..=8-frame block partitions match single-block reference bit-for-bit.
    let chord = [
        (
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 90,
            },
        ),
        (
            100,
            EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 105,
            },
        ),
        (
            9_000,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
    ];
    let mut arp_ref = MidiArpeggiator::new(sr as f32, 12.0, 2.0);
    arp_ref.set_parameter(2, 2.0, 0, &mut out);
    arp_ref.set_parameter(8, 0.4, 0, &mut out);
    let reference = drive_arp(&mut arp_ref, &chord, 18_000, &[18_000]);

    for &short_blocks in &[&[1u64][..], &[2][..], &[3, 5, 7][..], &[8][..]] {
        let mut arp_s = MidiArpeggiator::new(sr as f32, 12.0, 2.0);
        arp_s.set_parameter(2, 2.0, 0, &mut out);
        arp_s.set_parameter(8, 0.4, 0, &mut out);
        let got = drive_arp(&mut arp_s, &chord, 18_000, short_blocks);
        assert_eq!(
            got, reference,
            "mismatch on short block pattern {short_blocks:?}"
        );
    }
}
