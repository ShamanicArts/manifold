//! Compact, preallocated per-host-parameter polyphonic voice-lane lookup (`PC-063c`).
//!
//! Built once off the audio thread at graph-prepare time from the authored
//! [`GraphDescription`] and compiled [`ExecutionPlan`]; all audio-thread
//! queries and per-note offset updates are O(1) slice lookups with zero heap
//! allocations.

use std::collections::{HashMap, VecDeque};

use manifold_core::custom_node::NodeRegistry;
use manifold_core::graph::{ExecutionPlan, GraphDescription, NodeId, NodeKind};
use manifold_core::voice_allocator::VoiceAllocator;
use manifold_node::SignalKind;

use crate::parameters::HostParameter;

#[derive(Clone, Copy, Debug, Default)]
struct PolyParamEntry {
    lanes_start: u32,
    lane_count: u16,
}

/// Preallocated CSR lookup mapping `(host_param_index, voice_lane)` to the
/// concrete compiled `(target_node_id, target_param_id)` pairs owned by that
/// voice lane, plus a per-voice-lane flat table for O(k) offset clearing.
#[derive(Clone, Debug, Default)]
pub(crate) struct PolyParamTable {
    params: Box<[PolyParamEntry]>,
    lanes: Box<[(u32, u16)]>,
    targets: Box<[(NodeId, u32)]>,
    voice_lane_ranges: Box<[(u32, u16)]>,
    voice_lane_targets: Box<[(NodeId, u32)]>,
}

impl PolyParamTable {
    /// Trace every `HostParameter`'s voice-lane targets once off the audio thread.
    ///
    /// Handles both ganged `poly()` controls (a `ControlValue` or `Constant`
    /// node whose `value` parameter fans out on output port `0` to per-voice
    /// node parameter ports) and direct parameters on voice-lane-owned nodes.
    pub(crate) fn build(
        graph: &GraphDescription,
        plan: &ExecutionPlan,
        host_parameters: &[HostParameter],
    ) -> Self {
        if host_parameters.is_empty() {
            return Self::default();
        }
        let node_by_id: HashMap<NodeId, &NodeKind> = graph
            .nodes
            .iter()
            .map(|spec| (spec.id, &spec.kind))
            .collect();

        let mut outgoing: HashMap<NodeId, Vec<(NodeId, usize)>> = HashMap::new();
        for edge in &graph.connections {
            if edge.output_port == 0 {
                outgoing
                    .entry(edge.from)
                    .or_default()
                    .push((edge.to, edge.input_port));
            }
        }

        let mut params = Vec::with_capacity(host_parameters.len());
        let mut lanes: Vec<(u32, u16)> = Vec::new();
        let mut targets: Vec<(NodeId, u32)> = Vec::new();
        let mut per_voice_all: Vec<Vec<(NodeId, u32)>> = Vec::new();

        for parameter in host_parameters {
            let mut by_lane: Vec<Vec<(NodeId, u32)>> = Vec::new();
            let mut push_target = |voice_lane: usize, target: (NodeId, u32)| {
                if voice_lane >= by_lane.len() {
                    by_lane.resize_with(voice_lane + 1, Vec::new);
                }
                if !by_lane[voice_lane].contains(&target) {
                    by_lane[voice_lane].push(target);
                }
                if voice_lane >= per_voice_all.len() {
                    per_voice_all.resize_with(voice_lane + 1, Vec::new);
                }
                if !per_voice_all[voice_lane].contains(&target) {
                    per_voice_all[voice_lane].push(target);
                }
            };

            if let Some(&kind) = node_by_id.get(&parameter.node) {
                if matches!(
                    kind,
                    NodeKind::ControlValue { .. } | NodeKind::Constant { .. }
                ) && parameter.local_id == 0
                {
                    if let Some(edges) = outgoing.get(&parameter.node) {
                        for &(dest_id, input_port) in edges {
                            if let Some(&dest_kind) = node_by_id.get(&dest_id)
                                && let Some(target_param_id) = dest_kind.parameter_port(input_port)
                                && let Some((_, voice_lane)) = plan.node_voice_lane(dest_id)
                            {
                                push_target(voice_lane, (dest_id, target_param_id));
                            }
                        }
                    }
                } else if let Some((_, voice_lane)) = plan.node_voice_lane(parameter.node) {
                    push_target(voice_lane, (parameter.node, parameter.local_id));
                }
            }

            if by_lane.is_empty() {
                params.push(PolyParamEntry::default());
            } else {
                let lanes_start = lanes.len() as u32;
                let lane_count = by_lane.len().min(u16::MAX as usize) as u16;
                for lane_targets in by_lane.into_iter().take(lane_count as usize) {
                    let start = targets.len() as u32;
                    let len = lane_targets.len().min(u16::MAX as usize) as u16;
                    targets.extend(lane_targets.into_iter().take(len as usize));
                    lanes.push((start, len));
                }
                params.push(PolyParamEntry {
                    lanes_start,
                    lane_count,
                });
            }
        }

        let mut voice_lane_ranges = Vec::with_capacity(per_voice_all.len());
        let mut voice_lane_targets = Vec::new();
        for lane_targets in per_voice_all {
            let start = voice_lane_targets.len() as u32;
            let len = lane_targets.len().min(u16::MAX as usize) as u16;
            voice_lane_targets.extend(lane_targets.into_iter().take(len as usize));
            voice_lane_ranges.push((start, len));
        }

        Self {
            params: params.into_boxed_slice(),
            lanes: lanes.into_boxed_slice(),
            targets: targets.into_boxed_slice(),
            voice_lane_ranges: voice_lane_ranges.into_boxed_slice(),
            voice_lane_targets: voice_lane_targets.into_boxed_slice(),
        }
    }

    #[inline]
    pub(crate) fn is_poly(&self, index: usize) -> bool {
        self.params.get(index).is_some_and(|e| e.lane_count > 0)
    }

    #[inline]
    pub(crate) fn targets_for(&self, index: usize, voice_lane: usize) -> &[(NodeId, u32)] {
        let Some(entry) = self.params.get(index) else {
            return &[];
        };
        if voice_lane >= usize::from(entry.lane_count) {
            return &[];
        }
        let Some(&(start, len)) = self.lanes.get(entry.lanes_start as usize + voice_lane) else {
            return &[];
        };
        let start = start as usize;
        let end = start.saturating_add(usize::from(len));
        self.targets.get(start..end).unwrap_or(&[])
    }

    #[inline]
    pub(crate) fn voice_lane_targets(&self, voice_lane: usize) -> &[(NodeId, u32)] {
        let Some(&(start, len)) = self.voice_lane_ranges.get(voice_lane) else {
            return &[];
        };
        let start = start as usize;
        let end = start.saturating_add(usize::from(len));
        self.voice_lane_targets.get(start..end).unwrap_or(&[])
    }

    #[inline]
    pub(crate) fn voice_lane_count(&self) -> usize {
        self.voice_lane_ranges.len()
    }
}

/// Static twin of `ExecutionPlan`'s voice-owner propagation over an authored
/// [`GraphDescription`], allowing hosts (such as CLAP `params.get_info`) to
/// query whether a parameter targets `poly()` voice lanes before `activate()`.
pub(crate) fn compute_static_voice_owners(
    graph: &GraphDescription,
    registry: &NodeRegistry,
) -> HashMap<NodeId, (NodeId, usize)> {
    let n = graph.nodes.len();
    if n == 0 {
        return HashMap::new();
    }
    let has_allocator = graph
        .nodes
        .iter()
        .any(|spec| matches!(spec.kind, NodeKind::VoiceAllocator { .. }));
    if !has_allocator {
        return HashMap::new();
    }

    let index_by_id: HashMap<NodeId, usize> = graph
        .nodes
        .iter()
        .enumerate()
        .map(|(i, spec)| (spec.id, i))
        .collect();

    let mut children = vec![Vec::<usize>::new(); n];
    let mut incoming: Vec<Vec<(usize, usize, usize)>> = vec![Vec::new(); n];
    let mut indegree = vec![0usize; n];
    for edge in &graph.connections {
        let Some(&from) = index_by_id.get(&edge.from) else {
            continue;
        };
        let Some(&to) = index_by_id.get(&edge.to) else {
            continue;
        };
        incoming[to].push((from, edge.output_port, edge.input_port));
        if matches!(graph.nodes[to].kind, NodeKind::CvFeedback) {
            continue;
        }
        children[from].push(to);
        indegree[to] += 1;
    }

    let mut ready: VecDeque<usize> = indegree
        .iter()
        .enumerate()
        .filter_map(|(i, &deg)| (deg == 0).then_some(i))
        .collect();
    let mut order = Vec::with_capacity(n);
    while let Some(idx) = ready.pop_front() {
        order.push(idx);
        for &child in &children[idx] {
            indegree[child] -= 1;
            if indegree[child] == 0 {
                ready.push_back(child);
            }
        }
    }

    let official = crate::packs::official_registry();
    let mut owners: Vec<Option<(usize, usize)>> = vec![None; n];
    for idx in order {
        let kind = &graph.nodes[idx].kind;
        let ineligible_kind = matches!(
            kind,
            NodeKind::VoiceAllocator { .. }
                | NodeKind::CvFeedback
                | NodeKind::FeedbackSend { .. }
                | NodeKind::FeedbackReturn { .. }
                | NodeKind::FeedbackZone { .. }
                | NodeKind::Output
                | NodeKind::InputRaw
                | NodeKind::InputSidechain
                | NodeKind::InputMonitor { .. }
                | NodeKind::MidiInput
                | NodeKind::MidiOutput
                | NodeKind::MidiMerge
                | NodeKind::MidiChannelSplit { .. }
                | NodeKind::MidiNoteSplit { .. }
                | NodeKind::MidiTranspose { .. }
                | NodeKind::MidiNoteFilter { .. }
                | NodeKind::MidiArpeggiator { .. }
                | NodeKind::MidiScaleQuantizer { .. }
                | NodeKind::MidiVelocityMapper { .. }
                | NodeKind::MidiSwitch { .. }
        );
        if ineligible_kind {
            continue;
        }
        if let NodeKind::Custom { spec, config } = kind {
            let always_active = registry
                .get(&spec.type_id)
                .or_else(|| official.get(&spec.type_id))
                .is_some_and(|f| f.always_active())
                || config.get_f32("keepHistoryWarm").is_some_and(|v| v >= 0.5);
            if always_active {
                continue;
            }
        }
        let has_midi_in = (0..)
            .map_while(|p| kind.input_port_signal(p))
            .any(|s| s == SignalKind::Midi);
        let has_midi_out = (0..kind.output_port_count())
            .filter_map(|p| kind.output_port_signal(p))
            .any(|s| s == SignalKind::Midi);
        if has_midi_in || has_midi_out {
            continue;
        }

        let mut owner: Option<(usize, usize)> = None;
        let mut conflict = false;
        for &(src, out_port, in_port) in &incoming[idx] {
            let candidate = match &graph.nodes[src].kind {
                NodeKind::VoiceAllocator { voices } => {
                    VoiceAllocator::voice_for_output_port(*voices, out_port).map(|v| (src, v))
                }
                _ => owners[src],
            };
            if let Some(c) = candidate {
                match owner {
                    None => owner = Some(c),
                    Some(prev) if prev == c => {}
                    Some(_) => {
                        conflict = true;
                        break;
                    }
                }
            } else if matches!(
                kind.input_port_signal(in_port),
                Some(SignalKind::Audio | SignalKind::Ambisonics)
            ) {
                conflict = true;
                break;
            }
        }
        if !conflict {
            owners[idx] = owner;
        }
    }

    owners
        .into_iter()
        .enumerate()
        .filter_map(|(idx, owner)| {
            owner.map(|(alloc_idx, voice_lane)| {
                (graph.nodes[idx].id, (graph.nodes[alloc_idx].id, voice_lane))
            })
        })
        .collect()
}

/// Returns `true` if `parameter` targets at least one polyphonic voice-lane
/// node (either via a `ControlValue`/`Constant` fanout or directly).
pub(crate) fn is_poly_host_parameter(
    graph: &GraphDescription,
    voice_owners: &HashMap<NodeId, (NodeId, usize)>,
    parameter: HostParameter,
) -> bool {
    if voice_owners.is_empty() {
        return false;
    }
    let Some(param_spec) = graph.nodes.iter().find(|n| n.id == parameter.node) else {
        return false;
    };
    if matches!(
        param_spec.kind,
        NodeKind::ControlValue { .. } | NodeKind::Constant { .. }
    ) && parameter.local_id == 0
    {
        for edge in &graph.connections {
            if edge.from == parameter.node
                && edge.output_port == 0
                && voice_owners.contains_key(&edge.to)
                && let Some(dest) = graph.nodes.iter().find(|n| n.id == edge.to)
                && dest.kind.parameter_port(edge.input_port).is_some()
            {
                return true;
            }
        }
        return false;
    }
    voice_owners.contains_key(&parameter.node)
}
