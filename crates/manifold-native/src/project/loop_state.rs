//! Loop takes and loop controls carried between published project documents,
//! and the host-stop lifecycle for prepared loop runtimes.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::capabilities::{node_capabilities, records_takes};
use crate::loop_state_mailbox::{LoopControls, LoopTake};

use super::*;

impl NativeProject {
    /// A route-only edit keeps the same node table. When a host stops before
    /// the route command is published, combine that edited cable with the
    /// current loop take and loop controls from the synchronized old runtime.
    /// Refuse a different node table so an imported graph cannot inherit PCM.
    pub fn merge_route_loop_state(route: &[u8], live: &[u8]) -> Result<Vec<u8>, ProjectError> {
        Self::merge_route_loop_state_with_registry(route, live, empty_registry())
    }

    pub fn merge_route_loop_state_with_registry(
        route: &[u8],
        live: &[u8],
        registry: &Arc<NodeRegistry>,
    ) -> Result<Vec<u8>, ProjectError> {
        let mut target: Value =
            serde_json::from_slice(route).map_err(|_| ProjectError::Invalid("route JSON"))?;
        let source: Value =
            serde_json::from_slice(live).map_err(|_| ProjectError::Invalid("live JSON"))?;
        if target["signal"]["nodes"] != source["signal"]["nodes"] {
            return Err(ProjectError::Invalid("route node table changed"));
        }
        let loop_nodes: BTreeSet<u32> = target["signal"]["nodes"]
            .as_array()
            .ok_or(ProjectError::Invalid("route nodes"))?
            .iter()
            .filter(|node| {
                node["type"]
                    .as_str()
                    .is_some_and(|kind| records_takes(node_capabilities(kind, registry)))
            })
            .map(|node| {
                node["id"]
                    .as_u64()
                    .and_then(|id| u32::try_from(id).ok())
                    .ok_or(ProjectError::Invalid("route loop node"))
            })
            .collect::<Result<_, _>>()?;
        let source_assets = source["assets"].as_array().cloned().unwrap_or_default();
        if target["assets"].is_null() {
            target["assets"] = serde_json::json!([]);
        }
        let target_assets = target["assets"]
            .as_array_mut()
            .ok_or(ProjectError::Invalid("route assets"))?;
        target_assets.retain(|asset| {
            !asset["nodeId"]
                .as_u64()
                .and_then(|id| u32::try_from(id).ok())
                .is_some_and(|id| loop_nodes.contains(&id))
        });
        target_assets.extend(source_assets.into_iter().filter(|asset| {
            asset["nodeId"]
                .as_u64()
                .and_then(|id| u32::try_from(id).ok())
                .is_some_and(|id| loop_nodes.contains(&id))
        }));
        let source_parameters = source["signal"]["initialParameters"]
            .as_array()
            .ok_or(ProjectError::Invalid("live parameters"))?;
        let target_parameters = target["signal"]["initialParameters"]
            .as_array_mut()
            .ok_or(ProjectError::Invalid("route parameters"))?;
        for entry in source_parameters {
            let Some(node) = entry["nodeId"].as_u64() else {
                continue;
            };
            if !u32::try_from(node)
                .ok()
                .is_some_and(|id| loop_nodes.contains(&id))
            {
                continue;
            }
            let Some(id) = entry["id"].as_u64() else {
                continue;
            };
            if let Some(current) = target_parameters
                .iter_mut()
                .find(|target| target["nodeId"] == node && target["id"] == id)
            {
                *current = entry.clone();
            } else {
                target_parameters.push(entry.clone());
            }
        }
        let bytes = serde_json::to_vec(&target).map_err(|_| ProjectError::Invalid("route JSON"))?;
        NativeProject::parse_with_registry(&bytes, registry)?;
        Ok(bytes)
    }

    /// Apply complete audio-thread loop snapshots to a published project on a
    /// host control thread. Routing, host slots, and unrelated Sample assets
    /// remain in the same document.
    pub fn apply_loop_state(
        bytes: &[u8],
        takes: &[LoopTake],
        controls: &[LoopControls],
    ) -> Result<Vec<u8>, ProjectError> {
        Self::apply_loop_state_with_registry(bytes, takes, controls, empty_registry())
    }

    /// [`Self::apply_loop_state`] for projects whose loop recorders may be
    /// registry nodes declaring `capture_ring` + `accepts_pcm_asset`.
    pub fn apply_loop_state_with_registry(
        bytes: &[u8],
        takes: &[LoopTake],
        controls: &[LoopControls],
        registry: &Arc<NodeRegistry>,
    ) -> Result<Vec<u8>, ProjectError> {
        let mut document: Value =
            serde_json::from_slice(bytes).map_err(|_| ProjectError::Invalid("project JSON"))?;
        let is_recorder = |document: &Value, id: u32| {
            document["signal"]["nodes"].as_array().is_some_and(|nodes| {
                nodes.iter().any(|node| {
                    node["id"] == id
                        && node["type"]
                            .as_str()
                            .is_some_and(|kind| records_takes(node_capabilities(kind, registry)))
                })
            })
        };
        for control in controls {
            let valid_node = is_recorder(&document, control.node);
            if !valid_node {
                return Err(ProjectError::Invalid("loop control node"));
            }
            let parameters = document["signal"]["initialParameters"]
                .as_array_mut()
                .ok_or(ProjectError::Invalid("parameters"))?;
            for (id, value) in control.values.iter().enumerate() {
                let Some(value) = value else { continue };
                if !value.is_finite() {
                    return Err(ProjectError::Invalid("loop control value"));
                }
                if let Some(entry) = parameters
                    .iter_mut()
                    .find(|entry| entry["nodeId"] == control.node && entry["id"] == id as u32)
                {
                    entry["value"] = Value::from(*value);
                } else {
                    parameters.push(serde_json::json!({
                        "nodeId": control.node, "id": id, "value": value,
                    }));
                }
            }
        }
        for take in takes {
            let valid_node = is_recorder(&document, take.node);
            if !valid_node {
                return Err(ProjectError::Invalid("loop asset node"));
            }
            if take.frames == 0 {
                if let Some(assets) = document.get_mut("assets").and_then(Value::as_array_mut) {
                    assets.retain(|asset| asset["nodeId"] != take.node);
                }
                continue;
            }
            let label = document
                .get("assets")
                .and_then(Value::as_array)
                .and_then(|assets| assets.iter().find(|asset| asset["nodeId"] == take.node))
                .and_then(|asset| asset["label"].as_str())
                .unwrap_or("Loop take")
                .to_owned();
            replace_sample_asset(
                &mut document,
                take.node,
                take.stereo(),
                take.source_rate,
                &label,
                None,
            )?;
        }
        let encoded =
            serde_json::to_vec(&document).map_err(|_| ProjectError::Invalid("project JSON"))?;
        Ok(encoded)
    }
}

impl PreparedNativeProject {
    /// Custom node factories used to prepare and re-parse this project.
    pub fn registry(&self) -> &Arc<NodeRegistry> {
        &self.registry
    }

    /// Whether this prepared project owns loop audio that must be captured
    /// before a native host discards its runtime on deactivation.
    pub fn has_prepared_loops(&self) -> bool {
        self.node_identities.iter().any(|node| {
            records_takes(node_capabilities(&node.kind, &self.registry))
                && self.processor.has_prepared_node(node.id.into())
        })
    }

    /// Largest accepted capture ring, for the host's shared transfer buffer.
    pub fn prepared_capture_capacity(&self) -> usize {
        self.capture_capacity
    }

    pub fn prepared_loop_specs(&self) -> &[(u32, usize)] {
        &self.loop_specs
    }

    /// A host stop ends any in-progress authored loop take before its runtime
    /// is discarded. This is a synchronized control-thread lifecycle action.
    pub fn finish_recording_loops_for_host_stop(&mut self) -> bool {
        for node in &self.node_identities {
            if !records_takes(node_capabilities(&node.kind, &self.registry))
                || !self.processor.has_prepared_node(node.id.into())
            {
                continue;
            }
            if self.processor.plan.capture_length(node.id.into()).is_none() {
                if !self.processor.set_parameter(node.id.into(), 0, 0.0)
                    || !self.processor.set_parameter(node.id.into(), 1, 0.0)
                    || !self.processor.set_parameter(node.id.into(), 2, 0.0)
                {
                    return false;
                }
            }
            if !self.processor.set_parameter(node.id, 2, 0.0) {
                return false;
            }
        }
        true
    }

    /// Synchronized host-stop path; no callback may still own this processor.
    pub fn cancel_capture_staging_for_host_stop(&mut self) {
        for node in &self.node_identities {
            if node_capabilities(&node.kind, &self.registry).capture_ring {
                self.processor.cancel_capture_staging(node.id);
            }
        }
    }
}
