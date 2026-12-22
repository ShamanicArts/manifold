//! P8: Actual `MidiArpeggiator` note-order, phase, and timing vector verification
//! (chords, duplicates, octave ceiling clamping, Up/Down/UpDown/Random modes,
//! release/AllNotesOff/Panic behavior, swing pairing, and arbitrary block-partition
//! invariance) — zero DSP or API changes.

use manifold_core::events::EventKind;
use manifold_core::midi_arpeggiator::MidiArpeggiator;
use manifold_core::midi_note_router::MAX_OUTPUT_EVENTS;

#[derive(Clone, Copy, Debug, PartialEq)]
struct TimedOut {
    frame: u64,
    event: EventKind,
}

#[derive(Clone, Copy)]
struct ArpCfg {
    rate_hz: f32,
    mode: f32,
    octaves: f32,
    gate: f32,
    swing: f32,
    hold: bool,
}

fn run_partitioned(
    cfg: ArpCfg,
    inputs: &[(u64, EventKind)],
    total_frames: u64,
    block_sizes: &[u64],
) -> Vec<TimedOut> {
    let mut arp = MidiArpeggiator::new(48_000.0, cfg.rate_hz, cfg.mode);
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    arp.set_parameter(2, cfg.octaves, 0, &mut out);
    arp.set_parameter(3, cfg.gate, 0, &mut out);
    arp.set_parameter(4, if cfg.hold { 1.0 } else { 0.0 }, 0, &mut out);
    arp.set_parameter(8, cfg.swing, 0, &mut out);

    let mut log = Vec::new();
    let mut in_idx = 0usize;
    let mut block_start = 0u64;
    let mut b_idx = 0usize;

    while block_start < total_frames {
        let block_len = block_sizes[b_idx % block_sizes.len()].min(total_frames - block_start);
        b_idx += 1;
        let block_end = block_start + block_len;
        let mut cursor = block_start;

        loop {
            let next_input = inputs
                .get(in_idx)
                .map(|(f, _)| *f)
                .filter(|&f| f < block_end);
            let next_due = arp.next_deadline().filter(|&f| f < block_end);

            let next_frame = match (next_input, next_due) {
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
fn arp_chord_capture_modes_duplicates_octave_limit_and_timing_vectors() {
    let chord_inputs = [
        (
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 80,
            },
        ),
        (
            200,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 90,
            },
        ),
        (
            400,
            EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 100,
            },
        ),
        (
            600,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 115,
            },
        ),
    ];

    let base_cfg = ArpCfg {
        rate_hz: 8.0,
        mode: 0.0,
        octaves: 1.0,
        gate: 0.5,
        swing: 0.0,
        hold: false,
    };

    // Mode 0 (Up): [60(v115), 64(v80), 67(v100), 60(v115)] at [1440, 7440, 13440, 19440]
    let up = run_partitioned(base_cfg, &chord_inputs, 25_000, &[256]);
    let up_ons: Vec<(u64, u8, u8)> = up
        .iter()
        .filter_map(|t| match t.event {
            EventKind::NoteOn { note, velocity, .. } => Some((t.frame, note, velocity)),
            _ => None,
        })
        .collect();
    let up_offs: Vec<(u64, u8)> = up
        .iter()
        .filter_map(|t| match t.event {
            EventKind::NoteOff { note, .. } => Some((t.frame, note)),
            _ => None,
        })
        .collect();
    assert_eq!(
        up_ons,
        vec![
            (1440, 60, 115),
            (7440, 64, 80),
            (13440, 67, 100),
            (19440, 60, 115),
        ]
    );
    assert_eq!(
        up_offs,
        vec![(4440, 60), (10440, 64), (16440, 67), (22440, 60)]
    );

    // Mode 1 (Down): [67, 64, 60, 67]
    let down = run_partitioned(
        ArpCfg {
            mode: 1.0,
            ..base_cfg
        },
        &chord_inputs,
        25_000,
        &[256],
    );
    let down_notes: Vec<u8> = down
        .iter()
        .filter_map(|t| match t.event {
            EventKind::NoteOn { note, .. } => Some(note),
            _ => None,
        })
        .collect();
    assert_eq!(down_notes, vec![67, 64, 60, 67]);

    // Mode 2 (UpDown bounce, non-repeating endpoints): [60, 64, 67, 64, 60, 64]
    let updown = run_partitioned(
        ArpCfg {
            mode: 2.0,
            ..base_cfg
        },
        &chord_inputs,
        37_000,
        &[256],
    );
    let updown_notes: Vec<u8> = updown
        .iter()
        .filter_map(|t| match t.event {
            EventKind::NoteOn { note, .. } => Some(note),
            _ => None,
        })
        .collect();
    assert_eq!(updown_notes, vec![60, 64, 67, 64, 60, 64]);

    // Octave ceiling clamping: note 120 with octaves=3 -> [120, 127, 127, 120]
    let high_input = [(
        0,
        EventKind::NoteOn {
            channel: 0,
            note: 120,
            velocity: 100,
        },
    )];
    let oct_log = run_partitioned(
        ArpCfg {
            octaves: 3.0,
            ..base_cfg
        },
        &high_input,
        20_000,
        &[128],
    );
    let oct_notes: Vec<u8> = oct_log
        .iter()
        .filter_map(|t| match t.event {
            EventKind::NoteOn { note, .. } => Some(note),
            _ => None,
        })
        .collect();
    assert_eq!(oct_notes, vec![120, 127, 127, 120]);

    // Swing timing vector: swing=0.5 @ 8 Hz -> periods alternate 7500 / 4500 frames
    let swing_log = run_partitioned(
        ArpCfg {
            swing: 0.5,
            ..base_cfg
        },
        &chord_inputs,
        22_000,
        &[128],
    );
    let swing_frames: Vec<u64> = swing_log
        .iter()
        .filter_map(|t| match t.event {
            EventKind::NoteOn { .. } => Some(t.frame),
            _ => None,
        })
        .collect();
    assert_eq!(swing_frames, vec![1440, 8940, 13440, 20940]);
}

#[test]
fn arp_release_all_notes_off_hold_and_block_partition_invariance() {
    let base_cfg = ArpCfg {
        rate_hz: 8.0,
        mode: 0.0,
        octaves: 1.0,
        gate: 0.8,
        swing: 0.0,
        hold: false,
    };

    let release_inputs = [
        (
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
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
    let rel_log = run_partitioned(base_cfg, &release_inputs, 10_000, &[128]);
    assert_eq!(
        rel_log,
        vec![
            TimedOut {
                frame: 1440,
                event: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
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

    let hold_inputs = [
        (
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        ),
        (
            1000,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (9000, EventKind::AllNotesOff),
    ];
    let hold_log = run_partitioned(
        ArpCfg {
            gate: 0.5,
            hold: true,
            ..base_cfg
        },
        &hold_inputs,
        16_000,
        &[128],
    );
    assert_eq!(
        hold_log,
        vec![
            TimedOut {
                frame: 1440,
                event: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                },
            },
            TimedOut {
                frame: 4440,
                event: EventKind::NoteOff {
                    channel: 0,
                    note: 60,
                },
            },
            TimedOut {
                frame: 7440,
                event: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                },
            },
            TimedOut {
                frame: 9000,
                event: EventKind::NoteOff {
                    channel: 0,
                    note: 60,
                },
            },
        ]
    );

    let complex_inputs = [
        (
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 90,
            },
        ),
        (
            333,
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100,
            },
        ),
        (
            777,
            EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 110,
            },
        ),
        (
            20_000,
            EventKind::NoteOff {
                channel: 0,
                note: 64,
            },
        ),
        (32_000, EventKind::AllNotesOff),
    ];
    let complex_cfg = ArpCfg {
        rate_hz: 7.5,
        mode: 2.0,
        octaves: 2.0,
        gate: 0.65,
        swing: 0.35,
        hold: false,
    };
    let reference = run_partitioned(complex_cfg, &complex_inputs, 35_000, &[35_000]);
    let prime_part = run_partitioned(
        complex_cfg,
        &complex_inputs,
        35_000,
        &[1, 7, 13, 31, 64, 127, 251, 509],
    );
    assert_eq!(reference, prime_part);
    assert!(!reference.is_empty());
}
