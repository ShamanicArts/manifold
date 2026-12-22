//! P48a-c: Reusable Manifold integration examples for `Granulator` active-grain snapshots,
//! generation-safe `SharedStereoSource` prepare/install/retire, and instrumented RT
//! allocation/drop verification under high-overlap retrigger & source changes.
//!
//! Cites existing upstream proofs without duplicating them:
//! - See `p27c_granulator_snapshot_edge_alignment.rs` for sample-by-sample post-advance edge proofs.
//! - See `p33_granular_deterministic_stress_and_resample_crop.rs` for isolated queue/deferral stress.
//!
//! Covers:
//! - P48a: Compact runnable mapper turning `GrainSnapshot` (`normalized_position`,
//!   `normalized_age`, `envelope`) into crop-native frame coordinates, lifetime progress, and
//!   explicit `GrainDirection::ForwardOnly` (noting reverse playback does not exist upstream).
//! - P48b: Generation-safe prepare/install/retire controller (`SourceLifecycleExample`) using
//!   `SharedStereoSource` + monotonic `generation: u64` + `try_install_shared_source` +
//!   `take_shared_source`, demonstrating valid swap, failed replacement (`TargetRateMismatch`
//!   leaving live voice untouched), and returning displaced/rejected storage strictly for
//!   off-callback destruction.
//! - P48c: Global-allocator-instrumented RT measurement (`0` allocs, `0` drops on callback)
//!   across sustained high-overlap (`50` simultaneous grains), rapid `reset_with_seed`
//!   retriggers, and live generation-safe source replacements.
//!
//! Pure upstream example/test evidence: zero DSP/ABI/production changes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, GranularSourceError, Granulator,
    GranulatorBehavior, MAX_GRAINS, SharedStereoSource,
};

struct RtAllocInstrument;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
    static DEALLOCS: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for RtAllocInstrument {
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
static ALLOCATOR: RtAllocInstrument = RtAllocInstrument;

fn measure_rt<F: FnOnce()>(f: F) -> (usize, usize) {
    ALLOCS.with(|c| c.set(0));
    DEALLOCS.with(|c| c.set(0));
    COUNTING.with(|c| c.set(true));
    f();
    COUNTING.with(|c| c.set(false));
    (ALLOCS.with(Cell::get), DEALLOCS.with(Cell::get))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GrainDirection {
    /// Upstream `Granulator` grain increment is `2^(pitch/12) in [0.25, 4.0]`; reverse is unavailable.
    ForwardOnly,
}

#[derive(Clone, Copy, Debug)]
struct CropNativeGrainView {
    /// Exact floating-point read position in target-rate frames relative to `crop_start` (`[0, crop_len)`).
    crop_frame_pos: f32,
    /// Exact floating-point read position in the full kernel buffer (`[crop_start, crop_end)`).
    buffer_frame_pos: f32,
    /// Normalized lifetime progress (`0.0` at spawn -> `1.0` at end of grain).
    lifetime_progress: f32,
    /// Estimated current age in frames (`normalized_age * nominal_grain_frames`).
    estimated_age_frames: f32,
    /// Instantaneous window amplitude (`[0.0, 1.0]`).
    envelope: f32,
    direction: GrainDirection,
}

/// Compact reusable mapper from raw `GrainSnapshot` -> crop-native UI view coordinates.
fn map_snapshots_to_crop_native(
    gran: &Granulator,
    sample_rate: f32,
    raw_buf: &mut [GrainSnapshot; MAX_GRAINS],
    out_views: &mut Vec<CropNativeGrainView>,
) -> usize {
    out_views.clear();
    let Some(src) = gran.shared_source() else {
        return 0;
    };
    let Some((crop_start, crop_end)) = gran.source_region_bounds() else {
        return 0;
    };
    let total_frames = src.frames() as f32;
    let grain_ms = gran.target_parameter(0).unwrap_or(80.0);
    let nominal_grain_frames = (grain_ms * 0.001 * sample_rate).max(4.0);

    let count = gran.snapshot_active_grains(raw_buf);
    for snap in &raw_buf[..count] {
        let buffer_frame_pos = snap.normalized_position * total_frames;
        let crop_frame_pos = buffer_frame_pos - crop_start as f32;
        debug_assert!(
            buffer_frame_pos >= crop_start as f32 - 1e-3
                && buffer_frame_pos <= crop_end as f32 + 1e-3
        );
        out_views.push(CropNativeGrainView {
            crop_frame_pos,
            buffer_frame_pos,
            lifetime_progress: snap.normalized_age,
            estimated_age_frames: snap.normalized_age * nominal_grain_frames,
            envelope: snap.envelope,
            direction: GrainDirection::ForwardOnly,
        });
    }
    count
}

fn make_source(sr: f32, frames: usize, hz: f32) -> SharedStereoSource {
    let mut pcm = vec![0.0_f32; frames * 2];
    for i in 0..frames {
        let ph = std::f32::consts::TAU * hz * i as f32 / sr;
        pcm[i * 2] = 0.35 * ph.sin();
        pcm[i * 2 + 1] = 0.35 * ph.cos();
    }
    SharedStereoSource::from_interleaved(&pcm, sr, sr, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

/// Generation-safe prepare / RT-install / off-thread-retire example built strictly on
/// existing `SharedStereoSource` + `try_install_shared_source` + `take_shared_source`.
struct PreparedSourceTicket {
    generation: u64,
    source: SharedStereoSource,
}

enum InstallOutcome {
    Installed {
        active_generation: u64,
        displaced_for_offthread_drop: Option<SharedStereoSource>,
    },
    RejectedStale {
        active_generation: u64,
        rejected_for_offthread_drop: SharedStereoSource,
    },
    RejectedRateMismatch {
        active_generation: u64,
        error: GranularSourceError,
        rejected_for_offthread_drop: SharedStereoSource,
    },
}

struct GenerationSafeVoice {
    gran: Granulator,
    active_generation: u64,
}

impl GenerationSafeVoice {
    fn new(sr: f32, params: [f32; 11], seed: u64) -> Self {
        Self {
            gran: Granulator::new_source_only_unloaded(sr, params).with_behavior(
                GranulatorBehavior {
                    reset_seed: Some(seed),
                    immediate_first_grain: true,
                },
            ),
            active_generation: 0,
        }
    }

    /// Audio-thread safe: never allocates and never drops any `SharedStereoSource`.
    fn rt_apply_ticket(&mut self, ticket: PreparedSourceTicket) -> InstallOutcome {
        if ticket.generation <= self.active_generation {
            return InstallOutcome::RejectedStale {
                active_generation: self.active_generation,
                rejected_for_offthread_drop: ticket.source,
            };
        }
        match self.gran.try_install_shared_source(ticket.source) {
            Ok(prev) => {
                self.active_generation = ticket.generation;
                InstallOutcome::Installed {
                    active_generation: self.active_generation,
                    displaced_for_offthread_drop: prev,
                }
            }
            Err((error, rejected)) => InstallOutcome::RejectedRateMismatch {
                active_generation: self.active_generation,
                error,
                rejected_for_offthread_drop: rejected,
            },
        }
    }

    fn rt_unload(&mut self) -> Option<SharedStereoSource> {
        self.gran.take_shared_source()
    }
}

#[test]
fn p48a_active_grain_snapshot_crop_native_coordinate_mapper_example() {
    const SR: f32 = 48_000.0;
    const TOTAL_SRC: usize = 2000;
    const CROP_START: usize = 500;
    const CROP_END: usize = 1000; // [0.25, 0.50)

    let src = make_source(SR, TOTAL_SRC, 220.0);
    let mut params = DEFAULTS;
    params[0] = 50.0; // 2400-frame grains
    params[1] = 40.0; // 1200-frame spacing -> multiple active grains with staggered ages!
    params[2] = 0.20;
    params[3] = 0.0;
    params[4] = 0.25;
    params[5] = 1.0;
    params[7] = 0.0; // Hann
    params[8] = 1.0;
    params[9] = CROP_START as f32 / TOTAL_SRC as f32;
    params[10] = CROP_END as f32 / TOTAL_SRC as f32;

    let mut gran =
        Granulator::new_source_only_unloaded(SR, params).with_behavior(GranulatorBehavior {
            reset_seed: Some(48),
            immediate_first_grain: true,
        });
    assert!(gran.try_install_shared_source(src).unwrap().is_none());

    let zero = [0.0_f32; 1600];
    let mut ol = [0.0_f32; 1600];
    let mut or = [0.0_f32; 1600];
    gran.process_planar([&zero, &zero], [&mut ol, &mut or]);

    let mut raw = [GrainSnapshot::default(); MAX_GRAINS];
    let mut views = Vec::with_capacity(MAX_GRAINS);
    let count = map_snapshots_to_crop_native(&gran, SR, &mut raw, &mut views);
    assert_eq!(
        count, 2,
        "expected 2 staggered active grains after 1600 frames at 40 Hz"
    );
    assert_eq!(views.len(), 2);

    for v in &views {
        assert_eq!(v.direction, GrainDirection::ForwardOnly);
        assert!(
            (0.0..500.0).contains(&v.crop_frame_pos),
            "crop_frame_pos must lie strictly inside [0, 500), got {}",
            v.crop_frame_pos
        );
        assert!(
            (500.0..1000.0).contains(&v.buffer_frame_pos),
            "buffer_frame_pos must lie inside [500, 1000), got {}",
            v.buffer_frame_pos
        );
        assert!((0.0..=1.0).contains(&v.lifetime_progress));
        assert!((0.0..=1.0).contains(&v.envelope));
        assert!(v.estimated_age_frames >= 0.0 && v.estimated_age_frames <= 2400.0);
    }
    // Grain 0 (spawned at frame 0, age ~1600) is older than Grain 1 (spawned at frame 1200, age ~400)!
    assert!(views[0].lifetime_progress > views[1].lifetime_progress);
}

#[test]
fn p48b_c_generation_safe_source_lifecycle_and_instrumented_high_overlap_rt_run() {
    const SR: f32 = 48_000.0;
    const BLOCK: usize = 128;

    let mut params = DEFAULTS;
    params[0] = 500.0; // max grain size
    params[1] = 100.0; // max density -> 50 simultaneous active grains steady-state
    params[2] = 0.5;
    params[4] = 0.35;
    params[5] = 1.0;
    params[8] = 1.0;

    // Prepare all sources and pre-sized retirement tray strictly OFF the callback!
    let src_v1 = make_source(SR, 4096, 220.0);
    let src_v2 = make_source(SR, 4096, 330.0);
    let src_bad_441 = make_source(44_100.0, 4096, 440.0);
    let src_stale = make_source(SR, 4096, 110.0);
    let mut voice = GenerationSafeVoice::new(SR, params, 480);
    let mut retirement_tray: Vec<SharedStereoSource> = Vec::with_capacity(8);

    let t1 = PreparedSourceTicket {
        generation: 1,
        source: src_v1.clone(),
    };
    let t_bad = PreparedSourceTicket {
        generation: 2,
        source: src_bad_441.clone(),
    };
    let t2 = PreparedSourceTicket {
        generation: 3,
        source: src_v2.clone(),
    };
    let t_stale = PreparedSourceTicket {
        generation: 2,
        source: src_stale.clone(),
    };

    let zero = [0.0_f32; BLOCK];
    let mut ol = [0.0_f32; BLOCK];
    let mut or = [0.0_f32; BLOCK];
    let mut raw_snaps = [GrainSnapshot::default(); MAX_GRAINS];
    let mut peak_active_grains = 0usize;
    let mut max_peak = 0.0_f32;

    let mut t1_opt = Some(t1);
    let mut t_bad_opt = Some(t_bad);
    let mut t2_opt = Some(t2);
    let mut t_stale_opt = Some(t_stale);

    let (rt_allocs, rt_deallocs) = measure_rt(|| {
        // 1. Install generation 1 (valid).
        match voice.rt_apply_ticket(t1_opt.take().unwrap()) {
            InstallOutcome::Installed {
                active_generation,
                displaced_for_offthread_drop,
            } => {
                assert_eq!(active_generation, 1);
                assert!(displaced_for_offthread_drop.is_none());
            }
            _ => panic!("gen 1 must install"),
        }

        // 2. Drive high-overlap cloud until steady-state 50 simultaneous grains are active!
        for _ in 0..240 {
            voice
                .gran
                .process_planar([&zero, &zero], [&mut ol, &mut or]);
            peak_active_grains = peak_active_grains.max(voice.gran.active_grain_count());
            let _ = voice.gran.snapshot_active_grains(&mut raw_snaps);
            for &s in ol.iter().chain(&or) {
                max_peak = max_peak.max(s.abs());
            }
        }

        // 3. Attempt failed rate-mismatched replacement (gen 2, 44.1 kHz): must reject, return
        //    rejected storage without RT drop, and keep generation 1 live & untouched!
        match voice.rt_apply_ticket(t_bad_opt.take().unwrap()) {
            InstallOutcome::RejectedRateMismatch {
                active_generation,
                error: GranularSourceError::TargetRateMismatch { .. },
                rejected_for_offthread_drop,
            } => {
                assert_eq!(active_generation, 1);
                retirement_tray.push(rejected_for_offthread_drop);
            }
            _ => panic!("rate-mismatched ticket must reject"),
        }

        // 4. Rapid note retriggers (`reset_with_seed`) + valid replacement (gen 3) + stale rejection (gen 2):
        for seed in 10u64..18 {
            voice.gran.reset_with_seed(seed);
            voice
                .gran
                .process_planar([&zero, &zero], [&mut ol, &mut or]);
        }
        match voice.rt_apply_ticket(t2_opt.take().unwrap()) {
            InstallOutcome::Installed {
                active_generation,
                displaced_for_offthread_drop,
            } => {
                assert_eq!(active_generation, 3);
                retirement_tray.push(displaced_for_offthread_drop.expect("must displace v1"));
            }
            _ => panic!("gen 3 must install"),
        }
        match voice.rt_apply_ticket(t_stale_opt.take().unwrap()) {
            InstallOutcome::RejectedStale {
                active_generation,
                rejected_for_offthread_drop,
            } => {
                assert_eq!(active_generation, 3);
                retirement_tray.push(rejected_for_offthread_drop);
            }
            _ => panic!("stale gen 2 must reject"),
        }
        voice
            .gran
            .process_planar([&zero, &zero], [&mut ol, &mut or]);

        // 5. Unload live gen 3 back to off-thread retirement tray (zero RT drops).
        if let Some(live) = voice.rt_unload() {
            retirement_tray.push(live);
        }
    });

    assert_eq!(rt_allocs, 0, "RT callback must perform 0 allocations");
    assert_eq!(
        rt_deallocs, 0,
        "RT callback must perform 0 deallocations/Arc drops"
    );
    assert_eq!(
        peak_active_grains, 50,
        "must exercise full steady-state high-overlap cloud"
    );
    assert!(max_peak > 0.05 && max_peak < 3.0);
    assert_eq!(
        retirement_tray.len(),
        4,
        "all 4 sources must return to off-thread tray"
    );

    // Off-thread destruction: verify our test locals + retirement tray account for every single Arc!
    drop(retirement_tray);
    assert_eq!(src_v1.strong_count(), 1);
    assert_eq!(src_v2.strong_count(), 1);
    assert_eq!(src_bad_441.strong_count(), 1);
    assert_eq!(src_stale.strong_count(), 1);
}
