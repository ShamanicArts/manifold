//! Multi-slot lock-free parameter transaction ring for DAW-grade hosts.
//!
//! Designed for DAW-grade lock-free parameter transaction contracts and
//! adversarial host probes:
//! - Safe Rust SPSC ownership: `ParameterTransactionRing`, `TransactionProducer`,
//!   and `TransactionConsumer` are all `Send`, `!Sync`, and `!Clone`, requiring
//!   `&mut self` on each role so concurrent multi-producer or multi-consumer
//!   access is rejected at compile time.
//! - Wait-free SPSC queue with `peek()` (zero locks, zero audio-thread heap
//!   operations), configurable queue capacity (including capacity `1`), and
//!   explicit `max_entries` batch cap (`4096` default for scene recalls).
//! - Single-CAS atomic decision between `cancel(seq)` and audio-thread staging
//!   or rejection: unknown, duplicate, staged, and already-terminal sequences
//!   always return `false`, and concurrent `cancel` vs `drain_for_block` has
//!   exactly one winner.
//! - Guaranteed receipt reservation: `drain_for_block` reserves one receipt
//!   slot for every staged-but-uncommitted transaction so subsequent rejections
//!   or full receipt queues can never drop a terminal outcome.
//! - Block-bound timed validity: timed (`sample_offset > 0`) edits carry their
//!   intended block epoch and expire explicitly (`TransactionOutcome::Rejected`)
//!   if deferred past their block by retirement backpressure, drain caps, full
//!   receipts, or full heap retirement. Untimed (`sample_offset == 0`) edits
//!   remain eligible on the next block.
//! - Clear separation between audio-thread staging (`drain_for_block`) and
//!   authoritative terminal commit (`record_commit_outcome` /
//!   `apply_atomic_batch_with_receipt`), strict `offset < block_frames`,
//!   non-finite value rejection, exact all-or-nothing scratch capacity checks,
//!   and hard O(1) `max_drain_per_block` pop bound.

use std::cell::{Cell, UnsafeCell};
use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use manifold_core::graph::{ExecutionPlan, NodeId};

/// Maximum edits carried inline in a transaction with zero heap allocation
/// (even on the control thread). Larger batches spill to a boxed slice that the
/// audio thread returns through a bounded retirement queue so the audio
/// callback never allocates or frees heap memory.
pub const INLINE_BATCH_MAX: usize = 16;

/// Default queue depth for a DAW-scale parameter transaction ring.
pub const DEFAULT_TRANSACTION_CAPACITY: usize = 256;

/// Default maximum edits per transaction batch (fits DAW scene/preset recalls
/// while keeping batches explicitly bounded; override via `with_limits`).
pub const DEFAULT_MAX_ENTRIES: usize = 4096;

/// Default maximum transactions popped per audio block (hard O(1) RT upper
/// bound even under continuous stale submission storms).
pub const DEFAULT_MAX_DRAIN_PER_BLOCK: usize = 64;

/// Maximum representable transaction sequence number (`2^62 - 1`, reserving
/// the low 2 bits for the atomic slot state machine).
pub const MAX_TRANSACTION_SEQUENCE: u64 = (1u64 << 62) - 1;

const STATE_EMPTY: u64 = 0;
const STATE_QUEUED: u64 = 1;
const STATE_CANCELLED: u64 = 2;
const STATE_CLAIMED: u64 = 3;
const STATE_MASK: u64 = 0b11;

#[inline]
const fn encode_slot_state(sequence: u64, state: u64) -> u64 {
    (sequence << 2) | (state & STATE_MASK)
}

#[inline]
const fn decode_slot_state(encoded: u64) -> u64 {
    encoded & STATE_MASK
}

#[inline]
const fn decode_slot_sequence(encoded: u64) -> u64 {
    encoded >> 2
}

/// Single node parameter assignment inside a transaction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParameterEdit {
    pub node: NodeId,
    pub param_id: u32,
    pub value: f32,
}

/// Source class for deterministic same-sample tie-breaking.
/// Timeline automation runs before live UI/host transactions at identical
/// sample offsets so live gestures remain deterministic against lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum EditOrigin {
    Automation = 0,
    LiveTransaction = 1,
}

/// A single edit scheduled for sample-accurate application within the current
/// audio block, tagged with deterministic ordering keys.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScheduledParameterEdit {
    pub sample_offset: u32,
    pub origin: EditOrigin,
    pub sequence: u64,
    pub edit_index: u32,
    pub edit: ParameterEdit,
}

impl ScheduledParameterEdit {
    /// Total ordering key: `(sample_offset, origin, sequence, edit_index)`.
    #[inline]
    pub fn sort_key(&self) -> (u32, EditOrigin, u64, u32) {
        (
            self.sample_offset,
            self.origin,
            self.sequence,
            self.edit_index,
        )
    }
}

/// Explicit outcome recorded for every submitted transaction sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransactionOutcome {
    Applied,
    Busy,
    Invalid,
    Rejected,
    Stale,
    Cancelled,
    Capacity,
}

/// Control-observable receipt for a single transaction sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransactionReceipt {
    pub sequence: u64,
    pub outcome: TransactionOutcome,
}

/// Error returned on the control thread when submitting a transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmitError {
    EmptyBatch,
    QueueFull,
    ExceedsMaxEntries,
    InvalidSequence,
    SequenceExhausted,
}

/// Diagnostic counters readable from the control/UI thread without locking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TransactionStats {
    pub accepted_transactions: u64,
    pub rejected_stale: u64,
    pub rejected_invalid: u64,
    pub rejected_refused: u64,
    pub cancelled: u64,
    pub overflow_drops: u64,
    pub retired_reclaimed: u64,
}

/// Summary returned by [`TransactionConsumer::drain_for_block`] and
/// [`ParameterTransactionRing::drain_for_block`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrainSummary {
    pub applied_transactions: usize,
    pub applied_edits: usize,
    pub rejected_stale: usize,
    pub rejected_invalid: usize,
    pub rejected_expired: usize,
    pub cancelled: usize,
    pub deferred_for_capacity: usize,
}

// Inline storage avoids heap allocation on the common <=16-edit real-time path.
#[allow(clippy::large_enum_variant)]
enum TransactionPayload {
    Inline {
        len: u8,
        edits: [ParameterEdit; INLINE_BATCH_MAX],
    },
    Heap(Box<[ParameterEdit]>),
}

impl TransactionPayload {
    #[inline]
    fn as_slice(&self) -> &[ParameterEdit] {
        match self {
            Self::Inline { len, edits } => &edits[..usize::from(*len)],
            Self::Heap(boxed) => boxed,
        }
    }

    #[inline]
    fn is_heap(&self) -> bool {
        matches!(self, Self::Heap(_))
    }
}

struct ParameterTransaction {
    plan_generation: u64,
    sequence: u64,
    sample_offset: u32,
    submitted_block: u64,
    payload: TransactionPayload,
}

/// Private wait-free bounded SPSC ring buffer with paired per-slot atomic
/// cancellation/claim state. Exclusivity of producer and consumer operations is
/// enforced in safe Rust by the non-`Sync`, non-`Clone` [`TransactionProducer`]
/// and [`TransactionConsumer`] endpoints.
struct SpscRing<T> {
    slots: Box<[UnsafeCell<MaybeUninit<T>>]>,
    slot_states: Box<[AtomicU64]>,
    capacity: usize,
    /// Producer-owned write index (monotonically wrapping modulo `slots.len()`).
    tail: AtomicUsize,
    /// Consumer-owned read index (monotonically wrapping modulo `slots.len()`).
    head: AtomicUsize,
}

// SAFETY: `SpscRing<T>` is private and only accessed through the single
// non-`Sync`, non-`Clone` `TransactionProducer` (`&mut self`) and single
// non-`Sync`, non-`Clone` `TransactionConsumer` (`&mut self`). Ownership of
// `T: Send` transfers across `head`/`tail` with `Acquire`/`Release` ordering.
unsafe impl<T: Send> Send for SpscRing<T> {}
unsafe impl<T: Send> Sync for SpscRing<T> {}

impl<T> SpscRing<T> {
    fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        let len = cap + 1; // One sentinel slot distinguishes full vs empty.
        let mut slots = Vec::with_capacity(len);
        let mut slot_states = Vec::with_capacity(len);
        for _ in 0..len {
            slots.push(UnsafeCell::new(MaybeUninit::uninit()));
            slot_states.push(AtomicU64::new(STATE_EMPTY));
        }
        Self {
            slots: slots.into_boxed_slice(),
            slot_states: slot_states.into_boxed_slice(),
            capacity: cap,
            tail: AtomicUsize::new(0),
            head: AtomicUsize::new(0),
        }
    }

    #[inline]
    fn capacity(&self) -> usize {
        self.capacity
    }

    #[inline]
    fn next_index(&self, idx: usize) -> usize {
        let next = idx + 1;
        if next == self.slots.len() { 0 } else { next }
    }

    #[inline]
    fn is_full(&self) -> bool {
        let tail = self.tail.load(Ordering::Relaxed);
        self.next_index(tail) == self.head.load(Ordering::Acquire)
    }

    #[inline]
    fn len(&self) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Acquire);
        if tail >= head {
            tail - head
        } else {
            self.slots.len() - head + tail
        }
    }

    /// Producer-only wait-free enqueue publishing the initial slot state before
    /// advancing `tail`.
    ///
    /// # Safety
    /// Caller must hold exclusive producer ownership (`TransactionProducer` `&mut self`).
    unsafe fn push_with_state(&self, value: T, initial_state: u64) -> Result<(), T> {
        let tail = self.tail.load(Ordering::Relaxed);
        let next_tail = self.next_index(tail);
        if next_tail == self.head.load(Ordering::Acquire) {
            return Err(value);
        }
        // SAFETY: `tail` slot is exclusively owned by producer until `tail` advances.
        unsafe {
            (*self.slots[tail].get()).write(value);
        }
        self.slot_states[tail].store(initial_state, Ordering::Release);
        self.tail.store(next_tail, Ordering::Release);
        Ok(())
    }

    /// Consumer-only non-destructive peek returning `(slot_index, &T)`.
    ///
    /// # Safety
    /// Caller must hold exclusive consumer ownership (`TransactionConsumer` `&mut self`).
    unsafe fn peek(&self) -> Option<(usize, &T)> {
        let head = self.head.load(Ordering::Relaxed);
        if head == self.tail.load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: `head` slot was published with `Release` by producer and is
        // exclusively owned by consumer until `pop` advances `head`.
        Some((head, unsafe { (*self.slots[head].get()).assume_init_ref() }))
    }

    /// Consumer-only wait-free dequeue after `slot_states[head]` has been
    /// cleared to `STATE_EMPTY`.
    ///
    /// # Safety
    /// Caller must hold exclusive consumer ownership (`TransactionConsumer` `&mut self`).
    unsafe fn pop(&self) -> Option<T> {
        let head = self.head.load(Ordering::Relaxed);
        if head == self.tail.load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: `head` slot is initialized and exclusively owned by consumer.
        let value = unsafe { (*self.slots[head].get()).assume_init_read() };
        self.slot_states[head].store(STATE_EMPTY, Ordering::Release);
        self.head.store(self.next_index(head), Ordering::Release);
        Some(value)
    }
}

impl<T> Drop for SpscRing<T> {
    fn drop(&mut self) {
        // SAFETY: `&mut self` guarantees exclusive access during drop.
        while unsafe { self.pop() }.is_some() {}
    }
}

/// Lock-free bounded SPSC receipt ring with per-slot sequence visibility so
/// the producer can verify that no unread receipt aliases a newly submitted
/// explicit sequence ID.
struct ReceiptRing {
    slots: Box<[UnsafeCell<MaybeUninit<TransactionReceipt>>]>,
    slot_seqs: Box<[AtomicU64]>,
    head: AtomicUsize,
    tail: AtomicUsize,
    capacity: usize,
}

impl ReceiptRing {
    fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        let ring_len = cap + 1;
        let slots = (0..ring_len)
            .map(|_| UnsafeCell::new(MaybeUninit::uninit()))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let slot_seqs = (0..ring_len)
            .map(|_| AtomicU64::new(0))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            slots,
            slot_seqs,
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            capacity: cap,
        }
    }

    fn capacity(&self) -> usize {
        self.capacity
    }

    fn len(&self) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Acquire);
        let ring_len = self.slots.len();
        if tail >= head {
            tail - head
        } else {
            ring_len - head + tail
        }
    }

    #[inline]
    fn next_index(&self, index: usize) -> usize {
        let next = index + 1;
        if next == self.slots.len() { 0 } else { next }
    }

    /// Consumer-side (audio thread) wait-free push of one terminal receipt.
    ///
    /// # Safety
    /// Caller must hold exclusive consumer ownership (`TransactionConsumer` `&mut self`).
    unsafe fn push(&self, receipt: TransactionReceipt) -> Result<(), TransactionReceipt> {
        let tail = self.tail.load(Ordering::Relaxed);
        let next_tail = self.next_index(tail);
        if next_tail == self.head.load(Ordering::Acquire) {
            return Err(receipt);
        }
        // SAFETY: `tail` slot is exclusively owned by consumer until `tail` advances.
        unsafe {
            (*self.slots[tail].get()).write(receipt);
        }
        self.slot_seqs[tail].store(receipt.sequence, Ordering::Release);
        self.tail.store(next_tail, Ordering::Release);
        Ok(())
    }

    /// Producer-side (control thread) wait-free pop of one terminal receipt.
    ///
    /// # Safety
    /// Caller must hold exclusive producer ownership (`TransactionProducer` `&mut self`).
    unsafe fn pop(&self) -> Option<TransactionReceipt> {
        let head = self.head.load(Ordering::Relaxed);
        if head == self.tail.load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: `head` slot was published with `Release` by consumer and is
        // exclusively owned by producer until `head` advances.
        let receipt = unsafe { (*self.slots[head].get()).assume_init_read() };
        self.slot_seqs[head].store(0, Ordering::Release);
        self.head.store(self.next_index(head), Ordering::Release);
        Some(receipt)
    }

    fn contains_unread(&self, sequence: u64) -> bool {
        self.slot_seqs
            .iter()
            .any(|slot| slot.load(Ordering::Acquire) == sequence)
    }
}

impl Drop for ReceiptRing {
    fn drop(&mut self) {
        // SAFETY: `&mut self` guarantees exclusive access during drop.
        while unsafe { self.pop() }.is_some() {}
    }
}

// SAFETY: `ReceiptRing` enforces SPSC discipline via exclusive `&mut self`
// ownership on `TransactionConsumer` (push) and `TransactionProducer` (pop/scan)
// with Acquire/Release synchronization on `head`, `tail`, and `slot_seqs`.
unsafe impl Send for ReceiptRing {}
unsafe impl Sync for ReceiptRing {}

#[cfg(test)]
type TestClaimHook = Box<dyn Fn(u64) + Send + Sync>;

struct RingInner {
    queue: SpscRing<ParameterTransaction>,
    retired: SpscRing<Box<[ParameterEdit]>>,
    receipts: ReceiptRing,
    /// Sequences currently staged by the consumer (popped from `queue`, not yet
    /// pushed into `receipts`). Written `Release` BEFORE `queue.pop()` clears
    /// the queue slot, and cleared `Release` AFTER `receipts.push()` publishes
    /// the terminal receipt — closing every aliasing window between dequeue and
    /// receipt readback.
    staged_seqs: Box<[AtomicU64]>,
    #[cfg(test)]
    test_after_claim_hook: std::sync::Mutex<Option<TestClaimHook>>,
    max_entries: usize,
    max_drain_per_block: usize,
    block_epoch: AtomicU64,
    next_sequence: AtomicU64,
    last_applied_generation: AtomicU64,
    last_applied_sequence: AtomicU64,
    retirement_stalled: AtomicBool,
    accepted_transactions: AtomicU64,
    rejected_stale: AtomicU64,
    rejected_invalid: AtomicU64,
    rejected_refused: AtomicU64,
    cancelled_count: AtomicU64,
    overflow_drops: AtomicU64,
    retired_reclaimed: AtomicU64,
}

impl RingInner {
    fn new(capacity: usize, max_entries: usize, max_drain_per_block: usize) -> Self {
        let cap = capacity.max(1);
        let receipt_cap = (cap * 4).max(16);
        let staged_seqs = (0..receipt_cap)
            .map(|_| AtomicU64::new(0))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            queue: SpscRing::new(cap),
            retired: SpscRing::new(cap),
            receipts: ReceiptRing::new(receipt_cap),
            staged_seqs,
            #[cfg(test)]
            test_after_claim_hook: std::sync::Mutex::new(None),
            max_entries: max_entries.max(1),
            max_drain_per_block: max_drain_per_block.max(1),
            block_epoch: AtomicU64::new(0),
            next_sequence: AtomicU64::new(1),
            last_applied_generation: AtomicU64::new(0),
            last_applied_sequence: AtomicU64::new(0),
            retirement_stalled: AtomicBool::new(false),
            accepted_transactions: AtomicU64::new(0),
            rejected_stale: AtomicU64::new(0),
            rejected_invalid: AtomicU64::new(0),
            rejected_refused: AtomicU64::new(0),
            cancelled_count: AtomicU64::new(0),
            overflow_drops: AtomicU64::new(0),
            retired_reclaimed: AtomicU64::new(0),
        }
    }
}

/// Exclusive control-thread producer endpoint of a parameter transaction ring.
///
/// `Send`, `!Sync`, and `!Clone`: move this endpoint to the single control/UI
/// owner. All mutating operations take `&mut self`, making concurrent
/// multi-producer SPSC misuse impossible in safe Rust.
///
/// ```compile_fail
/// use manifold_native::parameter_transactions::TransactionProducer;
/// fn assert_sync<T: Sync>() {}
/// assert_sync::<TransactionProducer>();
/// ```
///
/// ```compile_fail
/// use manifold_native::parameter_transactions::TransactionProducer;
/// fn assert_clone<T: Clone>() {}
/// assert_clone::<TransactionProducer>();
/// ```
pub struct TransactionProducer {
    inner: Arc<RingInner>,
    // Opt out of `Sync` while keeping `Send`.
    _not_sync: PhantomData<Cell<()>>,
}

// SAFETY: `TransactionProducer` uniquely owns the producer side of `RingInner`
// and may be moved between threads, but is `!Sync` and `!Clone`.
unsafe impl Send for TransactionProducer {}

/// Exclusive audio-thread consumer endpoint of a parameter transaction ring.
///
/// `Send`, `!Sync`, and `!Clone`: move this endpoint to the single audio
/// callback owner. All mutating operations take `&mut self`, making concurrent
/// multi-consumer SPSC misuse impossible in safe Rust.
///
/// ```compile_fail
/// use manifold_native::parameter_transactions::TransactionConsumer;
/// fn assert_sync<T: Sync>() {}
/// assert_sync::<TransactionConsumer>();
/// ```
///
/// ```compile_fail
/// use manifold_native::parameter_transactions::TransactionConsumer;
/// fn assert_clone<T: Clone>() {}
/// assert_clone::<TransactionConsumer>();
/// ```
pub struct TransactionConsumer {
    inner: Arc<RingInner>,
    /// Number of staged transactions that have not yet emitted their terminal
    /// commit receipt via [`Self::record_commit_outcome`].
    pending_staged_receipts: usize,
    // Opt out of `Sync` while keeping `Send`.
    _not_sync: PhantomData<Cell<()>>,
}

// SAFETY: `TransactionConsumer` uniquely owns the consumer side of `RingInner`
// and may be moved between threads, but is `!Sync` and `!Clone`.
unsafe impl Send for TransactionConsumer {}

impl TransactionProducer {
    pub fn capacity(&self) -> usize {
        self.inner.queue.capacity()
    }

    pub fn max_entries(&self) -> usize {
        self.inner.max_entries
    }

    /// Control-side only: simulate or apply backpressure when the retirement
    /// path cannot reclaim finished batches yet.
    pub fn set_retirement_stalled(&mut self, stalled: bool) {
        self.inner
            .retirement_stalled
            .store(stalled, Ordering::Release);
        if !stalled {
            self.reclaim_retired();
        }
    }

    /// Control-side only: reclaim heap payloads returned by the audio thread.
    pub fn reclaim_retired(&mut self) -> usize {
        if self.inner.retirement_stalled.load(Ordering::Acquire) {
            return 0;
        }
        let mut count = 0;
        // SAFETY: `&mut self` on the unique `TransactionProducer` guarantees
        // exclusive consumer ownership of the reverse `retired` SPSC ring.
        while unsafe { self.inner.retired.pop() }.is_some() {
            count += 1;
        }
        if count > 0 {
            self.inner
                .retired_reclaimed
                .fetch_add(count as u64, Ordering::Relaxed);
        }
        count
    }

    /// Control-side only: atomically cancel a queued transaction before the
    /// audio thread claims it.
    ///
    /// Performs a single `compare_exchange` (`QUEUED -> CANCELLED`) on the
    /// slot state shared with [`TransactionConsumer::drain_for_block`]. Returns
    /// `true` iff this call atomically won the race against the consumer;
    /// returns `false` for unknown, duplicate, already-staged, or
    /// already-terminal (including `Invalid`/`Stale`/`Rejected`) sequences.
    pub fn cancel(&mut self, sequence: u64) -> bool {
        if sequence == 0 || sequence > MAX_TRANSACTION_SEQUENCE {
            return false;
        }
        let queued = encode_slot_state(sequence, STATE_QUEUED);
        let cancelled = encode_slot_state(sequence, STATE_CANCELLED);
        for slot in &self.inner.queue.slot_states {
            if slot.load(Ordering::Acquire) == queued
                && slot
                    .compare_exchange(queued, cancelled, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                return true;
            }
        }
        false
    }

    /// Pop the next recorded terminal transaction receipt on the control thread.
    pub fn pop_receipt(&mut self) -> Option<TransactionReceipt> {
        // SAFETY: `&mut self` on `TransactionProducer` guarantees exclusive
        // receipt-consumer ownership.
        unsafe { self.inner.receipts.pop() }
    }

    /// Submit a single parameter edit (always inline — zero heap allocation).
    pub fn submit_single(
        &mut self,
        plan_generation: u64,
        sample_offset: u32,
        edit: ParameterEdit,
    ) -> Result<u64, SubmitError> {
        self.submit_batch(plan_generation, sample_offset, &[edit])
    }

    /// Submit an atomic batch with an auto-incrementing sequence number.
    ///
    /// Returns [`SubmitError::SequenceExhausted`] once `next_sequence` exceeds
    /// [`MAX_TRANSACTION_SEQUENCE`].
    pub fn submit_batch(
        &mut self,
        plan_generation: u64,
        sample_offset: u32,
        edits: &[ParameterEdit],
    ) -> Result<u64, SubmitError> {
        let sequence = self.inner.next_sequence.load(Ordering::Relaxed);
        if sequence == 0 || sequence > MAX_TRANSACTION_SEQUENCE {
            return Err(SubmitError::SequenceExhausted);
        }
        self.submit_with_sequence(plan_generation, sequence, sample_offset, edits)?;
        Ok(sequence)
    }

    /// Submit an atomic batch with a caller-assigned sequence number.
    ///
    /// Synchronously rejects `sequence == 0`, `sequence > MAX_TRANSACTION_SEQUENCE`,
    /// or a sequence already live (queued, cancelled-in-ring, staged on audio,
    /// or holding an unread terminal receipt) with [`SubmitError::InvalidSequence`]
    /// in all build profiles. An explicit sequence ID may only be reused after
    /// its terminal receipt has been consumed via [`Self::pop_receipt`], so a
    /// subsequent `Stale`/`Cancelled` receipt can never alias an unread commit
    /// receipt. Advances the automatic sequence counter past `sequence` so mixed
    /// explicit and automatic submissions never collide.
    ///
    /// Synchronous control-side rejections (`EmptyBatch`, `ExceedsMaxEntries`,
    /// `InvalidSequence`, `SequenceExhausted`, `QueueFull`) are reported via
    /// `Err(SubmitError)` and NEVER pushed into the audio-thread terminal
    /// `receipts` queue.
    pub fn submit_with_sequence(
        &mut self,
        plan_generation: u64,
        sequence: u64,
        sample_offset: u32,
        edits: &[ParameterEdit],
    ) -> Result<(), SubmitError> {
        self.reclaim_retired();
        if edits.is_empty() {
            return Err(SubmitError::EmptyBatch);
        }
        if edits.len() > self.inner.max_entries {
            self.inner.rejected_invalid.fetch_add(1, Ordering::Relaxed);
            return Err(SubmitError::ExceedsMaxEntries);
        }
        if sequence == 0 || sequence > MAX_TRANSACTION_SEQUENCE {
            self.inner.rejected_invalid.fetch_add(1, Ordering::Relaxed);
            return Err(SubmitError::InvalidSequence);
        }
        // Forward-order lock-free scan (`queue` -> `staged_seqs` -> `receipts`):
        // matches the consumer's handoff order (`queue` -> `staged` -> `receipt`),
        // where `STATE_CLAIMED` keeps the sequence visible in `queue` until
        // `staged_seqs` is published `Release`, and `receipts` is published
        // `Release` before `staged_seqs` is cleared. Because `pop_receipt`
        // requires `&mut self` on this producer, an unread receipt cannot be
        // popped concurrently with this check.
        let in_queue = self.inner.queue.slot_states.iter().any(|slot| {
            let raw = slot.load(Ordering::Acquire);
            let st = decode_slot_state(raw);
            (st == STATE_QUEUED || st == STATE_CANCELLED || st == STATE_CLAIMED)
                && decode_slot_sequence(raw) == sequence
        });
        let in_staged = self
            .inner
            .staged_seqs
            .iter()
            .any(|slot| slot.load(Ordering::Acquire) == sequence);
        let in_receipts = self.inner.receipts.contains_unread(sequence);
        if in_queue || in_staged || in_receipts {
            self.inner.rejected_invalid.fetch_add(1, Ordering::Relaxed);
            return Err(SubmitError::InvalidSequence);
        }
        let payload = if edits.len() <= INLINE_BATCH_MAX {
            let mut inline = [ParameterEdit {
                node: 0,
                param_id: 0,
                value: 0.0,
            }; INLINE_BATCH_MAX];
            inline[..edits.len()].copy_from_slice(edits);
            TransactionPayload::Inline {
                len: edits.len() as u8,
                edits: inline,
            }
        } else {
            TransactionPayload::Heap(edits.into())
        };
        let submitted_block = self.inner.block_epoch.load(Ordering::Acquire);
        let tx = ParameterTransaction {
            plan_generation,
            sequence,
            sample_offset,
            submitted_block,
            payload,
        };
        let initial_state = encode_slot_state(sequence, STATE_QUEUED);
        // SAFETY: `&mut self` on the unique `TransactionProducer` guarantees
        // exclusive producer access.
        if unsafe { self.inner.queue.push_with_state(tx, initial_state) }.is_err() {
            self.inner.overflow_drops.fetch_add(1, Ordering::Relaxed);
            return Err(SubmitError::QueueFull);
        }
        let next = self.inner.next_sequence.load(Ordering::Relaxed);
        let advanced = sequence.saturating_add(1);
        if advanced > next {
            self.inner.next_sequence.store(advanced, Ordering::Relaxed);
        }
        Ok(())
    }

    /// Control-side diagnostics snapshot.
    pub fn stats(&mut self) -> TransactionStats {
        self.reclaim_retired();
        TransactionStats {
            accepted_transactions: self.inner.accepted_transactions.load(Ordering::Acquire),
            rejected_stale: self.inner.rejected_stale.load(Ordering::Acquire),
            rejected_invalid: self.inner.rejected_invalid.load(Ordering::Acquire),
            rejected_refused: self.inner.rejected_refused.load(Ordering::Acquire),
            cancelled: self.inner.cancelled_count.load(Ordering::Acquire),
            overflow_drops: self.inner.overflow_drops.load(Ordering::Acquire),
            retired_reclaimed: self.inner.retired_reclaimed.load(Ordering::Acquire),
        }
    }
}

impl TransactionConsumer {
    pub fn capacity(&self) -> usize {
        self.inner.queue.capacity()
    }

    pub fn max_entries(&self) -> usize {
        self.inner.max_entries
    }

    /// Number of staged transactions currently holding reserved receipt slots.
    pub fn pending_staged_receipts(&self) -> usize {
        self.pending_staged_receipts
    }

    #[inline]
    fn available_receipt_slots(&self) -> usize {
        let free = self
            .inner
            .receipts
            .capacity()
            .saturating_sub(self.inner.receipts.len());
        free.saturating_sub(self.pending_staged_receipts)
    }

    #[inline]
    fn mark_staged_sequence(&self, sequence: u64) -> Option<usize> {
        for (idx, slot) in self.inner.staged_seqs.iter().enumerate() {
            if slot.load(Ordering::Relaxed) == 0 {
                slot.store(sequence, Ordering::Release);
                return Some(idx);
            }
        }
        None
    }

    #[inline]
    fn clear_staged_slot(&self, slot_idx: Option<usize>) {
        if let Some(idx) = slot_idx {
            self.inner.staged_seqs[idx].store(0, Ordering::Release);
        }
    }

    #[inline]
    fn find_staged_sequence(&self, sequence: u64) -> Option<usize> {
        if sequence == 0 {
            return None;
        }
        self.inner
            .staged_seqs
            .iter()
            .position(|slot| slot.load(Ordering::Relaxed) == sequence)
    }

    /// Audio-thread only: emit the single authoritative terminal receipt for a
    /// previously staged transaction and release its reserved receipt slot.
    /// Returns `true` when `sequence` was genuinely staged and its receipt was
    /// pushed; returns `false` without mutating reservations, stats, or receipts
    /// for unknown or duplicate commit sequences.
    pub fn record_commit_outcome(&mut self, sequence: u64, outcome: TransactionOutcome) -> bool {
        let Some(staged_slot) = self.find_staged_sequence(sequence) else {
            return false;
        };
        self.pending_staged_receipts = self.pending_staged_receipts.saturating_sub(1);
        match outcome {
            TransactionOutcome::Applied => {
                self.inner
                    .accepted_transactions
                    .fetch_add(1, Ordering::Release);
            }
            TransactionOutcome::Invalid | TransactionOutcome::Capacity => {
                self.inner.rejected_invalid.fetch_add(1, Ordering::Release);
            }
            TransactionOutcome::Rejected => {
                self.inner.rejected_refused.fetch_add(1, Ordering::Release);
            }
            TransactionOutcome::Stale => {
                self.inner.rejected_stale.fetch_add(1, Ordering::Release);
            }
            TransactionOutcome::Cancelled => {
                self.inner.cancelled_count.fetch_add(1, Ordering::Release);
            }
            TransactionOutcome::Busy => {
                self.inner.overflow_drops.fetch_add(1, Ordering::Release);
            }
        }
        // SAFETY: `&mut self` on `TransactionConsumer` guarantees exclusive
        // receipt-producer ownership. Publish receipt BEFORE clearing `staged_seqs`.
        let pushed = unsafe {
            self.inner
                .receipts
                .push(TransactionReceipt { sequence, outcome })
        }
        .is_ok();
        self.clear_staged_slot(Some(staged_slot));
        debug_assert!(
            pushed,
            "receipt reservation violated for sequence {sequence}"
        );
        pushed
    }

    /// Audio-thread only (strictly allocation-free and lock-free):
    ///
    /// Drains pending transactions into `out` for a block of `block_frames`,
    /// enforcing:
    /// - reserved receipt capacity for every staged-but-uncommitted transaction
    /// - single-CAS atomic resolution between `cancel(seq)` and staging/rejection
    /// - block-bound validity for timed (`sample_offset > 0`) edits: any timed
    ///   edit deferred past its intended block (whether by retirement stall,
    ///   drain cap, full receipts, or full heap retirement) expires explicitly
    ///   as `TransactionOutcome::Rejected` rather than applying on a later block
    /// - stale `plan_generation` and duplicate `sequence` rejection
    /// - strict `sample_offset < block_frames` validation (no silent clamping)
    /// - non-finite value pre-rejection (`Invalid`, never staged or committed)
    /// - exact all-or-nothing scratch capacity checks (`Capacity`)
    /// - hard O(1) `max_drain_per_block` pop bound
    pub fn drain_for_block(
        &mut self,
        current_plan_generation: u64,
        block_frames: usize,
        out: &mut Vec<ScheduledParameterEdit>,
    ) -> DrainSummary {
        let mut summary = DrainSummary::default();
        let current_block = self.inner.block_epoch.load(Ordering::Acquire);

        // Update generation watermark when a new plan is installed.
        let prev_gen = self.inner.last_applied_generation.load(Ordering::Acquire);
        if current_plan_generation != prev_gen {
            self.inner
                .last_applied_generation
                .store(current_plan_generation, Ordering::Release);
            self.inner.last_applied_sequence.store(0, Ordering::Release);
        }

        let mut drained = 0usize;
        loop {
            if drained >= self.inner.max_drain_per_block {
                summary.deferred_for_capacity += self.inner.queue.len();
                break;
            }
            // Never pop a transaction unless a receipt slot is available after
            // accounting for all already-staged uncommitted transactions.
            if self.available_receipt_slots() == 0 {
                summary.deferred_for_capacity += self.inner.queue.len();
                break;
            }
            // SAFETY: `&mut self` on the unique `TransactionConsumer` guarantees
            // exclusive consumer access.
            let Some((head_idx, head)) = (unsafe { self.inner.queue.peek() }) else {
                break;
            };
            let head_is_heap = head.payload.is_heap();
            let head_offset = head.sample_offset;
            let head_seq = head.sequence;
            let head_slot_state = self.inner.queue.slot_states[head_idx].load(Ordering::Acquire);
            let head_cancelled = decode_slot_state(head_slot_state) == STATE_CANCELLED;

            // Never free a heap payload on the audio thread when `retired` is full.
            if head_is_heap && self.inner.retired.is_full() {
                summary.deferred_for_capacity += self.inner.queue.len();
                break;
            }

            // Explicit retirement backpressure while stalled (unless already cancelled):
            // untimed boundary (`offset == 0`) transactions defer cleanly to the next block;
            // timed (`offset > 0`) transactions fall through and expire explicitly.
            let stalled = self.inner.retirement_stalled.load(Ordering::Acquire)
                || self.inner.retired.is_full();
            if stalled && !head_cancelled && head_offset == 0 {
                summary.deferred_for_capacity += self.inner.queue.len();
                break;
            }

            // Single atomic decision between concurrent `cancel(head_seq)` and
            // audio-thread consumption (`QUEUED -> CLAIMED`).
            let queued = encode_slot_state(head_seq, STATE_QUEUED);
            let claimed = encode_slot_state(head_seq, STATE_CLAIMED);
            let was_cancelled = match self.inner.queue.slot_states[head_idx].compare_exchange(
                queued,
                claimed,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => false,
                Err(actual) => decode_slot_state(actual) == STATE_CANCELLED,
            };

            #[cfg(test)]
            if let Ok(guard) = self.inner.test_after_claim_hook.lock()
                && let Some(hook) = guard.as_ref()
            {
                hook(head_seq);
            }

            // Publish `head_seq` into `staged_seqs` BEFORE `queue.pop()` clears
            // `slot_states[head_idx]`, so the producer's forward scan
            // (`queue -> staged -> receipts`) can never miss an in-flight ID.
            let staged_slot = self.mark_staged_sequence(head_seq);

            // SAFETY: `&mut self` on the unique `TransactionConsumer` guarantees
            // exclusive consumer access. `pop` clears `slot_states[head_idx]`
            // to `STATE_EMPTY` before advancing `head`.
            let Some(tx) = (unsafe { self.inner.queue.pop() }) else {
                self.clear_staged_slot(staged_slot);
                break;
            };
            drained += 1;
            let ret_payload = |payload: TransactionPayload| {
                if let TransactionPayload::Heap(boxed) = payload {
                    // SAFETY: `&mut self` on the unique `TransactionConsumer`
                    // guarantees exclusive producer ownership of the reverse
                    // wait-free `retired` SPSC ring.
                    let _ = unsafe { self.inner.retired.push_with_state(boxed, STATE_EMPTY) };
                }
            };

            // 1. Atomic cancellation resolution.
            if was_cancelled {
                ret_payload(tx.payload);
                summary.cancelled += 1;
                self.inner.cancelled_count.fetch_add(1, Ordering::Release);
                // SAFETY: exclusive consumer ownership.
                let _ = unsafe {
                    self.inner.receipts.push(TransactionReceipt {
                        sequence: tx.sequence,
                        outcome: TransactionOutcome::Cancelled,
                    })
                };
                self.clear_staged_slot(staged_slot);
                continue;
            }

            // 2. Stale generation or duplicate/non-monotonic sequence check.
            let last_seq = self.inner.last_applied_sequence.load(Ordering::Acquire);
            if tx.plan_generation != current_plan_generation || tx.sequence <= last_seq {
                ret_payload(tx.payload);
                summary.rejected_stale += 1;
                self.inner.rejected_stale.fetch_add(1, Ordering::Release);
                // SAFETY: exclusive consumer ownership.
                let _ = unsafe {
                    self.inner.receipts.push(TransactionReceipt {
                        sequence: tx.sequence,
                        outcome: TransactionOutcome::Stale,
                    })
                };
                self.clear_staged_slot(staged_slot);
                continue;
            }

            // 3. Timed edits (`offset > 0`) are bound to their intended block
            //    and expire explicitly if stalled or deferred past it.
            if tx.sample_offset > 0 && (stalled || tx.submitted_block < current_block) {
                ret_payload(tx.payload);
                summary.rejected_expired += 1;
                self.inner.rejected_refused.fetch_add(1, Ordering::Release);
                // SAFETY: exclusive consumer ownership.
                let _ = unsafe {
                    self.inner.receipts.push(TransactionReceipt {
                        sequence: tx.sequence,
                        outcome: TransactionOutcome::Rejected,
                    })
                };
                self.clear_staged_slot(staged_slot);
                continue;
            }

            // 4. Strict sample offset check (`offset < block_frames`; no silent clamping).
            if (tx.sample_offset as usize) >= block_frames {
                ret_payload(tx.payload);
                summary.rejected_invalid += 1;
                self.inner.rejected_invalid.fetch_add(1, Ordering::Release);
                // SAFETY: exclusive consumer ownership.
                let _ = unsafe {
                    self.inner.receipts.push(TransactionReceipt {
                        sequence: tx.sequence,
                        outcome: TransactionOutcome::Invalid,
                    })
                };
                self.clear_staged_slot(staged_slot);
                continue;
            }

            let edits_slice = tx.payload.as_slice();

            // 5. Pre-reject non-finite edit values before staging.
            if edits_slice.iter().any(|e| !e.value.is_finite()) {
                ret_payload(tx.payload);
                summary.rejected_invalid += 1;
                self.inner.rejected_invalid.fetch_add(1, Ordering::Release);
                // SAFETY: exclusive consumer ownership.
                let _ = unsafe {
                    self.inner.receipts.push(TransactionReceipt {
                        sequence: tx.sequence,
                        outcome: TransactionOutcome::Invalid,
                    })
                };
                self.clear_staged_slot(staged_slot);
                continue;
            }

            // 6. Exact all-or-nothing scratch capacity check.
            if out.capacity().saturating_sub(out.len()) < edits_slice.len() {
                ret_payload(tx.payload);
                summary.rejected_invalid += 1;
                self.inner.rejected_invalid.fetch_add(1, Ordering::Release);
                // SAFETY: exclusive consumer ownership.
                let _ = unsafe {
                    self.inner.receipts.push(TransactionReceipt {
                        sequence: tx.sequence,
                        outcome: TransactionOutcome::Capacity,
                    })
                };
                self.clear_staged_slot(staged_slot);
                continue;
            }

            // 7. Stage transaction and reserve its terminal receipt slot.
            for (idx, &edit) in edits_slice.iter().enumerate() {
                out.push(ScheduledParameterEdit {
                    sample_offset: tx.sample_offset,
                    origin: EditOrigin::LiveTransaction,
                    sequence: tx.sequence,
                    edit_index: idx as u32,
                    edit,
                });
                summary.applied_edits += 1;
            }
            ret_payload(tx.payload);
            self.pending_staged_receipts += 1;
            self.inner
                .last_applied_sequence
                .store(tx.sequence, Ordering::Release);
            summary.applied_transactions += 1;
        }

        // Advance block epoch so any timed edits remaining deferred in the queue
        // are recognized as expired on subsequent blocks.
        self.inner.block_epoch.fetch_add(1, Ordering::Release);
        summary
    }

    /// Audio-thread helper: apply an atomic batch and emit its single terminal
    /// receipt (`Applied` on commit, or the failure `TransactionOutcome`),
    /// releasing its reserved receipt slot.
    ///
    /// Unknown or already-committed sequences fail closed (`TransactionOutcome::Invalid`)
    /// before mutating any DSP parameter.
    pub fn apply_atomic_batch_with_receipt(
        &mut self,
        plan: &mut ExecutionPlan,
        sequence: u64,
        edits: &[ParameterEdit],
        rollback: &mut Vec<(NodeId, u32, f32)>,
    ) -> TransactionOutcome {
        if self.find_staged_sequence(sequence).is_none() {
            return TransactionOutcome::Invalid;
        }
        let outcome = match ParameterTransactionRing::apply_atomic_batch(plan, edits, rollback) {
            Ok(()) => TransactionOutcome::Applied,
            Err(err) => err,
        };
        let recorded = self.record_commit_outcome(sequence, outcome);
        debug_assert!(recorded, "validated staged sequence must record receipt");
        outcome
    }
}

/// Bounded lock-free SPSC parameter transaction ring owning both endpoints.
///
/// `Send`, `!Sync`, and `!Clone`: for cross-thread control/audio ownership,
/// call [`Self::split`] to obtain the dedicated [`TransactionProducer`] and
/// [`TransactionConsumer`] endpoints. Single-owner callers (tests, offline
/// drivers) may call the `&mut self` delegating methods directly.
///
/// ```compile_fail
/// use manifold_native::parameter_transactions::ParameterTransactionRing;
/// fn assert_sync<T: Sync>() {}
/// assert_sync::<ParameterTransactionRing>();
/// ```
///
/// ```compile_fail
/// use manifold_native::parameter_transactions::ParameterTransactionRing;
/// fn assert_clone<T: Clone>() {}
/// assert_clone::<ParameterTransactionRing>();
/// ```
pub struct ParameterTransactionRing {
    producer: TransactionProducer,
    consumer: TransactionConsumer,
}

impl Default for ParameterTransactionRing {
    fn default() -> Self {
        Self::new(DEFAULT_TRANSACTION_CAPACITY)
    }
}

impl ParameterTransactionRing {
    pub fn new(capacity: usize) -> Self {
        Self::with_limits(capacity, DEFAULT_MAX_ENTRIES)
    }

    pub fn with_limits(capacity: usize, max_entries: usize) -> Self {
        Self::with_limits_and_drain(capacity, max_entries, DEFAULT_MAX_DRAIN_PER_BLOCK)
    }

    pub fn with_limits_and_drain(
        capacity: usize,
        max_entries: usize,
        max_drain_per_block: usize,
    ) -> Self {
        let inner = Arc::new(RingInner::new(capacity, max_entries, max_drain_per_block));
        let producer = TransactionProducer {
            inner: Arc::clone(&inner),
            _not_sync: PhantomData,
        };
        let consumer = TransactionConsumer {
            inner,
            pending_staged_receipts: 0,
            _not_sync: PhantomData,
        };
        Self { producer, consumer }
    }

    /// Split into exclusive, non-`Sync`, non-`Clone` control-thread producer
    /// and audio-thread consumer endpoints.
    pub fn split(self) -> (TransactionProducer, TransactionConsumer) {
        (self.producer, self.consumer)
    }

    pub fn capacity(&self) -> usize {
        self.producer.capacity()
    }

    pub fn max_entries(&self) -> usize {
        self.producer.max_entries()
    }

    pub fn set_retirement_stalled(&mut self, stalled: bool) {
        self.producer.set_retirement_stalled(stalled);
    }

    pub fn reclaim_retired(&mut self) -> usize {
        self.producer.reclaim_retired()
    }

    pub fn cancel(&mut self, sequence: u64) -> bool {
        self.producer.cancel(sequence)
    }

    pub fn pop_receipt(&mut self) -> Option<TransactionReceipt> {
        self.producer.pop_receipt()
    }

    pub fn record_commit_outcome(&mut self, sequence: u64, outcome: TransactionOutcome) -> bool {
        self.consumer.record_commit_outcome(sequence, outcome)
    }

    pub fn submit_single(
        &mut self,
        plan_generation: u64,
        sample_offset: u32,
        edit: ParameterEdit,
    ) -> Result<u64, SubmitError> {
        self.producer
            .submit_single(plan_generation, sample_offset, edit)
    }

    pub fn submit_batch(
        &mut self,
        plan_generation: u64,
        sample_offset: u32,
        edits: &[ParameterEdit],
    ) -> Result<u64, SubmitError> {
        self.producer
            .submit_batch(plan_generation, sample_offset, edits)
    }

    pub fn submit_with_sequence(
        &mut self,
        plan_generation: u64,
        sequence: u64,
        sample_offset: u32,
        edits: &[ParameterEdit],
    ) -> Result<(), SubmitError> {
        self.producer
            .submit_with_sequence(plan_generation, sequence, sample_offset, edits)
    }

    pub fn stats(&mut self) -> TransactionStats {
        self.producer.stats()
    }

    pub fn drain_for_block(
        &mut self,
        current_plan_generation: u64,
        block_frames: usize,
        out: &mut Vec<ScheduledParameterEdit>,
    ) -> DrainSummary {
        self.consumer
            .drain_for_block(current_plan_generation, block_frames, out)
    }

    /// Audio-thread helper: apply an atomic slice of edits belonging to one
    /// transaction against `plan` using a preallocated `rollback` scratch slice.
    /// If any edit fails (`set_parameter == false`), all earlier edits in the
    /// batch are rolled back in reverse order so `partial_commits == 0`.
    pub fn apply_atomic_batch(
        plan: &mut ExecutionPlan,
        edits: &[ParameterEdit],
        rollback: &mut Vec<(NodeId, u32, f32)>,
    ) -> Result<(), TransactionOutcome> {
        rollback.clear();
        let multi_edit = edits.len() > 1;
        for &edit in edits {
            if !edit.value.is_finite() {
                return Err(TransactionOutcome::Invalid);
            }
            let Some(prev) = plan.parameter_target(edit.node, edit.param_id) else {
                return Err(TransactionOutcome::Invalid);
            };
            if !plan.validate_parameter_for_batch(edit.node, edit.param_id, edit.value, multi_edit)
            {
                return Err(TransactionOutcome::Rejected);
            }
            if rollback.len() == rollback.capacity() {
                return Err(TransactionOutcome::Capacity);
            }
            rollback.push((edit.node, edit.param_id, prev));
        }
        for (applied_count, &edit) in edits.iter().enumerate() {
            if !plan.set_parameter(edit.node, edit.param_id, edit.value) {
                for &(node, param_id, prev) in rollback[..applied_count].iter().rev() {
                    let _ = plan.set_parameter(node, param_id, prev);
                }
                rollback.clear();
                return Err(TransactionOutcome::Rejected);
            }
        }
        rollback.clear();
        Ok(())
    }

    /// Audio-thread helper: apply an atomic batch and emit its single terminal
    /// receipt (`Applied` on commit, or the failure `TransactionOutcome`).
    pub fn apply_atomic_batch_with_receipt(
        &mut self,
        plan: &mut ExecutionPlan,
        sequence: u64,
        edits: &[ParameterEdit],
        rollback: &mut Vec<(NodeId, u32, f32)>,
    ) -> TransactionOutcome {
        self.consumer
            .apply_atomic_batch_with_receipt(plan, sequence, edits, rollback)
    }

    /// Audio-thread helper: sort a preallocated scratch buffer containing
    /// merged timeline automation and live transactions without allocation.
    pub fn sort_scheduled(edits: &mut [ScheduledParameterEdit]) {
        edits.sort_unstable_by_key(ScheduledParameterEdit::sort_key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(node: NodeId, value: f32) -> ParameterEdit {
        ParameterEdit {
            node,
            param_id: 0,
            value,
        }
    }

    #[test]
    fn endpoints_are_send_and_split_transfers_cleanly() {
        fn assert_send<T: Send>() {}
        assert_send::<ParameterTransactionRing>();
        assert_send::<TransactionProducer>();
        assert_send::<TransactionConsumer>();

        let (mut prod, mut cons) = ParameterTransactionRing::new(4).split();
        let seq = prod.submit_single(1, 0, edit(1, 0.5)).unwrap();
        let mut scratch = Vec::with_capacity(8);
        let summary = cons.drain_for_block(1, 64, &mut scratch);
        assert_eq!(summary.applied_transactions, 1);
        assert!(cons.record_commit_outcome(seq, TransactionOutcome::Applied));
        assert_eq!(
            prod.pop_receipt(),
            Some(TransactionReceipt {
                sequence: seq,
                outcome: TransactionOutcome::Applied,
            })
        );
    }

    #[test]
    fn rejects_stale_generation_duplicate_sequence_and_past_end_offset() {
        let mut ring = ParameterTransactionRing::new(8);
        ring.submit_with_sequence(1, 1, 0, &[edit(10, 99.0)])
            .unwrap();
        ring.submit_with_sequence(2, 2, 63, &[edit(1, 0.5)])
            .unwrap();
        ring.submit_with_sequence(2, 3, 64, &[edit(1, 0.75)])
            .unwrap();

        let mut scratch = Vec::with_capacity(64);
        let summary = ring.drain_for_block(2, 64, &mut scratch);
        assert_eq!(summary.rejected_stale, 1);
        assert_eq!(summary.rejected_invalid, 1);
        assert_eq!(summary.applied_transactions, 1);
        assert_eq!(scratch.len(), 1);
        assert_eq!(scratch[0].sample_offset, 63);
        assert!(ring.record_commit_outcome(2, TransactionOutcome::Applied));
        // Drain prior receipts before testing audio-side stale rejection on reuse.
        while ring.pop_receipt().is_some() {}

        // Submitting an already-applied sequence on the next block is rejected as Stale.
        ring.submit_with_sequence(2, 2, 0, &[edit(1, 1.0)]).unwrap();
        scratch.clear();
        let summary2 = ring.drain_for_block(2, 64, &mut scratch);
        assert_eq!(summary2.rejected_stale, 1);
        assert_eq!(summary2.applied_transactions, 0);
    }

    #[test]
    fn cancel_backpressure_and_overflow_behave_deterministically() {
        let mut ring = ParameterTransactionRing::with_limits(1, 2);
        ring.submit_with_sequence(41, 1, 0, &[edit(1, 0.5)])
            .unwrap();
        assert_eq!(
            ring.submit_with_sequence(41, 2, 0, &[edit(1, 1.0)]),
            Err(SubmitError::QueueFull)
        );
        ring.set_retirement_stalled(true);
        let mut scratch = Vec::with_capacity(32);
        let s1 = ring.drain_for_block(41, 64, &mut scratch);
        assert_eq!(s1.applied_transactions, 0);
        assert_eq!(s1.deferred_for_capacity, 1);
        assert!(ring.cancel(1));
        assert!(!ring.cancel(1), "duplicate cancel must return false");
        ring.set_retirement_stalled(false);
        let s2 = ring.drain_for_block(41, 64, &mut scratch);
        assert_eq!(s2.cancelled, 1);
        assert_eq!(s2.applied_transactions, 0);
    }

    #[test]
    fn reserves_receipts_for_staged_work_with_paused_reader() {
        // new(2) -> receipts capacity = max(2 * 4, 16) = 16.
        let (mut prod, mut cons) = ParameterTransactionRing::new(2).split();
        let mut scratch = Vec::with_capacity(16);

        // Fill 15 of 16 receipt slots with prior terminal outcomes while reader is paused.
        for i in 1..=15u64 {
            prod.submit_with_sequence(1, i, 0, &[edit(1, 0.5)]).unwrap();
            scratch.clear();
            let s = cons.drain_for_block(1, 64, &mut scratch);
            assert_eq!(s.applied_transactions, 1);
            assert!(cons.record_commit_outcome(i, TransactionOutcome::Applied));
        }

        // Submit two valid single edits against 1 remaining receipt slot.
        prod.submit_with_sequence(1, 16, 0, &[edit(1, 0.25)])
            .unwrap();
        prod.submit_with_sequence(1, 17, 0, &[edit(1, 0.75)])
            .unwrap();
        scratch.clear();
        let s = cons.drain_for_block(1, 64, &mut scratch);
        assert_eq!(
            s.applied_transactions, 1,
            "only one edit may stage against one free receipt slot"
        );
        assert_eq!(s.deferred_for_capacity, 1);
        assert_eq!(cons.pending_staged_receipts(), 1);
        assert!(cons.record_commit_outcome(16, TransactionOutcome::Applied));
        assert_eq!(cons.pending_staged_receipts(), 0);

        // Drain all 16 receipts and confirm zero drops.
        let mut got = Vec::new();
        while let Some(r) = prod.pop_receipt() {
            got.push(r);
        }
        assert_eq!(got.len(), 16);
        assert_eq!(got.last().unwrap().sequence, 16);

        // Now seq 17 can stage and commit cleanly.
        scratch.clear();
        let s2 = cons.drain_for_block(1, 64, &mut scratch);
        assert_eq!(s2.applied_transactions, 1);
        assert!(cons.record_commit_outcome(17, TransactionOutcome::Applied));
        assert_eq!(
            prod.pop_receipt(),
            Some(TransactionReceipt {
                sequence: 17,
                outcome: TransactionOutcome::Applied,
            })
        );
    }

    #[test]
    fn immediate_rejection_cannot_steal_staged_receipt_slot() {
        let (mut prod, mut cons) = ParameterTransactionRing::new(2).split();
        let mut scratch = Vec::with_capacity(16);

        // Leave 1 of 16 receipt slots free.
        for i in 1..=15u64 {
            prod.submit_with_sequence(1, i, 0, &[edit(1, 0.5)]).unwrap();
            scratch.clear();
            let _ = cons.drain_for_block(1, 64, &mut scratch);
            assert!(cons.record_commit_outcome(i, TransactionOutcome::Applied));
        }

        // Valid edit followed by immediate NaN rejection against 1 free slot.
        prod.submit_with_sequence(1, 16, 0, &[edit(1, 0.5)])
            .unwrap();
        prod.submit_with_sequence(1, 17, 0, &[edit(1, f32::NAN)])
            .unwrap();
        scratch.clear();
        let s = cons.drain_for_block(1, 64, &mut scratch);
        assert_eq!(s.applied_transactions, 1);
        assert_eq!(
            s.rejected_invalid, 0,
            "rejection must not steal staged slot"
        );
        assert_eq!(s.deferred_for_capacity, 1);
        assert!(cons.record_commit_outcome(16, TransactionOutcome::Applied));

        let mut got = Vec::new();
        while let Some(r) = prod.pop_receipt() {
            got.push(r);
        }
        assert_eq!(got.len(), 16);
        assert_eq!(got[15].sequence, 16);
        assert_eq!(got[15].outcome, TransactionOutcome::Applied);

        // Next block processes the deferred NaN rejection cleanly.
        scratch.clear();
        let s2 = cons.drain_for_block(1, 64, &mut scratch);
        assert_eq!(s2.rejected_invalid, 1);
        assert_eq!(
            prod.pop_receipt(),
            Some(TransactionReceipt {
                sequence: 17,
                outcome: TransactionOutcome::Invalid,
            })
        );
    }

    #[test]
    fn timed_edits_expire_across_all_deferral_causes() {
        // 1. Behind untimed edit during retirement stall.
        {
            let mut ring = ParameterTransactionRing::new(8);
            ring.set_retirement_stalled(true);
            ring.submit_with_sequence(1, 1, 0, &[edit(1, 0.5)]).unwrap();
            ring.submit_with_sequence(1, 2, 63, &[edit(1, 0.75)])
                .unwrap();
            let mut scratch = Vec::with_capacity(16);
            let s0 = ring.drain_for_block(1, 64, &mut scratch);
            assert_eq!(s0.applied_transactions, 0);
            assert_eq!(s0.deferred_for_capacity, 2);

            ring.set_retirement_stalled(false);
            let s1 = ring.drain_for_block(1, 64, &mut scratch);
            assert_eq!(s1.applied_transactions, 1);
            assert_eq!(s1.rejected_expired, 1);
            assert_eq!(scratch.len(), 1);
            assert_eq!(scratch[0].sequence, 1);
            assert!(ring.record_commit_outcome(1, TransactionOutcome::Applied));
            let r1 = ring.pop_receipt().unwrap();
            let r2 = ring.pop_receipt().unwrap();
            assert_eq!(
                r1,
                TransactionReceipt {
                    sequence: 2,
                    outcome: TransactionOutcome::Rejected,
                }
            );
            assert_eq!(
                r2,
                TransactionReceipt {
                    sequence: 1,
                    outcome: TransactionOutcome::Applied,
                }
            );
        }

        // 2. Behind max_drain_per_block cap.
        {
            let mut ring = ParameterTransactionRing::with_limits_and_drain(8, 64, 1);
            ring.submit_with_sequence(1, 1, 0, &[edit(1, 0.5)]).unwrap();
            ring.submit_with_sequence(1, 2, 10, &[edit(1, 0.75)])
                .unwrap();
            let mut scratch = Vec::with_capacity(16);
            let s0 = ring.drain_for_block(1, 64, &mut scratch);
            assert_eq!(s0.applied_transactions, 1);
            assert!(ring.record_commit_outcome(1, TransactionOutcome::Applied));
            scratch.clear();
            let s1 = ring.drain_for_block(1, 64, &mut scratch);
            assert_eq!(s1.applied_transactions, 0);
            assert_eq!(s1.rejected_expired, 1);
            let _ = ring.pop_receipt();
            assert_eq!(
                ring.pop_receipt(),
                Some(TransactionReceipt {
                    sequence: 2,
                    outcome: TransactionOutcome::Rejected,
                })
            );
        }

        // 3. Behind full receipts.
        {
            let mut ring = ParameterTransactionRing::new(2);
            let mut scratch = Vec::with_capacity(16);
            for i in 1..=16u64 {
                ring.submit_with_sequence(1, i, 0, &[edit(1, 0.5)]).unwrap();
                scratch.clear();
                let _ = ring.drain_for_block(1, 64, &mut scratch);
                assert!(ring.record_commit_outcome(i, TransactionOutcome::Applied));
            }
            ring.submit_with_sequence(1, 17, 12, &[edit(1, 0.25)])
                .unwrap();
            scratch.clear();
            let s0 = ring.drain_for_block(1, 64, &mut scratch);
            assert_eq!(s0.deferred_for_capacity, 1);
            while ring.pop_receipt().is_some() {}
            let s1 = ring.drain_for_block(1, 64, &mut scratch);
            assert_eq!(s1.applied_transactions, 0);
            assert_eq!(s1.rejected_expired, 1);
            assert_eq!(
                ring.pop_receipt(),
                Some(TransactionReceipt {
                    sequence: 17,
                    outcome: TransactionOutcome::Rejected,
                })
            );
        }

        // 4. Behind full heap retirement queue.
        {
            let mut ring = ParameterTransactionRing::with_limits(2, 64);
            let batch17: Vec<ParameterEdit> = (0..17).map(|i| edit(i, 0.5)).collect();
            let mut scratch = Vec::with_capacity(64);
            // Fill retired queue (capacity 2) while stalled so producer doesn't reclaim.
            ring.submit_with_sequence(1, 1, 0, &batch17).unwrap();
            ring.submit_with_sequence(1, 2, 0, &batch17).unwrap();
            let _ = ring.drain_for_block(1, 64, &mut scratch);
            assert!(ring.record_commit_outcome(1, TransactionOutcome::Applied));
            assert!(ring.record_commit_outcome(2, TransactionOutcome::Applied));
            // Pause reclamation and enqueue a timed heap batch.
            ring.set_retirement_stalled(true);
            ring.submit_with_sequence(1, 3, 20, &batch17).unwrap();
            scratch.clear();
            let s0 = ring.drain_for_block(1, 64, &mut scratch);
            assert_eq!(s0.applied_transactions, 0);
            assert_eq!(s0.deferred_for_capacity, 1);
            // Unstall & reclaim retired boxes; on the next block seq 3 must expire.
            ring.set_retirement_stalled(false);
            let s1 = ring.drain_for_block(1, 64, &mut scratch);
            assert_eq!(s1.applied_transactions, 0);
            assert_eq!(s1.rejected_expired, 1);
            while let Some(r) = ring.pop_receipt() {
                if r.sequence == 3 {
                    assert_eq!(r.outcome, TransactionOutcome::Rejected);
                }
            }
        }
    }

    #[test]
    fn cancel_rejects_terminal_invalid_and_unknown_and_has_single_winner() {
        let mut ring = ParameterTransactionRing::new(8);
        assert!(!ring.cancel(0));
        assert!(!ring.cancel(999));

        // Lone Invalid edit immediately transitions to terminal; cancel must return false.
        ring.submit_with_sequence(1, 1, 64, &[edit(1, 0.5)])
            .unwrap();
        let mut scratch = Vec::with_capacity(16);
        let s = ring.drain_for_block(1, 64, &mut scratch);
        assert_eq!(s.rejected_invalid, 1);
        assert_eq!(
            ring.pop_receipt(),
            Some(TransactionReceipt {
                sequence: 1,
                outcome: TransactionOutcome::Invalid,
            })
        );
        assert!(
            !ring.cancel(1),
            "cancel after lone Invalid receipt must return false"
        );

        // Concurrent cancel vs drain interleaving: every sequence has exactly
        // one winner (cancel=true <-> Cancelled, cancel=false <-> Applied).
        let (mut prod, mut cons) = ParameterTransactionRing::new(64).split();
        let total = 2000u64;
        let cancel_wins = Arc::new(AtomicU64::new(0));
        let stage_wins = Arc::new(AtomicU64::new(0));
        let cancel_wins_c = Arc::clone(&cancel_wins);
        let stage_wins_c = Arc::clone(&stage_wins);

        std::thread::scope(|scope| {
            let producer_thread = scope.spawn(move || {
                let mut cancelled_seqs = Vec::new();
                let mut not_cancelled_seqs = Vec::new();
                let mut receipts = Vec::new();
                for seq in 1..=total {
                    loop {
                        while let Some(r) = prod.pop_receipt() {
                            receipts.push(r);
                        }
                        match prod.submit_with_sequence(1, seq, 0, &[edit(1, 0.5)]) {
                            Ok(()) => break,
                            Err(SubmitError::QueueFull) => std::thread::yield_now(),
                            Err(e) => panic!("unexpected submit error: {e:?}"),
                        }
                    }
                    if prod.cancel(seq) {
                        cancel_wins.fetch_add(1, Ordering::Relaxed);
                        cancelled_seqs.push(seq);
                    } else {
                        not_cancelled_seqs.push(seq);
                    }
                }
                while receipts.len() < total as usize {
                    while let Some(r) = prod.pop_receipt() {
                        receipts.push(r);
                    }
                    std::thread::yield_now();
                }
                (cancelled_seqs, not_cancelled_seqs, receipts)
            });

            let consumer_thread = scope.spawn(move || {
                let mut scratch = Vec::with_capacity(128);
                let mut processed = 0u64;
                while processed < total {
                    scratch.clear();
                    let s = cons.drain_for_block(1, 64, &mut scratch);
                    for item in &scratch {
                        assert!(
                            cons.record_commit_outcome(item.sequence, TransactionOutcome::Applied)
                        );
                        stage_wins_c.fetch_add(1, Ordering::Relaxed);
                    }
                    processed += (s.applied_transactions + s.cancelled) as u64;
                    if s.applied_transactions == 0 && s.cancelled == 0 {
                        std::thread::yield_now();
                    }
                }
            });

            consumer_thread.join().unwrap();
            let (cancelled_seqs, not_cancelled_seqs, receipts) = producer_thread.join().unwrap();
            assert_eq!(receipts.len(), total as usize);
            assert_eq!(
                cancel_wins_c.load(Ordering::Relaxed) + stage_wins.load(Ordering::Relaxed),
                total
            );
            let map: std::collections::HashMap<u64, TransactionOutcome> = receipts
                .into_iter()
                .map(|r| (r.sequence, r.outcome))
                .collect();
            assert_eq!(map.len(), total as usize);
            for seq in cancelled_seqs {
                assert_eq!(map.get(&seq), Some(&TransactionOutcome::Cancelled));
            }
            for seq in not_cancelled_seqs {
                assert_eq!(map.get(&seq), Some(&TransactionOutcome::Applied));
            }
        });
    }

    #[test]
    fn rejects_unrepresentable_sequences_exhaustion_and_distinct_mixed_ids() {
        let mut ring = ParameterTransactionRing::new(4);
        assert_eq!(
            ring.submit_with_sequence(1, 0, 0, &[edit(1, 0.5)]),
            Err(SubmitError::InvalidSequence)
        );
        let high = (1u64 << 62) + 1;
        assert_eq!(
            ring.submit_with_sequence(1, high, 0, &[edit(1, 0.5)]),
            Err(SubmitError::InvalidSequence)
        );
        assert!(!ring.cancel(1));
        assert!(!ring.cancel(high));

        // Mixed explicit + automatic submissions produce distinct live IDs.
        ring.submit_with_sequence(1, 1, 0, &[edit(1, 0.5)]).unwrap();
        assert_eq!(
            ring.submit_with_sequence(1, 1, 0, &[edit(1, 0.25)]),
            Err(SubmitError::InvalidSequence)
        );
        let auto_id = ring.submit_single(1, 0, edit(1, 0.75)).unwrap();
        assert_ne!(auto_id, 1);
        assert_eq!(auto_id, 2);

        // Exhaustion after reaching MAX_TRANSACTION_SEQUENCE.
        let mut ring2 = ParameterTransactionRing::new(2);
        ring2
            .submit_with_sequence(1, MAX_TRANSACTION_SEQUENCE, 0, &[edit(1, 0.5)])
            .unwrap();
        assert_eq!(
            ring2.submit_single(1, 0, edit(1, 0.25)),
            Err(SubmitError::SequenceExhausted)
        );
    }

    #[test]
    fn explicit_sequence_cannot_be_reused_while_staged_or_unread_receipt() {
        let (mut producer, mut consumer) = ParameterTransactionRing::new(4).split();
        producer
            .submit_with_sequence(1, 1, 0, &[edit(1, 0.5)])
            .unwrap();

        // Still queued -> rejected.
        assert_eq!(
            producer.submit_with_sequence(1, 1, 0, &[edit(1, 0.25)]),
            Err(SubmitError::InvalidSequence)
        );

        // Staged by audio thread, before commit receipt -> still rejected.
        let mut out = Vec::with_capacity(8);
        let drained = consumer.drain_for_block(1, 64, &mut out);
        assert_eq!(drained.applied_transactions, 1);
        assert_eq!(
            producer.submit_with_sequence(1, 1, 0, &[edit(1, 0.25)]),
            Err(SubmitError::InvalidSequence)
        );

        // Committed, receipt unread in receipt ring -> still rejected so no
        // subsequent Stale/Cancelled receipt can alias the unread Applied receipt.
        assert!(consumer.record_commit_outcome(1, TransactionOutcome::Applied));
        assert_eq!(
            producer.submit_with_sequence(1, 1, 0, &[edit(1, 0.25)]),
            Err(SubmitError::InvalidSequence)
        );

        // Once the producer consumes the terminal receipt, reuse boundary clears;
        // if the caller explicitly resubmits seq 1 on the same generation, the
        // audio thread cleanly rejects it as Stale without aliasing any prior receipt.
        assert_eq!(
            producer.pop_receipt(),
            Some(TransactionReceipt {
                sequence: 1,
                outcome: TransactionOutcome::Applied,
            })
        );
        producer
            .submit_with_sequence(1, 1, 0, &[edit(1, 0.25)])
            .unwrap();
        out.clear();
        let d2 = consumer.drain_for_block(1, 64, &mut out);
        assert_eq!(d2.rejected_stale, 1);
        assert_eq!(
            producer.pop_receipt(),
            Some(TransactionReceipt {
                sequence: 1,
                outcome: TransactionOutcome::Stale,
            })
        );
    }

    #[test]
    fn explicit_sequence_rejected_deterministically_between_claim_and_staged_mark() {
        use std::sync::{Arc, Barrier};

        let (mut producer, mut consumer) = ParameterTransactionRing::new(4).split();
        let entered_claim_window = Arc::new(Barrier::new(2));
        let release_claim_window = Arc::new(Barrier::new(2));
        {
            let entered = Arc::clone(&entered_claim_window);
            let release = Arc::clone(&release_claim_window);
            *consumer.inner.test_after_claim_hook.lock().unwrap() = Some(Box::new(move |seq| {
                if seq == 1 {
                    entered.wait();
                    release.wait();
                }
            }));
        }

        // Submit explicit ID 1 (with 3 spare queue slots available).
        producer
            .submit_with_sequence(1, 1, 0, &[edit(1, 0.5)])
            .unwrap();

        std::thread::scope(|scope| {
            let audio_handle = scope.spawn(move || {
                let mut out = Vec::with_capacity(8);
                let drained = consumer.drain_for_block(1, 64, &mut out);
                assert_eq!(drained.applied_transactions, 1);
                (consumer, out)
            });

            // Wait until consumer has CAS'd slot to STATE_CLAIMED, BEFORE mark_staged_sequence.
            entered_claim_window.wait();
            let duplicate_during_claim = producer.submit_with_sequence(1, 1, 0, &[edit(1, 0.25)]);
            release_claim_window.wait();

            let (mut consumer, _out) = audio_handle.join().unwrap();
            assert_eq!(
                duplicate_during_claim,
                Err(SubmitError::InvalidSequence),
                "duplicate explicit ID must be rejected during CLAIMED-before-staged window"
            );

            // Still rejected while staged (before commit receipt).
            assert_eq!(
                producer.submit_with_sequence(1, 1, 0, &[edit(1, 0.25)]),
                Err(SubmitError::InvalidSequence),
                "duplicate explicit ID must be rejected while staged"
            );

            // Commit receipt emitted, still unread -> still rejected.
            assert!(consumer.record_commit_outcome(1, TransactionOutcome::Applied));
            assert_eq!(
                producer.submit_with_sequence(1, 1, 0, &[edit(1, 0.25)]),
                Err(SubmitError::InvalidSequence),
                "duplicate explicit ID must be rejected while receipt is unread"
            );

            // Released only after producer pops the terminal receipt.
            assert_eq!(
                producer.pop_receipt(),
                Some(TransactionReceipt {
                    sequence: 1,
                    outcome: TransactionOutcome::Applied,
                })
            );
            assert!(
                producer
                    .submit_with_sequence(1, 1, 0, &[edit(1, 0.25)])
                    .is_ok(),
                "reuse boundary clears only after pop_receipt"
            );
        });
    }

    #[test]
    fn heap_batch_is_all_or_nothing_single_edit_fits_last_slot_and_drain_is_bounded() {
        let mut ring = ParameterTransactionRing::with_limits_and_drain(8, 64, 4);
        let batch17: Vec<ParameterEdit> = (0..17).map(|i| edit(i, 0.5)).collect();
        ring.submit_with_sequence(1, 1, 63, &batch17).unwrap();
        let mut out16 = Vec::with_capacity(16);
        let s = ring.drain_for_block(1, 64, &mut out16);
        assert_eq!(s.applied_transactions, 0);
        assert_eq!(s.rejected_invalid, 1);
        assert!(out16.is_empty());

        let mut out1 = Vec::with_capacity(1);
        ring.submit_with_sequence(1, 2, 0, &[edit(1, 0.25)])
            .unwrap();
        let s1 = ring.drain_for_block(1, 64, &mut out1);
        assert_eq!(s1.applied_transactions, 1);
        assert_eq!(out1.len(), 1);
        assert!(ring.record_commit_outcome(2, TransactionOutcome::Applied));

        for seq in 3..=10 {
            ring.submit_with_sequence(99, seq, 0, &[edit(1, 0.1)])
                .unwrap();
        }
        let mut out_flood = Vec::with_capacity(64);
        let sf = ring.drain_for_block(1, 64, &mut out_flood);
        assert_eq!(sf.rejected_stale, 4);
        assert_eq!(sf.deferred_for_capacity, 4);
    }

    #[test]
    fn unknown_and_duplicate_commit_outcomes_do_not_corrupt_reservations_or_receipts() {
        let mut ring = ParameterTransactionRing::new(4);
        // Unknown sequence before anything is staged must be ignored without touching counters/receipts.
        assert!(!ring.record_commit_outcome(999, TransactionOutcome::Applied));
        assert_eq!(ring.pop_receipt(), None);

        ring.submit_with_sequence(1, 7, 0, &[edit(1, 0.5)]).unwrap();
        let mut out = Vec::with_capacity(4);
        let summary = ring.drain_for_block(1, 64, &mut out);
        assert_eq!(summary.applied_transactions, 1);

        // Wrong sequence while seq 7 is staged must fail without touching seq 7.
        assert!(!ring.record_commit_outcome(8, TransactionOutcome::Applied));
        assert_eq!(ring.pop_receipt(), None);

        // First real commit succeeds once; duplicate commit fails cleanly.
        assert!(ring.record_commit_outcome(7, TransactionOutcome::Applied));
        assert!(!ring.record_commit_outcome(7, TransactionOutcome::Rejected));
        assert_eq!(
            ring.pop_receipt(),
            Some(TransactionReceipt {
                sequence: 7,
                outcome: TransactionOutcome::Applied,
            })
        );
        assert_eq!(ring.pop_receipt(), None);

        // apply_atomic_batch_with_receipt must refuse unknown/duplicate sequences BEFORE mutating DSP.
        let graph = manifold_core::graph::GraphDescription {
            nodes: vec![
                manifold_core::graph::NodeSpec {
                    id: 1,
                    kind: manifold_core::graph::NodeKind::InputRaw,
                },
                manifold_core::graph::NodeSpec {
                    id: 2,
                    kind: manifold_core::graph::NodeKind::Gain { gain: 0.25 },
                },
                manifold_core::graph::NodeSpec {
                    id: 3,
                    kind: manifold_core::graph::NodeKind::Output,
                },
            ],
            connections: vec![
                manifold_core::graph::Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                manifold_core::graph::Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
            ],
        };
        let mut plan = graph.compile(48_000.0, 64).unwrap();
        let mut rollback = Vec::with_capacity(4);
        assert_eq!(
            ring.apply_atomic_batch_with_receipt(&mut plan, 999, &[edit(2, 0.9)], &mut rollback),
            TransactionOutcome::Invalid
        );
        assert_eq!(
            ring.apply_atomic_batch_with_receipt(&mut plan, 7, &[edit(2, 0.9)], &mut rollback),
            TransactionOutcome::Invalid
        );
        assert_eq!(
            plan.parameter_target(2, 0),
            Some(0.25),
            "unknown/duplicate apply_atomic_batch_with_receipt must not mutate DSP"
        );
        assert_eq!(ring.pop_receipt(), None);
    }

    #[test]
    fn atomic_multi_edit_batch_rejects_before_irreversible_dsp_or_midi_side_effects() {
        use manifold_core::custom_node::{
            CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
            CustomPortSpec, CustomProcessCtx, NodeCapabilities, NodeRegistry,
        };
        use manifold_core::events::EventKind;
        use manifold_core::graph::{Connection, GraphDescription, GraphError, NodeKind, NodeSpec};
        use std::sync::Arc;

        // Node A: fires an irreversible audio burst when param 0 is set to > 0.5 (like PluckedString trigger).
        struct BurstTriggerNode {
            trigger: f32,
            burst_remaining: usize,
        }
        impl CustomNode for BurstTriggerNode {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let f = ctx.frames();
                if let Some([ol, or]) = ctx.output_audio(0) {
                    for i in 0..f {
                        let s = if self.burst_remaining > 0 {
                            self.burst_remaining -= 1;
                            0.8
                        } else {
                            0.0
                        };
                        ol[i] = s;
                        or[i] = s;
                    }
                }
            }
            fn set_parameter(&mut self, id: u32, value: f32) -> bool {
                if id != 0 || !value.is_finite() {
                    return false;
                }
                self.trigger = value;
                if value > 0.5 {
                    self.burst_remaining = 64;
                }
                true
            }
            fn parameter_target(&self, id: u32) -> Option<f32> {
                (id == 0).then_some(self.trigger)
            }
        }
        struct BurstFactory(CustomNodeSpec);
        impl CustomNodeFactory for BurstFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn capabilities(&self) -> NodeCapabilities {
                NodeCapabilities {
                    supports_atomic_parameter_commit: true,
                    ..NodeCapabilities::NONE
                }
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(BurstTriggerNode {
                    trigger: 0.0,
                    burst_remaining: 0,
                }))
            }
        }

        // Node B: does NOT declare supports_atomic_parameter_commit and refuses set_parameter for > 0.5
        // while relying on default validate_parameter() == true.
        struct RefusingSetterNode(f32);
        impl CustomNode for RefusingSetterNode {
            fn process(&mut self, _: &mut CustomProcessCtx<'_>) {}
            fn set_parameter(&mut self, id: u32, value: f32) -> bool {
                if id == 0 && value <= 0.5 {
                    self.0 = value;
                    true
                } else {
                    false
                }
            }
            fn parameter_target(&self, id: u32) -> Option<f32> {
                (id == 0).then_some(self.0)
            }
        }
        struct RefusingFactory(CustomNodeSpec);
        impl CustomNodeFactory for RefusingFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _: &CustomNodeConfig,
                _: f32,
                _: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(RefusingSetterNode(0.0)))
            }
        }

        let burst_spec = Arc::new(CustomNodeSpec {
            type_id: "test/burst-trigger".into(),
            display_name: "Burst Trigger".into(),
            version: "1.0.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(
                0, "trigger", "Trigger", 0.0, 1.0, 0.0, "",
            )],
        });
        let refusing_spec = Arc::new(CustomNodeSpec {
            type_id: "test/refusing-setter".into(),
            display_name: "Refusing Setter".into(),
            version: "1.0.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(
                0, "level", "Level", 0.0, 1.0, 0.0, "",
            )],
        });
        let mut reg = NodeRegistry::new();
        reg.register(BurstFactory((*burst_spec).clone())).unwrap();
        reg.register(RefusingFactory((*refusing_spec).clone()))
            .unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Custom {
                        spec: burst_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: refusing_spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::MidiTranspose { semitones: 0.0 },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::MidiOutput,
                },
                NodeSpec {
                    id: 6,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 7,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 6,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 6,
                    input_port: 1,
                },
                Connection {
                    from: 6,
                    output_port: 0,
                    to: 7,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
            ],
        };
        let mut plan = graph
            .compile_with_registry(48_000.0, 64, false, None, &reg)
            .unwrap();

        // Hold a note in MidiTranspose so any transpose parameter mutation would emit NoteOff+NoteOn.
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        let silence = [0.0f32; 64];
        let note_on = [manifold_core::events::TimedEvent {
            offset: 0,
            node: 3,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        }];
        plan.process_with_events([&silence, &silence], [&mut out_l, &mut out_r], &note_on)
            .unwrap();
        assert_eq!(plan.midi_output_events().len(), 1);
        // Clear the prior NoteOn output queue by rendering one empty block before the batch test.
        plan.process_with_events([&silence, &silence], [&mut out_l, &mut out_r], &[])
            .unwrap();
        assert!(plan.midi_output_events().is_empty());

        // Multi-edit batch tries to trigger BurstTriggerNode + change MidiTranspose + hit RefusingSetterNode.
        // Must reject UP FRONT before calling set_parameter on any node -> zero burst audio AND zero MIDI emitted!
        let mut rollback = Vec::with_capacity(8);
        let batch = [
            ParameterEdit {
                node: 1,
                param_id: 0,
                value: 1.0,
            },
            ParameterEdit {
                node: 4,
                param_id: 0,
                value: 7.0,
            },
            ParameterEdit {
                node: 2,
                param_id: 0,
                value: 0.9,
            },
        ];
        assert_eq!(
            ParameterTransactionRing::apply_atomic_batch(&mut plan, &batch, &mut rollback),
            Err(TransactionOutcome::Rejected)
        );
        // Inspect MIDI queue IMMEDIATELY after rejection (before process_with_events clears it!).
        assert!(
            plan.midi_output_events().is_empty(),
            "rejected batch must not emit MIDI side effects"
        );
        plan.process_with_events([&silence, &silence], [&mut out_l, &mut out_r], &[])
            .unwrap();
        assert!(
            out_l.iter().all(|&s| s == 0.0),
            "rejected batch must not trigger audio side effects"
        );
        assert_eq!(plan.parameter_target(1, 0), Some(0.0));
        assert_eq!(plan.parameter_target(4, 0), Some(0.0));

        // Exercise the exact same refusing-setter batch through NativeProcessor::set_parameter_batch.
        let mut processor = crate::NativeProcessor::from_plan(plan, 64);
        processor.host_parameters = vec![
            crate::parameters::HostParameter::new(1, 0, 0.0, 1.0, false, 0.0),
            crate::parameters::HostParameter::new(4, 0, -24.0, 24.0, false, 0.0),
            crate::parameters::HostParameter::new(2, 0, 0.0, 1.0, false, 0.0),
        ];
        processor.current_parameter_values = vec![0.0, 0.0, 0.0];
        assert!(
            !processor.set_parameter_batch(&[(1, 0, 1.0), (4, 0, 7.0), (2, 0, 0.9)]),
            "NativeProcessor::set_parameter_batch must reject unguaranteed custom node up front"
        );
        assert!(
            processor.plan.midi_output_events().is_empty(),
            "rejected NativeProcessor batch must not emit MIDI side effects"
        );
        processor
            .process(crate::AudioBlock {
                main: Some([&silence, &silence]),
                sidechain: None,
                output: [&mut out_l, &mut out_r],
                events: &[],
            })
            .unwrap();
        assert!(
            out_l.iter().all(|&s| s == 0.0),
            "rejected NativeProcessor batch must not trigger audio side effects"
        );
    }
}
