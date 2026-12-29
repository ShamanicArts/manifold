//! Fixed-capacity, allocation-free additive modulation table (`ModulationTable`)
//! for `ExecutionPlan`.
//!
//! Reads from a ping-pong 32-sample scalar CV latch (`cv_latch_prev` / `cv_latch_next`)
//! indexed by `(node_idx, output_port)`, guaranteeing:
//! 1. Zero `AudioWorkerPool` (`ParallelDag`) data races (workers only read
//!    `cv_latch_prev` and write to their own disjoint `cv_latch_next` slice).
//! 2. Automatic cycle-free feedback modulation (`LFO 1 <-> LFO 2`,
//!    `ENV -> ENV Decay`) at 32-sample (~0.67 ms @ 48 kHz) control resolution.
//! 3. Zero heap allocations, zero locks, and O(active_routes + active_targets)
//!    execution cost on the audio thread.

use manifold_node::{NodeId, graph_cmd};

use super::param_offsets::NodeParamOffsetTable;
use super::{CompiledNode, Kernel};
use crate::voice_allocator::VoiceAllocator;

pub const MAX_MOD_SOURCES: usize = 128;
pub const MAX_MOD_SOURCE_LANES: usize = 16;
pub const MAX_MOD_ROUTES: usize = 256;
pub const MAX_MOD_TARGETS: usize = 256;

pub const MOD_FLAG_ACTIVE: u32 = 1 << 0;
pub const MOD_FLAG_BYPASS: u32 = 1 << 1;
pub const MOD_FLAG_BIPOLAR: u32 = 1 << 2;
pub const MOD_FLAG_STEREO: u32 = 1 << 3;
pub const MOD_FLAG_HAS_AUX: u32 = 1 << 4;

/// How a multi-lane (polyphonic) modulation source reduces its voice lanes to a scalar CV.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum ModReduction {
    /// Single lane (or lane 0).
    #[default]
    First = 0,
    /// Highest-indexed non-zero lane (`|v| > 1e-6`), falling back to lane 0
    /// (not chronological voice-age order).
    Last = 1,
    /// Lane with greatest absolute magnitude (preserves sign).
    MaxAbs = 2,
    /// Arithmetic mean of all lanes.
    Average = 3,
    /// Maximum value across all lanes.
    Max = 4,
    /// Minimum value across all lanes.
    Min = 5,
    /// Most recently triggered active voice from one allocator. A zero-valued
    /// lane retains ownership until the voice becomes inactive or is stolen.
    Newest = 6,
}

impl ModReduction {
    #[inline]
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Last,
            2 => Self::MaxAbs,
            3 => Self::Average,
            4 => Self::Max,
            5 => Self::Min,
            6 => Self::Newest,
            _ => Self::First,
        }
    }
}

/// Parameter domain scaling used when summing modulation onto a parameter's base value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum ModScale {
    /// Additive linear sweep across `[min, max]`: `base + delta * (max - min)`.
    #[default]
    Linear = 0,
    /// Multiplicative octave/ratio sweep across `[min, max]` (`min > 0`):
    /// `base * (max / min).powf(delta)`. Identity at `delta == 0`.
    Log = 1,
}

impl ModScale {
    #[inline]
    pub fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Log,
            _ => Self::Linear,
        }
    }
}

/// Authored modulation source registration (compile-time or runtime command).
#[derive(Clone, Debug, PartialEq)]
pub struct ModSourceSpec {
    pub slot: usize,
    pub reduction: ModReduction,
    /// True when the source outputs native bipolar CV (`[-1, 1]`, e.g. LFO/Keytrack);
    /// false when it outputs unipolar CV (`[0, 1]`, e.g. ADSR/MSEG/Macro).
    pub bipolar: bool,
    pub lanes: Vec<(NodeId, usize)>,
}

/// Authored additive modulation route (compile-time or runtime command).
#[derive(Clone, Debug, PartialEq)]
pub struct ModRouteSpec {
    pub slot: usize,
    pub active: bool,
    pub bypass: bool,
    /// Route polarity: true centers modulation around `base` (`[-amount, +amount]`),
    /// false sweeps one-sided from `base` (`[0, +amount]` for positive `amount`).
    pub bipolar: bool,
    /// When true, applies `+delta` to Left and `-delta` to Right on nodes that
    /// opt into `supports_stereo_params` (falls back to mono average otherwise).
    pub stereo: bool,
    pub src_slot: usize,
    pub dst_node: NodeId,
    pub dst_param: u32,
    pub amount: f32,
    /// Curve shaping exponent in `[-4, 4]`; `0.0` is exact linear.
    pub power: f32,
    pub scale: ModScale,
    pub min: f32,
    pub max: f32,
    /// Optional auxiliary source slot scaling this route's depth (`amount * aux_cv * aux_amount`).
    pub aux_src_slot: Option<usize>,
    pub aux_amount: f32,
}

impl ModRouteSpec {
    /// Encode this route specification into the 12-float argument array
    /// expected by [`graph_cmd::MOD_SET_ROUTE`].
    #[inline]
    pub fn to_command_args(&self) -> [f32; 12] {
        let mut flags = 0u32;
        if self.active {
            flags |= MOD_FLAG_ACTIVE;
        }
        if self.bypass {
            flags |= MOD_FLAG_BYPASS;
        }
        if self.bipolar {
            flags |= MOD_FLAG_BIPOLAR;
        }
        if self.stereo {
            flags |= MOD_FLAG_STEREO;
        }
        let (aux_slot, aux_amount) = match self.aux_src_slot {
            Some(slot) => {
                flags |= MOD_FLAG_HAS_AUX;
                (slot as f32, self.aux_amount)
            }
            None => (0.0, 1.0),
        };
        [
            self.slot as f32,
            flags as f32,
            self.src_slot as f32,
            self.dst_node as f32,
            self.dst_param as f32,
            self.amount,
            self.power,
            (self.scale as u8) as f32,
            self.min,
            self.max,
            aux_slot,
            aux_amount,
        ]
    }
}

/// Optional compile-time modulation configuration passed alongside `GraphDescription`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModulationConfig {
    pub sources: Vec<ModSourceSpec>,
    pub routes: Vec<ModRouteSpec>,
    pub telemetry_active: bool,
}

impl ModulationConfig {
    /// Returns `true` when this configuration registers any source, route, or active telemetry flag.
    pub fn is_non_empty(&self) -> bool {
        !self.sources.is_empty() || !self.routes.is_empty() || self.telemetry_active
    }

    /// Apply a pre-compile graph-level modulation command (`node_id == 0`) to this config.
    pub fn apply_graph_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match opcode {
            graph_cmd::MOD_REGISTER_SOURCE => {
                if args.len() < 5
                    || !(args.len() - 3).is_multiple_of(2)
                    || !args.iter().all(|v| v.is_finite())
                {
                    return false;
                }
                let slot_i = args[0].round() as isize;
                if !(0..MAX_MOD_SOURCES as isize).contains(&slot_i) {
                    return false;
                }
                let slot = slot_i as usize;
                let reduction = ModReduction::from_u32(args[1].round().max(0.0) as u32);
                let bipolar = args[2] >= 0.5;
                let pair_count = ((args.len() - 3) / 2).min(MAX_MOD_SOURCE_LANES);
                let mut lanes = Vec::with_capacity(pair_count);
                for i in 0..pair_count {
                    let node_id = args[3 + i * 2].round();
                    let port = args[4 + i * 2].round();
                    if node_id < 1.0 || port < 0.0 {
                        return false;
                    }
                    lanes.push((node_id as u64, port as usize));
                }
                let spec = ModSourceSpec {
                    slot,
                    reduction,
                    bipolar,
                    lanes,
                };
                if let Some(existing) = self.sources.iter_mut().find(|s| s.slot == slot) {
                    *existing = spec;
                } else {
                    self.sources.push(spec);
                }
                true
            }
            graph_cmd::MOD_SET_ROUTE => {
                if args.len() < 10 || !args.iter().all(|v| v.is_finite()) {
                    return false;
                }
                let slot_i = args[0].round() as isize;
                let src_i = args[2].round() as isize;
                let dst_node_f = args[3].round();
                let dst_param_f = args[4].round();
                if !(0..MAX_MOD_ROUTES as isize).contains(&slot_i)
                    || !(0..MAX_MOD_SOURCES as isize).contains(&src_i)
                    || dst_node_f < 1.0
                    || dst_param_f < 0.0
                {
                    return false;
                }
                let flags = args[1].round().max(0.0) as u32;
                let has_aux = (flags & MOD_FLAG_HAS_AUX) != 0 && args.len() >= 11;
                let aux_src_slot = if has_aux {
                    let aux_i = args[10].round() as isize;
                    if !(0..MAX_MOD_SOURCES as isize).contains(&aux_i) {
                        return false;
                    }
                    Some(aux_i as usize)
                } else {
                    None
                };
                let aux_amount = if has_aux && args.len() >= 12 {
                    args[11]
                } else {
                    1.0
                };
                let spec = ModRouteSpec {
                    slot: slot_i as usize,
                    active: (flags & MOD_FLAG_ACTIVE) != 0,
                    bypass: (flags & MOD_FLAG_BYPASS) != 0,
                    bipolar: (flags & MOD_FLAG_BIPOLAR) != 0,
                    stereo: (flags & MOD_FLAG_STEREO) != 0,
                    src_slot: src_i as usize,
                    dst_node: dst_node_f as u64,
                    dst_param: dst_param_f as u32,
                    amount: args[5],
                    power: args[6],
                    scale: ModScale::from_u32(args[7].round().max(0.0) as u32),
                    min: args[8],
                    max: args[9],
                    aux_src_slot,
                    aux_amount,
                };
                if let Some(existing) = self.routes.iter_mut().find(|r| r.slot == spec.slot) {
                    *existing = spec;
                } else {
                    self.routes.push(spec);
                }
                true
            }
            graph_cmd::MOD_REMOVE_ROUTE => {
                if args.is_empty() || !args[0].is_finite() {
                    return false;
                }
                let slot_i = args[0].round() as isize;
                if !(0..MAX_MOD_ROUTES as isize).contains(&slot_i) {
                    return false;
                }
                self.routes.retain(|r| r.slot != slot_i as usize);
                true
            }
            graph_cmd::MOD_CLEAR_ROUTES => {
                self.routes.clear();
                true
            }
            graph_cmd::MOD_CLEAR_SOURCES => {
                self.sources.clear();
                self.routes.clear();
                true
            }
            graph_cmd::MOD_SET_TELEMETRY_ACTIVE => {
                self.telemetry_active = args.first().copied().unwrap_or(0.0) >= 0.5;
                true
            }
            _ => false,
        }
    }
}

#[derive(Clone, Copy)]
struct CompiledModSource {
    active: bool,
    reduction: ModReduction,
    bipolar: bool,
    newest_lane: Option<usize>,
    lane_count: usize,
    lanes: [(usize, usize); MAX_MOD_SOURCE_LANES],
}

impl Default for CompiledModSource {
    fn default() -> Self {
        Self {
            active: false,
            reduction: ModReduction::First,
            bipolar: false,
            newest_lane: None,
            lane_count: 0,
            lanes: [(0, 0); MAX_MOD_SOURCE_LANES],
        }
    }
}

#[derive(Clone, Copy)]
struct CompiledModRoute {
    active: bool,
    bypass: bool,
    bipolar: bool,
    stereo: bool,
    src_slot: usize,
    dst_idx: usize,
    dst_node_id: NodeId,
    dst_param: u32,
    dst_param_slot: Option<usize>,
    amount: f32,
    power: f32,
    scale: ModScale,
    min: f32,
    max: f32,
    aux_src_slot: Option<usize>,
    aux_amount: f32,
    target_idx: u16,
}

impl Default for CompiledModRoute {
    fn default() -> Self {
        Self {
            active: false,
            bypass: false,
            bipolar: false,
            stereo: false,
            src_slot: 0,
            dst_idx: 0,
            dst_node_id: 0,
            dst_param: 0,
            dst_param_slot: None,
            amount: 0.0,
            power: 0.0,
            scale: ModScale::Linear,
            min: 0.0,
            max: 1.0,
            aux_src_slot: None,
            aux_amount: 1.0,
            target_idx: 0,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct CompiledModTarget {
    pub(super) dst_idx: usize,
    pub(super) dst_node_id: NodeId,
    pub(super) dst_param: u32,
    pub(super) dst_param_slot: Option<usize>,
    /// Authored base value fallback when `dst_param_slot` is `None`.
    pub(super) base_fallback: f32,
    pub(super) min: f32,
    pub(super) max: f32,
    pub(super) has_stereo: bool,
    pub(super) has_log: bool,
    pub(super) sum_lin_l: f32,
    pub(super) sum_lin_r: f32,
    pub(super) sum_log_l: f32,
    pub(super) sum_log_r: f32,
    pub(super) eff_l: f32,
    pub(super) eff_r: f32,
    last_eff_l_bits: u32,
    last_eff_r_bits: u32,
    last_was_stereo: bool,
    last_valid: bool,
    deferred_while_sleeping: bool,
    voice_generation: u64,
}

impl CompiledModTarget {
    #[inline]
    pub(super) fn apply_onto(&self, base: f32) -> (f32, f32) {
        let eff_l = combine_mod_value(
            base,
            self.sum_lin_l,
            self.sum_log_l,
            self.has_log,
            self.min,
            self.max,
        );
        let eff_r = if self.has_stereo {
            combine_mod_value(
                base,
                self.sum_lin_r,
                self.sum_log_r,
                self.has_log,
                self.min,
                self.max,
            )
        } else {
            eff_l
        };
        (eff_l, eff_r)
    }
}

#[derive(Clone, Copy, Default)]
struct PrevModTarget {
    dst_idx: usize,
    dst_param: u32,
    dst_param_slot: Option<usize>,
    base_fallback: f32,
}

pub(super) struct ModulationTable {
    pub(super) cv_port_offsets: Vec<usize>,
    pub(super) cv_port_counts: Vec<usize>,
    pub(super) cv_latch_prev: Vec<f32>,
    pub(super) cv_latch_next: Vec<f32>,
    sources: Box<[CompiledModSource]>,
    source_values: Box<[f32]>,
    source_slot_count: usize,
    routes: Box<[CompiledModRoute]>,
    active_route_indices: Box<[u16]>,
    active_route_count: usize,
    targets: Box<[CompiledModTarget]>,
    target_count: usize,
    prev_targets: Box<[PrevModTarget]>,
    prev_target_count: usize,
    sub_block_size: usize,
    sub_block_remaining: usize,
    needs_apply: bool,
    has_deferred_targets: bool,
    cv_latch_swap_gen: u32,
    pub(super) telemetry_active: bool,
}

/// Outcome of a modulation command or route update, distinguishing O(1) in-place
/// scalar updates from topology changes that require target/demand recomputation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ModCommandOutcome {
    Rejected,
    /// Only scalar route modulation parameters (`amount`/`power`/`aux_amount`) changed on
    /// an already-active route with identical topology & bounds. Zero node scan, zero rebuild,
    /// zero `param_offsets.reapply_direct`, zero `demand_dirty`.
    DepthOnly,
    /// Route or source topology changed (requires `param_offsets.reapply_direct` + `demand_dirty`).
    TopologyChanged,
}

impl ModulationTable {
    pub(super) fn new(nodes: &[CompiledNode], sub_block_size: usize) -> Self {
        let sub_block_size = sub_block_size.max(1);
        let mut cv_port_offsets = Vec::with_capacity(nodes.len());
        let mut cv_port_counts = Vec::with_capacity(nodes.len());
        let mut total_ports = 0usize;
        for node in nodes {
            let count = node.output_signals.len().max(1);
            cv_port_offsets.push(total_ports);
            cv_port_counts.push(count);
            total_ports += count;
        }
        Self {
            cv_port_offsets,
            cv_port_counts,
            cv_latch_prev: vec![0.0; total_ports],
            cv_latch_next: vec![0.0; total_ports],
            sources: vec![CompiledModSource::default(); MAX_MOD_SOURCES].into_boxed_slice(),
            source_values: vec![0.0; MAX_MOD_SOURCES].into_boxed_slice(),
            source_slot_count: 0,
            routes: vec![CompiledModRoute::default(); MAX_MOD_ROUTES].into_boxed_slice(),
            active_route_indices: vec![0; MAX_MOD_ROUTES].into_boxed_slice(),
            active_route_count: 0,
            targets: vec![CompiledModTarget::default(); MAX_MOD_TARGETS].into_boxed_slice(),
            target_count: 0,
            prev_targets: vec![PrevModTarget::default(); MAX_MOD_TARGETS].into_boxed_slice(),
            prev_target_count: 0,
            sub_block_size,
            sub_block_remaining: sub_block_size,
            needs_apply: true,
            has_deferred_targets: false,
            cv_latch_swap_gen: 1,
            telemetry_active: false,
        }
    }

    #[inline]
    pub(super) fn cv_latch_swap_gen(&self) -> u32 {
        self.cv_latch_swap_gen
    }

    #[inline]
    pub(super) fn has_deferred_targets(&self) -> bool {
        self.has_deferred_targets
    }

    pub(super) fn invalidate_caches(&mut self) {
        for t in &mut self.targets[..self.target_count] {
            t.last_valid = false;
            t.deferred_while_sleeping = false;
        }
        self.has_deferred_targets = false;
        self.needs_apply = true;
    }

    /// Populate each node's `O(1)` `modulated_target_idx` lookup table parallel to
    /// `node.modulated` (`u16::MAX` when no active modulation target matches).
    /// Zero heap allocations.
    pub(super) fn refresh_node_target_indices(&self, nodes: &mut [CompiledNode]) {
        for node in nodes.iter_mut() {
            node.modulated_target_idx.fill(u16::MAX);
        }
        for t_idx in 0..self.target_count {
            let t = &self.targets[t_idx];
            if t.dst_idx < nodes.len() {
                let node = &mut nodes[t.dst_idx];
                for (slot, &port_index) in node.modulated.iter().enumerate() {
                    if node.parameter_ports[port_index].0 == t.dst_param {
                        node.modulated_target_idx[slot] = t_idx as u16;
                        break;
                    }
                }
            }
        }
    }

    #[inline]
    pub(super) fn sub_block_remaining(&self) -> usize {
        self.sub_block_remaining.max(1)
    }

    /// Mark a single modulation target dirty so its effective value is recomputed on the next span.
    #[inline]
    pub(super) fn invalidate_target(&mut self, dst_idx: usize, dst_param: u32) {
        for t in &mut self.targets[..self.target_count] {
            if t.dst_idx == dst_idx && t.dst_param == dst_param {
                t.last_valid = false;
                self.needs_apply = true;
                break;
            }
        }
    }

    /// Record an authored base parameter edit from `ExecutionPlan::set_parameter`.
    /// Returns `true` when the edited parameter is an active modulation target.
    #[inline]
    pub(super) fn on_target_base_changed(
        &mut self,
        dst_idx: usize,
        dst_param: u32,
        value: f32,
    ) -> bool {
        for t in &mut self.targets[..self.target_count] {
            if t.dst_idx == dst_idx && t.dst_param == dst_param {
                t.base_fallback = value;
                t.last_valid = false;
                self.needs_apply = true;
                return true;
            }
        }
        false
    }

    pub(super) fn has_active_routes(&self) -> bool {
        self.active_route_count > 0
    }

    pub(super) fn active_route_count(&self) -> usize {
        self.active_route_count
    }

    pub(super) fn target_count(&self) -> usize {
        self.target_count
    }

    pub(super) fn targets_mut_ptr(&mut self) -> *mut CompiledModTarget {
        self.targets.as_mut_ptr()
    }

    pub(super) fn source_value(&self, slot: usize) -> Option<f32> {
        (slot < MAX_MOD_SOURCES && self.sources[slot].active).then(|| self.source_values[slot])
    }

    pub(super) fn target_effective(&self, node: NodeId, param: u32) -> Option<(f32, f32)> {
        for t in &self.targets[..self.target_count] {
            if t.dst_node_id == node && t.dst_param == param {
                return Some((t.eff_l, t.eff_r));
            }
        }
        None
    }

    #[inline]
    pub(super) fn is_param_modulated(&self, dst_idx: usize, param_id: u32) -> bool {
        for t in &self.targets[..self.target_count] {
            if t.dst_idx == dst_idx && t.dst_param == param_id {
                return true;
            }
        }
        false
    }

    /// Mark every node feeding an active route (or registered source when telemetry is active)
    /// as demand-active so `idle_sleep` keeps needed modulators running without waking idle
    /// voice lanes.
    pub(super) fn mark_demand_active(&self, nodes: &[CompiledNode], demand_active: &mut [bool]) {
        if self.telemetry_active {
            for src in &self.sources[..self.source_slot_count] {
                if !src.active {
                    continue;
                }
                for &(node_idx, _) in &src.lanes[..src.lane_count] {
                    if node_idx >= demand_active.len() || !nodes[node_idx].active {
                        continue;
                    }
                    let wake = match nodes[node_idx].voice_owner {
                        None => true,
                        Some((alloc_idx, voice_idx)) => {
                            if let Kernel::VoiceAllocator(alloc) = &nodes[alloc_idx].kernel {
                                alloc
                                    .lane(voice_idx)
                                    .is_some_and(|lane| lane.active || lane.gate)
                            } else {
                                false
                            }
                        }
                    };
                    if wake {
                        demand_active[node_idx] = true;
                    }
                }
            }
        }
        for &route_idx in &self.active_route_indices[..self.active_route_count] {
            let route = &self.routes[route_idx as usize];
            if route.dst_idx >= demand_active.len() || !demand_active[route.dst_idx] {
                continue;
            }
            self.mark_source_lanes_active(route.src_slot, nodes, demand_active);
            if let Some(aux_slot) = route.aux_src_slot {
                self.mark_source_lanes_active(aux_slot, nodes, demand_active);
            }
        }
    }

    #[inline]
    fn mark_source_lanes_active(
        &self,
        slot: usize,
        nodes: &[CompiledNode],
        demand_active: &mut [bool],
    ) {
        if slot >= MAX_MOD_SOURCES {
            return;
        }
        let src = &self.sources[slot];
        if !src.active {
            return;
        }
        for &(node_idx, _) in &src.lanes[..src.lane_count] {
            if node_idx < demand_active.len() && nodes[node_idx].active {
                demand_active[node_idx] = true;
            }
        }
    }

    /// Register or replace a modulation source slot (`0..MAX_MOD_SOURCES`). Zero RT allocations.
    pub(super) fn register_source(
        &mut self,
        spec: &ModSourceSpec,
        nodes: &mut [CompiledNode],
    ) -> bool {
        if spec.slot >= MAX_MOD_SOURCES || spec.lanes.is_empty() {
            return false;
        }
        let count = spec.lanes.len().min(MAX_MOD_SOURCE_LANES);
        let mut compiled_lanes = [(0usize, 0usize); MAX_MOD_SOURCE_LANES];
        for (i, &(node_id, output_port)) in spec.lanes.iter().take(count).enumerate() {
            let Some(idx) = nodes.iter().position(|n| n.id == node_id) else {
                return false;
            };
            if output_port >= self.cv_port_counts[idx] {
                return false;
            }
            compiled_lanes[i] = (idx, output_port);
        }
        if spec.reduction == ModReduction::Newest
            && !single_allocator(nodes, &compiled_lanes[..count])
        {
            return false;
        }
        for &(idx, _) in &compiled_lanes[..count] {
            nodes[idx].active = true;
        }
        self.sources[spec.slot] = CompiledModSource {
            newest_lane: None,
            active: true,
            reduction: spec.reduction,
            bipolar: spec.bipolar,
            lane_count: count,
            lanes: compiled_lanes,
        };
        self.recompute_source_slot_count();
        self.needs_apply = true;
        true
    }

    pub(super) fn clear_sources(&mut self) {
        for src in &mut self.sources {
            *src = CompiledModSource::default();
        }
        self.source_values.fill(0.0);
        self.source_slot_count = 0;
        self.needs_apply = true;
    }

    /// Install or update a modulation route slot (`0..MAX_MOD_ROUTES`) and restore any
    /// target whose last route was removed/bypassed. Zero RT allocations.
    ///
    /// When the slot is already active, non-bypassed, and retains identical topology,
    /// polarity, scaling, bounds, and auxiliary source, this updates `(amount, power, aux_amount)`
    /// in place in O(1) without scanning `nodes` or rebuilding active route/target tables.
    pub(super) fn set_route(
        &mut self,
        spec: &ModRouteSpec,
        nodes: &mut [CompiledNode],
    ) -> ModCommandOutcome {
        if spec.slot >= MAX_MOD_ROUTES
            || spec.src_slot >= MAX_MOD_SOURCES
            || !spec.amount.is_finite()
            || !spec.power.is_finite()
            || !spec.min.is_finite()
            || !spec.max.is_finite()
            || !spec.aux_amount.is_finite()
        {
            return ModCommandOutcome::Rejected;
        }
        if let Some(aux) = spec.aux_src_slot
            && aux >= MAX_MOD_SOURCES
        {
            return ModCommandOutcome::Rejected;
        }
        let lo = spec.min.min(spec.max);
        let hi = spec.min.max(spec.max);
        let existing = &mut self.routes[spec.slot];
        let t_idx = existing.target_idx as usize;
        if existing.active
            && !existing.bypass
            && spec.active
            && !spec.bypass
            && existing.dst_node_id == spec.dst_node
            && existing.dst_param == spec.dst_param
            && existing.src_slot == spec.src_slot
            && existing.bipolar == spec.bipolar
            && existing.stereo == spec.stereo
            && existing.scale == spec.scale
            && existing.min.to_bits() == lo.to_bits()
            && existing.max.to_bits() == hi.to_bits()
            && existing.aux_src_slot == spec.aux_src_slot
            && t_idx < self.target_count
            && self.targets[t_idx].dst_node_id == spec.dst_node
            && self.targets[t_idx].dst_param == spec.dst_param
        {
            existing.amount = spec.amount.clamp(-4.0, 4.0);
            existing.power = spec.power.clamp(-4.0, 4.0);
            existing.aux_amount = spec.aux_amount.clamp(-4.0, 4.0);
            self.needs_apply = true;
            return ModCommandOutcome::DepthOnly;
        }
        let Some(dst_idx) = nodes.iter().position(|n| n.id == spec.dst_node) else {
            return ModCommandOutcome::Rejected;
        };
        if nodes[dst_idx]
            .kernel
            .target_parameter(spec.dst_param)
            .is_none()
        {
            return ModCommandOutcome::Rejected;
        }
        let dst_param_slot = nodes[dst_idx].parameter_port_slot(spec.dst_param);
        self.routes[spec.slot] = CompiledModRoute {
            active: spec.active,
            bypass: spec.bypass,
            bipolar: spec.bipolar,
            stereo: spec.stereo,
            src_slot: spec.src_slot,
            dst_idx,
            dst_node_id: spec.dst_node,
            dst_param: spec.dst_param,
            dst_param_slot,
            amount: spec.amount.clamp(-4.0, 4.0),
            power: spec.power.clamp(-4.0, 4.0),
            scale: spec.scale,
            min: lo,
            max: hi,
            aux_src_slot: spec.aux_src_slot,
            aux_amount: spec.aux_amount.clamp(-4.0, 4.0),
            target_idx: 0,
        };
        self.rebuild_active_lists_and_restore(nodes);
        ModCommandOutcome::TopologyChanged
    }

    /// O(1) fast depth update for an already-installed active route slot (used by `MorphBank`
    /// to avoid per-block `O(R * N)` node scans, target rebuilds, and demand recomputes).
    /// Returns `false` if the slot is not active or its `(src_slot, dst_node, dst_param)`
    /// metadata does not match, signaling the caller to fall back to full `MOD_SET_ROUTE`.
    #[inline]
    pub(super) fn set_route_amount_fast(
        &mut self,
        slot: usize,
        src_slot: usize,
        dst_node: NodeId,
        dst_param: u32,
        amount: f32,
    ) -> bool {
        if slot >= MAX_MOD_ROUTES || !amount.is_finite() {
            return false;
        }
        let existing = &mut self.routes[slot];
        let t_idx = existing.target_idx as usize;
        if existing.active
            && !existing.bypass
            && existing.src_slot == src_slot
            && existing.dst_node_id == dst_node
            && existing.dst_param == dst_param
            && t_idx < self.target_count
            && self.targets[t_idx].dst_node_id == dst_node
            && self.targets[t_idx].dst_param == dst_param
        {
            existing.amount = amount.clamp(-4.0, 4.0);
            self.needs_apply = true;
            true
        } else {
            false
        }
    }

    pub(super) fn remove_route(&mut self, slot: usize, nodes: &mut [CompiledNode]) -> bool {
        if slot >= MAX_MOD_ROUTES {
            return false;
        }
        self.routes[slot].active = false;
        self.rebuild_active_lists_and_restore(nodes);
        true
    }

    pub(super) fn clear_routes(&mut self, nodes: &mut [CompiledNode]) {
        for r in &mut self.routes {
            r.active = false;
        }
        self.rebuild_active_lists_and_restore(nodes);
    }

    /// Execute a graph-level command (`node_id == 0`). Zero heap allocation.
    pub(super) fn apply_graph_command(
        &mut self,
        opcode: u32,
        args: &[f32],
        nodes: &mut [CompiledNode],
    ) -> ModCommandOutcome {
        match opcode {
            graph_cmd::MOD_REGISTER_SOURCE => {
                // [slot, reduction, bipolar, node0, port0, ...]
                if args.len() < 5 || !(args.len() - 3).is_multiple_of(2) {
                    return ModCommandOutcome::Rejected;
                }
                if !args.iter().all(|v| v.is_finite()) {
                    return ModCommandOutcome::Rejected;
                }
                let slot_i = args[0].round() as isize;
                if !(0..MAX_MOD_SOURCES as isize).contains(&slot_i) {
                    return ModCommandOutcome::Rejected;
                }
                let slot = slot_i as usize;
                let reduction = ModReduction::from_u32(args[1].round().max(0.0) as u32);
                let bipolar = args[2] >= 0.5;
                let pair_count = ((args.len() - 3) / 2).min(MAX_MOD_SOURCE_LANES);
                let mut compiled_lanes = [(0usize, 0usize); MAX_MOD_SOURCE_LANES];
                for (i, lane) in compiled_lanes.iter_mut().enumerate().take(pair_count) {
                    let node_id = args[3 + i * 2].round();
                    let port = args[4 + i * 2].round();
                    if node_id < 1.0 || port < 0.0 {
                        return ModCommandOutcome::Rejected;
                    }
                    let node_id_u64 = node_id as u64;
                    let port_usize = port as usize;
                    let Some(idx) = nodes.iter().position(|n| n.id == node_id_u64) else {
                        return ModCommandOutcome::Rejected;
                    };
                    if port_usize >= self.cv_port_counts[idx] {
                        return ModCommandOutcome::Rejected;
                    }
                    *lane = (idx, port_usize);
                }
                if reduction == ModReduction::Newest
                    && !single_allocator(nodes, &compiled_lanes[..pair_count])
                {
                    return ModCommandOutcome::Rejected;
                }
                for &(idx, _) in &compiled_lanes[..pair_count] {
                    nodes[idx].active = true;
                }
                self.sources[slot] = CompiledModSource {
                    newest_lane: None,
                    active: true,
                    reduction,
                    bipolar,
                    lane_count: pair_count,
                    lanes: compiled_lanes,
                };
                self.recompute_source_slot_count();
                ModCommandOutcome::TopologyChanged
            }
            graph_cmd::MOD_SET_ROUTE => {
                // [slot, flags, src_slot, dst_node, dst_param, amount, power, scale, min, max, aux_src_slot, aux_amount]
                if args.len() < 10 || !args.iter().all(|v| v.is_finite()) {
                    return ModCommandOutcome::Rejected;
                }
                let slot_i = args[0].round() as isize;
                let src_i = args[2].round() as isize;
                let dst_node_f = args[3].round();
                let dst_param_f = args[4].round();
                if !(0..MAX_MOD_ROUTES as isize).contains(&slot_i)
                    || !(0..MAX_MOD_SOURCES as isize).contains(&src_i)
                    || dst_node_f < 1.0
                    || dst_param_f < 0.0
                {
                    return ModCommandOutcome::Rejected;
                }
                let flags = args[1].round().max(0.0) as u32;
                let has_aux = (flags & MOD_FLAG_HAS_AUX) != 0 && args.len() >= 11;
                let aux_src_slot = if has_aux {
                    let aux_i = args[10].round() as isize;
                    if !(0..MAX_MOD_SOURCES as isize).contains(&aux_i) {
                        return ModCommandOutcome::Rejected;
                    }
                    Some(aux_i as usize)
                } else {
                    None
                };
                let aux_amount = if has_aux && args.len() >= 12 {
                    args[11]
                } else {
                    1.0
                };
                let spec = ModRouteSpec {
                    slot: slot_i as usize,
                    active: (flags & MOD_FLAG_ACTIVE) != 0,
                    bypass: (flags & MOD_FLAG_BYPASS) != 0,
                    bipolar: (flags & MOD_FLAG_BIPOLAR) != 0,
                    stereo: (flags & MOD_FLAG_STEREO) != 0,
                    src_slot: src_i as usize,
                    dst_node: dst_node_f as u64,
                    dst_param: dst_param_f as u32,
                    amount: args[5],
                    power: args[6],
                    scale: ModScale::from_u32(args[7].round().max(0.0) as u32),
                    min: args[8],
                    max: args[9],
                    aux_src_slot,
                    aux_amount,
                };
                self.set_route(&spec, nodes)
            }
            graph_cmd::MOD_REMOVE_ROUTE => {
                if args.is_empty() || !args[0].is_finite() {
                    return ModCommandOutcome::Rejected;
                }
                let slot_i = args[0].round() as isize;
                if !(0..MAX_MOD_ROUTES as isize).contains(&slot_i) {
                    return ModCommandOutcome::Rejected;
                }
                if self.remove_route(slot_i as usize, nodes) {
                    ModCommandOutcome::TopologyChanged
                } else {
                    ModCommandOutcome::Rejected
                }
            }
            graph_cmd::MOD_CLEAR_ROUTES => {
                self.clear_routes(nodes);
                ModCommandOutcome::TopologyChanged
            }
            graph_cmd::MOD_CLEAR_SOURCES => {
                self.clear_sources();
                ModCommandOutcome::TopologyChanged
            }
            graph_cmd::MOD_SET_TELEMETRY_ACTIVE => {
                if args.is_empty() || !args[0].is_finite() {
                    return ModCommandOutcome::Rejected;
                }
                let next = args[0] >= 0.5;
                if self.telemetry_active == next {
                    ModCommandOutcome::DepthOnly
                } else {
                    self.telemetry_active = next;
                    ModCommandOutcome::TopologyChanged
                }
            }
            _ => ModCommandOutcome::Rejected,
        }
    }

    /// Apply modulation only at exact 32-sample latch boundaries or after a
    /// target base/route edit, keeping unrelated mid-block splits bit-exact.
    /// Also flushes any targets deferred while their destination node was sleeping
    /// as soon as that node wakes.
    #[inline]
    pub(super) fn apply_if_needed(
        &mut self,
        nodes: &mut [CompiledNode],
        idle_sleep: bool,
        demand_active: &[bool],
        param_offsets: &NodeParamOffsetTable,
    ) {
        if self.needs_apply {
            self.apply_sub_block(nodes, idle_sleep, demand_active, param_offsets);
            self.needs_apply = false;
        } else if self.has_deferred_targets {
            self.flush_deferred_targets(nodes, idle_sleep, demand_active);
        }
    }

    /// Push previously computed `(eff_l, eff_r)` for any target whose destination
    /// node was sleeping during the last `apply_sub_block` and has since woken.
    pub(super) fn flush_deferred_targets(
        &mut self,
        nodes: &mut [CompiledNode],
        idle_sleep: bool,
        demand_active: &[bool],
    ) {
        let mut any_deferred = false;
        for t in &mut self.targets[..self.target_count] {
            if !t.deferred_while_sleeping {
                continue;
            }
            if !is_node_awake(nodes, t.dst_idx, idle_sleep, demand_active) {
                any_deferred = true;
                continue;
            }
            let node = &mut nodes[t.dst_idx];
            let is_cv_wired = !matches!(node.kernel, Kernel::FeedbackZone(_))
                && t.dst_param_slot
                    .is_some_and(|slot| node.sources[node.signal_inputs + slot].is_some());
            if is_cv_wired {
                t.deferred_while_sleeping = false;
                continue;
            }
            let is_stereo = t.has_stereo && node.kernel.supports_stereo_params();
            let (val_l, val_r) = if is_stereo {
                (t.eff_l, t.eff_r)
            } else {
                let mono = if t.has_stereo {
                    0.5 * (t.eff_l + t.eff_r)
                } else {
                    t.eff_l
                };
                (mono, mono)
            };
            let l_bits = val_l.to_bits();
            let r_bits = val_r.to_bits();
            if !t.last_valid
                || t.last_was_stereo != is_stereo
                || t.last_eff_l_bits != l_bits
                || t.last_eff_r_bits != r_bits
            {
                if is_stereo {
                    node.kernel.set_parameter_stereo(t.dst_param, val_l, val_r);
                } else {
                    node.kernel.set_parameter(t.dst_param, val_l);
                }
                t.last_eff_l_bits = l_bits;
                t.last_eff_r_bits = r_bits;
                t.last_was_stereo = is_stereo;
                t.last_valid = true;
            }
            t.deferred_while_sleeping = false;
        }
        self.has_deferred_targets = any_deferred;
    }

    /// Evaluate all registered source values from `cv_latch_prev`, accumulate active
    /// modulation routes onto each target's unmodulated base value, and push modulated
    /// mono/stereo parameters to target kernels. Strictly zero heap allocations and
    /// strictly commutative across route order even when routes use distinct domains.
    pub(super) fn apply_sub_block(
        &mut self,
        nodes: &mut [CompiledNode],
        idle_sleep: bool,
        demand_active: &[bool],
        param_offsets: &NodeParamOffsetTable,
    ) {
        // 1. Reduce every registered modulation source slot from `cv_latch_prev`.
        for s in 0..self.source_slot_count {
            let src = &self.sources[s];
            if !src.active {
                self.source_values[s] = 0.0;
                continue;
            }
            let val = reduce_source(src, &self.cv_port_offsets, &self.cv_latch_prev);
            self.source_values[s] = val;
        }

        if self.active_route_count == 0 {
            return;
        }

        // 2. Zero target accumulators.
        for t in &mut self.targets[..self.target_count] {
            t.sum_lin_l = 0.0;
            t.sum_lin_r = 0.0;
            t.sum_log_l = 0.0;
            t.sum_log_r = 0.0;
            t.has_log = false;
        }

        // 3. Accumulate every active non-bypassed route into its target slot using
        //    each route's own `(scale, min, max)` so route ordering is strictly commutative.
        for &route_idx in &self.active_route_indices[..self.active_route_count] {
            let route = &self.routes[route_idx as usize];
            let src = &self.sources[route.src_slot];
            if !src.active {
                continue;
            }
            let raw = self.source_values[route.src_slot];
            let shaped = shape_source(raw, src.bipolar, route.bipolar, route.power);
            let mut depth = route.amount;
            if let Some(aux_slot) = route.aux_src_slot {
                let aux_val = if self.sources[aux_slot].active {
                    self.source_values[aux_slot]
                } else {
                    0.0
                };
                depth *= (aux_val * route.aux_amount).clamp(-4.0, 4.0);
            }
            let delta = shaped * depth;
            if !delta.is_finite() {
                continue;
            }
            let lo = route.min.min(route.max);
            let hi = route.min.max(route.max);
            let t = &mut self.targets[route.target_idx as usize];
            match route.scale {
                ModScale::Log if lo > 0.0 && hi > lo => {
                    let log_step = delta.clamp(-4.0, 4.0) * (hi / lo).ln();
                    t.sum_log_l += log_step;
                    if route.stereo {
                        t.sum_log_r -= log_step;
                    } else {
                        t.sum_log_r += log_step;
                    }
                    t.has_log = true;
                }
                _ => {
                    let lin_step = delta * (hi - lo);
                    t.sum_lin_l += lin_step;
                    if route.stereo {
                        t.sum_lin_r -= lin_step;
                    } else {
                        t.sum_lin_r += lin_step;
                    }
                }
            }
        }

        // 4. Apply accumulated deltas onto each target's authored base value.
        let mut any_deferred = false;
        for t in &mut self.targets[..self.target_count] {
            t.voice_generation = nodes[t.dst_idx]
                .voice_owner
                .and_then(|(owner, lane)| {
                    let Kernel::VoiceAllocator(allocator) = &nodes[owner].kernel else {
                        return None;
                    };
                    allocator
                        .lane(lane)
                        .filter(|voice| voice.active)
                        .map(|voice| voice.stamp)
                })
                .unwrap_or(0);
            let awake = is_node_awake(nodes, t.dst_idx, idle_sleep, demand_active);
            let node = &mut nodes[t.dst_idx];
            let base = if let Some(slot) = t.dst_param_slot {
                node.parameter_ports[slot].1
            } else {
                t.base_fallback
            } + param_offsets.offset_for(t.dst_idx, t.dst_param);
            let (eff_l, eff_r) = t.apply_onto(base);
            t.eff_l = eff_l;
            t.eff_r = eff_r;
            let is_cv_wired = !matches!(node.kernel, Kernel::FeedbackZone(_))
                && t.dst_param_slot
                    .is_some_and(|slot| node.sources[node.signal_inputs + slot].is_some());
            if !awake {
                t.last_valid = false;
                if !is_cv_wired {
                    t.deferred_while_sleeping = true;
                    any_deferred = true;
                } else {
                    t.deferred_while_sleeping = false;
                }
                continue;
            }
            if is_cv_wired {
                // `process_node_span` evaluates `t.apply_onto(cv_wire_value)` and owns
                // kernel parameter dispatch + deduplication for CV-wired parameter ports.
                t.deferred_while_sleeping = false;
                continue;
            }
            let is_stereo = t.has_stereo && node.kernel.supports_stereo_params();
            let (val_l, val_r) = if is_stereo {
                (eff_l, eff_r)
            } else {
                let mono = if t.has_stereo {
                    0.5 * (eff_l + eff_r)
                } else {
                    eff_l
                };
                (mono, mono)
            };
            let l_bits = val_l.to_bits();
            let r_bits = val_r.to_bits();
            if !t.last_valid
                || t.last_was_stereo != is_stereo
                || t.last_eff_l_bits != l_bits
                || t.last_eff_r_bits != r_bits
            {
                if is_stereo {
                    node.kernel.set_parameter_stereo(t.dst_param, val_l, val_r);
                } else {
                    node.kernel.set_parameter(t.dst_param, val_l);
                }
                t.last_eff_l_bits = l_bits;
                t.last_eff_r_bits = r_bits;
                t.last_was_stereo = is_stereo;
                t.last_valid = true;
            }
            t.deferred_while_sleeping = false;
        }
        self.has_deferred_targets = any_deferred;
    }

    /// Advance the fixed 32-sample CV latch clock by `frames` and swap latches
    /// strictly on exact `CONTROL_SUB_BLOCK` boundaries.
    #[inline]
    pub(super) fn advance_frames(&mut self, frames: usize, nodes: &[CompiledNode]) {
        if frames == 0 {
            return;
        }
        if frames < self.sub_block_remaining {
            self.sub_block_remaining -= frames;
            return;
        }
        // Capture ownership with the values. A note arriving exactly at the
        // next boundary must not reassign the preceding quantum's CV.
        for src in &mut self.sources[..self.source_slot_count] {
            if src.active && src.reduction == ModReduction::Newest {
                src.newest_lane = newest_lane(nodes, &src.lanes[..src.lane_count]);
            }
        }
        std::mem::swap(&mut self.cv_latch_prev, &mut self.cv_latch_next);
        self.cv_latch_swap_gen = if self.cv_latch_swap_gen >= u32::MAX - 1 {
            1
        } else {
            self.cv_latch_swap_gen + 1
        };
        let rem = (frames - self.sub_block_remaining) % self.sub_block_size;
        self.sub_block_remaining = self.sub_block_size - rem;
        self.needs_apply = true;
    }

    pub(super) fn reset_processing(&mut self, nodes: &mut [CompiledNode]) {
        self.cv_latch_prev.fill(0.0);
        self.cv_latch_next.fill(0.0);
        self.source_values.fill(0.0);
        for src in &mut self.sources[..self.source_slot_count] {
            src.newest_lane = None;
        }
        self.sub_block_remaining = self.sub_block_size;
        self.needs_apply = true;
        self.has_deferred_targets = false;
        self.cv_latch_swap_gen = 1;
        for t in &mut self.targets[..self.target_count] {
            let node = &mut nodes[t.dst_idx];
            let base = if let Some(slot) = t.dst_param_slot {
                node.parameter_ports[slot].1
            } else {
                t.base_fallback
            };
            t.sum_lin_l = 0.0;
            t.sum_lin_r = 0.0;
            t.sum_log_l = 0.0;
            t.sum_log_r = 0.0;
            t.has_log = false;
            t.eff_l = base;
            t.eff_r = base;
            t.last_valid = false;
            t.deferred_while_sleeping = false;
            node.invalidate_modulated_cache();
            if node.kernel.supports_stereo_params() {
                node.kernel.set_parameter_stereo(t.dst_param, base, base);
            } else {
                node.kernel.set_parameter(t.dst_param, base);
            }
        }
    }

    /// Remap all compiled node indices after a live `set_route_from` topological reorder.
    /// Zero heap allocations.
    pub(super) fn remap_nodes(&mut self, old_to_new: &[usize], nodes: &mut [CompiledNode]) {
        let mut total_ports = 0usize;
        for (idx, node) in nodes.iter().enumerate() {
            let count = node.output_signals.len().max(1);
            self.cv_port_offsets[idx] = total_ports;
            self.cv_port_counts[idx] = count;
            total_ports += count;
        }
        self.cv_latch_prev.fill(0.0);
        self.cv_latch_next.fill(0.0);
        self.cv_latch_swap_gen = 1;

        for src in &mut self.sources[..self.source_slot_count] {
            if !src.active {
                continue;
            }
            src.newest_lane = None;
            for lane in &mut src.lanes[..src.lane_count] {
                if lane.0 < old_to_new.len() {
                    lane.0 = old_to_new[lane.0];
                }
            }
        }
        for r in &mut self.routes {
            if r.active && r.dst_idx < old_to_new.len() {
                r.dst_idx = old_to_new[r.dst_idx];
            }
        }
        for t in &mut self.targets[..self.target_count] {
            if t.dst_idx < old_to_new.len() {
                t.dst_idx = old_to_new[t.dst_idx];
            }
            t.last_valid = false;
            t.deferred_while_sleeping = false;
        }
        self.has_deferred_targets = false;
        self.needs_apply = true;
        self.refresh_node_target_indices(nodes);
    }

    /// Export compact flat modulation telemetry through `export_node_resource(0, 0, MOD_TELEMETRY, ...)`.
    /// - `meta = [1.0, source_slot_count, target_count, active_route_count]`
    /// - `data = [source_values[0..source_slot_count], (dst_node_id, dst_param, eff_l, eff_r)[0..target_count]]`
    pub(super) fn export_telemetry(
        &self,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        let sc = self.source_slot_count;
        let tc = self.target_count;
        let total = sc + tc * 4;
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((4, total));
        }
        let meta = [1.0, sc as f32, tc as f32, self.active_route_count as f32];
        let meta_written = meta.len().min(meta_out.len());
        meta_out[..meta_written].copy_from_slice(&meta[..meta_written]);

        let start = offset as usize;
        if start >= total || data_out.is_empty() {
            return Some((meta_written, 0));
        }
        let count = (total - start).min(data_out.len());
        for (i, dst) in data_out[..count].iter_mut().enumerate() {
            let pos = start + i;
            *dst = if pos < sc {
                self.source_values[pos]
            } else {
                let rel = pos - sc;
                let t = &self.targets[rel / 4];
                match rel % 4 {
                    0 => t.dst_node_id as f32,
                    1 => t.dst_param as f32,
                    2 => t.eff_l,
                    _ => t.eff_r,
                }
            };
        }
        Some((meta_written, count))
    }

    /// One coherent allocator snapshot, including only targets applied to
    /// the same active generation. Splitting integer identifiers into 16-bit
    /// words preserves exactness across the generic f32 resource port.
    pub(super) fn export_voice_telemetry(
        &self,
        owner: usize,
        nodes: &[CompiledNode],
        offset: u32,
        meta: &mut [f32],
        data: &mut [f32],
    ) -> Option<(usize, usize)> {
        let Kernel::VoiceAllocator(allocator) = &nodes.get(owner)?.kernel else {
            return None;
        };
        let mut pos = 0usize;
        let mut written = 0usize;
        let mut emit = |row: &[f32]| {
            for &value in row {
                if pos >= offset as usize && written < data.len() {
                    data[written] = value;
                    written += 1;
                }
                pos += 1;
            }
        };
        let word = |value: u64, shift: u32| ((value >> shift) & 0xffff) as f32;
        for index in 0..allocator.voices() {
            let v = allocator.lane(index)?;
            let flags = u8::from(v.active)
                | (u8::from(v.gate) << 1)
                | (u8::from(v.sustained) << 2)
                | (u8::from(v.note_id.is_some()) << 3);
            let id = v.note_id.unwrap_or_default() as u64;
            emit(&[
                f32::from(v.channel),
                f32::from(v.note),
                word(id, 0),
                word(id, 16),
                f32::from(flags),
                v.velocity,
                word(v.stamp, 0),
                word(v.stamp, 16),
                word(v.stamp, 32),
                word(v.stamp, 48),
            ]);
        }
        let mut targets = 0;
        for t in &self.targets[..self.target_count] {
            let Some((idx, lane)) = nodes[t.dst_idx].voice_owner else {
                continue;
            };
            if owner != idx {
                continue;
            }
            let v = allocator.lane(lane)?;
            if !v.active || v.stamp != t.voice_generation {
                continue;
            }
            let node = t.dst_node_id;
            let param = u64::from(t.dst_param);
            emit(&[
                lane as f32,
                word(node, 0),
                word(node, 16),
                word(node, 32),
                word(node, 48),
                word(param, 0),
                word(param, 16),
                t.eff_l,
                t.eff_r,
            ]);
            targets += 1;
        }
        let header = [1.0, allocator.voices() as f32, targets as f32];
        if meta.is_empty() && data.is_empty() {
            return Some((header.len(), pos));
        }
        let n = header.len().min(meta.len());
        meta[..n].copy_from_slice(&header[..n]);
        Some((n, written))
    }

    fn recompute_source_slot_count(&mut self) {
        let mut max_plus_one = 0usize;
        for (i, s) in self.sources.iter().enumerate() {
            if s.active {
                max_plus_one = i + 1;
            }
        }
        self.source_slot_count = max_plus_one;
    }

    fn rebuild_active_lists_and_restore(&mut self, nodes: &mut [CompiledNode]) {
        // Snapshot previous active targets so we can restore any removed/bypassed ones
        // and preserve authored `base_fallback` across route rebuilds.
        self.prev_target_count = self.target_count;
        for i in 0..self.target_count {
            let t = &self.targets[i];
            self.prev_targets[i] = PrevModTarget {
                dst_idx: t.dst_idx,
                dst_param: t.dst_param,
                dst_param_slot: t.dst_param_slot,
                base_fallback: t.base_fallback,
            };
        }

        self.active_route_count = 0;
        self.target_count = 0;

        for r_idx in 0..MAX_MOD_ROUTES {
            let r = self.routes[r_idx];
            if !r.active || r.bypass {
                continue;
            }
            let mut found_t = None;
            for t_idx in 0..self.target_count {
                let t = &mut self.targets[t_idx];
                if t.dst_idx == r.dst_idx && t.dst_param == r.dst_param {
                    t.has_stereo |= r.stereo;
                    t.min = t.min.min(r.min);
                    t.max = t.max.max(r.max);
                    found_t = Some(t_idx);
                    break;
                }
            }
            let target_idx = if let Some(idx) = found_t {
                idx
            } else if self.target_count < MAX_MOD_TARGETS {
                let idx = self.target_count;
                let prev_base = self.prev_targets[..self.prev_target_count]
                    .iter()
                    .find(|p| p.dst_idx == r.dst_idx && p.dst_param == r.dst_param)
                    .map(|p| p.base_fallback);
                let base = if let Some(slot) = r.dst_param_slot {
                    nodes[r.dst_idx].parameter_ports[slot].1
                } else if let Some(prev) = prev_base {
                    prev
                } else {
                    nodes[r.dst_idx]
                        .kernel
                        .target_parameter(r.dst_param)
                        .unwrap_or(0.0)
                };
                self.targets[idx] = CompiledModTarget {
                    dst_idx: r.dst_idx,
                    dst_node_id: r.dst_node_id,
                    dst_param: r.dst_param,
                    dst_param_slot: r.dst_param_slot,
                    base_fallback: base,
                    min: r.min,
                    max: r.max,
                    has_stereo: r.stereo,
                    has_log: false,
                    sum_lin_l: 0.0,
                    sum_lin_r: 0.0,
                    sum_log_l: 0.0,
                    sum_log_r: 0.0,
                    eff_l: base,
                    eff_r: base,
                    last_eff_l_bits: 0,
                    last_eff_r_bits: 0,
                    last_was_stereo: false,
                    last_valid: false,
                    deferred_while_sleeping: false,
                    voice_generation: 0,
                };
                self.target_count += 1;
                idx
            } else {
                continue;
            };
            self.routes[r_idx].target_idx = target_idx as u16;
            self.active_route_indices[self.active_route_count] = r_idx as u16;
            self.active_route_count += 1;
        }

        // Restore unmodulated base value for any target that lost all active routes.
        for i in 0..self.prev_target_count {
            let prev = self.prev_targets[i];
            if prev.dst_idx < nodes.len() {
                nodes[prev.dst_idx].invalidate_modulated_cache();
            }
            let still_active = self.targets[..self.target_count]
                .iter()
                .any(|t| t.dst_idx == prev.dst_idx && t.dst_param == prev.dst_param);
            if !still_active && prev.dst_idx < nodes.len() {
                let node = &mut nodes[prev.dst_idx];
                let base = if let Some(slot) = prev.dst_param_slot {
                    node.parameter_ports[slot].1
                } else {
                    prev.base_fallback
                };
                if node.kernel.supports_stereo_params() {
                    node.kernel.set_parameter_stereo(prev.dst_param, base, base);
                } else {
                    node.kernel.set_parameter(prev.dst_param, base);
                }
            }
        }
        for t in &self.targets[..self.target_count] {
            if t.dst_idx < nodes.len() {
                nodes[t.dst_idx].invalidate_modulated_cache();
            }
        }
        self.refresh_node_target_indices(nodes);
        self.has_deferred_targets = false;
        self.needs_apply = true;
    }
}

#[inline]
fn is_node_awake(
    nodes: &[CompiledNode],
    idx: usize,
    idle_sleep: bool,
    demand_active: &[bool],
) -> bool {
    let node = &nodes[idx];
    if !node.active {
        return false;
    }
    if idle_sleep && idx < demand_active.len() && !demand_active[idx] {
        return false;
    }
    if let Some((alloc_idx, voice_idx)) = node.voice_owner
        && let Kernel::VoiceAllocator(alloc) = &nodes[alloc_idx].kernel
    {
        let has_level = nodes[alloc_idx]
            .sources
            .get(1 + voice_idx)
            .is_some_and(Option::is_some);
        if alloc.is_voice_sleeping(voice_idx, has_level, node.voice_sleep_post_release) {
            return false;
        }
    }
    true
}

fn voice_owner(nodes: &[CompiledNode], (node, port): (usize, usize)) -> Option<(usize, usize)> {
    match &nodes.get(node)?.kernel {
        Kernel::VoiceAllocator(alloc) => {
            VoiceAllocator::voice_for_output_port(alloc.voices(), port).map(|lane| (node, lane))
        }
        _ => nodes[node].voice_owner,
    }
}

fn single_allocator(nodes: &[CompiledNode], lanes: &[(usize, usize)]) -> bool {
    let Some((first, _)) = lanes.first().and_then(|&lane| voice_owner(nodes, lane)) else {
        return false;
    };
    lanes
        .iter()
        .all(|&lane| voice_owner(nodes, lane).is_some_and(|(owner, _)| owner == first))
}

fn newest_lane(nodes: &[CompiledNode], lanes: &[(usize, usize)]) -> Option<usize> {
    let mut newest = None;
    let mut stamp = 0;
    let mut source = None;
    for (index, &lane) in lanes.iter().enumerate() {
        let (owner, voice) = voice_owner(nodes, lane)?;
        if source.is_some_and(|id| id != owner) {
            return None;
        }
        source = Some(owner);
        let Kernel::VoiceAllocator(allocator) = &nodes[owner].kernel else {
            return None;
        };
        let voice = allocator.lane(voice)?;
        if voice.active && voice.stamp > stamp {
            newest = Some(index);
            stamp = voice.stamp;
        }
    }
    newest
}

#[inline]
fn reduce_source(src: &CompiledModSource, offsets: &[usize], latch: &[f32]) -> f32 {
    let n = src.lane_count;
    if n == 0 {
        return 0.0;
    }
    let read = |lane: (usize, usize)| -> f32 {
        let pos = offsets[lane.0] + lane.1;
        let v = latch.get(pos).copied().unwrap_or(0.0);
        if v.is_finite() { v } else { 0.0 }
    };
    if src.reduction == ModReduction::First {
        return read(src.lanes[0]);
    }
    match src.reduction {
        ModReduction::First => read(src.lanes[0]),
        ModReduction::Newest => src.newest_lane.map_or(0.0, |i| read(src.lanes[i])),
        ModReduction::Last => {
            let mut chosen = read(src.lanes[0]);
            for &lane in &src.lanes[..n] {
                let v = read(lane);
                if v.abs() > 1e-6 {
                    chosen = v;
                }
            }
            chosen
        }
        ModReduction::MaxAbs => {
            let mut best = read(src.lanes[0]);
            let mut best_abs = best.abs();
            for &lane in &src.lanes[1..n] {
                let v = read(lane);
                let a = v.abs();
                if a > best_abs {
                    best = v;
                    best_abs = a;
                }
            }
            best
        }
        ModReduction::Average => {
            let mut sum = 0.0_f32;
            for &lane in &src.lanes[..n] {
                sum += read(lane);
            }
            sum / (n as f32)
        }
        ModReduction::Max => {
            let mut best = read(src.lanes[0]);
            for &lane in &src.lanes[1..n] {
                best = best.max(read(lane));
            }
            best
        }
        ModReduction::Min => {
            let mut best = read(src.lanes[0]);
            for &lane in &src.lanes[1..n] {
                best = best.min(read(lane));
            }
            best
        }
    }
}

/// Shape source CV according to native source polarity (`src_bipolar`), route polarity
/// (`route_bipolar`), and smooth curve exponent (`power in [-4, 4]`, `0` = linear).
#[inline]
pub fn shape_source(raw: f32, src_bipolar: bool, route_bipolar: bool, power: f32) -> f32 {
    if !raw.is_finite() {
        return 0.0;
    }
    let x = match (src_bipolar, route_bipolar) {
        (true, true) => raw.clamp(-2.0, 2.0),
        (true, false) => (0.5 * raw + 0.5).clamp(0.0, 2.0),
        (false, false) => raw.clamp(-2.0, 2.0),
        (false, true) => (2.0 * raw - 1.0).clamp(-2.0, 2.0),
    };
    if power.abs() < 1e-4 {
        return x;
    }
    let exp = 2.0_f32.powf(power.clamp(-4.0, 4.0));
    let mag = x.abs().min(2.0);
    if mag <= 1e-9 {
        0.0
    } else {
        x.signum() * mag.powf(exp)
    }
}

#[inline]
fn combine_mod_value(
    base: f32,
    sum_lin: f32,
    sum_log: f32,
    has_log: bool,
    min: f32,
    max: f32,
) -> f32 {
    let lo = min.min(max);
    let hi = min.max(max);
    if !base.is_finite() || !sum_lin.is_finite() || !sum_log.is_finite() {
        return lo;
    }
    let scaled_base = if has_log {
        let clamped_log = sum_log.clamp(-32.0, 32.0);
        base.clamp(lo, hi) * clamped_log.exp()
    } else {
        base
    };
    (scaled_base + sum_lin).clamp(lo, hi)
}

/// Apply accumulated normalized modulation `delta` onto `base` in either Linear or Log domain.
#[inline]
pub fn apply_mod_value(base: f32, delta: f32, scale: ModScale, min: f32, max: f32) -> f32 {
    let lo = min.min(max);
    let hi = min.max(max);
    if !base.is_finite() || !delta.is_finite() {
        return lo;
    }
    match scale {
        ModScale::Log if lo > 0.0 && hi > lo => {
            let ratio = hi / lo;
            let mult = ratio.powf(delta.clamp(-4.0, 4.0));
            (base.clamp(lo, hi) * mult).clamp(lo, hi)
        }
        _ => (base + delta * (hi - lo)).clamp(lo, hi),
    }
}
