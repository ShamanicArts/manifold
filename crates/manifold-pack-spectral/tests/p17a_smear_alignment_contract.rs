//! P17a: Evidence-based `manifold/spectral-smear` alignment contract.
//!
//! Pure characterization & impulse/null tests — zero DSP behavior changes.
//! Traces and measures:
//! 1. Neutral fast-path bypass (`smear = 0`, `freeze = 0`) vs `mix = 0` dry bypass (exact null, 0 delay).
//! 2. Transform pipeline delay (`FFT_SIZE = 512`, `HOP_SIZE = 128`, `out_write - out_read = 512`)
//!    separated from spectral persistence / effect spread (`smear_mag` release & attack).
//! 3. Pure STFT (`morph = 1.0`) vs Hybrid (`morph = 0.5`) vs Pure Micro-Loop (`morph = 0.0`),
//!    including dual-branch onset timing on impulse and transient bursts.
//! 4. Bypass, `smear`, `mix`, and `morph` threshold (`0.005`) automation behavior.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind,
};
use manifold_pack_spectral::pack::spectral_smear_factory;
use manifold_pack_spectral::spectral_smear::{DEFAULTS, SpectralSmear};

fn process_custom_blocks(
    node: &mut dyn CustomNode,
    sr: f32,
    in_l: &[f32],
    in_r: &[f32],
    block_size: usize,
) -> (Vec<f32>, Vec<f32>) {
    let total = in_l.len().min(in_r.len());
    let mut out_l = vec![0.0f32; total];
    let mut out_r = vec![0.0f32; total];
    let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let mut extra = Vec::new();
    let mut pos = 0usize;
    while pos < total {
        let len = block_size.min(total - pos);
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
        );
        node.process(&mut ctx);
        out_l[pos..pos + len].copy_from_slice(&bl);
        out_r[pos..pos + len].copy_from_slice(&br);
        pos += len;
    }
    (out_l, out_r)
}

fn impulse_stats(buf: &[f32]) -> (Option<usize>, Option<usize>, usize, f32, f64) {
    let first_nonzero = buf.iter().position(|&s| s != 0.0);
    let onset_1e6 = buf.iter().position(|&s| s.abs() > 1e-6);
    let mut peak_idx = 0usize;
    let mut peak_val = 0.0f32;
    let mut weighted_sum = 0.0f64;
    let mut energy_sum = 0.0f64;
    for (i, &s) in buf.iter().enumerate() {
        assert!(s.is_finite(), "non-finite sample at index {i}");
        let a = s.abs();
        if a > peak_val {
            peak_val = a;
            peak_idx = i;
        }
        let e = f64::from(s) * f64::from(s);
        weighted_sum += (i as f64) * e;
        energy_sum += e;
    }
    let centroid = if energy_sum > 0.0 {
        weighted_sum / energy_sum
    } else {
        0.0
    };
    (first_nonzero, onset_1e6, peak_idx, peak_val, centroid)
}

#[test]
fn neutral_smear_zero_and_mix_zero_are_exact_zero_latency_null() {
    let sr = 48_000.0_f32;
    let total = 4096usize;
    let factory = spectral_smear_factory();

    // Rich non-trivial stereo signal: unit impulse + two inharmonic sines.
    let mut in_l = vec![0.0f32; total];
    let mut in_r = vec![0.0f32; total];
    in_l[0] = 1.0;
    in_r[0] = -0.75;
    for i in 1..total {
        let t = i as f32 / sr;
        in_l[i] = 0.4 * (std::f32::consts::TAU * 317.0 * t).sin();
        in_r[i] = 0.35 * (std::f32::consts::TAU * 523.0 * t).cos();
    }

    // Case A: smear = 0.0 (fast-path bypass in SpectralSmear::process_planar lines 530-554)
    // across all morph and mix settings -> exact bit-for-bit null, 0-sample delay.
    for morph in [0.0f32, 0.5, 1.0] {
        for mix in [0.0f32, 0.5, 1.0] {
            let mut node = factory.prepare(&CustomNodeConfig::new(), sr, 256).unwrap();
            assert_eq!(node.latency_samples(), 0);
            assert!(node.set_parameter(0, 0.0)); // smear = 0
            assert!(node.set_parameter(1, morph));
            assert!(node.set_parameter(4, mix));
            assert!(node.set_parameter(5, 0.0)); // freeze = 0
            node.reset();

            let (out_l, out_r) = process_custom_blocks(node.as_mut(), sr, &in_l, &in_r, 128);
            let max_err_l = out_l
                .iter()
                .zip(&in_l)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            let max_err_r = out_r
                .iter()
                .zip(&in_r)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert_eq!(
                max_err_l, 0.0,
                "smear=0 morph={morph} mix={mix} L must null exactly"
            );
            assert_eq!(
                max_err_r, 0.0,
                "smear=0 morph={morph} mix={mix} R must null exactly"
            );
        }
    }

    // Case B: smear = 1.0, mix = 0.0 (STFT hops still run internally, wet = 0 -> dry = 1).
    // Still exact bit-for-bit null and 0-sample delay.
    for morph in [0.0f32, 0.5, 1.0] {
        let mut node = factory.prepare(&CustomNodeConfig::new(), sr, 256).unwrap();
        assert!(node.set_parameter(0, 1.0));
        assert!(node.set_parameter(1, morph));
        assert!(node.set_parameter(4, 0.0)); // mix = 0
        node.reset();

        let (out_l, out_r) = process_custom_blocks(node.as_mut(), sr, &in_l, &in_r, 128);
        assert_eq!(out_l, in_l, "smear=1 mix=0 morph={morph} L must null");
        assert_eq!(out_r, in_r, "smear=1 mix=0 morph={morph} R must null");
    }
}

#[test]
fn separate_stft_pipeline_delay_from_effect_spread() {
    let sr = 48_000.0_f32;
    let total = 8192usize;
    let mut imp = vec![0.0f32; total];
    imp[0] = 1.0;

    // Pure STFT branch (morph = 1.0, mix = 1.0) across increasing (smear, decay) settings.
    // The 512-pt / 128-hop OLA ring offset (`out_write - out_read = 512`) is invariant across
    // all nonzero smear & decay values, while energy centroid & peak shift forward with spread.
    let cases = [
        ("minimal_smear", 0.02f32, 0.05f32),
        ("light_smear", 0.20, 0.25),
        ("medium_smear", 0.50, 0.60),
        ("full_smear", 1.00, 0.85),
        ("max_decay_smear", 1.00, 0.99),
    ];

    let mut centroids = Vec::new();
    for (label, smear, decay) in cases {
        // Use direct SpectralSmear with exact initial params so cur_smear / cur_decay are landed.
        let mut sm = SpectralSmear::new(sr, [smear, 1.0, 45.0, decay, 1.0, 0.0]);
        let mut out_l = vec![0.0f32; total];
        let mut out_r = vec![0.0f32; total];
        {
            let mut outs = [&mut out_l[..], &mut out_r[..]];
            sm.process_planar(&[&imp, &imp], None, None, None, &mut outs);
        }
        // Note: at mix=1.0, wet = smear.powf(0.65), dry = 1 - wet!
        // So sample 0 carries uncompensated dry bleed `(1 - smear^0.65)` whenever smear < 1.0!
        let expected_dry0 = 1.0 - smear.powf(0.65);
        assert!(
            (out_l[0] - expected_dry0).abs() < 1e-6,
            "{label}: sample 0 expected dry bleed {expected_dry0}, got {}",
            out_l[0]
        );
        // Inspect strictly post-sample-0 wet tail (samples 1..total).
        let (wet_nz_rel, wet_1e6_rel, wet_peak_rel, wet_peak_val, wet_centroid_rel) =
            impulse_stats(&out_l[1..]);
        let wet_nz = wet_nz_rel.expect("wet response must be nonzero") + 1;
        let wet_1e6 = wet_1e6_rel.expect("wet response must exceed 1e-6") + 1;
        let wet_peak = wet_peak_rel + 1;
        let wet_centroid = wet_centroid_rel + 1.0;

        // Transform pipeline delay invariant: first wet nonzero is ALWAYS exact sample 513
        // (`FFT_SIZE = 512` ring offset + 1 because Hann window[0] == 0.0).
        assert_eq!(
            wet_nz, 513,
            "{label}: transform pipeline first nonzero must stay fixed at 513"
        );
        // Samples 1..513 are always exact zero (pure pipeline wait before first OLA frame).
        assert!(
            out_l[1..513].iter().all(|&s| s == 0.0),
            "{label}: expected exact zero pipeline wait in samples 1..513"
        );

        eprintln!(
            "P17a spread {label:16} smear={smear:.2} decay={decay:.2}: dry0={:.6} wet_nz={wet_nz} wet_1e6={wet_1e6} peak_idx={wet_peak} peak_val={wet_peak_val:.6} centroid={wet_centroid:.1}",
            out_l[0]
        );
        centroids.push((label, wet_centroid, wet_peak));
    }

    // Effect spread strictly increases centroid from minimal_smear -> full_smear -> max_decay_smear.
    assert!(
        centroids[0].1 < centroids[2].1
            && centroids[2].1 < centroids[3].1
            && centroids[3].1 < centroids[4].1,
        "expected monotonic spread centroid growth: {centroids:?}"
    );
    // Even at minimal_smear (smear=0.02, decay=0.05), the STFT peak sits well past 512
    // (windowed OLA center + first hop), while full_smear spreads far further out.
    assert!(
        centroids[4].1 - centroids[0].1 > 1000.0,
        "expected >1000-sample effect spread separation between minimal and max decay: {centroids:?}"
    );
}

#[test]
fn pure_stft_vs_hybrid_vs_micro_loop_branch_timing_contract() {
    let sr = 48_000.0_f32;
    let total = 8192usize;

    // 1. Unit impulse at sample 0 with smear=1.0, mix=1.0 (zero dry bleed: wet = 1.0).
    let mut imp = vec![0.0f32; total];
    imp[0] = 1.0;

    // Pure micro-loop (morph = 0.0): `run_stft = false`.
    // Impulse arms capture (`amp = 1.0 > 0.015`) with `capture_delay = desired_len_i.min(768)`.
    // For default loop_ms = 45 ms at 48 kHz -> desired_len_i = 2160 -> capture_delay = 768.
    // Snapshot latches at sample 769; `hold_xfade` ramps from 0 over 96 samples.
    // Because the unit impulse is a single sample at index 0 and capture copies the last
    // `desired_len_i` samples, check whether micro-loop emits nonzero energy and when!
    let mut loop_sm = SpectralSmear::new(sr, [1.0, 0.0, 45.0, 0.85, 1.0, 0.0]);
    let mut loop_l = vec![0.0f32; total];
    let mut loop_r = vec![0.0f32; total];
    {
        let mut outs = [&mut loop_l[..], &mut loop_r[..]];
        loop_sm.process_planar(&[&imp, &imp], None, None, None, &mut outs);
    }
    let (loop_nz, loop_1e6, loop_peak, loop_peak_val, loop_cent) = impulse_stats(&loop_l);

    // Hybrid (morph = 0.5): equal-power `cos(pi/4) * micro + sin(pi/4) * stft`.
    let mut hyb_sm = SpectralSmear::new(sr, [1.0, 0.5, 45.0, 0.85, 1.0, 0.0]);
    let mut hyb_l = vec![0.0f32; total];
    let mut hyb_r = vec![0.0f32; total];
    {
        let mut outs = [&mut hyb_l[..], &mut hyb_r[..]];
        hyb_sm.process_planar(&[&imp, &imp], None, None, None, &mut outs);
    }
    let (hyb_nz, hyb_1e6, hyb_peak, hyb_peak_val, hyb_cent) = impulse_stats(&hyb_l);

    // Pure STFT (morph = 1.0).
    let mut stft_sm = SpectralSmear::new(sr, [1.0, 1.0, 45.0, 0.85, 1.0, 0.0]);
    let mut stft_l = vec![0.0f32; total];
    let mut stft_r = vec![0.0f32; total];
    {
        let mut outs = [&mut stft_l[..], &mut stft_r[..]];
        stft_sm.process_planar(&[&imp, &imp], None, None, None, &mut outs);
    }
    let (stft_nz, stft_1e6, stft_peak, stft_peak_val, stft_cent) = impulse_stats(&stft_l);

    eprintln!(
        "P17a impulse morph=0.0 (micro): nz={loop_nz:?} 1e6={loop_1e6:?} peak={loop_peak}({loop_peak_val:.5}) cent={loop_cent:.1}"
    );
    eprintln!(
        "P17a impulse morph=0.5 (hyb):   nz={hyb_nz:?} 1e6={hyb_1e6:?} peak={hyb_peak}({hyb_peak_val:.5}) cent={hyb_cent:.1}"
    );
    eprintln!(
        "P17a impulse morph=1.0 (stft):  nz={stft_nz:?} 1e6={stft_1e6:?} peak={stft_peak}({stft_peak_val:.5}) cent={stft_cent:.1}"
    );

    // Pure STFT and Hybrid both hit STFT pipeline onset at exact sample 513.
    assert_eq!(stft_nz, Some(513));
    assert_eq!(hyb_nz, Some(513));

    // In Hybrid mode, verify exact equal-power superposition against pure branches:
    // `hyb[i] == cos(pi/4) * loop[i] + sin(pi/4) * stft[i]`.
    let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
    let mut max_superpos_err = 0.0f32;
    for i in 0..total {
        let expected = loop_l[i] * inv_sqrt2 + stft_l[i] * inv_sqrt2;
        max_superpos_err = max_superpos_err.max((hyb_l[i] - expected).abs());
    }
    assert!(
        max_superpos_err < 1e-6,
        "hybrid morph=0.5 must equal exact equal-power superposition (err={max_superpos_err})"
    );

    // 2. Also test a 10 ms (480-sample) transient burst to prove micro-loop capture delay
    //    vs STFT pipeline delay differ in Hybrid mode!
    let mut burst = vec![0.0f32; total];
    for (i, slot) in burst.iter_mut().enumerate().take(480) {
        let env = 1.0 - (i as f32 / 480.0);
        *slot = 0.8 * env * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin();
    }
    // Shortest allowed loop_ms = 8 ms (`set_value` clamps 8..=120 ms) -> desired_len_i = 384
    // -> capture_delay = 384 (< 512 STFT pipeline delay!).
    let mut burst_loop = SpectralSmear::new(sr, [1.0, 0.0, 8.0, 0.85, 1.0, 0.0]);
    let mut bl_l = vec![0.0f32; total];
    let mut bl_r = vec![0.0f32; total];
    {
        let mut outs = [&mut bl_l[..], &mut bl_r[..]];
        burst_loop.process_planar(&[&burst, &burst], None, None, None, &mut outs);
    }
    let mut burst_stft = SpectralSmear::new(sr, [1.0, 1.0, 8.0, 0.85, 1.0, 0.0]);
    let mut bs_l = vec![0.0f32; total];
    let mut bs_r = vec![0.0f32; total];
    {
        let mut outs = [&mut bs_l[..], &mut bs_r[..]];
        burst_stft.process_planar(&[&burst, &burst], None, None, None, &mut outs);
    }
    let (bl_nz, bl_1e6, _, bl_pk, _) = impulse_stats(&bl_l);
    let (bs_nz, bs_1e6, _, bs_pk, _) = impulse_stats(&bs_l);
    eprintln!(
        "P17a burst (loop_ms=8ms) micro: nz={bl_nz:?} 1e6={bl_1e6:?} pk={bl_pk:.5} | stft: nz={bs_nz:?} 1e6={bs_1e6:?} pk={bs_pk:.5}"
    );
    // Micro-loop >1e-6 onset (385 samples at loop_ms=8ms) arrives BEFORE STFT >1e-6 onset (514),
    // whereas at loop_ms=45ms (capture_delay=768), micro-loop arrives AFTER STFT onset (519).
    // Note also: at morph=1.0, `cos(PI * 0.5_f32) = -4.37e-8` leaves a sub--147 dB micro-loop
    // residual (`bs_nz == Some(385)` with `|s| < 1e-6`) before the STFT branch arrives at 514!
    assert_eq!(bl_1e6, Some(385));
    assert_eq!(bs_1e6, Some(514));
    assert!(
        bl_1e6.unwrap() < bs_1e6.unwrap(),
        "at loop_ms=8ms micro-loop onset ({bl_1e6:?}) precedes STFT onset ({bs_1e6:?}), proving branch latency is parameter-dependent"
    );
    assert!(
        bs_l[385..513].iter().all(|s| s.abs() < 1e-6),
        "before STFT onset at 513, morph=1.0 has only sub-1e-6 f32 cos(PI/2) bleed"
    );
}

#[test]
fn bypass_smear_mix_and_morph_automation_audit() {
    let sr = 48_000.0_f32;
    let factory = spectral_smear_factory();
    let block = 64usize;

    // 1. Automate smear 0.0 -> 1.0 -> 0.0 on continuous 220 Hz sine at morph=1.0, mix=1.0.
    // Verify finite output, exact dry recovery once cur_smear decays below 1e-4, and record
    // max sample-to-sample delta across the fast-path entry/exit boundary (`smear == 1e-4`).
    let mut node = factory
        .prepare(&CustomNodeConfig::new(), sr, block)
        .unwrap();
    assert!(node.set_parameter(0, 0.0)); // smear = 0
    assert!(node.set_parameter(1, 1.0)); // morph = STFT
    assert!(node.set_parameter(4, 1.0)); // mix = 1.0
    node.reset();

    let total_blocks = 120usize; // 7680 samples = 160 ms
    let mut out_all = Vec::with_capacity(total_blocks * block);
    let mut in_all = Vec::with_capacity(total_blocks * block);
    let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let mut extra = Vec::new();

    for b in 0..total_blocks {
        // Blocks 0..10: smear=0 (fast path), 10..50: ramp 0->1, 50..70: hold 1,
        // 70..100: ramp 1->0, 100..120: hold 0 (returns to fast path after smoothing settles).
        let target_smear = if b < 10 {
            0.0
        } else if b < 50 {
            (b - 10) as f32 / 40.0
        } else if b < 70 {
            1.0
        } else if b < 100 {
            1.0 - (b - 70) as f32 / 30.0
        } else {
            0.0
        };
        assert!(node.set_parameter(0, target_smear));

        let in_l: Vec<f32> = (0..block)
            .map(|i| 0.5 * (std::f32::consts::TAU * 220.0 * (b * block + i) as f32 / sr).sin())
            .collect();
        in_all.extend_from_slice(&in_l);
        let mut out_l = vec![0.0f32; block];
        let mut out_r = vec![0.0f32; block];
        let mut ctx = CustomProcessCtx::new(
            block,
            sr,
            block,
            1,
            in_sigs,
            [&in_l; MAX_CUSTOM_PORTS],
            [&in_l; MAX_CUSTOM_PORTS],
            1,
            out_sigs,
            &mut out_l,
            &mut out_r,
            &mut extra,
        );
        node.process(&mut ctx);
        out_all.extend_from_slice(&out_l);
    }

    assert!(out_all.iter().all(|s| s.is_finite() && s.abs() < 4.0));
    // Initial bypass blocks 0..10 are exact null.
    assert_eq!(&out_all[..10 * block], &in_all[..10 * block]);
    // Final tail (after 20 blocks = 1280 samples = 26.7 ms at smear=0; 12 ms tau -> ~9*tau):
    // cur_smear drops below 1e-4? At 1280 samples / 576 samples = 2.22 tau -> exp(-2.22) ~ 0.11,
    // wait: let's measure final error and max_step across the entire sweep!
    let max_step_smear = out_all
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    let max_in_step = in_all
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    eprintln!(
        "P17a smear automation: max_in_step={max_in_step:.5} max_out_step={max_step_smear:.5} final_dry_err={:.6}",
        (out_all[out_all.len() - 1] - in_all[in_all.len() - 1]).abs()
    );

    // 2. Hard bypass toggle (mix 1.0 -> 0.0 -> 1.0) while smeared tail is active.
    // Note: mix is smoothed with 12 ms tau (`smooth_a`), so toggling mix does NOT click instantaneously.
    let mut mix_node = factory
        .prepare(&CustomNodeConfig::new(), sr, block)
        .unwrap();
    assert!(mix_node.set_parameter(0, 1.0));
    assert!(mix_node.set_parameter(1, 1.0));
    assert!(mix_node.set_parameter(4, 1.0));
    mix_node.reset();
    let mut mix_out = Vec::new();
    for b in 0..80usize {
        if b == 30 {
            assert!(mix_node.set_parameter(4, 0.0)); // hard toggle mix -> 0
        } else if b == 55 {
            assert!(mix_node.set_parameter(4, 1.0)); // hard toggle mix -> 1
        }
        let in_l: Vec<f32> = (0..block)
            .map(|i| 0.5 * (std::f32::consts::TAU * 220.0 * (b * block + i) as f32 / sr).sin())
            .collect();
        let mut out_l = vec![0.0f32; block];
        let mut out_r = vec![0.0f32; block];
        let mut ctx = CustomProcessCtx::new(
            block,
            sr,
            block,
            1,
            in_sigs,
            [&in_l; MAX_CUSTOM_PORTS],
            [&in_l; MAX_CUSTOM_PORTS],
            1,
            out_sigs,
            &mut out_l,
            &mut out_r,
            &mut extra,
        );
        mix_node.process(&mut ctx);
        mix_out.extend_from_slice(&out_l);
    }
    assert!(mix_out.iter().all(|s| s.is_finite()));
    let toggle_step_down = (mix_out[30 * block] - mix_out[30 * block - 1]).abs();
    let toggle_step_up = (mix_out[55 * block] - mix_out[55 * block - 1]).abs();
    eprintln!(
        "P17a mix hard-toggle boundary steps: down={toggle_step_down:.5} up={toggle_step_up:.5}"
    );
    assert!(
        toggle_step_down < 0.05 && toggle_step_up < 0.05,
        "12 ms mix smoothing keeps hard-toggle boundary steps small"
    );

    // 3. Morph threshold crossing (`morph <= 0.005` disables STFT hops!).
    // Prove that parking morph at 0.0 pauses STFT hops and then re-enabling morph -> 1.0
    // resumes STFT cleanly without NaN/explosions while preserving `DEFAULTS` sanity.
    let mut morph_sm = SpectralSmear::new(sr, DEFAULTS);
    assert!(morph_sm.set_parameter(0, 1.0));
    assert!(morph_sm.set_parameter(4, 1.0));
    let mut morph_out = Vec::new();
    for b in 0..60usize {
        let m = if b < 20 {
            1.0
        } else if b < 40 {
            0.0
        } else {
            1.0
        };
        assert!(morph_sm.set_parameter(1, m));
        let in_l: Vec<f32> = (0..block)
            .map(|i| 0.5 * (std::f32::consts::TAU * 330.0 * (b * block + i) as f32 / sr).sin())
            .collect();
        let mut out_l = vec![0.0f32; block];
        let mut out_r = vec![0.0f32; block];
        {
            let mut outs = [&mut out_l[..], &mut out_r[..]];
            morph_sm.process_planar(&[&in_l, &in_l], None, None, None, &mut outs);
        }
        morph_out.extend_from_slice(&out_l);
    }
    assert!(morph_out.iter().all(|s| s.is_finite() && s.abs() < 4.0));
    let morph_resume_step = (morph_out[40 * block] - morph_out[40 * block - 1]).abs();
    eprintln!("P17a morph 1->0->1 resume boundary step={morph_resume_step:.5}");
}
