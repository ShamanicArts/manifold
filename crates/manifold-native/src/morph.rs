//! Playable Tier-1 patch-to-patch morph engine (`A <-> B` 1D, `A/B/C/D` 2D XY, or
//! N-site `2..=16` Voronoi / Sibson natural neighbor morphing).
//!
//! All bank compilation and allocation happen off the audio thread in
//! [`compile_morph_bank`]. Per-block evaluation (`apply_morph_1d` / `apply_morph_2d` /
//! `apply_morph_voronoi`) performs zero heap allocations and zero locks, using
//! exponential block smoothing for click-free live scrubbing and quality-tier switches,
//! plus hysteresis (`<= 0.45` / `>= 0.55`) on discrete switches to prevent zipper chatter.

use std::collections::BTreeMap;

use manifold_core::custom_node::QualityTier;
use manifold_core::graph::{
    ExecutionPlan, MAX_MOD_ROUTES, MOD_FLAG_ACTIVE, MOD_FLAG_BYPASS, ModRouteSpec,
};
use manifold_node::{NodeId, graph_cmd};

use crate::parameters::HostParameter;
use crate::project::{NativeProject, ParameterEndpoint, ProjectPreset};
use crate::voronoi::{
    MAX_VORONOI_SITES, VoronoiField, VoronoiSiteCoord, VoronoiWeights, apply_quality_pruning,
};

/// Lower hysteresis threshold for discrete switch morphing (`<= 0.45` -> low side).
pub const MORPH_HYSTERESIS_LOW: f32 = 0.45;
/// Upper hysteresis threshold for discrete switch morphing (`>= 0.55` -> high side).
pub const MORPH_HYSTERESIS_HIGH: f32 = 0.55;
/// Default exponential smoothing time constant in milliseconds.
pub const DEFAULT_MORPH_SMOOTHING_MS: f32 = 15.0;

const CONVERGE_EPSILON: f32 = 1.0e-5;
const UNBOUND_PARAM_INDEX: usize = usize::MAX;

/// Dimensionality of a compiled [`MorphBank`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MorphMode {
    /// Linear 1D `A <-> B` morph (`t in 0.0..=1.0`).
    OneD,
    /// Bilinear 2D XY `A / B / C / D` quad morph (`x, y in 0.0..=1.0`).
    TwoD,
    /// 2D Voronoi / Sibson natural neighbor N-site morph (`N = 2..=16`, `x, y in 0.0..=1.0`).
    Voronoi,
}

/// Control-thread corner preset snapshot consumed by [`compile_morph_bank`].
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
    /// Construct a corner snapshot from a [`ProjectPreset`].
    pub fn from_preset(preset: &ProjectPreset) -> Self {
        Self {
            values: preset.values.clone(),
            switches: preset.switches.clone(),
            param_values: BTreeMap::new(),
            mod_routes: preset.mod_routes.clone(),
        }
    }

    /// Construct a corner snapshot from a preset index inside a [`NativeProject`].
    pub fn from_project_preset(project: &NativeProject, preset_index: usize) -> Option<Self> {
        let preset = project.presets().get(preset_index)?;
        let mut snapshot = Self::from_preset(preset);
        if let Some(specs) = project.preset_mod_route_specs(preset_index) {
            snapshot.mod_routes = specs.to_vec();
        }
        Some(snapshot)
    }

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
    pub min: f32,
    pub max: f32,
    /// Hysteresis latch bits for 1D/2D: bit 0 = x high (`>= 0.55`), bit 1 = y high (`>= 0.55`).
    pub latched_corner: u8,
    /// Latched discrete value for N-site Voronoi hysteresis (`NaN` when unlatched).
    pub latched_value: f32,
    pub last_applied: f32,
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

/// Pre-allocated, RT-safe Tier-1 patch morph bank.
#[derive(Clone, Debug)]
pub struct MorphBank {
    mode: MorphMode,
    params: Vec<MorphParamEntry>,
    mod_routes: Vec<MorphModRouteEntry>,
    smoothing_ms: f32,
    smoothed_x: f32,
    smoothed_y: f32,
    initialized: bool,
    voronoi_field: VoronoiField,
    voronoi_site_ids: Vec<String>,
    voronoi_snapshots: Vec<MorphSnapshot>,
    site_weights: VoronoiWeights,
    target_weights: VoronoiWeights,
    raw_weights: VoronoiWeights,
    quality_tier_override: Option<QualityTier>,
}

impl MorphBank {
    pub fn mode(&self) -> MorphMode {
        self.mode
    }

    pub fn params(&self) -> &[MorphParamEntry] {
        &self.params
    }

    pub fn mod_routes(&self) -> &[MorphModRouteEntry] {
        &self.mod_routes
    }

    pub fn smoothing_ms(&self) -> f32 {
        self.smoothing_ms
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
        }
    }

    /// Current smoothed `(x, y)` morph coordinates in `0.0..=1.0`.
    #[inline]
    pub fn position(&self) -> (f32, f32) {
        (self.smoothed_x, self.smoothed_y)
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
        true
    }

    /// Export current Voronoi site snapshots off the audio thread for live add/remove recompiles.
    pub(crate) fn export_voronoi_sites(&self) -> Vec<VoronoiSiteSnapshot> {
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

    /// Carry smoothing state and per-site weights across an off-audio site add/remove recompile.
    pub(crate) fn carry_state_from(&mut self, previous: &Self) {
        self.smoothing_ms = previous.smoothing_ms;
        self.smoothed_x = previous.smoothed_x;
        self.smoothed_y = previous.smoothed_y;
        self.quality_tier_override = previous.quality_tier_override;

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

    /// Reset smoothed morph coordinates and hysteresis latches back to `(0, 0)`.
    /// Zero allocations, audio-thread safe.
    #[inline]
    pub fn reset(&mut self) {
        self.smoothed_x = 0.0;
        self.smoothed_y = 0.0;
        self.initialized = false;
        for entry in &mut self.params {
            entry.latched_corner = 0;
            entry.latched_value = f32::NAN;
            entry.last_applied = f32::NAN;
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

    /// Advance exponential smoothing and apply interpolated parameters + modulation
    /// route depths directly to `plan` and `current_parameter_values`.
    /// Strictly zero heap allocations and zero locks.
    #[inline]
    pub(crate) fn evaluate_and_apply(
        &mut self,
        target: (f32, f32),
        frames: usize,
        sample_rate: f32,
        snap: bool,
        plan: &mut ExecutionPlan,
        current_parameter_values: &mut [f32],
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

        let alpha = if snap || self.smoothing_ms <= 0.0 {
            self.smoothed_x = tx;
            self.smoothed_y = ty;
            1.0
        } else {
            let tau_s = self.smoothing_ms * 0.001;
            let dt_s = (frames.max(1) as f32) / sample_rate.max(1.0);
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

        if self.mode == MorphMode::Voronoi {
            return self.evaluate_and_apply_voronoi(
                sx,
                sy,
                alpha,
                snap,
                force_apply,
                plan,
                current_parameter_values,
            );
        }

        let two_d = self.mode == MorphMode::TwoD;
        let corner_w = corner_weights_for_mode(self.mode, sx, sy);
        self.raw_weights = corner_w;
        self.target_weights = corner_w;
        self.site_weights = corner_w;

        for entry in &mut self.params {
            let value = if entry.is_discrete {
                let mut x_high = (entry.latched_corner & 1) != 0;
                let mut y_high = (entry.latched_corner & 2) != 0;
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
                entry.latched_corner = u8::from(x_high) | (u8::from(y_high) << 1);
                let picked = match (x_high, y_high) {
                    (false, false) => entry.v_a,
                    (true, false) => entry.v_b,
                    (false, true) => entry.v_c,
                    (true, true) => entry.v_d,
                };
                picked.round().clamp(entry.min, entry.max)
            } else {
                bilinear(entry.v_a, entry.v_b, entry.v_c, entry.v_d, sx, sy)
                    .clamp(entry.min, entry.max)
            };

            if (force_apply || value.to_bits() != entry.last_applied.to_bits())
                && plan.set_parameter(entry.node, entry.local_id, value)
            {
                if entry.param_index != UNBOUND_PARAM_INDEX
                    && let Some(slot) = current_parameter_values.get_mut(entry.param_index)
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
            if force_apply || depth.to_bits() != route.last_applied_depth.to_bits() {
                let mut cmd = route.base_cmd;
                cmd[5] = depth;
                if plan.apply_node_command(0, graph_cmd::MOD_SET_ROUTE, &cmd) {
                    route.last_applied_depth = depth;
                }
            }
        }

        true
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_and_apply_voronoi(
        &mut self,
        sx: f32,
        sy: f32,
        alpha: f32,
        snap: bool,
        force_apply: bool,
        plan: &mut ExecutionPlan,
        current_parameter_values: &mut [f32],
    ) -> bool {
        let site_count = self.voronoi_field.count();
        if site_count == 0 {
            return false;
        }

        let tier = self
            .quality_tier_override
            .unwrap_or_else(|| plan.effective_quality_tier());
        let raw = self.voronoi_field.evaluate_raw(sx, sy);
        let target = apply_quality_pruning(raw, self.voronoi_field.coords(), sx, sy, tier);
        self.raw_weights = raw;
        self.target_weights = target;

        if snap || self.smoothing_ms <= 0.0 || self.site_weights.count != site_count {
            self.site_weights = target;
        } else {
            let mut sum = 0.0f64;
            for i in 0..site_count {
                let tw = target.weights[i];
                let mut sw = self.site_weights.weights[i];
                sw += (tw - sw) * alpha;
                if (tw - sw).abs() < CONVERGE_EPSILON {
                    sw = tw;
                }
                if sw < 0.0 {
                    sw = 0.0;
                }
                self.site_weights.weights[i] = sw;
                sum += f64::from(sw);
            }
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

        let weights = &self.site_weights.weights;

        for entry in &mut self.params {
            let value = if entry.is_discrete {
                resolve_voronoi_discrete(entry, weights, site_count)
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

            if (force_apply || value.to_bits() != entry.last_applied.to_bits())
                && plan.set_parameter(entry.node, entry.local_id, value)
            {
                if entry.param_index != UNBOUND_PARAM_INDEX
                    && let Some(slot) = current_parameter_values.get_mut(entry.param_index)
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
            if force_apply || depth.to_bits() != route.last_applied_depth.to_bits() {
                let mut cmd = route.base_cmd;
                cmd[5] = depth;
                if plan.apply_node_command(0, graph_cmd::MOD_SET_ROUTE, &cmd) {
                    route.last_applied_depth = depth;
                }
            }
        }

        true
    }
}

/// Compile a 1D, 2D, or Voronoi N-site patch morph bank off the audio thread,
/// pre-allocating all flat parameter and modulation route arrays.
pub fn compile_morph_bank(
    corners: &MorphCorners,
    host_parameters: &[HostParameter],
    current_values: &[f32],
    endpoints: &[ParameterEndpoint],
    plan: &ExecutionPlan,
) -> MorphBank {
    let mut snapshot_refs: Vec<&MorphSnapshot> = Vec::new();
    let mut voronoi_coords: Vec<(f32, f32)> = Vec::new();
    let mut voronoi_site_ids: Vec<String> = Vec::new();
    let mut voronoi_snapshots: Vec<MorphSnapshot> = Vec::new();

    let mode = match corners {
        MorphCorners::Line { a, b } => {
            snapshot_refs.extend([a, b, a, b]);
            MorphMode::OneD
        }
        MorphCorners::Quad { a, b, c, d } => {
            snapshot_refs.extend([a, b, c, d]);
            MorphMode::TwoD
        }
        MorphCorners::Voronoi(sites) => {
            for site in sites.iter().take(MAX_VORONOI_SITES) {
                let coord = VoronoiSiteCoord::new(site.x, site.y);
                voronoi_coords.push((coord.x, coord.y));
                voronoi_site_ids.push(site.id.clone());
                voronoi_snapshots.push(site.snapshot.clone());
                snapshot_refs.push(&site.snapshot);
            }
            MorphMode::Voronoi
        }
    };

    let mut params = Vec::new();

    if !host_parameters.is_empty() {
        for (param_index, param) in host_parameters.iter().enumerate() {
            let fallback = current_values
                .get(param_index)
                .copied()
                .or_else(|| plan.parameter_target(param.node, param.local_id))
                .unwrap_or(param.initial);
            let matching_ep = endpoints
                .iter()
                .find(|ep| u64::from(ep.node) == param.node && ep.id == param.local_id);

            let mut site_vals = [fallback; MAX_VORONOI_SITES];
            let mut touched = false;
            let mut marked_switch = false;

            for (site_idx, snap) in snapshot_refs.iter().enumerate().take(MAX_VORONOI_SITES) {
                if let Some((val, is_switch)) =
                    lookup_corner_param(snap, param.node, param.local_id, matching_ep)
                {
                    site_vals[site_idx] = val.clamp(param.min, param.max);
                    touched = true;
                    marked_switch |= is_switch;
                }
            }

            if touched {
                params.push(MorphParamEntry {
                    param_index,
                    node: param.node,
                    local_id: param.local_id,
                    v_a: site_vals[0],
                    v_b: site_vals[1],
                    v_c: site_vals[2],
                    v_d: site_vals[3],
                    site_values: site_vals,
                    is_discrete: param.discrete || marked_switch,
                    min: param.min,
                    max: param.max,
                    latched_corner: 0,
                    latched_value: f32::NAN,
                    last_applied: f32::NAN,
                });
            }
        }
    } else {
        // Support direct GraphDescription-prepared processors without host_parameters.
        let mut keys: BTreeMap<(NodeId, u32), bool> = BTreeMap::new();
        for snap in &snapshot_refs {
            for &(node, local_id) in snap.param_values.keys() {
                keys.entry((node, local_id)).or_insert(false);
            }
            for ep in endpoints {
                let in_values = snap.values.contains_key(&ep.path);
                let in_switches = snap.switches.contains_key(&ep.path);
                if in_values || in_switches {
                    let entry = keys.entry((u64::from(ep.node), ep.id)).or_insert(false);
                    *entry |= in_switches;
                }
            }
        }
        for ((node, local_id), marked_switch) in keys {
            let matching_ep = endpoints
                .iter()
                .find(|ep| u64::from(ep.node) == node && ep.id == local_id);
            let fallback = plan.parameter_target(node, local_id).unwrap_or(0.0);
            let mut site_vals = [fallback; MAX_VORONOI_SITES];
            let mut is_switch = marked_switch;
            let count = snapshot_refs.len().min(MAX_VORONOI_SITES);
            for (site_idx, snap) in snapshot_refs.iter().enumerate().take(count) {
                if let Some((val, sw)) = lookup_corner_param(snap, node, local_id, matching_ep) {
                    site_vals[site_idx] = val;
                    is_switch |= sw;
                }
            }
            let (min, max) = match matching_ep {
                Some(ep) => (ep.min as f32, ep.max as f32),
                None => {
                    let lo = site_vals[..count]
                        .iter()
                        .copied()
                        .fold(f32::INFINITY, f32::min);
                    let hi = site_vals[..count]
                        .iter()
                        .copied()
                        .fold(f32::NEG_INFINITY, f32::max);
                    (lo.min(fallback), hi.max(fallback))
                }
            };
            params.push(MorphParamEntry {
                param_index: UNBOUND_PARAM_INDEX,
                node,
                local_id,
                v_a: site_vals[0],
                v_b: site_vals[1],
                v_c: site_vals[2],
                v_d: site_vals[3],
                site_values: site_vals,
                is_discrete: is_switch,
                min,
                max,
                latched_corner: 0,
                latched_value: f32::NAN,
                last_applied: f32::NAN,
            });
        }
    }

    let mod_routes = compile_morph_mod_routes(&snapshot_refs);
    let voronoi_field = if mode == MorphMode::Voronoi {
        VoronoiField::from_coords(&voronoi_coords)
    } else {
        VoronoiField::new()
    };
    let initial_weights = if mode == MorphMode::Voronoi {
        voronoi_field.evaluate_raw(0.0, 0.0)
    } else {
        corner_weights_for_mode(mode, 0.0, 0.0)
    };

    MorphBank {
        mode,
        params,
        mod_routes,
        smoothing_ms: DEFAULT_MORPH_SMOOTHING_MS,
        smoothed_x: 0.0,
        smoothed_y: 0.0,
        initialized: false,
        voronoi_field,
        voronoi_site_ids,
        voronoi_snapshots,
        site_weights: initial_weights,
        target_weights: initial_weights,
        raw_weights: initial_weights,
        quality_tier_override: None,
    }
}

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

fn route_identity(spec: &ModRouteSpec) -> ModRouteIdentity {
    ModRouteIdentity {
        src_slot: spec.src_slot,
        dst_node: spec.dst_node,
        dst_param: spec.dst_param,
        bipolar: spec.bipolar,
        stereo: spec.stereo,
        scale: spec.scale as u8,
        aux_src_slot: spec.aux_src_slot,
    }
}

fn compile_morph_mod_routes(snapshots: &[&MorphSnapshot]) -> Vec<MorphModRouteEntry> {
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
            let key = route_identity(route);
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

    // First pass: preserve authored slot indices when free.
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

    // Second pass: assign remaining routes to free slots deterministically.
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
    // Ensure active bit is set and bypass bit is cleared for smooth depth fades.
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

fn lookup_corner_param(
    snap: &MorphSnapshot,
    node: NodeId,
    local_id: u32,
    endpoint: Option<&ParameterEndpoint>,
) -> Option<(f32, bool)> {
    if let Some(&val) = snap.param_values.get(&(node, local_id))
        && val.is_finite()
    {
        return Some((val, false));
    }
    let ep = endpoint?;
    if let Some(&sw) = snap.switches.get(&ep.path)
        && sw.is_finite()
    {
        return Some((sw, true));
    }
    if let Some(&val) = snap.values.get(&ep.path)
        && val.is_finite()
    {
        return Some((val as f32, false));
    }
    None
}

#[inline]
fn resolve_voronoi_discrete(
    entry: &mut MorphParamEntry,
    weights: &[f32; MAX_VORONOI_SITES],
    site_count: usize,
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
    for k in 1..distinct_count {
        if distinct_weights[k] > distinct_weights[best_idx] {
            best_idx = k;
        }
    }
    let best_val = distinct_vals[best_idx];
    let best_w = distinct_weights[best_idx];

    let latched_present = !entry.latched_value.is_nan()
        && (0..distinct_count).any(|k| distinct_vals[k].to_bits() == entry.latched_value.to_bits());

    if !latched_present {
        entry.latched_value = best_val;
        return best_val;
    }

    if best_val.to_bits() != entry.latched_value.to_bits() && best_w >= MORPH_HYSTERESIS_HIGH {
        entry.latched_value = best_val;
    }

    entry.latched_value
}

#[inline]
fn corner_weights_for_mode(mode: MorphMode, x: f32, y: f32) -> VoronoiWeights {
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
            for i in 0..4 {
                if out.weights[i] > 0.0 {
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
