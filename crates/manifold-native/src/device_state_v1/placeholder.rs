//! Zero-latency stereo pass-through `PlaceholderNode` for recoverable opens
//! when an optional pack or custom node type is missing.

use manifold_node::{CustomNode, CustomProcessCtx, SignalKind};
use serde_json::Value;

/// Recoverable stand-in that preserves the original node type id and JSON
/// untouched so re-saving a session does not destroy an unavailable node.
pub struct PlaceholderNode {
    original_type_id: String,
    preserved_json: Value,
}

impl PlaceholderNode {
    pub fn new(original_type_id: impl Into<String>, preserved_json: Value) -> Self {
        Self {
            original_type_id: original_type_id.into(),
            preserved_json,
        }
    }

    pub fn original_type_id(&self) -> &str {
        &self.original_type_id
    }

    pub fn preserved_json(&self) -> &Value {
        &self.preserved_json
    }

    /// Placeholder processing is strictly zero-latency.
    pub fn latency_samples(&self) -> usize {
        0
    }
}

impl CustomNode for PlaceholderNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let input = ctx.input_audio(0);
        let output_count = ctx.output_count();
        for port in 0..output_count {
            if ctx.output_signal(port) != Some(SignalKind::Audio) {
                continue;
            }
            let Some(output) = ctx.output_audio(port) else {
                continue;
            };
            for (channel, dst) in output.into_iter().enumerate() {
                if port == 0
                    && let Some(input) = input
                {
                    let src = input[channel];
                    for (index, sample) in dst.iter_mut().enumerate() {
                        let value = src.get(index).copied().unwrap_or(0.0);
                        *sample = if value.is_finite() { value } else { 0.0 };
                    }
                } else {
                    dst.fill(0.0);
                }
            }
        }
    }

    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        true
    }

    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }

    fn latency_samples(&self) -> usize {
        0
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}
