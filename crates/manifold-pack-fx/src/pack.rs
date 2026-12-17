//! `manifold-node-v1` dynamic module adapters for all 22 FX pack nodes.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeCapabilities, NodeRegistry, Oversampler2x,
    Oversampler4x,
};

enum OversampleStage {
    Off,
    X2(Box<Oversampler2x>),
    X4(Box<Oversampler4x>),
}

impl OversampleStage {
    fn from_config(config: &CustomNodeConfig) -> Self {
        match config.get_f32("oversample").map(|v| v.round() as i32) {
            Some(4) => Self::X4(Box::new(Oversampler4x::new())),
            Some(2) => Self::X2(Box::new(Oversampler2x::new())),
            _ => Self::Off,
        }
    }

    fn rate_multiplier(&self) -> f32 {
        match self {
            Self::Off => 1.0,
            Self::X2(_) => 2.0,
            Self::X4(_) => 4.0,
        }
    }

    fn latency_samples(&self) -> usize {
        match self {
            Self::Off => 0,
            Self::X2(os) => os.latency_samples(),
            Self::X4(os) => os.latency_samples(),
        }
    }

    fn reset(&mut self) {
        match self {
            Self::Off => {}
            Self::X2(os) => os.reset(),
            Self::X4(os) => os.reset(),
        }
    }

    /// Zero-allocation FIR history transfer when the oversampling factor matches.
    fn transfer_state_from(&mut self, previous: &Self) -> bool {
        match (self, previous) {
            (Self::Off, Self::Off) => true,
            (Self::X2(dst), Self::X2(src)) => {
                **dst = (**src).clone();
                true
            }
            (Self::X4(dst), Self::X4(src)) => {
                **dst = (**src).clone();
                true
            }
            _ => false,
        }
    }
}

/// Processing history (filter/shaper memories) survives identity-matched live
/// edits: `distortion`, `stereo-widener`, `wave-shaper`.
pub const LIVE_STATE_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    transfers_live_state: true,
    ..NodeCapabilities::NONE
};

/// Downcast a sibling instance for [`CustomNode::transfer_state_from`].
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

fn tail_for_seconds(sample_rate: f32, seconds: f64) -> u32 {
    (f64::from(sample_rate.max(1.0)) * seconds).ceil() as u32
}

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

struct ChorusNode(crate::chorus::Chorus, u32);
impl CustomNode for ChorusNode {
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

pub struct ChorusFactory(CustomNodeSpec);
impl CustomNodeFactory for ChorusFactory {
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
        Ok(Box::new(ChorusNode(
            crate::chorus::Chorus::new(sr, max_frames, crate::chorus::defaults()),
            tail_for_seconds(sr, 0.5),
        )))
    }
}

pub fn chorus_factory() -> ChorusFactory {
    ChorusFactory(CustomNodeSpec {
        type_id: "manifold/chorus".into(),
        display_name: "Chorus".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "rateHz", 0.05_f32, 10.0_f32, 0.6_f32, false),
            param(1, "depth", 0.0_f32, 1.0_f32, 0.45_f32, false),
            param(2, "voices", 1.0_f32, 4.0_f32, 3.0_f32, true),
            param(3, "spread", 0.0_f32, 1.0_f32, 0.7_f32, false),
            param(4, "feedback", 0.0_f32, 0.95_f32, 0.1_f32, false),
            param(5, "waveform", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(6, "mix", 0.0_f32, 1.0_f32, 0.5_f32, false),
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
            param(5, "makeupDb", 0.0_f32, 40.0_f32, 0.0_f32, false),
            param(10, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(11, "sidechain", 0.0_f32, 1.0_f32, 0.0_f32, true),
        ],
    })
}

struct DistortionNode {
    inner: crate::distortion::Distortion,
    oversample: OversampleStage,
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
        match &mut self.oversample {
            OversampleStage::Off => {
                for i in 0..frames {
                    let [l, r] = self.inner.process_sample([in_l[i], in_r[i]]);
                    out_l[i] = l;
                    out_r[i] = r;
                }
            }
            OversampleStage::X2(os) => {
                os.process_block([in_l, in_r], [out_l, out_r], |l, r| {
                    let [ol, or] = self.inner.process_sample([l, r]);
                    (ol, or)
                });
            }
            OversampleStage::X4(os) => {
                os.process_block([in_l, in_r], [out_l, out_r], |l, r| {
                    let [ol, or] = self.inner.process_sample([l, r]);
                    (ol, or)
                });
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
        if !self.oversample.transfer_state_from(&prev.oversample) {
            return false;
        }
        self.inner.transfer_processing_state_from(&prev.inner);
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
        LIVE_STATE_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = max_frames;
        let oversample = OversampleStage::from_config(config);
        let eff_sr = sr * oversample.rate_multiplier();
        Ok(Box::new(DistortionNode {
            inner: crate::distortion::Distortion::new(eff_sr, 4.0, 0.7, 0.8),
            oversample,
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

struct FormantFilterNode(crate::formant_filter::FormantFilter);
impl CustomNode for FormantFilterNode {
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

pub struct FormantFilterFactory(CustomNodeSpec);
impl CustomNodeFactory for FormantFilterFactory {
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
        Ok(Box::new(FormantFilterNode(
            crate::formant_filter::FormantFilter::new(sr, crate::formant_filter::DEFAULTS),
        )))
    }
}

pub fn formant_filter_factory() -> FormantFilterFactory {
    FormantFilterFactory(CustomNodeSpec {
        type_id: "manifold/formant-filter".into(),
        display_name: "Formant Filter".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "vowel", 0.0_f32, 4.0_f32, 0.0_f32, false),
            param(1, "shiftSemitones", -12.0_f32, 12.0_f32, 0.0_f32, false),
            param(2, "resonance", 1.0_f32, 20.0_f32, 6.0_f32, false),
            param(3, "drive", 0.5_f32, 8.0_f32, 1.2_f32, false),
            param(4, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

struct FrequencyShiftNode(crate::frequency_shift::FrequencyShift);
impl CustomNode for FrequencyShiftNode {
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
    fn latency_samples(&self) -> usize {
        self.0.latency_samples()
    }
}

pub struct FrequencyShiftFactory(CustomNodeSpec);
impl CustomNodeFactory for FrequencyShiftFactory {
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
        Ok(Box::new(FrequencyShiftNode(
            crate::frequency_shift::FrequencyShift::new(sr, crate::frequency_shift::DEFAULTS),
        )))
    }
}

pub fn frequency_shift_factory() -> FrequencyShiftFactory {
    FrequencyShiftFactory(CustomNodeSpec {
        type_id: "manifold/frequency-shift".into(),
        display_name: "Frequency Shift".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "shiftHz", -5000.0_f32, 5000.0_f32, 0.0_f32, false),
            param(1, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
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
        let lookahead_ms = config.get_f32("lookaheadMs").unwrap_or(0.0);
        let true_peak = config.get_f32("truePeak").unwrap_or(0.0) >= 0.5;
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

struct MultitapDelayNode(crate::multitap_delay::MultitapDelay, u32);
impl CustomNode for MultitapDelayNode {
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

pub struct MultitapDelayFactory(CustomNodeSpec);
impl CustomNodeFactory for MultitapDelayFactory {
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
        Ok(Box::new(MultitapDelayNode(
            crate::multitap_delay::MultitapDelay::new(
                sr,
                max_frames,
                crate::multitap_delay::DEFAULTS,
            ),
            tail_for_seconds(sr, 4.0),
        )))
    }
}

pub fn multitap_delay_factory() -> MultitapDelayFactory {
    MultitapDelayFactory(CustomNodeSpec {
        type_id: "manifold/multitap-delay".into(),
        display_name: "Multitap Delay".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "taps", 1.0_f32, 8.0_f32, 4.0_f32, true),
            param(1, "feedback", 0.0_f32, 0.95_f32, 0.3_f32, false),
            param(2, "mix", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(3, "tap1TimeMs", 1.0_f32, 3000.0_f32, 120.0_f32, false),
            param(4, "tap1Gain", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(5, "tap1Pan", -1.0_f32, 1.0_f32, -0.5_f32, false),
            param(6, "tap2TimeMs", 1.0_f32, 3000.0_f32, 240.0_f32, false),
            param(7, "tap2Gain", 0.0_f32, 1.0_f32, 0.25_f32, false),
            param(8, "tap2Pan", -1.0_f32, 1.0_f32, 0.5_f32, false),
            param(9, "tap3TimeMs", 1.0_f32, 3000.0_f32, 360.0_f32, false),
            param(10, "tap3Gain", 0.0_f32, 1.0_f32, 1.0_f32 / 6.0, false),
            param(11, "tap3Pan", -1.0_f32, 1.0_f32, -0.5_f32, false),
            param(12, "tap4TimeMs", 1.0_f32, 3000.0_f32, 480.0_f32, false),
            param(13, "tap4Gain", 0.0_f32, 1.0_f32, 0.125_f32, false),
            param(14, "tap4Pan", -1.0_f32, 1.0_f32, 0.5_f32, false),
            param(15, "tap5TimeMs", 1.0_f32, 3000.0_f32, 600.0_f32, false),
            param(16, "tap5Gain", 0.0_f32, 1.0_f32, 0.1_f32, false),
            param(17, "tap5Pan", -1.0_f32, 1.0_f32, -0.5_f32, false),
            param(18, "tap6TimeMs", 1.0_f32, 3000.0_f32, 720.0_f32, false),
            param(19, "tap6Gain", 0.0_f32, 1.0_f32, 1.0_f32 / 12.0, false),
            param(20, "tap6Pan", -1.0_f32, 1.0_f32, 0.5_f32, false),
            param(21, "tap7TimeMs", 1.0_f32, 3000.0_f32, 840.0_f32, false),
            param(22, "tap7Gain", 0.0_f32, 1.0_f32, 1.0_f32 / 14.0, false),
            param(23, "tap7Pan", -1.0_f32, 1.0_f32, -0.5_f32, false),
            param(24, "tap8TimeMs", 1.0_f32, 3000.0_f32, 960.0_f32, false),
            param(25, "tap8Gain", 0.0_f32, 1.0_f32, 0.0625_f32, false),
            param(26, "tap8Pan", -1.0_f32, 1.0_f32, 0.5_f32, false),
        ],
    })
}

struct PhaserNode(crate::phaser::Phaser, u32);
impl CustomNode for PhaserNode {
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

pub struct PhaserFactory(CustomNodeSpec);
impl CustomNodeFactory for PhaserFactory {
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
        Ok(Box::new(PhaserNode(
            crate::phaser::Phaser::new(sr, crate::phaser::defaults()),
            tail_for_seconds(sr, 0.5),
        )))
    }
}

pub fn phaser_factory() -> PhaserFactory {
    PhaserFactory(CustomNodeSpec {
        type_id: "manifold/phaser".into(),
        display_name: "Phaser".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "rateHz", 0.1_f32, 10.0_f32, 0.4_f32, false),
            param(1, "depth", 0.0_f32, 1.0_f32, 0.7_f32, false),
            param(2, "stages", 6.0_f32, 12.0_f32, 6.0_f32, true),
            param(3, "feedback", -0.95_f32, 0.95_f32, 0.2_f32, false),
            param(4, "spreadDegrees", 0.0_f32, 180.0_f32, 90.0_f32, false),
        ],
    })
}

struct PitchShifterNode(crate::pitch_shifter::PitchShifter, u32);
impl CustomNode for PitchShifterNode {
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

pub struct PitchShifterFactory(CustomNodeSpec);
impl CustomNodeFactory for PitchShifterFactory {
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
        Ok(Box::new(PitchShifterNode(
            crate::pitch_shifter::PitchShifter::new(sr, max_frames, crate::pitch_shifter::DEFAULTS),
            tail_for_seconds(sr, 0.5),
        )))
    }
}

pub fn pitch_shifter_factory() -> PitchShifterFactory {
    PitchShifterFactory(CustomNodeSpec {
        type_id: "manifold/pitch-shifter".into(),
        display_name: "Pitch Shifter".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "pitchSemitones", -24.0_f32, 24.0_f32, 0.0_f32, false),
            param(1, "windowMs", 20.0_f32, 200.0_f32, 80.0_f32, false),
            param(2, "feedback", 0.0_f32, 0.95_f32, 0.0_f32, false),
            param(3, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

struct ResonatorNode(crate::resonator::Resonator, u32);
impl CustomNode for ResonatorNode {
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

pub struct ResonatorFactory(CustomNodeSpec);
impl CustomNodeFactory for ResonatorFactory {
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
        Ok(Box::new(ResonatorNode(
            crate::resonator::Resonator::new(sr, crate::resonator::DEFAULTS),
            tail_for_seconds(sr, 8.0),
        )))
    }
}

pub fn resonator_factory() -> ResonatorFactory {
    ResonatorFactory(CustomNodeSpec {
        type_id: "manifold/resonator".into(),
        display_name: "Resonator".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "gain", 0.0_f32, 4.0_f32, 1.0_f32, false),
            param(1, "frequencyHz", 20.0_f32, 20000.0_f32, 1000.0_f32, false),
            param(2, "q", 0.01_f32, 500.0_f32, 10.0_f32, false),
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
}

pub struct ReverbFactory(CustomNodeSpec);
impl CustomNodeFactory for ReverbFactory {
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

struct ReverseDelayNode(crate::reverse_delay::ReverseDelay, u32);
impl CustomNode for ReverseDelayNode {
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

pub struct ReverseDelayFactory(CustomNodeSpec);
impl CustomNodeFactory for ReverseDelayFactory {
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
        Ok(Box::new(ReverseDelayNode(
            crate::reverse_delay::ReverseDelay::new(sr, max_frames, crate::reverse_delay::DEFAULTS),
            tail_for_seconds(sr, 4.0),
        )))
    }
}

pub fn reverse_delay_factory() -> ReverseDelayFactory {
    ReverseDelayFactory(CustomNodeSpec {
        type_id: "manifold/reverse-delay".into(),
        display_name: "Reverse Delay".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "timeMs", 50.0_f32, 2000.0_f32, 420.0_f32, false),
            param(1, "windowMs", 20.0_f32, 400.0_f32, 120.0_f32, false),
            param(2, "feedback", 0.0_f32, 0.95_f32, 0.35_f32, false),
            param(3, "mix", 0.0_f32, 1.0_f32, 0.5_f32, false),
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
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = (config, max_frames);
        Ok(Box::new(ShimmerNode(
            crate::shimmer::Shimmer::new(sr, max_frames, crate::shimmer::DEFAULTS),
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

struct StereoDelayNode(crate::stereo_delay::StereoDelay, u32);
impl CustomNode for StereoDelayNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let tr = ctx.transport();
        if tr.valid && self.0.target_parameter(12).is_some_and(|v| v >= 0.5) {
            self.0.set_parameter(15, tr.tempo_bpm as f32);
        }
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

pub struct StereoDelayFactory(CustomNodeSpec);
impl CustomNodeFactory for StereoDelayFactory {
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
        Ok(Box::new(StereoDelayNode(
            crate::stereo_delay::StereoDelay::new(sr, crate::stereo_delay::defaults()),
            tail_for_seconds(sr, 4.0),
        )))
    }
}

pub fn stereo_delay_factory() -> StereoDelayFactory {
    StereoDelayFactory(CustomNodeSpec {
        type_id: "manifold/stereo-delay".into(),
        display_name: "Stereo Delay".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "leftTimeMs", 1.0_f32, 5000.0_f32, 250.0_f32, false),
            param(1, "rightTimeMs", 1.0_f32, 5000.0_f32, 375.0_f32, false),
            param(2, "feedback", 0.0_f32, 1.2_f32, 0.3_f32, false),
            param(3, "crossfeed", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(4, "lowpassEnabled", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(5, "cutoffHz", 20.0_f32, 20000.0_f32, 4000.0_f32, false),
            param(7, "mix", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(8, "pingPong", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(9, "width", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(10, "freeze", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(11, "ducking", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(12, "tempoSync", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(13, "leftDivision", 0.0_f32, 10.0_f32, 3.0_f32, true),
            param(14, "rightDivision", 0.0_f32, 10.0_f32, 6.0_f32, true),
            param(15, "tempoBpm", 20.0_f32, 300.0_f32, 120.0_f32, false),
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

struct StutterNode(crate::stutter::Stutter, u32);
impl CustomNode for StutterNode {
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

pub struct StutterFactory(CustomNodeSpec);
impl CustomNodeFactory for StutterFactory {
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
        Ok(Box::new(StutterNode(
            crate::stutter::Stutter::new(sr, max_frames, crate::stutter::DEFAULTS),
            tail_for_seconds(sr, 4.0),
        )))
    }
}

pub fn stutter_factory() -> StutterFactory {
    StutterFactory(CustomNodeSpec {
        type_id: "manifold/stutter".into(),
        display_name: "Stutter".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "lengthBeats", 0.125_f32, 8.0_f32, 0.5_f32, false),
            param(1, "gate", 0.0_f32, 1.0_f32, 0.8_f32, false),
            param(2, "filterDecay", 0.0_f32, 1.0_f32, 0.3_f32, false),
            param(3, "pitchDecay", 0.0_f32, 1.0_f32, 0.2_f32, false),
            param(4, "probability", 0.0_f32, 1.0_f32, 0.5_f32, false),
            param(5, "pattern", 0.0_f32, 255.0_f32, 255.0_f32, true),
            param(6, "tempoBpm", 20.0_f32, 300.0_f32, 120.0_f32, false),
            param(7, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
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
        match &mut self.oversample {
            OversampleStage::Off => self.inner.process_planar(input, output),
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
        if !self.oversample.transfer_state_from(&prev.oversample) {
            return false;
        }
        self.inner.transfer_processing_state_from(&prev.inner)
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
        let oversample = OversampleStage::from_config(config);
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

struct ModDelayNode {
    delay: crate::mod_delay::ModDelay,
    tail: u32,
    send_l: Vec<f32>,
    send_r: Vec<f32>,
}

impl CustomNode for ModDelayNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let tr = ctx.transport();
        if tr.valid {
            self.delay.set_host_bpm(tr.tempo_bpm);
        }
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let insert = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        let n = frames.min(self.send_l.len()).min(self.send_r.len());
        self.delay.process_planar(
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
        self.delay.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.delay.target_parameter(id)
    }
    fn reset(&mut self) {
        self.delay.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous)
            .is_some_and(|prev| self.delay.transfer_processing_state_from(&prev.delay))
    }
}

pub struct ModDelayFactory(CustomNodeSpec);
impl CustomNodeFactory for ModDelayFactory {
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
        let cap = max_frames.max(256);
        let max_delay_ms = config
            .get_f32("maxDelayMs")
            .unwrap_or(crate::mod_delay::MAX_DELAY_MS);
        Ok(Box::new(ModDelayNode {
            delay: crate::mod_delay::ModDelay::new(sr, max_delay_ms, crate::mod_delay::DEFAULTS),
            tail: tail_for_seconds(sr, 6.0),
            send_l: vec![0.0; cap],
            send_r: vec![0.0; cap],
        }))
    }
}

pub fn mod_delay_factory() -> ModDelayFactory {
    ModDelayFactory(CustomNodeSpec {
        type_id: "manifold/mod-delay".into(),
        display_name: "Mod Delay".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::audio("insert"),
        ],
        outputs: vec![CustomPortSpec::audio("out"), CustomPortSpec::audio("send")],
        parameters: vec![
            param(0, "timeLeftMs", 1.0_f32, 5000.0_f32, 250.0_f32, false),
            param(1, "timeRightMs", 1.0_f32, 5000.0_f32, 375.0_f32, false),
            param(2, "feedback", 0.0_f32, 1.15_f32, 0.45_f32, false),
            param(3, "pingPong", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(4, "mode", 0.0_f32, 1.0_f32, 1.0_f32, true),
            param(5, "modRateHz", 0.05_f32, 8.0_f32, 0.6_f32, false),
            param(6, "modDepthMs", 0.0_f32, 12.0_f32, 0.8_f32, false),
            param(7, "lowCutHz", 20.0_f32, 2000.0_f32, 80.0_f32, false),
            param(8, "highCutHz", 800.0_f32, 20000.0_f32, 8000.0_f32, false),
            param(9, "saturation", 0.0_f32, 1.0_f32, 0.15_f32, false),
            param(10, "sync", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(11, "divLeft", 0.0_f32, 11.0_f32, 5.0_f32, true),
            param(12, "divRight", 0.0_f32, 11.0_f32, 6.0_f32, true),
            param(13, "freeze", 0.0_f32, 1.0_f32, 0.0_f32, true),
            param(14, "mix", 0.0_f32, 1.0_f32, 0.4_f32, false),
            param(15, "insertMix", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(16, "drift", 0.0_f32, 1.0_f32, 0.2_f32, false),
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
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_processing_state_from(&prev.0))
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
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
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
        sibling::<Self>(previous).is_some_and(|prev| self.tank.transfer_state_from(&prev.tank))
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

struct AnalogFilterNode {
    inner: crate::analog_filter::AnalogFilter,
    oversample: OversampleStage,
    tail: u32,
}

impl CustomNode for AnalogFilterNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let fm = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        match &mut self.oversample {
            OversampleStage::Off => self.inner.process_planar(input, fm, output),
            OversampleStage::X2(os) => {
                let mut step = 0usize;
                os.process_block(input, output, |l, r| {
                    let idx = step >> 1;
                    step += 1;
                    let (fl, fr) = match fm {
                        Some([a, b]) => (
                            a.get(idx).copied().unwrap_or(0.0),
                            b.get(idx).copied().unwrap_or(0.0),
                        ),
                        None => (0.0, 0.0),
                    };
                    self.inner.process_frame(l, r, fl, fr)
                });
            }
            OversampleStage::X4(os) => {
                let mut step = 0usize;
                os.process_block(input, output, |l, r| {
                    let idx = step >> 2;
                    step += 1;
                    let (fl, fr) = match fm {
                        Some([a, b]) => (
                            a.get(idx).copied().unwrap_or(0.0),
                            b.get(idx).copied().unwrap_or(0.0),
                        ),
                        None => (0.0, 0.0),
                    };
                    self.inner.process_frame(l, r, fl, fr)
                });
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
    fn tail_samples(&self) -> Option<u32> {
        Some(self.tail)
    }
    fn reset(&mut self) {
        self.inner.reset();
        self.oversample.reset();
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = sibling::<Self>(previous) else {
            return false;
        };
        if !self.oversample.transfer_state_from(&prev.oversample) {
            return false;
        }
        self.inner.transfer_state_from(&prev.inner)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct AnalogFilterFactory(CustomNodeSpec);
impl CustomNodeFactory for AnalogFilterFactory {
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
        let oversample = OversampleStage::from_config(config);
        let eff_sr = sr * oversample.rate_multiplier();
        Ok(Box::new(AnalogFilterNode {
            inner: crate::analog_filter::AnalogFilter::new(eff_sr, crate::analog_filter::DEFAULTS),
            oversample,
            tail: tail_for_seconds(sr, 0.5),
        }))
    }
}

pub fn analog_filter_factory() -> AnalogFilterFactory {
    AnalogFilterFactory(CustomNodeSpec {
        type_id: "manifold/analog-filter".into(),
        display_name: "Analog Filter".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio"), CustomPortSpec::audio("fm")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "topology", 0.0_f32, 3.0_f32, 0.0_f32, true),
            param(1, "cutoffHz", 20.0_f32, 20000.0_f32, 1200.0_f32, false),
            param(2, "resonance", 0.0_f32, 1.05_f32, 0.35_f32, false),
            param(3, "driveDb", 0.0_f32, 24.0_f32, 0.0_f32, false),
            param(4, "bassComp", 0.0_f32, 1.0_f32, 0.35_f32, false),
            param(5, "morph", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(6, "fmDepth", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(7, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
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
        if self.inner.is_bypassed() {
            let n = output[0]
                .len()
                .min(output[1].len())
                .min(input[0].len())
                .min(input[1].len());
            output[0][..n].copy_from_slice(&input[0][..n]);
            output[1][..n].copy_from_slice(&input[1][..n]);
            return;
        }
        match &mut self.oversample {
            OversampleStage::Off => self.inner.process_planar(input, output),
            OversampleStage::X2(os) => {
                os.process_block(input, output, |l, r| self.inner.process_frame(l, r));
            }
            OversampleStage::X4(os) => {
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
        if !self.oversample.transfer_state_from(&prev.oversample) {
            return false;
        }
        self.inner.transfer_state_from(&prev.inner)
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
        LIVE_STATE_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let _ = max_frames;
        let oversample = OversampleStage::from_config(config);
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

struct ModalBankNode(crate::modal_bank::ModalBank, u32);
impl CustomNode for ModalBankNode {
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
        slot == 0 && kind == manifold_node::resource::MODAL_TABLE && self.0.set_custom_modes(data)
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        sibling::<Self>(previous).is_some_and(|prev| self.0.transfer_state_from(&prev.0))
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct ModalBankFactory(CustomNodeSpec);
impl CustomNodeFactory for ModalBankFactory {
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
        Ok(Box::new(ModalBankNode(
            crate::modal_bank::ModalBank::new(sr, crate::modal_bank::DEFAULTS),
            tail_for_seconds(sr, 6.0),
        )))
    }
}

pub fn modal_bank_factory() -> ModalBankFactory {
    ModalBankFactory(CustomNodeSpec {
        type_id: "manifold/modal-bank".into(),
        display_name: "Modal Bank".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "geometry", 0.0_f32, 6.0_f32, 0.0_f32, true),
            param(1, "freqHz", 25.0_f32, 4000.0_f32, 220.0_f32, false),
            param(2, "structure", -1.0_f32, 1.0_f32, 0.0_f32, false),
            param(3, "brightness", 0.0_f32, 1.0_f32, 0.65_f32, false),
            param(4, "dampingSec", 0.05_f32, 15.0_f32, 2.0_f32, false),
            param(5, "position", 0.0_f32, 1.0_f32, 0.22_f32, false),
            param(6, "stereoSpread", 0.0_f32, 1.0_f32, 0.7_f32, false),
            param(7, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
        ],
    })
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(allpass_factory())?;
    registry.register_or_match(analog_filter_factory())?;
    registry.register_or_match(bit_crusher_factory())?;
    registry.register_or_match(chorus_factory())?;
    registry.register_or_match(comb_factory())?;
    registry.register_or_match(compressor_factory())?;
    registry.register_or_match(diffuser_factory())?;
    registry.register_or_match(distortion_factory())?;
    registry.register_or_match(early_reflections_factory())?;
    registry.register_or_match(fdn_tank_factory())?;
    registry.register_or_match(formant_filter_factory())?;
    registry.register_or_match(frequency_shift_factory())?;
    registry.register_or_match(limiter_factory())?;
    registry.register_or_match(mid_side_factory())?;
    registry.register_or_match(mod_delay_factory())?;
    registry.register_or_match(modal_bank_factory())?;
    registry.register_or_match(multitap_delay_factory())?;
    registry.register_or_match(noise_gate_factory())?;
    registry.register_or_match(phaser_factory())?;
    registry.register_or_match(pitch_shifter_factory())?;
    registry.register_or_match(resonator_factory())?;
    registry.register_or_match(reverb_factory())?;
    registry.register_or_match(reverse_delay_factory())?;
    registry.register_or_match(shimmer_factory())?;
    registry.register_or_match(stereo_delay_factory())?;
    registry.register_or_match(stereo_widener_factory())?;
    registry.register_or_match(stutter_factory())?;
    registry.register_or_match(transient_shaper_factory())?;
    registry.register_or_match(wave_shaper_factory())?;
    registry.register_or_match(wavefolder_factory())?;
    Ok(())
}

#[cfg(feature = "module")]
manifold_node::export_node_module!(
    allpass_factory,
    analog_filter_factory,
    bit_crusher_factory,
    chorus_factory,
    comb_factory,
    compressor_factory,
    diffuser_factory,
    distortion_factory,
    early_reflections_factory,
    fdn_tank_factory,
    formant_filter_factory,
    frequency_shift_factory,
    limiter_factory,
    mid_side_factory,
    mod_delay_factory,
    modal_bank_factory,
    multitap_delay_factory,
    noise_gate_factory,
    phaser_factory,
    pitch_shifter_factory,
    resonator_factory,
    reverb_factory,
    reverse_delay_factory,
    shimmer_factory,
    stereo_delay_factory,
    stereo_widener_factory,
    stutter_factory,
    transient_shaper_factory,
    wave_shaper_factory,
    wavefolder_factory,
);

#[cfg(test)]
mod oversample_fx_tests {
    use super::*;
    use manifold_node::{MAX_CUSTOM_PORTS, SignalKind};

    fn render_tone_alias_db(mut node: Box<dyn CustomNode>, sr: f32) -> f32 {
        // 5 kHz sine at -12 dBFS into high-drive tanh; measure 3rd-harmonic alias vs non-harmonic bins.
        let n = 4096usize;
        let f0 = 5000.0f32;
        let input: Vec<f32> = (0..n)
            .map(|i| 0.25 * (2.0 * std::f32::consts::PI * f0 * i as f32 / sr).sin())
            .collect();
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        let mut in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        in_sigs[0] = SignalKind::Audio;
        let mut out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        out_sigs[0] = SignalKind::Audio;
        let mut extra = Vec::new();
        let mut ctx = CustomProcessCtx::new(
            n,
            sr,
            n,
            1,
            in_sigs,
            [&input; MAX_CUSTOM_PORTS],
            [&input; MAX_CUSTOM_PORTS],
            1,
            out_sigs,
            &mut out_l,
            &mut out_r,
            &mut extra,
        );
        node.process(&mut ctx);
        // Analyze second half with Hann window for DFT at 5 kHz (fundamental) and 2 kHz (aliased 10th/9th fold = 48k - 9*5k = 3k, 5*5k=25k->23k, 7*5k=35k->13k).
        let slice = &out_l[n / 2..];
        let m = slice.len();
        let dft_mag = |freq: f32| -> f32 {
            let mut re = 0.0f64;
            let mut im = 0.0f64;
            for (k, &s) in slice.iter().enumerate() {
                let w = 0.5 * (1.0 - (2.0 * std::f64::consts::PI * k as f64 / m as f64).cos());
                let ang = 2.0 * std::f64::consts::PI * f64::from(freq) * k as f64 / f64::from(sr);
                re += f64::from(s) * w * ang.cos();
                im -= f64::from(s) * w * ang.sin();
            }
            (re * re + im * im).sqrt() as f32
        };
        let fund = dft_mag(5000.0).max(1e-12);
        // 7th harmonic of 5 kHz = 35 kHz folds to 48 - 35 = 13 kHz (in-band alias!).
        let alias_13k = dft_mag(13000.0).max(1e-12);
        20.0 * (alias_13k / fund).log10()
    }

    #[test]
    fn waveshaper_and_distortion_oversampling_reports_exact_pdc_and_suppresses_aliasing() {
        let ws_f = wave_shaper_factory();
        let mut ws1 = ws_f
            .prepare(&CustomNodeConfig::new(), 48_000.0, 4096)
            .unwrap();
        let mut ws2 = ws_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 2.0),
                48_000.0,
                4096,
            )
            .unwrap();
        let mut ws4 = ws_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 4.0),
                48_000.0,
                4096,
            )
            .unwrap();
        assert_eq!(ws1.latency_samples(), 0);
        assert_eq!(ws2.latency_samples(), 29);
        assert_eq!(ws4.latency_samples(), 36);
        for n in [&mut ws1, &mut ws2, &mut ws4] {
            n.set_parameter(1, 24.0); // 24 dB drive
        }
        let db1 = render_tone_alias_db(ws1, 48_000.0);
        let db2 = render_tone_alias_db(ws2, 48_000.0);
        let db4 = render_tone_alias_db(ws4, 48_000.0);
        assert!(
            db2 < db1 - 25.0,
            "2x oversampled WaveShaper must cut 13 kHz alias by >25 dB: 1x={db1:.1} dB, 2x={db2:.1} dB"
        );
        assert!(
            db4 < db1 - 45.0,
            "4x oversampled WaveShaper must cut 13 kHz alias by >45 dB: 1x={db1:.1} dB, 4x={db4:.1} dB"
        );

        let dist_f = distortion_factory();
        let d2 = dist_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 2.0),
                48_000.0,
                4096,
            )
            .unwrap();
        let d4 = dist_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 4.0),
                48_000.0,
                4096,
            )
            .unwrap();
        assert_eq!(d2.latency_samples(), 29);
        assert_eq!(d4.latency_samples(), 36);

        let wf_f = wavefolder_factory();
        let mut wf1 = wf_f
            .prepare(&CustomNodeConfig::new(), 48_000.0, 4096)
            .unwrap();
        let mut wf2 = wf_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 2.0),
                48_000.0,
                4096,
            )
            .unwrap();
        let mut wf4 = wf_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 4.0),
                48_000.0,
                4096,
            )
            .unwrap();
        assert_eq!(wf1.latency_samples(), 0);
        assert_eq!(wf2.latency_samples(), 29);
        assert_eq!(wf4.latency_samples(), 36);
        for n in [&mut wf1, &mut wf2, &mut wf4] {
            n.set_parameter(0, 1.0); // Serge sharp fold
            n.set_parameter(1, 6.0); // 6x folds
            n.set_parameter(3, 20000.0); // wide open damp so aliasing is exposed
        }
        let wdb1 = render_tone_alias_db(wf1, 48_000.0);
        let wdb2 = render_tone_alias_db(wf2, 48_000.0);
        let wdb4 = render_tone_alias_db(wf4, 48_000.0);
        assert!(
            wdb2 < wdb1 - 15.0,
            "2x oversampled Wavefolder must suppress 13 kHz alias: 1x={wdb1:.1} dB, 2x={wdb2:.1} dB"
        );
        assert!(
            wdb4 < wdb1 - 25.0 && wdb4 < -60.0,
            "4x oversampled Wavefolder must suppress 13 kHz alias below -60 dB: 1x={wdb1:.1} dB, 4x={wdb4:.1} dB"
        );

        let af_f = analog_filter_factory();
        let af2 = af_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 2.0),
                48_000.0,
                4096,
            )
            .unwrap();
        let af4 = af_f
            .prepare(
                &CustomNodeConfig::new().with("oversample", 4.0),
                48_000.0,
                4096,
            )
            .unwrap();
        assert_eq!(af2.latency_samples(), 29);
        assert_eq!(af4.latency_samples(), 36);
    }
}
