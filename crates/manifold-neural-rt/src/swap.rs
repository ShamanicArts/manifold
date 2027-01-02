//! Wait-free atomic model hot-swap (`ModelSlot<T>`) and fixed-capacity lock-free
//! SPSC reclamation ring (`RetireQueue<T>`).
//!
//! Guarantees strictly zero heap allocations, zero deallocations, and zero locks on the
//! audio thread, including a 1-slot audio-side `pending_retire` fallback if the retire
//! queue is momentarily full.

use alloc::boxed::Box;
use core::ptr;
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

/// Fixed capacity of [`RetireQueue`] (power of two for bitmask indexing).
pub const RETIRE_QUEUE_CAPACITY: usize = 16;

/// Lock-free fixed-capacity SPSC queue moving retired `Box<T>` values from the audio
/// thread back to the control thread for safe deallocation.
pub struct RetireQueue<T> {
    slots: [AtomicPtr<T>; RETIRE_QUEUE_CAPACITY],
    head: AtomicUsize,
    tail: AtomicUsize,
}

// SAFETY: `RetireQueue<T>` transfers sole ownership of `Box<T>` across threads via
// release/acquire atomics when `T: Send`.
unsafe impl<T: Send> Send for RetireQueue<T> {}
unsafe impl<T: Send> Sync for RetireQueue<T> {}

impl<T> Default for RetireQueue<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> RetireQueue<T> {
    /// Create an empty `RetireQueue` with zero heap allocations.
    pub const fn new() -> Self {
        Self {
            slots: [const { AtomicPtr::new(ptr::null_mut()) }; RETIRE_QUEUE_CAPACITY],
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    /// Maximum number of retired models that fit simultaneously before returning `Err`.
    #[inline]
    pub const fn capacity(&self) -> usize {
        RETIRE_QUEUE_CAPACITY
    }

    /// Current approximate number of queued items.
    #[inline]
    pub fn len(&self) -> usize {
        let tail = self.tail.load(Ordering::Acquire);
        let head = self.head.load(Ordering::Acquire);
        tail.wrapping_sub(head)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Audio-thread producer: push a retired `Box<T>` without allocating or dropping.
    ///
    /// If the ring is full, ownership of `boxed` is returned via `Err(boxed)` without
    /// dropping it.
    #[inline]
    pub fn try_push(&self, boxed: Box<T>) -> Result<(), Box<T>> {
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        if tail.wrapping_sub(head) >= RETIRE_QUEUE_CAPACITY {
            return Err(boxed);
        }
        let idx = tail & (RETIRE_QUEUE_CAPACITY - 1);
        self.slots[idx].store(Box::into_raw(boxed), Ordering::Relaxed);
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        Ok(())
    }

    /// Control-thread consumer: pop one retired `Box<T>` for deallocation.
    #[inline]
    pub fn try_pop(&self) -> Option<Box<T>> {
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        let idx = head & (RETIRE_QUEUE_CAPACITY - 1);
        let raw = self.slots[idx].swap(ptr::null_mut(), Ordering::Relaxed);
        self.head.store(head.wrapping_add(1), Ordering::Release);
        if raw.is_null() {
            None
        } else {
            // SAFETY: `raw` was produced by `Box::into_raw` in `try_push` and is popped once.
            Some(unsafe { Box::from_raw(raw) })
        }
    }

    /// Control-thread consumer: drop all currently retired models and return how many were freed.
    pub fn reclaim_all(&self) -> usize {
        let mut count = 0;
        while let Some(retired) = self.try_pop() {
            drop(retired);
            count += 1;
        }
        count
    }
}

impl<T> Drop for RetireQueue<T> {
    fn drop(&mut self) {
        self.reclaim_all();
    }
}

/// Wait-free atomic swap mailbox bridging a control thread and a real-time audio thread.
///
/// - Control thread calls [`ModelSlot::stage`] to publish a prepared model and
///   [`ModelSlot::reclaim_retired`] to free models retired by the audio thread.
/// - Audio thread calls [`ModelSlot::poll_swap`] (or [`ModelSlot::poll_swap_option`]) to
///   install a staged model with zero allocations, zero deallocations, and zero locks.
/// - If the 16-slot [`RetireQueue`] is momentarily full, the audio thread holds the retired
///   model in a 1-slot `pending_retire` fallback and defers further swaps until space opens,
///   so a `Box<T>` is **never** dropped on the audio thread.
pub struct ModelSlot<T> {
    staged: AtomicPtr<T>,
    retire: RetireQueue<T>,
    pending_retire: AtomicPtr<T>,
}

// SAFETY: Ownership of `Box<T>` moves strictly between the control thread and audio thread
// via atomic pointer exchanges.
unsafe impl<T: Send> Send for ModelSlot<T> {}
unsafe impl<T: Send> Sync for ModelSlot<T> {}

impl<T> Default for ModelSlot<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> ModelSlot<T> {
    /// Create an empty `ModelSlot` with zero heap allocations.
    pub const fn new() -> Self {
        Self {
            staged: AtomicPtr::new(ptr::null_mut()),
            retire: RetireQueue::new(),
            pending_retire: AtomicPtr::new(ptr::null_mut()),
        }
    }

    /// Control thread: stage a newly prepared model for pickup by the audio thread.
    ///
    /// If a previously staged model had not yet been picked up by the audio thread, it is
    /// safely dropped here on the control thread.
    pub fn stage(&self, model: Box<T>) {
        let raw = Box::into_raw(model);
        let prev = self.staged.swap(raw, Ordering::AcqRel);
        if !prev.is_null() {
            // SAFETY: `prev` originated from `Box::into_raw` in an earlier `stage()` call
            // and was never observed by the audio thread.
            drop(unsafe { Box::from_raw(prev) });
        }
    }

    /// Control thread: reclaim and drop all models retired by the audio thread.
    pub fn reclaim_retired(&self) -> usize {
        self.retire.reclaim_all()
    }

    /// Inspect whether a staged model is currently waiting for pickup.
    #[inline]
    pub fn has_staged(&self) -> bool {
        !self.staged.load(Ordering::Acquire).is_null()
    }

    /// Number of retired models currently waiting in the retire ring.
    #[inline]
    pub fn retired_count(&self) -> usize {
        self.retire.len()
    }

    /// Try to flush the 1-slot audio-side `pending_retire` fallback into `self.retire`.
    /// Returns `true` if `pending_retire` is now empty, or `false` if still waiting for space.
    #[inline]
    fn try_flush_pending(&self) -> bool {
        let pending = self.pending_retire.load(Ordering::Acquire);
        if pending.is_null() {
            return true;
        }
        // SAFETY: Only the audio thread touches `pending_retire` while the slot is live.
        let boxed = unsafe { Box::from_raw(pending) };
        match self.retire.try_push(boxed) {
            Ok(()) => {
                self.pending_retire
                    .store(ptr::null_mut(), Ordering::Release);
                true
            }
            Err(returned) => {
                let _ = Box::into_raw(returned);
                false
            }
        }
    }

    /// Audio thread: atomically swap a newly staged model into `active`, pushing the
    /// displaced model onto the retire queue without allocating or dropping.
    ///
    /// Returns `true` if a swap occurred.
    #[inline]
    pub fn poll_swap(&self, active: &mut Box<T>) -> bool {
        if !self.try_flush_pending() {
            return false;
        }
        let new_ptr = self.staged.swap(ptr::null_mut(), Ordering::AcqRel);
        if new_ptr.is_null() {
            return false;
        }
        // SAFETY: `new_ptr` came from `Box::into_raw` in `stage()`.
        let new_box = unsafe { Box::from_raw(new_ptr) };
        let old_box = core::mem::replace(active, new_box);
        if let Err(returned) = self.retire.try_push(old_box) {
            self.pending_retire
                .store(Box::into_raw(returned), Ordering::Release);
        }
        true
    }

    /// Audio thread: atomically swap a newly staged model into an optional `active` slot.
    ///
    /// Returns `true` if a swap occurred.
    #[inline]
    pub fn poll_swap_option(&self, active: &mut Option<Box<T>>) -> bool {
        if !self.try_flush_pending() {
            return false;
        }
        let new_ptr = self.staged.swap(ptr::null_mut(), Ordering::AcqRel);
        if new_ptr.is_null() {
            return false;
        }
        // SAFETY: `new_ptr` came from `Box::into_raw` in `stage()`.
        let new_box = unsafe { Box::from_raw(new_ptr) };
        if let Some(old_box) = active.replace(new_box)
            && let Err(returned) = self.retire.try_push(old_box)
        {
            self.pending_retire
                .store(Box::into_raw(returned), Ordering::Release);
        }
        true
    }
}

impl<T> Drop for ModelSlot<T> {
    fn drop(&mut self) {
        let staged = *self.staged.get_mut();
        if !staged.is_null() {
            // SAFETY: Exclusive `&mut self` in Drop guarantees no other holder.
            drop(unsafe { Box::from_raw(staged) });
        }
        let pending = *self.pending_retire.get_mut();
        if !pending.is_null() {
            // SAFETY: Exclusive `&mut self` in Drop guarantees no other holder.
            drop(unsafe { Box::from_raw(pending) });
        }
        // `self.retire` drops its remaining queued items automatically.
    }
}
