//! Control-port adapter for the public event counter.

use crate::EventCounter;
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError, NodeCapabilities,
};

use super::param;

const LENGTH: u32 = 0;
const STEP: u32 = 1;

pub struct EventCounterFactory(CustomNodeSpec);

/// Rising-edge divider and address generator. Gates at or above 0.5 are high.
pub fn event_counter_factory() -> EventCounterFactory {
    let limit = EventCounter::LIMIT as f32;
    EventCounterFactory(CustomNodeSpec {
        type_id: "manifold/event-counter".into(),
        display_name: "Event Counter".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::control("clock"),
            CustomPortSpec::control("reset"),
        ],
        outputs: vec![
            CustomPortSpec::control("index"),
            CustomPortSpec::control("wrap"),
        ],
        parameters: vec![
            param(LENGTH, "length", "Length", 1.0, limit, 4.0, "", true),
            param(STEP, "step", "Step", 1.0, limit, 1.0, "", true),
        ],
    })
}

impl CustomNodeFactory for EventCounterFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(EventCounter::default()))
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
    }
}

fn high(samples: &[f32], i: usize) -> bool {
    samples.get(i).is_some_and(|v| v.is_finite() && *v >= 0.5)
}

impl CustomNode for EventCounter {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let clock = ctx.input_control(0).unwrap_or_default();
        let reset = ctx.input_control(1).unwrap_or_default();
        for i in 0..ctx.frames() {
            let (index, wrap) = self.tick(high(clock, i), high(reset, i));
            if let Some(indices) = ctx.output_control(0) {
                indices[i] = index as f32;
            }
            if let Some(wraps) = ctx.output_control(1) {
                wraps[i] = f32::from(wrap);
            }
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !self.validate_parameter(id, value) {
            return false;
        }
        let value = value.round() as u32;
        match id {
            LENGTH => self.set_length(value),
            STEP => self.set_step(value),
            _ => return false,
        }
        true
    }

    fn validate_parameter(&self, id: u32, value: f32) -> bool {
        matches!(id, LENGTH | STEP) && value.is_finite()
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        match id {
            LENGTH => Some(self.length() as f32),
            STEP => Some(self.step() as f32),
            _ => None,
        }
    }

    fn reset(&mut self) {
        EventCounter::reset(self);
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, meta: &[f32]) -> bool {
        if !meta.is_empty() {
            return false;
        }
        let Some(old) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.transfer_history(old);
        true
    }
}
