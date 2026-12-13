//! `manifold-node-v1` adapters for the spectral pack's pure audio nodes.
//!
//! Parameter IDs, ranges and defaults mirror `manifold-core`'s parameter
//! catalog so a graph authored against the built-in node runs unchanged when
//! the node is served from `manifold-spectral.wasm`.

use manifold_node::{
    resource, CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeRegistry,
};

use crate::biquad_filter::{self, LegacyFilter};
use crate::eq8::{self, Eq8};
use crate::fft_spectrum::FftSpectrum;
use crate::granulator::{self, Granulator};
use crate::spectrum_analyzer::SpectrumAnalyzer;
use crate::three_band_eq::{self, LegacyEq};

/// Number of log-spaced bins (20 Hz .. 20 kHz) the EQ8 node publishes as
/// meter bands 0..EQ8_RESPONSE_BINS, matching the built-in response query.
pub const EQ8_RESPONSE_BINS: usize = 64;

fn param(id: u32, name: &str, min: f32, max: f32, default: f32, discrete: bool) -> CustomParamSpec {
    let mut p = CustomParamSpec::float(id, name, name, min, max, default, "");
    p.discrete = discrete;
    p
}

fn stereo_spec(type_id: &str, display: &str, parameters: Vec<CustomParamSpec>) -> CustomNodeSpec {
    CustomNodeSpec {
        type_id: type_id.into(),
        display_name: display.into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters,
    }
}

/// Shared adapter for 1-in/1-out planar stereo kernels.
macro_rules! stereo_node {
    ($node:ident, $inner:ty, $factory:ident, $make:expr, meter = $meter:expr, target = $target:expr) => {
        struct $node($inner);
        impl CustomNode for $node {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                let Some(input) = ctx.input_audio(0) else { return; };
                let Some(output) = ctx.output_audio(0) else { return; };
                self.0.process_planar(input, output);
            }
            fn set_parameter(&mut self, id: u32, value: f32) -> bool { self.0.set_parameter(id, value) }
            fn parameter_target(&self, id: u32) -> Option<f32> { ($target)(&self.0, id) }
            fn meter(&self, band: usize) -> Option<f32> { ($meter)(&self.0, band) }
            fn reset(&mut self) { self.0.reset(); }
        }
        pub struct $factory(CustomNodeSpec);
        impl CustomNodeFactory for $factory {
            fn spec(&self) -> &CustomNodeSpec { &self.0 }
            fn prepare(&self, config: &CustomNodeConfig, sr: f32, max_frames: usize) -> Result<Box<dyn CustomNode>, GraphError> {
                let make: fn(&CustomNodeConfig, f32, usize) -> $inner = $make;
                Ok(Box::new($node(make(config, sr, max_frames))))
            }
        }
    };
}

fn no_meter<T>(_: &T, _: usize) -> Option<f32> { None }

stereo_node!(Eq8Node, Eq8, Eq8Factory,
    |_, sr, _| Eq8::new(sr, eq8::defaults()),
    meter = |eq: &Eq8, band: usize| {
        if band >= EQ8_RESPONSE_BINS { return None; }
        let frequency = 20.0 * 1000.0_f32.powf(band as f32 / (EQ8_RESPONSE_BINS - 1) as f32);
        eq.response_db_at(frequency)
    },
    target = |eq: &Eq8, id: u32| eq.control_snapshot().get(id as usize).copied());

pub fn eq8_factory() -> Eq8Factory {
    Eq8Factory(stereo_spec("manifold/eq8", "EQ8", vec![
            param(0, "band1Enabled", 0.0, 1.0, 0.0, true),
            param(1, "band1Curve", 0.0, 6.0, 1.0, true),
            param(2, "band1Frequency", 20.0, 20000.0, 60.0, false),
            param(3, "band1GainDb", -24.0, 24.0, 0.0, false),
            param(4, "band1Q", 0.1, 24.0, 1.0, false),
            param(5, "band2Enabled", 0.0, 1.0, 0.0, true),
            param(6, "band2Curve", 0.0, 6.0, 0.0, true),
            param(7, "band2Frequency", 20.0, 20000.0, 120.0, false),
            param(8, "band2GainDb", -24.0, 24.0, 0.0, false),
            param(9, "band2Q", 0.1, 24.0, 1.0, false),
            param(10, "band3Enabled", 0.0, 1.0, 0.0, true),
            param(11, "band3Curve", 0.0, 6.0, 0.0, true),
            param(12, "band3Frequency", 20.0, 20000.0, 250.0, false),
            param(13, "band3GainDb", -24.0, 24.0, 0.0, false),
            param(14, "band3Q", 0.1, 24.0, 1.0, false),
            param(15, "band4Enabled", 0.0, 1.0, 0.0, true),
            param(16, "band4Curve", 0.0, 6.0, 0.0, true),
            param(17, "band4Frequency", 20.0, 20000.0, 500.0, false),
            param(18, "band4GainDb", -24.0, 24.0, 0.0, false),
            param(19, "band4Q", 0.1, 24.0, 1.0, false),
            param(20, "band5Enabled", 0.0, 1.0, 0.0, true),
            param(21, "band5Curve", 0.0, 6.0, 0.0, true),
            param(22, "band5Frequency", 20.0, 20000.0, 1000.0, false),
            param(23, "band5GainDb", -24.0, 24.0, 0.0, false),
            param(24, "band5Q", 0.1, 24.0, 1.0, false),
            param(25, "band6Enabled", 0.0, 1.0, 0.0, true),
            param(26, "band6Curve", 0.0, 6.0, 0.0, true),
            param(27, "band6Frequency", 20.0, 20000.0, 2500.0, false),
            param(28, "band6GainDb", -24.0, 24.0, 0.0, false),
            param(29, "band6Q", 0.1, 24.0, 1.0, false),
            param(30, "band7Enabled", 0.0, 1.0, 0.0, true),
            param(31, "band7Curve", 0.0, 6.0, 0.0, true),
            param(32, "band7Frequency", 20.0, 20000.0, 6000.0, false),
            param(33, "band7GainDb", -24.0, 24.0, 0.0, false),
            param(34, "band7Q", 0.1, 24.0, 1.0, false),
            param(35, "band8Enabled", 0.0, 1.0, 0.0, true),
            param(36, "band8Curve", 0.0, 6.0, 2.0, true),
            param(37, "band8Frequency", 20.0, 20000.0, 12000.0, false),
            param(38, "band8GainDb", -24.0, 24.0, 0.0, false),
            param(39, "band8Q", 0.1, 24.0, 1.0, false),
            param(40, "outputDb", -24.0, 24.0, 0.0, false),
            param(41, "mix", 0.0, 1.0, 1.0, false),
    ]))
}

stereo_node!(LegacyFilterNode, LegacyFilter, LegacyFilterFactory,
    |_, sr, _| LegacyFilter::new(sr, biquad_filter::DEFAULTS),
    meter = no_meter::<LegacyFilter>,
    target = |f: &LegacyFilter, id: u32| f.target_parameter(id));

pub fn legacy_filter_factory() -> LegacyFilterFactory {
    LegacyFilterFactory(stereo_spec("manifold/legacy-filter", "Legacy Filter", vec![
            param(0, "cutoffHz", 20.0, 18000.0, 1400.0, false),
            param(1, "resonance", 0.0, 1.0, 0.1, false),
            param(2, "wetMix", 0.0, 1.0, 1.0, false),
    ]))
}

stereo_node!(ThreeBandEqNode, LegacyEq, ThreeBandEqFactory,
    |_, sr, _| LegacyEq::new(sr, three_band_eq::DEFAULTS),
    meter = no_meter::<LegacyEq>,
    target = |eq: &LegacyEq, id: u32| eq.target_parameter(id));

pub fn three_band_eq_factory() -> ThreeBandEqFactory {
    ThreeBandEqFactory(stereo_spec("manifold/three-band-eq", "Three Band EQ", vec![
            param(0, "lowGainDb", -24.0, 24.0, 0.0, false),
            param(1, "lowFrequencyHz", 20.0, 400.0, 120.0, false),
            param(2, "midGainDb", -24.0, 24.0, 0.0, false),
            param(3, "midFrequencyHz", 120.0, 8000.0, 1000.0, false),
            param(4, "midQ", 0.2, 12.0, 0.7, false),
            param(5, "highGainDb", -24.0, 24.0, 0.0, false),
            param(6, "highFrequencyHz", 2000.0, 16000.0, 8000.0, false),
            param(7, "outputDb", -24.0, 24.0, 0.0, false),
            param(8, "mix", 0.0, 1.0, 1.0, false),
    ]))
}

stereo_node!(SpectrumAnalyzerNode, SpectrumAnalyzer, SpectrumAnalyzerFactory,
    |c, sr, _| SpectrumAnalyzer::new(
        sr,
        c.get_f32("sensitivity").unwrap_or(1.0),
        c.get_f32("smoothing").unwrap_or(0.85),
        c.get_f32("floorDb").unwrap_or(-72.0),
    ),
    meter = |a: &SpectrumAnalyzer, band: usize| a.band(band),
    target = |a: &SpectrumAnalyzer, id: u32| a.target_parameter(id));

pub fn spectrum_analyzer_factory() -> SpectrumAnalyzerFactory {
    SpectrumAnalyzerFactory(stereo_spec("manifold/spectrum-analyzer", "Spectrum Analyzer", vec![
            param(0, "sensitivity", 0.1, 8.0, 1.0, false),
            param(1, "smoothing", 0.0, 0.999, 0.85, false),
            param(2, "floorDb", -96.0, -12.0, -72.0, false),
    ]))
}

stereo_node!(FftSpectrumNode, FftSpectrum, FftSpectrumFactory,
    |c, sr, _| FftSpectrum::new(
        sr,
        c.get_f32("smoothing").unwrap_or(0.45),
        c.get_f32("floorDb").unwrap_or(-72.0),
    ),
    meter = |a: &FftSpectrum, band: usize| a.meter(band),
    target = |a: &FftSpectrum, id: u32| a.target_parameter(id));

pub fn fft_spectrum_factory() -> FftSpectrumFactory {
    FftSpectrumFactory(stereo_spec("manifold/fft-spectrum", "FFT Spectrum", vec![
            param(0, "smoothing", 0.0, 0.99, 0.45, false),
            param(1, "floorDb", -96.0, -24.0, -72.0, false),
    ]))
}

/// Granulator: stateful — its source PCM arrives through the typed resource
/// port (`resource::STEREO_PCM`, slot 0) instead of a dedicated host ABI.
struct GranulatorNode(Granulator);
impl CustomNode for GranulatorNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else { return; };
        let Some(output) = ctx.output_audio(0) else { return; };
        self.0.process_planar(input, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool { self.0.set_parameter(id, value) }
    fn parameter_target(&self, id: u32) -> Option<f32> { self.0.target_parameter(id) }
    fn reset(&mut self) { self.0.reset(); }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if slot != 0 || kind != resource::STEREO_PCM || meta.len() != 1 {
            return false;
        }
        self.0.load_stereo(data.to_vec(), meta[0])
    }
}

pub struct GranulatorFactory(CustomNodeSpec);
impl CustomNodeFactory for GranulatorFactory {
    fn spec(&self) -> &CustomNodeSpec { &self.0 }
    fn prepare(&self, _config: &CustomNodeConfig, sr: f32, max_frames: usize) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(GranulatorNode(Granulator::new(sr, max_frames, granulator::DEFAULTS))))
    }
}

pub fn granulator_factory() -> GranulatorFactory {
    GranulatorFactory(stereo_spec("manifold/granulator", "Granulator", vec![
            param(0, "grainSize", 1.0, 500.0, 80.0, false),
            param(1, "density", 1.0, 100.0, 20.0, false),
            param(2, "position", 0.0, 1.0, 0.5, false),
            param(3, "pitch", -24.0, 24.0, 0.0, false),
            param(4, "spray", 0.0, 1.0, 0.2, false),
            param(5, "wetMix", 0.0, 1.0, 1.0, false),
            param(6, "freeze", 0.0, 1.0, 0.0, true),
            param(7, "envelope", 0.0, 4.0, 0.0, true),
            param(8, "enabled", 0.0, 1.0, 1.0, true),
            param(9, "regionStart", 0.0, 1.0, 0.0, false),
            param(10, "regionEnd", 0.0, 1.0, 1.0, false),
    ]))
}

/// Register every spectral pack node into a native `NodeRegistry`.
pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register(eq8_factory())?;
    registry.register(fft_spectrum_factory())?;
    registry.register(granulator_factory())?;
    registry.register(legacy_filter_factory())?;
    registry.register(spectrum_analyzer_factory())?;
    registry.register(three_band_eq_factory())?;
    Ok(())
}

#[cfg(feature = "module")]
manifold_node::export_node_module!(
    eq8_factory,
    fft_spectrum_factory,
    granulator_factory,
    legacy_filter_factory,
    spectrum_analyzer_factory,
    three_band_eq_factory,
);

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_node::node_abi::ModuleHost;

    fn host() -> ModuleHost {
        let mut host = ModuleHost::new();
        host.ensure_init(|r| register_all(r).unwrap());
        host
    }

    #[test]
    fn granulator_pack_node_plays_pcm_received_through_resource_port() {
        let mut host = host();
        let handle = host.create("manifold/granulator", "{}", 48_000.0, 128);
        assert_ne!(handle, 0);
        let frames = 4800;
        let total = 1 + frames * 2;
        let ptr = host.resource_buffer(total);
        let buf = unsafe { std::slice::from_raw_parts_mut(ptr, total) };
        buf[0] = 48_000.0;
        for i in 0..frames {
            let v = (i as f32 * 0.05).sin() * 0.5;
            buf[1 + i] = v;
            buf[1 + frames + i] = v;
        }
        assert_eq!(host.receive_resource(handle, 0, resource::STEREO_PCM, 1, frames * 2), 1);
        // A wrong kind is rejected rather than misinterpreted.
        assert_eq!(host.receive_resource(handle, 0, 99, 1, frames * 2), 0);
        let mut energy = 0.0_f32;
        for _ in 0..40 {
            assert_eq!(host.process(handle, 128), 1);
            let out = unsafe { std::slice::from_raw_parts(host.output_ptr(handle, 0, 0), 128) };
            energy += out.iter().map(|s| s * s).sum::<f32>();
        }
        assert!(energy > 1e-3, "granulator produced no audio from uploaded PCM ({energy})");
    }

    #[test]
    fn eq8_pack_node_publishes_response_curve_as_meter_bins() {
        let mut host = host();
        let handle = host.create("manifold/eq8", "{}", 48_000.0, 128);
        assert_ne!(handle, 0);
        assert!(host.meter(handle, 0).is_finite());
        assert!(host.meter(handle, EQ8_RESPONSE_BINS - 1).is_finite());
        assert!(host.meter(handle, EQ8_RESPONSE_BINS).is_nan());
    }
}
