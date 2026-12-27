//! Deterministic, faster-than-realtime offline bouncing and multi-bus stem export.
//!
//! Rendering always starts from a reset graph state, feeds timeline events at their
//! exact sample offsets, optionally drives [`TempoMap`] transport, trims plugin-delay
//! compensation (PDC) pre-roll from the start, and captures tails without retaining
//! the full PCM buffer in memory. Output is written through the `manifold-stream`
//! WAV backend with an incrementally updated [`StreamingPeakCache`].

use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::time::Instant;

use manifold_core::TempoMap;
use manifold_core::events::{EventError, EventKind, TimedEvent};
use manifold_core::graph::{AudioWorkerPool, ExecutionPlan, NodeId, TransportState};
use manifold_stream::{
    StreamError, StreamReadBackend, StreamWriteBackend, StreamingPeakCache, WavReader,
    WavSampleFormat, WavWriter,
};
use sha2::{Digest, Sha256};

use crate::parameters::{AutomationRampCurve, AutomationRampResolution, TimedAutomationRamp};
use crate::{
    AudioBlock, InputBuffers, InputBus, IoError, NativeError, NativeProcessor, OutputBuffers,
    OutputBus,
};

/// Highest block size accepted by offline bounce configuration validation.
pub const MAX_OFFLINE_BLOCK_FRAMES: usize = 65_536;

/// Sample-accurate MIDI/event entry targeted to an explicit graph [`NodeId`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimelineMidiEvent {
    pub sample: u64,
    pub node: NodeId,
    pub kind: EventKind,
}

/// Global timeline parameter automation ramp sliced automatically per block via
/// [`TimedAutomationRamp::slice_for_block`] during [`OfflineRenderer::bounce_processor_to_wav`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimelineAutomationRamp {
    pub start_sample: u64,
    pub end_sample: u64,
    pub id: u64,
    pub start_normalized: f32,
    pub end_normalized: f32,
    pub curve: AutomationRampCurve,
}

/// On-disk sample encoding for a bounce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SampleEncoding {
    Pcm16,
    Pcm24,
    #[default]
    Float32,
}

impl SampleEncoding {
    pub fn to_wav_format(self) -> WavSampleFormat {
        match self {
            Self::Pcm16 => WavSampleFormat::Pcm16,
            Self::Pcm24 => WavSampleFormat::Pcm24,
            Self::Float32 => WavSampleFormat::Float32,
        }
    }
}

impl From<SampleEncoding> for WavSampleFormat {
    fn from(value: SampleEncoding) -> Self {
        value.to_wav_format()
    }
}

/// Policy for rendering audio past the configured `duration_frames`.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum TailPolicy {
    /// Stop exactly at `duration_frames`.
    #[default]
    None,
    /// Render exactly this many extra frames.
    FixedFrames(u64),
    /// Prefer the plan's finite tail bound when present, then stop once the
    /// output remains below `silence_threshold_db` for `consecutive_silent_frames`
    /// frames, never exceeding `max_tail_frames`.
    PlanTailOrSilence {
        max_tail_frames: u64,
        silence_threshold_db: f32,
        consecutive_silent_frames: u64,
    },
}

/// Configuration for an offline bounce or stem render.
#[derive(Debug, Clone, PartialEq)]
pub struct OfflineBounceConfig {
    pub sample_rate: u32,
    pub block_frames: usize,
    pub channels: u16,
    pub encoding: SampleEncoding,
    pub duration_frames: u64,
    pub tail_policy: TailPolicy,
    pub compensate_pdc: bool,
    pub tempo_map: Option<TempoMap>,
    pub peak_base_bin_frames: usize,
}

impl Default for OfflineBounceConfig {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            block_frames: 256,
            channels: 2,
            encoding: SampleEncoding::Float32,
            duration_frames: 0,
            tail_policy: TailPolicy::None,
            compensate_pdc: true,
            tempo_map: None,
            peak_base_bin_frames: 256,
        }
    }
}

impl OfflineBounceConfig {
    /// Validate all fields that are independent of a compiled plan.
    pub(crate) fn validate(&self) -> Result<(), String> {
        if self.sample_rate == 0 {
            return Err("sample_rate must be greater than zero".to_string());
        }
        if self.block_frames == 0 || self.block_frames > MAX_OFFLINE_BLOCK_FRAMES {
            return Err(format!(
                "block_frames {} is outside the supported 1..={MAX_OFFLINE_BLOCK_FRAMES} range",
                self.block_frames
            ));
        }
        if self.channels != 1 && self.channels != 2 {
            return Err(format!(
                "offline bounce supports 1 or 2 channels, got {}",
                self.channels
            ));
        }
        if self.duration_frames == 0 {
            return Err("duration_frames must be greater than zero".to_string());
        }
        if self.peak_base_bin_frames == 0 {
            return Err("peak_base_bin_frames must be greater than zero".to_string());
        }
        if let TailPolicy::PlanTailOrSilence {
            silence_threshold_db,
            consecutive_silent_frames,
            ..
        } = &self.tail_policy
        {
            if !silence_threshold_db.is_finite() {
                return Err("silence_threshold_db must be finite".to_string());
            }
            if *consecutive_silent_frames == 0 {
                return Err("consecutive_silent_frames must be greater than zero".to_string());
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub enum OfflineBounceError {
    InvalidConfig(String),
    InvalidStemName(String),
    DuplicateStemName(String),
    Io(io::Error),
    Stream(StreamError),
    Event(EventError),
    NonFiniteSample { frame: u64 },
    Cancelled,
}

impl fmt::Display for OfflineBounceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(message) => write!(f, "invalid offline bounce config: {message}"),
            Self::InvalidStemName(message) => write!(f, "invalid stem name: {message}"),
            Self::DuplicateStemName(name) => write!(f, "duplicate stem name `{name}`"),
            Self::Io(err) => write!(f, "offline bounce I/O error: {err}"),
            Self::Stream(err) => write!(f, "offline bounce stream error: {err}"),
            Self::Event(err) => write!(f, "offline bounce event error: {err:?}"),
            Self::NonFiniteSample { frame } => {
                write!(f, "non-finite sample produced at output frame {frame}")
            }
            Self::Cancelled => write!(f, "offline bounce cancelled"),
        }
    }
}

impl std::error::Error for OfflineBounceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            Self::Stream(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for OfflineBounceError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl From<StreamError> for OfflineBounceError {
    fn from(err: StreamError) -> Self {
        Self::Stream(err)
    }
}

impl From<EventError> for OfflineBounceError {
    fn from(err: EventError) -> Self {
        Self::Event(err)
    }
}

/// Report for one completed WAV bounce.
#[derive(Debug, Clone)]
pub struct OfflineBounceReport {
    pub output_path: PathBuf,
    pub frames_written: u64,
    pub tail_frames_written: u64,
    pub pdc_trimmed_frames: usize,
    pub peak_linear: f32,
    pub rms_linear: f32,
    /// SHA-256 of the finalized WAV file bytes.
    pub pcm_sha256: [u8; 32],
    pub peaks: StreamingPeakCache,
    pub elapsed_ms: f64,
    pub realtime_factor: f64,
}

/// One stem target for multi-bus export over a raw [`ExecutionPlan`].
pub struct StemRenderTarget<'a> {
    pub name: String,
    pub plan: &'a mut ExecutionPlan,
    pub events: &'a [(u64, EventKind)],
}

/// One stem target for multi-bus export through Manifold's [`NativeProcessor`] front door.
pub struct ProcessorStemTarget<'a> {
    pub name: String,
    pub processor: &'a mut NativeProcessor,
    pub events: &'a [TimelineMidiEvent],
    pub ramps: &'a [TimelineAutomationRamp],
    pub pool: Option<&'a AudioWorkerPool>,
}

/// Report for one exported stem.
#[derive(Debug, Clone)]
pub struct StemBounceReport {
    pub name: String,
    pub report: OfflineBounceReport,
}

impl Deref for StemBounceReport {
    type Target = OfflineBounceReport;

    fn deref(&self) -> &Self::Target {
        &self.report
    }
}

/// Validate and normalize a filename component used for WAV outputs.
pub(crate) fn sanitize_file_component(name: &str) -> Result<String, String> {
    if name
        .chars()
        .last()
        .is_some_and(|ch| ch == '.' || ch.is_whitespace())
    {
        return Err(format!("`{name}` must not end with whitespace or a dot"));
    }
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("name must not be empty".to_string());
    }
    if trimmed == "." || trimmed == ".." {
        return Err(format!("`{name}` is not a safe file name"));
    }
    if trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\') {
        return Err(format!(
            "`{name}` contains path traversal or a path separator"
        ));
    }
    if trimmed.chars().any(|ch| {
        ch == '\0' || ch.is_control() || matches!(ch, ':' | '*' | '?' | '"' | '<' | '>' | '|')
    }) {
        return Err(format!("`{name}` contains unsupported filename characters"));
    }
    let stem = trimmed.split('.').next().unwrap_or(trimmed);
    let upper = stem.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && matches!(upper.as_bytes()[3], b'1'..=b'9'));
    if reserved {
        return Err(format!("`{name}` is a reserved device name"));
    }
    Ok(trimmed.to_string())
}

/// Streaming offline renderer entry points.
///
/// For a graph with declared I/O, render its single stereo bus (including
/// explicit channel routing) or a mono bus for mono export. Audio inputs are
/// silent. The renderer never selects among multiple declared output buses.
pub struct OfflineRenderer;

impl OfflineRenderer {
    /// Bounce `plan` to a deterministic stereo/mono WAV at `out_path`.
    ///
    /// Events without explicit target node IDs are automatically routed to
    /// `plan.default_event_node()` (`MidiInput` if present, else the first
    /// active event-accepting node). For multi-node routing, prefer
    /// [`Self::bounce_timed_events_to_wav`] or [`Self::bounce_processor_to_wav`].
    pub fn bounce_stereo_to_wav(
        plan: &mut ExecutionPlan,
        config: &OfflineBounceConfig,
        events: &[(u64, EventKind)],
        out_path: &Path,
        progress: Option<&mut dyn FnMut(u64, u64) -> bool>,
    ) -> Result<OfflineBounceReport, OfflineBounceError> {
        let targeted = resolve_default_events(plan, events)?;
        Self::bounce_timed_events_to_wav(plan, config, &targeted, None, out_path, progress)
    }

    /// Bounce `plan` with explicit node-targeted [`TimelineMidiEvent`]s and optional
    /// multi-core [`AudioWorkerPool`] execution.
    pub fn bounce_timed_events_to_wav(
        plan: &mut ExecutionPlan,
        config: &OfflineBounceConfig,
        events: &[TimelineMidiEvent],
        pool: Option<&AudioWorkerPool>,
        out_path: &Path,
        progress: Option<&mut dyn FnMut(u64, u64) -> bool>,
    ) -> Result<OfflineBounceReport, OfflineBounceError> {
        config
            .validate()
            .map_err(OfflineBounceError::InvalidConfig)?;
        validate_plan_config(plan, config)?;
        let sorted_events = sorted_timeline_events(events)?;
        let start = Instant::now();

        let mut writer = WavWriter::create(
            out_path,
            config.sample_rate,
            config.channels,
            config.encoding.to_wav_format(),
        )?;
        let inner =
            render_plan_to_writer(plan, config, &sorted_events, pool, &mut writer, progress);
        finish_bounce(writer, inner, config, out_path, start)
    }

    /// Bounce a [`NativeProcessor`] (the native front door for `GraphWorkspace` /
    /// `NativeProject` graphs) with explicit node-targeted MIDI events, per-block
    /// [`TimelineAutomationRamp`] segments, and optional [`AudioWorkerPool`].
    pub fn bounce_processor_to_wav(
        processor: &mut NativeProcessor,
        config: &OfflineBounceConfig,
        events: &[TimelineMidiEvent],
        ramps: &[TimelineAutomationRamp],
        pool: Option<&AudioWorkerPool>,
        out_path: &Path,
        progress: Option<&mut dyn FnMut(u64, u64) -> bool>,
    ) -> Result<OfflineBounceReport, OfflineBounceError> {
        Self::bounce_processor_to_wav_with_ramp_resolution(
            processor,
            config,
            events,
            ramps,
            pool,
            AutomationRampResolution::SubBlock(32),
            out_path,
            progress,
        )
    }

    /// Bounce a [`NativeProcessor`] with an explicit automation ramp resolution.
    ///
    /// [`Self::bounce_processor_to_wav`] uses [`AutomationRampResolution::SubBlock(32)`]
    /// so offline automation does not force 1-sample-at-a-time graph evaluation.
    /// Pass [`AutomationRampResolution::SampleAccurate`] when bit-exact per-sample
    /// parameter updates are required.
    #[allow(clippy::too_many_arguments)]
    pub fn bounce_processor_to_wav_with_ramp_resolution(
        processor: &mut NativeProcessor,
        config: &OfflineBounceConfig,
        events: &[TimelineMidiEvent],
        ramps: &[TimelineAutomationRamp],
        pool: Option<&AudioWorkerPool>,
        resolution: AutomationRampResolution,
        out_path: &Path,
        progress: Option<&mut dyn FnMut(u64, u64) -> bool>,
    ) -> Result<OfflineBounceReport, OfflineBounceError> {
        config
            .validate()
            .map_err(OfflineBounceError::InvalidConfig)?;
        validate_plan_config(processor.plan(), config)?;
        let sorted_events = sorted_timeline_events(events)?;
        validate_timeline_ramps(ramps)?;
        let start = Instant::now();

        let mut writer = WavWriter::create(
            out_path,
            config.sample_rate,
            config.channels,
            config.encoding.to_wav_format(),
        )?;
        let inner = render_processor_to_writer(
            processor,
            config,
            &sorted_events,
            ramps,
            pool,
            resolution,
            &mut writer,
            progress,
        );
        finish_bounce(writer, inner, config, out_path, start)
    }

    /// Bounce multiple named [`NativeProcessor`] stems into `<out_dir>/<sanitized_name>.wav`.
    pub fn bounce_processor_stems_to_wav(
        stems: &mut [ProcessorStemTarget<'_>],
        config: &OfflineBounceConfig,
        out_dir: &Path,
        mut progress: Option<&mut dyn FnMut(u64, u64) -> bool>,
    ) -> Result<Vec<StemBounceReport>, OfflineBounceError> {
        config
            .validate()
            .map_err(OfflineBounceError::InvalidConfig)?;
        let mut sanitized = Vec::with_capacity(stems.len());
        let mut seen = BTreeSet::new();
        for stem in stems.iter() {
            validate_plan_config(stem.processor.plan(), config)?;
            let name =
                sanitize_file_component(&stem.name).map_err(OfflineBounceError::InvalidStemName)?;
            if !seen.insert(name.to_ascii_lowercase()) {
                return Err(OfflineBounceError::DuplicateStemName(name));
            }
            sanitized.push(name);
        }
        fs::create_dir_all(out_dir)?;

        let mut reports = Vec::with_capacity(stems.len());
        let mut created_paths = Vec::with_capacity(stems.len());
        for (stem, name) in stems.iter_mut().zip(sanitized) {
            let out_path = out_dir.join(format!("{name}.wav"));
            let callback = progress
                .as_mut()
                .map(|callback| &mut **callback as &mut dyn FnMut(u64, u64) -> bool);
            match Self::bounce_processor_to_wav(
                stem.processor,
                config,
                stem.events,
                stem.ramps,
                stem.pool,
                &out_path,
                callback,
            ) {
                Ok(report) => {
                    created_paths.push(out_path);
                    reports.push(StemBounceReport { name, report });
                }
                Err(err) => {
                    for path in created_paths {
                        let _ = fs::remove_file(path);
                    }
                    return Err(err);
                }
            }
        }
        Ok(reports)
    }

    /// Bounce multiple named stem plans into `<out_dir>/<sanitized_name>.wav`.
    pub fn bounce_stems_to_wav(
        stems: &mut [StemRenderTarget<'_>],
        config: &OfflineBounceConfig,
        out_dir: &Path,
        mut progress: Option<&mut dyn FnMut(u64, u64) -> bool>,
    ) -> Result<Vec<StemBounceReport>, OfflineBounceError> {
        config
            .validate()
            .map_err(OfflineBounceError::InvalidConfig)?;
        let mut sanitized = Vec::with_capacity(stems.len());
        let mut seen = BTreeSet::new();
        for stem in stems.iter() {
            validate_plan_config(stem.plan, config)?;
            let name =
                sanitize_file_component(&stem.name).map_err(OfflineBounceError::InvalidStemName)?;
            if !seen.insert(name.to_ascii_lowercase()) {
                return Err(OfflineBounceError::DuplicateStemName(name));
            }
            sanitized.push(name);
        }
        fs::create_dir_all(out_dir)?;

        let mut reports = Vec::with_capacity(stems.len());
        let mut created_paths = Vec::with_capacity(stems.len());
        for (stem, name) in stems.iter_mut().zip(sanitized) {
            let out_path = out_dir.join(format!("{name}.wav"));
            let callback = progress
                .as_mut()
                .map(|callback| &mut **callback as &mut dyn FnMut(u64, u64) -> bool);
            match Self::bounce_stereo_to_wav(stem.plan, config, stem.events, &out_path, callback) {
                Ok(report) => {
                    created_paths.push(out_path);
                    reports.push(StemBounceReport { name, report });
                }
                Err(err) => {
                    for path in created_paths {
                        let _ = fs::remove_file(path);
                    }
                    return Err(err);
                }
            }
        }
        Ok(reports)
    }
}

/// Module-level convenience wrapper for [`OfflineRenderer::bounce_stereo_to_wav`].
pub fn bounce_stereo_to_wav(
    plan: &mut ExecutionPlan,
    config: &OfflineBounceConfig,
    events: &[(u64, EventKind)],
    out_path: &Path,
    progress: Option<&mut dyn FnMut(u64, u64) -> bool>,
) -> Result<OfflineBounceReport, OfflineBounceError> {
    OfflineRenderer::bounce_stereo_to_wav(plan, config, events, out_path, progress)
}

/// Module-level convenience wrapper for [`OfflineRenderer::bounce_stems_to_wav`].
pub fn bounce_stems_to_wav(
    stems: &mut [StemRenderTarget<'_>],
    config: &OfflineBounceConfig,
    out_dir: &Path,
    progress: Option<&mut dyn FnMut(u64, u64) -> bool>,
) -> Result<Vec<StemBounceReport>, OfflineBounceError> {
    OfflineRenderer::bounce_stems_to_wav(stems, config, out_dir, progress)
}

struct RenderedSummary {
    frames_written: u64,
    pdc_trimmed_frames: usize,
    peak_linear: f32,
    rms_linear: f32,
    peaks: StreamingPeakCache,
}

enum TailMode {
    Fixed(u64),
    UntilSilent {
        cap: u64,
        min_tail_frames: u64,
        threshold_linear: f32,
        consecutive_silent_frames: u64,
    },
}

fn validate_plan_config(
    plan: &ExecutionPlan,
    config: &OfflineBounceConfig,
) -> Result<(), OfflineBounceError> {
    if config.block_frames > plan.max_frames() {
        return Err(OfflineBounceError::InvalidConfig(format!(
            "block_frames {} exceeds plan max_frames {}",
            config.block_frames,
            plan.max_frames()
        )));
    }
    if let Some(io) = plan.io_layout()
        && (io.outputs.len() != 1
            || !(io.outputs[0].channels == 2
                || (io.outputs[0].channels == 1 && config.channels == 1)))
    {
        return Err(OfflineBounceError::InvalidConfig(
            "offline bounce requires one stereo output bus or one mono bus for mono export".into(),
        ));
    }
    let plan_rate = plan.sample_rate();
    if !plan_rate.is_finite() || plan_rate <= 0.0 || plan_rate.round() as u32 != config.sample_rate
    {
        return Err(OfflineBounceError::InvalidConfig(format!(
            "config sample_rate {} does not match plan sample_rate {}",
            config.sample_rate, plan_rate
        )));
    }
    Ok(())
}

fn finish_bounce(
    mut writer: WavWriter,
    inner: Result<RenderedSummary, OfflineBounceError>,
    config: &OfflineBounceConfig,
    out_path: &Path,
    start: Instant,
) -> Result<OfflineBounceReport, OfflineBounceError> {
    let rendered = match inner {
        Ok(rendered) => rendered,
        Err(err) => {
            drop(writer);
            let _ = fs::remove_file(out_path);
            return Err(err);
        }
    };
    if let Err(err) = writer.finalize() {
        let _ = fs::remove_file(out_path);
        return Err(err.into());
    }

    let pcm_sha256 = match sha256_file(out_path) {
        Ok(digest) => digest,
        Err(err) => {
            let _ = fs::remove_file(out_path);
            return Err(OfflineBounceError::Io(err));
        }
    };
    let elapsed = start.elapsed().as_secs_f64();
    let elapsed_ms = elapsed * 1_000.0;
    let audio_seconds = rendered.frames_written as f64 / f64::from(config.sample_rate);
    let realtime_factor = audio_seconds / elapsed.max(1e-9);

    Ok(OfflineBounceReport {
        output_path: out_path.to_path_buf(),
        frames_written: rendered.frames_written,
        tail_frames_written: rendered
            .frames_written
            .saturating_sub(config.duration_frames),
        pdc_trimmed_frames: rendered.pdc_trimmed_frames,
        peak_linear: rendered.peak_linear,
        rms_linear: rendered.rms_linear,
        pcm_sha256,
        peaks: rendered.peaks,
        elapsed_ms,
        realtime_factor,
    })
}

fn resolve_default_events(
    plan: &ExecutionPlan,
    events: &[(u64, EventKind)],
) -> Result<Vec<TimelineMidiEvent>, OfflineBounceError> {
    if events.is_empty() {
        return Ok(Vec::new());
    }
    let target = plan
        .default_event_node()
        .ok_or(OfflineBounceError::Event(EventError::UnknownTarget))?;
    Ok(events
        .iter()
        .map(|&(sample, kind)| TimelineMidiEvent {
            sample,
            node: target,
            kind,
        })
        .collect())
}

fn sorted_timeline_events(
    events: &[TimelineMidiEvent],
) -> Result<Vec<TimelineMidiEvent>, OfflineBounceError> {
    if events.iter().any(|ev| !ev.kind.is_valid()) {
        return Err(OfflineBounceError::InvalidConfig(
            "timeline event contains non-finite or out-of-range values".to_string(),
        ));
    }
    let mut sorted = events.to_vec();
    sorted.sort_by_key(|ev| ev.sample);
    Ok(sorted)
}

fn validate_timeline_ramps(ramps: &[TimelineAutomationRamp]) -> Result<(), OfflineBounceError> {
    for ramp in ramps {
        if ramp.end_sample < ramp.start_sample
            || !ramp.start_normalized.is_finite()
            || !ramp.end_normalized.is_finite()
            || !(0.0..=1.0).contains(&ramp.start_normalized)
            || !(0.0..=1.0).contains(&ramp.end_normalized)
        {
            return Err(OfflineBounceError::InvalidConfig(
                "timeline automation ramp has invalid range or normalized values".to_string(),
            ));
        }
    }
    Ok(())
}

fn tail_mode(plan: &ExecutionPlan, config: &OfflineBounceConfig) -> TailMode {
    match config.tail_policy {
        TailPolicy::None => TailMode::Fixed(0),
        TailPolicy::FixedFrames(frames) => TailMode::Fixed(frames),
        TailPolicy::PlanTailOrSilence {
            max_tail_frames,
            silence_threshold_db,
            consecutive_silent_frames,
        } => {
            let (cap, min_tail_frames) = match plan.tail_samples() {
                Some(tail) => {
                    let declared = u64::from(tail).min(max_tail_frames);
                    (declared, declared)
                }
                None => (max_tail_frames, 0),
            };
            let threshold_linear = 10.0_f32.powf(silence_threshold_db / 20.0);
            TailMode::UntilSilent {
                cap,
                min_tail_frames,
                threshold_linear,
                consecutive_silent_frames,
            }
        }
    }
}

// The render closures borrow their plans mutably, so take only the prepared
// timing and routing information needed by the writer.
struct BouncePlan {
    latency_trim: usize,
    tail: TailMode,
    input_widths: Vec<usize>,
    output_width: Option<usize>,
}

impl BouncePlan {
    fn new(plan: &ExecutionPlan, config: &OfflineBounceConfig) -> Self {
        let io = plan.io_layout();
        Self {
            latency_trim: if config.compensate_pdc {
                plan.latency_samples()
            } else {
                0
            },
            tail: tail_mode(plan, config),
            input_widths: io
                .into_iter()
                .flat_map(|io| &io.inputs)
                .map(|bus| if bus.optional { 0 } else { bus.channels })
                .collect(),
            output_width: io.map(|io| io.outputs[0].channels),
        }
    }

    // Every required input channel can point at the same zeroed buffer.
    // In the declared I/O API an empty channel list means "optional and absent".
    fn bind<'a>(
        &self,
        lanes: &'a mut Vec<&'a [f32]>,
        silence: &'a [f32],
    ) -> Result<Option<DeclaredBus<'a>>, OfflineBounceError> {
        let Some(width) = self.output_width else {
            return Ok(None);
        };
        let n = self.input_widths.iter().copied().max().unwrap_or(0);
        lanes
            .try_reserve_exact(n)
            .map_err(|_| OfflineBounceError::InvalidConfig("silent input channel count".into()))?;
        lanes.resize(n, silence);
        let inputs = self
            .input_widths
            .iter()
            .map(|&w| InputBus {
                channels: &lanes[..w],
            })
            .collect();
        Ok(Some(DeclaredBus { inputs, width }))
    }
}

struct DeclaredBus<'a> {
    inputs: Vec<InputBus<'a, 'a>>,
    width: usize,
}

impl DeclaredBus<'_> {
    fn render(
        &self,
        left: &mut [f32],
        right: &mut [f32],
        process: impl FnOnce(&[InputBus<'_, '_>], &mut [OutputBus<'_, '_>]) -> Result<(), NativeError>,
    ) -> Result<(), OfflineBounceError> {
        let mut lanes = [&mut *left, &mut *right];
        let mut outputs = [OutputBus {
            channels: &mut lanes[..self.width],
        }];
        process(&self.inputs, &mut outputs).map_err(|err| match err {
            NativeError::Io(IoError::Event(ev)) | NativeError::Event(ev) => {
                OfflineBounceError::Event(ev)
            }
            other => {
                OfflineBounceError::InvalidConfig(format!("declared bus bounce failed: {other:?}"))
            }
        })?;
        if self.width == 1 {
            // The mono file encoder averages its internal stereo pair.
            right.copy_from_slice(left);
        }
        Ok(())
    }
}

fn render_plan_to_writer(
    plan: &mut ExecutionPlan,
    config: &OfflineBounceConfig,
    events: &[TimelineMidiEvent],
    pool: Option<&AudioWorkerPool>,
    writer: &mut WavWriter,
    progress: Option<&mut dyn FnMut(u64, u64) -> bool>,
) -> Result<RenderedSummary, OfflineBounceError> {
    plan.reset_processing();
    if let Some(map) = config.tempo_map.clone() {
        plan.set_tempo_map(Some(map));
        let transport = TransportState {
            playing: true,
            valid: true,
            ..TransportState::inactive()
        };
        plan.set_transport(transport);
    } else {
        plan.set_tempo_map(None);
        plan.set_transport(TransportState::inactive());
    }
    plan.set_transport_sample(0);

    render_blocks_to_writer(
        config,
        events,
        BouncePlan::new(plan, config),
        writer,
        progress,
        |_block_start, silence, bus, left, right, block_events| {
            let frames = left.len();
            if let Some(bus) = bus {
                return bus.render(left, right, |inputs, outputs| {
                    let result = if let Some(pool) = pool {
                        plan.process_io_parallel(
                            pool,
                            &InputBuffers::Buses(inputs),
                            &mut OutputBuffers::Buses(outputs),
                            block_events,
                            frames,
                        )
                    } else {
                        plan.process_io(inputs, outputs, frames, block_events)
                    };
                    result.map_err(NativeError::Io)
                });
            }
            if let Some(pool) = pool {
                plan.process_parallel_with_events(
                    pool,
                    [&silence[..frames], &silence[..frames]],
                    [left, right],
                    block_events,
                    frames,
                )?;
            } else {
                plan.process_with_events(
                    [&silence[..frames], &silence[..frames]],
                    [left, right],
                    block_events,
                )?;
            }
            Ok(())
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn render_processor_to_writer(
    processor: &mut NativeProcessor,
    config: &OfflineBounceConfig,
    events: &[TimelineMidiEvent],
    ramps: &[TimelineAutomationRamp],
    pool: Option<&AudioWorkerPool>,
    resolution: AutomationRampResolution,
    writer: &mut WavWriter,
    progress: Option<&mut dyn FnMut(u64, u64) -> bool>,
) -> Result<RenderedSummary, OfflineBounceError> {
    // Snapshot pre-bounce parameter targets so ramp automation leaves the
    // caller's live processor untouched and repeated bounces are bit-exact.
    let saved_params: Vec<(NodeId, u32, f32)> = if ramps.is_empty() {
        Vec::new()
    } else {
        processor
            .host_parameters
            .iter()
            .zip(processor.current_parameter_values.iter())
            .map(|(p, &v)| (p.node, p.local_id, v))
            .collect()
    };

    processor.reset_processing();
    if let Some(map) = config.tempo_map.clone() {
        processor.set_tempo_map(Some(map));
        let transport = TransportState {
            playing: true,
            valid: true,
            ..TransportState::inactive()
        };
        processor.set_transport(transport);
    } else {
        processor.set_tempo_map(None);
        processor.set_transport(TransportState::inactive());
    }
    processor.set_transport_sample(0);

    let mut block_ramps: Vec<TimedAutomationRamp> = Vec::with_capacity(ramps.len());
    let result = render_blocks_to_writer(
        config,
        events,
        BouncePlan::new(processor.plan(), config),
        writer,
        progress,
        |block_start, silence, bus, left, right, block_events| {
            let frames = left.len();
            block_ramps.clear();
            for ramp in ramps {
                if let Some(sliced) = TimedAutomationRamp::slice_for_block(
                    ramp.start_sample,
                    ramp.end_sample,
                    ramp.start_normalized,
                    ramp.end_normalized,
                    ramp.curve,
                    ramp.id,
                    block_start,
                    frames,
                ) {
                    block_ramps.push(sliced);
                }
            }
            if let Some(bus) = bus {
                return bus.render(left, right, |inputs, outputs| {
                    if block_ramps.is_empty() {
                        if let Some(pool) = pool {
                            processor.process_io_parallel(
                                pool,
                                &InputBuffers::Buses(inputs),
                                &mut OutputBuffers::Buses(outputs),
                                block_events,
                                frames,
                            )
                        } else {
                            processor.process_io(inputs, outputs, frames, block_events)
                        }
                    } else if let Some(pool) = pool {
                        processor.process_io_ramped_automation_parallel(
                            pool,
                            inputs,
                            outputs,
                            frames,
                            block_events,
                            &block_ramps,
                            resolution,
                        )
                    } else {
                        processor.process_io_ramped_automation(
                            inputs,
                            outputs,
                            frames,
                            block_events,
                            &block_ramps,
                            resolution,
                        )
                    }
                });
            }
            let block = AudioBlock {
                main: Some([&silence[..frames], &silence[..frames]]),
                sidechain: None,
                output: [left, right],
                events: block_events,
            };
            let result = if !block_ramps.is_empty() {
                if let Some(pool) = pool {
                    processor.process_ramped_automation_parallel(
                        pool,
                        block,
                        &block_ramps,
                        resolution,
                    )
                } else {
                    processor.process_ramped_automation(block, &block_ramps, resolution)
                }
            } else if let Some(pool) = pool {
                processor.process_parallel(pool, block)
            } else {
                processor.process(block)
            };
            result.map_err(|err| match err {
                NativeError::Event(ev) => OfflineBounceError::Event(ev),
                other => OfflineBounceError::InvalidConfig(format!(
                    "native processor error during offline bounce: {other:?}"
                )),
            })
        },
    );
    if !saved_params.is_empty() {
        for (node, local_id, value) in saved_params {
            let _ = processor.set_parameter(node, local_id, value);
        }
        processor.reset_processing();
    }
    result
}

fn render_blocks_to_writer<F>(
    config: &OfflineBounceConfig,
    events: &[TimelineMidiEvent],
    plan: BouncePlan,
    writer: &mut WavWriter,
    mut progress: Option<&mut dyn FnMut(u64, u64) -> bool>,
    mut render_block: F,
) -> Result<RenderedSummary, OfflineBounceError>
where
    F: FnMut(
        u64,
        &[f32],
        Option<&DeclaredBus<'_>>,
        &mut [f32],
        &mut [f32],
        &[TimedEvent],
    ) -> Result<(), OfflineBounceError>,
{
    let latency_trim = plan.latency_trim;
    let tail = &plan.tail;
    let tail_cap = match tail {
        TailMode::Fixed(frames) => *frames,
        TailMode::UntilSilent { cap, .. } => *cap,
    };
    let min_tail_frames = match tail {
        TailMode::Fixed(frames) => *frames,
        TailMode::UntilSilent {
            min_tail_frames, ..
        } => *min_tail_frames,
    };
    let fixed_tail = matches!(tail, TailMode::Fixed(_));
    let max_output_frames = config.duration_frames.saturating_add(tail_cap);
    let min_output_frames = config.duration_frames.saturating_add(min_tail_frames);
    let threshold_linear = match tail {
        TailMode::UntilSilent {
            threshold_linear, ..
        } => *threshold_linear,
        TailMode::Fixed(_) => 0.0,
    };
    let consecutive_silent_frames = match tail {
        TailMode::UntilSilent {
            consecutive_silent_frames,
            ..
        } => *consecutive_silent_frames,
        TailMode::Fixed(_) => 0,
    };

    let mut peaks =
        StreamingPeakCache::new(usize::from(config.channels), config.peak_base_bin_frames)?;
    let block_capacity = config.block_frames;
    let silence = vec![0.0_f32; block_capacity];
    // A render consists of full blocks and at most one partial block. Prepare
    // both bus views once so no channel descriptors are allocated in the loop.
    let last_frames = ((max_output_frames % block_capacity as u64) as usize
        + latency_trim % block_capacity)
        % block_capacity;
    let mut full_lanes = Vec::new();
    let mut last_lanes = Vec::new();
    let full = plan.bind(&mut full_lanes, &silence)?;
    let last = if last_frames == 0 {
        None
    } else {
        plan.bind(&mut last_lanes, &silence[..last_frames])?
    };
    let mut block_left = vec![0.0_f32; block_capacity];
    let mut block_right = vec![0.0_f32; block_capacity];
    let mut interleaved = Vec::with_capacity(block_capacity * usize::from(config.channels));
    let mut event_buf: Vec<TimedEvent> = Vec::with_capacity(64);

    let mut raw_position: u64 = 0;
    let mut skip_remaining = latency_trim;
    let mut event_index = 0usize;
    let mut out_frames: u64 = 0;
    let mut silent_tail_run: u64 = 0;
    let mut peak_linear = 0.0_f32;
    let mut sum_squares = 0.0_f64;
    let mut sample_count = 0u64;

    while out_frames < max_output_frames {
        let remaining_output = max_output_frames - out_frames;
        let needed_raw = remaining_output.saturating_add(skip_remaining as u64);
        let needed_raw_usize = usize::try_from(needed_raw).unwrap_or(usize::MAX);
        let frames = block_capacity.min(needed_raw_usize);
        if frames == 0 {
            break;
        }

        event_buf.clear();
        let block_end_raw = raw_position + frames as u64;
        while event_index < events.len() && events[event_index].sample < block_end_raw {
            let ev = events[event_index];
            if ev.sample < raw_position {
                return Err(OfflineBounceError::InvalidConfig(
                    "timeline events are not monotonically ordered".to_string(),
                ));
            }
            event_buf.push(TimedEvent {
                offset: usize::try_from(ev.sample - raw_position).map_err(|_| {
                    OfflineBounceError::InvalidConfig("event offset overflow".to_string())
                })?,
                node: ev.node,
                kind: ev.kind,
            });
            event_index += 1;
        }
        render_block(
            raw_position,
            &silence[..frames],
            if frames == block_capacity {
                full.as_ref()
            } else {
                last.as_ref()
            },
            &mut block_left[..frames],
            &mut block_right[..frames],
            &event_buf,
        )?;
        raw_position = block_end_raw;

        let dropped_here = skip_remaining.min(frames);
        skip_remaining -= dropped_here;
        let available_frames = frames - dropped_here;
        if available_frames == 0 {
            if let Some(callback) = progress.as_mut()
                && !callback(out_frames, max_output_frames)
            {
                return Err(OfflineBounceError::Cancelled);
            }
            continue;
        }
        let start = dropped_here;
        let remaining_output_usize =
            usize::try_from(max_output_frames - out_frames).unwrap_or(usize::MAX);
        let mut accept_frames = available_frames.min(remaining_output_usize);

        let mut stopped_by_silence = false;
        if !fixed_tail && out_frames + accept_frames as u64 > config.duration_frames {
            let tail_start = if out_frames < config.duration_frames {
                usize::try_from(config.duration_frames - out_frames)
                    .unwrap_or(accept_frames)
                    .min(accept_frames)
            } else {
                0
            };
            let mut run = silent_tail_run;
            let mut index = tail_start;
            while index < accept_frames {
                let frame_index = out_frames + index as u64;
                let left = block_left[start + index];
                let right = block_right[start + index];
                let frame_peak = left.abs().max(right.abs());
                if frame_peak <= threshold_linear {
                    run += 1;
                    if frame_index + 1 >= min_output_frames && run >= consecutive_silent_frames {
                        accept_frames = index + 1;
                        silent_tail_run = run;
                        stopped_by_silence = true;
                        break;
                    }
                } else {
                    run = 0;
                }
                index += 1;
            }
            if !stopped_by_silence {
                silent_tail_run = run;
            }
        }

        interleaved.clear();
        for index in 0..accept_frames {
            let frame_index = out_frames + index as u64;
            let left = block_left[start + index];
            let right = block_right[start + index];
            if !left.is_finite() || !right.is_finite() {
                return Err(OfflineBounceError::NonFiniteSample { frame: frame_index });
            }
            let (encoded_left, encoded_right) = if config.channels == 1 {
                let mixed = quantize(0.5 * (left + right), config.encoding);
                (mixed, mixed)
            } else {
                (
                    quantize(left, config.encoding),
                    quantize(right, config.encoding),
                )
            };
            if config.channels == 1 {
                interleaved.push(encoded_left);
                update_statistics(
                    encoded_left,
                    &mut peak_linear,
                    &mut sum_squares,
                    &mut sample_count,
                );
            } else {
                interleaved.push(encoded_left);
                interleaved.push(encoded_right);
                update_statistics(
                    encoded_left,
                    &mut peak_linear,
                    &mut sum_squares,
                    &mut sample_count,
                );
                update_statistics(
                    encoded_right,
                    &mut peak_linear,
                    &mut sum_squares,
                    &mut sample_count,
                );
            }
        }

        let frames_to_write = interleaved.len() / usize::from(config.channels);
        let written = writer.write_interleaved(&interleaved)?;
        if written != frames_to_write {
            return Err(OfflineBounceError::Io(io::Error::new(
                io::ErrorKind::WriteZero,
                "short WAV write",
            )));
        }
        peaks.push_interleaved(&interleaved);
        out_frames += frames_to_write as u64;

        if let Some(callback) = progress.as_mut()
            && !callback(out_frames, max_output_frames)
        {
            return Err(OfflineBounceError::Cancelled);
        }
        if stopped_by_silence || out_frames >= max_output_frames {
            break;
        }
    }

    let rms_linear = if sample_count == 0 {
        0.0
    } else {
        (sum_squares / sample_count as f64).sqrt() as f32
    };
    Ok(RenderedSummary {
        frames_written: out_frames,
        pdc_trimmed_frames: latency_trim,
        peak_linear,
        rms_linear,
        peaks,
    })
}

fn quantize(sample: f32, encoding: SampleEncoding) -> f32 {
    match encoding {
        SampleEncoding::Pcm16 => {
            let clamped = sample.clamp(-1.0, 1.0);
            let scaled = (clamped * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16;
            f32::from(scaled) / 32_768.0
        }
        SampleEncoding::Pcm24 => {
            let clamped = sample.clamp(-1.0, 1.0);
            let scaled = (clamped * 8_388_608.0)
                .round()
                .clamp(-8_388_608.0, 8_388_607.0) as i32;
            scaled as f32 / 8_388_608.0
        }
        SampleEncoding::Float32 => sample,
    }
}

fn update_statistics(
    sample: f32,
    peak_linear: &mut f32,
    sum_squares: &mut f64,
    sample_count: &mut u64,
) {
    let magnitude = sample.abs();
    if magnitude > *peak_linear {
        *peak_linear = magnitude;
    }
    let sample64 = f64::from(sample);
    *sum_squares += sample64 * sample64;
    *sample_count += 1;
}

/// SHA-256 over a complete file, streamed in bounded chunks.
pub(crate) fn sha256_file(path: &Path) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().into())
}

/// Read every decoded mono/stereo frame from a bounce WAV for verification or tests.
pub fn read_wav_interleaved(path: &Path) -> Result<(u32, u16, Vec<f32>), OfflineBounceError> {
    let mut reader = WavReader::open(path)?;
    let format = reader.format();
    let frames = usize::try_from(format.total_frames)
        .map_err(|_| OfflineBounceError::InvalidConfig("WAV is too long to read".to_string()))?;
    let channels = usize::from(format.channels);
    let mut samples = vec![0.0_f32; frames * channels];
    let mut cursor = 0u64;
    loop {
        let offset_samples = cursor as usize * channels;
        let read = reader.read_interleaved(cursor, &mut samples[offset_samples..])?;
        if read == 0 {
            break;
        }
        cursor += read as u64;
        if cursor >= format.total_frames {
            break;
        }
    }
    samples.truncate(cursor as usize * channels);
    Ok((format.sample_rate, format.channels, samples))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    use manifold_core::graph::{
        AudioWorkerPool, Connection, GraphDescription, GraphError, NodeKind, NodeSpec,
    };

    use super::*;
    use crate::parameters::{HostParameter, graph_parameter_id};
    use crate::{
        CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
        CustomProcessCtx, NodeRegistry,
    };

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(1);

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(label: &str) -> Self {
            let base = std::env::var_os("CARGO_TARGET_TMPDIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp")
                });
            let id = NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed);
            let path = base
                .join("manifold-native-offline-bounce-unit")
                .join(format!("{label}-{}-{id}", std::process::id()));
            fs::create_dir_all(&path).expect("create test directory");
            Self { path }
        }

        fn path(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct CountingPassthroughNode {
        calls: Arc<AtomicUsize>,
    }

    impl CustomNode for CountingPassthroughNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let frames = ctx.frames();
            let input = ctx.input_audio(0);
            if let Some([out_l, out_r]) = ctx.output_audio(0) {
                if let Some([in_l, in_r]) = input {
                    out_l[..frames].copy_from_slice(&in_l[..frames]);
                    out_r[..frames].copy_from_slice(&in_r[..frames]);
                } else {
                    out_l[..frames].fill(0.0);
                    out_r[..frames].fill(0.0);
                }
            }
        }

        fn set_parameter(&mut self, _: u32, _: f32) -> bool {
            false
        }

        fn parameter_target(&self, _: u32) -> Option<f32> {
            None
        }
    }

    struct CountingPassthroughFactory {
        spec: CustomNodeSpec,
        calls: Arc<AtomicUsize>,
    }

    impl CustomNodeFactory for CountingPassthroughFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }

        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(CountingPassthroughNode {
                calls: Arc::clone(&self.calls),
            }))
        }
    }

    fn counting_gain_processor(frames: usize, calls: Arc<AtomicUsize>) -> NativeProcessor {
        let spec = Arc::new(CustomNodeSpec {
            type_id: "test/counting-passthrough".to_string(),
            display_name: "Counting Passthrough".to_string(),
            version: "1.0.0".to_string(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: Vec::new(),
        });
        let mut registry = NodeRegistry::new();
        registry
            .register(CountingPassthroughFactory {
                spec: (*spec).clone(),
                calls,
            })
            .unwrap();
        let edge = |from, to, input_port| Connection {
            from,
            to,
            input_port,
            output_port: 0,
        };
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Constant { value: 1.0 },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![edge(1, 2, 0), edge(2, 3, 0), edge(3, 4, 0)],
        };
        let mut processor =
            NativeProcessor::prepare_with_registry(&graph, 2.0, frames, false, None, &registry)
                .expect("prepare counting processor");
        processor.host_parameters = vec![HostParameter::new(2, 0, 0.0, 1.0, false, 0.0)];
        processor.current_parameter_values = vec![0.0];
        processor
    }

    fn bounce_config(block_frames: usize, duration_frames: u64) -> OfflineBounceConfig {
        OfflineBounceConfig {
            sample_rate: 2,
            block_frames,
            channels: 2,
            duration_frames,
            peak_base_bin_frames: 64,
            ..Default::default()
        }
    }

    fn left_channel(interleaved: &[f32]) -> Vec<f32> {
        interleaved.iter().step_by(2).copied().collect()
    }

    #[test]
    fn subblock_ramp_bounce_matches_endpoints_and_step_edges_with_fewer_invocations() {
        let dir = TestDir::new("subblock-quality");
        let frames = 4096usize;
        let config = bounce_config(frames, frames as u64);
        let ramp = TimelineAutomationRamp {
            start_sample: 0,
            end_sample: frames as u64,
            id: graph_parameter_id(2, 0),
            start_normalized: 0.0,
            end_normalized: 1.0,
            curve: AutomationRampCurve::Linear,
        };

        let subblock_calls = Arc::new(AtomicUsize::new(0));
        let mut subblock = counting_gain_processor(frames, Arc::clone(&subblock_calls));
        let subblock_path = dir.path("subblock.wav");
        OfflineRenderer::bounce_processor_to_wav(
            &mut subblock,
            &config,
            &[],
            &[ramp],
            None,
            &subblock_path,
            None,
        )
        .expect("subblock bounce");
        let subblock_invocations = subblock_calls.load(Ordering::Relaxed);

        let accurate_calls = Arc::new(AtomicUsize::new(0));
        let mut accurate = counting_gain_processor(frames, Arc::clone(&accurate_calls));
        let accurate_path = dir.path("accurate.wav");
        OfflineRenderer::bounce_processor_to_wav_with_ramp_resolution(
            &mut accurate,
            &config,
            &[],
            &[ramp],
            None,
            AutomationRampResolution::SampleAccurate,
            &accurate_path,
            None,
        )
        .expect("sample-accurate bounce");
        let accurate_invocations = accurate_calls.load(Ordering::Relaxed);

        let (_, _, subblock_pcm) = read_wav_interleaved(&subblock_path).unwrap();
        let (_, _, accurate_pcm) = read_wav_interleaved(&accurate_path).unwrap();
        let subblock_left = left_channel(&subblock_pcm);
        let accurate_left = left_channel(&accurate_pcm);
        assert_eq!(subblock_left.len(), frames);
        assert_eq!(accurate_left.len(), frames);

        // Smooth ramp endpoints: starts at 0, finishes within one 32-frame step of 1.
        assert_eq!(subblock_left[0], 0.0);
        assert_eq!(accurate_left[0], 0.0);
        assert!((subblock_left[frames - 1] - 1.0).abs() <= 32.0 / frames as f32 + 1e-5);
        assert!((accurate_left[frames - 1] - 1.0).abs() <= 1.0 / frames as f32 + 1e-5);
        assert!(
            subblock_left.windows(2).all(|pair| pair[1] >= pair[0]),
            "sub-block ramp must stay monotonic"
        );
        let max_step = subblock_left
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_step <= 32.0 / frames as f32 + 1e-5,
            "sub-block ramp step {max_step} exceeds one 32-sample increment"
        );
        let max_diff = subblock_left
            .iter()
            .zip(&accurate_left)
            .map(|(sub, accurate)| (sub - accurate).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_diff <= 32.0 / frames as f32 + 1e-5,
            "sub-block ramp deviated from sample-accurate by {max_diff}"
        );
        assert!(
            subblock_invocations <= frames.div_ceil(32) + 2,
            "expected ~{} sub-block graph invocations, got {subblock_invocations}",
            frames.div_ceil(32)
        );
        assert!(
            accurate_invocations >= frames / 2,
            "sample-accurate evaluation should invoke the graph per sample, got {accurate_invocations}"
        );
        assert!(
            accurate_invocations >= subblock_invocations * 10,
            "sub-block resolution ({subblock_invocations}) must run dramatically fewer invocations than sample-accurate ({accurate_invocations})"
        );

        // Step curves keep their discontinuity at the exact sample offset.
        let step_frames = 256usize;
        let step_config = bounce_config(step_frames, step_frames as u64);
        let step_ramp = TimelineAutomationRamp {
            start_sample: 0,
            end_sample: 37,
            id: graph_parameter_id(2, 0),
            start_normalized: 0.0,
            end_normalized: 1.0,
            curve: AutomationRampCurve::Step,
        };
        let step_calls = Arc::new(AtomicUsize::new(0));
        let mut stepped = counting_gain_processor(step_frames, step_calls);
        let step_path = dir.path("step.wav");
        OfflineRenderer::bounce_processor_to_wav(
            &mut stepped,
            &step_config,
            &[],
            &[step_ramp],
            None,
            &step_path,
            None,
        )
        .expect("step bounce");
        let (_, _, step_pcm) = read_wav_interleaved(&step_path).unwrap();
        let step_left = left_channel(&step_pcm);
        assert!(step_left[..37].iter().all(|&sample| sample == 0.0));
        assert!(step_left[37..].iter().all(|&sample| sample == 1.0));
    }

    fn parallel_branch_processor(frames: usize) -> NativeProcessor {
        let edge = |from, to, input_port| Connection {
            from,
            to,
            input_port,
            output_port: 0,
        };
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Constant { value: 0.25 },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Constant { value: 0.5 },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::Sum2 {
                        gain_a: 1.0,
                        gain_b: 1.0,
                    },
                },
                NodeSpec {
                    id: 6,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                edge(1, 2, 0),
                edge(2, 5, 0),
                edge(3, 4, 0),
                edge(4, 5, 1),
                edge(5, 6, 0),
            ],
        };
        let mut processor = NativeProcessor::prepare(&graph, 2.0, frames)
            .expect("prepare parallel branch processor");
        processor.host_parameters = vec![
            HostParameter::new(2, 0, 0.0, 1.0, false, 0.0),
            HostParameter::new(4, 0, 0.0, 1.0, false, 0.0),
        ];
        processor.current_parameter_values = vec![0.0, 0.0];
        processor
    }

    #[test]
    fn ramped_bounce_with_worker_pool_matches_single_threaded_deterministically() {
        let dir = TestDir::new("pool-parity");
        let frames = 1024usize;
        let config = bounce_config(128, frames as u64);
        let ramps = [
            TimelineAutomationRamp {
                start_sample: 0,
                end_sample: frames as u64,
                id: graph_parameter_id(2, 0),
                start_normalized: 0.0,
                end_normalized: 1.0,
                curve: AutomationRampCurve::Linear,
            },
            TimelineAutomationRamp {
                start_sample: 128,
                end_sample: frames as u64,
                id: graph_parameter_id(4, 0),
                start_normalized: 0.1,
                end_normalized: 0.9,
                curve: AutomationRampCurve::SCurve,
            },
        ];

        let mut sequential = parallel_branch_processor(frames);
        assert!(sequential.parallel_dag_max_width() >= 2);
        let sequential_path = dir.path("sequential.wav");
        OfflineRenderer::bounce_processor_to_wav(
            &mut sequential,
            &config,
            &[],
            &ramps,
            None,
            &sequential_path,
            None,
        )
        .expect("sequential ramped bounce");

        let pool = AudioWorkerPool::new(2);
        let mut parallel = parallel_branch_processor(frames);
        let parallel_path = dir.path("parallel.wav");
        OfflineRenderer::bounce_processor_to_wav(
            &mut parallel,
            &config,
            &[],
            &ramps,
            Some(&pool),
            &parallel_path,
            None,
        )
        .expect("parallel ramped bounce");

        let (_, _, sequential_pcm) = read_wav_interleaved(&sequential_path).unwrap();
        let (_, _, parallel_pcm) = read_wav_interleaved(&parallel_path).unwrap();
        assert_eq!(sequential_pcm, parallel_pcm);
        assert!(sequential_pcm.iter().any(|sample| sample.abs() > 0.01));
    }
}
