//! P90–91: Measure sustained per-block `--release` callback timing distributions (`2,048`
//! consecutive 128-frame blocks ≈ `5.46 s` sustained audio @ `48 kHz`, NO deadline extrapolation)
//! AND thread-scoped `GlobalAlloc` allocation/deallocation counts on the exact same 4-voice
//! `Granulator` workload **without** UI reads (`vis_enabled = false`) vs **with** concurrent
//! 60 Hz UI reads via the lock-free SPSC triple-buffer.
//!
//! Pure upstream verification/benchmark test: zero production/DSP/ABI/pin changes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, UnsafeCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, Granulator, GranulatorBehavior, MAX_GRAINS,
    SharedStereoSource,
};

thread_local! {
    static COUNT_THIS_THREAD: Cell<bool> = const { Cell::new(false) };
}

static AUDIO_ALLOCS: AtomicUsize = AtomicUsize::new(0);
static AUDIO_DEALLOCS: AtomicUsize = AtomicUsize::new(0);

struct ThreadScopedCountingAlloc;

// SAFETY: Delegates directly to `System` allocator; only increments relaxed atomics when the
// thread-local `COUNT_THIS_THREAD` flag is armed on the audio thread.
unsafe impl GlobalAlloc for ThreadScopedCountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNT_THIS_THREAD.with(Cell::get) {
            AUDIO_ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if COUNT_THIS_THREAD.with(Cell::get) {
            AUDIO_DEALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: ThreadScopedCountingAlloc = ThreadScopedCountingAlloc;

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;
const SUSTAINED_BLOCKS: usize = 2_048; // ~5.46 s sustained run @ 48 kHz
const DIRTY_BIT: u8 = 0x04;
const IDX_MASK: u8 = 0x03;

#[derive(Clone, Copy)]
struct SnapFrame {
    sample_frame: u64,
    active_count: u8,
    grains: [GrainSnapshot; MAX_GRAINS],
}

impl Default for SnapFrame {
    fn default() -> Self {
        Self {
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

struct SpscTripleBuffer {
    slots: [UnsafeCell<SnapFrame>; 3],
    mailbox: AtomicU8,
    writer_idx: UnsafeCell<u8>,
    reader_idx: UnsafeCell<u8>,
    vis_enabled: AtomicBool,
}

// SAFETY: Single writer on audio thread, single reader on UI thread, handoff via `mailbox`.
unsafe impl Sync for SpscTripleBuffer {}

impl SpscTripleBuffer {
    fn new(vis: bool) -> Self {
        Self {
            slots: [
                UnsafeCell::new(SnapFrame::default()),
                UnsafeCell::new(SnapFrame::default()),
                UnsafeCell::new(SnapFrame::default()),
            ],
            mailbox: AtomicU8::new(1),
            writer_idx: UnsafeCell::new(0),
            reader_idx: UnsafeCell::new(2),
            vis_enabled: AtomicBool::new(vis),
        }
    }

    #[inline]
    fn publish(&self, gran: &Granulator, sample_frame: u64) {
        if !self.vis_enabled.load(Ordering::Relaxed) {
            return;
        }
        let w = unsafe { *self.writer_idx.get() };
        let slot = unsafe { &mut *self.slots[w as usize].get() };
        slot.active_count = gran.snapshot_active_grains(&mut slot.grains) as u8;
        slot.sample_frame = sample_frame;
        let prev = self.mailbox.swap(w | DIRTY_BIT, Ordering::AcqRel);
        unsafe {
            *self.writer_idx.get() = prev & IDX_MASK;
        }
    }

    fn try_read(&self) -> Option<SnapFrame> {
        let cur = self.mailbox.load(Ordering::Acquire);
        if (cur & DIRTY_BIT) == 0 {
            return None;
        }
        let r = unsafe { *self.reader_idx.get() };
        let prev = self.mailbox.swap(r, Ordering::AcqRel);
        let new_r = prev & IDX_MASK;
        unsafe {
            *self.reader_idx.get() = new_r;
            Some(*self.slots[new_r as usize].get())
        }
    }
}

fn make_source() -> SharedStereoSource {
    let frames = 24_000usize;
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / SR;
        pcm[f * 2] = 0.25 * (2.0 * std::f32::consts::PI * 220.0 * t).sin();
        pcm[f * 2 + 1] = 0.25 * (2.0 * std::f32::consts::PI * 330.0 * t).cos();
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid source")
}

fn make_voices(src: SharedStereoSource) -> [Granulator; 4] {
    let mut p = DEFAULTS;
    p[0] = 120.0;
    p[1] = 24.0;
    p[2] = 0.45;
    p[4] = 0.18;
    p[5] = 1.0;
    p[7] = 0.0;
    p[8] = 1.0;
    p[9] = 0.10;
    p[10] = 0.90;
    std::array::from_fn(|i| {
        Granulator::new_source_only(SR, p, src.clone())
            .expect("voice")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(0x9091 + i as u64),
                immediate_first_grain: true,
            })
    })
}

fn run_sustained(label: &str, with_ui_reads: bool, src: SharedStereoSource) -> (usize, usize) {
    let mut voices = make_voices(src);
    let buffers = Arc::new([
        SpscTripleBuffer::new(with_ui_reads),
        SpscTripleBuffer::new(with_ui_reads),
        SpscTripleBuffer::new(with_ui_reads),
        SpscTripleBuffer::new(with_ui_reads),
    ]);

    let zero = [0.0_f32; BLOCK];
    let mut ol = [0.0_f32; BLOCK];
    let mut or = [0.0_f32; BLOCK];
    let mut samples_us = vec![0.0_f64; SUSTAINED_BLOCKS]; // pre-allocated BEFORE counting!

    // Warm up 128 blocks to reach steady-state grain overlap.
    for _ in 0..128 {
        for v in &mut voices {
            v.process_planar([&zero, &zero], [&mut ol, &mut or]);
        }
    }

    let stop = Arc::new(AtomicBool::new(false));
    let ui_reads = Arc::new(AtomicUsize::new(0));
    let ui_handle = if with_ui_reads {
        let b = buffers.clone();
        let s = stop.clone();
        let r = ui_reads.clone();
        Some(std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                for buf in b.iter() {
                    if let Some(frame) = buf.try_read() {
                        std::hint::black_box(frame.sample_frame);
                        r.fetch_add(1, Ordering::Relaxed);
                    }
                }
                std::thread::sleep(Duration::from_millis(16)); // ~60 Hz UI poll
            }
        }))
    } else {
        None
    };

    AUDIO_ALLOCS.store(0, Ordering::SeqCst);
    AUDIO_DEALLOCS.store(0, Ordering::SeqCst);
    COUNT_THIS_THREAD.with(|c| c.set(true));

    for (blk, slot) in samples_us.iter_mut().enumerate() {
        let t0 = Instant::now();
        for (idx, v) in voices.iter_mut().enumerate() {
            v.process_planar([&zero, &zero], [&mut ol, &mut or]);
            buffers[idx].publish(v, ((blk + 1) * BLOCK) as u64);
        }
        *slot = t0.elapsed().as_nanos() as f64 / 1_000.0;
    }

    COUNT_THIS_THREAD.with(|c| c.set(false));
    let allocs = AUDIO_ALLOCS.load(Ordering::SeqCst);
    let deallocs = AUDIO_DEALLOCS.load(Ordering::SeqCst);

    stop.store(true, Ordering::Relaxed);
    if let Some(h) = ui_handle {
        h.join().expect("UI thread joined");
    }

    samples_us.sort_by(|a, b| a.total_cmp(b));
    let n = samples_us.len();
    let min = samples_us[0];
    let p50 = samples_us[n / 2];
    let p95 = samples_us[(n * 95) / 100];
    let p99 = samples_us[(n * 99) / 100];
    let p999 = samples_us[(n * 999) / 1000];
    let max = samples_us[n - 1];
    println!(
        "P90_91_SUSTAINED {label}: blocks={n} min={min:.2} p50={p50:.2} p95={p95:.2} p99={p99:.2} p99.9={p999:.2} max={max:.2} audio_allocs={allocs} audio_deallocs={deallocs} ui_reads={}",
        ui_reads.load(Ordering::Relaxed)
    );
    (allocs, deallocs)
}

#[test]
fn p90_p91_sustained_block_distributions_and_zero_audio_allocations_with_and_without_ui_reads() {
    let src = make_source();
    let (a_off, d_off) = run_sustained("without_ui_reads", false, src.clone());
    let (a_on, d_on) = run_sustained("with_60hz_ui_reads", true, src);

    // Zero heap allocations and zero heap deallocations on the audio thread in BOTH modes!
    assert_eq!(
        (a_off, d_off),
        (0, 0),
        "audio thread allocated/deallocated without UI reads"
    );
    assert_eq!(
        (a_on, d_on),
        (0, 0),
        "audio thread allocated/deallocated with UI reads"
    );
}
