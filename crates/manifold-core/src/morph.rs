//! Playable real-time Tier-1 patch-to-patch morph engine (`A <-> B` 1D, `A/B/C/D` 2D XY,
//! or N-site `2..=16` Voronoi / Sibson natural neighbor morphing).
//!
//! All bank compilation and allocation happen off the audio thread (or via
//! `receive_node_resource(NodeId(0), 0, resource::MORPH_BANK, ...)`). Per-block evaluation
//! performs **zero heap allocations and zero locks**, combining:
//! - Exponential block smoothing for click-free scrubbing and quality-tier transitions;
//! - Two-stage silent pre-warm (`-94 dB` gain / `-75 dB` linearBlend wake for ~53 ms) +
//!   C² quintic fade-in / fade-out + brief settle before `0.0` `PC-058d` sleep so demand-gated
//!   oscillators/filters/FX wake and sleep silently even under instant DAW step automation;
//! - Zero-allocation per-parameter `locked` / `protected` bitmask skipping;
//! - Discrete switch hysteresis (`<= 0.45 / >= 0.55` + Voronoi dominant ridge margin);
//! - Sparse `ModRouteSpec` depth morphing.

use std::collections::BTreeMap;

use manifold_node::{NodeId, QualityTier, graph_cmd};

use crate::graph::{ExecutionPlan, MAX_MOD_ROUTES, MOD_FLAG_ACTIVE, MOD_FLAG_BYPASS, ModRouteSpec};
use crate::voronoi::{
    MAX_VORONOI_SITES, VoronoiField, VoronoiSiteCoord, VoronoiWeights, apply_quality_pruning,
};

/// Lower hysteresis threshold for discrete switch morphing (`<= 0.45` -> low side).
pub const MORPH_HYSTERESIS_LOW: f32 = 0.45;
/// Upper hysteresis threshold for discrete switch morphing (`>= 0.55` -> high side).
pub const MORPH_HYSTERESIS_HIGH: f32 = 0.55;
/// Minimum dominant-over-runner-up margin required to flip a Voronoi discrete switch.
pub const VORONOI_DISCRETE_RIDGE_MARGIN: f32 = 0.06;
/// Default exponential smoothing time constant in milliseconds.
pub const DEFAULT_MORPH_SMOOTHING_MS: f32 = 15.0;

/// Silent wake gain (`-94 dB`) strictly above `0.0` so demand-gated branches wake silently.
pub const PREWARM_GAIN_WAKE: f32 = 2.0e-5;
/// Silent wake blend (`-75 dB`) strictly above `0.0` so `LinearBlend` wet branches wake silently.
pub const PREWARM_BLEND_WAKE: f32 = 1.8e-4;
/// Stage-1 silent pre-warm settle time in seconds (~20 blocks at 48 kHz / 128 frames).
pub const PREWARM_SETTLE_SECONDS: f32 = 0.053;
/// Stage-2 C² quintic fade-in duration in seconds (~15 blocks at 48 kHz / 128 frames).
pub const PREWARM_FADE_IN_SECONDS: f32 = 0.040;
/// Smooth C² fade-out duration before post-settle sleep (~11 blocks at 48 kHz / 128 frames).
pub const PREWARM_FADE_OUT_SECONDS: f32 = 0.030;
/// Faster C² fade-out duration in [`QualityTier::Eco`] (~4.5 blocks at 48 kHz / 128 frames).
pub const PREWARM_ECO_FADE_OUT_SECONDS: f32 = 0.012;
/// Brief silent post-settle hold before snapping cleanly to `0.0` (`PC-058d` sleep).
pub const PREWARM_POST_SETTLE_SECONDS: f32 = 0.012;
/// Shorter silent post-settle hold in [`QualityTier::Eco`] (~1.5 blocks at 48 kHz / 128 frames).
pub const PREWARM_ECO_POST_SETTLE_SECONDS: f32 = 0.004;

/// Number of `f32` metadata floats in a `resource::MORPH_BANK` upload header.
pub const MORPH_BANK_META_LEN: usize = 14;
/// Number of `f32` metadata floats in a `resource::MORPH_TELEMETRY` export header.
pub const MORPH_TELEMETRY_META_LEN: usize = 7;
/// Number of `f32` data floats in a `resource::MORPH_TELEMETRY` export payload.
pub const MORPH_TELEMETRY_DATA_LEN: usize = MAX_VORONOI_SITES;
/// Number of scalar meters exposed at `node_meter(NodeId(0), 0..22)`.
pub const MORPH_METER_COUNT: usize = 22;

/// Parameter entry flag bits in the `resource::MORPH_BANK` wire payload.
pub const MORPH_PARAM_FLAG_DISCRETE: u32 = 1 << 0;
pub const MORPH_PARAM_FLAG_LOCKED: u32 = 1 << 1;
pub const MORPH_PARAM_FLAG_PROTECTED: u32 = 1 << 2;
pub const MORPH_PARAM_PREWARM_SHIFT: u32 = 3;
pub const MORPH_PARAM_PREWARM_MASK: u32 = 0b11 << MORPH_PARAM_PREWARM_SHIFT;
pub const MORPH_PARAM_FLAG_LOG: u32 = 1 << 5;
/// Packed optional gate parameter index (`0 = unlinked`, `1..=4095 = gate_param_index + 1`).
pub const MORPH_PARAM_GATE_SHIFT: u32 = 6;
pub const MORPH_PARAM_GATE_MASK: u32 = 0xFFF << MORPH_PARAM_GATE_SHIFT;

/// Lock command flag bits for `graph_cmd::MORPH_SET_LOCK`.
pub const MORPH_LOCK_FLAG_LOCKED: u32 = 1 << 0;
pub const MORPH_LOCK_FLAG_PROTECTED: u32 = 1 << 1;

const CONVERGE_EPSILON: f32 = 1.0e-5;
const SLEEP_THRESHOLD: f32 = 1.0e-6;
pub const UNBOUND_PARAM_INDEX: usize = usize::MAX;

const PREWARM_STAGE_SLEEPING: u8 = 0;
const PREWARM_STAGE_PREWARMING: u8 = 1;
const PREWARM_STAGE_FADING_IN: u8 = 2;
const PREWARM_STAGE_ACTIVE: u8 = 3;
const PREWARM_STAGE_FADING_OUT: u8 = 4;
const PREWARM_STAGE_POST_SETTLE: u8 = 5;

/// Dimensionality of a compiled [`MorphBank`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MorphMode {
    /// Linear 1D `A <-> B` morph (`t in 0.0..=1.0`).
    OneD = 0,
    /// Bilinear 2D XY `A / B / C / D` quad morph (`x, y in 0.0..=1.0`).
    TwoD = 1,
    /// 2D Voronoi / Sibson natural neighbor N-site morph (`N = 2..=16`, `x, y in 0.0..=1.0`).
    Voronoi = 2,
}

impl MorphMode {
    #[inline]
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::OneD),
            1 => Some(Self::TwoD),
            2 => Some(Self::Voronoi),
            _ => None,
        }
    }

    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }
}

/// Demand-gated pre-warm profile for a [`MorphParamEntry`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum MorphPreWarmKind {
    /// Normal continuous/discrete parameter without silent pre-warm staging.
    #[default]
    None = 0,
    /// Demand-gated gain / mixer level (`-94 dB` silent wake before C² fade-in).
    Gain = 1,
    /// Demand-gated `LinearBlend.mix` (`-75 dB` silent wake before C² fade-in).
    LinearBlend = 2,
}

impl MorphPreWarmKind {
    #[inline]
    pub const fn wake_level(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Gain => PREWARM_GAIN_WAKE,
            Self::LinearBlend => PREWARM_BLEND_WAKE,
        }
    }
}

/// Graph parameter endpoints bound to drive automatic per-block RT morph evaluation
/// inside [`ExecutionPlan::process`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MorphAxisBinding {
    pub x_node: NodeId,
    pub x_param: u32,
    pub x_min: f32,
    pub x_max: f32,
    pub y_node: NodeId,
    pub y_param: u32,
    pub y_min: f32,
    pub y_max: f32,
    pub active: bool,
}

impl MorphAxisBinding {
    #[allow(clippy::too_many_arguments)]
    pub fn new_2d(
        x_node: NodeId,
        x_param: u32,
        x_min: f32,
        x_max: f32,
        y_node: NodeId,
        y_param: u32,
        y_min: f32,
        y_max: f32,
    ) -> Option<Self> {
        if x_node == 0
            || !x_min.is_finite()
            || !x_max.is_finite()
            || (x_max - x_min).abs() <= 1.0e-12
            || !y_min.is_finite()
            || !y_max.is_finite()
            || (y_node != 0 && (y_max - y_min).abs() <= 1.0e-12)
        {
            return None;
        }
        Some(Self {
            x_node,
            x_param,
            x_min,
            x_max,
            y_node,
            y_param,
            y_min,
            y_max,
            active: true,
        })
    }

    #[inline]
    pub fn normalize_x(self, raw: f32) -> f32 {
        let span = self.x_max - self.x_min;
        if span.abs() <= 1.0e-12 || !raw.is_finite() {
            return 0.0;
        }
        ((raw - self.x_min) / span).clamp(0.0, 1.0)
    }

    #[inline]
    pub fn normalize_y(self, raw: f32) -> f32 {
        if self.y_node == 0 {
            return 0.0;
        }
        let span = self.y_max - self.y_min;
        if span.abs() <= 1.0e-12 || !raw.is_finite() {
            return 0.0;
        }
        ((raw - self.y_min) / span).clamp(0.0, 1.0)
    }
}

/// Control-thread corner preset snapshot consumed by morph bank compilers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MorphSnapshot {
    /// Continuous or endpoint-addressed parameter values keyed by endpoint path.
    pub values: BTreeMap<String, f64>,
    /// Explicit discrete switch overrides keyed by endpoint path.
    pub switches: BTreeMap<String, f32>,
    /// Direct `(node_id, local_param_id) -> physical_value` overrides.
    pub param_values: BTreeMap<(NodeId, u32), f32>,
    /// Modulation routes active in this corner preset.
    pub mod_routes: Vec<ModRouteSpec>,
}

impl MorphSnapshot {
    /// Construct a corner snapshot directly from `(node_id, local_param_id)` physical values.
    pub fn from_param_values(
        values: impl IntoIterator<Item = ((NodeId, u32), f32)>,
        mod_routes: Vec<ModRouteSpec>,
    ) -> Self {
        Self {
            values: BTreeMap::new(),
            switches: BTreeMap::new(),
            param_values: values.into_iter().collect(),
            mod_routes,
        }
    }

    /// Construct a corner snapshot from endpoint path control values and mod routes.
    pub fn from_control_values(
        values: BTreeMap<String, f64>,
        mod_routes: Vec<ModRouteSpec>,
    ) -> Self {
        Self {
            values,
            switches: BTreeMap::new(),
            param_values: BTreeMap::new(),
            mod_routes,
        }
    }
}

/// Positioned site snapshot for N-site (`2..=16`) Voronoi / Sibson patch morphing.
#[derive(Clone, Debug, PartialEq)]
pub struct VoronoiSiteSnapshot {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub snapshot: MorphSnapshot,
}

impl VoronoiSiteSnapshot {
    pub fn new(id: impl Into<String>, x: f32, y: f32, snapshot: MorphSnapshot) -> Self {
        let coord = VoronoiSiteCoord::new(x, y);
        Self {
            id: id.into(),
            x: coord.x,
            y: coord.y,
            snapshot,
        }
    }
}

/// Corner or site snapshots supplied off the audio thread to compile a [`MorphBank`].
#[derive(Clone, Debug, PartialEq)]
pub enum MorphCorners {
    /// 1D `A <-> B` morph (`A` at `t = 0.0`, `B` at `t = 1.0`).
    Line { a: MorphSnapshot, b: MorphSnapshot },
    /// 2D XY 4-corner morph (`A = (0,0)`, `B = (1,0)`, `C = (0,1)`, `D = (1,1)`).
    Quad {
        a: MorphSnapshot,
        b: MorphSnapshot,
        c: MorphSnapshot,
        d: MorphSnapshot,
    },
    /// 2D Voronoi / Sibson natural neighbor N-site morph (`N = 1..=16`, typically `2..=16`).
    Voronoi(Vec<VoronoiSiteSnapshot>),
}

/// Pre-compiled flat parameter entry evaluated on the audio thread with zero allocation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MorphParamEntry {
    pub param_index: usize,
    pub node: NodeId,
    pub local_id: u32,
    pub v_a: f32,
    pub v_b: f32,
    pub v_c: f32,
    pub v_d: f32,
    pub site_values: [f32; MAX_VORONOI_SITES],
    pub is_discrete: bool,
    /// Perceptually linear geometric/log interpolation (`exp(sum(w_i * ln(v_i)))`) when `min > 0`.
    pub is_log: bool,
    /// Optional index into `MorphBank.params` of the paired pre-warmed gain/mix gate control.
    /// While that gate is `SLEEPING` or `PREWARMING`, discrete switches pre-select silently.
    pub gate_param_index: Option<usize>,
    pub min: f32,
    pub max: f32,
    /// Hysteresis latch bits for 1D/2D: bit 0 = x high (`>= 0.55`), bit 1 = y high (`>= 0.55`).
    pub latched_corner: u8,
    /// Latched discrete value for N-site Voronoi hysteresis (`NaN` when unlatched).
    pub latched_value: f32,
    pub last_applied: f32,
    /// User-locked parameter (skipped during morph evaluation).
    pub locked: bool,
    /// Protected performance-layer parameter (skipped during morph evaluation).
    pub protected: bool,
    /// Two-stage silent pre-warm profile for demand-gated gain / blend targets.
    pub prewarm_kind: MorphPreWarmKind,
    /// Pre-warm mode selector (`0 = auto`, `1 = none`, `2 = gain`, `3 = linear_blend`).
    pub prewarm_override: u8,
    /// Internal pre-warm FSM state (`0..=5`).
    pub prewarm_stage: u8,
    /// Elapsed seconds in the current pre-warm / fade / settle stage.
    pub prewarm_elapsed_s: f32,
    /// Starting output value captured when entering `FadingOut`.
    pub fade_out_start: f32,
}

impl MorphParamEntry {
    #[inline]
    pub fn initial_prewarm_stage(kind: MorphPreWarmKind, initial_value: f32) -> u8 {
        if kind == MorphPreWarmKind::None || initial_value > SLEEP_THRESHOLD {
            PREWARM_STAGE_ACTIVE
        } else {
            PREWARM_STAGE_SLEEPING
        }
    }

    #[inline]
    pub fn is_skipped(&self) -> bool {
        self.locked || self.protected
    }
}

/// Pre-compiled flat modulation route entry evaluated on the audio thread with zero allocation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MorphModRouteEntry {
    pub route_slot: usize,
    pub base_cmd: [f32; 12],
    pub depth_a: f32,
    pub depth_b: f32,
    pub depth_c: f32,
    pub depth_d: f32,
    pub site_depths: [f32; MAX_VORONOI_SITES],
    pub last_applied_depth: f32,
}

/// Wait-free snapshot of the solved morph weights and cursor position for UI rendering.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MorphTelemetrySnapshot {
    pub active: bool,
    pub mode: u8,
    pub site_count: usize,
    pub active_mask: u16,
    pub pruned_mask: u16,
    pub smoothed_x: f32,
    pub smoothed_y: f32,
    pub weights: [f32; MAX_VORONOI_SITES],
}

/// Off-audio helper: parse a persisted `resource::MORPH_BANK` `(meta, data)` payload and
/// return the sorted unique concrete modulation route slots owned by that bank.
/// Used by native hosts to expose `morphBankSlots` to reopened editors without touching the
/// audio thread.
pub fn extract_morph_bank_route_slots(meta: &[f32], data: &[f32]) -> Option<Vec<u32>> {
    if meta.len() < MORPH_BANK_META_LEN || !meta.iter().all(|v| v.is_finite()) {
        return None;
    }
    let raw_mode = meta[0].round() as u32;
    let mode = match raw_mode {
        0 => MorphMode::OneD,
        1 => MorphMode::TwoD,
        2 => MorphMode::Voronoi,
        _ => return None,
    };
    let site_count = meta[1].round() as usize;
    let expected_sites = match mode {
        MorphMode::OneD => 2,
        MorphMode::TwoD => 4,
        MorphMode::Voronoi => site_count,
    };
    if expected_sites == 0 || expected_sites > MAX_VORONOI_SITES || site_count != expected_sites {
        return None;
    }
    let param_count = meta[2].round() as usize;
    let mod_route_count = meta[3].round() as usize;
    if param_count > 4096 || mod_route_count > MAX_MOD_ROUTES {
        return None;
    }
    let coords_floats = site_count * 2;
    let param_stride = 6 + site_count;
    let route_stride = 13 + site_count;
    let route_base = coords_floats.checked_add(param_count.checked_mul(param_stride)?)?;
    let required_data = route_base.checked_add(mod_route_count.checked_mul(route_stride)?)?;
    if data.len() < required_data || !data[..required_data].iter().all(|v| v.is_finite()) {
        return None;
    }
    let mut slots = Vec::with_capacity(mod_route_count);
    let mut seen = [false; MAX_MOD_ROUTES];
    for r in 0..mod_route_count {
        let raw_slot = data[route_base + r * route_stride].round();
        if raw_slot >= 0.0 {
            let slot = raw_slot as usize;
            if slot < MAX_MOD_ROUTES && !seen[slot] {
                seen[slot] = true;
                slots.push(slot as u32);
            }
        }
    }
    slots.sort_unstable();
    Some(slots)
}

/// Pre-allocated, RT-safe Tier-1 patch morph bank.
#[derive(Clone, Debug)]
pub struct MorphBank {
    mode: MorphMode,
    params: Vec<MorphParamEntry>,
    mod_routes: Vec<MorphModRouteEntry>,
    smoothing_ms: f32,
    prewarm_enabled: bool,
    smoothed_x: f32,
    smoothed_y: f32,
    initialized: bool,
    settled: bool,
    last_eval_sx: f32,
    last_eval_sy: f32,
    last_eval_tier: QualityTier,
    last_eval_use_prewarm: bool,
    voronoi_field: VoronoiField,
    voronoi_site_ids: Vec<String>,
    voronoi_snapshots: Vec<MorphSnapshot>,
    site_weights: VoronoiWeights,
    target_weights: VoronoiWeights,
    raw_weights: VoronoiWeights,
    quality_tier_override: Option<QualityTier>,
}

impl MorphBank {
    /// Construct a bank from already-compiled flat parameter & mod-route tables.
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts(
        mode: MorphMode,
        params: Vec<MorphParamEntry>,
        mod_routes: Vec<MorphModRouteEntry>,
        voronoi_field: VoronoiField,
        voronoi_site_ids: Vec<String>,
        voronoi_snapshots: Vec<MorphSnapshot>,
        smoothing_ms: f32,
        prewarm_enabled: bool,
    ) -> Self {
        let initial_weights = if mode == MorphMode::Voronoi {
            voronoi_field.evaluate_raw(0.0, 0.0)
        } else {
            corner_weights_for_mode(mode, 0.0, 0.0)
        };
        Self {
            mode,
            params,
            mod_routes,
            smoothing_ms: if smoothing_ms.is_finite() {
                smoothing_ms.max(0.0)
            } else {
                DEFAULT_MORPH_SMOOTHING_MS
            },
            prewarm_enabled,
            smoothed_x: 0.0,
            smoothed_y: 0.0,
            initialized: false,
            settled: false,
            last_eval_sx: f32::NAN,
            last_eval_sy: f32::NAN,
            last_eval_tier: QualityTier::Studio,
            last_eval_use_prewarm: false,
            voronoi_field,
            voronoi_site_ids,
            voronoi_snapshots,
            site_weights: initial_weights,
            target_weights: initial_weights,
            raw_weights: initial_weights,
            quality_tier_override: None,
        }
    }

    /// Decode and validate a flat `resource::MORPH_BANK` `(meta, data)` payload against `plan`.
    /// Returns `(bank, optional_axis_binding)` on success.
    pub fn from_resource_payload(
        meta: &[f32],
        data: &[f32],
        plan: &ExecutionPlan,
    ) -> Option<(Self, Option<MorphAxisBinding>)> {
        Self::from_resource_payload_with(
            meta,
            data,
            |node, local_id| plan.morph_prewarm_kind(node, local_id),
            |node, local_id| plan.parameter_target(node, local_id),
        )
    }

    /// Decode and validate a flat `resource::MORPH_BANK` `(meta, data)` payload using custom
    /// off-audio pre-warm and current-value resolvers (so native plugin hosts can compile a
    /// `MorphBank` without compiling DSP kernels or locking the audio thread).
    pub fn from_resource_payload_with(
        meta: &[f32],
        data: &[f32],
        mut resolve_prewarm: impl FnMut(NodeId, u32) -> MorphPreWarmKind,
        mut resolve_current: impl FnMut(NodeId, u32) -> Option<f32>,
    ) -> Option<(Self, Option<MorphAxisBinding>)> {
        if meta.len() < MORPH_BANK_META_LEN || !meta.iter().all(|v| v.is_finite()) {
            return None;
        }
        let mode = MorphMode::from_u8(meta[0].round().clamp(0.0, 255.0) as u8)?;
        let site_count = meta[1].round() as usize;
        let expected_sites = match mode {
            MorphMode::OneD => 2,
            MorphMode::TwoD => 4,
            MorphMode::Voronoi => site_count,
        };
        if expected_sites == 0 || expected_sites > MAX_VORONOI_SITES || site_count != expected_sites
        {
            return None;
        }
        let param_count = meta[2].round() as usize;
        let mod_route_count = meta[3].round() as usize;
        if param_count > 4096 || mod_route_count > MAX_MOD_ROUTES {
            return None;
        }
        let smoothing_ms = meta[4].max(0.0);
        let prewarm_enabled = meta[5] >= 0.5;

        let coords_floats = site_count * 2;
        let param_stride = 6 + site_count;
        let route_stride = 13 + site_count;
        let required_data = coords_floats
            .checked_add(param_count.checked_mul(param_stride)?)?
            .checked_add(mod_route_count.checked_mul(route_stride)?)?;
        if data.len() < required_data || !data[..required_data].iter().all(|v| v.is_finite()) {
            return None;
        }

        let mut cursor = 0usize;
        let mut coords = Vec::with_capacity(site_count);
        let mut site_ids = Vec::with_capacity(site_count);
        for s in 0..site_count {
            let x = data[cursor].clamp(0.0, 1.0);
            let y = data[cursor + 1].clamp(0.0, 1.0);
            coords.push((x, y));
            site_ids.push(format!("site-{s}"));
            cursor += 2;
        }

        let mut params = Vec::with_capacity(param_count);
        for _ in 0..param_count {
            let node = data[cursor].round().max(0.0) as NodeId;
            let local_id = data[cursor + 1].round().max(0.0) as u32;
            let flags = data[cursor + 2].round().max(0.0) as u32;
            let min = data[cursor + 3];
            let max = data[cursor + 4];
            let initial = data[cursor + 5];
            cursor += 6;
            let mut site_values = [initial; MAX_VORONOI_SITES];
            for val in site_values.iter_mut().take(site_count) {
                *val = data[cursor].clamp(min.min(max), max.max(min));
                cursor += 1;
            }
            if node == 0 {
                continue;
            }
            let is_discrete = (flags & MORPH_PARAM_FLAG_DISCRETE) != 0;
            let locked = (flags & MORPH_PARAM_FLAG_LOCKED) != 0;
            let protected = (flags & MORPH_PARAM_FLAG_PROTECTED) != 0;
            let lo = min.min(max);
            let hi = max.max(min);
            let is_log = !is_discrete && (flags & MORPH_PARAM_FLAG_LOG) != 0 && lo > 0.0;
            let raw_gate = ((flags & MORPH_PARAM_GATE_MASK) >> MORPH_PARAM_GATE_SHIFT) as usize;
            let gate_param_index = raw_gate.checked_sub(1);
            let prewarm_bits =
                ((flags & MORPH_PARAM_PREWARM_MASK) >> MORPH_PARAM_PREWARM_SHIFT) as u8;
            let prewarm_kind = match prewarm_bits {
                1 => MorphPreWarmKind::None,
                2 => MorphPreWarmKind::Gain,
                3 => MorphPreWarmKind::LinearBlend,
                _ => {
                    if is_discrete {
                        MorphPreWarmKind::None
                    } else {
                        resolve_prewarm(node, local_id)
                    }
                }
            };
            let current_val = resolve_current(node, local_id).unwrap_or(initial);
            params.push(MorphParamEntry {
                param_index: UNBOUND_PARAM_INDEX,
                node,
                local_id,
                v_a: site_values[0],
                v_b: site_values[1.min(site_count - 1)],
                v_c: site_values[2.min(site_count - 1)],
                v_d: site_values[3.min(site_count - 1)],
                site_values,
                is_discrete,
                is_log,
                gate_param_index,
                min: lo,
                max: hi,
                latched_corner: 0,
                latched_value: f32::NAN,
                last_applied: f32::NAN,
                locked,
                protected,
                prewarm_kind,
                prewarm_override: prewarm_bits,
                prewarm_stage: MorphParamEntry::initial_prewarm_stage(prewarm_kind, current_val),
                prewarm_elapsed_s: 0.0,
                fade_out_start: current_val,
            });
        }

        let valid_param_len = params.len();
        for entry in &mut params {
            if entry
                .gate_param_index
                .is_some_and(|gate_idx| gate_idx >= valid_param_len)
            {
                entry.gate_param_index = None;
            }
        }

        let mut mod_routes = Vec::with_capacity(mod_route_count);
        for _ in 0..mod_route_count {
            let route_slot = data[cursor].round().max(0.0) as usize;
            cursor += 1;
            let mut base_cmd = [0.0f32; 12];
            base_cmd.copy_from_slice(&data[cursor..cursor + 12]);
            cursor += 12;
            let mut site_depths = [0.0f32; MAX_VORONOI_SITES];
            for d in site_depths.iter_mut().take(site_count) {
                *d = data[cursor].clamp(-4.0, 4.0);
                cursor += 1;
            }
            if route_slot >= MAX_MOD_ROUTES {
                continue;
            }
            let flags = (base_cmd[1].round().max(0.0) as u32 | MOD_FLAG_ACTIVE) & !MOD_FLAG_BYPASS;
            base_cmd[0] = route_slot as f32;
            base_cmd[1] = flags as f32;
            mod_routes.push(MorphModRouteEntry {
                route_slot,
                base_cmd,
                depth_a: site_depths[0],
                depth_b: site_depths[1.min(site_count - 1)],
                depth_c: site_depths[2.min(site_count - 1)],
                depth_d: site_depths[3.min(site_count - 1)],
                site_depths,
                last_applied_depth: f32::NAN,
            });
        }

        let voronoi_field = if mode == MorphMode::Voronoi {
            VoronoiField::from_coords(&coords)
        } else {
            VoronoiField::new()
        };

        let x_node = meta[6].round().max(0.0) as NodeId;
        let x_param = meta[7].round().max(0.0) as u32;
        let x_min = meta[8];
        let x_max = meta[9];
        let y_node = meta[10].round().max(0.0) as NodeId;
        let y_param = meta[11].round().max(0.0) as u32;
        let y_min = meta[12];
        let y_max = meta[13];
        let binding =
            MorphAxisBinding::new_2d(x_node, x_param, x_min, x_max, y_node, y_param, y_min, y_max);

        let bank = Self::from_parts(
            mode,
            params,
            mod_routes,
            voronoi_field,
            site_ids,
            Vec::new(),
            smoothing_ms,
            prewarm_enabled,
        );
        Some((bank, binding))
    }

    pub fn mode(&self) -> MorphMode {
        self.mode
    }

    pub fn params(&self) -> &[MorphParamEntry] {
        &self.params
    }

    pub fn params_mut(&mut self) -> &mut [MorphParamEntry] {
        self.settled = false;
        &mut self.params
    }

    pub fn mod_routes(&self) -> &[MorphModRouteEntry] {
        &self.mod_routes
    }

    pub fn smoothing_ms(&self) -> f32 {
        self.smoothing_ms
    }

    #[inline]
    pub fn prewarm_enabled(&self) -> bool {
        self.prewarm_enabled
    }

    #[inline]
    pub fn set_prewarm_enabled(&mut self, enabled: bool) {
        self.prewarm_enabled = enabled;
        self.settled = false;
    }

    /// Number of active morph corners/sites (`2` for 1D, `4` for 2D, `1..=16` for Voronoi).
    #[inline]
    pub fn site_count(&self) -> usize {
        match self.mode {
            MorphMode::OneD => 2,
            MorphMode::TwoD => 4,
            MorphMode::Voronoi => self.voronoi_field.count(),
        }
    }

    /// Identifiers of the configured Voronoi sites (empty in 1D/2D modes).
    pub fn site_ids(&self) -> &[String] {
        &self.voronoi_site_ids
    }

    /// Current normalized coordinates of configured Voronoi sites (empty in 1D/2D modes).
    pub fn site_coords(&self) -> &[VoronoiSiteCoord] {
        self.voronoi_field.coords()
    }

    /// Current effective (smoothed & quality-pruned) site weights and activity bitmasks.
    #[inline]
    pub fn site_weights(&self) -> VoronoiWeights {
        self.site_weights
    }

    /// Latest unsmoothed target weights for the current position and quality tier.
    #[inline]
    pub fn target_site_weights(&self) -> VoronoiWeights {
        self.target_weights
    }

    /// Override the `QualityTier` used for Voronoi Eco pruning (`None` = read `plan.effective_quality_tier()`).
    #[inline]
    pub fn set_quality_tier_override(&mut self, tier: Option<QualityTier>) {
        self.quality_tier_override = tier;
        self.settled = false;
    }

    #[inline]
    pub fn quality_tier_override(&self) -> Option<QualityTier> {
        self.quality_tier_override
    }

    /// Update the exponential smoothing time constant in milliseconds (`0.0` = instant).
    /// Zero allocations, audio-thread safe.
    #[inline]
    pub fn set_smoothing_ms(&mut self, ms: f32) {
        if ms.is_finite() {
            self.smoothing_ms = ms.max(0.0);
            self.settled = false;
        }
    }

    /// Current smoothed `(x, y)` morph coordinates in `0.0..=1.0`.
    #[inline]
    pub fn position(&self) -> (f32, f32) {
        (self.smoothed_x, self.smoothed_y)
    }

    /// Lock or unlock a parameter target by `(node, local_id)`. Zero allocations.
    pub fn set_param_locked(&mut self, node: NodeId, local_id: u32, locked: bool) -> bool {
        let mut matched = false;
        for entry in &mut self.params {
            if entry.node == node && entry.local_id == local_id {
                entry.locked = locked;
                if !locked {
                    entry.last_applied = f32::NAN;
                }
                matched = true;
            }
        }
        if matched {
            self.settled = false;
        }
        matched
    }

    /// Mark or unmark a performance-layer parameter as protected by `(node, local_id)`. Zero allocations.
    pub fn set_param_protected(&mut self, node: NodeId, local_id: u32, protected: bool) -> bool {
        let mut matched = false;
        for entry in &mut self.params {
            if entry.node == node && entry.local_id == local_id {
                entry.protected = protected;
                if !protected {
                    entry.last_applied = f32::NAN;
                }
                matched = true;
            }
        }
        if matched {
            self.settled = false;
        }
        matched
    }

    /// Apply a flat bitmask of locked parameter entry indices (LSB-first `u32` words). Zero allocations.
    pub fn set_locked_mask(&mut self, words: &[u32]) {
        for (idx, entry) in self.params.iter_mut().enumerate() {
            let word = words.get(idx >> 5).copied().unwrap_or(0);
            let next = ((word >> (idx & 31)) & 1) != 0;
            if entry.locked && !next {
                entry.last_applied = f32::NAN;
            }
            entry.locked = next;
        }
        self.settled = false;
    }

    /// Apply a flat bitmask of protected parameter entry indices (LSB-first `u32` words). Zero allocations.
    pub fn set_protected_mask(&mut self, words: &[u32]) {
        for (idx, entry) in self.params.iter_mut().enumerate() {
            let word = words.get(idx >> 5).copied().unwrap_or(0);
            let next = ((word >> (idx & 31)) & 1) != 0;
            if entry.protected && !next {
                entry.last_applied = f32::NAN;
            }
            entry.protected = next;
        }
        self.settled = false;
    }

    /// Clear `locked` and/or `protected` flags across all entries. Zero allocations.
    pub fn clear_locks(&mut self, clear_locked: bool, clear_protected: bool) {
        for entry in &mut self.params {
            let was_skipped = entry.is_skipped();
            if clear_locked {
                entry.locked = false;
            }
            if clear_protected {
                entry.protected = false;
            }
            if was_skipped && !entry.is_skipped() {
                entry.last_applied = f32::NAN;
            }
        }
        self.settled = false;
    }

    /// Build a copyable telemetry snapshot for UI canvases / native editor snapshots.
    #[inline]
    pub fn telemetry_snapshot(&self, active: bool) -> MorphTelemetrySnapshot {
        MorphTelemetrySnapshot {
            active,
            mode: self.mode.as_u8(),
            site_count: self.site_weights.count,
            active_mask: self.site_weights.active_mask,
            pruned_mask: self.site_weights.pruned_mask,
            smoothed_x: self.smoothed_x,
            smoothed_y: self.smoothed_y,
            weights: self.site_weights.weights,
        }
    }

    /// Read one scalar morph telemetry meter (`0..22`) for `node_meter(NodeId(0), band)`.
    #[inline]
    pub fn meter(&self, band: usize, active: bool) -> Option<f32> {
        if band < MAX_VORONOI_SITES {
            return Some(if band < self.site_weights.count {
                self.site_weights.weights[band]
            } else {
                0.0
            });
        }
        match band {
            16 => Some(self.site_weights.count as f32),
            17 => Some(f32::from(self.site_weights.active_mask)),
            18 => Some(f32::from(self.site_weights.pruned_mask)),
            19 => Some(self.smoothed_x),
            20 => Some(self.smoothed_y),
            21 => Some(if active { 1.0 } else { 0.0 }),
            _ => None,
        }
    }

    /// Export solved morph telemetry into `(meta_out, data_out)` (`resource::MORPH_TELEMETRY`).
    pub fn export_telemetry(
        &self,
        active: bool,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> (usize, usize) {
        if meta_out.is_empty() && data_out.is_empty() {
            return (MORPH_TELEMETRY_META_LEN, MORPH_TELEMETRY_DATA_LEN);
        }
        let meta_vals = [
            if active { 1.0 } else { 0.0 },
            f32::from(self.mode.as_u8()),
            self.site_weights.count as f32,
            f32::from(self.site_weights.active_mask),
            f32::from(self.site_weights.pruned_mask),
            self.smoothed_x,
            self.smoothed_y,
        ];
        let meta_len = meta_out.len().min(MORPH_TELEMETRY_META_LEN);
        meta_out[..meta_len].copy_from_slice(&meta_vals[..meta_len]);
        let data_len = data_out.len().min(MORPH_TELEMETRY_DATA_LEN);
        data_out[..data_len].copy_from_slice(&self.site_weights.weights[..data_len]);
        (meta_len, data_len)
    }

    /// Move an existing Voronoi site's `(x, y)` coordinates in place without heap allocation.
    pub fn move_voronoi_site_in_place(&mut self, id: &str, x: f32, y: f32) -> bool {
        if self.mode != MorphMode::Voronoi {
            return false;
        }
        let Some(index) = self.voronoi_site_ids.iter().position(|s| s == id) else {
            return false;
        };
        self.move_voronoi_site_at(index, x, y)
    }

    /// Move an existing Voronoi site by index in place without heap allocation.
    pub fn move_voronoi_site_at(&mut self, index: usize, x: f32, y: f32) -> bool {
        if self.mode != MorphMode::Voronoi {
            return false;
        }
        if !self.voronoi_field.set_site_coord(index, x, y) {
            return false;
        }
        let tier = self.quality_tier_override.unwrap_or(QualityTier::Studio);
        let raw = self
            .voronoi_field
            .evaluate_raw(self.smoothed_x, self.smoothed_y);
        let target = apply_quality_pruning(
            raw,
            self.voronoi_field.coords(),
            self.smoothed_x,
            self.smoothed_y,
            tier,
        );
        self.raw_weights = raw;
        self.target_weights = target;
        if self.smoothing_ms <= 0.0 {
            self.site_weights = target;
        }
        self.settled = false;
        true
    }

    /// Export current Voronoi site snapshots off the audio thread for live add/remove recompiles.
    pub fn export_voronoi_sites(&self) -> Vec<VoronoiSiteSnapshot> {
        if self.mode != MorphMode::Voronoi {
            return Vec::new();
        }
        let coords = self.voronoi_field.coords();
        self.voronoi_site_ids
            .iter()
            .zip(coords.iter())
            .zip(self.voronoi_snapshots.iter())
            .map(|((id, coord), snapshot)| VoronoiSiteSnapshot {
                id: id.clone(),
                x: coord.x,
                y: coord.y,
                snapshot: snapshot.clone(),
            })
            .collect()
    }

    /// Resolve auto pre-warm classifications and initial FSM stages against a live `ExecutionPlan`.
    /// Zero heap allocations, audio-thread safe.
    pub fn sync_prewarm_with_plan(&mut self, plan: &ExecutionPlan) {
        for entry in &mut self.params {
            if entry.prewarm_override == 0 && !entry.is_discrete {
                entry.prewarm_kind = plan.morph_prewarm_kind(entry.node, entry.local_id);
            }
            if let Some(current_val) = plan.parameter_target(entry.node, entry.local_id) {
                entry.prewarm_stage =
                    MorphParamEntry::initial_prewarm_stage(entry.prewarm_kind, current_val);
                entry.fade_out_start = current_val;
            }
        }
        self.settled = false;
    }

    /// Carry smoothing state, locks, pre-warm state, and per-site weights across an off-audio recompile.
    pub fn carry_state_from(&mut self, previous: &Self) {
        self.settled = false;
        self.smoothing_ms = previous.smoothing_ms;
        self.prewarm_enabled = previous.prewarm_enabled;
        self.smoothed_x = previous.smoothed_x;
        self.smoothed_y = previous.smoothed_y;
        self.quality_tier_override = previous.quality_tier_override;

        // Carry per-parameter lock/protect and pre-warm state by stable `(node, local_id)`.
        for entry in &mut self.params {
            if let Some(prev) = previous
                .params
                .iter()
                .find(|p| p.node == entry.node && p.local_id == entry.local_id)
            {
                entry.locked |= prev.locked;
                entry.protected |= prev.protected;
                entry.prewarm_stage = prev.prewarm_stage;
                entry.prewarm_elapsed_s = prev.prewarm_elapsed_s;
                entry.fade_out_start = prev.fade_out_start;
                entry.latched_corner = prev.latched_corner;
                entry.latched_value = prev.latched_value;
            }
        }

        if self.mode == MorphMode::Voronoi {
            let tier = self.quality_tier_override.unwrap_or(QualityTier::Studio);
            let raw = self
                .voronoi_field
                .evaluate_raw(self.smoothed_x, self.smoothed_y);
            let target = apply_quality_pruning(
                raw,
                self.voronoi_field.coords(),
                self.smoothed_x,
                self.smoothed_y,
                tier,
            );
            self.raw_weights = raw;
            self.target_weights = target;

            if self.smoothing_ms > 0.0 && previous.mode == MorphMode::Voronoi {
                let mut carried = VoronoiWeights::empty();
                carried.count = self.voronoi_field.count();
                let mut sum = 0.0f64;
                for (new_idx, id) in self.voronoi_site_ids.iter().enumerate() {
                    if let Some(old_idx) = previous.voronoi_site_ids.iter().position(|s| s == id) {
                        let w = previous.site_weights.weights[old_idx];
                        if w > 0.0 {
                            carried.weights[new_idx] = w;
                            sum += f64::from(w);
                        }
                    }
                }
                if sum > 1.0e-9 {
                    let inv = 1.0 / sum;
                    for i in 0..carried.count {
                        let w = (f64::from(carried.weights[i]) * inv) as f32;
                        carried.weights[i] = w;
                        if w > 0.0 {
                            carried.active_mask |= 1u16 << i;
                        } else if raw.weights[i] > 0.0 {
                            carried.pruned_mask |= 1u16 << i;
                        }
                    }
                    self.site_weights = carried;
                } else {
                    self.site_weights = target;
                }
            } else {
                self.site_weights = target;
            }
        }
    }

    /// Reset smoothed morph coordinates, pre-warm state, and hysteresis latches back to `(0, 0)`.
    /// Zero allocations, audio-thread safe.
    #[inline]
    pub fn reset(&mut self) {
        self.smoothed_x = 0.0;
        self.smoothed_y = 0.0;
        self.initialized = false;
        self.settled = false;
        self.last_eval_sx = f32::NAN;
        self.last_eval_sy = f32::NAN;
        for entry in &mut self.params {
            entry.latched_corner = 0;
            entry.latched_value = f32::NAN;
            entry.last_applied = f32::NAN;
            entry.prewarm_stage = if entry.prewarm_kind == MorphPreWarmKind::None {
                PREWARM_STAGE_ACTIVE
            } else {
                PREWARM_STAGE_SLEEPING
            };
            entry.prewarm_elapsed_s = 0.0;
            entry.fade_out_start = 0.0;
        }
        for route in &mut self.mod_routes {
            route.last_applied_depth = f32::NAN;
        }
        if self.mode == MorphMode::Voronoi {
            let tier = self.quality_tier_override.unwrap_or(QualityTier::Studio);
            let raw = self.voronoi_field.evaluate_raw(0.0, 0.0);
            let target = apply_quality_pruning(raw, self.voronoi_field.coords(), 0.0, 0.0, tier);
            self.raw_weights = raw;
            self.target_weights = target;
            self.site_weights = target;
        } else {
            self.site_weights = corner_weights_for_mode(self.mode, 0.0, 0.0);
            self.target_weights = self.site_weights;
            self.raw_weights = self.site_weights;
        }
    }

    /// Advance exponential smoothing, two-stage silent pre-warm, lock filtering, and apply
    /// interpolated parameters + modulation route depths directly to `plan` (and optionally
    /// mirror into `current_parameter_values`). Strictly zero heap allocations and zero locks.
    #[inline]
    pub fn evaluate_and_apply(
        &mut self,
        target: (f32, f32),
        frames: usize,
        sample_rate: f32,
        snap: bool,
        plan: &mut ExecutionPlan,
        mut current_parameter_values: Option<&mut [f32]>,
    ) -> bool {
        let (target_x, target_y) = target;
        if !target_x.is_finite() || !target_y.is_finite() {
            return false;
        }
        let tx = target_x.clamp(0.0, 1.0);
        let ty = match self.mode {
            MorphMode::OneD => 0.0,
            MorphMode::TwoD | MorphMode::Voronoi => target_y.clamp(0.0, 1.0),
        };
        let dt_s = (frames.max(1) as f32) / sample_rate.max(1.0);

        let alpha = if snap || self.smoothing_ms <= 0.0 {
            self.smoothed_x = tx;
            self.smoothed_y = ty;
            1.0
        } else {
            let tau_s = self.smoothing_ms * 0.001;
            let a = (1.0 - (-dt_s / tau_s).exp()).clamp(0.0, 1.0);
            self.smoothed_x += (tx - self.smoothed_x) * a;
            self.smoothed_y += (ty - self.smoothed_y) * a;
            if (tx - self.smoothed_x).abs() < CONVERGE_EPSILON {
                self.smoothed_x = tx;
            }
            if (ty - self.smoothed_y).abs() < CONVERGE_EPSILON {
                self.smoothed_y = ty;
            }
            a
        };

        let sx = self.smoothed_x;
        let sy = self.smoothed_y;
        let force_apply = !self.initialized;
        self.initialized = true;
        let use_prewarm = self.prewarm_enabled && !snap;
        let tier = self
            .quality_tier_override
            .unwrap_or_else(|| plan.effective_quality_tier());

        // O(1) stationary fast-path: once cursor, site weights, and pre-warm stages have
        // converged and `(sx, sy, tier, use_prewarm)` are unchanged, skip Voronoi math,
        // parameter interpolation, and route scans completely.
        if !force_apply
            && !snap
            && self.settled
            && sx.to_bits() == self.last_eval_sx.to_bits()
            && sy.to_bits() == self.last_eval_sy.to_bits()
            && tier == self.last_eval_tier
            && use_prewarm == self.last_eval_use_prewarm
        {
            return true;
        }

        if self.mode == MorphMode::Voronoi {
            return self.evaluate_and_apply_voronoi(
                sx,
                sy,
                alpha,
                dt_s,
                snap,
                use_prewarm,
                force_apply,
                tier,
                plan,
                current_parameter_values.as_deref_mut(),
            );
        }

        let two_d = self.mode == MorphMode::TwoD;
        let corner_w = corner_weights_for_mode(self.mode, sx, sy);
        self.raw_weights = corner_w;
        self.target_weights = corner_w;
        self.site_weights = corner_w;

        // Pass 1: evaluate continuous parameters first so every linked gate's
        // `prewarm_stage` is up to date before discrete switches check silent pre-selection.
        let mut all_prewarm_settled = true;
        for idx in 0..self.params.len() {
            if self.params[idx].is_discrete || self.params[idx].is_skipped() {
                continue;
            }
            let entry = &mut self.params[idx];
            let raw_value = if entry.is_log && entry.min > 0.0 {
                let lo = f64::from(entry.min);
                let la = f64::from(entry.v_a).max(lo).ln();
                let lb = f64::from(entry.v_b).max(lo).ln();
                let lc = f64::from(entry.v_c).max(lo).ln();
                let ld = f64::from(entry.v_d).max(lo).ln();
                let top = la + (lb - la) * f64::from(sx);
                let bot = lc + (ld - lc) * f64::from(sx);
                let log_v = top + (bot - top) * f64::from(sy);
                (log_v.exp() as f32).clamp(entry.min, entry.max)
            } else {
                bilinear(entry.v_a, entry.v_b, entry.v_c, entry.v_d, sx, sy)
                    .clamp(entry.min, entry.max)
            };

            let value = apply_prewarm_stage(entry, raw_value, dt_s, use_prewarm, tier);
            if !matches!(
                entry.prewarm_stage,
                PREWARM_STAGE_SLEEPING | PREWARM_STAGE_ACTIVE
            ) {
                all_prewarm_settled = false;
            }
            if (force_apply || value.to_bits() != entry.last_applied.to_bits())
                && plan.set_parameter(entry.node, entry.local_id, value)
            {
                if entry.param_index != UNBOUND_PARAM_INDEX
                    && let Some(values) = current_parameter_values.as_deref_mut()
                    && let Some(slot) = values.get_mut(entry.param_index)
                {
                    *slot = value;
                }
                entry.last_applied = value;
            }
        }

        // Pass 2: evaluate discrete parameters (pre-selecting silently while any linked gate
        // is `SLEEPING` or `PREWARMING` so switches flip before audio fades in).
        for idx in 0..self.params.len() {
            if !self.params[idx].is_discrete || self.params[idx].is_skipped() {
                continue;
            }
            let gate_silent = self.params[idx]
                .gate_param_index
                .and_then(|g| self.params.get(g))
                .is_some_and(|gate| {
                    matches!(
                        gate.prewarm_stage,
                        PREWARM_STAGE_SLEEPING | PREWARM_STAGE_PREWARMING
                    )
                });
            let entry = &mut self.params[idx];
            let mut x_high = (entry.latched_corner & 1) != 0;
            let mut y_high = (entry.latched_corner & 2) != 0;
            if gate_silent {
                x_high = sx >= 0.5;
                y_high = two_d && sy >= 0.5;
            } else {
                if sx >= MORPH_HYSTERESIS_HIGH {
                    x_high = true;
                } else if sx <= MORPH_HYSTERESIS_LOW {
                    x_high = false;
                }
                if two_d {
                    if sy >= MORPH_HYSTERESIS_HIGH {
                        y_high = true;
                    } else if sy <= MORPH_HYSTERESIS_LOW {
                        y_high = false;
                    }
                } else {
                    y_high = false;
                }
            }
            entry.latched_corner = u8::from(x_high) | (u8::from(y_high) << 1);
            let picked = match (x_high, y_high) {
                (false, false) => entry.v_a,
                (true, false) => entry.v_b,
                (false, true) => entry.v_c,
                (true, true) => entry.v_d,
            };
            let value = picked.round().clamp(entry.min, entry.max);
            if (force_apply || value.to_bits() != entry.last_applied.to_bits())
                && plan.set_parameter(entry.node, entry.local_id, value)
            {
                if entry.param_index != UNBOUND_PARAM_INDEX
                    && let Some(values) = current_parameter_values.as_deref_mut()
                    && let Some(slot) = values.get_mut(entry.param_index)
                {
                    *slot = value;
                }
                entry.last_applied = value;
            }
        }

        for route in &mut self.mod_routes {
            let depth = bilinear(
                route.depth_a,
                route.depth_b,
                route.depth_c,
                route.depth_d,
                sx,
                sy,
            )
            .clamp(-4.0, 4.0);
            if force_apply || route_depth_changed(depth, route.last_applied_depth) {
                let applied = if !force_apply
                    && plan.set_mod_route_amount_fast(route.route_slot, &route.base_cmd, depth)
                {
                    true
                } else {
                    let mut cmd = route.base_cmd;
                    cmd[5] = depth;
                    plan.apply_node_command(0, graph_cmd::MOD_SET_ROUTE, &cmd)
                };
                if applied {
                    route.last_applied_depth = depth;
                }
            }
        }

        self.last_eval_sx = sx;
        self.last_eval_sy = sy;
        self.last_eval_tier = tier;
        self.last_eval_use_prewarm = use_prewarm;
        self.settled = all_prewarm_settled;

        true
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_and_apply_voronoi(
        &mut self,
        sx: f32,
        sy: f32,
        alpha: f32,
        dt_s: f32,
        snap: bool,
        use_prewarm: bool,
        force_apply: bool,
        tier: QualityTier,
        plan: &mut ExecutionPlan,
        mut current_parameter_values: Option<&mut [f32]>,
    ) -> bool {
        let site_count = self.voronoi_field.count();
        if site_count == 0 {
            return false;
        }

        let raw = self.voronoi_field.evaluate_raw(sx, sy);
        let target = apply_quality_pruning(raw, self.voronoi_field.coords(), sx, sy, tier);
        self.raw_weights = raw;
        self.target_weights = target;

        let all_weights_converged;
        if snap || self.smoothing_ms <= 0.0 || self.site_weights.count != site_count {
            self.site_weights = target;
            all_weights_converged = true;
        } else {
            let mut sum = 0.0f64;
            let mut converged = true;
            for i in 0..site_count {
                let tw = target.weights[i];
                let mut sw = self.site_weights.weights[i];
                sw += (tw - sw) * alpha;
                if (tw - sw).abs() < CONVERGE_EPSILON {
                    sw = tw;
                } else {
                    converged = false;
                }
                if sw < 0.0 {
                    sw = 0.0;
                }
                self.site_weights.weights[i] = sw;
                sum += f64::from(sw);
            }
            all_weights_converged = converged;
            if converged {
                self.site_weights = target;
            } else {
                for w in self
                    .site_weights
                    .weights
                    .iter_mut()
                    .take(MAX_VORONOI_SITES)
                    .skip(site_count)
                {
                    *w = 0.0;
                }
                let mut active_mask: u16 = 0;
                let mut pruned_mask: u16 = 0;
                if sum > 1.0e-12 {
                    let inv_sum = 1.0 / sum;
                    for i in 0..site_count {
                        let w = if self.site_weights.weights[i] > 0.0 {
                            (f64::from(self.site_weights.weights[i]) * inv_sum) as f32
                        } else {
                            0.0
                        };
                        self.site_weights.weights[i] = w;
                        if w > 0.0 {
                            active_mask |= 1u16 << i;
                        } else if raw.weights[i] > 0.0 {
                            pruned_mask |= 1u16 << i;
                        }
                    }
                }
                self.site_weights.count = site_count;
                self.site_weights.active_mask = active_mask;
                self.site_weights.pruned_mask = pruned_mask;
            }
        }

        let weights = self.site_weights.weights;

        // Pass 1: continuous parameters (updating pre-warm stages first).
        let mut all_prewarm_settled = true;
        for idx in 0..self.params.len() {
            if self.params[idx].is_discrete || self.params[idx].is_skipped() {
                continue;
            }
            let entry = &mut self.params[idx];
            let raw_value = if entry.is_log && entry.min > 0.0 {
                let lo = f64::from(entry.min);
                let mut log_acc = 0.0f64;
                let mut w_sum = 0.0f64;
                for i in 0..site_count {
                    let w = weights[i];
                    if w > 0.0 {
                        let fw = f64::from(w);
                        log_acc += fw * f64::from(entry.site_values[i]).max(lo).ln();
                        w_sum += fw;
                    }
                }
                let val = if w_sum > 1.0e-12 {
                    (log_acc / w_sum).exp() as f32
                } else {
                    entry.min
                };
                val.clamp(entry.min, entry.max)
            } else {
                let mut acc = 0.0f64;
                for i in 0..site_count {
                    let w = weights[i];
                    if w > 0.0 {
                        acc += f64::from(w) * f64::from(entry.site_values[i]);
                    }
                }
                (acc as f32).clamp(entry.min, entry.max)
            };

            let value = apply_prewarm_stage(entry, raw_value, dt_s, use_prewarm, tier);
            if !matches!(
                entry.prewarm_stage,
                PREWARM_STAGE_SLEEPING | PREWARM_STAGE_ACTIVE
            ) {
                all_prewarm_settled = false;
            }
            if (force_apply || value.to_bits() != entry.last_applied.to_bits())
                && plan.set_parameter(entry.node, entry.local_id, value)
            {
                if entry.param_index != UNBOUND_PARAM_INDEX
                    && let Some(values) = current_parameter_values.as_deref_mut()
                    && let Some(slot) = values.get_mut(entry.param_index)
                {
                    *slot = value;
                }
                entry.last_applied = value;
            }
        }

        // Pass 2: discrete parameters (silent pre-switch while linked gate is SLEEPING / PREWARMING).
        for idx in 0..self.params.len() {
            if !self.params[idx].is_discrete || self.params[idx].is_skipped() {
                continue;
            }
            let gate_silent = self.params[idx]
                .gate_param_index
                .and_then(|g| self.params.get(g))
                .is_some_and(|gate| {
                    matches!(
                        gate.prewarm_stage,
                        PREWARM_STAGE_SLEEPING | PREWARM_STAGE_PREWARMING
                    )
                });
            let entry = &mut self.params[idx];
            let value = resolve_voronoi_discrete(entry, &weights, site_count, gate_silent);
            if (force_apply || value.to_bits() != entry.last_applied.to_bits())
                && plan.set_parameter(entry.node, entry.local_id, value)
            {
                if entry.param_index != UNBOUND_PARAM_INDEX
                    && let Some(values) = current_parameter_values.as_deref_mut()
                    && let Some(slot) = values.get_mut(entry.param_index)
                {
                    *slot = value;
                }
                entry.last_applied = value;
            }
        }

        for route in &mut self.mod_routes {
            let mut acc = 0.0f64;
            for i in 0..site_count {
                let w = weights[i];
                if w > 0.0 {
                    acc += f64::from(w) * f64::from(route.site_depths[i]);
                }
            }
            let depth = (acc as f32).clamp(-4.0, 4.0);
            if force_apply || route_depth_changed(depth, route.last_applied_depth) {
                let applied = if !force_apply
                    && plan.set_mod_route_amount_fast(route.route_slot, &route.base_cmd, depth)
                {
                    true
                } else {
                    let mut cmd = route.base_cmd;
                    cmd[5] = depth;
                    plan.apply_node_command(0, graph_cmd::MOD_SET_ROUTE, &cmd)
                };
                if applied {
                    route.last_applied_depth = depth;
                }
            }
        }

        self.last_eval_sx = sx;
        self.last_eval_sy = sy;
        self.last_eval_tier = tier;
        self.last_eval_use_prewarm = use_prewarm;
        self.settled = all_prewarm_settled && all_weights_converged;

        true
    }
}

/// Ignore sub-0.0001 modulation-depth jitter during continuous morph smoothing unless
/// crossing exact zero (so routes cleanly settle to zero and wake immediately).
const MORPH_ROUTE_DEPTH_EPSILON: f32 = 1.0e-4;

#[inline]
fn route_depth_changed(depth: f32, last_applied: f32) -> bool {
    !last_applied.is_finite()
        || (depth == 0.0) != (last_applied == 0.0)
        || (depth - last_applied).abs() > MORPH_ROUTE_DEPTH_EPSILON
}

/// C² quintic smoothstep `u^3 * (u * (6u - 15) + 10)` on `[0, 1]`.
#[inline]
fn quintic_c2(u: f32) -> f32 {
    let t = u.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Two-stage silent pre-warm + C² fade-in / fade-out state machine for demand-gated
/// `gain` (`-94 dB` wake) and `linearBlend.mix` (`-75 dB` wake) entries.
#[inline]
fn apply_prewarm_stage(
    entry: &mut MorphParamEntry,
    target: f32,
    dt_s: f32,
    enabled: bool,
    tier: QualityTier,
) -> f32 {
    if !enabled || entry.is_discrete || entry.prewarm_kind == MorphPreWarmKind::None {
        if entry.prewarm_kind != MorphPreWarmKind::None {
            entry.prewarm_stage = if target > SLEEP_THRESHOLD {
                PREWARM_STAGE_ACTIVE
            } else {
                PREWARM_STAGE_SLEEPING
            };
            entry.prewarm_elapsed_s = 0.0;
        }
        return target;
    }

    let wake = entry.prewarm_kind.wake_level().clamp(entry.min, entry.max);
    let wants_active = target > SLEEP_THRESHOLD;

    match entry.prewarm_stage {
        PREWARM_STAGE_SLEEPING => {
            if !wants_active {
                0.0
            } else {
                entry.prewarm_stage = PREWARM_STAGE_PREWARMING;
                entry.prewarm_elapsed_s = dt_s;
                wake.min(target)
            }
        }
        PREWARM_STAGE_PREWARMING => {
            if !wants_active {
                entry.prewarm_stage = PREWARM_STAGE_POST_SETTLE;
                entry.prewarm_elapsed_s = 0.0;
                wake
            } else {
                entry.prewarm_elapsed_s += dt_s;
                if entry.prewarm_elapsed_s >= PREWARM_SETTLE_SECONDS {
                    entry.prewarm_stage = PREWARM_STAGE_FADING_IN;
                    entry.prewarm_elapsed_s = 0.0;
                }
                wake.min(target)
            }
        }
        PREWARM_STAGE_FADING_IN => {
            if !wants_active {
                let u = (entry.prewarm_elapsed_s / PREWARM_FADE_IN_SECONDS).clamp(0.0, 1.0);
                let cur = if entry.last_applied.is_finite() {
                    entry.last_applied
                } else {
                    wake + (target - wake) * quintic_c2(u)
                };
                entry.fade_out_start = cur.max(wake);
                entry.prewarm_stage = PREWARM_STAGE_FADING_OUT;
                entry.prewarm_elapsed_s = 0.0;
                entry.fade_out_start
            } else {
                entry.prewarm_elapsed_s += dt_s;
                if entry.prewarm_elapsed_s >= PREWARM_FADE_IN_SECONDS {
                    entry.prewarm_stage = PREWARM_STAGE_ACTIVE;
                    entry.prewarm_elapsed_s = 0.0;
                    target
                } else {
                    let s = quintic_c2(entry.prewarm_elapsed_s / PREWARM_FADE_IN_SECONDS);
                    (wake + (target - wake) * s).clamp(entry.min, entry.max)
                }
            }
        }
        PREWARM_STAGE_ACTIVE => {
            let fade_out_s = if tier == QualityTier::Eco {
                PREWARM_ECO_FADE_OUT_SECONDS
            } else {
                PREWARM_FADE_OUT_SECONDS
            };
            if wants_active {
                target
            } else {
                let start = if entry.last_applied.is_finite() && entry.last_applied > wake {
                    entry.last_applied
                } else {
                    wake
                };
                entry.fade_out_start = start;
                entry.prewarm_stage = PREWARM_STAGE_FADING_OUT;
                entry.prewarm_elapsed_s = dt_s;
                if entry.prewarm_elapsed_s >= fade_out_s {
                    entry.prewarm_stage = PREWARM_STAGE_POST_SETTLE;
                    entry.prewarm_elapsed_s = 0.0;
                    wake
                } else {
                    let s = quintic_c2(entry.prewarm_elapsed_s / fade_out_s);
                    (start + (wake - start) * s).clamp(entry.min, entry.max)
                }
            }
        }
        PREWARM_STAGE_FADING_OUT => {
            let fade_out_s = if tier == QualityTier::Eco {
                PREWARM_ECO_FADE_OUT_SECONDS
            } else {
                PREWARM_FADE_OUT_SECONDS
            };
            if wants_active {
                entry.prewarm_stage = PREWARM_STAGE_FADING_IN;
                entry.prewarm_elapsed_s = 0.0;
                let cur = if entry.last_applied.is_finite() {
                    entry.last_applied
                } else {
                    wake
                };
                cur.max(wake).min(target)
            } else {
                entry.prewarm_elapsed_s += dt_s;
                if entry.prewarm_elapsed_s >= fade_out_s {
                    entry.prewarm_stage = PREWARM_STAGE_POST_SETTLE;
                    entry.prewarm_elapsed_s = 0.0;
                    wake
                } else {
                    let s = quintic_c2(entry.prewarm_elapsed_s / fade_out_s);
                    (entry.fade_out_start + (wake - entry.fade_out_start) * s)
                        .clamp(entry.min, entry.max)
                }
            }
        }
        _ => {
            // PREWARM_STAGE_POST_SETTLE
            let post_settle_s = if tier == QualityTier::Eco {
                PREWARM_ECO_POST_SETTLE_SECONDS
            } else {
                PREWARM_POST_SETTLE_SECONDS
            };
            if wants_active {
                entry.prewarm_stage = PREWARM_STAGE_FADING_IN;
                entry.prewarm_elapsed_s = 0.0;
                wake.min(target)
            } else {
                entry.prewarm_elapsed_s += dt_s;
                if entry.prewarm_elapsed_s >= post_settle_s {
                    entry.prewarm_stage = PREWARM_STAGE_SLEEPING;
                    entry.prewarm_elapsed_s = 0.0;
                    0.0
                } else {
                    wake
                }
            }
        }
    }
}

/// Compile deduplicated modulation route entries across morph corner/site snapshots.
pub fn compile_morph_mod_routes(snapshots: &[&MorphSnapshot]) -> Vec<MorphModRouteEntry> {
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    struct ModRouteIdentity {
        src_slot: usize,
        dst_node: NodeId,
        dst_param: u32,
        bipolar: bool,
        stereo: bool,
        scale: u8,
        aux_src_slot: Option<usize>,
    }

    struct Acc {
        template: ModRouteSpec,
        depths: [f32; MAX_VORONOI_SITES],
    }

    let mut grouped: BTreeMap<ModRouteIdentity, Acc> = BTreeMap::new();
    for (site_idx, snap) in snapshots.iter().enumerate().take(MAX_VORONOI_SITES) {
        for route in &snap.mod_routes {
            if !route.active || route.bypass || !route.amount.is_finite() {
                continue;
            }
            let key = ModRouteIdentity {
                src_slot: route.src_slot,
                dst_node: route.dst_node,
                dst_param: route.dst_param,
                bipolar: route.bipolar,
                stereo: route.stereo,
                scale: route.scale as u8,
                aux_src_slot: route.aux_src_slot,
            };
            let acc = grouped.entry(key).or_insert_with(|| Acc {
                template: route.clone(),
                depths: [0.0; MAX_VORONOI_SITES],
            });
            acc.depths[site_idx] = route.amount;
        }
    }

    let mut used_slots = [false; MAX_MOD_ROUTES];
    let mut entries = Vec::with_capacity(grouped.len().min(MAX_MOD_ROUTES));
    let mut deferred: Vec<Acc> = Vec::new();

    for acc in grouped.into_values() {
        if acc.template.slot < MAX_MOD_ROUTES && !used_slots[acc.template.slot] {
            used_slots[acc.template.slot] = true;
            entries.push(build_route_entry(
                acc.template.slot,
                &acc.template,
                acc.depths,
            ));
        } else {
            deferred.push(acc);
        }
    }

    for acc in deferred {
        let Some(slot) = used_slots.iter().position(|&used| !used) else {
            break;
        };
        used_slots[slot] = true;
        entries.push(build_route_entry(slot, &acc.template, acc.depths));
    }

    entries.sort_by_key(|entry| entry.route_slot);
    entries
}

fn build_route_entry(
    slot: usize,
    template: &ModRouteSpec,
    depths: [f32; MAX_VORONOI_SITES],
) -> MorphModRouteEntry {
    let mut normalized = template.clone();
    normalized.slot = slot;
    normalized.active = true;
    normalized.bypass = false;
    let mut base_cmd = normalized.to_command_args();
    let flags = (base_cmd[1].round().max(0.0) as u32 | MOD_FLAG_ACTIVE) & !MOD_FLAG_BYPASS;
    base_cmd[1] = flags as f32;
    base_cmd[5] = 0.0;
    MorphModRouteEntry {
        route_slot: slot,
        base_cmd,
        depth_a: depths[0],
        depth_b: depths[1],
        depth_c: depths[2],
        depth_d: depths[3],
        site_depths: depths,
        last_applied_depth: f32::NAN,
    }
}

#[inline]
fn resolve_voronoi_discrete(
    entry: &mut MorphParamEntry,
    weights: &[f32; MAX_VORONOI_SITES],
    site_count: usize,
    gate_silent: bool,
) -> f32 {
    let mut distinct_vals = [0.0f32; MAX_VORONOI_SITES];
    let mut distinct_weights = [0.0f32; MAX_VORONOI_SITES];
    let mut distinct_count = 0usize;

    for i in 0..site_count {
        let w = weights[i];
        let val = entry.site_values[i].round().clamp(entry.min, entry.max);
        let canonical = if val == 0.0 { 0.0 } else { val };
        if let Some(slot) =
            (0..distinct_count).find(|&k| distinct_vals[k].to_bits() == canonical.to_bits())
        {
            distinct_weights[slot] += w;
        } else if distinct_count < MAX_VORONOI_SITES {
            distinct_vals[distinct_count] = canonical;
            distinct_weights[distinct_count] = w;
            distinct_count += 1;
        }
    }

    if distinct_count == 0 {
        return entry.min;
    }

    let mut best_idx = 0usize;
    let mut second_w = 0.0f32;
    for k in 1..distinct_count {
        if distinct_weights[k] > distinct_weights[best_idx] {
            second_w = distinct_weights[best_idx];
            best_idx = k;
        } else if distinct_weights[k] > second_w {
            second_w = distinct_weights[k];
        }
    }
    let best_val = distinct_vals[best_idx];
    let best_w = distinct_weights[best_idx];

    let latched_present = !entry.latched_value.is_nan()
        && (0..distinct_count).any(|k| distinct_vals[k].to_bits() == entry.latched_value.to_bits());

    if !latched_present || gate_silent {
        entry.latched_value = best_val;
        return best_val;
    }

    // Flip only when dominant weight passes hysteresis high AND leads the runner-up by the ridge margin.
    if best_val.to_bits() != entry.latched_value.to_bits()
        && best_w >= MORPH_HYSTERESIS_HIGH
        && (best_w - second_w) >= VORONOI_DISCRETE_RIDGE_MARGIN
    {
        entry.latched_value = best_val;
    }

    entry.latched_value
}

#[inline]
pub fn corner_weights_for_mode(mode: MorphMode, x: f32, y: f32) -> VoronoiWeights {
    let mut out = VoronoiWeights::empty();
    match mode {
        MorphMode::OneD => {
            out.count = 2;
            out.weights[0] = 1.0 - x;
            out.weights[1] = x;
            if out.weights[0] > 0.0 {
                out.active_mask |= 1 << 0;
            }
            if out.weights[1] > 0.0 {
                out.active_mask |= 1 << 1;
            }
        }
        MorphMode::TwoD => {
            let ix = 1.0 - x;
            let iy = 1.0 - y;
            out.count = 4;
            out.weights[0] = ix * iy;
            out.weights[1] = x * iy;
            out.weights[2] = ix * y;
            out.weights[3] = x * y;
            for (i, &w) in out.weights[..4].iter().enumerate() {
                if w > 0.0 {
                    out.active_mask |= 1u16 << i;
                }
            }
        }
        MorphMode::Voronoi => {}
    }
    out
}

#[inline]
fn bilinear(a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) -> f32 {
    let top = a + (b - a) * x;
    let bottom = c + (d - c) * x;
    top + (bottom - top) * y
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
    use manifold_node::{graph_cmd, resource};

    fn build_morph_test_plan() -> ExecutionPlan {
        // Node 1: morphX ControlValue
        // Node 2: morphY ControlValue
        // Node 3: InputRaw
        // Node 4: Gain (demand-gated, starts 0.0)
        // Node 5: LinearBlend (demand-gated, starts 0.0)
        // Node 6: ControlValue (continuous unlocked param)
        // Node 7: Output
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::ControlValue { value: 0.0 },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::ControlValue { value: 0.0 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::LinearBlend { mix: 0.0 },
                },
                NodeSpec {
                    id: 6,
                    kind: NodeKind::ControlValue { value: 0.25 },
                },
                NodeSpec {
                    id: 7,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 1,
                },
                Connection {
                    from: 5,
                    output_port: 0,
                    to: 7,
                    input_port: 0,
                },
            ],
        };
        graph.compile(48_000.0, 128).expect("compile morph plan")
    }

    #[test]
    fn morph_prewarm_two_stage_wake_fade_in_and_sleep_under_step_jump() {
        let mut plan = build_morph_test_plan();
        // 2-site Voronoi bank: site 0 @ (0, 0.5) has gain=0, blend=0, cv=0.2;
        // site 1 @ (1, 0.5) has gain=1.0, blend=0.8, cv=0.9.
        let meta = [
            2.0, // Voronoi
            2.0, // 2 sites
            3.0, // 3 params
            0.0, // 0 mod routes
            0.0, // smoothing_ms = 0 (instant DAW step jump)
            1.0, // prewarm enabled
            1.0, 0.0, 0.0, 1.0, // X axis: node 1 param 0 [0..1]
            2.0, 0.0, 0.0, 1.0, // Y axis: node 2 param 0 [0..1]
        ];
        #[rustfmt::skip]
        let data = [
            // Site coords
            0.0, 0.5,
            1.0, 0.5,
            // Param 0: node 4 (Gain) param 0, auto prewarm
            4.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0,
            // Param 1: node 5 (LinearBlend) param 0, auto prewarm
            5.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.8,
            // Param 2: node 6 (ControlValue) param 0, no prewarm
            6.0, 0.0, 0.0, 0.0, 1.0, 0.2, 0.2, 0.9,
        ];
        assert!(plan.load_node_resource(0, 0, resource::MORPH_BANK, &meta, &data));

        let in_l = [0.25f32; 128];
        let in_r = [0.25f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];

        // Start at (0.0, 0.5): gain & blend stay at 0.0 (sleeping).
        assert!(plan.set_parameter(1, 0, 0.0));
        assert!(plan.set_parameter(2, 0, 0.5));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert_eq!(plan.parameter_target(4, 0), Some(0.0));
        assert_eq!(plan.parameter_target(5, 0), Some(0.0));
        assert!((plan.parameter_target(6, 0).unwrap() - 0.2).abs() < 1e-5);

        // Instant DAW step jump to (1.0, 0.5):
        // Block 1 wakes silently at -94 dB (2e-5) / -75 dB (1.8e-4), NEVER jumping straight to 1.0!
        assert!(plan.set_parameter(1, 0, 1.0));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        let g1 = plan.parameter_target(4, 0).unwrap();
        let b1 = plan.parameter_target(5, 0).unwrap();
        assert!((g1 - PREWARM_GAIN_WAKE).abs() < 1e-7, "gain wake={g1}");
        assert!((b1 - PREWARM_BLEND_WAKE).abs() < 1e-7, "blend wake={b1}");
        // Non-gain CV jumps immediately as expected.
        assert!((plan.parameter_target(6, 0).unwrap() - 0.9).abs() < 1e-5);

        // Stay at wake floor through settle blocks (~50 ms = ~19 blocks @ 128/48k).
        for _ in 0..15 {
            plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        }
        assert!(
            plan.parameter_target(4, 0).unwrap() <= PREWARM_GAIN_WAKE + 1e-6,
            "must still be settling during silent pre-warm"
        );

        // Advance through C² fade-in (~25 more blocks -> > 100 ms total): smoothly reaches target!
        let mut saw_mid = false;
        for _ in 0..30 {
            plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
            let g = plan.parameter_target(4, 0).unwrap();
            if g > 0.05 && g < 0.95 {
                saw_mid = true;
            }
        }
        assert!(saw_mid, "expected smooth C² fade-in trajectory");
        assert!((plan.parameter_target(4, 0).unwrap() - 1.0).abs() < 1e-5);
        assert!((plan.parameter_target(5, 0).unwrap() - 0.8).abs() < 1e-5);

        // Step back to (0.0, 0.5): fades down smoothly + post-settles before hitting 0.0 sleep.
        assert!(plan.set_parameter(1, 0, 0.0));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!(
            plan.parameter_target(4, 0).unwrap() > 0.5,
            "must fade down smoothly rather than snapping to 0.0"
        );
        for _ in 0..30 {
            plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        }
        assert_eq!(plan.parameter_target(4, 0), Some(0.0));
        assert_eq!(plan.parameter_target(5, 0), Some(0.0));
    }

    #[test]
    fn morph_locks_move_site_and_node_zero_telemetry_meters() {
        let mut plan = build_morph_test_plan();
        let meta = [
            2.0, 2.0, 2.0, 0.0, 0.0, 0.0, // Voronoi, 2 sites, 2 params, no smoothing/prewarm
            1.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, 1.0,
        ];
        #[rustfmt::skip]
        let data = [
            0.0, 0.5,
            1.0, 0.5,
            4.0, 0.0, 0.0, 0.0, 1.0, 0.1, 0.1, 0.9,
            6.0, 0.0, 0.0, 0.0, 1.0, 0.2, 0.2, 0.8,
        ];
        assert!(plan.load_node_resource(0, 0, resource::MORPH_BANK, &meta, &data));

        // Lock node 4 param 0 (flags = 1) and leave node 6 unlocked.
        assert!(plan.apply_node_command(0, graph_cmd::MORPH_SET_LOCK, &[4.0, 0.0, 1.0]));
        assert!(plan.set_parameter(4, 0, 0.33));
        assert!(plan.set_parameter(1, 0, 1.0));
        assert!(plan.set_parameter(2, 0, 0.5));

        let in_l = [0.0f32; 128];
        let in_r = [0.0f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);

        // Locked param stayed untouched; unlocked param morphed to 0.8.
        assert!((plan.parameter_target(4, 0).unwrap() - 0.33).abs() < 1e-5);
        assert!((plan.parameter_target(6, 0).unwrap() - 0.8).abs() < 1e-5);

        // NodeId(0) meters expose exact weights & status.
        assert!((plan.node_meter(0, 0).unwrap() - 0.0).abs() < 1e-4);
        assert!((plan.node_meter(0, 1).unwrap() - 1.0).abs() < 1e-4);
        assert_eq!(plan.node_meter(0, 16), Some(2.0));
        assert_eq!(plan.node_meter(0, 21), Some(1.0));

        // Export resource::MORPH_TELEMETRY matches meter readback.
        let mut tel_meta = [0.0f32; MORPH_TELEMETRY_META_LEN];
        let mut tel_data = [0.0f32; MORPH_TELEMETRY_DATA_LEN];
        assert_eq!(
            plan.export_node_resource(
                0,
                0,
                resource::MORPH_TELEMETRY,
                0,
                &mut tel_meta,
                &mut tel_data
            ),
            Some((MORPH_TELEMETRY_META_LEN, MORPH_TELEMETRY_DATA_LEN))
        );
        assert_eq!(tel_meta[0], 1.0);
        assert_eq!(tel_meta[2], 2.0);
        assert!((tel_data[1] - 1.0).abs() < 1e-4);

        // Clear locks -> locked param now snaps into place on next block!
        assert!(plan.apply_node_command(0, graph_cmd::MORPH_CLEAR_LOCKS, &[1.0, 1.0]));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!((plan.parameter_target(4, 0).unwrap() - 0.9).abs() < 1e-5);

        // Move site 0 right onto cursor (1.0, 0.5) and site 1 away to (0.0, 0.5):
        assert!(plan.apply_node_command(0, graph_cmd::MORPH_MOVE_SITE, &[1.0, 0.0, 0.5]));
        assert!(plan.apply_node_command(0, graph_cmd::MORPH_MOVE_SITE, &[0.0, 1.0, 0.5]));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!((plan.parameter_target(4, 0).unwrap() - 0.1).abs() < 1e-5);

        // Clear morph bank -> inactive.
        assert!(plan.apply_node_command(0, graph_cmd::MORPH_CLEAR, &[]));
        assert_eq!(plan.node_meter(0, 21), Some(0.0));
    }

    #[test]
    fn multi_hop_cv_math_prewarm_log_scale_and_gate_aware_discrete_preselect() {
        // Multi-hop ControlValue(10) -> CvMath(Add, 11) -> CvMath(Max, 12) -> Gain(13)
        // and ControlValue(20) -> CvMath(Add, 21) -> LinearBlend(22)
        // plus discrete switch ControlValue(30) linked to gate 10, and log-scale cutoff ControlValue(40).
        let gain_level_port = 1;
        let blend_mix_port = 2;
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::ControlValue { value: 0.0 },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::ControlValue { value: 0.5 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 10,
                    kind: NodeKind::ControlValue { value: 0.0 },
                },
                NodeSpec {
                    id: 11,
                    kind: NodeKind::CvMath {
                        operation: 0, // Add
                        constant: 0.0,
                    },
                },
                NodeSpec {
                    id: 12,
                    kind: NodeKind::CvMath {
                        operation: 5, // Maximum
                        constant: 0.0,
                    },
                },
                NodeSpec {
                    id: 13,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 20,
                    kind: NodeKind::ControlValue { value: 0.0 },
                },
                NodeSpec {
                    id: 21,
                    kind: NodeKind::CvMath {
                        operation: 0, // Add
                        constant: 0.0,
                    },
                },
                NodeSpec {
                    id: 22,
                    kind: NodeKind::LinearBlend { mix: 0.0 },
                },
                NodeSpec {
                    id: 30,
                    kind: NodeKind::ControlValue { value: 0.0 },
                },
                NodeSpec {
                    id: 40,
                    kind: NodeKind::ControlValue { value: 100.0 },
                },
                NodeSpec {
                    id: 50,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 10,
                    output_port: 0,
                    to: 11,
                    input_port: 0,
                },
                Connection {
                    from: 11,
                    output_port: 0,
                    to: 12,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 13,
                    input_port: 0,
                },
                Connection {
                    from: 12,
                    output_port: 0,
                    to: 13,
                    input_port: gain_level_port,
                },
                Connection {
                    from: 20,
                    output_port: 0,
                    to: 21,
                    input_port: 0,
                },
                Connection {
                    from: 13,
                    output_port: 0,
                    to: 22,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 22,
                    input_port: 1,
                },
                Connection {
                    from: 21,
                    output_port: 0,
                    to: 22,
                    input_port: blend_mix_port,
                },
                Connection {
                    from: 22,
                    output_port: 0,
                    to: 50,
                    input_port: 0,
                },
            ],
        };
        let mut plan = graph.compile(48_000.0, 128).unwrap();

        // Multi-hop prewarm classification through 3 hops (Gain) and 2 hops (LinearBlend).
        assert_eq!(plan.morph_prewarm_kind(10, 0), MorphPreWarmKind::Gain);
        assert_eq!(
            plan.morph_prewarm_kind(20, 0),
            MorphPreWarmKind::LinearBlend
        );

        // Build Voronoi bank with 2 sites at (0.0, 0.5) and (1.0, 0.5):
        // param 0: gate node 10 (site0=0.0, site1=1.0, auto prewarm -> Gain)
        // param 1: discrete switch node 30 (site0=0.0, site1=3.0, linked to gate param 0!)
        // param 2: log-scale cutoff node 40 (site0=100.0, site1=10000.0, MORPH_PARAM_FLAG_LOG)
        let meta: [f32; MORPH_BANK_META_LEN] = [
            2.0, // Voronoi
            2.0, // 2 sites
            3.0, // 3 params
            0.0, // 0 mod routes
            0.0, // smoothing_ms = 0 (instant cursor)
            1.0, // prewarm enabled
            1.0, 0.0, 0.0, 1.0, // X axis = node 1
            2.0, 0.0, 0.0, 1.0, // Y axis = node 2
        ];
        let discrete_linked_flags =
            (MORPH_PARAM_FLAG_DISCRETE | (1u32 << MORPH_PARAM_GATE_SHIFT)) as f32;
        let data: Vec<f32> = vec![
            0.0,
            0.5,
            1.0,
            0.5,
            // param 0: gate (node 10, auto prewarm -> Gain, starts sleeping at 0.0)
            10.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            0.0,
            1.0,
            // param 1: discrete switch (node 30, linked to param 0)
            30.0,
            0.0,
            discrete_linked_flags,
            0.0,
            4.0,
            0.0,
            0.0,
            3.0,
            // param 2: log-scale cutoff (node 40, 100 Hz -> 10,000 Hz)
            40.0,
            0.0,
            MORPH_PARAM_FLAG_LOG as f32,
            20.0,
            20_000.0,
            100.0,
            100.0,
            10_000.0,
        ];
        assert!(plan.load_node_resource(0, 0, resource::MORPH_BANK, &meta, &data));

        let in_l = [0.0f32; 128];
        let in_r = [0.0f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];

        // Block 1 at x = 0.0: gate sleeps at 0.0, discrete = 0.0, cutoff = 100 Hz.
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert_eq!(plan.parameter_target(10, 0), Some(0.0));
        assert_eq!(plan.parameter_target(30, 0), Some(0.0));
        assert!((plan.parameter_target(40, 0).unwrap() - 100.0).abs() < 1e-3);

        // Move cursor to x = 0.51 (site1 leads 51% vs 49% — below normal 53% ridge!).
        // Because gate node 10 transitions SLEEPING -> PREWARMING (-94 dB silent wake),
        // the linked discrete switch MUST pre-select 3.0 silently before audio fades in!
        assert!(plan.set_parameter(1, 0, 0.51));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!(
            (plan.parameter_target(10, 0).unwrap() - PREWARM_GAIN_WAKE).abs() < 1e-7,
            "multi-hop gate must wake silently at PREWARM_GAIN_WAKE, got {:?}",
            plan.parameter_target(10, 0)
        );
        assert_eq!(
            plan.parameter_target(30, 0),
            Some(3.0),
            "discrete switch linked to PREWARMING gate must pre-select silently before fade-in"
        );

        // Check geometric/log midpoint at exact x = 0.50: sqrt(100 * 10000) = 1000 Hz!
        assert!(plan.set_parameter(1, 0, 0.50));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        let mid_hz = plan.parameter_target(40, 0).unwrap();
        assert!(
            (mid_hz - 1000.0).abs() < 10.0,
            "MORPH_PARAM_FLAG_LOG midpoint between 100 and 10000 must be ~1000 Hz (got {mid_hz})"
        );
    }

    #[test]
    fn morph_mod_route_depth_fast_path_updates_targets_and_avoids_demand_recompute() {
        use crate::graph::{
            Connection, GraphDescription, ModReduction, ModSourceSpec, NodeKind, NodeSpec,
        };
        use manifold_node::resource;

        // Build a graph with 2 morph axes, 1 constant mod source (`1.0`), and 128 target
        // `ControlValue` nodes whose values are modulated via morphed mod routes.
        let mut nodes = vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::ControlValue { value: 0.0 }, // morphX
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::ControlValue { value: 0.5 }, // morphY
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::ControlValue { value: 1.0 }, // mod src = 1.0
            },
            NodeSpec {
                id: 4,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 5,
                kind: NodeKind::Gain { gain: 1.0 },
            },
            NodeSpec {
                id: 999,
                kind: NodeKind::Output,
            },
        ];
        let route_count = 128usize;
        for i in 0..route_count {
            nodes.push(NodeSpec {
                id: 100 + i as u64,
                kind: NodeKind::ControlValue { value: 0.0 },
            });
        }
        let desc = GraphDescription {
            nodes,
            connections: vec![
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 5,
                    input_port: 1,
                },
                Connection {
                    from: 5,
                    output_port: 0,
                    to: 999,
                    input_port: 0,
                },
            ],
        };
        let mut plan = desc.compile(48_000.0, 128).expect("compile graph");
        plan.set_idle_sleep(true);
        plan.set_mod_telemetry_active(true);
        assert!(plan.register_mod_source(&ModSourceSpec {
            slot: 0,
            lanes: vec![(3, 0)],
            reduction: ModReduction::First,
            bipolar: false,
        }));

        // Build Voronoi MORPH_BANK with 2 sites at (0, 0.5) and (1, 0.5) and 128 morphed mod routes.
        let meta: [f32; MORPH_BANK_META_LEN] = [
            2.0,                // Voronoi
            2.0,                // 2 sites
            0.0,                // 0 params
            route_count as f32, // 128 mod routes
            0.0,                // instant cursor
            0.0,                // prewarm off
            1.0,
            0.0,
            0.0,
            1.0, // X axis = node 1
            2.0,
            0.0,
            0.0,
            1.0, // Y axis = node 2
        ];
        let mut data: Vec<f32> = vec![0.0, 0.5, 1.0, 0.5];
        for i in 0..route_count {
            let dst_node = (100 + i) as f32;
            let site0_depth = 0.0;
            let site1_depth = 0.25 + (i as f32) * 0.005;
            data.push(i as f32); // route_slot
            data.extend_from_slice(&[
                i as f32,
                MOD_FLAG_ACTIVE as f32,
                0.0,      // src_slot
                dst_node, // dst_node
                0.0,      // dst_param
                0.0,      // initial depth
                0.0,      // power
                0.0,      // linear scale
                0.0,      // min
                1.0,      // max
                0.0,      // aux_src
                0.0,      // aux_amt
            ]);
            data.push(site0_depth);
            data.push(site1_depth);
        }
        assert!(plan.load_node_resource(0, 0, resource::MORPH_BANK, &meta, &data));

        let in_l = [0.0f32; 128];
        let in_r = [0.0f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];

        // Block 1 initializes all 128 routes at x = 0.0 -> all depths 0.0.
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!(!plan.is_demand_dirty());
        assert!((plan.mod_target_effective(100, 0).unwrap().0 - 0.0).abs() < 1e-4);
        assert!((plan.mod_target_effective(227, 0).unwrap().0 - 0.0).abs() < 1e-4);

        // Direct depth-only MOD_SET_ROUTE via apply_node_command must take O(1) DepthOnly
        // path without marking demand dirty.
        let depth_only_cmd = [
            0.0,
            MOD_FLAG_ACTIVE as f32,
            0.0,
            100.0,
            0.0,
            0.5,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            0.0,
        ];
        assert!(plan.apply_node_command(0, graph_cmd::MOD_SET_ROUTE, &depth_only_cmd));
        assert!(
            !plan.is_demand_dirty(),
            "depth-only MOD_SET_ROUTE must not mark demand_dirty"
        );

        // Changing topology flags (bypass) must still take the TopologyChanged path.
        let mut bypass_cmd = depth_only_cmd;
        bypass_cmd[1] = (MOD_FLAG_ACTIVE | crate::graph::MOD_FLAG_BYPASS) as f32;
        assert!(plan.apply_node_command(0, graph_cmd::MOD_SET_ROUTE, &bypass_cmd));
        assert!(
            plan.is_demand_dirty(),
            "bypass toggle on MOD_SET_ROUTE must mark demand_dirty"
        );
        // Restore active route 0 before sweep.
        assert!(plan.apply_node_command(0, graph_cmd::MOD_SET_ROUTE, &depth_only_cmd));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!(!plan.is_demand_dirty());

        // Sweep x across 16 positions: every route takes the O(1) fast depth update path
        // without re-dirtying demand, and targets accurately track interpolated depths.
        for step in 1..=16 {
            let x = step as f32 / 16.0;
            assert!(plan.set_parameter(1, 0, x));
            plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
            assert!(!plan.is_demand_dirty());
        }
        // At x = 1.0, site 1 has weight 1.0 -> node 100 depth = 0.25, node 227 depth = 0.25 + 127*0.005 = 0.885.
        assert!(
            (plan.mod_target_effective(100, 0).unwrap().0 - 0.25).abs() < 1e-3,
            "node 100 effective value should track fast depth update to 0.25, got {:?}",
            plan.mod_target_effective(100, 0)
        );
        assert!(
            (plan.mod_target_effective(227, 0).unwrap().0 - 0.885).abs() < 1e-3,
            "node 227 effective value should track fast depth update to 0.885, got {:?}",
            plan.mod_target_effective(227, 0)
        );

        // Stationary cursor must stay settled and accurate, and waking on a subsequent move
        // back to x = 0.0 must immediately restore depth 0.0.
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!((plan.mod_target_effective(100, 0).unwrap().0 - 0.25).abs() < 1e-3);

        assert!(plan.set_parameter(1, 0, 0.0));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!(
            (plan.mod_target_effective(100, 0).unwrap().0 - 0.0).abs() < 1e-3,
            "returning to x=0.0 must wake from settled state and zero depth, got {:?}",
            plan.mod_target_effective(100, 0)
        );

        // Verify off-audio slot extractor matches all 128 bank route slots.
        let extracted = extract_morph_bank_route_slots(&meta, &data).expect("extract slots");
        assert_eq!(extracted.len(), route_count);
        assert_eq!(extracted[0], 0);
        assert_eq!(extracted[route_count - 1], (route_count - 1) as u32);
    }

    #[test]
    fn replacing_or_clearing_morph_bank_retires_only_bank_routes_and_preserves_live_routes() {
        use crate::graph::{
            Connection, GraphDescription, ModReduction, ModRouteSpec, ModScale, ModSourceSpec,
            NodeKind, NodeSpec,
        };
        use manifold_node::resource;

        let desc = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::ControlValue { value: 1.0 }, // morphX
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::ControlValue { value: 0.5 }, // morphY
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::ControlValue { value: 1.0 }, // mod src = 1.0
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::Gain { gain: 1.0 },
                },
                NodeSpec {
                    id: 10,
                    kind: NodeKind::ControlValue { value: 0.0 }, // permanent/live target (slot 0)
                },
                NodeSpec {
                    id: 11,
                    kind: NodeKind::ControlValue { value: 0.0 }, // bank target A (slot 1)
                },
                NodeSpec {
                    id: 12,
                    kind: NodeKind::ControlValue { value: 0.0 }, // bank target B (slot 2)
                },
                NodeSpec {
                    id: 99,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 4,
                    output_port: 0,
                    to: 5,
                    input_port: 0,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 5,
                    input_port: 1,
                },
                Connection {
                    from: 5,
                    output_port: 0,
                    to: 99,
                    input_port: 0,
                },
            ],
        };
        let mut plan = desc.compile(48_000.0, 128).expect("compile");
        plan.set_mod_telemetry_active(true);
        assert!(plan.register_mod_source(&ModSourceSpec {
            slot: 0,
            lanes: vec![(3, 0)],
            reduction: ModReduction::First,
            bipolar: false,
        }));
        // Install a permanent/live route in slot 0 -> node 10 = 0.75.
        assert!(plan.set_mod_route(&ModRouteSpec {
            slot: 0,
            active: true,
            bypass: false,
            bipolar: false,
            stereo: false,
            src_slot: 0,
            dst_node: 10,
            dst_param: 0,
            amount: 0.75,
            power: 0.0,
            scale: ModScale::Linear,
            min: 0.0,
            max: 1.0,
            aux_src_slot: None,
            aux_amount: 1.0,
        }));

        // Bank 1 owns slots 1 and 2 (preserving slot 0!).
        let make_bank = |routes: &[(usize, u64, f32)]| -> ([f32; MORPH_BANK_META_LEN], Vec<f32>) {
            let meta = [
                2.0,
                2.0,
                0.0,
                routes.len() as f32,
                0.0,
                0.0,
                1.0,
                0.0,
                0.0,
                1.0,
                2.0,
                0.0,
                0.0,
                1.0,
            ];
            let mut data = vec![0.0, 0.5, 1.0, 0.5];
            for &(slot, dst_node, site1_depth) in routes {
                data.push(slot as f32);
                data.extend_from_slice(&[
                    slot as f32,
                    MOD_FLAG_ACTIVE as f32,
                    0.0,
                    dst_node as f32,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    1.0,
                    0.0,
                    0.0,
                ]);
                data.push(0.0);
                data.push(site1_depth);
            }
            (meta, data)
        };

        let in_l = [0.0f32; 128];
        let in_r = [0.0f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];

        let (m1, d1) = make_bank(&[(1, 11, 0.4), (2, 12, 0.6)]);
        assert!(plan.load_node_resource(0, 0, resource::MORPH_BANK, &m1, &d1));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!((plan.mod_target_effective(10, 0).unwrap().0 - 0.75).abs() < 1e-3);
        assert!((plan.mod_target_effective(11, 0).unwrap().0 - 0.4).abs() < 1e-3);
        assert!((plan.mod_target_effective(12, 0).unwrap().0 - 0.6).abs() < 1e-3);

        // Replace with Bank 2 owning only slot 1 -> slot 2 must be retired automatically while slot 0 stays intact.
        let (m2, d2) = make_bank(&[(1, 11, 0.2)]);
        assert!(plan.load_node_resource(0, 0, resource::MORPH_BANK, &m2, &d2));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!((plan.mod_target_effective(10, 0).unwrap().0 - 0.75).abs() < 1e-3);
        assert!((plan.mod_target_effective(11, 0).unwrap().0 - 0.2).abs() < 1e-3);
        assert!(
            plan.mod_target_effective(12, 0).is_none(),
            "retired bank slot 2 must be removed from active targets"
        );

        // Clearing MorphBank retires slot 1 while still preserving permanent slot 0.
        assert!(plan.apply_node_command(0, graph_cmd::MORPH_CLEAR, &[]));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!((plan.mod_target_effective(10, 0).unwrap().0 - 0.75).abs() < 1e-3);
        assert!(plan.mod_target_effective(11, 0).is_none());
    }

    #[test]
    fn morph_axis_modulation_drives_voronoi_weights_under_idle_sleep() {
        use crate::graph::{
            Connection, GraphDescription, ModReduction, ModRouteSpec, ModScale, ModSourceSpec,
            NodeKind, NodeSpec,
        };
        use manifold_node::resource;

        // Node 1: morphX ControlValue(0.0) (unconnected to audio output)
        // Node 2: morphY ControlValue(0.5) (unconnected to audio output)
        // Node 3: constant(1.0) modulation source -> modulates morphX (+0.8)
        // Node 4: target Gain(0.1) morphed from 0.1 (site 0) to 0.7 (site 1)
        // Node 5: audio Output
        let desc = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::ControlValue { value: 0.0 },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::ControlValue { value: 0.5 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::ControlValue { value: 1.0 },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Gain { gain: 0.1 },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![Connection {
                from: 4,
                output_port: 0,
                to: 5,
                input_port: 0,
            }],
        };

        let mut plan = desc.compile(48_000.0, 128).expect("compile graph");
        plan.set_idle_sleep(true);

        // Register constant node 3 as mod source 0 and route +0.8 onto morphX (node 1, param 0).
        assert!(plan.register_mod_source(&ModSourceSpec {
            slot: 0,
            bipolar: false,
            reduction: ModReduction::First,
            lanes: vec![(3, 0)],
        }));
        assert!(plan.set_mod_route(&ModRouteSpec {
            slot: 0,
            active: true,
            bypass: false,
            bipolar: false,
            stereo: false,
            src_slot: 0,
            dst_node: 1,
            dst_param: 0,
            amount: 0.8,
            power: 0.0,
            scale: ModScale::Linear,
            min: 0.0,
            max: 1.0,
            aux_src_slot: None,
            aux_amount: 1.0,
        }));

        // Install a 2-site Voronoi bank (X=0 and X=1, Y=0.5, smoothing=0, prewarm=off)
        // morphing node 4 param 0 from 0.1 to 0.7.
        let meta = [
            2.0, // Voronoi
            2.0, // 2 sites
            1.0, // 1 param
            0.0, // 0 mod routes
            0.0, // smoothing_ms = 0
            0.0, // prewarm = off
            1.0, // x_node = 1
            0.0, // x_param = 0
            0.0, // x_min = 0
            1.0, // x_max = 1
            2.0, // y_node = 2
            0.0, // y_param = 0
            0.0, // y_min = 0
            1.0, // y_max = 1
        ];
        let data = [
            0.0, 0.5, // site 0
            1.0, 0.5, // site 1
            // param 0: node=4, local_id=0, flags=0, min=0, max=1, default=0.1, values=[0.1, 0.7]
            4.0, 0.0, 0.0, 0.0, 1.0, 0.1, 0.1, 0.7,
        ];
        assert!(plan.load_node_resource(0, 0, resource::MORPH_BANK, &meta, &data));

        let in_l = [0.0f32; 128];
        let in_r = [0.0f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];

        // Even with idle_sleep = true and telemetry_active = false, node 3 must wake via
        // morph_binding demand, modulate morphX to 0.8, and move bank weights to [0.2, 0.8].
        for _ in 0..4 {
            plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        }
        let tel = plan.morph_telemetry();
        assert!(
            (tel.smoothed_x - 0.8).abs() < 1e-4,
            "modulated morphX must drive bank x to 0.8, got {}",
            tel.smoothed_x
        );
        assert!(
            (tel.weights[0] - 0.2).abs() < 1e-3 && (tel.weights[1] - 0.8).abs() < 1e-3,
            "expected weights [0.2, 0.8], got [{}, {}]",
            tel.weights[0],
            tel.weights[1]
        );
        let morphed_gain = plan.parameter_target(4, 0).expect("target gain");
        assert!(
            (morphed_gain - 0.58).abs() < 1e-3,
            "expected morphed gain 0.58, got {morphed_gain}"
        );

        // Moving base morphX to 0.1 must immediately sum with the +0.8 route -> 0.9 on next block.
        assert!(plan.set_parameter(1, 0, 0.1));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        let tel2 = plan.morph_telemetry();
        assert!(
            (tel2.smoothed_x - 0.9).abs() < 1e-4,
            "base + mod morphX must drive bank x to 0.9 immediately, got {}",
            tel2.smoothed_x
        );
        assert!(
            (tel2.weights[0] - 0.1).abs() < 1e-3 && (tel2.weights[1] - 0.9).abs() < 1e-3,
            "expected weights [0.1, 0.9], got [{}, {}]",
            tel2.weights[0],
            tel2.weights[1]
        );
    }

    #[test]
    fn multi_slot_morph_banks_evaluate_independently_and_reject_overlapping_targets() {
        use crate::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
        use manifold_node::{graph_cmd, resource};

        let graph = GraphDescription {
            nodes: vec![
                // Axis controls for slots 0, 1, 2
                NodeSpec {
                    id: 1,
                    kind: NodeKind::ControlValue { value: 0.25 },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::ControlValue { value: 0.5 },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::ControlValue { value: 0.80 },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::ControlValue { value: 0.5 },
                },
                NodeSpec {
                    id: 5,
                    kind: NodeKind::ControlValue { value: 0.50 },
                },
                NodeSpec {
                    id: 6,
                    kind: NodeKind::ControlValue { value: 0.5 },
                },
                // Three disjoint target gain nodes
                NodeSpec {
                    id: 10,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 11,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 12,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 20,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 10,
                    output_port: 0,
                    to: 11,
                    input_port: 0,
                },
                Connection {
                    from: 11,
                    output_port: 0,
                    to: 12,
                    input_port: 0,
                },
                Connection {
                    from: 12,
                    output_port: 0,
                    to: 20,
                    input_port: 0,
                },
            ],
        };
        let mut plan = graph.compile(48_000.0, 64).expect("compile");

        let make_bank = |x_node: f32, y_node: f32, target_node: f32, v0: f32, v1: f32| {
            let meta = [
                2.0, // Voronoi
                2.0, // 2 sites
                1.0, // 1 param
                0.0, // 0 mod routes
                0.0, // smoothing_ms = 0
                0.0, // prewarm = off
                x_node, 0.0, 0.0, 1.0, y_node, 0.0, 0.0, 1.0,
            ];
            let data = [
                0.0,
                0.5, // site 0
                1.0,
                0.5, // site 1
                target_node,
                0.0,
                0.0,
                0.0,
                2.0,
                v0,
                v0,
                v1,
            ];
            (meta, data)
        };

        let (m0, d0) = make_bank(1.0, 2.0, 10.0, 0.0, 1.0);
        let (m1, d1) = make_bank(3.0, 4.0, 11.0, 0.0, 2.0);
        let (m2, d2) = make_bank(5.0, 6.0, 12.0, 0.2, 1.2);
        assert!(plan.load_node_resource(0, 0, resource::MORPH_BANK, &m0, &d0));
        assert!(plan.load_node_resource(0, 1, resource::MORPH_BANK, &m1, &d1));
        assert!(plan.load_node_resource(0, 2, resource::MORPH_BANK, &m2, &d2));

        // Overlap preflight: attempting to target node 10 in slot 3 must be rejected
        // while leaving slot 0 intact.
        let (m_overlap, d_overlap) = make_bank(5.0, 6.0, 10.0, 0.5, 0.9);
        assert!(!plan.load_node_resource(0, 3, resource::MORPH_BANK, &m_overlap, &d_overlap));
        assert!(plan.morph_bank_at(3).is_none());

        let in_l = [0.0f32; 64];
        let in_r = [0.0f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);

        assert!((plan.parameter_target(10, 0).unwrap() - 0.25).abs() < 1e-3);
        assert!((plan.parameter_target(11, 0).unwrap() - 1.60).abs() < 1e-3);
        assert!((plan.parameter_target(12, 0).unwrap() - 0.70).abs() < 1e-3);

        // Per-slot telemetry export reflects each slot's cursor independently.
        let mut tel_meta = [0.0f32; MORPH_TELEMETRY_META_LEN];
        let mut tel_data = [0.0f32; MORPH_TELEMETRY_DATA_LEN];
        assert_eq!(
            plan.export_node_resource(
                0,
                1,
                resource::MORPH_TELEMETRY,
                0,
                &mut tel_meta,
                &mut tel_data
            ),
            Some((MORPH_TELEMETRY_META_LEN, MORPH_TELEMETRY_DATA_LEN))
        );
        assert_eq!(tel_meta[0], 1.0); // active
        assert!((tel_meta[5] - 0.80).abs() < 1e-3);
        assert!((tel_data[1] - 0.80).abs() < 1e-3);

        // Zero-alloc per-slot RT meters via node_meter(0, slot * MORPH_METER_COUNT + sub).
        assert!((plan.node_meter(0, 0).unwrap() - 0.75).abs() < 1e-3); // slot 0 weight_0
        assert!((plan.node_meter(0, 19).unwrap() - 0.25).abs() < 1e-3); // slot 0 smoothed_x
        assert_eq!(plan.node_meter(0, 21), Some(1.0)); // slot 0 active
        assert!((plan.node_meter(0, MORPH_METER_COUNT + 1).unwrap() - 0.80).abs() < 1e-3); // slot 1 weight_1
        assert!((plan.node_meter(0, MORPH_METER_COUNT + 19).unwrap() - 0.80).abs() < 1e-3); // slot 1 smoothed_x
        assert_eq!(plan.node_meter(0, MORPH_METER_COUNT + 21), Some(1.0)); // slot 1 active
        assert!((plan.node_meter(0, 2 * MORPH_METER_COUNT + 19).unwrap() - 0.50).abs() < 1e-3); // slot 2 smoothed_x
        assert_eq!(plan.node_meter(0, 3 * MORPH_METER_COUNT + 21), Some(0.0)); // empty slot 3
        assert_eq!(
            plan.node_meter(0, crate::graph::MAX_MORPH_BANKS * MORPH_METER_COUNT),
            None
        ); // out of range

        // Trailing-slot MORPH_MOVE_SITE moves site 1 of slot 1 only.
        assert!(plan.apply_node_command(0, graph_cmd::MORPH_MOVE_SITE, &[1.0, 0.80, 0.5, 1.0]));
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
        assert!((plan.parameter_target(11, 0).unwrap() - 2.0).abs() < 1e-3);
        assert!((plan.parameter_target(10, 0).unwrap() - 0.25).abs() < 1e-3);

        // Clearing slot 1 clears only slot 1; slots 0 and 2 remain active.
        assert!(plan.apply_node_command(0, graph_cmd::MORPH_CLEAR, &[1.0]));
        assert!(plan.morph_bank_at(0).is_some());
        assert!(plan.morph_bank_at(1).is_none());
        assert!(plan.morph_bank_at(2).is_some());

        // Clearing with -1 clears every slot.
        assert!(plan.apply_node_command(0, graph_cmd::MORPH_CLEAR, &[-1.0]));
        assert!(plan.morph_bank_at(0).is_none());
        assert!(plan.morph_bank_at(2).is_none());
    }

    #[test]
    fn replace_morph_bank_at_returns_typed_result_distinguishing_displaced_vs_rejected() {
        use crate::graph::{
            Connection, GraphDescription, MAX_MORPH_BANKS, MorphBankRejectReason, NodeKind,
            NodeSpec,
        };

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::ControlValue { value: 0.25 },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::ControlValue { value: 0.5 },
                },
                NodeSpec {
                    id: 10,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 11,
                    kind: NodeKind::Gain { gain: 0.0 },
                },
                NodeSpec {
                    id: 20,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 10,
                    output_port: 0,
                    to: 11,
                    input_port: 0,
                },
                Connection {
                    from: 11,
                    output_port: 0,
                    to: 20,
                    input_port: 0,
                },
            ],
        };
        let mut plan = graph.compile(48_000.0, 64).expect("compile");

        let build_bank =
            |plan: &crate::graph::ExecutionPlan, target_node: f32, v0: f32, v1: f32| {
                let meta = [
                    2.0, 2.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, 1.0,
                ];
                let data = [
                    0.0,
                    0.5,
                    1.0,
                    0.5,
                    target_node,
                    0.0,
                    0.0,
                    0.0,
                    10.0,
                    0.0,
                    v0,
                    v1,
                ];
                MorphBank::from_resource_payload(&meta, &data, plan)
                    .expect("valid bank")
                    .0
            };

        // 1. Fresh install into empty slot 0 returns Ok(None).
        let bank_a = build_bank(&plan, 10.0, 0.0, 1.0);
        assert!(
            plan.replace_morph_bank_at(0, Some(bank_a))
                .unwrap()
                .is_none()
        );

        // 2. Fresh install into empty slot 1 (disjoint target node 11) returns Ok(None).
        let bank_b = build_bank(&plan, 11.0, 0.0, 2.0);
        assert!(
            plan.replace_morph_bank_at(1, Some(bank_b))
                .unwrap()
                .is_none()
        );

        // 3. Replacing occupied slot 1 with a valid disjoint bank returns Ok(Some(displaced)).
        let bank_b2 = build_bank(&plan, 11.0, 0.5, 3.0);
        let displaced = plan
            .replace_morph_bank_at(1, Some(bank_b2))
            .expect("valid replacement");
        assert!(displaced.is_some());

        // 4. Attempting to replace occupied slot 1 with a bank targeting slot 0's node 10
        //    returns Err(TargetOverlap) carrying the candidate bank back untouched, and
        //    leaves slot 1's active bank intact.
        let conflicting = build_bank(&plan, 10.0, 0.0, 9.0);
        let err = plan
            .replace_morph_bank_at(1, Some(conflicting))
            .expect_err("overlapping target must return Err");
        assert_eq!(
            err.reason,
            MorphBankRejectReason::TargetOverlap {
                conflicting_slot: 0,
                node_id: 10,
                param_id: 0,
            }
        );
        assert!(
            err.bank.is_some(),
            "rejected candidate must be returned by value"
        );
        assert!(plan.morph_bank_at(1).is_some());

        // 5. Out-of-range slot returns Err(SlotOutOfRange) with candidate returned by value.
        let oob = build_bank(&plan, 11.0, 0.0, 1.0);
        let oob_err = plan
            .replace_morph_bank_at(MAX_MORPH_BANKS, Some(oob))
            .expect_err("out-of-range slot must return Err");
        assert_eq!(
            oob_err.reason,
            MorphBankRejectReason::SlotOutOfRange {
                slot: MAX_MORPH_BANKS,
            }
        );
        assert!(oob_err.bank.is_some());
    }
}
