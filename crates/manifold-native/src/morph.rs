//! Native project adapters over [`manifold_core::morph`].
//!
//! All real-time morph evaluation, two-stage silent pre-warm, lock/protect bitmasks,
//! and Voronoi / Sibson natural neighbor solving live in [`manifold_core::morph`] so
//! native plug-in hosts and browser Wasm run the exact same RT implementation.

use std::collections::BTreeMap;

use manifold_core::graph::ExecutionPlan;
pub use manifold_core::morph::{
    DEFAULT_MORPH_SMOOTHING_MS, MORPH_BANK_META_LEN, MORPH_HYSTERESIS_HIGH, MORPH_HYSTERESIS_LOW,
    MORPH_LOCK_FLAG_LOCKED, MORPH_LOCK_FLAG_PROTECTED, MORPH_METER_COUNT,
    MORPH_PARAM_FLAG_DISCRETE, MORPH_PARAM_FLAG_LOCKED, MORPH_PARAM_FLAG_LOG,
    MORPH_PARAM_FLAG_PROTECTED, MORPH_PARAM_GATE_MASK, MORPH_PARAM_GATE_SHIFT,
    MORPH_PARAM_PREWARM_MASK, MORPH_PARAM_PREWARM_SHIFT, MORPH_TELEMETRY_DATA_LEN,
    MORPH_TELEMETRY_META_LEN, MorphAxisBinding, MorphBank, MorphCorners, MorphModRouteEntry,
    MorphMode, MorphParamEntry, MorphPreWarmKind, MorphSnapshot, MorphTelemetrySnapshot,
    PREWARM_BLEND_WAKE, PREWARM_FADE_IN_SECONDS, PREWARM_FADE_OUT_SECONDS, PREWARM_GAIN_WAKE,
    PREWARM_POST_SETTLE_SECONDS, PREWARM_SETTLE_SECONDS, UNBOUND_PARAM_INDEX,
    VORONOI_DISCRETE_RIDGE_MARGIN, VoronoiSiteSnapshot, compile_morph_mod_routes,
};
use manifold_core::voronoi::{MAX_VORONOI_SITES, VoronoiField, VoronoiSiteCoord};
use manifold_node::NodeId;

use crate::parameters::HostParameter;
use crate::project::{NativeProject, ParameterEndpoint, ProjectPreset};

/// Extension constructors for building [`MorphSnapshot`] from [`NativeProject`] / [`ProjectPreset`].
pub trait MorphSnapshotProjectExt {
    fn from_preset(preset: &ProjectPreset) -> MorphSnapshot;
    fn from_project_preset(project: &NativeProject, preset_index: usize) -> Option<MorphSnapshot>;
}

impl MorphSnapshotProjectExt for MorphSnapshot {
    fn from_preset(preset: &ProjectPreset) -> MorphSnapshot {
        MorphSnapshot {
            values: preset.values.clone(),
            switches: preset.switches.clone(),
            param_values: BTreeMap::new(),
            mod_routes: preset.mod_routes.clone(),
        }
    }

    fn from_project_preset(project: &NativeProject, preset_index: usize) -> Option<MorphSnapshot> {
        let preset = project.presets().get(preset_index)?;
        let mut snapshot = <MorphSnapshot as MorphSnapshotProjectExt>::from_preset(preset);
        if let Some(specs) = project.preset_mod_route_specs(preset_index) {
            snapshot.mod_routes = specs.to_vec();
        }
        Some(snapshot)
    }
}

/// Compile a 1D, 2D, or Voronoi N-site patch morph bank off the audio thread against
/// a native processor's host parameter table and endpoints.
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
                let is_discrete = param.discrete || marked_switch;
                let prewarm_kind = if is_discrete {
                    MorphPreWarmKind::None
                } else {
                    plan.morph_prewarm_kind(param.node, param.local_id)
                };
                params.push(MorphParamEntry {
                    param_index,
                    node: param.node,
                    local_id: param.local_id,
                    v_a: site_vals[0],
                    v_b: site_vals[1],
                    v_c: site_vals[2],
                    v_d: site_vals[3],
                    site_values: site_vals,
                    is_discrete,
                    is_log: false,
                    gate_param_index: None,
                    min: param.min,
                    max: param.max,
                    latched_corner: 0,
                    latched_value: f32::NAN,
                    last_applied: f32::NAN,
                    locked: false,
                    protected: false,
                    prewarm_kind,
                    prewarm_override: 0,
                    prewarm_stage: MorphParamEntry::initial_prewarm_stage(prewarm_kind, fallback),
                    prewarm_elapsed_s: 0.0,
                    fade_out_start: fallback,
                });
            }
        }
    } else {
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
            let prewarm_kind = if is_switch {
                MorphPreWarmKind::None
            } else {
                plan.morph_prewarm_kind(node, local_id)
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
                is_log: false,
                gate_param_index: None,
                min,
                max,
                latched_corner: 0,
                latched_value: f32::NAN,
                last_applied: f32::NAN,
                locked: false,
                protected: false,
                prewarm_kind,
                prewarm_override: 0,
                prewarm_stage: MorphParamEntry::initial_prewarm_stage(prewarm_kind, fallback),
                prewarm_elapsed_s: 0.0,
                fade_out_start: fallback,
            });
        }
    }

    let mod_routes = compile_morph_mod_routes(&snapshot_refs);
    let voronoi_field = if mode == MorphMode::Voronoi {
        VoronoiField::from_coords(&voronoi_coords)
    } else {
        VoronoiField::new()
    };

    MorphBank::from_parts(
        mode,
        params,
        mod_routes,
        voronoi_field,
        voronoi_site_ids,
        voronoi_snapshots,
        DEFAULT_MORPH_SMOOTHING_MS,
        true,
    )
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
