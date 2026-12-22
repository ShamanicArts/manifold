//! P27a: Granulator native-rate mismatch/resampling & region endpoint vectors
//! against known asymmetric L/R ramps and impulse markers.
//!
//! Proves:
//! 1. Installing an unresampled `44.1 kHz` `SharedStereoSource` into a `48 kHz`
//!    `Granulator` rejects with `TargetRateMismatch` and returns ownership intact.
//! 2. Resampling `44.1 kHz -> 48 kHz` via `SharedStereoSource::from_interleaved` /
//!    `from_planar` maps exact normalized buffer positions across rates.
//! 3. Both rendered audio readback AND `GrainSnapshot::normalized_position` operate
//!    in the **`i / N_target` full-supplied-buffer coordinate system** (never
//!    re-normalized to the inner `[regionStart, regionEnd)` crop) across rates,
//!    and impulse markers outside the crop never leak into output.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, GranularSourceError, Granulator,
    GranulatorBehavior, SharedStereoSource,
};

fn make_asymmetric_lr_ramp(frames: usize) -> Vec<f32> {
    let mut pcm = vec![0.0f32; frames * 2];
    let denom = (frames - 1) as f32;
    for i in 0..frames {
        let p = i as f32 / denom;
        pcm[i * 2] = p; // L = +p in [0, 1]
        pcm[i * 2 + 1] = -(1.0 - p); // R = p - 1 in [-1, 0] (L - R == 1.0 everywhere!)
    }
    pcm
}

fn probe_first_sample_and_snapshot(
    sr: f32,
    src: SharedStereoSource,
    region_start: f32,
    region_end: f32,
    position: f32,
) -> (f32, f32, GrainSnapshot) {
    let mut params = DEFAULTS;
    params[0] = 20.0; // grainSize = 20 ms
    params[1] = 10.0; // low density -> strictly 1 grain spawned on sample 0
    params[2] = position;
    params[3] = 0.0; // pitch = 0 st (increment = 1.0)
    params[4] = 0.0; // spray = 0.0 (deterministic exact position!)
    params[5] = 1.0; // wetMix = 1.0
    params[7] = 4.0; // envelope = 4 (Rectangular unity 1.0 -> exact raw sample readout!)
    params[8] = 1.0; // enabled
    params[9] = region_start;
    params[10] = region_end;

    let mut gran = Granulator::new_source_only(sr, params, src)
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(7),
            immediate_first_grain: true,
        });

    let sil = [0.0f32; 1];
    let mut ol = [0.0f32; 1];
    let mut or = [0.0f32; 1];
    gran.process_planar([&sil, &sil], [&mut ol, &mut or]);

    let mut snaps = [GrainSnapshot::default(); 4];
    let count = gran.snapshot_active_grains(&mut snaps);
    assert_eq!(count, 1, "expected exactly 1 active grain after sample 0");
    (ol[0], or[0], snaps[0])
}

#[test]
fn native_rate_mismatch_rejects_and_resampled_coordinates_match_across_441_and_48k() {
    let frames_441 = 4410usize; // exact 0.100 s at 44.1 kHz
    let pcm_441 = make_asymmetric_lr_ramp(frames_441);

    // 1. Native-rate mismatch rejection returns ownership intact (`strong_count == 1`).
    let native_441 = SharedStereoSource::from_interleaved(
        &pcm_441,
        44_100.0,
        44_100.0,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .unwrap();
    let mut gran_48 = Granulator::new_source_only_unloaded(48_000.0, DEFAULTS);
    match gran_48.try_install_shared_source(native_441) {
        Err((
            GranularSourceError::TargetRateMismatch {
                source_rate,
                target_rate,
            },
            returned,
        )) => {
            assert_eq!(source_rate, 44_100.0);
            assert_eq!(target_rate, 48_000.0);
            assert_eq!(returned.strong_count(), 1);
            assert!(gran_48.shared_source().is_none());
        }
        other => panic!("expected TargetRateMismatch, got {other:?}"),
    }

    // 2. Resample 44.1 kHz -> 48 kHz off-thread: exact 4800 target frames (`0.100 s` at 48 kHz).
    let src_441 = SharedStereoSource::from_interleaved(
        &pcm_441,
        44_100.0,
        44_100.0,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .unwrap();
    let src_48 = SharedStereoSource::from_interleaved(
        &pcm_441,
        44_100.0,
        48_000.0,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .unwrap();
    assert_eq!(src_441.frames(), 4410);
    assert_eq!(src_48.frames(), 4800);

    // 3. Prove full-supplied-buffer coordinate system (`i / N_target`) across BOTH rates
    //    for inner crop `[regionStart = 0.25, regionEnd = 0.75]`:
    //    - `position = 0.0`  -> audio reads `0.25`, post-sample-0 snapshot advances `+1` frame (~`0.2502`)
    //    - `position = 0.5`  -> audio reads `0.50`, post-sample-0 snapshot advances `+1` frame (~`0.5002`)
    //    - `position = 0.95` -> audio reads `0.725`, post-sample-0 snapshot stays ~`0.7252` (no wrap yet)
    //    - `position = 1.0`  -> audio reads `end - 1` (`0.75`), THEN `+1` frame advance wraps `read_pos`
    //      immediately from `end` back to `start` (`0.25`), so post-sample-0 snapshot reports `0.25`!
    for &(pos, expected_audio, expected_snap) in &[
        (0.0f32, 0.25f32, 0.25f32),
        (0.5, 0.50, 0.50),
        (0.95, 0.725, 0.725),
        (1.0, 0.75, 0.25),
    ] {
        let (l44, r44, s44) =
            probe_first_sample_and_snapshot(44_100.0, src_441.clone(), 0.25, 0.75, pos);
        let (l48, r48, s48) =
            probe_first_sample_and_snapshot(48_000.0, src_48.clone(), 0.25, 0.75, pos);

        eprintln!(
            "P27a crop[0.25,0.75] pos={pos:.2}: 44.1k(L={l44:.4}, R={r44:.4}, snap={:.4}) | 48k(L={l48:.4}, R={r48:.4}, snap={:.4})",
            s44.normalized_position, s48.normalized_position
        );

        // Asymmetric ramp identity `L - R == 1.0` proves stereo alignment & zero channel cross-bleed.
        assert!((l44 - r44 - 1.0).abs() < 2e-3);
        assert!((l48 - r48 - 1.0).abs() < 2e-3);

        // Both rates read the exact same full-buffer coordinate (within 1/N frame quantization).
        assert!((l44 - expected_audio).abs() < 2e-3);
        assert!((l48 - expected_audio).abs() < 2e-3);
        assert!((s44.normalized_position - expected_snap).abs() < 2e-3);
        assert!((s48.normalized_position - expected_snap).abs() < 2e-3);
        assert!((l44 - l48).abs() < 2e-3);
        assert!((s44.normalized_position - s48.normalized_position).abs() < 2e-3);
    }
}

#[test]
fn outside_crop_impulse_markers_never_leak_into_active_region() {
    // 4000-frame stereo source at 48 kHz:
    // - Massive impulses (+1.0 L / -1.0 R) placed OUTSIDE crop `[0.25, 0.75)` (frames 0..1000 and 3000..4000)
    // - Exact silence (0.0) INSIDE crop `[1000, 3000)`!
    let frames = 4000usize;
    let mut pcm = vec![0.0f32; frames * 2];
    for i in 0..1000 {
        pcm[i * 2] = 1.0;
        pcm[i * 2 + 1] = -1.0;
    }
    for i in 3000..4000 {
        pcm[i * 2] = 1.0;
        pcm[i * 2 + 1] = -1.0;
    }
    let src =
        SharedStereoSource::from_interleaved(&pcm, 48_000.0, 48_000.0, DEFAULT_MAX_SOURCE_FRAMES)
            .unwrap();

    let mut params = DEFAULTS;
    params[0] = 80.0;
    params[1] = 60.0;
    params[2] = 0.5;
    params[4] = 1.0; // max spray!
    params[5] = 1.0;
    params[7] = 4.0;
    params[8] = 1.0;
    params[9] = 0.25; // start = 1000
    params[10] = 0.75; // end = 3000

    let mut gran = Granulator::new_source_only(48_000.0, params, src)
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(99),
            immediate_first_grain: true,
        });

    let sil = vec![0.0f32; 256];
    let mut ol = vec![0.0f32; 256];
    let mut or = vec![0.0f32; 256];
    for _ in 0..32 {
        gran.process_planar([&sil, &sil], [&mut ol, &mut or]);
        assert!(
            ol.iter().all(|&s| s == 0.0) && or.iter().all(|&s| s == 0.0),
            "cubic wrap must stay strictly inside [1000, 3000) and never read outside-crop impulses"
        );
    }
}
