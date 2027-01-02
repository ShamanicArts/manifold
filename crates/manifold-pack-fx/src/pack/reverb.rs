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
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.0.trigger_clear_tail();
            true
        } else {
            false
        }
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
        self.0.set_quality_tier(ctx.quality_tier());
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
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.0.trigger_clear_tail();
            true
        } else {
            false
        }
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
            param(5, "freeze", 0.0_f32, 1.0_f32, 0.0_f32, true),
        ],
    })
}

struct ShimmerNode {
    inner: crate::shimmer::Shimmer,
    inner_r: crate::shimmer::Shimmer,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    tail: u32,
    stereo_mask: u32,
    stereo_split_active: bool,
    reconverge_rem: usize,
    split_processed: bool,
}
impl CustomNode for ShimmerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let tier = ctx.quality_tier();
        self.inner.set_quality_tier(tier);
        if self.stereo_split_active {
            self.inner_r.set_quality_tier(tier);
        }
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        if !self.stereo_split_active {
            self.inner.process_planar(input, output);
            return;
        }
        self.split_processed = true;
        let frames = output[0]
            .len()
            .min(output[1].len())
            .min(input[0].len())
            .min(input[1].len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let cap = self.scratch_l.len().min(self.scratch_r.len());
        let mut off = 0;
        while off < frames {
            let n = (frames - off).min(cap);
            let sub_in = [&in_l[off..off + n], &in_r[off..off + n]];
            if !self.stereo_split_active {
                self.inner
                    .process_planar(sub_in, [&mut out_l[off..off + n], &mut out_r[off..off + n]]);
            } else {
                self.inner
                    .process_planar(sub_in, [&mut out_l[off..off + n], &mut self.scratch_r[..n]]);
                self.inner_r
                    .process_planar(sub_in, [&mut self.scratch_l[..n], &mut out_r[off..off + n]]);
                if self.reconverge_rem > 0 {
                    let xfade = n.min(self.reconverge_rem);
                    if super::blend_stereo_reconverge(
                        &mut out_r[off..off + xfade],
                        &self.scratch_r[..xfade],
                        &mut self.reconverge_rem,
                    ) {
                        if xfade < n {
                            out_r[off + xfade..off + n].copy_from_slice(&self.scratch_r[xfade..n]);
                        }
                        self.stereo_split_active = false;
                        self.split_processed = false;
                    }
                }
            }
            off += n;
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let ok = self.inner.set_parameter(id, value);
        if ok {
            let _ = self.inner_r.set_parameter(id, value);
            if id < 32 {
                self.stereo_mask &= !(1u32 << id);
            }
            if self.stereo_mask == 0 && self.stereo_split_active {
                if !self.split_processed {
                    self.stereo_split_active = false;
                    self.reconverge_rem = 0;
                } else if self.reconverge_rem == 0 {
                    self.reconverge_rem = super::STEREO_RECONVERGE_SAMPLES;
                }
            }
        }
        ok
    }
    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        if !left.is_finite() || !right.is_finite() {
            return false;
        }
        if left.to_bits() == right.to_bits() || (left - right).abs() <= 1e-6 {
            return self.set_parameter(id, left);
        }
        if !self.stereo_split_active {
            self.inner_r.transfer_state_from(&self.inner);
        }
        let ok = self.inner.set_parameter(id, left);
        if ok {
            let _ = self.inner_r.set_parameter(id, right);
            self.stereo_split_active = true;
            self.reconverge_rem = 0;
            if id < 32 {
                self.stereo_mask |= 1u32 << id;
            }
        }
        ok
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.inner_r.reset();
        self.reconverge_rem = 0;
        self.split_processed = false;
        self.stereo_split_active = self.stereo_mask != 0;
    }
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.inner.trigger_clear_tail();
            self.inner_r.trigger_clear_tail();
            true
        } else {
            false
        }
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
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
            supports_stereo_params: true,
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
        let _ = config;
        let cap = max_frames.max(1);
        Ok(Box::new(ShimmerNode {
            inner: crate::shimmer::Shimmer::new(sr, crate::shimmer::DEFAULTS),
            inner_r: crate::shimmer::Shimmer::new(sr, crate::shimmer::DEFAULTS),
            scratch_l: vec![0.0; cap],
            scratch_r: vec![0.0; cap],
            tail: tail_for_seconds(sr, 8.0),
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        }))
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
            param(6, "freeze", 0.0_f32, 1.0_f32, 0.0_f32, true),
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
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.0.trigger_clear_tail();
            true
        } else {
            false
        }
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
        self.tank.set_quality_tier(ctx.quality_tier());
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
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        if opcode == crate::tail::CMD_CLEAR_TAIL {
            self.tank.trigger_clear_tail();
            true
        } else {
            false
        }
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
    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.0.active_ir_frames() as f32),
            _ => None,
        }
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if slot != 0 || kind != manifold_node::resource::STEREO_PCM {
            return false;
        }
        let allow_crop = meta
            .get(2)
            .copied()
            .is_some_and(|flag| flag.is_finite() && flag >= 0.5);
        if meta.get(1).copied().unwrap_or(2.0).round() as u32 == 4 {
            self.0
                .load_true_stereo_interleaved_with_crop(data, allow_crop)
        } else {
            self.0.load_stereo_interleaved_with_crop(data, allow_crop)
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

#[cfg(test)]
mod shimmer_stereo_tests {
    use super::*;
    use manifold_node::{MAX_CUSTOM_PORTS, SignalKind};

    fn run_block(
        node: &mut dyn CustomNode,
        in_l: &[f32],
        in_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let frames = in_l.len();
        let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let mut extra = Vec::new();
        let mut ctx = CustomProcessCtx::new(
            frames,
            48_000.0,
            frames,
            1,
            in_sigs,
            [in_l; MAX_CUSTOM_PORTS],
            [in_r; MAX_CUSTOM_PORTS],
            1,
            out_sigs,
            out_l,
            out_r,
            &mut extra,
        );
        node.process(&mut ctx);
    }

    #[test]
    fn shimmer_stereo_params_preserve_first_split_tail_and_diverge_cleanly() {
        let factory = shimmer_factory();
        let caps = factory.capabilities();
        assert!(caps.supports_stereo_params);
        assert!(caps.supports_atomic_parameter_commit);

        let mut node = factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
            .unwrap();
        assert!(node.set_parameter(3, 1.0)); // full wet

        let tone: Vec<f32> = (0..128)
            .map(|i| 0.35 * (std::f32::consts::TAU * 330.0 * i as f32 / 48_000.0).sin())
            .collect();
        let zero = [0.0_f32; 128];
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];

        // Warm tank & pitch rings with tone, then let tail ring into silence
        for _ in 0..40 {
            run_block(node.as_mut(), &tone, &tone, &mut out_l, &mut out_r);
        }
        let prev_r_tail = out_r[127];
        assert!(
            out_r.iter().fold(0.0_f32, |m, &v| m.max(v.abs())) > 0.05,
            "Shimmer must have live tail before first stereo split"
        );

        // First stereo split: pitchSemitones L=+12, R=-12 (must NOT drop R tail to zero!)
        assert!(node.set_parameter_stereo(1, 12.0, -12.0));
        run_block(node.as_mut(), &zero, &zero, &mut out_l, &mut out_r);
        let r_peak_after = out_r.iter().fold(0.0_f32, |m, &v| m.max(v.abs()));
        assert!(
            r_peak_after > 0.05 && (out_r[0] - prev_r_tail).abs() < 0.25,
            "Shimmer dropped or clicked R tail on first stereo split: prev={prev_r_tail}, r0={}, peak={r_peak_after}",
            out_r[0]
        );

        // Continue feeding tone with divergent cutoff/mix so L and R diverge clearly
        assert!(node.set_parameter_stereo(3, 1.0, 0.2));
        for _ in 0..32 {
            run_block(node.as_mut(), &tone, &tone, &mut out_l, &mut out_r);
        }
        let mut diff = 0.0_f32;
        for i in 0..128 {
            diff = diff.max((out_l[i] - out_r[i]).abs());
        }
        assert!(
            diff > 0.05,
            "Shimmer stereo split did not diverge L vs R: diff={diff}"
        );

        // Reconverge mix & pitch cleanly with no non-finite samples or clicks
        assert!(node.set_parameter_stereo(1, 12.0, 12.0));
        assert!(node.set_parameter_stereo(3, 0.5, 0.5));
        let mut prev_r = out_r[127];
        let mut max_step = 0.0_f32;
        for _ in 0..8 {
            run_block(node.as_mut(), &tone, &tone, &mut out_l, &mut out_r);
            for &s in out_l.iter().chain(out_r.iter()) {
                assert!(s.is_finite());
            }
            for &s in &out_r {
                max_step = max_step.max((s - prev_r).abs());
                prev_r = s;
            }
        }
        assert!(
            max_step < 0.35,
            "Shimmer clicked on stereo reconverge: max_step={max_step}"
        );
    }

    #[test]
    fn convolver_resource_rejects_oversized_ir_unless_crop_flag_set() {
        let factory = convolver_factory();
        let mut node = factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, 256)
            .unwrap();
        let valid = vec![0.0_f32; 64 * 2];
        assert!(node.receive_resource(
            0,
            manifold_node::resource::STEREO_PCM,
            &[48_000.0, 2.0],
            &valid,
        ));
        assert_eq!(node.meter(0), Some(64.0));

        let mut oversized = vec![0.0_f32; (crate::convolver::MAX_IR_FRAMES + 1) * 2];
        oversized[crate::convolver::MAX_IR_FRAMES * 2] = 1.0;
        assert!(!node.receive_resource(
            0,
            manifold_node::resource::STEREO_PCM,
            &[48_000.0, 2.0],
            &oversized,
        ));
        assert_eq!(node.meter(0), Some(64.0));

        assert!(node.receive_resource(
            0,
            manifold_node::resource::STEREO_PCM,
            &[48_000.0, 2.0, 1.0],
            &oversized,
        ));
        assert_eq!(node.meter(0), Some(crate::convolver::MAX_IR_FRAMES as f32));
    }

    #[test]
    fn pc059a_shimmer_clears_stereo_split_active_on_mono_return() {
        let sr = 48_000.0;
        let tone: Vec<f32> = (0..128)
            .map(|i| 0.35 * (std::f32::consts::TAU * 330.0 * i as f32 / sr).sin())
            .collect();
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];

        let mut shimmer = ShimmerNode {
            inner: crate::shimmer::Shimmer::new(sr, crate::shimmer::DEFAULTS),
            inner_r: crate::shimmer::Shimmer::new(sr, crate::shimmer::DEFAULTS),
            scratch_l: vec![0.0; 128],
            scratch_r: vec![0.0; 128],
            tail: tail_for_seconds(sr, 8.0),
            stereo_mask: 0,
            stereo_split_active: false,
            reconverge_rem: 0,
            split_processed: false,
        };
        assert!(shimmer.set_parameter_stereo(3, 1.0, 0.1));
        for _ in 0..8 {
            run_block(&mut shimmer, &tone, &tone, &mut out_l, &mut out_r);
        }
        assert!(shimmer.stereo_split_active);
        assert!(shimmer.set_parameter(3, 0.5));
        run_block(&mut shimmer, &tone, &tone, &mut out_l, &mut out_r);
        assert_eq!(shimmer.stereo_mask, 0);
        assert!(
            !shimmer.stereo_split_active,
            "PC-059a: ShimmerNode leaked stereo_split_active"
        );
    }

    fn run_block_with_tier(
        node: &mut dyn CustomNode,
        input: [&[f32]; 2],
        output: [&mut [f32]; 2],
        tier: u8,
        output_count: usize,
        extra: &mut [Vec<f32>],
    ) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len();
        let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let mut ctx = CustomProcessCtx::new(
            frames,
            48_000.0,
            frames,
            1,
            in_sigs,
            [in_l; MAX_CUSTOM_PORTS],
            [in_r; MAX_CUSTOM_PORTS],
            output_count,
            out_sigs,
            out_l,
            out_r,
            extra,
        )
        .with_quality_tier(tier);
        node.process(&mut ctx);
    }

    #[test]
    fn pc064_reverb_fdn_and_shimmer_eco_tier_preserves_tails_zero_clicks_and_constant_latency() {
        let sr = 48_000.0;
        let frames = 128usize;
        let tone: Vec<f32> = (0..frames)
            .map(|i| 0.35 * (std::f32::consts::TAU * 293.66 * i as f32 / sr).sin())
            .collect();
        let zero = [0.0_f32; 128];

        struct Case {
            label: &'static str,
            studio: Box<dyn CustomNode>,
            live: Box<dyn CustomNode>,
            out_ports: usize,
        }

        let mut rev_a = reverb_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        let mut rev_b = reverb_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        for n in [&mut rev_a, &mut rev_b] {
            assert!(n.set_parameter(0, 0.85)); // roomSize
            assert!(n.set_parameter(2, 1.0)); // full wet
            assert!(n.set_parameter(3, 0.0)); // 0 dry
        }

        let mut fdn_a = fdn_tank_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        let mut fdn_b = fdn_tank_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        for n in [&mut fdn_a, &mut fdn_b] {
            assert!(n.set_parameter(1, 4.0)); // decaySec
            assert!(n.set_parameter(12, 1.0)); // full wet
            assert!(n.set_parameter(14, 0.85)); // tankDiffuse active
        }

        let mut shim_a = shimmer_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        let mut shim_b = shimmer_factory()
            .prepare(&CustomNodeConfig::default(), sr, frames)
            .unwrap();
        for n in [&mut shim_a, &mut shim_b] {
            assert!(n.set_parameter(2, 0.78)); // feedback
            assert!(n.set_parameter(3, 1.0)); // full wet
        }

        let cases = [
            Case {
                label: "reverb",
                studio: rev_a,
                live: rev_b,
                out_ports: 1,
            },
            Case {
                label: "fdn-tank",
                studio: fdn_a,
                live: fdn_b,
                out_ports: 2,
            },
            Case {
                label: "shimmer",
                studio: shim_a,
                live: shim_b,
                out_ports: 1,
            },
        ];

        for Case {
            label,
            mut studio,
            mut live,
            out_ports,
        } in cases
        {
            let mut extra_a = vec![vec![0.0_f32; frames * 2]; out_ports.saturating_sub(1)];
            let mut extra_b = vec![vec![0.0_f32; frames * 2]; out_ports.saturating_sub(1)];
            let (mut al, mut ar) = ([0.0_f32; 128], [0.0_f32; 128]);
            let (mut bl, mut br) = ([0.0_f32; 128], [0.0_f32; 128]);

            // 1. Studio (0) and Live (1) must be bit-identical and keep latency constant (0).
            assert_eq!(studio.latency_samples(), 0);
            for blk in 0..24 {
                let sig = if blk < 12 { &tone[..] } else { &zero[..] };
                run_block_with_tier(
                    studio.as_mut(),
                    [sig, sig],
                    [&mut al, &mut ar],
                    0,
                    out_ports,
                    &mut extra_a,
                );
                run_block_with_tier(
                    live.as_mut(),
                    [sig, sig],
                    [&mut bl, &mut br],
                    1,
                    out_ports,
                    &mut extra_b,
                );
                assert_eq!(
                    al, bl,
                    "{label}: Live diverged from Studio L at block {blk}"
                );
                assert_eq!(
                    ar, br,
                    "{label}: Live diverged from Studio R at block {blk}"
                );
            }

            // 2. Mid-tail switch Studio -> Eco -> Studio: tail energy survives, zero NaNs,
            //    zero clicks across tier switches, and latency stays constant.
            let pre_tail_rms = (al.iter().map(|v| v * v).sum::<f32>() / frames as f32).sqrt();
            assert!(
                pre_tail_rms > 0.02,
                "{label}: expected live tail before Eco switch, got rms={pre_tail_rms}"
            );
            let mut prev_l = al[frames - 1];
            let mut prev_r = ar[frames - 1];
            let mut max_switch_step = 0.0_f32;
            for blk in 0..32 {
                // Switch Studio -> Eco at blk 0, back Eco -> Studio at blk 16, mid-tail AND
                // also excite with a continuous burst at blk 8..12 & 20..24 to stress diffuser xfade.
                let tier = if blk < 16 { 2 } else { 0 };
                let sig = if (8..12).contains(&blk) || (20..24).contains(&blk) {
                    &tone[..]
                } else {
                    &zero[..]
                };
                run_block_with_tier(
                    studio.as_mut(),
                    [sig, sig],
                    [&mut al, &mut ar],
                    tier,
                    out_ports,
                    &mut extra_a,
                );
                assert_eq!(
                    studio.latency_samples(),
                    0,
                    "{label}: latency jumped at tier {tier}"
                );
                for i in 0..frames {
                    assert!(al[i].is_finite() && ar[i].is_finite());
                    if blk == 0 || blk == 16 || blk == 1 || blk == 17 {
                        max_switch_step = max_switch_step
                            .max((al[i] - prev_l).abs())
                            .max((ar[i] - prev_r).abs());
                    }
                    prev_l = al[i];
                    prev_r = ar[i];
                }
                if blk == 0 {
                    let eco_rms = (al.iter().map(|v| v * v).sum::<f32>() / frames as f32).sqrt();
                    assert!(
                        eco_rms > pre_tail_rms * 0.4,
                        "{label}: Eco switch dropped reverb tail (before={pre_tail_rms}, after={eco_rms})"
                    );
                }
            }
            assert!(
                max_switch_step < 0.35,
                "{label}: click on Studio<->Eco mid-tail switch (max_step={max_switch_step})"
            );
        }
    }
}
