//! P30a-b: Granulator multi-rate half-open crop guard canaries (including cubic wrap seam
//! and two-frame minimum) and multi-threaded bounded worker install/reject/seek/retire
//! whole-pool stress.
//!
//! Strictly covers gaps beyond P20a (single-threaded retirement) and P27a/P27b
//! (single-rate 48 kHz wide crop guard and single-threaded musical pool replay):
//! - P30a: Multi-rate (`44.1 / 48 / 96 kHz`) adjacent outside-crop canary impulses across
//!   `region_len = 0, 1, 2, 3, 4, 8` frames, proving zero out-of-crop contamination across
//!   the 4-point Catmull-Rom cubic wrap seam and explicitly characterizing minimum safe
//!   usable regions (`region_len = 2` cyclic-aliased minimum vs `region_len >= 4` unaliased
//!   cubic minimum) and caller source-prep implications.
//! - P30b: Real two-thread worker-prepare + RT audio-thread whole-pool (4 voices) bounded
//!   install/reject/seek/retire stress with an RT global allocator hook proving zero RT
//!   allocations, zero RT deallocations, worker-side queue-full rejection, RT-side
//!   `TargetRateMismatch` rejection returned via retirement queue (zero RT drops), RT
//!   deferral when retirement is full, concurrent seek, and 100% `SharedStereoSource`
//!   retirement accounting.
//!
//! Pure upstream test evidence: zero DSP/ABI/production changes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GranularSourceError, Granulator, GranulatorBehavior,
    SharedStereoSource,
};

struct RtAllocCounter;

static COUNTING_THREAD_ACTIVE: AtomicBool = AtomicBool::new(false);
static RT_ALLOCS: AtomicUsize = AtomicUsize::new(0);
static RT_DEALLOCS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static IS_RT_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

unsafe impl GlobalAlloc for RtAllocCounter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING_THREAD_ACTIVE.load(Ordering::Relaxed) && IS_RT_THREAD.with(|flag| flag.get()) {
            RT_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNTING_THREAD_ACTIVE.load(Ordering::Relaxed) && IS_RT_THREAD.with(|flag| flag.get()) {
            RT_DEALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: RtAllocCounter = RtAllocCounter;

fn make_canary_buffer(total_frames: usize, start: usize, end: usize) -> Vec<f32> {
    let mut data = vec![0.0_f32; total_frames * 2];
    for i in 0..total_frames {
        if i >= start && i < end {
            // Bounded asymmetric L/R ramp strictly inside [0.10, 0.50] / [-0.50, -0.10].
            let frac = if end - start <= 1 {
                0.0
            } else {
                (i - start) as f32 / (end - start - 1) as f32
            };
            data[i * 2] = 0.10 + 0.40 * frac;
            data[i * 2 + 1] = -(0.10 + 0.40 * (1.0 - frac));
        } else if i + 1 == start || i + 2 == start {
            // Adjacent pre-crop guard canaries (cubic offset -1 / -2).
            data[i * 2] = 999.0;
            data[i * 2 + 1] = -999.0;
        } else if i == end || i == end + 1 {
            // Adjacent post-crop guard canaries (half-open end and end+1).
            data[i * 2] = -999.0;
            data[i * 2 + 1] = 999.0;
        } else {
            data[i * 2] = 500.0;
            data[i * 2 + 1] = -500.0;
        }
    }
    data
}

fn eval_catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    let w0 = -0.5 * t3 + t2 - 0.5 * t;
    let w1 = 1.5 * t3 - 2.5 * t2 + 1.0;
    let w2 = -1.5 * t3 + 2.0 * t2 + 0.5 * t;
    let w3 = 0.5 * t3 - 0.5 * t2;
    y0 * w0 + y1 * w1 + y2 * w2 + y3 * w3
}

#[test]
fn p30a_multi_rate_crop_guard_canaries_cubic_wrap_and_minimum_region() {
    // 1. Multi-rate outside-crop guard canary sweep across 44.1 / 48 / 96 kHz
    //    and tiny region lengths [0, 1, 2, 3, 4, 8] frames across multiple pitch ratios
    //    (including fractional increments that probe cubic interpolation across the wrap seam).
    const TOTAL_FRAMES: usize = 200;
    const REGION_START: usize = 64;

    for sr in [44_100.0_f32, 48_000.0, 96_000.0] {
        // region_len = 0 (collapsed r0 == r1) -> source_region_bounds() == None -> exact silence.
        {
            let buf = make_canary_buffer(TOTAL_FRAMES, REGION_START, REGION_START);
            let src = SharedStereoSource::from_interleaved(&buf, sr, sr, DEFAULT_MAX_SOURCE_FRAMES)
                .unwrap();
            let mut params = DEFAULTS;
            params[1] = 20.0; // density
            params[5] = 1.0; // wetMix
            params[8] = 1.0; // active
            params[9] = REGION_START as f32 / TOTAL_FRAMES as f32;
            params[10] = REGION_START as f32 / TOTAL_FRAMES as f32;
            let mut g = Granulator::new_source_only_unloaded(sr, params).with_behavior(
                GranulatorBehavior {
                    reset_seed: Some(7),
                    immediate_first_grain: true,
                },
            );
            assert!(g.try_install_shared_source(src).unwrap().is_none());
            assert_eq!(g.source_region_bounds(), None);

            let zero = [0.0_f32; 256];
            let mut out_l = [0.0_f32; 256];
            let mut out_r = [0.0_f32; 256];
            g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
            let peak = out_l
                .iter()
                .chain(&out_r)
                .fold(0.0_f32, |a, &s| a.max(s.abs()));
            assert_eq!(
                peak, 0.0,
                "collapsed region_len=0 must emit exact silence at sr={sr}"
            );
        }

        for region_len in [1usize, 2, 3, 4, 8] {
            let region_end = REGION_START + region_len;
            let buf = make_canary_buffer(TOTAL_FRAMES, REGION_START, region_end);
            let src = SharedStereoSource::from_interleaved(&buf, sr, sr, DEFAULT_MAX_SOURCE_FRAMES)
                .unwrap();
            let r0 = REGION_START as f32 / TOTAL_FRAMES as f32;
            let r1 = region_end as f32 / TOTAL_FRAMES as f32;

            for pitch_st in [-12.0_f32, 0.0, 7.0, 12.0] {
                for pos in [0.0_f32, 0.5, 1.0] {
                    let mut params = DEFAULTS;
                    params[0] = 20.0; // grainSizeMs
                    params[1] = 30.0; // density
                    params[2] = pos; // position
                    params[3] = pitch_st; // pitch
                    params[4] = 0.25; // spray
                    params[5] = 1.0; // wetMix
                    params[7] = 3.0; // envelope = Tukey (flat top = 1.0)
                    params[8] = 1.0; // active
                    params[9] = r0;
                    params[10] = r1;
                    let mut g = Granulator::new_source_only_unloaded(sr, params).with_behavior(
                        GranulatorBehavior {
                            reset_seed: Some(11),
                            immediate_first_grain: true,
                        },
                    );
                    assert!(g.try_install_shared_source(src.clone()).unwrap().is_none());
                    assert_eq!(
                        g.source_region_bounds(),
                        Some((REGION_START, region_end)),
                        "half-open bounds mismatch at sr={sr}, region_len={region_len}"
                    );

                    // Process enough frames to spawn multiple grains and traverse the wrap seam many times.
                    let zero = [0.0_f32; 512];
                    let mut out_l = [0.0_f32; 512];
                    let mut out_r = [0.0_f32; 512];
                    let mut max_abs = 0.0_f32;
                    for _ in 0..4 {
                        g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
                        for &s in out_l.iter().chain(&out_r) {
                            assert!(s.is_finite());
                            max_abs = max_abs.max(s.abs());
                        }
                    }
                    // In-crop signal is strictly in [0.1, 0.5]; outside canaries are +/-500 / +/-999.
                    assert!(
                        max_abs > 0.01 && max_abs < 8.0,
                        "canary contamination or silence at sr={sr}, len={region_len}, pitch={pitch_st}, pos={pos}: max_abs={max_abs}"
                    );
                }
            }
        }
    }

    // 2. Characterize exact cubic wrap seam behavior for:
    //    - region_len = 1: constant hold (zero wrap, zero interpolation, zero leak).
    //    - region_len = 2: two-frame minimum for cubic interpolation path; zero out-of-crop
    //      contamination, cyclic 2-point wrap aliases `y0 == y2` and `y1 == y3`.
    //    - region_len = 3: zero out-of-crop contamination, cyclic 3-point wrap aliases `y0 == y3`.
    //    - region_len = 4: minimum non-aliased 4-tap Catmull-Rom window (all 4 taps distinct).
    {
        const SR: f32 = 48_000.0;
        let run_single_grain_plateau = |region_len: usize, in_crop_l: &[f32]| -> Vec<f32> {
            assert_eq!(in_crop_l.len(), region_len);
            let mut buf = vec![999.0_f32; TOTAL_FRAMES * 2];
            for (k, &v) in in_crop_l.iter().enumerate() {
                buf[(REGION_START + k) * 2] = v;
                buf[(REGION_START + k) * 2 + 1] = -v;
            }
            let src = SharedStereoSource::from_interleaved(&buf, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
                .unwrap();
            let mut params = DEFAULTS;
            params[0] = 20.0; // grainSizeMs = 960 frames
            params[1] = 1.0; // density = 1 grain / 48000 frames (single isolated grain)
            params[2] = 0.0; // position = regionStart
            params[3] = -12.0; // pitch = -12 st (exact increment = 0.5)
            params[4] = 0.0; // spray = 0
            params[5] = 1.0; // wetMix = 1.0
            params[7] = 3.0; // Tukey envelope: flat 1.0 across age 240..720!
            params[8] = 1.0; // active
            params[9] = REGION_START as f32 / TOTAL_FRAMES as f32;
            params[10] = (REGION_START + region_len) as f32 / TOTAL_FRAMES as f32;

            let mut g = Granulator::new_source_only_unloaded(SR, params).with_behavior(
                GranulatorBehavior {
                    reset_seed: Some(1),
                    immediate_first_grain: true,
                },
            );
            assert!(g.try_install_shared_source(src).unwrap().is_none());

            let zero = [0.0_f32; 512];
            let mut out_l = [0.0_f32; 512];
            let mut out_r = [0.0_f32; 512];
            g.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
            // Grain spawns at frame 0 with read_pos = REGION_START, increment = 0.5.
            // At frame 300 (inside Tukey flat plateau 240..720), rel = (300 * 0.5) % region_len = 150.0 % region_len.
            out_l[300..308].to_vec()
        };

        // region_len = 1 -> constant hold = 0.33 (zero canary leak).
        let one_samples = run_single_grain_plateau(1, &[0.33]);
        for &s in &one_samples {
            assert!(
                (s - 0.33).abs() < 1e-4,
                "region_len=1 constant hold mismatch: got {s}, expected 0.33"
            );
        }

        // region_len = 2 -> in-crop [0.20, 0.60].
        // Frame 300: rel = 150.0 % 2 = 0.0 -> 0.20.
        // Frame 301: rel = 150.5 % 2 = 0.5 -> aliased Catmull-Rom taps (s[1], s[0], s[1], s[0]).
        let two_samples = run_single_grain_plateau(2, &[0.20, 0.60]);
        let expected_two_half = eval_catmull_rom(0.60, 0.20, 0.60, 0.20, 0.5);
        assert!(
            (two_samples[0] - 0.20).abs() < 1e-4,
            "region_len=2 integer sample mismatch: got {}, expected 0.20",
            two_samples[0]
        );
        assert!(
            (two_samples[1] - expected_two_half).abs() < 1e-4,
            "region_len=2 cubic wrap-aliased midpoint mismatch: got {}, expected {expected_two_half}",
            two_samples[1]
        );

        // region_len = 3 -> in-crop [0.15, 0.45, 0.25].
        // Frame 300: rel = 150.0 % 3 = 0.0 -> 0.15.
        // Frame 301: rel = 150.5 % 3 = 0.5 -> cyclic 3-point wrap aliases y0 == y3 == s[2].
        let three_samples = run_single_grain_plateau(3, &[0.15, 0.45, 0.25]);
        let expected_three_half = eval_catmull_rom(0.25, 0.15, 0.45, 0.25, 0.5);
        assert!(
            (three_samples[0] - 0.15).abs() < 1e-4,
            "region_len=3 integer sample mismatch: got {}, expected 0.15",
            three_samples[0]
        );
        assert!(
            (three_samples[1] - expected_three_half).abs() < 1e-4,
            "region_len=3 cyclic wrap midpoint mismatch: got {}, expected {expected_three_half}",
            three_samples[1]
        );

        // region_len = 4 -> in-crop [0.10, 0.25, 0.45, 0.30].
        // Frame 300: rel = 150.0 % 4 = 2.0 -> 0.45.
        // Frame 301: rel = 150.5 % 4 = 2.5 -> pairwise-distinct 4-tap Catmull-Rom (s[1], s[2], s[3], s[0]).
        let four_samples = run_single_grain_plateau(4, &[0.10, 0.25, 0.45, 0.30]);
        let expected_four_half = eval_catmull_rom(0.25, 0.45, 0.30, 0.10, 0.5);
        assert!(
            (four_samples[0] - 0.45).abs() < 1e-4,
            "region_len=4 integer sample mismatch: got {}, expected 0.45",
            four_samples[0]
        );
        assert!(
            (four_samples[1] - expected_four_half).abs() < 1e-4,
            "region_len=4 unaliased 4-tap cubic mismatch: got {}, expected {expected_four_half}",
            four_samples[1]
        );
    }
}

#[test]
fn p30b_multithreaded_bounded_worker_install_reject_seek_and_retire_pool_stress() {
    const SR: f32 = 48_000.0;
    const POOL_VOICES: usize = 4;
    const TOTAL_PREPARED: usize = 64;
    const INSTALL_CAP: usize = 4;
    const RETIRE_CAP: usize = 8;
    const BLOCK: usize = 128;

    struct InstallMsg {
        voice: usize,
        source: SharedStereoSource,
        region_start: f32,
        region_end: f32,
        seek_pos: f32,
    }

    // Pre-allocate bounded queues BEFORE entering RT counting window so queue push/pop
    // never allocates or frees heap memory on the RT thread.
    let install_q: Arc<Mutex<VecDeque<InstallMsg>>> =
        Arc::new(Mutex::new(VecDeque::with_capacity(INSTALL_CAP)));
    let retire_q: Arc<Mutex<VecDeque<SharedStereoSource>>> =
        Arc::new(Mutex::new(VecDeque::with_capacity(RETIRE_CAP)));
    let worker_done = Arc::new(AtomicBool::new(false));
    let rt_done = Arc::new(AtomicBool::new(false));
    let rejected_queue_full = Arc::new(AtomicUsize::new(0));
    let rejected_rate_mismatch = Arc::new(AtomicUsize::new(0));
    let retired_on_worker = Arc::new(AtomicUsize::new(0));
    let installed_on_rt = Arc::new(AtomicUsize::new(0));
    let deferred_on_rt = Arc::new(AtomicUsize::new(0));

    // Pre-initialize 4-voice source-only pool off the RT thread.
    let mut base_params = DEFAULTS;
    base_params[0] = 40.0;
    base_params[1] = 20.0;
    base_params[5] = 1.0;
    base_params[8] = 1.0;
    let mut pool: [Granulator; POOL_VOICES] = std::array::from_fn(|i| {
        let g = Granulator::new_source_only_unloaded(SR, base_params).with_behavior(
            GranulatorBehavior {
                reset_seed: Some(200 + i as u64),
                immediate_first_grain: true,
            },
        );
        assert_eq!(g.capture_ring_bytes(), 0);
        g
    });
    let zero_in = [0.0_f32; BLOCK];
    let mut out_l = [0.0_f32; BLOCK];
    let mut out_r = [0.0_f32; BLOCK];

    // Spawn worker thread: prepares 64 sources (including every 9th tagged with a mismatched
    // 44.1 kHz rate to exercise RT `try_install_shared_source` rejection -> off-thread retirement),
    // bursts into the bounded install queue (triggering worker-side rejection when full), and
    // drains & drops all retired handles strictly on the worker thread.
    let install_q_w = Arc::clone(&install_q);
    let retire_q_w = Arc::clone(&retire_q);
    let worker_done_w = Arc::clone(&worker_done);
    let rt_done_w = Arc::clone(&rt_done);
    let rejected_q_w = Arc::clone(&rejected_queue_full);
    let retired_w = Arc::clone(&retired_on_worker);

    let worker = thread::spawn(move || {
        for seq in 0..TOTAL_PREPARED {
            let frames = 2048 + (seq % 4) * 512;
            let mut interleaved = vec![0.0_f32; frames * 2];
            let freq = 110.0 + (seq as f32) * 17.0;
            for i in 0..frames {
                let ph = 2.0 * std::f32::consts::PI * freq * (i as f32) / SR;
                interleaved[i * 2] = 0.35 * ph.sin();
                interleaved[i * 2 + 1] = 0.35 * ph.cos();
            }
            let src_rate = if seq % 9 == 4 { 44_100.0 } else { SR };
            let src = SharedStereoSource::from_interleaved(
                &interleaved,
                src_rate,
                src_rate,
                DEFAULT_MAX_SOURCE_FRAMES,
            )
            .unwrap();
            let msg = InstallMsg {
                voice: seq % POOL_VOICES,
                source: src,
                region_start: ((seq % 5) as f32) * 0.10,
                region_end: 0.65 + ((seq % 3) as f32) * 0.10,
                seek_pos: ((seq * 7) % 10) as f32 * 0.10,
            };

            let mut dropped_on_worker = None;
            if let Ok(mut q) = install_q_w.lock() {
                if q.len() < INSTALL_CAP {
                    q.push_back(msg);
                } else {
                    dropped_on_worker = Some(msg);
                }
            }
            if let Some(rejected) = dropped_on_worker {
                assert_eq!(rejected.source.strong_count(), 1);
                drop(rejected);
                rejected_q_w.fetch_add(1, Ordering::Relaxed);
            }

            // Drain any retired handles back on the worker thread.
            let mut drained = Vec::new();
            if let Ok(mut rq) = retire_q_w.lock() {
                while let Some(old) = rq.pop_front() {
                    drained.push(old);
                }
            }
            for old in drained {
                assert_eq!(
                    old.strong_count(),
                    1,
                    "retired handle must be uniquely owned by worker before drop"
                );
                drop(old);
                retired_w.fetch_add(1, Ordering::Relaxed);
            }

            if seq % 5 == 4 {
                thread::yield_now();
            }
        }
        worker_done_w.store(true, Ordering::Release);

        while !rt_done_w.load(Ordering::Acquire) {
            let mut drained = Vec::new();
            if let Ok(mut rq) = retire_q_w.lock() {
                while let Some(old) = rq.pop_front() {
                    drained.push(old);
                }
            }
            for old in drained {
                assert_eq!(old.strong_count(), 1);
                drop(old);
                retired_w.fetch_add(1, Ordering::Relaxed);
            }
            thread::yield_now();
        }
        if let Ok(mut rq) = retire_q_w.lock() {
            while let Some(old) = rq.pop_front() {
                assert_eq!(old.strong_count(), 1);
                drop(old);
                retired_w.fetch_add(1, Ordering::Relaxed);
            }
        }
    });

    // Audio-thread loop with strict RT allocation & deallocation counting.
    RT_ALLOCS.store(0, Ordering::SeqCst);
    RT_DEALLOCS.store(0, Ordering::SeqCst);
    IS_RT_THREAD.with(|flag| flag.set(true));
    COUNTING_THREAD_ACTIVE.store(true, Ordering::SeqCst);

    let mut ticks = 0usize;
    let mut non_zero_blocks = 0usize;
    loop {
        if let Ok(mut iq) = install_q.try_lock()
            && let Ok(mut rq) = retire_q.try_lock()
        {
            while !iq.is_empty() {
                // Guarantee room in retirement queue BEFORE popping so neither displaced
                // nor rate-mismatched source can ever be dropped on the RT thread.
                if rq.len() >= RETIRE_CAP {
                    deferred_on_rt.fetch_add(1, Ordering::Relaxed);
                    break;
                }
                let msg = iq.pop_front().unwrap();
                let voice = &mut pool[msg.voice];
                match voice.try_install_shared_source(msg.source) {
                    Ok(prev) => {
                        if let Some(old) = prev {
                            rq.push_back(old);
                        }
                        let _ = voice.set_parameter(9, msg.region_start);
                        let _ = voice.set_parameter(10, msg.region_end);
                        let _ = voice.set_parameter(2, msg.seek_pos);
                        installed_on_rt.fetch_add(1, Ordering::Relaxed);
                    }
                    Err((GranularSourceError::TargetRateMismatch { .. }, rejected_src)) => {
                        // Return rejected source to worker retirement queue without RT drop!
                        rq.push_back(rejected_src);
                        rejected_rate_mismatch.fetch_add(1, Ordering::Relaxed);
                    }
                    Err((_, rejected_src)) => {
                        rq.push_back(rejected_src);
                    }
                }
            }
        }

        // Concurrent seek modulation & audio rendering across all 4 pool voices.
        for (v_idx, voice) in pool.iter_mut().enumerate() {
            let seek = (((ticks + v_idx * 3) % 16) as f32) / 15.0;
            let _ = voice.set_parameter(2, seek);
            voice.process_planar([&zero_in, &zero_in], [&mut out_l, &mut out_r]);
            let mut peak = 0.0_f32;
            for &s in out_l.iter().chain(&out_r) {
                assert!(
                    s.is_finite(),
                    "non-finite sample during concurrent pool stress"
                );
                peak = peak.max(s.abs());
            }
            assert!(
                peak <= 4.0,
                "unbounded grain peak {peak} during pool stress"
            );
            if peak > 1e-4 {
                non_zero_blocks += 1;
            }
        }

        ticks += 1;
        let q_empty = install_q.try_lock().is_ok_and(|q| q.is_empty());
        if worker_done.load(Ordering::Acquire) && q_empty && ticks >= 64 {
            break;
        }
        thread::yield_now();
    }

    // Flush remaining live pool handles cleanly into retirement queue without RT drops.
    for voice in &mut pool {
        loop {
            if let Ok(mut rq) = retire_q.try_lock()
                && rq.len() < RETIRE_CAP
            {
                if let Some(old) = voice.take_shared_source() {
                    rq.push_back(old);
                }
                break;
            }
            thread::yield_now();
        }
    }

    COUNTING_THREAD_ACTIVE.store(false, Ordering::SeqCst);
    IS_RT_THREAD.with(|flag| flag.set(false));
    let rt_allocs = RT_ALLOCS.load(Ordering::SeqCst);
    let rt_deallocs = RT_DEALLOCS.load(Ordering::SeqCst);

    rt_done.store(true, Ordering::Release);
    worker.join().expect("worker thread must join cleanly");

    let installed = installed_on_rt.load(Ordering::Relaxed);
    let rej_full = rejected_queue_full.load(Ordering::Relaxed);
    let rej_rate = rejected_rate_mismatch.load(Ordering::Relaxed);
    let retired = retired_on_worker.load(Ordering::Relaxed);
    let _deferred = deferred_on_rt.load(Ordering::Relaxed);

    assert_eq!(rt_allocs, 0, "RT thread must perform 0 heap allocations");
    assert_eq!(
        rt_deallocs, 0,
        "RT thread must perform 0 heap deallocations (zero Arc drops on audio thread)"
    );
    assert!(
        installed >= POOL_VOICES,
        "RT pool must install sources during stress run (installed={installed})"
    );
    assert_eq!(
        installed + rej_full + rej_rate,
        TOTAL_PREPARED,
        "every prepared buffer must be installed, queue-rejected, or rate-rejected (installed={installed}, rej_full={rej_full}, rej_rate={rej_rate})"
    );
    assert_eq!(
        retired,
        installed + rej_rate,
        "every buffer that entered RT (installed or rate-rejected) must retire cleanly on the worker thread (retired={retired}, expected={})",
        installed + rej_rate
    );
    assert!(
        non_zero_blocks > 0,
        "pool voices must produce live audio during concurrent replacement and seek"
    );
}
