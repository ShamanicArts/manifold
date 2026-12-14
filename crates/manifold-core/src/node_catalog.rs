//! Stable graph ABI type codes and node construction, independent of host adapters.

use crate::custom_node::NodeCapabilities;
use crate::graph::NodeKind;
#[cfg(feature = "pack-fx")]
use crate::{chorus, compressor, limiter, phaser, stereo_delay};

/// Constructor metadata for the portable graph-workspace subset. Browser and Rust
/// authoring both consume this table; processing rules remain in `NodeKind`.
#[derive(Clone, Copy, Debug)]
pub struct WorkspaceType {
    pub id: &'static str,
    pub code: u32,
    pub a: f64,
    pub b: f64,
    pub arg_count: u8,
}

pub const WORKSPACE_TYPES: [WorkspaceType; 105] = [
    WorkspaceType { id: "wave-shaper", code: 37, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "adsr", code: 12, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType {
        id: "input.raw",
        code: 0,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "input.sidechain",
        code: 65,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "output",
        code: 7,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "gain",
        code: 3,
        a: 0.7,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "fixed-gain",
        code: 67,
        a: 4.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "distortion",
        code: 17,
        a: 4.0,
        b: 0.7,
        arg_count: 2,
    },
    WorkspaceType {
        id: "svf",
        code: 6,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "modulated-svf",
        code: 16,
        a: 2000.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "eq8",
        code: 36,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "sum2",
        code: 4,
        a: 1.0,
        b: 1.0,
        arg_count: 2,
    },
    WorkspaceType { id: "mixer", code: 9, a: 32.0, b: 1.0, arg_count: 2 },
    WorkspaceType {
        id: "crossfader",
        code: 8,
        a: 0.0,
        b: 1.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "ring-modulator",
        code: 42,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "audio-fm",
        code: 71,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "audio-sync",
        code: 72,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "loop-capture",
        code: 20,
        a: 2.0,
        b: 1.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "retrospective-capture",
        code: 66,
        a: 30.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "loop-layer",
        code: 74,
        a: 30.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType { id: "playback-gate", code: 75, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "transport-state", code: 76, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "record-state", code: 77, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "record-mode-policy", code: 78, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "musical-quantizer", code: 79, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "tempo-inference", code: 80, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "forward-commit-scheduler", code: 81, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "control-value", code: 82, a: 0.0, b: 0.0, arg_count: 1 },
    WorkspaceType { id: "mid-side", code: 83, a: 0.0, b: 1.0, arg_count: 2 },
    WorkspaceType { id: "cv-math", code: 84, a: 0.0, b: 0.0, arg_count: 2 },
    WorkspaceType { id: "cv-curve", code: 85, a: 0.0, b: 1.0, arg_count: 2 },
    WorkspaceType { id: "cv-select", code: 86, a: 0.0, b: 0.0, arg_count: 1 },
    WorkspaceType { id: "audio-switch", code: 87, a: 0.0, b: 0.0, arg_count: 1 },
    WorkspaceType { id: "cv-convert", code: 88, a: 0.0, b: 0.0, arg_count: 1 },
    WorkspaceType { id: "clock", code: 89, a: 120.0, b: 2.0, arg_count: 2 },
    WorkspaceType { id: "ramp", code: 90, a: 1000.0, b: 0.0, arg_count: 2 },
    WorkspaceType { id: "edge-detector", code: 91, a: 0.5, b: 0.0, arg_count: 2 },
    WorkspaceType { id: "signal-analysis", code: 92, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "comb", code: 93, a: 50.0, b: 0.0, arg_count: 1 },
    WorkspaceType { id: "allpass", code: 94, a: 10.0, b: 0.0, arg_count: 1 },
    WorkspaceType { id: "frequency-shift", code: 95, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "voice-allocator", code: 96, a: 8.0, b: 0.0, arg_count: 1 },
    WorkspaceType { id: "cv-feedback", code: 97, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "partial-set", code: 98, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "partial-shape", code: 99, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "partial-drive", code: 100, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "partial-morph", code: 101, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "temporal-resynth", code: 102, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "keytrack", code: 103, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "pitch-motion", code: 104, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "midi-cc", code: 105, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "midi-bend", code: 106, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "control-input", code: 107, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "link-clock", code: 108, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "midi-switch", code: 109, a: 0.0, b: 0.0, arg_count: 1 },
    WorkspaceType { id: "sine-bank", code: 61, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType {
        id: "oscillator",
        code: 11,
        a: 220.0,
        b: 0.4,
        arg_count: 2,
    },
    WorkspaceType {
        id: "extended-oscillator",
        code: 73,
        a: 220.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "pulse-oscillator",
        code: 70,
        a: 220.0,
        b: 0.4,
        arg_count: 2,
    },
    WorkspaceType {
        id: "noise",
        code: 13,
        a: 0.08,
        b: 0.5,
        arg_count: 2,
    },
    WorkspaceType {
        id: "lfo",
        code: 14,
        a: 2.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "modulated-gain",
        code: 15,
        a: 0.5,
        b: 0.4,
        arg_count: 2,
    },
    WorkspaceType {
        id: "slew-control",
        code: 30,
        a: 16.0,
        b: 16.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "attenuverter-bias",
        code: 31,
        a: 1.0,
        b: 0.0,
        arg_count: 2,
    },
    WorkspaceType {
        id: "sample-hold",
        code: 32,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "cv-mix",
        code: 33,
        a: 1.0,
        b: 0.5,
        arg_count: 2,
    },
    WorkspaceType {
        id: "cv-compare",
        code: 68,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "cv-range",
        code: 69,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "stereo-widener",
        code: 38,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "midi-input",
        code: 54,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "midi-transpose",
        code: 55,
        a: 0.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType {
        id: "voice-synth",
        code: 10,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "sample-instrument",
        code: 27,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "sample-region",
        code: 26,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "phase-vocoder",
        code: 62,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "granulator",
        code: 51,
        a: 0.0,
        b: 0.0,
        arg_count: 0,
    },
    WorkspaceType {
        id: "main-voice-bank",
        code: 64,
        a: 9.0,
        b: 0.0,
        arg_count: 1,
    },
    WorkspaceType { id: "compressor", code: 24, a: -12.0, b: 4.0, arg_count: 2 },
    WorkspaceType { id: "limiter", code: 25, a: -1.0, b: 60.0, arg_count: 2 },
    WorkspaceType { id: "stereo-delay", code: 18, a: 250.0, b: 375.0, arg_count: 2 },
    WorkspaceType { id: "phaser", code: 34, a: 0.4, b: 0.7, arg_count: 2 },
    WorkspaceType { id: "chorus", code: 35, a: 0.6, b: 0.45, arg_count: 2 },
    WorkspaceType { id: "reverb", code: 40, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "multitap-delay", code: 41, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "transient-shaper", code: 43, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "bit-crusher", code: 44, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "three-band-eq", code: 45, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "formant-filter", code: 46, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "resonator", code: 60, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "reverse-delay", code: 47, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "stutter", code: 48, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "pitch-shifter", code: 49, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "shimmer", code: 50, a: 0.0, b: 0.0, arg_count: 0 },
    WorkspaceType { id: "spectrum-analyzer", code: 21, a: 1.0, b: 0.85, arg_count: 2 },
    WorkspaceType { id: "fft-spectrum", code: 28, a: 0.45, b: -72.0, arg_count: 2 },
    WorkspaceType { id: "envelope-follower", code: 22, a: 10.0, b: 120.0, arg_count: 2 },
    WorkspaceType { id: "envelope-control", code: 23, a: 10.0, b: 120.0, arg_count: 2 },
    WorkspaceType { id: "midi-note-filter", code: 56, a: 36.0, b: 96.0, arg_count: 2 },
    WorkspaceType { id: "midi-scale-quantizer", code: 57, a: 0.0, b: 1.0, arg_count: 2 },
    WorkspaceType { id: "midi-velocity-mapper", code: 58, a: 1.0, b: 0.0, arg_count: 2 },
    WorkspaceType { id: "midi-arpeggiator", code: 59, a: 8.0, b: 0.0, arg_count: 2 },
    WorkspaceType { id: "constant", code: 2, a: 0.0, b: 0.0, arg_count: 1 },
    WorkspaceType { id: "linear-blend", code: 5, a: 0.5, b: 0.0, arg_count: 1 },
    WorkspaceType { id: "slew-audio", code: 29, a: 64.0, b: 64.0, arg_count: 2 },
    WorkspaceType { id: "phrase-gain", code: 63, a: 1.0, b: 0.2, arg_count: 2 },
];

pub fn workspace_type(id: &str) -> Option<&'static WorkspaceType> {
    WORKSPACE_TYPES.iter().find(|entry| entry.id == id)
}

/// Capabilities of the statically linked (built-in) node kinds, keyed by their
/// workspace type id. Each value is the owning pack's own declaration, the same
/// one its `CustomNodeFactory::capabilities` reports. Unknown or unlinked ids
/// report none; registry-backed nodes resolve through their factory instead.
pub fn builtin_capabilities(id: &str) -> NodeCapabilities {
    match id {
        #[cfg(feature = "pack-sampler")]
        "sample-region" => manifold_pack_sampler::pack::SAMPLE_REGION_CAPABILITIES,
        #[cfg(feature = "pack-sampler")]
        "sample-instrument" => manifold_pack_sampler::pack::SAMPLE_INSTRUMENT_CAPABILITIES,
        #[cfg(feature = "pack-looper")]
        "loop-capture" => manifold_pack_looper::pack::LOOP_CAPTURE_CAPABILITIES,
        #[cfg(feature = "pack-looper")]
        "retrospective-capture" => manifold_pack_looper::pack::RETROSPECTIVE_CAPTURE_CAPABILITIES,
        #[cfg(feature = "pack-looper")]
        "loop-layer" => manifold_pack_looper::pack::LOOP_LAYER_CAPABILITIES,
        #[cfg(feature = "pack-spectral")]
        "granulator" => manifold_pack_spectral::pack::GRANULATOR_CAPABILITIES,
        #[cfg(feature = "pack-spectral")]
        "phase-vocoder" => manifold_pack_spectral::pack::PHASE_VOCODER_CAPABILITIES,
        #[cfg(feature = "pack-spectral")]
        "sine-bank" => manifold_pack_spectral::pack::SINE_BANK_CAPABILITIES,
        #[cfg(feature = "pack-spectral")]
        "partial-set" => manifold_pack_spectral::pack::PARTIAL_SET_CAPABILITIES,
        #[cfg(feature = "pack-spectral")]
        "temporal-resynth" => manifold_pack_spectral::pack::TEMPORAL_RESYNTH_CAPABILITIES,
        _ => NodeCapabilities::NONE,
    }
}

/// Structural settings; live controls continue to use the parameter catalog.
#[derive(Clone, Copy, Debug)]
pub struct ConstructorField {
    pub name: &'static str,
    pub argument: usize,
    pub min: f64,
    pub max: Option<f64>,
}

pub fn constructor_fields(id: &str) -> &'static [ConstructorField] {
    match id {
        "mixer" => &[ConstructorField { name: "inputs", argument: 0, min: 1.0, max: None }],
        "voice-allocator" => &[ConstructorField { name: "voices", argument: 0, min: 1.0, max: None }],
        "loop-capture" => &[ConstructorField {
            name: "capacitySeconds",
            argument: 0,
            min: 0.0,
            max: None,
        }],
        "retrospective-capture" => &[ConstructorField {
            name: "capacitySeconds",
            argument: 0,
            min: 0.0,
            max: None,
        }],
        "loop-layer" => &[ConstructorField {
            name: "capacitySeconds",
            argument: 0,
            min: 0.0,
            max: None,
        }],
        "control-value" => &[ConstructorField {
            name: "value",
            argument: 0,
            min: -1_000_000.0,
            max: Some(1_000_000.0),
        }],
        "mid-side" => &[
            ConstructorField { name: "mode", argument: 0, min: 0.0, max: Some(1.0) },
            ConstructorField { name: "width", argument: 1, min: 0.0, max: Some(2.0) },
        ],
        "cv-math" => &[
            ConstructorField { name: "operation", argument: 0, min: 0.0, max: Some(7.0) },
            ConstructorField { name: "constant", argument: 1, min: -1_000_000.0, max: Some(1_000_000.0) },
        ],
        "cv-curve" => &[
            ConstructorField { name: "shape", argument: 0, min: 0.0, max: Some(4.0) },
            ConstructorField { name: "amount", argument: 1, min: 0.0, max: Some(1.0) },
        ],
        "cv-select" => &[ConstructorField { name: "select", argument: 0, min: 0.0, max: Some(3.0) }],
        "audio-switch" => &[ConstructorField { name: "select", argument: 0, min: 0.0, max: Some(1.0) }],
        "midi-switch" => &[ConstructorField { name: "select", argument: 0, min: 0.0, max: Some(1.0) }],
        "cv-convert" => &[ConstructorField { name: "mode", argument: 0, min: 0.0, max: Some(9.0) }],
        "clock" => &[
            ConstructorField { name: "tempo", argument: 0, min: 20.0, max: Some(300.0) },
            ConstructorField { name: "division", argument: 1, min: 0.0, max: Some(9.0) },
        ],
        "ramp" => &[
            ConstructorField { name: "durationMs", argument: 0, min: 1.0, max: Some(600_000.0) },
            ConstructorField { name: "mode", argument: 1, min: 0.0, max: Some(2.0) },
        ],
        "edge-detector" => &[
            ConstructorField { name: "threshold", argument: 0, min: -1.0, max: Some(1.0) },
            ConstructorField { name: "holdMs", argument: 1, min: 0.0, max: Some(1000.0) },
        ],
        "comb" => &[ConstructorField {
            name: "maxDelayMs",
            argument: 0,
            min: 0.1,
            max: Some(2000.0_f64),
        }],
        "allpass" => &[ConstructorField {
            name: "maxDelayMs",
            argument: 0,
            min: 0.1,
            max: Some(2000.0_f64),
        }],
        "fixed-gain" => &[ConstructorField {
            name: "gain",
            argument: 0,
            min: 0.0,
            max: Some(4.0),
        }],
        _ => &[],
    }
}

impl WorkspaceType {
    pub fn matches_kind(&self, kind: &NodeKind) -> bool {
        kind.workspace_type_id() == Some(self.id)
            || self.id == "mixer" && matches!(kind, NodeKind::Mixer { .. })
    }

    pub fn valid_arguments(&self, arguments: [f64; 2]) -> bool {
        (self.id != "voice-allocator" || (arguments[0] >= 1.0 && arguments[0].fract() == 0.0))
            && (self.id != "mixer" || (arguments[0] >= 1.0 && arguments[0].fract() == 0.0
            && arguments[0] == (arguments[0] as f32) as f64
            && crate::parameter_catalog::mixer_input_parameter(arguments[0] as usize - 1, true).is_some()))
            && (!matches!(self.id, "loop-capture" | "retrospective-capture" | "loop-layer") || arguments[0] > 0.0) && arguments.into_iter().enumerate().all(|(index, value)| {
            if let Some(field) = constructor_fields(self.id)
                .iter()
                .find(|field| field.argument == index)
            {
                value.is_finite() && value >= field.min && field.max.is_none_or(|max| value <= max)
            } else {
                value == [self.a, self.b][index]
            }
        })
    }

    /// Validate all fields before updating an author's document.
    pub fn configure(&self, mut arguments: [f64; 2], values: &[(&str, f64)]) -> Option<[f64; 2]> {
        for (index, &(name, value)) in values.iter().enumerate() {
            if values[..index]
                .iter()
                .any(|(previous, _)| *previous == name)
            {
                return None;
            }
            let field = constructor_fields(self.id)
                .iter()
                .find(|field| field.name == name)?;
            arguments[field.argument] = value;
        }
        self.valid_arguments(arguments).then_some(arguments)
    }
}

impl NodeKind {
    /// Stable names currently accepted by the portable graph-workspace document.
    pub fn workspace_type_id(&self) -> Option<&'static str> {
        Some(match self {
            Self::InputRaw => "input.raw",
            Self::InputSidechain => "input.sidechain",
            Self::Output => "output",
            Self::AdsrEnvelope => "adsr",
            Self::Gain { .. } => "gain",
            Self::FixedGain { .. } => "fixed-gain",
            #[cfg(feature = "pack-fx")]
            Self::Distortion { .. } => "distortion",
            Self::Svf => "svf",
            Self::ModulatedSvf { .. } => "modulated-svf",
            #[cfg(feature = "pack-spectral")]
            Self::Eq8 { .. } => "eq8",
            #[cfg(feature = "pack-fx")]
            Self::WaveShaper { .. } => "wave-shaper",
            Self::Sum2 { .. } => "sum2",
            Self::Mixer { .. } => "mixer",
            Self::Crossfader { .. } => "crossfader",
            Self::RingModulator { .. } => "ring-modulator",
            Self::AudioFm { .. } => "audio-fm",
            Self::AudioSync { .. } => "audio-sync",
            #[cfg(feature = "pack-looper")]
            Self::LoopCapture { .. } => "loop-capture",
            #[cfg(feature = "pack-looper")]
            Self::RetrospectiveCapture { .. } => "retrospective-capture",
            #[cfg(feature = "pack-looper")]
            Self::LoopLayer { .. } => "loop-layer",
            #[cfg(feature = "pack-looper")]
            Self::PlaybackGate => "playback-gate",
            #[cfg(feature = "pack-looper")]
            Self::TransportState => "transport-state",
            #[cfg(feature = "pack-looper")]
            Self::RecordState => "record-state",
            #[cfg(feature = "pack-looper")]
            Self::RecordModePolicy => "record-mode-policy",
            #[cfg(feature = "pack-looper")]
            Self::MusicalQuantizer => "musical-quantizer",
            #[cfg(feature = "pack-looper")]
            Self::TempoInference => "tempo-inference",
            #[cfg(feature = "pack-looper")]
            Self::ForwardCommitScheduler => "forward-commit-scheduler",
            Self::ControlValue { .. } => "control-value",
            #[cfg(feature = "pack-fx")]
            Self::MidSide { .. } => "mid-side",
            Self::CvMath { .. } => "cv-math",
            Self::CvCurve { .. } => "cv-curve",
            Self::CvSelect { .. } => "cv-select",
            Self::AudioSwitch { .. } => "audio-switch",
            Self::CvConvert { .. } => "cv-convert",
            Self::Clock { .. } => "clock",
            Self::Ramp { .. } => "ramp",
            Self::EdgeDetector { .. } => "edge-detector",
            Self::SignalAnalysis { .. } => "signal-analysis",
            #[cfg(feature = "pack-fx")]
            Self::Comb { .. } => "comb",
            #[cfg(feature = "pack-fx")]
            Self::Allpass { .. } => "allpass",
            #[cfg(feature = "pack-fx")]
            Self::FrequencyShift { .. } => "frequency-shift",
            Self::VoiceAllocator { .. } => "voice-allocator",
            Self::CvFeedback => "cv-feedback",
            #[cfg(feature = "pack-spectral")]
            Self::PartialSet => "partial-set",
            #[cfg(feature = "pack-spectral")]
            Self::PartialShape { .. } => "partial-shape",
            #[cfg(feature = "pack-spectral")]
            Self::PartialDrive { .. } => "partial-drive",
            #[cfg(feature = "pack-spectral")]
            Self::PartialMorph { .. } => "partial-morph",
            #[cfg(feature = "pack-spectral")]
            Self::TemporalResynth { .. } => "temporal-resynth",
            Self::Keytrack { .. } => "keytrack",
            Self::PitchMotion { .. } => "pitch-motion",
            Self::MidiCc { .. } => "midi-cc",
            Self::MidiBend { .. } => "midi-bend",
            Self::ControlInput { .. } => "control-input",
            Self::LinkClock { .. } => "link-clock",
            Self::MidiSwitch { .. } => "midi-switch",
            Self::Oscillator { .. } => "oscillator",
            Self::ExtendedOscillator { .. } => "extended-oscillator",
            Self::PulseOscillator { .. } => "pulse-oscillator",
            Self::NoiseGenerator { .. } => "noise",
            Self::Lfo { .. } => "lfo",
            Self::ModulatedGain { .. } => "modulated-gain",
            Self::SlewControl { .. } => "slew-control",
            Self::AttenuverterBias { .. } => "attenuverter-bias",
            Self::SampleHold { .. } => "sample-hold",
            Self::CvMix { .. } => "cv-mix",
            Self::CvCompare => "cv-compare",
            Self::CvRange => "cv-range",
            #[cfg(feature = "pack-fx")]
            Self::StereoWidener { .. } => "stereo-widener",
            Self::MidiInput => "midi-input",
            Self::MidiTranspose { .. } => "midi-transpose",
            Self::VoiceSynth => "voice-synth",
            #[cfg(feature = "pack-sampler")]
            Self::SampleInstrument => "sample-instrument",
            #[cfg(feature = "pack-sampler")]
            Self::SampleRegion => "sample-region",
            #[cfg(feature = "pack-spectral")]
            Self::PhaseVocoder { .. } => "phase-vocoder",
            #[cfg(feature = "pack-spectral")]
            Self::Granulator { .. } => "granulator",
            Self::Custom { spec, .. } if spec.type_id == "manifold/main-voice-bank" => {
                "main-voice-bank"
            }
            #[cfg(feature = "pack-spectral")]
            Self::SineBank { .. } => "sine-bank",
            #[cfg(feature = "pack-fx")]
            Self::Compressor { .. } => "compressor",
            #[cfg(feature = "pack-fx")]
            Self::Limiter { .. } => "limiter",
            #[cfg(feature = "pack-fx")]
            Self::StereoDelay { .. } => "stereo-delay",
            #[cfg(feature = "pack-fx")]
            Self::Phaser { .. } => "phaser",
            #[cfg(feature = "pack-fx")]
            Self::Chorus { .. } => "chorus",
            #[cfg(feature = "pack-fx")]
            Self::Reverb { .. } => "reverb",
            #[cfg(feature = "pack-fx")]
            Self::MultitapDelay { .. } => "multitap-delay",
            #[cfg(feature = "pack-fx")]
            Self::TransientShaper { .. } => "transient-shaper",
            #[cfg(feature = "pack-fx")]
            Self::BitCrusher { .. } => "bit-crusher",
            #[cfg(feature = "pack-spectral")]
            Self::LegacyEq { .. } => "three-band-eq",
            #[cfg(feature = "pack-fx")]
            Self::FormantFilter { .. } => "formant-filter",
            #[cfg(feature = "pack-fx")]
            Self::Resonator { .. } => "resonator",
            #[cfg(feature = "pack-fx")]
            Self::ReverseDelay { .. } => "reverse-delay",
            #[cfg(feature = "pack-fx")]
            Self::Stutter { .. } => "stutter",
            #[cfg(feature = "pack-fx")]
            Self::PitchShifter { .. } => "pitch-shifter",
            #[cfg(feature = "pack-fx")]
            Self::Shimmer { .. } => "shimmer",
            #[cfg(feature = "pack-spectral")]
            Self::SpectrumAnalyzer { .. } => "spectrum-analyzer",
            #[cfg(feature = "pack-spectral")]
            Self::FftSpectrum { .. } => "fft-spectrum",
            Self::EnvelopeFollower { .. } => "envelope-follower",
            Self::EnvelopeControl { .. } => "envelope-control",
            Self::MidiNoteFilter { .. } => "midi-note-filter",
            Self::MidiScaleQuantizer { .. } => "midi-scale-quantizer",
            Self::MidiVelocityMapper { .. } => "midi-velocity-mapper",
            Self::MidiArpeggiator { .. } => "midi-arpeggiator",
            Self::Constant { .. } => "constant",
            Self::LinearBlend { .. } => "linear-blend",
            Self::SlewAudio { .. } => "slew-audio",
            Self::PhraseGain { .. } => "phrase-gain",
            _ => return None,
        })
    }

    /// Decode the versioned graph ABI type in the DSP crate, shared by Wasm and catalog generation.
    pub fn from_abi_code(code: u32, a: f32, b: f32) -> Option<Self> {
        let kind = match code {
            0 => Self::InputRaw,
            1 => Self::InputMonitor { gain: a },
            2 => Self::Constant { value: a },
            3 => Self::Gain { gain: a },
            4 => Self::Sum2 {
                gain_a: a,
                gain_b: b,
            },
            5 => Self::LinearBlend { mix: a },
            6 => Self::Svf,
            7 => Self::Output,
            8 => Self::Crossfader {
                position: a,
                curve: b,
                mix: 1.0,
            },
            9 if a.is_finite() && a.fract() == 0.0 && a >= 1.0 => {
                let inputs = a as usize;
                crate::parameter_catalog::mixer_input_parameter(inputs - 1, true)?;
                let mut gains = crate::io::prepare_planar_buffer(1, inputs).ok()?;
                gains.fill(1.0);
                Self::Mixer { inputs, gains,
                    pans: crate::io::prepare_planar_buffer(1, inputs).ok()?, master: b }
            },
            10 => Self::VoiceSynth,
            11 => Self::Oscillator {
                frequency: a,
                amplitude: b,
                waveform: 0,
            },
            73 => Self::ExtendedOscillator {
                frequency: a,
                amplitude: b,
                waveform: 1,
            },
            70 => Self::PulseOscillator {
                frequency: a,
                amplitude: b,
                width: 0.25,
            },
            12 => Self::AdsrEnvelope,
            13 => Self::NoiseGenerator { level: a, color: b },
            14 => Self::Lfo {
                waveform: 0,
                rate: a,
            },
            15 => Self::ModulatedGain { base: a, depth: b },
            16 => Self::ModulatedSvf { depth_hz: a },
            #[cfg(feature = "pack-fx")]
            17 => Self::Distortion {
                drive: a,
                mix: b,
                output: 0.8,
            },
            #[cfg(feature = "pack-fx")]
            18 => {
                let mut params = stereo_delay::defaults();
                params[0] = a;
                params[1] = b;
                Self::StereoDelay { params }
            }
            #[cfg(feature = "pack-looper")]
            20 => Self::LoopCapture {
                capacity_seconds: a,
                mix: b,
            },
            #[cfg(feature = "pack-looper")]
            66 => Self::RetrospectiveCapture {
                capacity_seconds: a,
            },
            #[cfg(feature = "pack-looper")]
            74 => Self::LoopLayer {
                capacity_seconds: a,
            },
            #[cfg(feature = "pack-looper")]
            75 => Self::PlaybackGate,
            #[cfg(feature = "pack-looper")]
            76 => Self::TransportState,
            #[cfg(feature = "pack-looper")]
            77 => Self::RecordState,
            #[cfg(feature = "pack-looper")]
            78 => Self::RecordModePolicy,
            #[cfg(feature = "pack-looper")]
            79 => Self::MusicalQuantizer,
            #[cfg(feature = "pack-looper")]
            80 => Self::TempoInference,
            #[cfg(feature = "pack-looper")]
            81 => Self::ForwardCommitScheduler,
            82 => Self::ControlValue { value: a },
            #[cfg(feature = "pack-fx")]
            83 => Self::MidSide { mode: a as u32, width: b },
            84 => Self::CvMath { operation: a as u32, constant: b },
            85 => Self::CvCurve { shape: a as u32, amount: b },
            86 => Self::CvSelect { index: a as u32 },
            87 => Self::AudioSwitch { select: a as u32 },
            88 => Self::CvConvert { mode: a as u32 },
            89 => Self::Clock { tempo: a, division: b as u32 },
            90 => Self::Ramp { duration_ms: a, mode: b as u32 },
            91 => Self::EdgeDetector { threshold: a, hold_ms: b },
            92 => Self::SignalAnalysis { params: crate::signal_analysis::DEFAULTS },
            #[cfg(feature = "pack-fx")]
            93 => Self::Comb { max_delay_ms: a, params: crate::comb::DEFAULTS },
            #[cfg(feature = "pack-fx")]
            94 => Self::Allpass { max_delay_ms: a, params: crate::allpass::DEFAULTS },
            #[cfg(feature = "pack-fx")]
            95 => Self::FrequencyShift { params: crate::frequency_shift::DEFAULTS },
            96 => Self::VoiceAllocator { voices: a.max(1.0) as usize },
            97 => Self::CvFeedback,
            #[cfg(feature = "pack-spectral")]
            98 => Self::PartialSet,
            #[cfg(feature = "pack-spectral")]
            99 => Self::PartialShape { params: crate::partial_nodes::SHAPE_DEFAULTS },
            #[cfg(feature = "pack-spectral")]
            100 => Self::PartialDrive { params: crate::partial_nodes::DRIVE_DEFAULTS },
            #[cfg(feature = "pack-spectral")]
            101 => Self::PartialMorph { params: crate::partial_nodes::MORPH_DEFAULTS },
            #[cfg(feature = "pack-spectral")]
            102 => Self::TemporalResynth { params: crate::partial_nodes::TEMPORAL_DEFAULTS },
            103 => Self::Keytrack { params: crate::pitch_nodes::KEYTRACK_DEFAULTS },
            104 => Self::PitchMotion { params: crate::pitch_nodes::MOTION_DEFAULTS },
            105 => Self::MidiCc { params: crate::midi_cv::CC_DEFAULTS },
            106 => Self::MidiBend { params: crate::midi_cv::BEND_DEFAULTS },
            107 => Self::ControlInput { params: crate::remote_control::CONTROL_INPUT_DEFAULTS },
            108 => Self::LinkClock { params: crate::remote_control::LINK_CLOCK_DEFAULTS },
            109 => Self::MidiSwitch { select: a as u32 },
            67 => Self::FixedGain { gain: a },
            #[cfg(feature = "pack-spectral")]
            21 => Self::SpectrumAnalyzer {
                sensitivity: a,
                smoothing: b,
                floor_db: -72.0,
            },
            22 => Self::EnvelopeFollower {
                attack_ms: a,
                release_ms: b,
                sensitivity: 1.0,
                highpass_hz: 80.0,
                mode: 0,
            },
            23 => Self::EnvelopeControl {
                attack_ms: a,
                release_ms: b,
                sensitivity: 1.0,
                highpass_hz: 80.0,
                mode: 0,
            },
            #[cfg(feature = "pack-fx")]
            24 => {
                let mut params = compressor::defaults();
                params[0] = a;
                params[1] = b;
                #[cfg(feature = "pack-fx")]
                Self::Compressor { params }
            }
            #[cfg(feature = "pack-fx")]
            25 => {
                let mut params = limiter::defaults();
                params[0] = a;
                params[1] = b;
                #[cfg(feature = "pack-fx")]
                Self::Limiter { params }
            }
            #[cfg(feature = "pack-sampler")]
            26 => Self::SampleRegion,
            #[cfg(feature = "pack-sampler")]
            27 => Self::SampleInstrument,
            #[cfg(feature = "pack-spectral")]
            28 => Self::FftSpectrum {
                smoothing: a,
                floor_db: b,
            },
            29 => Self::SlewAudio { up: a, down: b },
            30 => Self::SlewControl { up: a, down: b },
            31 => Self::AttenuverterBias { amount: a, bias: b },
            32 => Self::SampleHold {
                mode: a.round().clamp(0.0, 2.0) as u32,
            },
            33 => Self::CvMix {
                levels: [a, b, 0.0, 0.0],
                offset: 0.0,
            },
            68 => Self::CvCompare,
            69 => Self::CvRange,
            #[cfg(feature = "pack-fx")]
            34 => {
                let mut params = phaser::defaults();
                params[0] = a;
                params[1] = b;
                #[cfg(feature = "pack-fx")]
                Self::Phaser { params }
            }
            #[cfg(feature = "pack-fx")]
            35 => {
                let mut params = chorus::defaults();
                params[0] = a;
                params[1] = b;
                #[cfg(feature = "pack-fx")]
                Self::Chorus { params }
            }
            #[cfg(feature = "pack-spectral")]
            36 => Self::Eq8 {
                params: crate::eq8::defaults(),
            },
            #[cfg(feature = "pack-fx")]
            37 => Self::WaveShaper {
                params: crate::waveshaper::DEFAULTS,
            },
            #[cfg(feature = "pack-fx")]
            38 => Self::StereoWidener {
                params: crate::stereo_widener::DEFAULTS,
            },
            #[cfg(feature = "pack-fx")]
            40 => Self::Reverb {
                params: crate::reverb::DEFAULTS,
            },
            #[cfg(feature = "pack-fx")]
            41 => Self::MultitapDelay {
                params: crate::multitap_delay::DEFAULTS,
            },
            42 => Self::RingModulator {
                params: crate::ring_modulator::DEFAULTS,
            },
            71 => Self::AudioFm {
                params: crate::audio_fm::DEFAULTS,
            },
            72 => Self::AudioSync {
                params: crate::audio_sync::DEFAULTS,
            },
            #[cfg(feature = "pack-fx")]
            43 => Self::TransientShaper {
                params: crate::transient_shaper::DEFAULTS,
            },
            #[cfg(feature = "pack-fx")]
            44 => Self::BitCrusher {
                params: crate::bitcrusher::DEFAULTS,
            },
            #[cfg(feature = "pack-spectral")]
            45 => Self::LegacyEq {
                params: crate::three_band_eq::DEFAULTS,
            },
            #[cfg(feature = "pack-fx")]
            46 => Self::FormantFilter {
                params: crate::formant_filter::DEFAULTS,
            },
            #[cfg(feature = "pack-fx")]
            60 => Self::Resonator {
                params: crate::resonator::DEFAULTS,
            },
            #[cfg(feature = "pack-spectral")]
            61 => Self::SineBank {
                params: crate::sine_bank::DEFAULTS,
            },
            #[cfg(feature = "pack-fx")]
            47 => Self::ReverseDelay {
                params: crate::reverse_delay::DEFAULTS,
            },
            #[cfg(feature = "pack-fx")]
            48 => Self::Stutter {
                params: crate::stutter::DEFAULTS,
            },
            #[cfg(feature = "pack-fx")]
            49 => Self::PitchShifter {
                params: crate::pitch_shifter::DEFAULTS,
            },
            #[cfg(feature = "pack-spectral")]
            62 => Self::PhaseVocoder {
                params: crate::phase_vocoder::DEFAULTS,
            },
            63 => Self::PhraseGain {
                amount: a,
                reference: b,
            },
            65 => Self::InputSidechain,
            #[cfg(feature = "pack-fx")]
            50 => Self::Shimmer {
                params: crate::shimmer::DEFAULTS,
            },
            #[cfg(feature = "pack-spectral")]
            51 => Self::Granulator {
                params: crate::granulator::DEFAULTS,
            },
            54 => Self::MidiInput,
            55 => Self::MidiTranspose { semitones: a },
            56 => Self::MidiNoteFilter {
                low: a,
                high: b,
                mode: 0,
            },
            57 => Self::MidiScaleQuantizer {
                root: a,
                scale: b,
                direction: 1.0,
            },
            58 => Self::MidiVelocityMapper {
                amount: a,
                curve: b,
                offset: 0.0,
            },
            59 => Self::MidiArpeggiator { rate: a, mode: b },
            _ => return None,
        };
        Some(kind)
    }
}
