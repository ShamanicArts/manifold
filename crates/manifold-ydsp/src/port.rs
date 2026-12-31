//! Ports & Adapters boundary between Manifold (`manifold-node-v1`) and any YDSP
//! live-JIT compiler backend (such as `yup_dsp_jit` behind `features = ["native-jit"]`
//! or a deterministic test/mock backend).
//!
//! Real-time audio thread invariant:
//! - [`YdspCompilerBackend::compile`] and [`CompiledYdspGraph::prepare`] run
//!   strictly **off** the audio thread.
//! - [`CompiledYdspGraph::process`], [`CompiledYdspGraph::set_parameter`],
//!   [`CompiledYdspGraph::push_midi`], [`CompiledYdspGraph::meter`], and
//!   [`CompiledYdspGraph::transfer_persistent_state_from`] run on the audio
//!   thread and MUST NOT lock, allocate, free, or perform I/O.

use std::fmt;

use manifold_node::events::EventKind;

/// Resource kind ID used with `CustomNode::receive_resource` to push new UTF-8
/// `.ydsp` source code for live off-audio JIT recompilation.
/// Chosen in the user-custom range (`>= 0x1000`) to avoid colliding with core
/// resource kinds (`0..=255`).
pub const RESOURCE_YDSP_SOURCE: u32 = 0x5944; // "YD"

/// Resource kind ID used with `CustomNode::export_resource` to read UTF-8 JSON
/// compile status, parameter metadata, meters, and diagnostics (1 UTF-8 byte per `f32`,
/// total byte length written to `meta_out[0]`).
pub const RESOURCE_YDSP_STATUS: u32 = 0x5945; // "YE"

/// Canonical `manifold-node-v1` type ID registered by `register_official()`.
pub const OFFICIAL_YDSP_TYPE_ID: &str = "manifold/ydsp";

/// Number of dynamic normalized parameter slots (`p0..p15`) exposed by `manifold/ydsp`.
pub const OFFICIAL_YDSP_PARAM_SLOTS: usize = 16;

/// Default stereo pass-through `.ydsp` graph loaded by `manifold/ydsp` until
/// live `.ydsp` source is pushed via `receive_resource(0, RESOURCE_YDSP_SOURCE, ...)`.
pub const DEFAULT_PASSTHROUGH_YDSP: &str = r#"
processor Passthrough {
    input stream inL, inR;
    input event midi;
    output stream outL, outR;
    output parameter float level;

    process {
        outL = inL;
        outR = inR;
        level = max (abs (inL), abs (inR));
    }
}

graph Main {
    input stream inL, inR;
    input event midi;
    output stream outL, outR;
    output parameter float level;

    node pass = Passthrough;
    connection {
        inL -> pass.inL;
        inR -> pass.inR;
        midi -> pass.midi;
        pass.outL -> outL;
        pass.outR -> outR;
        pass.level -> level;
    }
}
"#;

/// Node command opcodes accepted by `YdspLiveNode::apply_command`.
pub mod cmd {
    /// Reset the currently active compiled YDSP graph (args: none).
    pub const RESET: u32 = 1;
    /// Toggle fast-math for subsequent compilations (args: `[0.0 | 1.0]`).
    pub const SET_FAST_MATH: u32 = 2;
}

/// Options controlling how a `.ydsp` source unit is compiled.
#[derive(Clone, Debug, PartialEq)]
pub struct YdspCompileOptions {
    /// Enable fast-math codegen (matches YDSP live-editing default).
    pub fast_math: bool,
    /// Optional base directory for resolving relative `import` statements.
    pub import_base_path: Option<String>,
    /// Target audio sample rate in Hz.
    pub sample_rate: f64,
    /// Maximum audio callback block size in frames.
    pub max_block_size: usize,
}

impl Default for YdspCompileOptions {
    fn default() -> Self {
        Self {
            fast_math: true,
            import_base_path: None,
            sample_rate: 48_000.0,
            max_block_size: 512,
        }
    }
}

/// Metadata describing one YDSP input parameter (`input parameter`).
#[derive(Clone, Debug, PartialEq)]
pub struct YdspParamMeta {
    pub index: usize,
    pub name: String,
    pub display_name: String,
    pub unit: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub step: f32,
    pub discrete_labels: Vec<String>,
    pub bipolar: bool,
}

/// Metadata describing one YDSP output parameter / meter (`output parameter`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YdspMeterMeta {
    pub index: usize,
    pub name: String,
}

/// Structural metadata reported by a compiled YDSP graph.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct YdspGraphMetadata {
    pub num_audio_inputs: usize,
    pub num_audio_outputs: usize,
    pub num_event_inputs: usize,
    pub num_event_outputs: usize,
    pub latency_samples: usize,
    pub parameters: Vec<YdspParamMeta>,
    pub meters: Vec<YdspMeterMeta>,
}

/// One diagnostic message emitted by the YDSP compiler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YdspDiagnostic {
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub message: String,
}

impl fmt::Display for YdspDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.line, self.column) {
            (Some(l), Some(c)) => write!(f, "{l}:{c}: {}", self.message),
            (Some(l), None) => write!(f, "{l}: {}", self.message),
            _ => write!(f, "{}", self.message),
        }
    }
}

/// Error returned when compiling or preparing a YDSP graph fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YdspError {
    pub summary: String,
    pub diagnostics: Vec<YdspDiagnostic>,
}

impl YdspError {
    pub fn new(summary: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            diagnostics: Vec::new(),
        }
    }

    pub fn with_diagnostics(summary: impl Into<String>, diagnostics: Vec<YdspDiagnostic>) -> Self {
        Self {
            summary: summary.into(),
            diagnostics,
        }
    }
}

impl fmt::Display for YdspError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.summary)?;
        for diag in &self.diagnostics {
            write!(f, "\n  {diag}")?;
        }
        Ok(())
    }
}

impl std::error::Error for YdspError {}

/// Status snapshot readable from the control/UI thread after live compilations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YdspCompileStatus {
    /// Monotonically increasing generation of successfully installed graphs.
    pub active_generation: u64,
    /// Monotonically increasing count of compile attempts (success + failure).
    pub compile_attempts: u64,
    /// Last compile error, if the most recent attempt failed (active graph stays alive).
    pub last_error: Option<YdspError>,
}

/// Compiled, prepared YDSP graph instance that executes inside the audio thread.
///
/// Must be `Send` so it can be constructed and prepared on the control/compile
/// worker thread, transferred lock-free onto the audio thread, and retired back
/// to the worker thread for dropping.
pub trait CompiledYdspGraph: Send {
    /// Static metadata for this compiled graph.
    fn metadata(&self) -> &YdspGraphMetadata;

    /// Set one input parameter by zero-based index (real-time safe).
    fn set_parameter(&mut self, index: usize, value: f32);

    /// Read one input parameter's current value by zero-based index (real-time safe).
    fn parameter_value(&self, index: usize) -> Option<f32>;

    /// Read one output parameter / meter slot by zero-based index (real-time safe).
    fn meter(&self, index: usize) -> Option<f32>;

    /// Enqueue one MIDI event for the next `process()` call (real-time safe, zero alloc).
    fn push_midi(&mut self, sample_offset: u32, event: EventKind);

    /// Copy explicit persistent state from an older compatible graph between
    /// blocks without allocation (mirrors `YdspAudioGraph::transferPersistentStateFrom`).
    /// Default returns `false`.
    fn transfer_persistent_state_from(&mut self, _previous: &dyn CompiledYdspGraph) -> bool {
        false
    }

    /// Downcast hook for concrete backends implementing `transfer_persistent_state_from`.
    fn as_any(&self) -> &dyn std::any::Any;

    /// Reset internal DSP state without reallocating (called between blocks / on reset).
    fn reset(&mut self);

    /// Process one audio block of `num_samples` frames (strictly RT-safe:
    /// zero locks, zero heap allocations, zero I/O).
    ///
    /// `inputs` has at least `metadata().num_audio_inputs` slices of length >= `num_samples`.
    /// `outputs` has at least `metadata().num_audio_outputs` slices of length >= `num_samples`.
    fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]], num_samples: usize);
}

/// Control-thread compiler backend turning `.ydsp` source text into a prepared
/// [`CompiledYdspGraph`].
pub trait YdspCompilerBackend: Send + Sync {
    /// Human-readable backend identifier (e.g. `"yup-dsp-jit"` or `"mock-ydsp"`).
    fn backend_name(&self) -> &'static str;

    /// Compile and prepare `source` off the audio thread so the returned graph
    /// is immediately ready for real-time `process()` calls.
    fn compile(
        &self,
        source: &str,
        options: &YdspCompileOptions,
    ) -> Result<Box<dyn CompiledYdspGraph>, YdspError>;
}
