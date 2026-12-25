use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError, NodeCapabilities,
};

use super::{
    LIVE_STATE_CAPABILITIES, LIVE_STATE_STEREO_CAPABILITIES, OversampleStage, param, sibling,
};

struct BitCrusherNode(crate::bitcrusher::BitCrusher);
impl CustomNode for BitCrusherNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let bus_b = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let _ = frames;
        self.0.process_planar(input, bus_b, output);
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
}

pub struct BitCrusherFactory(CustomNodeSpec);
impl CustomNodeFactory for BitCrusherFactory {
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
        Ok(Box::new(BitCrusherNode(
            crate::bitcrusher::BitCrusher::new(sr, crate::bitcrusher::DEFAULTS),
        )))
    }
}

pub fn bit_crusher_factory() -> BitCrusherFactory {
    BitCrusherFactory(CustomNodeSpec {
        type_id: "manifold/bit-crusher".into(),
        display_name: "Bit Crusher".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::audio("sidechain"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "bits", 2.0_f32, 16.0_f32, 8.0_f32, false),
            param(1, "rateReduction", 1.0_f32, 64.0_f32, 4.0_f32, false),
            param(2, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(3, "output", 0.0_f32, 2.0_f32, 0.8_f32, false),
            param(4, "logic", 0.0_f32, 2.0_f32, 0.0_f32, true),
        ],
    })
}

struct DistortionNode {
    inner: crate::distortion::Distortion,
    inner_r: crate::distortion::Distortion,
    oversample: OversampleStage,
    stereo_mask: u32,
    stereo_split_active: bool,
}
impl CustomNode for DistortionNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some([in_l, in_r]) = ctx.input_audio(0) else {
            return;
        };
        let Some([out_l, out_r]) = ctx.output_audio(0) else {
            return;
        };
        let (in_l, in_r) = (&in_l[..frames], &in_r[..frames]);
        if (!self.stereo_split_active && self.inner.skip([in_l, in_r]))
            || (self.stereo_split_active
                && self.inner.skip([in_l, in_r])
                && self.inner_r.skip([in_l, in_r]))
        {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.inner.reset();
            self.inner_r.reset();
            self.oversample.reset();
            self.stereo_split_active = self.stereo_mask != 0;
            return;
        }
        let stereo_split = self.stereo_split_active;
        match &mut self.oversample {
            OversampleStage::Off => {
                if !stereo_split {
                    for i in 0..frames {
                        let [l, r] = self.inner.process_sample([in_l[i], in_r[i]]);
                        out_l[i] = l;
                        out_r[i] = r;
                    }
                } else {
                    for i in 0..frames {
                        let [l, _] = self.inner.process_sample([in_l[i], 0.0]);
                        let [_, r] = self.inner_r.process_sample([0.0, in_r[i]]);
                        out_l[i] = l;
                        out_r[i] = r;
                    }
                }
            }
            OversampleStage::X2(os) => {
                os.process_block([in_l, in_r], [out_l, out_r], |l, r| {
                    if !stereo_split {
                        let [ol, or] = self.inner.process_sample([l, r]);
                        (ol, or)
                    } else {
                        let [ol, _] = self.inner.process_sample([l, 0.0]);
                        let [_, or] = self.inner_r.process_sample([0.0, r]);
                        (ol, or)
                    }
                });
            }
            OversampleStage::X4(os) => {
                os.process_block([in_l, in_r], [out_l, out_r], |l, r| {
                    if !stereo_split {
                        let [ol, or] = self.inner.process_sample([l, r]);
                        (ol, or)
                    } else {
                        let [ol, _] = self.inner.process_sample([l, 0.0]);
                        let [_, or] = self.inner_r.process_sample([0.0, r]);
                        (ol, or)
                    }
                });
            }
            OversampleStage::X8(os) => {
                os.process_block([in_l, in_r], [out_l, out_r], |l, r| {
                    if !stereo_split {
                        let [ol, or] = self.inner.process_sample([l, r]);
                        (ol, or)
                    } else {
                        let [ol, _] = self.inner.process_sample([l, 0.0]);
                        let [_, or] = self.inner_r.process_sample([0.0, r]);
                        (ol, or)
                    }
                });
            }
        }
        self.inner.settle([in_l, in_r]);
        if stereo_split {
            self.inner_r.settle([in_l, in_r]);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let ok = self.inner.set_parameter(id, value);
        if ok {
            let _ = self.inner_r.set_parameter(id, value);
            if id < 32 {
                self.stereo_mask &= !(1u32 << id);
            }
        }
        ok
    }
    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        if !left.is_finite() || !right.is_finite() {
            return false;
        }
        if (left - right).abs() <= 1e-6 {
            return self.set_parameter(id, left);
        }
        if !self.stereo_split_active {
            self.inner_r.transfer_processing_state_from(&self.inner);
            self.stereo_split_active = true;
        }
        let ok = self.inner.set_parameter(id, left);
        if ok {
            let _ = self.inner_r.set_parameter(id, right);
            if id < 32 {
                self.stereo_mask |= 1u32 << id;
            }
        }
        ok
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
    fn latency_samples(&self) -> usize {
        self.oversample.latency_samples()
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.inner_r.reset();
        self.oversample.reset();
        self.stereo_split_active = self.stereo_mask != 0;
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = sibling::<Self>(previous) else {
            return false;
        };
        if !self.oversample.transfer_state_from(&prev.oversample) {
            return false;
        }
        self.inner.transfer_processing_state_from(&prev.inner);
        self.inner_r.transfer_processing_state_from(&prev.inner_r);
        self.stereo_mask = prev.stereo_mask;
        self.stereo_split_active = prev.stereo_split_active;
        true
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct DistortionFactory(CustomNodeSpec);
impl CustomNodeFactory for DistortionFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        LIVE_STATE_STEREO_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = max_frames;
        let oversample = OversampleStage::from_config_default_x2(config);
        let eff_sr = sr * oversample.rate_multiplier();
        Ok(Box::new(DistortionNode {
            inner: crate::distortion::Distortion::new(eff_sr, 4.0, 0.7, 0.8),
            inner_r: crate::distortion::Distortion::new(eff_sr, 4.0, 0.7, 0.8),
            oversample,
            stereo_mask: 0,
            stereo_split_active: false,
        }))
    }
}

pub fn distortion_factory() -> DistortionFactory {
    DistortionFactory(CustomNodeSpec {
        type_id: "manifold/distortion".into(),
        display_name: "Distortion".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "drive", 1.0_f32, 30.0_f32, 4.0_f32, false),
            param(1, "wetMix", 0.0_f32, 1.0_f32, 0.7_f32, false),
            param(2, "output", 0.0_f32, 2.0_f32, 0.8_f32, false),
        ],
    })
}

struct WaveShaperNode {
    inner: crate::waveshaper::WaveShaper,
    oversample: OversampleStage,
}
impl CustomNode for WaveShaperNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        if matches!(self.oversample, OversampleStage::Off) {
            self.inner.process_planar(input, output);
            return;
        }
        if self.inner.skip(input) {
            let [out_l, out_r] = output;
            out_l.fill(0.0);
            out_r.fill(0.0);
            self.inner.reset();
            self.oversample.reset();
            return;
        }
        match &mut self.oversample {
            OversampleStage::Off => {}
            OversampleStage::X2(os) => {
                os.process_block(input, output, |l, r| {
                    let [ol, or] = self.inner.process_sample([l, r]);
                    (ol, or)
                });
            }
            OversampleStage::X4(os) => {
                os.process_block(input, output, |l, r| {
                    let [ol, or] = self.inner.process_sample([l, r]);
                    (ol, or)
                });
            }
            OversampleStage::X8(os) => {
                os.process_block(input, output, |l, r| {
                    let [ol, or] = self.inner.process_sample([l, r]);
                    (ol, or)
                });
            }
        }
        self.inner.settle(input);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.inner.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
    fn latency_samples(&self) -> usize {
        self.oversample.latency_samples()
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.oversample.reset();
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = sibling::<Self>(previous) else {
            return false;
        };
        if !self.oversample.is_compatible(&prev.oversample)
            || !self.inner.transfer_processing_state_from(&prev.inner)
        {
            return false;
        }
        self.oversample.transfer_state_from(&prev.oversample)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct WaveShaperFactory(CustomNodeSpec);
impl CustomNodeFactory for WaveShaperFactory {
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
        let _ = max_frames;
        let oversample = OversampleStage::from_config_default_x2(config);
        let eff_sr = sr * oversample.rate_multiplier();
        Ok(Box::new(WaveShaperNode {
            inner: crate::waveshaper::WaveShaper::new(eff_sr, crate::waveshaper::DEFAULTS),
            oversample,
        }))
    }
}

pub fn wave_shaper_factory() -> WaveShaperFactory {
    WaveShaperFactory(CustomNodeSpec {
        type_id: "manifold/wave-shaper".into(),
        display_name: "Wave Shaper".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "curve", 0.0_f32, 6.0_f32, 0.0_f32, true),
            param(1, "driveDb", 0.0_f32, 40.0_f32, 12.0_f32, false),
            param(2, "outputDb", -20.0_f32, 20.0_f32, 0.0_f32, false),
            param(3, "preFilterHz", 0.0_f32, 20000.0_f32, 0.0_f32, false),
            param(4, "postFilterHz", 0.0_f32, 20000.0_f32, 0.0_f32, false),
            param(5, "bias", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(6, "wetMix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

struct WavefolderNode {
    inner: crate::wavefolder::Wavefolder,
    oversample: OversampleStage,
}

impl CustomNode for WavefolderNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        if matches!(self.oversample, OversampleStage::Off) {
            if self.inner.is_bypassed() {
                let n = output[0]
                    .len()
                    .min(output[1].len())
                    .min(input[0].len())
                    .min(input[1].len());
                output[0][..n].copy_from_slice(&input[0][..n]);
                output[1][..n].copy_from_slice(&input[1][..n]);
                self.inner.snap_idle();
                return;
            }
            if self.inner.is_state_silent() {
                let n = output[0]
                    .len()
                    .min(output[1].len())
                    .min(input[0].len())
                    .min(input[1].len());
                let mut peak = 0.0f32;
                for (&l, &r) in input[0][..n].iter().zip(&input[1][..n]) {
                    let a = l.abs().max(r.abs());
                    if a > peak {
                        peak = a;
                    }
                }
                if peak <= 1e-7 {
                    output[0][..n].fill(0.0);
                    output[1][..n].fill(0.0);
                    self.inner.snap_idle();
                    return;
                }
            }
            self.inner.process_planar(input, output);
            return;
        }
        match &mut self.oversample {
            OversampleStage::Off => unreachable!(),
            OversampleStage::X2(os) => {
                os.process_block(input, output, |l, r| self.inner.process_frame(l, r));
            }
            OversampleStage::X4(os) => {
                os.process_block(input, output, |l, r| self.inner.process_frame(l, r));
            }
            OversampleStage::X8(os) => {
                os.process_block(input, output, |l, r| self.inner.process_frame(l, r));
            }
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.inner.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
    fn latency_samples(&self) -> usize {
        self.oversample.latency_samples()
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.oversample.reset();
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = sibling::<Self>(previous) else {
            return false;
        };
        if !self.oversample.is_compatible(&prev.oversample)
            || !self.inner.transfer_state_from(&prev.inner)
        {
            return false;
        }
        self.oversample.transfer_state_from(&prev.oversample)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct WavefolderFactory(CustomNodeSpec);
impl CustomNodeFactory for WavefolderFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            supports_atomic_parameter_commit: true,
            ..LIVE_STATE_CAPABILITIES
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn presentation_spec(&self) -> Option<&'static manifold_node::DevicePresentationSpec> {
        Some(&crate::presentation::WAVEFOLDER_PRESENTATION)
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = max_frames;
        let oversample = OversampleStage::from_config_default_x2(config);
        let eff_sr = sr * oversample.rate_multiplier();
        Ok(Box::new(WavefolderNode {
            inner: crate::wavefolder::Wavefolder::new(eff_sr, crate::wavefolder::DEFAULTS),
            oversample,
        }))
    }
}

pub fn wavefolder_factory() -> WavefolderFactory {
    WavefolderFactory(CustomNodeSpec {
        type_id: "manifold/wavefolder".into(),
        display_name: "Wavefolder".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "topology", 0.0_f32, 3.0_f32, 0.0_f32, true),
            param(1, "folds", 1.0_f32, 8.0_f32, 2.5_f32, false),
            param(2, "symmetry", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(3, "dampHz", 1000.0_f32, 20000.0_f32, 14000.0_f32, false),
            param(4, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

#[cfg(test)]
mod distortion_stereo_tests {
    use super::*;
    use manifold_node::{MAX_CUSTOM_PORTS, SignalKind};

    #[test]
    fn distortion_stereo_split_and_reconverge_stays_continuous() {
        let factory = distortion_factory();
        let config = CustomNodeConfig::new().with("oversample", 1.0);
        let mut node = factory.prepare(&config, 48_000.0, 256).unwrap();
        let tone: Vec<f32> = (0..128)
            .map(|i| 0.35 * (std::f32::consts::TAU * 220.0 * i as f32 / 48_000.0).sin())
            .collect();
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];

        let run = |node: &mut dyn CustomNode, out_l: &mut [f32], out_r: &mut [f32]| {
            let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
            let mut extra = Vec::new();
            let mut ctx = CustomProcessCtx::new(
                128,
                48_000.0,
                128,
                1,
                in_sigs,
                [&tone[..]; MAX_CUSTOM_PORTS],
                [&tone[..]; MAX_CUSTOM_PORTS],
                1,
                out_sigs,
                out_l,
                out_r,
                &mut extra,
            );
            node.process(&mut ctx);
        };

        for _ in 0..8 {
            run(node.as_mut(), &mut out_l, &mut out_r);
        }
        assert!(node.set_parameter_stereo(0, 4.0, 6.0));
        for _ in 0..8 {
            run(node.as_mut(), &mut out_l, &mut out_r);
        }
        assert!(node.set_parameter_stereo(0, 4.0, 4.0));
        let mut prev_r = out_r[127];
        let mut max_step = 0.0_f32;
        for _ in 0..4 {
            run(node.as_mut(), &mut out_l, &mut out_r);
            for &s in &out_r {
                max_step = max_step.max((s - prev_r).abs());
                prev_r = s;
            }
        }
        assert!(
            max_step < 0.25,
            "Distortion clicked on stereo reconverge: max_step={max_step}"
        );
    }
}
