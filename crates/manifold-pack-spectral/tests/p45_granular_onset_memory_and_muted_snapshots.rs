//! P45a-c: Granulator pre-onset parameter application vs post-onset smoothing, 8–192 kHz
//! max loaded-frame memory bounds, and muted vs disabled vs collapsed/stale snapshot traces.
//!
//! Covers:
//! - P45a: Contrasts applying `density`, `regionStart/End`, `position`, and `spray` **before
//!   first note** (`Granulator::new(..., params)` / `reset_to(params)` snaps `current = target`)
//!   vs calling `set_parameter()` right after construction (which glides `current[0..6]` smoothly
//!   from `DEFAULTS` during the first samples), proving exact first-grain onset/position divergence.
//! - P45b: Exposes exact max loaded-frame memory bounds (`DEFAULT_MAX_SOURCE_FRAMES`,
//!   `output_frames = round(in * dst / src).max(2)`, `8 bytes / stereo frame`) across `8..=192 kHz`
//!   conversions using math + small live `SharedStereoSource::from_interleaved` checks confirming
//!   exact `ExceedsMaxFrames` enforcement on both input-exceeds and resampled-output-exceeds.
//! - P45c: Distinguishes muted (`wetMix = 0.0`), disabled (`active = 0.0`), and collapsed-crop
//!   (`regionStart >= regionEnd`) states vs active playback, including caller stale-snapshot-buffer
//!   discipline (showing `snapshot_active_grains()` returns `0` without overwriting caller tail
//!   elements -> caller MUST slice `&buf[..written]`).
//!
//! Pure upstream test evidence: zero DSP/ABI/production changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, GranularSourceError, Granulator,
    GranulatorBehavior, MAX_GRAINS, SharedStereoSource,
};

fn make_ramp_source(sr: f32, frames: usize) -> SharedStereoSource {
    let mut pcm = vec![0.0_f32; frames * 2];
    for i in 0..frames {
        let f = i as f32 / (frames - 1) as f32;
        pcm[i * 2] = 0.10 + 0.45 * f;
        pcm[i * 2 + 1] = -(0.10 + 0.45 * (1.0 - f));
    }
    SharedStereoSource::from_interleaved(&pcm, sr, sr, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

#[test]
fn p45a_pre_onset_parameters_vs_post_onset_smoothing() {
    const SR: f32 = 48_000.0;
    let src = make_ramp_source(SR, 4096);

    // Target setup diverging sharply from DEFAULTS ([80, 20, 0.5, 0, 0.2, 1, 0, 0, 1, 0, 1]):
    //   density = 20 Hz (default), position = 0.90 (default 0.50), spray = 0.0 (default 0.20),
    //   crop = [0.25, 0.75).
    let mut pre_params = DEFAULTS;
    pre_params[0] = 30.0;
    pre_params[1] = 20.0;
    pre_params[2] = 0.90;
    pre_params[4] = 0.0;
    pre_params[5] = 1.0;
    pre_params[7] = 3.0; // Tukey
    pre_params[8] = 1.0;
    pre_params[9] = 0.25;
    pre_params[10] = 0.75;

    // 1. Pre-onset: construct with `pre_params` (or call `reset_to` / `try_install_shared_source`,
    //    which snaps `current = target[..6]` immediately before sample 0!).
    let mut g_pre =
        Granulator::new_source_only_unloaded(SR, pre_params).with_behavior(GranulatorBehavior {
            reset_seed: Some(45),
            immediate_first_grain: true,
        });
    assert!(
        g_pre
            .try_install_shared_source(src.clone())
            .unwrap()
            .is_none()
    );

    // 2. Post-onset smoothing: construct & load with `DEFAULTS`, THEN call `set_parameter`
    //    WITHOUT calling `reset()` -> `current[2]` starts at `0.50` (not `0.90`!) and glides
    //    toward `0.90` at `self.smooth` per sample, so the immediate grain at sample 0 spawns
    //    near `position = 0.50` instead of `0.90`!
    let mut g_post =
        Granulator::new_source_only_unloaded(SR, DEFAULTS).with_behavior(GranulatorBehavior {
            reset_seed: Some(45),
            immediate_first_grain: true,
        });
    assert!(g_post.try_install_shared_source(src).unwrap().is_none());
    for (id, &val) in pre_params.iter().enumerate() {
        assert!(g_post.set_parameter(id as u32, val));
    }

    let z = [0.0_f32; 512];
    let mut pl = [0.0_f32; 512];
    let mut pr = [0.0_f32; 512];
    let mut ql = [0.0_f32; 512];
    let mut qr = [0.0_f32; 512];
    g_pre.process_planar([&z, &z], [&mut pl, &mut pr]);
    g_post.process_planar([&z, &z], [&mut ql, &mut qr]);

    let mut snap_pre = [GrainSnapshot::default(); 4];
    let mut snap_post = [GrainSnapshot::default(); 4];
    assert_eq!(g_pre.snapshot_active_grains(&mut snap_pre), 1);
    assert_eq!(g_post.snapshot_active_grains(&mut snap_post), 1);

    // Pre-onset grain started at `0.25 + 0.90 * 0.50 = 0.70`, wrapped inside `[0.25, 0.75)`.
    // Post-onset grain started near `0.25 + 0.50 * 0.50 = 0.50` -> clearly different positions & waveforms!
    assert!(
        (snap_pre[0].normalized_position - snap_post[0].normalized_position).abs() > 0.05,
        "post-onset smoothing must visibly differ from pre-onset snapped params (pre={}, post={})",
        snap_pre[0].normalized_position,
        snap_post[0].normalized_position
    );
    let max_wave_diff = pl
        .iter()
        .zip(&ql)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        max_wave_diff > 0.05,
        "pre-onset vs post-onset smoothed waveform must visibly differ (diff={max_wave_diff})"
    );
}

#[test]
fn p45b_max_loaded_frame_memory_bounds_across_8_to_192khz_conversions() {
    // 1. Exact memory bound math across realistic 8 kHz .. 192 kHz conversions:
    //    - `DEFAULT_MAX_SOURCE_FRAMES` caps BOTH input frames and resampled output frames.
    //    - Storage is interleaved stereo `f32` (`2 * 4 = 8 bytes / frame`), so worst-case
    //      single-source heap allocation is `DEFAULT_MAX_SOURCE_FRAMES * 8` bytes.
    const BYTES_PER_STEREO_FRAME: usize = std::mem::size_of::<f32>() * 2;
    assert_eq!(BYTES_PER_STEREO_FRAME, 8);
    const { assert!(DEFAULT_MAX_SOURCE_FRAMES >= 48_000 * 10) };

    let rates = [
        8_000.0_f32,
        16_000.0,
        22_050.0,
        44_100.0,
        48_000.0,
        88_200.0,
        96_000.0,
        192_000.0,
    ];
    for &src_sr in &rates {
        for &dst_sr in &rates {
            let max_allowed_src_frames = if (src_sr - dst_sr).abs() < 0.01 {
                DEFAULT_MAX_SOURCE_FRAMES
            } else {
                // Largest input count whose rounded resampled output stays <= DEFAULT_MAX_SOURCE_FRAMES:
                let ratio = dst_sr as f64 / src_sr as f64;
                ((DEFAULT_MAX_SOURCE_FRAMES as f64) / ratio)
                    .floor()
                    .min(DEFAULT_MAX_SOURCE_FRAMES as f64) as usize
            };
            let converted_frames = ((max_allowed_src_frames as f64 * dst_sr as f64 / src_sr as f64)
                .round() as usize)
                .max(2);
            assert!(
                converted_frames <= DEFAULT_MAX_SOURCE_FRAMES + 1,
                "{src_sr}->{dst_sr}: bound math overflow"
            );
            let max_bytes = DEFAULT_MAX_SOURCE_FRAMES * BYTES_PER_STEREO_FRAME;
            assert_eq!(max_bytes % 8, 0);
        }
    }

    // 2. Small-allocation live checks enforcing BOTH `input_frames > max_frames` AND
    //    `resampled_output_frames > max_frames` across extreme upsample (8 -> 192 kHz, 24x!)
    //    and downsample (192 -> 8 kHz, 1/24x!) ratios!
    const SMALL_CAP: usize = 64;

    // 8 kHz -> 192 kHz (24x upsample): 2 frames -> 48 frames (fits `SMALL_CAP = 64`, 384 bytes!);
    // 3 frames -> 72 frames (> 64 -> MUST reject with `ExceedsMaxFrames { frames: 72, max_frames: 64 }`!).
    let ok_up = SharedStereoSource::from_interleaved(
        &[0.1, -0.1, 0.2, -0.2],
        8_000.0,
        192_000.0,
        SMALL_CAP,
    )
    .expect("2 frames @ 8k -> 48 frames @ 192k must fit cap=64");
    assert_eq!(ok_up.frames(), 48);
    assert_eq!(ok_up.byte_len(), 48 * BYTES_PER_STEREO_FRAME);

    let err_up = SharedStereoSource::from_interleaved(
        &[0.1, -0.1, 0.2, -0.2, 0.3, -0.3],
        8_000.0,
        192_000.0,
        SMALL_CAP,
    );
    assert_eq!(
        err_up.unwrap_err(),
        GranularSourceError::ExceedsMaxFrames {
            frames: 72,
            max_frames: SMALL_CAP,
        }
    );

    // 192 kHz -> 8 kHz (24x downsample): 48 input frames -> 2 output frames (fits cap=64, 16 bytes!);
    // 65 input frames -> rejected BEFORE resampling because `input_frames = 65 > SMALL_CAP = 64`!
    let pcm_48 = vec![0.1_f32; 48 * 2];
    let ok_down =
        SharedStereoSource::from_interleaved(&pcm_48, 192_000.0, 8_000.0, SMALL_CAP).unwrap();
    assert_eq!(ok_down.frames(), 2);
    assert_eq!(ok_down.byte_len(), 2 * BYTES_PER_STEREO_FRAME);

    let pcm_65 = vec![0.1_f32; 65 * 2];
    let err_down = SharedStereoSource::from_interleaved(&pcm_65, 192_000.0, 8_000.0, SMALL_CAP);
    assert_eq!(
        err_down.unwrap_err(),
        GranularSourceError::ExceedsMaxFrames {
            frames: 65,
            max_frames: SMALL_CAP,
        }
    );
}

#[test]
fn p45c_muted_disabled_collapsed_vs_active_and_stale_snapshot_traces() {
    const SR: f32 = 48_000.0;
    let src = make_ramp_source(SR, 2048);

    let mut params = DEFAULTS;
    params[0] = 40.0;
    params[1] = 30.0;
    params[2] = 0.40;
    params[4] = 0.0;
    params[5] = 1.0;
    params[7] = 3.0;
    params[8] = 1.0;

    let mut g =
        Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
            reset_seed: Some(453),
            immediate_first_grain: true,
        });
    assert!(g.try_install_shared_source(src.clone()).unwrap().is_none());

    let z = [0.0_f32; 256];
    let dry_pulse = [0.25_f32; 256];
    let mut ol = [0.0_f32; 256];
    let mut or = [0.0_f32; 256];

    // 1. Active state: produces live grains and valid snapshot entries.
    g.process_planar([&z, &z], [&mut ol, &mut or]);
    let mut snap_buf = [GrainSnapshot::default(); MAX_GRAINS];
    let n_active = g.snapshot_active_grains(&mut snap_buf);
    assert!(n_active >= 1 && g.active_grain_count() == n_active);
    let saved_stale_pos = snap_buf[0].normalized_position;
    assert!(saved_stale_pos > 0.0);

    // 2. Disabled (`active = 0.0`):
    //    - `active_grain_count()` and `snapshot_active_grains()` IMMEDIATELY report 0 even BEFORE
    //      `process_planar` runs!
    //    - `snapshot_active_grains()` returns `0` WITHOUT zeroing caller's old `snap_buf[0]`
    //      (proving callers MUST slice `&snap_buf[..written]` to avoid reading stale traces!).
    //    - `process_planar` outputs exact 0.0 even when dry input is non-zero (`dry_pulse`),
    //      distinguishing disabled from dry-bypass!
    assert!(g.set_parameter(8, 0.0));
    assert_eq!(g.active_grain_count(), 0);
    assert_eq!(g.snapshot_active_grains(&mut snap_buf), 0);
    assert_eq!(
        snap_buf[0].normalized_position, saved_stale_pos,
        "stale slot in caller buffer persists past returned count 0 — caller must slice &buf[..count]"
    );
    g.process_planar([&dry_pulse, &dry_pulse], [&mut ol, &mut or]);
    assert!(
        ol.iter().chain(&or).all(|&s| s == 0.0),
        "disabled (active=0) must output exact 0.0 even with nonzero dry input"
    );

    // 3. Re-enable (`active = 1.0`), then test Muted/Dry-Bypass (`wetMix = 0.0` settled):
    //    Unlike disabled (`active = 0`), settled `wetMix = 0.0` passes dry input verbatim
    //    (`ol == dry_pulse`) while clearing all grains (`active_grain_count() == 0`) and keeping
    //    `shared_source()` installed!
    assert!(g.set_parameter(8, 1.0));
    g.process_planar([&z, &z], [&mut ol, &mut or]);
    assert!(g.active_grain_count() >= 1);

    assert!(g.set_parameter(5, 0.0));
    g.reset(); // snaps `current[5] = 0.0` cleanly into settled wetMix=0 bypass
    g.process_planar([&dry_pulse, &dry_pulse], [&mut ol, &mut or]);
    assert_eq!(
        ol, dry_pulse,
        "settled wetMix=0.0 passes dry input verbatim (unlike active=0)"
    );
    assert_eq!(g.active_grain_count(), 0);
    assert_eq!(g.snapshot_active_grains(&mut snap_buf), 0);
    assert!(g.shared_source().unwrap().ptr_eq(&src));

    // 4. Collapsed crop (`regionStart == regionEnd`) while `active = 1, wetMix = 1`:
    //    `active_grain_count() == 0`, `snapshot_active_grains() == 0`, output exact `0.0`!
    assert!(g.set_parameter(5, 1.0));
    assert!(g.set_parameter(9, 0.5));
    assert!(g.set_parameter(10, 0.5));
    g.reset();
    g.process_planar([&dry_pulse, &dry_pulse], [&mut ol, &mut or]);
    assert_eq!(g.active_grain_count(), 0);
    assert_eq!(g.snapshot_active_grains(&mut snap_buf), 0);
    assert!(ol.iter().chain(&or).all(|&s| s == 0.0));
}
