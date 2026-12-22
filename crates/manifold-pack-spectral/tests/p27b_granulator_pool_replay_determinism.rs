//! P27b: Deterministic musical note-on, voice steal, release, and seek replay on a
//! tiny 4-voice source-only `Granulator` test pool, accounting for ALL owned buffers
//! including rejected swaps with zero audio-thread heap allocs/deallocs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GranularSourceError, Granulator, GranulatorBehavior,
    SharedStereoSource,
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

fn measure_rt<F: FnOnce()>(f: F) -> (usize, usize) {
    ALLOC_COUNT.with(|c| c.set(0));
    DEALLOC_COUNT.with(|c| c.set(0));
    COUNT_ACTIVE.with(|a| a.set(true));
    f();
    COUNT_ACTIVE.with(|a| a.set(false));
    (ALLOC_COUNT.with(Cell::get), DEALLOC_COUNT.with(Cell::get))
}

fn make_tone_source(sr: f32, frames: usize, hz_l: f32, hz_r: f32) -> SharedStereoSource {
    let mut pcm = vec![0.0f32; frames * 2];
    for i in 0..frames {
        pcm[i * 2] = 0.45 * (std::f32::consts::TAU * hz_l * i as f32 / sr).sin();
        pcm[i * 2 + 1] = 0.45 * (std::f32::consts::TAU * hz_r * i as f32 / sr).cos();
    }
    SharedStereoSource::from_interleaved(&pcm, sr, sr, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

struct MiniVoice {
    gran: Granulator,
    active: bool,
    releasing: bool,
    gain: f32,
}

fn run_musical_replay(
    src_a: &SharedStereoSource,
    src_b: &SharedStereoSource,
    bad_rate_src: &SharedStereoSource,
) -> (Vec<f32>, Vec<f32>) {
    const SR: f32 = 48_000.0;
    const VOICES: usize = 4;
    const BLOCK: usize = 128;
    const TOTAL_BLOCKS: usize = 48; // 6144 samples

    let mut params = DEFAULTS;
    params[0] = 45.0; // grainSize
    params[1] = 40.0; // density
    params[4] = 0.2; // spray
    params[5] = 1.0; // wetMix
    params[8] = 1.0;

    let mut pool: Vec<MiniVoice> = (0..VOICES)
        .map(|i| {
            let g = Granulator::new_source_only_unloaded(SR, params).with_behavior(
                GranulatorBehavior {
                    reset_seed: Some(100 + i as u64),
                    immediate_first_grain: true,
                },
            );
            assert_eq!(g.capture_ring_bytes(), 0);
            MiniVoice {
                gran: g,
                active: false,
                releasing: false,
                gain: 0.0,
            }
        })
        .collect();

    // Stage all clones off-thread BEFORE entering RT critical section.
    let mut stage_a: Vec<Option<SharedStereoSource>> =
        (0..VOICES).map(|_| Some(src_a.clone())).collect();
    let mut stage_b: Vec<Option<SharedStereoSource>> =
        (0..VOICES).map(|_| Some(src_b.clone())).collect();
    let mut bad_slot = Some(bad_rate_src.clone());
    let mut retired: Vec<Option<SharedStereoSource>> = Vec::with_capacity(VOICES * 2 + 2);

    let sil = vec![0.0f32; BLOCK];
    let mut v_l = vec![0.0f32; BLOCK];
    let mut v_r = vec![0.0f32; BLOCK];
    let mut mix_l = vec![0.0f32; TOTAL_BLOCKS * BLOCK];
    let mut mix_r = vec![0.0f32; TOTAL_BLOCKS * BLOCK];

    assert_eq!(src_a.strong_count(), 1 + VOICES);
    assert_eq!(src_b.strong_count(), 1 + VOICES);
    assert_eq!(bad_rate_src.strong_count(), 2);

    let (rt_allocs, rt_deallocs) = measure_rt(|| {
        // Install src_a on all 4 voices.
        for (i, v) in pool.iter_mut().enumerate() {
            let prev = v
                .gran
                .try_install_shared_source(stage_a[i].take().unwrap())
                .unwrap();
            assert!(prev.is_none());
        }

        for blk in 0..TOTAL_BLOCKS {
            // Musical event timeline:
            match blk {
                0 => {
                    // Note-on voices 0..3 with chord pitches [-5, 0, +4, +7 st]
                    let pitches = [-5.0f32, 0.0, 4.0, 7.0];
                    for (i, &st) in pitches.iter().enumerate() {
                        pool[i].gran.reset_with_seed(1000 + i as u64);
                        let _ = pool[i].gran.set_parameter(2, 0.15 + i as f32 * 0.2);
                        let _ = pool[i].gran.set_parameter(3, st);
                        pool[i].active = true;
                        pool[i].releasing = false;
                        pool[i].gain = 0.25;
                    }
                }
                10 => {
                    // Seek voice 1 to position 0.78
                    let _ = pool[1].gran.set_parameter(2, 0.78);
                }
                16 => {
                    // Release voice 2 (smooth linear ramp down over 4 blocks)
                    pool[2].releasing = true;
                }
                22 => {
                    // Voice steal voice 0 onto high octave (+12 st) with deterministic new seed
                    pool[0].gran.reset_with_seed(5555);
                    let _ = pool[0].gran.set_parameter(2, 0.5);
                    let _ = pool[0].gran.set_parameter(3, 12.0);
                    pool[0].active = true;
                    pool[0].releasing = false;
                    pool[0].gain = 0.25;
                }
                28 => {
                    // Rejected mismatched-rate swap on voice 3: ownership returned, zero RT drop!
                    let bad = bad_slot.take().unwrap();
                    match pool[3].gran.try_install_shared_source(bad) {
                        Err((GranularSourceError::TargetRateMismatch { .. }, returned)) => {
                            bad_slot = Some(returned);
                        }
                        _ => panic!("expected TargetRateMismatch"),
                    }
                }
                32 => {
                    // Live source swap src_a -> src_b across all 4 voices; park displaced src_a!
                    for (i, v) in pool.iter_mut().enumerate() {
                        let displaced = v
                            .gran
                            .try_install_shared_source(stage_b[i].take().unwrap())
                            .unwrap();
                        retired.push(displaced);
                        v.gran.reset_with_seed(7000 + i as u64);
                    }
                }
                _ => {}
            }

            let base = blk * BLOCK;
            for v in &mut pool {
                if !v.active {
                    continue;
                }
                v.gran.process_planar([&sil, &sil], [&mut v_l, &mut v_r]);
                for s in 0..BLOCK {
                    if v.releasing {
                        v.gain = (v.gain - 0.25 / (4.0 * BLOCK as f32)).max(0.0);
                        if v.gain == 0.0 {
                            v.active = false;
                            v.releasing = false;
                            v.gran.reset_with_seed(0);
                            break;
                        }
                    }
                    mix_l[base + s] += v_l[s] * v.gain;
                    mix_r[base + s] += v_r[s] * v.gain;
                }
            }
        }

        // Take remaining src_b handles off voices into retirement queue without dropping on RT.
        for v in &mut pool {
            retired.push(v.gran.take_shared_source());
        }
    });

    assert_eq!(
        rt_allocs, 0,
        "musical replay RT section must perform 0 allocs"
    );
    assert_eq!(
        rt_deallocs, 0,
        "musical replay RT section must perform 0 deallocs"
    );

    // Full buffer ownership accounting strictly off-thread:
    // - 4 displaced src_a + 4 taken src_b are sitting in `retired`
    // - `bad_slot` still holds the rejected 44.1 kHz handle
    assert_eq!(src_a.strong_count(), 1 + VOICES);
    assert_eq!(src_b.strong_count(), 1 + VOICES);
    assert_eq!(bad_rate_src.strong_count(), 2);
    retired.clear();
    bad_slot.take();
    assert_eq!(src_a.strong_count(), 1);
    assert_eq!(src_b.strong_count(), 1);
    assert_eq!(bad_rate_src.strong_count(), 1);

    (mix_l, mix_r)
}

#[test]
fn deterministic_musical_pool_replay_is_bit_exact_and_fully_accounts_buffers() {
    let src_a = make_tone_source(48_000.0, 8192, 220.0, 330.0);
    let src_b = make_tone_source(48_000.0, 4096, 440.0, 660.0);
    let bad_rate = make_tone_source(44_100.0, 1024, 110.0, 165.0);

    let (l1, r1) = run_musical_replay(&src_a, &src_b, &bad_rate);
    let (l2, r2) = run_musical_replay(&src_a, &src_b, &bad_rate);

    assert!(
        l1.iter().any(|s| s.abs() > 0.05),
        "replay must emit audible signal"
    );
    assert!(l1.iter().all(|s| s.is_finite()) && r1.iter().all(|s| s.is_finite()));
    assert_eq!(l1, l2, "musical replay L must be bit-for-bit deterministic");
    assert_eq!(r1, r2, "musical replay R must be bit-for-bit deterministic");

    // Final host handles are sole owners ready for off-thread drop.
    assert_eq!(src_a.strong_count(), 1);
    assert_eq!(src_b.strong_count(), 1);
    assert_eq!(bad_rate.strong_count(), 1);
}
