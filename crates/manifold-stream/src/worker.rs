//! Dedicated off-audio I/O worker servicing playback prefetch and recording flush
//! handles over lock-free SPSC rings.

use std::cell::UnsafeCell;
use std::io;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::backend::{StreamError, StreamFormat, StreamReadBackend, StreamWriteBackend};
use crate::pages::{PageConfig, PageJob, PagedPlayback};
use crate::ring::{AudioRingBuffer, AudioRingConsumer, AudioRingProducer};

/// Configuration for [`StreamIoWorker`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamIoConfig {
    pub ring_frames: usize,
    pub chunk_frames: usize,
    pub poll_interval_ms: u64,
    pub max_total_bytes: usize,
}

impl Default for StreamIoConfig {
    fn default() -> Self {
        Self {
            ring_frames: 32_768,
            chunk_frames: 2_048,
            poll_interval_ms: 2,
            max_total_bytes: 64 * 1024 * 1024,
        }
    }
}

struct PlaybackShared {
    seek_request_frame: AtomicU64,
    seek_request_gen: AtomicU64,
    seek_ack_start_pos: AtomicUsize,
    seek_start_gen: AtomicU64,
    seek_ack_gen: AtomicU64,
    underruns: AtomicU64,
    source_eof: AtomicBool,
    prefilled: AtomicBool,
    closed: AtomicBool,
    dropped: AtomicBool,
}

impl PlaybackShared {
    fn new() -> Self {
        Self {
            seek_request_frame: AtomicU64::new(0),
            seek_request_gen: AtomicU64::new(0),
            seek_ack_start_pos: AtomicUsize::new(0),
            seek_start_gen: AtomicU64::new(0),
            seek_ack_gen: AtomicU64::new(0),
            underruns: AtomicU64::new(0),
            source_eof: AtomicBool::new(false),
            prefilled: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            dropped: AtomicBool::new(false),
        }
    }
}

const RECORD_GAP_RING_CAPACITY: usize = 128;

/// Contiguous dropped-frame span recorded when a recording ring overruns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordGap {
    /// Absolute timeline frame offset where zero silence was substituted.
    pub start_frame: u64,
    /// Number of dropped frames filled with zero silence.
    pub frames: u64,
}

/// Summary returned when finalizing a [`RecordStream`] with gap reporting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordSummary {
    pub frames_written: u64,
    pub overruns: u64,
    pub dropped_frames: u64,
    pub gaps: Vec<RecordGap>,
    pub gaps_overflowed: bool,
}

fn push_coalesced_gap(gaps: &mut Vec<RecordGap>, gap: RecordGap) {
    if gap.frames == 0 {
        return;
    }
    if let Some(last) = gaps.last_mut() {
        let last_end = last.start_frame.saturating_add(last.frames);
        if gap.start_frame <= last_end {
            let gap_end = gap.start_frame.saturating_add(gap.frames);
            if gap_end > last_end {
                last.frames = last.frames.saturating_add(gap_end - last_end);
            }
            return;
        }
    }
    gaps.push(gap);
}

struct GapRing {
    slots: Box<[UnsafeCell<RecordGap>]>,
    mask: usize,
    read_pos: AtomicUsize,
    write_pos: AtomicUsize,
    overflowed: AtomicBool,
}

// SAFETY: `GapRing` is strictly single-producer (`RecordStream`) and
// single-consumer (`RecordJob` on the I/O worker). Only the producer writes to
// `slots[write_pos & mask]` before publishing `write_pos` with Release
// ordering; the consumer reads `slots[read_pos & mask]` after Acquire-loading
// `write_pos` and publishes `read_pos` with Release ordering.
unsafe impl Send for GapRing {}
unsafe impl Sync for GapRing {}

impl GapRing {
    fn new() -> Self {
        let mut slots = Vec::with_capacity(RECORD_GAP_RING_CAPACITY);
        slots.extend((0..RECORD_GAP_RING_CAPACITY).map(|_| {
            UnsafeCell::new(RecordGap {
                start_frame: 0,
                frames: 0,
            })
        }));
        Self {
            slots: slots.into_boxed_slice(),
            mask: RECORD_GAP_RING_CAPACITY - 1,
            read_pos: AtomicUsize::new(0),
            write_pos: AtomicUsize::new(0),
            overflowed: AtomicBool::new(false),
        }
    }

    fn try_push(&self, gap: RecordGap) -> bool {
        let write = self.write_pos.load(Ordering::Relaxed);
        let read = self.read_pos.load(Ordering::Acquire);
        if write.wrapping_sub(read) >= self.slots.len() {
            return false;
        }
        // SAFETY: SPSC producer exclusively owns `slots[write & mask]` while
        // `write - read < capacity`.
        unsafe {
            *self.slots[write & self.mask].get() = gap;
        }
        self.write_pos
            .store(write.wrapping_add(1), Ordering::Release);
        true
    }

    fn try_pop_into_recorded(&self, recorded: &Mutex<Vec<RecordGap>>) -> Option<RecordGap> {
        let read = self.read_pos.load(Ordering::Relaxed);
        let write = self.write_pos.load(Ordering::Acquire);
        if read == write {
            return None;
        }
        // SAFETY: SPSC consumer exclusively reads `slots[read & mask]` while
        // `read != write`.
        let gap = unsafe { *self.slots[read & self.mask].get() };
        {
            let mut guard = lock_gaps(recorded);
            push_coalesced_gap(&mut guard, gap);
        }
        self.read_pos.store(read.wrapping_add(1), Ordering::Release);
        Some(gap)
    }

    fn has_pending(&self) -> bool {
        self.read_pos.load(Ordering::Relaxed) != self.write_pos.load(Ordering::Acquire)
    }

    fn snapshot_unread_from_producer(&self, out: &mut Vec<RecordGap>) {
        let mut read = self.read_pos.load(Ordering::Acquire);
        let write = self.write_pos.load(Ordering::Relaxed);
        while read != write {
            // SAFETY: Called only with `&RecordStream` (sole producer), so no
            // concurrent writes to `slots` can occur; the consumer only reads.
            let gap = unsafe { *self.slots[read & self.mask].get() };
            push_coalesced_gap(out, gap);
            read = read.wrapping_add(1);
        }
    }
}

fn lock_gaps(gaps: &Mutex<Vec<RecordGap>>) -> MutexGuard<'_, Vec<RecordGap>> {
    gaps.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) struct RecordShared {
    overruns: AtomicU64,
    frames_dropped: AtomicU64,
    frames_submitted: AtomicU64,
    frames_written_to_disk: AtomicU64,
    gap_ring: GapRing,
    recorded_gaps: Mutex<Vec<RecordGap>>,
    closed: AtomicBool,
    dropped: AtomicBool,
}

impl RecordShared {
    fn new() -> Self {
        Self {
            overruns: AtomicU64::new(0),
            frames_dropped: AtomicU64::new(0),
            frames_submitted: AtomicU64::new(0),
            frames_written_to_disk: AtomicU64::new(0),
            gap_ring: GapRing::new(),
            recorded_gaps: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
            dropped: AtomicBool::new(false),
        }
    }

    pub(crate) fn dropped_frames(&self) -> u64 {
        self.frames_dropped.load(Ordering::Relaxed)
    }

    pub(crate) fn recorded_gaps_snapshot(&self) -> Vec<RecordGap> {
        lock_gaps(&self.recorded_gaps).clone()
    }
}

struct PlaybackJob {
    backend: Box<dyn StreamReadBackend>,
    producer: AudioRingProducer,
    shared: Arc<PlaybackShared>,
    scratch: Vec<f32>,
    cursor: u64,
    last_seek_gen: u64,
    seek_start_pos: usize,
    pending_seek_ack: Option<u64>,
    total_frames: u64,
    channels: usize,
    memory_bytes: usize,
}

struct RecordJob {
    id: u64,
    backend: Box<dyn StreamWriteBackend>,
    consumer: AudioRingConsumer,
    shared: Arc<RecordShared>,
    scratch: Vec<f32>,
    channels: usize,
    memory_bytes: usize,
    frames_written: u64,
    pending_gap: Option<RecordGap>,
    error: Option<StreamError>,
}

struct QueueState {
    commands: Vec<WorkerCommand>,
    allocated_bytes: usize,
}

enum WorkerCommand {
    Pages(PageJob),
    Playback(PlaybackJob),
    Record(RecordJob),
    FinishRecord {
        id: u64,
        deferred_gap: Option<RecordGap>,
        reply: Sender<Result<RecordSummary, StreamError>>,
    },
}

struct WorkerShared {
    queue: Mutex<QueueState>,
    cv: Condvar,
    shutting_down: AtomicBool,
    next_id: AtomicU64,
    config: StreamIoConfig,
}

fn lock_queue(shared: &WorkerShared) -> MutexGuard<'_, QueueState> {
    shared
        .queue
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Dedicated background thread that owns all file handles, seeks, reads, writes,
/// flushes, and finalizations for registered streams.
pub struct StreamIoWorker {
    shared: Arc<WorkerShared>,
    thread: Option<JoinHandle<()>>,
}

impl StreamIoWorker {
    /// Spawns the dedicated I/O thread. Invalid ring configuration is rejected
    /// with [`StreamError::InvalidFormat`].
    pub fn new(config: StreamIoConfig) -> Result<Self, StreamError> {
        if config.ring_frames == 0 || !config.ring_frames.is_power_of_two() {
            return Err(StreamError::InvalidFormat(format!(
                "ring_frames must be a non-zero power of two, got {}",
                config.ring_frames
            )));
        }
        if config.chunk_frames == 0 {
            return Err(StreamError::InvalidFormat(
                "chunk_frames must be greater than zero".to_string(),
            ));
        }
        let shared = Arc::new(WorkerShared {
            queue: Mutex::new(QueueState {
                commands: Vec::new(),
                allocated_bytes: 0,
            }),
            cv: Condvar::new(),
            shutting_down: AtomicBool::new(false),
            next_id: AtomicU64::new(1),
            config,
        });
        let thread_shared = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("manifold-stream-io".to_string())
            .spawn(move || worker_loop(thread_shared))?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Bytes currently reserved by registered streams for rings, pages and I/O scratch.
    pub fn allocated_bytes(&self) -> usize {
        lock_queue(&self.shared).allocated_bytes
    }

    /// Registers a playback backend whose prefetch ring starts filling on the
    /// dedicated I/O thread.
    pub fn register_playback<B>(&self, backend: B) -> Result<PlaybackStream, StreamError>
    where
        B: StreamReadBackend + 'static,
    {
        if self.shared.shutting_down.load(Ordering::Acquire) {
            return Err(StreamError::Closed);
        }
        let format = backend.format();
        let channels = usize::from(format.channels);
        if channels == 0 {
            return Err(StreamError::InvalidFormat(
                "stream has zero channels".to_string(),
            ));
        }
        let ring_bytes =
            AudioRingBuffer::allocation_bytes(channels, self.shared.config.ring_frames);
        let scratch_bytes = self
            .shared
            .config
            .chunk_frames
            .checked_mul(channels)
            .and_then(|samples| samples.checked_mul(size_of::<f32>()))
            .ok_or(StreamError::BudgetExceeded)?;
        let total_bytes = ring_bytes
            .checked_add(scratch_bytes)
            .ok_or(StreamError::BudgetExceeded)?;

        {
            let mut queue = lock_queue(&self.shared);
            if self.shared.shutting_down.load(Ordering::Acquire) {
                return Err(StreamError::Closed);
            }
            let reserved = queue
                .allocated_bytes
                .checked_add(total_bytes)
                .ok_or(StreamError::BudgetExceeded)?;
            if reserved > self.shared.config.max_total_bytes {
                return Err(StreamError::BudgetExceeded);
            }
            queue.allocated_bytes = reserved;
        }

        let (producer, consumer) = AudioRingBuffer::new(channels, self.shared.config.ring_frames);
        let scratch = vec![0.0f32; self.shared.config.chunk_frames * channels];
        let shared = Arc::new(PlaybackShared::new());
        let job = PlaybackJob {
            backend: Box::new(backend),
            producer,
            shared: Arc::clone(&shared),
            scratch,
            cursor: 0,
            last_seek_gen: 0,
            seek_start_pos: 0,
            pending_seek_ack: None,
            total_frames: format.total_frames,
            channels,
            memory_bytes: total_bytes,
        };
        let stream = PlaybackStream {
            format,
            consumer,
            shared,
            memory_bytes: total_bytes,
            last_applied_seek_gen: 0,
        };
        {
            let mut queue = lock_queue(&self.shared);
            if self.shared.shutting_down.load(Ordering::Acquire) {
                queue.allocated_bytes = queue.allocated_bytes.saturating_sub(total_bytes);
                return Err(StreamError::Closed);
            }
            queue.commands.push(WorkerCommand::Playback(job));
        }
        self.shared.cv.notify_all();
        Ok(stream)
    }

    /// Register one immutable source for random access by multiple independent
    /// cursors. Each slot contains `chunk_frames` interleaved frames. Page data,
    /// per-slot metadata and worker scratch share the normal stream budget.
    /// Registration, backend destruction and handle retirement occur off audio.
    pub fn register_paged<B: StreamReadBackend>(
        &self,
        backend: B,
        config: PageConfig,
    ) -> Result<PagedPlayback, StreamError> {
        let format = backend.format();
        let page_frames = self.shared.config.chunk_frames;
        let bytes = PageJob::bytes(format, config, page_frames)?;
        {
            let mut queue = lock_queue(&self.shared);
            if self.shared.shutting_down.load(Ordering::Acquire) {
                return Err(StreamError::Closed);
            }
            queue.allocated_bytes = queue
                .allocated_bytes
                .checked_add(bytes)
                .filter(|&n| n <= self.shared.config.max_total_bytes)
                .ok_or(StreamError::BudgetExceeded)?;
        }
        let (job, playback) =
            PageJob::prepare(Box::new(backend), format, config, page_frames, bytes);
        {
            let mut queue = lock_queue(&self.shared);
            if self.shared.shutting_down.load(Ordering::Acquire) {
                queue.allocated_bytes -= bytes;
                return Err(StreamError::Closed);
            }
            queue.commands.push(WorkerCommand::Pages(job));
        }
        self.shared.cv.notify_all();
        Ok(playback)
    }

    /// Registers a recording backend whose ring is drained onto disk by the
    /// dedicated I/O thread.
    pub fn register_record<B>(&self, backend: B) -> Result<RecordStream, StreamError>
    where
        B: StreamWriteBackend + 'static,
    {
        if self.shared.shutting_down.load(Ordering::Acquire) {
            return Err(StreamError::Closed);
        }
        let format = backend.format();
        let channels = usize::from(format.channels);
        if channels == 0 {
            return Err(StreamError::InvalidFormat(
                "stream has zero channels".to_string(),
            ));
        }
        let ring_bytes =
            AudioRingBuffer::allocation_bytes(channels, self.shared.config.ring_frames);
        let scratch_bytes = self
            .shared
            .config
            .chunk_frames
            .checked_mul(channels)
            .and_then(|samples| samples.checked_mul(size_of::<f32>()))
            .ok_or(StreamError::BudgetExceeded)?;
        let total_bytes = ring_bytes
            .checked_add(scratch_bytes)
            .ok_or(StreamError::BudgetExceeded)?;

        {
            let mut queue = lock_queue(&self.shared);
            if self.shared.shutting_down.load(Ordering::Acquire) {
                return Err(StreamError::Closed);
            }
            let reserved = queue
                .allocated_bytes
                .checked_add(total_bytes)
                .ok_or(StreamError::BudgetExceeded)?;
            if reserved > self.shared.config.max_total_bytes {
                return Err(StreamError::BudgetExceeded);
            }
            queue.allocated_bytes = reserved;
        }

        let id = self.shared.next_id.fetch_add(1, Ordering::Relaxed);
        let (producer, consumer) = AudioRingBuffer::new(channels, self.shared.config.ring_frames);
        let scratch = vec![0.0f32; self.shared.config.chunk_frames * channels];
        let shared = Arc::new(RecordShared::new());
        let job = RecordJob {
            id,
            backend: Box::new(backend),
            consumer,
            shared: Arc::clone(&shared),
            scratch,
            channels,
            memory_bytes: total_bytes,
            frames_written: 0,
            pending_gap: None,
            error: None,
        };
        let stream = RecordStream {
            id,
            format,
            producer,
            shared,
            worker: Arc::clone(&self.shared),
            memory_bytes: total_bytes,
            frames_submitted: 0,
            deferred_gap: None,
            finishing: false,
        };
        {
            let mut queue = lock_queue(&self.shared);
            if self.shared.shutting_down.load(Ordering::Acquire) {
                queue.allocated_bytes = queue.allocated_bytes.saturating_sub(total_bytes);
                return Err(StreamError::Closed);
            }
            queue.commands.push(WorkerCommand::Record(job));
        }
        self.shared.cv.notify_all();
        Ok(stream)
    }

    /// Stops accepting writes for `stream`, drains every remaining ring frame
    /// and silence gap to its backend, finalizes the backend, and reclaims the
    /// memory budget.
    pub fn finish_record(stream: RecordStream) -> Result<u64, StreamError> {
        Self::finish_record_with_summary(stream).map(|summary| summary.frames_written)
    }

    /// Stops accepting writes for `stream`, drains every remaining ring frame
    /// and silence gap to its backend, finalizes the backend, reclaims the
    /// memory budget, and returns the complete [`RecordSummary`].
    pub fn finish_record_with_summary(
        mut stream: RecordStream,
    ) -> Result<RecordSummary, StreamError> {
        stream.finishing = true;
        let id = stream.id;
        let deferred_gap = stream.deferred_gap.take();
        let worker = Arc::clone(&stream.worker);

        let (reply_tx, reply_rx) = mpsc::channel();
        {
            let mut queue = lock_queue(&worker);
            if worker.shutting_down.load(Ordering::Acquire) {
                return Err(StreamError::Closed);
            }
            queue.commands.push(WorkerCommand::FinishRecord {
                id,
                deferred_gap,
                reply: reply_tx,
            });
        }
        worker.cv.notify_all();
        reply_rx.recv().map_err(|_| StreamError::Closed)?
    }
}

impl Drop for StreamIoWorker {
    fn drop(&mut self) {
        let queue = lock_queue(&self.shared);
        self.shared.shutting_down.store(true, Ordering::Release);
        self.shared.cv.notify_all();
        drop(queue);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Real-time audio-thread playback handle. None of its audio-path methods lock,
/// allocate, or perform I/O.
pub struct PlaybackStream {
    format: StreamFormat,
    consumer: AudioRingConsumer,
    shared: Arc<PlaybackShared>,
    memory_bytes: usize,
    last_applied_seek_gen: u64,
}

impl PlaybackStream {
    pub fn format(&self) -> StreamFormat {
        self.format
    }

    /// Reads up to `frames` planar frames from the prefetch ring.
    ///
    /// Zero-fills any remaining frames on underrun or EOF. Increments `underruns`
    /// when a short read happens before EOF. During a pending seek, stale ring
    /// frames are drained monotonically, output is zero-filled, and `0` is
    /// returned until the I/O worker acknowledges the seek.
    pub fn read_planar(&mut self, out: &mut [&mut [f32]], frames: usize) -> usize {
        let channels = usize::from(self.format.channels);
        if channels == 0 || out.len() != channels {
            zero_fill(out, frames);
            return 0;
        }

        let request_gen = self.shared.seek_request_gen.load(Ordering::Acquire);
        let ack_gen = self.shared.seek_ack_gen.load(Ordering::Acquire);
        if request_gen != ack_gen {
            self.drain_stale_before_seek(request_gen);
            zero_fill(out, frames);
            return 0;
        }

        if ack_gen != self.last_applied_seek_gen {
            let start_pos = self.shared.seek_ack_start_pos.load(Ordering::Acquire);
            self.consumer.advance_consumer_to(start_pos);
            self.last_applied_seek_gen = ack_gen;
        }

        let max_out_frames = out.iter().map(|channel| channel.len()).min().unwrap_or(0);
        let requested = frames.min(max_out_frames);
        let got = self.consumer.pop_planar(out, requested);
        if got < frames {
            zero_fill_from(out, got, frames);
            if !self.shared.source_eof.load(Ordering::Acquire)
                && !self.shared.closed.load(Ordering::Acquire)
            {
                self.shared.underruns.fetch_add(1, Ordering::Relaxed);
            }
        }
        got
    }

    /// Drains stale pre-seek frames without ever moving either ring cursor
    /// backwards. Loads the published write position before the seek boundary
    /// generation: the worker publishes `seek_ack_start_pos` then
    /// `seek_start_gen` before pushing post-seek frames, so if any target frame
    /// is visible in `published_write` the `seek_start_gen` load must observe
    /// `request_gen` and cap the drain at the target start position.
    fn drain_stale_before_seek(&mut self, request_gen: u64) {
        let published_write = self.consumer.published_write_pos();
        let boundary = if self.shared.seek_start_gen.load(Ordering::Acquire) == request_gen {
            self.shared.seek_ack_start_pos.load(Ordering::Acquire)
        } else {
            published_write
        };
        self.consumer.advance_consumer_to(boundary);
    }

    /// Requests a lock-free seek performed by the I/O worker. Buffered pre-seek
    /// frames are discarded on the consumer side immediately.
    pub fn request_seek(&mut self, target_frame: u64) {
        self.shared
            .seek_request_frame
            .store(target_frame, Ordering::Release);
        let next_gen = self
            .shared
            .seek_request_gen
            .load(Ordering::Relaxed)
            .wrapping_add(1);
        self.shared
            .seek_request_gen
            .store(next_gen, Ordering::Release);
        self.drain_stale_before_seek(next_gen);
    }

    pub fn underruns(&self) -> u64 {
        self.shared.underruns.load(Ordering::Relaxed)
    }

    pub fn is_eof(&self) -> bool {
        if self.is_seeking() && !self.shared.closed.load(Ordering::Acquire) {
            return false;
        }
        let source_done = self.shared.source_eof.load(Ordering::Acquire)
            || self.shared.closed.load(Ordering::Acquire);
        source_done && self.consumer.is_empty()
    }

    pub fn memory_bytes(&self) -> usize {
        self.memory_bytes
    }

    /// Frames currently buffered in the prefetch ring.
    pub fn buffered_frames(&self) -> usize {
        self.consumer.len_frames()
    }

    pub fn is_prefilled(&self) -> bool {
        self.shared.prefilled.load(Ordering::Acquire)
    }

    pub fn is_seeking(&self) -> bool {
        self.shared.seek_request_gen.load(Ordering::Acquire)
            != self.shared.seek_ack_gen.load(Ordering::Acquire)
    }

    pub fn seek_request_generation(&self) -> u64 {
        self.shared.seek_request_gen.load(Ordering::Acquire)
    }

    pub fn seek_acknowledged_generation(&self) -> u64 {
        self.shared.seek_ack_gen.load(Ordering::Acquire)
    }

    /// Off-audio test/control helper that waits for the initial ring prefill.
    pub fn wait_for_prefill(&self, timeout: Duration) -> bool {
        wait_until(timeout, || {
            self.shared.prefilled.load(Ordering::Acquire)
                || self.shared.closed.load(Ordering::Acquire)
        })
    }

    /// Off-audio test/control helper that waits for the pending seek ack.
    pub fn wait_for_seek(&self, timeout: Duration) -> bool {
        wait_until(timeout, || !self.is_seeking())
    }
}

impl Drop for PlaybackStream {
    fn drop(&mut self) {
        self.shared.dropped.store(true, Ordering::Release);
    }
}

fn zero_fill(out: &mut [&mut [f32]], frames: usize) {
    for channel in out {
        let count = frames.min(channel.len());
        channel[..count].fill(0.0);
    }
}

fn zero_fill_from(out: &mut [&mut [f32]], start: usize, frames: usize) {
    for channel in out {
        let end = frames.min(channel.len());
        if start < end {
            channel[start..end].fill(0.0);
        }
    }
}

fn wait_until(timeout: Duration, mut predicate: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if predicate() {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// Real-time audio-thread recording handle. None of its audio-path methods lock,
/// allocate, or perform I/O.
pub struct RecordStream {
    id: u64,
    format: StreamFormat,
    producer: AudioRingProducer,
    shared: Arc<RecordShared>,
    worker: Arc<WorkerShared>,
    memory_bytes: usize,
    frames_submitted: u64,
    deferred_gap: Option<RecordGap>,
    finishing: bool,
}

impl RecordStream {
    pub fn format(&self) -> StreamFormat {
        self.format
    }

    pub(crate) fn shared(&self) -> Arc<RecordShared> {
        Arc::clone(&self.shared)
    }

    /// Pushes up to `frames` planar frames into the recording ring. Increments
    /// `overruns` and records an exact dropped-frame gap when the ring cannot
    /// accept the whole block so the I/O worker substitutes silence at the
    /// exact timeline offset.
    pub fn write_planar(&mut self, input: &[&[f32]], frames: usize) -> usize {
        let channels = usize::from(self.format.channels);
        if channels == 0 || input.len() != channels || frames == 0 {
            return 0;
        }
        let max_input_frames = input.iter().map(|channel| channel.len()).min().unwrap_or(0);
        let requested = frames.min(max_input_frames);
        if requested == 0 {
            return 0;
        }
        self.flush_deferred_gap();
        let written = self.producer.push_planar(input, requested);
        if written < requested {
            let dropped = (requested - written) as u64;
            let gap = RecordGap {
                start_frame: self.frames_submitted.saturating_add(written as u64),
                frames: dropped,
            };
            self.shared.overruns.fetch_add(1, Ordering::Relaxed);
            self.shared
                .frames_dropped
                .fetch_add(dropped, Ordering::Relaxed);
            self.record_gap(gap);
        }
        self.frames_submitted = self.frames_submitted.saturating_add(requested as u64);
        self.shared
            .frames_submitted
            .store(self.frames_submitted, Ordering::Release);
        written
    }

    fn flush_deferred_gap(&mut self) {
        if let Some(pending) = self.deferred_gap
            && self.shared.gap_ring.try_push(pending)
        {
            self.deferred_gap = None;
        }
    }

    fn record_gap(&mut self, gap: RecordGap) {
        if let Some(pending) = &mut self.deferred_gap {
            let pending_end = pending.start_frame.saturating_add(pending.frames);
            if pending_end == gap.start_frame {
                pending.frames = pending.frames.saturating_add(gap.frames);
                self.flush_deferred_gap();
                return;
            }
            let pending_copy = *pending;
            if self.shared.gap_ring.try_push(pending_copy) {
                self.deferred_gap = None;
            } else {
                self.shared
                    .gap_ring
                    .overflowed
                    .store(true, Ordering::Release);
                return;
            }
        }
        if !self.shared.gap_ring.try_push(gap) {
            self.deferred_gap = Some(gap);
        }
    }

    pub fn overruns(&self) -> u64 {
        self.shared.overruns.load(Ordering::Relaxed)
    }

    /// Total frames dropped due to recording ring overruns (filled with zero
    /// silence on disk to preserve absolute timeline alignment).
    pub fn dropped_frames(&self) -> u64 {
        self.shared.frames_dropped.load(Ordering::Relaxed)
    }

    /// Total frames submitted to [`Self::write_planar`] (accepted + dropped).
    pub fn frames_submitted(&self) -> u64 {
        self.shared.frames_submitted.load(Ordering::Acquire)
    }

    /// True if more non-contiguous overrun gaps occurred than the fixed-capacity
    /// lock-free gap ring could queue before the I/O worker drained it.
    pub fn gaps_overflowed(&self) -> bool {
        self.shared.gap_ring.overflowed.load(Ordering::Acquire)
    }

    /// Snapshot of all dropped-frame gaps observed so far (off-audio inspection).
    pub fn gaps(&self) -> Vec<RecordGap> {
        let mut gaps = lock_gaps(&self.shared.recorded_gaps).clone();
        self.shared
            .gap_ring
            .snapshot_unread_from_producer(&mut gaps);
        if let Some(pending) = self.deferred_gap {
            push_coalesced_gap(&mut gaps, pending);
        }
        gaps
    }

    pub fn frames_written_to_disk(&self) -> u64 {
        self.shared.frames_written_to_disk.load(Ordering::Relaxed)
    }

    pub fn memory_bytes(&self) -> usize {
        self.memory_bytes
    }
}

impl Drop for RecordStream {
    fn drop(&mut self) {
        if !self.finishing {
            self.flush_deferred_gap();
            self.shared.dropped.store(true, Ordering::Release);
        }
    }
}

fn worker_loop(shared: Arc<WorkerShared>) {
    let chunk_frames = shared.config.chunk_frames;
    let poll_interval = Duration::from_millis(shared.config.poll_interval_ms.max(1));
    let mut playback: Vec<PlaybackJob> = Vec::new();
    let mut records: Vec<RecordJob> = Vec::new();
    let mut paged: Vec<PageJob> = Vec::new();

    loop {
        let commands = {
            let mut queue = lock_queue(&shared);
            std::mem::take(&mut queue.commands)
        };
        for command in commands {
            handle_command(command, &mut playback, &mut records, &mut paged, &shared);
        }

        if shared.shutting_down.load(Ordering::Acquire) {
            let leftover = {
                let mut queue = lock_queue(&shared);
                std::mem::take(&mut queue.commands)
            };
            for command in leftover {
                match command {
                    WorkerCommand::FinishRecord { reply, .. } => {
                        let _ = reply.send(Err(StreamError::Closed));
                    }
                    WorkerCommand::Pages(job) => job.close(),
                    WorkerCommand::Playback(job) => {
                        job.shared.closed.store(true, Ordering::Release);
                    }
                    WorkerCommand::Record(mut job) => {
                        finalize_record_on_shutdown(&mut job, chunk_frames);
                    }
                }
            }
            for job in &mut records {
                finalize_record_on_shutdown(job, chunk_frames);
            }
            for job in &playback {
                job.shared.closed.store(true, Ordering::Release);
            }
            for job in &paged {
                job.close();
            }
            records.clear();
            playback.clear();
            break;
        }

        reap_dropped_playback(&mut playback, &shared);
        reap_abandoned_records(&mut records, &shared, chunk_frames);

        for job in &mut playback {
            service_playback(job, chunk_frames);
        }
        for job in &mut records {
            drain_record(job, chunk_frames);
        }

        let mut i = 0;
        while i < paged.len() {
            if paged[i].dropped() {
                let job = paged.swap_remove(i);
                let bytes = job.memory_bytes;
                drop(job);
                reclaim_memory(&shared, bytes);
            } else {
                paged[i].service();
                i += 1;
            }
        }

        let guard = lock_queue(&shared);
        if guard.commands.is_empty() && !shared.shutting_down.load(Ordering::Acquire) {
            let _ = shared.cv.wait_timeout(guard, poll_interval);
        }
    }
}

fn handle_command(
    command: WorkerCommand,
    playback: &mut Vec<PlaybackJob>,
    records: &mut Vec<RecordJob>,
    paged: &mut Vec<PageJob>,
    shared: &WorkerShared,
) {
    match command {
        WorkerCommand::Pages(job) => paged.push(job),
        WorkerCommand::Playback(job) => playback.push(job),
        WorkerCommand::Record(job) => records.push(job),
        WorkerCommand::FinishRecord {
            id,
            deferred_gap,
            reply,
        } => {
            let Some(position) = records.iter().position(|job| job.id == id) else {
                let _ = reply.send(Err(StreamError::Closed));
                return;
            };
            let mut job = records.swap_remove(position);
            let result = finish_record_job(&mut job, deferred_gap, shared);
            let bytes = job.memory_bytes;
            drop(job);
            reclaim_memory(shared, bytes);
            let _ = reply.send(result);
        }
    }
}

fn reclaim_memory(shared: &WorkerShared, bytes: usize) {
    let mut queue = lock_queue(shared);
    queue.allocated_bytes = queue.allocated_bytes.saturating_sub(bytes);
}

fn reap_dropped_playback(jobs: &mut Vec<PlaybackJob>, shared: &WorkerShared) {
    let mut index = 0usize;
    while index < jobs.len() {
        if jobs[index].shared.dropped.load(Ordering::Acquire) {
            let job = jobs.swap_remove(index);
            let bytes = job.memory_bytes;
            drop(job);
            reclaim_memory(shared, bytes);
        } else {
            index += 1;
        }
    }
}

fn reap_abandoned_records(jobs: &mut Vec<RecordJob>, shared: &WorkerShared, chunk_frames: usize) {
    let mut index = 0usize;
    while index < jobs.len() {
        if jobs[index].shared.dropped.load(Ordering::Acquire) {
            let mut job = jobs.swap_remove(index);
            finalize_record_on_shutdown(&mut job, chunk_frames);
            let bytes = job.memory_bytes;
            drop(job);
            reclaim_memory(shared, bytes);
        } else {
            index += 1;
        }
    }
}

fn seek_prefilled_or_finished(job: &PlaybackJob) -> bool {
    job.producer.write_pos() != job.seek_start_pos
        || job.shared.source_eof.load(Ordering::Acquire)
        || job.shared.closed.load(Ordering::Acquire)
        || job.producer.capacity_frames() < 2
}

fn maybe_ack_pending_seek(job: &mut PlaybackJob) {
    let Some(generation) = job.pending_seek_ack else {
        return;
    };
    if seek_prefilled_or_finished(job) {
        job.shared
            .seek_ack_start_pos
            .store(job.seek_start_pos, Ordering::Release);
        job.shared.seek_ack_gen.store(generation, Ordering::Release);
        job.shared.prefilled.store(true, Ordering::Release);
        job.pending_seek_ack = None;
    }
}

fn service_playback(job: &mut PlaybackJob, chunk_frames: usize) {
    let request_gen = job.shared.seek_request_gen.load(Ordering::Acquire);
    if request_gen != job.last_seek_gen {
        job.last_seek_gen = request_gen;
        job.pending_seek_ack = None;
        let start_pos = job.producer.write_pos();
        job.seek_start_pos = start_pos;
        job.shared
            .seek_ack_start_pos
            .store(start_pos, Ordering::Release);
        job.shared
            .seek_start_gen
            .store(request_gen, Ordering::Release);
        if job.shared.closed.load(Ordering::Acquire) {
            job.shared
                .seek_ack_gen
                .store(request_gen, Ordering::Release);
            return;
        }
        let target = job.shared.seek_request_frame.load(Ordering::Acquire);
        job.cursor = target;
        let at_eof = target >= job.total_frames;
        job.shared.source_eof.store(at_eof, Ordering::Release);
        fill_playback(job, chunk_frames);
        if seek_prefilled_or_finished(job) {
            job.shared
                .seek_ack_start_pos
                .store(start_pos, Ordering::Release);
            job.shared
                .seek_ack_gen
                .store(request_gen, Ordering::Release);
            job.shared.prefilled.store(true, Ordering::Release);
        } else {
            job.pending_seek_ack = Some(request_gen);
        }
        return;
    }

    if job.shared.closed.load(Ordering::Acquire) {
        maybe_ack_pending_seek(job);
        return;
    }
    fill_playback(job, chunk_frames);
    job.shared.prefilled.store(true, Ordering::Release);
    maybe_ack_pending_seek(job);
}

fn fill_playback(job: &mut PlaybackJob, chunk_frames: usize) {
    if job.shared.source_eof.load(Ordering::Acquire) {
        return;
    }
    let channels = job.channels;
    if channels == 0 {
        return;
    }
    loop {
        if job.shared.seek_request_gen.load(Ordering::Acquire) != job.last_seek_gen {
            break;
        }
        let free = job.producer.free_frames();
        if free == 0 {
            break;
        }
        let max_scratch_frames = job.scratch.len() / channels;
        let max_chunk_frames = (job.producer.capacity_frames() / 2).max(1);
        let want = free
            .min(chunk_frames)
            .min(max_scratch_frames)
            .min(max_chunk_frames);
        if want == 0 {
            break;
        }
        let sample_count = want * channels;
        let result = {
            let buf = &mut job.scratch[..sample_count];
            job.backend.read_interleaved(job.cursor, buf)
        };
        match result {
            Ok(0) => {
                job.shared.source_eof.store(true, Ordering::Release);
                break;
            }
            Ok(got) => {
                let got = got.min(want);
                if got == 0 {
                    break;
                }
                if job.shared.seek_request_gen.load(Ordering::Acquire) != job.last_seek_gen {
                    break;
                }
                let pushed = {
                    let buf = &job.scratch[..got * channels];
                    job.producer.push_interleaved(buf)
                };
                job.cursor = job.cursor.wrapping_add(pushed as u64);
                if pushed < got {
                    break;
                }
                if job.cursor >= job.total_frames {
                    job.shared.source_eof.store(true, Ordering::Release);
                    break;
                }
                if got < want {
                    break;
                }
            }
            Err(_) => {
                job.shared.closed.store(true, Ordering::Release);
                job.shared.source_eof.store(true, Ordering::Release);
                break;
            }
        }
    }
}

fn write_silence_frames(
    job: &mut RecordJob,
    frames_to_write: u64,
    max_frames: usize,
) -> (u64, bool) {
    let channels = job.channels;
    let mut remaining = frames_to_write;
    let mut wrote_any = false;
    while remaining > 0 {
        let chunk = usize::try_from(remaining)
            .unwrap_or(max_frames)
            .min(max_frames);
        let sample_count = chunk * channels;
        job.scratch[..sample_count].fill(0.0);
        match job.backend.write_interleaved(&job.scratch[..sample_count]) {
            Ok(written) => {
                if written != chunk {
                    job.error = Some(StreamError::Io(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "stream backend performed a short write",
                    )));
                    break;
                }
                let written_u64 = written as u64;
                job.frames_written += written_u64;
                job.shared
                    .frames_written_to_disk
                    .fetch_add(written_u64, Ordering::Relaxed);
                remaining -= written_u64;
                wrote_any = true;
            }
            Err(err) => {
                job.error = Some(err);
                break;
            }
        }
    }
    (remaining, wrote_any)
}

fn drain_record(job: &mut RecordJob, chunk_frames: usize) {
    if job.error.is_some() {
        return;
    }
    let channels = job.channels;
    if channels == 0 {
        return;
    }
    let max_scratch_frames = job.scratch.len() / channels;
    let max_frames = chunk_frames.min(max_scratch_frames);
    if max_frames == 0 {
        return;
    }
    let mut wrote_any = false;
    loop {
        // Acquire-load available PCM frames before inspecting the gap ring so
        // any overrun gap recorded prior to later PCM frames is visible before
        // we pop past that gap's timeline start_frame.
        let avail_pcm = job.consumer.len_frames();
        if job.pending_gap.is_none() {
            job.pending_gap = job
                .shared
                .gap_ring
                .try_pop_into_recorded(&job.shared.recorded_gaps);
        }

        if let Some(gap) = job.pending_gap
            && job.frames_written >= gap.start_frame
        {
            let (remaining, wrote) = write_silence_frames(job, gap.frames, max_frames);
            wrote_any |= wrote;
            if remaining == 0 {
                job.pending_gap = None;
            } else {
                job.pending_gap = Some(RecordGap {
                    start_frame: job.frames_written,
                    frames: remaining,
                });
                break;
            }
            if job.error.is_some() {
                break;
            }
            continue;
        }

        if avail_pcm == 0 {
            break;
        }

        let mut want = avail_pcm.min(max_frames);
        if let Some(gap) = job.pending_gap {
            let until_gap = usize::try_from(gap.start_frame.saturating_sub(job.frames_written))
                .unwrap_or(usize::MAX);
            want = want.min(until_gap);
        }
        if want == 0 {
            continue;
        }

        let got = {
            let buf = &mut job.scratch[..want * channels];
            job.consumer.pop_interleaved(buf)
        };
        if got == 0 {
            break;
        }
        let result = {
            let buf = &job.scratch[..got * channels];
            job.backend.write_interleaved(buf)
        };
        match result {
            Ok(written) => {
                if written != got {
                    job.error = Some(StreamError::Io(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "stream backend performed a short write",
                    )));
                    break;
                }
                job.frames_written += got as u64;
                job.shared
                    .frames_written_to_disk
                    .fetch_add(got as u64, Ordering::Relaxed);
                wrote_any = true;
            }
            Err(err) => {
                job.error = Some(err);
                break;
            }
        }
    }
    if wrote_any
        && job.error.is_none()
        && let Err(err) = job.backend.flush()
    {
        job.error = Some(err);
    }
}

fn has_pending_record_work(job: &RecordJob) -> bool {
    job.consumer.len_frames() > 0 || job.pending_gap.is_some() || job.shared.gap_ring.has_pending()
}

fn finish_record_job(
    job: &mut RecordJob,
    deferred_gap: Option<RecordGap>,
    shared: &WorkerShared,
) -> Result<RecordSummary, StreamError> {
    let chunk_frames = shared.config.chunk_frames;
    while job.error.is_none() && has_pending_record_work(job) {
        drain_record(job, chunk_frames);
    }
    if job.error.is_none()
        && let Some(gap) = deferred_gap
    {
        {
            let mut guard = lock_gaps(&job.shared.recorded_gaps);
            push_coalesced_gap(&mut guard, gap);
        }
        job.pending_gap = Some(gap);
        while job.error.is_none() && has_pending_record_work(job) {
            drain_record(job, chunk_frames);
        }
    }
    if let Some(err) = job.error.take() {
        let _ = job.backend.finalize();
        return Err(err);
    }
    job.backend.finalize()?;
    Ok(RecordSummary {
        frames_written: job.frames_written,
        overruns: job.shared.overruns.load(Ordering::Relaxed),
        dropped_frames: job.shared.frames_dropped.load(Ordering::Relaxed),
        gaps: lock_gaps(&job.shared.recorded_gaps).clone(),
        gaps_overflowed: job.shared.gap_ring.overflowed.load(Ordering::Acquire),
    })
}

fn finalize_record_on_shutdown(job: &mut RecordJob, chunk_frames: usize) {
    while job.error.is_none() && has_pending_record_work(job) {
        drain_record(job, chunk_frames);
    }
    let _ = job.backend.flush();
    let _ = job.backend.finalize();
    job.shared.closed.store(true, Ordering::Release);
}
