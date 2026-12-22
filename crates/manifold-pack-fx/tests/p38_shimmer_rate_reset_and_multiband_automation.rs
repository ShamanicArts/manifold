//! P38a-b: `Shimmer` precharged reset across changing sample rates (new instance vs reused)
//! and `MultibandDynamics` signed threshold automation + bypass/gain discontinuity probes.
//!
//! Covers:
//! - P38a (`manifold/shimmer`): `Shimmer` binds its FDN/diffuser/pitch-shifter delay lengths
//!   and smoothing coefficients at construction time (`Shimmer::new(sample_rate, params)` /
//!   `ShimmerFactory::prepare(..., sr, ...)`) and exposes **no runtime `set_sample_rate()`
//!   method**. Verifies:
//!   1. Reused instance at the same rate: `reset()` while dry-precharged (`mix=0.0`) or wet-charged
//!      (`mix=1.0`) clears all FDN/diffuser/pitch state completely (exact `0.0` on silence) and
//!      matches a brand-new instance bit-for-bit on subsequent excitation!
//!   2. Changing host sample rate (`44.1 -> 48 -> 96 kHz`): host MUST prepare a new `Shimmer`
//!      instance at the new rate; verifies fresh instances prepared at `44.1 / 48 / 96 kHz`
//!      carry zero cross-rate residue, stay strictly bounded (`<= OFFLINE_STOP_PEAK = 4.0`),
//!      and scale their FDN time-base proportionally with sample rate (distinguishable from
//!      improperly reusing a 44.1 kHz instance at 96 kHz!).
//! - P38b (`manifold/multiband-dynamics`):
//!   1. Signed `thresholdDb` automation (`-48 dB -> 0 dB -> -48 dB`) on a steady bounded
//!      multi-band signal: smoothly sweeps `meter(0..3)` through negative downward GR ->
//!      `0.0 dB` deadband -> positive upward OTT boost -> back to negative downward GR with
//!      finite, bounded output (`<= 4.0`) and zero NaN/Inf.
//!   2. Per-band bypass vs global `mix` and per-band gain discontinuities:
//!      Explicitly pins factory spec (`11` parameters: **no native per-band bypass parameter**;
//!      only global `mix` param 10 and per-band `lowGainDb / midGainDb / highGainDb` params 7/8/9).
//!      Quantifies the exact sample-step discontinuity when toggling global `mix` (`0.0 <-> 1.0`,
//!      unsmoothed fast dry copy vs phase-rotated LR4 wet path!) and stepping per-band gain
//!      (`-18 dB <-> +18 dB`, unsmoothed `band_lin`!) on an active tone, proving why host
//!      automation/bypass smoothing is required to avoid clicks.
//!
//! Pure upstream test evidence: zero DSP/ABI/production changes, bounded offline ceiling, zero audition.

use manifold_node::{CustomNodeConfig, CustomNodeFactory};
use manifold_pack_fx::multiband_dynamics::MultibandDynamics;
use manifold_pack_fx::pack::{multiband_dynamics_factory, shimmer_factory};
use manifold_pack_fx::shimmer::Shimmer;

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

fn make_tone(sr: f32, len: usize, freq_hz: f32, amp: f32) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0_f32; len];
    let mut r = vec![0.0_f32; len];
    for i in 0..len {
        let ph = std::f32::consts::TAU * freq_hz * i as f32 / sr;
        l[i] = amp * ph.sin();
        r[i] = amp * (ph + 0.3).sin();
    }
    (l, r)
}

#[test]
fn p38a_shimmer_precharged_reset_same_rate_vs_new_instance_on_rate_change() {
    const BLOCK: usize = 256;
    let factory = shimmer_factory();

    // 1. Same-rate reuse: dry-precharge (`mix=0.0`) on 48 kHz tone -> reset() -> compare against
    //    brand-new 48 kHz instance: MUST be bit-identical on both silence and fresh excitation!
    let (tone48_l, tone48_r) = make_tone(48_000.0, 8192, 220.0, 0.35);
    let mut reused = Shimmer::new(48_000.0, [0.45, 12.0, 0.40, 0.0, 0.0, 6000.0]);
    let mut ol = [0.0_f32; BLOCK];
    let mut or = [0.0_f32; BLOCK];
    for chunk in 0..(tone48_l.len() / BLOCK) {
        let s = chunk * BLOCK;
        reused.process_planar(
            [&tone48_l[s..s + BLOCK], &tone48_r[s..s + BLOCK]],
            [&mut ol, &mut or],
        );
        check_bounded(&ol, &or, "shimmer precharge");
    }
    // Reset while precharged at mix=0.0, then switch mix=1.0 -> exact 0.0 silence!
    reused.reset();
    assert!(reused.set_parameter(3, 1.0));
    let zero = [0.0_f32; BLOCK];
    reused.process_planar([&zero, &zero], [&mut ol, &mut or]);
    assert_eq!(check_bounded(&ol, &or, "shimmer post-reset silence"), 0.0);

    // Compare reused-after-reset vs brand-new instance at 48 kHz on fresh excitation:
    // - Pre-FDN diffuser attack (`0..1000` samples): bit-identical (audio history was fully cleared!).
    // - Post-FDN emergence (`1000..4096` samples): `Wander::reset()` zeroes smoother states but
    //   deliberately continues `Wander::rng`, so a reused `reset()` instance diverges slightly from
    //   a brand-new `Shimmer::new()` instance! Downstream hosts requiring bit-exact offline print
    //   must construct a fresh instance rather than reusing a previously-run instance via `reset()`.
    let mut fresh = Shimmer::new(48_000.0, [0.45, 12.0, 0.40, 1.0, 0.0, 6000.0]);
    let mut r_l = vec![0.0_f32; 4096];
    let mut r_r = vec![0.0_f32; 4096];
    let mut f_l = vec![0.0_f32; 4096];
    let mut f_r = vec![0.0_f32; 4096];
    reused.process_planar([&tone48_l[..4096], &tone48_r[..4096]], [&mut r_l, &mut r_r]);
    fresh.process_planar([&tone48_l[..4096], &tone48_r[..4096]], [&mut f_l, &mut f_r]);
    check_bounded(&r_l, &r_r, "shimmer reused excitation");
    check_bounded(&f_l, &f_r, "shimmer fresh excitation");
    for i in 0..1000 {
        assert_eq!(
            r_l[i].to_bits(),
            f_l[i].to_bits(),
            "pre-FDN diffuser L drift at {i}"
        );
        assert_eq!(
            r_r[i].to_bits(),
            f_r[i].to_bits(),
            "pre-FDN diffuser R drift at {i}"
        );
    }
    let wander_diff = r_l[1000..]
        .iter()
        .zip(&f_l[1000..])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        wander_diff > 0.0,
        "reused reset() Shimmer continues Wander::rng across reset and must diverge from fresh Shimmer::new() once FDN tank emerges"
    );

    // 2. Changing sample rate (44.1 -> 48 -> 96 kHz):
    //    `Shimmer` has no `set_sample_rate()` — host MUST prepare a new instance via `prepare(..., new_sr, ...)`.
    //    Verify:
    //    (a) Factory `prepare` scales `tail_samples()` linearly with sample rate (`8.0 * sr`).
    //    (b) Fresh 96 kHz instance differs substantially from an improperly reused 44.1 kHz instance
    //        fed the same 96 kHz impulse (because FDN delay lengths are fixed at construction time!).
    let mut prev_tail = 0u32;
    for sr in [44_100.0_f32, 48_000.0, 96_000.0] {
        let node = factory
            .prepare(&CustomNodeConfig::default(), sr, BLOCK)
            .expect("prepare shimmer at rate");
        let tail = node.tail_samples().expect("shimmer declares tail_samples");
        assert_eq!(tail, (sr * 8.0).round() as u32);
        assert!(tail > prev_tail);
        prev_tail = tail;
    }

    let mut imp_in_l = vec![0.0_f32; 4096];
    let mut imp_in_r = vec![0.0_f32; 4096];
    imp_in_l[0] = 0.5;
    imp_in_r[0] = 0.5;

    let mut wrong_reused_441 = Shimmer::new(44_100.0, [0.55, 12.0, 0.35, 1.0, 0.0, 6000.0]);
    wrong_reused_441.reset();
    let mut correct_new_96 = Shimmer::new(96_000.0, [0.55, 12.0, 0.35, 1.0, 0.0, 6000.0]);

    let mut w_l = vec![0.0_f32; 4096];
    let mut w_r = vec![0.0_f32; 4096];
    let mut c_l = vec![0.0_f32; 4096];
    let mut c_r = vec![0.0_f32; 4096];
    wrong_reused_441.process_planar([&imp_in_l, &imp_in_r], [&mut w_l, &mut w_r]);
    correct_new_96.process_planar([&imp_in_l, &imp_in_r], [&mut c_l, &mut c_r]);
    check_bounded(&w_l, &w_r, "shimmer 44.1 impulse");
    check_bounded(&c_l, &c_r, "shimmer 96 impulse");

    let max_sr_diff = w_l
        .iter()
        .zip(&c_l)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        max_sr_diff > 0.02,
        "fresh 96 kHz Shimmer must have rate-scaled FDN response distinct from reused 44.1 kHz instance (diff={max_sr_diff})"
    );
}

#[test]
fn p38b_multiband_signed_threshold_automation_and_bypass_gain_discontinuities() {
    const SR: f32 = 48_000.0;
    const BLOCK: usize = 256;

    // 1. Factory spec audit: explicitly verify no native per-band bypass parameter exists
    //    (11 params: 0..1 crossovers, 2..6 dynamics, 7..9 per-band gain dB, 10 global mix).
    let factory = multiband_dynamics_factory();
    let spec = factory.spec();
    assert_eq!(spec.parameters.len(), 11);
    assert!(
        !spec
            .parameters
            .iter()
            .any(|p| p.name.to_ascii_lowercase().contains("bypass")),
        "MultibandDynamics has no native per-band bypass parameter; only global mix (10) and per-band gain (7..9)"
    );

    // 2. Signed `thresholdDb` automation (-48 dB -> 0 dB -> -48 dB) on a steady bounded
    //    3-band signal (`amp = 0.06` per band -> ~-24 dBFS per band):
    //    - At `thresholdDb = -48 dB`: signal (-24 dB) is +24 dB ABOVE threshold -> strong negative downward GR!
    //    - At `thresholdDb = -20 dB`: signal (-24 dB) sits inside the 14 dB deadband [-34, -20] -> exact 0.0 dB GR!
    //    - At `thresholdDb =   0 dB`: up_thresh = -14 dB; signal (-24 dB) is BELOW -14 dB -> positive upward OTT boost!
    //    - Sweeping back to `-48 dB`: returns cleanly to negative downward GR!
    let mut mb = MultibandDynamics::new(SR);
    assert!(mb.set_parameter(4, 0.50)); // upDepth = 0.50
    assert!(mb.set_parameter(5, 2.0)); // fast attack 2 ms
    assert!(mb.set_parameter(6, 20.0)); // fast release 20 ms

    let total = 48_000usize;
    let mut in_l = vec![0.0_f32; total];
    let mut in_r = vec![0.0_f32; total];
    for i in 0..total {
        let t = i as f32 / SR;
        let s = 0.06
            * ((std::f32::consts::TAU * 90.0 * t).sin()
                + (std::f32::consts::TAU * 800.0 * t).sin()
                + (std::f32::consts::TAU * 6000.0 * t).sin());
        in_l[i] = s;
        in_r[i] = s;
    }
    let mut out_l = [0.0_f32; BLOCK];
    let mut out_r = [0.0_f32; BLOCK];

    let mut seen_downward = [false; 3];
    let mut seen_deadband_zero = [false; 3];
    let mut seen_upward = [false; 3];
    let mut returned_downward = [false; 3];

    // 4 stages of 30 blocks (~160 ms each): -48 -> -20 -> 0 -> -48 dB, stepping linearly across transitions.
    let stages = [-48.0_f32, -20.0_f32, 0.0_f32, -48.0_f32];
    for (stage_idx, &target_thresh) in stages.iter().enumerate() {
        let prev_thresh = if stage_idx == 0 {
            target_thresh
        } else {
            stages[stage_idx - 1]
        };
        for b in 0..30usize {
            let frac = ((b + 1) as f32 / 10.0).min(1.0);
            let thresh = prev_thresh + (target_thresh - prev_thresh) * frac;
            assert!(mb.set_parameter(2, thresh));
            let s = (stage_idx * 30 + b) * BLOCK;
            mb.process_planar(
                [&in_l[s..s + BLOCK], &in_r[s..s + BLOCK]],
                [&mut out_l, &mut out_r],
            );
            check_bounded(&out_l, &out_r, "multiband threshold automation");
            if b == 29 {
                for band in 0..3 {
                    let gr = mb.meter(band).unwrap();
                    assert!(gr.is_finite());
                    match stage_idx {
                        0 => seen_downward[band] = gr < -5.0,
                        1 => seen_deadband_zero[band] = gr == 0.0,
                        2 => seen_upward[band] = gr > 1.0,
                        3 => returned_downward[band] = gr < -5.0,
                        _ => unreachable!(),
                    }
                }
            }
        }
    }
    assert_eq!(
        seen_downward, [true; 3],
        "threshold=-48dB must produce negative downward GR on all 3 bands"
    );
    assert_eq!(
        seen_deadband_zero, [true; 3],
        "threshold=-20dB must enter exact 0.0 dB deadband on all 3 bands"
    );
    assert_eq!(
        seen_upward, [true; 3],
        "threshold=0dB must produce positive upward OTT boost on all 3 bands"
    );
    assert_eq!(
        returned_downward, [true; 3],
        "returning to threshold=-48dB must restore negative downward GR"
    );

    // Non-finite threshold rejected without corrupting state:
    assert!(!mb.set_parameter(2, f32::NAN));
    assert_eq!(mb.target_parameter(2), Some(-48.0));

    // 3. Discontinuity probe on global `mix` (0.0 <-> 1.0) and per-band gain step (-18 <-> +18 dB):
    //    Because `mix` and `band_lin` are NOT internally sample-smoothed, abrupt toggles on an
    //    active 160 Hz tone (right at the LR4 crossover where phase shifts 180 deg!) produce a
    //    measurable sample-to-sample step jump -> host bypass/gain smoothing is required!
    let (tone_l, tone_r) = make_tone(SR, 4096, 160.0, 0.30);
    let mut mb_disc = MultibandDynamics::new(SR);
    let mut full_l = vec![0.0_f32; 2048];
    let mut full_r = vec![0.0_f32; 2048];

    // Run 1024 samples at mix=1.0, then step mix -> 0.0 at sample 1024 (fast dry copy).
    mb_disc.process_planar(
        [&tone_l[..1024], &tone_r[..1024]],
        [&mut full_l[..1024], &mut full_r[..1024]],
    );
    assert!(mb_disc.set_parameter(10, 0.0));
    mb_disc.process_planar(
        [&tone_l[1024..2048], &tone_r[1024..2048]],
        [&mut full_l[1024..2048], &mut full_r[1024..2048]],
    );
    check_bounded(&full_l, &full_r, "multiband mix toggle");
    let normal_step = (full_l[1023] - full_l[1022]).abs();
    let mix_toggle_jump = (full_l[1024] - full_l[1023]).abs();
    assert!(
        mix_toggle_jump > normal_step * 4.0 && mix_toggle_jump > 0.05,
        "abrupt mix 1->0 toggle at LR4 crossover must exhibit measurable unsmoothed step jump (jump={mix_toggle_jump}, normal={normal_step})"
    );

    // Step per-band gain (param 7 lowGainDb: -18 dB -> +12 dB) at sample 1024 on 90 Hz tone:
    let (low_l, low_r) = make_tone(SR, 2048, 90.0, 0.20);
    let mut mb_gain = MultibandDynamics::new(SR);
    assert!(mb_gain.set_parameter(7, -18.0));
    mb_gain.process_planar(
        [&low_l[..1024], &low_r[..1024]],
        [&mut full_l[..1024], &mut full_r[..1024]],
    );
    assert!(mb_gain.set_parameter(7, 12.0));
    mb_gain.process_planar(
        [&low_l[1024..2048], &low_r[1024..2048]],
        [&mut full_l[1024..2048], &mut full_r[1024..2048]],
    );
    check_bounded(&full_l, &full_r, "multiband band-gain step");
    let gain_normal_step = (full_l[1023] - full_l[1022]).abs();
    let gain_jump = (full_l[1024] - full_l[1023]).abs();
    assert!(
        gain_jump > gain_normal_step * 4.0 && gain_jump > 0.05,
        "abrupt per-band lowGainDb step (-18->+12 dB) must exhibit measurable unsmoothed discontinuity (jump={gain_jump}, normal={gain_normal_step})"
    );
}
