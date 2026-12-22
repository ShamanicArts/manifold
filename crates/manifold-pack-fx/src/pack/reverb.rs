use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError, NodeCapabilities,
};

use super::{LIVE_STATE_CAPABILITIES, param, sibling, tail_for_seconds};

struct AllpassNode(crate::allpass::Allpass, u32);
impl CustomNode for AllpassNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let _ = frames;
        self.0.process_planar(input, output);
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
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
}

pub struct AllpassFactory(CustomNodeSpec);
impl CustomNodeFactory for AllpassFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(AllpassNode(
            crate::allpass::Allpass::new(
                sr,
                config.get_f32("maxDelayMs").unwrap_or(2000.0),
                crate::allpass::DEFAULTS,
            ),
            tail_for_seconds(sr, 4.0),
        )))
    }
}

pub fn allpass_factory() -> AllpassFactory {
    AllpassFactory(CustomNodeSpec {
        type_id: "manifold/allpass".into(),
        display_name: "Allpass".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "delayMs", 0.0_f32, 2000.0_f32, 2.0_f32, false),
            param(1, "feedback", -0.999_f32, 0.999_f32, 0.5_f32, false),
        ],
    })
}

struct CombNode(crate::comb::Comb, u32);
impl CustomNode for CombNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let _ = frames;
        self.0.process_planar(input, output);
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
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
}

pub struct CombFactory(CustomNodeSpec);
impl CustomNodeFactory for CombFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(CombNode(
            crate::comb::Comb::new(
                sr,
                config.get_f32("maxDelayMs").unwrap_or(2000.0),
                crate::comb::DEFAULTS,
            ),
            tail_for_seconds(sr, 4.0),
        )))
    }
}

pub fn comb_factory() -> CombFactory {
    CombFactory(CustomNodeSpec {
        type_id: "manifold/comb".into(),
        display_name: "Comb".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "delayMs", 0.0_f32, 2000.0_f32, 2.0_f32, false),
            param(1, "gain", -4.0_f32, 4.0_f32, 1.0_f32, false),
            param(2, "feedforward", -4.0_f32, 4.0_f32, 0.0_f32, false),
            param(3, "feedback", -0.999_f32, 0.999_f32, 0.0_f32, false),
        ],
    })
}

struct ReverbNode(crate::reverb::Reverb, u32);
impl CustomNode for ReverbNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let _ = frames;
        self.0.process_planar(input, output);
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
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&mut prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct ReverbFactory(CustomNodeSpec);
impl CustomNodeFactory for ReverbFactory {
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
        Ok(Box::new(ReverbNode(
            crate::reverb::Reverb::new(sr, crate::reverb::DEFAULTS),
            tail_for_seconds(sr, 8.0),
        )))
    }
}

pub fn reverb_factory() -> ReverbFactory {
    ReverbFactory(CustomNodeSpec {
        type_id: "manifold/reverb".into(),
        display_name: "Reverb".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "roomSize", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(1, "damping", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(2, "wet", 0.0_f32, 1.0_f32, 0.33_f32, false),
            param(3, "dry", 0.0_f32, 1.0_f32, 0.4_f32, false),
            param(4, "width", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

struct ShimmerNode(crate::shimmer::Shimmer, u32);
impl CustomNode for ShimmerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let _ = frames;
        self.0.process_planar(input, output);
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
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
}

pub struct ShimmerFactory(CustomNodeSpec);
impl CustomNodeFactory for ShimmerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            supports_atomic_parameter_commit: true,
            ..NodeCapabilities::NONE
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn presentation_spec(&self) -> Option<&'static manifold_node::DevicePresentationSpec> {
        Some(&crate::presentation::SHIMMER_PRESENTATION)
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(ShimmerNode(
            crate::shimmer::Shimmer::new(sr, crate::shimmer::DEFAULTS),
            tail_for_seconds(sr, 8.0),
        )))
    }
}

pub fn shimmer_factory() -> ShimmerFactory {
    ShimmerFactory(CustomNodeSpec {
        type_id: "manifold/shimmer".into(),
        display_name: "Shimmer".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "size", 0.0_f32, 1.0_f32, 0.6_f32, false),
            param(1, "pitchSemitones", -12.0_f32, 12.0_f32, 12.0_f32, false),
            param(2, "feedback", 0.0_f32, 0.99_f32, 0.65_f32, false),
            param(3, "mix", 0.0_f32, 1.0_f32, 0.45_f32, false),
            param(4, "modulation", 0.0_f32, 1.0_f32, 0.25_f32, false),
            param(5, "cutoffHz", 100.0_f32, 12000.0_f32, 6000.0_f32, false),
        ],
    })
}

struct DiffuserNode(crate::diffuser::Diffuser, u32);
impl CustomNode for DiffuserNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(input, output);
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
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous)
            .is_some_and(|prev| self.0.transfer_processing_state_from(&mut prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct DiffuserFactory(CustomNodeSpec);
impl CustomNodeFactory for DiffuserFactory {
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
        Ok(Box::new(DiffuserNode(
            crate::diffuser::Diffuser::new(sr, crate::diffuser::DEFAULTS),
            tail_for_seconds(sr, 2.0),
        )))
    }
}

pub fn diffuser_factory() -> DiffuserFactory {
    DiffuserFactory(CustomNodeSpec {
        type_id: "manifold/diffuser".into(),
        display_name: "Diffuser".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "size", 0.1_f32, 2.5_f32, 1.0_f32, false),
            param(1, "diffusion", 0.0_f32, 1.0_f32, 0.85_f32, false),
            param(2, "stages", 2.0_f32, 8.0_f32, 4.0_f32, true),
            param(3, "modRateHz", 0.05_f32, 5.0_f32, 0.45_f32, false),
            param(4, "modDepth", 0.0_f32, 1.0_f32, 0.35_f32, false),
            param(5, "width", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(6, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(7, "warp", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(8, "drift", 0.0_f32, 1.0_f32, 0.15_f32, false),
        ],
    })
}

struct EarlyReflectionsNode(crate::early_reflections::EarlyReflections, u32);
impl CustomNode for EarlyReflectionsNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(input, output);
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
    fn tail_samples(&self) -> Option<u32> {
        Some(self.1)
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, _meta: &[f32], data: &[f32]) -> bool {
        slot == 0 && kind == manifold_node::resource::TAP_TABLE && self.0.set_custom_taps(data)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&mut prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct EarlyReflectionsFactory(CustomNodeSpec);
impl CustomNodeFactory for EarlyReflectionsFactory {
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
        Ok(Box::new(EarlyReflectionsNode(
            crate::early_reflections::EarlyReflections::new(sr, crate::early_reflections::DEFAULTS),
            tail_for_seconds(sr, 1.0),
        )))
    }
}

pub fn early_reflections_factory() -> EarlyReflectionsFactory {
    EarlyReflectionsFactory(CustomNodeSpec {
        type_id: "manifold/early-reflections".into(),
        display_name: "Early Reflections".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "room", 0.0_f32, 6.0_f32, 3.0_f32, true),
            param(1, "size", 0.25_f32, 2.5_f32, 1.0_f32, false),
            param(2, "preDelayMs", 0.0_f32, 250.0_f32, 10.0_f32, false),
            param(3, "dampHz", 800.0_f32, 18000.0_f32, 6500.0_f32, false),
            param(4, "lowCutHz", 20.0_f32, 1000.0_f32, 90.0_f32, false),
            param(5, "width", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(6, "mix", 0.0_f32, 1.0_f32, 0.35_f32, false),
            param(7, "shape", -1.0_f32, 1.0_f32, 0.0_f32, false),
        ],
    })
}

struct FdnTankNode {
    tank: crate::fdn_tank::FdnTank,
    tail: u32,
    send_l: Vec<f32>,
    send_r: Vec<f32>,
}

impl CustomNode for FdnTankNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let insert = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let n = frames.min(self.send_l.len()).min(self.send_r.len());
        self.tank.process_planar(
            input,
            insert,
            output,
            Some([&mut self.send_l[..n], &mut self.send_r[..n]]),
        );
        if let Some([send_out_l, send_out_r]) = ctx.output_audio(1) {
            let m = n.min(send_out_l.len()).min(send_out_r.len());
            send_out_l[..m].copy_from_slice(&self.send_l[..m]);
            send_out_r[..m].copy_from_slice(&self.send_r[..m]);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.tank.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.tank.target_parameter(id)
    }
    fn reset(&mut self) {
        self.tank.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.tank.transfer_state_from(&mut prev.tank))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct FdnTankFactory(CustomNodeSpec);
impl CustomNodeFactory for FdnTankFactory {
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
        let _ = config;
        let cap = max_frames.max(256);
        Ok(Box::new(FdnTankNode {
            tank: crate::fdn_tank::FdnTank::new(sr, crate::fdn_tank::DEFAULTS),
            tail: tail_for_seconds(sr, 12.0),
            send_l: vec![0.0; cap],
            send_r: vec![0.0; cap],
        }))
    }
}

pub fn fdn_tank_factory() -> FdnTankFactory {
    FdnTankFactory(CustomNodeSpec {
        type_id: "manifold/fdn-tank".into(),
        display_name: "FDN Tank".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::audio("insert"),
        ],
        outputs: vec![CustomPortSpec::audio("out"), CustomPortSpec::audio("send")],
        parameters: vec![
            param(0, "topology", 0.0_f32, 2.0_f32, 0.0_f32, true),
            param(1, "decaySec", 0.15_f32, 60.0_f32, 2.8_f32, false),
            param(2, "size", 0.25_f32, 3.0_f32, 1.0_f32, false),
            param(3, "highDampHz", 500.0_f32, 18000.0_f32, 5500.0_f32, false),
            param(4, "highMult", 0.1_f32, 1.0_f32, 0.45_f32, false),
            param(5, "lowCrossHz", 60.0_f32, 600.0_f32, 200.0_f32, false),
            param(6, "bassMult", 0.5_f32, 2.0_f32, 1.15_f32, false),
            param(7, "modRateHz", 0.05_f32, 4.0_f32, 0.45_f32, false),
            param(8, "modDepth", 0.0_f32, 1.0_f32, 0.35_f32, false),
            param(9, "preDelayMs", 0.0_f32, 250.0_f32, 0.0_f32, false),
            param(10, "insertMix", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(11, "freeze", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(12, "mix", 0.0_f32, 1.0_f32, 0.4_f32, false),
            param(13, "warp", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(14, "tankDiffuse", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(15, "drift", 0.0_f32, 1.0_f32, 0.2_f32, false),
            param(16, "width", 0.0_f32, 2.0_f32, 1.0_f32, false),
            param(17, "ducking", 0.0_f32, 1.0_f32, 0.0_f32, false),
        ],
    })
}

struct ConvolverNode(crate::convolver::Convolver);
impl CustomNode for ConvolverNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(input, output);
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
    fn latency_samples(&self) -> usize {
        self.0.latency_samples()
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.0.tail_samples())
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if slot != 0 || kind != manifold_node::resource::STEREO_PCM {
            return false;
        }
        if meta.get(1).copied().unwrap_or(2.0).round() as u32 == 4 {
            self.0.load_true_stereo_interleaved(data)
        } else {
            self.0.load_stereo_interleaved(data)
        }
    }
}

pub struct ConvolverFactory(CustomNodeSpec);
impl CustomNodeFactory for ConvolverFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            accepts_pcm_asset: true,
            ..NodeCapabilities::NONE
        }
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(ConvolverNode(crate::convolver::Convolver::new(
            sr,
        ))))
    }
}

pub fn convolver_factory() -> ConvolverFactory {
    ConvolverFactory(CustomNodeSpec {
        type_id: "manifold/convolver".into(),
        display_name: "IR Convolver".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "preset", 0.0_f32, 4.0_f32, 1.0_f32, true),
            param(1, "highCutHz", 800.0_f32, 20_000.0_f32, 16_000.0_f32, false),
            param(2, "width", 0.0_f32, 2.0_f32, 1.0_f32, false),
            param(3, "gainDb", -24.0_f32, 12.0_f32, 0.0_f32, false),
            param(4, "mix", 0.0_f32, 1.0_f32, 0.45_f32, false),
        ],
    })
}
