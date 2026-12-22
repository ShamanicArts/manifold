use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use manifold_pack_spectral::granulator::{
    DEFAULTS, GranularSourceError, Granulator, GranulatorBehavior, SharedStereoSource,
};

struct CountingAlloc;

static TRACK_ALLOCS: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static DEALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if TRACK_ALLOCS.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if TRACK_ALLOCS.load(Ordering::Relaxed) {
            DEALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

fn measure_no_alloc_or_dealloc<R>(f: impl FnOnce() -> R) -> (R, usize, usize) {
    ALLOC_COUNT.store(0, Ordering::SeqCst);
    DEALLOC_COUNT.store(0, Ordering::SeqCst);
    TRACK_ALLOCS.store(true, Ordering::SeqCst);
    let out = f();
    TRACK_ALLOCS.store(false, Ordering::SeqCst);
    (
        out,
        ALLOC_COUNT.load(Ordering::SeqCst),
        DEALLOC_COUNT.load(Ordering::SeqCst),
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
