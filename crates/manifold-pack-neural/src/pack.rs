//! `manifold-node-v1` dynamic module adapters and registry bindings for
//! `manifold-pack-neural`.

use std::any::Any;

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeCapabilities, NodeRegistry,
};

type ParamRow = (
    u32,
    &'static str,
    &'static str,
    f32,
    f32,
    f32,
    &'static str,
    bool,
);

fn build_params(rows: &[ParamRow]) -> Vec<CustomParamSpec> {
    rows.iter()
        .map(
            |&(id, name, label, min, max, default, unit, discrete)| CustomParamSpec {
                id,
                name: name.into(),
                label: label.into(),
                unit: unit.into(),
                min,
                max,
                default,
                discrete,
            },
        )
        .collect()
}

// ---------------------------------------------------------------------------
// manifold/neural-amp
// ---------------------------------------------------------------------------

struct NeuralAmpNode(crate::amp::NeuralAmp);

impl CustomNode for NeuralAmpNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        self.0.process(ctx);
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.parameter_target(id)
    }

    fn meter(&self, band: usize) -> Option<f32> {
        self.0.meter(band)
    }

    fn reset(&mut self) {
        self.0.reset();
    }

    fn latency_samples(&self) -> usize {
        self.0.latency_samples()
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        self.0.receive_resource(slot, kind, meta, data)
    }

    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        self.0
            .export_resource(slot, kind, offset, meta_out, data_out)
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        self.0.apply_command(opcode, args)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.0.transfer_state_from(&mut prev.0)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

pub struct NeuralAmpFactory(CustomNodeSpec);

pub fn neural_amp_factory() -> NeuralAmpFactory {
    use crate::amp::*;
    const PARAMS: &[ParamRow] = &[
        (
            PARAM_INPUT_DB,
            "inputDb",
            "Input",
            -24.0,
            24.0,
            0.0,
            "dB",
            false,
        ),
        (
            PARAM_OUTPUT_DB,
            "outputDb",
            "Output",
            -24.0,
            24.0,
            0.0,
            "dB",
            false,
        ),
        (PARAM_MIX, "mix", "Mix", 0.0, 1.0, 1.0, "", false),
        (PARAM_COND1, "cond1", "Cond 1", -1.0, 1.0, 0.0, "", false),
        (PARAM_COND2, "cond2", "Cond 2", -1.0, 1.0, 0.0, "", false),
        (PARAM_COND3, "cond3", "Cond 3", -1.0, 1.0, 0.0, "", false),
        (
            PARAM_CALIBRATE,
            "calibrate",
            "Calibrate",
            0.0,
            1.0,
            1.0,
            "",
            true,
        ),
        (
            PARAM_DC_BLOCK,
            "dcBlock",
            "DC Block",
            0.0,
            1.0,
            1.0,
            "",
            true,
        ),
        (
            PARAM_STEREO_MODE,
            "stereoMode",
            "Stereo Mode",
            0.0,
            1.0,
            0.0,
            "",
            true,
        ),
    ];
    NeuralAmpFactory(CustomNodeSpec {
        type_id: "manifold/neural-amp".into(),
        display_name: "Neural Amp".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("cond1"),
            CustomPortSpec::control("cond2"),
            CustomPortSpec::control("cond3"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: build_params(PARAMS),
    })
}

impl CustomNodeFactory for NeuralAmpFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_state: true,
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let mut amp = crate::amp::NeuralAmp::new(sample_rate);
        for p in &self.0.parameters {
            if let Some(val) = config.get_f32(&p.name) {
                amp.set_parameter(p.id, val);
            }
        }
        amp.reset();
        Ok(Box::new(NeuralAmpNode(amp)))
    }
}

// ---------------------------------------------------------------------------
// manifold/neural-mlp
// ---------------------------------------------------------------------------

struct NeuralMlpNode(crate::mlp::NeuralMlp);

impl CustomNode for NeuralMlpNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        self.0.process(ctx);
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.parameter_target(id)
    }

    fn meter(&self, band: usize) -> Option<f32> {
        self.0.meter(band)
    }

    fn reset(&mut self) {
        self.0.reset();
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        self.0.receive_resource(slot, kind, meta, data)
    }

    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        self.0
            .export_resource(slot, kind, offset, meta_out, data_out)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.0.transfer_state_from(&mut prev.0)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn Any> {
        Some(self)
    }
}

pub struct NeuralMlpFactory(CustomNodeSpec);

pub fn neural_mlp_factory() -> NeuralMlpFactory {
    use crate::mlp::*;
    const PARAMS: &[ParamRow] = &[
        (PARAM_MODE, "mode", "Mode", 0.0, 1.0, 0.0, "", true),
        (PARAM_DRIVE, "drive", "Drive", 0.1, 12.0, 1.0, "", false),
        (PARAM_MIX, "mix", "Mix", 0.0, 1.0, 1.0, "", false),
        (
            PARAM_SLEW_MS,
            "slewMs",
            "Slew",
            0.0,
            200.0,
            5.0,
            "ms",
            false,
        ),
        (
            PARAM_PRESET,
            "preset",
            "Preset",
            0.0,
            (crate::starter_weights::MlpStarter::COUNT - 1) as f32,
            0.0,
            "",
            true,
        ),
    ];
    NeuralMlpFactory(CustomNodeSpec {
        type_id: "manifold/neural-mlp".into(),
        display_name: "Neural MLP".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("x0"),
            CustomPortSpec::control("x1"),
            CustomPortSpec::control("x2"),
            CustomPortSpec::control("x3"),
        ],
        outputs: vec![
            CustomPortSpec::audio("out"),
            CustomPortSpec::control("y0"),
            CustomPortSpec::control("y1"),
            CustomPortSpec::control("y2"),
            CustomPortSpec::control("y3"),
        ],
        parameters: build_params(PARAMS),
    })
}

impl CustomNodeFactory for NeuralMlpFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_state: true,
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let mut mlp = crate::mlp::NeuralMlp::new(sample_rate);
        for p in &self.0.parameters {
            if let Some(val) = config.get_f32(&p.name) {
                mlp.set_parameter(p.id, val);
            }
        }
        mlp.reset();
        Ok(Box::new(NeuralMlpNode(mlp)))
    }
}

pub fn neural_sampler_factory() -> manifold_neural_gen::NeuralSamplerFactory {
    manifold_neural_gen::NeuralSamplerFactory::model_free()
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(neural_amp_factory())?;
    registry.register_or_match(neural_mlp_factory())?;
    registry.register_or_match(crate::ddsp::ddsp_voice_factory())?;
    registry.register_or_match(crate::classifier::neural_classifier_factory())?;
    registry.register_or_match(neural_sampler_factory())?;
    Ok(())
}

#[cfg(feature = "module")]
manifold_node::export_node_module!(
    neural_amp_factory,
    neural_mlp_factory,
    crate::ddsp::ddsp_voice_factory,
    crate::classifier::neural_classifier_factory,
    neural_sampler_factory
);
