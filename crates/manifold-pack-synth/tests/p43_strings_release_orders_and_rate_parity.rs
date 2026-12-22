//! P43a-b: Strings (`manifold/plucked-string`) bowed pressure-zero & physical/pedal release
//! ordering permutations on reused channels (with matched occurrence identity) and clean fresh
//! offline vs live event-aligned reset traces for Pluck and Bow across `44.1 / 48 / 96 kHz`.
//!
//! Covers:
//! - P43a: Exercises all three release-order permutations on a reused voice channel tracked by
//!   exact `(channel, note, occurrence_id)` identity:
//!   1. `[pressure -> 0.0, physical key-up, pedal-up]`
//!   2. `[physical key-up, pedal-up, pressure -> 0.0]`
//!   3. `[pedal-up, physical key-up, pressure -> 0.0]`
//!
//!   Followed by stealing/reusing the same channel for a second occurrence (`occurrence_id = 2`)
//!   while late/stale events from `occurrence_id = 1` arrive out of order — proving exact
//!   occurrence isolation, clean decay on all 3 orderings, and bounded finite output (`<= 4.0`).
//! - P43b: Clean fresh offline single-chunk vs live event-aligned reset traces for BOTH
//!   **Pluck** and **Bow** across **`44.1 / 48 / 96 kHz`**, proving **bit-exact (`to_bits()`)**
//!   sample parity across `[64]`, `[128]`, and irregular `[19, 53, 97]` live block partitions
//!   including a mid-stream `reset()` + re-excite boundary at every sample rate.
//!
//! Pure upstream test evidence: zero DSP/ABI/production changes, zero audition claims.

use manifold_pack_synth::plucked_string::PluckedString;

const OFFLINE_STOP_PEAK: f32 = 4.0;

fn check_bounded(l: &[f32], r: &[f32], ctx: &str) -> f32 {
    let mut peak = 0.0_f32;
    for &s in l.iter().chain(r.iter()) {
        assert!(s.is_finite(), "non-finite sample in {ctx}");
        let a = s.abs();
        assert!(
            a <= OFFLINE_STOP_PEAK,
            "stop ceiling breached in {ctx}: {a}"
        );
        peak = peak.max(a);
    }
    peak
}

fn rms_stereo(l: &[f32], r: &[f32]) -> f32 {
    let n = l.len().min(r.len()).max(1);
    let sum: f64 = l[..n]
        .iter()
        .zip(&r[..n])
        .map(|(&a, &b)| (a as f64) * (a as f64) + (b as f64) * (b as f64))
        .sum();
    (sum / (2.0 * n as f64)).sqrt() as f32
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct OccurrenceKey {
    channel: u8,
    note: u8,
    occurrence_id: u64,
}

#[derive(Clone, Copy)]
enum ReleaseStep {
    PressureZero(OccurrenceKey),
    KeyUp(OccurrenceKey),
    PedalUp(u8), // channel-scoped CC64=0
}

struct HostBowedChannelSlot {
    node: PluckedString,
    current: Option<OccurrenceKey>,
    key_held: bool,
    pedal_down: bool,
    commanded_bow: f32,
    rejected_stale: usize,
}

impl HostBowedChannelSlot {
    fn new(sr: f32) -> Self {
        Self {
            node: PluckedString::new(sr, [220.0, 0.30, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0]),
            current: None,
            key_held: false,
            pedal_down: false,
            commanded_bow: 0.0,
            rejected_stale: 0,
        }
    }

    fn sync_effective_bow(&mut self) {
        // Effective bow stays active ONLY while `(key_held || pedal_down)` AND `commanded_bow > 0.0`.
        let effective = if self.key_held || self.pedal_down {
            self.commanded_bow
        } else {
            0.0
        };
        assert!(self.node.set_parameter(5, effective));
    }

    fn start_occurrence(
        &mut self,
        key: OccurrenceKey,
        hz: f32,
        bow: f32,
        vel: f32,
        pedal_down: bool,
    ) {
        self.node.reset();
        self.current = Some(key);
        self.key_held = true;
        self.pedal_down = pedal_down;
        self.commanded_bow = bow;
        assert!(self.node.set_parameter(0, hz));
        self.sync_effective_bow();
        self.node.pluck(vel);
    }

    fn apply_release(&mut self, step: ReleaseStep) -> bool {
        match step {
            ReleaseStep::PressureZero(key) => {
                if self.current != Some(key) {
                    self.rejected_stale += 1;
                    return false;
                }
                self.commanded_bow = 0.0;
                self.sync_effective_bow();
                true
            }
            ReleaseStep::KeyUp(key) => {
                if self.current != Some(key) {
                    self.rejected_stale += 1;
                    return false;
                }
                self.key_held = false;
                self.sync_effective_bow();
                true
            }
            ReleaseStep::PedalUp(ch) => {
                if self.current.is_some_and(|k| k.channel == ch) {
                    self.pedal_down = false;
                    self.sync_effective_bow();
                    true
                } else {
                    false
                }
            }
        }
    }
}

#[test]
fn p43a_bowed_release_order_permutations_on_reused_channels_with_occurrence_identity() {
    const SR: f32 = 48_000.0;
    let occ1 = OccurrenceKey {
        channel: 0,
        note: 57,
        occurrence_id: 1,
    };
    let occ2 = OccurrenceKey {
        channel: 0,
        note: 64,
        occurrence_id: 2,
    };

    let permutations = [
        (
            "pressure_zero_first",
            [
                (12_000usize, ReleaseStep::PressureZero(occ1)),
                (16_000, ReleaseStep::KeyUp(occ1)),
                (20_000, ReleaseStep::PedalUp(0)),
            ],
            12_000usize, // effective bow drops to 0.0 at 12_000
        ),
        (
            "key_up_then_pedal_up_then_pressure_zero",
            [
                (12_000, ReleaseStep::KeyUp(occ1)),
                (16_000, ReleaseStep::PedalUp(0)),
                (20_000, ReleaseStep::PressureZero(occ1)),
            ],
            16_000usize, // pedal holds until 16_000!
        ),
        (
            "pedal_up_then_key_up_then_pressure_zero",
            [
                (12_000, ReleaseStep::PedalUp(0)),
                (16_000, ReleaseStep::KeyUp(occ1)),
                (20_000, ReleaseStep::PressureZero(occ1)),
            ],
            16_000usize, // key holds until 16_000!
        ),
    ];

    for (label, steps, expected_drop_frame) in permutations {
        let mut slot = HostBowedChannelSlot::new(SR);
        slot.start_occurrence(occ1, 220.0, 0.50, 0.85, true);

        const TOTAL: usize = 72_000; // 1.5 s
        let mut ol = vec![0.0_f32; TOTAL];
        let mut or = vec![0.0_f32; TOTAL];
        let mut cursor = 0usize;
        let mut s_idx = 0usize;
        let mut drop_observed_at = None;

        while cursor < TOTAL {
            while s_idx < steps.len() && steps[s_idx].0 == cursor {
                assert!(slot.apply_release(steps[s_idx].1));
                if slot.node.target_parameter(5) == Some(0.0) && drop_observed_at.is_none() {
                    drop_observed_at = Some(cursor);
                }
                s_idx += 1;
            }
            let next_ev = steps.get(s_idx).map(|(f, _)| *f).unwrap_or(TOTAL);
            let n = 256usize.min(next_ev - cursor).min(TOTAL - cursor);
            slot.node.process_planar(
                None,
                None,
                [&mut ol[cursor..cursor + n], &mut or[cursor..cursor + n]],
            );
            cursor += n;
        }

        assert_eq!(
            drop_observed_at,
            Some(expected_drop_frame),
            "{label}: effective bow must drop to 0.0 at exact frame {expected_drop_frame}"
        );
        check_bounded(&ol, &or, label);
        let pre_drop_rms = rms_stereo(
            &ol[expected_drop_frame - 2048..expected_drop_frame],
            &or[expected_drop_frame - 2048..expected_drop_frame],
        );
        let final_peak = check_bounded(&ol[TOTAL - 2048..], &or[TOTAL - 2048..], "p43a final tail");
        assert!(
            pre_drop_rms > 0.05,
            "{label}: bow must remain sustained until drop frame {expected_drop_frame} (rms={pre_drop_rms})"
        );
        assert_eq!(
            final_peak, 0.0,
            "{label}: all release-order permutations must decay to exact 0.0"
        );

        // Reuse the SAME channel slot for `occ2`, then fire stale `occ1` release events:
        // must be rejected cleanly and match an undisturbed fresh `occ2` voice bit-for-bit!
        slot.start_occurrence(occ2, 329.62756, 0.45, 0.80, false);
        assert!(!slot.apply_release(ReleaseStep::PressureZero(occ1)));
        assert!(!slot.apply_release(ReleaseStep::KeyUp(occ1)));
        assert_eq!(slot.rejected_stale, 2);
        assert_eq!(slot.node.target_parameter(5), Some(0.45));

        let mut fresh = HostBowedChannelSlot::new(SR);
        fresh.start_occurrence(occ2, 329.62756, 0.45, 0.80, false);
        let mut r2_l = vec![0.0_f32; 8192];
        let mut r2_r = vec![0.0_f32; 8192];
        let mut f2_l = vec![0.0_f32; 8192];
        let mut f2_r = vec![0.0_f32; 8192];
        slot.node.process_planar(None, None, [&mut r2_l, &mut r2_r]);
        fresh
            .node
            .process_planar(None, None, [&mut f2_l, &mut f2_r]);
        check_bounded(&r2_l, &r2_r, "p43a reused occ2");
        for i in 0..8192 {
            assert_eq!(
                r2_l[i].to_bits(),
                f2_l[i].to_bits(),
                "{label}: reused occ2 L drift at {i}"
            );
            assert_eq!(
                r2_r[i].to_bits(),
                f2_r[i].to_bits(),
                "{label}: reused occ2 R drift at {i}"
            );
        }
    }
}

#[test]
fn p43b_offline_vs_live_event_aligned_reset_traces_for_pluck_and_bow_across_rates() {
    // Verify clean fresh offline single-chunk vs live event-aligned reset traces across
    // 44.1 / 48 / 96 kHz for BOTH Pluck and Bow modes (including mid-stream `reset()` + re-excite!).
    for sr in [44_100.0_f32, 48_000.0, 96_000.0] {
        let reset_frame = (sr * 0.25).round() as usize;
        let total = (sr * 0.50).round() as usize;

        for is_bow in [false, true] {
            let init_bow = if is_bow { 0.45_f32 } else { 0.0_f32 };
            let second_bow = if is_bow { 0.35_f32 } else { 0.0_f32 };

            let render = |pattern: &[usize]| -> (Vec<f32>, Vec<f32>) {
                let mut s = PluckedString::new(
                    sr,
                    [220.0, 1.5, 0.72, 0.22, 0.12, init_bow, 0.35, 0.85, 0.0],
                );
                s.pluck(0.90);

                let mut ol = vec![0.0_f32; total];
                let mut or = vec![0.0_f32; total];
                let mut cursor = 0usize;
                let mut pat_idx = 0usize;
                let mut did_reset = false;

                while cursor < total {
                    if !did_reset && cursor == reset_frame {
                        s.reset();
                        assert!(s.set_parameter(0, 329.62756));
                        assert!(s.set_parameter(5, second_bow));
                        s.pluck(0.80);
                        did_reset = true;
                    }
                    let next_ev = if did_reset { total } else { reset_frame };
                    let n = pattern[pat_idx % pattern.len()]
                        .min(next_ev - cursor)
                        .min(total - cursor);
                    pat_idx += 1;
                    s.process_planar(
                        None,
                        None,
                        [&mut ol[cursor..cursor + n], &mut or[cursor..cursor + n]],
                    );
                    cursor += n;
                }
                (ol, or)
            };

            let (off_l, off_r) = render(&[total]);
            let peak = check_bounded(&off_l, &off_r, "p43b offline trace");
            assert!(
                peak > 0.15 && peak <= 2.0,
                "sr={sr} is_bow={is_bow}: unexpected offline peak {peak}"
            );

            for pattern in [&[64usize][..], &[128][..], &[19, 53, 97][..]] {
                let (live_l, live_r) = render(pattern);
                for i in 0..total {
                    assert_eq!(
                        off_l[i].to_bits(),
                        live_l[i].to_bits(),
                        "sr={sr} is_bow={is_bow} pattern={pattern:?}: L mismatch at frame {i}"
                    );
                    assert_eq!(
                        off_r[i].to_bits(),
                        live_r[i].to_bits(),
                        "sr={sr} is_bow={is_bow} pattern={pattern:?}: R mismatch at frame {i}"
                    );
                }
            }
        }
    }
}
