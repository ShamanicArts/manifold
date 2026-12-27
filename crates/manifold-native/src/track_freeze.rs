//! Track freeze/unfreeze over a live [`ExecutionPlan`].
//!
//! Freezing renders the live graph offline (including tail capture and PDC
//! compensation) into a content-addressed cache WAV, parks the original graph
//! untouched, and serves playback from the frozen PCM with zero DSP cost.
//! Provenance fingerprints make stale freezes detectable when the graph,
//! parameters, events, or tempo map change.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use manifold_core::TempoMap;
use manifold_core::events::EventKind;
use manifold_core::graph::{AudioWorkerPool, ExecutionPlan};
use manifold_stream::{StreamError, StreamReadBackend, StreamingPeakCache, WavReader};
use sha2::{Digest, Sha256};

use crate::NativeProcessor;
use crate::offline_bounce::{
    OfflineBounceConfig, OfflineBounceError, OfflineRenderer, SampleEncoding,
    TimelineAutomationRamp, TimelineMidiEvent, sanitize_file_component, sha256_file,
};

static NEXT_FREEZE_TEMP: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Default)]
struct CacheLeaseEntry {
    active_leases: usize,
    delete_on_release: bool,
}

static CACHE_LEASES: OnceLock<Mutex<HashMap<PathBuf, CacheLeaseEntry>>> = OnceLock::new();

fn cache_leases() -> &'static Mutex<HashMap<PathBuf, CacheLeaseEntry>> {
    CACHE_LEASES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lease_key(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && let Ok(canon_parent) = fs::canonicalize(parent)
    {
        return canon_parent.join(name);
    }
    path.to_path_buf()
}

/// Active in-process ownership lease for a content-addressed freeze cache WAV.
///
/// Multiple handles sharing identical provenance reuse the same cache path, so
/// `DeleteCache` marks the entry delete-on-release and only unlinks the file
/// when the final live handle releases its lease.
struct CacheLease {
    key: PathBuf,
    path: PathBuf,
    released: bool,
}

impl CacheLease {
    fn publish_and_acquire(
        temp_path: &Path,
        final_path: &Path,
        expected_sha256: &[u8; 32],
    ) -> Result<Self, TrackFreezeError> {
        let mut leases = cache_leases()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let initial_key = lease_key(final_path);
        let has_live_lease = leases
            .get(&initial_key)
            .is_some_and(|entry| entry.active_leases > 0);
        let adopt_existing = has_live_lease
            && final_path.exists()
            && sha256_file(final_path).is_ok_and(|digest| &digest == expected_sha256);

        if adopt_existing {
            let _ = fs::remove_file(temp_path);
        } else {
            if let Err(err) = fs::remove_file(final_path)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                let _ = fs::remove_file(temp_path);
                return Err(TrackFreezeError::Io(err));
            }
            if let Err(err) = fs::rename(temp_path, final_path) {
                let _ = fs::remove_file(temp_path);
                return Err(TrackFreezeError::Io(err));
            }
        }

        let key = lease_key(final_path);
        let entry = leases.entry(key.clone()).or_default();
        entry.active_leases += 1;
        entry.delete_on_release = false;
        Ok(Self {
            key,
            path: final_path.to_path_buf(),
            released: false,
        })
    }

    fn release(&mut self, delete_requested: bool) {
        if self.released {
            return;
        }
        self.released = true;
        let should_delete = {
            let mut leases = cache_leases()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(entry) = leases.get_mut(&self.key) {
                entry.delete_on_release |= delete_requested;
                entry.active_leases = entry.active_leases.saturating_sub(1);
                if entry.active_leases == 0 {
                    let delete = entry.delete_on_release;
                    leases.remove(&self.key);
                    delete
                } else {
                    false
                }
            } else {
                delete_requested
            }
        };
        if should_delete {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Drop for CacheLease {
    fn drop(&mut self) {
        self.release(false);
    }
}

/// Deterministic provenance fingerprint for a frozen track render.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreezeProvenance {
    pub track_id: String,
    pub source_graph_digest: [u8; 32],
    pub events_digest: [u8; 32],
    pub tempo_map_digest: Option<[u8; 32]>,
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_frames: u64,
    pub tail_frames: u64,
    pub pdc_trimmed_frames: usize,
    pub encoding: SampleEncoding,
    pub provenance_sha256: [u8; 32],
}

impl FreezeProvenance {
    /// Compute a provenance fingerprint from the canonical freeze inputs.
    #[allow(clippy::too_many_arguments)] // Explicit freeze inputs are the digest contract.
    pub fn compute(
        track_id: &str,
        source_graph_digest: impl AsRef<[u8]>,
        events: &[(u64, EventKind)],
        tempo_map: Option<&TempoMap>,
        sample_rate: u32,
        channels: u16,
        duration_frames: u64,
        tail_frames: u64,
        pdc_trimmed_frames: usize,
        encoding: SampleEncoding,
    ) -> Self {
        let graph_hash: [u8; 32] = Sha256::digest(source_graph_digest.as_ref()).into();
        let events_digest = hash_events(events);
        let tempo_map_digest = tempo_map.map(hash_tempo_map);
        let mut hasher = Sha256::new();
        hasher.update(b"manifold-freeze-provenance-v1");
        hash_len_prefixed(&mut hasher, track_id.as_bytes());
        hasher.update(graph_hash);
        hasher.update(events_digest);
        match tempo_map_digest {
            Some(digest) => {
                hasher.update([1u8]);
                hasher.update(digest);
            }
            None => hasher.update([0u8]),
        }
        hasher.update(sample_rate.to_le_bytes());
        hasher.update(channels.to_le_bytes());
        hasher.update(duration_frames.to_le_bytes());
        hasher.update(tail_frames.to_le_bytes());
        hasher.update((pdc_trimmed_frames as u64).to_le_bytes());
        hasher.update([encoding_tag(encoding)]);
        let provenance_sha256: [u8; 32] = hasher.finalize().into();
        Self {
            track_id: track_id.to_string(),
            source_graph_digest: graph_hash,
            events_digest,
            tempo_map_digest,
            sample_rate,
            channels,
            duration_frames,
            tail_frames,
            pdc_trimmed_frames,
            encoding,
            provenance_sha256,
        }
    }

    /// Compute a provenance fingerprint from explicit node-targeted timeline events
    /// and timeline automation ramps.
    #[allow(clippy::too_many_arguments)]
    pub fn compute_for_timeline(
        track_id: &str,
        source_graph_digest: impl AsRef<[u8]>,
        events: &[TimelineMidiEvent],
        ramps: &[TimelineAutomationRamp],
        tempo_map: Option<&TempoMap>,
        sample_rate: u32,
        channels: u16,
        duration_frames: u64,
        tail_frames: u64,
        pdc_trimmed_frames: usize,
        encoding: SampleEncoding,
    ) -> Self {
        let graph_hash: [u8; 32] = Sha256::digest(source_graph_digest.as_ref()).into();
        let events_digest = hash_timeline_events_and_ramps(events, ramps);
        let tempo_map_digest = tempo_map.map(hash_tempo_map);
        let mut hasher = Sha256::new();
        hasher.update(b"manifold-freeze-provenance-v2");
        hash_len_prefixed(&mut hasher, track_id.as_bytes());
        hasher.update(graph_hash);
        hasher.update(events_digest);
        match tempo_map_digest {
            Some(digest) => {
                hasher.update([1u8]);
                hasher.update(digest);
            }
            None => hasher.update([0u8]),
        }
        hasher.update(sample_rate.to_le_bytes());
        hasher.update(channels.to_le_bytes());
        hasher.update(duration_frames.to_le_bytes());
        hasher.update(tail_frames.to_le_bytes());
        hasher.update((pdc_trimmed_frames as u64).to_le_bytes());
        hasher.update([encoding_tag(encoding)]);
        let provenance_sha256: [u8; 32] = hasher.finalize().into();
        Self {
            track_id: track_id.to_string(),
            source_graph_digest: graph_hash,
            events_digest,
            tempo_map_digest,
            sample_rate,
            channels,
            duration_frames,
            tail_frames,
            pdc_trimmed_frames,
            encoding,
            provenance_sha256,
        }
    }

    /// True only when every provenance input and the derived digest match.
    pub fn is_valid_for(&self, other: &Self) -> bool {
        self.provenance_sha256 == other.provenance_sha256
            && self.track_id == other.track_id
            && self.source_graph_digest == other.source_graph_digest
            && self.events_digest == other.events_digest
            && self.tempo_map_digest == other.tempo_map_digest
            && self.sample_rate == other.sample_rate
            && self.channels == other.channels
            && self.duration_frames == other.duration_frames
            && self.tail_frames == other.tail_frames
            && self.pdc_trimmed_frames == other.pdc_trimmed_frames
            && self.encoding == other.encoding
    }
}

/// Frozen cache artifact metadata and waveform summary.
#[derive(Debug, Clone)]
pub struct FrozenTrackArtifact {
    pub track_id: String,
    pub wav_path: PathBuf,
    pub provenance: FreezeProvenance,
    pub frames_written: u64,
    pub tail_frames: u64,
    pub pcm_sha256: [u8; 32],
    pub peaks: StreamingPeakCache,
}

/// Whether unfreezing removes or retains the cached freeze WAV.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FreezeCleanupPolicy {
    #[default]
    KeepCache,
    DeleteCache,
}

#[derive(Debug)]
pub enum TrackFreezeError {
    Bounce(OfflineBounceError),
    Io(std::io::Error),
    Stream(StreamError),
    InvalidTrackId(String),
    CacheIntegrity(String),
}

impl fmt::Display for TrackFreezeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bounce(err) => write!(f, "track freeze bounce failed: {err}"),
            Self::Io(err) => write!(f, "track freeze I/O error: {err}"),
            Self::Stream(err) => write!(f, "track freeze stream error: {err}"),
            Self::InvalidTrackId(message) => write!(f, "invalid track id: {message}"),
            Self::CacheIntegrity(message) => write!(f, "frozen cache integrity error: {message}"),
        }
    }
}

impl std::error::Error for TrackFreezeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Bounce(err) => Some(err),
            Self::Io(err) => Some(err),
            Self::Stream(err) => Some(err),
            _ => None,
        }
    }
}

impl From<OfflineBounceError> for TrackFreezeError {
    fn from(err: OfflineBounceError) -> Self {
        Self::Bounce(err)
    }
}

impl From<std::io::Error> for TrackFreezeError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<StreamError> for TrackFreezeError {
    fn from(err: StreamError) -> Self {
        Self::Stream(err)
    }
}

/// Handle to a frozen track: artifact metadata, parked live graph, and a
/// lightweight WAV playback reader.
pub struct FrozenTrack {
    pub artifact: FrozenTrackArtifact,
    pub cleanup_policy: FreezeCleanupPolicy,
    parked_plan: ExecutionPlan,
    reader: WavReader,
    lease: CacheLease,
    cursor_frame: u64,
    channels: u16,
    scratch: Vec<f32>,
    preloaded_pcm: Option<Vec<f32>>,
}

/// Alias matching the DAW freeze-state vocabulary.
pub type TrackFreezeState = FrozenTrack;
/// Alias for callers that model a track as freezable.
pub type FreezableTrack = FrozenTrack;

impl Deref for FrozenTrack {
    type Target = FrozenTrackArtifact;

    fn deref(&self) -> &Self::Target {
        &self.artifact
    }
}

impl FrozenTrack {
    /// Freeze `live_plan` into `cache_dir`, parking the original graph.
    pub fn freeze(
        track_id: &str,
        mut live_plan: ExecutionPlan,
        graph_digest: impl AsRef<[u8]>,
        config: &OfflineBounceConfig,
        events: &[(u64, EventKind)],
        cache_dir: impl AsRef<Path>,
    ) -> Result<Self, TrackFreezeError> {
        config.validate().map_err(|message| {
            TrackFreezeError::Bounce(OfflineBounceError::InvalidConfig(message))
        })?;
        let sanitized_id =
            sanitize_file_component(track_id).map_err(TrackFreezeError::InvalidTrackId)?;
        let cache_dir = cache_dir.as_ref();
        fs::create_dir_all(cache_dir)?;

        let sequence = NEXT_FREEZE_TEMP.fetch_add(1, Ordering::Relaxed);
        let temp_path = cache_dir.join(format!(
            ".manifold-freeze-{}-{sequence}.wav",
            std::process::id()
        ));
        let report = OfflineRenderer::bounce_stereo_to_wav(
            &mut live_plan,
            config,
            events,
            &temp_path,
            None,
        )?;

        let provenance = FreezeProvenance::compute(
            track_id,
            &graph_digest,
            events,
            config.tempo_map.as_ref(),
            config.sample_rate,
            config.channels,
            config.duration_frames,
            report.tail_frames_written,
            report.pdc_trimmed_frames,
            config.encoding,
        );
        let short_sha = short_hex(&provenance.provenance_sha256);
        let final_path = cache_dir.join(format!("{sanitized_id}-{short_sha}.wav"));
        let mut lease =
            CacheLease::publish_and_acquire(&temp_path, &final_path, &report.pcm_sha256)?;

        let reader = match WavReader::open(&final_path) {
            Ok(reader) => reader,
            Err(err) => {
                lease.release(true);
                return Err(TrackFreezeError::Stream(err));
            }
        };
        let format = reader.format();
        if format.sample_rate != config.sample_rate
            || format.channels != config.channels
            || format.total_frames != report.frames_written
        {
            drop(reader);
            lease.release(true);
            return Err(TrackFreezeError::CacheIntegrity(
                "frozen WAV format does not match the bounce report".to_string(),
            ));
        }

        live_plan.reset_processing();
        let artifact = FrozenTrackArtifact {
            track_id: track_id.to_string(),
            wav_path: final_path,
            provenance,
            frames_written: report.frames_written,
            tail_frames: report.tail_frames_written,
            pcm_sha256: report.pcm_sha256,
            peaks: report.peaks,
        };
        Ok(Self {
            artifact,
            cleanup_policy: FreezeCleanupPolicy::KeepCache,
            parked_plan: live_plan,
            reader,
            lease,
            cursor_frame: 0,
            channels: config.channels,
            scratch: Vec::new(),
            preloaded_pcm: None,
        })
    }

    /// Associated-function spelling of [`freeze_track`].
    pub fn freeze_track(
        track_id: &str,
        live_plan: ExecutionPlan,
        graph_digest: impl AsRef<[u8]>,
        config: &OfflineBounceConfig,
        events: &[(u64, EventKind)],
        cache_dir: impl AsRef<Path>,
    ) -> Result<Self, TrackFreezeError> {
        Self::freeze(track_id, live_plan, graph_digest, config, events, cache_dir)
    }

    /// Choose whether [`Self::unfreeze`] deletes or retains the cache WAV.
    pub fn with_cleanup_policy(mut self, policy: FreezeCleanupPolicy) -> Self {
        self.cleanup_policy = policy;
        self
    }

    pub fn artifact(&self) -> &FrozenTrackArtifact {
        &self.artifact
    }

    /// Read-only view of the parked live graph while frozen.
    pub fn parked_plan(&self) -> &ExecutionPlan {
        &self.parked_plan
    }

    /// Stream the next frozen stereo block from the cache WAV.
    ///
    /// Returns the number of frames read (`0` at end of file). Mono caches are
    /// duplicated to both output channels.
    ///
    /// When [`Self::preload_for_rt`] has been called, samples are copied from
    /// the preloaded in-memory PCM with zero disk I/O and zero heap allocation.
    /// Otherwise this method falls back to the disk-backed `WavReader` path,
    /// which performs synchronous file I/O and may resize the scratch buffer,
    /// so it is not safe for a real-time audio callback.
    pub fn read_frozen_block(
        &mut self,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) -> Result<usize, TrackFreezeError> {
        let frames = out_l.len().min(out_r.len());
        if frames == 0 {
            return Ok(0);
        }
        if let Some(preloaded) = self.preloaded_pcm.as_deref() {
            return Ok(copy_preloaded_block(
                preloaded,
                self.channels,
                &mut self.cursor_frame,
                self.artifact.frames_written,
                out_l,
                out_r,
            ));
        }
        let channels = usize::from(self.channels);
        let needed = frames * channels;
        if self.scratch.len() < needed {
            self.scratch.resize(needed, 0.0);
        }
        let got = self
            .reader
            .read_interleaved(self.cursor_frame, &mut self.scratch[..needed])?;
        if channels == 1 {
            for index in 0..got {
                let sample = self.scratch[index];
                out_l[index] = sample;
                out_r[index] = sample;
            }
        } else {
            for index in 0..got {
                out_l[index] = self.scratch[index * 2];
                out_r[index] = self.scratch[index * 2 + 1];
            }
        }
        out_l[got..frames].fill(0.0);
        out_r[got..frames].fill(0.0);
        self.cursor_frame += got as u64;
        Ok(got)
    }

    /// Preload the cached WAV PCM into memory before playback starts.
    ///
    /// Call this off the audio thread. After it succeeds,
    /// [`Self::read_frozen_block_rt`] and [`Self::read_frozen_block`] read only
    /// from RAM with zero disk I/O and zero heap allocation.
    pub fn preload_for_rt(&mut self) -> Result<(), TrackFreezeError> {
        if self.preloaded_pcm.is_some() {
            return Ok(());
        }
        let pcm = preload_track_pcm(
            &mut self.reader,
            self.channels,
            self.artifact.frames_written,
        )?;
        self.preloaded_pcm = Some(pcm);
        Ok(())
    }

    /// True when [`Self::preload_for_rt`] has populated the in-memory PCM.
    pub fn is_preloaded_for_rt(&self) -> bool {
        self.preloaded_pcm.is_some()
    }

    /// RT-safe frozen block read backed exclusively by the preloaded PCM.
    ///
    /// Returns `None` without reading a file or allocating if
    /// [`Self::preload_for_rt`] was not called; the output buffers are zeroed
    /// in that case. When preloaded, returns `Some(frames_read)` (which may be
    /// `0` at end of file) with the same sample layout as
    /// [`Self::read_frozen_block`].
    pub fn read_frozen_block_rt(&mut self, out_l: &mut [f32], out_r: &mut [f32]) -> Option<usize> {
        let Some(preloaded) = self.preloaded_pcm.as_deref() else {
            out_l.fill(0.0);
            out_r.fill(0.0);
            return None;
        };
        Some(copy_preloaded_block(
            preloaded,
            self.channels,
            &mut self.cursor_frame,
            self.artifact.frames_written,
            out_l,
            out_r,
        ))
    }

    /// Rewind frozen playback to frame zero.
    pub fn rewind_frozen(&mut self) {
        self.cursor_frame = 0;
    }

    /// Seek frozen playback to an absolute frame.
    pub fn seek_frozen_frame(&mut self, frame: u64) {
        self.cursor_frame = frame.min(self.artifact.frames_written);
    }

    /// Current frozen playback cursor in frames.
    pub fn frozen_cursor_frame(&self) -> u64 {
        self.cursor_frame
    }

    /// Re-read the cache WAV and verify its format, length, and SHA-256 digest.
    pub fn verify_cache_integrity(&self) -> Result<(), TrackFreezeError> {
        let path = &self.artifact.wav_path;
        let reader = WavReader::open(path).map_err(|err| {
            TrackFreezeError::CacheIntegrity(format!("cannot open frozen WAV: {err}"))
        })?;
        let format = reader.format();
        if format.sample_rate != self.artifact.provenance.sample_rate {
            return Err(TrackFreezeError::CacheIntegrity(format!(
                "sample rate {} does not match provenance {}",
                format.sample_rate, self.artifact.provenance.sample_rate
            )));
        }
        if format.channels != self.channels {
            return Err(TrackFreezeError::CacheIntegrity(format!(
                "channel count {} does not match frozen track {}",
                format.channels, self.channels
            )));
        }
        if format.total_frames != self.artifact.frames_written {
            return Err(TrackFreezeError::CacheIntegrity(format!(
                "frame count {} does not match artifact {}",
                format.total_frames, self.artifact.frames_written
            )));
        }
        let actual = sha256_file(path).map_err(|err| {
            TrackFreezeError::CacheIntegrity(format!("cannot hash frozen WAV: {err}"))
        })?;
        if actual != self.artifact.pcm_sha256 {
            return Err(TrackFreezeError::CacheIntegrity(
                "frozen WAV SHA-256 does not match artifact digest".to_string(),
            ));
        }
        Ok(())
    }

    /// Restore the exact parked live graph, applying the configured cleanup policy.
    pub fn unfreeze(self) -> ExecutionPlan {
        let FrozenTrack {
            cleanup_policy,
            parked_plan,
            reader,
            mut lease,
            ..
        } = self;
        drop(reader);
        lease.release(cleanup_policy == FreezeCleanupPolicy::DeleteCache);
        let mut plan = parked_plan;
        plan.reset_processing();
        plan
    }

    /// Restore the parked live graph with an explicit cleanup policy.
    pub fn unfreeze_with_policy(self, policy: FreezeCleanupPolicy) -> ExecutionPlan {
        let mut handle = self;
        handle.cleanup_policy = policy;
        handle.unfreeze()
    }
}

/// Freeze a live plan into a cache directory and return a playback handle.
pub fn freeze_track(
    track_id: &str,
    live_plan: ExecutionPlan,
    graph_digest: impl AsRef<[u8]>,
    config: &OfflineBounceConfig,
    events: &[(u64, EventKind)],
    cache_dir: impl AsRef<Path>,
) -> Result<FrozenTrack, TrackFreezeError> {
    FrozenTrack::freeze(track_id, live_plan, graph_digest, config, events, cache_dir)
}

/// First-class [`NativeProcessor`] freeze/unfreeze handle: renders a prepared
/// `GraphWorkspace` / `NativeProject` processor (including explicit node-targeted
/// MIDI events, `TimelineAutomationRamp`s, PDC, and tail capture) to a
/// content-addressed cache WAV, parks the live `NativeProcessor`, streams frozen
/// blocks with zero DSP cost, and unfreezes losslessly back to the `NativeProcessor`.
pub struct FrozenProcessor {
    pub artifact: FrozenTrackArtifact,
    pub cleanup_policy: FreezeCleanupPolicy,
    parked_processor: NativeProcessor,
    reader: WavReader,
    lease: CacheLease,
    cursor_frame: u64,
    channels: u16,
    scratch: Vec<f32>,
    preloaded_pcm: Option<Vec<f32>>,
}

impl Deref for FrozenProcessor {
    type Target = FrozenTrackArtifact;

    fn deref(&self) -> &Self::Target {
        &self.artifact
    }
}

impl FrozenProcessor {
    #[allow(clippy::too_many_arguments)]
    pub fn freeze(
        track_id: &str,
        mut processor: NativeProcessor,
        graph_digest: impl AsRef<[u8]>,
        config: &OfflineBounceConfig,
        events: &[TimelineMidiEvent],
        ramps: &[TimelineAutomationRamp],
        pool: Option<&AudioWorkerPool>,
        cache_dir: impl AsRef<Path>,
    ) -> Result<Self, TrackFreezeError> {
        config.validate().map_err(|message| {
            TrackFreezeError::Bounce(OfflineBounceError::InvalidConfig(message))
        })?;
        let sanitized_id =
            sanitize_file_component(track_id).map_err(TrackFreezeError::InvalidTrackId)?;
        let cache_dir = cache_dir.as_ref();
        fs::create_dir_all(cache_dir)?;

        let sequence = NEXT_FREEZE_TEMP.fetch_add(1, Ordering::Relaxed);
        let temp_path = cache_dir.join(format!(
            ".manifold-freeze-proc-{}-{sequence}.wav",
            std::process::id()
        ));
        let report = OfflineRenderer::bounce_processor_to_wav(
            &mut processor,
            config,
            events,
            ramps,
            pool,
            &temp_path,
            None,
        )?;

        let provenance = FreezeProvenance::compute_for_timeline(
            track_id,
            &graph_digest,
            events,
            ramps,
            config.tempo_map.as_ref(),
            config.sample_rate,
            config.channels,
            config.duration_frames,
            report.tail_frames_written,
            report.pdc_trimmed_frames,
            config.encoding,
        );
        let short_sha = short_hex(&provenance.provenance_sha256);
        let final_path = cache_dir.join(format!("{sanitized_id}-{short_sha}.wav"));
        let mut lease =
            CacheLease::publish_and_acquire(&temp_path, &final_path, &report.pcm_sha256)?;

        let reader = match WavReader::open(&final_path) {
            Ok(reader) => reader,
            Err(err) => {
                lease.release(true);
                return Err(TrackFreezeError::Stream(err));
            }
        };
        let format = reader.format();
        if format.sample_rate != config.sample_rate
            || format.channels != config.channels
            || format.total_frames != report.frames_written
        {
            drop(reader);
            lease.release(true);
            return Err(TrackFreezeError::CacheIntegrity(
                "frozen WAV format does not match the bounce report".to_string(),
            ));
        }

        processor.reset_processing();
        let artifact = FrozenTrackArtifact {
            track_id: track_id.to_string(),
            wav_path: final_path,
            provenance,
            frames_written: report.frames_written,
            tail_frames: report.tail_frames_written,
            pcm_sha256: report.pcm_sha256,
            peaks: report.peaks,
        };
        Ok(Self {
            artifact,
            cleanup_policy: FreezeCleanupPolicy::KeepCache,
            parked_processor: processor,
            reader,
            lease,
            cursor_frame: 0,
            channels: config.channels,
            scratch: Vec::new(),
            preloaded_pcm: None,
        })
    }

    pub fn with_cleanup_policy(mut self, policy: FreezeCleanupPolicy) -> Self {
        self.cleanup_policy = policy;
        self
    }

    pub fn artifact(&self) -> &FrozenTrackArtifact {
        &self.artifact
    }

    pub fn parked_processor(&self) -> &NativeProcessor {
        &self.parked_processor
    }

    /// Stream the next frozen stereo block from the cache WAV.
    ///
    /// When [`Self::preload_for_rt`] has been called, samples are copied from
    /// the preloaded in-memory PCM with zero disk I/O and zero heap allocation.
    /// Otherwise this method falls back to the disk-backed `WavReader` path,
    /// which performs synchronous file I/O and may resize the scratch buffer,
    /// so it is not safe for a real-time audio callback.
    pub fn read_frozen_block(
        &mut self,
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) -> Result<usize, TrackFreezeError> {
        let frames = out_l.len().min(out_r.len());
        if frames == 0 {
            return Ok(0);
        }
        if let Some(preloaded) = self.preloaded_pcm.as_deref() {
            return Ok(copy_preloaded_block(
                preloaded,
                self.channels,
                &mut self.cursor_frame,
                self.artifact.frames_written,
                out_l,
                out_r,
            ));
        }
        let channels = usize::from(self.channels);
        let needed = frames * channels;
        if self.scratch.len() < needed {
            self.scratch.resize(needed, 0.0);
        }
        let got = self
            .reader
            .read_interleaved(self.cursor_frame, &mut self.scratch[..needed])?;
        if channels == 1 {
            for index in 0..got {
                let sample = self.scratch[index];
                out_l[index] = sample;
                out_r[index] = sample;
            }
        } else {
            for index in 0..got {
                out_l[index] = self.scratch[index * 2];
                out_r[index] = self.scratch[index * 2 + 1];
            }
        }
        out_l[got..frames].fill(0.0);
        out_r[got..frames].fill(0.0);
        self.cursor_frame += got as u64;
        Ok(got)
    }

    /// Preload the cached WAV PCM into memory before playback starts.
    ///
    /// Call this off the audio thread. After it succeeds,
    /// [`Self::read_frozen_block_rt`] and [`Self::read_frozen_block`] read only
    /// from RAM with zero disk I/O and zero heap allocation.
    pub fn preload_for_rt(&mut self) -> Result<(), TrackFreezeError> {
        if self.preloaded_pcm.is_some() {
            return Ok(());
        }
        let pcm = preload_track_pcm(
            &mut self.reader,
            self.channels,
            self.artifact.frames_written,
        )?;
        self.preloaded_pcm = Some(pcm);
        Ok(())
    }

    /// True when [`Self::preload_for_rt`] has populated the in-memory PCM.
    pub fn is_preloaded_for_rt(&self) -> bool {
        self.preloaded_pcm.is_some()
    }

    /// RT-safe frozen block read backed exclusively by the preloaded PCM.
    ///
    /// Returns `None` without reading a file or allocating if
    /// [`Self::preload_for_rt`] was not called; the output buffers are zeroed
    /// in that case. When preloaded, returns `Some(frames_read)` (which may be
    /// `0` at end of file) with the same sample layout as
    /// [`Self::read_frozen_block`].
    pub fn read_frozen_block_rt(&mut self, out_l: &mut [f32], out_r: &mut [f32]) -> Option<usize> {
        let Some(preloaded) = self.preloaded_pcm.as_deref() else {
            out_l.fill(0.0);
            out_r.fill(0.0);
            return None;
        };
        Some(copy_preloaded_block(
            preloaded,
            self.channels,
            &mut self.cursor_frame,
            self.artifact.frames_written,
            out_l,
            out_r,
        ))
    }

    pub fn rewind_frozen(&mut self) {
        self.cursor_frame = 0;
    }

    pub fn seek_frozen_frame(&mut self, frame: u64) {
        self.cursor_frame = frame.min(self.artifact.frames_written);
    }

    pub fn frozen_cursor_frame(&self) -> u64 {
        self.cursor_frame
    }

    pub fn verify_cache_integrity(&self) -> Result<(), TrackFreezeError> {
        let path = &self.artifact.wav_path;
        let reader = WavReader::open(path).map_err(|err| {
            TrackFreezeError::CacheIntegrity(format!("cannot open frozen WAV: {err}"))
        })?;
        let format = reader.format();
        if format.sample_rate != self.artifact.provenance.sample_rate
            || format.channels != self.channels
            || format.total_frames != self.artifact.frames_written
        {
            return Err(TrackFreezeError::CacheIntegrity(
                "frozen WAV header does not match artifact provenance".to_string(),
            ));
        }
        let actual = sha256_file(path).map_err(|err| {
            TrackFreezeError::CacheIntegrity(format!("cannot hash frozen WAV: {err}"))
        })?;
        if actual != self.artifact.pcm_sha256 {
            return Err(TrackFreezeError::CacheIntegrity(
                "frozen WAV SHA-256 does not match artifact digest".to_string(),
            ));
        }
        Ok(())
    }

    pub fn unfreeze(self) -> NativeProcessor {
        let FrozenProcessor {
            cleanup_policy,
            mut parked_processor,
            reader,
            mut lease,
            ..
        } = self;
        drop(reader);
        lease.release(cleanup_policy == FreezeCleanupPolicy::DeleteCache);
        parked_processor.reset_processing();
        parked_processor
    }

    pub fn unfreeze_with_policy(self, policy: FreezeCleanupPolicy) -> NativeProcessor {
        let mut handle = self;
        handle.cleanup_policy = policy;
        handle.unfreeze()
    }
}

fn preload_track_pcm(
    reader: &mut WavReader,
    channels: u16,
    frames_written: u64,
) -> Result<Vec<f32>, TrackFreezeError> {
    let frames = usize::try_from(frames_written).map_err(|_| {
        TrackFreezeError::CacheIntegrity("frozen WAV is too long to preload".to_string())
    })?;
    let channels_usize = usize::from(channels);
    let sample_count = frames.checked_mul(channels_usize).ok_or_else(|| {
        TrackFreezeError::CacheIntegrity("frozen WAV sample count overflow".to_string())
    })?;
    let mut pcm = Vec::new();
    pcm.try_reserve_exact(sample_count).map_err(|_| {
        TrackFreezeError::CacheIntegrity("frozen PCM preload allocation failed".to_string())
    })?;
    pcm.resize(sample_count, 0.0);
    let mut cursor = 0u64;
    while cursor < frames_written {
        let offset = cursor as usize * channels_usize;
        let read = reader.read_interleaved(cursor, &mut pcm[offset..])?;
        if read == 0 {
            break;
        }
        cursor += read as u64;
    }
    if cursor != frames_written {
        return Err(TrackFreezeError::CacheIntegrity(format!(
            "frozen WAV contains {cursor} frames, expected {frames_written}"
        )));
    }
    Ok(pcm)
}

fn copy_preloaded_block(
    preloaded: &[f32],
    channels: u16,
    cursor_frame: &mut u64,
    frames_written: u64,
    out_l: &mut [f32],
    out_r: &mut [f32],
) -> usize {
    let frames = out_l.len().min(out_r.len());
    if frames == 0 {
        return 0;
    }
    let channels = usize::from(channels);
    let cursor = *cursor_frame;
    let available = frames_written.saturating_sub(cursor);
    let got = frames.min(available as usize);
    let start = cursor as usize * channels;
    if channels == 1 {
        for index in 0..got {
            let sample = preloaded[start + index];
            out_l[index] = sample;
            out_r[index] = sample;
        }
    } else {
        for index in 0..got {
            let base = start + index * channels;
            out_l[index] = preloaded[base];
            out_r[index] = preloaded[base + 1];
        }
    }
    out_l[got..frames].fill(0.0);
    out_r[got..frames].fill(0.0);
    *cursor_frame = cursor + got as u64;
    got
}

fn hash_timeline_events_and_ramps(
    events: &[TimelineMidiEvent],
    ramps: &[TimelineAutomationRamp],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update((events.len() as u64).to_le_bytes());
    for ev in events {
        hasher.update(ev.sample.to_le_bytes());
        hasher.update(ev.node.to_le_bytes());
        hash_event_kind(&mut hasher, ev.kind);
    }
    hasher.update((ramps.len() as u64).to_le_bytes());
    for ramp in ramps {
        hasher.update(ramp.start_sample.to_le_bytes());
        hasher.update(ramp.end_sample.to_le_bytes());
        hasher.update(ramp.id.to_le_bytes());
        hasher.update(ramp.start_normalized.to_bits().to_le_bytes());
        hasher.update(ramp.end_normalized.to_bits().to_le_bytes());
        hasher.update([ramp.curve as u8]);
    }
    hasher.finalize().into()
}

fn short_hex(digest: &[u8; 32]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    )
}

fn encoding_tag(encoding: SampleEncoding) -> u8 {
    match encoding {
        SampleEncoding::Pcm16 => 0,
        SampleEncoding::Pcm24 => 1,
        SampleEncoding::Float32 => 2,
    }
}

fn hash_len_prefixed(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update((bytes.len() as u64).to_le_bytes());
    hasher.update(bytes);
}

fn hash_events(events: &[(u64, EventKind)]) -> [u8; 32] {
    let mut sorted = events.to_vec();
    sorted.sort_by_key(|(offset, _)| *offset);
    let mut hasher = Sha256::new();
    hasher.update(b"manifold-freeze-events-v1");
    hasher.update((sorted.len() as u64).to_le_bytes());
    for (offset, kind) in sorted {
        hasher.update(offset.to_le_bytes());
        hash_event_kind(&mut hasher, kind);
    }
    hasher.finalize().into()
}

fn hash_tempo_map(map: &TempoMap) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"manifold-freeze-tempo-map-v1");
    // TempoMap exposes immutable queries but not its authored point list; its
    // derived Debug representation contains the complete normalized segments.
    let representation = format!("{map:?}");
    hash_len_prefixed(&mut hasher, representation.as_bytes());
    hasher.finalize().into()
}

fn hash_event_kind(hasher: &mut Sha256, kind: EventKind) {
    match kind {
        EventKind::NoteOn {
            channel,
            note,
            velocity,
        } => {
            hasher.update([1u8, channel, note, velocity]);
        }
        EventKind::NoteOff { channel, note } => {
            hasher.update([2u8, channel, note]);
        }
        EventKind::NoteOnId {
            channel,
            note,
            note_id,
            velocity,
        } => {
            hasher.update([3u8, channel, note]);
            hasher.update(note_id.to_le_bytes());
            hasher.update(velocity.to_bits().to_le_bytes());
        }
        EventKind::NoteOffId {
            channel,
            note,
            note_id,
        } => {
            hasher.update([4u8, channel, note]);
            hasher.update(note_id.to_le_bytes());
        }
        EventKind::AllNotesOff => hasher.update([5u8]),
        EventKind::Panic => hasher.update([6u8]),
        EventKind::PitchBend { channel, value } => {
            hasher.update([7u8, channel]);
            hasher.update(value.to_le_bytes());
        }
        EventKind::ControlChange {
            channel,
            controller,
            value,
        } => {
            hasher.update([8u8, channel, controller, value]);
        }
        EventKind::ChannelPressure { channel, pressure } => {
            hasher.update([9u8, channel, pressure]);
        }
        EventKind::PolyPressure {
            channel,
            note,
            pressure,
        } => {
            hasher.update([10u8, channel, note, pressure]);
        }
        EventKind::NoteExpressionId {
            channel,
            note,
            note_id,
            expression_id,
            value,
        } => {
            hasher.update([13u8, channel, note]);
            hasher.update(note_id.to_le_bytes());
            hasher.update(expression_id.to_le_bytes());
            hasher.update(value.to_bits().to_le_bytes());
        }
        EventKind::NoteExpression {
            channel,
            note,
            expression_id,
            value,
        } => {
            hasher.update([11u8, channel, note]);
            hasher.update(expression_id.to_le_bytes());
            hasher.update(value.to_bits().to_le_bytes());
        }
        EventKind::Control { index, value } => {
            hasher.update([12u8, index]);
            hasher.update(value.to_bits().to_le_bytes());
        }
        _ => {
            hasher.update([255u8]);
            let representation = format!("{kind:?}");
            hash_len_prefixed(hasher, representation.as_bytes());
        }
    }
}
