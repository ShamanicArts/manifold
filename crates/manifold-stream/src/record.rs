//! Multi-track synchronized disk recording with off-audio peak-cache building.
//!
//! [`PeakingWriteBackend`] wraps any [`StreamWriteBackend`] and incrementally
//! updates a [`StreamingPeakCache`] on the I/O worker thread as chunks are
//! flushed, so the audio thread does no extra peak work. [`MultiTrackRecorder`]
//! coordinates `N` lock-free [`RecordStream`]s and exposes strictly
//! allocation-free, lock-free, syscall-free `write_track_planar` calls.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::backend::{StreamError, StreamFormat, StreamWriteBackend};
use crate::peaks::StreamingPeakCache;
use crate::worker::{RecordGap, RecordShared, RecordStream, StreamIoWorker};

fn lock_cache(cache: &Mutex<StreamingPeakCache>) -> MutexGuard<'_, StreamingPeakCache> {
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Control-thread handle to a live or finalized [`StreamingPeakCache`] built by
/// a [`PeakingWriteBackend`] on the I/O worker thread.
#[derive(Clone)]
pub struct PeakCacheHandle {
    shared: Arc<Mutex<StreamingPeakCache>>,
}

impl PeakCacheHandle {
    /// Locks the cache and runs `f` against it. Off-audio use only.
    pub fn with<R>(&self, f: impl FnOnce(&StreamingPeakCache) -> R) -> R {
        let guard = lock_cache(&self.shared);
        f(&guard)
    }

    /// Returns a point-in-time copy of the cache. Off-audio use only.
    pub fn snapshot(&self) -> StreamingPeakCache {
        lock_cache(&self.shared).clone()
    }
}

/// Wraps a [`StreamWriteBackend`] and incrementally updates a
/// [`StreamingPeakCache`] on every `write_interleaved` call.
///
/// Because the I/O worker owns this backend on its dedicated thread, peak
/// construction runs entirely off the audio thread and sees the exact sample
/// stream written to disk.
pub struct PeakingWriteBackend<W> {
    inner: W,
    cache: Arc<Mutex<StreamingPeakCache>>,
    channels: usize,
    frames_written: u64,
}

impl<W: StreamWriteBackend> PeakingWriteBackend<W> {
    /// Wraps `inner` and starts an incremental peak cache at
    /// `base_frames_per_bin`.
    pub fn new(inner: W, base_frames_per_bin: usize) -> Result<Self, StreamError> {
        let channels = usize::from(inner.format().channels);
        let cache = StreamingPeakCache::new(channels, base_frames_per_bin)?;
        Ok(Self {
            inner,
            cache: Arc::new(Mutex::new(cache)),
            channels,
            frames_written: 0,
        })
    }

    /// Wraps `inner` and also returns a control-thread handle to the cache.
    pub fn new_shared(
        inner: W,
        base_frames_per_bin: usize,
    ) -> Result<(Self, PeakCacheHandle), StreamError> {
        let backend = Self::new(inner, base_frames_per_bin)?;
        let handle = backend.peak_cache_handle();
        Ok((backend, handle))
    }

    /// Returns a handle to the incrementally built peak cache.
    pub fn peak_cache_handle(&self) -> PeakCacheHandle {
        PeakCacheHandle {
            shared: Arc::clone(&self.cache),
        }
    }

    /// Returns a point-in-time copy of the incrementally built peak cache.
    pub fn peak_cache_snapshot(&self) -> StreamingPeakCache {
        lock_cache(&self.cache).clone()
    }

    pub fn frames_written(&self) -> u64 {
        self.frames_written
    }

    pub fn inner(&self) -> &W {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut W {
        &mut self.inner
    }

    /// Consumes the wrapper and returns the inner backend plus its peak cache.
    pub fn into_parts(self) -> Result<(W, StreamingPeakCache), StreamError> {
        let cache = match Arc::try_unwrap(self.cache) {
            Ok(mutex) => mutex.into_inner().unwrap_or_else(|e| e.into_inner()),
            Err(shared) => lock_cache(&shared).clone(),
        };
        Ok((self.inner, cache))
    }

    /// Finalizes the inner backend and returns `(frames_written, peak_cache)`.
    pub fn into_finalized(mut self) -> Result<(u64, StreamingPeakCache), StreamError> {
        self.inner.finalize()?;
        let cache = lock_cache(&self.cache).clone();
        Ok((self.frames_written, cache))
    }
}

impl<W: StreamWriteBackend> StreamWriteBackend for PeakingWriteBackend<W> {
    fn format(&self) -> StreamFormat {
        self.inner.format()
    }

    fn write_interleaved(&mut self, interleaved: &[f32]) -> Result<usize, StreamError> {
        let written = self.inner.write_interleaved(interleaved)?;
        if written > 0 {
            let sample_count = written.saturating_mul(self.channels).min(interleaved.len());
            let mut cache = lock_cache(&self.cache);
            cache.push_interleaved(&interleaved[..sample_count]);
        }
        self.frames_written = self.frames_written.saturating_add(written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> Result<(), StreamError> {
        self.inner.flush()
    }

    fn finalize(&mut self) -> Result<(), StreamError> {
        self.inner.finalize()
    }
}

/// Summary returned for each track when a multi-track recording finishes.
#[derive(Debug, Clone)]
pub struct RecordedTrackSummary {
    pub track_index: usize,
    pub format: StreamFormat,
    pub frames_written: u64,
    pub overruns: u64,
    pub dropped_frames: u64,
    pub gaps: Vec<RecordGap>,
    pub gaps_overflowed: bool,
    pub peak_cache: StreamingPeakCache,
}

struct RecorderTrack {
    stream: RecordStream,
    format: StreamFormat,
    overruns: Arc<AtomicU64>,
    frames_accepted: Arc<AtomicU64>,
    shared: Arc<RecordShared>,
    peak_handle: PeakCacheHandle,
}

/// Audio-thread multi-track recorder handle.
///
/// All real-time methods (`write_track_planar`, `overruns`, `total_overruns`)
/// perform zero heap allocations, zero locks, and zero syscalls.
pub struct MultiTrackRecorder {
    tracks: Vec<RecorderTrack>,
}

/// Control-thread view of a running or finished [`MultiTrackRecorder`].
#[derive(Clone)]
pub struct MultiTrackRecordHandle {
    track_formats: Vec<StreamFormat>,
    overruns: Vec<Arc<AtomicU64>>,
    frames_accepted: Vec<Arc<AtomicU64>>,
    shared: Vec<Arc<RecordShared>>,
    peak_handles: Vec<PeakCacheHandle>,
}

/// Alternative name for the multi-track recorder session.
pub type MultiTrackRecordingSession = MultiTrackRecorder;

impl MultiTrackRecordHandle {
    pub fn track_count(&self) -> usize {
        self.track_formats.len()
    }

    pub fn track_format(&self, track_index: usize) -> Option<StreamFormat> {
        self.track_formats.get(track_index).copied()
    }

    /// Overruns observed for one track so far.
    pub fn overruns(&self, track_index: usize) -> u64 {
        self.overruns
            .get(track_index)
            .map(|counter| counter.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    /// Sum of overruns across all tracks so far.
    pub fn total_overruns(&self) -> u64 {
        self.overruns
            .iter()
            .map(|counter| counter.load(Ordering::Relaxed))
            .sum()
    }

    /// Frames accepted by the audio-side rings for one track so far.
    pub fn frames_accepted(&self, track_index: usize) -> u64 {
        self.frames_accepted
            .get(track_index)
            .map(|counter| counter.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    /// Frames dropped due to ring overruns for one track so far.
    pub fn dropped_frames(&self, track_index: usize) -> u64 {
        self.shared
            .get(track_index)
            .map(|shared| shared.dropped_frames())
            .unwrap_or(0)
    }

    /// Sum of dropped frames across all tracks so far.
    pub fn total_dropped_frames(&self) -> u64 {
        self.shared
            .iter()
            .map(|shared| shared.dropped_frames())
            .sum()
    }

    /// Snapshot of overrun silence gaps written for one track so far. Off-audio use only.
    pub fn gaps(&self, track_index: usize) -> Vec<RecordGap> {
        self.shared
            .get(track_index)
            .map(|shared| shared.recorded_gaps_snapshot())
            .unwrap_or_default()
    }

    /// Snapshot of one track's live peak cache. Off-audio use only.
    pub fn peak_cache_snapshot(&self, track_index: usize) -> Option<StreamingPeakCache> {
        self.peak_handles
            .get(track_index)
            .map(PeakCacheHandle::snapshot)
    }
}

impl MultiTrackRecorder {
    /// Wraps `backends` in [`PeakingWriteBackend`], registers each as a record
    /// stream on `worker`, and returns the audio-thread recorder plus a
    /// control-thread handle.
    pub fn start<W>(
        worker: &StreamIoWorker,
        backends: Vec<W>,
        base_frames_per_bin: usize,
    ) -> Result<(Self, MultiTrackRecordHandle), StreamError>
    where
        W: StreamWriteBackend + 'static,
    {
        let mut tracks = Vec::with_capacity(backends.len());
        for backend in backends {
            let (peaking, peak_handle) =
                PeakingWriteBackend::new_shared(backend, base_frames_per_bin)?;
            let stream = worker.register_record(peaking)?;
            let format = stream.format();
            let overruns = Arc::new(AtomicU64::new(stream.overruns()));
            let frames_accepted = Arc::new(AtomicU64::new(0));
            let shared = stream.shared();
            tracks.push(RecorderTrack {
                stream,
                format,
                overruns,
                frames_accepted,
                shared,
                peak_handle,
            });
        }
        let recorder = Self { tracks };
        let handle = recorder.handle();
        Ok((recorder, handle))
    }

    /// Builds a recorder from record streams already registered on a worker.
    pub fn from_streams(
        streams: Vec<RecordStream>,
        peak_handles: Vec<PeakCacheHandle>,
    ) -> Result<Self, StreamError> {
        if streams.len() != peak_handles.len() {
            return Err(StreamError::InvalidFormat(format!(
                "track stream count {} does not match peak handle count {}",
                streams.len(),
                peak_handles.len()
            )));
        }
        let mut tracks = Vec::with_capacity(streams.len());
        for (stream, peak_handle) in streams.into_iter().zip(peak_handles) {
            let format = stream.format();
            let overruns = Arc::new(AtomicU64::new(stream.overruns()));
            let frames_accepted = Arc::new(AtomicU64::new(0));
            let shared = stream.shared();
            tracks.push(RecorderTrack {
                stream,
                format,
                overruns,
                frames_accepted,
                shared,
                peak_handle,
            });
        }
        Ok(Self { tracks })
    }

    /// Creates a control-thread handle sharing this recorder's status counters
    /// and peak-cache handles.
    pub fn handle(&self) -> MultiTrackRecordHandle {
        MultiTrackRecordHandle {
            track_formats: self.tracks.iter().map(|track| track.format).collect(),
            overruns: self
                .tracks
                .iter()
                .map(|track| Arc::clone(&track.overruns))
                .collect(),
            frames_accepted: self
                .tracks
                .iter()
                .map(|track| Arc::clone(&track.frames_accepted))
                .collect(),
            shared: self
                .tracks
                .iter()
                .map(|track| Arc::clone(&track.shared))
                .collect(),
            peak_handles: self
                .tracks
                .iter()
                .map(|track| track.peak_handle.clone())
                .collect(),
        }
    }

    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    pub fn track_format(&self, track_index: usize) -> Option<StreamFormat> {
        self.tracks.get(track_index).map(|track| track.format)
    }

    /// Writes up to `frames` planar frames to one track ring. Strictly
    /// allocation-free, lock-free, and syscall-free; returns `0` for an
    /// out-of-range `track_index`.
    pub fn write_track_planar(
        &mut self,
        track_index: usize,
        input: &[&[f32]],
        frames: usize,
    ) -> usize {
        let Some(track) = self.tracks.get_mut(track_index) else {
            return 0;
        };
        let channels = usize::from(track.format.channels);
        if channels == 0 || input.len() != channels || frames == 0 {
            return 0;
        }
        let max_input_frames = input.iter().map(|channel| channel.len()).min().unwrap_or(0);
        let requested = frames.min(max_input_frames);
        if requested == 0 {
            return 0;
        }
        let written = track.stream.write_planar(input, frames);
        if written < requested {
            track.overruns.fetch_add(1, Ordering::Relaxed);
        }
        if written > 0 {
            track
                .frames_accepted
                .fetch_add(written as u64, Ordering::Relaxed);
        }
        written
    }

    /// Overruns recorded for one track.
    pub fn overruns(&self, track_index: usize) -> u64 {
        self.tracks
            .get(track_index)
            .map(|track| track.stream.overruns())
            .unwrap_or(0)
    }

    /// Total overruns across all tracks.
    pub fn total_overruns(&self) -> u64 {
        self.tracks
            .iter()
            .map(|track| track.stream.overruns())
            .sum()
    }

    /// Frames accepted by the ring for one track so far.
    pub fn frames_accepted(&self, track_index: usize) -> u64 {
        self.tracks
            .get(track_index)
            .map(|track| track.frames_accepted.load(Ordering::Relaxed))
            .unwrap_or(0)
    }

    /// Frames dropped due to ring overruns for one track so far.
    pub fn dropped_frames(&self, track_index: usize) -> u64 {
        self.tracks
            .get(track_index)
            .map(|track| track.stream.dropped_frames())
            .unwrap_or(0)
    }

    /// Sum of dropped frames across all tracks so far.
    pub fn total_dropped_frames(&self) -> u64 {
        self.tracks
            .iter()
            .map(|track| track.stream.dropped_frames())
            .sum()
    }

    /// Snapshot of dropped-frame silence gaps for one track. Off-audio use only.
    pub fn gaps(&self, track_index: usize) -> Vec<RecordGap> {
        self.tracks
            .get(track_index)
            .map(|track| track.stream.gaps())
            .unwrap_or_default()
    }

    /// Finishes every track on the I/O worker and returns per-track summaries
    /// with frames written, overruns, gaps, and the finalized peak cache.
    pub fn finish_all(
        self,
        _worker: &StreamIoWorker,
    ) -> Result<Vec<RecordedTrackSummary>, StreamError> {
        let mut summaries = Vec::with_capacity(self.tracks.len());
        let mut first_error: Option<StreamError> = None;
        for (track_index, track) in self.tracks.into_iter().enumerate() {
            let RecorderTrack {
                stream,
                format,
                peak_handle,
                ..
            } = track;
            match StreamIoWorker::finish_record_with_summary(stream) {
                Ok(summary) => {
                    let peak_cache = peak_handle.snapshot();
                    summaries.push(RecordedTrackSummary {
                        track_index,
                        format,
                        frames_written: summary.frames_written,
                        overruns: summary.overruns,
                        dropped_frames: summary.dropped_frames,
                        gaps: summary.gaps,
                        gaps_overflowed: summary.gaps_overflowed,
                        peak_cache,
                    });
                }
                Err(err) => {
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
                }
            }
        }
        if let Some(err) = first_error {
            return Err(err);
        }
        Ok(summaries)
    }
}
