//! Hosted plug-in backend port trait and metadata types.

use std::fmt;

use manifold_node::{EventKind, TransportState};

/// Error returned by a [`HostedPluginBackend`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostedPluginError {
    LibraryLoad(String),
    MissingEntry,
    InitFailed,
    FactoryMissing,
    PluginNotFound,
    InstantiateFailed,
    ActivateFailed,
    InvalidConfig,
    StateUnavailable,
    StateSaveFailed,
    StateLoadFailed,
    AlreadyActive,
    NotActive,
    Io(String),
}

impl fmt::Display for HostedPluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LibraryLoad(message) => write!(f, "failed to load plug-in library: {message}"),
            Self::MissingEntry => write!(f, "plug-in library is missing `clap_entry`"),
            Self::InitFailed => write!(f, "plug-in entry initialization failed"),
            Self::FactoryMissing => write!(f, "plug-in factory is unavailable"),
            Self::PluginNotFound => write!(f, "requested plug-in was not found"),
            Self::InstantiateFailed => write!(f, "plug-in instantiation failed"),
            Self::ActivateFailed => write!(f, "plug-in activation failed"),
            Self::InvalidConfig => write!(f, "invalid host audio configuration"),
            Self::StateUnavailable => write!(f, "plug-in does not expose state support"),
            Self::StateSaveFailed => write!(f, "plug-in state save failed"),
            Self::StateLoadFailed => write!(f, "plug-in state load failed"),
            Self::AlreadyActive => write!(f, "plug-in is already active"),
            Self::NotActive => write!(f, "plug-in is not active"),
            Self::Io(message) => write!(f, "host I/O error: {message}"),
        }
    }
}

impl std::error::Error for HostedPluginError {}

/// Static metadata describing one hosted plug-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedPluginInfo {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    /// Number of audio input ports (not channels).
    pub audio_inputs: u32,
    /// Number of audio output ports (not channels).
    pub audio_outputs: u32,
    pub supports_midi_in: bool,
    pub supports_midi_out: bool,
}

/// Descriptor for one host-exposed plug-in parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct HostedParamInfo {
    pub id: u32,
    pub name: String,
    pub module: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub stepped: bool,
    pub automatable: bool,
    pub readonly: bool,
}

/// Audio configuration validated for activation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HostedAudioConfig {
    pub sample_rate: f64,
    pub min_frames: u32,
    pub max_frames: u32,
    pub audio_inputs: u32,
    pub audio_outputs: u32,
}

impl HostedAudioConfig {
    pub fn valid(&self) -> bool {
        self.sample_rate.is_finite()
            && self.sample_rate > 0.0
            && self.min_frames > 0
            && self.max_frames > 0
            && self.max_frames <= 1_048_576
            && self.min_frames <= self.max_frames
    }
}

/// Pending host work requested by a plug-in. All fields are lock-free flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostedMainThreadRequests {
    pub restart: bool,
    pub process: bool,
    pub callback: bool,
    pub params_rescan: bool,
    pub latency_changed: bool,
    pub tail_changed: bool,
}

/// Hexagonal port between Manifold's graph runtime and a hosted plug-in ABI
/// (CLAP now; future VST3 or out-of-process IPC backends share this trait).
///
/// After `activate` and `start_processing` succeed, [`Self::process`] must be
/// real-time safe: no heap allocation, locking, or I/O.
pub trait HostedPluginBackend: Send {
    fn info(&self) -> &HostedPluginInfo;
    fn parameters(&self) -> &[HostedParamInfo];

    fn activate(
        &mut self,
        sample_rate: f64,
        min_frames: u32,
        max_frames: u32,
    ) -> Result<(), HostedPluginError>;
    fn deactivate(&mut self);
    fn start_processing(&mut self) -> Result<(), HostedPluginError>;
    fn stop_processing(&mut self);

    #[allow(clippy::too_many_arguments)]
    fn process(
        &mut self,
        inputs: &[&[f32]],
        outputs: &mut [&mut [f32]],
        midi_in: &[(usize, EventKind)],
        param_changes: &[(u32, f64)],
        midi_out: &mut Vec<(usize, EventKind)>,
        transport: TransportState,
        frames: usize,
    );

    fn set_parameter_immediate(&mut self, id: u32, value: f64) -> bool;
    fn get_parameter(&self, id: u32) -> Option<f64>;
    fn latency_samples(&self) -> u32;
    fn tail_samples(&self) -> Option<u32>;
    fn save_state(&mut self) -> Result<Vec<u8>, HostedPluginError>;
    fn load_state(&mut self, bytes: &[u8]) -> Result<(), HostedPluginError>;
    /// Returns whether `start_processing` is currently active. Defaults to
    /// `false` for backends without a separate processing state.
    fn is_processing(&self) -> bool {
        false
    }

    fn take_main_thread_requests(&self) -> HostedMainThreadRequests;
    fn flush_main_thread_callbacks(&mut self);
    fn reset(&mut self);
}
