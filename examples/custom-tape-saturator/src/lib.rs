//! `shamanic/tape-saturator`: a stereo analog tape saturator built as an
//! external Manifold custom node, outside the Manifold workspace.
//!
//! Signal path per channel: drive into an asymmetric `tanh` curve (bias adds
//! even harmonics), DC blocking, a one-pole low-pass for tape warmth, then a
//! dry/wet mix. Drive and mix are smoothed per sample; every buffer is sized
//! in [`TapeSaturatorFactory::prepare`], so `process` never allocates.
//!
//! ```
//! use std::sync::Arc;
//! use manifold_core::custom_node::NodeRegistry;
//!
//! let mut registry = NodeRegistry::new();
//! custom_tape_saturator::register(&mut registry).unwrap();
//! let registry = Arc::new(registry);
//! assert!(registry.contains(custom_tape_saturator::TYPE_ID));
//! ```

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeRegistry,
};

pub const TYPE_ID: &str = "shamanic/tape-saturator";

pub const DRIVE: u32 = 0;
pub const BIAS: u32 = 1;
pub const WARMTH: u32 = 2;
pub const MIX: u32 = 3;

/// Meter band 0: output peak of the last block (linear).
pub const METER_PEAK: usize = 0;
/// Meter band 1: how far the last block drove into the curve, 0 (linear) to 1.
pub const METER_SATURATION: usize = 1;

const SMOOTHING_SECONDS: f32 = 0.005;
const DC_BLOCK_HZ: f32 = 10.0;
const WARMTH_OPEN_HZ: f32 = 18_000.0;
const WARMTH_CLOSED_HZ: f32 = 300.0;

/// Register the saturator in a host's registry.
pub fn register(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register(TapeSaturatorFactory::new())
}

manifold_node::export_node_module!(TapeSaturatorFactory::new);

pub struct TapeSaturatorFactory {
    spec: CustomNodeSpec,
}

impl TapeSaturatorFactory {
    pub fn new() -> Self {
        Self {
            spec: CustomNodeSpec {
                type_id: TYPE_ID.into(),
                display_name: "Tape Saturator".into(),
                version: "0.1.0".into(),
                inputs: vec![CustomPortSpec::audio("in")],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![
                    CustomParamSpec::float(DRIVE, "drive", "Drive", 0.5, 12.0, 2.0, "x"),
                    CustomParamSpec::float(BIAS, "bias", "Bias", -0.5, 0.5, 0.0, ""),
                    CustomParamSpec::float(WARMTH, "warmth", "Warmth", 0.0, 1.0, 0.35, ""),
                    CustomParamSpec::float(MIX, "mix", "Mix", 0.0, 1.0, 1.0, ""),
                ],
            },
        }
    }
}

impl Default for TapeSaturatorFactory {
    fn default() -> Self {
        Self::new()
    }
}

impl CustomNodeFactory for TapeSaturatorFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    /// `config` keys name parameters (`drive`, `bias`, `warmth`, `mix`) and
    /// set their starting values. Unknown keys and out-of-range values fail.
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        if !sample_rate.is_finite() || sample_rate <= 0.0 {
            return Err(GraphError::InvalidPreparation);
        }
        let mut targets = [0.0; 4];
        for param in &self.spec.parameters {
            targets[param.id as usize] = param.default;
        }
        for (key, value) in &config.values {
            let param = self
                .spec
                .parameter_by_name(key)
                .ok_or(GraphError::InvalidPreparation)?;
            let value = *value as f32;
            if !(param.min..=param.max).contains(&value) {
                return Err(GraphError::InvalidPreparation);
            }
            targets[param.id as usize] = value;
        }
        let mut node = TapeSaturator {
            sample_rate,
            targets,
            drive: targets[DRIVE as usize],
            mix: targets[MIX as usize],
            smoothing: 1.0 - (-1.0 / (SMOOTHING_SECONDS * sample_rate)).exp(),
            dc_pole: (-std::f32::consts::TAU * DC_BLOCK_HZ / sample_rate).exp(),
            warmth_coefficient: 0.0,
            channels: [ChannelState::default(); 2],
            dry: [vec![0.0; max_frames], vec![0.0; max_frames]],
            peak: 0.0,
            saturation: 0.0,
        };
        node.update_warmth();
        Ok(Box::new(node))
    }
}

#[derive(Clone, Copy, Default)]
struct ChannelState {
    dc_input: f32,
    dc_output: f32,
    warmth: f32,
}

pub struct TapeSaturator {
    sample_rate: f32,
    targets: [f32; 4],
    drive: f32,
    mix: f32,
    smoothing: f32,
    dc_pole: f32,
    warmth_coefficient: f32,
    channels: [ChannelState; 2],
    /// Input copy, so the wet path can overwrite the output buffers.
    dry: [Vec<f32>; 2],
    peak: f32,
    saturation: f32,
}

impl TapeSaturator {
    /// One-pole low-pass coefficient; warmth sweeps the cutoff exponentially.
    fn update_warmth(&mut self) {
        let warmth = self.targets[WARMTH as usize];
        let cutoff = WARMTH_OPEN_HZ * (WARMTH_CLOSED_HZ / WARMTH_OPEN_HZ).powf(warmth);
        let cutoff = cutoff.min(0.45 * self.sample_rate);
        self.warmth_coefficient = 1.0 - (-std::f32::consts::TAU * cutoff / self.sample_rate).exp();
    }
}

impl CustomNode for TapeSaturator {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.dry[0].len());
        match ctx.input_audio(0) {
            Some([left, right]) => {
                self.dry[0][..frames].copy_from_slice(&left[..frames]);
                self.dry[1][..frames].copy_from_slice(&right[..frames]);
            }
            None => {
                self.dry[0][..frames].fill(0.0);
                self.dry[1][..frames].fill(0.0);
            }
        }
        let Some(outputs) = ctx.output_audio(0) else {
            return;
        };
        let bias = self.targets[BIAS as usize];
        let bias_offset = bias.tanh();
        let (drive_target, mix_target) = (self.targets[DRIVE as usize], self.targets[MIX as usize]);
        let mut peak = 0.0f32;
        let mut driven_peak = 0.0f32;
        let (start_drive, start_mix) = (self.drive, self.mix);
        for (channel, output) in outputs.into_iter().enumerate() {
            let state = &mut self.channels[channel];
            let dry = &self.dry[channel];
            let (mut drive, mut mix) = (start_drive, start_mix);
            for frame in 0..frames {
                drive += (drive_target - drive) * self.smoothing;
                mix += (mix_target - mix) * self.smoothing;
                let input = dry[frame];
                let driven = drive * input + bias;
                driven_peak = driven_peak.max(driven.abs());
                // Asymmetric curve; makeup keeps a full-scale input near unity.
                let shaped = (driven.tanh() - bias_offset) / drive.tanh();
                let blocked = shaped - state.dc_input + self.dc_pole * state.dc_output;
                state.dc_input = shaped;
                state.dc_output = blocked;
                state.warmth += (blocked - state.warmth) * self.warmth_coefficient;
                let sample = input + (state.warmth - input) * mix;
                output[frame] = sample;
                peak = peak.max(sample.abs());
            }
            if channel == 1 {
                self.drive = drive;
                self.mix = mix;
            }
        }
        self.peak = peak;
        self.saturation = if driven_peak > 1.0e-6 {
            (1.0 - driven_peak.tanh() / driven_peak).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let Some(target) = self.targets.get_mut(id as usize) else {
            return false;
        };
        let (min, max) = match id {
            DRIVE => (0.5, 12.0),
            BIAS => (-0.5, 0.5),
            _ => (0.0, 1.0),
        };
        if !value.is_finite() || !(min..=max).contains(&value) {
            return false;
        }
        *target = value;
        if id == WARMTH {
            self.update_warmth();
        }
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.targets.get(id as usize).copied()
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            METER_PEAK => Some(self.peak),
            METER_SATURATION => Some(self.saturation),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.channels = [ChannelState::default(); 2];
        self.drive = self.targets[DRIVE as usize];
        self.mix = self.targets[MIX as usize];
        self.peak = 0.0;
        self.saturation = 0.0;
    }
}
