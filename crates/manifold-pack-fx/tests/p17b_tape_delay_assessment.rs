//! P17b: Assessment of existing `manifold/stereo-delay` and `manifold/mod-delay`
//! for tape-motion delay substitution.
//!
//! Pure characterization & executable vectors — zero DSP behavior changes.
//! Measures and documents:
//! 1. Parameter catalogs, input gain laws (`SEND = 0.7` vs `1.0`), and division tables.
//! 2. Modulation laws (quadrature LFO + wow/flutter drift coupling to `modDepthMs`).
//! 3. Feedback stability at max feedback (`1.2` / `1.15`), including `ModDelay` saturation=0
//!    unbounded growth limit vs `StereoDelay` unconditional `soft_ceiling`.
//! 4. Stereo routing & ping-pong laws (`StereoDelay` L/R time swap vs `ModDelay` continuous matrix).
//! 5. Tempo-change discontinuity & slew (`120 -> 90 BPM` under Tape vs Crossfade vs StereoDelay).
//! 6. Preset recall & `reset()` discontinuity + `ModDelay` `rng` non-reseed under `drift > 0`.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS,
    SignalKind, TransportState,
};
use manifold_pack_fx::mod_delay::{self, ModDelay};
use manifold_pack_fx::pack::{mod_delay_factory, stereo_delay_factory};
use manifold_pack_fx::stereo_delay::{self, StereoDelay};

fn run_stereo_delay(node: &mut StereoDelay, in_l: &[f32], in_r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let n = in_l.len();
    let mut out_l = vec![0.0f32; n];
    let mut out_r = vec![0.0f32; n];
    for start in (0..n).step_by(128) {
        let end = (start + 128).min(n);
        node.process_planar(
            [&in_l[start..end], &in_r[start..end]],
            [&mut out_l[start..end], &mut out_r[start..end]],
        );
    }
    (out_l, out_r)
}

fn run_mod_delay(node: &mut ModDelay, in_l: &[f32], in_r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let n = in_l.len();
    let mut out_l = vec![0.0f32; n];
    let mut out_r = vec![0.0f32; n];
    for start in (0..n).step_by(128) {
        let end = (start + 128).min(n);
        node.process_planar(
            [&in_l[start..end], &in_r[start..end]],
            None,
            [&mut out_l[start..end], &mut out_r[start..end]],
            None,
        );
    }
    (out_l, out_r)
}

fn run_custom_with_transport(
    node: &mut dyn CustomNode,
    sr: f32,
    in_l: &[f32],
    in_r: &[f32],
    tempo_bpm: f64,
    block: usize,
) -> (Vec<f32>, Vec<f32>) {
    let total = in_l.len().min(in_r.len());
    let mut out_l = vec![0.0f32; total];
    let mut out_r = vec![0.0f32; total];
    let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let mut extra = Vec::new();
    let tr = TransportState {
        tempo_bpm,
        playing: true,
        valid: true,
        ..TransportState::default()
    };
    let mut pos = 0usize;
    while pos < total {
        let len = block.min(total - pos);
        let mut bl = vec![0.0f32; len];
        let mut br = vec![0.0f32; len];
        let mut ctx = CustomProcessCtx::new(
            len,
            sr,
            len,
            1,
            in_sigs,
            [&in_l[pos..pos + len]; MAX_CUSTOM_PORTS],
            [&in_r[pos..pos + len]; MAX_CUSTOM_PORTS],
            1,
            out_sigs,
            &mut bl,
            &mut br,
            &mut extra,
        )
        .with_transport(tr);
        node.process(&mut ctx);
        out_l[pos..pos + len].copy_from_slice(&bl);
        out_r[pos..pos + len].copy_from_slice(&br);
        pos += len;
    }
    (out_l, out_r)
}

#[test]
fn parameter_catalog_and_input_gain_laws() {
    let sd_spec = stereo_delay_factory().spec().clone();
    let md_spec = mod_delay_factory().spec().clone();

    // StereoDelay exposes 15 params (IDs 0..=5, 7..=15; ID 6 is unused/omitted from spec),
    // while ModDelay exposes 17 contiguous params (IDs 0..=16) plus `insert` / `send` ports.
    assert_eq!(sd_spec.parameters.len(), 15);
    assert!(sd_spec.parameters.iter().all(|p| p.id != 6));
    assert_eq!(md_spec.parameters.len(), 17);
    assert_eq!(md_spec.inputs.len(), 2);
    assert_eq!(md_spec.outputs.len(), 2);

    // Input gain law: StereoDelay scales input by SEND = 0.7; ModDelay uses unity 1.0 (through 5 Hz DC blocker).
    let sr = 48_000.0_f32;
    let mut imp = vec![0.0f32; 1024];
    imp[0] = 1.0;

    let mut sd_params = stereo_delay::defaults();
    sd_params[0] = 10.0; // 480 samples
    sd_params[1] = 10.0;
    sd_params[2] = 0.0; // feedback = 0
    sd_params[7] = 1.0; // mix = 1
    let mut sd = StereoDelay::new(sr, sd_params);
    let (sd_l, _) = run_stereo_delay(&mut sd, &imp, &imp);
    assert!(
        (sd_l[480] - 0.7).abs() < 1e-5,
        "StereoDelay first repeat expected 0.7 (SEND), got {}",
        sd_l[480]
    );

    let mut md_params = mod_delay::DEFAULTS;
    md_params[0] = 10.0; // 480 samples
    md_params[1] = 10.0;
    md_params[2] = 0.0; // feedback = 0
    md_params[6] = 0.0; // modDepthMs = 0
    md_params[14] = 1.0; // mix = 1
    md_params[16] = 0.0; // drift = 0
    let mut md = ModDelay::new(sr, 5000.0, md_params);
    let (md_l, _) = run_mod_delay(&mut md, &imp, &imp);
    assert!(
        (md_l[480] - 1.0).abs() < 1e-4,
        "ModDelay first repeat expected ~1.0 (unity input), got {}",
        md_l[480]
    );
}

#[test]
fn mod_delay_modulation_and_drift_coupling_laws() {
    let sr = 48_000.0_f32;
    let total = 24_000usize; // 0.5 s
    let tone: Vec<f32> = (0..total)
        .map(|i| 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / sr).sin())
        .collect();

    // 1. Documented law: when `modDepthMs == 0.0`, `drift` is multiplied by `mod_depth_ms`
    //    and therefore has ZERO audible effect!
    let mut p_no_drift = mod_delay::DEFAULTS;
    p_no_drift[0] = 20.0;
    p_no_drift[1] = 20.0;
    p_no_drift[2] = 0.0;
    p_no_drift[6] = 0.0; // modDepthMs = 0
    p_no_drift[14] = 1.0;
    p_no_drift[16] = 0.0;

    let mut p_full_drift = p_no_drift;
    p_full_drift[16] = 1.0; // drift = 1.0, still modDepthMs = 0.0

    let mut md0 = ModDelay::new(sr, 5000.0, p_no_drift);
    let mut md1 = ModDelay::new(sr, 5000.0, p_full_drift);
    let (l0, r0) = run_mod_delay(&mut md0, &tone, &tone);
    let (l1, r1) = run_mod_delay(&mut md1, &tone, &tone);
    assert_eq!(
        l0, l1,
        "drift has zero effect on L when modDepthMs == 0.0 (multiplicative law)"
    );
    assert_eq!(
        r0, r1,
        "drift has zero effect on R when modDepthMs == 0.0 (multiplicative law)"
    );

    // 2. With `modDepthMs > 0` and `drift == 0`, quadrature LFO (`sin` L vs `cos` R) creates
    //    stereo decorrelation from identical mono input, and `drift > 0` alters trajectory further.
    let mut p_lfo = p_no_drift;
    p_lfo[5] = 2.0; // modRateHz = 2 Hz
    p_lfo[6] = 2.0; // modDepthMs = 2 ms
    let mut p_lfo_drift = p_lfo;
    p_lfo_drift[16] = 0.8;

    let mut md_lfo = ModDelay::new(sr, 5000.0, p_lfo);
    let mut md_lfo_drift = ModDelay::new(sr, 5000.0, p_lfo_drift);
    let (ll, lr) = run_mod_delay(&mut md_lfo, &tone, &tone);
    let (dl, _dr) = run_mod_delay(&mut md_lfo_drift, &tone, &tone);

    let quad_diff = ll[2000..]
        .iter()
        .zip(&lr[2000..])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    let drift_diff = ll[2000..]
        .iter()
        .zip(&dl[2000..])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        quad_diff > 0.1,
        "quadrature LFO must decorrelate L/R (diff={quad_diff})"
    );
    assert!(
        drift_diff > 0.05,
        "drift must modulate delay when modDepthMs > 0 (diff={drift_diff})"
    );
}

#[test]
fn feedback_stability_at_max_and_mod_delay_zero_saturation_runaway_limit() {
    let sr = 48_000.0_f32;
    let total = 144_000usize; // 3.0 seconds
    let mut burst = vec![0.0f32; total];
    for (i, slot) in burst.iter_mut().enumerate().take(480) {
        *slot = 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / sr).sin();
    }

    // 1. StereoDelay at max feedback = 1.2: unconditional `soft_ceiling(fed, 1.0, 2.0)` stays bounded.
    let mut sd_p = stereo_delay::defaults();
    sd_p[0] = 15.0;
    sd_p[1] = 17.0;
    sd_p[2] = 1.2; // max feedback
    sd_p[4] = 0.0; // lowpass OFF
    sd_p[7] = 1.0; // mix = 1
    let mut sd = StereoDelay::new(sr, sd_p);
    let (sd_l, sd_r) = run_stereo_delay(&mut sd, &burst, &burst);
    let sd_peak = sd_l.iter().chain(&sd_r).fold(0.0f32, |m, &s| {
        assert!(s.is_finite());
        m.max(s.abs())
    });
    assert!(
        sd_peak < 3.0,
        "StereoDelay feedback=1.2 must remain bounded < 3.0, got {sd_peak}"
    );

    // 2. ModDelay at max feedback = 1.15 WITH saturation = 0.15 (default): `fast_tanh` bounds cleanly.
    let mut md_sat_p = mod_delay::DEFAULTS;
    md_sat_p[0] = 15.0;
    md_sat_p[1] = 17.0;
    md_sat_p[2] = 1.15; // max feedback
    md_sat_p[6] = 0.0;
    md_sat_p[7] = 20.0; // widest lowCut
    md_sat_p[8] = 20_000.0; // widest highCut
    md_sat_p[9] = 0.15; // saturation ON
    md_sat_p[14] = 1.0;
    let mut md_sat = ModDelay::new(sr, 5000.0, md_sat_p);
    let (ms_l, ms_r) = run_mod_delay(&mut md_sat, &burst, &burst);
    let ms_peak = ms_l.iter().chain(&ms_r).fold(0.0f32, |m, &s| {
        assert!(s.is_finite());
        m.max(s.abs())
    });
    assert!(
        ms_peak < 2.0,
        "ModDelay feedback=1.15 sat=0.15 must stay bounded < 2.0, got {ms_peak}"
    );

    // 3. CRITICAL DOCUMENTED LIMIT: ModDelay at max feedback = 1.15 with `saturation = 0.0`!
    //    `has_sat` is false -> skips `fast_tanh`, and there is NO fallback ceiling limiter,
    //    so feedback grows exponentially (`1.15^k`) past 100x+ full scale!
    let mut md_nosat_p = md_sat_p;
    md_nosat_p[9] = 0.0; // saturation OFF
    let mut md_nosat = ModDelay::new(sr, 5000.0, md_nosat_p);
    let (mn_l, _mn_r) = run_mod_delay(&mut md_nosat, &burst, &burst);
    let mn_peak = mn_l
        .iter()
        .filter(|s| s.is_finite())
        .fold(0.0f32, |m, &s| m.max(s.abs()));
    let non_finite_count = mn_l.iter().filter(|s| !s.is_finite()).count();
    eprintln!(
        "P17b feedback stability: StereoDelay(1.2)={sd_peak:.4} | ModDelay(1.15,sat=0.15)={ms_peak:.4} | ModDelay(1.15,sat=0.0) finite_peak={mn_peak:.3e} non_finite={non_finite_count}"
    );
    assert!(
        mn_peak > 100.0 || non_finite_count > 0,
        "expected ModDelay feedback=1.15 sat=0.0 to exhibit unbounded exponential growth (got peak={mn_peak})"
    );
}

#[test]
fn stereo_routing_and_ping_pong_laws() {
    let sr = 48_000.0_f32;
    let total = 3000usize;
    let mut imp_l = vec![0.0f32; total];
    let zeros = vec![0.0f32; total];
    imp_l[0] = 1.0;

    // Asymmetric times: L = 10 ms (480 samples), R = 20 ms (960 samples).
    // 1. StereoDelay with pingPong = 1.0: SWAPS left & right desired times (`desired_times` line 127)!
    //    So L-only impulse appears FIRST on L at 960 samples (20 ms, swapped!), then crosses
    //    to R and appears on R at 960 + 480 = 1440 samples, then back to L at 1440 + 960 = 2400!
    let mut sd_p = stereo_delay::defaults();
    sd_p[0] = 10.0;
    sd_p[1] = 20.0;
    sd_p[2] = 0.5;
    sd_p[7] = 1.0;
    sd_p[8] = 1.0; // pingPong ON
    let mut sd = StereoDelay::new(sr, sd_p);
    let (sd_l, sd_r) = run_stereo_delay(&mut sd, &imp_l, &zeros);
    assert!(
        sd_l[480].abs() < 1e-6,
        "StereoDelay pingPong swaps L/R times so 480 is silent"
    );
    assert!(
        sd_l[960] > 0.65,
        "StereoDelay pingPong first L echo lands at swapped R time 960"
    );
    assert!(
        sd_r[1440] > 0.30,
        "StereoDelay pingPong second echo lands on R at 960+480=1440"
    );
    assert!(
        sd_l[2400] > 0.15,
        "StereoDelay pingPong third echo lands on L at 1440+960=2400"
    );

    // 2. ModDelay with pingPong = 1.0: does NOT swap L/R delay times!
    //    So L-only impulse hits L at 480 (10 ms), routes L->R and hits R at 480+960 = 1440,
    //    then routes R->L and hits L at 1440+480 = 1920!
    let mut md_p = mod_delay::DEFAULTS;
    md_p[0] = 10.0;
    md_p[1] = 20.0;
    md_p[2] = 0.5;
    md_p[3] = 1.0; // pingPong = 1.0 (continuous cross-feedback matrix)
    md_p[6] = 0.0;
    md_p[7] = 20.0;
    md_p[8] = 20_000.0;
    md_p[9] = 0.0;
    md_p[14] = 1.0;
    md_p[16] = 0.0;
    let mut md = ModDelay::new(sr, 5000.0, md_p);
    let (md_l, md_r) = run_mod_delay(&mut md, &imp_l, &zeros);
    eprintln!(
        "P17b ModDelay pingPong (L=10ms, R=20ms): L[480]={:.5} R[480]={:.5} R[1440]={:.5} L[1920]={:.5}",
        md_l[480], md_r[480], md_r[1440], md_l[1920]
    );
    assert!(
        md_l[480] > 0.9,
        "ModDelay pingPong keeps L time=480 (no swap)"
    );
    assert!(md_r[480].abs() < 1e-5);
    assert!(
        md_r[1440] > 0.35,
        "ModDelay pingPong crosses L->R at 480+960=1440 (attenuated by 1-pole 20kHz TPT LP on unit impulse)"
    );
    assert!(
        md_l[1920] > 0.12,
        "ModDelay pingPong crosses R->L at 1440+480=1920"
    );
}

#[test]
fn tempo_change_slew_and_discontinuity_comparison() {
    let sr = 48_000.0_f32;
    let half = 24_000usize; // 0.5 s at 120 BPM, then 0.5 s at 90 BPM
    let tone: Vec<f32> = (0..half * 2)
        .map(|i| 0.4 * (std::f32::consts::TAU * 330.0 * i as f32 / sr).sin())
        .collect();

    // Helper: run CustomNode with 120 BPM for first half, then sudden step to 90 BPM.
    let measure_tempo_step = |mut node: Box<dyn CustomNode>, label: &str| -> (f32, f32) {
        let (l1, _) =
            run_custom_with_transport(node.as_mut(), sr, &tone[..half], &tone[..half], 120.0, 128);
        let (l2, _) =
            run_custom_with_transport(node.as_mut(), sr, &tone[half..], &tone[half..], 90.0, 128);
        let boundary_step = (l2[0] - l1[l1.len() - 1]).abs();
        let max_trans_step = l2[..4800]
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(l1.iter().all(|s| s.is_finite()) && l2.iter().all(|s| s.is_finite()));
        eprintln!(
            "P17b tempo 120->90 BPM {label:22}: boundary_step={boundary_step:.5} max_100ms_step={max_trans_step:.5}"
        );
        (boundary_step, max_trans_step)
    };

    // 1. ModDelay Tape mode (mode=1, 45 ms capstan slew, sync=1, div=1/8 -> 250ms -> 333.3ms).
    let mut md_tape = mod_delay_factory()
        .prepare(&CustomNodeConfig::new(), sr, 256)
        .unwrap();
    assert!(md_tape.set_parameter(4, 1.0)); // Tape
    assert!(md_tape.set_parameter(6, 0.0)); // no LFO
    assert!(md_tape.set_parameter(10, 1.0)); // sync ON
    assert!(md_tape.set_parameter(11, 5.0)); // 1/8
    assert!(md_tape.set_parameter(12, 5.0)); // 1/8
    assert!(md_tape.set_parameter(14, 1.0)); // pure wet
    md_tape.reset();
    let (tape_b, tape_m) = measure_tempo_step(md_tape, "ModDelay Tape (45ms)");

    // 2. ModDelay Crossfade mode (mode=0, 20 ms dual-head crossfade).
    let mut md_xf = mod_delay_factory()
        .prepare(&CustomNodeConfig::new(), sr, 256)
        .unwrap();
    assert!(md_xf.set_parameter(4, 0.0)); // Crossfade
    assert!(md_xf.set_parameter(6, 0.0));
    assert!(md_xf.set_parameter(10, 1.0));
    assert!(md_xf.set_parameter(11, 5.0));
    assert!(md_xf.set_parameter(12, 5.0));
    assert!(md_xf.set_parameter(14, 1.0));
    md_xf.reset();
    let (xf_b, xf_m) = measure_tempo_step(md_xf, "ModDelay Xfade (20ms)");

    // 3. StereoDelay (20 ms exponential time glide, sync=1, div=2 -> 0.5 beats = 1/8).
    let mut sd = stereo_delay_factory()
        .prepare(&CustomNodeConfig::new(), sr, 256)
        .unwrap();
    assert!(sd.set_parameter(7, 1.0)); // pure wet
    assert!(sd.set_parameter(12, 1.0)); // tempoSync ON
    assert!(sd.set_parameter(13, 2.0)); // 0.5 beats (1/8)
    assert!(sd.set_parameter(14, 2.0));
    sd.reset();
    let (sd_b, sd_m) = measure_tempo_step(sd, "StereoDelay (20ms)");

    // All three avoid hard full-scale clicks at the tempo-change boundary (< 0.15 step on 0.4-amp 330 Hz sine).
    assert!(tape_b < 0.05 && tape_m < 0.15);
    assert!(xf_b < 0.05 && xf_m < 0.15);
    assert!(sd_b < 0.05 && sd_m < 0.15);
}

#[test]
fn preset_recall_and_reset_discontinuity_and_rng_repeatability_limits() {
    let sr = 48_000.0_f32;
    let total = 8192usize;
    let tone: Vec<f32> = (0..total)
        .map(|i| 0.5 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin())
        .collect();

    // 1. ModDelay `reset()` repeatability:
    //    - With `drift == 0.0`: exact bit-for-bit identical replay after `reset()`.
    //    - With `drift > 0.0` (and `modDepthMs > 0`): `reset()` clears `wander1`/`wander2`
    //      and `lfo_phase`/`flutter_phase` but does NOT reseed `self.rng` -> replay diverges!
    let mut p_det = mod_delay::DEFAULTS;
    p_det[0] = 12.0;
    p_det[1] = 12.0;
    p_det[6] = 2.0;
    p_det[14] = 1.0;
    p_det[16] = 0.0; // drift = 0
    let mut md_det = ModDelay::new(sr, 5000.0, p_det);
    let (d1, _) = run_mod_delay(&mut md_det, &tone, &tone);
    md_det.reset();
    let (d2, _) = run_mod_delay(&mut md_det, &tone, &tone);
    let first_diff = d1.iter().zip(&d2).enumerate().find(|(_, (a, b))| a != b);
    let max_det_diff = d1
        .iter()
        .zip(&d2)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    eprintln!("P17b ModDelay drift=0 reset() diff: first={first_diff:?} max={max_det_diff:.6e}");
    // With drift=0, reset() clears all history cleanly; residual <= 1e-5 (measured ~7.15e-7)
    // comes solely from `Ring::read_glide` chunking at the power-of-two ring wrap boundary
    // because `Clock::clear()` preserves `clock.write` rather than resetting it to 0.
    assert!(
        max_det_diff < 1e-5,
        "ModDelay with drift=0 must replay within 1e-5 across reset() (got {max_det_diff})"
    );

    let mut p_rng = p_det;
    p_rng[16] = 1.0; // drift = 1.0
    let mut md_rng = ModDelay::new(sr, 5000.0, p_rng);
    let (r1, _) = run_mod_delay(&mut md_rng, &tone, &tone);
    md_rng.reset();
    let (r2, _) = run_mod_delay(&mut md_rng, &tone, &tone);
    let max_rng_div = r1
        .iter()
        .zip(&r2)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    eprintln!("P17b ModDelay reset() rng divergence with drift=1.0: max_abs_diff={max_rng_div:.5}");
    assert!(
        max_rng_div > 1e-4,
        "documented limit: ModDelay::reset() does not reseed rng, so drift>0 replays diverge"
    );

    // 2. Hard reset() mid-tail produces an immediate silence cut (no fade-out).
    let mut md_cut = ModDelay::new(sr, 5000.0, p_det);
    let (pre_l, _) = run_mod_delay(&mut md_cut, &tone, &tone);
    let last_active = pre_l[pre_l.len() - 1];
    md_cut.reset();
    let zeros = vec![0.0f32; 256];
    let (post_l, _) = run_mod_delay(&mut md_cut, &zeros, &zeros);
    assert!(
        post_l.iter().all(|&s| s == 0.0),
        "reset() clears echo tail immediately to exact 0.0 (hard cut from {last_active:.4})"
    );

    // 3. Preset recall on StereoDelay: transitioning into dormant bypass (`mix=0, feedback=0, crossfeed=0`)
    //    invokes `self.reset()` internally (lines 145-148), erasing any stored delay tail!
    let mut sd_p = stereo_delay::defaults();
    sd_p[0] = 20.0;
    sd_p[1] = 20.0;
    sd_p[2] = 0.7;
    sd_p[7] = 1.0;
    let mut sd = StereoDelay::new(sr, sd_p);
    let _ = run_stereo_delay(&mut sd, &tone, &tone);
    // Recall a "bypassed" preset (mix=0, fb=0, cross=0) for 100 ms so smoothers settle into dormant_bypass.
    assert!(sd.set_parameter(2, 0.0));
    assert!(sd.set_parameter(3, 0.0));
    assert!(sd.set_parameter(7, 0.0));
    let sil_settle = vec![0.0f32; 8192];
    let _ = run_stereo_delay(&mut sd, &sil_settle, &sil_settle);
    // Restore mix=1.0: tail was wiped by dormant_bypass reset.
    assert!(sd.set_parameter(7, 1.0));
    let (after_l, _) = run_stereo_delay(&mut sd, &zeros, &zeros);
    assert!(
        after_l.iter().all(|&s| s == 0.0),
        "StereoDelay dormant_bypass transition clears ring history via reset()"
    );
}
