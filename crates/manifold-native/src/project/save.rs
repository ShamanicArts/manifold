//! Export a prepared project's live state back into its portable document.

use serde_json::Value;

use crate::capabilities::{node_capabilities, saves_ring_as_asset};

use super::*;

impl PreparedNativeProject {
    pub fn save_state(&mut self) -> Result<Vec<u8>, ProjectError> {
        let parameters = self.document["signal"]["initialParameters"]
            .as_array_mut()
            .ok_or(ProjectError::Invalid("parameters"))?;
        for entry in parameters {
            let node = entry["nodeId"]
                .as_u64()
                .ok_or(ProjectError::Invalid("parameter node"))?;
            let id = entry["id"]
                .as_u64()
                .ok_or(ProjectError::Invalid("parameter id"))?;
            let index = self
                .processor
                .host_parameters()
                .iter()
                .position(|parameter| parameter.node == node && u64::from(parameter.local_id) == id)
                .ok_or(ProjectError::Invalid("parameter id"))?;
            entry["value"] = Value::from(self.processor.current_parameter_values()[index]);
        }
        // The host synchronizes processing before saving. Copy stopped loop
        // rings on this control thread, never in the audio callback.
        for node in &self.node_identities {
            if !saves_ring_as_asset(node_capabilities(&node.kind, &self.registry))
                || !self.processor.has_prepared_node(node.id.into())
            {
                continue;
            }
            let node_id = node.id as u32;
            let frames = self
                .processor
                .plan
                .capture_length(node.id.into())
                .ok_or(ProjectError::Invalid("recording loop cannot be saved"))?;
            if frames == 0 {
                if let Some(assets) = self
                    .document
                    .get_mut("assets")
                    .and_then(Value::as_array_mut)
                {
                    assets.retain(|asset| asset["nodeId"] != node.id);
                }
                continue;
            }
            let mut stereo = vec![0.0; frames * 2];
            if self
                .processor
                .plan
                .copy_capture_interleaved(node.id.into(), 0, &mut stereo)
                != frames
            {
                return Err(ProjectError::Invalid("loop changed during save"));
            }
            let label = self
                .document
                .get("assets")
                .and_then(Value::as_array)
                .and_then(|assets| assets.iter().find(|asset| asset["nodeId"] == node.id))
                .and_then(|asset| asset["label"].as_str())
                .unwrap_or("Loop take")
                .to_owned();
            replace_sample_asset(
                &mut self.document,
                node_id,
                &stereo,
                self.sample_rate.round() as u32,
                &label,
                None,
            )?;
        }
        let bytes =
            serde_json::to_vec(&self.document).map_err(|_| ProjectError::Invalid("JSON"))?;
        Ok(bytes)
    }
}
