use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, GraphError, NodeCapabilities,
};

use super::{LIVE_STATE_CAPABILITIES, param, sibling};

struct CompressorNode(crate::compressor::Compressor);
impl CustomNode for CompressorNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let sidechain = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let _ = frames;
        self.0
            .process_planar_with_sidechain(input, sidechain, output);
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
    fn meter(&self, band: usize) -> Option<f32> {
        (band == 0).then(|| self.0.gain_reduction_db())
    }
}

pub struct CompressorFactory(CustomNodeSpec);
impl CustomNodeFactory for CompressorFactory {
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
        Ok(Box::new(CompressorNode(
            crate::compressor::Compressor::new(sr, crate::compressor::defaults()),
        )))
    }
}

pub fn compressor_factory() -> CompressorFactory {
    CompressorFactory(CustomNodeSpec {
        type_id: "manifold/compressor".into(),
        display_name: "Compressor".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::audio("sidechain"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "thresholdDb", -60.0_f32, 0.0_f32, -12.0_f32, false),
            param(1, "ratio", 1.0_f32, 100.0_f32, 4.0_f32, false),
            param(2, "attackMs", 0.01_f32, 500.0_f32, 10.0_f32, false),
            param(3, "releaseMs", 1.0_f32, 5000.0_f32, 100.0_f32, false),
            param(5, "makeupDb", 0.0_f32, 40.0_f32, 0.0_f32, false),
            param(10, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(11, "sidechain", 0.0_f32, 1.0_f32, 0.0_f32, true),
        ],
    })
}

struct LimiterNode(crate::limiter::Limiter);
impl CustomNode for LimiterNode {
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
    fn latency_samples(&self) -> usize {
        self.0.latency_samples()
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn meter(&self, band: usize) -> Option<f32> {
        (band == 0).then(|| self.0.gain_reduction_db())
    }
}

pub struct LimiterFactory(CustomNodeSpec);
impl CustomNodeFactory for LimiterFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = max_frames;
        // Default to studio true-peak lookahead protection (2 ms + 4x ITU-R BS.1770 ISP detector)
        // so inter-sample peaks never leak past ceiling; zero-latency tracking can explicitly set
        // `{ lookaheadMs: 0, truePeak: 0 }`.
        let lookahead_ms = config.get_f32("lookaheadMs").unwrap_or(2.0);
        let true_peak = config.get_f32("truePeak").unwrap_or(1.0) >= 0.5;
        Ok(Box::new(LimiterNode(
            crate::limiter::Limiter::with_options(
                sr,
                crate::limiter::defaults(),
                lookahead_ms,
                true_peak,
            ),
        )))
    }
}

pub fn limiter_factory() -> LimiterFactory {
    LimiterFactory(CustomNodeSpec {
        type_id: "manifold/limiter".into(),
        display_name: "Limiter".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "thresholdDb", -24.0_f32, 0.0_f32, -1.0_f32, false),
            param(1, "releaseMs", 1.0_f32, 500.0_f32, 60.0_f32, false),
            param(2, "makeupDb", 0.0_f32, 18.0_f32, 0.0_f32, false),
            param(3, "softClip", 0.0_f32, 1.0_f32, 0.2_f32, false),
            param(4, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

struct MidSideNode(crate::mid_side::MidSide);
impl CustomNode for MidSideNode {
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
}

pub struct MidSideFactory(CustomNodeSpec);
impl CustomNodeFactory for MidSideFactory {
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
        // Catalog constructor args `mode` (a) and `width` (b) arrive as named config.
        let mode = config
            .get_f32("mode")
            .unwrap_or(0.0)
            .round()
            .clamp(0.0, 1.0) as u32;
        let width = config.get_f32("width").unwrap_or(1.0);
        Ok(Box::new(MidSideNode(crate::mid_side::MidSide::new(
            sr, mode, width,
        ))))
    }
}

pub fn mid_side_factory() -> MidSideFactory {
    MidSideFactory(CustomNodeSpec {
        type_id: "manifold/mid-side".into(),
        display_name: "Mid/Side".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "mode", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(1, "width", 0.0_f32, 2.0_f32, 1.0_f32, false),
        ],
    })
}

struct StereoWidenerNode(crate::stereo_widener::StereoWidener);
impl CustomNode for StereoWidenerNode {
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
    fn meter(&self, band: usize) -> Option<f32> {
        (band == 0).then(|| self.0.correlation())
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = sibling::<Self>(previous) else {
            return false;
        };
        self.0.transfer_processing_state_from(&prev.0)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct StereoWidenerFactory(CustomNodeSpec);
impl CustomNodeFactory for StereoWidenerFactory {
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
        Ok(Box::new(StereoWidenerNode(
            crate::stereo_widener::StereoWidener::new(sr, crate::stereo_widener::DEFAULTS),
        )))
    }
}

pub fn stereo_widener_factory() -> StereoWidenerFactory {
    StereoWidenerFactory(CustomNodeSpec {
        type_id: "manifold/stereo-widener".into(),
        display_name: "Stereo Widener".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "width", 0.0_f32, 2.0_f32, 1.0_f32, false),
            param(1, "monoLowCutoff", 20.0_f32, 500.0_f32, 120.0_f32, false),
            param(2, "monoLow", 0.0_f32, 1.0_f32, 1.0_f32, true),
        ],
    })
}

struct TransientShaperNode(crate::transient_shaper::TransientShaper);
impl CustomNode for TransientShaperNode {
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
    fn meter(&self, band: usize) -> Option<f32> {
        (band == 0).then(|| self.0.meter())
    }
}

pub struct TransientShaperFactory(CustomNodeSpec);
impl CustomNodeFactory for TransientShaperFactory {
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
        Ok(Box::new(TransientShaperNode(
            crate::transient_shaper::TransientShaper::new(sr, crate::transient_shaper::DEFAULTS),
        )))
    }
}

pub fn transient_shaper_factory() -> TransientShaperFactory {
    TransientShaperFactory(CustomNodeSpec {
        type_id: "manifold/transient-shaper".into(),
        display_name: "Transient Shaper".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "attack", -1.0_f32, 1.0_f32, 0.5_f32, false),
            param(1, "sustain", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(2, "sensitivity", 0.1_f32, 4.0_f32, 1.0_f32, false),
            param(3, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

struct NoiseGateNode(crate::noise_gate::NoiseGate);
impl CustomNode for NoiseGateNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let sidechain = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(input, sidechain, output);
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
    fn meter(&self, band: usize) -> Option<f32> {
        (band == 0).then(|| self.0.gain_reduction_db())
    }
}

pub struct NoiseGateFactory(CustomNodeSpec);
impl CustomNodeFactory for NoiseGateFactory {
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
        Ok(Box::new(NoiseGateNode(crate::noise_gate::NoiseGate::new(
            sr,
        ))))
    }
}

pub fn noise_gate_factory() -> NoiseGateFactory {
    NoiseGateFactory(CustomNodeSpec {
        type_id: "manifold/noise-gate".into(),
        display_name: "Noise Gate".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::audio("sidechain"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "thresholdDb", -80.0_f32, 0.0_f32, -40.0_f32, false),
            param(1, "attackMs", 0.1_f32, 100.0_f32, 1.0_f32, false),
            param(2, "holdMs", 0.0_f32, 500.0_f32, 30.0_f32, false),
            param(3, "releaseMs", 5.0_f32, 2000.0_f32, 120.0_f32, false),
            param(4, "rangeDb", -80.0_f32, 0.0_f32, -60.0_f32, false),
            param(5, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(6, "sidechain", 0.0_f32, 1.0_f32, 0.0_f32, true),
        ],
    })
}

struct MultibandDynamicsNode(crate::multiband_dynamics::MultibandDynamics);
impl CustomNode for MultibandDynamicsNode {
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
    fn meter(&self, band: usize) -> Option<f32> {
        self.0.meter(band)
    }
    fn reset(&mut self) {
        self.0.reset();
    }
}

pub struct MultibandDynamicsFactory(CustomNodeSpec);
impl CustomNodeFactory for MultibandDynamicsFactory {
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
        Some(&crate::presentation::MULTIBAND_DYNAMICS_PRESENTATION)
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(MultibandDynamicsNode(
            crate::multiband_dynamics::MultibandDynamics::new(sr),
        )))
    }
}

pub fn multiband_dynamics_factory() -> MultibandDynamicsFactory {
    MultibandDynamicsFactory(CustomNodeSpec {
        type_id: "manifold/multiband-dynamics".into(),
        display_name: "Multiband Dynamics (OTT)".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "lowXoverHz", 60.0_f32, 600.0_f32, 160.0_f32, false),
            param(1, "highXoverHz", 900.0_f32, 9_000.0_f32, 2_500.0_f32, false),
            param(2, "thresholdDb", -48.0_f32, 0.0_f32, -18.0_f32, false),
            param(3, "downRatio", 1.0_f32, 20.0_f32, 4.0_f32, false),
            param(4, "upDepth", 0.0_f32, 1.0_f32, 0.35_f32, false),
            param(5, "attackMs", 0.5_f32, 100.0_f32, 8.0_f32, false),
            param(6, "releaseMs", 10.0_f32, 800.0_f32, 90.0_f32, false),
            param(7, "lowGainDb", -18.0_f32, 18.0_f32, 0.0_f32, false),
            param(8, "midGainDb", -18.0_f32, 18.0_f32, 0.0_f32, false),
            param(9, "highGainDb", -18.0_f32, 18.0_f32, 0.0_f32, false),
            param(10, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}
