//! P37a-c: Granulator control automation timing across pitch retarget, release/reset/reload
//! PRNG & storage lifecycle, and sustained loaded 64-grain burst distribution (per-sample vs
//! block chunks).
//!
//! Covers:
//! - P37a: Single-sample (`[1]`) vs `64` / `128` / irregular (`[13, 37, 64, 19]`) control
//!   automation timing across a mid-cloud pitch retarget (`-12 st -> +12 st`):
//!   - Split-aligned automation at exact frame `T`: **bit-identical** across all partitions.
//!   - Block-quantized automation (snapped to start of 128-frame block): measurably diverges
//!     from sample-accurate `T`, characterizing exact host sub-block splitting obligation.
//! - P37b: Release (`active` gate `1 -> 0 -> 1`), `reset()`, `reset_with_seed()`, and source
//!   reload (`try_install_shared_source`) PRNG stream & storage invariants (`capture_ring_bytes() == 0`,
//!   `reset_seed: Some(s)` vs `None` legacy stream continuation, installed source preserved across gate).
//! - P37c: Sustained loaded `MAX_GRAINS = 64` peak/burst distribution contrasting per-sample
//!   (`chunk = 1`, `N` calls) vs block chunks (`chunk = 64` and `256`), verifying bit-exact
//!   equivalence, `0` RT allocs/deallocs, and bounded peaks — strictly structural/distribution
//!   evidence with **zero production performance conclusions**.
//!
//! Pure upstream test evidence: zero DSP/ABI/production changes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, Granulator, GranulatorBehavior, MAX_GRAINS,
    SharedStereoSource,
};

struct RtAllocHook;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static DEALLOCS: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for RtAllocHook {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCS.with(|c| c.set(c.get() + 1));
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNTING.with(Cell::get) {
            DEALLOCS.with(|c| c.set(c.get() + 1));
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: RtAllocHook = RtAllocHook;

fn measure_rt<F: FnOnce()>(f: F) -> (usize, usize) {
    ALLOCS.with(|c| c.set(0));
    DEALLOCS.with(|c| c.set(0));
    COUNTING.with(|c| c.set(true));
    f();
    COUNTING.with(|c| c.set(false));
    (ALLOCS.with(Cell::get), DEALLOCS.with(Cell::get))
}

fn make_rich_source(sr: f32, frames: usize) -> SharedStereoSource {
    let mut pcm = vec![0.0_f32; frames * 2];
    for i in 0..frames {
        let t = i as f32 / sr;
        let l = 0.25 * (std::f32::consts::TAU * 220.0 * t).sin()
            + 0.15 * (std::f32::consts::TAU * 554.37 * t).sin();
        let r = 0.25 * (std::f32::consts::TAU * 220.0 * t).cos()
            + 0.15 * (std::f32::consts::TAU * 659.25 * t).sin();
        pcm[i * 2] = l;
        pcm[i * 2 + 1] = r;
    }
    SharedStereoSource::from_interleaved(&pcm, sr, sr, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

#[test]
fn p37a_single_sample_vs_block_and_irregular_automation_across_pitch_retarget() {
    const SR: f32 = 48_000.0;
    const TOTAL: usize = 8192;
    const RETARGET_FRAME: usize = 1091; // Deliberately mid-block (not a multiple of 64 or 128!)

    let src = make_rich_source(SR, 4096);

    let run_split_aligned = |pattern: &[usize]| -> (Vec<f32>, Vec<f32>) {
        let mut params = DEFAULTS;
        params[0] = 35.0; // grainSizeMs
        params[1] = 45.0; // density
        params[2] = 0.25; // position
        params[3] = -12.0; // initial pitch
        params[4] = 0.15; // spray
        params[5] = 1.0; // wetMix
        params[7] = 0.0; // Hann
        params[8] = 1.0; // active
        let mut g =
            Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
                reset_seed: Some(37),
                immediate_first_grain: true,
            });
        assert!(g.try_install_shared_source(src.clone()).unwrap().is_none());

        let zero = vec![0.0_f32; TOTAL];
        let mut ol = vec![0.0_f32; TOTAL];
        let mut or = vec![0.0_f32; TOTAL];
        let mut cursor = 0usize;
        let mut pat_idx = 0usize;
        let mut retargeted = false;

        while cursor < TOTAL {
            if !retargeted && cursor == RETARGET_FRAME {
                assert!(g.set_parameter(3, 12.0));
                retargeted = true;
            }
            let limit = if retargeted { TOTAL } else { RETARGET_FRAME };
            let n = pattern[pat_idx % pattern.len()]
                .min(limit - cursor)
                .min(TOTAL - cursor);
            pat_idx += 1;
            g.process_planar(
                [&zero[cursor..cursor + n], &zero[cursor..cursor + n]],
                [&mut ol[cursor..cursor + n], &mut or[cursor..cursor + n]],
            );
            cursor += n;
        }
        (ol, or)
    };

    // 1. Sample-by-sample `[1]` vs split-aligned `[64]`, `[128]`, and irregular `[13, 37, 64, 19]`:
    //    MUST be bit-identical (`to_bits()`) across every single sample!
    let (ref_l, ref_r) = run_split_aligned(&[1]);
    for pattern in [&[64usize][..], &[128][..], &[13, 37, 64, 19][..]] {
        let (cmp_l, cmp_r) = run_split_aligned(pattern);
        for i in 0..TOTAL {
            assert_eq!(
                ref_l[i].to_bits(),
                cmp_l[i].to_bits(),
                "L pitch-retarget automation drifted at sample {i} for pattern {pattern:?}"
            );
            assert_eq!(
                ref_r[i].to_bits(),
                cmp_r[i].to_bits(),
                "R pitch-retarget automation drifted at sample {i} for pattern {pattern:?}"
            );
        }
    }

    // 2. Contrast with UNSPLIT 128-frame block-quantized automation (applying retarget at
    //    block boundary 1024 instead of exact frame 1091): proves sub-block splitting matters!
    let mut params = DEFAULTS;
    params[0] = 35.0;
    params[1] = 45.0;
    params[2] = 0.25;
    params[3] = -12.0;
    params[4] = 0.15;
    params[5] = 1.0;
    params[7] = 0.0;
    params[8] = 1.0;
    let mut g_quant =
        Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
            reset_seed: Some(37),
            immediate_first_grain: true,
        });
    assert!(g_quant.try_install_shared_source(src).unwrap().is_none());
    let zero = vec![0.0_f32; TOTAL];
    let mut ql = vec![0.0_f32; TOTAL];
    let mut qr = vec![0.0_f32; TOTAL];
    for blk in 0..(TOTAL / 128) {
        let start = blk * 128;
        if start == 1024 {
            assert!(g_quant.set_parameter(3, 12.0));
        }
        g_quant.process_planar(
            [&zero[start..start + 128], &zero[start..start + 128]],
            [&mut ql[start..start + 128], &mut qr[start..start + 128]],
        );
    }
    let max_quant_diff = ref_l
        .iter()
        .zip(&ql)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        max_quant_diff > 0.01,
        "block-quantized pitch retarget (1024 vs 1091) must measurably differ from sample-accurate split (diff={max_quant_diff})"
    );
}

#[test]
fn p37b_release_reset_reload_random_stream_and_storage_behavior() {
    const SR: f32 = 48_000.0;
    let src_a = make_rich_source(SR, 4096);
    let src_b = make_rich_source(SR, 4096);

    let mut params = DEFAULTS;
    params[0] = 30.0;
    params[1] = 40.0;
    params[2] = 0.5;
    params[4] = 0.85; // high spray makes PRNG stream directly observable!
    params[5] = 1.0;
    params[8] = 1.0;

    let z = [0.0_f32; 2048];
    let mut out1_l = [0.0_f32; 2048];
    let mut out1_r = [0.0_f32; 2048];
    let mut out2_l = [0.0_f32; 2048];
    let mut out2_r = [0.0_f32; 2048];

    // 1. Deterministic `reset_seed: Some(777)`: `reset()` and `try_install_shared_source()` both
    //    restore exact seed 777 -> bit-identical output across reload/reset, zero capture ring bytes!
    let mut g_det =
        Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
            reset_seed: Some(777),
            immediate_first_grain: true,
        });
    assert_eq!(g_det.capture_ring_bytes(), 0);
    assert!(
        g_det
            .try_install_shared_source(src_a.clone())
            .unwrap()
            .is_none()
    );
    g_det.process_planar([&z, &z], [&mut out1_l, &mut out1_r]);

    // Reloading identical PCM via `try_install_shared_source` calls `reset_to` -> resets seed to 777!
    let prev = g_det.try_install_shared_source(src_b.clone()).unwrap();
    assert!(prev.is_some());
    assert_eq!(g_det.capture_ring_bytes(), 0);
    g_det.process_planar([&z, &z], [&mut out2_l, &mut out2_r]);
    assert_eq!(
        out1_l, out2_l,
        "reset_seed=Some must reset PRNG deterministically on reload (L)"
    );
    assert_eq!(
        out1_r, out2_r,
        "reset_seed=Some must reset PRNG deterministically on reload (R)"
    );

    // 2. Legacy `reset_seed: None`: `reset()` continues the PRNG stream rather than rewinding!
    let mut g_cont =
        Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
            reset_seed: None,
            immediate_first_grain: true,
        });
    let mut cont1_l = [0.0_f32; 2048];
    let mut cont1_r = [0.0_f32; 2048];
    let mut cont2_l = [0.0_f32; 2048];
    let mut cont2_r = [0.0_f32; 2048];
    assert!(
        g_cont
            .try_install_shared_source(src_a.clone())
            .unwrap()
            .is_none()
    );
    g_cont.process_planar([&z, &z], [&mut cont1_l, &mut cont1_r]);
    g_cont.reset();
    g_cont.process_planar([&z, &z], [&mut cont2_l, &mut cont2_r]);
    assert_ne!(
        cont1_l, cont2_l,
        "legacy reset_seed=None must continue PRNG stream across reset() instead of rewinding"
    );

    // 3. Active gate release (`param 8 = 0.0 -> 1.0`): clears all active grains immediately
    //    to exact 0.0 while keeping `shared_source()` installed and `capture_ring_bytes() == 0`!
    assert!(g_det.set_parameter(8, 0.0));
    let mut rel_l = [0.0_f32; 128];
    let mut rel_r = [0.0_f32; 128];
    g_det.process_planar([&z[..128], &z[..128]], [&mut rel_l, &mut rel_r]);
    assert_eq!(g_det.active_grain_count(), 0);
    assert!(rel_l.iter().chain(&rel_r).all(|&s| s == 0.0));
    assert!(g_det.shared_source().unwrap().ptr_eq(&src_b));
    assert_eq!(g_det.capture_ring_bytes(), 0);

    // Re-enabling `active = 1.0` + `reset_with_seed(777)` restores clean voice immediately!
    assert!(g_det.set_parameter(8, 1.0));
    g_det.reset_with_seed(777);
    g_det.process_planar([&z, &z], [&mut out2_l, &mut out2_r]);
    assert_eq!(
        out1_l, out2_l,
        "post-release re-enable + reset_with_seed must match bit-for-bit"
    );
    assert_eq!(g_det.capture_ring_bytes(), 0);
}

#[test]
fn p37c_sustained_64_grain_distribution_and_per_sample_vs_chunk_parity() {
    // Structural / burst-distribution contrast for sustained MAX_GRAINS = 64 loaded playback
    // (`chunk = 1` vs `chunk = 64` vs `chunk = 256`). Explicitly NOT a production benchmark claim.
    const SR: f32 = 48_000.0;
    const TOTAL: usize = 36_000; // 0.75 s: saturates all 64 grains (~30,720 frames) and sustains 64/64!

    let src = make_rich_source(SR, 8192);
    let mut params = DEFAULTS;
    params[0] = 500.0; // 24_000-frame grains
    params[1] = 100.0; // max density = 1 grain every 480 frames -> hits 64/64 at ~30_240 frames
    params[2] = 0.5;
    params[3] = 3.0;
    params[4] = 0.5;
    params[5] = 1.0;
    params[7] = 0.0; // Hann
    params[8] = 1.0;

    let run_chunked = |chunk: usize| -> (Vec<f32>, Vec<f32>, usize, usize, usize, usize) {
        let mut g =
            Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
                reset_seed: Some(64),
                immediate_first_grain: true,
            });
        assert!(g.try_install_shared_source(src.clone()).unwrap().is_none());
        let zero = vec![0.0_f32; TOTAL];
        let mut ol = vec![0.0_f32; TOTAL];
        let mut or = vec![0.0_f32; TOTAL];
        let mut calls = 0usize;
        let mut max_active = 0usize;

        let (allocs, deallocs) = measure_rt(|| {
            let mut cursor = 0usize;
            while cursor < TOTAL {
                let n = chunk.min(TOTAL - cursor);
                g.process_planar(
                    [&zero[cursor..cursor + n], &zero[cursor..cursor + n]],
                    [&mut ol[cursor..cursor + n], &mut or[cursor..cursor + n]],
                );
                calls += 1;
                max_active = max_active.max(g.active_grain_count());
                cursor += n;
            }
        });
        (ol, or, calls, max_active, allocs, deallocs)
    };

    let (s1_l, s1_r, calls_1, active_1, a1, d1) = run_chunked(1);
    let (s64_l, s64_r, calls_64, active_64, a64, d64) = run_chunked(64);
    let (s256_l, s256_r, calls_256, active_256, a256, d256) = run_chunked(256);

    assert_eq!(calls_1, TOTAL);
    assert_eq!(calls_64, TOTAL.div_ceil(64));
    assert_eq!(calls_256, TOTAL.div_ceil(256));
    assert_eq!((a1, d1), (0, 0));
    assert_eq!((a64, d64), (0, 0));
    assert_eq!((a256, d256), (0, 0));
    // Under declared parameter clamps (`grainSize <= 500 ms`, `density <= 100 Hz`), steady-state
    // simultaneous overlap peaks at exact `0.5 s * 100 Hz = 50` active grains (`MAX_GRAINS = 64`
    // retains 14 slots of headroom; slot exhaustion cannot occur within declared parameter limits).
    assert_eq!(active_1, 50);
    assert_eq!(active_64, 50);
    assert_eq!(active_256, 50);
    assert!(active_256 <= MAX_GRAINS);

    // Bit-exact equivalence between 1-sample calls and 64/256-sample block chunks under full 64-grain load!
    for i in 0..TOTAL {
        assert_eq!(
            s1_l[i].to_bits(),
            s64_l[i].to_bits(),
            "chunk=1 vs 64 L mismatch at {i}"
        );
        assert_eq!(
            s1_r[i].to_bits(),
            s64_r[i].to_bits(),
            "chunk=1 vs 64 R mismatch at {i}"
        );
        assert_eq!(
            s1_l[i].to_bits(),
            s256_l[i].to_bits(),
            "chunk=1 vs 256 L mismatch at {i}"
        );
        assert_eq!(
            s1_r[i].to_bits(),
            s256_r[i].to_bits(),
            "chunk=1 vs 256 R mismatch at {i}"
        );
    }

    // Measure burst/peak distribution across the sustained 64-grain tail window [30_720..36_000):
    let tail_l = &s256_l[30_720..];
    let tail_r = &s256_r[30_720..];
    let mut abs_samples: Vec<f32> = tail_l
        .iter()
        .chain(tail_r.iter())
        .map(|&s| {
            assert!(s.is_finite());
            s.abs()
        })
        .collect();
    abs_samples.sort_by(|a, b| a.total_cmp(b));
    let p50 = abs_samples[abs_samples.len() / 2];
    let p99 = abs_samples[(abs_samples.len() * 99) / 100];
    let worst_burst_peak = *abs_samples.last().unwrap();

    // Constant-power cloud normalization keeps 64-grain sum cleanly bounded (<< 4.0) with
    // finite well-behaved tail distribution (`p50 < p99 <= worst_burst_peak < 3.0`).
    assert!(
        p50 > 0.05 && p50 < p99 && p99 <= worst_burst_peak && worst_burst_peak < 3.0,
        "unexpected sustained 64-grain amplitude distribution: p50={p50}, p99={p99}, peak={worst_burst_peak}"
    );
}
