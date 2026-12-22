//! P104–107 (Batch 2 of Wave P100–107):
//! - `P104–105`: Hard-left and hard-right source isolation through the five-control `Granulator`
//!   cloud (`grainSize`, `density`, `position`, `pitch`, `spray`), unequal stereo peak ratio
//!   preservation, and exact mono cancellation (`(L + R) * 0.5 == 0.0`) on phase-inverted
//!   (`R = -L`) stereo sources.
//! - `P106–107`: Retain vs release cloud gates with a silent crop (both all-zero source and
//!   silent sub-range crop inside a nonzero source) followed by nonzero source replacement
//!   (`try_install_shared_source`), quantifying the exact first nonzero block and sample index
//!   (both default delayed onset and opt-in `immediate_first_grain`) and proving zero prior
//!   generation leakage across loud Gen-1 -> silent Gen-2 and loud Hard-L Gen-1 -> Hard-R Gen-2.
//!
//! Pure upstream test evidence: zero production/DSP/ABI/pin changes, synthetic signals only,
//! zero new fixtures, zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, Granulator, GranulatorBehavior, SharedStereoSource,
};

const SR: f32 = 48_000.0;
const BLOCK: usize = 256;

fn fnv1a_stereo(l: &[f32], r: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (&a, &b) in l.iter().zip(r.iter()) {
        for v in [a, b] {
            for byte in v.to_bits().to_le_bytes() {
                h ^= byte as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    h
}

fn peak_and_rms(s: &[f32]) -> (f32, f32) {
    let mut peak = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    for &v in s {
        assert!(v.is_finite());
        peak = peak.max(v.abs());
        sum_sq += (v as f64) * (v as f64);
    }
    (peak, (sum_sq / s.len().max(1) as f64).sqrt() as f32)
}

fn make_source(frames: usize, f: impl Fn(usize) -> (f32, f32)) -> SharedStereoSource {
    let mut interleaved = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let (l, r) = f(i);
        interleaved.push(l);
        interleaved.push(r);
    }
    SharedStereoSource::from_interleaved(&interleaved, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid synthetic stereo source")
}

fn five_control_params(pitch_st: f32) -> [f32; 11] {
    let mut p = DEFAULTS;
    p[0] = 64.0; // grainSize ms
    p[1] = 32.0; // density Hz (interval = 1500 samples @ 48 kHz)
    p[2] = 0.30; // position
    p[3] = pitch_st; // pitch semitones
    p[4] = 0.22; // spray
    p[5] = 1.0; // wetMix = 1.0 (retained active gate)
    p[7] = 0.0; // default Hann
    p[8] = 1.0; // Source mode enabled
    p[9] = 0.0; // regionStart
    p[10] = 1.0; // regionEnd
    p
}

fn render_blocks(gran: &mut Granulator, num_blocks: usize) -> (Vec<f32>, Vec<f32>) {
    let total = num_blocks * BLOCK;
    let z = [0.0_f32; BLOCK];
    let mut ol = vec![0.0_f32; total];
    let mut or = vec![0.0_f32; total];
    for b in 0..num_blocks {
        let s = b * BLOCK;
        gran.process_planar([&z, &z], [&mut ol[s..s + BLOCK], &mut or[s..s + BLOCK]]);
    }
    (ol, or)
}

#[test]
fn p104_p105_stereo_isolation_unequal_peaks_and_mono_cancellation() {
    let src_frames = 24_000usize; // 0.5 s @ 48 kHz
    let tone = |i: usize, hz: f32| -> f32 {
        let t = i as f32 / SR;
        0.55 * (std::f32::consts::TAU * hz * t).sin()
            + 0.25 * (std::f32::consts::TAU * (hz * 2.0) * t).sin()
    };

    let src_hard_l = make_source(src_frames, |i| (tone(i, 220.0), 0.0));
    let src_hard_r = make_source(src_frames, |i| (0.0, tone(i, 220.0)));
    let src_unequal = make_source(src_frames, |i| (tone(i, 220.0), 0.25 * tone(i, 220.0)));
    let src_anti = make_source(src_frames, |i| {
        let s = tone(i, 220.0);
        (s, -s)
    });

    // Run 96 blocks = 24,576 frames (~0.512 s) with non-trivial 5-control cloud (+3 st pitch, 0.22 spray).
    let params = five_control_params(3.0);
    let behavior = GranulatorBehavior {
        reset_seed: Some(12345),
        immediate_first_grain: false,
    };

    let run_src = |src: SharedStereoSource| {
        let mut g = Granulator::new_source_only(SR, params, src)
            .expect("gran")
            .with_behavior(behavior);
        render_blocks(&mut g, 96)
    };

    // 1. Hard-Left isolation: R must be bit-exact 0.0 across all 24,576 samples.
    let (hl_l, hl_r) = run_src(src_hard_l);
    let (hl_lp, hl_lr) = peak_and_rms(&hl_l);
    let (hl_rp, hl_rr) = peak_and_rms(&hl_r);
    assert!(hl_lp > 0.2 && hl_lr > 0.05);
    assert_eq!(hl_rp, 0.0, "hard-left source must have zero R bleed");
    assert_eq!(hl_rr, 0.0);

    // 2. Hard-Right isolation: L must be bit-exact 0.0, and R must match Hard-Left's L bit-for-bit!
    let (hr_l, hr_r) = run_src(src_hard_r);
    let (hr_lp, hr_lr) = peak_and_rms(&hr_l);
    let (hr_rp, hr_rr) = peak_and_rms(&hr_r);
    assert_eq!(hr_lp, 0.0, "hard-right source must have zero L bleed");
    assert_eq!(hr_lr, 0.0);
    assert_eq!(
        hr_r.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        hl_l.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        "hard-right R must match hard-left L bit-identically"
    );

    // 3. Unequal stereo peaks (L = 1.0x, R = 0.25x): linear per-channel preservation => exact 4.000x ratio.
    let (uq_l, uq_r) = run_src(src_unequal);
    let (uq_lp, uq_lr) = peak_and_rms(&uq_l);
    let (uq_rp, uq_rr) = peak_and_rms(&uq_r);
    let peak_ratio = uq_lp / uq_rp;
    let rms_ratio = uq_lr / uq_rr;
    assert!((peak_ratio - 4.0).abs() < 1e-5);
    assert!((rms_ratio - 4.0).abs() < 1e-5);

    // 4. Mono cancellation (R = -L): both L and R have full cloud energy, yet `(L + R) * 0.5 == 0.0` exact!
    let (an_l, an_r) = run_src(src_anti);
    let (an_lp, an_lr) = peak_and_rms(&an_l);
    let (an_rp, an_rr) = peak_and_rms(&an_r);
    let mono_max = an_l
        .iter()
        .zip(&an_r)
        .fold(0.0_f32, |acc, (&a, &b)| acc.max(((a + b) * 0.5).abs()));
    assert!(an_lp > 0.2 && an_rp > 0.2 && (an_lp - an_rp).abs() == 0.0);
    assert_eq!(
        mono_max, 0.0,
        "phase-inverted stereo source must cancel to exact 0.0 in mono sum"
    );

    println!(
        "P104_ISOLATION hard_L=(Lp={hl_lp:.5}, Lrms={hl_lr:.5}, Rp={hl_rp:.1e}) hard_R=(Lp={hr_lp:.1e}, Rp={hr_rp:.5}, Rrms={hr_rr:.5}) hL={:#018x} hR={:#018x}",
        fnv1a_stereo(&hl_l, &hl_r),
        fnv1a_stereo(&hr_l, &hr_r)
    );
    println!(
        "P105_UNEQUAL_AND_MONO unequal=(Lp={uq_lp:.5}, Rp={uq_rp:.5}, peak_ratio={peak_ratio:.6}x, rms_ratio={rms_ratio:.6}x, h={:#018x}) anti_phase=(Lp={an_lp:.5}, Lrms={an_lr:.5}, Rp={an_rp:.5}, Rrms={an_rr:.5}, mono_sum_max={mono_max:.1e}, h={:#018x})",
        fnv1a_stereo(&uq_l, &uq_r),
        fnv1a_stereo(&an_l, &an_r)
    );
}

#[test]
fn p106_p107_retain_release_gates_silent_crop_swap_and_zero_prior_gen_leakage() {
    let src_frames = 24_000usize;
    let tone = |i: usize, hz: f32| -> f32 {
        let t = i as f32 / SR;
        0.70 * (std::f32::consts::TAU * hz * t).sin()
    };

    // Source 0: silent first quarter [0.0, 0.25), loud second half [0.50, 1.0) -> tests silent crop!
    let src_silent_prefix = make_source(src_frames, |i| {
        if i < src_frames / 2 {
            (0.0, 0.0)
        } else {
            let s = tone(i, 330.0);
            (s, s)
        }
    });
    // Source 1: loud Hard-Left 220 Hz (Gen 1)
    let src_gen1_left = make_source(src_frames, |i| (tone(i, 220.0), 0.0));
    // Source 2: loud Hard-Right 660 Hz (Gen 2, orthogonal channel + pitch)
    let src_gen2_right = make_source(src_frames, |i| (0.0, tone(i, 660.0)));
    // Source 3: all-zero silent source
    let src_all_zero = make_source(src_frames, |_| (0.0, 0.0));

    let first_nz = |l: &[f32], r: &[f32]| -> Option<(usize, usize, usize)> {
        (0..l.len())
            .find(|&i| l[i] != 0.0 || r[i] != 0.0)
            .map(|idx| (idx / BLOCK, idx % BLOCK, idx))
    };

    // --- Part A (P106): Silent crop [0.0, 0.25] -> nonzero source replacement under RETAINED gate ---
    // Compare default delayed onset (`immediate_first_grain: false`) vs opt-in immediate (`true`).
    let mut p_crop = five_control_params(0.0);
    p_crop[9] = 0.0;
    p_crop[10] = 0.25; // strictly inside the silent prefix of `src_silent_prefix`!

    let run_silent_crop_then_replace = |immediate: bool| {
        let mut g = Granulator::new_source_only(SR, p_crop, src_silent_prefix.clone())
            .expect("gran")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(12345),
                immediate_first_grain: immediate,
            });
        // Run 16 blocks (4,096 frames) on the silent crop: grains spawn inside [0, 6000) -> exact 0.0!
        let (sl, sr) = render_blocks(&mut g, 16);
        assert_eq!(peak_and_rms(&sl).0, 0.0);
        assert_eq!(peak_and_rms(&sr).0, 0.0);
        assert!(
            g.active_grain_count() > 0,
            "grains must be running silently inside silent crop"
        );

        // Now expand crop to full [0.0, 1.0] and replace with nonzero Gen-2 Hard-Right source while
        // gate stays RETAINED (`mode=1.0, wetMix=1.0`).
        assert!(g.set_parameter(10, 1.0));
        let displaced = g
            .try_install_shared_source(src_gen2_right.clone())
            .expect("install gen2")
            .expect("displaced silent_prefix");
        assert!(displaced.ptr_eq(&src_silent_prefix));
        assert_eq!(g.active_grain_count(), 0, "swap must clear prior grains");

        let (al, ar) = render_blocks(&mut g, 16);
        let nz = first_nz(&al, &ar).expect("expected nonzero after swap");
        assert_eq!(
            peak_and_rms(&al).0,
            0.0,
            "Gen-2 Hard-Right must have zero L output"
        );
        (nz, peak_and_rms(&ar), fnv1a_stereo(&al, &ar))
    };

    let (ret_del_nz, ret_del_r, ret_del_h) = run_silent_crop_then_replace(false);
    let (ret_imm_nz, ret_imm_r, ret_imm_h) = run_silent_crop_then_replace(true);
    // Default delayed (density=32Hz -> interval=1500, Hann env(0)=0 at 1499 -> first nonzero sample 1500 = block 5 offset 220).
    assert_eq!(ret_del_nz, (5, 220, 1500));
    // Opt-in immediate (spawns at sample 0, Hann env(0)=0 at 0 -> first nonzero sample 1 = block 0 offset 1).
    assert_eq!(ret_imm_nz, (0, 1, 1));

    // --- Part B (P106): RELEASED gate (`wetMix=0.0`) during nonzero swap -> reopened at block 4 (frame 1024) ---
    let mut p_rel = five_control_params(0.0);
    p_rel[5] = 0.0; // released cloud gate (`wetMix=0.0`, fast_dry_bypass)
    let mut g_rel = Granulator::new_source_only(SR, p_rel, src_all_zero.clone())
        .expect("gran")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain: false,
        });
    let (rl0, rr0) = render_blocks(&mut g_rel, 4);
    assert_eq!(peak_and_rms(&rl0).0, 0.0);
    assert_eq!(peak_and_rms(&rr0).0, 0.0);
    // Replace source while gate is STILL released: must remain exact 0.0 for the next 4 blocks!
    let _ = g_rel
        .try_install_shared_source(src_gen2_right.clone())
        .expect("install while released");
    let (rl1, rr1) = render_blocks(&mut g_rel, 4);
    assert_eq!(peak_and_rms(&rl1).0, 0.0);
    assert_eq!(peak_and_rms(&rr1).0, 0.0);
    assert_eq!(g_rel.active_grain_count(), 0);
    // Reopen gate (`wetMix -> 1.0`): first nonzero block must follow cleanly after reopen!
    assert!(g_rel.set_parameter(5, 1.0));
    let (rl2, rr2) = render_blocks(&mut g_rel, 16);
    let rel_reopen_nz = first_nz(&rl2, &rr2).expect("nonzero after gate reopen");
    assert_eq!(rel_reopen_nz, (5, 220, 1500));
    assert_eq!(peak_and_rms(&rl2).0, 0.0);

    // --- Part C (P107): Zero prior generation leakage across loud Gen-1 -> silent Gen-2 AND Gen-1 Hard-L -> Gen-2 Hard-R ---
    let mut g_leak_zero =
        Granulator::new_source_only(SR, five_control_params(0.0), src_gen1_left.clone())
            .expect("gran")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(12345),
                immediate_first_grain: true,
            });
    let (pre_l, pre_r) = render_blocks(&mut g_leak_zero, 16);
    assert!(peak_and_rms(&pre_l).0 > 0.2 && peak_and_rms(&pre_r).0 == 0.0);
    assert!(g_leak_zero.active_grain_count() >= 2);
    // Swap to all-zero Gen-2: must have ZERO prior Gen-1 leakage from sample 0!
    let old1 = g_leak_zero
        .try_install_shared_source(src_all_zero)
        .expect("swap to silent")
        .expect("old gen1");
    assert!(old1.ptr_eq(&src_gen1_left));
    let (post_zl, post_zr) = render_blocks(&mut g_leak_zero, 16);
    assert_eq!(peak_and_rms(&post_zl).0, 0.0);
    assert_eq!(peak_and_rms(&post_zr).0, 0.0);

    // Swap loud Gen-1 (Hard-Left 220 Hz) -> Gen-2 (Hard-Right 660 Hz) with retained gate + immediate first grain:
    let mut g_leak_ortho =
        Granulator::new_source_only(SR, five_control_params(0.0), src_gen1_left.clone())
            .expect("gran")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(12345),
                immediate_first_grain: true,
            });
    let (o_pre_l, _) = render_blocks(&mut g_leak_ortho, 16);
    assert!(peak_and_rms(&o_pre_l).0 > 0.2 && g_leak_ortho.active_grain_count() >= 2);
    let old2 = g_leak_ortho
        .try_install_shared_source(src_gen2_right)
        .expect("swap to gen2")
        .expect("old gen1");
    assert!(old2.ptr_eq(&src_gen1_left));
    let (o_post_l, o_post_r) = render_blocks(&mut g_leak_ortho, 16);
    let ortho_nz = first_nz(&o_post_l, &o_post_r).expect("gen2 active");
    assert_eq!(
        peak_and_rms(&o_post_l).0,
        0.0,
        "Gen-1 Hard-Left must have 0.0 leakage into Gen-2 Hard-Right render"
    );
    assert_eq!(ortho_nz, (0, 1, 1));
    assert!(peak_and_rms(&o_post_r).0 > 0.2);

    println!(
        "P106_SILENT_CROP_SWAP retained_delayed=(blk={}, off={}, sample={}, Rp={:.5}, h={ret_del_h:#018x}) retained_immediate=(blk={}, off={}, sample={}, Rp={:.5}, h={ret_imm_h:#018x}) released_then_reopen=(silent_while_released=0.0, reopen_blk={}, off={}, sample={})",
        ret_del_nz.0,
        ret_del_nz.1,
        ret_del_nz.2,
        ret_del_r.0,
        ret_imm_nz.0,
        ret_imm_nz.1,
        ret_imm_nz.2,
        ret_imm_r.0,
        rel_reopen_nz.0,
        rel_reopen_nz.1,
        rel_reopen_nz.2
    );
    println!(
        "P107_ZERO_PRIOR_GEN_LEAKAGE gen1_to_silent=(maxL=0.0e0, maxR=0.0e0) gen1_hardL_to_gen2_hardR=(maxL_leak=0.0e0, gen2_first_nz_blk={}, off={}, sample={}, gen2_Rp={:.5}, h={:#018x})",
        ortho_nz.0,
        ortho_nz.1,
        ortho_nz.2,
        peak_and_rms(&o_post_r).0,
        fnv1a_stereo(&o_post_l, &o_post_r)
    );
}
