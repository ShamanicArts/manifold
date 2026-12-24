//! Dedicated off-audio I/O worker servicing playback prefetch and recording flush
//! handles over lock-free SPSC rings.

use std::io;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::backend::{StreamError, StreamFormat, StreamReadBackend, StreamWriteBackend};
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

struct RecordShared {
    overruns: AtomicU64,
    frames_written_to_disk: AtomicU64,
    closed: AtomicBool,
    dropped: AtomicBool,
}

impl RecordShared {
    fn new() -> Self {
        Self {
            overruns: AtomicU64::new(0),
            frames_written_to_disk: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            dropped: AtomicBool::new(false),
        }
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
    error: Option<StreamError>,
}

struct QueueState {
    commands: Vec<WorkerCommand>,
    allocated_bytes: usize,
}

enum WorkerCommand {
    Playback(PlaybackJob),
    Record(RecordJob),
    FinishRecord {
        id: u64,
        reply: Sender<Result<u64, StreamError>>,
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

    /// Bytes currently reserved by registered streams for rings and I/O scratch.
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
            error: None,
        };
        let stream = RecordStream {
            id,
            format,
            producer,
            shared,
            worker: Arc::clone(&self.shared),
            memory_bytes: total_bytes,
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

    /// Stops accepting writes for `stream`, drains every remaining ring frame to
    /// its backend, finalizes the backend, and reclaims the memory budget.
    pub fn finish_record(mut stream: RecordStream) -> Result<u64, StreamError> {
        stream.finishing = true;
        let id = stream.id;
        let worker = Arc::clone(&stream.worker);

        let (reply_tx, reply_rx) = mpsc::channel();
        {
            let mut queue = lock_queue(&worker);
            if worker.shutting_down.load(Ordering::Acquire) {
                return Err(StreamError::Closed);
            }
            queue.commands.push(WorkerCommand::FinishRecord {
                id,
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
    finishing: bool,
}

impl RecordStream {
    pub fn format(&self) -> StreamFormat {
        self.format
    }

    /// Pushes up to `frames` planar frames into the recording ring. Increments
    /// `overruns` when the ring cannot accept the whole block.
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
        let written = self.producer.push_planar(input, requested);
        if written < requested {
            self.shared.overruns.fetch_add(1, Ordering::Relaxed);
        }
        written
    }

    pub fn overruns(&self) -> u64 {
        self.shared.overruns.load(Ordering::Relaxed)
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
            self.shared.dropped.store(true, Ordering::Release);
        }
    }
}

fn worker_loop(shared: Arc<WorkerShared>) {
    let chunk_frames = shared.config.chunk_frames;
    let poll_interval = Duration::from_millis(shared.config.poll_interval_ms.max(1));
    let mut playback: Vec<PlaybackJob> = Vec::new();
    let mut records: Vec<RecordJob> = Vec::new();

    loop {
        let commands = {
            let mut queue = lock_queue(&shared);
            std::mem::take(&mut queue.commands)
        };
        for command in commands {
            handle_command(command, &mut playback, &mut records, &shared);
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
    shared: &WorkerShared,
) {
    match command {
        WorkerCommand::Playback(job) => playback.push(job),
        WorkerCommand::Record(job) => records.push(job),
        WorkerCommand::FinishRecord { id, reply } => {
            let Some(position) = records.iter().position(|job| job.id == id) else {
                let _ = reply.send(Err(StreamError::Closed));
                return;
            };
            let mut job = records.swap_remove(position);
            let result = finish_record_job(&mut job, shared);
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
        let got = {
            let buf = &mut job.scratch[..max_frames * channels];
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
        if got < max_frames {
            break;
        }
    }
    if wrote_any
        && job.error.is_none()
        && let Err(err) = job.backend.flush()
    {
        job.error = Some(err);
    }
}

fn finish_record_job(job: &mut RecordJob, shared: &WorkerShared) -> Result<u64, StreamError> {
    let chunk_frames = shared.config.chunk_frames;
    while job.error.is_none() && job.consumer.len_frames() > 0 {
        drain_record(job, chunk_frames);
    }
    if let Some(err) = job.error.take() {
        let _ = job.backend.finalize();
        return Err(err);
    }
    job.backend.finalize()?;
    Ok(job.frames_written)
}

fn finalize_record_on_shutdown(job: &mut RecordJob, chunk_frames: usize) {
    while job.error.is_none() && job.consumer.len_frames() > 0 {
        drain_record(job, chunk_frames);
    }
    let _ = job.backend.flush();
    let _ = job.backend.finalize();
    job.shared.closed.store(true, Ordering::Release);
}
