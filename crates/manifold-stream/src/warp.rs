//! Real-time-safe beat-grid warping coupled to Manifold's transport map.
//!
//! [`WarpMap`] turns musical beat positions into source-frame positions using a
//! validated, strictly monotonic marker table. [`WarpEngine`] renders planar
//! mono/stereo audio from any source slice in one of two modes:
//!
//! - [`WarpMode::Varispeed`]: 4-point cubic Hermite interpolation following
//!   [`TransportSpan::ppq_at_frame`], exact across tempo ramps and loop wraps.
//! - [`WarpMode::Wsola`]: Waveform Similarity Overlap-Add with periodic Hann
//!   windows, 50% overlap, normalized cross-correlation search within a bounded
//!   tolerance radius, and pitch preservation.
//!
//! All storage is allocated in [`WarpEngine::new`]; `process_block` performs
//! zero heap allocations, locks, or I/O.

use std::f64::consts::TAU;
use std::fmt;

use manifold_node::TransportSpan;

/// Default WSOLA synthesis window in frames.
pub const WSOLA_WINDOW_FRAMES: usize = 1024;
/// Default WSOLA synthesis hop (`window / 2`).
pub const WSOLA_HOP_FRAMES: usize = WSOLA_WINDOW_FRAMES / 2;
/// Default WSOLA phase-search half-width in source frames.
pub const WSOLA_SEARCH_RADIUS: usize = 256;

/// One beat-to-source anchor in a [`WarpMap`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WarpMarker {
    /// Musical position in quarter-note beats (PPQ).
    pub beat: f64,
    /// Source position in frames.
    pub source_frame: f64,
}

/// Validation or processing error for [`WarpMap`] and [`WarpEngine`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarpError {
    /// A marker coordinate is NaN or infinite.
    NonFinite,
    /// Fewer than two markers were supplied to [`WarpMap::new`].
    TooFewMarkers,
    /// Marker beats are not strictly increasing (or the first is negative).
    NonMonotonicBeat,
    /// Marker source frames are not strictly increasing.
    NonMonotonicSource,
    /// A source-frame marker lies outside `[0, total_source_frames]`.
    OutOfBounds,
    /// Native BPM is non-finite or not positive.
    InvalidBpm,
    /// Sample rate is non-finite or not positive.
    InvalidSampleRate,
    /// Channel count is outside the supported `1..=2` range.
    InvalidChannels,
    /// Frame count is zero, negative, or exceeds the prepared capacity.
    InvalidFrames,
    /// Output slice is shorter than the requested frame count.
    InvalidBuffer,
}

impl fmt::Display for WarpError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFinite => write!(formatter, "warp value is not finite"),
            Self::TooFewMarkers => write!(formatter, "warp map needs at least two markers"),
            Self::NonMonotonicBeat => write!(formatter, "warp markers must be beat-monotonic"),
            Self::NonMonotonicSource => {
                write!(formatter, "warp markers must be source-monotonic")
            }
            Self::OutOfBounds => write!(formatter, "warp marker lies outside source bounds"),
            Self::InvalidBpm => write!(formatter, "native BPM must be finite and positive"),
            Self::InvalidSampleRate => {
                write!(formatter, "sample rate must be finite and positive")
            }
            Self::InvalidChannels => write!(formatter, "warp engine supports 1 or 2 channels"),
            Self::InvalidFrames => write!(formatter, "warp frame count is invalid"),
            Self::InvalidBuffer => write!(formatter, "warp output buffer is too short"),
        }
    }
}

impl std::error::Error for WarpError {}

/// Validated piecewise-linear beat <-> source-frame map.
#[derive(Clone, Debug, PartialEq)]
pub struct WarpMap {
    markers: Vec<WarpMarker>,
    total_source_frames: u64,
}

impl WarpMap {
    /// Validates and builds a marker map.
    ///
    /// Markers must be finite, strictly increasing in both `beat` and
    /// `source_frame`, source frames must lie in `[0, total_source_frames]`,
    /// and at least two markers are required.
    pub fn new(markers: Vec<WarpMarker>, total_source_frames: u64) -> Result<Self, WarpError> {
        if markers.len() < 2 {
            return Err(WarpError::TooFewMarkers);
        }
        if total_source_frames == 0 {
            return Err(WarpError::OutOfBounds);
        }
        let total = total_source_frames as f64;
        for (index, marker) in markers.iter().enumerate() {
            if !marker.beat.is_finite() || !marker.source_frame.is_finite() {
                return Err(WarpError::NonFinite);
            }
            if marker.beat < 0.0 {
                return Err(WarpError::NonMonotonicBeat);
            }
            if marker.source_frame < 0.0 || marker.source_frame > total {
                return Err(WarpError::OutOfBounds);
            }
            if index > 0 {
                let previous = markers[index - 1];
                if marker.beat <= previous.beat {
                    return Err(WarpError::NonMonotonicBeat);
                }
                if marker.source_frame <= previous.source_frame {
                    return Err(WarpError::NonMonotonicSource);
                }
            }
        }
        Ok(Self {
            markers,
            total_source_frames,
        })
    }

    /// Builds an identity beat grid anchored to `native_bpm` at
    /// `source_sample_rate`.
    ///
    /// When driven by a constant `native_bpm` transport, the map reproduces
    /// the source at exactly 1.0x speed.
    pub fn from_bpm(
        native_bpm: f64,
        source_sample_rate: f64,
        total_source_frames: u64,
    ) -> Result<Self, WarpError> {
        if !native_bpm.is_finite() || native_bpm <= 0.0 {
            return Err(WarpError::InvalidBpm);
        }
        if !source_sample_rate.is_finite() || source_sample_rate <= 0.0 {
            return Err(WarpError::InvalidSampleRate);
        }
        if total_source_frames == 0 {
            return Err(WarpError::OutOfBounds);
        }
        let beat_end = total_source_frames as f64 * native_bpm / (60.0 * source_sample_rate);
        if !beat_end.is_finite() || beat_end <= 0.0 {
            return Err(WarpError::InvalidFrames);
        }
        Self::new(
            vec![
                WarpMarker {
                    beat: 0.0,
                    source_frame: 0.0,
                },
                WarpMarker {
                    beat: beat_end,
                    source_frame: total_source_frames as f64,
                },
            ],
            total_source_frames,
        )
    }

    /// Marker slice in strictly increasing beat order.
    pub fn markers(&self) -> &[WarpMarker] {
        &self.markers
    }

    /// Total source frames used for validation.
    pub fn total_source_frames(&self) -> u64 {
        self.total_source_frames
    }

    #[inline]
    fn segment_for_beat(&self, beat: f64) -> usize {
        let last = self.markers.len() - 1;
        if !beat.is_finite() || beat <= self.markers[0].beat {
            return 0;
        }
        if beat >= self.markers[last].beat {
            return last - 1;
        }
        let upper = self.markers.partition_point(|m| m.beat <= beat);
        upper.saturating_sub(1).min(last - 1)
    }

    #[inline]
    fn segment_for_frame(&self, frame: f64) -> usize {
        let last = self.markers.len() - 1;
        if !frame.is_finite() || frame <= self.markers[0].source_frame {
            return 0;
        }
        if frame >= self.markers[last].source_frame {
            return last - 1;
        }
        let upper = self.markers.partition_point(|m| m.source_frame <= frame);
        upper.saturating_sub(1).min(last - 1)
    }

    /// Maps a beat position to a source frame position in O(log N), clamping
    /// to the marker range.
    #[inline]
    pub fn beat_to_source_frame(&self, beat: f64) -> f64 {
        if !beat.is_finite() {
            return self.markers[0].source_frame;
        }
        let last = self.markers.len() - 1;
        if beat <= self.markers[0].beat {
            return self.markers[0].source_frame;
        }
        if beat >= self.markers[last].beat {
            return self.markers[last].source_frame;
        }
        // Find the lower marker [i] with markers[i].beat <= beat < markers[i + 1].
        let upper = self.markers.partition_point(|m| m.beat <= beat);
        let index = upper.saturating_sub(1).min(last - 1);
        let a = self.markers[index];
        let b = self.markers[index + 1];
        let span = b.beat - a.beat;
        if span <= 0.0 {
            return a.source_frame;
        }
        let t = (beat - a.beat) / span;
        let frame = a.source_frame + (b.source_frame - a.source_frame) * t;
        if frame.is_finite() {
            frame.clamp(0.0, self.total_source_frames as f64)
        } else {
            a.source_frame
        }
    }

    /// Maps a source frame position back to a beat position in O(log N),
    /// clamping to the marker range.
    #[inline]
    pub fn source_frame_to_beat(&self, frame: f64) -> f64 {
        if !frame.is_finite() {
            return self.markers[0].beat;
        }
        let last = self.markers.len() - 1;
        if frame <= self.markers[0].source_frame {
            return self.markers[0].beat;
        }
        if frame >= self.markers[last].source_frame {
            return self.markers[last].beat;
        }
        let index = self.segment_for_frame(frame).min(last - 1);
        let a = self.markers[index];
        let b = self.markers[index + 1];
        let span = b.source_frame - a.source_frame;
        if span <= 0.0 {
            return a.beat;
        }
        let t = (frame - a.source_frame) / span;
        let beat = a.beat + (b.beat - a.beat) * t;
        if beat.is_finite() {
            beat.max(0.0)
        } else {
            a.beat
        }
    }

    /// Instantaneous local warp slope in source frames per beat.
    #[inline]
    pub fn source_frames_per_beat(&self, beat: f64) -> f64 {
        let index = self.segment_for_beat(beat);
        let a = self.markers[index];
        let b = self.markers[index + 1];
        let span = b.beat - a.beat;
        if span > 0.0 {
            let slope = (b.source_frame - a.source_frame) / span;
            if slope.is_finite() { slope } else { 0.0 }
        } else {
            0.0
        }
    }
}

/// Warping algorithm used by [`WarpEngine`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarpMode {
    /// 4-point cubic Hermite varispeed following the beat map.
    Varispeed,
    /// Waveform Similarity Overlap-Add pitch-preserving time stretch.
    Wsola,
}

/// Preallocated real-time beat warp processor.
pub struct WarpEngine {
    channels: usize,
    sample_rate: f64,
    max_frames: usize,
    window_size: usize,
    hop: usize,
    search_radius: usize,
    ring_frames: usize,
    window: Vec<f32>,
    ola: Vec<f32>,
    next_synthesis_frame: u64,
    emit_frame: u64,
    prev_source_start: f64,
    has_prev_source: bool,
    last_mode: Option<WarpMode>,
}

impl WarpEngine {
    /// Allocates all buffers required for allocation-free processing.
    pub fn new(channels: usize, sample_rate: f64, max_frames: usize) -> Result<Self, WarpError> {
        if channels == 0 || channels > 2 {
            return Err(WarpError::InvalidChannels);
        }
        if !sample_rate.is_finite() || sample_rate <= 0.0 {
            return Err(WarpError::InvalidSampleRate);
        }
        if max_frames == 0 {
            return Err(WarpError::InvalidFrames);
        }
        let window_size = WSOLA_WINDOW_FRAMES;
        let hop = WSOLA_HOP_FRAMES;
        let ring_frames = (window_size * 2).next_power_of_two();
        let mut window = Vec::with_capacity(window_size);
        for n in 0..window_size {
            let phase = TAU * n as f64 / window_size as f64;
            // Periodic Hann: w[n] + w[n + hop] == 1 exactly for 50% overlap.
            window.push((0.5 * (1.0 - phase.cos())) as f32);
        }
        let ola = vec![0.0f32; channels * ring_frames];
        Ok(Self {
            channels,
            sample_rate,
            max_frames,
            window_size,
            hop,
            search_radius: WSOLA_SEARCH_RADIUS,
            ring_frames,
            window,
            ola,
            next_synthesis_frame: 0,
            emit_frame: 0,
            prev_source_start: 0.0,
            has_prev_source: false,
            last_mode: None,
        })
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    pub fn max_frames(&self) -> usize {
        self.max_frames
    }

    pub fn window_frames(&self) -> usize {
        self.window_size
    }

    pub fn hop_frames(&self) -> usize {
        self.hop
    }

    pub fn search_radius(&self) -> usize {
        self.search_radius
    }

    /// Preallocated sample memory held by this engine.
    pub fn memory_bytes(&self) -> usize {
        self.window.len() * std::mem::size_of::<f32>() + self.ola.len() * std::mem::size_of::<f32>()
    }

    /// Clears WSOLA overlap state; allocation-free.
    pub fn reset(&mut self) {
        self.ola.fill(0.0);
        self.next_synthesis_frame = 0;
        self.emit_frame = 0;
        self.prev_source_start = 0.0;
        self.has_prev_source = false;
        self.last_mode = None;
    }

    /// Renders `frames` output frames from `source`, following `span`'s PPQ
    /// trajectory through `warp`.
    ///
    /// Zero heap allocations, locks, or I/O. Varispeed evaluates each output
    /// sample independently from the span, so tempo ramps and mid-block loop
    /// wraps map cleanly. WSOLA maintains overlap-add state across calls.
    #[allow(clippy::too_many_arguments)]
    pub fn process_block(
        &mut self,
        source: &[&[f32]],
        out: &mut [&mut [f32]],
        frames: usize,
        span: &TransportSpan,
        warp: &WarpMap,
        mode: WarpMode,
    ) -> Result<(), WarpError> {
        let mapper = |index: usize| {
            let beat = span.ppq_at_frame(index, frames);
            warp.beat_to_source_frame(beat)
        };
        self.process_with_mapper(source, 0.0, out, frames, mode, mapper)
    }

    /// Renders `frames` output frames using a linear source cursor, useful for
    /// streaming nodes whose source window slides over a prefetched buffer.
    ///
    /// `source_base_frame` is the absolute source frame represented by
    /// `source[channel][0]`. `start_source_frame` is the desired absolute
    /// source position for the first output frame, advancing by
    /// `frames_per_output` per emitted frame. Zero heap allocations.
    #[allow(clippy::too_many_arguments)]
    pub fn process_block_positioned(
        &mut self,
        source: &[&[f32]],
        source_base_frame: f64,
        out: &mut [&mut [f32]],
        frames: usize,
        start_source_frame: f64,
        frames_per_output: f64,
        mode: WarpMode,
    ) -> Result<(), WarpError> {
        if !source_base_frame.is_finite()
            || !start_source_frame.is_finite()
            || !frames_per_output.is_finite()
            || frames_per_output < 0.0
        {
            return Err(WarpError::NonFinite);
        }
        let mapper = |index: usize| start_source_frame + index as f64 * frames_per_output;
        self.process_with_mapper(source, source_base_frame, out, frames, mode, mapper)
    }

    fn process_with_mapper<F>(
        &mut self,
        source: &[&[f32]],
        source_base: f64,
        out: &mut [&mut [f32]],
        frames: usize,
        mode: WarpMode,
        mapper: F,
    ) -> Result<(), WarpError>
    where
        F: Fn(usize) -> f64,
    {
        if source.len() != self.channels || out.len() != self.channels {
            return Err(WarpError::InvalidChannels);
        }
        if frames > self.max_frames {
            return Err(WarpError::InvalidFrames);
        }
        if out.iter().any(|channel| channel.len() < frames) {
            return Err(WarpError::InvalidBuffer);
        }
        if frames == 0 {
            return Ok(());
        }

        if self.last_mode != Some(mode) {
            self.ola.fill(0.0);
            self.next_synthesis_frame = self.emit_frame;
            self.prev_source_start = 0.0;
            self.has_prev_source = false;
            self.last_mode = Some(mode);
        }

        match mode {
            WarpMode::Varispeed => {
                for (channel, channel_out) in out.iter_mut().enumerate() {
                    let slice = source[channel];
                    for (index, slot) in channel_out[..frames].iter_mut().enumerate() {
                        let position = mapper(index) - source_base;
                        *slot = cubic_hermite(slice, position);
                    }
                }
                self.emit_frame = self.emit_frame.saturating_add(frames as u64);
            }
            WarpMode::Wsola => {
                let block_start = self.emit_frame;
                for local in 0..frames {
                    let global = self.emit_frame;
                    while self.next_synthesis_frame <= global {
                        let synth_frame = self.next_synthesis_frame;
                        let local_synth = synth_frame.saturating_sub(block_start) as usize;
                        let local_synth = local_synth.min(frames - 1);
                        let desired = mapper(local_synth);
                        self.generate_wsola_frame(source, source_base, desired);
                        self.next_synthesis_frame =
                            self.next_synthesis_frame.saturating_add(self.hop as u64);
                    }
                    let ring_index = (global % self.ring_frames as u64) as usize;
                    for (channel, channel_out) in out.iter_mut().enumerate() {
                        let slot = channel * self.ring_frames + ring_index;
                        let value = self.ola[slot];
                        if let Some(sample) = channel_out.get_mut(local) {
                            *sample = if value.is_finite() { value } else { 0.0 };
                        }
                        self.ola[slot] = 0.0;
                    }
                    self.emit_frame = self.emit_frame.saturating_add(1);
                }
            }
        }
        Ok(())
    }

    fn generate_wsola_frame(&mut self, source: &[&[f32]], source_base: f64, desired_abs: f64) {
        let window_size = self.window_size;
        let hop = self.hop;
        let channels = self.channels;
        let source_frames = source
            .iter()
            .map(|channel| channel.len())
            .min()
            .unwrap_or(0);
        let max_start = source_frames
            .saturating_sub(window_size)
            .min(isize::MAX as usize) as isize;
        let desired_slice = desired_abs - source_base;
        let base_start = if desired_slice.is_finite() {
            desired_slice.round().clamp(0.0, max_start as f64) as isize
        } else {
            0
        };

        let chosen = if !self.has_prev_source {
            base_start
        } else {
            let template_start_f = self.prev_source_start + hop as f64 - source_base;
            let template_start = if template_start_f.is_finite() {
                template_start_f.round().clamp(-1.0e9, 1.0e9) as isize
            } else {
                0
            };
            let mut template_energy = 0.0f64;
            for slice in source.iter().take(channels) {
                for offset in (0..hop).step_by(2) {
                    let sample = source_sample(slice, template_start + offset as isize) as f64;
                    template_energy += sample * sample;
                }
            }
            let radius = self.search_radius as isize;
            let mut best_score = f64::NEG_INFINITY;
            let mut best_offset = 0isize;
            let mut best_abs_offset = isize::MAX;
            for offset in -radius..=radius {
                let candidate = (base_start + offset).clamp(0, max_start);
                let mut dot = 0.0f64;
                let mut candidate_energy = 0.0f64;
                for slice in source.iter().take(channels) {
                    for step in (0..hop).step_by(2) {
                        let template = source_sample(slice, template_start + step as isize) as f64;
                        let sample = source_sample(slice, candidate + step as isize) as f64;
                        dot += template * sample;
                        candidate_energy += sample * sample;
                    }
                }
                let score = if template_energy <= 1e-12 || candidate_energy <= 1e-12 {
                    0.0
                } else {
                    dot / (template_energy * candidate_energy).sqrt()
                };
                let abs_offset = offset.abs();
                if score > best_score + 1e-9
                    || ((score - best_score).abs() <= 1e-9 && abs_offset < best_abs_offset)
                {
                    best_score = score;
                    best_offset = offset;
                    best_abs_offset = abs_offset;
                }
            }
            (base_start + best_offset).clamp(0, max_start)
        };

        let synthesis_start = self.next_synthesis_frame;
        let start_mod = (synthesis_start % self.ring_frames as u64) as usize;
        for (channel, slice) in source.iter().enumerate().take(channels) {
            let ola_base = channel * self.ring_frames;
            for offset in 0..window_size {
                let sample = source_sample(slice, chosen + offset as isize) as f64;
                let weight = f64::from(self.window[offset]);
                let index = (start_mod + offset) % self.ring_frames;
                let slot = ola_base + index;
                let mixed = f64::from(self.ola[slot]) + sample * weight;
                self.ola[slot] = if mixed.is_finite() { mixed as f32 } else { 0.0 };
            }
        }
        self.prev_source_start = chosen as f64 + source_base;
        self.has_prev_source = true;
    }
}

#[inline]
fn source_sample(slice: &[f32], index: isize) -> f32 {
    if index < 0 {
        return 0.0;
    }
    match slice.get(index as usize) {
        Some(&value) if value.is_finite() => value,
        _ => 0.0,
    }
}

#[inline]
fn cubic_hermite(slice: &[f32], position: f64) -> f32 {
    if !position.is_finite() {
        return 0.0;
    }
    if position <= -2.0 || position >= slice.len() as f64 + 2.0 {
        return 0.0;
    }
    let base = position.floor();
    let t = position - base;
    let index = base as isize;
    let p0 = f64::from(source_sample(slice, index - 1));
    let p1 = f64::from(source_sample(slice, index));
    let p2 = f64::from(source_sample(slice, index + 1));
    let p3 = f64::from(source_sample(slice, index + 2));
    let a = -0.5 * p0 + 1.5 * p1 - 1.5 * p2 + 0.5 * p3;
    let b = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
    let c = -0.5 * p0 + 0.5 * p2;
    let value = ((a * t + b) * t + c) * t + p1;
    if value.is_finite() { value as f32 } else { 0.0 }
}
