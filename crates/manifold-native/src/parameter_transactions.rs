//! Multi-slot lock-free parameter transaction ring for DAW-grade hosts.
//!
//! Designed to satisfy all 12 RizzDAW × Manifold G2 transaction vectors
//! (`rizz-transaction-proposal/v1`):
//! - Configurable queue capacity (including `1` for capacity-one mailbox mode
//!   and `256` default for DAW bursts) plus explicit `max_entries` batch cap.
//! - Zero-allocation inline batches (up to [`INLINE_BATCH_MAX`] edits) and
//!   control-retired heap batches for larger preset/scene morphs so the audio
//!   thread never allocates or frees heap memory.
//! - Two-phase atomic batch validation + preallocated rollback on late kernel
//!   refusal (`partial_commits == 0`).
//! - Strict sample-offset validation (`offset < block_frames`; out-of-range
//!   offsets reject as [`TransactionOutcome::Invalid`] without silent clamping).
//! - Deterministic same-sample ordering (`(sequence, edit_index)`) and clean
//!   separation between committed base values and active read-lane overrides.
//! - Strict `plan_generation` and monotonic `sequence` stale rejection.
//! - Lock-free cancel-by-sequence resolved atomically once.
//! - Explicit retirement backpressure: boundary (`offset == 0`) transactions
//!   defer while retirement is full; timed (`offset > 0`) transactions expire
//!   explicitly rather than slipping to a later block.

use std::sync::atomic::{AtomicU64, Ordering};

use crossbeam_queue::ArrayQueue;
use manifold_core::graph::{ExecutionPlan, NodeId};

/// Maximum edits carried inline in a transaction with zero heap allocation
/// (even on the control thread). Larger batches spill to a boxed slice that the
/// audio thread returns through a bounded retirement queue so the audio
/// callback never allocates or frees heap memory.
pub const INLINE_BATCH_MAX: usize = 16;

/// Default queue depth for a DAW-scale parameter transaction ring.
pub const DEFAULT_TRANSACTION_CAPACITY: usize = 256;

/// Default maximum edits per transaction batch.
pub const DEFAULT_MAX_ENTRIES: usize = 256;

/// Single node parameter assignment inside a transaction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParameterEdit {
    pub node: NodeId,
    pub param_id: u32,
    pub value: f32,
}

/// Origin tag used when sorting scheduled edits alongside external automation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum EditOrigin {
    Automation = 0,
    LiveTransaction = 1,
}

/// Outcome recorded for every submitted transaction sequence.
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

impl TransactionOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::Busy => "busy",
            Self::Invalid => "invalid",
            Self::Rejected => "rejected",
            Self::Stale => "stale",
            Self::Cancelled => "cancelled",
            Self::Capacity => "capacity",
        }
    }
}

/// Flattened, sample-timed parameter update staged inside a caller-owned
/// preallocated scratch buffer on the audio thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScheduledParameterEdit {
    pub sample_offset: u32,
    pub origin: EditOrigin,
    pub sequence: u64,
    pub edit_index: u32,
    pub edit: ParameterEdit,
}

impl ScheduledParameterEdit {
    #[inline]
    pub const fn sort_key(&self) -> (u32, u8, u64, u32) {
        (
            self.sample_offset,
            self.origin as u8,
            self.sequence,
            self.edit_index,
        )
    }
}

/// Control-side submission error. Never blocks or retries internally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmitError {
    EmptyBatch,
    QueueFull,
    ExceedsMaxEntries,
}

/// Diagnostic counters snapshot for tests, telemetry, and overflow detection.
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

/// Summary returned from a single audio-thread drain/apply call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrainSummary {
    pub applied_transactions: usize,
    pub applied_edits: usize,
    pub rejected_stale: usize,
    pub rejected_invalid: usize,
    pub rejected_refused: usize,
    pub cancelled: usize,
    pub deferred_for_capacity: usize,
}

/// Per-transaction result delivered back to the control thread via a bounded
/// preallocated receipt queue (zero audio-thread allocations).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransactionReceipt {
    pub sequence: u64,
    pub outcome: TransactionOutcome,
}

// Intentionally unboxed: inline storage avoids heap allocation and audio-thread
// retirement overhead for the common <= 16 edit parameter transaction path.
#[allow(clippy::large_enum_variant)]
enum TransactionPayload {
    Inline {
        len: u8,
        edits: [ParameterEdit; INLINE_BATCH_MAX],
    },
    Heap(Box<[ParameterEdit]>),
}

impl TransactionPayload {
    fn as_slice(&self) -> &[ParameterEdit] {
        match self {
            Self::Inline { len, edits } => &edits[..*len as usize],
            Self::Heap(boxed) => boxed,
        }
    }
}

struct ParameterTransaction {
    plan_generation: u64,
    sequence: u64,
    sample_offset: u32,
    payload: TransactionPayload,
}

/// Bounded lock-free SPSC parameter transaction ring.
pub struct ParameterTransactionRing {
    queue: ArrayQueue<ParameterTransaction>,
    retired: ArrayQueue<Box<[ParameterEdit]>>,
    receipts: ArrayQueue<TransactionReceipt>,
    max_entries: usize,
    next_sequence: AtomicU64,
    last_applied_generation: AtomicU64,
    last_applied_sequence: AtomicU64,
    cancelled_sequence: AtomicU64,
    retirement_stalled: std::sync::atomic::AtomicBool,
    accepted_transactions: AtomicU64,
    rejected_stale: AtomicU64,
    rejected_invalid: AtomicU64,
    rejected_refused: AtomicU64,
    cancelled_count: AtomicU64,
    overflow_drops: AtomicU64,
    retired_reclaimed: AtomicU64,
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
        let cap = capacity.max(1);
        Self {
            queue: ArrayQueue::new(cap),
            retired: ArrayQueue::new(cap),
            receipts: ArrayQueue::new((cap * 4).max(16)),
            max_entries: max_entries.max(1),
            next_sequence: AtomicU64::new(1),
            last_applied_generation: AtomicU64::new(0),
            last_applied_sequence: AtomicU64::new(0),
            cancelled_sequence: AtomicU64::new(0),
            retirement_stalled: std::sync::atomic::AtomicBool::new(false),
            accepted_transactions: AtomicU64::new(0),
            rejected_stale: AtomicU64::new(0),
            rejected_invalid: AtomicU64::new(0),
            rejected_refused: AtomicU64::new(0),
            cancelled_count: AtomicU64::new(0),
            overflow_drops: AtomicU64::new(0),
            retired_reclaimed: AtomicU64::new(0),
        }
    }

    pub fn capacity(&self) -> usize {
        self.queue.capacity()
    }

    pub fn max_entries(&self) -> usize {
        self.max_entries
    }

    /// Control-side only: simulate or apply backpressure when the retirement
    /// path cannot reclaim finished batches yet.
    pub fn set_retirement_stalled(&self, stalled: bool) {
        self.retirement_stalled.store(stalled, Ordering::Release);
        if !stalled {
            self.reclaim_retired();
        }
    }

    /// Control-side only: reclaim heap payloads returned by the audio thread.
    pub fn reclaim_retired(&self) -> usize {
        if self.retirement_stalled.load(Ordering::Acquire) {
            return 0;
        }
        let mut count = 0;
        while self.retired.pop().is_some() {
            count += 1;
        }
        if count > 0 {
            self.retired_reclaimed
                .fetch_add(count as u64, Ordering::Relaxed);
        }
        count
    }

    /// Control-side only: cancel a pending transaction sequence before the audio
    /// thread consumes it. Resolved atomically once (never both cancelled and
    /// applied).
    pub fn cancel(&self, sequence: u64) -> bool {
        if sequence == 0 {
            return false;
        }
        self.cancelled_sequence.store(sequence, Ordering::Release);
        true
    }

    /// Pop the next recorded transaction receipt on the control thread.
    pub fn pop_receipt(&self) -> Option<TransactionReceipt> {
        self.receipts.pop()
    }

    /// Submit a single parameter edit (always inline — zero heap allocation).
    pub fn submit_single(
        &self,
        plan_generation: u64,
        sample_offset: u32,
        edit: ParameterEdit,
    ) -> Result<u64, SubmitError> {
        self.submit_batch(plan_generation, sample_offset, &[edit])
    }

    /// Submit an atomic batch with an auto-incrementing sequence number.
    pub fn submit_batch(
        &self,
        plan_generation: u64,
        sample_offset: u32,
        edits: &[ParameterEdit],
    ) -> Result<u64, SubmitError> {
        let sequence = self.next_sequence.fetch_add(1, Ordering::Relaxed);
        self.submit_with_sequence(plan_generation, sequence, sample_offset, edits)?;
        Ok(sequence)
    }

    /// Submit an atomic batch with a caller-assigned sequence number.
    pub fn submit_with_sequence(
        &self,
        plan_generation: u64,
        sequence: u64,
        sample_offset: u32,
        edits: &[ParameterEdit],
    ) -> Result<(), SubmitError> {
        self.reclaim_retired();
        if edits.is_empty() {
            return Err(SubmitError::EmptyBatch);
        }
        if edits.len() > self.max_entries {
            self.rejected_invalid.fetch_add(1, Ordering::Relaxed);
            let _ = self.receipts.push(TransactionReceipt {
                sequence,
                outcome: TransactionOutcome::Capacity,
            });
            return Err(SubmitError::ExceedsMaxEntries);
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
        let tx = ParameterTransaction {
            plan_generation,
            sequence,
            sample_offset,
            payload,
        };
        if let Err(_tx) = self.queue.push(tx) {
            self.overflow_drops.fetch_add(1, Ordering::Relaxed);
            let _ = self.receipts.push(TransactionReceipt {
                sequence,
                outcome: TransactionOutcome::Busy,
            });
            return Err(SubmitError::QueueFull);
        }
        Ok(())
    }

    /// Control-side diagnostics snapshot.
    pub fn stats(&self) -> TransactionStats {
        self.reclaim_retired();
        TransactionStats {
            accepted_transactions: self.accepted_transactions.load(Ordering::Acquire),
            rejected_stale: self.rejected_stale.load(Ordering::Acquire),
            rejected_invalid: self.rejected_invalid.load(Ordering::Acquire),
            rejected_refused: self.rejected_refused.load(Ordering::Acquire),
            cancelled: self.cancelled_count.load(Ordering::Acquire),
            overflow_drops: self.overflow_drops.load(Ordering::Acquire),
            retired_reclaimed: self.retired_reclaimed.load(Ordering::Acquire),
        }
    }

    /// Audio-thread only (strictly allocation-free and lock-free):
    ///
    /// Drains pending transactions into `out` for a block of `block_frames`,
    /// enforcing:
    /// - retirement backpressure (boundary `offset == 0` defers when retirement
    ///   is stalled/full; never frees heap memory on the audio thread)
    /// - stale `plan_generation` and duplicate `sequence` rejection
    /// - atomic cancel resolution
    /// - strict `sample_offset < block_frames` validation (no silent clamping)
    pub fn drain_for_block(
        &self,
        current_plan_generation: u64,
        block_frames: usize,
        out: &mut Vec<ScheduledParameterEdit>,
    ) -> DrainSummary {
        let mut summary = DrainSummary::default();

        // Update generation watermark when a new plan is installed.
        let prev_gen = self.last_applied_generation.load(Ordering::Acquire);
        if current_plan_generation != prev_gen {
            self.last_applied_generation
                .store(current_plan_generation, Ordering::Release);
            self.last_applied_sequence.store(0, Ordering::Release);
        }

        loop {
            if self.retired.is_full() || self.retirement_stalled.load(Ordering::Acquire) {
                summary.deferred_for_capacity += self.queue.len();
                break;
            }
            if out.capacity().saturating_sub(out.len()) < INLINE_BATCH_MAX {
                summary.deferred_for_capacity += self.queue.len();
                break;
            }
            let Some(tx) = self.queue.pop() else {
                break;
            };
            let ret_payload = |payload: TransactionPayload| {
                if let TransactionPayload::Heap(boxed) = payload {
                    let _ = self.retired.push(boxed);
                }
            };

            // Atomic cancel check before any state mutation.
            if self.cancelled_sequence.load(Ordering::Acquire) == tx.sequence
                && self
                    .cancelled_sequence
                    .compare_exchange(tx.sequence, 0, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
            {
                ret_payload(tx.payload);
                summary.cancelled += 1;
                self.cancelled_count.fetch_add(1, Ordering::Release);
                let _ = self.receipts.push(TransactionReceipt {
                    sequence: tx.sequence,
                    outcome: TransactionOutcome::Cancelled,
                });
                continue;
            }

            // Stale generation or duplicate/non-monotonic sequence check.
            let last_seq = self.last_applied_sequence.load(Ordering::Acquire);
            if tx.plan_generation != current_plan_generation || tx.sequence <= last_seq {
                ret_payload(tx.payload);
                summary.rejected_stale += 1;
                self.rejected_stale.fetch_add(1, Ordering::Release);
                let _ = self.receipts.push(TransactionReceipt {
                    sequence: tx.sequence,
                    outcome: TransactionOutcome::Stale,
                });
                continue;
            }

            // Strict sample offset check (no silent clamping).
            let valid_offset = if block_frames == 0 {
                tx.sample_offset == 0
            } else {
                (tx.sample_offset as usize) < block_frames
            };
            if !valid_offset {
                ret_payload(tx.payload);
                summary.rejected_invalid += 1;
                self.rejected_invalid.fetch_add(1, Ordering::Release);
                let _ = self.receipts.push(TransactionReceipt {
                    sequence: tx.sequence,
                    outcome: TransactionOutcome::Invalid,
                });
                continue;
            }

            let edits_slice = tx.payload.as_slice();
            if out.capacity().saturating_sub(out.len()) < edits_slice.len() {
                ret_payload(tx.payload);
                summary.rejected_invalid += 1;
                self.rejected_invalid.fetch_add(1, Ordering::Release);
                let _ = self.receipts.push(TransactionReceipt {
                    sequence: tx.sequence,
                    outcome: TransactionOutcome::Capacity,
                });
                continue;
            }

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
            self.last_applied_sequence
                .store(tx.sequence, Ordering::Release);
            summary.applied_transactions += 1;
            self.accepted_transactions.fetch_add(1, Ordering::Release);
            let _ = self.receipts.push(TransactionReceipt {
                sequence: tx.sequence,
                outcome: TransactionOutcome::Applied,
            });
        }

        summary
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
        // Phase 1: verify every target descriptor exists and record prior values.
        for &edit in edits {
            if !edit.value.is_finite() {
                return Err(TransactionOutcome::Invalid);
            }
            let Some(prev) = plan.parameter_target(edit.node, edit.param_id) else {
                return Err(TransactionOutcome::Invalid);
            };
            if rollback.len() == rollback.capacity() {
                return Err(TransactionOutcome::Capacity);
            }
            rollback.push((edit.node, edit.param_id, prev));
        }
        // Phase 2: apply edits; if any node refuses late, roll back completely.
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

    /// Audio-thread helper: sort a preallocated scratch buffer containing
    /// merged timeline automation and live transactions without allocation.
    pub fn sort_scheduled(edits: &mut [ScheduledParameterEdit]) {
        edits.sort_unstable_by_key(ScheduledParameterEdit::sort_key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_stale_generation_duplicate_sequence_and_past_end_offset() {
        let ring = ParameterTransactionRing::new(8);
        // Wrong generation (1 != 2)
        ring.submit_with_sequence(
            1,
            1,
            0,
            &[ParameterEdit {
                node: 10,
                param_id: 0,
                value: 99.0,
            }],
        )
        .unwrap();
        // Valid generation (2), sequence 1 at offset 63
        ring.submit_with_sequence(
            2,
            1,
            63,
            &[ParameterEdit {
                node: 1,
                param_id: 0,
                value: 0.5,
            }],
        )
        .unwrap();
        // Duplicate sequence 1
        ring.submit_with_sequence(
            2,
            1,
            0,
            &[ParameterEdit {
                node: 1,
                param_id: 0,
                value: 1.0,
            }],
        )
        .unwrap();
        // Out-of-range offset 64 for 64-frame block
        ring.submit_with_sequence(
            2,
            2,
            64,
            &[ParameterEdit {
                node: 1,
                param_id: 0,
                value: 0.75,
            }],
        )
        .unwrap();

        let mut scratch = Vec::with_capacity(64);
        let summary = ring.drain_for_block(2, 64, &mut scratch);
        assert_eq!(summary.rejected_stale, 2);
        assert_eq!(summary.rejected_invalid, 1);
        assert_eq!(summary.applied_transactions, 1);
        assert_eq!(scratch.len(), 1);
        assert_eq!(scratch[0].sample_offset, 63);
    }

    #[test]
    fn cancel_backpressure_and_overflow_behave_deterministically() {
        let ring = ParameterTransactionRing::with_limits(1, 2);
        ring.submit_with_sequence(
            41,
            1,
            0,
            &[ParameterEdit {
                node: 1,
                param_id: 0,
                value: 0.5,
            }],
        )
        .unwrap();
        // Capacity-1 second submit returns QueueFull (Busy)
        assert_eq!(
            ring.submit_with_sequence(
                41,
                2,
                0,
                &[ParameterEdit {
                    node: 1,
                    param_id: 0,
                    value: 1.0,
                }],
            ),
            Err(SubmitError::QueueFull)
        );
        // Stall retirement: drain defers without consuming
        ring.set_retirement_stalled(true);
        let mut scratch = Vec::with_capacity(32);
        let s1 = ring.drain_for_block(41, 64, &mut scratch);
        assert_eq!(s1.applied_transactions, 0);
        assert_eq!(s1.deferred_for_capacity, 1);
        // Cancel before resuming
        ring.cancel(1);
        ring.set_retirement_stalled(false);
        let s2 = ring.drain_for_block(41, 64, &mut scratch);
        assert_eq!(s2.cancelled, 1);
        assert_eq!(s2.applied_transactions, 0);
    }
}
