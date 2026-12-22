//! P41a-c: Granulator very-short 450 ms taps vs sparse density (exact no-spawn cases),
//! pitch-ramp smoothing across 1/64/127-frame calls, and active non-finite parameter rejection.
//!
//! Covers:
//! - P41a: Short `450 ms` taps (`21,600` frames at `48 kHz`) with default onset
//!   (`immediate_first_grain = false`) across sparse densities `[1.0, 2.0, 2.22, 2.5, 4.0] Hz`:
//!   identifies the exact no-spawn cases (`density <= 2.22 Hz` where `floor(48000 / density) > 21600`
//!   -> `0` active grains, exact `0.0` output, zero invented activity) vs spawning cases (`>= 2.5 Hz`).
//! - P41b: Continuous pitch ramp (`-12 -> +12 st` updated every `64` frames) across `1`, `64`,
//!   and `127`-frame `process_planar` calls:
//!   - Split-aligned `[1]`, `[64]`, and split-aligned `[127]`: `max_sample_diff == 0.0`,
//!     `first_divergence == None` (bit-identical).
//!   - Unaligned `127`-frame block-boundary updates (snapping ramp updates to multiples of `127`
//!     instead of `64`): measures exact `first_divergence_frame` and `max_sample_diff`.
//! - P41c: Rejects `NaN`, `+inf`, and `-inf` across ALL `11` parameters (`0..11`) while a loaded
//!   `Granulator` is actively rendering grains, proving `set_parameter` returns `false`, targets
//!   remain unchanged, and rendered L/R audio is **bit-identical (`to_bits()`)** to an unmodified
//!   reference instance.
//!
//! Pure upstream test evidence: zero DSP/ABI/production changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, Granulator, GranulatorBehavior, PARAM_COUNT,
    SharedStereoSource,
};

fn make_source(sr: f32, frames: usize) -> SharedStereoSource {
    let mut pcm = vec![0.0_f32; frames * 2];
    for i in 0..frames {
        let t = i as f32 / sr;
        pcm[i * 2] = 0.40 * (std::f32::consts::TAU * 220.0 * t).sin();
        pcm[i * 2 + 1] = 0.40 * (std::f32::consts::TAU * 330.0 * t).cos();
    }
    SharedStereoSource::from_interleaved(&pcm, sr, sr, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

#[test]
fn p41a_short_450ms_taps_vs_sparse_density_exact_no_spawn_cases() {
    const SR: f32 = 48_000.0;
    const TAP_FRAMES: usize = 21_600; // exact 450 ms at 48 kHz

    let src = make_source(SR, 4096);
    let zero = vec![0.0_f32; TAP_FRAMES];
    let mut ol = vec![0.0_f32; TAP_FRAMES];
    let mut or = vec![0.0_f32; TAP_FRAMES];

    // Default onset (`immediate_first_grain = false`): first grain spawns on the sample where
    // `spawn_counter` reaches `interval = floor(SR / density)` (i.e., 0-based frame `interval - 1`).
    // For a 450 ms tap (21,600 frames):
    //   density = 1.00 Hz -> interval = 48_000 > 21_600 -> NO SPAWN (exact 0.0)
    //   density = 2.00 Hz -> interval = 24_000 > 21_600 -> NO SPAWN (exact 0.0)
    //   density = 2.22 Hz -> interval = 21_621 > 21_600 -> NO SPAWN (exact 0.0)
    //   density = 2.50 Hz -> interval = 19_200 <= 21_600 -> SPAWNS 1 grain (nonzero after 19_200)
    //   density = 4.00 Hz -> interval = 12_000 <= 21_600 -> SPAWNS 1 grain (nonzero after 12_000)
    let cases = [
        (1.00_f32, false),
        (2.00_f32, false),
        (2.22_f32, false),
        (2.50_f32, true),
        (4.00_f32, true),
    ];

    for (density, expect_spawn) in cases {
        let mut params = DEFAULTS;
        params[0] = 80.0; // grainSizeMs = 3840 frames
        params[1] = density;
        params[2] = 0.25;
        params[4] = 0.0;
        params[5] = 1.0;
        params[7] = 0.0; // Hann
        params[8] = 1.0;

        let mut g =
            Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
                reset_seed: Some(41),
                immediate_first_grain: false,
            });
        assert!(g.try_install_shared_source(src.clone()).unwrap().is_none());

        g.process_planar([&zero, &zero], [&mut ol, &mut or]);
        let peak = ol.iter().chain(&or).fold(0.0_f32, |a, &s| a.max(s.abs()));
        let active = g.active_grain_count();

        if !expect_spawn {
            assert_eq!(
                active, 0,
                "450 ms tap at sparse density={density} Hz must spawn 0 grains (no invented activity)"
            );
            assert_eq!(
                peak, 0.0,
                "450 ms tap at sparse density={density} Hz must emit exact 0.0 silence"
            );
        } else {
            let expected_interval = (SR / density) as usize;
            let first_nz = ol
                .iter()
                .zip(&or)
                .position(|(&l, &r)| l != 0.0 || r != 0.0)
                .expect("density >= 2.5 Hz must emit nonzero grain within 450 ms tap");
            // Grain spawns at 0-based frame `expected_interval - 1` (Hann(0) == 0), so first nonzero is `expected_interval`!
            assert_eq!(
                first_nz, expected_interval,
                "first nonzero sample at density={density} Hz must align with interval={expected_interval}"
            );
            assert!(peak > 0.05 && peak < 2.0);
        }
    }
}

#[test]
fn p41b_pitch_ramp_smoothing_across_1_64_127_frame_calls() {
    const SR: f32 = 48_000.0;
    const TOTAL: usize = 4096;
    const RAMP_STRIDE: usize = 64;

    let src = make_source(SR, 4096);
    let pitch_at = |frame: usize| -> f32 {
        let frac = (frame as f32 / TOTAL as f32).clamp(0.0, 1.0);
        -12.0 + 24.0 * frac
    };

    let make_g = || -> Granulator {
        let mut params = DEFAULTS;
        params[0] = 40.0;
        params[1] = 40.0;
        params[2] = 0.25;
        params[3] = -12.0;
        params[4] = 0.1;
        params[5] = 1.0;
        params[7] = 0.0;
        params[8] = 1.0;
        let mut g =
            Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
                reset_seed: Some(410),
                immediate_first_grain: true,
            });
        assert!(g.try_install_shared_source(src.clone()).unwrap().is_none());
        g
    };

    // 1. Split-aligned ramp updates every 64 samples across chunk sizes 1, 64, and split-127:
    //    MUST be bit-identical (max_diff == 0.0, first_divergence == None)!
    let run_aligned = |chunk: usize| -> (Vec<f32>, Vec<f32>) {
        let mut g = make_g();
        let zero = vec![0.0_f32; TOTAL];
        let mut ol = vec![0.0_f32; TOTAL];
        let mut or = vec![0.0_f32; TOTAL];
        let mut cursor = 0usize;
        while cursor < TOTAL {
            if cursor.is_multiple_of(RAMP_STRIDE) {
                assert!(g.set_parameter(3, pitch_at(cursor)));
            }
            let next_ramp = ((cursor / RAMP_STRIDE) + 1) * RAMP_STRIDE;
            let n = chunk.min(next_ramp - cursor).min(TOTAL - cursor);
            g.process_planar(
                [&zero[cursor..cursor + n], &zero[cursor..cursor + n]],
                [&mut ol[cursor..cursor + n], &mut or[cursor..cursor + n]],
            );
            cursor += n;
        }
        (ol, or)
    };

    let (ref1_l, ref1_r) = run_aligned(1);
    for chunk in [64usize, 127usize] {
        let (cl, cr) = run_aligned(chunk);
        let first_div =
            ref1_l
                .iter()
                .zip(&cl)
                .zip(ref1_r.iter().zip(&cr))
                .position(|((al, bl), (ar, br))| {
                    al.to_bits() != bl.to_bits() || ar.to_bits() != br.to_bits()
                });
        assert_eq!(
            first_div, None,
            "split-aligned chunk={chunk} must match 1-sample reference bit-for-bit"
        );
    }

    // 2. Unaligned 127-frame block calls (updating pitch only at multiples of 127 instead of 64):
    //    Measures exact `first_divergence_frame` and `max_sample_diff`!
    let mut g127 = make_g();
    let zero = vec![0.0_f32; TOTAL];
    let mut u127_l = vec![0.0_f32; TOTAL];
    let mut u127_r = vec![0.0_f32; TOTAL];
    let mut cursor = 0usize;
    while cursor < TOTAL {
        assert!(g127.set_parameter(3, pitch_at(cursor)));
        let n = 127usize.min(TOTAL - cursor);
        g127.process_planar(
            [&zero[cursor..cursor + n], &zero[cursor..cursor + n]],
            [
                &mut u127_l[cursor..cursor + n],
                &mut u127_r[cursor..cursor + n],
            ],
        );
        cursor += n;
    }

    let first_divergence = ref1_l
        .iter()
        .zip(&u127_l)
        .zip(ref1_r.iter().zip(&u127_r))
        .position(|((al, bl), (ar, br))| {
            al.to_bits() != bl.to_bits() || ar.to_bits() != br.to_bits()
        })
        .expect("unaligned 127-frame pitch ramp must diverge from 64-frame stepped ramp");
    let max_sample_diff = ref1_l
        .iter()
        .zip(&u127_l)
        .chain(ref1_r.iter().zip(&u127_r))
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);

    // First grain at frame 0 runs with fixed initial increment (-12 st); pitch smoothing only
    // takes effect on the NEXT spawned grain at frame 1200 (density=40 Hz -> 48000/40 = 1200)!
    assert!(
        first_divergence >= 1200,
        "pitch smoothing affects newly spawned grains at density boundary (>= 1200), first_divergence={first_divergence}"
    );
    assert!(
        max_sample_diff > 1e-4 && max_sample_diff < 2.0,
        "unaligned 127-frame ramp divergence should be measurable and bounded (max_diff={max_sample_diff})"
    );
}

#[test]
fn p41c_reject_nonfinite_parameter_sequences_while_active_matches_reference() {
    const SR: f32 = 48_000.0;
    const BLOCK: usize = 128;
    const BLOCKS: usize = 24;

    let src = make_source(SR, 4096);
    let mut params = DEFAULTS;
    params[0] = 45.0;
    params[1] = 35.0;
    params[2] = 0.35;
    params[3] = 2.0;
    params[4] = 0.25;
    params[5] = 1.0;
    params[7] = 0.0;
    params[8] = 1.0;

    let mut clean =
        Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
            reset_seed: Some(413),
            immediate_first_grain: true,
        });
    let mut attacked =
        Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
            reset_seed: Some(413),
            immediate_first_grain: true,
        });
    assert!(
        clean
            .try_install_shared_source(src.clone())
            .unwrap()
            .is_none()
    );
    assert!(attacked.try_install_shared_source(src).unwrap().is_none());

    let baseline_targets: Vec<f32> = (0..PARAM_COUNT as u32)
        .map(|id| clean.target_parameter(id).unwrap())
        .collect();

    let zero = [0.0_f32; BLOCK];
    let mut cl = [0.0_f32; BLOCK];
    let mut cr = [0.0_f32; BLOCK];
    let mut al = [0.0_f32; BLOCK];
    let mut ar = [0.0_f32; BLOCK];
    let bad_values = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
    let mut total_rejections = 0usize;
    let mut max_peak = 0.0_f32;

    for blk in 0..BLOCKS {
        // Inject non-finite values into every parameter ID (plus out-of-range ID 99) while active!
        for id in 0..PARAM_COUNT as u32 {
            let bad = bad_values[(blk + id as usize) % bad_values.len()];
            assert!(
                !attacked.set_parameter(id, bad),
                "non-finite {bad} must be rejected on param {id}"
            );
            total_rejections += 1;
            assert_eq!(
                attacked.target_parameter(id),
                Some(baseline_targets[id as usize]),
                "param {id} target mutated after rejecting {bad}"
            );
        }
        assert!(!attacked.set_parameter(99, 0.5));
        assert!(!attacked.set_parameter(99, f32::NAN));

        clean.process_planar([&zero, &zero], [&mut cl, &mut cr]);
        attacked.process_planar([&zero, &zero], [&mut al, &mut ar]);
        for i in 0..BLOCK {
            assert!(al[i].is_finite() && ar[i].is_finite());
            assert_eq!(
                cl[i].to_bits(),
                al[i].to_bits(),
                "L diverged after non-finite rejection at block {blk} sample {i}"
            );
            assert_eq!(
                cr[i].to_bits(),
                ar[i].to_bits(),
                "R diverged after non-finite rejection at block {blk} sample {i}"
            );
            max_peak = max_peak.max(al[i].abs()).max(ar[i].abs());
        }
    }

    assert_eq!(total_rejections, BLOCKS * PARAM_COUNT);
    assert!(
        max_peak > 0.10,
        "granulator must remain actively rendering grains during non-finite rejection test"
    );
}
