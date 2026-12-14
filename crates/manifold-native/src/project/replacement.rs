//! Control-thread construction and block-boundary publication of complete
//! sample, capture, target and temporal replacements.

use manifold_pack_spectral::sine_bank::PartialSet;
use serde_json::Value;

use super::*;

/// A Main temporal recipe as saved under the project's `temporal` list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TemporalReplacement {
    pub mode: u32,
    pub speed: f32,
    pub smooth: f32,
    pub contrast: f32,
    pub recipe: [f32; 11],
}

impl PreparedNativeProject {
    /// Build a complete replacement on the control thread. The current instance
    /// remains usable if decoding, validation, analysis, or preparation fails.
    pub fn prepare_sample_replacement(
        &mut self,
        node: u32,
        stereo: &[f32],
        source_rate: u32,
        label: &str,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Self, ProjectError> {
        self.prepare_sample_replacement_with_capture(
            node,
            stereo,
            source_rate,
            label,
            sample_rate,
            max_frames,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)] // mirrors the public sample-replacement entry points
    fn prepare_sample_replacement_with_capture(
        &mut self,
        node: u32,
        stereo: &[f32],
        source_rate: u32,
        label: &str,
        sample_rate: f32,
        max_frames: usize,
        capture: Option<u32>,
    ) -> Result<Self, ProjectError> {
        self.save_state()?;
        let mut candidate = self.document.clone();
        replace_sample_asset(&mut candidate, node, stereo, source_rate, label, capture)?;
        let bytes = serde_json::to_vec(&candidate).map_err(|_| ProjectError::Invalid("JSON"))?;
        NativeProject::parse_with_registry(&bytes, &self.registry)?
            .prepare_with_state(sample_rate, max_frames)
    }

    /// Finish a frozen native capture on a synchronized host control thread.
    /// The returned graph can be published by an adapter at a block boundary.
    pub fn prepare_staged_capture_replacement(
        &mut self,
        capture: u32,
        instrument: u32,
        label: &str,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Self, ProjectError> {
        let frames = self
            .processor
            .capture_staged_length(capture.into())
            .ok_or(ProjectError::Invalid("staged capture unavailable"))?;
        if frames == 0 {
            return Err(ProjectError::Invalid("staged capture length"));
        }
        let mut stereo = manifold_core::io::prepare_planar_buffer(2, frames)
            .map_err(|_| ProjectError::Invalid("PCM allocation"))?;
        if self
            .processor
            .copy_capture_staged_interleaved(capture.into(), 0, &mut stereo)
            != frames
        {
            return Err(ProjectError::Invalid("staged capture changed"));
        }
        let source_rate = sample_rate.round() as u32;
        self.prepare_sample_replacement_with_capture(
            instrument,
            &stereo,
            source_rate,
            label,
            sample_rate,
            max_frames,
            Some(capture),
        )
    }

    /// Build a replacement Main partial target without mutating the live graph.
    pub fn prepare_target_replacement(
        &mut self,
        node: u32,
        target: u32,
        partials: &PartialSet,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Self, ProjectError> {
        if target > 1
            || !(1..=32).contains(&partials.count)
            || partials.fundamental > 24_000.0
            || !partials.validate()
        {
            return Err(ProjectError::Invalid("replacement target"));
        }
        self.save_state()?;
        let mut candidate = self.document.clone();
        let targets = candidate["targets"]
            .as_array_mut()
            .ok_or(ProjectError::Invalid("partial targets"))?;
        let existing = targets
            .iter_mut()
            .find(|entry| entry["nodeId"] == node && entry["target"] == target)
            .ok_or(ProjectError::Invalid("partial target node"))?;
        let mut values = Vec::with_capacity(partials.count * 4);
        for partial in &partials.partials[..partials.count] {
            values.extend_from_slice(&[
                partial.frequency,
                partial.amplitude,
                partial.phase,
                partial.decay_rate,
            ]);
        }
        *existing = serde_json::json!({
            "nodeId": node, "target": target,
            "fundamental": partials.fundamental, "values": values,
        });
        let bytes = serde_json::to_vec(&candidate).map_err(|_| ProjectError::Invalid("JSON"))?;
        NativeProject::parse_with_registry(&bytes, &self.registry)?
            .prepare_with_state(sample_rate, max_frames)
    }

    /// Build a replacement Main temporal recipe and reanalyze its saved source.
    pub fn prepare_temporal_replacement(
        &mut self,
        node: u32,
        temporal: TemporalReplacement,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Self, ProjectError> {
        let TemporalReplacement {
            mode,
            speed,
            smooth,
            contrast,
            recipe,
        } = temporal;
        if ![speed, smooth, contrast]
            .iter()
            .all(|value| value.is_finite())
            || !recipe.iter().all(|value| value.is_finite())
        {
            return Err(ProjectError::Invalid("replacement temporal recipe"));
        }
        self.save_state()?;
        let mut candidate = self.document.clone();
        let temporal = candidate
            .as_object_mut()
            .ok_or(ProjectError::Invalid("project"))?
            .entry("temporal")
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .ok_or(ProjectError::Invalid("temporal recipes"))?;
        let entry = serde_json::json!({
            "nodeId": node, "mode": mode, "speed": speed,
            "smooth": smooth, "contrast": contrast, "recipe": recipe,
        });
        if let Some(existing) = temporal.iter_mut().find(|entry| entry["nodeId"] == node) {
            *existing = entry;
        } else {
            temporal.push(entry);
        }
        let bytes = serde_json::to_vec(&candidate).map_err(|_| ProjectError::Invalid("JSON"))?;
        NativeProject::parse_with_registry(&bytes, &self.registry)?
            .prepare_with_state(sample_rate, max_frames)
    }

    /// Publish a fully prepared instance at a host block boundary. The caller
    /// must retire the returned old instance away from the audio callback.
    pub fn publish_replacement(&mut self, next: Self) -> Self {
        std::mem::replace(self, next)
    }
}
