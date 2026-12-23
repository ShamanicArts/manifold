//! Wait-free audio-to-control retirement ring.
//!
//! Designed specifically for the reverse-direction real-time reclamation path
//! (single audio-thread producer → off-RT control consumer(s)):
//!
//! - **Audio thread (`is_full`, `push`)**: strictly wait-free, zero locks,
//!   zero spin loops, zero heap allocations. Because `head` only advances
//!   *after* the consumer has finished reading the slot, observing
//!   `!is_full()` on the sole audio producer guarantees the subsequent `push`
//!   succeeds immediately without spinning — eliminating the Crossbeam
//!   `ArrayQueue::pop` head-before-stamp stall window.
//! - **Control thread(s) (`pop`)**: serialized off-RT by a consumer-only mutex
//!   (never touched by the audio thread), safely supporting concurrent host/UI
//!   control threads reclaiming retired payloads.
//! - Formally verified under exhaustive DPOR and ARM64 `WeakMem`
//!   (`verify/blood/src/retirement_spsc.blood`).

use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::Mutex;
#[cfg(debug_assertions)]
use std::sync::atomic::AtomicBool;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Bounded wait-free audio-to-control retirement ring.
pub struct WaitFreeRetirementRing<T> {
    slots: Box<[UnsafeCell<MaybeUninit<T>>]>,
    capacity: usize,
    /// Producer-owned write index (modulo `slots.len()`).
    tail: AtomicUsize,
    /// Consumer-owned read index (modulo `slots.len()`), advanced only AFTER
    /// reading the slot payload.
    head: AtomicUsize,
    /// Control-thread-only consumer serialization lock (NEVER acquired on audio).
    consumer_lock: Mutex<()>,
    #[cfg(debug_assertions)]
    producer_active: AtomicBool,
}

// SAFETY: Ownership of `T: Send` transfers cleanly from the single audio-thread
// producer to control consumer(s) via `Release`/`Acquire` ordering on `tail`
// and `head`, with control consumers serialized by `consumer_lock`.
unsafe impl<T: Send> Send for WaitFreeRetirementRing<T> {}
unsafe impl<T: Send> Sync for WaitFreeRetirementRing<T> {}

impl<T> WaitFreeRetirementRing<T> {
    /// Allocate a bounded retirement ring holding up to `capacity` items
    /// (clamped to `>= 1`). Must be called off the audio thread.
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        let len = cap + 1; // One sentinel slot distinguishes full vs empty.
        let mut slots = Vec::with_capacity(len);
        for _ in 0..len {
            slots.push(UnsafeCell::new(MaybeUninit::uninit()));
        }
        Self {
            slots: slots.into_boxed_slice(),
            capacity: cap,
            tail: AtomicUsize::new(0),
            head: AtomicUsize::new(0),
            consumer_lock: Mutex::new(()),
            #[cfg(debug_assertions)]
            producer_active: AtomicBool::new(false),
        }
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    #[inline]
    fn next_index(&self, idx: usize) -> usize {
        let next = idx + 1;
        if next == self.slots.len() { 0 } else { next }
    }

    /// Wait-free fullness check for the audio producer.
    ///
    /// When this returns `false` on the sole producer thread, the slot at
    /// `tail` is already consumed and released by the control side, so a
    /// subsequent [`Self::push`] is guaranteed to succeed immediately.
    #[inline]
    pub fn is_full(&self) -> bool {
        let tail = self.tail.load(Ordering::Relaxed);
        self.next_index(tail) == self.head.load(Ordering::Acquire)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.head.load(Ordering::Acquire) == self.tail.load(Ordering::Acquire)
    }

    #[inline]
    pub fn len(&self) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Acquire);
        if tail >= head {
            tail - head
        } else {
            self.slots.len() - head + tail
        }
    }

    /// Audio-thread wait-free enqueue (single producer only).
    ///
    /// Returns `Err(value)` immediately without spinning when the ring is full.
    #[inline]
    pub fn push(&self, value: T) -> Result<(), T> {
        #[cfg(debug_assertions)]
        {
            let raced = self.producer_active.swap(true, Ordering::AcqRel);
            debug_assert!(
                !raced,
                "WaitFreeRetirementRing::push requires a single producer (audio thread)"
            );
        }

        let tail = self.tail.load(Ordering::Relaxed);
        let next_tail = self.next_index(tail);
        if next_tail == self.head.load(Ordering::Acquire) {
            #[cfg(debug_assertions)]
            self.producer_active.store(false, Ordering::Release);
            return Err(value);
        }

        // SAFETY: The sole producer exclusively owns `slots[tail]` because
        // `next_tail != head` and `head` only advances after consumer read.
        unsafe {
            (*self.slots[tail].get()).write(value);
        }
        self.tail.store(next_tail, Ordering::Release);

        #[cfg(debug_assertions)]
        self.producer_active.store(false, Ordering::Release);
        Ok(())
    }

    /// Control-thread dequeue (safe to call from multiple control threads;
    /// NEVER call from the audio thread).
    #[inline]
    pub fn pop(&self) -> Option<T> {
        let _guard = self
            .consumer_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let head = self.head.load(Ordering::Relaxed);
        if head == self.tail.load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: `slots[head]` was initialized by the producer before `tail`
        // advanced with `Release`, and `consumer_lock` serializes readers.
        let value = unsafe { (*self.slots[head].get()).assume_init_read() };
        // Publish free slot ONLY AFTER reading the payload (no head-before-stamp race).
        self.head.store(self.next_index(head), Ordering::Release);
        Some(value)
    }
}

impl<T> Drop for WaitFreeRetirementRing<T> {
    fn drop(&mut self) {
        let mut head = *self.head.get_mut();
        let tail = *self.tail.get_mut();
        while head != tail {
            // SAFETY: `&mut self` guarantees exclusive ownership during drop
            // and every index in `[head, tail)` holds an initialized `T`.
            unsafe {
                (*self.slots[head].get()).assume_init_drop();
            }
            head = self.next_index(head);
        }
        *self.head.get_mut() = tail;
    }
}

#[cfg(test)]
mod tests {
    use super::WaitFreeRetirementRing;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    #[test]
    fn fifo_full_backpressure_and_drop_cleanup() {
        let dropped = Arc::new(AtomicUsize::new(0));
        struct Track(usize, Arc<AtomicUsize>);
        impl Drop for Track {
            fn drop(&mut self) {
                self.1.fetch_add(1, Ordering::Relaxed);
            }
        }

        {
            let ring = WaitFreeRetirementRing::new(2);
            assert!(ring.is_empty());
            assert!(!ring.is_full());
            assert!(ring.push(Track(1, Arc::clone(&dropped))).is_ok());
            assert!(ring.push(Track(2, Arc::clone(&dropped))).is_ok());
            assert!(ring.is_full());
            let rejected = ring.push(Track(3, Arc::clone(&dropped)));
            assert!(rejected.is_err());
            drop(rejected);
            assert_eq!(dropped.load(Ordering::Relaxed), 1);

            let first = ring.pop().expect("first item");
            assert_eq!(first.0, 1);
            assert!(!ring.is_full());
            assert!(ring.push(Track(4, Arc::clone(&dropped))).is_ok());
            assert!(ring.is_full());
        }
        // Items 1, 2, 3, 4 must all be dropped cleanly (zero leaks, zero double-drop).
        assert_eq!(dropped.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn concurrent_producer_and_multi_control_consumers_preserve_exact_sum() {
        let ring = Arc::new(WaitFreeRetirementRing::<usize>::new(4));
        let total_items = 20_000usize;
        let consumed_count = Arc::new(AtomicUsize::new(0));
        let consumed_sum = Arc::new(AtomicUsize::new(0));

        let mut consumers = Vec::new();
        for _ in 0..2 {
            let r = Arc::clone(&ring);
            let cnt = Arc::clone(&consumed_count);
            let sum = Arc::clone(&consumed_sum);
            consumers.push(thread::spawn(move || {
                while cnt.load(Ordering::Acquire) < total_items {
                    if let Some(v) = r.pop() {
                        sum.fetch_add(v, Ordering::Relaxed);
                        cnt.fetch_add(1, Ordering::Release);
                    } else {
                        thread::yield_now();
                    }
                }
            }));
        }

        for i in 1..=total_items {
            while ring.is_full() {
                thread::yield_now();
            }
            // Once `!is_full()` is observed on the sole producer, `push` MUST succeed immediately.
            ring.push(i)
                .expect("push must succeed immediately after !is_full()");
        }

        for c in consumers {
            c.join().unwrap();
        }
        let expected_sum = total_items * (total_items + 1) / 2;
        assert_eq!(consumed_count.load(Ordering::Acquire), total_items);
        assert_eq!(consumed_sum.load(Ordering::Acquire), expected_sum);
    }
}
