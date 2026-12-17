//! `manifold-node-v1` dynamic module adapters for the Synth pack nodes.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeCapabilities, NodeRegistry,
};

pub const LIVE_STATE_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    transfers_live_state: true,
    ..NodeCapabilities::NONE
};

fn sibling<T: 'static>(previous: &mut dyn CustomNode) -> Option<&mut T> {
    previous
        .as_any_mut()
        .and_then(|any| any.downcast_mut::<T>())
}

fn param(id: u32, name: &str, min: f32, max: f32, default: f32, discrete: bool) -> CustomParamSpec {
    let mut p = CustomParamSpec::float(id, name, name, min, max, default, "");
    p.discrete = discrete;
    p
}

struct WavetableOscNode(crate::wavetable_osc::WavetableOsc);
impl CustomNode for WavetableOscNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let pm = ctx.input_audio(0);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(pm, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        slot == 0
            && kind == manifold_node::resource::WAVETABLE
            && self.0.set_custom_wavetable(meta, data)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct WavetableOscFactory(CustomNodeSpec);
impl CustomNodeFactory for WavetableOscFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(WavetableOscNode(
            crate::wavetable_osc::WavetableOsc::new(sr, crate::wavetable_osc::DEFAULTS),
        )))
    }
}

pub fn wavetable_osc_factory() -> WavetableOscFactory {
    WavetableOscFactory(CustomNodeSpec {
        type_id: "manifold/wavetable-osc".into(),
        display_name: "Wavetable Osc".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("pm")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "table", 0.0_f32, 8.0_f32, 0.0_f32, true),
            param(1, "freqHz", 15.0_f32, 20000.0_f32, 220.0_f32, false),
            param(2, "tablePos", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(3, "warpMode", 0.0_f32, 6.0_f32, 0.0_f32, true),
            param(4, "warp", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(5, "unison", 1.0_f32, 8.0_f32, 1.0_f32, true),
            param(6, "detuneCents", 0.0_f32, 100.0_f32, 15.0_f32, false),
            param(7, "spread", 0.0_f32, 1.0_f32, 0.75_f32, false),
            param(8, "phaseRand", 0.0_f32, 1.0_f32, 0.25_f32, false),
            param(9, "pmIndex", 0.0_f32, 8.0_f32, 0.0_f32, false),
            param(10, "level", 0.0_f32, 2.0_f32, 0.8_f32, false),
        ],
    })
}

struct FmOperatorNode(crate::fm_operator::FmOperator);
impl CustomNode for FmOperatorNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let pm = ctx.input_audio(0);
        let sync = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(pm, sync, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct FmOperatorFactory(CustomNodeSpec);
impl CustomNodeFactory for FmOperatorFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(FmOperatorNode(
            crate::fm_operator::FmOperator::new(sr, crate::fm_operator::DEFAULTS),
        )))
    }
}

pub fn fm_operator_factory() -> FmOperatorFactory {
    FmOperatorFactory(CustomNodeSpec {
        type_id: "manifold/fm-operator".into(),
        display_name: "FM Operator".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("pm"), CustomPortSpec::audio("sync")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "waveform", 0.0_f32, 7.0_f32, 0.0_f32, true),
            param(1, "freqHz", 15.0_f32, 20000.0_f32, 220.0_f32, false),
            param(2, "ratio", 0.25_f32, 16.0_f32, 1.0_f32, false),
            param(3, "detuneHz", -50.0_f32, 50.0_f32, 0.0_f32, false),
            param(4, "fixedMode", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(5, "fixedHz", 1.0_f32, 16000.0_f32, 440.0_f32, false),
            param(6, "level", 0.0_f32, 2.0_f32, 0.8_f32, false),
            param(7, "pmIndex", 0.0_f32, 12.0_f32, 1.0_f32, false),
            param(8, "feedback", 0.0_f32, 1.0_f32, 0.0_f32, false),
        ],
    })
}

struct PluckedStringNode(crate::plucked_string::PluckedString);
impl CustomNode for PluckedStringNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let exciter = ctx.input_audio(0);
        let gate = ctx.input_control(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(exciter, gate, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct PluckedStringFactory(CustomNodeSpec);
impl CustomNodeFactory for PluckedStringFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(PluckedStringNode(
            crate::plucked_string::PluckedString::new(sr, crate::plucked_string::DEFAULTS),
        )))
    }
}

pub fn plucked_string_factory() -> PluckedStringFactory {
    PluckedStringFactory(CustomNodeSpec {
        type_id: "manifold/plucked-string".into(),
        display_name: "Plucked String".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("exciter"),
            CustomPortSpec::control("gate"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "freqHz", 20.0_f32, 8000.0_f32, 220.0_f32, false),
            param(1, "decay", 0.05_f32, 20.0_f32, 2.5_f32, false),
            param(2, "brightness", 0.0_f32, 1.0_f32, 0.72_f32, false),
            param(3, "pickPosition", 0.05_f32, 0.95_f32, 0.22_f32, false),
            param(4, "stiffness", 0.0_f32, 0.95_f32, 0.12_f32, false),
            param(5, "bowPressure", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(6, "stereoWidth", 0.0_f32, 1.0_f32, 0.35_f32, false),
            param(7, "level", 0.0_f32, 2.0_f32, 0.85_f32, false),
            param(8, "trigger", 0.0_f32, 1.0_f32, 0.0_f32, true),
        ],
    })
}

struct MsegNode(crate::mseg::Mseg);
impl CustomNode for MsegNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let tr = ctx.transport();
        if tr.valid {
            self.0.apply_host_transport(tr);
        }
        let gate = ctx.input_control(0);
        let Some(output) = ctx.output_control(0) else {
            return;
        };
        self.0.process_block(gate, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.0.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.0.target_parameter(id)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        slot == 0
            && kind == manifold_node::resource::MSEG_POINTS
            && self.0.set_custom_points(meta, data)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct MsegFactory(CustomNodeSpec);
impl CustomNodeFactory for MsegFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(MsegNode(crate::mseg::Mseg::new(
            sr,
            crate::mseg::DEFAULTS,
        ))))
    }
}

pub fn mseg_factory() -> MsegFactory {
    MsegFactory(CustomNodeSpec {
        type_id: "manifold/mseg".into(),
        display_name: "MSEG Envelope".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::control("gate")],
        outputs: vec![CustomPortSpec::control("out")],
        parameters: vec![
            param(0, "mode", 0.0_f32, 2.0_f32, 0.0_f32, true),
            param(1, "rateHz", 0.05_f32, 20.0_f32, 1.0_f32, false),
            param(2, "sync", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(3, "division", 0.0_f32, 8.0_f32, 4.0_f32, true),
            param(4, "tempo", 20.0_f32, 300.0_f32, 120.0_f32, false),
            param(5, "preset", 0.0_f32, 4.0_f32, 0.0_f32, true),
            param(6, "bipolar", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(7, "smoothMs", 0.0_f32, 50.0_f32, 1.5_f32, false),
        ],
    })
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(fm_operator_factory())?;
    registry.register_or_match(wavetable_osc_factory())?;
    registry.register_or_match(plucked_string_factory())?;
    registry.register_or_match(mseg_factory())?;
    Ok(())
}

#[cfg(feature = "module")]
manifold_node::export_node_module!(
    fm_operator_factory,
    wavetable_osc_factory,
    plucked_string_factory,
    mseg_factory
);
