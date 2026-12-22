use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use manifold_pack_spectral::granulator::{
    DEFAULTS, GrainSnapshot, GranularSourceError, Granulator, GranulatorBehavior, MAX_GRAINS,
    SharedStereoSource,
};

struct CountingAlloc;

thread_local! {
    static TRACK_ALLOCS: Cell<bool> = const { Cell::new(false) };
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
    static DEALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = TRACK_ALLOCS.try_with(|t| {
            if t.get() {
                let _ = ALLOC_COUNT.try_with(|c| c.set(c.get() + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let _ = TRACK_ALLOCS.try_with(|t| {
            if t.get() {
                let _ = DEALLOC_COUNT.try_with(|c| c.set(c.get() + 1));
            }
        });
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn measure_no_alloc_or_dealloc<R>(f: impl FnOnce() -> R) -> (R, usize, usize) {
    ALLOC_COUNT.with(|c| c.set(0));
    DEALLOC_COUNT.with(|c| c.set(0));
    TRACK_ALLOCS.with(|t| t.set(true));
    let out = f();
    TRACK_ALLOCS.with(|t| t.set(false));
    (
        out,
        ALLOC_COUNT.with(Cell::get),
        DEALLOC_COUNT.with(Cell::get),
    )
}

#[test]
fn shared_source_enforces_bounds_finiteness_and_rate_match() {
    assert_eq!(
        SharedStereoSource::from_interleaved(&[0.0, 0.0], 48_000.0, 48_000.0, 1024).unwrap_err(),
        GranularSourceError::TooShort { frames: 1 }
    );
    assert_eq!(
        SharedStereoSource::from_interleaved(&[0.0, 0.0, 0.0], 48_000.0, 48_000.0, 1024)
            .unwrap_err(),
        GranularSourceError::OddInterleavedLength { samples: 3 }
    );
    assert_eq!(
        SharedStereoSource::from_planar(&[0.0, 0.0], &[0.0], 48_000.0, 48_000.0, 1024).unwrap_err(),
        GranularSourceError::ChannelLengthMismatch { left: 2, right: 1 }
    );
    assert!(matches!(
        SharedStereoSource::from_interleaved(&[0.0, 0.0, 0.0, 0.0], f32::NAN, 48_000.0, 1024),
        Err(GranularSourceError::InvalidSampleRate { rate }) if rate.is_nan()
    ));
    assert_eq!(
        SharedStereoSource::from_interleaved(
            &[0.0, 0.0, 0.5, f32::INFINITY],
            48_000.0,
            48_000.0,
            1024
        )
        .unwrap_err(),
        GranularSourceError::NonFiniteSample {
            frame: 1,
            channel: 1,
        }
    );
    // Reject oversize both before and after resampling.
    let four_frames = [0.25f32; 8];
    assert_eq!(
        SharedStereoSource::from_interleaved(&four_frames, 48_000.0, 48_000.0, 3).unwrap_err(),
        GranularSourceError::ExceedsMaxFrames {
            frames: 4,
            max_frames: 3,
        }
    );
    assert_eq!(
        SharedStereoSource::from_interleaved(&four_frames, 24_000.0, 48_000.0, 6).unwrap_err(),
        GranularSourceError::ExceedsMaxFrames {
            frames: 8,
            max_frames: 6,
        }
    );

    // Zero-copy wrap at rate + mismatch rejection on install.
    let arc_pcm: Arc<[f32]> = Arc::from([0.2f32, -0.2, 0.4, -0.4, 0.6, -0.6]);
    let shared_44k =
        SharedStereoSource::from_arc_at_rate(Arc::clone(&arc_pcm), 44_100.0, 1024).unwrap();
    assert_eq!(shared_44k.frames(), 3);
    assert_eq!(shared_44k.byte_len(), 24);
    assert_eq!(shared_44k.strong_count(), 2);

    let err = Granulator::new_source_only(48_000.0, DEFAULTS, shared_44k)
        .err()
        .expect("rate mismatch must fail");
    assert_eq!(
        err,
        GranularSourceError::TargetRateMismatch {
            source_rate: 44_100.0,
            target_rate: 48_000.0,
        }
    );
}

#[test]
fn sixteen_source_only_voices_share_pcm_with_zero_rings_and_zero_callback_alloc_or_final_drop() {
    let rate = 48_000.0;
    let frames = 4096usize;
    let mut left_src = Vec::with_capacity(frames);
    let mut right_src = Vec::with_capacity(frames);
    for i in 0..frames {
        let phase = (i as f32 / rate) * std::f32::consts::TAU;
        left_src.push((phase * 220.0).sin() * 0.5);
        right_src.push((phase * 330.0).sin() * 0.5);
    }

    let source_a =
        SharedStereoSource::from_planar(&left_src, &right_src, rate, rate, 48_000).unwrap();
    let source_b =
        SharedStereoSource::from_planar(&right_src, &left_src, rate, rate, 48_000).unwrap();
    assert_eq!(source_a.strong_count(), 1);
    assert_eq!(source_a.byte_len(), frames * 2 * std::mem::size_of::<f32>());

    // Compare against capture-mode allocation footprint.
    let capture_voice = Granulator::new(rate, 512, DEFAULTS);
    assert!(
        capture_voice.capture_ring_bytes() >= 4 * 1024 * 1024,
        "capture-mode voice allocates ring+stamps as expected"
    );

    // Pre-allocate voice slots so we verify constructing 16 source-only voices
    // performs ZERO heap allocations and ZERO capture-ring bytes.
    let mut voices: Vec<Granulator> = Vec::with_capacity(16);
    let mut params = DEFAULTS;
    params[0] = 40.0; // grainSize ms
    params[1] = 80.0; // density grains/s
    params[5] = 1.0; // wetMix = 1.0

    let ((), voice_allocs, voice_deallocs) = measure_no_alloc_or_dealloc(|| {
        for v in 0..16 {
            let mut vp = params;
            vp[3] = (v as f32) - 8.0; // chromatic spread -8..+7 st
            let voice = Granulator::new_source_only(rate, vp, source_a.clone()).unwrap();
            voices.push(voice);
        }
    });
    assert_eq!(voice_allocs, 0, "source-only voices must not allocate heap");
    assert_eq!(
        voice_deallocs, 0,
        "source-only voice construction must not deallocate"
    );
    assert_eq!(source_a.strong_count(), 17); // host + 16 voices
    for voice in &voices {
        assert!(voice.is_source_only());
        assert_eq!(voice.capture_ring_bytes(), 0);
        assert!(voice.shared_source().unwrap().ptr_eq(&source_a));
    }

    // Run audio callbacks across all 16 voices: 0 allocs, 0 deallocs, unchanged Arc strong_count,
    // finite non-silent stereo output.
    let zero_in = [0.0f32; 128];
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    let mut voice_peaks = [0.0f32; 16];

    let ((), cb_allocs, cb_deallocs) = measure_no_alloc_or_dealloc(|| {
        for _ in 0..32 {
            for (v, voice) in voices.iter_mut().enumerate() {
                voice.process_planar([&zero_in, &zero_in], [&mut out_l, &mut out_r]);
                for i in 0..128 {
                    assert!(out_l[i].is_finite() && out_r[i].is_finite());
                    voice_peaks[v] = voice_peaks[v].max(out_l[i].abs().max(out_r[i].abs()));
                }
            }
        }
    });
    assert_eq!(cb_allocs, 0, "callback must perform zero allocations");
    assert_eq!(cb_deallocs, 0, "callback must perform zero deallocations");
    assert_eq!(source_a.strong_count(), 17);
    for (v, &peak) in voice_peaks.iter().enumerate() {
        assert!(peak > 0.05, "voice {v} produced silent output: {peak}");
    }

    // Off-thread source replacement: installing `source_b` returns every displaced
    // `source_a` handle to the caller so ZERO final drops occur inside Granulator.
    let mut retired: Vec<SharedStereoSource> = Vec::with_capacity(16);
    let ((), swap_allocs, swap_deallocs) = measure_no_alloc_or_dealloc(|| {
        for voice in &mut voices {
            let old = voice.install_shared_source(source_b.clone()).unwrap();
            if let Some(prev) = old {
                retired.push(prev);
            }
        }
    });
    assert_eq!(swap_allocs, 0);
    assert_eq!(swap_deallocs, 0);
    assert_eq!(retired.len(), 16);
    assert_eq!(source_a.strong_count(), 17); // host + 16 retired handles (still alive!)
    assert_eq!(source_b.strong_count(), 17); // host + 16 voices

    // Explicit off-thread retirement of old handles.
    drop(retired);
    assert_eq!(source_a.strong_count(), 1); // host still owns final reference

    // Explicit take_shared_source returns handle without final drop; unloaded source-only
    // voice renders silence cleanly with zero alloc/dealloc and zero panic.
    let taken = voices[0].take_shared_source().unwrap();
    assert!(taken.ptr_eq(&source_b));
    assert_eq!(source_b.strong_count(), 17); // still held in `taken`
    let ((), unloaded_allocs, unloaded_deallocs) = measure_no_alloc_or_dealloc(|| {
        voices[0].process_planar([&zero_in, &zero_in], [&mut out_l, &mut out_r]);
    });
    assert_eq!(unloaded_allocs, 0);
    assert_eq!(unloaded_deallocs, 0);
    assert!(out_l.iter().all(|&s| s == 0.0));
    assert!(out_r.iter().all(|&s| s == 0.0));
    drop(taken);
    assert_eq!(source_b.strong_count(), 16);
}

fn make_test_source(rate: f32, frames: usize) -> SharedStereoSource {
    let mut left = Vec::with_capacity(frames);
    let mut right = Vec::with_capacity(frames);
    for i in 0..frames {
        let t = i as f32 / rate;
        // Rich non-periodic stereo signal so spray jitter produces clearly distinct PCM.
        let l = (std::f32::consts::TAU * (180.0 + 40.0 * t) * t).sin() * 0.45
            + (std::f32::consts::TAU * 537.0 * t).cos() * 0.25;
        let r = (std::f32::consts::TAU * (260.0 + 55.0 * t) * t).cos() * 0.45
            + (std::f32::consts::TAU * 719.0 * t).sin() * 0.25;
        left.push(l);
        right.push(r);
    }
    SharedStereoSource::from_planar(&left, &right, rate, rate, frames).unwrap()
}

#[test]
fn opt_in_seeded_reset_immediate_first_grain_and_irregular_partition_invariance() {
    let rate = 48_000.0;
    let source = make_test_source(rate, 24_000);
    let mut params = DEFAULTS;
    params[0] = 60.0; // grainSize 60 ms
    params[1] = 20.0; // density 20 grains/s => 2400 samples (50 ms) interval
    params[2] = 0.35; // position
    params[3] = 5.0; // +5 st
    params[4] = 0.75; // heavy spray so PRNG seed visibly steers grain positions
    params[5] = 1.0; // wetMix = 1.0
    params[7] = 0.0; // Hann

    // 1. Legacy FX defaults remain completely unchanged:
    //    no immediate grain (first 2000 samples silent at 20 grains/s) and RNG continues across reset.
    let mut legacy = Granulator::new_source_only(rate, params, source.clone()).unwrap();
    assert_eq!(legacy.behavior(), GranulatorBehavior::default());
    let zero = vec![0.0f32; 4096];
    let mut leg_l1 = vec![0.0f32; 4096];
    let mut leg_r1 = vec![0.0f32; 4096];
    legacy.process_planar([&zero, &zero], [&mut leg_l1, &mut leg_r1]);
    assert!(
        leg_l1[..2000].iter().all(|&s| s == 0.0),
        "legacy default must still wait one density interval (2400 samples)"
    );
    assert!(
        leg_l1[2400..].iter().any(|&s| s.abs() > 1e-3),
        "legacy default sounds after first density interval"
    );
    legacy.reset();
    let mut leg_l2 = vec![0.0f32; 4096];
    let mut leg_r2 = vec![0.0f32; 4096];
    legacy.process_planar([&zero, &zero], [&mut leg_l2, &mut leg_r2]);
    assert_ne!(
        leg_l1, leg_l2,
        "legacy default RNG stream must continue across reset"
    );

    // 2. Opt-in deterministic seeded reset + immediate first grain:
    //    - First grain sounds immediately (sample 1 for Hann, sample 0 for Rect) at 20 grains/s
    //    - Repeated reset() replays bit-for-bit identical PCM
    //    - reset_with_seed() switches trajectory deterministically
    let det_behavior = GranulatorBehavior {
        reset_seed: Some(0x0000_BEEF_CAFE),
        immediate_first_grain: true,
    };
    let mut voice = Granulator::new_source_only(rate, params, source.clone())
        .unwrap()
        .with_behavior(det_behavior);
    let mut det_l1 = vec![0.0f32; 4096];
    let mut det_r1 = vec![0.0f32; 4096];
    voice.process_planar([&zero, &zero], [&mut det_l1, &mut det_r1]);
    assert!(
        det_l1[..16].iter().any(|&s| s.abs() > 1e-4)
            || det_r1[..16].iter().any(|&s| s.abs() > 1e-4),
        "immediate_first_grain must sound immediately (<16 samples), not wait 50 ms"
    );

    voice.reset();
    let mut det_l2 = vec![0.0f32; 4096];
    let mut det_r2 = vec![0.0f32; 4096];
    voice.process_planar([&zero, &zero], [&mut det_l2, &mut det_r2]);
    assert_eq!(det_l1, det_l2);
    assert_eq!(det_r1, det_r2);

    // Explicit per-voice / per-note seed override.
    voice.reset_with_seed(0x0012_3456_789A);
    let mut seed_a_l = vec![0.0f32; 4096];
    let mut seed_a_r = vec![0.0f32; 4096];
    voice.process_planar([&zero, &zero], [&mut seed_a_l, &mut seed_a_r]);

    voice.reset_with_seed(0x0099_8877_6655);
    let mut seed_b_l = vec![0.0f32; 4096];
    let mut seed_b_r = vec![0.0f32; 4096];
    voice.process_planar([&zero, &zero], [&mut seed_b_l, &mut seed_b_r]);
    assert_ne!(seed_a_l, seed_b_l, "distinct seeds must diverge");

    voice.reset_with_seed(0x0012_3456_789A);
    let mut seed_a_replay_l = vec![0.0f32; 4096];
    let mut seed_a_replay_r = vec![0.0f32; 4096];
    voice.process_planar([&zero, &zero], [&mut seed_a_replay_l, &mut seed_a_replay_r]);
    assert_eq!(seed_a_l, seed_a_replay_l);
    assert_eq!(seed_a_r, seed_a_replay_r);

    // 3. Bit-exact irregular block partition invariance (including live smoothed
    //    parameter changes mid-render and zero callback allocs/deallocs).
    let total = 4096usize;
    let edits: &[(usize, u32, f32)] = &[
        (333, 2, 0.72),  // position jump
        (333, 1, 45.0),  // density jump
        (1111, 3, -7.0), // pitch jump
        (2222, 5, 0.25), // wetMix ramp down
        (3000, 5, 0.0),  // wetMix ramp toward zero
    ];
    let render_with_chunks = |chunks: &[usize]| -> (Vec<f32>, Vec<f32>, usize, usize) {
        let mut g = Granulator::new_source_only(rate, params, source.clone())
            .unwrap()
            .with_behavior(det_behavior);
        let mut out_l = vec![0.0f32; total];
        let mut out_r = vec![0.0f32; total];
        let ((), allocs, deallocs) = measure_no_alloc_or_dealloc(|| {
            let mut pos = 0usize;
            let mut ci = 0usize;
            let mut ei = 0usize;
            while pos < total {
                while ei < edits.len() && edits[ei].0 == pos {
                    assert!(g.set_parameter(edits[ei].1, edits[ei].2));
                    ei += 1;
                }
                let mut n = chunks[ci % chunks.len()].min(total - pos);
                if ei < edits.len() && edits[ei].0 < pos + n {
                    n = edits[ei].0 - pos;
                } else {
                    ci += 1;
                }
                g.process_planar(
                    [&zero[..n], &zero[..n]],
                    [&mut out_l[pos..pos + n], &mut out_r[pos..pos + n]],
                );
                pos += n;
            }
        });
        (out_l, out_r, allocs, deallocs)
    };

    let (ref_l, ref_r, a0, d0) = render_with_chunks(&[4096]);
    let (blk64_l, blk64_r, a1, d1) = render_with_chunks(&[64]);
    let primes = [1, 2, 3, 5, 7, 11, 13, 19, 31, 61, 127, 251, 509];
    let (prime_l, prime_r, a2, d2) = render_with_chunks(&primes);

    assert_eq!((a0, d0, a1, d1, a2, d2), (0, 0, 0, 0, 0, 0));
    for i in 0..total {
        assert_eq!(
            ref_l[i].to_bits(),
            blk64_l[i].to_bits(),
            "64-frame L mismatch at sample {i}"
        );
        assert_eq!(
            ref_r[i].to_bits(),
            blk64_r[i].to_bits(),
            "64-frame R mismatch at sample {i}"
        );
        assert_eq!(
            ref_l[i].to_bits(),
            prime_l[i].to_bits(),
            "prime-partition L mismatch at sample {i}"
        );
        assert_eq!(
            ref_r[i].to_bits(),
            prime_r[i].to_bits(),
            "prime-partition R mismatch at sample {i}"
        );
    }
}

#[test]
fn region_crop_containment_short_sources_empty_reversed_stale_shrink_and_try_install() {
    let rate = 48_000.0;

    // 1. try_install_shared_source returns rejected Arc without dropping it on error.
    let pcm_44k =
        SharedStereoSource::from_interleaved(&[0.1, -0.1, 0.2, -0.2], 44_100.0, 44_100.0, 16)
            .unwrap();
    let mut voice_48k = Granulator::new_source_only_unloaded(rate, DEFAULTS);
    let (res, a_err, d_err) =
        measure_no_alloc_or_dealloc(|| voice_48k.try_install_shared_source(pcm_44k));
    assert_eq!((a_err, d_err), (0, 0));
    let (err, returned_src) = res.unwrap_err();
    assert_eq!(
        err,
        GranularSourceError::TargetRateMismatch {
            source_rate: 44_100.0,
            target_rate: 48_000.0,
        }
    );
    assert_eq!(returned_src.strong_count(), 1);
    drop(returned_src);

    // 2. Guard-region tests for 1, 2, 3, and 4-frame crops surrounded by +-100.0 sentinels
    //    at +24 st (4x speed) and -24 st (0.25x speed), max spray, 500 ms grains.
    let n = 100usize;
    let crop_start = 40usize;
    let zero = vec![0.0f32; 512];
    let mut out_l = vec![0.0f32; 512];
    let mut out_r = vec![0.0f32; 512];

    for crop_len in 1usize..=4 {
        let mut left = vec![100.0f32; n];
        let mut right = vec![-100.0f32; n];
        for i in crop_start..(crop_start + crop_len) {
            left[i] = 0.2;
            right[i] = -0.2;
        }
        let src = SharedStereoSource::from_planar(&left, &right, rate, rate, n).unwrap();

        for pitch_st in [-24.0f32, 24.0f32] {
            for pos in [0.0f32, 0.5, 1.0] {
                let mut params = DEFAULTS;
                params[0] = 500.0; // max grain size -> traverses huge distance at +24 st
                params[1] = 80.0; // dense overlap
                params[2] = pos;
                params[3] = pitch_st;
                params[4] = 1.0; // max spray
                params[5] = 1.0; // wetMix = 1.0
                params[7] = 4.0; // Rectangular envelope (unit gain at sample 0)
                params[9] = crop_start as f32 / n as f32;
                params[10] = (crop_start + crop_len) as f32 / n as f32;

                let mut g = Granulator::new_source_only(rate, params, src.clone())
                    .unwrap()
                    .with_behavior(GranulatorBehavior {
                        reset_seed: Some(0), // also verifies seed 0 is non-degenerate
                        immediate_first_grain: true,
                    });
                assert_eq!(
                    g.source_region_bounds(),
                    Some((crop_start, crop_start + crop_len))
                );

                let mut peak_l = 0.0f32;
                let mut peak_r = 0.0f32;
                for _ in 0..8 {
                    g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
                    for i in 0..512 {
                        assert!(
                            out_l[i].is_finite() && out_r[i].is_finite(),
                            "non-finite output for crop_len={crop_len} pitch={pitch_st}"
                        );
                        // Any sentinel leakage would jump well above 1.0 (sentinel is +-100.0).
                        assert!(
                            out_l[i].abs() < 1.0 && out_r[i].abs() < 1.0,
                            "sentinel leaked outside [{crop_start}, {}) at pitch={pitch_st}: L={} R={}",
                            crop_start + crop_len,
                            out_l[i],
                            out_r[i]
                        );
                        peak_l = peak_l.max(out_l[i].abs());
                        peak_r = peak_r.max(out_r[i].abs());
                    }
                }
                assert!(
                    peak_l > 0.1 && peak_r > 0.1,
                    "crop_len={crop_len} pitch={pitch_st} pos={pos} fell silent: L={peak_l} R={peak_r}"
                );
            }
        }
    }

    // 3. Very short total sources (2, 3, 4 frames) at +-24 st.
    for total_len in 2usize..=4 {
        let left = vec![0.3f32; total_len];
        let right = vec![-0.3f32; total_len];
        let src = SharedStereoSource::from_planar(&left, &right, rate, rate, total_len).unwrap();
        for pitch_st in [-24.0f32, 24.0f32] {
            let mut params = DEFAULTS;
            params[3] = pitch_st;
            params[4] = 1.0;
            params[7] = 4.0;
            let mut g = Granulator::new_source_only(rate, params, src.clone())
                .unwrap()
                .with_behavior(GranulatorBehavior {
                    reset_seed: Some(7),
                    immediate_first_grain: true,
                });
            g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
            assert!(out_l.iter().all(|s| s.is_finite() && s.abs() < 1.0));
            assert!(out_r.iter().all(|s| s.is_finite() && s.abs() < 1.0));
            assert!(out_l.iter().any(|s| s.abs() > 0.1));
        }
    }

    // 4. Empty (start == end) and reversed (start > end) ranges silence cleanly
    //    without exposing any adjacent samples.
    let mut left = vec![100.0f32; n];
    let mut right = vec![-100.0f32; n];
    for i in 40..43 {
        left[i] = 0.125;
        right[i] = -0.125;
    }
    let sentinel_src = SharedStereoSource::from_planar(&left, &right, rate, rate, n).unwrap();

    for (r0, r1) in [(0.5f32, 0.5f32), (0.7f32, 0.3f32), (1.0f32, 0.0f32)] {
        let mut params = DEFAULTS;
        params[7] = 4.0;
        params[9] = r0;
        params[10] = r1;
        let mut g = Granulator::new_source_only(rate, params, sentinel_src.clone())
            .unwrap()
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(1),
                immediate_first_grain: true,
            });
        assert_eq!(g.source_region_bounds(), None);
        g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
        assert!(
            out_l.iter().all(|&s| s == 0.0) && out_r.iter().all(|&s| s == 0.0),
            "empty/reversed range ({r0}, {r1}) must stay strictly silent"
        );
    }

    // 5. Dynamic region shrink with stale active grains: start full-range (reading +-100.0
    //    sentinels), then shrink mid-stream to [40, 43) (interior +-0.125) and verify ZERO
    //    sentinel energy leaks from already-sounding stale grains on the very next sample.
    let mut params = DEFAULTS;
    params[0] = 200.0;
    params[1] = 80.0;
    params[3] = 24.0;
    params[7] = 4.0;
    params[9] = 0.0;
    params[10] = 1.0;
    let mut g = Granulator::new_source_only(rate, params, sentinel_src)
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(42),
            immediate_first_grain: true,
        });
    g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
    assert!(
        out_l.iter().any(|s| s.abs() > 10.0),
        "pre-shrink full range should see sentinel values"
    );

    assert!(g.set_parameter(9, 40.0 / n as f32));
    assert!(g.set_parameter(10, 43.0 / n as f32));
    assert_eq!(g.source_region_bounds(), Some((40, 43)));
    g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
    for i in 0..512 {
        assert!(
            out_l[i].abs() < 0.5 && out_r[i].abs() < 0.5,
            "stale grain leaked sentinel at sample {i} after shrink: L={} R={}",
            out_l[i],
            out_r[i]
        );
    }
    // Shrinking further to empty silences stale grains immediately.
    assert!(g.set_parameter(9, 0.5));
    assert!(g.set_parameter(10, 0.5));
    g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
    assert!(out_l.iter().all(|&s| s == 0.0) && out_r.iter().all(|&s| s == 0.0));

    // 6. Non-finite parameter and load_stereo refusals.
    assert!(!g.set_parameter(2, f32::NAN));
    assert!(!g.set_parameter(3, f32::INFINITY));
    assert!(!g.set_parameter(9, f32::NEG_INFINITY));
    assert!(!g.load_stereo(vec![0.0, 0.0, f32::NAN, 0.0], rate));
}

#[test]
fn bounded_active_grain_snapshot_uses_full_buffer_coordinates_with_zero_allocation() {
    let rate = 48_000.0;
    let source = make_test_source(rate, 1000);
    let mut params = DEFAULTS;
    params[0] = 100.0; // 100 ms grain = 4800 samples
    params[1] = 100.0; // 100 grains/s = spawn every 480 samples
    params[2] = 0.5;
    params[3] = 0.0;
    params[4] = 0.4;
    params[5] = 1.0;
    params[7] = 0.0; // Hann
    params[9] = 0.40; // crop [400, 500) within 1000-frame buffer
    params[10] = 0.50;

    let mut g = Granulator::new_source_only(rate, params, source)
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(99),
            immediate_first_grain: true,
        });

    let zero = [0.0f32; 256];
    let mut out_l = [0.0f32; 256];
    let mut out_r = [0.0f32; 256];

    // Advance 2560 samples (~53 ms): should have ~6 overlapping active grains.
    for _ in 0..10 {
        g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
    }

    let active = g.active_grain_count();
    assert!(
        (4..=MAX_GRAINS).contains(&active),
        "expected multiple active grains, got {active}"
    );

    // 1. Empty slice: safe 0 return, 0 alloc/dealloc.
    let (n_empty, a0, d0) = measure_no_alloc_or_dealloc(|| g.snapshot_active_grains(&mut []));
    assert_eq!((n_empty, a0, d0), (0, 0, 0));

    // 2. Short caller slice (len=3): bounded truncation at 3, 0 alloc/dealloc.
    let mut short = [GrainSnapshot::default(); 3];
    let (n_short, a1, d1) = measure_no_alloc_or_dealloc(|| g.snapshot_active_grains(&mut short));
    assert_eq!((n_short, a1, d1), (3, 0, 0));

    // 3. Full 64-entry caller buffer: exact count, full-buffer i/N coordinates in [0.40, 0.50),
    //    valid normalized_age and envelope, 0 alloc/dealloc.
    let mut full = [GrainSnapshot::default(); MAX_GRAINS];
    let (n_full, a2, d2) = measure_no_alloc_or_dealloc(|| g.snapshot_active_grains(&mut full));
    assert_eq!((n_full, a2, d2), (active, 0, 0));

    for (idx, snap) in full[..n_full].iter().enumerate() {
        assert!(
            snap.normalized_position >= 0.40 && snap.normalized_position < 0.50,
            "grain {idx} normalized_position={} must be in full-buffer [0.40, 0.50)",
            snap.normalized_position
        );
        assert!(
            (0.0..=1.0).contains(&snap.normalized_age),
            "grain {idx} age out of range: {}",
            snap.normalized_age
        );
        assert!(
            (0.0..=1.0).contains(&snap.envelope),
            "grain {idx} envelope out of range: {}",
            snap.envelope
        );
    }

    // Age advances after another block.
    let first_age_before = full[0].normalized_age;
    g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
    let n_after = g.snapshot_active_grains(&mut full);
    assert!(n_after >= active);
    assert!(
        full[0].normalized_age > first_age_before,
        "grain 0 age must advance: before={first_age_before} after={}",
        full[0].normalized_age
    );

    // 4. Empty crop, disabled, and unloaded source-only all report 0 snapshots.
    assert!(g.set_parameter(9, 0.5));
    assert!(g.set_parameter(10, 0.5));
    assert_eq!(g.active_grain_count(), 0);
    assert_eq!(g.snapshot_active_grains(&mut full), 0);

    assert!(g.set_parameter(9, 0.4));
    assert!(g.set_parameter(10, 0.5));
    assert!(g.set_parameter(8, 0.0)); // disabled
    assert_eq!(g.active_grain_count(), 0);
    assert_eq!(g.snapshot_active_grains(&mut full), 0);

    let unloaded = Granulator::new_source_only_unloaded(rate, DEFAULTS);
    assert_eq!(unloaded.active_grain_count(), 0);
    assert_eq!(unloaded.snapshot_active_grains(&mut full), 0);
}
