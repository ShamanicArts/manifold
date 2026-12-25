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

use std::f64::consts::{PI, TAU};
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

mod paged;
pub use paged::{PagedWarp, WarpRead};

/// Source adapters let both the resident and paged readers use exactly the
/// same marker mapping, crossfade, grain search and overlap-add paths.
trait Source {
    fn channels(&self) -> usize;
    fn frames(&self, channel: usize) -> u64;
    fn cubic(&mut self, channel: usize, position: f64) -> f32;
    fn grain(&mut self, engine: &mut WarpEngine, origin: f64, desired: f64);
    fn missed_sample(&mut self) -> bool {
        false
    }
}

impl Source for &[&[f32]] {
    fn channels(&self) -> usize {
        self.len()
    }
    fn frames(&self, channel: usize) -> u64 {
        self[channel].len() as u64
    }
    fn cubic(&mut self, channel: usize, position: f64) -> f32 {
        cubic_hermite(self[channel], position)
    }
    fn grain(&mut self, engine: &mut WarpEngine, origin: f64, desired: f64) {
        engine.generate_wsola_frame(self, origin, desired, None);
    }
}

/// Copyable so page prefetch can follow the outgoing side of a de-click
/// without advancing the actual playback state.
#[derive(Clone, Copy)]
struct Trajectory {
    prev: Option<f64>,
    step: f64,
    old: f64,
    old_step: f64,
    remaining: usize,
}
impl Trajectory {
    const NEW: Self = Self {
        prev: None,
        step: 1.0,
        old: f64::NAN,
        old_step: 1.0,
        remaining: 0,
    };
    fn advance(
        &mut self,
        pos: f64,
        index: usize,
        expected: Option<f64>,
        fade: usize,
    ) -> (bool, usize, f64) {
        let mut jump = false;
        if let Some(prev) = self.prev {
            let delta = pos - prev;
            jump = !delta.is_finite()
                || delta < -0.5
                || match expected {
                    Some(rate) => {
                        let step = if index == 0 { self.step } else { rate };
                        (pos - (prev + step)).abs() > 16.0
                    }
                    None => delta > 16.0,
                };
            if jump {
                self.old_step = self.step.clamp(0.0, 64.0);
                self.old = prev + self.old_step;
                self.remaining = fade;
            } else {
                self.step = delta;
            }
        }
        if pos.is_finite() {
            self.prev = Some(pos);
            if let Some(rate) = expected {
                self.step = rate;
            }
        }
        let point = (jump, self.remaining, self.old);
        if self.remaining > 0 {
            if self.old.is_finite() {
                self.old += self.old_step;
            }
            self.remaining -= 1;
        }
        point
    }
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
    last_out: [f32; 2],
    trajectory: Trajectory,
    varispeed_xfade_len: usize,
    varispeed_old_last: [f32; 2],
    wsola_fade_rem: usize,
    wsola_fade_len: usize,
    wsola_fade_from: [f32; 2],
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
        let varispeed_xfade_len = (sample_rate * 0.004).round().clamp(32.0, 256.0) as usize;
        let wsola_fade_len = (sample_rate * 0.002).round().clamp(16.0, 128.0) as usize;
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
            last_out: [0.0; 2],
            trajectory: Trajectory::NEW,
            varispeed_xfade_len,
            varispeed_old_last: [0.0; 2],
            wsola_fade_rem: 0,
            wsola_fade_len,
            wsola_fade_from: [0.0; 2],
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

    /// Clears WSOLA overlap and varispeed de-click state; allocation-free.
    pub fn reset(&mut self) {
        self.ola.fill(0.0);
        self.next_synthesis_frame = 0;
        self.emit_frame = 0;
        self.prev_source_start = 0.0;
        self.has_prev_source = false;
        self.last_mode = None;
        self.last_out = [0.0; 2];
        self.trajectory = Trajectory::NEW;
        self.varispeed_old_last = [0.0; 2];
        self.wsola_fade_rem = 0;
        self.wsola_fade_from = [0.0; 2];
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
        self.process_with_mapper(source, 0.0, out, frames, mode, None, mapper)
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
        self.process_with_mapper(
            source,
            source_base_frame,
            out,
            frames,
            mode,
            Some(frames_per_output),
            mapper,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn process_with_mapper<F>(
        &mut self,
        mut source: impl Source,
        source_base: f64,
        out: &mut [&mut [f32]],
        frames: usize,
        mode: WarpMode,
        expected_step: Option<f64>,
        mapper: F,
    ) -> Result<(), WarpError>
    where
        F: Fn(usize) -> f64,
    {
        if source.channels() != self.channels || out.len() != self.channels {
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
            let switching = self.last_mode.is_some();
            self.ola.fill(0.0);
            self.next_synthesis_frame = self.emit_frame;
            self.prev_source_start = 0.0;
            self.has_prev_source = false;
            self.trajectory.prev = None;
            if switching {
                match mode {
                    WarpMode::Varispeed => {
                        self.trajectory.old = f64::NAN;
                        self.varispeed_old_last = self.last_out;
                        self.trajectory.remaining = self.varispeed_xfade_len;
                    }
                    WarpMode::Wsola => {
                        self.wsola_fade_from = self.last_out;
                        self.wsola_fade_rem = self.wsola_fade_len;
                    }
                }
            } else {
                self.trajectory.remaining = 0;
                self.wsola_fade_rem = 0;
            }
            self.last_mode = Some(mode);
        }

        match mode {
            WarpMode::Varispeed => {
                for index in 0..frames {
                    let abs_pos = mapper(index);
                    let (jump, remaining, old) = self.trajectory.advance(
                        abs_pos,
                        index,
                        expected_step,
                        self.varispeed_xfade_len,
                    );
                    if jump {
                        self.varispeed_old_last = self.last_out;
                    }
                    let local_pos = abs_pos - source_base;
                    if remaining > 0 {
                        let elapsed = self.varispeed_xfade_len - remaining;
                        let t = (elapsed + 1) as f64 / (self.varispeed_xfade_len + 1) as f64;
                        let w_new = (0.5 * (1.0 - (PI * t).cos())) as f32;
                        let w_old = 1.0 - w_new;
                        let old_local = old - source_base;
                        for (channel, channel_out) in out.iter_mut().enumerate() {
                            let new_sample = source.cubic(channel, local_pos);
                            let old_sample = if old_local.is_finite()
                                && old_local >= 0.0
                                && old_local <= source.frames(channel).saturating_sub(2) as f64
                            {
                                let s = source.cubic(channel, old_local);
                                self.varispeed_old_last[channel] = s;
                                s
                            } else {
                                self.varispeed_old_last[channel]
                            };
                            let mixed = old_sample * w_old + new_sample * w_new;
                            channel_out[index] = mixed;
                            self.last_out[channel] = mixed;
                        }
                    } else {
                        for (channel, channel_out) in out.iter_mut().enumerate() {
                            let s = source.cubic(channel, local_pos);
                            channel_out[index] = s;
                            self.last_out[channel] = s;
                        }
                    }
                    if source.missed_sample() {
                        for channel in out.iter_mut() {
                            channel[index] = 0.0;
                        }
                        self.last_out = [0.0; 2];
                        self.varispeed_old_last = [0.0; 2];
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
                        source.grain(self, source_base, desired);
                        self.next_synthesis_frame =
                            self.next_synthesis_frame.saturating_add(self.hop as u64);
                    }
                    let ring_index = (global % self.ring_frames as u64) as usize;
                    let fade_weight = if self.wsola_fade_rem > 0 {
                        let elapsed = self.wsola_fade_len - self.wsola_fade_rem;
                        let t = (elapsed + 1) as f64 / (self.wsola_fade_len + 1) as f64;
                        self.wsola_fade_rem -= 1;
                        (0.5 * (1.0 + (PI * t).cos())) as f32
                    } else {
                        0.0
                    };
                    for (channel, channel_out) in out.iter_mut().enumerate() {
                        let slot = channel * self.ring_frames + ring_index;
                        let value = self.ola[slot];
                        let clean = if value.is_finite() { value } else { 0.0 };
                        let mixed = clean + self.wsola_fade_from[channel] * fade_weight;
                        if let Some(sample) = channel_out.get_mut(local) {
                            *sample = mixed;
                        }
                        self.last_out[channel] = mixed;
                        self.ola[slot] = 0.0;
                    }
                    self.emit_frame = self.emit_frame.saturating_add(1);
                }
            }
        }
        Ok(())
    }

    fn generate_wsola_frame(
        &mut self,
        source: &[&[f32]],
        source_base: f64,
        desired_abs: f64,
        prior: Option<&[Vec<f32>]>,
    ) {
        let window_size = self.window_size;
        let hop = self.hop;
        let channels = self.channels;
        let source_frames = source
            .iter()
            .map(|channel| channel.len())
            .min()
            .unwrap_or(0);
        // Keep searching full windows in the interior. Near EOF allow the
        // requested start itself, even when only part of the grain remains.
        // source_sample zero-pads the rest. Clamping back to the last full
        // window would replay earlier audio, including on a unity map.
        let desired_slice = desired_abs - source_base;
        let base_start = if desired_slice.is_finite() {
            desired_slice.round().clamp(0.0, source_frames as f64) as isize
        } else {
            0
        };
        let max_start = (source_frames.saturating_sub(window_size) as isize).max(base_start);

        // Once the cursor reaches the end, add only silence. The preceding
        // half-window can still drain, but a search could revive an old grain.
        let chosen = if !self.has_prev_source || base_start as usize == source_frames {
            base_start
        } else {
            let template_start_f = self.prev_source_start + hop as f64 - source_base;
            let template_start = if template_start_f.is_finite() {
                template_start_f.round().clamp(-1.0e9, 1.0e9) as isize
            } else {
                0
            };
            // A paged source retains the previous second half-window. This
            // also works across jumps larger than the entire page cache.
            let template_for = |channel: usize| -> (&[f32], isize) {
                match prior {
                    Some(previous) => (&previous[channel], 0),
                    None => (source[channel], template_start),
                }
            };
            let mut template_energy = 0.0f64;
            for channel in 0..channels {
                let (slice, start) = template_for(channel);
                for offset in (0..hop).step_by(2) {
                    let sample = source_sample(slice, start + offset as isize) as f64;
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
                for (channel, slice) in source.iter().take(channels).enumerate() {
                    let (old, start) = template_for(channel);
                    for step in (0..hop).step_by(2) {
                        let template = source_sample(old, start + step as isize) as f64;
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
fn clamped_sample(slice: &[f32], index: isize) -> f32 {
    if slice.is_empty() {
        return 0.0;
    }
    let clamped = index.clamp(0, (slice.len() - 1) as isize) as usize;
    let value = slice[clamped];
    if value.is_finite() { value } else { 0.0 }
}

#[inline]
fn cubic_hermite(slice: &[f32], position: f64) -> f32 {
    if slice.is_empty() || !position.is_finite() {
        return 0.0;
    }
    if position < 0.0 || position >= slice.len() as f64 {
        return 0.0;
    }
    let base = position.floor();
    let t = position - base;
    let index = base as isize;
    let p0 = f64::from(clamped_sample(slice, index - 1));
    let p1 = f64::from(clamped_sample(slice, index));
    let p2 = f64::from(clamped_sample(slice, index + 1));
    let p3 = f64::from(clamped_sample(slice, index + 2));
    let a = -0.5 * p0 + 1.5 * p1 - 1.5 * p2 + 0.5 * p3;
    let b = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
    let c = -0.5 * p0 + 0.5 * p2;
    let value = ((a * t + b) * t + c) * t + p1;
    if value.is_finite() { value as f32 } else { 0.0 }
}
