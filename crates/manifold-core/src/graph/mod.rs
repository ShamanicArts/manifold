//! Editable graph descriptions compile into a fully owned, preallocated execution plan.
//! Routing is explicit: a graph without a route to Output emits silence.

use crate::Filter;
use crate::ad_envelope::AdEnvelope;
use crate::audio_fm::{self, AudioFm};
use crate::audio_switch::AudioSwitch;
use crate::audio_sync::{self, AudioSync};
use crate::audio_tap::AudioTap;
use crate::control_math::{
    Clock, CvConvert, CvCurve, CvMath, CvSelect, EdgeDetector, Ramp, SELECT_INPUTS,
};
use crate::cv_compare::MainCompare;
use crate::cv_range::RangeMapper;
use crate::cv_utilities::{AttenuverterBias, CvMix, SampleHold};
use crate::dc_blocker::DcBlocker;
use crate::envelope::AdsrEnvelope;
use crate::envelope_follower::EnvelopeFollower;
use crate::events::{EventError, EventKind, TimedEvent};
use crate::feedback_zone::FeedbackZone;
use crate::io::{
    CompiledIo, InputBuffers, InputBus, InputChannel, IoError, IoLayout, OutputBuffers, OutputBus,
};
use crate::lfo::Lfo;
use crate::midi_channel_split::MidiChannelSplit;
use crate::midi_cv::{MidiCv, MidiCvSource};
use crate::midi_merge::{MERGE_INPUTS, MidiMerge};
use crate::midi_note_split::MidiNoteSplit;
use crate::midi_split::SplitEvents;
use crate::panner::Panner;
use crate::pitch_nodes::{Keytrack, PitchMotion};
use crate::remote_control::{ControlInput, LinkClock};
use crate::short_delay::ShortDelay;
use crate::signal_analysis::{self, SignalAnalysis};
use crate::voice_allocator::VoiceAllocator;

/// Per-voice control lanes of a voice allocator, repeated per voice.
pub const VOICE_LANE_NAMES: [&str; 4] = ["gate", "note", "pitch", "velocity"];
/// Appended MPE / per-note expression control lanes (`pressure-k`, `slide-k`).
pub const VOICE_EXPRESSION_LANE_NAMES: [&str; 2] = ["pressure", "slide"];
use crate::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeSpec, CustomProcessCtx, MAX_CUSTOM_PORTS,
    NodeCapabilities, NodeRegistry,
};
use crate::midi_arpeggiator::MidiArpeggiator;
use crate::midi_note_filter::MidiNoteFilter;
use crate::midi_scale_quantizer::MidiScaleQuantizer;
use crate::midi_switch::MidiSwitch;
use crate::midi_transpose::{MAX_OUTPUT_EVENTS, MidiTranspose};
use crate::midi_velocity_mapper::MidiVelocityMapper;
use crate::noise::NoiseGenerator;
use crate::oscillator::Oscillator;
use crate::phrase_gain::PhraseGain;
use crate::ring_modulator::{self, RingModulator};
use crate::slew_limiter::SlewLimiter;
use crate::voice::VoiceSynth;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::{AtomicBool, Ordering};

pub use manifold_node::{
    GraphError, NodeId, QualityMode, QualityTier, SignalKind, TempoMap, TransportSpan,
    TransportState,
};

/// Degradation flag bit: at least one `VoiceAllocator` has an active voice cap below its configured count.
pub const QUALITY_FLAG_VOICE_CAP: u32 = 1 << 0;
/// Degradation flag bit: `CustomProcessCtx` is running below `QualityTier::Studio` (`Live` or `Eco`).
pub const QUALITY_FLAG_NODE_SCALING: u32 = 1 << 1;

/// Lightweight, allocation-free snapshot of active quality scaling state (`PC-064`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QualityReport {
    pub mode: QualityMode,
    pub effective_tier: QualityTier,
    pub offline: bool,
    pub overload_tier: u8,
    pub voice_cap_active: bool,
    pub degradation_flags: u32,
}
pub const MIDI_TRACE_CAPACITY: usize = 32;
pub const MIDI_OUTPUT_CAPACITY: usize = 1024;
/// Maximum audio span when feedback buses require bounded loop latency (`34` samples).
pub const CONTROL_SUB_BLOCK: usize = 32;
/// Maximum audio span for non-feedback control-rate modulated graphs (`1.33 ms` at 48 kHz,
/// matching Vital's 64-sample modulation cadence while halving per-sub-span dispatch overhead).
pub const ACTIVE_MOD_SUB_BLOCK: usize = 64;
/// Coalescing quantum for continuous control/expression events so dense MPE or
/// CC streams do not split the graph on every distinct event offset.
pub const CONTROL_EVENT_QUANTUM: usize = 32;

/// Per-node sleep state distinguishing demand-liveness sleep (which resets FX
/// history on wake) from finite-tail input-silence sleep (which stays asleep
/// across silent blocks without waking or resetting buffers).
pub(super) const SLEEP_AWAKE: u8 = 0;
pub(super) const SLEEP_DEMAND: u8 = 1;
pub(super) const SLEEP_IDLE_TAIL: u8 = 2;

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
    MidiOutput,
    MidiMerge,
    MidiChannelSplit {
        channel: u8,
    },
    MidiNoteSplit {
        split_note: u8,
    },
    FeedbackZone {
        max_delay_samples: usize,
    },
    FeedbackSend {
        bus_id: u32,
        max_delay_ms: f32,
    },
    FeedbackReturn {
        bus_id: u32,
        max_delay_ms: f32,
    },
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
    ControlValue {
        value: f32,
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
    /// Polyphonic note ownership: MIDI in, per-voice gate/note/pitch/velocity
    /// control lanes out, optional per-voice level feedback in.
    VoiceAllocator {
        voices: usize,
    },
    /// One-block control delay that is exempt from ordering: the only legal
    /// way to feed a value back upstream (envelope levels into an allocator).
    CvFeedback,
    /// Main's keytrack: voice frequency in, wave frequency / sample ratio / semitones out.
    Keytrack {
        params: [f32; 3],
    },
    /// Main's FM/Sync control-block motion with its voice inputs on ports.
    PitchMotion {
        params: [f32; 6],
    },
    /// One MIDI controller number as a smoothed 0–1 control signal.
    MidiCc {
        params: [f32; 3],
    },
    /// The pitch wheel as a smoothed −1–1 control signal.
    MidiBend {
        params: [f32; 2],
    },
    /// A host-fed control value: OSC/network messages at the node's path,
    /// scripts, or the parameter by hand. Smoothed.
    ControlInput {
        params: [f32; 2],
    },
    /// The host's Ableton Link session as phase, beat and bar ticks, gate,
    /// tempo and play state, run at audio rate between snapshots.
    LinkClock {
        params: [f32; 1],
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
    DcBlocker {
        cutoff_hz: f32,
    },
    AudioTap,
    Panner {
        pan: f32,
        law: u32,
    },
    Delay {
        max_delay_ms: f32,
    },
    AdEnvelope,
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
            Self::ModulatedGain { .. }
            | Self::ModulatedSvf { .. }
            | Self::PhraseGain { .. }
            | Self::Panner { .. }
            | Self::Delay { .. } => {
                if port == 1 {
                    "cv"
                } else {
                    "audio"
                }
            }
            Self::AdEnvelope => {
                if port == 1 {
                    "trigger"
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
            Self::MidiMerge => return Some(format!("in-{}", port + 1)),
            Self::MidiOutput | Self::MidiChannelSplit { .. } | Self::MidiNoteSplit { .. } => "midi",
            Self::MidiArpeggiator { .. } => ["midi", "trigger", "select"][port],
            Self::FeedbackZone { .. } | Self::FeedbackSend { .. } => "audio",
            Self::Clock { .. } => ["reset", "tempo"][port],
            Self::Ramp { .. } => "trigger",
            Self::CvCurve { .. }
            | Self::CvConvert { .. }
            | Self::EdgeDetector { .. }
            | Self::CvFeedback => "cv",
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
            Self::Oscillator { .. }
            | Self::ExtendedOscillator { .. }
            | Self::PulseOscillator { .. } => "sync",
            Self::Keytrack { .. } => "pitch",
            Self::PitchMotion { .. } => ["frequency", "speed", "position", "gate"][port],
            Self::Mixer { .. } | Self::CvMix { .. } => return Some(format!("in-{}", port + 1)),
            Self::VoiceAllocator { .. } => {
                return Some(if port == 0 {
                    "midi".into()
                } else {
                    format!("level-{port}")
                });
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
            Self::Lfo { .. } => Some(["out", "inv", "uni", "phase"][port]),
            Self::AdsrEnvelope | Self::AdEnvelope => {
                Some(["out", "level", "endOfAttack", "endOfCycle"][port])
            }
            Self::VoiceAllocator { voices } => {
                // Base 4 lanes per voice occupy `0..4*voices`; MPE expression
                // lanes (`pressure`, `slide`) occupy `4*voices..6*voices`.
                let base_end = 4 * *voices;
                if port < base_end {
                    Some(VOICE_LANE_NAMES[port % 4])
                } else {
                    Some(VOICE_EXPRESSION_LANE_NAMES[(port - base_end) % 2])
                }
            }
            Self::CvCompare => Some(["gate", "trig"][port]),
            Self::Keytrack { .. } => Some(["frequency", "ratio", "semitones"][port]),
            Self::PitchMotion { .. } => {
                Some(["frequency", "speed", "sync", "retrigger", "play"][port])
            }
            Self::Clock { .. } => Some(["phase", "tick", "gate"][port]),
            Self::LinkClock { .. } => {
                Some(["phase", "beat", "bar", "gate", "tempo", "playing"][port])
            }
            Self::Ramp { .. } => Some(["out", "done"][port]),
            Self::EdgeDetector { .. } => Some(["rise", "fall", "state"][port]),
            Self::SignalAnalysis { .. } => Some(["rms", "peak", "pitch", "clarity"][port]),
            Self::MidiChannelSplit { .. } => Some(["match", "other"][port]),
            Self::MidiNoteSplit { .. } => Some(["low", "high"][port]),
            Self::MidiArpeggiator { .. } => Some(["out", "phase", "step"][port]),
            _ => Some("out"),
        }
    }

    /// Owned output port label; returns exact custom port names for [`NodeKind::Custom`]
    /// and 1-based lane names (`gate-1`, `note-1`, `pitch-1`, `velocity-1`, ...) for
    /// [`NodeKind::VoiceAllocator`].
    pub fn output_port_label(&self, port: usize) -> Option<String> {
        if let Self::Custom { spec, .. } = self {
            return spec.outputs.get(port).map(|p| p.name.clone());
        }
        if let Self::VoiceAllocator { voices } = self {
            self.output_port_signal(port)?;
            let base_end = 4 * *voices;
            return if port < base_end {
                Some(format!("{}-{}", VOICE_LANE_NAMES[port % 4], port / 4 + 1))
            } else {
                let rel = port - base_end;
                Some(format!(
                    "{}-{}",
                    VOICE_EXPRESSION_LANE_NAMES[rel % 2],
                    rel / 2 + 1
                ))
            };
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
            | Self::Panner { .. }
            | Self::Delay { .. }
            | Self::AdEnvelope
            | Self::SampleHold { .. }
            | Self::RingModulator { .. }
            | Self::AudioFm { .. }
            | Self::AudioSync { .. } => 2,
            Self::CvMix { .. } => 4,
            Self::CvSelect { .. } => SELECT_INPUTS + 1,
            Self::AudioSwitch { .. } | Self::MidiArpeggiator { .. } => 3,
            Self::MidiSwitch { .. } => 2,
            Self::MidiMerge => MERGE_INPUTS,
            Self::MidiOutput
            | Self::MidiChannelSplit { .. }
            | Self::MidiNoteSplit { .. }
            | Self::FeedbackZone { .. }
            | Self::FeedbackSend { .. } => 1,
            Self::FeedbackReturn { .. } => 0,
            Self::CvMath { .. } | Self::Clock { .. } => 2,
            Self::CvCurve { .. }
            | Self::CvConvert { .. }
            | Self::Ramp { .. }
            | Self::EdgeDetector { .. }
            | Self::SignalAnalysis { .. } => 1,
            Self::ControlValue { .. } => 0,
            Self::Keytrack { .. } => 1,
            Self::PitchMotion { .. } => 4,
            Self::Mixer { inputs, .. } => *inputs,
            Self::VoiceAllocator { voices } => 1 + *voices,
            Self::CvFeedback => 1,
            Self::Custom { spec, .. } => spec.inputs.len(),
            Self::Gain { .. }
            | Self::FixedGain { .. }
            | Self::MidiTranspose { .. }
            | Self::MidiNoteFilter { .. }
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
            | Self::DcBlocker { .. }
            | Self::AudioTap
            | Self::EnvelopeFollower { .. }
            | Self::EnvelopeControl { .. }
            | Self::Output => 1,
        }
    }

    pub fn output_port_count(&self) -> usize {
        match self {
            Self::Output | Self::MidiOutput => 0,
            Self::MidiChannelSplit { .. } | Self::MidiNoteSplit { .. } => 2,
            Self::Lfo { .. } => 4,                      // OUT, INV, UNI, PHASE
            Self::AdsrEnvelope | Self::AdEnvelope => 4, // audio out, level, endOfAttack, endOfCycle
            Self::VoiceAllocator { voices } => 6 * *voices,
            Self::CvCompare => 2,
            // audio, playhead position, playing gate
            Self::Keytrack { .. } => 3,
            Self::PitchMotion { .. } => 5,
            Self::LinkClock { .. } => 6,
            Self::Ramp { .. } => 2,
            Self::Clock { .. } | Self::EdgeDetector { .. } | Self::MidiArpeggiator { .. } => 3,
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
        if matches!(
            self,
            Self::MidiInput
                | Self::MidiTranspose { .. }
                | Self::MidiNoteFilter { .. }
                | Self::MidiScaleQuantizer { .. }
                | Self::MidiVelocityMapper { .. }
                | Self::MidiSwitch { .. }
                | Self::MidiMerge
                | Self::MidiChannelSplit { .. }
                | Self::MidiNoteSplit { .. }
        ) || matches!(self, Self::MidiArpeggiator { .. }) && port == 0
        {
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
        ) || matches!(self, Self::AdsrEnvelope | Self::AdEnvelope) && port >= 1
            || matches!(self, Self::MidiArpeggiator { .. }) && port >= 1
        {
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
        if matches!(self, Self::MidiMerge) && port < MERGE_INPUTS {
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
                | Self::MidiOutput
                | Self::MidiChannelSplit { .. }
                | Self::MidiNoteSplit { .. }
                | Self::MidiCc { .. }
                | Self::MidiBend { .. }
                | Self::VoiceSynth
                | Self::VoiceAllocator { .. }
        ) && port == 0
        {
            return SignalKind::Midi;
        }
        if matches!(
            self,
            Self::VoiceAllocator { .. }
                | Self::MidiArpeggiator { .. }
                | Self::CvFeedback
                | Self::Keytrack { .. }
                | Self::PitchMotion { .. }
        ) {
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
                | Self::Panner { .. }
                | Self::Delay { .. }
                | Self::AdEnvelope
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
            Self::FixedGain { gain } => gain.is_finite() && (-4.0..=4.0).contains(gain),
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
                (*inputs > 0
                    && crate::parameter_catalog::mixer_input_parameter(*inputs - 1, true).is_some())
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
            Self::NoiseGenerator { level, color } => level.is_finite() && color.is_finite(),
            Self::Lfo { waveform, rate } => *waveform <= 5 && rate.is_finite(),
            Self::ModulatedGain { base, depth } => base.is_finite() && depth.is_finite(),
            Self::PhraseGain { amount, reference } => amount.is_finite() && reference.is_finite(),
            Self::DcBlocker { cutoff_hz } => {
                cutoff_hz.is_finite() && (5.0..=100.0).contains(cutoff_hz)
            }
            Self::AudioTap => true,
            Self::Panner { pan, law } => pan.is_finite() && *law <= 1,
            Self::Delay { max_delay_ms } => {
                max_delay_ms.is_finite() && (1.0..=2000.0).contains(max_delay_ms)
            }
            Self::AdEnvelope => true,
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
            Self::ControlValue { value } => value.is_finite(),
            Self::CvMath {
                operation,
                constant,
            } => *operation < crate::control_math::MATH_OPERATIONS && constant.is_finite(),
            Self::CvCurve { shape, amount } => {
                *shape < crate::control_math::CURVE_SHAPES && amount.is_finite()
            }
            Self::CvSelect { index } => (*index as usize) < SELECT_INPUTS,
            Self::AudioSwitch { select } => *select <= 1,
            Self::MidiSwitch { select } => *select <= 1,
            Self::MidiOutput | Self::MidiMerge => true,
            Self::MidiChannelSplit { channel } => *channel <= 15,
            Self::MidiNoteSplit { split_note } => *split_note <= 127,
            Self::FeedbackZone { max_delay_samples } => {
                (1..=crate::feedback_zone::MAX_FEEDBACK_DELAY_SAMPLES).contains(max_delay_samples)
            }
            Self::FeedbackSend {
                bus_id,
                max_delay_ms,
            }
            | Self::FeedbackReturn {
                bus_id,
                max_delay_ms,
            } => {
                *bus_id <= 63 && max_delay_ms.is_finite() && (10.0..=5000.0).contains(max_delay_ms)
            }
            Self::CvConvert { mode } => *mode < crate::control_math::CONVERT_MODES,
            Self::Clock { tempo, division } => {
                tempo.is_finite()
                    && (*division as usize) < crate::control_math::CLOCK_DIVISIONS.len()
            }
            Self::Ramp { duration_ms, mode } => {
                duration_ms.is_finite() && *mode < crate::control_math::RAMP_MODES
            }
            Self::EdgeDetector { threshold, hold_ms } => {
                threshold.is_finite() && hold_ms.is_finite()
            }
            Self::SignalAnalysis { params } => params.iter().all(|value| value.is_finite()),
            Self::VoiceAllocator { voices } => *voices >= 1,
            Self::CvFeedback => true,
            Self::Keytrack { params } => params.iter().all(|value| value.is_finite()),
            Self::PitchMotion { params } => params.iter().all(|value| value.is_finite()),
            Self::MidiCc { params } => params.iter().all(|value| value.is_finite()),
            Self::MidiBend { params } => params.iter().all(|value| value.is_finite()),
            Self::ControlInput { params } => params.iter().all(|value| value.is_finite()),
            Self::LinkClock { params } => params.iter().all(|value| value.is_finite()),
            Self::RingModulator { params } => params.iter().all(|value| value.is_finite()),
            Self::AudioFm { params } | Self::AudioSync { params } => {
                params.iter().all(|value| value.is_finite())
            }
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
mod modulation;
mod output_pdc;
mod parallel;
mod param_offsets;
pub(crate) use output_pdc::OutputPdc;

use modulation::{CompiledModTarget, ModCommandOutcome, ModulationTable};
pub use modulation::{
    MAX_MOD_ROUTES, MAX_MOD_SOURCE_LANES, MAX_MOD_SOURCES, MAX_MOD_TARGETS, MOD_FLAG_ACTIVE,
    MOD_FLAG_BIPOLAR, MOD_FLAG_BYPASS, MOD_FLAG_HAS_AUX, MOD_FLAG_STEREO, ModReduction,
    ModRouteSpec, ModScale, ModSourceSpec, ModulationConfig, apply_mod_value, shape_source,
};
use parallel::ParallelDag;
pub use parallel::{AudioThreadPriority, AudioWorkerConfig, AudioWorkerPool, DagRunScratch};
pub use param_offsets::MAX_NODE_PARAM_OFFSETS;
use param_offsets::{NodeParamOffsetEntry, NodeParamOffsetTable, clamp_for_kernel};

use kernel::Kernel;

/// Default aggregate memory admission cap for PDC delay-aligner rings (64 MiB).
pub const DEFAULT_MAX_PDC_BYTES: usize = 64 * 1024 * 1024;

/// Resource admission bounds enforced during [`GraphDescription`] compilation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompileLimits {
    /// Maximum aggregate bytes allowed for PDC delay-aligner ring and output
    /// buffers across a compiled [`ExecutionPlan`]. `None` disables the cap.
    pub max_pdc_bytes: Option<usize>,
}

impl Default for CompileLimits {
    fn default() -> Self {
        Self {
            max_pdc_bytes: Some(DEFAULT_MAX_PDC_BYTES),
        }
    }
}

/// Pre-allocated zero-alloc planar delay ring used to align faster parallel
/// `Audio` (2-channel) or `Ambisonics` (4-channel FOA) branches with a slower
/// (latency-introducing) sibling branch (PDC).
pub(super) struct DelayAligner {
    channels: usize,
    cap: usize,
    max_frames: usize,
    buf: Vec<f32>,
    out: Vec<f32>,
    write: usize,
    delay: usize,
}

impl DelayAligner {
    /// Compute the exact byte footprint required for a `DelayAligner` before
    /// allocating, returning `None` on arithmetic overflow.
    pub(super) fn required_bytes(
        channels: usize,
        delay: usize,
        max_frames: usize,
    ) -> Option<usize> {
        let cap = delay.checked_add(1)?.max(2);
        let ring_floats = channels.checked_mul(cap)?;
        let out_floats = channels.checked_mul(max_frames)?;
        ring_floats
            .checked_add(out_floats)?
            .checked_mul(std::mem::size_of::<f32>())
    }

    pub(super) fn new(channels: usize, delay: usize, max_frames: usize) -> Self {
        let cap = delay.saturating_add(1).max(2);
        Self {
            channels,
            cap,
            max_frames,
            buf: vec![0.0; channels * cap],
            out: vec![0.0; channels * max_frames],
            write: 0,
            delay,
        }
    }

    pub(super) fn buffer_bytes(&self) -> usize {
        (self.buf.len() + self.out.len()) * std::mem::size_of::<f32>()
    }

    pub(super) fn reset(&mut self) {
        self.buf.fill(0.0);
        self.out.fill(0.0);
        self.write = 0;
    }

    /// Maximum delay representable by this preallocated ring without reallocation.
    #[inline]
    pub(super) fn max_delay(&self) -> usize {
        self.cap.saturating_sub(1)
    }

    /// Update delay within pre-allocated ring capacity (zero allocations, audio-thread safe).
    /// Returns `false` without mutating delay if `delay` exceeds preallocated capacity.
    pub(super) fn set_delay(&mut self, delay: usize) -> bool {
        if delay > self.max_delay() {
            return false;
        }
        self.delay = delay;
        true
    }

    /// Carry delay-ring history across a live `ExecutionPlan` swap without
    /// allocation. When channel count and delay match, swaps the ring buffers
    /// in O(1); when delay changed, copies the most recent overlapping samples
    /// chronologically so continuity is preserved.
    pub(super) fn transfer_state_from(&mut self, old: &mut Self) -> bool {
        if self.channels != old.channels {
            return false;
        }
        if self.delay == old.delay && self.buf.len() == old.buf.len() && self.cap == old.cap {
            std::mem::swap(&mut self.buf, &mut old.buf);
            self.write = old.write;
            return true;
        }
        self.buf.fill(0.0);
        let keep = old.delay.min(self.delay);
        for ch in 0..self.channels {
            let old_base = ch * old.cap;
            let new_base = ch * self.cap;
            for age in 1..=keep {
                let old_idx = (old.write + old.cap - age) % old.cap;
                let new_idx = self.delay - age;
                self.buf[new_base + new_idx] = old.buf[old_base + old_idx];
            }
        }
        self.write = self.delay % self.cap;
        true
    }

    pub(super) fn process_planar(
        &mut self,
        input: &[f32],
        input_stride: usize,
        output_stride: usize,
        frames: usize,
    ) {
        let cap = self.cap;
        let delay = self.delay;
        let start_write = self.write;
        let mut end_write = start_write;
        for ch in 0..self.channels {
            let in_slice = &input[ch * input_stride..ch * input_stride + frames];
            let out_slice = &mut self.out[ch * output_stride..ch * output_stride + frames];
            let ring = &mut self.buf[ch * cap..(ch + 1) * cap];
            let mut write = start_write;
            if delay == 0 {
                // Zero-delay identity: output equals current input immediately while
                // keeping ring history current for any future delay increase.
                for i in 0..frames {
                    let s = in_slice[i];
                    out_slice[i] = s;
                    ring[write] = s;
                    write += 1;
                    if write == cap {
                        write = 0;
                    }
                }
            } else {
                for i in 0..frames {
                    let read = if write >= delay {
                        write - delay
                    } else {
                        write + cap - delay
                    };
                    out_slice[i] = ring[read];
                    ring[write] = in_slice[i];
                    write += 1;
                    if write == cap {
                        write = 0;
                    }
                }
            }
            end_write = write;
        }
        self.write = end_write;
    }

    #[inline]
    pub(super) fn output(&self, channel: usize, frames: usize) -> &[f32] {
        let base = channel * self.max_frames;
        &self.out[base..base + frames]
    }

    /// Packed planar output `[ch0(0..frames), ch1(0..frames), ...]` produced when
    /// `process_planar` was called with `output_stride == frames` (Ambisonics).
    #[inline]
    pub(super) fn output_packed(&self, frames: usize) -> &[f32] {
        &self.out[..self.channels * frames]
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct CachedParamWrite {
    pub(super) eff_l_bits: u32,
    pub(super) eff_r_bits: u32,
    pub(super) was_stereo: bool,
    pub(super) valid: bool,
}

struct CompiledNode {
    id: NodeId,
    kernel: Kernel,
    sources: Vec<Option<(usize, usize)>>,
    input_aligners: Vec<Option<DelayAligner>>,
    /// Ports below this index carry signals; the rest modulate parameters.
    signal_inputs: usize,
    /// (parameter id, authored value) per parameter port. The authored value
    /// is what hosts read back and what applies when the port is unplugged.
    parameter_ports: Vec<(u32, f32)>,
    /// Indices into `parameter_ports` whose port has a source; refreshed on
    /// compile and route changes so the callback never scans unplugged ports.
    modulated: Vec<usize>,
    /// Parallel to `modulated`: index into `ModulationTable::targets`, or
    /// `u16::MAX` when no additive modulation target matches `(node, param)`.
    modulated_target_idx: Vec<u16>,
    /// Parallel to `modulated`: last dispatched `(eff_l, eff_r, is_stereo)` so
    /// static CV-wired parameters skip redundant `set_parameter` calls.
    modulated_cache: Vec<CachedParamWrite>,
    /// True when at least one entry in `modulated_cache` is valid (O(1) sleep guard).
    has_valid_modulated_cache: bool,
    input_signals: Vec<SignalKind>,
    output_signals: Vec<SignalKind>,
    active: bool,
    always_active: bool,
    processing_root: bool,
    /// True when registered as a compile-time modulation source so dead-node
    /// pruning and live `set_route_from` keep it alive without forcing idle-sleep wake.
    mod_source_live: bool,
    host_input: Option<[Option<InputChannel>; 2]>,
    scratch_slot: usize,
    additional_outputs: Vec<Vec<f32>>,
    /// The packed partial set this node published for the current block
    /// (`[revision, count, fundamental, 32 * 4 partials]`), if its output is a
    /// `partials` port, and a monotonic revision that changes with it.
    partial_output: [f32; crate::PARTIALS_BLOCK_FLOATS],
    partial_revision: u64,
    /// The producer revision a `partials` consumer last loaded.
    #[allow(dead_code)]
    partial_seen: u64,
    /// Contiguous 4-plane First-Order Ambisonics output (`[W, Y, Z, X]`, length `max_frames * 4`),
    /// allocated only for nodes whose port 0 outputs `SignalKind::Ambisonics`.
    ambisonics_output: Vec<f32>,
    /// Preallocated per-port packed 4-plane First-Order Ambisonics scratch buffers
    /// (`max_frames * 4`) for unaligned Ambisonics inputs during sub-span splits.
    /// Empty for nodes with no `SignalKind::Ambisonics` inputs.
    ambisonics_input_scratch: Vec<Vec<f32>>,
    /// Optional `(allocator_node_index, voice_index)` when this node belongs
    /// exclusively to one polyphonic voice lane and can sleep when that lane is idle.
    voice_owner: Option<(usize, usize)>,
    /// Index into `ExecutionPlan::voice_sleep_masks` matching `voice_owner.0`, or `u16::MAX`.
    voice_alloc_slot: u16,
    /// True when this voice-owned node has no independent post-envelope tail and
    /// may also sleep once its voice's `level` feedback decays to silence.
    voice_sleep_post_release: bool,
    /// Zero-allocation scratch bits used by `refresh_voice_owners_and_sub_block`.
    voice_sleep_scratch: u8,
    /// True for audio-input FX processors eligible for universal opt-in idle sleep
    /// (and clean state reset on wake from demand-sleep).
    is_audio_fx: bool,
    /// Optional finite tail length in samples after audio inputs go silent.
    idle_tail_samples: Option<u32>,
    /// True when this node's audio output is checked by `idle_tail_samples` or is
    /// a graph output (gates per-sample silence scans off interior voice nodes).
    feeds_idle_tail_fx: bool,
    /// True when a `Kernel::Custom` node exposes demand-gating parameters
    /// (`CustomNode::param_affects_demand`).
    has_custom_demand_gates: bool,
    /// True when this node's control output reaches a demand-gating parameter
    /// port (`LinearBlend`, `Gain`, `Crossfader`, `AudioSwitch`, `Mixer`, etc.),
    /// so `set_parameter()` knows when `demand_dirty` must be raised.
    feeds_demand_gate: bool,
}

impl CompiledNode {
    fn refresh_modulated(&mut self) {
        self.modulated.clear();
        self.modulated_target_idx.clear();
        self.modulated_cache.clear();
        self.has_valid_modulated_cache = false;
        for (index, port) in (self.signal_inputs..self.sources.len()).enumerate() {
            if self.sources[port].is_some() {
                self.modulated.push(index);
                self.modulated_target_idx.push(u16::MAX);
                self.modulated_cache.push(CachedParamWrite::default());
            }
        }
    }

    #[inline]
    pub(super) fn invalidate_modulated_cache(&mut self) {
        if self.has_valid_modulated_cache {
            for entry in &mut self.modulated_cache {
                entry.valid = false;
            }
            self.has_valid_modulated_cache = false;
        }
    }

    fn parameter_port_slot(&self, parameter: u32) -> Option<usize> {
        self.parameter_ports
            .iter()
            .position(|(id, _)| *id == parameter)
    }
}

pub(super) struct FeedbackBus {
    pub(super) bus_id: u32,
    pub(super) left: Vec<f32>,
    pub(super) right: Vec<f32>,
    pub(super) write: usize,
    pub(super) mask: usize,
    pub(super) has_written: bool,
}

impl FeedbackBus {
    pub(super) fn new(bus_id: u32, max_delay_ms: f32, sample_rate: f32) -> Self {
        let min_cap = ((f64::from(max_delay_ms.clamp(10.0, 5000.0))
            * 0.001
            * f64::from(sample_rate.max(1.0)))
        .ceil() as usize)
            + CONTROL_SUB_BLOCK
            + 8;
        let cap = min_cap.next_power_of_two().max(64);
        Self {
            bus_id,
            left: vec![0.0; cap],
            right: vec![0.0; cap],
            write: 0,
            mask: cap - 1,
            has_written: false,
        }
    }

    pub(super) fn reset(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.write = 0;
        self.has_written = false;
    }

    /// 4-point cubic Hermite read at floating index `pos` (modulo ring size).
    #[inline]
    pub(super) fn read_cubic(&self, pos: f64) -> (f32, f32) {
        let cap = self.left.len() as f64;
        let wrapped = pos.rem_euclid(cap);
        let i0 = wrapped.floor() as usize & self.mask;
        let t = (wrapped - wrapped.floor()) as f32;
        let im1 = i0.wrapping_sub(1) & self.mask;
        let i1 = (i0 + 1) & self.mask;
        let i2 = (i0 + 2) & self.mask;
        let hermite = |buf: &[f32]| -> f32 {
            let ym1 = buf[im1];
            let y0 = buf[i0];
            let y1 = buf[i1];
            let y2 = buf[i2];
            let c0 = y0;
            let c1 = 0.5 * (y1 - ym1);
            let c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
            let c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
            ((c3 * t + c2) * t + c1) * t + c0
        };
        (hermite(&self.left), hermite(&self.right))
    }
}

pub struct ExecutionPlan {
    resource_match_scratch: Vec<bool>,
    resource_history_evaluated: bool,
    live_continuity_scratch: Vec<bool>,
    nodes: Vec<CompiledNode>,
    feedback_buses: Vec<FeedbackBus>,
    /// Sorted `(NodeId, node_index)` map for zero-alloc O(log N) lookups.
    id_to_index: Vec<(NodeId, usize)>,
    route_scratch: Option<RouteScratch>,
    sample_rate: f32,
    output_index: Option<usize>,
    io: Option<CompiledIo>,
    max_frames: usize,
    scratch_pool: Vec<Vec<f32>>,
    silence: Vec<f32>,
    patchable: bool,
    has_modulated_nodes: bool,
    latency_samples: usize,
    tail_samples: Option<u32>,
    node_latencies: Vec<usize>,
    transport: TransportState,
    tempo_map: Option<TempoMap>,
    transport_sample: u64,
    transport_loop_ppq: Option<(f64, f64)>,
    current_transport_span: TransportSpan,
    midi_stack: Vec<(usize, usize, EventKind)>,
    midi_output_events: Vec<TimedEvent>,
    midi_trace: [Option<MidiTraceEntry>; MIDI_TRACE_CAPACITY],
    midi_trace_write: usize,
    midi_trace_count: usize,
    midi_trace_sequence: u32,
    frame_clock: u64,
    /// Universal opt-in zero-CPU idle sleep for unused/silent FX branches.
    idle_sleep: bool,
    /// Preallocated demand-liveness mask for zero-alloc backward pass in `process()`.
    demand_active: Vec<bool>,
    /// Preallocated per-node sleep flag (tracks sleep->wake transitions).
    node_sleeping: Vec<bool>,
    /// Distinguishes awake (`0`), demand-sleep (`1`), and idle-tail sleep (`2`).
    node_sleep_state: Vec<u8>,
    /// Compiled node indices of all `Kernel::VoiceAllocator` nodes.
    voice_allocators: Vec<usize>,
    /// Per-allocator hoisted sleeping voice bitmasks: `(strict_mask, post_release_mask)`.
    voice_sleep_masks: Vec<(u64, u64)>,
    /// Compiled node indices of active nodes reading external audio input.
    external_audio_inputs: Vec<usize>,
    /// Compiled node indices of active nodes that can emit spontaneous MIDI
    /// (`MidiArpeggiator` or custom MIDI sequencers; excludes passive MIDI filters).
    autonomous_midi_producers: Vec<usize>,
    /// True when any active node is marked `always_active`.
    has_always_active_nodes: bool,
    /// Preallocated per-node flag tracking whether a sleeping node's non-aliased
    /// scratch buffers have already been zeroed since its last active execution.
    node_scratch_zeroed: Vec<bool>,
    /// Tracks ping-pong CV latch zeroing per sleeping node (`0` = dirty,
    /// `swap_gen` = current latch zeroed, `u32::MAX` = both ping-pong latches zeroed).
    node_cv_zero_state: Vec<u32>,
    /// Set whenever MIDI events, parameter edits, route changes, overload tier
    /// updates, or voice/envelope/smoothing transitions require recomputing `demand_active`.
    demand_dirty: AtomicBool,
    /// RT-safe overload degradation tier (`0` = normal, `1` = soft degrade, `2` = shedding).
    overload_tier: u8,
    /// User-selected performance mode (`Auto`, `Studio`, `Live`, `Eco`).
    quality_mode: QualityMode,
    /// True during offline DAW bounce/freeze so `QualityMode::Auto` restores `QualityTier::Studio`.
    offline_rendering: bool,
    /// Preallocated per-node output silence flag (for finite-tail input-silence sleep).
    node_output_silent: Vec<bool>,
    /// Consecutive silent input samples seen by each node.
    node_silent_samples: Vec<u32>,
    /// Preallocated per-node sub-span origin offset (in frames relative to the current
    /// span start) and rendered length, used for zero-alloc sample-accurate custom MIDI splits.
    node_span_origin: Vec<usize>,
    node_span_len: Vec<usize>,
    /// Compile-time static DAG partitioning independent DSP branches across cores.
    parallel_dag: ParallelDag,
    /// Preallocated lock-free dispatch state reused across parallel blocks.
    parallel_scratch: DagRunScratch,
    /// Preallocated additive modulation table + ping-pong CV latch.
    modulation: ModulationTable,
    /// Preallocated per-node additive parameter offsets (CLAP per-note modulation, zero RT allocs).
    param_offsets: NodeParamOffsetTable,
    /// Concurrent RT-safe Tier-1 patch morph banks (`0..MAX_MORPH_BANKS`) evaluated automatically
    /// in deterministic slot order when bound to graph axes. Slot `0` is the default bank.
    /// Heap-allocated once at compile time so `ExecutionPlan` stays compact on the stack.
    morph_banks: Box<[MorphBankSlot]>,
    #[cfg(test)]
    pub(crate) demand_recompute_count: usize,
    #[cfg(test)]
    pub(crate) scratch_zero_count: AtomicUsize,
}

/// Maximum number of concurrent RT morph banks per [`ExecutionPlan`].
pub const MAX_MORPH_BANKS: usize = 8;

#[derive(Default)]
pub(super) struct MorphBankSlot {
    pub(super) bank: Option<crate::morph::MorphBank>,
    pub(super) binding: Option<crate::morph::MorphAxisBinding>,
}

/// Reason an atomic [`ExecutionPlan::replace_morph_bank_at`] call was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MorphBankRejectReason {
    /// Requested slot index was `>= MAX_MORPH_BANKS`.
    SlotOutOfRange { slot: usize },
    /// Candidate bank targets a `(NodeId, ParamId)` or modulation route slot already
    /// owned by another active morph bank slot.
    TargetOverlap {
        conflicting_slot: usize,
        node_id: NodeId,
        param_id: u32,
    },
}

impl std::fmt::Display for MorphBankRejectReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::SlotOutOfRange { slot } => {
                write!(
                    f,
                    "morph bank slot {slot} out of range (max {MAX_MORPH_BANKS})"
                )
            }
            Self::TargetOverlap {
                conflicting_slot,
                node_id,
                param_id,
            } => write!(
                f,
                "morph bank target ({node_id}, param {param_id}) already owned by slot {conflicting_slot}"
            ),
        }
    }
}

/// Error returned by [`ExecutionPlan::replace_morph_bank_at`] / [`ExecutionPlan::replace_morph_bank`].
///
/// Carries the rejected candidate `bank` back by value so RT callers can retire it
/// off the audio thread without ever dropping heap memory inside an audio callback.
#[derive(Debug)]
pub struct MorphBankReplaceError {
    pub bank: Option<crate::morph::MorphBank>,
    pub reason: MorphBankRejectReason,
}

impl std::fmt::Display for MorphBankReplaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.reason.fmt(f)
    }
}

impl std::error::Error for MorphBankReplaceError {}

impl ExecutionPlan {
    #[inline]
    pub(super) fn find_node(&self, id: NodeId) -> Option<usize> {
        self.id_to_index
            .binary_search_by_key(&id, |&(node_id, _)| node_id)
            .ok()
            .map(|pos| self.id_to_index[pos].1)
    }

    /// Total critical-path processing latency in samples for Plugin Delay
    /// Compensation (PDC).
    pub fn latency_samples(&self) -> usize {
        self.latency_samples
    }

    /// Register or update a modulation source slot (`0..MAX_MOD_SOURCES`) without allocation.
    pub fn register_mod_source(&mut self, spec: &ModSourceSpec) -> bool {
        let ok = self.modulation.register_source(spec, &mut self.nodes);
        if ok {
            self.demand_dirty.store(true, Ordering::Relaxed);
        }
        ok
    }

    /// Set or update an additive modulation route (`0..MAX_MOD_ROUTES`) without allocation.
    /// Restores the target's base parameter value automatically when its last route is removed/bypassed.
    pub fn set_mod_route(&mut self, spec: &ModRouteSpec) -> bool {
        match self.modulation.set_route(spec, &mut self.nodes) {
            ModCommandOutcome::Rejected => false,
            ModCommandOutcome::DepthOnly => true,
            ModCommandOutcome::TopologyChanged => {
                self.param_offsets
                    .reapply_direct(&mut self.nodes, &self.modulation);
                self.demand_dirty.store(true, Ordering::Relaxed);
                true
            }
        }
    }

    /// O(1) fast depth update for an already-installed active modulation route slot.
    /// Avoids node scans, target rebuilds, `param_offsets.reapply_direct`, and `demand_dirty`.
    #[inline]
    pub(crate) fn set_mod_route_amount_fast(
        &mut self,
        slot: usize,
        base_cmd: &[f32; 12],
        depth: f32,
    ) -> bool {
        let src_f = base_cmd[2].round();
        let dst_node_f = base_cmd[3].round();
        let dst_param_f = base_cmd[4].round();
        if src_f < 0.0 || dst_node_f < 1.0 || dst_param_f < 0.0 {
            return false;
        }
        self.modulation.set_route_amount_fast(
            slot,
            src_f as usize,
            dst_node_f as u64,
            dst_param_f as u32,
            depth,
        )
    }

    #[cfg(test)]
    pub(crate) fn is_demand_dirty(&self) -> bool {
        self.demand_dirty.load(Ordering::Relaxed)
    }

    /// Remove a modulation route slot and restore its target's base value if no routes remain.
    pub fn remove_mod_route(&mut self, slot: usize) -> bool {
        let ok = self.modulation.remove_route(slot, &mut self.nodes);
        if ok {
            self.param_offsets
                .reapply_direct(&mut self.nodes, &self.modulation);
            self.demand_dirty.store(true, Ordering::Relaxed);
        }
        ok
    }

    /// Clear all modulation routes and restore all modulated targets to their base values.
    pub fn clear_mod_routes(&mut self) {
        self.modulation.clear_routes(&mut self.nodes);
        self.param_offsets
            .reapply_direct(&mut self.nodes, &self.modulation);
        self.demand_dirty.store(true, Ordering::Relaxed);
    }

    /// Clear all registered modulation source slots.
    pub fn clear_mod_sources(&mut self) {
        self.modulation.clear_sources();
        self.demand_dirty.store(true, Ordering::Relaxed);
    }

    /// Keep non-voice registered modulation sources awake under `idle_sleep` for live UI telemetry.
    pub fn set_mod_telemetry_active(&mut self, active: bool) {
        if self.modulation.telemetry_active != active {
            self.modulation.telemetry_active = active;
            self.demand_dirty.store(true, Ordering::Relaxed);
        }
    }

    /// Read the most recently reduced scalar value for a registered modulation source slot.
    pub fn mod_source_value(&self, slot: usize) -> Option<f32> {
        self.modulation.source_value(slot)
    }

    /// Read the most recent effective `(left, right)` modulated parameter values for `(node, param)`.
    pub fn mod_target_effective(&self, node: NodeId, param: u32) -> Option<(f32, f32)> {
        self.modulation.target_effective(node, param)
    }

    /// Number of currently active non-bypassed modulation routes.
    pub fn active_mod_route_count(&self) -> usize {
        self.modulation.active_route_count()
    }

    /// Export compact flat modulation telemetry snapshot (`meta = [1, sources, targets, routes]`).
    pub fn export_mod_telemetry(
        &self,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        self.modulation.export_telemetry(offset, meta_out, data_out)
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn max_frames(&self) -> usize {
        self.max_frames
    }

    /// Resolve the default MIDI/event entry node for this compiled graph:
    /// prefers the first active [`NodeKind::MidiInput`], falling back to the
    /// first active event-accepting node (e.g. a standalone synth or custom MIDI node).
    pub fn default_event_node(&self) -> Option<NodeId> {
        self.nodes
            .iter()
            .find(|node| node.active && matches!(node.kernel, Kernel::MidiInput))
            .or_else(|| {
                self.nodes
                    .iter()
                    .find(|node| node.active && node.kernel.accepts_events())
            })
            .map(|node| node.id)
    }

    /// Total bytes allocated across all parallel-branch and output PDC delay aligners in
    /// this plan.
    pub fn pdc_buffer_bytes(&self) -> usize {
        self.nodes
            .iter()
            .flat_map(|node| node.input_aligners.iter().flatten())
            .chain(
                self.io
                    .iter()
                    .flat_map(|io| io.output_pdc.rings.iter().flatten()),
            )
            .map(DelayAligner::buffer_bytes)
            .sum()
    }

    /// Total bytes allocated across graph signal buffers (scratch pool, silence
    /// buffer, additional multi-port outputs, Ambisonics planes, and feedback
    /// buses). Excludes PDC aligners (reported separately via
    /// [`Self::pdc_buffer_bytes`]). Uses checked arithmetic, saturating only on
    /// unreachable overflow.
    pub fn graph_buffer_bytes(&self) -> usize {
        let f32_bytes = std::mem::size_of::<f32>();
        let mut total = 0usize;
        for buf in &self.scratch_pool {
            total = total.saturating_add(buf.capacity().saturating_mul(f32_bytes));
        }
        total = total.saturating_add(self.silence.capacity().saturating_mul(f32_bytes));
        for node in &self.nodes {
            for extra in &node.additional_outputs {
                total = total.saturating_add(extra.capacity().saturating_mul(f32_bytes));
            }
            total =
                total.saturating_add(node.ambisonics_output.capacity().saturating_mul(f32_bytes));
            for foa_in in &node.ambisonics_input_scratch {
                total = total.saturating_add(foa_in.capacity().saturating_mul(f32_bytes));
            }
        }
        for bus in &self.feedback_buses {
            total = total.saturating_add(bus.left.capacity().saturating_mul(f32_bytes));
            total = total.saturating_add(bus.right.capacity().saturating_mul(f32_bytes));
        }
        total
    }

    /// Total bytes allocated for MIDI/event routing stacks and output queues in
    /// this compiled plan.
    pub fn event_scratch_bytes(&self) -> usize {
        let stack = self
            .midi_stack
            .capacity()
            .saturating_mul(std::mem::size_of::<(usize, usize, EventKind)>());
        let outputs = self
            .midi_output_events
            .capacity()
            .saturating_mul(std::mem::size_of::<TimedEvent>());
        let trace = std::mem::size_of_val(&self.midi_trace);
        stack.saturating_add(outputs).saturating_add(trace)
    }

    /// Tail length in samples after audio input goes silent, or `None` for
    /// infinite tails (generators, synths, loopers, samplers, or feedback loops).
    pub fn tail_samples(&self) -> Option<u32> {
        self.tail_samples
    }

    /// Number of L1-reused stereo scratch buffers allocated for this compiled plan.
    pub fn scratch_pool_size(&self) -> usize {
        self.scratch_pool.len()
    }

    /// Update host transport state before processing the next audio block.
    /// Zero allocation, real-time safe.
    pub fn set_transport(&mut self, transport: TransportState) {
        self.transport = transport;
        if !transport.valid {
            self.current_transport_span = TransportSpan::inactive();
            return;
        }
        if self.tempo_map.is_some() {
            self.sync_transport_from_map();
        }
    }

    pub fn transport(&self) -> TransportState {
        self.transport
    }

    /// Attach or clear the piecewise tempo/meter map used to evaluate exact
    /// sub-block transport spans. Off-audio / between blocks; never allocates
    /// inside process.
    pub fn set_tempo_map(&mut self, map: Option<TempoMap>) {
        self.tempo_map = map;
        if self.tempo_map.is_some() && self.transport.valid {
            self.sync_transport_from_map();
        }
    }

    pub fn tempo_map(&self) -> Option<&TempoMap> {
        self.tempo_map.as_ref()
    }

    /// Set or clear the active loop region in quarter-note PPQ. Non-finite or
    /// non-increasing bounds are normalized to no loop.
    pub fn set_transport_loop_ppq(&mut self, loop_ppq: Option<(f64, f64)>) {
        self.transport_loop_ppq = loop_ppq.and_then(|(start, end)| {
            if start.is_finite() && end.is_finite() && start >= 0.0 && end > start {
                Some((start, end))
            } else {
                None
            }
        });
        if self.tempo_map.is_some() && self.transport.valid {
            self.sync_transport_from_map();
        }
    }

    /// Seek the sample-based transport cursor. When a tempo map is attached and
    /// transport is valid, immediately refreshes `transport` from the map.
    pub fn set_transport_sample(&mut self, sample: u64) {
        self.transport_sample = sample;
        if self.tempo_map.is_some() && self.transport.valid {
            self.sync_transport_from_map();
        }
    }

    pub fn transport_sample(&self) -> u64 {
        self.transport_sample
    }

    /// Transport span computed for the most recent rendered sub-span.
    pub fn transport_span(&self) -> TransportSpan {
        self.current_transport_span
    }

    fn stationary_span_at_cursor(&self) -> Option<TransportSpan> {
        let map = self.tempo_map.as_ref()?;
        let mut span = map.span_for_block(
            self.transport_sample,
            0,
            f64::from(self.sample_rate),
            self.transport_loop_ppq,
        );
        // A paused cursor is stationary even when it sits exactly on a loop
        // boundary (where the right- and left-continuous positions differ).
        span.start_bpm = map.tempo_at_ppq(span.start_ppq);
        span.end_bpm = span.start_bpm;
        span.end_ppq = span.start_ppq;
        span.loop_wrap_sample = -1;
        Some(span)
    }

    fn apply_span_start_to_transport(&mut self, span: TransportSpan) {
        if !span.valid {
            return;
        }
        self.transport.tempo_bpm = span.start_bpm;
        self.transport.ppq_position = span.start_ppq;
        self.transport.bar_start_ppq = span.bar_start_ppq;
        self.transport.time_sig_num = span.time_sig_num;
        self.transport.time_sig_den = span.time_sig_den;
    }

    fn sync_transport_from_map(&mut self) {
        if let Some(span) = self.stationary_span_at_cursor() {
            self.apply_span_start_to_transport(span);
        }
    }

    pub(super) fn compute_span_for_frames(&mut self, frames: usize) -> TransportSpan {
        self.compute_span_for_frames_at(0, frames)
    }

    pub(super) fn compute_span_for_frames_at(
        &mut self,
        sample_offset: usize,
        frames: usize,
    ) -> TransportSpan {
        let sample_rate = f64::from(self.sample_rate);
        if !self.transport.valid || self.tempo_map.is_none() {
            let mut tr = self.transport;
            if tr.valid
                && tr.playing
                && sample_offset > 0
                && tr.tempo_bpm > 0.0
                && sample_rate > 0.0
            {
                tr.ppq_position += (sample_offset as f64 / sample_rate) * (tr.tempo_bpm / 60.0);
            }
            return tr.to_span(frames, sample_rate);
        }
        let span = if self.transport.playing {
            let sample = self.transport_sample.saturating_add(sample_offset as u64);
            let loop_ppq = self.transport_loop_ppq;
            self.tempo_map
                .as_ref()
                .map(|map| map.span_for_block(sample, frames, sample_rate, loop_ppq))
                .unwrap_or_else(TransportSpan::inactive)
        } else {
            self.stationary_span_at_cursor()
                .unwrap_or_else(TransportSpan::inactive)
        };
        if sample_offset == 0 {
            self.apply_span_start_to_transport(span);
        }
        span
    }

    fn sync_transport_after_span(&mut self) {
        let span = self.current_transport_span;
        if !span.valid {
            self.sync_transport_from_map();
            return;
        }
        let ppq = span.end_ppq;
        self.transport.tempo_bpm = span.end_bpm;
        self.transport.ppq_position = ppq;
        if let Some(map) = self.tempo_map.as_ref() {
            let bar = map.bar_beat_at_ppq(ppq);
            self.transport.bar_start_ppq = bar.bar_start_ppq;
            self.transport.time_sig_num = bar.numerator;
            self.transport.time_sig_den = bar.denominator;
        }
    }

    /// Enable or disable universal opt-in zero-CPU idle sleep for bypassed/dry
    /// branches (`LinearBlend`, `AudioSwitch`, `Crossfader`, `Gain`, `FixedGain`,
    /// `Sum2`, `Mixer`) and silent finite-tail FX chains. Zero allocation.
    pub fn set_idle_sleep(&mut self, enabled: bool) {
        self.idle_sleep = enabled;
        self.demand_dirty.store(true, Ordering::Relaxed);
        if !enabled {
            self.demand_active.fill(true);
            self.node_sleeping.fill(false);
            self.node_sleep_state.fill(SLEEP_AWAKE);
            self.node_scratch_zeroed.fill(false);
            self.node_cv_zero_state.fill(0);
            self.node_output_silent.fill(false);
            self.node_silent_samples.fill(0);
            for node in &mut self.nodes {
                node.invalidate_modulated_cache();
            }
            self.modulation.invalidate_caches();
        }
    }

    pub fn idle_sleep(&self) -> bool {
        self.idle_sleep
    }

    /// Compute the active per-block [`QualityTier`] from [`Self::quality_mode`],
    /// [`Self::is_offline_rendering`], and [`Self::overload_tier`]. Zero allocations.
    #[inline]
    pub fn effective_quality_tier(&self) -> QualityTier {
        match self.quality_mode {
            QualityMode::Auto => {
                if self.offline_rendering {
                    QualityTier::Studio
                } else {
                    QualityTier::from_u8(self.overload_tier)
                }
            }
            QualityMode::Studio => QualityTier::Studio,
            QualityMode::Live => QualityTier::Live,
            QualityMode::Eco => QualityTier::Eco,
        }
    }

    /// Sync all `VoiceAllocator` voice caps to the current effective quality tier without allocation.
    fn sync_effective_quality_tier(&mut self, prev_tier: QualityTier) {
        let effective = self.effective_quality_tier();
        let tier_u8 = effective.as_u8();
        let mut shed_any = false;
        for alloc_idx in 0..self.nodes.len() {
            let mut shed_mask = [0u64; 4];
            let shed = match &mut self.nodes[alloc_idx].kernel {
                Kernel::VoiceAllocator(alloc) => {
                    alloc.set_overload_tier_with_mask(tier_u8, &mut shed_mask)
                }
                _ => false,
            };
            if shed {
                shed_any = true;
                for node in &mut self.nodes {
                    if let Some((owner, voice_idx)) = node.voice_owner
                        && owner == alloc_idx
                        && voice_idx < 256
                        && (shed_mask[voice_idx / 64] & (1u64 << (voice_idx % 64))) != 0
                    {
                        if let Kernel::AdsrEnvelope(env) = &mut node.kernel {
                            env.reset();
                        }
                        node.invalidate_modulated_cache();
                    }
                }
            }
        }
        if prev_tier != effective || shed_any {
            self.demand_dirty.store(true, Ordering::Relaxed);
        }
    }

    /// Set the user-selected quality mode (`0` = Auto, `1` = Studio, `2` = Live, `3` = Eco),
    /// recomputing the effective tier and syncing `VoiceAllocator` caps cleanly. Zero allocations.
    pub fn set_quality_mode(&mut self, mode: u8) {
        let prev_tier = self.effective_quality_tier();
        self.quality_mode = QualityMode::from_u8(mode);
        self.sync_effective_quality_tier(prev_tier);
    }

    #[inline]
    pub fn quality_mode(&self) -> QualityMode {
        self.quality_mode
    }

    /// Mark whether the host is rendering offline (DAW bounce/freeze). When `quality_mode` is
    /// [`QualityMode::Auto`], offline rendering forces [`QualityTier::Studio`] and restores full
    /// voice ceilings immediately. Zero allocations.
    pub fn set_offline_rendering(&mut self, offline: bool) {
        let prev_tier = self.effective_quality_tier();
        self.offline_rendering = offline;
        self.sync_effective_quality_tier(prev_tier);
    }

    #[inline]
    pub fn is_offline_rendering(&self) -> bool {
        self.offline_rendering
    }

    /// Snapshot current quality mode, effective tier, offline status, voice cap activity, and
    /// degradation flags without allocation.
    pub fn quality_report(&self) -> QualityReport {
        let effective_tier = self.effective_quality_tier();
        let voice_cap_active = self.nodes.iter().any(|node| {
            matches!(
                &node.kernel,
                Kernel::VoiceAllocator(alloc) if alloc.effective_voice_cap() < alloc.voices()
            )
        });
        let mut degradation_flags = 0u32;
        if voice_cap_active {
            degradation_flags |= QUALITY_FLAG_VOICE_CAP;
        }
        if effective_tier != QualityTier::Studio {
            degradation_flags |= QUALITY_FLAG_NODE_SCALING;
        }
        QualityReport {
            mode: self.quality_mode,
            effective_tier,
            offline: self.offline_rendering,
            overload_tier: self.overload_tier,
            voice_cap_active,
            degradation_flags,
        }
    }

    /// Set the RT-safe overload degradation tier (`0` = full polyphony, `1` = soft
    /// degrade, `2` = overload shedding). Clamped to `0..=2`, zero allocations or
    /// locks. Respects [`Self::quality_mode`] and [`Self::is_offline_rendering`].
    pub fn set_overload_tier(&mut self, tier: u8) {
        let prev_tier = self.effective_quality_tier();
        let clamped = tier.min(2);
        let changed = self.overload_tier != clamped;
        self.overload_tier = clamped;
        self.sync_effective_quality_tier(prev_tier);
        if changed {
            self.demand_dirty.store(true, Ordering::Relaxed);
        }
    }

    pub fn overload_tier(&self) -> u8 {
        self.overload_tier
    }

    /// Resolve the voice lane index currently tracking CLAP `note_id` across active
    /// `VoiceAllocator` nodes. Zero allocations, real-time safe.
    pub fn voice_for_note_id(&self, note_id: i32) -> Option<usize> {
        if note_id < 0 {
            return None;
        }
        for node in &self.nodes {
            if let Kernel::VoiceAllocator(alloc) = &node.kernel
                && let Some(voice) = alloc.voice_for_note_id(note_id)
            {
                return Some(voice);
            }
        }
        None
    }

    /// Associate CLAP `note_id` with the matching active voice lane for `(channel, note)` across
    /// `VoiceAllocator` nodes. Returns the first matched voice lane index. Zero allocations.
    pub fn record_note_on_id(&mut self, channel: u8, note: u8, note_id: i32) -> Option<usize> {
        if note_id < 0 {
            return None;
        }
        let mut matched = None;
        for node in &mut self.nodes {
            if let Kernel::VoiceAllocator(alloc) = &mut node.kernel
                && let Some(voice) = alloc.record_note_on_id(channel, note, note_id)
                && matched.is_none()
            {
                matched = Some(voice);
            }
        }
        matched
    }

    /// Clear `note_id` from any `VoiceAllocator` voice lane holding it. Zero allocations.
    pub fn clear_note_id(&mut self, note_id: i32) {
        if note_id < 0 {
            return;
        }
        for node in &mut self.nodes {
            if let Kernel::VoiceAllocator(alloc) = &mut node.kernel {
                alloc.clear_note_id(note_id);
            }
        }
    }

    /// Return `(allocator_node_id, voice_lane_index)` when `node_id` is exclusively owned by a
    /// single polyphonic voice lane. Zero allocations.
    pub fn node_voice_lane(&self, node_id: NodeId) -> Option<(NodeId, usize)> {
        let idx = self.find_node(node_id)?;
        let (alloc_idx, voice_idx) = self.nodes[idx].voice_owner?;
        Some((self.nodes[alloc_idx].id, voice_idx))
    }

    /// Apply a non-destructive additive parameter modulation offset to `(node_id, param_id)`.
    /// Authored base values reported by [`Self::parameter_target`] remain unchanged. Setting
    /// `offset == 0.0` clears any existing offset and restores the base value. Zero allocations.
    pub fn set_node_param_offset(&mut self, node_id: NodeId, param_id: u32, offset: f32) -> bool {
        let Some(node_idx) = self.find_node(node_id) else {
            return false;
        };
        let ok = self.param_offsets.set_offset(
            node_idx,
            param_id,
            offset,
            &mut self.nodes,
            &mut self.modulation,
        );
        if ok {
            self.demand_dirty.store(true, Ordering::Relaxed);
        }
        ok
    }

    /// Clear a single per-node additive parameter offset and restore its base value. Zero allocations.
    pub fn clear_node_param_offset(&mut self, node_id: NodeId, param_id: u32) -> bool {
        let Some(node_idx) = self.find_node(node_id) else {
            return false;
        };
        let cleared = self.param_offsets.clear_offset(
            node_idx,
            param_id,
            &mut self.nodes,
            &mut self.modulation,
        );
        if cleared {
            self.demand_dirty.store(true, Ordering::Relaxed);
        }
        cleared
    }

    /// Clear all active per-node additive parameter offsets and restore base values. Zero allocations.
    pub fn clear_node_param_offsets(&mut self) {
        if self.param_offsets.len() == 0 {
            return;
        }
        self.param_offsets
            .clear_all(&mut self.nodes, &mut self.modulation);
        self.demand_dirty.store(true, Ordering::Relaxed);
    }

    /// Read the active per-node additive parameter offset for `(node_id, param_id)` (`0.0` if none).
    #[inline]
    pub fn node_param_offset(&self, node_id: NodeId, param_id: u32) -> f32 {
        let Some(node_idx) = self.find_node(node_id) else {
            return 0.0;
        };
        self.param_offsets.offset_for(node_idx, param_id)
    }

    /// Classify whether `(node_id, local_id)` directly or via a `ControlValue` fanout drives a
    /// demand-gated gain or linear-blend parameter that benefits from silent pre-warm.
    pub fn morph_prewarm_kind(
        &self,
        node_id: NodeId,
        local_id: u32,
    ) -> crate::morph::MorphPreWarmKind {
        use crate::morph::MorphPreWarmKind;
        let Some(idx) = self.find_node(node_id) else {
            return MorphPreWarmKind::None;
        };
        let direct = Self::kernel_prewarm_kind(&self.nodes[idx].kernel, local_id);
        if direct != MorphPreWarmKind::None {
            return direct;
        }
        if matches!(self.nodes[idx].kernel, Kernel::ControlValue { .. }) && local_id == 0 {
            const MAX_HOPS: u8 = 4;
            const QUEUE_CAP: usize = 32;
            let mut queue = [(0usize, 0u8); QUEUE_CAP];
            let mut visited = [usize::MAX; QUEUE_CAP];
            let mut q_head = 0usize;
            let mut q_tail = 0usize;
            let mut vis_len = 0usize;
            queue[q_tail] = (idx, 0);
            q_tail += 1;
            visited[vis_len] = idx;
            vis_len += 1;

            let mut found = MorphPreWarmKind::None;
            while q_head < q_tail {
                let (cur_idx, depth) = queue[q_head];
                q_head += 1;
                for (dst_idx, dst) in self.nodes.iter().enumerate() {
                    if !dst.active {
                        continue;
                    }
                    for (slot, &(dst_param_id, _)) in dst.parameter_ports.iter().enumerate() {
                        if dst
                            .sources
                            .get(dst.signal_inputs + slot)
                            .is_some_and(|src| *src == Some((cur_idx, 0)))
                        {
                            match Self::kernel_prewarm_kind(&dst.kernel, dst_param_id) {
                                MorphPreWarmKind::LinearBlend => {
                                    return MorphPreWarmKind::LinearBlend;
                                }
                                MorphPreWarmKind::Gain => found = MorphPreWarmKind::Gain,
                                MorphPreWarmKind::None => {}
                            }
                        }
                    }
                    if depth < MAX_HOPS
                        && let Kernel::CvMath(math) = &dst.kernel
                    {
                        let op = math.target_parameter(0).unwrap_or(-1.0).round() as i32;
                        if matches!(op, 0 | 1 | 2 | 4 | 5 | 6)
                            && dst
                                .sources
                                .iter()
                                .take(dst.signal_inputs)
                                .any(|src| *src == Some((cur_idx, 0)))
                            && !visited[..vis_len].contains(&dst_idx)
                            && q_tail < QUEUE_CAP
                            && vis_len < QUEUE_CAP
                        {
                            visited[vis_len] = dst_idx;
                            vis_len += 1;
                            queue[q_tail] = (dst_idx, depth + 1);
                            q_tail += 1;
                        }
                    }
                }
            }
            return found;
        }
        MorphPreWarmKind::None
    }

    fn kernel_prewarm_kind(kernel: &Kernel, local_id: u32) -> crate::morph::MorphPreWarmKind {
        use crate::morph::MorphPreWarmKind;
        match kernel {
            Kernel::Gain { .. } | Kernel::FixedGain { .. } if local_id == 0 => {
                MorphPreWarmKind::Gain
            }
            Kernel::LinearBlend { .. } if local_id == 0 => MorphPreWarmKind::LinearBlend,
            Kernel::Mixer(_)
                if local_id == 0
                    || matches!(
                        crate::parameter_catalog::mixer_input_for_parameter(local_id),
                        Some((_, false))
                    ) =>
            {
                MorphPreWarmKind::Gain
            }
            _ => MorphPreWarmKind::None,
        }
    }

    /// Borrow the active RT [`crate::morph::MorphBank`] at slot `0`, if any.
    #[inline]
    pub fn morph_bank(&self) -> Option<&crate::morph::MorphBank> {
        self.morph_bank_at(0)
    }

    /// Borrow the active RT [`crate::morph::MorphBank`] at `slot` (`0..MAX_MORPH_BANKS`), if any.
    #[inline]
    pub fn morph_bank_at(&self, slot: usize) -> Option<&crate::morph::MorphBank> {
        self.morph_banks.get(slot).and_then(|s| s.bank.as_ref())
    }

    /// Mutably borrow the active RT [`crate::morph::MorphBank`] at slot `0`, if any.
    #[inline]
    pub fn morph_bank_mut(&mut self) -> Option<&mut crate::morph::MorphBank> {
        self.morph_bank_mut_at(0)
    }

    /// Mutably borrow the active RT [`crate::morph::MorphBank`] at `slot`, if any.
    #[inline]
    pub fn morph_bank_mut_at(&mut self, slot: usize) -> Option<&mut crate::morph::MorphBank> {
        self.morph_banks.get_mut(slot).and_then(|s| s.bank.as_mut())
    }

    /// Check whether installing `candidate` into `slot` would target any `(NodeId, ParamId)`
    /// or modulation route slot already owned by another active morph bank slot.
    pub fn morph_target_overlap(
        &self,
        slot: usize,
        candidate: &crate::morph::MorphBank,
    ) -> Option<(usize, NodeId, u32)> {
        for (other_slot, entry) in self.morph_banks.iter().enumerate() {
            if other_slot == slot {
                continue;
            }
            let Some(other) = entry.bank.as_ref() else {
                continue;
            };
            for p in candidate.params() {
                if other
                    .params()
                    .iter()
                    .any(|op| op.node == p.node && op.local_id == p.local_id)
                {
                    return Some((other_slot, p.node, p.local_id));
                }
            }
            for r in candidate.mod_routes() {
                if other
                    .mod_routes()
                    .iter()
                    .any(|or| or.route_slot == r.route_slot)
                {
                    return Some((other_slot, 0, r.route_slot as u32));
                }
            }
        }
        None
    }

    /// Remove any modulation route slots owned by `previous` that are not carried over by
    /// `next` or any other active morph bank slot (zero heap allocations, audio-thread safe).
    /// Permanent/live routes in other slots are never touched.
    fn retire_removed_morph_bank_routes(
        &mut self,
        slot: usize,
        previous: &crate::morph::MorphBank,
        next: Option<&crate::morph::MorphBank>,
    ) {
        if previous.mod_routes().is_empty() {
            return;
        }
        let mut keep = [false; MAX_MOD_ROUTES];
        if let Some(next_bank) = next {
            for route in next_bank.mod_routes() {
                if route.route_slot < MAX_MOD_ROUTES {
                    keep[route.route_slot] = true;
                }
            }
        }
        for (other_slot, entry) in self.morph_banks.iter().enumerate() {
            if other_slot == slot {
                continue;
            }
            if let Some(other_bank) = entry.bank.as_ref() {
                for route in other_bank.mod_routes() {
                    if route.route_slot < MAX_MOD_ROUTES {
                        keep[route.route_slot] = true;
                    }
                }
            }
        }
        for route in previous.mod_routes() {
            if route.route_slot < MAX_MOD_ROUTES && !keep[route.route_slot] {
                self.remove_mod_route(route.route_slot);
            }
        }
    }

    /// Install or replace the active RT [`crate::morph::MorphBank`] at slot `0`.
    ///
    /// Returns `Ok(displaced)` on success or `Err(MorphBankReplaceError)` carrying the
    /// rejected candidate bank back by value so RT callers can retire it off the audio thread.
    #[inline]
    #[allow(clippy::result_large_err)] // Audio-thread safe: returns rejected MorphBank by value without boxing/allocating.
    pub fn replace_morph_bank(
        &mut self,
        bank: Option<crate::morph::MorphBank>,
    ) -> Result<Option<crate::morph::MorphBank>, MorphBankReplaceError> {
        self.replace_morph_bank_at(0, bank)
    }

    /// Install or replace the active RT [`crate::morph::MorphBank`] at `slot` (`0..MAX_MORPH_BANKS`).
    ///
    /// Validates `slot` bounds and cross-slot `(NodeId, ParamId)` / modulation-route
    /// ownership atomically at this boundary. On success returns `Ok(prev)` (the displaced
    /// bank, if any). On rejection returns `Err(MorphBankReplaceError { bank, reason })`
    /// carrying the candidate untouched so RT callers can retire it off the audio thread
    /// without dropping inside an audio callback.
    #[inline]
    #[allow(clippy::result_large_err)] // Audio-thread safe: returns rejected MorphBank by value without boxing/allocating.
    pub fn replace_morph_bank_at(
        &mut self,
        slot: usize,
        bank: Option<crate::morph::MorphBank>,
    ) -> Result<Option<crate::morph::MorphBank>, MorphBankReplaceError> {
        if slot >= MAX_MORPH_BANKS {
            return Err(MorphBankReplaceError {
                bank,
                reason: MorphBankRejectReason::SlotOutOfRange { slot },
            });
        }
        if let Some(ref next_bank) = bank
            && let Some((conflicting_slot, node_id, param_id)) =
                self.morph_target_overlap(slot, next_bank)
        {
            return Err(MorphBankReplaceError {
                bank,
                reason: MorphBankRejectReason::TargetOverlap {
                    conflicting_slot,
                    node_id,
                    param_id,
                },
            });
        }
        let prev = std::mem::replace(&mut self.morph_banks[slot].bank, bank);
        if let Some(old_bank) = &prev {
            let next_ref = self.morph_banks[slot].bank.take();
            self.retire_removed_morph_bank_routes(slot, old_bank, next_ref.as_ref());
            self.morph_banks[slot].bank = next_ref;
        }
        self.demand_dirty.store(true, Ordering::Relaxed);
        Ok(prev)
    }

    /// Install or clear the active RT [`crate::morph::MorphBank`] at slot `0` (off-audio convenience).
    #[inline]
    pub fn set_morph_bank(&mut self, bank: Option<crate::morph::MorphBank>) {
        let _ = self.replace_morph_bank(bank);
    }

    /// Install or clear the active RT [`crate::morph::MorphBank`] at `slot` (`0..MAX_MORPH_BANKS`).
    #[inline]
    pub fn set_morph_bank_at(&mut self, slot: usize, bank: Option<crate::morph::MorphBank>) {
        let _ = self.replace_morph_bank_at(slot, bank);
    }

    /// Temporarily take the active [`crate::morph::MorphBank`] at slot `0` out of the plan.
    #[inline]
    pub fn take_morph_bank(&mut self) -> Option<crate::morph::MorphBank> {
        self.morph_banks[0].bank.take()
    }

    /// Read the active `(morphX, morphY)` axis binding at slot `0`, if any.
    #[inline]
    pub fn morph_binding(&self) -> Option<crate::morph::MorphAxisBinding> {
        self.morph_binding_at(0)
    }

    /// Read the active `(morphX, morphY)` axis binding at `slot`, if any.
    #[inline]
    pub fn morph_binding_at(&self, slot: usize) -> Option<crate::morph::MorphAxisBinding> {
        self.morph_banks.get(slot).and_then(|s| s.binding)
    }

    /// Bind or clear `(morphX, morphY)` graph parameters for slot `0`.
    #[inline]
    pub fn set_morph_binding(&mut self, binding: Option<crate::morph::MorphAxisBinding>) {
        self.set_morph_binding_at(0, binding);
    }

    /// Bind or clear `(morphX, morphY)` graph parameters for `slot` (`0..MAX_MORPH_BANKS`).
    #[inline]
    pub fn set_morph_binding_at(
        &mut self,
        slot: usize,
        binding: Option<crate::morph::MorphAxisBinding>,
    ) {
        if let Some(entry) = self.morph_banks.get_mut(slot) {
            entry.binding = binding;
            self.demand_dirty.store(true, Ordering::Relaxed);
        }
    }

    /// Snapshot current RT morph telemetry for slot `0` (zero allocations).
    #[inline]
    pub fn morph_telemetry(&self) -> crate::morph::MorphTelemetrySnapshot {
        self.morph_telemetry_at(0)
    }

    /// Snapshot current RT morph telemetry for `slot` (`0..MAX_MORPH_BANKS`, zero allocations).
    #[inline]
    pub fn morph_telemetry_at(&self, slot: usize) -> crate::morph::MorphTelemetrySnapshot {
        let Some(entry) = self.morph_banks.get(slot) else {
            return crate::morph::MorphTelemetrySnapshot::default();
        };
        let active = entry.binding.is_some_and(|bind| bind.active);
        entry
            .bank
            .as_ref()
            .map_or_else(crate::morph::MorphTelemetrySnapshot::default, |bank| {
                bank.telemetry_snapshot(active)
            })
    }

    /// Read the effective post-modulation value for a bound morph axis parameter
    /// (`ModulationTable` target effective -> direct CV-wired kernel value ->
    /// authored base + `param_offsets`). Zero heap allocations.
    #[inline]
    fn effective_morph_axis(&self, node: NodeId, parameter: u32) -> Option<f32> {
        if let Some((eff_l, eff_r)) = self.modulation.target_effective(node, parameter) {
            return Some(0.5 * (eff_l + eff_r));
        }
        let index = self.find_node(node)?;
        let entry = &self.nodes[index];
        if let Some(slot) = entry.parameter_port_slot(parameter)
            && entry.sources[entry.signal_inputs + slot].is_some()
            && let Some(actual) = entry.kernel.target_parameter(parameter)
        {
            return Some(actual);
        }
        let base = self.parameter_target(node, parameter)?;
        Some(base + self.param_offsets.offset_for(index, parameter))
    }

    /// Evaluate every active bound `MorphBank` slot (`0..MAX_MORPH_BANKS`) in deterministic
    /// ascending slot order once per block. Zero heap allocations, zero locks.
    #[inline]
    pub(super) fn step_bound_morph(&mut self, frames: usize) -> bool {
        let mut any_active = false;
        for entry in &self.morph_banks {
            if entry.bank.is_some() && entry.binding.is_some_and(|b| b.active) {
                any_active = true;
                break;
            }
        }
        if !any_active {
            return false;
        }
        if self.idle_sleep && self.demand_dirty.swap(false, Ordering::Relaxed) {
            self.compute_demand_active();
        }
        self.modulation.apply_if_needed(
            &mut self.nodes,
            self.idle_sleep,
            &self.demand_active,
            &self.param_offsets,
        );
        let sample_rate = self.sample_rate;
        let mut any_applied = false;
        for slot in 0..MAX_MORPH_BANKS {
            let Some(binding) = self.morph_banks[slot].binding else {
                continue;
            };
            if !binding.active || self.morph_banks[slot].bank.is_none() {
                continue;
            }
            let Some(raw_x) = self.effective_morph_axis(binding.x_node, binding.x_param) else {
                continue;
            };
            let raw_y = if binding.y_node != 0 {
                self.effective_morph_axis(binding.y_node, binding.y_param)
                    .unwrap_or(binding.y_min)
            } else {
                0.0
            };
            let nx = binding.normalize_x(raw_x);
            let ny = binding.normalize_y(raw_y);
            let Some(mut bank) = self.morph_banks[slot].bank.take() else {
                continue;
            };
            any_applied |=
                bank.evaluate_and_apply((nx, ny), frames, sample_rate, false, self, None);
            self.morph_banks[slot].bank = Some(bank);
        }
        any_applied
    }

    /// Decode and install a `resource::MORPH_BANK` payload into `slot` (`0..MAX_MORPH_BANKS`).
    /// Rejects uploads that target any `(NodeId, ParamId)` or modulation route slot already
    /// owned by another active concurrent morph slot.
    pub(super) fn install_morph_resource_at(
        &mut self,
        slot: usize,
        meta: &[f32],
        data: &[f32],
    ) -> bool {
        if slot >= MAX_MORPH_BANKS {
            return false;
        }
        let Some((mut next_bank, binding)) =
            crate::morph::MorphBank::from_resource_payload(meta, data, self)
        else {
            return false;
        };
        if self.morph_target_overlap(slot, &next_bank).is_some() {
            return false;
        }
        if let Some(prev) = &self.morph_banks[slot].bank {
            next_bank.carry_state_from(prev);
        }
        let _ = self.replace_morph_bank_at(slot, Some(next_bank));
        if let Some(bind) = binding {
            self.morph_banks[slot].binding = Some(bind);
        }
        true
    }

    #[inline]
    fn parse_morph_slot(raw: Option<&f32>) -> Option<usize> {
        let Some(&v) = raw else {
            return Some(0);
        };
        if !v.is_finite() || v < 0.0 {
            return None;
        }
        let idx = v.round() as usize;
        (idx < MAX_MORPH_BANKS).then_some(idx)
    }

    /// Handle RT-safe `graph_cmd::MORPH_*` commands dispatched to `NodeId(0)`.
    pub(super) fn apply_morph_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        use manifold_node::graph_cmd;
        match opcode {
            graph_cmd::MORPH_BIND_AXES => {
                if args.is_empty() || !args.iter().all(|v| v.is_finite()) {
                    return false;
                }
                let x_node = args[0].round().max(0.0) as u64;
                if x_node == 0 {
                    let Some(slot) = Self::parse_morph_slot(args.get(1)) else {
                        return false;
                    };
                    self.morph_banks[slot].binding = None;
                    self.demand_dirty.store(true, Ordering::Relaxed);
                    return true;
                }
                if args.len() < 8 {
                    return false;
                }
                let Some(slot) = Self::parse_morph_slot(args.get(10)) else {
                    return false;
                };
                let x_param = args[1].round().max(0.0) as u32;
                let x_min = args[2];
                let x_max = args[3];
                let y_node = args[4].round().max(0.0) as u64;
                let y_param = args[5].round().max(0.0) as u32;
                let y_min = args[6];
                let y_max = args[7];
                let Some(binding) = crate::morph::MorphAxisBinding::new_2d(
                    x_node, x_param, x_min, x_max, y_node, y_param, y_min, y_max,
                ) else {
                    return false;
                };
                self.morph_banks[slot].binding = Some(binding);
                self.demand_dirty.store(true, Ordering::Relaxed);
                if let Some(bank) = &mut self.morph_banks[slot].bank {
                    if let Some(&ms) = args.get(8) {
                        bank.set_smoothing_ms(ms);
                    }
                    if let Some(&prewarm) = args.get(9) {
                        bank.set_prewarm_enabled(prewarm >= 0.5);
                    }
                }
                true
            }
            graph_cmd::MORPH_MOVE_SITE => {
                if args.len() < 3 || !args[..3].iter().all(|v| v.is_finite()) || args[0] < 0.0 {
                    return false;
                }
                let Some(slot) = Self::parse_morph_slot(args.get(3)) else {
                    return false;
                };
                let index = args[0].round() as usize;
                self.morph_banks[slot]
                    .bank
                    .as_mut()
                    .is_some_and(|bank| bank.move_voronoi_site_at(index, args[1], args[2]))
            }
            graph_cmd::MORPH_SET_LOCK => {
                if args.len() < 3 || !args.iter().all(|v| v.is_finite()) {
                    return false;
                }
                let (triples_slice, slot) = if args.len().is_multiple_of(3) {
                    (args, 0usize)
                } else if args.len() >= 4 && (args.len() - 1).is_multiple_of(3) {
                    let Some(slot) = Self::parse_morph_slot(args.last()) else {
                        return false;
                    };
                    (&args[..args.len() - 1], slot)
                } else {
                    return false;
                };
                let Some(bank) = &mut self.morph_banks[slot].bank else {
                    return false;
                };
                let mut any = false;
                for chunk in triples_slice.as_chunks::<3>().0 {
                    if chunk[0] < 0.0 || chunk[1] < 0.0 || chunk[2] < 0.0 {
                        continue;
                    }
                    let node = chunk[0].round() as u64;
                    let param = chunk[1].round() as u32;
                    let flags = chunk[2].round() as u32;
                    let locked = (flags & 1) != 0;
                    let protected = (flags & 2) != 0;
                    any |= bank.set_param_locked(node, param, locked);
                    any |= bank.set_param_protected(node, param, protected);
                }
                any
            }
            graph_cmd::MORPH_CLEAR_LOCKS => {
                let Some(slot) = Self::parse_morph_slot(args.get(2)) else {
                    return false;
                };
                let Some(bank) = &mut self.morph_banks[slot].bank else {
                    return false;
                };
                let clear_locked = args.first().is_none_or(|&v| v >= 0.5);
                let clear_protected = args.get(1).is_none_or(|&v| v >= 0.5);
                bank.clear_locks(clear_locked, clear_protected);
                true
            }
            graph_cmd::MORPH_SET_QUALITY_TIER => {
                if args.is_empty() || !args[0].is_finite() {
                    return false;
                }
                let Some(slot) = Self::parse_morph_slot(args.get(1)) else {
                    return false;
                };
                let Some(bank) = &mut self.morph_banks[slot].bank else {
                    return false;
                };
                let raw = args[0].round() as i32;
                if raw < 0 {
                    bank.set_quality_tier_override(None);
                } else {
                    bank.set_quality_tier_override(Some(QualityTier::from_u8(raw.min(2) as u8)));
                }
                true
            }
            graph_cmd::MORPH_SET_SMOOTHING => {
                if args.is_empty() || !args[0].is_finite() {
                    return false;
                }
                let Some(slot) = Self::parse_morph_slot(args.get(2)) else {
                    return false;
                };
                let Some(bank) = &mut self.morph_banks[slot].bank else {
                    return false;
                };
                bank.set_smoothing_ms(args[0]);
                if let Some(&prewarm) = args.get(1)
                    && prewarm.is_finite()
                {
                    bank.set_prewarm_enabled(prewarm >= 0.5);
                }
                true
            }
            graph_cmd::MORPH_CLEAR => {
                if let Some(&raw) = args.first()
                    && raw.is_finite()
                    && raw < 0.0
                {
                    for slot in 0..MAX_MORPH_BANKS {
                        self.morph_banks[slot].binding = None;
                        let _ = self.replace_morph_bank_at(slot, None);
                    }
                    return true;
                }
                let Some(slot) = Self::parse_morph_slot(args.first()) else {
                    return false;
                };
                self.morph_banks[slot].binding = None;
                let _ = self.replace_morph_bank_at(slot, None);
                true
            }
            _ => false,
        }
    }

    /// Count of compiled nodes currently sleeping at 0% CPU.
    pub fn sleeping_node_count(&self) -> usize {
        self.node_sleeping.iter().filter(|&&s| s).count()
    }

    /// MIDI events emitted by [`NodeKind::MidiOutput`] nodes during the most
    /// recent `process*` block, in timestamp order. Cleared at the start of
    /// each block. Zero heap allocation.
    pub fn midi_output_events(&self) -> &[TimedEvent] {
        &self.midi_output_events
    }

    /// Replace the block's accumulated [`NodeKind::MidiOutput`] buffer from
    /// caller-owned preallocated storage (used by multi-span automation loops
    /// to preserve earlier sub-span MIDI output with block-relative offsets).
    /// Zero heap allocation; truncates cleanly at [`MIDI_OUTPUT_CAPACITY`].
    pub fn replace_midi_output_events(&mut self, events: &[TimedEvent]) {
        self.midi_output_events.clear();
        let take = events.len().min(MIDI_OUTPUT_CAPACITY);
        self.midi_output_events.extend_from_slice(&events[..take]);
    }

    #[inline]
    pub(super) fn advance_transport(&mut self, frames: usize) {
        if !(self.transport.valid && self.transport.playing) {
            return;
        }
        if self.tempo_map.is_some() {
            self.transport_sample = self.transport_sample.saturating_add(frames as u64);
            self.sync_transport_after_span();
            return;
        }
        if self.transport.tempo_bpm.is_finite() && self.transport.tempo_bpm > 0.0 {
            let seconds = frames as f64 / f64::from(self.sample_rate);
            self.transport.ppq_position += seconds * (self.transport.tempo_bpm / 60.0);
        }
    }

    /// Commit already-validated `self.node_latencies` into every active node's
    /// preallocated PDC delay aligners and refresh `latency_samples` and
    /// `tail_samples`. Callers must validate aligner capacities before mutating
    /// graph state so failed route edits remain strictly transactional.
    pub(super) fn commit_validated_latencies_and_tail(&mut self, path_tail: &mut [u64]) {
        for index in 0..self.nodes.len() {
            if !self.nodes[index].active {
                continue;
            }
            let mut arrival = 0usize;
            for (port, signal) in self.nodes[index].input_signals.iter().enumerate() {
                if matches!(*signal, SignalKind::Audio | SignalKind::Ambisonics)
                    && let Some((src, _)) = self.nodes[index].sources[port]
                {
                    arrival = arrival.max(self.node_latencies[src]);
                }
            }
            let node = &mut self.nodes[index];
            for port in 0..node.input_aligners.len() {
                if matches!(
                    node.input_signals[port],
                    SignalKind::Audio | SignalKind::Ambisonics
                ) && let Some(aligner) = node.input_aligners[port].as_mut()
                {
                    let delay = match node.sources[port] {
                        Some((src, _)) => arrival.saturating_sub(self.node_latencies[src]),
                        None => 0,
                    };
                    let ok = aligner.set_delay(delay);
                    debug_assert!(ok);
                }
            }
        }
        self.latency_samples = if let Some(io) = &mut self.io {
            io.output_pdc.commit(&io.outputs, &self.node_latencies);
            io.outputs
                .iter()
                .flatten()
                .map(|&(node, _, _)| self.node_latencies[node])
                .max()
                .unwrap_or(0)
        } else if let Some(output) = self.output_index {
            self.node_latencies[output]
        } else {
            0
        };
        self.tail_samples = self.compute_active_tail_samples(path_tail);
    }

    #[cfg(test)]
    pub(crate) fn assert_scheduling_invariants(&self) {
        for (dst, node) in self.nodes.iter().enumerate() {
            assert_eq!(
                self.find_node(node.id),
                Some(dst),
                "id_to_index mismatch for node {}",
                node.id
            );
            if matches!(node.kernel, Kernel::CvFeedback) {
                continue;
            }
            for (port, edge) in node.sources.iter().enumerate() {
                if let Some((src, out_port)) = *edge {
                    assert!(
                        src < dst,
                        "topological order violation: node {} (idx {dst}) port {port} reads from node {} (idx {src})",
                        node.id,
                        self.nodes[src].id
                    );
                    assert!(
                        out_port < self.nodes[src].output_signals.len(),
                        "invalid output port {out_port} on source node {}",
                        self.nodes[src].id
                    );
                }
            }
        }
        if let Some(out) = self.output_index {
            assert!(out < self.nodes.len());
            assert!(matches!(self.nodes[out].kernel, Kernel::Output));
        }
        if let Some(io) = &self.io {
            for &(node_idx, _, _) in io.outputs.iter().flatten() {
                assert!(node_idx < self.nodes.len());
            }
        }
    }

    fn compute_active_tail_samples(&self, path_tail: &mut [u64]) -> Option<u32> {
        let sr = self.sample_rate.max(1.0) as f64;
        let mut max_tail: u64 = self.latency_samples as u64;
        let nodes = &self.nodes;
        let feeds_audio = |src_idx: usize| -> bool {
            nodes.iter().any(|consumer| {
                consumer.active
                    && consumer.sources.iter().enumerate().any(|(port, source)| {
                        source.is_some_and(|(s, _)| s == src_idx)
                            && matches!(
                                consumer.input_signals.get(port),
                                Some(SignalKind::Audio | SignalKind::Ambisonics)
                            )
                    })
            })
        };
        // The patch transaction temporarily owns RouteScratch. Its prepared
        // tail workspace must travel with the transaction as well.
        path_tail.fill(0);
        for (idx, node) in nodes.iter().enumerate() {
            if !node.active {
                continue;
            }
            let own: u64 = match &node.kernel {
                Kernel::Oscillator(_) | Kernel::NoiseGenerator(_) => {
                    if feeds_audio(idx) {
                        return None;
                    }
                    0
                }
                Kernel::VoiceSynth(_)
                | Kernel::FeedbackZone(_)
                | Kernel::FeedbackSend(_)
                | Kernel::FeedbackReturn(_)
                | Kernel::CvFeedback => return None,
                Kernel::Delay(d) => {
                    ((f64::from(d.max_delay_ms()) * 0.001 * sr) * 4.0).ceil() as u64
                }
                Kernel::AdsrEnvelope(_) | Kernel::AdEnvelope(_) => (sr * 2.0).ceil() as u64,
                Kernel::Custom { .. } => node.kernel.custom_tail_samples().map(u64::from)?,
                _ => 0,
            };
            let mut upstream = 0u64;
            for (port, source) in node.sources.iter().enumerate() {
                if let Some((src, _)) = *source
                    && src < idx
                    && nodes[src].active
                    && matches!(
                        node.input_signals.get(port),
                        Some(SignalKind::Audio | SignalKind::Ambisonics)
                    )
                {
                    let delay = node.input_aligners[port]
                        .as_ref()
                        .map_or(0, |a| a.delay as u64);
                    upstream = upstream.max(path_tail[src].saturating_add(delay));
                }
            }
            let total = upstream.saturating_add(own);
            path_tail[idx] = total;
            if total > max_tail {
                max_tail = total;
            }
        }
        if let Some(io) = &self.io {
            max_tail = max_tail.max(io.output_pdc.tail(&io.outputs, path_tail));
        }
        Some(max_tail.min(i32::MAX as u64 - 1) as u32)
    }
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
    candidate_active: Vec<bool>,
    candidate_latencies: Vec<usize>,
    tail_scratch: Vec<u64>,
    /// Preallocated adjacency list (O(V + E) Kahn sort without audio-thread allocations).
    adj_head: Vec<usize>,
    adj_to: Vec<usize>,
    adj_next: Vec<usize>,
}

#[cfg(test)]
mod tests;
