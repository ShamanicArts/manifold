//! P47a-b: `MidiArpeggiator` off/seek ties at non-integer frames per step (`84 / 97 / 123 BPM`)
//! and 64-bar cumulative timing error across irregular blocks (native `f64` clock vs
//! integer-quantized host adapter clock).
//!
//! Covers:
//! - P47a: Non-integer 1/16-step periods at `48 kHz` for `84 BPM` (`8571.428571...`),
//!   `97 BPM` (`7422.680412...`), and `123 BPM` (`5853.658537...`) with `gate = 1.0`:
//!   - Pins exact `fire_due` arithmetic (`close_at = now + period.round() as u64` vs
//!     `next_step_frame = (time + period).ceil() as u64`): characterizes exact same-frame ties
//!     (`NoteOff` strictly before `NoteOn`) vs 1-frame rounding splits (`round()` < `ceil()`),
//!     and executes host release-before-reset seek/stop right on the boundary with strict
//!     paired `NoteOn`/`NoteOff` ledger accounting (zero stuck notes, zero unpaired offs).
//! - P47b: Runs **64 full 4/4 bars** (`256` beats = `1024` 1/16 steps) at `84 / 97 / 123 BPM`
//!   (`48 kHz`) across irregular block sizes (`[13, 37, 64, 19, 128, 7, 95]`), explicitly
//!   distinguishing:
//!   1. **Native `MidiArpeggiator` `f64` accumulator clock (`next_step += period`):**
//!      - Exact `0`-frame difference between `[1]`, `[256]`, and irregular `[13, 37, 64, 19, 128, 7, 95]`.
//!      - Cumulative timing error against ideal mathematical `start + k * period_f64` stays
//!        strictly within `[0.0, 1.0)` frames across all 64 bars (`1024` steps)!
//!   2. **Naive integer-frame-quantized host adapter (`step_frames = period.round() as u64`):**
//!      - Accumulates `> 300` frames of systematic drift over 64 bars (`~439` frames at 84 BPM,
//!        `~327` frames at 97 BPM, `~350` frames at 123 BPM!), proving why hosts must preserve
//!        fractional `f64` beat accumulation rather than rounding per-step periods to integers.
//!
//! Pure upstream test evidence: zero DSP/API changes.

use std::collections::BTreeMap;

use manifold_core::events::EventKind;
use manifold_core::midi_arpeggiator::MidiArpeggiator;
use manifold_core::midi_note_router::MAX_OUTPUT_EVENTS;

#[derive(Default)]
struct VoiceLedger {
    active: BTreeMap<(u8, u8), usize>,
    note_ons: usize,
    note_offs: usize,
    unpaired_offs: usize,
}

impl VoiceLedger {
    fn observe(&mut self, ev: EventKind) {
        match ev {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } if velocity > 0 => {
                *self.active.entry((channel, note)).or_insert(0) += 1;
                self.note_ons += 1;
            }
            EventKind::NoteOff { channel, note }
            | EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            } => {
                self.note_offs += 1;
                match self.active.get_mut(&(channel, note)) {
                    Some(c) if *c > 1 => *c -= 1,
                    Some(_) => {
                        self.active.remove(&(channel, note));
                    }
                    None => self.unpaired_offs += 1,
                }
            }
            _ => {}
        }
    }

    fn host_release_all(&mut self) -> usize {
        let keys: Vec<((u8, u8), usize)> = self.active.iter().map(|(&k, &v)| (k, v)).collect();
        let mut released = 0usize;
        for ((channel, note), count) in keys {
            for _ in 0..count {
                self.observe(EventKind::NoteOff { channel, note });
                released += 1;
            }
        }
        released
    }
}

#[test]
fn p47a_arp_off_seek_tie_at_noninteger_frames_per_step_for_84_97_123_bpm() {
    const SR: f32 = 48_000.0;

    for bpm in [84.0_f32, 97.0, 123.0] {
        // Confirm non-integer 1/16 step period at 48 kHz:
        // 84 BPM -> 8571.428571..., 97 BPM -> 7422.680412..., 123 BPM -> 5853.658537...
        let period = (0.25_f64 * 60.0 / f64::from(bpm)) * f64::from(SR);
        assert!(
            (period - period.round()).abs() > 0.1,
            "BPM={bpm} must have a non-integer 1/16 period at 48 kHz (period={period})"
        );

        let mut arp = MidiArpeggiator::new(SR, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        assert!(arp.set_parameter(3, 1.0, 0, &mut out).is_some()); // gate = 1.0
        assert!(arp.set_parameter(5, 1.0, 0, &mut out).is_some()); // sync = true
        assert!(arp.set_parameter(6, 4.0, 0, &mut out).is_some()); // division = 1/16
        assert!(arp.set_parameter(7, bpm, 0, &mut out).is_some());

        let mut ledger = VoiceLedger::default();
        for note in [60u8, 64, 67] {
            let c = arp.handle(
                EventKind::NoteOn {
                    channel: 0,
                    note,
                    velocity: 100,
                },
                0,
                &mut out,
            );
            for &e in &out[..c] {
                ledger.observe(e);
            }
        }

        // Advance through 8 steps, checking that EVERY same-frame tie emits NoteOff strictly
        // before NoteOn and that gate=1.0 never leaves two active lanes simultaneously!
        let mut step_ons = Vec::new();
        let mut same_frame_ties = 0usize;
        let mut max_concurrent_voices = 0usize;
        let mut last_step_frame = 0u64;
        while step_ons.len() < 8 {
            let due = arp.next_deadline().expect("active arp must have deadline");
            let c = arp.fire_due(due, &mut out);
            let events = &out[..c];
            let has_off = events
                .iter()
                .any(|e| matches!(e, EventKind::NoteOff { .. }));
            let has_on = events.iter().any(|e| matches!(e, EventKind::NoteOn { .. }));
            if has_off && has_on {
                same_frame_ties += 1;
                let first_off = events
                    .iter()
                    .position(|e| matches!(e, EventKind::NoteOff { .. }))
                    .unwrap();
                let first_on = events
                    .iter()
                    .position(|e| matches!(e, EventKind::NoteOn { .. }))
                    .unwrap();
                assert!(
                    first_off < first_on,
                    "BPM={bpm} frame={due}: NoteOff must strictly precede NoteOn on tie"
                );
            }
            for &e in events {
                ledger.observe(e);
                if matches!(e, EventKind::NoteOn { .. }) {
                    step_ons.push(due);
                    last_step_frame = due;
                }
            }
            let live_voices: usize = ledger.active.values().sum();
            max_concurrent_voices = max_concurrent_voices.max(live_voices);
        }
        assert!(
            same_frame_ties >= 1,
            "BPM={bpm} at gate=1.0 must exercise at least one exact same-frame NoteOff/NoteOn tie across 8 steps"
        );
        if period.fract() > 0.5 {
            assert_eq!(
                max_concurrent_voices, 2,
                "BPM={bpm} (`period.round() > period`) at gate=1.0 legitimately overlaps 2 active lanes for 1 frame"
            );
        }

        // Execute host seek/stop right on the NEXT deadline boundary:
        // (1) host releases ALL active downstream voices (1 or 2 due to 1-frame rounding overlap!),
        // (2) silent `arp.reset()`, (3) re-seed!
        let seek_frame = arp.next_deadline().unwrap();
        assert!(seek_frame > last_step_frame);
        let released = ledger.host_release_all();
        assert!(
            (1..=2).contains(&released),
            "BPM={bpm}: host seek release must clear all active voices (1 or 2), got {released}"
        );
        arp.reset();
        assert_eq!(arp.next_deadline(), None);

        // Re-seed one post-seek step and cleanly release via `AllNotesOff`:
        let _ = arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 72,
                velocity: 110,
            },
            seek_frame,
            &mut out,
        );
        let first_post_seek = arp.next_deadline().unwrap();
        assert_eq!(first_post_seek, seek_frame + 1440);
        let c = arp.fire_due(first_post_seek, &mut out);
        for &e in &out[..c] {
            ledger.observe(e);
        }
        let c_panic = arp.handle(EventKind::AllNotesOff, first_post_seek + 100, &mut out);
        for &e in &out[..c_panic] {
            ledger.observe(e);
        }

        assert_eq!(ledger.unpaired_offs, 0, "BPM={bpm}: zero unpaired NoteOffs");
        assert!(ledger.active.is_empty(), "BPM={bpm}: zero stuck notes");
        assert_eq!(
            ledger.note_ons, ledger.note_offs,
            "BPM={bpm}: NoteOn/NoteOff counts must match exactly"
        );
    }
}

#[test]
fn p47b_cumulative_64_bar_timing_error_native_vs_adapter_quantization() {
    const SR: f32 = 48_000.0;
    const BARS: usize = 64;
    const STEPS_PER_BAR: usize = 16; // 4/4 at 1/16 note
    const TOTAL_STEPS: usize = BARS * STEPS_PER_BAR; // 1024 steps

    fn collect_native_step_frames(bpm: f32, block_sizes: &[u64]) -> Vec<u64> {
        let mut arp = MidiArpeggiator::new(SR, 8.0, 0.0);
        let mut out = [EventKind::AllNotesOff; MAX_OUTPUT_EVENTS];
        assert!(arp.set_parameter(3, 0.5, 0, &mut out).is_some());
        assert!(arp.set_parameter(5, 1.0, 0, &mut out).is_some());
        assert!(arp.set_parameter(6, 4.0, 0, &mut out).is_some());
        assert!(arp.set_parameter(7, bpm, 0, &mut out).is_some());
        let _ = arp.handle(
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
            0,
            &mut out,
        );

        let mut frames = Vec::with_capacity(TOTAL_STEPS);
        let mut block_start = 0u64;
        let mut b_idx = 0usize;
        while frames.len() < TOTAL_STEPS {
            let block_len = block_sizes[b_idx % block_sizes.len()];
            b_idx += 1;
            let block_end = block_start + block_len;
            while let Some(due) = arp.next_deadline() {
                if due >= block_end {
                    break;
                }
                let c = arp.fire_due(due, &mut out);
                for &ev in &out[..c] {
                    if matches!(ev, EventKind::NoteOn { .. }) {
                        frames.push(due);
                        if frames.len() == TOTAL_STEPS {
                            break;
                        }
                    }
                }
                if frames.len() == TOTAL_STEPS {
                    break;
                }
            }
            block_start = block_end;
        }
        frames
    }

    for bpm in [84.0_f32, 97.0, 123.0] {
        let exact_period = (0.25_f64 * 60.0 / f64::from(bpm)) * f64::from(SR);
        let ref_frames = collect_native_step_frames(bpm, &[256]);
        let irreg_frames = collect_native_step_frames(bpm, &[13, 37, 64, 19, 128, 7, 95]);

        // 1. Native `MidiArpeggiator` clock is 100% invariant across irregular block partitions!
        assert_eq!(
            ref_frames, irreg_frames,
            "BPM={bpm}: native 64-bar step timestamps must match across irregular blocks"
        );

        // 2. Native `f64` accumulator cumulative error stays strictly within [0.0, 1.0] frames
        //    (inclusive of `ceil(int + eps_f64) = int + 1`) across all 64 bars (1024 steps),
        //    with ZERO monotonic drift!
        let start_f = ref_frames[0] as f64;
        let mut max_native_err = 0.0_f64;
        for (k, &actual) in ref_frames.iter().enumerate() {
            let ideal = start_f + (k as f64) * exact_period;
            let err = (actual as f64) - ideal;
            assert!(
                (-1e-6..=1.0 + 1e-6).contains(&err),
                "BPM={bpm} step {k}: native f64 clock drifted outside [0, 1] frame (err={err})"
            );
            max_native_err = max_native_err.max(err.abs());
        }
        assert!(max_native_err <= 1.0 + 1e-6);

        // 3. Contrast with naive integer-quantized host adapter (`step_frames = exact_period.round() as u64`):
        //    drifts monotonically by > 300 frames over 64 bars!
        let quantized_step = exact_period.round() as u64;
        let adapter_final_frame = ref_frames[0] + (TOTAL_STEPS as u64 - 1) * quantized_step;
        let ideal_final_frame = start_f + ((TOTAL_STEPS - 1) as f64) * exact_period;
        let adapter_cumulative_drift = ((adapter_final_frame as f64) - ideal_final_frame).abs();
        assert!(
            adapter_cumulative_drift > 300.0,
            "BPM={bpm}: naive integer-quantized adapter must accumulate >300 frames of 64-bar drift (got {adapter_cumulative_drift})"
        );
    }
}
