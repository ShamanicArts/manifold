//! Incremental multi-LOD streaming waveform peak cache.
//!
//! The cache never retains raw PCM. Each LOD level stores fixed-size
//! [`PeakBin`] aggregates (min, max, RMS energy, sample count) that are updated
//! incrementally as frames arrive, so the memory footprint depends only on the
//! number of bins rather than the full audio length.

use crate::backend::{StreamError, StreamReadBackend};

/// Number of hierarchical LOD levels kept by [`StreamingPeakCache`].
pub const PEAK_LOD_LEVELS: usize = 4;
/// Factor between adjacent LOD bin sizes (256 -> 1024 -> 4096 -> 16384).
pub const PEAK_LOD_FACTOR: usize = 4;
/// Bounded scratch chunk size used by [`StreamingPeakCache::from_backend`].
const OFFLINE_CHUNK_FRAMES: usize = 4096;

/// Aggregate statistics for one waveform bin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PeakBin {
    pub min: f32,
    pub max: f32,
    pub rms_sq_sum: f64,
    pub count: u32,
}

impl Default for PeakBin {
    fn default() -> Self {
        Self::new()
    }
}

impl PeakBin {
    /// Creates an empty bin.
    pub fn new() -> Self {
        Self {
            min: f32::INFINITY,
            max: f32::NEG_INFINITY,
            rms_sq_sum: 0.0,
            count: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Root-mean-square amplitude of the samples accumulated in this bin.
    pub fn rms(&self) -> f32 {
        if self.count == 0 {
            0.0
        } else {
            (self.rms_sq_sum / f64::from(self.count)).sqrt() as f32
        }
    }

    /// Largest absolute sample magnitude in this bin.
    pub fn peak(&self) -> f32 {
        if self.count == 0 {
            0.0
        } else {
            self.min.abs().max(self.max.abs())
        }
    }

    fn merge_samples(&mut self, min: f32, max: f32, rms_sq_sum: f64, count: u32) {
        if min < self.min {
            self.min = min;
        }
        if max > self.max {
            self.max = max;
        }
        self.rms_sq_sum += rms_sq_sum;
        self.count = self.count.saturating_add(count);
    }
}

/// One summary bin returned by [`StreamingPeakCache::query_range`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PeakSummary {
    pub start_frame: u64,
    pub end_frame: u64,
    pub min: f32,
    pub max: f32,
    pub rms: f32,
}

impl PeakSummary {
    /// Largest absolute sample magnitude in this summary.
    pub fn peak(&self) -> f32 {
        self.min.abs().max(self.max.abs())
    }
}

#[derive(Debug, Clone)]
struct PeakLod {
    frames_per_bin: usize,
    bins: Vec<PeakBin>,
}

/// Streaming multi-LOD min/max/RMS waveform cache.
#[derive(Debug, Clone)]
pub struct StreamingPeakCache {
    channels: usize,
    base_frames_per_bin: usize,
    frames_seen: u64,
    lods: Vec<PeakLod>,
}

fn sanitize_sample(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}

impl StreamingPeakCache {
    /// Creates an empty cache for `channels` interleaved channels.
    ///
    /// `base_frames_per_bin` is the finest bin size; subsequent LOD levels
    /// multiply it by [`PEAK_LOD_FACTOR`].
    pub fn new(channels: usize, base_frames_per_bin: usize) -> Result<Self, StreamError> {
        if channels == 0 {
            return Err(StreamError::InvalidFormat(
                "peak cache needs at least one channel".to_string(),
            ));
        }
        if base_frames_per_bin == 0 {
            return Err(StreamError::InvalidFormat(
                "base_frames_per_bin must be greater than zero".to_string(),
            ));
        }
        let mut lods = Vec::with_capacity(PEAK_LOD_LEVELS);
        let mut frames_per_bin = base_frames_per_bin;
        for _ in 0..PEAK_LOD_LEVELS {
            lods.push(PeakLod {
                frames_per_bin,
                bins: Vec::new(),
            });
            frames_per_bin = frames_per_bin
                .checked_mul(PEAK_LOD_FACTOR)
                .ok_or_else(|| StreamError::InvalidFormat("peak LOD size overflow".to_string()))?;
        }
        Ok(Self {
            channels,
            base_frames_per_bin,
            frames_seen: 0,
            lods,
        })
    }

    /// Scans a backend sequentially in bounded chunks without holding the full
    /// PCM file in memory.
    pub fn from_backend<B: StreamReadBackend>(
        backend: &mut B,
        base_frames_per_bin: usize,
    ) -> Result<Self, StreamError> {
        let format = backend.format();
        let channels = usize::from(format.channels);
        let mut cache = Self::new(channels, base_frames_per_bin)?;
        let scratch_len = OFFLINE_CHUNK_FRAMES
            .checked_mul(channels)
            .ok_or(StreamError::BudgetExceeded)?;
        let mut scratch = vec![0.0f32; scratch_len];
        let total_frames = format.total_frames;
        let mut cursor = 0u64;
        loop {
            if total_frames > 0 && cursor >= total_frames {
                break;
            }
            let want = if total_frames > 0 {
                ((total_frames - cursor) as usize).min(OFFLINE_CHUNK_FRAMES)
            } else {
                OFFLINE_CHUNK_FRAMES
            };
            if want == 0 {
                break;
            }
            let got = backend.read_interleaved(cursor, &mut scratch[..want * channels])?;
            if got == 0 {
                break;
            }
            let got = got.min(want);
            cache.push_interleaved(&scratch[..got * channels]);
            cursor = cursor.wrapping_add(got as u64);
        }
        Ok(cache)
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn base_frames_per_bin(&self) -> usize {
        self.base_frames_per_bin
    }

    /// Total frames pushed into the cache so far.
    pub fn total_frames(&self) -> u64 {
        self.frames_seen
    }

    /// Number of LOD levels.
    pub fn lod_count(&self) -> usize {
        self.lods.len()
    }

    /// Frames represented by one bin at `level`, if the level exists.
    pub fn frames_per_bin(&self, level: usize) -> Option<usize> {
        self.lods.get(level).map(|lod| lod.frames_per_bin)
    }

    /// Read-only access to the bins of one LOD level.
    pub fn lod_bins(&self, level: usize) -> Option<&[PeakBin]> {
        self.lods.get(level).map(|lod| lod.bins.as_slice())
    }

    /// Pushes complete interleaved frames. A trailing partial frame is ignored.
    pub fn push_interleaved(&mut self, interleaved: &[f32]) {
        let channels = self.channels;
        let frames = interleaved.len() / channels;
        if frames == 0 {
            return;
        }
        for frame in 0..frames {
            let base = frame * channels;
            let mut min = f32::INFINITY;
            let mut max = f32::NEG_INFINITY;
            let mut sq_sum = 0.0f64;
            for &raw in &interleaved[base..base + channels] {
                let sample = sanitize_sample(raw);
                if sample < min {
                    min = sample;
                }
                if sample > max {
                    max = sample;
                }
                sq_sum += f64::from(sample) * f64::from(sample);
            }
            self.push_frame_aggregate(min, max, sq_sum, channels as u32);
        }
    }

    /// Pushes up to `frames` planar frames.
    pub fn push_planar(&mut self, planar: &[&[f32]], frames: usize) {
        let channels = self.channels;
        if planar.len() != channels {
            return;
        }
        let max_frames = planar
            .iter()
            .map(|channel| channel.len())
            .min()
            .unwrap_or(0);
        let frames = frames.min(max_frames);
        if frames == 0 {
            return;
        }
        for frame in 0..frames {
            let mut min = f32::INFINITY;
            let mut max = f32::NEG_INFINITY;
            let mut sq_sum = 0.0f64;
            for channel in planar {
                let sample = sanitize_sample(channel[frame]);
                if sample < min {
                    min = sample;
                }
                if sample > max {
                    max = sample;
                }
                sq_sum += f64::from(sample) * f64::from(sample);
            }
            self.push_frame_aggregate(min, max, sq_sum, channels as u32);
        }
    }

    fn push_frame_aggregate(&mut self, min: f32, max: f32, sq_sum: f64, sample_count: u32) {
        let frame_index = self.frames_seen;
        for lod in &mut self.lods {
            let bin_index = (frame_index / lod.frames_per_bin as u64) as usize;
            if bin_index >= lod.bins.len() {
                lod.bins.resize(bin_index + 1, PeakBin::new());
            }
            lod.bins[bin_index].merge_samples(min, max, sq_sum, sample_count);
        }
        self.frames_seen = frame_index.wrapping_add(1);
    }

    /// Fills `out` with waveform summaries covering `[start_frame, end_frame)`.
    ///
    /// The coarsest LOD whose `frames_per_bin <= (end - start) / target_bins`
    /// is selected; if even the base LOD is coarser than that, the base LOD is
    /// used. Summary bins are aligned to the selected LOD's bin grid.
    pub fn query_range(
        &self,
        start_frame: u64,
        end_frame: u64,
        target_bins: usize,
        out: &mut Vec<PeakSummary>,
    ) {
        out.clear();
        let total = self.frames_seen;
        let start = start_frame.min(total);
        let end = end_frame.min(total);
        if end <= start {
            return;
        }
        let range = end - start;
        let target = target_bins.max(1) as u64;
        let max_frames_per_bin = (range / target).max(1);
        let mut chosen = 0usize;
        for (level, lod) in self.lods.iter().enumerate() {
            if lod.frames_per_bin as u64 <= max_frames_per_bin {
                chosen = level;
            } else {
                break;
            }
        }
        let lod = &self.lods[chosen];
        let frames_per_bin = lod.frames_per_bin as u64;
        let first_bin = start / frames_per_bin;
        let last_bin_exclusive = end.saturating_add(frames_per_bin - 1) / frames_per_bin;
        let last_bin_exclusive = last_bin_exclusive.min(lod.bins.len() as u64);
        for bin_index in first_bin..last_bin_exclusive {
            let bin = &lod.bins[bin_index as usize];
            if bin.count == 0 {
                continue;
            }
            let bin_start = bin_index * frames_per_bin;
            let bin_end = ((bin_index + 1) * frames_per_bin).min(total);
            out.push(PeakSummary {
                start_frame: bin_start,
                end_frame: bin_end,
                min: bin.min,
                max: bin.max,
                rms: bin.rms(),
            });
        }
    }
}
