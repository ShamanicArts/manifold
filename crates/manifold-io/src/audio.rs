//! Host audio I/O ports and a deterministic in-memory duplex backend.
//!
//! The [`AudioIoBackend`] trait is the single port platform drivers plug into.
//! `AudioIoBackend` implementations own OS handles; Manifold graph execution
//! stays behind this boundary with zero OS audio dependencies.

use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Maximum synthetic loopback round-trip delay supported by [`LoopbackAudioBackend`].
pub const MAX_LOOPBACK_DELAY_FRAMES: usize = 8192;

/// Callback invoked by a duplex audio backend for each hardware block.
pub type AudioCallback = Box<dyn FnMut(&[&[f32]], &mut [&mut [f32]], usize) + Send + 'static>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioDeviceDirection {
    Input,
    Output,
    Duplex,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub direction: AudioDeviceDirection,
    pub input_channels: u16,
    pub output_channels: u16,
    pub supported_sample_rates: Vec<u32>,
    pub min_buffer_frames: u32,
    pub max_buffer_frames: u32,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioStreamConfig {
    pub device_id: String,
    pub sample_rate: u32,
    pub buffer_frames: usize,
    pub input_channels: u16,
    pub output_channels: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioIoError {
    DeviceNotFound(String),
    UnsupportedSampleRate(u32),
    UnsupportedBufferSize(usize),
    UnsupportedChannelCount,
    AlreadyRunning,
    NotRunning,
    StreamLost(String),
    InvalidConfig(String),
}

impl fmt::Display for AudioIoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DeviceNotFound(id) => write!(formatter, "audio device not found: {id}"),
            Self::UnsupportedSampleRate(rate) => {
                write!(formatter, "unsupported sample rate: {rate} Hz")
            }
            Self::UnsupportedBufferSize(frames) => {
                write!(formatter, "unsupported buffer size: {frames} frames")
            }
            Self::UnsupportedChannelCount => write!(formatter, "unsupported channel count"),
            Self::AlreadyRunning => write!(formatter, "audio stream is already running"),
            Self::NotRunning => write!(formatter, "audio stream is not running"),
            Self::StreamLost(reason) => write!(formatter, "audio stream lost: {reason}"),
            Self::InvalidConfig(reason) => write!(formatter, "invalid audio config: {reason}"),
        }
    }
}

impl std::error::Error for AudioIoError {}

/// Plain snapshot of lock-free audio-thread telemetry atomics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IoTelemetrySnapshot {
    pub callbacks: u64,
    pub input_xruns: u64,
    pub output_xruns: u64,
    pub frames_processed: u64,
    pub reported_input_latency_frames: u32,
    pub reported_output_latency_frames: u32,
}

pub(crate) struct TelemetryCounters {
    callbacks: AtomicU64,
    input_xruns: AtomicU64,
    output_xruns: AtomicU64,
    frames_processed: AtomicU64,
    reported_input_latency_frames: AtomicU32,
    reported_output_latency_frames: AtomicU32,
}

impl TelemetryCounters {
    pub(crate) fn new(
        reported_input_latency_frames: u32,
        reported_output_latency_frames: u32,
    ) -> Self {
        Self {
            callbacks: AtomicU64::new(0),
            input_xruns: AtomicU64::new(0),
            output_xruns: AtomicU64::new(0),
            frames_processed: AtomicU64::new(0),
            reported_input_latency_frames: AtomicU32::new(reported_input_latency_frames),
            reported_output_latency_frames: AtomicU32::new(reported_output_latency_frames),
        }
    }

    #[cfg(feature = "cpal-backend")]
    pub(crate) fn record_callback(&self, frames: usize) {
        self.callbacks.fetch_add(1, Ordering::Relaxed);
        self.frames_processed
            .fetch_add(frames as u64, Ordering::Relaxed);
    }

    #[cfg(feature = "cpal-backend")]
    pub(crate) fn record_input_xrun(&self) {
        self.input_xruns.fetch_add(1, Ordering::Relaxed);
    }

    #[cfg(feature = "cpal-backend")]
    pub(crate) fn record_output_xrun(&self) {
        self.output_xruns.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn snapshot(&self) -> IoTelemetrySnapshot {
        IoTelemetrySnapshot {
            callbacks: self.callbacks.load(Ordering::Relaxed),
            input_xruns: self.input_xruns.load(Ordering::Relaxed),
            output_xruns: self.output_xruns.load(Ordering::Relaxed),
            frames_processed: self.frames_processed.load(Ordering::Relaxed),
            reported_input_latency_frames: self
                .reported_input_latency_frames
                .load(Ordering::Relaxed),
            reported_output_latency_frames: self
                .reported_output_latency_frames
                .load(Ordering::Relaxed),
        }
    }
}

/// Port implemented by OS audio backends (or [`LoopbackAudioBackend`]).
pub trait AudioIoBackend {
    fn enumerate_devices(&self) -> Result<Vec<AudioDeviceInfo>, AudioIoError>;
    fn open_duplex(
        &mut self,
        config: AudioStreamConfig,
        callback: AudioCallback,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioIoError>;
}

/// Handle to one opened duplex audio stream.
pub trait AudioStreamHandle {
    fn start(&mut self) -> Result<(), AudioIoError>;
    fn stop(&mut self) -> Result<(), AudioIoError>;
    fn is_running(&self) -> bool;
    fn config(&self) -> &AudioStreamConfig;
    fn telemetry(&self) -> IoTelemetrySnapshot;
    /// Reopens/clears a lost stream if the backend can recover it. Returns
    /// `true` when a lost stream was recovered.
    fn recover_if_lost(&mut self) -> Result<bool, AudioIoError>;
}

/// Deterministic xrun counts applied to a pumped loopback block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct XrunInjection {
    pub input_xruns: u64,
    pub output_xruns: u64,
}

type XrunHook = Box<dyn FnMut(u64) -> XrunInjection + Send + 'static>;

struct LoopbackShared {
    config: AudioStreamConfig,
    round_trip_delay_frames: usize,
    running: bool,
    lost: Option<String>,
    callback: AudioCallback,
    input_buffers: Vec<Vec<f32>>,
    output_buffers: Vec<Vec<f32>>,
    history: Vec<Vec<f32>>,
    history_len: usize,
    frames_written: u64,
    telemetry: Arc<TelemetryCounters>,
}

impl LoopbackShared {
    fn pump_one(&mut self, injection: XrunInjection) -> Result<(), AudioIoError> {
        if let Some(reason) = &self.lost {
            return Err(AudioIoError::StreamLost(reason.clone()));
        }
        if !self.running {
            return Err(AudioIoError::NotRunning);
        }

        let frames = self.config.buffer_frames;
        let total_offset = (self.round_trip_delay_frames + frames) as u64;
        let history_len = self.history_len as u64;
        let frames_written = self.frames_written;
        if injection.input_xruns > 0 {
            self.telemetry
                .input_xruns
                .fetch_add(injection.input_xruns, Ordering::Relaxed);
            for channel in &mut self.input_buffers {
                channel.fill(0.0);
            }
        } else {
            for (channel_index, input) in self.input_buffers.iter_mut().enumerate() {
                let history = &self.history[channel_index];
                for (sample_index, sample) in input.iter_mut().enumerate() {
                    let global = frames_written + sample_index as u64;
                    if global >= total_offset {
                        let source = (global - total_offset) % history_len;
                        *sample = history[source as usize];
                    } else {
                        *sample = 0.0;
                    }
                }
            }
        }
        for channel in &mut self.output_buffers {
            channel.fill(0.0);
        }

        let Self {
            callback,
            input_buffers,
            output_buffers,
            ..
        } = self;
        {
            let inputs: Vec<&[f32]> = input_buffers.iter().map(Vec::as_slice).collect();
            let mut outputs: Vec<&mut [f32]> =
                output_buffers.iter_mut().map(Vec::as_mut_slice).collect();
            callback(&inputs, &mut outputs, frames);
        }

        if injection.output_xruns > 0 {
            self.telemetry
                .output_xruns
                .fetch_add(injection.output_xruns, Ordering::Relaxed);
            let frames_written = self.frames_written;
            for history in &mut self.history {
                for sample_index in 0..frames {
                    let target = (frames_written + sample_index as u64) % history_len;
                    history[target as usize] = 0.0;
                }
            }
        } else {
            let output_channels = self.output_buffers.len().max(1);
            let frames_written = self.frames_written;
            for (channel_index, history) in self.history.iter_mut().enumerate() {
                let source_channel = channel_index % output_channels;
                for (sample_index, &sample) in self.output_buffers[source_channel]
                    .iter()
                    .enumerate()
                    .take(frames)
                {
                    let target = (frames_written + sample_index as u64) % history_len;
                    history[target as usize] = sample;
                }
            }
        }

        self.telemetry.callbacks.fetch_add(1, Ordering::Relaxed);
        self.telemetry
            .frames_processed
            .fetch_add(frames as u64, Ordering::Relaxed);
        self.frames_written = self.frames_written.wrapping_add(frames as u64);
        Ok(())
    }
}

struct LoopbackStreamHandle {
    shared: Arc<Mutex<LoopbackShared>>,
    config: AudioStreamConfig,
    telemetry: Arc<TelemetryCounters>,
}

fn lock_state(state: &Mutex<LoopbackShared>) -> MutexGuard<'_, LoopbackShared> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AudioStreamHandle for LoopbackStreamHandle {
    fn start(&mut self) -> Result<(), AudioIoError> {
        let mut shared = lock_state(&self.shared);
        if let Some(reason) = &shared.lost {
            return Err(AudioIoError::StreamLost(reason.clone()));
        }
        if shared.running {
            return Err(AudioIoError::AlreadyRunning);
        }
        shared.running = true;
        Ok(())
    }

    fn stop(&mut self) -> Result<(), AudioIoError> {
        let mut shared = lock_state(&self.shared);
        if !shared.running {
            return Err(AudioIoError::NotRunning);
        }
        shared.running = false;
        Ok(())
    }

    fn is_running(&self) -> bool {
        let shared = lock_state(&self.shared);
        shared.running && shared.lost.is_none()
    }

    fn config(&self) -> &AudioStreamConfig {
        &self.config
    }

    fn telemetry(&self) -> IoTelemetrySnapshot {
        self.telemetry.snapshot()
    }

    fn recover_if_lost(&mut self) -> Result<bool, AudioIoError> {
        let mut shared = lock_state(&self.shared);
        Ok(shared.lost.take().is_some())
    }
}

/// Deterministic in-memory duplex audio backend.
///
/// Output produced by the callback is fed back into the duplex input after
/// `round_trip_delay_frames` plus one callback block of scheduling latency.
/// Tests and hosts can pump blocks synchronously without any OS audio device.
pub struct LoopbackAudioBackend {
    pub round_trip_delay_frames: usize,
    devices: Vec<AudioDeviceInfo>,
    xrun_hook: Option<XrunHook>,
    pending_xruns: XrunInjection,
    active: Option<Arc<Mutex<LoopbackShared>>>,
    next_block_index: u64,
    reported_latency_frames: (u32, u32),
}

impl Default for LoopbackAudioBackend {
    fn default() -> Self {
        Self::new(0)
    }
}

impl LoopbackAudioBackend {
    pub fn new(round_trip_delay_frames: usize) -> Self {
        Self {
            round_trip_delay_frames: round_trip_delay_frames.min(MAX_LOOPBACK_DELAY_FRAMES),
            devices: default_loopback_devices(),
            xrun_hook: None,
            pending_xruns: XrunInjection::default(),
            active: None,
            next_block_index: 0,
            reported_latency_frames: (0, 0),
        }
    }

    pub fn set_round_trip_delay_frames(&mut self, round_trip_delay_frames: usize) {
        self.round_trip_delay_frames = round_trip_delay_frames.min(MAX_LOOPBACK_DELAY_FRAMES);
    }

    pub fn set_reported_latency_frames(&mut self, input_frames: u32, output_frames: u32) {
        self.reported_latency_frames = (input_frames, output_frames);
    }

    pub fn set_xrun_hook<F>(&mut self, hook: F)
    where
        F: FnMut(u64) -> XrunInjection + Send + 'static,
    {
        self.xrun_hook = Some(Box::new(hook));
    }

    pub fn clear_xrun_hook(&mut self) {
        self.xrun_hook = None;
    }

    /// Schedule xrun counts to be applied to the next pumped block.
    pub fn inject_xrun(&mut self, input_xruns: u64, output_xruns: u64) {
        self.pending_xruns.input_xruns += input_xruns;
        self.pending_xruns.output_xruns += output_xruns;
    }

    /// Simulate a hardware/stream loss that must be cleared via
    /// [`AudioStreamHandle::recover_if_lost`].
    pub fn simulate_stream_loss(&mut self, reason: impl Into<String>) -> Result<(), AudioIoError> {
        let Some(active) = &self.active else {
            return Err(AudioIoError::NotRunning);
        };
        let mut shared = lock_state(active);
        shared.lost = Some(reason.into());
        Ok(())
    }

    pub fn pump_block(&mut self) -> Result<(), AudioIoError> {
        let Some(active) = self.active.clone() else {
            return Err(AudioIoError::NotRunning);
        };
        let block_index = self.next_block_index;
        let mut injection = self.pending_xruns;
        self.pending_xruns = XrunInjection::default();
        if let Some(hook) = &mut self.xrun_hook {
            let hooked = hook(block_index);
            injection.input_xruns += hooked.input_xruns;
            injection.output_xruns += hooked.output_xruns;
        }
        self.next_block_index = self.next_block_index.wrapping_add(1);
        lock_state(&active).pump_one(injection)
    }

    pub fn pump_blocks(&mut self, blocks: usize) -> Result<(), AudioIoError> {
        for _ in 0..blocks {
            self.pump_block()?;
        }
        Ok(())
    }
}

impl AudioIoBackend for LoopbackAudioBackend {
    fn enumerate_devices(&self) -> Result<Vec<AudioDeviceInfo>, AudioIoError> {
        Ok(self.devices.clone())
    }

    fn open_duplex(
        &mut self,
        config: AudioStreamConfig,
        callback: AudioCallback,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioIoError> {
        let device = self
            .devices
            .iter()
            .find(|device| device.id == config.device_id)
            .cloned()
            .ok_or_else(|| AudioIoError::DeviceNotFound(config.device_id.clone()))?;
        if device.direction != AudioDeviceDirection::Duplex {
            return Err(AudioIoError::InvalidConfig(format!(
                "device '{}' is not a duplex device",
                device.id
            )));
        }
        if !device.supported_sample_rates.contains(&config.sample_rate) {
            return Err(AudioIoError::UnsupportedSampleRate(config.sample_rate));
        }
        if config.input_channels == 0
            || config.input_channels > device.input_channels
            || config.output_channels == 0
            || config.output_channels > device.output_channels
        {
            return Err(AudioIoError::UnsupportedChannelCount);
        }
        if config.buffer_frames < device.min_buffer_frames as usize
            || config.buffer_frames > device.max_buffer_frames as usize
        {
            return Err(AudioIoError::UnsupportedBufferSize(config.buffer_frames));
        }

        let delay = self.round_trip_delay_frames.min(MAX_LOOPBACK_DELAY_FRAMES);
        self.round_trip_delay_frames = delay;
        let frames = config.buffer_frames;
        let history_len = (delay + frames).max(1);
        let telemetry = Arc::new(TelemetryCounters::new(
            self.reported_latency_frames.0,
            self.reported_latency_frames.1,
        ));
        let shared = Arc::new(Mutex::new(LoopbackShared {
            config: config.clone(),
            round_trip_delay_frames: delay,
            running: false,
            lost: None,
            callback,
            input_buffers: vec![vec![0.0; frames]; config.input_channels as usize],
            output_buffers: vec![vec![0.0; frames]; config.output_channels as usize],
            history: vec![vec![0.0; history_len]; config.input_channels as usize],
            history_len,
            frames_written: 0,
            telemetry: telemetry.clone(),
        }));
        self.active = Some(shared.clone());
        Ok(Box::new(LoopbackStreamHandle {
            shared,
            config,
            telemetry,
        }))
    }
}

fn default_loopback_devices() -> Vec<AudioDeviceInfo> {
    let rates = vec![44_100, 48_000, 88_200, 96_000];
    vec![
        AudioDeviceInfo {
            id: "loopback-duplex".to_string(),
            name: "Loopback Duplex".to_string(),
            direction: AudioDeviceDirection::Duplex,
            input_channels: 2,
            output_channels: 2,
            supported_sample_rates: rates.clone(),
            min_buffer_frames: 16,
            max_buffer_frames: 4096,
            is_default: true,
        },
        AudioDeviceInfo {
            id: "loopback-input".to_string(),
            name: "Loopback Input Capture".to_string(),
            direction: AudioDeviceDirection::Input,
            input_channels: 2,
            output_channels: 0,
            supported_sample_rates: rates.clone(),
            min_buffer_frames: 16,
            max_buffer_frames: 4096,
            is_default: false,
        },
        AudioDeviceInfo {
            id: "loopback-output".to_string(),
            name: "Loopback Output Playback".to_string(),
            direction: AudioDeviceDirection::Output,
            input_channels: 0,
            output_channels: 2,
            supported_sample_rates: rates,
            min_buffer_frames: 16,
            max_buffer_frames: 4096,
            is_default: false,
        },
    ]
}
