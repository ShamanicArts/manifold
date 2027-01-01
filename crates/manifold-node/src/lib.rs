//! Lightweight, zero-bloat DSP node contract and `manifold-node-v1` dynamic module ABI.
//!
//! External custom DSP crates and modular Manifold node packs depend ONLY on
//! `manifold-node` (not the full `manifold-core` graph runtime), keeping compiled
//! `.wasm` node modules small and fast to build with stable Rust.

pub mod ambisonics;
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
pub mod timeline;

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
    /// Opaque binary plugin/node state serialized through the generic `f32` resource port.
    ///
    /// - `meta = [lo_u16 as f32, hi_u16 as f32]` encodes the exact `u32` byte length
    ///   (`byte_len = lo | (hi << 16)`).
    /// - `data` packs 2 bytes per `f32` as `f32::from(u16::from_le_bytes([b0, b1]))`,
    ///   using strictly finite integer values in `0.0..=65535.0` so payloads are
    ///   lossless and NaN-free across Rust, Wasm, and JS/JSON transports.
    pub const OPAQUE_STATE: u32 = 10;
    /// Flat modulation telemetry snapshot exported from graph-level `node_id = 0`:
    /// - `meta = [version (1), source_count, target_count, active_route_count]`
    /// - `data = [src_val[0..source_count], (dst_node, dst_param, eff_l, eff_r)[0..target_count]]`
    pub const MOD_TELEMETRY: u32 = 11;
    /// Allocator snapshot. Header [version, lane count, target count].
    /// Each lane is [channel, note, note ID (2 words), flags, velocity, onset (4 words)].
    /// Flags 1/2/4/8 mean active, gated, sustained, has note ID.
    /// Each active target is [lane, node (4 words), parameter (2 words), left, right].
    /// Words are low-to-high 16-bit integers encoded exactly as finite f32.
    pub const VOICE_TELEMETRY: u32 = 12;
    /// Compiled real-time patch/Voronoi morph bank uploaded to graph-level `node_id = 0`:
    /// - `meta = [mode (0=1D,1=2D,2=Voronoi), site_count (1..=16), param_count, mod_route_count,
    ///            smoothing_ms, prewarm_enabled (0|1), x_node, x_param, x_min, x_max,
    ///            y_node, y_param, y_min, y_max]` (14 floats)
    /// - `data = [site_coords (2*N), param_entries (param_count * (6 + N)),
    ///            mod_route_entries (mod_route_count * (13 + N))]`
    pub const MORPH_BANK: u32 = 13;
    /// Flat solved morph weight snapshot exported from graph-level `node_id = 0`:
    /// - `meta = [active (0|1), mode, site_count, active_mask, pruned_mask, smoothed_x, smoothed_y]`
    /// - `data = [weight_0, ..., weight_15]` (16 floats)
    pub const MORPH_TELEMETRY: u32 = 14;

    /// Number of `f32` elements needed to pack `byte_len` bytes into [`OPAQUE_STATE`].
    #[inline]
    pub const fn opaque_state_float_len(byte_len: usize) -> usize {
        byte_len.div_ceil(2)
    }

    /// Encode a byte length into the 2-float metadata slice for [`OPAQUE_STATE`].
    #[inline]
    pub fn encode_opaque_meta(byte_len: usize) -> [f32; 2] {
        let len_u32 = byte_len.min(u32::MAX as usize) as u32;
        [(len_u32 & 0xFFFF) as f32, ((len_u32 >> 16) & 0xFFFF) as f32]
    }

    /// Decode the byte length from [`OPAQUE_STATE`] metadata.
    #[inline]
    pub fn decode_opaque_meta(meta: &[f32]) -> Option<usize> {
        if meta.len() < 2 || !meta[0].is_finite() || !meta[1].is_finite() {
            return None;
        }
        if meta[0] < 0.0 || meta[0] > 65_535.0 || meta[1] < 0.0 || meta[1] > 65_535.0 {
            return None;
        }
        let lo = meta[0].round() as u32;
        let hi = meta[1].round() as u32;
        Some(((hi << 16) | lo) as usize)
    }

    /// Pack `bytes` into `out` starting at float offset `float_offset` (each float
    /// stores 2 little-endian bytes). Returns the number of floats written.
    pub fn encode_opaque_bytes_at(bytes: &[u8], float_offset: usize, out: &mut [f32]) -> usize {
        let total_floats = opaque_state_float_len(bytes.len());
        if float_offset >= total_floats || out.is_empty() {
            return 0;
        }
        let count = (total_floats - float_offset).min(out.len());
        for (i, dst) in out[..count].iter_mut().enumerate() {
            let byte_idx = (float_offset + i) * 2;
            let b0 = bytes.get(byte_idx).copied().unwrap_or(0);
            let b1 = bytes.get(byte_idx + 1).copied().unwrap_or(0);
            *dst = f32::from(u16::from_le_bytes([b0, b1]));
        }
        count
    }

    /// Decode an [`OPAQUE_STATE`] `(meta, data)` pair into `out` (cleared first).
    /// Returns `false` if metadata is invalid, floats are non-finite/out-of-range,
    /// or `data` is shorter than required for the declared byte length.
    pub fn decode_opaque_bytes(meta: &[f32], data: &[f32], out: &mut Vec<u8>) -> bool {
        let Some(byte_len) = decode_opaque_meta(meta) else {
            return false;
        };
        let required_floats = opaque_state_float_len(byte_len);
        if data.len() < required_floats {
            return false;
        }
        for &word_f in &data[..required_floats] {
            if !word_f.is_finite() || !(0.0..=65_535.0).contains(&word_f) {
                return false;
            }
        }
        out.clear();
        out.reserve(byte_len);
        for &word_f in &data[..required_floats] {
            let word = word_f.round() as u16;
            let [b0, b1] = word.to_le_bytes();
            if out.len() < byte_len {
                out.push(b0);
            }
            if out.len() < byte_len {
                out.push(b1);
            }
        }
        true
    }
}

/// Generic graph-level command opcodes delivered via `apply_node_command(NodeId(0), opcode, args)`.
/// Keeps core `manifold.wasm` at its lean generic export surface with zero subsystem exports.
pub mod graph_cmd {
    /// Register or update a modulation source slot (`0..64`):
    /// `args = [slot, reduction, bipolar, node0, port0, ...]` (1..=16 `(node_id, output_port)` pairs).
    /// `reduction`: `0 = Single/First`, `1 = Last`, `2 = MaxAbs`, `3 = Average`, `4 = Max`, `5 = Min`.
    pub const MOD_REGISTER_SOURCE: u32 = 1;
    /// Set or update a modulation route slot (`0..128`):
    /// `args = [slot, flags, src_slot, dst_node, dst_param_id, amount, power, scale, min, max, aux_src_slot, aux_amount]`
    /// `flags`: bit 0 = active, bit 1 = bypass, bit 2 = bipolar, bit 3 = stereo, bit 4 = has_aux.
    /// `scale`: `0 = Linear`, `1 = Log` (octave/ratio across `[min, max]`).
    pub const MOD_SET_ROUTE: u32 = 2;
    /// Remove a modulation route by slot (`args = [slot]`) and restore target base value if last route.
    pub const MOD_REMOVE_ROUTE: u32 = 3;
    /// Clear all modulation routes (`args = []`) and restore all modulated targets to their base values.
    pub const MOD_CLEAR_ROUTES: u32 = 4;
    /// Clear all registered modulation source slots (`args = []`).
    pub const MOD_CLEAR_SOURCES: u32 = 5;
    /// Enable/disable keeping registered modulation sources awake for UI telemetry (`args = [0|1]`).
    pub const MOD_SET_TELEMETRY_ACTIVE: u32 = 6;
    /// Bind (or unbind when `x_node == 0`) two graph control parameters to automatic per-block RT
    /// morph evaluation:
    /// `args = [x_node, x_param, x_min, x_max, y_node, y_param, y_min, y_max, smoothing_ms?, prewarm_enabled?, slot?]`
    /// (unbind: `[0]` or `[0, slot]`; `slot` defaults to `0`, `0..8`).
    pub const MORPH_BIND_AXES: u32 = 10;
    /// Move an existing Voronoi site in place with zero allocation:
    /// `args = [site_index, x, y]` or `[site_index, x, y, slot]`.
    pub const MORPH_MOVE_SITE: u32 = 11;
    /// Set per-parameter lock/protect flags in batches of 3 floats per entry:
    /// `args = [node_id_0, param_id_0, flags_0, ...]` (slot 0) or trailing `slot` when `len >= 4 && len % 3 == 1`
    /// (`flags`: bit 0 = `locked`, bit 1 = `protected`).
    pub const MORPH_SET_LOCK: u32 = 12;
    /// Clear lock/protect flags across all morph entries:
    /// `args = [clear_locked (0|1), clear_protected (0|1), slot?]` (empty args clears both on slot 0).
    pub const MORPH_CLEAR_LOCKS: u32 = 13;
    /// Override Voronoi quality-pruning tier (`args = [tier, slot?]`: `-1` = follow engine `QualityTier`,
    /// `0` = Studio, `1` = Live, `2` = Eco).
    pub const MORPH_SET_QUALITY_TIER: u32 = 14;
    /// Update morph smoothing time constant and optional pre-warm toggle:
    /// `args = [smoothing_ms]` or `[smoothing_ms, prewarm_enabled (0|1)]` or `[smoothing_ms, prewarm_enabled, slot]`.
    pub const MORPH_SET_SMOOTHING: u32 = 15;
    /// Clear an active RT morph bank and axis binding:
    /// `args = []` (clears slot 0), `[slot]` (`0..8`), or `[-1]` (clears all slots).
    pub const MORPH_CLEAR: u32 = 16;
    /// Transfer a stereo PCM slice directly between two custom nodes in Rust memory
    /// (zero JS/MessagePort copy — e.g. `retrospective-capture` / `loop-layer` -> `sample-slicer` / `sample-region`):
    /// `args = [src_node_id, dst_node_id, frames_ago, length_frames, auto_slice_count?, sensitivity?]`.
    /// `frames_ago == 0` anchors at the most recent captured frame; `length_frames == 0` copies all available frames.
    pub const TRANSFER_STEREO_PCM_SLICE: u32 = 20;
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
            tempo_segments: [tempo_map::SpanTempoSegment::zeroed();
                tempo_map::MAX_SPAN_TEMPO_SEGMENTS],
            tempo_segment_count: 0,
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
            tempo_segments: [tempo_map::SpanTempoSegment::zeroed();
                tempo_map::MAX_SPAN_TEMPO_SEGMENTS],
            tempo_segment_count: 0,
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
    MAX_CUSTOM_PARAMETERS, MAX_CUSTOM_PORTS, NodeCapabilities, NodeRegistry, QualityMode,
    QualityTier,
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
    BarBeatPosition, MAX_SPAN_TEMPO_SEGMENTS, MeterPoint, SpanTempoSegment, TempoCurve, TempoMap,
    TempoMapError, TempoPoint, TransportSpan,
};
pub use timeline::{
    BlockClipSlice, FadeCurve, PunchWindow, TimelineClip, TransportLoopSlice, fade_gain,
    slice_clip_for_block, split_block_for_transport_loop,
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

    #[test]
    fn opaque_state_resource_round_trips_odd_even_empty_and_chunked_payloads() {
        let cases: &[&[u8]] = &[
            &[],
            &[0xFF],
            &[0x00, 0xFF, 0x7F, 0x80, 0xAB, 0xCD, 0xEF],
            &(0..=255u8).collect::<Vec<_>>(),
        ];
        for payload in cases {
            let meta = resource::encode_opaque_meta(payload.len());
            assert_eq!(resource::decode_opaque_meta(&meta), Some(payload.len()));
            let total_floats = resource::opaque_state_float_len(payload.len());
            let mut packed = vec![0.0f32; total_floats];
            // Pack in small chunks to verify offset handling.
            let mut offset = 0usize;
            while offset < total_floats {
                let end = (offset + 5).min(total_floats);
                let written =
                    resource::encode_opaque_bytes_at(payload, offset, &mut packed[offset..end]);
                assert_eq!(written, end - offset);
                offset = end;
            }
            assert!(
                packed
                    .iter()
                    .all(|v| v.is_finite() && (0.0..=65_535.0).contains(v))
            );
            let mut decoded = Vec::new();
            assert!(resource::decode_opaque_bytes(&meta, &packed, &mut decoded));
            assert_eq!(&decoded, payload);
        }
        // Reject corrupt / truncated / non-finite payloads.
        let mut out = Vec::new();
        assert!(!resource::decode_opaque_bytes(
            &[4.0, 0.0],
            &[0.0],
            &mut out
        ));
        assert!(!resource::decode_opaque_bytes(
            &[2.0, 0.0],
            &[f32::NAN],
            &mut out
        ));
        assert!(!resource::decode_opaque_bytes(
            &[2.0, 0.0],
            &[70_000.0],
            &mut out
        ));
    }
}
