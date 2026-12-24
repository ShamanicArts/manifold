//! Lock-free single-producer, single-consumer audio ring buffer.
//!
//! Capacity is expressed in power-of-two frames and storage is preallocated once.
//! Neither handle is `Sync` or `Clone`, so Rust's type system enforces the SPSC
//! ownership contract at compile time.

use std::cell::{Cell, UnsafeCell};
use std::marker::PhantomData;
use std::mem::size_of;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[repr(align(64))]
struct CachePadded<T>(T);

struct RingShared {
    buffer: Box<[UnsafeCell<f32>]>,
    channels: usize,
    capacity_frames: usize,
    mask: usize,
    read_pos: CachePadded<AtomicUsize>,
    write_pos: CachePadded<AtomicUsize>,
    memory_bytes: usize,
}

// SAFETY: the ring is strictly single-producer/single-consumer. The producer is
// the only writer to samples in `[write_pos, write_pos + free)` and publishes
// `write_pos` with Release ordering; the consumer is the only reader of samples
// in `[read_pos, write_pos)` and publishes `read_pos` with Release ordering. The
// interior-mutable cells are never accessed concurrently at the same index.
unsafe impl Send for RingShared {}
unsafe impl Sync for RingShared {}

/// Factory for a connected SPSC [`AudioRingProducer`] / [`AudioRingConsumer`] pair.
pub struct AudioRingBuffer;

impl AudioRingBuffer {
    /// Creates a connected producer/consumer pair with `channels` and a
    /// power-of-two `capacity_frames` storage of preallocated `f32` samples.
    ///
    /// # Panics
    ///
    /// Panics if `channels == 0` or `capacity_frames` is not a non-zero power of two.
    // A factory returning the connected pair is the intended ring API; there is
    // no standalone owner object to return as `Self`.
    #[allow(clippy::new_ret_no_self)]
    pub fn new(channels: usize, capacity_frames: usize) -> (AudioRingProducer, AudioRingConsumer) {
        assert!(channels > 0, "ring buffer needs at least one channel");
        assert!(
            capacity_frames.is_power_of_two(),
            "ring capacity_frames must be a non-zero power of two, got {capacity_frames}"
        );
        let sample_count = channels
            .checked_mul(capacity_frames)
            .expect("ring buffer sample count overflow");
        let mut samples = Vec::with_capacity(sample_count);
        samples.extend((0..sample_count).map(|_| UnsafeCell::new(0.0f32)));
        let buffer = samples.into_boxed_slice();
        let memory_bytes = sample_count * size_of::<UnsafeCell<f32>>() + size_of::<RingShared>();
        let shared = Arc::new(RingShared {
            buffer,
            channels,
            capacity_frames,
            mask: capacity_frames - 1,
            read_pos: CachePadded(AtomicUsize::new(0)),
            write_pos: CachePadded(AtomicUsize::new(0)),
            memory_bytes,
        });
        let producer = AudioRingProducer {
            shared: Arc::clone(&shared),
            write_pos: 0,
            _not_sync: PhantomData,
        };
        let consumer = AudioRingConsumer {
            shared,
            read_pos: 0,
            _not_sync: PhantomData,
        };
        (producer, consumer)
    }

    /// Exact byte accounting used by the worker's budget checks: sample storage
    /// plus shared ring metadata. Matches [`AudioRingProducer::memory_bytes`].
    pub fn allocation_bytes(channels: usize, capacity_frames: usize) -> usize {
        let sample_count = channels.saturating_mul(capacity_frames);
        sample_count.saturating_mul(size_of::<UnsafeCell<f32>>()) + size_of::<RingShared>()
    }
}

/// Single-producer handle. `Send` but neither `Sync` nor `Clone`.
pub struct AudioRingProducer {
    shared: Arc<RingShared>,
    write_pos: usize,
    _not_sync: PhantomData<Cell<()>>,
}

/// Single-consumer handle. `Send` but neither `Sync` nor `Clone`.
pub struct AudioRingConsumer {
    shared: Arc<RingShared>,
    read_pos: usize,
    _not_sync: PhantomData<Cell<()>>,
}

impl AudioRingProducer {
    pub fn channels(&self) -> usize {
        self.shared.channels
    }

    pub fn capacity_frames(&self) -> usize {
        self.shared.capacity_frames
    }

    /// Frames that can be pushed without overwriting unread samples.
    pub fn free_frames(&self) -> usize {
        let read_pos = self.shared.read_pos.0.load(Ordering::Acquire);
        let used = self.write_pos.wrapping_sub(read_pos);
        self.shared.capacity_frames.saturating_sub(used)
    }

    /// Frames currently queued and published to the consumer.
    pub fn len_frames(&self) -> usize {
        let read_pos = self.shared.read_pos.0.load(Ordering::Acquire);
        self.write_pos.wrapping_sub(read_pos)
    }

    /// Pushes up to `src.len() / channels` interleaved frames, returning frames written.
    pub fn push_interleaved(&mut self, src: &[f32]) -> usize {
        let channels = self.shared.channels;
        let src_frames = src.len() / channels;
        if src_frames == 0 {
            return 0;
        }
        let frames = src_frames.min(self.free_frames());
        if frames == 0 {
            return 0;
        }
        let mask = self.shared.mask;
        let start = self.write_pos;
        for frame in 0..frames {
            let dst_base = (start.wrapping_add(frame) & mask) * channels;
            let src_base = frame * channels;
            for channel in 0..channels {
                let cell = &self.shared.buffer[dst_base + channel];
                // SAFETY: producer has exclusive write access to these unread slots.
                unsafe {
                    *cell.get() = src[src_base + channel];
                }
            }
        }
        let new_write = start.wrapping_add(frames);
        self.write_pos = new_write;
        self.shared.write_pos.0.store(new_write, Ordering::Release);
        frames
    }

    /// Pushes up to `frames` planar frames (one slice per channel).
    pub fn push_planar(&mut self, src: &[&[f32]], frames: usize) -> usize {
        let channels = self.shared.channels;
        if src.len() != channels || frames == 0 {
            return 0;
        }
        let max_source_frames = src.iter().map(|channel| channel.len()).min().unwrap_or(0);
        let requested = frames.min(max_source_frames);
        let n = requested.min(self.free_frames());
        if n == 0 {
            return 0;
        }
        let mask = self.shared.mask;
        let start = self.write_pos;
        for (channel, source) in src.iter().enumerate() {
            for (frame, &sample) in source.iter().enumerate().take(n) {
                let dst_base = (start.wrapping_add(frame) & mask) * channels;
                let cell = &self.shared.buffer[dst_base + channel];
                // SAFETY: producer has exclusive write access to these unread slots.
                unsafe {
                    *cell.get() = sample;
                }
            }
        }
        let new_write = start.wrapping_add(n);
        self.write_pos = new_write;
        self.shared.write_pos.0.store(new_write, Ordering::Release);
        n
    }

    /// Monotonic producer cursor for the next frame to write.
    pub fn write_pos(&self) -> usize {
        self.write_pos
    }

    pub fn memory_bytes(&self) -> usize {
        self.shared.memory_bytes
    }
}

impl AudioRingConsumer {
    pub fn channels(&self) -> usize {
        self.shared.channels
    }

    pub fn capacity_frames(&self) -> usize {
        self.shared.capacity_frames
    }

    /// Frames currently published and available to read.
    pub fn len_frames(&self) -> usize {
        let write_pos = self.shared.write_pos.0.load(Ordering::Acquire);
        write_pos.wrapping_sub(self.read_pos)
    }

    pub fn is_empty(&self) -> bool {
        self.len_frames() == 0
    }

    /// Currently published monotonic producer write position, as observed by the
    /// consumer.
    pub fn published_write_pos(&self) -> usize {
        self.shared.write_pos.0.load(Ordering::Acquire)
    }

    /// Pops up to `dst.len() / channels` interleaved frames, returning frames read.
    pub fn pop_interleaved(&mut self, dst: &mut [f32]) -> usize {
        let channels = self.shared.channels;
        let dst_frames = dst.len() / channels;
        if dst_frames == 0 {
            return 0;
        }
        let write_pos = self.shared.write_pos.0.load(Ordering::Acquire);
        let available = write_pos.wrapping_sub(self.read_pos);
        let frames = dst_frames.min(available);
        if frames == 0 {
            return 0;
        }
        let mask = self.shared.mask;
        let start = self.read_pos;
        for frame in 0..frames {
            let src_base = (start.wrapping_add(frame) & mask) * channels;
            let dst_base = frame * channels;
            for channel in 0..channels {
                let cell = &self.shared.buffer[src_base + channel];
                // SAFETY: consumer has exclusive read access to these published slots.
                let sample = unsafe { *cell.get() };
                dst[dst_base + channel] = sample;
            }
        }
        let new_read = start.wrapping_add(frames);
        self.read_pos = new_read;
        self.shared.read_pos.0.store(new_read, Ordering::Release);
        frames
    }

    /// Pops up to `frames` planar frames into `dst[c]`, returning frames read.
    pub fn pop_planar(&mut self, dst: &mut [&mut [f32]], frames: usize) -> usize {
        let channels = self.shared.channels;
        if dst.len() != channels || frames == 0 {
            return 0;
        }
        let max_dst_frames = dst.iter().map(|channel| channel.len()).min().unwrap_or(0);
        let requested = frames.min(max_dst_frames);
        let write_pos = self.shared.write_pos.0.load(Ordering::Acquire);
        let available = write_pos.wrapping_sub(self.read_pos);
        let n = requested.min(available);
        if n == 0 {
            return 0;
        }
        let mask = self.shared.mask;
        let start = self.read_pos;
        for (channel, channel_dst) in dst.iter_mut().enumerate() {
            let out = &mut channel_dst[..n];
            for (frame, slot) in out.iter_mut().enumerate() {
                let src = (start.wrapping_add(frame) & mask) * channels + channel;
                let cell = &self.shared.buffer[src];
                // SAFETY: consumer has exclusive read access to these published slots.
                *slot = unsafe { *cell.get() };
            }
        }
        let new_read = start.wrapping_add(n);
        self.read_pos = new_read;
        self.shared.read_pos.0.store(new_read, Ordering::Release);
        n
    }

    /// Discards all currently published frames, advancing the read cursor to the
    /// producer's write position. Safe to call from the consumer side only.
    pub fn clear_consumer(&mut self) {
        let write_pos = self.shared.write_pos.0.load(Ordering::Acquire);
        self.read_pos = write_pos;
        self.shared.read_pos.0.store(write_pos, Ordering::Release);
    }

    /// Advances the consumer cursor forward to `target_pos` only when it is at
    /// or ahead of the current read position and does not pass the published
    /// write position. Targets behind the cursor or past `write_pos` are ignored,
    /// keeping both cursors strictly monotonic.
    pub fn advance_consumer_to(&mut self, target_pos: usize) {
        let write_pos = self.shared.write_pos.0.load(Ordering::Acquire);
        let available = write_pos.wrapping_sub(self.read_pos);
        let delta = target_pos.wrapping_sub(self.read_pos);
        if delta <= available {
            self.read_pos = target_pos;
            self.shared.read_pos.0.store(target_pos, Ordering::Release);
        }
    }

    pub fn memory_bytes(&self) -> usize {
        self.shared.memory_bytes
    }
}
