//! Playable Tier-1 patch-to-patch morph engine (`A <-> B` 1D or `A/B/C/D` 2D XY).
//!
//! All bank compilation and allocation happen off the audio thread in
//! [`compile_morph_bank`]. Per-block evaluation (`apply_morph_1d` / `apply_morph_2d`)
//! performs zero heap allocations and zero locks, using exponential block smoothing
//! for click-free live scrubbing and hysteresis (`<= 0.45` / `>= 0.55`) on discrete
//! switches to prevent zipper chatter around `0.5`.

use std::collections::BTreeMap;

use manifold_core::graph::{
    ExecutionPlan, MAX_MOD_ROUTES, MOD_FLAG_ACTIVE, MOD_FLAG_BYPASS, ModRouteSpec,
};
use manifold_node::{NodeId, graph_cmd};

use crate::parameters::HostParameter;
use crate::project::{NativeProject, ParameterEndpoint, ProjectPreset};

/// Lower hysteresis threshold for discrete switch morphing (`<= 0.45` -> low side).
pub const MORPH_HYSTERESIS_LOW: f32 = 0.45;
/// Upper hysteresis threshold for discrete switch morphing (`>= 0.55` -> high side).
pub const MORPH_HYSTERESIS_HIGH: f32 = 0.55;
/// Default exponential smoothing time constant in milliseconds.
pub const DEFAULT_MORPH_SMOOTHING_MS: f32 = 15.0;

const CONVERGE_EPSILON: f32 = 1.0e-6;
const UNBOUND_PARAM_INDEX: usize = usize::MAX;

/// Dimensionality of a compiled [`MorphBank`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MorphMode {
    /// Linear 1D `A <-> B` morph (`t in 0.0..=1.0`).
    OneD,
    /// Bilinear 2D XY `A / B / C / D` quad morph (`x, y in 0.0..=1.0`).
    TwoD,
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

/// Corner snapshots supplied off the audio thread to compile a [`MorphBank`].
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
    pub is_discrete: bool,
    pub min: f32,
    pub max: f32,
    /// Hysteresis latch bits: bit 0 = x high (`>= 0.55`), bit 1 = y high (`>= 0.55`).
    pub latched_corner: u8,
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

    /// Reset smoothed morph coordinates and hysteresis latches back to corner A `(0, 0)`.
    /// Zero allocations, audio-thread safe.
    #[inline]
    pub fn reset(&mut self) {
        self.smoothed_x = 0.0;
        self.smoothed_y = 0.0;
        self.initialized = false;
        for entry in &mut self.params {
            entry.latched_corner = 0;
            entry.last_applied = f32::NAN;
        }
        for route in &mut self.mod_routes {
            route.last_applied_depth = f32::NAN;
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
            MorphMode::TwoD => target_y.clamp(0.0, 1.0),
        };

        if snap || self.smoothing_ms <= 0.0 {
            self.smoothed_x = tx;
            self.smoothed_y = ty;
        } else {
            let tau_s = self.smoothing_ms * 0.001;
            let dt_s = (frames.max(1) as f32) / sample_rate.max(1.0);
            let alpha = (1.0 - (-dt_s / tau_s).exp()).clamp(0.0, 1.0);
            self.smoothed_x += (tx - self.smoothed_x) * alpha;
            self.smoothed_y += (ty - self.smoothed_y) * alpha;
            if (tx - self.smoothed_x).abs() < CONVERGE_EPSILON {
                self.smoothed_x = tx;
            }
            if (ty - self.smoothed_y).abs() < CONVERGE_EPSILON {
                self.smoothed_y = ty;
            }
        }

        let sx = self.smoothed_x;
        let sy = self.smoothed_y;
        let two_d = self.mode == MorphMode::TwoD;
        let force_apply = !self.initialized;
        self.initialized = true;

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
}

/// Compile a 1D or 2D patch morph bank off the audio thread, pre-allocating all
/// flat parameter and modulation route arrays.
pub fn compile_morph_bank(
    corners: &MorphCorners,
    host_parameters: &[HostParameter],
    current_values: &[f32],
    endpoints: &[ParameterEndpoint],
    plan: &ExecutionPlan,
) -> MorphBank {
    let (mode, snap_a, snap_b, snap_c, snap_d) = match corners {
        MorphCorners::Line { a, b } => (MorphMode::OneD, a, b, a, b),
        MorphCorners::Quad { a, b, c, d } => (MorphMode::TwoD, a, b, c, d),
    };

    let snapshots = [snap_a, snap_b, snap_c, snap_d];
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

            let mut corner_vals = [fallback; 4];
            let mut touched = false;
            let mut marked_switch = false;

            for (corner_idx, snap) in snapshots.iter().enumerate() {
                if let Some((val, is_switch)) =
                    lookup_corner_param(snap, param.node, param.local_id, matching_ep)
                {
                    corner_vals[corner_idx] = val.clamp(param.min, param.max);
                    touched = true;
                    marked_switch |= is_switch;
                }
            }

            if touched {
                params.push(MorphParamEntry {
                    param_index,
                    node: param.node,
                    local_id: param.local_id,
                    v_a: corner_vals[0],
                    v_b: corner_vals[1],
                    v_c: corner_vals[2],
                    v_d: corner_vals[3],
                    is_discrete: param.discrete || marked_switch,
                    min: param.min,
                    max: param.max,
                    latched_corner: 0,
                    last_applied: f32::NAN,
                });
            }
        }
    } else {
        // Support direct GraphDescription-prepared processors without host_parameters.
        let mut keys: BTreeMap<(NodeId, u32), bool> = BTreeMap::new();
        for snap in &snapshots {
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
            let mut corner_vals = [fallback; 4];
            let mut is_switch = marked_switch;
            for (corner_idx, snap) in snapshots.iter().enumerate() {
                if let Some((val, sw)) = lookup_corner_param(snap, node, local_id, matching_ep) {
                    corner_vals[corner_idx] = val;
                    is_switch |= sw;
                }
            }
            let (min, max) = match matching_ep {
                Some(ep) => (ep.min as f32, ep.max as f32),
                None => {
                    let lo = corner_vals.iter().copied().fold(f32::INFINITY, f32::min);
                    let hi = corner_vals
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
                v_a: corner_vals[0],
                v_b: corner_vals[1],
                v_c: corner_vals[2],
                v_d: corner_vals[3],
                is_discrete: is_switch,
                min,
                max,
                latched_corner: 0,
                last_applied: f32::NAN,
            });
        }
    }

    let mod_routes = compile_morph_mod_routes(&snapshots);

    MorphBank {
        mode,
        params,
        mod_routes,
        smoothing_ms: DEFAULT_MORPH_SMOOTHING_MS,
        smoothed_x: 0.0,
        smoothed_y: 0.0,
        initialized: false,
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

fn compile_morph_mod_routes(snapshots: &[&MorphSnapshot; 4]) -> Vec<MorphModRouteEntry> {
    struct Acc {
        template: ModRouteSpec,
        depths: [f32; 4],
    }

    let mut grouped: BTreeMap<ModRouteIdentity, Acc> = BTreeMap::new();
    for (corner_idx, snap) in snapshots.iter().enumerate() {
        for route in &snap.mod_routes {
            if !route.active || route.bypass || !route.amount.is_finite() {
                continue;
            }
            let key = route_identity(route);
            let acc = grouped.entry(key).or_insert_with(|| Acc {
                template: route.clone(),
                depths: [0.0; 4],
            });
            acc.depths[corner_idx] = route.amount;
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

fn build_route_entry(slot: usize, template: &ModRouteSpec, depths: [f32; 4]) -> MorphModRouteEntry {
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
fn bilinear(a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) -> f32 {
    let top = a + (b - a) * x;
    let bottom = c + (d - c) * x;
    top + (bottom - top) * y
}
