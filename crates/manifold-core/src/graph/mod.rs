//! Editable graph descriptions compile into a fully owned, preallocated execution plan.
//! Routing is explicit: a graph without a route to Output emits silence.

use crate::Filter;
use crate::audio_fm::{self, AudioFm};
use crate::audio_sync::{self, AudioSync};
#[cfg(feature = "pack-fx")]
use crate::bitcrusher::{self, BitCrusher};
#[cfg(feature = "pack-fx")]
use crate::chorus::{self, Chorus};
#[cfg(feature = "pack-fx")]
use crate::compressor::{self, Compressor};
use crate::cv_utilities::{AttenuverterBias, CvMix, SampleHold};
#[cfg(feature = "pack-fx")]
use crate::distortion::Distortion;
use crate::envelope::AdsrEnvelope;
use crate::envelope_follower::EnvelopeFollower;
#[cfg(feature = "pack-spectral")]
use crate::eq8::{self, Eq8};
use crate::events::{EventError, EventKind, TimedEvent};
#[cfg(feature = "pack-spectral")]
use crate::fft_spectrum::FftSpectrum;
#[cfg(feature = "pack-fx")]
use crate::formant_filter::{self, FormantFilter};
#[cfg(feature = "pack-spectral")]
use crate::granulator::{self, Granulator};
use crate::io::{
    CompiledIo, InputBuffers, InputBus, InputChannel, IoError, IoLayout, OutputBuffers, OutputBus,
};
#[cfg(feature = "pack-spectral")]
use crate::three_band_eq as legacy_eq;
#[cfg(feature = "pack-spectral")]
use crate::three_band_eq::LegacyEq;
#[cfg(feature = "pack-spectral")]
use crate::biquad_filter as legacy_filter;
#[cfg(feature = "pack-spectral")]
use crate::biquad_filter::LegacyFilter;
use crate::lfo::Lfo;
#[cfg(feature = "pack-fx")]
use crate::limiter::{self, Limiter};
#[cfg(feature = "pack-fx")]
use crate::allpass::{self, Allpass};
use crate::audio_switch::AudioSwitch;
#[cfg(feature = "pack-fx")]
use crate::comb::{self, Comb};
use crate::control_math::{
    Clock, CvConvert, CvCurve, CvMath, CvSelect, EdgeDetector, Ramp, SELECT_INPUTS,
};
#[cfg(feature = "pack-fx")]
use crate::frequency_shift::{self, FrequencyShift};
#[cfg(feature = "pack-fx")]
use crate::mid_side::MidSide;
use crate::signal_analysis::{self, SignalAnalysis};
#[cfg(feature = "pack-looper")]
use crate::loop_capture::LoopCapture;
#[cfg(feature = "pack-looper")]
use crate::loop_layer::LoopLayerNode;
#[cfg(feature = "pack-looper")]
use crate::looper_control::{
    ForwardCommitSchedulerNode, MusicalQuantizerNode, PlaybackGate, RecordModePolicy, RecordState,
    TempoInference, TransportState,
};
use crate::cv_compare::MainCompare;
use crate::cv_range::MainRangeMapper;
#[cfg(feature = "pack-spectral")]
use crate::voice_bank::{MainTemporalRecipe, MainVoiceBank};
use crate::voice_allocator::VoiceAllocator;
#[cfg(feature = "pack-spectral")]
use crate::partial_nodes::{PartialDrive, PartialMorph, PartialShape, PartialSource, TemporalResynth};
use crate::pitch_nodes::{Keytrack, PitchMotion};
use crate::midi_cv::{MidiCv, MidiCvSource};
use crate::remote_control::{ControlInput, LinkClock};

/// Per-voice control lanes of a voice allocator, repeated per voice.
pub const VOICE_LANE_NAMES: [&str; 4] = ["gate", "note", "pitch", "velocity"];
use crate::midi_arpeggiator::MidiArpeggiator;
use crate::midi_note_filter::MidiNoteFilter;
use crate::midi_scale_quantizer::MidiScaleQuantizer;
use crate::midi_switch::MidiSwitch;
use crate::midi_transpose::{MAX_OUTPUT_EVENTS, MidiTranspose};
use crate::midi_velocity_mapper::MidiVelocityMapper;
#[cfg(feature = "pack-fx")]
use crate::multitap_delay::{self, MultitapDelay};
use crate::noise::NoiseGenerator;
use crate::oscillator::Oscillator;
#[cfg(feature = "pack-spectral")]
use crate::phase_vocoder::{self, PhaseVocoder};
#[cfg(feature = "pack-fx")]
use crate::phaser::Phaser;
use crate::phrase_gain::PhraseGain;
#[cfg(feature = "pack-fx")]
use crate::pitch_shifter::{self, PitchShifter};
#[cfg(feature = "pack-fx")]
use crate::resonator::{self, Resonator};
#[cfg(feature = "pack-fx")]
use crate::reverb::{self, Reverb};
#[cfg(feature = "pack-fx")]
use crate::reverse_delay::{self, ReverseDelay};
use crate::ring_modulator::{self, RingModulator};
#[cfg(feature = "pack-sampler")]
use crate::sample_instrument::SampleInstrument;
#[cfg(feature = "pack-sampler")]
use crate::sample_region::{SampleRegion, ValidatedStereo};
#[cfg(feature = "pack-fx")]
use crate::shimmer::{self, Shimmer};
#[cfg(feature = "pack-spectral")]
use crate::sine_bank::{self, PartialSet, SineBank};
use crate::slew_limiter::SlewLimiter;
#[cfg(feature = "pack-spectral")]
use crate::spectrum_analyzer::SpectrumAnalyzer;
#[cfg(feature = "pack-fx")]
use crate::stereo_delay::StereoDelay;
#[cfg(feature = "pack-fx")]
use crate::stereo_widener::{self, StereoWidener};
#[cfg(feature = "pack-fx")]
use crate::stutter::{self, Stutter};
#[cfg(feature = "pack-spectral")]
use crate::temporal_partials::TemporalFrame;
#[cfg(feature = "pack-fx")]
use crate::transient_shaper::{self, TransientShaper};
use crate::voice::VoiceSynth;
#[cfg(feature = "pack-fx")]
use crate::waveshaper::{self, WaveShaper};
use crate::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeSpec, CustomProcessCtx, MAX_CUSTOM_PORTS, NodeRegistry,
};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

pub use manifold_node::{GraphError, NodeId, SignalKind};
pub const MIDI_TRACE_CAPACITY: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MidiTraceEntry {
    pub sequence: u32,
    pub node: NodeId,
    pub offset: usize,
    pub kind: EventKind,
    pub emitted: bool,
}

#[derive(Clone, Debug)]
pub enum NodeKind {
    MidiInput,
    MidiArpeggiator {
        rate: f32,
        mode: f32,
    },
    MidiTranspose {
        semitones: f32,
    },
    MidiNoteFilter {
        low: f32,
        high: f32,
        mode: u32,
    },
    MidiScaleQuantizer {
        root: f32,
        scale: f32,
        direction: f32,
    },
    MidiVelocityMapper {
        amount: f32,
        curve: f32,
        offset: f32,
    },
    InputRaw,
    InputSidechain,
    InputMonitor {
        gain: f32,
    },
    Constant {
        value: f32,
    },
    Gain {
        gain: f32,
    },
    FixedGain {
        gain: f32,
    },
    Sum2 {
        gain_a: f32,
        gain_b: f32,
    },
    LinearBlend {
        mix: f32,
    },
    Crossfader {
        position: f32,
        curve: f32,
        mix: f32,
    },
    Mixer {
        inputs: usize,
        gains: Vec<f32>,
        pans: Vec<f32>,
        master: f32,
    },
    Svf,
    ModulatedSvf {
        depth_hz: f32,
    },
    SlewAudio {
        up: f32,
        down: f32,
    },
    SlewControl {
        up: f32,
        down: f32,
    },
    AttenuverterBias {
        amount: f32,
        bias: f32,
    },
    SampleHold {
        mode: u32,
    },
    CvMix {
        levels: [f32; 4],
        offset: f32,
    },
    CvCompare,
    CvRange,
    #[cfg(feature = "pack-looper")]
    LoopLayer {
        capacity_seconds: f32,
    },
    #[cfg(feature = "pack-looper")]
    PlaybackGate,
    #[cfg(feature = "pack-looper")]
    TransportState,
    #[cfg(feature = "pack-looper")]
    RecordState,
    #[cfg(feature = "pack-looper")]
    RecordModePolicy,
    #[cfg(feature = "pack-looper")]
    MusicalQuantizer,
    #[cfg(feature = "pack-looper")]
    TempoInference,
    #[cfg(feature = "pack-looper")]
    ForwardCommitScheduler,
    ControlValue {
        value: f32,
    },
    #[cfg(feature = "pack-fx")]
    MidSide {
        mode: u32,
        width: f32,
    },
    CvMath {
        operation: u32,
        constant: f32,
    },
    CvCurve {
        shape: u32,
        amount: f32,
    },
    CvSelect {
        index: u32,
    },
    AudioSwitch {
        select: u32,
    },
    MidiSwitch {
        select: u32,
    },
    CvConvert {
        mode: u32,
    },
    Clock {
        tempo: f32,
        division: u32,
    },
    Ramp {
        duration_ms: f32,
        mode: u32,
    },
    EdgeDetector {
        threshold: f32,
        hold_ms: f32,
    },
    SignalAnalysis {
        params: [f32; signal_analysis::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    Comb {
        max_delay_ms: f32,
        params: [f32; comb::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    Allpass {
        max_delay_ms: f32,
        params: [f32; allpass::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    FrequencyShift {
        params: [f32; frequency_shift::PARAM_COUNT],
    },
    /// Polyphonic note ownership: MIDI in, per-voice gate/note/pitch/velocity
    /// control lanes out, optional per-voice level feedback in.
    VoiceAllocator {
        voices: usize,
    },
    /// One-block control delay that is exempt from ordering: the only legal
    /// way to feed a value back upstream (envelope levels into an allocator).
    CvFeedback,
    /// An authored partial set (target 0) as a `partials` source.
    #[cfg(feature = "pack-spectral")]
    PartialSet,
    /// Spectral stretch/tilt and optional ratio normalisation of a partial set.
    #[cfg(feature = "pack-spectral")]
    PartialShape { params: [f32; 3] },
    /// Re-weight a partial set's first eight partials by a waveform's harmonic series.
    #[cfg(feature = "pack-spectral")]
    PartialDrive { params: [f32; 2] },
    /// Main's morph between two partial sets: position, depth, curve.
    #[cfg(feature = "pack-spectral")]
    PartialMorph { params: [f32; 3] },
    /// A table of partial frames (targets 0..N) swept by a position input.
    #[cfg(feature = "pack-spectral")]
    TemporalResynth { params: [f32; 3] },
    /// Main's keytrack: voice frequency in, wave frequency / sample ratio / semitones out.
    Keytrack { params: [f32; 3] },
    /// Main's FM/Sync control-block motion with its voice inputs on ports.
    PitchMotion { params: [f32; 6] },
    /// One MIDI controller number as a smoothed 0–1 control signal.
    MidiCc { params: [f32; 3] },
    /// The pitch wheel as a smoothed −1–1 control signal.
    MidiBend { params: [f32; 2] },
    /// A host-fed control value: OSC/network messages at the node's path,
    /// scripts, or the parameter by hand. Smoothed.
    ControlInput { params: [f32; 2] },
    /// The host's Ableton Link session as phase, beat and bar ticks, gate,
    /// tempo and play state, run at audio rate between snapshots.
    LinkClock { params: [f32; 1] },
    #[cfg(feature = "pack-fx")]
    Distortion {
        drive: f32,
        mix: f32,
        output: f32,
    },
    #[cfg(feature = "pack-fx")]
    Compressor {
        params: [f32; compressor::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    Limiter {
        params: [f32; limiter::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    StereoDelay {
        params: [f32; 16],
    },
    #[cfg(feature = "pack-fx")]
    Phaser {
        params: [f32; 5],
    },
    #[cfg(feature = "pack-fx")]
    Chorus {
        params: [f32; chorus::PARAM_COUNT],
    },
    #[cfg(feature = "pack-spectral")]
    Eq8 {
        params: [f32; eq8::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    WaveShaper {
        params: [f32; waveshaper::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    StereoWidener {
        params: [f32; stereo_widener::PARAM_COUNT],
    },
    #[cfg(feature = "pack-spectral")]
    LegacyFilter {
        params: [f32; legacy_filter::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    Reverb {
        params: [f32; reverb::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    MultitapDelay {
        params: [f32; multitap_delay::PARAM_COUNT],
    },
    RingModulator {
        params: [f32; ring_modulator::PARAM_COUNT],
    },
    AudioFm {
        params: [f32; audio_fm::PARAM_COUNT],
    },
    AudioSync {
        params: [f32; audio_sync::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    TransientShaper {
        params: [f32; transient_shaper::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    BitCrusher {
        params: [f32; bitcrusher::PARAM_COUNT],
    },
    #[cfg(feature = "pack-spectral")]
    LegacyEq {
        params: [f32; legacy_eq::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    FormantFilter {
        params: [f32; formant_filter::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    Resonator {
        params: [f32; resonator::PARAM_COUNT],
    },
    #[cfg(feature = "pack-spectral")]
    SineBank {
        params: [f32; sine_bank::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    ReverseDelay {
        params: [f32; reverse_delay::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    Stutter {
        params: [f32; stutter::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    PitchShifter {
        params: [f32; pitch_shifter::PARAM_COUNT],
    },
    #[cfg(feature = "pack-spectral")]
    PhaseVocoder {
        params: [f32; phase_vocoder::PARAM_COUNT],
    },
    #[cfg(feature = "pack-fx")]
    Shimmer {
        params: [f32; shimmer::PARAM_COUNT],
    },
    #[cfg(feature = "pack-spectral")]
    Granulator {
        params: [f32; granulator::PARAM_COUNT],
    },
    #[cfg(feature = "pack-looper")]
    LoopCapture {
        capacity_seconds: f32,
        mix: f32,
    },
    #[cfg(feature = "pack-looper")]
    RetrospectiveCapture {
        capacity_seconds: f32,
    },
    #[cfg(feature = "pack-sampler")]
    SampleRegion,
    #[cfg(feature = "pack-sampler")]
    SampleInstrument,
    #[cfg(feature = "pack-spectral")]
    MainVoiceBank {
        fft_order: u32,
    },
    #[cfg(feature = "pack-spectral")]
    SpectrumAnalyzer {
        sensitivity: f32,
        smoothing: f32,
        floor_db: f32,
    },
    #[cfg(feature = "pack-spectral")]
    FftSpectrum {
        smoothing: f32,
        floor_db: f32,
    },
    EnvelopeFollower {
        attack_ms: f32,
        release_ms: f32,
        sensitivity: f32,
        highpass_hz: f32,
        mode: u32,
    },
    EnvelopeControl {
        attack_ms: f32,
        release_ms: f32,
        sensitivity: f32,
        highpass_hz: f32,
        mode: u32,
    },
    VoiceSynth,
    Oscillator {
        frequency: f32,
        amplitude: f32,
        waveform: u32,
    },
    ExtendedOscillator {
        frequency: f32,
        amplitude: f32,
        waveform: u32,
    },
    PulseOscillator {
        frequency: f32,
        amplitude: f32,
        width: f32,
    },
    AdsrEnvelope,
    NoiseGenerator {
        level: f32,
        color: f32,
    },
    Lfo {
        waveform: u32,
        rate: f32,
    },
    ModulatedGain {
        base: f32,
        depth: f32,
    },
    PhraseGain {
        amount: f32,
        reference: f32,
    },
    Custom {
        spec: Arc<CustomNodeSpec>,
        config: CustomNodeConfig,
    },
    Output,
}

impl NodeKind {
    pub fn input_port_count(&self) -> usize {
        self.input_count()
    }

    pub fn input_port_signal(&self, port: usize) -> Option<SignalKind> {
        (port < self.input_count()).then(|| self.input_signal(port))
    }

    pub fn input_port_name(&self, port: usize) -> Option<String> {
        let signal = self.input_port_signal(port)?;
        if let Some(id) = self.parameter_port(port) {
            return Some(format!("parameter:{id}"));
        }
        let name = match self {
            Self::Output => "in",
            Self::Sum2 { .. } | Self::LinearBlend { .. } | Self::Crossfader { .. } => {
                return Some(if port == 0 { "a" } else { "b" }.into());
            }
            Self::ModulatedGain { .. } | Self::ModulatedSvf { .. } | Self::PhraseGain { .. } => {
                if port == 1 {
                    "cv"
                } else {
                    "audio"
                }
            }
            Self::SampleHold { .. } => {
                if port == 0 {
                    "cv"
                } else {
                    "trigger"
                }
            }
            Self::SlewControl { .. }
            | Self::AttenuverterBias { .. }
            | Self::CvCompare
            | Self::CvRange => "cv",
            #[cfg(feature = "pack-looper")]
            Self::LoopLayer { .. } => ["audio", "commit", "play", "stop", "clear"][port],
            #[cfg(feature = "pack-looper")]
            Self::PlaybackGate => ["audio", "playing"][port],
            #[cfg(feature = "pack-looper")]
            Self::TransportState => ["play", "pause", "stop"][port],
            #[cfg(feature = "pack-looper")]
            Self::RecordState => ["record", "stop"][port],
            #[cfg(feature = "pack-looper")]
            Self::MusicalQuantizer => ["frames", "tempo"][port],
            #[cfg(feature = "pack-looper")]
            Self::TempoInference => "take",
            #[cfg(feature = "pack-looper")]
            Self::ForwardCommitScheduler => ["arm", "clear", "tempo"][port],
            Self::CvMath { .. } => ["a", "b"][port],
            Self::CvSelect { .. } => {
                return Some(if port < SELECT_INPUTS {
                    format!("in-{}", port + 1)
                } else {
                    "select".into()
                });
            }
            Self::AudioSwitch { .. } => ["in-1", "in-2", "select"][port],
            Self::MidiSwitch { .. } => ["in-1", "in-2"][port],
            Self::Clock { .. } => ["reset", "tempo"][port],
            Self::Ramp { .. } => "trigger",
            Self::CvCurve { .. } | Self::CvConvert { .. } | Self::EdgeDetector { .. } | Self::CvFeedback => "cv",
            Self::RingModulator { .. } => {
                if port == 0 {
                    "carrier"
                } else {
                    "modulator"
                }
            }
            Self::AudioFm { .. } | Self::AudioSync { .. } => {
                if port == 0 {
                    "carrier"
                } else {
                    "modulator"
                }
            }
            #[cfg(feature = "pack-fx")]
            Self::BitCrusher { .. } => {
                if port == 0 {
                    "audio"
                } else {
                    "sidechain"
                }
            }
            Self::Oscillator { .. }
            | Self::ExtendedOscillator { .. }
            | Self::PulseOscillator { .. } => "sync",
            #[cfg(feature = "pack-spectral")]
            Self::SineBank { .. } => if port == 0 { "sync" } else { "partials" },
            #[cfg(feature = "pack-spectral")]
            Self::PartialShape { .. } | Self::PartialDrive { .. } => "partials",
            #[cfg(feature = "pack-spectral")]
            Self::PartialMorph { .. } => if port == 0 { "a" } else { "b" },
            #[cfg(feature = "pack-spectral")]
            Self::TemporalResynth { .. } => "position",
            Self::Keytrack { .. } => "pitch",
            Self::PitchMotion { .. } => ["frequency", "speed", "position", "gate"][port],
            #[cfg(feature = "pack-sampler")]
            Self::SampleRegion => if port == 0 { "midi" } else { "trigger" },
            Self::Mixer { .. } | Self::CvMix { .. } => return Some(format!("in-{}", port + 1)),
            Self::VoiceAllocator { .. } => {
                return Some(if port == 0 { "midi".into() } else { format!("level-{port}") });
            }
            Self::Custom { spec, .. } => {
                return spec.inputs.get(port).map(|p| p.name.clone());
            }
            _ => signal.name(),
        };
        Some(name.into())
    }

    pub fn output_port_name(&self, port: usize) -> Option<&'static str> {
        self.output_port_signal(port)?;
        match self {
            Self::Lfo { .. } => Some(["out", "inv", "uni"][port]),
            Self::AdsrEnvelope => Some(["out", "level"][port]),
            Self::VoiceAllocator { .. } => {
                // Owned static names for the lane outputs are produced by
                // voice_lane_name; this table only serves fixed kinds.
                return Some(VOICE_LANE_NAMES[port % 4]);
            }
            Self::CvCompare => Some(["gate", "trig"][port]),
            #[cfg(feature = "pack-looper")]
            Self::LoopLayer { .. } => Some(["out", "position", "bars", "playing"][port]),
            #[cfg(feature = "pack-sampler")]
            Self::SampleRegion => Some(["out", "position", "playing"][port]),
            Self::Keytrack { .. } => Some(["frequency", "ratio", "semitones"][port]),
            Self::PitchMotion { .. } => Some(["frequency", "speed", "sync", "retrigger", "play"][port]),
            #[cfg(feature = "pack-looper")]
            Self::TransportState => Some(["playing", "state", "reset"][port]),
            #[cfg(feature = "pack-looper")]
            Self::RecordState => Some(["recording", "recorded", "take"][port]),
            #[cfg(feature = "pack-looper")]
            Self::RecordModePolicy => Some(["tempo", "retrospective", "forward"][port]),
            #[cfg(feature = "pack-looper")]
            Self::MusicalQuantizer => Some(["frames", "bars"][port]),
            #[cfg(feature = "pack-looper")]
            Self::TempoInference => Some(["tempo", "bars"][port]),
            #[cfg(feature = "pack-looper")]
            Self::ForwardCommitScheduler => Some(["armed", "fire", "progress"][port]),
            Self::Clock { .. } => Some(["phase", "tick", "gate"][port]),
            Self::LinkClock { .. } => Some(["phase", "beat", "bar", "gate", "tempo", "playing"][port]),
            Self::Ramp { .. } => Some(["out", "done"][port]),
            Self::EdgeDetector { .. } => Some(["rise", "fall", "state"][port]),
            Self::SignalAnalysis { .. } => Some(["rms", "peak", "pitch", "clarity"][port]),
            _ => Some("out"),
        }
    }

    /// Owned output port label; returns exact custom port names for [`NodeKind::Custom`].
    pub fn output_port_label(&self, port: usize) -> Option<String> {
        if let Self::Custom { spec, .. } = self {
            return spec.outputs.get(port).map(|p| p.name.clone());
        }
        self.output_port_name(port).map(str::to_string)
    }

    /// Signal inputs followed by one block-rate control port per catalogued
    /// parameter: any control output can drive any parameter.
    fn input_count(&self) -> usize {
        self.signal_input_count() + self.parameter_port_count()
    }

    /// Parameter identities exposed as ports, in catalog order. The mixer's
    /// per-input gains and pans follow its configured port count.
    pub fn parameter_port_ids(&self) -> Vec<u32> {
        if let Self::Custom { spec, .. } = self {
            return spec.parameters.iter().map(|p| p.id).collect();
        }
        if let Self::Mixer { inputs, .. } = self {
            let mut ids = vec![0];
            for pan in [false, true] {
                ids.extend((0..*inputs).filter_map(|index| {
                    crate::parameter_catalog::mixer_input_parameter(index, pan)
                }));
            }
            return ids;
        }
        if matches!(self, Self::InputMonitor { .. }) {
            return Vec::new();
        }
        self.workspace_type_id()
            .map(|id| {
                crate::parameter_catalog::workspace_parameters(id)
                    .iter()
                    .map(|spec| spec.id)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn parameter_port_count(&self) -> usize {
        self.parameter_port_ids().len()
    }

    /// The parameter a port modulates, when the port is a parameter port.
    pub fn parameter_port(&self, port: usize) -> Option<u32> {
        port.checked_sub(self.signal_input_count())
            .and_then(|index| self.parameter_port_ids().get(index).copied())
    }

    fn signal_input_count(&self) -> usize {
        match self {
            Self::InputRaw
            | Self::InputSidechain
            | Self::InputMonitor { .. }
            | Self::Constant { .. }
            | Self::ControlInput { .. }
            | Self::LinkClock { .. }
            | Self::MidiInput => 0,
            Self::NoiseGenerator { .. } | Self::Lfo { .. } => 0,
            Self::Sum2 { .. }
            | Self::LinearBlend { .. }
            | Self::Crossfader { .. }
            | Self::ModulatedGain { .. }
            | Self::PhraseGain { .. }
            | Self::ModulatedSvf { .. }
            | Self::SampleHold { .. }
            | Self::RingModulator { .. }
            | Self::AudioFm { .. }
            | Self::AudioSync { .. } => 2,
            #[cfg(feature = "pack-fx")]
            Self::BitCrusher { .. } => 2,
            Self::CvMix { .. } => 4,
            Self::CvSelect { .. } => SELECT_INPUTS + 1,
            Self::AudioSwitch { .. } => 3,
            Self::MidiSwitch { .. } => 2,
            Self::CvMath { .. } | Self::Clock { .. } => 2,
            Self::CvCurve { .. }
            | Self::CvConvert { .. }
            | Self::Ramp { .. }
            | Self::EdgeDetector { .. }
            | Self::SignalAnalysis { .. } => 1,
            #[cfg(feature = "pack-fx")]
            Self::MidSide { .. }
            | Self::Comb { .. }
            | Self::Allpass { .. }
            | Self::FrequencyShift { .. } => 1,
            Self::ControlValue { .. } => 0,
            #[cfg(feature = "pack-looper")]
            Self::RecordModePolicy => 0,
            #[cfg(feature = "pack-spectral")]
            Self::PartialSet => 0,
            #[cfg(feature = "pack-spectral")]
            Self::PartialShape { .. } | Self::PartialDrive { .. } | Self::TemporalResynth { .. } => 1,
            #[cfg(feature = "pack-spectral")]
            Self::PartialMorph { .. } | Self::SineBank { .. } => 2,
            #[cfg(feature = "pack-sampler")]
            Self::SampleRegion => 2,
            Self::Keytrack { .. } => 1,
            Self::PitchMotion { .. } => 4,
            #[cfg(feature = "pack-looper")]
            Self::TempoInference => 1,
            #[cfg(feature = "pack-looper")]
            Self::PlaybackGate | Self::RecordState | Self::MusicalQuantizer => 2,
            #[cfg(feature = "pack-looper")]
            Self::TransportState | Self::ForwardCommitScheduler => 3,
            #[cfg(feature = "pack-looper")]
            Self::LoopLayer { .. } => 5,
            Self::Mixer { inputs, .. } => *inputs,
            Self::VoiceAllocator { voices } => 1 + *voices,
            Self::CvFeedback => 1,
            Self::Custom { spec, .. } => spec.inputs.len(),
            Self::Gain { .. }
            | Self::FixedGain { .. }
            | Self::MidiTranspose { .. }
            | Self::MidiNoteFilter { .. }
            | Self::MidiArpeggiator { .. }
            | Self::MidiScaleQuantizer { .. }
            | Self::MidiVelocityMapper { .. }
            | Self::MidiCc { .. }
            | Self::MidiBend { .. }
            | Self::VoiceSynth
            | Self::Oscillator { .. }
            | Self::ExtendedOscillator { .. }
            | Self::PulseOscillator { .. }
            | Self::Svf
            | Self::SlewAudio { .. }
            | Self::SlewControl { .. }
            | Self::AttenuverterBias { .. }
            | Self::CvCompare
            | Self::CvRange
            | Self::AdsrEnvelope
            | Self::EnvelopeFollower { .. }
            | Self::EnvelopeControl { .. }
            | Self::Output => 1,
            #[cfg(feature = "pack-sampler")]
            Self::SampleInstrument => 1,
            #[cfg(feature = "pack-looper")]
            Self::LoopCapture { .. } | Self::RetrospectiveCapture { .. } => 1,
            #[cfg(feature = "pack-spectral")]
            Self::LegacyEq { .. }
            | Self::Granulator { .. }
            | Self::Eq8 { .. }
            | Self::LegacyFilter { .. }
            | Self::PhaseVocoder { .. }
            | Self::MainVoiceBank { .. }
            | Self::SpectrumAnalyzer { .. }
            | Self::FftSpectrum { .. } => 1,
            #[cfg(feature = "pack-fx")]
            Self::FormantFilter { .. }
            | Self::Resonator { .. }
            | Self::ReverseDelay { .. }
            | Self::Stutter { .. }
            | Self::PitchShifter { .. }
            | Self::Shimmer { .. }
            | Self::Distortion { .. }
            | Self::Compressor { .. }
            | Self::Limiter { .. }
            | Self::StereoDelay { .. }
            | Self::Phaser { .. }
            | Self::Chorus { .. }
            | Self::WaveShaper { .. }
            | Self::StereoWidener { .. }
            | Self::Reverb { .. }
            | Self::MultitapDelay { .. }
            | Self::TransientShaper { .. } => 1,
        }
    }

    pub fn output_port_count(&self) -> usize {
        match self {
            Self::Output => 0,
            Self::Lfo { .. } => 3, // OUT, INV, UNI
            Self::AdsrEnvelope => 2, // audio out, envelope level
            Self::VoiceAllocator { voices } => 4 * *voices,
            Self::CvCompare => 2,
            #[cfg(feature = "pack-looper")]
            Self::MusicalQuantizer | Self::TempoInference => 2,
            #[cfg(feature = "pack-looper")]
            Self::TransportState
            | Self::RecordState
            | Self::RecordModePolicy
            | Self::ForwardCommitScheduler => 3,
            #[cfg(feature = "pack-looper")]
            Self::LoopLayer { .. } => 4,
            #[cfg(feature = "pack-sampler")]
            Self::SampleRegion => 3, // audio, playhead position, playing gate
            Self::Keytrack { .. } => 3,
            Self::PitchMotion { .. } => 5,
            Self::LinkClock { .. } => 6,
            Self::Ramp { .. } => 2,
            Self::Clock { .. } | Self::EdgeDetector { .. } => 3,
            Self::SignalAnalysis { .. } => 4,
            Self::Custom { spec, .. } => spec.outputs.len(),
            _ => 1,
        }
    }

    pub fn output_port_signal(&self, port: usize) -> Option<SignalKind> {
        if let Self::Custom { spec, .. } = self {
            return spec.outputs.get(port).map(|p| p.signal);
        }
        if port >= self.output_port_count() {
            return None;
        }
        #[cfg(feature = "pack-spectral")]
        if matches!(
            self,
            Self::PartialSet
                | Self::PartialShape { .. }
                | Self::PartialDrive { .. }
                | Self::PartialMorph { .. }
                | Self::TemporalResynth { .. }
        ) {
            return Some(SignalKind::Partials);
        }
        if matches!(
            self,
            Self::MidiInput
                | Self::MidiTranspose { .. }
                | Self::MidiNoteFilter { .. }
                | Self::MidiArpeggiator { .. }
                | Self::MidiScaleQuantizer { .. }
                | Self::MidiVelocityMapper { .. }
                | Self::MidiSwitch { .. }
        ) {
            return Some(SignalKind::Midi);
        }
        if matches!(
            self,
            Self::Lfo { .. }
                | Self::EnvelopeControl { .. }
                | Self::SlewControl { .. }
                | Self::AttenuverterBias { .. }
                | Self::SampleHold { .. }
                | Self::CvMix { .. }
                | Self::CvCompare
                | Self::CvRange
                | Self::ControlValue { .. }
                | Self::CvMath { .. }
                | Self::CvCurve { .. }
                | Self::CvSelect { .. }
                | Self::CvConvert { .. }
                | Self::Clock { .. }
                | Self::Ramp { .. }
                | Self::EdgeDetector { .. }
                | Self::SignalAnalysis { .. }
                | Self::VoiceAllocator { .. }
                | Self::CvFeedback
                | Self::Keytrack { .. }
                | Self::PitchMotion { .. }
                | Self::MidiCc { .. }
                | Self::MidiBend { .. }
                | Self::ControlInput { .. }
                | Self::LinkClock { .. }
        ) || matches!(self, Self::AdsrEnvelope) && port == 1
        {
            return Some(SignalKind::Control);
        }
        #[cfg(feature = "pack-looper")]
        if matches!(
            self,
            Self::TransportState
                | Self::RecordState
                | Self::RecordModePolicy
                | Self::MusicalQuantizer
                | Self::TempoInference
                | Self::ForwardCommitScheduler
        ) || matches!(self, Self::LoopLayer { .. }) && port >= 1
        {
            return Some(SignalKind::Control);
        }
        #[cfg(feature = "pack-sampler")]
        if matches!(self, Self::SampleRegion) && port >= 1 {
            return Some(SignalKind::Control);
        }
        Some(SignalKind::Audio)
    }

    fn input_signal(&self, port: usize) -> SignalKind {
        if port >= self.signal_input_count() {
            return SignalKind::Control;
        }
        if let Self::Custom { spec, .. } = self {
            return spec.inputs[port].signal;
        }
        if matches!(self, Self::MidiSwitch { .. }) && port < 2 {
            return SignalKind::Midi;
        }
        if matches!(
            self,
            Self::MidiTranspose { .. }
                | Self::MidiNoteFilter { .. }
                | Self::MidiArpeggiator { .. }
                | Self::MidiScaleQuantizer { .. }
                | Self::MidiVelocityMapper { .. }
                | Self::MidiSwitch { .. }
                | Self::MidiCc { .. }
                | Self::MidiBend { .. }
                | Self::VoiceSynth
                | Self::VoiceAllocator { .. }
        ) && port == 0
        {
            return SignalKind::Midi;
        }
        #[cfg(feature = "pack-sampler")]
        if matches!(self, Self::SampleRegion | Self::SampleInstrument) && port == 0 {
            return SignalKind::Midi;
        }
        #[cfg(feature = "pack-spectral")]
        if matches!(self, Self::MainVoiceBank { .. }) && port == 0 {
            return SignalKind::Midi;
        }
        if matches!(
            self,
            Self::VoiceAllocator { .. }
                | Self::CvFeedback
                | Self::Keytrack { .. }
                | Self::PitchMotion { .. }
        ) {
            return SignalKind::Control;
        }
        #[cfg(feature = "pack-sampler")]
        if matches!(self, Self::SampleRegion) && port == 1 {
            return SignalKind::Control;
        }
        #[cfg(feature = "pack-spectral")]
        if matches!(self, Self::TemporalResynth { .. }) {
            return SignalKind::Control;
        }
        #[cfg(feature = "pack-spectral")]
        if matches!(self, Self::PartialShape { .. } | Self::PartialDrive { .. } | Self::PartialMorph { .. })
            || matches!(self, Self::SineBank { .. }) && port == 1
        {
            return SignalKind::Partials;
        }
        #[cfg(feature = "pack-looper")]
        if matches!(
            self,
            Self::TransportState
                | Self::RecordState
                | Self::MusicalQuantizer
                | Self::TempoInference
                | Self::ForwardCommitScheduler
        ) || matches!(self, Self::PlaybackGate) && port == 1
            || matches!(self, Self::LoopLayer { .. }) && port >= 1
        {
            return SignalKind::Control;
        }
        if matches!(
            self,
            Self::SlewControl { .. }
                | Self::AttenuverterBias { .. }
                | Self::SampleHold { .. }
                | Self::CvMix { .. }
                | Self::CvCompare
                | Self::CvRange
                | Self::CvMath { .. }
                | Self::CvCurve { .. }
                | Self::CvSelect { .. }
                | Self::CvConvert { .. }
                | Self::Clock { .. }
                | Self::Ramp { .. }
                | Self::EdgeDetector { .. }
        ) || matches!(
            self,
            Self::ModulatedGain { .. }
                | Self::ModulatedSvf { .. }
                | Self::PhraseGain { .. }
        ) && port == 1
            || matches!(self, Self::AudioSwitch { .. }) && port == 2
        {
            SignalKind::Control
        } else {
            SignalKind::Audio
        }
    }

    fn valid(&self) -> bool {
        match self {
            Self::MidiTranspose { semitones } => semitones.is_finite(),
            Self::MidiArpeggiator { rate, mode } => rate.is_finite() && mode.is_finite(),
            Self::MidiNoteFilter { low, high, mode } => {
                low.is_finite() && high.is_finite() && *mode <= 1
            }
            Self::MidiScaleQuantizer {
                root,
                scale,
                direction,
            } => root.is_finite() && scale.is_finite() && direction.is_finite(),
            Self::MidiVelocityMapper {
                amount,
                curve,
                offset,
            } => amount.is_finite() && curve.is_finite() && offset.is_finite(),
            Self::InputMonitor { gain } | Self::Gain { gain } => gain.is_finite(),
            Self::FixedGain { gain } => gain.is_finite() && (0.0..=4.0).contains(gain),
            Self::Constant { value } => value.is_finite(),
            Self::Sum2 { gain_a, gain_b } => gain_a.is_finite() && gain_b.is_finite(),
            Self::LinearBlend { mix } => mix.is_finite(),
            Self::Crossfader {
                position,
                curve,
                mix,
            } => position.is_finite() && curve.is_finite() && mix.is_finite(),
            Self::Mixer {
                inputs,
                gains,
                pans,
                master,
            } => {
                (*inputs > 0 && crate::parameter_catalog::mixer_input_parameter(*inputs - 1, true).is_some())
                    && gains.len() == *inputs
                    && pans.len() == *inputs
                    && master.is_finite()
                    && gains.iter().all(|value| value.is_finite())
                    && pans.iter().all(|value| value.is_finite())
            }
            Self::Oscillator {
                frequency,
                amplitude,
                waveform,
            } => frequency.is_finite() && amplitude.is_finite() && *waveform <= 4,
            Self::ExtendedOscillator {
                frequency,
                amplitude,
                waveform,
            } => frequency.is_finite() && amplitude.is_finite() && *waveform <= 7,
            Self::PulseOscillator {
                frequency,
                amplitude,
                width,
            } => {
                frequency.is_finite()
                    && amplitude.is_finite()
                    && width.is_finite()
                    && (0.01..=0.99).contains(width)
            }
            #[cfg(feature = "pack-spectral")]
            Self::MainVoiceBank { fft_order } => (9..=12).contains(fft_order),
            Self::NoiseGenerator { level, color } => level.is_finite() && color.is_finite(),
            Self::Lfo { waveform, rate } => *waveform <= 2 && rate.is_finite(),
            Self::ModulatedGain { base, depth } => base.is_finite() && depth.is_finite(),
            Self::PhraseGain { amount, reference } => amount.is_finite() && reference.is_finite(),
            Self::ModulatedSvf { depth_hz } => depth_hz.is_finite(),
            Self::SlewAudio { up, down } | Self::SlewControl { up, down } => {
                up.is_finite() && down.is_finite()
            }
            Self::AttenuverterBias { amount, bias } => amount.is_finite() && bias.is_finite(),
            Self::SampleHold { mode } => *mode <= 2,
            Self::CvMix { levels, offset } => {
                levels.iter().all(|value| value.is_finite()) && offset.is_finite()
            }
            Self::CvCompare | Self::CvRange => true,
            #[cfg(feature = "pack-looper")]
            Self::LoopLayer { capacity_seconds } => {
                capacity_seconds.is_finite() && *capacity_seconds > 0.0
            }
            #[cfg(feature = "pack-looper")]
            Self::PlaybackGate
            | Self::TransportState
            | Self::RecordState
            | Self::RecordModePolicy
            | Self::MusicalQuantizer
            | Self::TempoInference
            | Self::ForwardCommitScheduler => true,
            Self::ControlValue { value } => value.is_finite(),
            #[cfg(feature = "pack-fx")]
            Self::MidSide { mode, width } => *mode <= 1 && width.is_finite(),
            Self::CvMath { operation, constant } => {
                *operation < crate::control_math::MATH_OPERATIONS && constant.is_finite()
            }
            Self::CvCurve { shape, amount } => {
                *shape < crate::control_math::CURVE_SHAPES && amount.is_finite()
            }
            Self::CvSelect { index } => (*index as usize) < SELECT_INPUTS,
            Self::AudioSwitch { select } => *select <= 1,
            Self::MidiSwitch { select } => *select <= 1,
            Self::CvConvert { mode } => *mode < crate::control_math::CONVERT_MODES,
            Self::Clock { tempo, division } => {
                tempo.is_finite() && (*division as usize) < crate::control_math::CLOCK_DIVISIONS.len()
            }
            Self::Ramp { duration_ms, mode } => {
                duration_ms.is_finite() && *mode < crate::control_math::RAMP_MODES
            }
            Self::EdgeDetector { threshold, hold_ms } => {
                threshold.is_finite() && hold_ms.is_finite()
            }
            Self::SignalAnalysis { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::Comb {
                max_delay_ms,
                params,
            } => {
                max_delay_ms.is_finite()
                    && *max_delay_ms > 0.0
                    && params.iter().all(|value| value.is_finite())
            }
            #[cfg(feature = "pack-fx")]
            Self::Allpass {
                max_delay_ms,
                params,
            } => {
                max_delay_ms.is_finite()
                    && *max_delay_ms > 0.0
                    && params.iter().all(|value| value.is_finite())
            }
            #[cfg(feature = "pack-fx")]
            Self::FrequencyShift { params } => params.iter().all(|value| value.is_finite()),
            Self::VoiceAllocator { voices } => *voices >= 1,
            Self::CvFeedback => true,
            #[cfg(feature = "pack-spectral")]
            Self::PartialSet => true,
            #[cfg(feature = "pack-spectral")]
            Self::PartialShape { params } | Self::PartialMorph { params } | Self::TemporalResynth { params } => {
                params.iter().all(|value| value.is_finite())
            }
            #[cfg(feature = "pack-spectral")]
            Self::PartialDrive { params } => params.iter().all(|value| value.is_finite()),
            Self::Keytrack { params } => params.iter().all(|value| value.is_finite()),
            Self::PitchMotion { params } => params.iter().all(|value| value.is_finite()),
            Self::MidiCc { params } => params.iter().all(|value| value.is_finite()),
            Self::MidiBend { params } => params.iter().all(|value| value.is_finite()),
            Self::ControlInput { params } => params.iter().all(|value| value.is_finite()),
            Self::LinkClock { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::Distortion { drive, mix, output } => {
                drive.is_finite() && mix.is_finite() && output.is_finite()
            }
            #[cfg(feature = "pack-fx")]
            Self::Compressor { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::Limiter { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::StereoDelay { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::Phaser { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::Chorus { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-spectral")]
            Self::Eq8 { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::WaveShaper { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::StereoWidener { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-spectral")]
            Self::LegacyFilter { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::Reverb { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::MultitapDelay { params } => params.iter().all(|value| value.is_finite()),
            Self::RingModulator { params } => params.iter().all(|value| value.is_finite()),
            Self::AudioFm { params } | Self::AudioSync { params } => {
                params.iter().all(|value| value.is_finite())
            }
            #[cfg(feature = "pack-fx")]
            Self::TransientShaper { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::BitCrusher { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-spectral")]
            Self::LegacyEq { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::FormantFilter { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::Resonator { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-spectral")]
            Self::SineBank { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::ReverseDelay { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::Stutter { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::PitchShifter { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-spectral")]
            Self::PhaseVocoder { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-fx")]
            Self::Shimmer { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-spectral")]
            Self::Granulator { params } => params.iter().all(|value| value.is_finite()),
            #[cfg(feature = "pack-looper")]
            Self::LoopCapture {
                capacity_seconds,
                mix,
            } => {
                capacity_seconds.is_finite()
                    && *capacity_seconds > 0.0
                    && mix.is_finite()
            }
            #[cfg(feature = "pack-looper")]
            Self::RetrospectiveCapture { capacity_seconds } => {
                capacity_seconds.is_finite() && *capacity_seconds > 0.0
            }
            #[cfg(feature = "pack-spectral")]
            Self::SpectrumAnalyzer {
                sensitivity,
                smoothing,
                floor_db,
            } => sensitivity.is_finite() && smoothing.is_finite() && floor_db.is_finite(),
            #[cfg(feature = "pack-spectral")]
            Self::FftSpectrum {
                smoothing,
                floor_db,
            } => smoothing.is_finite() && floor_db.is_finite(),
            Self::EnvelopeFollower {
                attack_ms,
                release_ms,
                sensitivity,
                highpass_hz,
                mode,
            }
            | Self::EnvelopeControl {
                attack_ms,
                release_ms,
                sensitivity,
                highpass_hz,
                mode,
            } => {
                attack_ms.is_finite()
                    && release_ms.is_finite()
                    && sensitivity.is_finite()
                    && highpass_hz.is_finite()
                    && *mode <= 2
            }
            Self::Custom { spec, config } => spec.valid() && config.valid(),
            _ => true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct NodeSpec {
    pub id: NodeId,
    pub kind: NodeKind,
}

#[derive(Clone, Copy, Debug)]
pub struct Connection {
    pub from: NodeId,
    pub output_port: usize,
    pub to: NodeId,
    pub input_port: usize,
}

#[derive(Clone, Default)]
pub struct GraphDescription {
    pub nodes: Vec<NodeSpec>,
    pub connections: Vec<Connection>,
}

mod compile;
mod control;
mod execute;
mod kernel;

use kernel::Kernel;

struct CompiledNode {
    id: NodeId,
    kernel: Kernel,
    sources: Vec<Option<(usize, usize)>>,
    /// Ports below this index carry signals; the rest modulate parameters.
    signal_inputs: usize,
    /// (parameter id, authored value) per parameter port. The authored value
    /// is what hosts read back and what applies when the port is unplugged.
    parameter_ports: Vec<(u32, f32)>,
    /// Indices into `parameter_ports` whose port has a source; refreshed on
    /// compile and route changes so the callback never scans unplugged ports.
    modulated: Vec<usize>,
    input_signals: Vec<SignalKind>,
    output_signals: Vec<SignalKind>,
    active: bool,
    always_active: bool,
    processing_root: bool,
    host_input: Option<[Option<InputChannel>; 2]>,
    scratch: Vec<f32>,
    additional_outputs: Vec<Vec<f32>>,
    /// The packed partial set this node published for the current block
    /// (`[revision, count, fundamental, 32 * 4 partials]`), if its output is a
    /// `partials` port, and a monotonic revision that changes with it.
    partial_output: [f32; crate::PARTIALS_BLOCK_FLOATS],
    partial_revision: u64,
    /// The producer revision a `partials` consumer last loaded.
    #[cfg_attr(not(feature = "pack-spectral"), allow(dead_code))]
    partial_seen: u64,
}

#[cfg(feature = "pack-spectral")]
pub(super) fn pack_partial_set_wire(revision: u64, set: &PartialSet) -> [f32; crate::PARTIALS_BLOCK_FLOATS] {
    let mut out = [0.0f32; crate::PARTIALS_BLOCK_FLOATS];
    out[0] = (revision & 0x00FF_FFFF) as f32;
    let count = set.count.min(sine_bank::MAX_PARTIALS);
    out[1] = count as f32;
    out[2] = set.fundamental;
    for i in 0..count {
        let p = set.partials[i];
        let base = 3 + i * 4;
        out[base] = p.frequency;
        out[base + 1] = p.amplitude;
        out[base + 2] = p.phase;
        out[base + 3] = p.decay_rate;
    }
    out
}

#[cfg(feature = "pack-spectral")]
pub(super) fn unpack_partial_set_wire(buf: &[f32; crate::PARTIALS_BLOCK_FLOATS]) -> PartialSet {
    let mut set = PartialSet::default();
    let count = (buf[1].round().clamp(0.0, sine_bank::MAX_PARTIALS as f32)) as usize;
    set.count = count;
    set.fundamental = if buf[2].is_finite() && buf[2] > 0.0 { buf[2] } else { 440.0 };
    for i in 0..count {
        let base = 3 + i * 4;
        set.partials[i] = sine_bank::Partial {
            frequency: buf[base],
            amplitude: buf[base + 1],
            phase: buf[base + 2],
            decay_rate: buf[base + 3],
        };
    }
    set
}

impl CompiledNode {
    fn refresh_modulated(&mut self) {
        self.modulated.clear();
        for (index, port) in (self.signal_inputs..self.sources.len()).enumerate() {
            if self.sources[port].is_some() {
                self.modulated.push(index);
            }
        }
    }

    fn parameter_port_slot(&self, parameter: u32) -> Option<usize> {
        self.parameter_ports.iter().position(|(id, _)| *id == parameter)
    }
}

pub struct ExecutionPlan {
    resource_match_scratch: Vec<bool>,
    nodes: Vec<CompiledNode>,
    route_scratch: Option<RouteScratch>,
    sample_rate: f32,
    output_index: Option<usize>,
    io: Option<CompiledIo>,
    max_frames: usize,
    silence: Vec<f32>,
    patchable: bool,
    midi_stack: Vec<(usize, usize, EventKind)>,
    midi_trace: [Option<MidiTraceEntry>; MIDI_TRACE_CAPACITY],
    midi_trace_write: usize,
    midi_trace_count: usize,
    midi_trace_sequence: u32,
    frame_clock: u64,
}

/// Bounded scalar processing history for a node in a prepared graph. Hosts
/// transfer these records off the audio callback between independent runtimes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct LiveStateRecord {
    pub node_id: u64,
    pub kind: u32,
    pub sample_rate_bits: u32,
    pub values: [f32; 8],
}

// Allocated with a patchable plan, then reused for every block-boundary edit.
struct RouteScratch {
    indegree: Vec<usize>,
    ready: Vec<usize>,
    order: Vec<usize>,
    old_to_new: Vec<usize>,
    slots: Vec<Option<CompiledNode>>,
}

#[cfg(test)]
mod tests;
