//! Lightweight, zero-bloat DSP node contract and `manifold-node-v1` dynamic module ABI.
//!
//! External custom DSP crates and modular Manifold node packs depend ONLY on
//! `manifold-node` (not the full `manifold-core` graph runtime), keeping compiled
//! `.wasm` node modules small and fast to build with stable Rust.

pub mod custom_node;
pub mod dsp_math;
pub mod events;
pub mod node_abi;
pub mod oversample;
pub mod param_scale;
#[cfg(not(target_arch = "wasm32"))]
pub mod presentation;
pub mod protocol;
pub mod simd;
pub mod tempo_map;

/// Resource kinds accepted by [`CustomNode::receive_resource`] and
/// [`CustomNode::export_resource`].
pub mod resource {
    /// Interleaved stereo PCM: `data` = `[l0, r0, l1, r1, ...]` (the layout of
    /// project `pcmF32Base64` assets and every official sampler/looper pack),
    /// `meta[0]` = source sample rate in Hz.
    pub const STEREO_PCM: u32 = 1;
    /// Harmonic partial table: `data` = packed `[freq_ratio, amp, phase, detune, ...]`,
    /// `meta[0]` = fundamental Hz, `meta[1]` = target index.
    pub const PARTIAL_SET: u32 = 2;
    /// Prepared temporal partial frames: `meta[0]` = frame count, `data` = packed frames.
    pub const TEMPORAL_FRAMES: u32 = 3;
    /// Raw temporal partial frames + recipe: `meta[0]` = frame count, `meta[1]` = recipe len,
    /// `data` = `[recipe..., frames...]`.
    pub const TEMPORAL_RAW_FRAMES: u32 = 4;
    /// Peak envelope bins (`0..1`) for waveforms or capture strips.
    pub const PEAKS: u32 = 5;
    /// Custom stereo tap table for early-reflections / multi-tap geometry:
    /// `data` = packed `[left_ms, right_ms, gain, ...]` (3 floats per tap).
    pub const TAP_TABLE: u32 = 6;
    /// Custom 2D wavetable bank: `meta` = `[frame_count, frame_size]`,
    /// `data` = concatenated single-cycle waveforms (`frame_count * frame_size` floats).
    pub const WAVETABLE: u32 = 7;
    /// Custom physical modal resonator table:
    /// `data` = packed `[freq_ratio, decay_mult, amp, ...]` (3 floats per mode, up to 16 modes).
    pub const MODAL_TABLE: u32 = 8;
    /// Custom multi-segment envelope/LFO breakpoints:
    /// `meta` = `[sustain_idx, loop_start_idx, loop_end_idx]`,
    /// `data` = packed `[time_0_1, value_0_1, curve_neg1_1, ...]` (3 floats per point, up to 16).
    pub const MSEG_POINTS: u32 = 9;
}

pub type NodeId = u64;

/// Host transport snapshot delivered per block without allocation.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransportState {
    pub playing: bool,
    pub tempo_bpm: f64,
    pub ppq_position: f64,
    pub bar_start_ppq: f64,
    pub time_sig_num: u16,
    pub time_sig_den: u16,
    pub valid: bool,
}

impl TransportSpan {
    /// Inactive span used when transport is invalid or unavailable.
    pub const fn inactive() -> Self {
        Self {
            start_ppq: 0.0,
            end_ppq: 0.0,
            start_bpm: 120.0,
            end_bpm: 120.0,
            bar_start_ppq: 0.0,
            loop_start_ppq: 0.0,
            loop_end_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            loop_wrap_sample: -1,
            valid: false,
        }
    }
}

impl TransportState {
    pub const fn inactive() -> Self {
        Self {
            playing: false,
            tempo_bpm: 120.0,
            ppq_position: 0.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: false,
        }
    }

    /// Convert this block-level snapshot into a constant-tempo [`TransportSpan`].
    ///
    /// Returns [`TransportSpan::inactive`] for an invalid transport snapshot or
    /// a non-finite/non-positive sample rate.
    pub fn to_span(&self, frames: usize, sample_rate: f64) -> TransportSpan {
        if !self.valid
            || !self.tempo_bpm.is_finite()
            || self.tempo_bpm <= 0.0
            || !self.ppq_position.is_finite()
            || !sample_rate.is_finite()
            || sample_rate <= 0.0
        {
            return TransportSpan::inactive();
        }
        let delta_ppq = if self.playing {
            (frames as f64 / sample_rate) * (self.tempo_bpm / 60.0)
        } else {
            0.0
        };
        let end_ppq = self.ppq_position + delta_ppq;
        if !end_ppq.is_finite() {
            return TransportSpan::inactive();
        }
        let bar_start_ppq = if self.bar_start_ppq.is_finite() {
            self.bar_start_ppq
        } else {
            0.0
        };
        TransportSpan {
            start_ppq: self.ppq_position,
            end_ppq,
            start_bpm: self.tempo_bpm,
            end_bpm: self.tempo_bpm,
            bar_start_ppq,
            loop_start_ppq: 0.0,
            loop_end_ppq: 0.0,
            time_sig_num: self.time_sig_num,
            time_sig_den: self.time_sig_den,
            loop_wrap_sample: -1,
            valid: true,
        }
    }
}

impl Default for TransportState {
    fn default() -> Self {
        Self::inactive()
    }
}

/// Fixed block-rate wire payload for `SignalKind::Partials` ports:
/// `[revision, count, fundamental_hz, freq0, amp0, phase0, decay0, ...]` (3 + 32 * 4 floats).
pub const PARTIALS_BLOCK_FLOATS: usize = 131;

/// Number of planar channels on a `SignalKind::Ambisonics` port:
/// First-Order Ambisonics (FOA) in ACN/SN3D channel order `[W, Y, Z, X]`.
pub const FOA_CHANNELS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalKind {
    Audio,
    Control,
    Midi,
    /// A bounded partial set published once per block, not a sample buffer.
    Partials,
    /// First-Order Ambisonics (4-channel ACN/SN3D planar `[W, Y, Z, X]`).
    Ambisonics,
}

impl SignalKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Control => "control",
            Self::Midi => "midi",
            Self::Partials => "partials",
            Self::Ambisonics => "ambisonics",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphError {
    InvalidIo(&'static str),
    InvalidPreparation,
    ResourceSizeOverflow,
    ResourceAllocation,
    RouteChangeUnavailable,
    DuplicateNode(NodeId),
    MissingNode(NodeId),
    InvalidParameter(NodeId),
    InvalidPort(NodeId, usize),
    InvalidOutputPort(NodeId, usize),
    OutputAsSource(NodeId),
    OccupiedPort(NodeId, usize),
    SignalTypeMismatch(NodeId, NodeId, usize),
    WrongOutputCount,
    Cycle,
    UnknownCustomNode(String),
    DuplicateCustomNode(String),
    CustomNodeMismatch(NodeId),
    PdcBudgetExceeded {
        required_bytes: usize,
        limit_bytes: usize,
    },
}

impl std::fmt::Display for GraphError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for GraphError {}

pub use custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, EventNegotiation, MAX_CUSTOM_CONFIG_ENTRIES,
    MAX_CUSTOM_PARAMETERS, MAX_CUSTOM_PORTS, NodeCapabilities, NodeRegistry,
};
pub use events::{EventError, EventKind, TimedEvent};
pub use oversample::{Decimator2x, Decimator4x, Oversampler2x, Oversampler4x, Oversampler8x};
pub use param_scale::ParamScale;
#[cfg(not(target_arch = "wasm32"))]
pub use presentation::{
    BufferCoordSpace, ChoiceLabel, DevicePresentationSpec, EQ8_FIXED_MAX_HZ, EQ8_FIXED_MIN_HZ,
    PRESENTATION_SCHEMA_VERSION_V1, ParamModeRole, ParamPresentationSpec, ParamRole, ParamStepHint,
    ParsedPresentationEnvelope, ParsedVisualHint, ParsedWidgetHint, PresentationFallbackReason,
    PresentationGroupSpec, PresentationTier, PresentationValidationError, ResolvedParamRole,
    ResolvedPresentation, STEP_UNITS_RAW_FACTORY, VisualHintSpec, WidgetHint, freq_hz_to_log_norm,
    is_bin_below_nyquist, log_freq_bin_hz, parse_presentation_json,
};
pub use tempo_map::{
    BarBeatPosition, MeterPoint, TempoCurve, TempoMap, TempoMapError, TempoPoint, TransportSpan,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_state_to_span_rejects_non_finite_positions_and_sanitizes_bar_start() {
        let base = TransportState {
            playing: true,
            tempo_bpm: 120.0,
            ppq_position: 4.0,
            bar_start_ppq: 4.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        };
        let valid = base.to_span(64, 48_000.0);
        assert!(valid.valid);
        assert_eq!(valid.start_ppq, 4.0);
        assert!(valid.end_ppq > valid.start_ppq);
        assert_eq!(valid.bar_start_ppq, 4.0);

        for playing in [true, false] {
            for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
                let transport = TransportState {
                    playing,
                    ppq_position: bad,
                    ..base
                };
                let span = transport.to_span(64, 48_000.0);
                assert_eq!(span, TransportSpan::inactive());
                assert!(!span.valid);
            }
        }

        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let transport = TransportState {
                bar_start_ppq: bad,
                ..base
            };
            let span = transport.to_span(64, 48_000.0);
            assert!(span.valid);
            assert_eq!(span.bar_start_ppq, 0.0);
        }
    }
}
