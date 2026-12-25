//! `manifold-node-v1` dynamic module adapters for all 7 spatial & Ambisonics pack nodes.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeRegistry,
};

// Concise parameter spec builder matching the other official pack crates.
#[allow(clippy::too_many_arguments)]
fn param(
    id: u32,
    name: &str,
    label: &str,
    min: f32,
    max: f32,
    default: f32,
    unit: &str,
    discrete: bool,
) -> CustomParamSpec {
    CustomParamSpec {
        id,
        name: name.into(),
        label: label.into(),
        unit: unit.into(),
        min,
        max,
        default,
        discrete,
    }
}

// ---------------------------------------------------------------------------
// manifold/foa-encoder
// ---------------------------------------------------------------------------
struct FoaEncoderNode(crate::foa_encoder::FoaEncoder);
impl CustomNode for FoaEncoderNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let Some(output) = ctx.output_ambisonics(0) else {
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
}

pub struct FoaEncoderFactory(CustomNodeSpec);
pub fn foa_encoder_factory() -> FoaEncoderFactory {
    use crate::foa_encoder::*;
    FoaEncoderFactory(CustomNodeSpec {
        type_id: "manifold/foa-encoder".into(),
        display_name: "FOA Encoder".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::ambisonics("foa")],
        parameters: vec![
            param(
                PARAM_AZIMUTH,
                "azimuth",
                "Azimuth",
                -180.0,
                180.0,
                0.0,
                "deg",
                false,
            ),
            param(
                PARAM_ELEVATION,
                "elevation",
                "Elevation",
                -90.0,
                90.0,
                0.0,
                "deg",
                false,
            ),
            param(
                PARAM_DISTANCE,
                "distance",
                "Distance",
                0.25,
                500.0,
                1.0,
                "m",
                false,
            ),
            param(
                PARAM_SPREAD,
                "spread",
                "Spread",
                0.0,
                180.0,
                0.0,
                "deg",
                false,
            ),
            param(
                PARAM_ROLLOFF,
                "rolloff",
                "Rolloff",
                0.0,
                2.0,
                1.0,
                "",
                false,
            ),
            param(
                PARAM_AIR_ABSORPTION,
                "airAbsorption",
                "Air Absorption",
                0.0,
                1.0,
                0.35,
                "",
                false,
            ),
            param(
                PARAM_DOPPLER,
                "doppler",
                "Doppler",
                0.0,
                1.0,
                0.0,
                "",
                false,
            ),
            param(
                PARAM_ORDER_WEIGHT,
                "orderWeight",
                "Directivity",
                0.0,
                1.0,
                1.0,
                "",
                false,
            ),
        ],
    })
}
impl CustomNodeFactory for FoaEncoderFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(FoaEncoderNode(
            crate::foa_encoder::FoaEncoder::new(sample_rate),
        )))
    }
}

// ---------------------------------------------------------------------------
// manifold/foa-rotator
// ---------------------------------------------------------------------------
struct FoaRotatorNode(crate::foa_rotator::FoaRotator);
impl CustomNode for FoaRotatorNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_ambisonics(0) else {
            return;
        };
        let Some(output) = ctx.output_ambisonics(0) else {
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
}

pub struct FoaRotatorFactory(CustomNodeSpec);
pub fn foa_rotator_factory() -> FoaRotatorFactory {
    use crate::foa_rotator::*;
    FoaRotatorFactory(CustomNodeSpec {
        type_id: "manifold/foa-rotator".into(),
        display_name: "FOA Rotator".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::ambisonics("foa")],
        outputs: vec![CustomPortSpec::ambisonics("foa")],
        parameters: vec![
            param(PARAM_YAW, "yaw", "Yaw", -180.0, 180.0, 0.0, "deg", false),
            param(
                PARAM_PITCH,
                "pitch",
                "Pitch",
                -90.0,
                90.0,
                0.0,
                "deg",
                false,
            ),
            param(PARAM_ROLL, "roll", "Roll", -180.0, 180.0, 0.0, "deg", false),
            param(
                PARAM_SMOOTHING_MS,
                "smoothingMs",
                "Smoothing",
                0.0,
                100.0,
                8.0,
                "ms",
                false,
            ),
        ],
    })
}
impl CustomNodeFactory for FoaRotatorFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(FoaRotatorNode(
            crate::foa_rotator::FoaRotator::new(sample_rate),
        )))
    }
}

// ---------------------------------------------------------------------------
// manifold/foa-binaural
// ---------------------------------------------------------------------------
struct FoaBinauralNode(crate::foa_binaural::FoaBinaural);
impl CustomNode for FoaBinauralNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_ambisonics(0) else {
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
}

pub struct FoaBinauralFactory(CustomNodeSpec);
pub fn foa_binaural_factory() -> FoaBinauralFactory {
    use crate::foa_binaural::*;
    FoaBinauralFactory(CustomNodeSpec {
        type_id: "manifold/foa-binaural".into(),
        display_name: "FOA Binaural".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::ambisonics("foa")],
        outputs: vec![CustomPortSpec::audio("audio")],
        parameters: vec![
            param(
                PARAM_HEAD_WIDTH,
                "headWidth",
                "Head Width",
                0.5,
                1.5,
                1.0,
                "x",
                false,
            ),
            param(
                PARAM_PINNA_DEPTH,
                "pinnaDepth",
                "Pinna Depth",
                0.0,
                1.0,
                0.7,
                "",
                false,
            ),
            param(
                PARAM_NEAR_FIELD,
                "nearField",
                "Near Field",
                0.0,
                1.0,
                0.5,
                "",
                false,
            ),
            param(PARAM_MIX, "mix", "Binaural Mix", 0.0, 1.0, 1.0, "", false),
        ],
    })
}
impl CustomNodeFactory for FoaBinauralFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(FoaBinauralNode(
            crate::foa_binaural::FoaBinaural::new(sample_rate),
        )))
    }
}

// ---------------------------------------------------------------------------
// manifold/foa-decoder
// ---------------------------------------------------------------------------
struct FoaDecoderNode(crate::foa_decoder::FoaDecoder);
impl CustomNode for FoaDecoderNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_ambisonics(0) else {
            return;
        };
        let frames = ctx.frames();
        // Process front stereo and optional rear stereo using stack/port routing
        let mut rear_l = [0.0f32; 2048];
        let mut rear_r = [0.0f32; 2048];
        let has_rear = frames <= 2048 && ctx.output_count() > 1;
        {
            let Some(front) = ctx.output_audio(0) else {
                return;
            };
            if has_rear {
                self.0.process_planar(
                    input,
                    front,
                    Some([&mut rear_l[..frames], &mut rear_r[..frames]]),
                );
            } else {
                self.0.process_planar(input, front, None);
            }
        }
        if has_rear && let Some([rl, rr]) = ctx.output_audio(1) {
            rl.copy_from_slice(&rear_l[..frames]);
            rr.copy_from_slice(&rear_r[..frames]);
        }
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

pub struct FoaDecoderFactory(CustomNodeSpec);
pub fn foa_decoder_factory() -> FoaDecoderFactory {
    use crate::foa_decoder::*;
    FoaDecoderFactory(CustomNodeSpec {
        type_id: "manifold/foa-decoder".into(),
        display_name: "FOA Decoder".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::ambisonics("foa")],
        outputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::audio("rear"),
        ],
        parameters: vec![
            param(PARAM_LAYOUT, "layout", "Layout", 0.0, 4.0, 0.0, "", true),
            param(PARAM_WIDTH, "width", "Width", 0.0, 2.0, 1.0, "", false),
            param(PARAM_MAX_RE, "maxRe", "Max-rE", 0.0, 1.0, 0.75, "", false),
            param(
                PARAM_GAIN_DB,
                "gainDb",
                "Gain",
                -24.0,
                12.0,
                0.0,
                "dB",
                false,
            ),
        ],
    })
}
impl CustomNodeFactory for FoaDecoderFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(FoaDecoderNode(
            crate::foa_decoder::FoaDecoder::new(sample_rate),
        )))
    }
}

// ---------------------------------------------------------------------------
// manifold/foa-mixer
// ---------------------------------------------------------------------------
struct FoaMixerNode(crate::foa_mixer::FoaMixer);
impl CustomNode for FoaMixerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let a = ctx.input_ambisonics(0);
        let b = ctx.input_ambisonics(1);
        let c = ctx.input_ambisonics(2);
        let d = ctx.input_ambisonics(3);
        let Some(output) = ctx.output_ambisonics(0) else {
            return;
        };
        self.0.process_planar([a, b, c, d], output);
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

pub struct FoaMixerFactory(CustomNodeSpec);
pub fn foa_mixer_factory() -> FoaMixerFactory {
    use crate::foa_mixer::*;
    FoaMixerFactory(CustomNodeSpec {
        type_id: "manifold/foa-mixer".into(),
        display_name: "FOA Mixer".into(),
        version: "1.0.0".into(),
        inputs: vec![
            CustomPortSpec::ambisonics("a"),
            CustomPortSpec::ambisonics("b"),
            CustomPortSpec::ambisonics("c"),
            CustomPortSpec::ambisonics("d"),
        ],
        outputs: vec![CustomPortSpec::ambisonics("foa")],
        parameters: vec![
            param(PARAM_GAIN_A, "gainA", "Bus A", 0.0, 2.0, 1.0, "", false),
            param(PARAM_GAIN_B, "gainB", "Bus B", 0.0, 2.0, 1.0, "", false),
            param(PARAM_GAIN_C, "gainC", "Bus C", 0.0, 2.0, 1.0, "", false),
            param(PARAM_GAIN_D, "gainD", "Bus D", 0.0, 2.0, 1.0, "", false),
            param(PARAM_MASTER, "master", "Master", 0.0, 2.0, 1.0, "", false),
        ],
    })
}
impl CustomNodeFactory for FoaMixerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(FoaMixerNode(crate::foa_mixer::FoaMixer::new(
            sample_rate,
        ))))
    }
}

// ---------------------------------------------------------------------------
// manifold/foa-reverb
// ---------------------------------------------------------------------------
struct FoaReverbNode(crate::foa_reverb::FoaReverb);
impl CustomNode for FoaReverbNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_ambisonics(0) else {
            return;
        };
        let Some(output) = ctx.output_ambisonics(0) else {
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
        Some(self.0.tail_samples())
    }
}

pub struct FoaReverbFactory(CustomNodeSpec);
pub fn foa_reverb_factory() -> FoaReverbFactory {
    use crate::foa_reverb::*;
    FoaReverbFactory(CustomNodeSpec {
        type_id: "manifold/foa-reverb".into(),
        display_name: "FOA Reverb".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::ambisonics("foa")],
        outputs: vec![CustomPortSpec::ambisonics("foa")],
        parameters: vec![
            param(PARAM_DECAY, "decay", "Decay", 0.2, 20.0, 2.8, "s", false),
            param(PARAM_SIZE, "size", "Size", 0.3, 3.0, 1.0, "x", false),
            param(
                PARAM_DAMPING,
                "damping",
                "Damping",
                600.0,
                18_000.0,
                6_500.0,
                "Hz",
                false,
            ),
            param(
                PARAM_DIFFUSION,
                "diffusion",
                "Diffusion",
                0.0,
                1.0,
                0.65,
                "",
                false,
            ),
            param(
                PARAM_EARLY_LEVEL,
                "earlyLevel",
                "Early",
                0.0,
                1.0,
                0.45,
                "",
                false,
            ),
            param(
                PARAM_TAIL_SWIRL,
                "tailSwirl",
                "Tail Swirl",
                -180.0,
                180.0,
                0.0,
                "deg/s",
                false,
            ),
            param(PARAM_MIX, "mix", "Mix", 0.0, 1.0, 0.4, "", false),
        ],
    })
}
impl CustomNodeFactory for FoaReverbFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(FoaReverbNode(crate::foa_reverb::FoaReverb::new(
            sample_rate,
        ))))
    }
}

// ---------------------------------------------------------------------------
// manifold/spatial-panner
// ---------------------------------------------------------------------------
struct SpatialPannerNode(crate::spatial_panner::SpatialPanner);
impl CustomNode for SpatialPannerNode {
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
}

pub struct SpatialPannerFactory(CustomNodeSpec);
pub fn spatial_panner_factory() -> SpatialPannerFactory {
    use crate::spatial_panner::*;
    SpatialPannerFactory(CustomNodeSpec {
        type_id: "manifold/spatial-panner".into(),
        display_name: "Spatial Panner".into(),
        version: "1.0.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("audio")],
        parameters: vec![
            param(
                PARAM_SP_AZIMUTH,
                "azimuth",
                "Azimuth",
                -180.0,
                180.0,
                0.0,
                "deg",
                false,
            ),
            param(
                PARAM_SP_ELEVATION,
                "elevation",
                "Elevation",
                -90.0,
                90.0,
                0.0,
                "deg",
                false,
            ),
            param(
                PARAM_SP_DISTANCE,
                "distance",
                "Distance",
                0.25,
                500.0,
                1.0,
                "m",
                false,
            ),
            param(
                PARAM_SP_ROLLOFF,
                "rolloff",
                "Rolloff",
                0.0,
                2.0,
                1.0,
                "",
                false,
            ),
            param(
                PARAM_SP_AIR,
                "airAbsorption",
                "Air Absorption",
                0.0,
                1.0,
                0.35,
                "",
                false,
            ),
            param(
                PARAM_SP_OCCLUSION,
                "occlusion",
                "Occlusion",
                0.0,
                1.0,
                0.0,
                "",
                false,
            ),
            param(
                PARAM_SP_DOPPLER,
                "doppler",
                "Doppler",
                0.0,
                1.0,
                0.0,
                "",
                false,
            ),
            param(
                PARAM_SP_BINAURAL,
                "binaural",
                "Binaural",
                0.0,
                1.0,
                1.0,
                "",
                false,
            ),
        ],
    })
}
impl CustomNodeFactory for SpatialPannerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(SpatialPannerNode(
            crate::spatial_panner::SpatialPanner::new(sample_rate, max_frames),
        )))
    }
}

pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(foa_encoder_factory())?;
    registry.register_or_match(foa_rotator_factory())?;
    registry.register_or_match(foa_binaural_factory())?;
    registry.register_or_match(foa_decoder_factory())?;
    registry.register_or_match(foa_mixer_factory())?;
    registry.register_or_match(foa_reverb_factory())?;
    registry.register_or_match(spatial_panner_factory())?;
    Ok(())
}

#[cfg(all(feature = "module", target_arch = "wasm32"))]
manifold_node::export_node_module!(
    crate::warm::warm(foa_encoder_factory),
    crate::warm::warm(foa_rotator_factory),
    crate::warm::warm(foa_binaural_factory),
    crate::warm::warm(foa_decoder_factory),
    crate::warm::warm(foa_mixer_factory),
    crate::warm::warm(foa_reverb_factory),
    crate::warm::warm(spatial_panner_factory),
);

#[cfg(all(feature = "module", not(target_arch = "wasm32")))]
manifold_node::export_node_module!(
    foa_encoder_factory,
    foa_rotator_factory,
    foa_binaural_factory,
    foa_decoder_factory,
    foa_mixer_factory,
    foa_reverb_factory,
    spatial_panner_factory,
);
