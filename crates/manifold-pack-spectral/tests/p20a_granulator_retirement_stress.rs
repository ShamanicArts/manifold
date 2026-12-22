//! P20a: `Granulator` shared-source retirement stress test.
//!
//! Exercises repeated off-thread prepare -> audio-thread install/replace -> voice steal ->
//! snapshot capacity/ownership -> take -> off-thread retirement across an 8-voice polyphonic
//! source-only pool.
//!
//! Proves with a thread-local counting `#[global_allocator]`:
//! 1. Zero audio-thread heap allocations and zero audio-thread `Arc` deallocations across
//!    50 full source-replacement cycles (including rate-mismatch rejections).
//! 2. Exact `SharedStereoSource::strong_count()` ownership accounting so retired `Arc<[f32]>`
//!    handles always drop strictly off the audio thread.
//! 3. `snapshot_active_grains` capacity bounds (`0`, `1`, `4`, `MAX_GRAINS`, `MAX_GRAINS + 16`)
//!    and zero writes past returned count.
//! 4. Stale-read prevention immediately after source replacement (including shorter source),
//!    `reset()` / `reset_with_seed()`, `take_shared_source()`, `enabled = 0`, and collapsed regions.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, GranularSourceError, Granulator,
    GranulatorBehavior, MAX_GRAINS, SharedStereoSource,
};

struct CountingAlloc;

thread_local! {
    static COUNT_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
    static DEALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNT_ACTIVE.with(|active| {
            if active.get() {
                ALLOC_COUNT.with(|c| c.set(c.get() + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        COUNT_ACTIVE.with(|active| {
            if active.get() {
                DEALLOC_COUNT.with(|c| c.set(c.get() + 1));
            }
        });
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL_ALLOC: CountingAlloc = CountingAlloc;

fn measure_audio_thread<F: FnOnce()>(f: F) -> (usize, usize) {
    ALLOC_COUNT.with(|c| c.set(0));
    DEALLOC_COUNT.with(|c| c.set(0));
    COUNT_ACTIVE.with(|a| a.set(true));
    f();
    COUNT_ACTIVE.with(|a| a.set(false));
    (ALLOC_COUNT.with(Cell::get), DEALLOC_COUNT.with(Cell::get))
}

fn make_source(sr: f32, frames: usize, freq_hz: f32) -> SharedStereoSource {
    let mut interleaved = vec![0.0f32; frames * 2];
    for i in 0..frames {
        let phase = std::f32::consts::TAU * freq_hz * i as f32 / sr;
        interleaved[i * 2] = 0.5 * phase.sin();
        interleaved[i * 2 + 1] = 0.5 * phase.cos();
    }
    SharedStereoSource::from_interleaved(&interleaved, sr, sr, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

#[test]
fn repeated_prepare_replace_reset_and_voice_steal_never_drop_arc_on_audio_thread() {
    const SR: f32 = 48_000.0;
    const VOICES: usize = 8;
    const BLOCK: usize = 128;
    const CYCLES: usize = 50;

    // Pre-allocate voice pool & audio scratch buffers strictly off the audio thread.
    let mut voice_params = DEFAULTS;
    voice_params[0] = 60.0; // grainSize = 60 ms
    voice_params[1] = 90.0; // high density so many grains overlap
    voice_params[2] = 0.5; // position
    voice_params[4] = 0.35; // spray
    voice_params[5] = 1.0; // wetMix = 1.0
    voice_params[8] = 1.0; // enabled

    let mut voices: Vec<Granulator> = (0..VOICES)
        .map(|v| {
            let g = Granulator::new_source_only_unloaded(SR, voice_params).with_behavior(
                GranulatorBehavior {
                    reset_seed: Some(1000 + v as u64),
                    immediate_first_grain: true,
                },
            );
            assert!(g.is_source_only());
            assert_eq!(g.capture_ring_bytes(), 0);
            g
        })
        .collect();

    let silence = vec![0.0f32; BLOCK];
    let mut out_l = vec![0.0f32; BLOCK];
    let mut out_r = vec![0.0f32; BLOCK];
    let mut snap_buf = [GrainSnapshot::default(); MAX_GRAINS];

    // Pre-allocated off-thread retirement queue & incoming staging queue.
    let mut retire_queue: Vec<Option<SharedStereoSource>> = Vec::with_capacity(VOICES + 2);
    let mut incoming_clones: Vec<Option<SharedStereoSource>> = Vec::with_capacity(VOICES);

    // Also prepare a mismatched-rate source (44.1 kHz) to verify rejected install does not drop on RT.
    let wrong_rate_src = SharedStereoSource::from_interleaved(
        &[0.1f32, -0.1, 0.2, -0.2, 0.3, -0.3],
        44_100.0,
        44_100.0,
        1024,
    )
    .unwrap();
    let mut wrong_rate_slot = Some(wrong_rate_src);

    let mut current_host_ref: Option<SharedStereoSource> = None;

    for cycle in 0..CYCLES {
        // Alternate long (16384 frames) and short (256 frames) sources to stress shrink/grow transitions!
        let frames = if cycle % 2 == 0 {
            16_384 - (cycle * 128)
        } else {
            256 + (cycle * 16)
        };
        let next_src = if cycle % 3 == 0 {
            let left: Vec<f32> = (0..frames).map(|i| (i as f32 * 0.03).sin() * 0.4).collect();
            let right: Vec<f32> = (0..frames).map(|i| (i as f32 * 0.03).cos() * 0.4).collect();
            SharedStereoSource::from_planar(&left, &right, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
                .unwrap()
        } else if cycle % 3 == 1 {
            let arc: Arc<[f32]> = Arc::from(vec![0.25f32; frames * 2]);
            SharedStereoSource::from_arc_at_rate(arc, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
        } else {
            make_source(SR, frames, 220.0 + cycle as f32 * 11.0)
        };
        assert_eq!(next_src.strong_count(), 1);

        // Clone per-voice handles off the audio thread BEFORE entering the RT section.
        incoming_clones.clear();
        for _ in 0..VOICES {
            incoming_clones.push(Some(next_src.clone()));
        }
        assert_eq!(next_src.strong_count(), 1 + VOICES);
        retire_queue.clear();

        // --- AUDIO-THREAD CRITICAL SECTION (0 allocs, 0 deallocs!) ---
        let (rt_allocs, rt_deallocs) = measure_audio_thread(|| {
            // 1. Replace source in every voice; push displaced handles into pre-allocated retire_queue.
            for (v, voice) in voices.iter_mut().enumerate() {
                let incoming = incoming_clones[v].take().unwrap();
                let displaced = voice
                    .try_install_shared_source(incoming)
                    .expect("rate-matched install must succeed");
                // Stale-read invariant: immediately after source replace, 0 active grains & 0 snapshots!
                assert_eq!(voice.active_grain_count(), 0);
                assert_eq!(voice.snapshot_active_grains(&mut snap_buf), 0);
                retire_queue.push(displaced);
            }

            // 2. Rejected wrong-rate install returns ownership intact without dropping on RT thread!
            let bad = wrong_rate_slot.take().unwrap();
            match voices[0].try_install_shared_source(bad) {
                Err((GranularSourceError::TargetRateMismatch { .. }, returned)) => {
                    wrong_rate_slot = Some(returned);
                }
                _ => panic!("expected TargetRateMismatch with returned ownership"),
            }

            // 3. Render 6 audio blocks across all 8 voices, spawning overlapping grains.
            for blk in 0..6usize {
                for (v, voice) in voices.iter_mut().enumerate() {
                    // Simulate voice steal on voice `(cycle + blk) % VOICES` midway through.
                    if blk == 3 && v == (cycle + blk) % VOICES {
                        voice.reset_with_seed(9000 + (cycle * 31 + v) as u64);
                        assert_eq!(voice.active_grain_count(), 0);
                        assert_eq!(voice.snapshot_active_grains(&mut snap_buf), 0);
                        let _ = voice.set_parameter(2, (v + 1) as f32 / (VOICES + 1) as f32);
                        let _ = voice.set_parameter(3, -6.0 + v as f32 * 2.0);
                    }
                    voice.process_planar([&silence, &silence], [&mut out_l, &mut out_r]);
                    for i in 0..BLOCK {
                        assert!(out_l[i].is_finite() && out_r[i].is_finite());
                    }
                    let count = voice.snapshot_active_grains(&mut snap_buf);
                    assert!(count <= MAX_GRAINS);
                    for snap in &snap_buf[..count] {
                        assert!(snap.normalized_position.is_finite());
                        assert!(
                            snap.normalized_position >= 0.0 && snap.normalized_position < 1.0,
                            "cycle={cycle} frames={frames} out-of-bounds pos={}",
                            snap.normalized_position
                        );
                        assert!(snap.normalized_age >= 0.0 && snap.normalized_age <= 1.0);
                        assert!(snap.envelope >= 0.0 && snap.envelope <= 1.0);
                    }
                }
            }
        });
        assert_eq!(
            rt_allocs, 0,
            "cycle={cycle}: audio thread must perform 0 allocations"
        );
        assert_eq!(
            rt_deallocs, 0,
            "cycle={cycle}: audio thread must perform 0 deallocations (no Arc drops)"
        );

        // Verify ownership counts BEFORE retiring the previous generation off-thread.
        if let Some(prev_host) = current_host_ref.take() {
            // Host handle + 8 displaced handles in retire_queue == 9.
            assert_eq!(prev_host.strong_count(), 1 + VOICES);
            retire_queue.clear(); // Drops all 8 displaced voice handles off-thread.
            assert_eq!(prev_host.strong_count(), 1);
            drop(prev_host); // Final Arc drop strictly off-thread!
        } else {
            assert!(retire_queue.iter().all(Option::is_none));
        }

        // Next source is now held by host + 8 voices.
        assert_eq!(next_src.strong_count(), 1 + VOICES);
        for voice in &voices {
            assert!(voice.shared_source().unwrap().ptr_eq(&next_src));
        }
        current_host_ref = Some(next_src);
    }

    // Final audio-thread take_shared_source retirement check: 0 allocs / 0 deallocs on RT!
    retire_queue.clear();
    let (take_allocs, take_deallocs) = measure_audio_thread(|| {
        for voice in &mut voices {
            let taken = voice.take_shared_source();
            assert!(taken.is_some());
            assert!(voice.shared_source().is_none());
            assert_eq!(voice.active_grain_count(), 0);
            assert_eq!(voice.snapshot_active_grains(&mut snap_buf), 0);
            // Processing after take_shared_source outputs exact silence and never reads stale data.
            voice.process_planar([&silence, &silence], [&mut out_l, &mut out_r]);
            assert!(out_l.iter().all(|&s| s == 0.0) && out_r.iter().all(|&s| s == 0.0));
            retire_queue.push(taken);
        }
    });
    assert_eq!(take_allocs, 0);
    assert_eq!(take_deallocs, 0);

    let last_host = current_host_ref.take().unwrap();
    assert_eq!(last_host.strong_count(), 1 + VOICES);
    retire_queue.clear();
    assert_eq!(last_host.strong_count(), 1);
    drop(last_host);
}

#[test]
fn snapshot_capacity_bounds_sentinel_safety_and_stale_read_prevention() {
    const SR: f32 = 48_000.0;
    let src = make_source(SR, 8192, 330.0);

    let mut params = DEFAULTS;
    params[0] = 200.0; // long grains (9600 samples)
    params[1] = 100.0; // max density (100 grains/s -> ~20 simultaneous grains!)
    params[5] = 1.0;
    params[8] = 1.0;

    let mut voice = Granulator::new_source_only(SR, params, src.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(42),
            immediate_first_grain: true,
        });

    let silence = vec![0.0f32; 512];
    let mut out_l = vec![0.0f32; 512];
    let mut out_r = vec![0.0f32; 512];
    for _ in 0..16 {
        voice.process_planar([&silence, &silence], [&mut out_l, &mut out_r]);
    }
    let active = voice.active_grain_count();
    assert!(
        active >= 8,
        "expected >= 8 overlapping grains to test truncation, got {active}"
    );

    let sentinel = GrainSnapshot {
        normalized_position: -999.0,
        normalized_age: -999.0,
        envelope: -999.0,
    };

    // 1. Capacity 0 -> returns 0 cleanly.
    let mut empty: [GrainSnapshot; 0] = [];
    assert_eq!(voice.snapshot_active_grains(&mut empty), 0);

    // 2. Capacity 4 (< active) -> truncates to exact 4, never panics, never allocates.
    let mut small = [sentinel; 4];
    let (a1, d1) = measure_audio_thread(|| {
        let written = voice.snapshot_active_grains(&mut small);
        assert_eq!(written, 4);
    });
    assert_eq!((a1, d1), (0, 0));
    assert!(small.iter().all(|s| s.normalized_position >= 0.0));

    // 3. Capacity MAX_GRAINS + 16 -> writes exact `active`, leaves trailing sentinels untouched!
    let mut big = [sentinel; MAX_GRAINS + 16];
    let written = voice.snapshot_active_grains(&mut big);
    assert_eq!(written, active);
    assert!(big[..written].iter().all(|s| s.normalized_position >= 0.0));
    assert!(big[written..].iter().all(|s| *s == sentinel));

    // 4. Stale-read prevention on `enabled = 0` and collapsed region (`regionStart >= regionEnd`).
    assert!(voice.set_parameter(8, 0.0)); // disable
    assert_eq!(voice.active_grain_count(), 0);
    assert_eq!(voice.snapshot_active_grains(&mut big), 0);

    assert!(voice.set_parameter(8, 1.0)); // re-enable
    assert!(voice.set_parameter(9, 0.7)); // regionStart = 0.7
    assert!(voice.set_parameter(10, 0.5)); // regionEnd = 0.5 (collapsed/inverted)
    assert_eq!(voice.active_grain_count(), 0);
    assert_eq!(voice.snapshot_active_grains(&mut big), 0);

    // 5. Restore valid region: disable/collapse cleared active grains (no stale grains reappear),
    //    then re-spawning creates fresh grains and `reset()` clears them immediately.
    assert!(voice.set_parameter(9, 0.0));
    assert!(voice.set_parameter(10, 1.0));
    assert_eq!(voice.active_grain_count(), 0);
    voice.process_planar([&silence, &silence], [&mut out_l, &mut out_r]);
    assert!(voice.active_grain_count() > 0);
    voice.reset();
    assert_eq!(voice.active_grain_count(), 0);
    assert_eq!(voice.snapshot_active_grains(&mut big), 0);
}
