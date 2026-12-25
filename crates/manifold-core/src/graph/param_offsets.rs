//! Fixed-capacity, allocation-free per-node additive parameter modulation offsets (`PC-063c`).
//!
//! Designed for CLAP per-note/polyphonic `CLAP_EVENT_PARAM_MOD` targeting individual voice nodes
//! without mutating authored base parameter values (`ExecutionPlan::parameter_target`).

use super::{CompiledNode, Kernel, ModulationTable};

/// Maximum simultaneous active `(node, param)` additive offsets in a single [`super::ExecutionPlan`].
pub const MAX_NODE_PARAM_OFFSETS: usize = 256;

#[derive(Clone, Copy, Default)]
pub(super) struct NodeParamOffsetEntry {
    pub(super) node_idx: usize,
    pub(super) param_id: u32,
    pub(super) param_slot: Option<usize>,
    pub(super) base_fallback: f32,
    pub(super) offset: f32,
}

pub(super) struct NodeParamOffsetTable {
    entries: Box<[NodeParamOffsetEntry]>,
    count: usize,
}

impl NodeParamOffsetTable {
    pub(super) fn new() -> Self {
        Self {
            entries: vec![NodeParamOffsetEntry::default(); MAX_NODE_PARAM_OFFSETS]
                .into_boxed_slice(),
            count: 0,
        }
    }

    #[inline]
    pub(super) fn as_ptr(&self) -> *const NodeParamOffsetEntry {
        self.entries.as_ptr()
    }

    #[inline]
    pub(super) fn len(&self) -> usize {
        self.count
    }

    #[inline]
    pub(super) fn has_offset(&self, node_idx: usize, param_id: u32) -> bool {
        self.find(node_idx, param_id).is_some()
    }

    #[inline]
    pub(super) fn offset_for(&self, node_idx: usize, param_id: u32) -> f32 {
        self.find(node_idx, param_id)
            .map_or(0.0, |pos| self.entries[pos].offset)
    }

    #[inline]
    pub(super) fn base_for(
        &self,
        node_idx: usize,
        param_id: u32,
        node: &CompiledNode,
    ) -> Option<f32> {
        let pos = self.find(node_idx, param_id)?;
        let entry = &self.entries[pos];
        Some(match entry.param_slot {
            Some(slot) => node.parameter_ports[slot].1,
            None => entry.base_fallback,
        })
    }

    #[inline]
    fn find(&self, node_idx: usize, param_id: u32) -> Option<usize> {
        for i in 0..self.count {
            let entry = &self.entries[i];
            if entry.node_idx == node_idx && entry.param_id == param_id {
                return Some(i);
            }
        }
        None
    }

    /// Update authored base fallback when `ExecutionPlan::set_parameter` edits a target
    /// that currently carries an additive offset. Returns the active offset if present.
    #[inline]
    pub(super) fn on_base_changed(
        &mut self,
        node_idx: usize,
        param_id: u32,
        new_base: f32,
    ) -> Option<f32> {
        let pos = self.find(node_idx, param_id)?;
        self.entries[pos].base_fallback = new_base;
        Some(self.entries[pos].offset)
    }

    /// Set or clear an additive parameter offset for `(node_idx, param_id)`. Zero allocations.
    pub(super) fn set_offset(
        &mut self,
        node_idx: usize,
        param_id: u32,
        offset: f32,
        nodes: &mut [CompiledNode],
        modulation: &mut ModulationTable,
    ) -> bool {
        if !offset.is_finite() || node_idx >= nodes.len() {
            return false;
        }
        if nodes[node_idx].kernel.target_parameter(param_id).is_none() {
            return false;
        }
        if offset == 0.0 {
            let _ = self.clear_offset(node_idx, param_id, nodes, modulation);
            return true;
        }
        let pos = if let Some(existing) = self.find(node_idx, param_id) {
            self.entries[existing].offset = offset;
            existing
        } else {
            if self.count >= MAX_NODE_PARAM_OFFSETS {
                return false;
            }
            let param_slot = nodes[node_idx].parameter_port_slot(param_id);
            let base_fallback = match param_slot {
                Some(slot) => nodes[node_idx].parameter_ports[slot].1,
                None => nodes[node_idx]
                    .kernel
                    .target_parameter(param_id)
                    .unwrap_or(0.0),
            };
            let idx = self.count;
            self.entries[idx] = NodeParamOffsetEntry {
                node_idx,
                param_id,
                param_slot,
                base_fallback,
                offset,
            };
            self.count += 1;
            idx
        };
        let entry = self.entries[pos];
        apply_entry(entry, nodes, modulation);
        true
    }

    /// Remove an active offset for `(node_idx, param_id)` and restore its base value. Zero allocations.
    pub(super) fn clear_offset(
        &mut self,
        node_idx: usize,
        param_id: u32,
        nodes: &mut [CompiledNode],
        modulation: &mut ModulationTable,
    ) -> bool {
        let Some(pos) = self.find(node_idx, param_id) else {
            return false;
        };
        let removed = self.entries[pos];
        self.count -= 1;
        if pos < self.count {
            self.entries[pos] = self.entries[self.count];
        }
        restore_entry(removed, nodes, modulation);
        true
    }

    /// Remove all active offsets and restore every affected parameter to its base value.
    pub(super) fn clear_all(
        &mut self,
        nodes: &mut [CompiledNode],
        modulation: &mut ModulationTable,
    ) {
        let count = self.count;
        self.count = 0;
        for i in 0..count {
            restore_entry(self.entries[i], nodes, modulation);
        }
    }

    /// Re-apply direct offsets for entries no longer owned by `ModulationTable`
    /// (e.g., after removing or clearing modulation routes). Zero allocations.
    pub(super) fn reapply_direct(&self, nodes: &mut [CompiledNode], modulation: &ModulationTable) {
        for i in 0..self.count {
            let entry = self.entries[i];
            if entry.node_idx >= nodes.len() {
                continue;
            }
            if modulation.is_param_modulated(entry.node_idx, entry.param_id) {
                continue;
            }
            let node = &mut nodes[entry.node_idx];
            if is_cv_wired(node, entry.param_slot) {
                continue;
            }
            let base = match entry.param_slot {
                Some(slot) => node.parameter_ports[slot].1,
                None => entry.base_fallback,
            };
            let effective = clamp_for_kernel(&node.kernel, entry.param_id, base + entry.offset);
            let _ = node.kernel.set_parameter(entry.param_id, effective);
        }
    }

    /// Remap node indices after a live `set_route_from` topological reorder. Zero allocations.
    pub(super) fn remap_nodes(&mut self, old_to_new: &[usize]) {
        for i in 0..self.count {
            let old_idx = self.entries[i].node_idx;
            if old_idx < old_to_new.len() {
                self.entries[i].node_idx = old_to_new[old_idx];
            }
        }
    }
}

#[inline]
pub(super) fn clamp_for_kernel(kernel: &Kernel, param_id: u32, value: f32) -> f32 {
    if let Kernel::Custom { spec, .. } = kernel
        && let Some(param) = spec.parameter_by_id(param_id)
    {
        return value.clamp(param.min, param.max);
    }
    value
}

#[inline]
fn is_cv_wired(node: &CompiledNode, param_slot: Option<usize>) -> bool {
    !matches!(node.kernel, Kernel::FeedbackZone(_))
        && param_slot.is_some_and(|slot| node.sources[node.signal_inputs + slot].is_some())
}

fn apply_entry(
    entry: NodeParamOffsetEntry,
    nodes: &mut [CompiledNode],
    modulation: &mut ModulationTable,
) {
    if entry.node_idx >= nodes.len() {
        return;
    }
    let node = &mut nodes[entry.node_idx];
    let cv_wired = is_cv_wired(node, entry.param_slot);
    if cv_wired {
        node.invalidate_modulated_cache();
    }
    if modulation.is_param_modulated(entry.node_idx, entry.param_id) {
        modulation.invalidate_target(entry.node_idx, entry.param_id);
        return;
    }
    if cv_wired {
        return;
    }
    let base = match entry.param_slot {
        Some(slot) => node.parameter_ports[slot].1,
        None => entry.base_fallback,
    };
    let effective = clamp_for_kernel(&node.kernel, entry.param_id, base + entry.offset);
    let _ = node.kernel.set_parameter(entry.param_id, effective);
}

fn restore_entry(
    entry: NodeParamOffsetEntry,
    nodes: &mut [CompiledNode],
    modulation: &mut ModulationTable,
) {
    if entry.node_idx >= nodes.len() {
        return;
    }
    let node = &mut nodes[entry.node_idx];
    let cv_wired = is_cv_wired(node, entry.param_slot);
    if cv_wired {
        node.invalidate_modulated_cache();
    }
    if modulation.is_param_modulated(entry.node_idx, entry.param_id) {
        modulation.invalidate_target(entry.node_idx, entry.param_id);
        return;
    }
    if cv_wired {
        return;
    }
    let base = match entry.param_slot {
        Some(slot) => node.parameter_ports[slot].1,
        None => entry.base_fallback,
    };
    let _ = node.kernel.set_parameter(entry.param_id, base);
}
