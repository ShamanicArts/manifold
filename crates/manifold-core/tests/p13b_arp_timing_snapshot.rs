//! P13b: Compare `MidiArpeggiator::timing_snapshot` directly against actual emitted
//! `NoteOn` / `NoteOff` boundaries across P8/P12 scenarios, `capture_pending`, Random
//! mode unavailability, `Panic` vs `AllNotesOff` vs `reset()`, live host tempo changes,
//! and short/prime block partitions.

use manifold_core::events::EventKind;
use manifold_core::midi_arpeggiator::MidiArpeggiator;
use manifold_core::midi_note_router::MAX_OUTPUT_EVENTS;
use manifold_node::TransportState;

#[test]
fn timing_snapshot_matches_actual_note_and_gate_boundaries_across_modes_and_reset() {
    let mut arp = MidiArpeggiator::new(48_000.0, 8.0, 0.0); // 6000 frames/step
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    arp.set_parameter(3, 0.5, 0, &mut out); // gate = 0.5 -> 3000 frames

    // Idle state: everything None / 0
    let idle = arp.timing_snapshot(0);
    assert_eq!(idle.active_sequence_len, 0);
    assert_eq!(idle.next_step_index, None);
    assert_eq!(idle.direction, None);
    assert!(!idle.capture_pending);
    assert_eq!(idle.active_lane_count, 0);
    assert_eq!(idle.next_step_frame, None);
    assert_eq!(idle.next_gate_close_frame, None);
    assert_eq!(idle.next_deadline_frame, None);
    assert_eq!(idle.step_phase, None);

    // Feed C4 + E4 + G4 inside 30 ms capture window (1440 frames @ 48 kHz)
    arp.handle(
        EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 90,
        },
        0,
        &mut out,
    );
    arp.handle(
        EventKind::NoteOn {
            channel: 0,
            note: 64,
            velocity: 100,
        },
        200,
        &mut out,
    );
    arp.handle(
        EventKind::NoteOn {
            channel: 0,
            note: 67,
            velocity: 110,
        },
        400,
        &mut out,
    );

    // During capture_pending: step_phase MUST be None, next_step_frame == 1440
    let cap = arp.timing_snapshot(500);
    assert_eq!(cap.active_sequence_len, 3);
    assert_eq!(cap.next_step_index, Some(0));
    assert_eq!(cap.direction, Some(1));
    assert!(cap.capture_pending);
    assert_eq!(cap.next_step_frame, Some(1440));
    assert_eq!(cap.next_gate_close_frame, None);
    assert_eq!(cap.next_deadline_frame, Some(1440));
    assert_eq!(cap.frames_until_next_step, Some(940));
    assert_eq!(cap.step_phase, None);

    // Fire step 0 at exact predicted frame 1440 -> NoteOn(60), gate closes at 4440, next step at 7440
    let c0 = arp.fire_due(cap.next_step_frame.unwrap(), &mut out);
    assert_eq!(c0, 1);
    assert_eq!(
        out[0],
        EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 90
        }
    );

    // Halfway through step 0 (frame 1440 + 3000 = 4440 -> phase = 0.5, gate close == 4440!)
    let mid = arp.timing_snapshot(4440);
    assert!(!mid.capture_pending);
    assert_eq!(mid.next_step_index, Some(1));
    assert_eq!(mid.active_lane_count, 1);
    assert_eq!(mid.next_gate_close_frame, Some(4440));
    assert_eq!(mid.next_step_frame, Some(7440));
    assert_eq!(mid.next_deadline_frame, Some(4440));
    assert_eq!(mid.frames_until_next_step, Some(3000));
    assert!((mid.step_phase.unwrap() - 0.5).abs() < 1e-5);

    // Gate fires at exact predicted next_gate_close_frame (4440)
    let cg = arp.fire_due(mid.next_gate_close_frame.unwrap(), &mut out);
    assert_eq!(cg, 1);
    assert_eq!(
        out[0],
        EventKind::NoteOff {
            channel: 0,
            note: 60
        }
    );

    let post_gate = arp.timing_snapshot(4440);
    assert_eq!(post_gate.active_lane_count, 0);
    assert_eq!(post_gate.next_gate_close_frame, None);
    assert_eq!(post_gate.next_step_frame, Some(7440));
    assert_eq!(post_gate.next_deadline_frame, Some(7440));

    // Fire step 1 at predicted frame 7440 -> NoteOn(64)
    let c1 = arp.fire_due(post_gate.next_step_frame.unwrap(), &mut out);
    assert_eq!(c1, 1);
    assert_eq!(
        out[0],
        EventKind::NoteOn {
            channel: 0,
            note: 64,
            velocity: 100
        }
    );

    // Panic immediately closes sounding lanes, clears pressed/latched state, and forwards Panic
    let cp = arp.handle(EventKind::Panic, 8000, &mut out);
    assert_eq!(cp, 2);
    assert_eq!(
        out[0],
        EventKind::NoteOff {
            channel: 0,
            note: 64
        }
    );
    assert_eq!(out[1], EventKind::Panic);
    let after_panic = arp.timing_snapshot(8000);
    assert_eq!(after_panic.active_sequence_len, 0);
    assert_eq!(after_panic.next_step_frame, None);
    assert_eq!(after_panic.active_lane_count, 0);
    assert_eq!(after_panic.step_phase, None);

    // Reset clears everything cleanly on a running arp
    arp.handle(
        EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        },
        8100,
        &mut out,
    );
    assert_eq!(arp.timing_snapshot(8100).active_sequence_len, 1);
    arp.reset();
    let after_reset = arp.timing_snapshot(8100);
    assert_eq!(after_reset.active_sequence_len, 0);
    assert_eq!(after_reset.next_step_frame, None);
    assert_eq!(after_reset.active_lane_count, 0);
    assert_eq!(after_reset.step_phase, None);

    // Random mode (mode = 3): next_step_index & direction are explicitly None while stepping
    let mut rand_arp = MidiArpeggiator::new(48_000.0, 8.0, 3.0);
    rand_arp.handle(
        EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 90,
        },
        0,
        &mut out,
    );
    rand_arp.handle(
        EventKind::NoteOn {
            channel: 0,
            note: 67,
            velocity: 90,
        },
        0,
        &mut out,
    );
    let rs = rand_arp.timing_snapshot(1440);
    assert_eq!(rs.active_sequence_len, 2);
    assert_eq!(rs.next_step_index, None);
    assert_eq!(rs.direction, None);
    assert_eq!(rs.next_step_frame, Some(1440));
}

#[test]
fn timing_snapshot_tracks_host_tempo_change_and_partition_invariance() {
    let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
    let mut arp = MidiArpeggiator::new(48_000.0, 8.0, 2.0); // UpDown
    arp.set_parameter(5, 1.0, 0, &mut out); // sync = true
    arp.set_parameter(6, 4.0, 0, &mut out); // 1/16 = 0.25 beats
    arp.apply_host_transport(TransportState {
        playing: true,
        tempo_bpm: 120.0, // 1/16 = 6000 frames
        ppq_position: 0.0,
        bar_start_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
        valid: true,
    });
    arp.handle(
        EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        },
        0,
        &mut out,
    );
    arp.handle(
        EventKind::NoteOn {
            channel: 0,
            note: 67,
            velocity: 100,
        },
        0,
        &mut out,
    );

    // Fire step 0 at 1440 -> next_step scheduled at 1440 + 6000 = 7440
    assert_eq!(arp.fire_due(1440, &mut out), 1);
    let snap_120 = arp.timing_snapshot(2940); // 1500/6000 = 0.25
    assert!((snap_120.upcoming_step_period_frames - 6000.0).abs() < 1e-6);
    assert!((snap_120.step_phase.unwrap() - 0.25).abs() < 1e-5);

    // Abrupt host tempo jump 120 -> 240 BPM shrinks upcoming_step_period_frames to 3000;
    // remaining = 7440 - 2940 = 4500 > 3000, so step_phase honestly reports None (not clamped garbage)!
    arp.apply_host_transport(TransportState {
        playing: true,
        tempo_bpm: 240.0,
        ppq_position: 0.0,
        bar_start_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
        valid: true,
    });
    let snap_240 = arp.timing_snapshot(2940);
    assert!((snap_240.upcoming_step_period_frames - 3000.0).abs() < 1e-6);
    assert_eq!(snap_240.next_step_frame, Some(7440));
    assert_eq!(snap_240.step_phase, None);

    // Gate closes at 1440 + round(6000 * 0.6) = 5040, then next step fires at exact 7440
    // and schedules 7440 + 3000 = 10440
    assert_eq!(arp.fire_due(5040, &mut out), 1);
    assert_eq!(
        out[0],
        EventKind::NoteOff {
            channel: 0,
            note: 60
        }
    );
    assert_eq!(arp.fire_due(7440, &mut out), 1);
    assert_eq!(
        out[0],
        EventKind::NoteOn {
            channel: 0,
            note: 67,
            velocity: 100
        }
    );
    let snap_after = arp.timing_snapshot(8940);
    assert_eq!(snap_after.next_step_frame, Some(10440));
    assert!((snap_after.step_phase.unwrap() - 0.5).abs() < 1e-5);

    // Partition invariance: snapshots sampled at the same absolute frame match across
    // single-block vs prime/short blocks.
    let run_snapshot_at = |blocks: &[u64], probe_frame: u64| {
        let mut a = MidiArpeggiator::new(48_000.0, 9.0, 2.0);
        let mut buf = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        a.set_parameter(2, 2.0, 0, &mut buf);
        a.set_parameter(8, 0.3, 0, &mut buf);
        let mut start = 0u64;
        let mut bi = 0usize;
        let mut sent = false;
        while start < probe_frame {
            let len = blocks[bi % blocks.len()].min(probe_frame - start);
            bi += 1;
            let end = start + len;
            let mut cur = start;
            if !sent && cur == 0 {
                a.handle(
                    EventKind::NoteOn {
                        channel: 0,
                        note: 60,
                        velocity: 90,
                    },
                    0,
                    &mut buf,
                );
                a.handle(
                    EventKind::NoteOn {
                        channel: 0,
                        note: 64,
                        velocity: 95,
                    },
                    0,
                    &mut buf,
                );
                sent = true;
            }
            while let Some(due) = a.next_deadline().filter(|&d| d < end) {
                cur = cur.max(due);
                a.fire_due(cur, &mut buf);
            }
            start = end;
        }
        a.timing_snapshot(probe_frame)
    };
    let s_ref = run_snapshot_at(&[15_000], 15_000);
    let s_short = run_snapshot_at(&[1, 3, 7, 13, 64, 127], 15_000);
    assert_eq!(s_ref, s_short);
    assert!(s_ref.step_phase.is_some());
}
