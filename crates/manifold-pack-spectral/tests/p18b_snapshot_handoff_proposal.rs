//! P18b: Bounded latest-frame spectrum snapshot handoff proposal & proof.
//!
//! Pure test-only proof using ONLY `std::sync::atomic` and existing `FftSpectrum`
//! / `SpectrumAnalyzer` APIs — zero new external dependencies, zero production host
//! or ABI changes.
//!
//! Proves:
//! 1. Bounded O(1) triple-buffer latest-frame snapshot handoff with explicit
//!    `(sequence, sample_frame, sample_rate_hz, reset_generation, available)` semantics.
//! 2. Zero heap allocations and zero deallocations on the audio-thread producer path
//!    (verified with a thread-local counting `#[global_allocator]`).
//! 3. Non-blocking overwrite when the consumer is hidden/stopped (500+ blocks with zero
//!    consumer polls, zero memory growth, immediate latest frame on wake, `None` on second read).
//! 4. Clean reset & sample-rate transition semantics (`reset_generation` increment +
//!    `available = false` marker so Studio meters clear peak hold immediately).
//! 5. Tear-free concurrent SPSC stress across producer/consumer threads (10,000 blocks).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, UnsafeCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::thread;

use manifold_pack_spectral::fft_spectrum::{FFT_BANDS, FftSpectrum};

// --- Thread-local allocation counter (proves zero producer heap activity) ---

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

fn measure_thread_allocs<F: FnOnce()>(f: F) -> (usize, usize) {
    ALLOC_COUNT.with(|c| c.set(0));
    DEALLOC_COUNT.with(|c| c.set(0));
    COUNT_ACTIVE.with(|a| a.set(true));
    f();
    COUNT_ACTIVE.with(|a| a.set(false));
    let a = ALLOC_COUNT.with(Cell::get);
    let d = DEALLOC_COUNT.with(Cell::get);
    (a, d)
}

// --- Proposed bounded wait-free SPSC latest-frame snapshot handoff ---

/// Fixed-capacity snapshot payload — zero heap ownership (`Copy`), safe to overwrite
/// unconditionally on the audio thread.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SpectrumSnapshot<const N: usize> {
    /// Monotonically increasing publish sequence (`0` before first publish).
    sequence: u64,
    /// Audio-thread sample clock at the end of the published block.
    sample_frame: u64,
    /// Active audio sample rate in Hz when this snapshot was produced.
    sample_rate_hz: f32,
    /// Incremented on `reset()`, transport discontinuity, or sample-rate change.
    reset_generation: u64,
    /// Number of active bins populated in `bins[..valid_bins]`.
    valid_bins: u16,
    /// True once the analyzer has completed at least one full window since last reset.
    available: bool,
    /// Parabolic peak frequency estimate in Hz (`0.0` when silent or unavailable).
    peak_hz: f32,
    /// Normalized band magnitudes in `[0.0, 1.0]`.
    bins: [f32; N],
}

impl<const N: usize> SpectrumSnapshot<N> {
    const fn empty() -> Self {
        Self {
            sequence: 0,
            sample_frame: 0,
            sample_rate_hz: 0.0,
            reset_generation: 0,
            valid_bins: 0,
            available: false,
            peak_hz: 0.0,
            bins: [0.0; N],
        }
    }
}

/// Wait-free, bounded 3-slot latest-frame triple buffer for SPSC audio -> UI telemetry.
///
/// Packed `shared_state` bits:
/// - bits `0..2`: index (`0..=2`) of the currently published "ready" slot
/// - bit `2` (`FRESH_BIT = 0b100`): set by producer on publish, cleared by consumer on swap
///
/// Invariant: at all times, `producer_slot`, `shared_slot`, and `consumer_slot` are a
/// permutation of `{0, 1, 2}` — producer only mutates `slots[producer_slot]` and consumer
/// only reads `slots[consumer_slot]`, so there are zero data races and zero locks.
struct LatestSpectrumHandoff<const N: usize> {
    slots: [UnsafeCell<SpectrumSnapshot<N>>; 3],
    shared_state: AtomicU8,
    producer_slot: Cell<u8>,
    consumer_slot: Cell<u8>,
    next_sequence: AtomicU64,
    reset_generation: AtomicU64,
}

// SAFETY: Single producer accesses only `producer_slot` and writes `slots[producer_slot]`;
// single consumer accesses only `consumer_slot` and reads `slots[consumer_slot]`;
// slot handoff goes exclusively through `shared_state` AcqRel atomic swaps.
unsafe impl<const N: usize> Sync for LatestSpectrumHandoff<N> {}

const SLOT_MASK: u8 = 0b011;
const FRESH_BIT: u8 = 0b100;

struct HandoffProducer<const N: usize> {
    shared: Arc<LatestSpectrumHandoff<N>>,
}

struct HandoffConsumer<const N: usize> {
    shared: Arc<LatestSpectrumHandoff<N>>,
}

// SAFETY: Each endpoint has exclusive access to its role (producer vs consumer).
unsafe impl<const N: usize> Send for HandoffProducer<N> {}
unsafe impl<const N: usize> Send for HandoffConsumer<N> {}

fn create_handoff<const N: usize>() -> (HandoffProducer<N>, HandoffConsumer<N>) {
    let shared = Arc::new(LatestSpectrumHandoff {
        slots: [
            UnsafeCell::new(SpectrumSnapshot::empty()),
            UnsafeCell::new(SpectrumSnapshot::empty()),
            UnsafeCell::new(SpectrumSnapshot::empty()),
        ],
        shared_state: AtomicU8::new(1), // ready = slot 1, fresh = false
        producer_slot: Cell::new(0),
        consumer_slot: Cell::new(2),
        next_sequence: AtomicU64::new(1),
        reset_generation: AtomicU64::new(0),
    });
    (
        HandoffProducer {
            shared: Arc::clone(&shared),
        },
        HandoffConsumer { shared },
    )
}

impl<const N: usize> HandoffProducer<N> {
    /// Wait-free, zero-allocation publish from the audio thread.
    fn publish(
        &mut self,
        sample_frame: u64,
        sample_rate_hz: f32,
        valid_bins: u16,
        available: bool,
        peak_hz: f32,
        fill_bins: impl FnOnce(&mut [f32; N]),
    ) -> u64 {
        let p_idx = self.shared.producer_slot.get();
        let seq = self.shared.next_sequence.fetch_add(1, Ordering::Relaxed);
        let reset_gen = self.shared.reset_generation.load(Ordering::Relaxed);
        // SAFETY: `p_idx` is exclusively owned by the producer until swapped into `shared_state`.
        unsafe {
            let dst = &mut *self.shared.slots[p_idx as usize].get();
            dst.sequence = seq;
            dst.sample_frame = sample_frame;
            dst.sample_rate_hz = sample_rate_hz;
            dst.reset_generation = reset_gen;
            dst.valid_bins = valid_bins;
            dst.available = available;
            dst.peak_hz = peak_hz;
            fill_bins(&mut dst.bins);
        }
        let prev = self
            .shared
            .shared_state
            .swap(p_idx | FRESH_BIT, Ordering::AcqRel);
        self.shared.producer_slot.set(prev & SLOT_MASK);
        seq
    }

    /// Record a reset / transport discontinuity / sample-rate change and publish an
    /// explicit unavailable marker so the UI clears stale bars & peak-hold immediately.
    fn publish_reset(&mut self, sample_frame: u64, sample_rate_hz: f32) -> (u64, u64) {
        let new_gen = self.shared.reset_generation.fetch_add(1, Ordering::Relaxed) + 1;
        let seq = self.publish(sample_frame, sample_rate_hz, 0, false, 0.0, |bins| {
            bins.fill(0.0);
        });
        (seq, new_gen)
    }
}

impl<const N: usize> HandoffConsumer<N> {
    /// Non-blocking poll on the UI thread. Returns `Some(snapshot)` only if a newer
    /// frame was published since the last poll; returns `None` otherwise (avoiding redundant redraws).
    fn take_latest(&mut self) -> Option<SpectrumSnapshot<N>> {
        let state = self.shared.shared_state.load(Ordering::Acquire);
        if state & FRESH_BIT == 0 {
            return None;
        }
        let c_idx = self.shared.consumer_slot.get();
        let prev = self.shared.shared_state.swap(c_idx, Ordering::AcqRel);
        let new_c = prev & SLOT_MASK;
        self.shared.consumer_slot.set(new_c);
        // SAFETY: `new_c` is now exclusively owned by the consumer until the next swap.
        let snap = unsafe { *self.shared.slots[new_c as usize].get() };
        Some(snap)
    }
}

#[test]
fn producer_is_zero_alloc_and_non_blocking_under_hidden_consumer() {
    let sr = 48_000.0_f32;
    let block = 128usize;
    let mut analyzer = FftSpectrum::new(sr, 0.0, -72.0);
    let (mut producer, mut consumer) = create_handoff::<FFT_BANDS>();

    // Pre-allocate audio buffers off the audio thread.
    let in_l: Vec<f32> = (0..block)
        .map(|i| 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / sr).sin())
        .collect();
    let mut out_l = vec![0.0f32; block];
    let mut out_r = vec![0.0f32; block];

    // Hidden consumer scenario: run 500 audio blocks (~1.33 seconds) WITHOUT EVER POLLING
    // the consumer! Verify ZERO heap allocations and ZERO deallocations on the producer thread.
    let total_blocks = 500u64;
    let mut frame_clock = 0u64;
    let (allocs, deallocs) = measure_thread_allocs(|| {
        for _ in 0..total_blocks {
            analyzer.process_planar([&in_l, &in_l], [&mut out_l, &mut out_r]);
            frame_clock += block as u64;
            let available = frame_clock >= 2048;
            let peak_hz = analyzer.meter(FFT_BANDS).unwrap_or(0.0);
            producer.publish(
                frame_clock,
                sr,
                FFT_BANDS as u16,
                available,
                peak_hz,
                |bins| {
                    for (b, slot) in bins.iter_mut().enumerate() {
                        *slot = analyzer.meter(b).unwrap_or(0.0);
                    }
                },
            );
        }
    });

    assert_eq!(allocs, 0, "producer must perform 0 heap allocations");
    assert_eq!(deallocs, 0, "producer must perform 0 heap deallocations");

    // Consumer wakes up after being hidden for 500 blocks: receives ONLY the latest frame
    // (`sequence == 500`, `sample_frame == 500 * 128`), with exact matching meter values.
    let latest = consumer
        .take_latest()
        .expect("waking consumer must observe latest frame");
    assert_eq!(latest.sequence, total_blocks);
    assert_eq!(latest.sample_frame, total_blocks * block as u64);
    assert_eq!(latest.sample_rate_hz, sr);
    assert_eq!(latest.reset_generation, 0);
    assert!(latest.available);
    assert_eq!(latest.valid_bins, FFT_BANDS as u16);
    assert!((latest.peak_hz - analyzer.meter(FFT_BANDS).unwrap()).abs() < 1e-6);
    for b in 0..FFT_BANDS {
        assert_eq!(latest.bins[b], analyzer.meter(b).unwrap());
    }

    // Immediate second poll returns None (no fresh frame -> no wasted UI redraw).
    assert_eq!(consumer.take_latest(), None);

    // Reset semantics: producer resets analyzer and bumps reset_generation -> consumer
    // sees `available == false` and new generation immediately, with 0 allocations.
    let (reset_allocs, reset_deallocs) = measure_thread_allocs(|| {
        analyzer.reset();
        let (seq, reset_gen) = producer.publish_reset(0, 96_000.0);
        assert_eq!(seq, total_blocks + 1);
        assert_eq!(reset_gen, 1);
    });
    assert_eq!(reset_allocs, 0);
    assert_eq!(reset_deallocs, 0);

    let reset_snap = consumer
        .take_latest()
        .expect("consumer must observe reset marker");
    assert_eq!(reset_snap.reset_generation, 1);
    assert!(!reset_snap.available);
    assert_eq!(reset_snap.sample_rate_hz, 96_000.0);
    assert!(reset_snap.bins.iter().all(|&b| b == 0.0));
}

#[test]
fn concurrent_spsc_latest_frame_handoff_is_tear_free_and_monotonic() {
    let (mut producer, mut consumer) = create_handoff::<FFT_BANDS>();
    let done = Arc::new(AtomicBool::new(false));
    let done_consumer = Arc::clone(&done);
    let total_publishes = 10_000u64;

    let consumer_handle = thread::spawn(move || {
        let mut last_seq = 0u64;
        let mut last_gen = 0u64;
        let mut observed = 0usize;
        while !done_consumer.load(Ordering::Acquire) {
            if let Some(snap) = consumer.take_latest() {
                // Monotonicity invariants.
                assert!(snap.sequence > last_seq, "sequence must strictly advance");
                assert!(
                    snap.reset_generation >= last_gen,
                    "reset_generation must be monotonic"
                );
                // Tear-free internal consistency invariants:
                // producer encodes `sample_frame = sequence * 128`,
                // `peak_hz = (sequence % 1000) as f32`, and every bin = `(sequence % 100) / 100.0`.
                assert_eq!(snap.sample_frame, snap.sequence * 128);
                let expected_peak = (snap.sequence % 1000) as f32;
                let expected_bin = (snap.sequence % 100) as f32 * 0.01;
                assert_eq!(snap.peak_hz, expected_peak);
                for &v in &snap.bins {
                    assert_eq!(v, expected_bin, "detected torn bin read");
                }
                last_seq = snap.sequence;
                last_gen = snap.reset_generation;
                observed += 1;
            } else {
                thread::yield_now();
            }
        }
        // Drain final published frame if any.
        if let Some(snap) = consumer.take_latest() {
            assert_eq!(snap.sample_frame, snap.sequence * 128);
            last_seq = snap.sequence;
            observed += 1;
        }
        (observed, last_seq)
    });

    for i in 1..=total_publishes {
        let expected_peak = (i % 1000) as f32;
        let expected_bin = (i % 100) as f32 * 0.01;
        let seq = producer.publish(
            i * 128,
            48_000.0,
            FFT_BANDS as u16,
            true,
            expected_peak,
            |bins| {
                bins.fill(expected_bin);
            },
        );
        assert_eq!(seq, i);
    }
    done.store(true, Ordering::Release);

    let (observed, final_seq) = consumer_handle.join().unwrap();
    assert!(observed > 0, "consumer should observe frames");
    assert_eq!(
        final_seq, total_publishes,
        "consumer must see the final published frame after producer finishes"
    );
}
