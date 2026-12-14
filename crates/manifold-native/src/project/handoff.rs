//! Runtime state handoff between a published and a replacement prepared
//! project: parameter inheritance, loop history and graph history transfer.

use serde_json::Value;

use crate::capabilities::{
    node_capabilities, records_takes, transfers_owned_resource,
};

use super::*;

impl PreparedNativeProject {
    /// Prepare unchanged parameter inheritance away from the audio callback.
    /// Explicitly edited targets remain candidate-owned; untouched targets read
    /// the latest published processor values at the eventual block boundary.
    pub fn plan_parameter_inheritance(&mut self, baseline: &[u8]) -> Result<usize, ProjectError> {
        let previous = NativeProject::parse_with_registry(baseline, &self.registry)?;
        let nodes = previous.document["signal"]["nodes"]
            .as_array()
            .ok_or(ProjectError::Invalid("baseline nodes"))?;
        let mut inherited = Vec::new();
        for target in self.processor.host_parameters() {
            let Some(identity) = self
                .node_identities
                .iter()
                .find(|node| node.id == target.node)
            else {
                continue;
            };
            let source_node = match identity.path.as_deref() {
                Some(path) => previous
                    .instances
                    .iter()
                    .find(|node| node.path == path)
                    .map(|node| u64::from(node.node)),
                None => (!previous
                    .instances
                    .iter()
                    .any(|node| u64::from(node.node) == target.node))
                .then_some(target.node),
            };
            let Some(source_node) = source_node else {
                continue;
            };
            if !nodes
                .iter()
                .any(|node| node["id"] == source_node && node["type"] == identity.kind)
            {
                continue;
            }
            let Some((source_index, source)) =
                previous
                    .host_parameters
                    .iter()
                    .enumerate()
                    .find(|(_, source)| {
                        source.node == source_node && source.local_id == target.local_id
                    })
            else {
                continue;
            };
            if source.initial == target.initial
                && source.min == target.min
                && source.max == target.max
            {
                inherited.push(InheritedParameter {
                    source_index,
                    source_node,
                    id: target.local_id,
                    target_node: target.node,
                });
            }
        }
        let capabilities = |kind: &str| node_capabilities(kind, &self.registry);
        let mut loops = Vec::new();
        for identity in &self.node_identities {
            if !capabilities(&identity.kind).capture_ring {
                continue;
            }
            let source = nodes.iter().find(|node| {
                node["type"] == identity.kind
                    && match identity.path.as_deref() {
                        Some(path) => previous
                            .instances
                            .iter()
                            .any(|instance| instance.path == path && node["id"] == instance.node),
                        None => {
                            node["id"] == identity.id
                                && !previous
                                    .instances
                                    .iter()
                                    .any(|instance| u64::from(instance.node) == identity.id)
                        }
                    }
            });
            let Some(source) = source else {
                continue;
            };
            let target = self.document["signal"]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|node| node["id"] == identity.id)
                .unwrap();
            // Ring capacity is a resource contract. Constructor changes reset
            // this resource unless they produce the same prepared frame count.
            // Built-in rings take capacity as constructor `a`; registry nodes as
            // their `capacitySeconds` config.
            let frames = |node: &Value| {
                node["a"]
                    .as_f64()
                    .or_else(|| node["config"]["capacitySeconds"].as_f64())
                    .map(|seconds| (self.sample_rate * seconds as f32).round() as usize)
            };
            if frames(target) != frames(source) {
                continue;
            }
            let source_node = source["id"].as_u64().unwrap();
            fn asset(document: &Value, node: u64) -> Option<&Value> {
                document["assets"]
                    .as_array()
                    .and_then(|assets| assets.iter().find(|asset| asset["nodeId"] == node))
            }
            let same_asset = match (
                asset(&self.document, identity.id),
                asset(&previous.document, source_node),
            ) {
                (None, None) => true,
                (Some(next), Some(old)) => ["sourceRate", "frames", "pcmF32Base64"]
                    .iter()
                    .all(|key| next[*key] == old[*key]),
                _ => false,
            };
            if !same_asset {
                continue;
            }
            let parameters = std::array::from_fn(|id| {
                self.processor
                    .host_parameters()
                    .iter()
                    .find(|p| p.node == identity.id && p.local_id == id as u32)
                    .map_or(0., |p| p.initial)
            });
            let inherit = std::array::from_fn(|id| {
                inherited.iter().any(|p| {
                    p.target_node == identity.id
                        && p.source_node == source_node
                        && p.id == id as u32
                })
            });
            loops.push(LoopHistory {
                target_node: identity.id,
                source_node,
                parameters,
                inherit,
                transferred: false,
            });
        }
        // Decode/compare immutable resources only on the control thread. Shared
        // regions compare their effective source, not binding or numeric IDs.
        fn asset(document: &Value, node: u64) -> Option<&Value> {
            let source = document["sampleBindings"]
                .as_array()
                .and_then(|bindings| bindings.iter().find(|binding| binding["nodeId"] == node))
                .and_then(|binding| binding["sourceNodeId"].as_u64())
                .unwrap_or(node);
            document["assets"]
                .as_array()
                .and_then(|assets| assets.iter().find(|asset| asset["nodeId"] == source))
        }
        let mut resources = Vec::new();
        for identity in &self.node_identities {
            let caps = capabilities(&identity.kind);
            if !transfers_owned_resource(caps) {
                continue;
            }
            let source = nodes.iter().find(|node| {
                node["type"] == identity.kind
                    && match identity.path.as_deref() {
                        Some(path) => previous
                            .instances
                            .iter()
                            .any(|instance| instance.path == path && node["id"] == instance.node),
                        None => {
                            node["id"] == identity.id
                                && !previous
                                    .instances
                                    .iter()
                                    .any(|instance| u64::from(instance.node) == identity.id)
                        }
                    }
            });
            let Some(source) = source else {
                continue;
            };
            let old_id = source["id"].as_u64().unwrap();
            // Shareable assets must resolve to the same effective source; other
            // nodes keep their freshly prepared resource across the transfer.
            let same = !caps.supports_sample_sharing || match (
                asset(&self.document, identity.id),
                asset(&previous.document, old_id),
            ) {
                (None, None) => true,
                (Some(next), Some(old)) => ["sourceRate", "frames", "pcmF32Base64"]
                    .iter()
                    .all(|key| next[*key] == old[*key]),
                _ => false,
            };
            // A trigger is a fresh action, even if the source is unchanged.
            let retrigger = identity.kind == "sample-region"
                && self.document["signal"]["initialParameters"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| {
                        p["nodeId"] == identity.id
                            && p["id"] == 7
                            && p["value"].as_f64().unwrap() >= 0.5
                    });
            if same && !retrigger {
                resources.push((identity.id, old_id));
            }
        }
        inherited.retain(|entry| {
            !self.node_identities.iter().any(|node| {
                let caps = capabilities(&node.kind);
                node.id == entry.target_node
                    && caps.accepts_pcm_asset
                    && transfers_owned_resource(caps)
            }) || resources.iter().any(|pair| pair.0 == entry.target_node)
        });
        resources.extend(
            loops
                .iter()
                .map(|history| (history.target_node, history.source_node)),
        );
        self.resource_history = resources;
        // Replaced clips/capacities start from candidate control intent; live
        // recording/overdub must not overwrite a newly authored asset.
        inherited.retain(|entry| {
            !self
                .node_identities
                .iter()
                .any(|node| node.id == entry.target_node && records_takes(capabilities(&node.kind)))
                || loops
                    .iter()
                    .any(|history| history.target_node == entry.target_node)
        });
        self.loop_history = loops;
        self.authored_history = true;
        self.inherited_parameters = inherited;
        Ok(self.inherited_parameters.len())
    }

    /// Apply a precomputed inheritance table without allocation or locking.
    pub fn inherit_live_parameters_from(&mut self, previous: &Self) -> usize {
        let mut count = 0;
        for entry in &self.inherited_parameters {
            if self
                .loop_history
                .iter()
                .any(|history| history.transferred && history.target_node == entry.target_node)
            {
                continue;
            }
            let Some(source) = previous.processor.host_parameters().get(entry.source_index) else {
                continue;
            };
            if source.node != entry.source_node || source.local_id != entry.id {
                continue;
            }
            let value = previous
                .processor
                .plan
                .parameter_target(entry.source_node, entry.id)
                .unwrap_or(previous.processor.current_parameter_values()[entry.source_index]);
            count += usize::from(self.processor.set_parameter(
                entry.target_node.into(),
                entry.id,
                value,
            ));
        }
        count
    }

    /// Active capture staging owns its old runtime. Hosts retain the pending
    /// candidate and continue servicing the old runtime until staging finishes.
    pub fn live_history_ready_from(&self, previous: &Self) -> bool {
        self.sample_rate != previous.sample_rate
            || self.loop_history.iter().all(|history| {
                self.processor
                    .capture_staging_status(history.target_node)
                    .is_none()
                    && previous
                        .processor
                        .capture_staging_status(history.source_node)
                        .is_none()
            })
    }

    /// Unified block-boundary adoption for authored native/plug-in replacement.
    /// All resource intent and identity was prepared on the control thread.
    /// Call only when `live_history_ready_from` succeeds with exclusive access.
    /// Old storage remains owned by `previous` for control-thread retirement.
    pub fn adopt_live_replacement_from(
        &mut self,
        previous: &mut Self,
        preserve_retrospective: bool,
    ) -> usize {
        debug_assert!(self.live_history_ready_from(previous));
        let mut transferred = 0;
        for history in &mut self.loop_history {
            let mut parameters = history.parameters;
            for (id, value) in parameters.iter_mut().enumerate() {
                if history.inherit[id] {
                    if let Some(old) = previous
                        .processor
                        .plan
                        .parameter_target(history.source_node, id as u32)
                    {
                        *value = old;
                    }
                }
            }
            history.transferred = self.processor.plan.transfer_owned_loop_history(
                &mut previous.processor.plan,
                &[(history.target_node, history.source_node, parameters)],
            ) == 1;
            if history.transferred {
                self.processor
                    .refresh_loop_parameter_values(history.target_node);
                transferred += 1;
            }
        }
        self.inherit_live_parameters_from(previous);
        let next = &self.node_identities;
        let old = &previous.node_identities;
        transferred += self
            .processor
            .plan
            .transfer_owned_resource_history_by_resolver(
                &mut previous.processor.plan,
                &self.resource_history,
                |id| {
                    let new = next.iter().find(|node| node.id == id)?;
                    old.iter()
                        .find(|candidate| {
                            candidate.kind == new.kind
                                && match new.path.as_deref() {
                                    Some(path) => candidate.path.as_deref() == Some(path),
                                    None => candidate.id == id && candidate.path.is_none(),
                                }
                        })
                        .map(|node| node.id)
                },
            );
        self.processor.refresh_parameter_values_from_plan();
        transferred += self.transfer_live_graph_history_from(previous);
        if preserve_retrospective && !self.authored_history {
            transferred += self
                .processor
                .transfer_retrospective_history_from(&mut previous.processor);
        }
        transferred
    }

    /// Carry eligible state through a host graph import by stable instance path.
    /// Both bounded identity tables were allocated during graph preparation.
    pub fn transfer_live_graph_history_from(&mut self, previous: &mut Self) -> usize {
        let next = &self.node_identities;
        let old = &previous.node_identities;
        self.processor
            .transfer_live_state_by_resolver(&mut previous.processor, |new_id| {
                let new = next.iter().find(|node| node.id == new_id)?;
                old.iter()
                    .find(|candidate| {
                        candidate.kind == new.kind
                            && match new.path.as_deref() {
                                Some(path) => candidate.path.as_deref() == Some(path),
                                None => candidate.id == new_id && candidate.path.is_none(),
                            }
                    })
                    .map(|node| node.id)
            })
    }
}
