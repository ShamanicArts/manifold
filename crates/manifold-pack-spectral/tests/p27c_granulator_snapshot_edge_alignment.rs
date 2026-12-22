//! P27c: Exact phase, position, age, and envelope semantics of `Granulator::snapshot_active_grains`
//! measured sample-by-sample against observed rendered start/end samples near crop edges,
//! plus explicit check of reverse playback availability.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, Granulator, GranulatorBehavior,
    SharedStereoSource,
};

const SR: f32 = 48_000.0;

fn make_linear_ramp_source(frames: usize) -> SharedStereoSource {
    let mut pcm = vec![0.0f32; frames * 2];
    for i in 0..frames {
        let pos = i as f32 / frames as f32;
        pcm[i * 2] = pos; // L encodes exact `i / N`
        pcm[i * 2 + 1] = -pos; // R encodes exact `-i / N`
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

#[test]
fn snapshot_position_age_and_envelope_track_rendered_samples_across_crop_wrap() {
    // 1000-frame source at 48 kHz; active crop `[0.20, 0.30)` = frames `[200, 300)` (region_len = 100).
    // grainSize = 1.0 ms -> length = 48 samples (`1.0 * 0.001 * 48000 = 48`).
    // Set `position = 0.90` -> start frame = `200 + 0.90 * 99 = 289.1`, so after ~11 samples
    // at `pitch = 0` (`increment = 1.0`) the grain WRAPS across `regionEnd (300) -> regionStart (200)`!
    let total_frames = 1000usize;
    let src = make_linear_ramp_source(total_frames);

    let mut params = DEFAULTS;
    params[0] = 1.0; // 1 ms -> exact 48-sample grain
    params[1] = 1.0; // 1 grain/s -> strictly 1 grain for the entire 48-sample lifetime
    params[2] = 0.90; // starts near upper crop edge (frame ~289.1) to force crop-edge wrap!
    params[3] = 0.0; // pitch = 0 st -> increment = 1.0
    params[4] = 0.0; // spray = 0
    params[5] = 1.0; // wetMix = 1.0
    params[7] = 4.0; // Rectangular envelope (exact 1.0) so rendered L == read sample directly!
    params[8] = 1.0;
    params[9] = 0.20; // regionStart = 200
    params[10] = 0.30; // regionEnd = 300

    let mut gran = Granulator::new_source_only(SR, params, src.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(1),
            immediate_first_grain: true,
        });

    let sil = [0.0f32; 1];
    let mut ol = [0.0f32; 1];
    let mut or = [0.0f32; 1];
    let mut snaps = [GrainSnapshot::default(); 4];
    let mut saw_wrap = false;
    let mut prev_pos = None;

    for sample_idx in 0..48usize {
        gran.process_planar([&sil, &sil], [&mut ol, &mut or]);
        let count = gran.snapshot_active_grains(&mut snaps);

        // Observe rendered audio for sample `sample_idx` (read BEFORE grain.age / read_pos advance!):
        // At interior frames (away from the 2-sample cubic wrap discontinuity at 299->200),
        // rendered `ol[0]` equals the exact `frame / 1000` coordinate!
        assert!((ol[0] + or[0]).abs() < 1e-6, "L/R mirror invariant");

        if sample_idx < 47 {
            assert_eq!(count, 1, "grain must remain active at sample {sample_idx}");
            let snap = snaps[0];
            // After processing sample `sample_idx`, `grain.age == sample_idx + 1` and
            // `grain.read_pos` has ALREADY advanced by `increment = 1.0` to the NEXT sample!
            let expected_age = (sample_idx + 1) as f32 / 48.0;
            assert!(
                (snap.normalized_age - expected_age).abs() < 1e-6,
                "sample {sample_idx}: age expected {expected_age}, got {}",
                snap.normalized_age
            );
            assert_eq!(snap.envelope, 1.0, "rectangular envelope must report 1.0");
            assert!(
                snap.normalized_position >= 0.20 && snap.normalized_position < 0.30,
                "snapshot must stay strictly inside crop [0.20, 0.30), got {}",
                snap.normalized_position
            );

            if let Some(pp) = prev_pos
                && snap.normalized_position < pp - 0.05
            {
                saw_wrap = true;
            }
            // Away from the 2-sample cubic wrap seam (`298..201`), `snap.normalized_position`
            // leads rendered `ol[0]` by exact `+1 frame` (`+0.001`) because `process_planar`
            // reads at `read_pos` THEN advances `read_pos += increment`!
            if (0.203..0.296).contains(&ol[0]) && (0.203..0.296).contains(&snap.normalized_position)
            {
                let lead = snap.normalized_position - ol[0];
                assert!(
                    (lead - 0.001).abs() < 1.5e-3,
                    "sample {sample_idx}: snapshot leads rendered sample by +1 frame (+0.001), got lead={lead:.5}"
                );
            }
            prev_pos = Some(snap.normalized_position);
        } else {
            // On sample 47 (`age` increments 47 -> 48 == length), grain expires cleanly!
            assert_eq!(count, 0, "grain must expire cleanly after final sample 47");
        }
    }
    assert!(
        saw_wrap,
        "grain starting at pos=0.90 must wrap across regionEnd -> regionStart"
    );

    // 2. Verify Triangle envelope (mode = 1) snapshot amplitude matches rendered audio ratio!
    let mut tri_params = params;
    tri_params[2] = 0.50; // interior frame 249.5 (no wrap during first 24 samples)
    tri_params[7] = 1.0; // Triangle envelope: `1 - |2*t - 1|` -> peaks 1.0 at t = 0.5 (age = 24)
    let mut gran_tri = Granulator::new_source_only(SR, tri_params, src.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(1),
            immediate_first_grain: true,
        });
    for _ in 0..24 {
        gran_tri.process_planar([&sil, &sil], [&mut ol, &mut or]);
    }
    assert_eq!(gran_tri.snapshot_active_grains(&mut snaps), 1);
    assert!((snaps[0].normalized_age - 0.5).abs() < 1e-6);
    assert!((snaps[0].envelope - 1.0).abs() < 1e-5);
    // Render sample 24 (where envelope == 1.0): `ol[0]` equals exact raw ramp value ~0.2735!
    gran_tri.process_planar([&sil, &sil], [&mut ol, &mut or]);
    assert!(
        (ol[0] - 0.2735).abs() < 2e-3,
        "at triangle envelope peak (t=0.5), rendered sample must match unattenuated ramp (~0.2735), got {}",
        ol[0]
    );
}

#[test]
fn document_reverse_playback_unavailable_and_pitch_increment_bounds() {
    // `Granulator` computes `increment = fast_exp2(pitch_semitones / 12.0)` with `pitch in [-24, +24]`,
    // so `increment` is strictly positive in `[0.25, 4.0]` — reverse grain playback is NOT available.
    let src = make_linear_ramp_source(2000);
    let mut params = DEFAULTS;
    params[0] = 20.0;
    params[1] = 1.0;
    params[2] = 0.5;
    params[3] = -24.0; // minimum allowed pitch (-2 octaves -> increment = 0.25, still forward!)
    params[4] = 0.0;
    params[5] = 1.0;
    params[7] = 4.0;
    params[8] = 1.0;

    let mut gran = Granulator::new_source_only(SR, params, src)
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(1),
            immediate_first_grain: true,
        });
    let sil = [0.0f32; 1];
    let mut ol = [0.0f32; 1];
    let mut or = [0.0f32; 1];
    let mut snaps = [GrainSnapshot::default(); 4];

    gran.process_planar([&sil, &sil], [&mut ol, &mut or]);
    assert_eq!(gran.snapshot_active_grains(&mut snaps), 1);
    let pos_after_1 = snaps[0].normalized_position;

    for _ in 0..40 {
        gran.process_planar([&sil, &sil], [&mut ol, &mut or]);
    }
    assert_eq!(gran.snapshot_active_grains(&mut snaps), 1);
    let pos_after_41 = snaps[0].normalized_position;

    // 40 samples at `increment = 0.25` advances `+10.0` frames = `+0.005` normalized (forward!).
    let delta = pos_after_41 - pos_after_1;
    eprintln!(
        "P27c pitch=-24st (min) 40-sample normalized_position delta = +{delta:.6} (expected +0.005; reverse unavailable)"
    );
    assert!(
        (delta - 0.005).abs() < 2e-4,
        "minimum pitch=-24st advances forward at 0.25x (+0.005 over 40 samples), confirming reverse playback is unavailable"
    );
}
