//! Real-time hardware audio I/O adapter backed by [`cpal`] (PipeWire/ALSA,
//! CoreAudio, WASAPI).
//!
//! Enabled via the opt-in `cpal-backend` (or `hardware`) feature. All audio
//! callback buffers and any duplex input->output bridge ring are preallocated
//! off the audio thread before stream creation; the audio callback itself
//! performs zero heap allocations, zero locks, and zero panics.

use std::cell::UnsafeCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, Device, FromSample, Host, SampleFormat, SizedSample, Stream, StreamConfig,
    SupportedBufferSize,
};

use crate::audio::{
    AudioCallback, AudioDeviceDirection, AudioDeviceInfo, AudioIoBackend, AudioIoError,
    AudioStreamConfig, AudioStreamHandle, IoTelemetrySnapshot, TelemetryCounters,
};

const COMMON_SAMPLE_RATES: [u32; 5] = [44_100, 48_000, 88_200, 96_000, 192_000];
const MAX_CHANNELS: usize = 32;
const MIN_SCRATCH_FRAMES: usize = 4096;
const MAX_BUFFER_FRAMES: usize = 65_536;

#[repr(align(64))]
struct CachePaddedAtomicUsize(AtomicUsize);

/// Lock-free SPSC ring transferring interleaved `f32` frames from a capture
/// callback to a playback callback for full-duplex hardware operation.
struct DuplexCaptureRing {
    channels: usize,
    capacity_frames: usize,
    buffer: Box<[UnsafeCell<f32>]>,
    write_pos: CachePaddedAtomicUsize,
    read_pos: CachePaddedAtomicUsize,
}

// SAFETY: Single-producer (input callback thread) writes exclusively to slots
// outside `[read_pos, write_pos)`, single-consumer (output callback thread)
// reads exclusively from `[read_pos, write_pos)`, synchronized via Acquire/Release
// on `write_pos` and `read_pos`.
unsafe impl Sync for DuplexCaptureRing {}
unsafe impl Send for DuplexCaptureRing {}

impl DuplexCaptureRing {
    fn new(channels: usize, capacity_frames: usize) -> Self {
        let cap = capacity_frames.max(256).next_power_of_two();
        let total = cap * channels.max(1);
        let mut storage = Vec::with_capacity(total);
        for _ in 0..total {
            storage.push(UnsafeCell::new(0.0));
        }
        Self {
            channels: channels.max(1),
            capacity_frames: cap,
            buffer: storage.into_boxed_slice(),
            write_pos: CachePaddedAtomicUsize(AtomicUsize::new(0)),
            read_pos: CachePaddedAtomicUsize(AtomicUsize::new(0)),
        }
    }

    fn push_interleaved<T>(&self, data: &[T]) -> bool
    where
        T: SizedSample,
        f32: FromSample<T>,
    {
        let ch = self.channels;
        let frames = data.len() / ch;
        if frames == 0 {
            return true;
        }
        let write = self.write_pos.0.load(Ordering::Relaxed);
        let read = self.read_pos.0.load(Ordering::Acquire);
        let used = write.wrapping_sub(read);
        let free = self.capacity_frames.saturating_sub(used);
        let to_write = frames.min(free);
        let mask = self.capacity_frames - 1;
        for f in 0..to_write {
            let dst_base = ((write.wrapping_add(f)) & mask) * ch;
            let src_base = f * ch;
            for c in 0..ch {
                let s = data[src_base + c].to_sample::<f32>();
                // SAFETY: slot is within `free` window owned exclusively by producer.
                unsafe {
                    *self.buffer[dst_base + c].get() = if s.is_finite() { s } else { 0.0 };
                }
            }
        }
        self.write_pos
            .0
            .store(write.wrapping_add(to_write), Ordering::Release);
        to_write == frames
    }

    fn pop_planar(&self, planar: &mut [f32], stride: usize, frames: usize) -> bool {
        let ch = self.channels;
        let read = self.read_pos.0.load(Ordering::Relaxed);
        let write = self.write_pos.0.load(Ordering::Acquire);
        let available = write.wrapping_sub(read);
        let to_read = frames.min(available);
        let mask = self.capacity_frames - 1;
        for f in 0..to_read {
            let src_base = ((read.wrapping_add(f)) & mask) * ch;
            for c in 0..ch {
                // SAFETY: slot is within `available` window owned exclusively by consumer.
                let sample = unsafe { *self.buffer[src_base + c].get() };
                planar[c * stride + f] = sample;
            }
        }
        for c in 0..ch {
            planar[c * stride + to_read..c * stride + frames].fill(0.0);
        }
        self.read_pos
            .0
            .store(read.wrapping_add(to_read), Ordering::Release);
        to_read == frames
    }

    /// Clear buffered positions while both producer and consumer streams are stopped.
    fn reset_while_stopped(&self) {
        self.write_pos.0.store(0, Ordering::Release);
        self.read_pos.0.store(0, Ordering::Release);
    }
}

/// Hardware [`AudioIoBackend`] backed by [`cpal`].
pub struct CpalAudioBackend {
    host: Host,
}

impl CpalAudioBackend {
    /// Create a backend using the platform's default [`cpal`] host
    /// (ALSA/PipeWire on Linux, CoreAudio on macOS, WASAPI on Windows).
    pub fn default_host() -> Self {
        Self {
            host: cpal::default_host(),
        }
    }

    /// Wrap an explicit [`cpal::Host`] (for example ASIO, JACK, or PipeWire).
    pub fn from_host(host: Host) -> Self {
        Self { host }
    }

    fn find_device(&self, id: &str, want_output: bool) -> Result<Device, AudioIoError> {
        if id.is_empty() || id.eq_ignore_ascii_case("default") {
            let dev = if want_output {
                self.host.default_output_device()
            } else {
                self.host.default_input_device()
            };
            return dev.ok_or_else(|| AudioIoError::DeviceNotFound("default".to_string()));
        }
        let devices = self
            .host
            .devices()
            .map_err(|e| AudioIoError::StreamLost(e.to_string()))?;
        let mut id_fallback: Option<Device> = None;
        for device in devices {
            let supports_dir = if want_output {
                device.supports_output()
            } else {
                device.supports_input()
            };
            let matches_id = device.id().ok().is_some_and(|d| d.to_string() == id);
            if matches_id {
                if supports_dir {
                    return Ok(device);
                }
                if id_fallback.is_none() {
                    id_fallback = Some(device);
                }
                continue;
            }
            let matches_name = device.description().ok().is_some_and(|d| d.name() == id);
            if matches_name && supports_dir {
                return Ok(device);
            }
        }
        if let Some(dev) = id_fallback {
            return Ok(dev);
        }
        Err(AudioIoError::DeviceNotFound(id.to_string()))
    }
}

impl Default for CpalAudioBackend {
    fn default() -> Self {
        Self::default_host()
    }
}

fn describe_device(
    device: &Device,
    default_in_id: Option<&str>,
    default_out_id: Option<&str>,
) -> Option<AudioDeviceInfo> {
    let id = device.id().ok()?.to_string();
    let name = device
        .description()
        .ok()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|| id.clone());

    let mut input_channels = 0u16;
    let mut output_channels = 0u16;
    let mut min_buf = u32::MAX;
    let mut max_buf = 0u32;
    let mut rates = Vec::new();

    if let Ok(configs) = device.supported_input_configs() {
        for range in configs {
            input_channels = input_channels.max(range.channels());
            if let SupportedBufferSize::Range { min, max } = range.buffer_size() {
                min_buf = min_buf.min(*min);
                max_buf = max_buf.max(*max);
            }
            for &rate in &COMMON_SAMPLE_RATES {
                if rate >= range.min_sample_rate()
                    && rate <= range.max_sample_rate()
                    && !rates.contains(&rate)
                {
                    rates.push(rate);
                }
            }
        }
    }

    if let Ok(configs) = device.supported_output_configs() {
        for range in configs {
            output_channels = output_channels.max(range.channels());
            if let SupportedBufferSize::Range { min, max } = range.buffer_size() {
                min_buf = min_buf.min(*min);
                max_buf = max_buf.max(*max);
            }
            for &rate in &COMMON_SAMPLE_RATES {
                if rate >= range.min_sample_rate()
                    && rate <= range.max_sample_rate()
                    && !rates.contains(&rate)
                {
                    rates.push(rate);
                }
            }
        }
    }

    if input_channels == 0 && output_channels == 0 {
        return None;
    }

    let direction = match (input_channels > 0, output_channels > 0) {
        (true, true) => AudioDeviceDirection::Duplex,
        (true, false) => AudioDeviceDirection::Input,
        (false, true) => AudioDeviceDirection::Output,
        (false, false) => return None,
    };
    rates.sort_unstable();
    let is_default = default_out_id.is_some_and(|d| d == id)
        || (output_channels == 0 && default_in_id.is_some_and(|d| d == id));

    Some(AudioDeviceInfo {
        id,
        name,
        direction,
        input_channels,
        output_channels,
        supported_sample_rates: rates,
        min_buffer_frames: if min_buf == u32::MAX { 64 } else { min_buf },
        max_buffer_frames: if max_buf == 0 { 4096 } else { max_buf },
        is_default,
    })
}

fn select_sample_format(
    device: &Device,
    is_output: bool,
    config: &AudioStreamConfig,
) -> Result<(StreamConfig, SampleFormat), AudioIoError> {
    let want_channels = if is_output {
        config.output_channels
    } else {
        config.input_channels
    };

    let format = if is_output {
        device
            .default_output_config()
            .map(|c| c.sample_format())
            .unwrap_or(SampleFormat::F32)
    } else {
        device
            .default_input_config()
            .map(|c| c.sample_format())
            .unwrap_or(SampleFormat::F32)
    };

    let stream_cfg = StreamConfig {
        channels: want_channels,
        sample_rate: config.sample_rate,
        buffer_size: if config.buffer_frames > 0 {
            BufferSize::Fixed(config.buffer_frames as u32)
        } else {
            BufferSize::Default
        },
    };
    Ok((stream_cfg, format))
}

struct PlanarScratch {
    in_channels: usize,
    out_channels: usize,
    stride: usize,
    in_buf: Vec<f32>,
    out_buf: Vec<f32>,
}

impl PlanarScratch {
    fn new(in_channels: usize, out_channels: usize, stride: usize) -> Self {
        Self {
            in_channels,
            out_channels,
            stride,
            in_buf: vec![0.0; in_channels * stride],
            out_buf: vec![0.0; out_channels * stride],
        }
    }

    fn process_output_block<T>(
        &mut self,
        data: &mut [T],
        capture_ring: Option<&DuplexCaptureRing>,
        callback: &mut AudioCallback,
        telemetry: &TelemetryCounters,
    ) where
        T: SizedSample + FromSample<f32>,
    {
        let out_ch = self.out_channels;
        if out_ch == 0 {
            return;
        }
        let total_frames = data.len() / out_ch;
        let mut offset = 0usize;
        while offset < total_frames {
            let frames = (total_frames - offset).min(self.stride);
            if let Some(ring) = capture_ring {
                if !ring.pop_planar(&mut self.in_buf, self.stride, frames) {
                    telemetry.record_input_xrun();
                }
            } else {
                for c in 0..self.in_channels {
                    self.in_buf[c * self.stride..c * self.stride + frames].fill(0.0);
                }
            }
            for c in 0..out_ch {
                self.out_buf[c * self.stride..c * self.stride + frames].fill(0.0);
            }

            // Build planar slice arrays safely without heap allocation.
            let mut in_refs: [&[f32]; MAX_CHANNELS] = [&[]; MAX_CHANNELS];
            for (c, slot) in in_refs.iter_mut().enumerate().take(self.in_channels) {
                *slot = &self.in_buf[c * self.stride..c * self.stride + frames];
            }
            let mut out_refs: [&mut [f32]; MAX_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
            for (c, chunk) in self
                .out_buf
                .chunks_exact_mut(self.stride)
                .enumerate()
                .take(out_ch)
            {
                out_refs[c] = &mut chunk[..frames];
            }

            (callback)(
                &in_refs[..self.in_channels],
                &mut out_refs[..out_ch],
                frames,
            );

            for f in 0..frames {
                let dst_base = (offset + f) * out_ch;
                for c in 0..out_ch {
                    let s = self.out_buf[c * self.stride + f];
                    let safe = if s.is_finite() { s } else { 0.0 };
                    data[dst_base + c] = T::from_sample(safe);
                }
            }
            offset += frames;
        }
        telemetry.record_callback(total_frames);
    }

    fn process_input_only_block<T>(
        &mut self,
        data: &[T],
        callback: &mut AudioCallback,
        telemetry: &TelemetryCounters,
    ) where
        T: SizedSample,
        f32: FromSample<T>,
    {
        let in_ch = self.in_channels;
        if in_ch == 0 {
            return;
        }
        let total_frames = data.len() / in_ch;
        let mut offset = 0usize;
        while offset < total_frames {
            let frames = (total_frames - offset).min(self.stride);
            for f in 0..frames {
                let src_base = (offset + f) * in_ch;
                for c in 0..in_ch {
                    let s = data[src_base + c].to_sample::<f32>();
                    self.in_buf[c * self.stride + f] = if s.is_finite() { s } else { 0.0 };
                }
            }
            let mut in_refs: [&[f32]; MAX_CHANNELS] = [&[]; MAX_CHANNELS];
            for (c, slot) in in_refs.iter_mut().enumerate().take(in_ch) {
                *slot = &self.in_buf[c * self.stride..c * self.stride + frames];
            }
            let mut empty_out: [&mut [f32]; 0] = [];
            (callback)(&in_refs[..in_ch], &mut empty_out, frames);
            offset += frames;
        }
        telemetry.record_callback(total_frames);
    }
}

struct OutputStreamParts {
    scratch: PlanarScratch,
    capture_ring: Option<Arc<DuplexCaptureRing>>,
    callback: AudioCallback,
    telemetry: Arc<TelemetryCounters>,
    stream_lost: Arc<AtomicBool>,
}

fn build_output_stream_for_format(
    device: &Device,
    stream_cfg: StreamConfig,
    format: SampleFormat,
    parts: OutputStreamParts,
) -> Result<Stream, AudioIoError> {
    let OutputStreamParts {
        mut scratch,
        capture_ring,
        mut callback,
        telemetry,
        stream_lost,
    } = parts;
    let err_tel = Arc::clone(&telemetry);
    let err_lost = Arc::clone(&stream_lost);
    let err_fn = move |_err| {
        err_tel.record_output_xrun();
        err_lost.store(true, Ordering::Release);
    };

    let res = match format {
        SampleFormat::F32 => device.build_output_stream(
            stream_cfg,
            move |data: &mut [f32], _| {
                scratch.process_output_block(
                    data,
                    capture_ring.as_deref(),
                    &mut callback,
                    &telemetry,
                );
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            stream_cfg,
            move |data: &mut [i16], _| {
                scratch.process_output_block(
                    data,
                    capture_ring.as_deref(),
                    &mut callback,
                    &telemetry,
                );
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_output_stream(
            stream_cfg,
            move |data: &mut [u16], _| {
                scratch.process_output_block(
                    data,
                    capture_ring.as_deref(),
                    &mut callback,
                    &telemetry,
                );
            },
            err_fn,
            None,
        ),
        SampleFormat::I32 => device.build_output_stream(
            stream_cfg,
            move |data: &mut [i32], _| {
                scratch.process_output_block(
                    data,
                    capture_ring.as_deref(),
                    &mut callback,
                    &telemetry,
                );
            },
            err_fn,
            None,
        ),
        SampleFormat::F64 => device.build_output_stream(
            stream_cfg,
            move |data: &mut [f64], _| {
                scratch.process_output_block(
                    data,
                    capture_ring.as_deref(),
                    &mut callback,
                    &telemetry,
                );
            },
            err_fn,
            None,
        ),
        _ => {
            return Err(AudioIoError::InvalidConfig(format!(
                "unsupported cpal output sample format: {format:?}"
            )));
        }
    };
    res.map_err(|e| AudioIoError::InvalidConfig(format!("failed to build output stream: {e}")))
}

fn build_capture_ring_stream(
    device: &Device,
    stream_cfg: StreamConfig,
    format: SampleFormat,
    ring: Arc<DuplexCaptureRing>,
    telemetry: Arc<TelemetryCounters>,
    stream_lost: Arc<AtomicBool>,
) -> Result<Stream, AudioIoError> {
    let err_tel = Arc::clone(&telemetry);
    let err_lost = Arc::clone(&stream_lost);
    let err_fn = move |_err| {
        err_tel.record_input_xrun();
        err_lost.store(true, Ordering::Release);
    };

    let res = match format {
        SampleFormat::F32 => device.build_input_stream(
            stream_cfg,
            move |data: &[f32], _| {
                if !ring.push_interleaved(data) {
                    telemetry.record_input_xrun();
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            stream_cfg,
            move |data: &[i16], _| {
                if !ring.push_interleaved(data) {
                    telemetry.record_input_xrun();
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            stream_cfg,
            move |data: &[u16], _| {
                if !ring.push_interleaved(data) {
                    telemetry.record_input_xrun();
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::I32 => device.build_input_stream(
            stream_cfg,
            move |data: &[i32], _| {
                if !ring.push_interleaved(data) {
                    telemetry.record_input_xrun();
                }
            },
            err_fn,
            None,
        ),
        SampleFormat::F64 => device.build_input_stream(
            stream_cfg,
            move |data: &[f64], _| {
                if !ring.push_interleaved(data) {
                    telemetry.record_input_xrun();
                }
            },
            err_fn,
            None,
        ),
        _ => {
            return Err(AudioIoError::InvalidConfig(format!(
                "unsupported cpal input sample format: {format:?}"
            )));
        }
    };
    res.map_err(|e| AudioIoError::InvalidConfig(format!("failed to build input stream: {e}")))
}

fn build_input_only_stream(
    device: &Device,
    stream_cfg: StreamConfig,
    format: SampleFormat,
    mut scratch: PlanarScratch,
    mut callback: AudioCallback,
    telemetry: Arc<TelemetryCounters>,
    stream_lost: Arc<AtomicBool>,
) -> Result<Stream, AudioIoError> {
    let err_tel = Arc::clone(&telemetry);
    let err_lost = Arc::clone(&stream_lost);
    let err_fn = move |_err| {
        err_tel.record_input_xrun();
        err_lost.store(true, Ordering::Release);
    };

    let res = match format {
        SampleFormat::F32 => device.build_input_stream(
            stream_cfg,
            move |data: &[f32], _| {
                scratch.process_input_only_block(data, &mut callback, &telemetry);
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            stream_cfg,
            move |data: &[i16], _| {
                scratch.process_input_only_block(data, &mut callback, &telemetry);
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            stream_cfg,
            move |data: &[u16], _| {
                scratch.process_input_only_block(data, &mut callback, &telemetry);
            },
            err_fn,
            None,
        ),
        SampleFormat::I32 => device.build_input_stream(
            stream_cfg,
            move |data: &[i32], _| {
                scratch.process_input_only_block(data, &mut callback, &telemetry);
            },
            err_fn,
            None,
        ),
        SampleFormat::F64 => device.build_input_stream(
            stream_cfg,
            move |data: &[f64], _| {
                scratch.process_input_only_block(data, &mut callback, &telemetry);
            },
            err_fn,
            None,
        ),
        _ => {
            return Err(AudioIoError::InvalidConfig(format!(
                "unsupported cpal input sample format: {format:?}"
            )));
        }
    };
    res.map_err(|e| AudioIoError::InvalidConfig(format!("failed to build input stream: {e}")))
}

/// Active [`AudioStreamHandle`] wrapping one or two [`cpal::Stream`]s.
pub struct CpalAudioStream {
    config: AudioStreamConfig,
    input_stream: Option<Stream>,
    output_stream: Option<Stream>,
    capture_ring: Option<Arc<DuplexCaptureRing>>,
    running: bool,
    telemetry: Arc<TelemetryCounters>,
    stream_lost: Arc<AtomicBool>,
}

impl AudioIoBackend for CpalAudioBackend {
    fn enumerate_devices(&self) -> Result<Vec<AudioDeviceInfo>, AudioIoError> {
        let default_in = self
            .host
            .default_input_device()
            .and_then(|d| d.id().ok())
            .map(|id| id.to_string());
        let default_out = self
            .host
            .default_output_device()
            .and_then(|d| d.id().ok())
            .map(|id| id.to_string());

        let devices = self
            .host
            .devices()
            .map_err(|e| AudioIoError::StreamLost(e.to_string()))?;
        let mut out = Vec::new();
        for device in devices {
            if let Some(info) =
                describe_device(&device, default_in.as_deref(), default_out.as_deref())
            {
                out.push(info);
            }
        }
        Ok(out)
    }

    fn open_duplex(
        &mut self,
        config: AudioStreamConfig,
        callback: AudioCallback,
    ) -> Result<Box<dyn AudioStreamHandle>, AudioIoError> {
        if config.sample_rate == 0 {
            return Err(AudioIoError::UnsupportedSampleRate(config.sample_rate));
        }
        if config.buffer_frames > MAX_BUFFER_FRAMES {
            return Err(AudioIoError::UnsupportedBufferSize(config.buffer_frames));
        }
        if config.input_channels == 0 && config.output_channels == 0 {
            return Err(AudioIoError::UnsupportedChannelCount);
        }
        if config.input_channels as usize > MAX_CHANNELS
            || config.output_channels as usize > MAX_CHANNELS
        {
            return Err(AudioIoError::UnsupportedChannelCount);
        }

        let stride = config.buffer_frames.max(MIN_SCRATCH_FRAMES);
        let scratch = PlanarScratch::new(
            config.input_channels as usize,
            config.output_channels as usize,
            stride,
        );
        let reported_latency = config.buffer_frames as u32;
        let telemetry = Arc::new(TelemetryCounters::new(
            if config.input_channels > 0 {
                reported_latency
            } else {
                0
            },
            if config.output_channels > 0 {
                reported_latency
            } else {
                0
            },
        ));
        let stream_lost = Arc::new(AtomicBool::new(false));

        let (input_stream, output_stream, capture_ring) =
            if config.output_channels > 0 && config.input_channels > 0 {
                let out_dev = self.find_device(&config.device_id, true)?;
                let in_dev = self.find_device(&config.device_id, false)?;
                let (out_cfg, out_fmt) = select_sample_format(&out_dev, true, &config)?;
                let (in_cfg, in_fmt) = select_sample_format(&in_dev, false, &config)?;
                let ring = Arc::new(DuplexCaptureRing::new(
                    config.input_channels as usize,
                    (config.buffer_frames.max(256) * 8).max(4096),
                ));
                let in_s = build_capture_ring_stream(
                    &in_dev,
                    in_cfg,
                    in_fmt,
                    Arc::clone(&ring),
                    Arc::clone(&telemetry),
                    Arc::clone(&stream_lost),
                )?;
                let out_s = build_output_stream_for_format(
                    &out_dev,
                    out_cfg,
                    out_fmt,
                    OutputStreamParts {
                        scratch,
                        capture_ring: Some(Arc::clone(&ring)),
                        callback,
                        telemetry: Arc::clone(&telemetry),
                        stream_lost: Arc::clone(&stream_lost),
                    },
                )?;
                (Some(in_s), Some(out_s), Some(ring))
            } else if config.output_channels > 0 {
                let out_dev = self.find_device(&config.device_id, true)?;
                let (out_cfg, out_fmt) = select_sample_format(&out_dev, true, &config)?;
                let out_s = build_output_stream_for_format(
                    &out_dev,
                    out_cfg,
                    out_fmt,
                    OutputStreamParts {
                        scratch,
                        capture_ring: None,
                        callback,
                        telemetry: Arc::clone(&telemetry),
                        stream_lost: Arc::clone(&stream_lost),
                    },
                )?;
                (None, Some(out_s), None)
            } else {
                let in_dev = self.find_device(&config.device_id, false)?;
                let (in_cfg, in_fmt) = select_sample_format(&in_dev, false, &config)?;
                let in_s = build_input_only_stream(
                    &in_dev,
                    in_cfg,
                    in_fmt,
                    scratch,
                    callback,
                    Arc::clone(&telemetry),
                    Arc::clone(&stream_lost),
                )?;
                (Some(in_s), None, None)
            };

        Ok(Box::new(CpalAudioStream {
            config,
            input_stream,
            output_stream,
            capture_ring,
            running: false,
            telemetry,
            stream_lost,
        }))
    }
}

impl AudioStreamHandle for CpalAudioStream {
    fn start(&mut self) -> Result<(), AudioIoError> {
        if self.running {
            return Err(AudioIoError::AlreadyRunning);
        }
        if let Some(ring) = &self.capture_ring {
            ring.reset_while_stopped();
        }
        // Clear stream_lost BEFORE starting streams so an immediate error
        // callback on a freshly started stream can never be overwritten.
        self.stream_lost.store(false, Ordering::Release);
        if let Some(stream) = &self.input_stream {
            stream
                .play()
                .map_err(|e| AudioIoError::StreamLost(format!("input play failed: {e}")))?;
        }
        if let Some(stream) = &self.output_stream
            && let Err(e) = stream.play()
        {
            if let Some(input) = &self.input_stream {
                let _ = input.pause();
            }
            return Err(AudioIoError::StreamLost(format!("output play failed: {e}")));
        }
        self.running = true;
        Ok(())
    }

    fn stop(&mut self) -> Result<(), AudioIoError> {
        if !self.running {
            return Err(AudioIoError::NotRunning);
        }
        if let Some(stream) = &self.output_stream {
            let _ = stream.pause();
        }
        if let Some(stream) = &self.input_stream {
            let _ = stream.pause();
        }
        self.running = false;
        Ok(())
    }

    fn is_running(&self) -> bool {
        self.running && !self.stream_lost.load(Ordering::Acquire)
    }

    fn config(&self) -> &AudioStreamConfig {
        &self.config
    }

    fn telemetry(&self) -> IoTelemetrySnapshot {
        self.telemetry.snapshot()
    }

    fn recover_if_lost(&mut self) -> Result<bool, AudioIoError> {
        if !self.stream_lost.load(Ordering::Acquire) {
            return Ok(false);
        }
        if self.running {
            if let Some(stream) = &self.output_stream {
                let _ = stream.pause();
            }
            if let Some(stream) = &self.input_stream {
                let _ = stream.pause();
            }
            if let Some(ring) = &self.capture_ring {
                ring.reset_while_stopped();
            }
            self.stream_lost.store(false, Ordering::Release);
            if let Some(stream) = &self.input_stream
                && let Err(e) = stream.play()
            {
                self.stream_lost.store(true, Ordering::Release);
                return Err(AudioIoError::StreamLost(e.to_string()));
            }
            if let Some(stream) = &self.output_stream
                && let Err(e) = stream.play()
            {
                if let Some(input) = &self.input_stream {
                    let _ = input.pause();
                }
                self.stream_lost.store(true, Ordering::Release);
                return Err(AudioIoError::StreamLost(e.to_string()));
            }
        } else {
            self.stream_lost.store(false, Ordering::Release);
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplex_capture_ring_wraparound_overrun_underrun_and_reset() {
        let ring = DuplexCaptureRing::new(2, 256);
        let mut chunk_a = Vec::with_capacity(200 * 2);
        for i in 0..200 {
            chunk_a.push(i as f32 * 0.001);
            chunk_a.push(-(i as f32) * 0.001);
        }
        assert!(ring.push_interleaved(&chunk_a));
        // Pushing another 100 frames exceeds 256 capacity -> reports overrun cleanly.
        let chunk_over = vec![0.5f32; 100 * 2];
        assert!(!ring.push_interleaved(&chunk_over));

        let mut planar = vec![0.0f32; 2 * 256];
        assert!(ring.pop_planar(&mut planar, 256, 200));
        for i in 0..200 {
            assert!((planar[i] - i as f32 * 0.001).abs() < 1e-6);
            assert!((planar[256 + i] + i as f32 * 0.001).abs() < 1e-6);
        }

        // Remaining 56 frames + wraparound push of 180 frames.
        let mut chunk_b = Vec::with_capacity(180 * 2);
        for i in 0..180 {
            chunk_b.push(if i == 10 {
                f32::NAN
            } else {
                0.25 + i as f32 * 0.001
            });
            chunk_b.push(if i == 11 { f32::INFINITY } else { -0.25 });
        }
        assert!(ring.push_interleaved(&chunk_b));
        assert!(ring.pop_planar(&mut planar, 256, 56));
        assert!(ring.pop_planar(&mut planar, 256, 180));
        assert_eq!(planar[10], 0.0, "NaN input must be sanitized");
        assert_eq!(planar[256 + 11], 0.0, "Inf input must be sanitized");
        assert!((planar[179] - (0.25 + 179.0 * 0.001)).abs() < 1e-6);

        // Underrun zero-fills output and returns false.
        planar.fill(1.0);
        assert!(!ring.pop_planar(&mut planar, 256, 32));
        assert!(planar[..32].iter().all(|&s| s == 0.0));
        assert!(planar[256..256 + 32].iter().all(|&s| s == 0.0));

        // Reset clears buffered data cleanly.
        assert!(ring.push_interleaved(&chunk_a));
        ring.reset_while_stopped();
        assert!(!ring.pop_planar(&mut planar, 256, 16));
    }

    #[test]
    fn planar_scratch_handles_multi_chunk_and_sanitizes_non_finite() {
        let mut scratch = PlanarScratch::new(2, 2, 64);
        let ring = DuplexCaptureRing::new(2, 256);
        let mut in_data = Vec::with_capacity(150 * 2);
        for i in 0..150 {
            in_data.push((i as f32) * 0.002);
            in_data.push(-(i as f32) * 0.002);
        }
        assert!(ring.push_interleaved(&in_data));

        let telemetry = TelemetryCounters::new(64, 64);
        let mut cb: AudioCallback = Box::new(|ins, outs, frames| {
            for i in 0..frames {
                outs[0][i] = if i == 5 { f32::NAN } else { ins[0][i] * 2.0 };
                outs[1][i] = if i == 6 { f32::NEG_INFINITY } else { ins[1][i] };
            }
        });
        let mut out_interleaved = vec![0.0f32; 150 * 2];
        scratch.process_output_block(&mut out_interleaved, Some(&ring), &mut cb, &telemetry);

        let snap = telemetry.snapshot();
        assert_eq!(snap.callbacks, 1);
        assert_eq!(snap.frames_processed, 150);
        assert_eq!(snap.input_xruns, 0);
        assert_eq!(out_interleaved[5 * 2], 0.0);
        assert_eq!(out_interleaved[6 * 2 + 1], 0.0);
        assert!((out_interleaved[149 * 2] - 149.0 * 0.004).abs() < 1e-5);
        assert!((out_interleaved[149 * 2 + 1] + 149.0 * 0.002).abs() < 1e-5);
    }

    #[test]
    fn open_duplex_rejects_oversized_buffer_frames() {
        let mut backend = CpalAudioBackend::default_host();
        let res = backend.open_duplex(
            AudioStreamConfig {
                device_id: "default".into(),
                sample_rate: 48_000,
                buffer_frames: usize::MAX,
                input_channels: 2,
                output_channels: 2,
            },
            Box::new(|_, _, _| {}),
        );
        assert!(matches!(
            res,
            Err(AudioIoError::UnsupportedBufferSize(usize::MAX))
        ));
    }
}
