//! `manifold-node-v1` custom nodes for streaming playback and recording.
//!
//! Both nodes cross the exact same [`CustomNode`] / [`CustomNodeFactory`] port
//! as every other Manifold pack. Preparation stages the stream handles into
//! bounded slots off the audio thread; `process` reads/writes the lock-free SPSC
//! rings with zero heap allocations, zero locks, and zero syscalls.

use std::any::Any;
use std::sync::Mutex;

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeCapabilities, NodeRegistry,
};

use crate::backend::StreamFormat;
use crate::playback::LoopedPlaybackStream;
use crate::warp::{WSOLA_SEARCH_RADIUS, WSOLA_WINDOW_FRAMES, WarpEngine, WarpMode};
use crate::worker::{PlaybackStream, RecordStream};

pub const STREAM_PLAYER_TYPE_ID: &str = "manifold/stream-player";
pub const STREAM_RECORDER_TYPE_ID: &str = "manifold/stream-recorder";
/// Command opcode for [`StreamPlayerNode::apply_command`]: seek to frame (`args = [frame]` or `[lo_u24, hi_u24]`).
pub const CMD_SEEK: u32 = 1;
/// Command opcode for [`StreamPlayerNode::apply_command`]: set loop range (`args = [start_frame, end_frame]`).
pub const CMD_SET_LOOP_RANGE: u32 = 2;

const PLAYER_HISTORY_FRAMES: usize = 8192;
const PLAYER_CACHE_MARGIN: usize = 2048;
const PLAYER_READ_CHUNK_FRAMES: usize = 4096;

fn player_spec() -> CustomNodeSpec {
    CustomNodeSpec {
        type_id: STREAM_PLAYER_TYPE_ID.to_string(),
        display_name: "Stream Player".to_string(),
        version: "1.0.0".to_string(),
        inputs: Vec::new(),
        outputs: vec![CustomPortSpec::audio("audio")],
        parameters: vec![
            CustomParamSpec {
                discrete: true,
                ..CustomParamSpec::float(0, "play", "Play", 0.0, 1.0, 1.0, "gate")
            },
            CustomParamSpec::float(1, "gainDb", "Gain", -60.0, 12.0, 0.0, "dB"),
            CustomParamSpec {
                discrete: true,
                ..CustomParamSpec::float(2, "loopEnabled", "Loop", 0.0, 1.0, 0.0, "gate")
            },
            CustomParamSpec::float(3, "speed", "Speed", 0.25, 4.0, 1.0, "x"),
            CustomParamSpec {
                discrete: true,
                ..CustomParamSpec::float(4, "warpMode", "Warp Mode", 0.0, 2.0, 0.0, "mode")
            },
        ],
    }
}

fn recorder_spec() -> CustomNodeSpec {
    CustomNodeSpec {
        type_id: STREAM_RECORDER_TYPE_ID.to_string(),
        display_name: "Stream Recorder".to_string(),
        version: "1.0.0".to_string(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("audio")],
        parameters: vec![
            CustomParamSpec {
                discrete: true,
                ..CustomParamSpec::float(0, "record", "Record", 0.0, 1.0, 0.0, "gate")
            },
            CustomParamSpec {
                discrete: true,
                ..CustomParamSpec::float(1, "passthrough", "Passthrough", 0.0, 1.0, 1.0, "gate")
            },
        ],
    }
}

/// Either playback handle accepted by [`StreamPlayerNode`].
pub enum StreamPlayerSource {
    Playback(PlaybackStream),
    Looped(Box<LoopedPlaybackStream>),
}

impl From<PlaybackStream> for StreamPlayerSource {
    fn from(stream: PlaybackStream) -> Self {
        Self::Playback(stream)
    }
}

impl From<LoopedPlaybackStream> for StreamPlayerSource {
    fn from(stream: LoopedPlaybackStream) -> Self {
        Self::Looped(Box::new(stream))
    }
}

impl StreamPlayerSource {
    pub fn format(&self) -> StreamFormat {
        match self {
            Self::Playback(stream) => stream.format(),
            Self::Looped(stream) => stream.format(),
        }
    }

    pub fn read_planar(&mut self, out: &mut [&mut [f32]], frames: usize) -> usize {
        match self {
            Self::Playback(stream) => stream.read_planar(out, frames),
            Self::Looped(stream) => stream.read_planar(out, frames),
        }
    }

    pub fn request_seek(&mut self, target_frame: u64) {
        match self {
            Self::Playback(stream) => stream.request_seek(target_frame),
            Self::Looped(stream) => stream.request_seek(target_frame),
        }
    }

    pub fn set_loop_enabled(&mut self, enabled: bool) {
        if let Self::Looped(stream) = self {
            stream.set_loop_enabled(enabled);
        }
    }

    pub fn set_loop_range(&mut self, loop_start: u64, loop_end: u64) -> bool {
        match self {
            Self::Looped(stream) => {
                stream.set_loop_range(loop_start, loop_end);
                true
            }
            Self::Playback(_) => false,
        }
    }

    pub fn playhead_frame(&self) -> Option<u64> {
        match self {
            Self::Playback(_) => None,
            Self::Looped(stream) => Some(stream.playhead_frame()),
        }
    }

    pub fn underruns(&self) -> u64 {
        match self {
            Self::Playback(stream) => stream.underruns(),
            Self::Looped(stream) => stream.underruns(),
        }
    }

    pub fn memory_bytes(&self) -> usize {
        match self {
            Self::Playback(stream) => stream.memory_bytes(),
            Self::Looped(stream) => stream.memory_bytes(),
        }
    }

    fn is_playback_eof(&self) -> bool {
        match self {
            Self::Playback(stream) => stream.is_eof(),
            Self::Looped(_) => false,
        }
    }

    fn is_playback_seeking(&self) -> bool {
        match self {
            Self::Playback(stream) => stream.is_seeking(),
            Self::Looped(_) => false,
        }
    }
}

/// Real-time playback custom node. `process` is allocation-, lock-, and
/// syscall-free.
pub struct StreamPlayerNode {
    source: Option<StreamPlayerSource>,
    format: StreamFormat,
    source_channels: usize,
    play: bool,
    gain_db: f32,
    gain: f32,
    loop_enabled: bool,
    speed: f32,
    warp_mode: u8,
    last_peak: f32,
    underruns: u64,
    cache_active: bool,
    cache: Vec<f32>,
    cache_capacity: usize,
    cache_base: i64,
    cache_len: usize,
    stream_read_frames: u64,
    cursor: f64,
    warp: WarpEngine,
}

impl StreamPlayerNode {
    /// Builds a player around a pre-staged stream. Off-audio preparation only.
    pub fn new(
        source: StreamPlayerSource,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Self, GraphError> {
        let format = source.format();
        let source_channels = usize::from(format.channels);
        if source_channels == 0 || source_channels > 2 {
            return Err(GraphError::InvalidPreparation);
        }
        let mut node = Self::dormant(sample_rate, max_frames)?;
        node.source = Some(source);
        node.format = format;
        node.source_channels = source_channels;
        Ok(node)
    }

    /// Builds a dormant player without an attached stream handle, ready to
    /// inherit a live stream via [`CustomNode::transfer_state_from`] during an
    /// atomic live-graph hot-swap. Off-audio preparation only.
    pub fn dormant(sample_rate: f32, max_frames: usize) -> Result<Self, GraphError> {
        let warp = WarpEngine::new(2, f64::from(sample_rate), max_frames)
            .map_err(|_| GraphError::InvalidPreparation)?;
        let cache_capacity = PLAYER_HISTORY_FRAMES
            .saturating_add(max_frames.saturating_mul(4))
            .saturating_add(PLAYER_CACHE_MARGIN);
        let cache = vec![0.0f32; cache_capacity.saturating_mul(2)];
        Ok(Self {
            source: None,
            format: StreamFormat {
                sample_rate: sample_rate.max(1.0).round() as u32,
                channels: 2,
                total_frames: 0,
                bits_per_sample: 32,
            },
            source_channels: 2,
            play: true,
            gain_db: 0.0,
            gain: 1.0,
            loop_enabled: false,
            speed: 1.0,
            warp_mode: 0,
            last_peak: 0.0,
            underruns: 0,
            cache_active: false,
            cache,
            cache_capacity,
            cache_base: 0,
            cache_len: 0,
            stream_read_frames: 0,
            cursor: 0.0,
            warp,
        })
    }

    pub fn format(&self) -> StreamFormat {
        self.format
    }

    pub fn source_underruns(&self) -> u64 {
        let source_underruns = self
            .source
            .as_ref()
            .map_or(0, StreamPlayerSource::underruns);
        self.underruns.saturating_add(source_underruns)
    }

    pub fn memory_bytes(&self) -> usize {
        self.source
            .as_ref()
            .map_or(0, StreamPlayerSource::memory_bytes)
            .saturating_add(self.warp.memory_bytes())
            .saturating_add(self.cache.len() * std::mem::size_of::<f32>())
    }

    fn apply_gain_and_meter(&mut self, out: &mut [&mut [f32]; 2], frames: usize) {
        let gain = self.gain;
        let mut peak = 0.0f32;
        for channel in out.iter_mut() {
            for sample in &mut channel[..frames] {
                let raw = *sample;
                let mut value = if raw.is_finite() { raw * gain } else { 0.0 };
                if !value.is_finite() {
                    value = 0.0;
                }
                *sample = value;
                peak = peak.max(value.abs());
            }
        }
        self.last_peak = peak;
    }

    fn zero_output(out: &mut [&mut [f32]; 2], frames: usize) {
        for channel in out.iter_mut() {
            channel[..frames].fill(0.0);
        }
    }

    fn activate_cache_if_needed(&mut self) {
        if (self.speed - 1.0).abs() <= 1e-6 && self.warp_mode == 0 {
            return;
        }
        if self.cache_active {
            return;
        }
        self.cache_active = true;
        self.cache_base = self.stream_read_frames as i64;
        self.cache_len = 0;
        self.cursor = self.stream_read_frames as f64;
        self.warp.reset();
    }

    fn ensure_cache(&mut self, frames: usize) {
        let floor_cursor = self.cursor.floor();
        let floor_cursor = if floor_cursor.is_finite() {
            floor_cursor.clamp(0.0, i64::MAX as f64) as i64
        } else {
            self.cache_base
        };
        let keep_from = floor_cursor.saturating_sub(PLAYER_HISTORY_FRAMES as i64);
        if self.cache_len > 0 && self.cache_base < keep_from {
            let drop = ((keep_from - self.cache_base) as usize).min(self.cache_len);
            if drop > 0 {
                let remain = self.cache_len - drop;
                let capacity = self.cache_capacity;
                for channel in 0..2 {
                    let base = channel * capacity;
                    self.cache
                        .copy_within(base + drop..base + drop + remain, base);
                }
                self.cache_base = self.cache_base.saturating_add(drop as i64);
                self.cache_len = remain;
            }
        }

        let end_source = self.cursor + frames as f64 * f64::from(self.speed);
        if !end_source.is_finite() {
            return;
        }
        let lookahead = (WSOLA_WINDOW_FRAMES + WSOLA_SEARCH_RADIUS) as i64 + 16;
        let required_end =
            (end_source.ceil().clamp(0.0, i64::MAX as f64) as i64).saturating_add(lookahead);
        while self.cache_base.saturating_add(self.cache_len as i64) <= required_end
            && self.cache_len < self.cache_capacity
        {
            let free = self.cache_capacity - self.cache_len;
            let want = free.clamp(1, PLAYER_READ_CHUNK_FRAMES);
            let offset = self.cache_len;
            let capacity = self.cache_capacity;
            let Some(source) = self.source.as_mut() else {
                break;
            };
            let got = if self.source_channels == 1 {
                let got = {
                    let mut views = [&mut self.cache[offset..offset + want]];
                    source.read_planar(&mut views, want)
                };
                if got > 0 {
                    let (left, right) = self.cache.split_at_mut(capacity);
                    right[offset..offset + got].copy_from_slice(&left[offset..offset + got]);
                }
                got
            } else {
                let (left, right) = self.cache.split_at_mut(capacity);
                let mut views = [
                    &mut left[offset..offset + want],
                    &mut right[offset..offset + want],
                ];
                source.read_planar(&mut views, want)
            };
            if got == 0 {
                if !source.is_playback_eof() && !source.is_playback_seeking() {
                    self.underruns = self.underruns.saturating_add(1);
                }
                break;
            }
            self.cache_len += got;
            self.stream_read_frames = self.stream_read_frames.saturating_add(got as u64);
        }
    }

    fn warp_mode_value(&self) -> WarpMode {
        match self.warp_mode {
            2 => WarpMode::Wsola,
            _ => WarpMode::Varispeed,
        }
    }

    fn process_block(&mut self, out: &mut [&mut [f32]; 2], frames: usize) {
        let frames = frames.min(out[0].len()).min(out[1].len());
        if !self.play || frames == 0 || self.source.is_none() {
            Self::zero_output(out, frames);
            self.last_peak = 0.0;
            return;
        }
        self.activate_cache_if_needed();
        let direct_fast = !self.cache_active && self.warp_mode == 0;
        if direct_fast {
            let (got, is_eof, is_seeking) = {
                let Some(source) = self.source.as_mut() else {
                    Self::zero_output(out, frames);
                    self.last_peak = 0.0;
                    return;
                };
                let got = if self.source_channels == 1 {
                    let got = {
                        let mut views = [&mut *out[0]];
                        source.read_planar(&mut views, frames)
                    };
                    if got > 0 {
                        let (left, right) = out.split_at_mut(1);
                        right[0][..got].copy_from_slice(&left[0][..got]);
                    }
                    got
                } else {
                    let (left, right) = out.split_at_mut(1);
                    let mut views = [&mut *left[0], &mut *right[0]];
                    source.read_planar(&mut views, frames)
                };
                (got, source.is_playback_eof(), source.is_playback_seeking())
            };
            if got < frames {
                if !is_eof && !is_seeking {
                    self.underruns = self.underruns.saturating_add(1);
                }
                for channel in out.iter_mut() {
                    channel[got..frames].fill(0.0);
                }
            }
            self.stream_read_frames = self.stream_read_frames.saturating_add(got as u64);
            self.cursor = self.stream_read_frames as f64;
            self.apply_gain_and_meter(out, frames);
            if self.loop_enabled
                && got > 0
                && is_eof
                && let Some(source) = self.source.as_mut()
            {
                source.request_seek(0);
                self.stream_read_frames = 0;
                self.cursor = 0.0;
            }
            return;
        }

        let cache_end = self.cache_base.saturating_add(self.cache_len as i64) as f64;
        if self.loop_enabled
            && self
                .source
                .as_ref()
                .is_some_and(StreamPlayerSource::is_playback_eof)
            && self.cursor >= cache_end
            && let Some(source) = self.source.as_mut()
        {
            source.request_seek(0);
            self.stream_read_frames = 0;
            self.cache_base = 0;
            self.cache_len = 0;
            self.cursor = 0.0;
            self.warp.reset();
        }
        self.ensure_cache(frames);
        if self.cache_len == 0 {
            Self::zero_output(out, frames);
            self.last_peak = 0.0;
            return;
        }
        let cache_len = self.cache_len;
        let capacity = self.cache_capacity;
        let base = self.cache_base as f64;
        let cursor = self.cursor;
        let speed = f64::from(self.speed);
        let mode = self.warp_mode_value();
        let cache = &self.cache;
        let source_views = [&cache[..cache_len], &cache[capacity..capacity + cache_len]];
        let result = self.warp.process_block_positioned(
            &source_views,
            base,
            out,
            frames,
            cursor,
            speed,
            mode,
        );
        if result.is_err() {
            Self::zero_output(out, frames);
        } else {
            self.apply_gain_and_meter(out, frames);
        }
        self.cursor += frames as f64 * speed;
    }
}

impl CustomNode for StreamPlayerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        let mut out = [out_l, out_r];
        self.process_block(&mut out, frames);
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.play = value >= 0.5,
            1 => {
                self.gain_db = value.clamp(-60.0, 12.0);
                let linear = 10.0f32.powf(self.gain_db / 20.0);
                self.gain = if linear.is_finite() { linear } else { 0.0 };
            }
            2 => {
                self.loop_enabled = value >= 0.5;
                if let Some(source) = self.source.as_mut() {
                    source.set_loop_enabled(self.loop_enabled);
                }
            }
            3 => {
                self.speed = value.clamp(0.25, 4.0);
                self.activate_cache_if_needed();
            }
            4 => {
                self.warp_mode = value.round().clamp(0.0, 2.0) as u8;
                self.activate_cache_if_needed();
            }
            _ => return false,
        }
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(if self.play { 1.0 } else { 0.0 }),
            1 => Some(self.gain_db),
            2 => Some(if self.loop_enabled { 1.0 } else { 0.0 }),
            3 => Some(self.speed),
            4 => Some(f32::from(self.warp_mode)),
            _ => None,
        }
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.last_peak),
            1 => {
                let total = self.format.total_frames;
                let normalized = if total == 0 {
                    0.0
                } else {
                    let position = self
                        .source
                        .as_ref()
                        .and_then(StreamPlayerSource::playhead_frame)
                        .map(|frame| frame as f64)
                        .unwrap_or(self.cursor);
                    (position / total as f64).clamp(0.0, 1.0) as f32
                };
                Some(normalized)
            }
            2 => Some(self.source_underruns() as f32),
            _ => None,
        }
    }

    fn reset(&mut self) {
        if let Some(source) = self.source.as_mut() {
            source.request_seek(0);
        }
        self.last_peak = 0.0;
        self.underruns = 0;
        self.cache_active = false;
        self.cache_base = 0;
        self.cache_len = 0;
        self.stream_read_frames = 0;
        self.cursor = 0.0;
        self.cache.fill(0.0);
        self.warp.reset();
        self.activate_cache_if_needed();
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        let Some(source) = self.source.as_mut() else {
            return false;
        };
        match opcode {
            CMD_SEEK => {
                if args.is_empty() || !args[0].is_finite() || args[0] < 0.0 {
                    return false;
                }
                let mut target = if args.len() >= 2 && args[1].is_finite() && args[1] >= 0.0 {
                    let lo = args[0].round() as u64;
                    let hi = args[1].round() as u64;
                    lo.saturating_add(hi.saturating_mul(16_777_216))
                } else {
                    args[0].round() as u64
                };
                target = target.min(i64::MAX as u64);
                if self.format.total_frames > 0 {
                    target = target.min(self.format.total_frames);
                }
                source.request_seek(target);
                self.cache_base = target as i64;
                self.cache_len = 0;
                self.stream_read_frames = target;
                self.cursor = target as f64;
                self.warp.reset();
                true
            }
            CMD_SET_LOOP_RANGE => {
                if args.len() < 2
                    || !args[0].is_finite()
                    || !args[1].is_finite()
                    || args[0] < 0.0
                    || args[1] < 0.0
                {
                    return false;
                }
                let start = args[0].round() as u64;
                let end = args[1].round() as u64;
                source.set_loop_range(start, end)
            }
            _ => false,
        }
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        if self.source.is_none() && prev.source.is_some() {
            std::mem::swap(&mut self.source, &mut prev.source);
            self.format = prev.format;
            self.source_channels = prev.source_channels;
            self.last_peak = prev.last_peak;
            self.underruns = prev.underruns;
            self.cache_active = prev.cache_active;
            self.cache_base = prev.cache_base;
            self.cache_len = prev.cache_len;
            self.stream_read_frames = prev.stream_read_frames;
            self.cursor = prev.cursor;
            if self.cache.len() == prev.cache.len() {
                std::mem::swap(&mut self.cache, &mut prev.cache);
                self.cache_capacity = prev.cache_capacity;
                std::mem::swap(&mut self.warp, &mut prev.warp);
            } else {
                self.cache_len = 0;
                self.cache_active = false;
                self.warp.reset();
            }
            if let Some(source) = self.source.as_mut() {
                source.set_loop_enabled(self.loop_enabled);
            }
            self.activate_cache_if_needed();
            return true;
        }
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }

    fn tail_samples(&self) -> Option<u32> {
        None
    }
}

/// Control-thread factory pre-staged with playback streams.
pub struct StreamPlayerFactory {
    spec: CustomNodeSpec,
    slots: Mutex<Vec<Option<StreamPlayerSource>>>,
}

impl StreamPlayerFactory {
    pub fn new(sources: Vec<StreamPlayerSource>) -> Self {
        Self {
            spec: player_spec(),
            slots: Mutex::new(sources.into_iter().map(Some).collect()),
        }
    }

    pub fn from_playback(streams: Vec<PlaybackStream>) -> Self {
        Self::new(
            streams
                .into_iter()
                .map(StreamPlayerSource::Playback)
                .collect(),
        )
    }

    pub fn from_looped(streams: Vec<LoopedPlaybackStream>) -> Self {
        Self::new(
            streams
                .into_iter()
                .map(|stream| StreamPlayerSource::Looped(Box::new(stream)))
                .collect(),
        )
    }

    pub fn with_source(source: StreamPlayerSource) -> Self {
        Self::new(vec![source])
    }
}

impl CustomNodeFactory for StreamPlayerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_state: true,
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let source = {
            let mut slots = self
                .slots
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if slots.is_empty() {
                return Err(GraphError::InvalidPreparation);
            }
            if let Some(index) = config.get("streamIndex") {
                if !index.is_finite() || index < 0.0 {
                    return Err(GraphError::InvalidPreparation);
                }
                let index = index.round() as usize;
                if index >= slots.len() {
                    return Err(GraphError::InvalidPreparation);
                }
                // If already claimed by a live plan, prepare a dormant node so
                // `ExecutionPlan::transfer_live_state_from` can carry the live
                // stream across a hot-swap without failing graph preparation.
                slots[index].take()
            } else if let Some(position) = slots.iter().position(Option::is_some) {
                slots[position].take()
            } else {
                None
            }
        };
        let mut node = match source {
            Some(source) => StreamPlayerNode::new(source, sample_rate, max_frames)?,
            None => StreamPlayerNode::dormant(sample_rate, max_frames)?,
        };
        if let Some(play) = config.get("play") {
            node.set_parameter(0, play as f32);
        }
        if let Some(gain_db) = config.get("gainDb") {
            node.set_parameter(1, gain_db as f32);
        }
        if let Some(loop_enabled) = config.get("loopEnabled") {
            node.set_parameter(2, loop_enabled as f32);
        }
        if let Some(speed) = config.get("speed") {
            node.set_parameter(3, speed as f32);
        }
        if let Some(warp_mode) = config.get("warpMode") {
            node.set_parameter(4, warp_mode as f32);
        }
        Ok(Box::new(node))
    }
}

/// Real-time recording custom node with stereo pass-through. `process` is
/// allocation-, lock-, and syscall-free.
pub struct StreamRecorderNode {
    stream: Option<RecordStream>,
    channels: usize,
    record: bool,
    passthrough: bool,
    last_peak: f32,
}

impl StreamRecorderNode {
    /// Builds a recorder around a pre-staged record stream. Off-audio only.
    pub fn new(stream: RecordStream) -> Result<Self, GraphError> {
        let format = stream.format();
        let channels = usize::from(format.channels);
        if channels == 0 || channels > 2 {
            return Err(GraphError::InvalidPreparation);
        }
        Ok(Self {
            stream: Some(stream),
            channels,
            record: false,
            passthrough: true,
            last_peak: 0.0,
        })
    }

    /// Builds a dormant recorder ready to inherit an active [`RecordStream`]
    /// via [`CustomNode::transfer_state_from`] during a live graph hot-swap.
    pub fn dormant() -> Self {
        Self {
            stream: None,
            channels: 2,
            record: false,
            passthrough: true,
            last_peak: 0.0,
        }
    }

    pub fn format(&self) -> Option<StreamFormat> {
        self.stream.as_ref().map(RecordStream::format)
    }

    pub fn memory_bytes(&self) -> usize {
        self.stream.as_ref().map_or(0, RecordStream::memory_bytes)
    }

    pub fn overruns(&self) -> u64 {
        self.stream.as_ref().map_or(0, RecordStream::overruns)
    }
}

impl CustomNode for StreamRecorderNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let requested_frames = ctx.frames();
        let input = ctx.input_audio(0);
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        let total_frames = requested_frames.min(out_l.len()).min(out_r.len());
        let mut peak = 0.0f32;
        if let Some([in_l, in_r]) = input {
            let frames = total_frames.min(in_l.len()).min(in_r.len());
            for index in 0..frames {
                let l = in_l[index];
                let r = in_r[index];
                if l.is_finite() {
                    peak = peak.max(l.abs());
                }
                if r.is_finite() {
                    peak = peak.max(r.abs());
                }
            }
            if self.record
                && frames > 0
                && let Some(stream) = self.stream.as_mut()
            {
                if self.channels == 1 {
                    let views = [&in_l[..frames]];
                    let _ = stream.write_planar(&views, frames);
                } else {
                    let views = [&in_l[..frames], &in_r[..frames]];
                    let _ = stream.write_planar(&views, frames);
                }
            }
            if self.passthrough {
                out_l[..frames].copy_from_slice(&in_l[..frames]);
                out_r[..frames].copy_from_slice(&in_r[..frames]);
                if frames < total_frames {
                    out_l[frames..].fill(0.0);
                    out_r[frames..].fill(0.0);
                }
            } else {
                out_l[..total_frames].fill(0.0);
                out_r[..total_frames].fill(0.0);
            }
        } else {
            out_l[..total_frames].fill(0.0);
            out_r[..total_frames].fill(0.0);
        }
        self.last_peak = peak;
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.record = value >= 0.5,
            1 => self.passthrough = value >= 0.5,
            _ => return false,
        }
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(if self.record { 1.0 } else { 0.0 }),
            1 => Some(if self.passthrough { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.last_peak),
            1 => Some(if self.record { 1.0 } else { 0.0 }),
            2 => Some(self.overruns() as f32),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.last_peak = 0.0;
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        if self.stream.is_none() && prev.stream.is_some() {
            std::mem::swap(&mut self.stream, &mut prev.stream);
            self.channels = prev.channels;
            self.last_peak = prev.last_peak;
            return true;
        }
        false
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

/// Control-thread factory pre-staged with record streams.
pub struct StreamRecorderFactory {
    spec: CustomNodeSpec,
    slots: Mutex<Vec<Option<RecordStream>>>,
}

impl StreamRecorderFactory {
    pub fn new(streams: Vec<RecordStream>) -> Self {
        Self {
            spec: recorder_spec(),
            slots: Mutex::new(streams.into_iter().map(Some).collect()),
        }
    }

    pub fn with_stream(stream: RecordStream) -> Self {
        Self::new(vec![stream])
    }
}

impl CustomNodeFactory for StreamRecorderFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn always_active(&self) -> bool {
        true
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_state: true,
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let stream = {
            let mut slots = self
                .slots
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if slots.is_empty() {
                return Err(GraphError::InvalidPreparation);
            }
            if let Some(index) = config.get("streamIndex") {
                if !index.is_finite() || index < 0.0 {
                    return Err(GraphError::InvalidPreparation);
                }
                let index = index.round() as usize;
                if index >= slots.len() {
                    return Err(GraphError::InvalidPreparation);
                }
                slots[index].take()
            } else if let Some(position) = slots.iter().position(Option::is_some) {
                slots[position].take()
            } else {
                None
            }
        };
        let mut node = match stream {
            Some(stream) => StreamRecorderNode::new(stream)?,
            None => StreamRecorderNode::dormant(),
        };
        if let Some(record) = config.get("record") {
            node.set_parameter(0, record as f32);
        }
        if let Some(passthrough) = config.get("passthrough") {
            node.set_parameter(1, passthrough as f32);
        }
        Ok(Box::new(node))
    }
}

/// Registers both stream node factories into `registry`.
pub fn register_stream_nodes(
    registry: &mut NodeRegistry,
    players: Vec<StreamPlayerSource>,
    recorders: Vec<RecordStream>,
) -> Result<(), GraphError> {
    registry.register(StreamPlayerFactory::new(players))?;
    registry.register(StreamRecorderFactory::new(recorders))?;
    Ok(())
}

/// Registers only the stream player factory.
pub fn register_stream_player(
    registry: &mut NodeRegistry,
    players: Vec<StreamPlayerSource>,
) -> Result<(), GraphError> {
    registry.register(StreamPlayerFactory::new(players))
}

/// Registers only the stream recorder factory.
pub fn register_stream_recorder(
    registry: &mut NodeRegistry,
    recorders: Vec<RecordStream>,
) -> Result<(), GraphError> {
    registry.register(StreamRecorderFactory::new(recorders))
}
