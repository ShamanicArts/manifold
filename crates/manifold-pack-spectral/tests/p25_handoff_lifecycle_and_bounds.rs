//! P25a & P25b: Private test-only endpoint-local spectrum snapshot handoff
//! lifecycle, host-owned retirement, and strict capacity/bounds invariants.
//!
//! Incorporates Astra's `#7946666626` review feedback:
//! - Kept strictly private/test-only; **zero redundant `unsafe impl Send`** (`Send` is
//!   auto-derived from `Arc<SharedTripleBuffer<N>>` + plain local fields).
//! - Compile-time capacity invariant `const { assert!(N <= u16::MAX as usize); }`
//!   eliminating any silent `count as u16` truncation.
//! - **P25a lifecycle:** host-owned off-thread retirement (`HandoffHostOwner`) with
//!   consumer-first close (producer drop on callback still does `0` deallocs!), endpoint
//!   replacement, and 20 rapid close/reopen cycles while producer runs continuously.
//! - **P25b bounds & semantics:** bin capacity & truncation, `peak_hz` beyond Nyquist
//!   sanitization (`<= sr * 0.5`), sample-rate transitions (`48k -> 96k`), and explicit
//!   distinction between **unavailable** (`available = false`) vs **measured silence**
//!   (`available = true`, all bins `0.0`, `peak_hz = 0.0`).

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

// --- Private endpoint-local triple-buffer with host-owned off-thread retirement ---

#[derive(Clone, Copy, Debug, PartialEq)]
struct SnapshotFrame<const N: usize> {
    sequence: u64,
    sample_frame: u64,
    sample_rate_hz: f32,
    reset_generation: u64,
    valid_bins: u16,
    available: bool,
    peak_hz: f32,
    peak_clamped_to_nyquist: bool,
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
            peak_clamped_to_nyquist: false,
            bins: [0.0; N],
        }
    }
}

const SLOT_MASK: u8 = 0b011;
const FRESH_BIT: u8 = 0b100;

struct SharedTripleBuffer<const N: usize> {
    slots: [UnsafeCell<SnapshotFrame<N>>; 3],
    handoff: AtomicU8,
}

// SAFETY: At most one `SnapshotProducer` and at most one `SnapshotConsumer` exist at a time,
// and their local slots plus `handoff & SLOT_MASK` always partition `{0, 1, 2}`.
unsafe impl<const N: usize> Sync for SharedTripleBuffer<N> {}

/// Unique non-`Clone` producer endpoint (auto-`Send`, no redundant `unsafe impl Send`).
struct SnapshotProducer<const N: usize> {
    shared: Arc<SharedTripleBuffer<N>>,
    slot: u8,
    sequence: u64,
    reset_generation: u64,
}

/// Unique non-`Clone` consumer endpoint (auto-`Send`, no redundant `unsafe impl Send`).
struct SnapshotConsumer<const N: usize> {
    shared: Arc<SharedTripleBuffer<N>>,
    slot: u8,
    last_reset_generation: u64,
}

/// Off-thread host owner retaining the final `Arc` and holding the parked consumer slot
/// whenever no UI consumer is attached — guarantees producer drop on the audio callback
/// never deallocates even after consumer-first close, and enables safe rapid reopen!
struct HandoffHostOwner<const N: usize> {
    shared: Arc<SharedTripleBuffer<N>>,
    parked_consumer_slot: Option<u8>,
    last_reset_generation: u64,
}

fn create_host_managed_handoff<const N: usize>() -> (
    SnapshotProducer<N>,
    SnapshotConsumer<N>,
    HandoffHostOwner<N>,
) {
    // Compile-time capacity invariant: prevents silent `count as u16` truncation.
    const {
        assert!(N > 0 && N <= u16::MAX as usize);
    }
    let shared = Arc::new(SharedTripleBuffer {
        slots: [
            UnsafeCell::new(SnapshotFrame::empty()),
            UnsafeCell::new(SnapshotFrame::empty()),
            UnsafeCell::new(SnapshotFrame::empty()),
        ],
        handoff: AtomicU8::new(1),
    });
    let producer = SnapshotProducer {
        shared: Arc::clone(&shared),
        slot: 0,
        sequence: 0,
        reset_generation: 0,
    };
    let consumer = SnapshotConsumer {
        shared: Arc::clone(&shared),
        slot: 2,
        last_reset_generation: 0,
    };
    let owner = HandoffHostOwner {
        shared,
        parked_consumer_slot: None,
        last_reset_generation: 0,
    };
    (producer, consumer, owner)
}

impl<const N: usize> HandoffHostOwner<N> {
    /// Close an active consumer cleanly on the host/UI thread, parking its exclusive slot
    /// index so a future UI panel can reopen without touching the audio thread.
    fn close_consumer(&mut self, consumer: SnapshotConsumer<N>) {
        assert!(Arc::ptr_eq(&self.shared, &consumer.shared));
        assert!(self.parked_consumer_slot.is_none());
        self.parked_consumer_slot = Some(consumer.slot);
        self.last_reset_generation = consumer.last_reset_generation;
        drop(consumer);
    }

    /// Reopen / replace a consumer cleanly on the host/UI thread using the parked slot.
    fn reopen_consumer(&mut self) -> SnapshotConsumer<N> {
        let slot = self
            .parked_consumer_slot
            .take()
            .expect("cannot reopen while another consumer is still active");
        SnapshotConsumer {
            shared: Arc::clone(&self.shared),
            slot,
            last_reset_generation: self.last_reset_generation,
        }
    }
}

impl<const N: usize> SnapshotProducer<N> {
    fn publish_slice(
        &mut self,
        sample_frame: u64,
        sample_rate_hz: f32,
        requested_bins: usize,
        available: bool,
        peak_hz: f32,
        src_bins: &[f32],
    ) -> u64 {
        const {
            assert!(N > 0 && N <= u16::MAX as usize);
        }
        self.sequence = self.sequence.wrapping_add(1);
        let valid_rate = if sample_rate_hz.is_finite() && sample_rate_hz > 0.0 {
            Some(sample_rate_hz)
        } else {
            None
        };
        let count = requested_bins.min(N).min(src_bins.len());
        let eff_available = available && valid_rate.is_some() && count > 0;
        let (clean_peak, peak_clamped) = if let Some(sr) = valid_rate
            && eff_available
            && peak_hz.is_finite()
            && peak_hz >= 0.0
        {
            let nyquist = sr * 0.5;
            if peak_hz > nyquist {
                (nyquist, true)
            } else {
                (peak_hz, false)
            }
        } else {
            (0.0, false)
        };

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
            dst.peak_hz = clean_peak;
            dst.peak_clamped_to_nyquist = peak_clamped;
            dst.bins.fill(0.0);
            if eff_available {
                for (slot, &val) in dst.bins[..count].iter_mut().zip(&src_bins[..count]) {
                    *slot = if val.is_finite() {
                        val.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                }
            }
        }
        let prev = self.shared.handoff.swap(p | FRESH_BIT, Ordering::AcqRel);
        self.slot = prev & SLOT_MASK;
        self.sequence
    }

    fn publish_rate_change_or_reset(&mut self, sample_frame: u64, new_rate_hz: f32) -> u64 {
        self.reset_generation = self.reset_generation.wrapping_add(1);
        self.publish_slice(sample_frame, new_rate_hz, 0, false, 0.0, &[])
    }
}

impl<const N: usize> SnapshotConsumer<N> {
    fn take_latest(&mut self) -> Option<(SnapshotFrame<N>, bool)> {
        let cur = self.shared.handoff.load(Ordering::Acquire);
        if cur & FRESH_BIT == 0 {
            return None;
        }
        let prev = self.shared.handoff.swap(self.slot, Ordering::AcqRel);
        self.slot = prev & SLOT_MASK;
        // SAFETY: `self.slot` is now exclusively owned by this unique consumer.
        let frame = unsafe { *self.shared.slots[self.slot as usize].get() };
        let gen_changed = frame.reset_generation != self.last_reset_generation;
        if gen_changed {
            self.last_reset_generation = frame.reset_generation;
        }
        Some((frame, gen_changed))
    }
}

#[test]
fn p25a_host_owned_retirement_consumer_first_close_and_rapid_reopen() {
    // Compile-time proof that `Send` is auto-derived without any `unsafe impl Send`!
    fn assert_send<T: Send>() {}
    assert_send::<SnapshotProducer<FFT_BANDS>>();
    assert_send::<SnapshotConsumer<FFT_BANDS>>();
    assert_send::<HandoffHostOwner<FFT_BANDS>>();

    let (mut prod, cons, mut owner) = create_host_managed_handoff::<FFT_BANDS>();
    assert_eq!(Arc::strong_count(&owner.shared), 3); // producer + consumer + host owner

    // 1. Rapid close -> publish while detached -> reopen across 20 cycles!
    let mut active_cons = cons;
    let bins = [0.4f32; FFT_BANDS];
    for cycle in 1..=20u64 {
        owner.close_consumer(active_cons);
        assert_eq!(Arc::strong_count(&owner.shared), 2); // producer + host owner

        // Producer publishes on callback with zero allocs/deallocs while UI is closed.
        let (a, d) = measure_callback_allocs(|| {
            prod.publish_slice(cycle * 128, 48_000.0, FFT_BANDS, true, 1000.0, &bins);
        });
        assert_eq!((a, d), (0, 0));

        // Reopen fresh consumer and verify it immediately sees the latest frame cleanly.
        active_cons = owner.reopen_consumer();
        assert_eq!(Arc::strong_count(&owner.shared), 3);
        let (frame, _gen_changed) = active_cons
            .take_latest()
            .expect("reopened consumer sees latest");
        assert_eq!(frame.sequence, cycle);
        assert!(frame.available);
        assert_eq!(active_cons.take_latest(), None);
    }

    // 2. Consumer-first final teardown: close consumer BEFORE producer stops!
    //    Because `HandoffHostOwner` retains the off-thread `Arc`, dropping `prod` on the
    //    audio callback decrements strong_count 2 -> 1 with **0 callback deallocations**!
    owner.close_consumer(active_cons);
    assert_eq!(Arc::strong_count(&owner.shared), 2);
    let (drop_a, drop_d) = measure_callback_allocs(|| {
        drop(prod);
    });
    assert_eq!(drop_a, 0);
    assert_eq!(
        drop_d, 0,
        "consumer-first close must NOT cause producer callback drop to deallocate!"
    );

    // 3. Final Arc deallocation occurs strictly off-callback when `HandoffHostOwner` drops.
    assert_eq!(Arc::strong_count(&owner.shared), 1);
    let (_off_a, off_d) = measure_callback_allocs(|| {
        drop(owner);
    });
    assert_eq!(
        off_d, 1,
        "host owner performs the single off-callback retirement deallocation"
    );
}

#[test]
fn p25b_capacity_truncation_peak_beyond_nyquist_rate_change_and_unavailable_vs_silence() {
    let (mut prod, mut cons, _owner) = create_host_managed_handoff::<8>();

    // 1. Capacity truncation: requested 64 & slice len 32 into N=8 -> truncated cleanly to 8.
    let src32 = [0.75f32; 32];
    prod.publish_slice(128, 48_000.0, 64, true, 1000.0, &src32);
    let (f1, _) = cons.take_latest().unwrap();
    assert!(f1.available);
    assert_eq!(f1.valid_bins, 8);
    assert!(!f1.peak_clamped_to_nyquist);

    // 2. Peak beyond Nyquist (`30_000 Hz` at `sr = 48_000 Hz`, Nyquist = `24_000 Hz`):
    //    clamped strictly to `24_000.0 Hz` with `peak_clamped_to_nyquist == true`!
    prod.publish_slice(256, 48_000.0, 8, true, 30_000.0, &src32[..8]);
    let (f2, _) = cons.take_latest().unwrap();
    assert_eq!(f2.peak_hz, 24_000.0);
    assert!(f2.peak_clamped_to_nyquist);

    // 3. Sample-rate change `48_000 -> 96_000`: bumps generation (`gen_changed == true`),
    //    marks transition frame `available == false`, then allows `30_000 Hz` unclamped at 96 kHz!
    prod.publish_rate_change_or_reset(0, 96_000.0);
    let (f_reset, gen_changed) = cons.take_latest().unwrap();
    assert!(gen_changed);
    assert!(
        !f_reset.available,
        "rate-change/reset marker must be unavailable"
    );
    assert_eq!(f_reset.sample_rate_hz, 96_000.0);

    prod.publish_slice(2048, 96_000.0, 8, true, 30_000.0, &src32[..8]);
    let (f_96k, gen_changed2) = cons.take_latest().unwrap();
    assert!(!gen_changed2);
    assert!(f_96k.available);
    assert_eq!(f_96k.peak_hz, 30_000.0);
    assert!(!f_96k.peak_clamped_to_nyquist);

    // 4. Explicit distinction: UNAVAILABLE (`available == false`, pre-window < 2048 samples)
    //    vs MEASURED SILENCE (`available == true`, all bins 0.0, peak_hz == 0.0)!
    let mut analyzer = FftSpectrum::new(48_000.0, 0.0, -72.0);
    let (mut p_fft, mut c_fft, _o_fft) = create_host_managed_handoff::<FFT_BANDS>();
    let zeros = [0.0f32; 1024];
    let mut ol = [0.0f32; 1024];
    let mut or = [0.0f32; 1024];

    // Block 1 (1024 samples < 2048): pre-window -> UNAVAILABLE!
    analyzer.process_planar([&zeros, &zeros], [&mut ol, &mut or]);
    let pre_bins: [f32; FFT_BANDS] = std::array::from_fn(|b| analyzer.meter(b).unwrap());
    p_fft.publish_slice(
        1024,
        48_000.0,
        FFT_BANDS,
        false, // window not filled yet
        analyzer.meter(FFT_BANDS).unwrap(),
        &pre_bins,
    );
    let (u_pre, _) = c_fft.take_latest().unwrap();
    assert!(!u_pre.available, "pre-window must report available=false");

    // Block 2 (2048 samples of silence): window complete -> MEASURED SILENCE (`available = true`, all 0.0)!
    analyzer.process_planar([&zeros, &zeros], [&mut ol, &mut or]);
    let sil_bins: [f32; FFT_BANDS] = std::array::from_fn(|b| analyzer.meter(b).unwrap());
    p_fft.publish_slice(
        2048,
        48_000.0,
        FFT_BANDS,
        true,
        analyzer.meter(FFT_BANDS).unwrap(),
        &sil_bins,
    );
    let (u_sil, _) = c_fft.take_latest().unwrap();
    assert!(
        u_sil.available,
        "post-window silence must report available=true"
    );
    assert_eq!(u_sil.valid_bins, FFT_BANDS as u16);
    assert_eq!(u_sil.peak_hz, 0.0);
    assert!(u_sil.bins.iter().all(|&b| b == 0.0));
}
