//! P15: Portable source-granulator visual snapshot golden fixture & tests covering:
//! - native rate (`48 kHz -> 48 kHz`, `N = 4000` frames)
//! - resampled lengths (`24 kHz -> 48 kHz`, `2000 -> 4000` frames, and `44.1 kHz -> 48 kHz`)
//! - distinct nonzero crop start (`[0.25, 0.75)` -> `[1000, 3000)`)
//! - `i / N` final-sample boundary (`frame N - 1 -> (N - 1) / N < 1.0`, never `>= 1.0`)
//! - `reset_with_seed`, `try_install_shared_source` source replacement (retiring displaced `Arc`),
//!   and unloaded / disabled no-voice states (`0` snapshots, `0` ring bytes).
//!
//! Pure actual kernel snapshots — zero guessed trajectories, zero host media changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, Granulator, GranulatorBehavior, MAX_GRAINS,
    SharedStereoSource,
};
use serde_json::{Value, json};

const GOLDEN_FIXTURE_JSON: &str = include_str!("fixtures/granulator_visual_snapshots_v1.json");

fn round6(v: f32) -> f64 {
    (f64::from(v) * 1_000_000.0).round() / 1_000_000.0
}

fn snap_to_json(s: &GrainSnapshot) -> Value {
    json!({
        "normalized_position": round6(s.normalized_position),
        "normalized_age": round6(s.normalized_age),
        "envelope": round6(s.envelope),
    })
}

fn run_blocks(gran: &mut Granulator, blocks: usize, frames_per_block: usize) {
    let zero = vec![0.0f32; frames_per_block];
    let mut ol = vec![0.0f32; frames_per_block];
    let mut or = vec![0.0f32; frames_per_block];
    for _ in 0..blocks {
        gran.process_planar([&zero, &zero], [&mut ol, &mut or]);
    }
}

fn capture_snaps(gran: &Granulator) -> Vec<GrainSnapshot> {
    let mut buf = [GrainSnapshot::default(); MAX_GRAINS];
    let n = gran.snapshot_active_grains(&mut buf);
    buf[..n].to_vec()
}

fn build_golden_fixture() -> Value {
    let target_sr = 48_000.0_f32;
    let mut params = DEFAULTS;
    params[0] = 60.0; // grainSize ms
    params[1] = 25.0; // density grains/s
    params[2] = 0.5; // position
    params[3] = 0.0; // pitch
    params[4] = 0.3; // spray
    params[5] = 1.0; // wetMix
    params[7] = 0.0; // Hann
    params[8] = 1.0; // enabled
    params[9] = 0.25; // regionStart (nonzero crop start!)
    params[10] = 0.75; // regionEnd

    let beh = GranulatorBehavior {
        reset_seed: Some(1337),
        immediate_first_grain: true,
    };

    // 1. Native 48 kHz -> 48 kHz (N = 4000 frames), nonzero crop [1000, 3000)
    let native_pcm = vec![0.3f32; 4000 * 2];
    let native_src = SharedStereoSource::from_interleaved(
        &native_pcm,
        48_000.0,
        target_sr,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .unwrap();
    let mut g_native = Granulator::new_source_only(target_sr, params, native_src.clone())
        .unwrap()
        .with_behavior(beh);
    run_blocks(&mut g_native, 4, 128);
    let native_snaps = capture_snaps(&g_native);
    assert!(!native_snaps.is_empty());
    for s in &native_snaps {
        assert!((0.25..0.75).contains(&s.normalized_position));
    }

    // 2. Resampled 24 kHz -> 48 kHz (2000 -> 4000 frames) & 44.1 kHz -> 48 kHz (4410 -> 4800 frames)
    let half_rate_pcm = vec![0.3f32; 2000 * 2];
    let resampled_24k = SharedStereoSource::from_interleaved(
        &half_rate_pcm,
        24_000.0,
        target_sr,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .unwrap();
    assert_eq!(resampled_24k.frames(), 4000);
    let mut g_24k = Granulator::new_source_only(target_sr, params, resampled_24k)
        .unwrap()
        .with_behavior(beh);
    run_blocks(&mut g_24k, 4, 128);
    let snaps_24k = capture_snaps(&g_24k);
    assert_eq!(snaps_24k, native_snaps);

    let pcm_441 = vec![0.25f32; 4410 * 2];
    let resampled_441 = SharedStereoSource::from_interleaved(
        &pcm_441,
        44_100.0,
        target_sr,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .unwrap();
    assert_eq!(resampled_441.frames(), 4800);
    let mut g_441 = Granulator::new_source_only(target_sr, params, resampled_441)
        .unwrap()
        .with_behavior(beh);
    assert_eq!(g_441.source_region_bounds(), Some((1200, 3600)));
    run_blocks(&mut g_441, 4, 128);
    let snaps_441 = capture_snaps(&g_441);
    for s in &snaps_441 {
        assert!((0.25..0.75).contains(&s.normalized_position));
    }

    // 3. Final sample i / N bound check: N = 1000, crop [0.999, 1.0] -> single frame [999, 1000),
    //    normalized_position MUST equal 999 / 1000 = 0.999 (< 1.0, never >= 1.0!).
    let mut final_params = params;
    final_params[2] = 1.0; // position = 1.0
    final_params[4] = 0.0; // spray = 0.0
    final_params[9] = 0.999; // regionStart -> frame 999
    final_params[10] = 1.0; // regionEnd -> frame 1000
    let src_1k = SharedStereoSource::from_interleaved(
        &vec![0.4f32; 1000 * 2],
        48_000.0,
        target_sr,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .unwrap();
    let mut g_final = Granulator::new_source_only(target_sr, final_params, src_1k)
        .unwrap()
        .with_behavior(beh);
    assert_eq!(g_final.source_region_bounds(), Some((999, 1000)));
    run_blocks(&mut g_final, 1, 1);
    let final_snaps = capture_snaps(&g_final);
    assert_eq!(final_snaps.len(), 1);
    assert!((final_snaps[0].normalized_position - 0.999).abs() < 1e-6);
    assert!(final_snaps[0].normalized_position < 1.0);

    // 4. Reset repeatability & source replacement (retiring displaced Arc cleanly)
    g_native.reset_with_seed(1337);
    assert_eq!(g_native.active_grain_count(), 0);
    assert!(capture_snaps(&g_native).is_empty());
    run_blocks(&mut g_native, 4, 128);
    assert_eq!(capture_snaps(&g_native), native_snaps);

    let replacement_src = SharedStereoSource::from_interleaved(
        &vec![0.2f32; 2000 * 2],
        48_000.0,
        target_sr,
        DEFAULT_MAX_SOURCE_FRAMES,
    )
    .unwrap();
    let displaced = g_native
        .try_install_shared_source(replacement_src)
        .expect("replace source")
        .expect("must return displaced source");
    assert!(displaced.ptr_eq(&native_src));
    // Replacement resets grains cleanly until next process_planar
    assert_eq!(g_native.active_grain_count(), 0);
    assert_eq!(g_native.source_region_bounds(), Some((500, 1500)));
    run_blocks(&mut g_native, 4, 128);
    let replaced_snaps = capture_snaps(&g_native);
    assert!(!replaced_snaps.is_empty());
    for s in &replaced_snaps {
        assert!((0.25..0.75).contains(&s.normalized_position));
    }

    // 5. No-voice / unloaded and disabled states
    let mut g_unloaded = Granulator::new_source_only_unloaded(target_sr, params).with_behavior(beh);
    run_blocks(&mut g_unloaded, 4, 128);
    assert_eq!(g_unloaded.capture_ring_bytes(), 0);
    assert_eq!(g_unloaded.active_grain_count(), 0);
    assert!(capture_snaps(&g_unloaded).is_empty());

    g_native.set_parameter(8, 0.0); // disable
    assert_eq!(g_native.active_grain_count(), 0);
    assert!(capture_snaps(&g_native).is_empty());

    json!({
        "fixture_kind": "manifold_granulator_visual_snapshots_v1",
        "license": "MIT",
        "device_type_id": "manifold/granulator",
        "coord_space": "full_supplied_buffer",
        "position_formula": "i / N",
        "max_snapshots": MAX_GRAINS,
        "cases": {
            "native_48k_crop_025_075": {
                "source_rate_hz": 48000.0,
                "target_rate_hz": 48000.0,
                "buffer_frames": 4000,
                "crop_frames": [1000, 3000],
                "snapshots": native_snaps.iter().map(snap_to_json).collect::<Vec<_>>(),
            },
            "resampled_44100_to_48000_crop_025_075": {
                "source_rate_hz": 44100.0,
                "target_rate_hz": 48000.0,
                "buffer_frames": 4800,
                "crop_frames": [1200, 3600],
                "snapshots": snaps_441.iter().map(snap_to_json).collect::<Vec<_>>(),
            },
            "final_sample_bound_n1000": {
                "buffer_frames": 1000,
                "crop_frames": [999, 1000],
                "snapshots": final_snaps.iter().map(snap_to_json).collect::<Vec<_>>(),
            },
            "after_source_replacement_n2000": {
                "buffer_frames": 2000,
                "crop_frames": [500, 1500],
                "snapshots": replaced_snaps.iter().map(snap_to_json).collect::<Vec<_>>(),
            },
            "unloaded_no_voice": {
                "capture_ring_bytes": 0,
                "active_grain_count": 0,
                "snapshots": [],
            },
        },
    })
}

#[test]
fn granulator_visual_snapshots_match_portable_golden_fixture() {
    let generated = build_golden_fixture();
    let canonical = format!(
        "{}\n",
        serde_json::to_string_pretty(&generated).expect("serialize p15 golden")
    );
    assert_eq!(canonical, GOLDEN_FIXTURE_JSON);
}
