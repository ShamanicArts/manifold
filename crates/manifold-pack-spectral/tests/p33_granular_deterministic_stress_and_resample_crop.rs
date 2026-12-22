//! P33a-c: Deterministic Granulator rejection/deferral paths, resample-before-vs-after-crop
//! guard canaries, and 1..=4 target-frame f32 endpoint rounding near start/end of long buffers.
//!
//! Strictly covers gaps beyond P20a, P27a-c, and P30a-b:
//! - P33a: Three isolated deterministic cases forcing (1) worker queue-full rejection,
//!   (2) RT `TargetRateMismatch` rejection, and (3) RT retirement-full deferral separately,
//!   asserting exact path counts, `strong_count` ownership, unchanged live voice rendering,
//!   and zero RT heap allocations/deallocations.
//! - P33b: Guard-canary comparison of **resampling BEFORE native crop** vs **cropping BEFORE
//!   resampling** across non-integer rate ratios (`44.1 -> 48`, `48 -> 44.1`, `44.1 -> 96 kHz`),
//!   explicitly distinguishing linear resampler boundary bleed from in-grain Catmull-Rom wrapping.
//! - P33c: Maps `1..=4` target-frame endpoint rounding near start (`0..4`) and end (`N-4..N`)
//!   of long buffers (`100_000`, `1_000_000`, `4_800_000`, `10_000_000` frames) under `f32`
//!   normalized crop coordinates, characterizing exact ULP loss near `1.0` without modifying DSP.
//!
//! Pure upstream test evidence: zero DSP/ABI/production changes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::VecDeque;

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GranularSourceError, Granulator, GranulatorBehavior,
    SharedStereoSource,
};

struct CountingAlloc;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static DEALLOCS: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAlloc {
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
static ALLOCATOR: CountingAlloc = CountingAlloc;

fn measure_rt<F: FnOnce()>(f: F) -> (usize, usize) {
    ALLOCS.with(|c| c.set(0));
    DEALLOCS.with(|c| c.set(0));
    COUNTING.with(|c| c.set(true));
    f();
    COUNTING.with(|c| c.set(false));
    (ALLOCS.with(Cell::get), DEALLOCS.with(Cell::get))
}

fn make_tone(sr: f32, frames: usize, hz: f32) -> SharedStereoSource {
    let mut pcm = vec![0.0_f32; frames * 2];
    for i in 0..frames {
        let ph = std::f32::consts::TAU * hz * i as f32 / sr;
        pcm[i * 2] = 0.35 * ph.sin();
        pcm[i * 2 + 1] = 0.35 * ph.cos();
    }
    SharedStereoSource::from_interleaved(&pcm, sr, sr, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

fn make_granulator(sr: f32, seed: u64) -> Granulator {
    let mut params = DEFAULTS;
    params[0] = 30.0; // grainSizeMs
    params[1] = 25.0; // density
    params[4] = 0.0; // spray
    params[5] = 1.0; // wetMix
    params[7] = 3.0; // Tukey
    params[8] = 1.0; // active
    Granulator::new_source_only_unloaded(sr, params).with_behavior(GranulatorBehavior {
        reset_seed: Some(seed),
        immediate_first_grain: true,
    })
}

#[test]
fn p33a_deterministic_rejection_and_retirement_full_deferral_paths() {
    const SR: f32 = 48_000.0;
    const BLOCK: usize = 128;
    let zero = [0.0_f32; BLOCK];
    let mut out_l = [0.0_f32; BLOCK];
    let mut out_r = [0.0_f32; BLOCK];

    // Establish reference live voice rendering on `src_live` so every rejected/deferred case
    // can prove the live voice was untouched bit-for-bit!
    let src_live = make_tone(SR, 2048, 220.0);
    let mut ref_voice = make_granulator(SR, 42);
    assert!(
        ref_voice
            .try_install_shared_source(src_live.clone())
            .unwrap()
            .is_none()
    );
    let mut ref_l = [0.0_f32; BLOCK];
    let mut ref_r = [0.0_f32; BLOCK];
    ref_voice.process_planar([&zero, &zero], [&mut ref_l, &mut ref_r]);
    assert!(ref_l.iter().any(|&s| s.abs() > 1e-4));

    // --- Path 1: Worker queue-full rejection (exact counts, ownership, unchanged live voice) ---
    {
        const INSTALL_CAP: usize = 2;
        let mut install_q: VecDeque<SharedStereoSource> = VecDeque::with_capacity(INSTALL_CAP);
        let mut live = make_granulator(SR, 42);
        assert!(
            live.try_install_shared_source(src_live.clone())
                .unwrap()
                .is_none()
        );

        let mut accepted = 0usize;
        let mut rejected_queue_full = 0usize;
        for k in 0..5 {
            let candidate = make_tone(SR, 2048, 300.0 + k as f32 * 50.0);
            if install_q.len() < INSTALL_CAP {
                install_q.push_back(candidate);
                accepted += 1;
            } else {
                assert_eq!(candidate.strong_count(), 1);
                drop(candidate);
                rejected_queue_full += 1;
            }
        }
        assert_eq!(accepted, 2);
        assert_eq!(rejected_queue_full, 3);
        assert!(live.shared_source().unwrap().ptr_eq(&src_live));
        live.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
        assert_eq!(
            out_l, ref_l,
            "queue-full rejection must leave live voice bit-identical (L)"
        );
        assert_eq!(
            out_r, ref_r,
            "queue-full rejection must leave live voice bit-identical (R)"
        );
    }

    // --- Path 2: RT TargetRateMismatch rejection -> returned to retirement queue, zero RT drops ---
    {
        let mut install_q: VecDeque<SharedStereoSource> = VecDeque::with_capacity(2);
        let mut retire_q: VecDeque<SharedStereoSource> = VecDeque::with_capacity(2);
        let mut live = make_granulator(SR, 42);
        assert!(
            live.try_install_shared_source(src_live.clone())
                .unwrap()
                .is_none()
        );

        let bad_441 = make_tone(44_100.0, 2048, 440.0);
        assert_eq!(bad_441.strong_count(), 1);
        install_q.push_back(bad_441);

        let mut rate_rejected = 0usize;
        let mut installed = 0usize;
        let (allocs, deallocs) = measure_rt(|| {
            if let Some(candidate) = install_q.pop_front() {
                match live.try_install_shared_source(candidate) {
                    Ok(prev) => {
                        if let Some(old) = prev {
                            retire_q.push_back(old);
                        }
                        installed += 1;
                    }
                    Err((GranularSourceError::TargetRateMismatch { .. }, rejected)) => {
                        retire_q.push_back(rejected);
                        rate_rejected += 1;
                    }
                    Err((_, rejected)) => {
                        retire_q.push_back(rejected);
                    }
                }
            }
            live.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
        });

        assert_eq!(
            (allocs, deallocs),
            (0, 0),
            "RT rate rejection must do 0 allocs/deallocs"
        );
        assert_eq!(installed, 0);
        assert_eq!(rate_rejected, 1);
        assert!(live.shared_source().unwrap().ptr_eq(&src_live));
        assert_eq!(
            out_l, ref_l,
            "RT rate rejection must leave live voice bit-identical (L)"
        );
        assert_eq!(
            out_r, ref_r,
            "RT rate rejection must leave live voice bit-identical (R)"
        );
        assert_eq!(retire_q.len(), 1);
        let retired = retire_q.pop_front().unwrap();
        assert_eq!(retired.sample_rate(), 44_100.0);
        assert_eq!(retired.strong_count(), 1);
        drop(retired);
    }

    // --- Path 3: RT retirement-full deferral -> defers install until worker drains retirement ---
    {
        const RETIRE_CAP: usize = 1;
        let mut install_q: VecDeque<SharedStereoSource> = VecDeque::with_capacity(2);
        let mut retire_q: VecDeque<SharedStereoSource> = VecDeque::with_capacity(RETIRE_CAP);
        let mut live = make_granulator(SR, 42);
        assert!(
            live.try_install_shared_source(src_live.clone())
                .unwrap()
                .is_none()
        );

        // Pre-fill retirement queue to capacity so the RT callback MUST defer the incoming install.
        let stale_occupant = make_tone(SR, 1024, 150.0);
        let replacement = make_tone(SR, 2048, 550.0);
        retire_q.push_back(stale_occupant);
        install_q.push_back(replacement.clone());

        let mut deferred = 0usize;
        let mut installed = 0usize;
        let (allocs_1, deallocs_1) = measure_rt(|| {
            if !install_q.is_empty() {
                if retire_q.len() >= RETIRE_CAP {
                    deferred += 1;
                } else {
                    let cand = install_q.pop_front().unwrap();
                    if let Some(old) = live.try_install_shared_source(cand).unwrap() {
                        retire_q.push_back(old);
                    }
                    installed += 1;
                }
            }
            live.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
        });

        assert_eq!(
            (allocs_1, deallocs_1),
            (0, 0),
            "RT deferral must do 0 allocs/deallocs"
        );
        assert_eq!(deferred, 1);
        assert_eq!(installed, 0);
        assert_eq!(install_q.len(), 1, "deferred candidate must remain queued");
        assert!(live.shared_source().unwrap().ptr_eq(&src_live));
        assert_eq!(
            out_l, ref_l,
            "RT deferral must leave live voice bit-identical (L)"
        );
        assert_eq!(
            out_r, ref_r,
            "RT deferral must leave live voice bit-identical (R)"
        );

        // Worker drains retirement queue -> next RT tick installs replacement cleanly with 0 RT drops!
        let drained_stale = retire_q.pop_front().unwrap();
        assert_eq!(drained_stale.strong_count(), 1);
        drop(drained_stale);

        let (allocs_2, deallocs_2) = measure_rt(|| {
            if !install_q.is_empty() && retire_q.len() < RETIRE_CAP {
                let cand = install_q.pop_front().unwrap();
                if let Some(old) = live.try_install_shared_source(cand).unwrap() {
                    retire_q.push_back(old);
                }
                installed += 1;
            }
            live.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
        });
        assert_eq!(
            (allocs_2, deallocs_2),
            (0, 0),
            "post-drain RT install must do 0 allocs/deallocs"
        );
        assert_eq!(installed, 1);
        assert!(live.shared_source().unwrap().ptr_eq(&replacement));
        assert_eq!(retire_q.len(), 1);
        let displaced = retire_q.pop_front().unwrap();
        assert!(displaced.ptr_eq(&src_live));
    }
}

#[test]
fn p33b_resample_before_vs_after_native_crop_guard_canaries() {
    // Compare two caller source-prep pipelines across non-integer rate ratios and 4 adjacent
    // crop phase offsets (`src_start = 61..=64`, `len = 32` frames):
    // - Path A (Resample BEFORE native crop): passes full buffer (with +/-999.0 outside-crop
    //   canaries immediately adjacent to [src_start, src_end)) into `SharedStereoSource::from_interleaved`,
    //   then sets normalized `regionStart / regionEnd`. Because `from_interleaved` linearly
    //   interpolates across `src_start - 1 / src_start` or `src_end - 1 / src_end` whenever
    //   `round(r * out_frames) * src_sr / dst_sr` falls outside `[src_start, src_end - 1]`,
    //   bleed is phase-dependent and inevitably contaminates crops on non-integer rate ratios!
    // - Path B (Crop BEFORE resampling): slices exact native [src_start..src_end) first, THEN
    //   resamples via `from_interleaved` with [0.0, 1.0]. Strictly ZERO out-of-crop canary
    //   bleed on EVERY offset and EVERY non-integer rate ratio; only in-crop cyclic wrapping occurs.
    const SRC_TOTAL: usize = 200;
    const CROP_LEN: usize = 32;

    let build_full_pcm = |src_start: usize, src_end: usize| -> Vec<f32> {
        let mut full_pcm = vec![0.0_f32; SRC_TOTAL * 2];
        for i in 0..SRC_TOTAL {
            if (src_start..src_end).contains(&i) {
                let frac = (i - src_start) as f32 / (src_end - src_start - 1) as f32;
                full_pcm[i * 2] = 0.15 + 0.30 * frac;
                full_pcm[i * 2 + 1] = -(0.15 + 0.30 * (1.0 - frac));
            } else if i + 1 == src_start || i == src_end {
                full_pcm[i * 2] = 999.0;
                full_pcm[i * 2 + 1] = -999.0;
            } else {
                full_pcm[i * 2] = -500.0;
                full_pcm[i * 2 + 1] = 500.0;
            }
        }
        full_pcm
    };

    for (src_sr, dst_sr) in [
        (44_100.0_f32, 48_000.0_f32),
        (48_000.0_f32, 44_100.0_f32),
        (44_100.0_f32, 96_000.0_f32),
    ] {
        let mut max_path_a_buf_bleed = 0.0_f32;
        let mut max_path_a_render_bleed = 0.0_f32;

        for src_start in 61usize..=64usize {
            let src_end = src_start + CROP_LEN;
            let full_pcm = build_full_pcm(src_start, src_end);
            let cropped_pcm = &full_pcm[src_start * 2..src_end * 2];

            // Path A: Resample BEFORE crop -> measure buffer & rendered resampler bleed.
            let resampled_full = SharedStereoSource::from_interleaved(
                &full_pcm,
                src_sr,
                dst_sr,
                DEFAULT_MAX_SOURCE_FRAMES,
            )
            .unwrap();
            let r0 = src_start as f32 / SRC_TOTAL as f32;
            let r1 = src_end as f32 / SRC_TOTAL as f32;

            let mut g_before = make_granulator(dst_sr, 7);
            assert!(g_before.set_parameter(9, r0));
            assert!(g_before.set_parameter(10, r1));
            assert!(
                g_before
                    .try_install_shared_source(resampled_full.clone())
                    .unwrap()
                    .is_none()
            );
            let (t_start, t_end) = g_before.source_region_bounds().unwrap();

            let target_samples = resampled_full.as_interleaved();
            for f in t_start..t_end {
                max_path_a_buf_bleed = max_path_a_buf_bleed
                    .max(target_samples[f * 2].abs())
                    .max(target_samples[f * 2 + 1].abs());
            }

            let zero = [0.0_f32; 512];
            let mut ol_a = [0.0_f32; 512];
            let mut or_a = [0.0_f32; 512];
            g_before.process_planar([&zero, &zero], [&mut ol_a, &mut or_a]);
            let rendered_a = ol_a
                .iter()
                .chain(&or_a)
                .fold(0.0_f32, |acc, &s| acc.max(s.abs()));
            max_path_a_render_bleed = max_path_a_render_bleed.max(rendered_a);

            // Path B: Crop BEFORE resampling -> strictly ZERO canary bleed on EVERY offset!
            let resampled_cropped = SharedStereoSource::from_interleaved(
                cropped_pcm,
                src_sr,
                dst_sr,
                DEFAULT_MAX_SOURCE_FRAMES,
            )
            .unwrap();
            let clean_peak = resampled_cropped
                .as_interleaved()
                .iter()
                .fold(0.0_f32, |acc, &s| acc.max(s.abs()));
            assert!(
                clean_peak <= 0.451,
                "Path B ({src_sr}->{dst_sr}, start={src_start}): cropping before resampling must keep target buffer strictly inside in-crop range (got {clean_peak})"
            );

            let mut g_after = make_granulator(dst_sr, 7);
            assert!(g_after.set_parameter(9, 0.0));
            assert!(g_after.set_parameter(10, 1.0));
            assert!(
                g_after
                    .try_install_shared_source(resampled_cropped)
                    .unwrap()
                    .is_none()
            );
            let mut ol_b = [0.0_f32; 512];
            let mut or_b = [0.0_f32; 512];
            g_after.process_planar([&zero, &zero], [&mut ol_b, &mut or_b]);
            let rendered_clean_peak = ol_b
                .iter()
                .chain(&or_b)
                .fold(0.0_f32, |acc, &s| acc.max(s.abs()));
            assert!(
                rendered_clean_peak > 0.05 && rendered_clean_peak < 3.0,
                "Path B ({src_sr}->{dst_sr}, start={src_start}): cropped-before-resample output must stay clean (got {rendered_clean_peak})"
            );
        }

        assert!(
            max_path_a_buf_bleed > 20.0 && max_path_a_render_bleed > 5.0,
            "Path A ({src_sr}->{dst_sr}): resampling before native crop must show measurable phase-dependent resampler bleed (buf={max_path_a_buf_bleed}, render={max_path_a_render_bleed})"
        );
    }

    // Also pin `from_interleaved` 2-frame minimum when cropping before resampling:
    let one_frame_crop = [0.25_f32, -0.25_f32];
    assert!(matches!(
        SharedStereoSource::from_interleaved(
            &one_frame_crop,
            44_100.0,
            48_000.0,
            DEFAULT_MAX_SOURCE_FRAMES
        ),
        Err(GranularSourceError::TooShort { frames: 1 })
    ));
}

#[test]
fn p33c_long_buffer_f32_endpoint_rounding_map() {
    // `Granulator::source_region_bounds()` computes:
    //   start = ((r0 * N as f32).round() as usize).min(N)
    //   end   = ((r1 * N as f32).round() as usize).min(N)
    // Because `r0, r1` are `f32` normalized in `[0.0, 1.0]`:
    // - Near `0.0`, `f32` exponent scales down -> sub-frame resolution even for N = 10_000_000!
    // - Near `1.0`, `f32` ULP is `2^-24 = 5.9604645e-8` (below 1.0), so `1 ULP * N` equals:
    //     N = 100_000    -> 0.00596 frames/ULP (exact 1..4 frame crops at both start and end!)
    //     N = 1_000_000  -> 0.0596  frames/ULP (exact 1..4 frame crops at both start and end!)
    //     N = 4_800_000  -> 0.286   frames/ULP (100 s @ 48 kHz: still resolves 1..4 frames!)
    //     N = 16_777_216 -> 1.000   frames/ULP (2^24: 1 ULP == 1 frame!)
    //     N = 20_000_000 -> 1.192   frames/ULP (>1 frame/ULP: 1-frame crop at end rounds to 0 or 2!)
    //
    // Verify BOTH the exact `Granulator::source_region_bounds()` formula on real allocated
    // buffers up to 1_000_000 frames AND the exact f32 quantization law up to 20_000_000 frames.
    fn granulator_bounds_formula(n: usize, r0: f32, r1: f32) -> Option<(usize, usize)> {
        if n == 0 || !r0.is_finite() || !r1.is_finite() || r0 >= r1 {
            return None;
        }
        let start = ((r0 * n as f32).round() as usize).min(n);
        let end = ((r1 * n as f32).round() as usize).min(n);
        if end <= start {
            None
        } else {
            Some((start, end))
        }
    }

    // 1. Live `Granulator` check on N = 100_000 and N = 1_000_000 frames (start 0..k and end N-k..N):
    for n in [100_000usize, 1_000_000usize] {
        let pcm = vec![0.1_f32; n * 2];
        let src = SharedStereoSource::from_interleaved(&pcm, 48_000.0, 48_000.0, n).unwrap();
        let mut g = make_granulator(48_000.0, 1);
        assert!(g.try_install_shared_source(src).unwrap().is_none());

        for width in 1usize..=4 {
            // Start of buffer: [0, width)
            let r0_s = 0.0_f32;
            let r1_s = (width as f64 / n as f64) as f32;
            assert!(g.set_parameter(9, r0_s));
            assert!(g.set_parameter(10, r1_s));
            assert_eq!(
                g.source_region_bounds(),
                Some((0, width)),
                "start-of-buffer {width}-frame crop failed at N={n}"
            );
            assert_eq!(
                g.source_region_bounds(),
                granulator_bounds_formula(n, r0_s, r1_s)
            );

            // End of buffer: [N - width, N)
            let r0_e = ((n - width) as f64 / n as f64) as f32;
            let r1_e = 1.0_f32;
            assert!(g.set_parameter(9, r0_e));
            assert!(g.set_parameter(10, r1_e));
            assert_eq!(
                g.source_region_bounds(),
                Some((n - width, n)),
                "end-of-buffer {width}-frame crop failed at N={n}"
            );
            assert_eq!(
                g.source_region_bounds(),
                granulator_bounds_formula(n, r0_e, r1_e)
            );
        }
    }

    // 2. Long-buffer f32 ULP boundary characterization (4.8M = 100s @ 48kHz vs 20M > 2^24):
    //    At N = 4_800_000 (~100 s @ 48 kHz), 1..=4 frame crops still round exact at both ends.
    for width in 1usize..=4 {
        let n = 4_800_000usize;
        let r0_s = 0.0_f32;
        let r1_s = (width as f64 / n as f64) as f32;
        assert_eq!(granulator_bounds_formula(n, r0_s, r1_s), Some((0, width)));

        let r0_e = ((n - width) as f64 / n as f64) as f32;
        assert_eq!(
            granulator_bounds_formula(n, r0_e, 1.0),
            Some((n - width, n)),
            "4.8M end-of-buffer {width}-frame crop"
        );
    }

    //    At N = 20_000_000 (> 2^24 = 16_777_216), start-of-buffer still resolves 1..=4 frames
    //    exactly, whereas at the END of the buffer `((N - 1) / N) as f32` rounds to `1.0_f32`
    //    so a 1-frame end crop collapses to `None` (`r0 == r1 == 1.0`), and a 4-frame crop can
    //    quantize by ±1 frame! Downstream callers must either crop before upload or query
    //    `source_region_bounds()` when buffer lengths exceed `2^24` frames.
    let huge_n = 20_000_000usize;
    for width in 1usize..=4 {
        let r1_s = (width as f64 / huge_n as f64) as f32;
        assert_eq!(
            granulator_bounds_formula(huge_n, 0.0, r1_s),
            Some((0, width)),
            "start-of-buffer stays exact even at N={huge_n}"
        );
    }
    let end_1_r0 = ((huge_n - 1) as f64 / huge_n as f64) as f32;
    let end_1_bounds = granulator_bounds_formula(huge_n, end_1_r0, 1.0);
    assert!(
        end_1_bounds.is_none() || end_1_bounds.is_some_and(|(s, e)| e - s != 1),
        "N={huge_n} (> 2^24) must lose exact 1-frame f32 precision near 1.0: got {end_1_bounds:?}"
    );
}
