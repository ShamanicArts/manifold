//! P22a: Test-only endpoint-local latest-frame spectrum snapshot handoff.
//!
//! Incorporates Astra's `#7946305833` architectural constraints:
//! - Producer/consumer slot index, generation, and sequence counters live **locally** on
//!   unique non-`Clone` endpoint structs (`SnapshotProducer` / `SnapshotConsumer`).
//! - Shared state (`SharedTripleBuffer`) is strictly limited to the 3 fixed payload slots
//!   and one `AtomicU8` handoff word (no shared `Cell`s, no shared sequence/gen atomics).
//! - Proves:
//!   1. **Reset-overwrite safety:** consumer misses the `available = false` reset marker and
//!      immediately receives fresh post-reset data -> `reset_generation` change STILL triggers
//!      `reset_observed = true` and clears consumer peak-hold history!
//!   2. **Sequence wrap (`u64::MAX - 1 -> u64::MAX -> 0 -> 1`):** wrapping arithmetic never
//!      panics and consumer freshness relies strictly on `FRESH_BIT` (no stall on wrap).
//!   3. **Invalid sample rates (`0`, negative, `NaN`, `Inf`) and bin counts (`0`, `> N`):**
//!      sanitized deterministically without panicking or leaking non-finite values.
//!   4. **Panic-free slice/analyzer fill** and **zero producer allocs/deallocs**.
//!   5. **Off-callback last-owner retirement proof:** dropping `SnapshotProducer` on the
//!      audio thread while `SnapshotConsumer` (or a host owner handle) holds the `Arc`
//!      performs `0` deallocations on the audio callback; the final `Arc` drop occurs
//!      strictly off-callback.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, UnsafeCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use manifold_pack_spectral::fft_spectrum::{FFT_BANDS, FftSpectrum};

// --- Thread-local allocation counter ---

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

fn measure_callback_allocs<F: FnOnce()>(f: F) -> (usize, usize) {
    ALLOC_COUNT.with(|c| c.set(0));
    DEALLOC_COUNT.with(|c| c.set(0));
    COUNT_ACTIVE.with(|a| a.set(true));
    f();
    COUNT_ACTIVE.with(|a| a.set(false));
    (ALLOC_COUNT.with(Cell::get), DEALLOC_COUNT.with(Cell::get))
}

// --- Endpoint-local triple-buffer handoff (test-only, zero new deps) ---

#[derive(Clone, Copy, Debug, PartialEq)]
struct SnapshotFrame<const N: usize> {
    sequence: u64,
    sample_frame: u64,
    sample_rate_hz: f32,
    reset_generation: u64,
    valid_bins: u16,
    available: bool,
    peak_hz: f32,
    bins: [f32; N],
}

impl<const N: usize> SnapshotFrame<N> {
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

const SLOT_MASK: u8 = 0b011;
const FRESH_BIT: u8 = 0b100;

/// Minimal shared state: ONLY the 3 fixed payload slots and 1 atomic handoff byte.
/// All slot indices, sequence counters, and generation counters live exclusively on
/// the unique non-`Clone` producer/consumer endpoints.
struct SharedTripleBuffer<const N: usize> {
    slots: [UnsafeCell<SnapshotFrame<N>>; 3],
    handoff: AtomicU8,
}

// SAFETY: `SnapshotProducer` and `SnapshotConsumer` are unique non-`Clone` endpoints
// whose local slot indices + `handoff & SLOT_MASK` always partition `{0, 1, 2}`;
// ownership transfers strictly through `handoff.swap(..., Ordering::AcqRel)`.
unsafe impl<const N: usize> Sync for SharedTripleBuffer<N> {}

/// Unique, non-`Clone` audio-thread producer endpoint.
struct SnapshotProducer<const N: usize> {
    shared: Arc<SharedTripleBuffer<N>>,
    slot: u8,
    sequence: u64,
    reset_generation: u64,
}

/// Unique, non-`Clone` UI-thread consumer endpoint with local peak-hold history.
struct SnapshotConsumer<const N: usize> {
    shared: Arc<SharedTripleBuffer<N>>,
    slot: u8,
    last_reset_generation: u64,
    peak_hold: [f32; N],
}

// SAFETY: Unique ownership of producer vs consumer half.
unsafe impl<const N: usize> Send for SnapshotProducer<N> {}
unsafe impl<const N: usize> Send for SnapshotConsumer<N> {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ConsumedUpdate<const N: usize> {
    frame: SnapshotFrame<N>,
    /// True whenever `frame.reset_generation != previous consumer generation` —
    /// fires even if an intermediate `available = false` reset marker was overwritten!
    reset_observed: bool,
}

fn channel<const N: usize>() -> (SnapshotProducer<N>, SnapshotConsumer<N>) {
    let shared = Arc::new(SharedTripleBuffer {
        slots: [
            UnsafeCell::new(SnapshotFrame::empty()),
            UnsafeCell::new(SnapshotFrame::empty()),
            UnsafeCell::new(SnapshotFrame::empty()),
        ],
        handoff: AtomicU8::new(1), // shared ready slot = 1, fresh = 0
    });
    (
        SnapshotProducer {
            shared: Arc::clone(&shared),
            slot: 0,
            sequence: 0,
            reset_generation: 0,
        },
        SnapshotConsumer {
            shared,
            slot: 2,
            last_reset_generation: 0,
            peak_hold: [0.0; N],
        },
    )
}

#[inline]
fn sanitize_rate(rate: f32) -> Option<f32> {
    if rate.is_finite() && rate > 0.0 {
        Some(rate)
    } else {
        None
    }
}

#[inline]
fn sanitize_bin(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[inline]
fn sanitize_hz(hz: f32) -> f32 {
    if hz.is_finite() && hz >= 0.0 { hz } else { 0.0 }
}

impl<const N: usize> SnapshotProducer<N> {
    /// Panic-free, zero-allocation publish from a raw slice of any length (`0`, `< N`, `> N`).
    /// Invalid sample rates or `requested_bins == 0` publish a sanitized `available = false` frame.
    fn publish_slice(
        &mut self,
        sample_frame: u64,
        sample_rate_hz: f32,
        requested_bins: usize,
        available: bool,
        peak_hz: f32,
        src_bins: &[f32],
    ) -> u64 {
        self.sequence = self.sequence.wrapping_add(1);
        let valid_rate = sanitize_rate(sample_rate_hz);
        let count = requested_bins.min(N).min(src_bins.len());
        let eff_available = available && valid_rate.is_some() && count > 0;
        let p = self.slot;

        // SAFETY: `p` is exclusively owned by this unique producer until `handoff.swap`.
        unsafe {
            let dst = &mut *self.shared.slots[p as usize].get();
            dst.sequence = self.sequence;
            dst.sample_frame = sample_frame;
            dst.sample_rate_hz = valid_rate.unwrap_or(0.0);
            dst.reset_generation = self.reset_generation;
            dst.valid_bins = if eff_available { count as u16 } else { 0 };
            dst.available = eff_available;
            dst.peak_hz = if eff_available {
                sanitize_hz(peak_hz)
            } else {
                0.0
            };
            dst.bins.fill(0.0);
            if eff_available {
                for (slot, &val) in dst.bins[..count].iter_mut().zip(&src_bins[..count]) {
                    *slot = sanitize_bin(val);
                }
            }
        }
        let prev = self.shared.handoff.swap(p | FRESH_BIT, Ordering::AcqRel);
        self.slot = prev & SLOT_MASK;
        self.sequence
    }

    /// Panic-free, zero-allocation publish directly from an existing `FftSpectrum`.
    fn publish_fft_spectrum(
        &mut self,
        analyzer: &FftSpectrum,
        sample_frame: u64,
        sample_rate_hz: f32,
        available: bool,
    ) -> u64 {
        let mut scratch = [0.0f32; N];
        let count = FFT_BANDS.min(N);
        for (b, slot) in scratch[..count].iter_mut().enumerate() {
            *slot = analyzer.meter(b).unwrap_or(0.0);
        }
        let peak_hz = analyzer.meter(FFT_BANDS).unwrap_or(0.0);
        self.publish_slice(
            sample_frame,
            sample_rate_hz,
            count,
            available,
            peak_hz,
            &scratch[..count],
        )
    }

    /// Increment local `reset_generation` (wrapping) and publish an unavailable reset marker.
    fn publish_reset(&mut self, sample_frame: u64, sample_rate_hz: f32) -> (u64, u64) {
        self.reset_generation = self.reset_generation.wrapping_add(1);
        let seq = self.publish_slice(sample_frame, sample_rate_hz, 0, false, 0.0, &[]);
        (seq, self.reset_generation)
    }
}

impl<const N: usize> SnapshotConsumer<N> {
    fn take_latest(&mut self) -> Option<ConsumedUpdate<N>> {
        let cur = self.shared.handoff.load(Ordering::Acquire);
        if cur & FRESH_BIT == 0 {
            return None;
        }
        let prev = self.shared.handoff.swap(self.slot, Ordering::AcqRel);
        self.slot = prev & SLOT_MASK;
        // SAFETY: `self.slot` is now exclusively owned by this unique consumer.
        let frame = unsafe { *self.shared.slots[self.slot as usize].get() };
        let reset_observed = frame.reset_generation != self.last_reset_generation;
        if reset_observed {
            self.last_reset_generation = frame.reset_generation;
            self.peak_hold.fill(0.0);
        }
        if frame.available {
            let n = usize::from(frame.valid_bins).min(N);
            for i in 0..n {
                self.peak_hold[i] = self.peak_hold[i].max(frame.bins[i]);
            }
        }
        Some(ConsumedUpdate {
            frame,
            reset_observed,
        })
    }

    fn peak_hold(&self) -> &[f32; N] {
        &self.peak_hold
    }
}

#[test]
fn reset_overwrite_still_clears_consumer_history_when_reset_marker_is_missed() {
    let (mut prod, mut cons) = channel::<FFT_BANDS>();

    // 1. Pre-reset loud frame populates consumer peak-hold to 0.92.
    let loud = [0.92f32; FFT_BANDS];
    prod.publish_slice(2048, 48_000.0, FFT_BANDS, true, 1000.0, &loud);
    let u1 = cons.take_latest().unwrap();
    assert!(!u1.reset_observed);
    assert_eq!(cons.peak_hold()[0], 0.92);

    // 2. Producer calls `publish_reset()` (gen 0 -> 1, available=false), AND THEN
    //    immediately overwrites the ready slot with fresh quiet post-reset data (`0.18`, gen 1)
    //    BEFORE the consumer ever wakes up to poll!
    let (_reset_seq, new_gen) = prod.publish_reset(0, 48_000.0);
    assert_eq!(new_gen, 1);
    let quiet = [0.18f32; FFT_BANDS];
    prod.publish_slice(2048, 48_000.0, FFT_BANDS, true, 440.0, &quiet);

    // 3. Consumer wakes up: missed the `available = false` marker completely, yet
    //    `reset_generation` changed `0 -> 1`, so `reset_observed == true` and stale `0.92`
    //    peak-hold is cleared and replaced strictly by post-reset `0.18`!
    let u2 = cons.take_latest().unwrap();
    assert!(
        u2.reset_observed,
        "missed reset marker MUST still clear history via generation delta"
    );
    assert!(u2.frame.available);
    assert_eq!(u2.frame.reset_generation, 1);
    assert_eq!(cons.peak_hold()[0], 0.18);
    assert_eq!(cons.take_latest(), None);
}

#[test]
fn sequence_wrap_invalid_rates_bins_and_panic_free_sanitization() {
    let (mut prod, mut cons) = channel::<8>();

    // 1. Sequence wrap across u64::MAX -> 0 -> 1 never panics and never stalls consumer.
    prod.sequence = u64::MAX - 1;
    let bins = [0.25f32; 8];
    let s1 = prod.publish_slice(128, 48_000.0, 8, true, 440.0, &bins);
    assert_eq!(s1, u64::MAX);
    assert_eq!(cons.take_latest().unwrap().frame.sequence, u64::MAX);

    let s2 = prod.publish_slice(256, 48_000.0, 8, true, 440.0, &bins);
    assert_eq!(s2, 0);
    assert_eq!(cons.take_latest().unwrap().frame.sequence, 0);

    let s3 = prod.publish_slice(384, 48_000.0, 8, true, 440.0, &bins);
    assert_eq!(s3, 1);
    assert_eq!(cons.take_latest().unwrap().frame.sequence, 1);

    // 2. Invalid sample rates -> sanitized `available = false`, `sample_rate_hz = 0.0`, zero panic.
    for bad_sr in [
        0.0f32,
        -48_000.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        prod.publish_slice(512, bad_sr, 8, true, 440.0, &bins);
        let u = cons.take_latest().unwrap();
        assert!(
            !u.frame.available,
            "bad_sr={bad_sr} must mark frame unavailable"
        );
        assert_eq!(u.frame.sample_rate_hz, 0.0);
        assert_eq!(u.frame.valid_bins, 0);
        assert!(u.frame.bins.iter().all(|&b| b == 0.0));
    }

    // 3. Invalid / oversized / undersized bin counts + non-finite bins/peak_hz -> panic-free sanitized.
    let huge_src = [
        0.5f32,
        f32::NAN,
        f32::INFINITY,
        -0.5,
        2.5,
        0.1,
        0.2,
        0.3,
        0.9,
        0.9,
    ];
    prod.publish_slice(640, 48_000.0, 999, true, f32::NAN, &huge_src);
    let u = cons.take_latest().unwrap();
    assert!(u.frame.available);
    assert_eq!(u.frame.valid_bins, 8);
    assert_eq!(u.frame.peak_hz, 0.0);
    assert_eq!(u.frame.bins, [0.5, 0.0, 0.0, 0.0, 1.0, 0.1, 0.2, 0.3]);

    // Empty slice / 0 requested bins -> unavailable without panic.
    prod.publish_slice(768, 48_000.0, 0, true, 440.0, &bins);
    assert!(!cons.take_latest().unwrap().frame.available);
    prod.publish_slice(896, 48_000.0, 8, true, 440.0, &[]);
    assert!(!cons.take_latest().unwrap().frame.available);
}

#[test]
fn zero_callback_allocs_and_off_callback_last_owner_retirement() {
    let sr = 48_000.0_f32;
    let block = 128usize;
    let mut analyzer = FftSpectrum::new(sr, 0.0, -72.0);
    let (mut prod, mut cons) = channel::<FFT_BANDS>();

    let in_l: Vec<f32> = (0..block)
        .map(|i| 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / sr).sin())
        .collect();
    let mut out_l = vec![0.0f32; block];
    let mut out_r = vec![0.0f32; block];

    // Keep an explicit host-side retirement reference alongside consumer so producer drop on
    // audio callback is guaranteed never to be the final Arc owner (`strong_count > 1`).
    assert_eq!(Arc::strong_count(&cons.shared), 2);

    let (cb_allocs, cb_deallocs) = measure_callback_allocs(|| {
        for b in 1..=32u64 {
            analyzer.process_planar([&in_l, &in_l], [&mut out_l, &mut out_r]);
            prod.publish_fft_spectrum(&analyzer, b * block as u64, sr, b * block as u64 >= 2048);
        }
        // Dropping producer inside audio callback while consumer still owns the other Arc half
        // decrements refcount 2 -> 1 with ZERO deallocation on the audio thread!
        drop(prod);
    });
    assert_eq!(cb_allocs, 0, "callback must perform 0 allocations");
    assert_eq!(
        cb_deallocs, 0,
        "callback must perform 0 deallocations including producer drop"
    );

    // Consumer still reads the final published snapshot cleanly, then performs the ONLY
    // Arc deallocation strictly off the audio callback!
    assert_eq!(Arc::strong_count(&cons.shared), 1);
    let last = cons.take_latest().unwrap();
    assert!(last.frame.available);
    assert_eq!(last.frame.sequence, 32);

    let (_off_a, off_d) = measure_callback_allocs(|| {
        drop(cons);
    });
    assert_eq!(
        off_d, 1,
        "last-owner SharedTripleBuffer Arc deallocation occurs strictly off-callback"
    );
}
