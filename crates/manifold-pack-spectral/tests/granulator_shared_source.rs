use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use manifold_pack_spectral::granulator::{
    DEFAULTS, GranularSourceError, Granulator, SharedStereoSource,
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
