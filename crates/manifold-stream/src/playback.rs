//! Dual-ring loop-boundary double-buffering for click-free sample-accurate looping.
//!
//! [`LoopedPlaybackStream`] coordinates two playback rings registered on the
//! same [`crate::worker::StreamIoWorker`]: an `active` ring streaming linearly
//! toward the loop end and a `preroll` ring parked right at `loop_start`. At the
//! loop boundary the tail of the active ring and the head of the hot preroll
//! ring are blended with an equal-power crossfade in `f64`, the two rings swap
//! roles in O(1) with zero allocation, and the old active ring asynchronously
//! re-seeks to `loop_start` for the next wrap.

use manifold_node::timeline::{FadeCurve, fade_gain};
use std::mem::size_of;
use std::thread;
use std::time::{Duration, Instant};

use crate::backend::{StreamError, StreamFormat, StreamReadBackend};
use crate::worker::{PlaybackStream, StreamIoWorker};

/// Maximum channel count supported by the stack-allocated planar view table.
const MAX_CHANNELS: usize = 32;
/// Default short fade-in length used after an explicit seek.
const SEEK_FADE_FRAMES: usize = 64;

/// Loop region and wrap configuration for [`LoopedPlaybackStream`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopPlaybackConfig {
    pub loop_start: u64,
    pub loop_end: u64,
    pub crossfade_frames: usize,
    pub enabled: bool,
}

impl Default for LoopPlaybackConfig {
    fn default() -> Self {
        Self {
            loop_start: 0,
            loop_end: 0,
            crossfade_frames: 64,
            enabled: false,
        }
    }
}

/// Dual-ring looped playback handle. All real-time methods are allocation-free,
/// lock-free, and syscall-free.
pub struct LoopedPlaybackStream {
    active: PlaybackStream,
    preroll: PlaybackStream,
    format: StreamFormat,
    config: LoopPlaybackConfig,
    channels: usize,
    max_crossfade_frames: usize,
    playhead_frame: u64,
    loop_wraps: u64,
    double_buffer_underruns: u64,
    /// Planar scratch (channel-major, stride `max_crossfade_frames`) holding the
    /// blended crossfade output until it has been drained to the caller.
    wrap_output: Vec<f32>,
    /// Planar scratch holding the head read from the preroll ring.
    wrap_head: Vec<f32>,
    pending_wrap_frames: usize,
    pending_wrap_pos: usize,
    last_output: Vec<f32>,
    fade_from: Vec<f32>,
    seek_fade_len: usize,
    seek_fade_pos: usize,
    has_output: bool,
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

fn flat_planar_views(
    flat: &mut [f32],
    channels: usize,
    stride: usize,
    len: usize,
) -> [&mut [f32]; MAX_CHANNELS] {
    debug_assert!(channels <= MAX_CHANNELS);
    debug_assert!(stride >= len);
    debug_assert!(flat.len() >= channels * stride);
    let mut views: [&mut [f32]; MAX_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
    for (slot, chunk) in views
        .iter_mut()
        .zip(flat.chunks_exact_mut(stride).take(channels))
    {
        *slot = &mut chunk[..len];
    }
    views
}

impl LoopedPlaybackStream {
    /// Wraps two playback streams registered for the same source audio.
    ///
    /// When looping is enabled and `loop_start > 0`, both streams are seeked to
    /// `loop_start` immediately; the worker performs the prefetch asynchronously
    /// off the audio thread.
    pub fn new(
        active: PlaybackStream,
        preroll: PlaybackStream,
        config: LoopPlaybackConfig,
    ) -> Result<Self, StreamError> {
        let active_format = active.format();
        let preroll_format = preroll.format();
        if active_format.channels != preroll_format.channels {
            return Err(StreamError::ChannelMismatch);
        }
        if active_format.sample_rate != preroll_format.sample_rate {
            return Err(StreamError::InvalidFormat(
                "looped playback streams have different sample rates".to_string(),
            ));
        }
        let channels = usize::from(active_format.channels);
        if channels == 0 || channels > MAX_CHANNELS {
            return Err(StreamError::InvalidFormat(format!(
                "looped playback supports 1..={MAX_CHANNELS} channels, got {channels}"
            )));
        }
        let max_crossfade_frames = config.crossfade_frames;
        if config.enabled {
            if config.loop_end <= config.loop_start {
                return Err(StreamError::InvalidFormat(
                    "loop_end must be greater than loop_start when looping is enabled".to_string(),
                ));
            }
            let total_frames = active_format.total_frames.min(preroll_format.total_frames);
            if config.loop_end > total_frames {
                return Err(StreamError::InvalidFormat(format!(
                    "loop_end {} exceeds source frame count {total_frames}",
                    config.loop_end
                )));
            }
        }
        let scratch_len = max_crossfade_frames
            .checked_mul(channels)
            .ok_or(StreamError::BudgetExceeded)?;
        let wrap_output = vec![0.0f32; scratch_len];
        let wrap_head = vec![0.0f32; scratch_len];
        let last_output = vec![0.0f32; channels];
        let fade_from = vec![0.0f32; channels];
        let playhead_frame = if config.enabled { config.loop_start } else { 0 };

        let mut stream = Self {
            active,
            preroll,
            format: active_format,
            config,
            channels,
            max_crossfade_frames,
            playhead_frame,
            loop_wraps: 0,
            double_buffer_underruns: 0,
            wrap_output,
            wrap_head,
            pending_wrap_frames: 0,
            pending_wrap_pos: 0,
            last_output,
            fade_from,
            seek_fade_len: 0,
            seek_fade_pos: 0,
            has_output: false,
        };
        if stream.config.enabled && stream.config.loop_start > 0 {
            stream.preroll.request_seek(stream.config.loop_start);
            stream.active.request_seek(stream.config.loop_start);
        }
        Ok(stream)
    }

    /// Convenience constructor that registers both backends on `worker`.
    pub fn from_backends<A, B>(
        worker: &StreamIoWorker,
        active_backend: A,
        preroll_backend: B,
        config: LoopPlaybackConfig,
    ) -> Result<Self, StreamError>
    where
        A: StreamReadBackend + 'static,
        B: StreamReadBackend + 'static,
    {
        let active = worker.register_playback(active_backend)?;
        let preroll = worker.register_playback(preroll_backend)?;
        Self::new(active, preroll, config)
    }

    pub fn format(&self) -> StreamFormat {
        self.format
    }

    pub fn config(&self) -> LoopPlaybackConfig {
        self.config
    }

    /// Effective crossfade length after clamping against the loop length.
    pub fn crossfade_frames(&self) -> usize {
        self.effective_crossfade_frames()
    }

    /// Total completed loop wraps.
    pub fn loop_wraps(&self) -> u64 {
        self.loop_wraps
    }

    /// Aggregate underruns across both rings plus double-buffer stalls.
    pub fn underruns(&self) -> u64 {
        self.active
            .underruns()
            .saturating_add(self.preroll.underruns())
            .saturating_add(self.double_buffer_underruns)
    }

    /// Source frame of the next frame to be emitted by the active stream.
    pub fn playhead_frame(&self) -> u64 {
        self.playhead_frame
    }

    /// Total preallocated ring and crossfade scratch bytes.
    pub fn memory_bytes(&self) -> usize {
        let scratch_samples = 2 * self.max_crossfade_frames * self.channels + 2 * self.channels;
        self.active
            .memory_bytes()
            .saturating_add(self.preroll.memory_bytes())
            .saturating_add(scratch_samples.saturating_mul(size_of::<f32>()))
    }

    fn effective_crossfade_frames(&self) -> usize {
        if !self.config.enabled || self.config.loop_end <= self.config.loop_start {
            return 0;
        }
        let loop_len = self.config.loop_end - self.config.loop_start;
        let clamped = (self.config.crossfade_frames as u64).min(loop_len / 2);
        clamped.min(self.max_crossfade_frames as u64) as usize
    }

    /// Updates the loop range without allocating or locking. The preroll ring
    /// is asynchronously re-parked at the new `loop_start`.
    pub fn set_loop_range(&mut self, loop_start: u64, loop_end: u64) {
        let total_frames = self.format.total_frames;
        let loop_end = loop_end.min(total_frames);
        let loop_start = loop_start.min(loop_end);
        self.config.loop_start = loop_start;
        self.config.loop_end = loop_end;
        if self.config.enabled && loop_end > loop_start {
            self.preroll.request_seek(loop_start);
        }
    }

    /// Enables or disables looping without allocating or locking.
    pub fn set_loop_enabled(&mut self, enabled: bool) {
        self.config.enabled = enabled;
        if enabled
            && self.config.loop_end > self.config.loop_start
            && self.config.loop_start < self.format.total_frames
        {
            self.preroll.request_seek(self.config.loop_start);
        }
    }

    /// Requests an asynchronous seek of the active ring while keeping the
    /// preroll ring hot at `loop_start`. A short fade-in from the last emitted
    /// sample smooths the jump once the seek completes.
    pub fn request_seek(&mut self, target: u64) {
        self.pending_wrap_frames = 0;
        self.pending_wrap_pos = 0;
        if self.has_output {
            self.fade_from.copy_from_slice(&self.last_output);
            self.seek_fade_len = SEEK_FADE_FRAMES;
            self.seek_fade_pos = 0;
        } else {
            self.seek_fade_len = 0;
            self.seek_fade_pos = 0;
        }
        self.active.request_seek(target);
        self.playhead_frame = target;
    }

    /// Audio-thread read: zero allocations, zero locks, zero syscalls.
    pub fn read_planar(&mut self, out: &mut [&mut [f32]], frames: usize) -> usize {
        let channels = self.channels;
        if channels == 0 || out.len() != channels {
            zero_fill(out, frames);
            return 0;
        }
        let max_out_frames = out.iter().map(|channel| channel.len()).min().unwrap_or(0);
        let requested = frames.min(max_out_frames);
        if requested == 0 {
            return 0;
        }

        let mut produced = 0usize;
        let mut stalled = false;
        while produced < requested {
            if self.pending_wrap_frames > 0 {
                let remaining_pending = self.pending_wrap_frames - self.pending_wrap_pos;
                let take = remaining_pending.min(requested - produced);
                let src_offset = self.pending_wrap_pos;
                let stride = self.max_crossfade_frames;
                for (channel_index, channel) in out.iter_mut().enumerate() {
                    let src_start = channel_index * stride + src_offset;
                    let src = &self.wrap_output[src_start..src_start + take];
                    channel[produced..produced + take].copy_from_slice(src);
                }
                self.apply_seek_fade(out, produced, take);
                self.pending_wrap_pos += take;
                if self.pending_wrap_pos >= self.pending_wrap_frames {
                    self.pending_wrap_frames = 0;
                    self.pending_wrap_pos = 0;
                }
                produced += take;
                continue;
            }

            if self.active.is_seeking() {
                break;
            }

            let crossfade = self.effective_crossfade_frames();
            let loop_enabled = self.config.enabled && self.config.loop_end > self.config.loop_start;
            if loop_enabled {
                let boundary = if crossfade > 0 {
                    self.config.loop_end - crossfade as u64
                } else {
                    self.config.loop_end
                };
                if self.playhead_frame >= boundary {
                    if crossfade > 0 && self.playhead_frame < self.config.loop_end {
                        let wrap_frames = (self.config.loop_end - self.playhead_frame) as usize;
                        self.begin_crossfade_wrap(wrap_frames);
                    } else {
                        self.hard_wrap();
                    }
                    continue;
                }
            }

            let mut remaining = requested - produced;
            if loop_enabled {
                let boundary = if crossfade > 0 {
                    self.config.loop_end - crossfade as u64
                } else {
                    self.config.loop_end
                };
                let to_boundary = boundary.saturating_sub(self.playhead_frame);
                if to_boundary == 0 {
                    continue;
                }
                remaining = remaining.min(to_boundary as usize);
            }
            if remaining == 0 {
                break;
            }

            let got = {
                let mut views: [&mut [f32]; MAX_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
                for (slot, channel) in views.iter_mut().zip(out.iter_mut()) {
                    *slot = &mut channel[produced..produced + remaining];
                }
                self.active.read_planar(&mut views[..channels], remaining)
            };

            if got > 0 {
                let got = got.min(remaining);
                self.apply_seek_fade(out, produced, got);
                produced += got;
                self.playhead_frame = self.playhead_frame.wrapping_add(got as u64);
                if got < remaining {
                    zero_fill_from(out, produced, requested);
                    stalled = true;
                    break;
                }
            } else {
                zero_fill_from(out, produced, requested);
                stalled = true;
                break;
            }
        }

        if produced > 0 {
            self.has_output = true;
            for (channel_index, channel) in out.iter().enumerate().take(channels) {
                self.last_output[channel_index] = channel[produced - 1];
            }
        }
        if !stalled && produced < requested {
            zero_fill_from(out, produced, requested);
        }
        produced
    }

    fn hard_wrap(&mut self) {
        if self.preroll.is_seeking() {
            self.double_buffer_underruns = self.double_buffer_underruns.saturating_add(1);
        }
        std::mem::swap(&mut self.active, &mut self.preroll);
        self.preroll.request_seek(self.config.loop_start);
        self.playhead_frame = self.config.loop_start;
        self.loop_wraps += 1;
    }

    fn begin_crossfade_wrap(&mut self, wrap_frames: usize) {
        if self.active.is_seeking() || self.preroll.is_seeking() {
            self.double_buffer_underruns = self.double_buffer_underruns.saturating_add(1);
        }
        let channels = self.channels;
        let stride = self.max_crossfade_frames;

        let mut tail_views =
            flat_planar_views(&mut self.wrap_output, channels, stride, wrap_frames);
        let _ = self
            .active
            .read_planar(&mut tail_views[..channels], wrap_frames);

        let mut head_views = flat_planar_views(&mut self.wrap_head, channels, stride, wrap_frames);
        let got_head = self
            .preroll
            .read_planar(&mut head_views[..channels], wrap_frames);

        let fade_len = wrap_frames.saturating_sub(1) as u64;
        for frame in 0..wrap_frames {
            let (w_tail, w_head) = if wrap_frames > 1 {
                (
                    f64::from(fade_gain(
                        frame as u64,
                        fade_len,
                        FadeCurve::EqualPower,
                        false,
                    )),
                    f64::from(fade_gain(
                        frame as u64,
                        fade_len,
                        FadeCurve::EqualPower,
                        true,
                    )),
                )
            } else {
                let half = (0.5 * std::f64::consts::FRAC_PI_2).sin();
                (half, half)
            };
            for channel in 0..channels {
                let index = channel * stride + frame;
                let tail = f64::from(self.wrap_output[index]);
                let head = f64::from(self.wrap_head[index]);
                self.wrap_output[index] = (tail * w_tail + head * w_head) as f32;
            }
        }

        std::mem::swap(&mut self.active, &mut self.preroll);
        self.preroll.request_seek(self.config.loop_start);
        self.playhead_frame = self.config.loop_start + got_head as u64;
        self.loop_wraps += 1;
        self.pending_wrap_frames = wrap_frames;
        self.pending_wrap_pos = 0;
    }

    fn apply_seek_fade(&mut self, out: &mut [&mut [f32]], start: usize, len: usize) {
        if self.seek_fade_len == 0 || self.seek_fade_pos >= self.seek_fade_len || len == 0 {
            return;
        }
        let total = self.seek_fade_len;
        let mut pos = self.seek_fade_pos;
        for frame in 0..len {
            if pos >= total {
                break;
            }
            let t = f64::from(fade_gain(
                (pos + 1) as u64,
                total as u64,
                FadeCurve::Linear,
                true,
            ));
            let inv = 1.0 - t;
            for (channel_index, channel) in out.iter_mut().enumerate() {
                let incoming = f64::from(channel[start + frame]);
                let from = f64::from(self.fade_from[channel_index]);
                channel[start + frame] = (from * inv + incoming * t) as f32;
            }
            pos += 1;
        }
        self.seek_fade_pos = pos;
        if self.seek_fade_pos >= self.seek_fade_len {
            self.seek_fade_len = 0;
            self.seek_fade_pos = 0;
        }
    }

    /// Off-audio helper that waits for both rings to finish initial prefill.
    pub fn wait_for_prefill(&self, timeout: Duration) -> bool {
        let start = Instant::now();
        loop {
            let active_ready = !self.active.is_seeking() && self.active.is_prefilled();
            let preroll_ready =
                !self.config.enabled || (!self.preroll.is_seeking() && self.preroll.is_prefilled());
            if active_ready && preroll_ready {
                return true;
            }
            if start.elapsed() >= timeout {
                return false;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// Off-audio helper that waits for the active ring's pending seek to ack.
    pub fn wait_for_seek(&self, timeout: Duration) -> bool {
        let start = Instant::now();
        loop {
            if !self.active.is_seeking() {
                return true;
            }
            if start.elapsed() >= timeout {
                return false;
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
}
