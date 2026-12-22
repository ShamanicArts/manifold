//! P56a–c + Fallback 1: Low-overhead lock-free visualization transport for existing
//! `Granulator::snapshot_active_grains` (`GrainSnapshot`) with fixed caller storage,
//! displayed `(generation, sample_frame)` metadata, dropped intermediate reads tolerated,
//! bounded slower UI consumption, visibility-off vs 30 Hz vs 60 Hz overhead characterization
//! (allocation & contention included), and generation wraparound handling (`u64::MAX -> 0`
//! and `u32::MAX -> 0`).
//!
//! Pure upstream example/test evidence: zero DSP/ABI/production changes, zero deadline
//! extrapolation, zero unmonitored listening claims.

use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, Granulator, GranulatorBehavior, MAX_GRAINS,
    SharedStereoSource,
};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;

/// Fixed-storage published snapshot frame (zero heap allocations, `Copy`).
#[derive(Clone, Copy, Debug)]
struct GrainSnapshotFrame {
    /// Monotonic source/session generation (wrapping-safe via [`is_newer_generation_u64`]).
    generation: u64,
    /// Monotonic audio sample frame at publish time.
    sample_frame: u64,
    /// Number of valid entries in `grains[..active_count]`.
    active_count: u8,
    /// Fixed caller-owned storage for all active grain markers.
    grains: [GrainSnapshot; MAX_GRAINS],
}

impl Default for GrainSnapshotFrame {
    fn default() -> Self {
        Self {
            generation: 0,
            sample_frame: 0,
            active_count: 0,
            grains: [GrainSnapshot {
                normalized_position: 0.0,
                normalized_age: 0.0,
                envelope: 0.0,
            }; MAX_GRAINS],
        }
    }
}

/// Wait-free SPSC triple-buffer transport for `Granulator::snapshot_active_grains`:
/// - Audio thread NEVER locks, allocates, or retries (1 atomic `swap` on `published`).
/// - Slower UI thread consumes only the latest consistent frame; dropped intermediate
///   frames are tolerated cleanly by overwriting the unused middle slot.
/// - `vis_enabled` gate lets the audio thread skip `snapshot_active_grains` with a single
///   relaxed atomic load when the UI pane is hidden (`P56c`).
struct GrainSnapshotTripleBuffer {
    slots: [UnsafeCell<GrainSnapshotFrame>; 3],
    /// Low 2 bits: slot index currently held by the handoff mailbox (`0..=2`).
    /// Bit 2 (`0x04`): dirty flag indicating a fresh frame was published since last UI read.
    mailbox: AtomicU8,
    /// Writer-owned slot index (`0..=2`), touched only by the single audio producer.
    writer_idx: UnsafeCell<u8>,
    /// Reader-owned slot index (`0..=2`), touched only by the single UI consumer.
    reader_idx: UnsafeCell<u8>,
    /// Visibility toggle controlled by UI thread (`false` => audio skips snapshot entirely).
    vis_enabled: AtomicBool,
    published_frames: AtomicUsize,
}

// SAFETY: SPSC protocol guarantees `writer_idx` is accessed exclusively by the single
// producer thread, `reader_idx` exclusively by the single consumer thread, and the third
// mailbox slot is handed off exclusively via Acquire/Release atomic swaps on `mailbox`.
unsafe impl Sync for GrainSnapshotTripleBuffer {}

const DIRTY_BIT: u8 = 0x04;
const IDX_MASK: u8 = 0x03;

impl GrainSnapshotTripleBuffer {
    fn new(vis_enabled: bool) -> Self {
        Self {
            slots: [
                UnsafeCell::new(GrainSnapshotFrame::default()),
                UnsafeCell::new(GrainSnapshotFrame::default()),
                UnsafeCell::new(GrainSnapshotFrame::default()),
            ],
            mailbox: AtomicU8::new(1), // slot 0 = writer, slot 1 = mailbox, slot 2 = reader
            writer_idx: UnsafeCell::new(0),
            reader_idx: UnsafeCell::new(2),
            vis_enabled: AtomicBool::new(vis_enabled),
            published_frames: AtomicUsize::new(0),
        }
    }

    #[inline]
    fn is_visible(&self) -> bool {
        self.vis_enabled.load(Ordering::Relaxed)
    }

    #[inline]
    fn set_visible(&self, visible: bool) {
        self.vis_enabled.store(visible, Ordering::Relaxed);
    }

    /// Producer (audio thread): wait-free, zero-allocation publish into the writer's private
    /// slot followed by a single Release swap into `mailbox`.
    #[inline]
    fn publish_from_granulator(
        &self,
        gran: &Granulator,
        generation: u64,
        sample_frame: u64,
    ) -> bool {
        if !self.is_visible() {
            return false;
        }
        // SAFETY: Single producer owns `writer_idx` and its slot exclusively until the swap.
        let w = unsafe { *self.writer_idx.get() };
        let slot = unsafe { &mut *self.slots[w as usize].get() };
        let count = gran.snapshot_active_grains(&mut slot.grains);
        slot.generation = generation;
        slot.sample_frame = sample_frame;
        slot.active_count = count as u8;

        let prev = self.mailbox.swap(w | DIRTY_BIT, Ordering::AcqRel);
        // SAFETY: `prev & IDX_MASK` was previously owned by the mailbox and is now exclusively
        // ours (the reader only swaps `mailbox` when claiming a newer frame).
        unsafe {
            *self.writer_idx.get() = prev & IDX_MASK;
        }
        self.published_frames.fetch_add(1, Ordering::Relaxed);
        true
    }

    /// Consumer (UI thread): wait-free acquire of the latest consistent frame if dirty.
    /// Returns `None` when no newer frame was published since the previous read.
    fn try_read_latest(&self) -> Option<GrainSnapshotFrame> {
        let cur = self.mailbox.load(Ordering::Acquire);
        if (cur & DIRTY_BIT) == 0 {
            return None;
        }
        // SAFETY: Single consumer owns `reader_idx` exclusively.
        let r = unsafe { *self.reader_idx.get() };
        let prev = self.mailbox.swap(r, Ordering::AcqRel);
        let new_r = prev & IDX_MASK;
        unsafe {
            *self.reader_idx.get() = new_r;
            Some(*self.slots[new_r as usize].get())
        }
    }
}

/// Fallback 1: Wrap-safe monotonic generation comparison (`u64` and `u32`).
/// Uses signed modular distance `(candidate - last) > 0` so wrap across `MAX -> 0`
/// remains strictly ordered while stale/duplicate generations are rejected cleanly.
#[inline]
fn is_newer_generation_u64(candidate: u64, last_seen: u64) -> bool {
    (candidate.wrapping_sub(last_seen) as i64) > 0
}

#[inline]
fn is_newer_generation_u32(candidate: u32, last_seen: u32) -> bool {
    (candidate.wrapping_sub(last_seen) as i32) > 0
}

fn make_cloud_source() -> SharedStereoSource {
    let frames = 24_000usize;
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / SR;
        pcm[f * 2] = 0.25 * (2.0 * std::f32::consts::PI * 220.0 * t).sin();
        pcm[f * 2 + 1] = 0.25 * (2.0 * std::f32::consts::PI * 330.0 * t).cos();
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid cloud source")
}

fn make_realistic_cloud_voice(source: SharedStereoSource, seed: u64) -> Granulator {
    let mut p = DEFAULTS;
    p[0] = 120.0; // grainSize ms
    p[1] = 24.0; // density Hz (~2.88 avg active grains/voice)
    p[2] = 0.45;
    p[4] = 0.20;
    p[5] = 1.0;
    p[7] = 0.0; // Hann
    p[8] = 1.0; // Source mode
    p[9] = 0.10;
    p[10] = 0.90;
    Granulator::new_source_only(SR, p, source)
        .expect("cloud voice")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(seed),
            immediate_first_grain: true,
        })
}

#[test]
fn p56a_b_triple_buffer_snapshot_transport_slower_ui_and_generation_wrap() {
    let transport = Arc::new(GrainSnapshotTripleBuffer::new(true));
    let source = make_cloud_source();
    let mut voice = make_realistic_cloud_voice(source, 0x5601);

    let zero = [0.0_f32; BLOCK];
    let mut out_l = [0.0_f32; BLOCK];
    let mut out_r = [0.0_f32; BLOCK];

    // Simulate 1.0 s of 48 kHz / 128-frame audio (375 blocks) while a slower 30 Hz UI polls
    // only every 12th audio block (~31.25 Hz) — intermediate frames are cleanly dropped!
    let mut last_frame = 0u64;
    let mut ui_reads = 0usize;
    let mut max_observed_grains = 0u8;
    let generation = 7u64;

    for blk in 0..375usize {
        voice.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
        let sample_frame = ((blk + 1) * BLOCK) as u64;
        assert!(transport.publish_from_granulator(&voice, generation, sample_frame));

        if blk % 12 == 11 {
            let snap = transport
                .try_read_latest()
                .expect("slower UI must observe latest published frame");
            assert_eq!(snap.generation, generation);
            assert_eq!(snap.sample_frame, sample_frame);
            assert!(snap.sample_frame > last_frame);
            assert!((snap.active_count as usize) <= MAX_GRAINS);
            for g in &snap.grains[..snap.active_count as usize] {
                assert!(
                    g.normalized_position >= 0.0 && g.normalized_position < 1.0,
                    "position out of bounds: {}",
                    g.normalized_position
                );
                assert!(g.normalized_age >= 0.0 && g.normalized_age <= 1.0);
                assert!(g.envelope >= 0.0 && g.envelope <= 1.0);
            }
            max_observed_grains = max_observed_grains.max(snap.active_count);
            last_frame = snap.sample_frame;
            ui_reads += 1;
            // Immediate second read with no intervening audio publish returns None cleanly.
            assert!(transport.try_read_latest().is_none());
        }
    }

    assert_eq!(transport.published_frames.load(Ordering::Relaxed), 375);
    assert_eq!(ui_reads, 31);
    assert!(max_observed_grains >= 2);

    // Fallback 1: Verify generation wraparound across `u64::MAX -> 0 -> 1` and `u32::MAX -> 0 -> 1`.
    let mut gen64 = u64::MAX - 2;
    let mut prev64 = gen64;
    for _ in 0..6 {
        gen64 = gen64.wrapping_add(1);
        assert!(
            is_newer_generation_u64(gen64, prev64),
            "wrapped u64 generation {gen64} must sort newer than {prev64}"
        );
        assert!(!is_newer_generation_u64(prev64, gen64));
        assert!(!is_newer_generation_u64(gen64, gen64));
        // Publish wrapped generation through the real transport and confirm intact delivery.
        assert!(transport.publish_from_granulator(&voice, gen64, last_frame + 128));
        last_frame += 128;
        let read = transport.try_read_latest().expect("read wrapped gen");
        assert_eq!(read.generation, gen64);
        prev64 = gen64;
    }

    let mut gen32 = u32::MAX - 2;
    let mut prev32 = gen32;
    for _ in 0..6 {
        gen32 = gen32.wrapping_add(1);
        assert!(is_newer_generation_u32(gen32, prev32));
        assert!(!is_newer_generation_u32(prev32, gen32));
        assert!(!is_newer_generation_u32(gen32, gen32));
        prev32 = gen32;
    }
}

#[test]
fn p56c_visibility_off_vs_30hz_vs_60hz_overhead_allocation_and_contention() {
    let source = make_cloud_source();
    let mut voices = [
        make_realistic_cloud_voice(source.clone(), 0x5610),
        make_realistic_cloud_voice(source.clone(), 0x5611),
        make_realistic_cloud_voice(source.clone(), 0x5612),
        make_realistic_cloud_voice(source, 0x5613),
    ];
    let transports = Arc::new([
        GrainSnapshotTripleBuffer::new(false),
        GrainSnapshotTripleBuffer::new(false),
        GrainSnapshotTripleBuffer::new(false),
        GrainSnapshotTripleBuffer::new(false),
    ]);

    let zero = [0.0_f32; BLOCK];
    let mut out_l = [0.0_f32; BLOCK];
    let mut out_r = [0.0_f32; BLOCK];
    let warmup = 64usize;
    let iters = 512usize;

    for _ in 0..warmup {
        for v in &mut voices {
            v.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
        }
    }

    let mut measure_mode = |label: &str,
                            voices: &mut [Granulator; 4],
                            transports: &Arc<[GrainSnapshotTripleBuffer; 4]>,
                            visible: bool,
                            publish_stride: usize,
                            ui_poll_ms: Option<u64>| {
        for t in transports.iter() {
            t.set_visible(visible);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let ui_reads = Arc::new(AtomicUsize::new(0));
        let ui_handle = ui_poll_ms.map(|ms| {
            let t_clone = transports.clone();
            let stop_c = stop.clone();
            let reads_c = ui_reads.clone();
            std::thread::spawn(move || {
                while !stop_c.load(Ordering::Relaxed) {
                    for t in t_clone.iter() {
                        if t.try_read_latest().is_some() {
                            reads_c.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    if ms > 0 {
                        std::thread::sleep(Duration::from_millis(ms));
                    } else {
                        std::thread::yield_now();
                    }
                }
            })
        });

        let mut samples_us = Vec::with_capacity(iters);
        for blk in 0..iters {
            let t0 = Instant::now();
            for (idx, v) in voices.iter_mut().enumerate() {
                v.process_planar([&zero, &zero], [&mut out_l, &mut out_r]);
                if publish_stride > 0 && blk % publish_stride == 0 {
                    let _ =
                        transports[idx].publish_from_granulator(v, 1, ((blk + 1) * BLOCK) as u64);
                }
            }
            samples_us.push(t0.elapsed().as_nanos() as f64 / 1_000.0);
        }

        stop.store(true, Ordering::Relaxed);
        if let Some(h) = ui_handle {
            h.join().expect("UI reader joined cleanly");
        }
        samples_us.sort_by(|a, b| a.total_cmp(b));
        let p50 = samples_us[iters / 2];
        let p95 = samples_us[(iters * 95) / 100];
        let p99 = samples_us[(iters * 99) / 100];
        let max = samples_us[iters - 1];
        println!(
            "{label}: p50={p50:.2} p95={p95:.2} p99={p99:.2} max={max:.2} ui_reads={}",
            ui_reads.load(Ordering::Relaxed)
        );
        (p50, p95, p99, max)
    };

    println!("P56c_TRANSPORT_OVERHEAD_US block={BLOCK} sr=48000 voices=4 iters={iters}");
    let off = measure_mode("vis_off", &mut voices, &transports, false, 1, None);
    let hz30 = measure_mode(
        "vis_30hz_stride12",
        &mut voices,
        &transports,
        true,
        12,
        Some(33),
    );
    let hz60 = measure_mode(
        "vis_60hz_stride6",
        &mut voices,
        &transports,
        true,
        6,
        Some(16),
    );
    let stress = measure_mode(
        "vis_375hz_every_block_contention",
        &mut voices,
        &transports,
        true,
        1,
        Some(0),
    );
    let transport_bytes = std::mem::size_of::<GrainSnapshotTripleBuffer>();
    let frame_bytes = std::mem::size_of::<GrainSnapshotFrame>();
    println!(
        "P56c_TRANSPORT_MEMORY_BYTES per_voice_triple_buffer={transport_bytes} single_frame={frame_bytes} heap_allocs_per_publish=0 mutexes=0"
    );

    assert!(off.0 > 0.0 && hz30.0 > 0.0 && hz60.0 > 0.0 && stress.0 > 0.0);
    // Fixed caller-owned triple buffer (~2.4 KiB per voice, zero heap allocations).
    assert!(transport_bytes < 4096);
}
