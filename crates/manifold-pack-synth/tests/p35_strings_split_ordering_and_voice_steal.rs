//! P35a-b: Strings (`manifold/plucked-string`) same-frame pressure/gate/trigger ordering
//! under split blocks and active bowed voice steal/reuse + reset isolation.
//!
//! Covers:
//! - P35a: Synthetic same-frame `bowPressure` + `gate` + `trigger` ordering across split
//!   blocks (`[1]`, `[16]`, `[64]`, `[128]`, jittered `[7, 19, 43]`, and explicit split right
//!   at the event frame), pinning exact node semantics:
//!   - `set_parameter(8, 1.0)` (`trigger` param) calls `pluck(1.0)` immediately at the call
//!     boundary (setting `burst_vel = 1.0`).
//!   - A rising control `gate > 0.5` inside `process_planar` at sample `0` of the same frame
//!     calls `pluck(g.clamp(0.25, 1.0))` AFTER pre-block `set_parameter(8, 1.0)`, overwriting
//!     `burst_vel` with the gate value!
//!   - Same-frame `bowPressure` applied before `process_planar` engages stick-slip excitation
//!     starting from sample `0` of that exact frame; bit-exact across arbitrary block splits
//!     aligned to parameter change boundaries.
//! - P35b: Active bowed voice steal/reuse and `reset()`:
//!   - Drives an active bowed low-register voice (`110 Hz`, `bowPressure = 0.65`) into strong
//!     steady-state oscillation, then steals the voice for a high-register pluck (`880 Hz`,
//!     `bowPressure = 0.0`, `pluck(0.75)`):
//!     - Clean steal (`reset()` -> set new params -> `pluck`): **bit-identical** to a brand-new
//!       `PluckedString` (exact zero stale low-frequency excitation/tail leakage, bounded peak).
//!     - Un-reset reuse (retune + pluck without `reset()`): characterizes residual low-frequency
//!       waveguide carry-over (measurably divergent from fresh voice) while confirming output
//!       stays finite and softly bounded (`<= 2.0`), proving why host voice stealing MUST call
//!       `reset()` for clean isolation.
//!
//! Pure upstream test evidence: zero DSP/ABI/production changes, zero audition claims.

use manifold_pack_synth::plucked_string::PluckedString;

fn peak_stereo(l: &[f32], r: &[f32]) -> f32 {
    l.iter()
        .chain(r.iter())
        .fold(0.0_f32, |a, &s| a.max(s.abs()))
}

fn rms_diff_stereo(a_l: &[f32], a_r: &[f32], b_l: &[f32], b_r: &[f32]) -> f32 {
    let n = a_l.len().min(a_r.len()).min(b_l.len()).min(b_r.len());
    let sum: f64 = (0..n)
        .map(|i| {
            let dl = (a_l[i] - b_l[i]) as f64;
            let dr = (a_r[i] - b_r[i]) as f64;
            dl * dl + dr * dr
        })
        .sum();
    (sum / (2.0 * n.max(1) as f64)).sqrt() as f32
}

#[test]
fn p35a_same_frame_pressure_gate_trigger_ordering_and_split_block_invariance() {
    const SR: f32 = 48_000.0;
    const EVENT_FRAME: usize = 512;
    const TOTAL: usize = 4096;

    // 1. Pin exact same-frame interaction between `trigger` param 8 (`pluck(1.0)`) and control
    //    `gate` rising edge (`pluck(g.clamp(0.25, 1.0))`) + `bowPressure` at exact frame `EVENT_FRAME`:
    //    - Case A: `bowPressure = 0.40` + `trigger = 1.0` + `gate = 0.0` -> velocity = 1.0.
    //    - Case B: `bowPressure = 0.40` + `trigger = 1.0` + `gate = 0.60` (rising on same frame)
    //      -> inside `process_planar` at sample 0, rising `gate = 0.60` calls `pluck(0.60)`,
    //      overwriting `trigger`'s `burst_vel = 1.0`!
    //    - Case C: `bowPressure = 0.40` + `trigger = 0.0` + `gate = 0.60` -> exact same `pluck(0.60)`
    //      at sample 0! Therefore Case B and Case C MUST be **bit-identical**!
    let run_case = |use_trigger: bool,
                    gate_val: f32,
                    bow_val: f32,
                    block_pattern: &[usize]|
     -> (Vec<f32>, Vec<f32>) {
        let mut s = PluckedString::new(SR, [220.0, 2.0, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0]);
        let mut gate_buf = vec![0.0_f32; TOTAL];
        if gate_val > 0.0 {
            gate_buf[EVENT_FRAME..EVENT_FRAME + 128].fill(gate_val);
        }
        let mut out_l = vec![0.0_f32; TOTAL];
        let mut out_r = vec![0.0_f32; TOTAL];

        let mut cursor = 0usize;
        let mut pat_idx = 0usize;
        let mut applied_event = false;
        let mut cleared_trigger = false;

        while cursor < TOTAL {
            if !applied_event && cursor == EVENT_FRAME {
                assert!(s.set_parameter(5, bow_val));
                if use_trigger {
                    assert!(s.set_parameter(8, 1.0));
                }
                applied_event = true;
            }
            if use_trigger && !cleared_trigger && cursor == EVENT_FRAME + 128 {
                assert!(s.set_parameter(8, 0.0));
                cleared_trigger = true;
            }
            let next_boundary = if !applied_event {
                EVENT_FRAME
            } else if use_trigger && !cleared_trigger {
                EVENT_FRAME + 128
            } else {
                TOTAL
            };
            let n = block_pattern[pat_idx % block_pattern.len()]
                .min(next_boundary - cursor)
                .min(TOTAL - cursor);
            pat_idx += 1;
            s.process_planar(
                None,
                Some(&gate_buf[cursor..cursor + n]),
                [
                    &mut out_l[cursor..cursor + n],
                    &mut out_r[cursor..cursor + n],
                ],
            );
            cursor += n;
        }
        (out_l, out_r)
    };

    let (a_l, a_r) = run_case(true, 0.0, 0.40, &[TOTAL]);
    let (b_l, b_r) = run_case(true, 0.60, 0.40, &[TOTAL]);
    let (c_l, c_r) = run_case(false, 0.60, 0.40, &[TOTAL]);
    let (d_l, d_r) = run_case(false, 0.60, 0.0, &[TOTAL]);

    // Pre-event frames [0..EVENT_FRAME) are exact silence across all cases.
    assert_eq!(peak_stereo(&a_l[..EVENT_FRAME], &a_r[..EVENT_FRAME]), 0.0);
    assert_eq!(peak_stereo(&b_l[..EVENT_FRAME], &b_r[..EVENT_FRAME]), 0.0);

    // Same-frame rising `gate = 0.60` overrides pre-block `trigger = 1.0` (`pluck(1.0)`) ->
    // Case B == Case C bit-for-bit, while Case A (velocity 1.0) is measurably louder!
    for i in 0..TOTAL {
        assert_eq!(
            b_l[i].to_bits(),
            c_l[i].to_bits(),
            "Case B vs C L mismatch at {i}"
        );
        assert_eq!(
            b_r[i].to_bits(),
            c_r[i].to_bits(),
            "Case B vs C R mismatch at {i}"
        );
    }
    let peak_a = peak_stereo(
        &a_l[EVENT_FRAME..EVENT_FRAME + 512],
        &a_r[EVENT_FRAME..EVENT_FRAME + 512],
    );
    let peak_b = peak_stereo(
        &b_l[EVENT_FRAME..EVENT_FRAME + 512],
        &b_r[EVENT_FRAME..EVENT_FRAME + 512],
    );
    assert!(
        peak_a > peak_b * 1.1,
        "trigger-only (vel=1.0) must exceed same-frame gate=0.60 override (peak_a={peak_a}, peak_b={peak_b})"
    );

    // Same-frame `bowPressure = 0.40` diverges from `bowPressure = 0.0` starting right after excitation.
    let bow_delta = rms_diff_stereo(
        &b_l[EVENT_FRAME..],
        &b_r[EVENT_FRAME..],
        &d_l[EVENT_FRAME..],
        &d_r[EVENT_FRAME..],
    );
    assert!(
        bow_delta > 0.01,
        "same-frame bowPressure=0.40 must visibly alter excitation/sustain vs 0.0 (rms_diff={bow_delta})"
    );

    // 2. Split-block invariance across `[1]`, `[16]`, `[64]`, `[128]`, and prime jittered `[7, 19, 43]`:
    for pattern in [
        &[1usize][..],
        &[16][..],
        &[64][..],
        &[128][..],
        &[7, 19, 43][..],
    ] {
        let (sa_l, sa_r) = run_case(true, 0.0, 0.40, pattern);
        let (sb_l, sb_r) = run_case(true, 0.60, 0.40, pattern);
        for i in 0..TOTAL {
            assert_eq!(
                a_l[i].to_bits(),
                sa_l[i].to_bits(),
                "Case A split mismatch at {i} for pattern {pattern:?}"
            );
            assert_eq!(
                a_r[i].to_bits(),
                sa_r[i].to_bits(),
                "Case A R split mismatch at {i} for pattern {pattern:?}"
            );
            assert_eq!(
                b_l[i].to_bits(),
                sb_l[i].to_bits(),
                "Case B split mismatch at {i} for pattern {pattern:?}"
            );
            assert_eq!(
                b_r[i].to_bits(),
                sb_r[i].to_bits(),
                "Case B R split mismatch at {i} for pattern {pattern:?}"
            );
        }
    }
}

#[test]
fn p35b_active_bowed_voice_steal_reuse_and_reset_isolation() {
    const SR: f32 = 48_000.0;
    const BOW_WARMUP: usize = 24_000; // 0.5 s strong low-register bowing
    const STEAL_LEN: usize = 12_000; // 0.25 s post-steal render

    // Drive two identical voices into heavy steady-state 110 Hz bowing (`bowPressure = 0.65`).
    let mut voice_clean_steal =
        PluckedString::new(SR, [110.0, 3.0, 0.80, 0.22, 0.15, 0.65, 0.35, 0.85, 0.0]);
    let mut voice_dirty_reuse =
        PluckedString::new(SR, [110.0, 3.0, 0.80, 0.22, 0.15, 0.65, 0.35, 0.85, 0.0]);
    voice_clean_steal.pluck(1.0);
    voice_dirty_reuse.pluck(1.0);

    let mut wl = vec![0.0_f32; BOW_WARMUP];
    let mut wr = vec![0.0_f32; BOW_WARMUP];
    voice_clean_steal.process_planar(None, None, [&mut wl, &mut wr]);
    let warmup_peak = peak_stereo(&wl[BOW_WARMUP / 2..], &wr[BOW_WARMUP / 2..]);
    assert!(
        warmup_peak > 0.25 && warmup_peak <= 2.0,
        "pre-steal bowed voice must be heavily excited and bounded (peak={warmup_peak})"
    );
    voice_dirty_reuse.process_planar(None, None, [&mut wl, &mut wr]);

    // Reference brand-new voice for the stolen target note (A5 = 880 Hz, passive pluck, level 0.85).
    let mut fresh_ref =
        PluckedString::new(SR, [880.0, 1.5, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0]);
    fresh_ref.pluck(0.75);
    let mut ref_l = vec![0.0_f32; STEAL_LEN];
    let mut ref_r = vec![0.0_f32; STEAL_LEN];
    fresh_ref.process_planar(None, None, [&mut ref_l, &mut ref_r]);
    let ref_peak = peak_stereo(&ref_l, &ref_r);
    assert!(ref_peak > 0.1 && ref_peak <= 2.0);

    // 1. Clean steal (`reset()` -> configure new note params -> `pluck(0.75)`):
    //    MUST clear all delay-ring/filter/DC/RNG/gate/trigger state and match `fresh_ref`
    //    **bit-for-bit** (exact zero stale low-register excitation/tail leakage!).
    voice_clean_steal.reset();
    let target_params = [880.0_f32, 1.5, 0.72, 0.22, 0.12, 0.0, 0.35, 0.85, 0.0];
    for (id, &val) in target_params.iter().enumerate() {
        assert!(voice_clean_steal.set_parameter(id as u32, val));
    }
    voice_clean_steal.pluck(0.75);
    let mut clean_l = vec![0.0_f32; STEAL_LEN];
    let mut clean_r = vec![0.0_f32; STEAL_LEN];
    voice_clean_steal.process_planar(None, None, [&mut clean_l, &mut clean_r]);

    for i in 0..STEAL_LEN {
        assert_eq!(
            clean_l[i].to_bits(),
            ref_l[i].to_bits(),
            "clean reset() steal L drifted from fresh voice at sample {i}"
        );
        assert_eq!(
            clean_r[i].to_bits(),
            ref_r[i].to_bits(),
            "clean reset() steal R drifted from fresh voice at sample {i}"
        );
    }

    // 2. Un-reset reuse (retune + release bow + pluck WITHOUT calling `reset()`):
    //    Characterizes stale waveguide/DC carry-over (measurably divergent from fresh voice)
    //    while verifying soft-bounded stability (finite, peak <= 2.0, zero blow-up).
    for (id, &val) in target_params.iter().enumerate() {
        assert!(voice_dirty_reuse.set_parameter(id as u32, val));
    }
    voice_dirty_reuse.pluck(0.75);
    let mut dirty_l = vec![0.0_f32; STEAL_LEN];
    let mut dirty_r = vec![0.0_f32; STEAL_LEN];
    voice_dirty_reuse.process_planar(None, None, [&mut dirty_l, &mut dirty_r]);

    assert!(
        dirty_l.iter().chain(&dirty_r).all(|s| s.is_finite()),
        "un-reset reuse must stay finite"
    );
    let dirty_peak = peak_stereo(&dirty_l, &dirty_r);
    assert!(
        dirty_peak > 0.1 && dirty_peak <= 2.0,
        "un-reset reuse must remain softly bounded (dirty_peak={dirty_peak})"
    );
    let carry_over_rms = rms_diff_stereo(&dirty_l, &dirty_r, &ref_l, &ref_r);
    assert!(
        carry_over_rms > 0.02,
        "un-reset reuse must show measurable stale excitation carry-over vs clean reset() steal (rms_diff={carry_over_rms})"
    );

    // 3. Also verify clean `reset()` into silence (steal-to-idle): exact 0.0 immediately.
    voice_dirty_reuse.reset();
    assert!(voice_dirty_reuse.set_parameter(5, 0.0));
    let mut sil_l = [0.0_f32; 512];
    let mut sil_r = [0.0_f32; 512];
    voice_dirty_reuse.process_planar(None, None, [&mut sil_l, &mut sil_r]);
    assert_eq!(
        peak_stereo(&sil_l, &sil_r),
        0.0,
        "reset() steal-to-idle must immediately emit exact zero silence"
    );
}
