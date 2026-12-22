//! P36a-c: Native loaded `Granulator` parity witnesses, deterministic onset/density
//! boundaries, and subcrop `position`/`spray` coordinate mapping & edge wrap.
//!
//! Covers:
//! - P36a: Golden stereo sentinel parity witnesses (`fixtures/granular_loaded_crop_parity_v1.json`)
//!   for exact `2 / 3 / 4`-target-frame loaded crops across `44.1 -> 48 kHz` and `96 -> 44.1 kHz`
//!   (pre-cropped before resample so zero resampler boundary bleed occurs).
//! - P36b: Deterministic onset for first vs retriggered notes (`immediate_first_grain: true`
//!   vs `false` + `reset_with_seed`) and `density` clamping boundaries (`< 1.0 -> 1.0`,
//!   `1.0`, `16.0`, `100.0`, `> 100.0 -> 100.0`).
//! - P36c: `position` (`0.0 / 0.5 / 1.0` + out-of-range clamp) and `spray` (`0.0 / 1.0` +
//!   out-of-range clamp) with subcrop `[r0, r1)` coordinate mapping and edge wrap — proving
//!   all spawned grains stay strictly inside `[start / N, end / N)` even under max `spray = 1.0`
//!   at `position = 0.0` and `1.0`, and confirming exact wrap at `end -> start`.
//!
//! Pure upstream test/fixture evidence: zero DSP/ABI/production changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, Granulator, GranulatorBehavior, MAX_GRAINS,
    SharedStereoSource,
};
use serde_json::{Value, json};

fn round6(v: f32) -> f64 {
    ((v as f64) * 1_000_000.0).round() / 1_000_000.0
}

fn make_stereo_sentinel(src_frames: usize) -> Vec<f32> {
    let mut pcm = vec![0.0_f32; src_frames * 2];
    for i in 0..src_frames {
        let frac = if src_frames <= 1 {
            0.0
        } else {
            i as f32 / (src_frames - 1) as f32
        };
        // Asymmetric stereo sentinel: positive ascending L in [0.10, 0.50], negative descending R in [-0.60, -0.20].
        pcm[i * 2] = 0.10 + 0.40 * frac;
        pcm[i * 2 + 1] = -0.20 - 0.40 * frac;
    }
    pcm
}

fn build_p36a_parity_fixture() -> Value {
    // Choose exact source frame counts that resample under `round(src * dst_sr / src_sr)`
    // to EXACT `2`, `3`, and `4` target-rate frames for both `44.1 -> 48 kHz` and `96 -> 44.1 kHz`!
    // - 44.1 -> 48 (ratio 1.08843537):
    //     src=2 -> round(2.17687) = 2 target frames
    //     src=3 -> round(3.26531) = 3 target frames
    //     src=4 -> round(4.35374) = 4 target frames
    // - 96 -> 44.1 (ratio 0.459375):
    //     src=4 -> round(1.8375) = 2 target frames
    //     src=6 -> round(2.75625) = 3 target frames
    //     src=9 -> round(4.134375) = 4 target frames
    let pairs = [
        (
            "44100_to_48000",
            44_100.0_f32,
            48_000.0_f32,
            [(2usize, 2usize), (3, 3), (4, 4)],
        ),
        (
            "96000_to_44100",
            96_000.0_f32,
            44_100.0_f32,
            [(4usize, 2usize), (6, 3), (9, 4)],
        ),
    ];

    let mut witnesses = Vec::new();
    for (pair_label, src_sr, dst_sr, counts) in pairs {
        for (src_frames, expected_target_frames) in counts {
            let pcm = make_stereo_sentinel(src_frames);
            let src = SharedStereoSource::from_interleaved(
                &pcm,
                src_sr,
                dst_sr,
                DEFAULT_MAX_SOURCE_FRAMES,
            )
            .expect("valid pre-cropped stereo sentinel");
            assert_eq!(
                src.frames(),
                expected_target_frames,
                "{pair_label}: expected {expected_target_frames} target frames from {src_frames} source frames"
            );

            let mut params = DEFAULTS;
            params[0] = 20.0; // grainSizeMs
            params[1] = 1.0; // single isolated grain
            params[2] = 0.0; // start at frame 0
            params[3] = -12.0; // 0.5x increment to probe fractional cubic & wrap seam cleanly
            params[4] = 0.0; // spray = 0
            params[5] = 1.0; // wetMix = 1.0
            params[7] = 3.0; // Tukey envelope (flat 1.0 across middle 50%)
            params[8] = 1.0; // active
            params[9] = 0.0;
            params[10] = 1.0;

            let mut g = Granulator::new_source_only_unloaded(dst_sr, params).with_behavior(
                GranulatorBehavior {
                    reset_seed: Some(36),
                    immediate_first_grain: true,
                },
            );
            assert!(g.try_install_shared_source(src.clone()).unwrap().is_none());
            let bounds = g.source_region_bounds().unwrap();
            assert_eq!(bounds, (0, expected_target_frames));

            // Render 320 frames so the Tukey plateau covers frames 260..268.
            let zero = [0.0_f32; 320];
            let mut out_l = [0.0_f32; 320];
            let mut out_r = [0.0_f32; 320];
            g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);

            let mut snap = [GrainSnapshot::default(); 4];
            let snap_count = g.snapshot_active_grains(&mut snap);
            assert_eq!(snap_count, 1);

            let plateau_l: Vec<f64> = out_l[260..268].iter().map(|&v| round6(v)).collect();
            let plateau_r: Vec<f64> = out_r[260..268].iter().map(|&v| round6(v)).collect();
            let resampled_interleaved: Vec<f64> =
                src.as_interleaved().iter().map(|&v| round6(v)).collect();

            witnesses.push(json!({
                "rate_pair": pair_label,
                "source_rate_hz": src_sr,
                "target_rate_hz": dst_sr,
                "source_frames": src_frames,
                "target_frames": expected_target_frames,
                "cubic_taps_distinct": expected_target_frames >= 4,
                "resampled_interleaved_lr": resampled_interleaved,
                "plateau_frames_260_to_267_l": plateau_l,
                "plateau_frames_260_to_267_r": plateau_r,
                "post_frame_320_snapshot_norm_pos": round6(snap[0].normalized_position),
            }));
        }
    }

    json!({
        "schema": "manifold.granular_loaded_crop_parity.v1",
        "witnesses": witnesses,
    })
}

#[test]
fn p36a_loaded_crop_parity_witness_fixture() {
    let generated = build_p36a_parity_fixture();
    let fixture_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/granular_loaded_crop_parity_v1.json"
    );
    let committed: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_path).expect("read granular_loaded_crop_parity_v1.json"),
    )
    .expect("parse granular_loaded_crop_parity_v1.json");
    assert_eq!(
        generated, committed,
        "live P36a loaded crop parity witnesses drifted from committed fixture"
    );

    let witnesses = committed["witnesses"].as_array().unwrap();
    assert_eq!(witnesses.len(), 6);
    for w in witnesses {
        let tf = w["target_frames"].as_u64().unwrap();
        assert_eq!(w["cubic_taps_distinct"].as_bool(), Some(tf >= 4));
        // L strictly positive, R strictly negative (asymmetric stereo channel integrity).
        for v in w["plateau_frames_260_to_267_l"].as_array().unwrap() {
            let x = v.as_f64().unwrap();
            assert!(x > 0.05 && x < 0.70, "L sentinel out of range: {x}");
        }
        for v in w["plateau_frames_260_to_267_r"].as_array().unwrap() {
            let x = v.as_f64().unwrap();
            assert!(x < -0.10 && x > -0.80, "R sentinel out of range: {x}");
        }
    }
}

#[test]
fn p36b_deterministic_onset_first_retrigger_and_density_boundaries() {
    const SR: f32 = 48_000.0;
    let pcm = make_stereo_sentinel(512);
    let src =
        SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap();

    // 1. First-note onset: `immediate_first_grain: true` spawns on frame 0 (first nonzero output
    //    at frame 0 under Tukey or frame 1 under Hann because Hann(0) == 0);
    //    `immediate_first_grain: false` waits exact `floor(SR / density)` frames!
    let make_g = |density: f32, immediate: bool, env: f32| -> Granulator {
        let mut params = DEFAULTS;
        params[0] = 50.0; // 2400 frames
        params[1] = density;
        params[2] = 0.0;
        params[3] = 0.0;
        params[4] = 0.0;
        params[5] = 1.0;
        params[7] = env; // 3 = Tukey (starts at 0 on age 0, nonzero on age 1)
        params[8] = 1.0;
        let mut g =
            Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
                reset_seed: Some(99),
                immediate_first_grain: immediate,
            });
        assert!(g.try_install_shared_source(src.clone()).unwrap().is_none());
        g
    };

    // With `immediate_first_grain = true`, `active_grain_count()` becomes 1 on the very first 1-frame call!
    let mut g_imm = make_g(10.0, true, 3.0);
    let z1 = [0.0_f32; 1];
    let mut ol1 = [0.0_f32; 1];
    let mut or1 = [0.0_f32; 1];
    assert_eq!(g_imm.active_grain_count(), 0);
    g_imm.process_planar([&z1, &z1], [&mut ol1, &mut or1]);
    assert_eq!(
        g_imm.active_grain_count(),
        1,
        "immediate_first_grain must spawn on frame 0"
    );

    // Retrigger via `reset_with_seed` must reproduce bit-identical onset and waveform!
    let z256 = [0.0_f32; 256];
    let mut run1_l = [0.0_f32; 256];
    let mut run1_r = [0.0_f32; 256];
    g_imm.reset_with_seed(99);
    g_imm.process_planar([&z256, &z256], [&mut run1_l, &mut run1_r]);

    let mut run2_l = [0.0_f32; 256];
    let mut run2_r = [0.0_f32; 256];
    g_imm.reset_with_seed(99);
    g_imm.process_planar([&z256, &z256], [&mut run2_l, &mut run2_r]);
    assert_eq!(
        run1_l, run2_l,
        "retriggered note must match first note bit-for-bit (L)"
    );
    assert_eq!(
        run1_r, run2_r,
        "retriggered note must match first note bit-for-bit (R)"
    );

    // With `immediate_first_grain = false`, density = 10 Hz -> interval = 4800 frames:
    // frames 0..4799 have 0 active grains; frame 4799 (the 4800th tick) spawns grain 1!
    let mut g_wait = make_g(10.0, false, 3.0);
    let z4799 = vec![0.0_f32; 4799];
    let mut ol = vec![0.0_f32; 4799];
    let mut or = vec![0.0_f32; 4799];
    g_wait.process_planar([&z4799, &z4799], [&mut ol, &mut or]);
    assert_eq!(
        g_wait.active_grain_count(),
        0,
        "must wait full density interval before first spawn"
    );
    g_wait.process_planar([&z1, &z1], [&mut ol1, &mut or1]);
    assert_eq!(
        g_wait.active_grain_count(),
        1,
        "must spawn exactly on interval frame 4800"
    );

    // 2. Density clamp boundaries: `LIMITS[1] = (1.0, 100.0)` + non-finite rejection.
    let mut g_lim = make_g(10.0, true, 3.0);
    assert!(!g_lim.set_parameter(1, f32::NAN));
    assert!(!g_lim.set_parameter(1, f32::INFINITY));
    assert_eq!(g_lim.target_parameter(1), Some(10.0));
    assert!(g_lim.set_parameter(1, 0.01));
    assert_eq!(g_lim.target_parameter(1), Some(1.0));
    assert!(g_lim.set_parameter(1, 500.0));
    assert_eq!(g_lim.target_parameter(1), Some(100.0));

    // At max density 100.0 Hz (480 frames/grain) and max grainSize 500 ms (24000 frames),
    // steady-state overlap saturates cleanly at `0.5 s * 100 Hz = 50` simultaneous grains
    // (strictly within `MAX_GRAINS = 64` headroom, zero overflow or panic!).
    let mut params_max = DEFAULTS;
    params_max[0] = 500.0;
    params_max[1] = 100.0;
    params_max[5] = 1.0;
    params_max[8] = 1.0;
    let mut g_sat =
        Granulator::new_source_only_unloaded(SR, params_max).with_behavior(GranulatorBehavior {
            reset_seed: Some(1),
            immediate_first_grain: true,
        });
    assert!(g_sat.try_install_shared_source(src).unwrap().is_none());
    let z_sat = vec![0.0_f32; 35_000];
    let mut sl = vec![0.0_f32; 35_000];
    let mut sr_out = vec![0.0_f32; 35_000];
    g_sat.process_planar([&z_sat, &z_sat], [&mut sl, &mut sr_out]);
    assert_eq!(g_sat.active_grain_count(), 50);
    assert!(g_sat.active_grain_count() <= MAX_GRAINS);
    assert!(sl.iter().chain(&sr_out).all(|s| s.is_finite()));
}

#[test]
fn p36c_position_spray_min_max_subcrop_coordinates_and_edge_wrap() {
    const SR: f32 = 48_000.0;
    const TOTAL: usize = 1000;
    const SUB_START: usize = 300;
    const SUB_END: usize = 500; // subcrop = [0.30, 0.50)

    let mut pcm = vec![0.0_f32; TOTAL * 2];
    for i in 0..TOTAL {
        if (SUB_START..SUB_END).contains(&i) {
            let f = (i - SUB_START) as f32 / (SUB_END - SUB_START - 1) as f32;
            pcm[i * 2] = 0.1 + 0.3 * f;
            pcm[i * 2 + 1] = -(0.1 + 0.3 * f);
        } else {
            pcm[i * 2] = 999.0;
            pcm[i * 2 + 1] = -999.0;
        }
    }
    let src =
        SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap();

    // Verify parameter clamps on position (param 2) and spray (param 4): both [0.0, 1.0].
    let mut probe = Granulator::new_source_only_unloaded(SR, DEFAULTS);
    assert!(probe.set_parameter(2, -5.0));
    assert_eq!(probe.target_parameter(2), Some(0.0));
    assert!(probe.set_parameter(2, 5.0));
    assert_eq!(probe.target_parameter(2), Some(1.0));
    assert!(probe.set_parameter(4, -2.0));
    assert_eq!(probe.target_parameter(4), Some(0.0));
    assert!(probe.set_parameter(4, 3.0));
    assert_eq!(probe.target_parameter(4), Some(1.0));

    let min_norm = SUB_START as f32 / TOTAL as f32;
    let max_norm = SUB_END as f32 / TOTAL as f32;

    for pos in [0.0_f32, 0.5, 1.0] {
        for spray in [0.0_f32, 1.0] {
            let mut params = DEFAULTS;
            params[0] = 40.0; // 1920 frames -> wraps 200-frame subcrop ~9.6 times!
            params[1] = 80.0; // spawns many grains
            params[2] = pos;
            params[3] = 0.0; // 1.0x increment
            params[4] = spray;
            params[5] = 1.0;
            params[7] = 3.0;
            params[8] = 1.0;
            params[9] = min_norm;
            params[10] = max_norm;

            let mut g = Granulator::new_source_only_unloaded(SR, params).with_behavior(
                GranulatorBehavior {
                    reset_seed: Some(1234),
                    immediate_first_grain: true,
                },
            );
            assert!(g.try_install_shared_source(src.clone()).unwrap().is_none());
            assert_eq!(g.source_region_bounds(), Some((SUB_START, SUB_END)));

            let z = [0.0_f32; 256];
            let mut ol = [0.0_f32; 256];
            let mut or = [0.0_f32; 256];
            let mut snaps = [GrainSnapshot::default(); MAX_GRAINS];
            let mut distinct_positions = Vec::new();
            let mut max_abs = 0.0_f32;

            for _ in 0..16 {
                g.process_planar([&z, &z], [&mut ol, &mut or]);
                for &s in ol.iter().chain(&or) {
                    assert!(s.is_finite());
                    max_abs = max_abs.max(s.abs());
                }
                let count = g.snapshot_active_grains(&mut snaps);
                assert!(count > 0);
                for s in &snaps[..count] {
                    assert!(
                        s.normalized_position >= min_norm && s.normalized_position < max_norm,
                        "grain escaped subcrop [{min_norm}, {max_norm}) at pos={pos}, spray={spray}: got {}",
                        s.normalized_position
                    );
                    distinct_positions.push(s.normalized_position);
                }
            }
            assert!(
                max_abs < 8.0,
                "subcrop wrap leaked outside-crop canary at pos={pos}, spray={spray}: max_abs={max_abs}"
            );
            if spray == 1.0 && pos == 0.5 {
                let lo = distinct_positions
                    .iter()
                    .copied()
                    .fold(f32::INFINITY, f32::min);
                let hi = distinct_positions
                    .iter()
                    .copied()
                    .fold(f32::NEG_INFINITY, f32::max);
                assert!(
                    hi - lo > 0.05,
                    "max spray=1.0 at pos=0.5 must scatter grains across subcrop (span={})",
                    hi - lo
                );
            }
        }
    }

    // Explicit edge-wrap witness: `pos = 1.0, spray = 0.0` spawns at exact `SUB_END - 1 = 499`
    // (`0.499`); after 1 frame at `increment = 1.0`, post-advance snapshot wraps immediately
    // to exact `SUB_START = 300` (`0.300`)!
    let mut params = DEFAULTS;
    params[0] = 20.0;
    params[1] = 1.0;
    params[2] = 1.0;
    params[3] = 0.0;
    params[4] = 0.0;
    params[5] = 1.0;
    params[7] = 3.0;
    params[8] = 1.0;
    params[9] = min_norm;
    params[10] = max_norm;
    let mut g_edge =
        Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
            reset_seed: Some(1),
            immediate_first_grain: true,
        });
    assert!(g_edge.try_install_shared_source(src).unwrap().is_none());
    let z1 = [0.0_f32; 1];
    let mut ol1 = [0.0_f32; 1];
    let mut or1 = [0.0_f32; 1];
    g_edge.process_planar([&z1, &z1], [&mut ol1, &mut or1]);
    let mut snap = [GrainSnapshot::default(); 2];
    assert_eq!(g_edge.snapshot_active_grains(&mut snap), 1);
    assert!(
        (snap[0].normalized_position - min_norm).abs() < 1e-6,
        "pos=1.0 edge grain must wrap from end-1 directly to regionStart ({min_norm}), got {}",
        snap[0].normalized_position
    );
}
