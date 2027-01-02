//! `manifold-node-v1` adapters for the spectral pack's pure audio nodes.
//!
//! Parameter IDs, ranges and defaults mirror `manifold-core`'s parameter
//! catalog so a graph authored against the built-in node runs unchanged when
//! the node is served from `manifold-spectral.wasm`.

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, GraphError, NodeCapabilities, NodeRegistry,
    PARTIALS_BLOCK_FLOATS, resource,
};

/// Filter history survives identity-matched live edits (`eq8`).
pub const LIVE_STATE_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    transfers_live_state: true,
    ..NodeCapabilities::NONE
};

/// `granulator`: granulates an embedded PCM asset (or its live input ring).
pub const GRANULATOR_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    accepts_pcm_asset: true,
    transfers_state: true,
    supports_atomic_parameter_commit: true,
    ..NodeCapabilities::NONE
};

/// `phase-vocoder`: analysis history carries across swaps of equal latency.
pub const PHASE_VOCODER_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    transfers_state: true,
    ..NodeCapabilities::NONE
};

/// `sine-bank`: one partial-set target (slot 0).
pub const SINE_BANK_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    partial_target_slots: 1,
    transfers_state: true,
    ..NodeCapabilities::NONE
};

/// `partial-set`: one partial-set target (slot 0).
pub const PARTIAL_SET_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    partial_target_slots: 1,
    ..NodeCapabilities::NONE
};

/// `temporal-resynth`: one partial-set target per temporal frame.
pub const TEMPORAL_RESYNTH_CAPABILITIES: NodeCapabilities = NodeCapabilities {
    partial_target_slots: crate::temporal_partials::MAX_TEMPORAL_FRAMES as u8,
    ..NodeCapabilities::NONE
};

use crate::eq8::{self, Eq8};
use crate::fft_spectrum::FftSpectrum;
use crate::granulator::{self, Granulator};
use crate::partial_nodes::{
    self, PartialDrive, PartialMorph, PartialShape, PartialSource, TemporalResynth,
};
use crate::phase_vocoder::{self, PhaseVocoder};
use crate::sine_bank::{self, MAX_PARTIALS, Partial, PartialSet, SineBank};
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
        struct $node($inner, u32);
        impl CustomNode for $node {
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
                ($target)(&self.0, id)
            }
            fn meter(&self, band: usize) -> Option<f32> {
                ($meter)(&self.0, band)
            }
            fn reset(&mut self) {
                self.0.reset();
            }
            fn tail_samples(&self) -> Option<u32> {
                Some(self.1)
            }
        }
        pub struct $factory(CustomNodeSpec);
        impl CustomNodeFactory for $factory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                config: &CustomNodeConfig,
                sr: f32,
                max_frames: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                let make: fn(&CustomNodeConfig, f32, usize) -> $inner = $make;
                Ok(Box::new($node(
                    make(config, sr, max_frames),
                    (sr.max(1.0) * 0.5).ceil() as u32,
                )))
            }
        }
    };
    // Same adapter, marked `always_active` so side-branch analyzers/meters are never pruned.
    ($node:ident, $inner:ty, $factory:ident, $make:expr, meter = $meter:expr, target = $target:expr, always_active = true) => {
        struct $node($inner);
        impl CustomNode for $node {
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
                ($target)(&self.0, id)
            }
            fn meter(&self, band: usize) -> Option<f32> {
                ($meter)(&self.0, band)
            }
            fn reset(&mut self) {
                self.0.reset();
            }
        }
        pub struct $factory(CustomNodeSpec);
        impl CustomNodeFactory for $factory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn always_active(&self) -> bool {
                true
            }
            fn prepare(
                &self,
                config: &CustomNodeConfig,
                sr: f32,
                max_frames: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                let make: fn(&CustomNodeConfig, f32, usize) -> $inner = $make;
                Ok(Box::new($node(make(config, sr, max_frames))))
            }
        }
    };
    // Same adapter, plus identity-matched live-edit carry of the filter history.
    ($node:ident, $inner:ty, $factory:ident, $make:expr, meter = $meter:expr, target = $target:expr, live = $live:expr) => {
        struct $node($inner, u32);
        impl CustomNode for $node {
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
                ($target)(&self.0, id)
            }
            fn meter(&self, band: usize) -> Option<f32> {
                ($meter)(&self.0, band)
            }
            fn reset(&mut self) {
                self.0.reset();
            }
            fn tail_samples(&self) -> Option<u32> {
                Some(self.1)
            }
            fn transfer_state_from(
                &mut self,
                previous: &mut dyn CustomNode,
                _meta: &[f32],
            ) -> bool {
                let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>())
                else {
                    return false;
                };
                let live: fn(&mut $inner, &$inner) -> bool = $live;
                live(&mut self.0, &prev.0)
            }
            fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
                Some(self)
            }
        }
        pub struct $factory(CustomNodeSpec);
        impl CustomNodeFactory for $factory {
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
                let make: fn(&CustomNodeConfig, f32, usize) -> $inner = $make;
                Ok(Box::new($node(
                    make(config, sr, max_frames),
                    ((sr.max(1.0) * 0.5).ceil() as u32),
                )))
            }
        }
    };
}

fn no_meter<T>(_: &T, _: usize) -> Option<f32> {
    None
}

stereo_node!(
    Eq8Node,
    Eq8,
    Eq8Factory,
    |_, sr, _| Eq8::new(sr, eq8::defaults()),
    meter = |eq: &Eq8, band: usize| {
        if band >= EQ8_RESPONSE_BINS {
            return None;
        }
        let frequency = 20.0 * 1000.0_f32.powf(band as f32 / (EQ8_RESPONSE_BINS - 1) as f32);
        eq.response_db_at(frequency)
    },
    target = |eq: &Eq8, id: u32| eq.control_snapshot().get(id as usize).copied(),
    live = |next: &mut Eq8, old: &Eq8| next.transfer_processing_state_from(old)
);

pub fn eq8_factory() -> Eq8Factory {
    Eq8Factory(stereo_spec(
        "manifold/eq8",
        "EQ8",
        vec![
            param(0, "band1Enabled", 0.0, 1.0, 0.0, true),
            param(1, "band1Curve", 0.0, 7.0, 1.0, true),
            param(2, "band1Frequency", 20.0, 20000.0, 60.0, false),
            param(3, "band1GainDb", -24.0, 24.0, 0.0, false),
            param(4, "band1Q", 0.1, 24.0, 1.0, false),
            param(5, "band2Enabled", 0.0, 1.0, 0.0, true),
            param(6, "band2Curve", 0.0, 7.0, 0.0, true),
            param(7, "band2Frequency", 20.0, 20000.0, 120.0, false),
            param(8, "band2GainDb", -24.0, 24.0, 0.0, false),
            param(9, "band2Q", 0.1, 24.0, 1.0, false),
            param(10, "band3Enabled", 0.0, 1.0, 0.0, true),
            param(11, "band3Curve", 0.0, 7.0, 0.0, true),
            param(12, "band3Frequency", 20.0, 20000.0, 250.0, false),
            param(13, "band3GainDb", -24.0, 24.0, 0.0, false),
            param(14, "band3Q", 0.1, 24.0, 1.0, false),
            param(15, "band4Enabled", 0.0, 1.0, 0.0, true),
            param(16, "band4Curve", 0.0, 7.0, 0.0, true),
            param(17, "band4Frequency", 20.0, 20000.0, 500.0, false),
            param(18, "band4GainDb", -24.0, 24.0, 0.0, false),
            param(19, "band4Q", 0.1, 24.0, 1.0, false),
            param(20, "band5Enabled", 0.0, 1.0, 0.0, true),
            param(21, "band5Curve", 0.0, 7.0, 0.0, true),
            param(22, "band5Frequency", 20.0, 20000.0, 1000.0, false),
            param(23, "band5GainDb", -24.0, 24.0, 0.0, false),
            param(24, "band5Q", 0.1, 24.0, 1.0, false),
            param(25, "band6Enabled", 0.0, 1.0, 0.0, true),
            param(26, "band6Curve", 0.0, 7.0, 0.0, true),
            param(27, "band6Frequency", 20.0, 20000.0, 2500.0, false),
            param(28, "band6GainDb", -24.0, 24.0, 0.0, false),
            param(29, "band6Q", 0.1, 24.0, 1.0, false),
            param(30, "band7Enabled", 0.0, 1.0, 0.0, true),
            param(31, "band7Curve", 0.0, 7.0, 0.0, true),
            param(32, "band7Frequency", 20.0, 20000.0, 6000.0, false),
            param(33, "band7GainDb", -24.0, 24.0, 0.0, false),
            param(34, "band7Q", 0.1, 24.0, 1.0, false),
            param(35, "band8Enabled", 0.0, 1.0, 0.0, true),
            param(36, "band8Curve", 0.0, 7.0, 2.0, true),
            param(37, "band8Frequency", 20.0, 20000.0, 12000.0, false),
            param(38, "band8GainDb", -24.0, 24.0, 0.0, false),
            param(39, "band8Q", 0.1, 24.0, 1.0, false),
            param(40, "outputDb", -24.0, 24.0, 0.0, false),
            param(41, "mix", 0.0, 1.0, 1.0, false),
            param(42, "band1Placement", 0.0, 4.0, 0.0, true),
            param(43, "band2Placement", 0.0, 4.0, 0.0, true),
            param(44, "band3Placement", 0.0, 4.0, 0.0, true),
            param(45, "band4Placement", 0.0, 4.0, 0.0, true),
            param(46, "band5Placement", 0.0, 4.0, 0.0, true),
            param(47, "band6Placement", 0.0, 4.0, 0.0, true),
            param(48, "band7Placement", 0.0, 4.0, 0.0, true),
            param(49, "band8Placement", 0.0, 4.0, 0.0, true),
            param(50, "band1Slope", 0.0, 2.0, 0.0, true),
            param(51, "band2Slope", 0.0, 2.0, 0.0, true),
            param(52, "band3Slope", 0.0, 2.0, 0.0, true),
            param(53, "band4Slope", 0.0, 2.0, 0.0, true),
            param(54, "band5Slope", 0.0, 2.0, 0.0, true),
            param(55, "band6Slope", 0.0, 2.0, 0.0, true),
            param(56, "band7Slope", 0.0, 2.0, 0.0, true),
            param(57, "band8Slope", 0.0, 2.0, 0.0, true),
        ],
    ))
}

stereo_node!(
    ThreeBandEqNode,
    LegacyEq,
    ThreeBandEqFactory,
    |_, sr, _| LegacyEq::new(sr, three_band_eq::DEFAULTS),
    meter = no_meter::<LegacyEq>,
    target = |eq: &LegacyEq, id: u32| eq.target_parameter(id)
);

pub fn three_band_eq_factory() -> ThreeBandEqFactory {
    ThreeBandEqFactory(stereo_spec(
        "manifold/three-band-eq",
        "Three Band EQ",
        vec![
            param(0, "lowGainDb", -24.0, 24.0, 0.0, false),
            param(1, "lowFrequencyHz", 20.0, 400.0, 120.0, false),
            param(2, "midGainDb", -24.0, 24.0, 0.0, false),
            param(3, "midFrequencyHz", 120.0, 8000.0, 1000.0, false),
            param(4, "midQ", 0.2, 12.0, 0.7, false),
            param(5, "highGainDb", -24.0, 24.0, 0.0, false),
            param(6, "highFrequencyHz", 2000.0, 16000.0, 8000.0, false),
            param(7, "outputDb", -24.0, 24.0, 0.0, false),
            param(8, "mix", 0.0, 1.0, 1.0, false),
        ],
    ))
}

stereo_node!(
    SpectrumAnalyzerNode,
    SpectrumAnalyzer,
    SpectrumAnalyzerFactory,
    |c, sr, _| SpectrumAnalyzer::new(
        sr,
        c.get_f32("sensitivity").unwrap_or(1.0),
        c.get_f32("smoothing").unwrap_or(0.85),
        c.get_f32("floorDb").unwrap_or(-72.0),
    ),
    meter = |a: &SpectrumAnalyzer, band: usize| a.band(band),
    target = |a: &SpectrumAnalyzer, id: u32| a.target_parameter(id),
    always_active = true
);

pub fn spectrum_analyzer_factory() -> SpectrumAnalyzerFactory {
    SpectrumAnalyzerFactory(stereo_spec(
        "manifold/spectrum-analyzer",
        "Spectrum Analyzer",
        vec![
            param(0, "sensitivity", 0.1, 8.0, 1.0, false),
            param(1, "smoothing", 0.0, 0.999, 0.85, false),
            param(2, "floorDb", -96.0, -12.0, -72.0, false),
        ],
    ))
}

stereo_node!(
    FftSpectrumNode,
    FftSpectrum,
    FftSpectrumFactory,
    |c, sr, _| FftSpectrum::new(
        sr,
        c.get_f32("smoothing").unwrap_or(0.45),
        c.get_f32("floorDb").unwrap_or(-72.0),
    ),
    meter = |a: &FftSpectrum, band: usize| a.meter(band),
    target = |a: &FftSpectrum, id: u32| a.target_parameter(id),
    always_active = true
);

pub fn fft_spectrum_factory() -> FftSpectrumFactory {
    FftSpectrumFactory(stereo_spec(
        "manifold/fft-spectrum",
        "FFT Spectrum",
        vec![
            param(0, "smoothing", 0.0, 0.99, 0.45, false),
            param(1, "floorDb", -96.0, -24.0, -72.0, false),
        ],
    ))
}

/// Granulator: stateful — its source PCM arrives through the typed resource
/// port (`resource::STEREO_PCM`, slot 0) instead of a dedicated host ABI.
struct GranulatorNode {
    gran: Granulator,
    activity_buf: Vec<f32>,
}
impl CustomNode for GranulatorNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let trigger = ctx.connected_input_control(1);
        let need_activity = ctx.output_count() > 1;
        let act = if need_activity {
            self.activity_buf.get_mut(..frames)
        } else {
            None
        };
        {
            let Some(output) = ctx.output_audio(0) else {
                return;
            };
            self.gran
                .process_planar_with_trigger(input, trigger, output, act);
        }
        if need_activity
            && let (Some(dst), Some(src)) = (ctx.output_control(1), self.activity_buf.get(..frames))
        {
            let n = dst.len().min(src.len());
            dst[..n].copy_from_slice(&src[..n]);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.gran.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.gran.target_parameter(id)
    }
    fn reset(&mut self) {
        self.gran.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if slot != 0 || kind != resource::STEREO_PCM || meta.len() != 1 {
            return false;
        }
        self.gran.load_stereo(data.to_vec(), meta[0])
    }
    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        if slot != 0 || kind != resource::STEREO_PCM {
            return None;
        }
        let source = self.gran.shared_source()?;
        let samples = source.as_interleaved();
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((1, samples.len()));
        }
        let meta_written = if !meta_out.is_empty() {
            meta_out[0] = source.sample_rate();
            1
        } else {
            0
        };
        let start = (offset as usize).min(samples.len());
        let count = (samples.len() - start).min(data_out.len());
        data_out[..count].copy_from_slice(&samples[start..start + count]);
        Some((meta_written, count))
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        self.gran.transfer_owned_history(&mut prev.gran)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct GranulatorFactory(CustomNodeSpec);
impl CustomNodeFactory for GranulatorFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        GRANULATOR_CAPABILITIES
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn presentation_spec(&self) -> Option<&'static manifold_node::DevicePresentationSpec> {
        Some(&crate::presentation::GRANULATOR_PRESENTATION)
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let seed = config.get_f32("resetSeed").unwrap_or(0.0);
        let immediate = config.get_f32("immediateFirstGrain").unwrap_or(0.0);
        // Zero is the legacy continuous stream. Positive seeds are exactly
        // representable through both positional f32 and named config paths.
        let behavior = granulator::GranulatorBehavior {
            reset_seed: (seed.fract() == 0.0 && (1.0..=16_777_215.0).contains(&seed))
                .then_some(seed as u64),
            immediate_first_grain: immediate == 1.0,
        };
        Ok(Box::new(GranulatorNode {
            gran: Granulator::new(sr, max_frames, granulator::DEFAULTS).with_behavior(behavior),
            activity_buf: vec![0.0; max_frames],
        }))
    }
}

pub fn granulator_factory() -> GranulatorFactory {
    GranulatorFactory(CustomNodeSpec {
        type_id: "manifold/granulator".into(),
        display_name: "Granulator".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("trigger"),
        ],
        outputs: vec![
            CustomPortSpec::audio("out"),
            CustomPortSpec::control("cloudActivity"),
        ],
        parameters: vec![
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
            param(11, "triggerMode", 0.0, 3.0, 0.0, true),
        ],
    })
}

// The revision occupies one f32. Skip zero at the 24-bit boundary rather
// than publishing 1 for two consecutive changes.
fn advance_revision(rev: &mut u32) {
    *rev = if *rev >= 0x00ff_ffff { 1 } else { *rev + 1 };
}

/// Pack a [`PartialSet`] into the fixed `PARTIALS_BLOCK_FLOATS` wire slice.
fn pack_partial_set(set: &PartialSet, revision: u32, out: &mut [f32]) {
    if out.len() < PARTIALS_BLOCK_FLOATS {
        return;
    }
    out[0] = (revision & 0x00FF_FFFF).max(1) as f32;
    let count = set.count.min(MAX_PARTIALS);
    out[1] = count as f32;
    out[2] = set.fundamental;
    for (i, p) in set.partials.iter().enumerate().take(count) {
        let base = 3 + i * 4;
        out[base] = p.frequency;
        out[base + 1] = p.amplitude;
        out[base + 2] = p.phase;
        out[base + 3] = p.decay_rate;
    }
    out[3 + count * 4..PARTIALS_BLOCK_FLOATS].fill(0.0);
}

fn unpack_partial_set(buf: &[f32]) -> Option<(u32, PartialSet)> {
    // A NaN revision marker is as invalid as a non-positive one.
    if buf.len() < PARTIALS_BLOCK_FLOATS || buf[0].is_nan() || buf[0] <= 0.0 {
        return None;
    }
    let rev = buf[0] as u32;
    let count = buf[1].round().clamp(0.0, MAX_PARTIALS as f32) as usize;
    let fundamental = if buf[2].is_finite() && buf[2] > 0.0 {
        buf[2]
    } else {
        440.0
    };
    let mut set = PartialSet {
        fundamental,
        count,
        partials: [Partial::default(); MAX_PARTIALS],
    };
    for (i, partial) in set.partials.iter_mut().enumerate().take(count) {
        let base = 3 + i * 4;
        *partial = Partial {
            frequency: buf[base],
            amplitude: buf[base + 1],
            phase: buf[base + 2],
            decay_rate: buf[base + 3],
        };
    }
    Some((rev, set))
}

fn parse_partial_resource(meta: &[f32], data: &[f32]) -> Option<PartialSet> {
    if meta.is_empty() || !meta[0].is_finite() || meta[0] <= 0.0 || !data.len().is_multiple_of(4) {
        return None;
    }
    let count = data.len() / 4;
    if count > MAX_PARTIALS {
        return None;
    }
    let mut set = PartialSet {
        fundamental: meta[0],
        count,
        partials: [Partial::default(); MAX_PARTIALS],
    };
    for i in 0..count {
        set.partials[i] = Partial {
            frequency: data[i * 4],
            amplitude: data[i * 4 + 1],
            phase: data[i * 4 + 2],
            decay_rate: data[i * 4 + 3],
        };
    }
    set.validate().then_some(set)
}

// ---- Phase Vocoder ----
struct PhaseVocoderNode(PhaseVocoder);
impl CustomNode for PhaseVocoderNode {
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
        (id < phase_vocoder::PARAM_COUNT as u32).then(|| self.0.target_parameter(id as usize))
    }
    fn meter(&self, band: usize) -> Option<f32> {
        (band <= 3).then(|| self.0.target_parameter(band))
    }
    fn reset(&mut self) {
        self.0.reset();
    }
    fn latency_samples(&self) -> usize {
        self.0.latency_samples()
    }
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        if self.0.latency_samples() != prev.0.latency_samples() {
            return false;
        }
        self.0.transfer_owned_history(&mut prev.0)
    }
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

pub struct PhaseVocoderFactory(CustomNodeSpec);
impl CustomNodeFactory for PhaseVocoderFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        PHASE_VOCODER_CAPABILITIES
    }
    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let mut params = phase_vocoder::DEFAULTS;
        if let Some(order) = config.get_f32("fftOrder") {
            let _ = phase_vocoder::set_value(&mut params, 4, order);
        }
        Ok(Box::new(PhaseVocoderNode(PhaseVocoder::new(sr, params))))
    }
}

pub fn phase_vocoder_factory() -> PhaseVocoderFactory {
    PhaseVocoderFactory(stereo_spec(
        "manifold/phase-vocoder",
        "Phase Vocoder",
        vec![
            param(0, "mode", 0.0, 1.0, 0.0, true),
            param(1, "pitchSemitones", -24.0, 24.0, 0.0, false),
            param(2, "timeStretch", 0.25, 4.0, 1.0, false),
            param(3, "wetMix", 0.0, 1.0, 0.0, false),
            param(4, "fftOrder", 9.0, 12.0, 11.0, true),
            param(5, "formantPreserve", 0.0, 1.0, 0.0, false),
        ],
    ))
}

// ---- Sine Bank ----
struct SineBankNode {
    bank: SineBank,
    seen_rev: u32,
}
impl CustomNode for SineBankNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        if let Some(buf) = ctx.input_partials(1)
            && let Some((rev, set)) = unpack_partial_set(buf)
            && rev != self.seen_rev
        {
            self.seen_rev = rev;
            self.bank.load_partials(set);
        }
        self.bank.set_quality_tier(ctx.quality_tier());
        let sync = ctx.input_audio(0).map(|[l, _]| l);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.bank.process_planar(sync, output);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.bank.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.bank.target_parameter(id)
    }
    fn reset(&mut self) {
        self.seen_rev = 0;
        self.bank.reset();
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if slot != 0 || kind != resource::PARTIAL_SET {
            return false;
        }
        let Some(set) = parse_partial_resource(meta, data) else {
            return false;
        };
        self.bank.load_partials(set)
    }
}

pub struct SineBankFactory(CustomNodeSpec);
impl CustomNodeFactory for SineBankFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        SINE_BANK_CAPABILITIES
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let mut bank = SineBank::new(sr, sine_bank::DEFAULTS);
        let mut set = PartialSet {
            count: 1,
            ..PartialSet::default()
        };
        set.partials[0] = Partial {
            frequency: 440.0,
            amplitude: 1.0,
            phase: 0.0,
            decay_rate: 0.0,
        };
        bank.load_partials(set);
        Ok(Box::new(SineBankNode { bank, seen_rev: 0 }))
    }
}

pub fn sine_bank_factory() -> SineBankFactory {
    SineBankFactory(CustomNodeSpec {
        type_id: "manifold/sine-bank".into(),
        display_name: "Sine Bank".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("sync"),
            CustomPortSpec::partials("partials"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "frequency", 1.0, 20000.0, 440.0, false),
            param(1, "amplitude", 0.0, 1.0, 0.8, false),
            param(2, "enabled", 0.0, 1.0, 1.0, true),
            param(3, "stereoSpread", 0.0, 1.0, 0.0, false),
            param(4, "unison", 1.0, 8.0, 1.0, true),
            param(5, "detuneCents", 0.0, 100.0, 0.0, false),
            param(6, "drive", 0.0, 20.0, 0.0, false),
            param(7, "driveShape", 0.0, 3.0, 0.0, true),
            param(8, "driveBias", -1.0, 1.0, 0.0, false),
            param(9, "driveMix", 0.0, 1.0, 1.0, false),
            param(10, "sync", 0.0, 1.0, 0.0, true),
        ],
    })
}

// ---- Partial Set Source ----
struct PartialSetNode {
    inner: PartialSource,
    rev: u32,
}
impl CustomNode for PartialSetNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(out) = ctx.output_partials(0) else {
            return;
        };
        pack_partial_set(&self.inner.output(), self.rev, out);
    }
    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }
    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if slot != 0 || kind != resource::PARTIAL_SET {
            return false;
        }
        let Some(set) = parse_partial_resource(meta, data) else {
            return false;
        };
        if self.inner.load(set) {
            advance_revision(&mut self.rev);
            true
        } else {
            false
        }
    }
}

pub struct PartialSetFactory(CustomNodeSpec);
impl CustomNodeFactory for PartialSetFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        PARTIAL_SET_CAPABILITIES
    }
    fn prepare(
        &self,
        _c: &CustomNodeConfig,
        _sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(PartialSetNode {
            inner: PartialSource::new(),
            rev: 1,
        }))
    }
}

pub fn partial_set_factory() -> PartialSetFactory {
    PartialSetFactory(CustomNodeSpec {
        type_id: "manifold/partial-set".into(),
        display_name: "Partial Set".into(),
        version: "0.1.0".into(),
        inputs: vec![],
        outputs: vec![CustomPortSpec::partials("out")],
        parameters: vec![],
    })
}

// ---- Partial Shape ----
struct PartialShapeNode {
    inner: PartialShape,
    rev: u32,
    sources: [u32; 2],
}
impl CustomNode for PartialShapeNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let input = ctx.input_partials(0).and_then(unpack_partial_set);
        let sources = [input.as_ref().map_or(0, |p| p.0), 0];
        if self.sources != sources {
            self.sources = sources;
            advance_revision(&mut self.rev);
        }
        let result = self.inner.process(input.as_ref().map(|p| &p.1));
        let Some(out) = ctx.output_partials(0) else {
            return;
        };
        pack_partial_set(&result, self.rev, out);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let ok = self.inner.set_parameter(id, value);
        if ok {
            advance_revision(&mut self.rev);
        }
        ok
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
}

pub struct PartialShapeFactory(CustomNodeSpec);
impl CustomNodeFactory for PartialShapeFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _c: &CustomNodeConfig,
        _sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(PartialShapeNode {
            inner: PartialShape::new(partial_nodes::SHAPE_DEFAULTS),
            rev: 1,
            sources: [0; 2],
        }))
    }
}

pub fn partial_shape_factory() -> PartialShapeFactory {
    PartialShapeFactory(CustomNodeSpec {
        type_id: "manifold/partial-shape".into(),
        display_name: "Partial Shape".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::partials("partials")],
        outputs: vec![CustomPortSpec::partials("out")],
        parameters: vec![
            param(0, "stretch", 0.0, 1.0, 0.0, false),
            param(1, "tilt", 0.0, 2.0, 0.0, true),
            param(2, "normalize", 0.0, 1.0, 0.0, true),
        ],
    })
}

// ---- Partial Drive ----
struct PartialDriveNode {
    inner: PartialDrive,
    rev: u32,
    sources: [u32; 2],
}
impl CustomNode for PartialDriveNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let input = ctx.input_partials(0).and_then(unpack_partial_set);
        let sources = [input.as_ref().map_or(0, |p| p.0), 0];
        if self.sources != sources {
            self.sources = sources;
            advance_revision(&mut self.rev);
        }
        let result = self.inner.process(input.as_ref().map(|p| &p.1));
        let Some(out) = ctx.output_partials(0) else {
            return;
        };
        pack_partial_set(&result, self.rev, out);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let ok = self.inner.set_parameter(id, value);
        if ok {
            advance_revision(&mut self.rev);
        }
        ok
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
}

pub struct PartialDriveFactory(CustomNodeSpec);
impl CustomNodeFactory for PartialDriveFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _c: &CustomNodeConfig,
        _sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(PartialDriveNode {
            inner: PartialDrive::new(partial_nodes::DRIVE_DEFAULTS),
            rev: 1,
            sources: [0; 2],
        }))
    }
}

pub fn partial_drive_factory() -> PartialDriveFactory {
    PartialDriveFactory(CustomNodeSpec {
        type_id: "manifold/partial-drive".into(),
        display_name: "Partial Drive".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::partials("partials")],
        outputs: vec![CustomPortSpec::partials("out")],
        parameters: vec![
            param(0, "waveform", 0.0, 7.0, 1.0, true),
            param(1, "pulseWidth", 0.0, 1.0, 0.5, false),
        ],
    })
}

// ---- Partial Morph ----
struct PartialMorphNode {
    inner: PartialMorph,
    rev: u32,
    sources: [u32; 2],
}
impl CustomNode for PartialMorphNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let a = ctx.input_partials(0).and_then(unpack_partial_set);
        let b = ctx.input_partials(1).and_then(unpack_partial_set);
        let sources = [a.as_ref().map_or(0, |p| p.0), b.as_ref().map_or(0, |p| p.0)];
        if self.sources != sources {
            self.sources = sources;
            advance_revision(&mut self.rev);
        }
        let result = self
            .inner
            .process(a.as_ref().map(|p| &p.1), b.as_ref().map(|p| &p.1));
        let Some(out) = ctx.output_partials(0) else {
            return;
        };
        pack_partial_set(&result, self.rev, out);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let ok = self.inner.set_parameter(id, value);
        if ok {
            advance_revision(&mut self.rev);
        }
        ok
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
}

pub struct PartialMorphFactory(CustomNodeSpec);
impl CustomNodeFactory for PartialMorphFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _c: &CustomNodeConfig,
        _sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(PartialMorphNode {
            inner: PartialMorph::new(partial_nodes::MORPH_DEFAULTS),
            rev: 1,
            sources: [0; 2],
        }))
    }
}

pub fn partial_morph_factory() -> PartialMorphFactory {
    PartialMorphFactory(CustomNodeSpec {
        type_id: "manifold/partial-morph".into(),
        display_name: "Partial Morph".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::partials("a"), CustomPortSpec::partials("b")],
        outputs: vec![CustomPortSpec::partials("out")],
        parameters: vec![
            param(0, "position", 0.0, 1.0, 0.0, false),
            param(1, "depth", 0.0, 1.0, 1.0, false),
            param(2, "curve", 0.0, 2.0, 0.0, true),
        ],
    })
}

// ---- Temporal Resynth ----
struct TemporalResynthNode {
    inner: TemporalResynth,
    rev: u32,
    sources: [u32; 2],
}
impl CustomNode for TemporalResynthNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let pos = ctx
            .input_control(0)
            .and_then(|c| c.first().copied())
            .unwrap_or(0.0);
        let sources = [pos.to_bits(), 0];
        if self.sources != sources {
            self.sources = sources;
            advance_revision(&mut self.rev);
        }
        let result = self.inner.process(pos);
        let Some(out) = ctx.output_partials(0) else {
            return;
        };
        pack_partial_set(&result, self.rev, out);
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let ok = self.inner.set_parameter(id, value);
        if ok {
            advance_revision(&mut self.rev);
        }
        ok
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.target_parameter(id)
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if kind != resource::PARTIAL_SET {
            return false;
        }
        let Some(set) = parse_partial_resource(meta, data) else {
            return false;
        };
        if self.inner.load_frame(slot as usize, set) {
            advance_revision(&mut self.rev);
            true
        } else {
            false
        }
    }
    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode == 1 && args.is_empty() {
            self.inner.clear();
            advance_revision(&mut self.rev);
            true
        } else {
            false
        }
    }
}

pub struct TemporalResynthFactory(CustomNodeSpec);
impl CustomNodeFactory for TemporalResynthFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        TEMPORAL_RESYNTH_CAPABILITIES
    }
    fn prepare(
        &self,
        _c: &CustomNodeConfig,
        _sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(TemporalResynthNode {
            inner: TemporalResynth::new(partial_nodes::TEMPORAL_DEFAULTS),
            rev: 1,
            sources: [0; 2],
        }))
    }
}

pub fn temporal_resynth_factory() -> TemporalResynthFactory {
    TemporalResynthFactory(CustomNodeSpec {
        type_id: "manifold/temporal-resynth".into(),
        display_name: "Temporal Resynth".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::control("position")],
        outputs: vec![CustomPortSpec::partials("out")],
        parameters: vec![
            param(0, "smooth", 0.0, 1.0, 0.5, false),
            param(1, "contrast", 0.0, 2.0, 1.0, false),
            param(2, "speed", 0.0, 64.0, 1.0, false),
        ],
    })
}

// Keep the partial table and renderer together. A partials wire transports
// one observation per graph call and cannot represent an interior scan tick.
const SCAN_PERIOD: usize = 16;
struct ScannedBank {
    table: TemporalResynth,
    bank: SineBank,
    remaining: usize,
}
impl ScannedBank {
    fn render(
        &mut self,
        position: Option<&[f32]>,
        sync: Option<&[f32]>,
        [left, right]: [&mut [f32]; 2],
    ) {
        let mut offset = 0;
        while offset < left.len() {
            if self.remaining == 0 {
                let pos = position.and_then(|p| p.get(offset)).copied().unwrap_or(0.);
                self.bank.load_partials(self.table.process(pos));
                self.remaining = SCAN_PERIOD;
            }
            let len = self.remaining.min(left.len() - offset);
            let end = offset + len;
            self.bank.process_planar(
                sync.map(|s| &s[offset..end]),
                [&mut left[offset..end], &mut right[offset..end]],
            );
            self.remaining -= len;
            offset = end;
        }
    }
}
impl CustomNode for ScannedBank {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let position = ctx.input_control(0);
        let sync = ctx.input_audio(1).map(|[left, _]| left);
        if let Some(out) = ctx.output_audio(0) {
            self.render(position, sync, out);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id < 11 {
            self.bank.set_parameter(id, value)
        } else {
            self.table.set_parameter(id - 11, value)
        }
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        if id < 11 {
            self.bank.target_parameter(id)
        } else {
            self.table.target_parameter(id - 11)
        }
    }
    fn reset(&mut self) {
        self.bank.reset();
        self.remaining = 0;
    }
    fn tail_samples(&self) -> Option<u32> {
        None
    }
    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        kind == resource::PARTIAL_SET
            && parse_partial_resource(meta, data)
                .is_some_and(|p| self.table.load_frame(slot as usize, p))
    }
    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        if opcode != 1 || !args.is_empty() {
            return false;
        }
        self.table.clear();
        self.remaining = 0;
        true
    }
}
pub struct ScannedBankFactory(CustomNodeSpec);
impl CustomNodeFactory for ScannedBankFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn capabilities(&self) -> NodeCapabilities {
        TEMPORAL_RESYNTH_CAPABILITIES
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(ScannedBank {
            table: TemporalResynth::new(partial_nodes::TEMPORAL_DEFAULTS),
            bank: SineBank::new(sr, sine_bank::DEFAULTS),
            remaining: 0,
        }))
    }
}
pub fn scanned_bank_factory() -> ScannedBankFactory {
    let mut spec = sine_bank_factory().0;
    spec.type_id = "manifold/scanned-bank".into();
    spec.display_name = "Scanned Bank".into();
    spec.inputs = vec![
        CustomPortSpec::control("position"),
        CustomPortSpec::audio("sync"),
    ];
    for mut p in temporal_resynth_factory().0.parameters {
        p.id += 11;
        spec.parameters.push(p);
    }
    ScannedBankFactory(spec)
}

struct VocoderNode(crate::vocoder::Vocoder);
impl CustomNode for VocoderNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(carrier) = ctx.input_audio(0) else {
            return;
        };
        let modulator = ctx.input_audio(1);
        let Some(output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar(carrier, modulator, output);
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
        Some(self.0.tail_samples() as u32)
    }
}

pub struct VocoderFactory(CustomNodeSpec);
impl CustomNodeFactory for VocoderFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _c: &CustomNodeConfig,
        sr: f32,
        _mf: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(VocoderNode(crate::vocoder::Vocoder::new(sr))))
    }
}

pub fn vocoder_factory() -> VocoderFactory {
    VocoderFactory(CustomNodeSpec {
        type_id: "manifold/vocoder".into(),
        display_name: "Channel Vocoder".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("carrier"),
            CustomPortSpec::audio("modulator"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "formantShift", -12.0, 12.0, 0.0, false),
            param(1, "attackMs", 1.0, 80.0, 8.0, false),
            param(2, "releaseMs", 5.0, 400.0, 45.0, false),
            param(3, "bandwidth", 0.3, 2.5, 1.0, false),
            param(4, "sibilance", 0.0, 1.0, 0.25, false),
            param(5, "level", 0.0, 4.0, 2.2, false),
            param(6, "mix", 0.0, 1.0, 1.0, false),
        ],
    })
}

pub struct SpectralFeaturesFactory(CustomNodeSpec);

impl CustomNodeFactory for SpectralFeaturesFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        if !(sr.is_finite() && sr > 0.0) {
            return Err(GraphError::InvalidPreparation);
        }
        Ok(Box::new(crate::spectral_features::SpectralFeatures::new(
            sr,
        )))
    }
}

pub fn spectral_features_factory() -> SpectralFeaturesFactory {
    use crate::spectral_features::{DEFAULTS, OUTPUTS};
    SpectralFeaturesFactory(CustomNodeSpec {
        type_id: "manifold/spectral-features".into(),
        display_name: "Spectral Features".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: OUTPUTS.into_iter().map(CustomPortSpec::control).collect(),
        parameters: vec![
            param(0, "minimumRms", 1e-6, 1.0, DEFAULTS[0], false),
            param(1, "rolloff", 0.01, 1.0, DEFAULTS[1], false),
            param(2, "fluxThreshold", 0.001, 4096.0, DEFAULTS[2], false),
        ],
    })
}

struct PitchDetectorNode {
    dsp: crate::pitch_detector::PitchDetector,
    freq: Vec<f32>,
    midi: Vec<f32>,
    conf: Vec<f32>,
    gate: Vec<f32>,
}

impl CustomNode for PitchDetectorNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.freq.len());
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        self.dsp.process_block(
            &input,
            Some(&mut self.freq[..frames]),
            Some(&mut self.midi[..frames]),
            Some(&mut self.conf[..frames]),
            Some(&mut self.gate[..frames]),
        );
        if let Some(out) = ctx.output_control(0) {
            let n = frames.min(out.len());
            out[..n].copy_from_slice(&self.freq[..n]);
        }
        if let Some(out) = ctx.output_control(1) {
            let n = frames.min(out.len());
            out[..n].copy_from_slice(&self.midi[..n]);
        }
        if let Some(out) = ctx.output_control(2) {
            let n = frames.min(out.len());
            out[..n].copy_from_slice(&self.conf[..n]);
        }
        if let Some(out) = ctx.output_control(3) {
            let n = frames.min(out.len());
            out[..n].copy_from_slice(&self.gate[..n]);
        }
    }
    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.dsp.set_parameter(id, value)
    }
    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.dsp.target_parameter(id)
    }
    fn meter(&self, band: usize) -> Option<f32> {
        self.dsp.meter_band(band)
    }
    fn reset(&mut self) {
        self.dsp.reset();
    }
}

pub struct PitchDetectorFactory(CustomNodeSpec);
impl CustomNodeFactory for PitchDetectorFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let cap = max_frames.max(4096);
        Ok(Box::new(PitchDetectorNode {
            dsp: crate::pitch_detector::PitchDetector::new(sr, crate::pitch_detector::DEFAULTS),
            freq: vec![220.0; cap],
            midi: vec![57.0; cap],
            conf: vec![0.0; cap],
            gate: vec![0.0; cap],
        }))
    }
}

pub fn pitch_detector_factory() -> PitchDetectorFactory {
    PitchDetectorFactory(CustomNodeSpec {
        type_id: "manifold/pitch-detector".into(),
        display_name: "Pitch Detector".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![
            CustomPortSpec::control("freqHz"),
            CustomPortSpec::control("midiNote"),
            CustomPortSpec::control("confidence"),
            CustomPortSpec::control("gate"),
        ],
        parameters: vec![
            param(0, "minHz", 40.0_f32, 300.0_f32, 65.0_f32, false),
            param(1, "maxHz", 200.0_f32, 2000.0_f32, 1000.0_f32, false),
            param(2, "threshold", 0.05_f32, 0.5_f32, 0.18_f32, false),
            param(3, "glideMs", 0.0_f32, 500.0_f32, 12.0_f32, false),
        ],
    })
}

struct PitchSyncManglerNode(crate::pitch_sync_mangler::PitchSyncMangler);
impl CustomNode for PitchSyncManglerNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let det = ctx.input_control(1);
        let pitch = ctx.input_control(2);
        let formant = ctx.input_control(3);
        let target_midi = ctx.input_control(4);
        let midi_lock = ctx.input_control(5);
        let alt = ctx.input_control(6);
        let smear = ctx.input_control(7);
        let alt_rate = ctx.connected_input_control(8);
        let confidence = ctx.connected_input_control(9);
        let Some(mut output) = ctx.output_audio(0) else {
            return;
        };
        self.0.process_planar_ext(
            &input,
            det,
            pitch,
            formant,
            target_midi,
            midi_lock,
            alt,
            smear,
            alt_rate,
            confidence,
            &mut output,
        );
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

pub struct PitchSyncManglerFactory(CustomNodeSpec);
impl CustomNodeFactory for PitchSyncManglerFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(PitchSyncManglerNode(
            crate::pitch_sync_mangler::PitchSyncMangler::new(
                sr,
                crate::pitch_sync_mangler::DEFAULTS,
            ),
        )))
    }
}

pub fn pitch_sync_mangler_factory() -> PitchSyncManglerFactory {
    PitchSyncManglerFactory(CustomNodeSpec {
        type_id: "manifold/pitch-sync-mangler".into(),
        display_name: "Pitch-Sync Mangler".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("detectedHz"),
            CustomPortSpec::control("pitchCv"),
            CustomPortSpec::control("formantCv"),
            CustomPortSpec::control("targetMidiCv"),
            CustomPortSpec::control("midiLockCv"),
            CustomPortSpec::control("altCv"),
            CustomPortSpec::control("smearCv"),
            CustomPortSpec::control("altRateCv"),
            CustomPortSpec::control("confidenceCv"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "pitchSemitones", -24.0_f32, 24.0_f32, 0.0_f32, false),
            param(1, "formantShift", -24.0_f32, 24.0_f32, 0.0_f32, false),
            param(2, "smoothGrains", 0.0_f32, 1.0_f32, 0.25_f32, false),
            param(
                3,
                "alternatorSemitones",
                -24.0_f32,
                24.0_f32,
                0.0_f32,
                false,
            ),
            param(4, "alternatorRate", 1.0_f32, 8.0_f32, 1.0_f32, true),
            param(5, "smear", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(6, "targetMidi", 24.0_f32, 108.0_f32, 60.0_f32, false),
            param(7, "midiLockMix", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(8, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(9, "retuneMs", 0.5_f32, 250.0_f32, 3.0_f32, false),
            param(10, "unvoicedBypass", 0.0_f32, 1.0_f32, 0.45_f32, false),
        ],
    })
}

struct HarmonicFmShifterNode(crate::harmonic_fm_shifter::HarmonicFmShifter);
impl CustomNode for HarmonicFmShifterNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let det = ctx.input_control(1);
        let harm = ctx.input_control(2);
        let ratio = ctx.input_control(3);
        let fm = ctx.input_control(4);
        let Some(mut output) = ctx.output_audio(0) else {
            return;
        };
        self.0
            .process_planar(&input, det, harm, ratio, fm, &mut output);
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

pub struct HarmonicFmShifterFactory(CustomNodeSpec);
impl CustomNodeFactory for HarmonicFmShifterFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(HarmonicFmShifterNode(
            crate::harmonic_fm_shifter::HarmonicFmShifter::new(
                sr,
                crate::harmonic_fm_shifter::DEFAULTS,
            ),
        )))
    }
}

pub fn harmonic_fm_shifter_factory() -> HarmonicFmShifterFactory {
    HarmonicFmShifterFactory(CustomNodeSpec {
        type_id: "manifold/harmonic-fm-shifter".into(),
        display_name: "Harmonic FM Shifter".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("detectedHz"),
            CustomPortSpec::control("harmonicsCv"),
            CustomPortSpec::control("ratioCv"),
            CustomPortSpec::control("fmCv"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "harmonics", -12.0_f32, 12.0_f32, 0.0_f32, false),
            param(1, "ratio", 0.25_f32, 4.0_f32, 1.0_f32, false),
            param(2, "fmDepth", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(3, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(4, "shiftMode", 0.0_f32, 1.0_f32, 0.0_f32, true),
        ],
    })
}

struct SpectralSmearNode(crate::spectral_smear::SpectralSmear);
impl CustomNode for SpectralSmearNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let det = ctx.input_control(1);
        let smear = ctx.input_control(2);
        let morph = ctx.input_control(3);
        let Some(mut output) = ctx.output_audio(0) else {
            return;
        };
        self.0
            .process_planar(&input, det, smear, morph, &mut output);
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

pub struct SpectralSmearFactory(CustomNodeSpec);
impl CustomNodeFactory for SpectralSmearFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(SpectralSmearNode(
            crate::spectral_smear::SpectralSmear::new(sr, crate::spectral_smear::DEFAULTS),
        )))
    }
}

pub fn spectral_smear_factory() -> SpectralSmearFactory {
    SpectralSmearFactory(CustomNodeSpec {
        type_id: "manifold/spectral-smear".into(),
        display_name: "Spectral Smear".into(),
        version: "0.1.0".into(),
        inputs: vec![
            CustomPortSpec::audio("audio"),
            CustomPortSpec::control("detectedHz"),
            CustomPortSpec::control("smearCv"),
            CustomPortSpec::control("morphCv"),
        ],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "smear", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(1, "morph", 0.0_f32, 1.0_f32, 0.0_f32, false),
            param(2, "loopMs", 8.0_f32, 250.0_f32, 45.0_f32, false),
            param(3, "decay", 0.05_f32, 0.99_f32, 0.85_f32, false),
            param(4, "mix", 0.0_f32, 1.0_f32, 1.0_f32, false),
            param(5, "freeze", 0.0_f32, 1.0_f32, 0.0_f32, true),
        ],
    })
}

/// Register every spectral pack node into a native `NodeRegistry`.
pub fn register_all(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    registry.register_or_match(eq8_factory())?;
    registry.register_or_match(fft_spectrum_factory())?;
    registry.register_or_match(granulator_factory())?;
    registry.register_or_match(harmonic_fm_shifter_factory())?;
    registry.register_or_match(partial_drive_factory())?;
    registry.register_or_match(partial_morph_factory())?;
    registry.register_or_match(partial_set_factory())?;
    registry.register_or_match(partial_shape_factory())?;
    registry.register_or_match(phase_vocoder_factory())?;
    registry.register_or_match(pitch_detector_factory())?;
    registry.register_or_match(pitch_sync_mangler_factory())?;
    registry.register_or_match(scanned_bank_factory())?;
    registry.register_or_match(sine_bank_factory())?;
    registry.register_or_match(spectral_features_factory())?;
    registry.register_or_match(spectral_freeze_factory())?;
    registry.register_or_match(spectral_mask_factory())?;
    registry.register_or_match(spectral_smear_factory())?;
    registry.register_or_match(spectrum_analyzer_factory())?;
    registry.register_or_match(temporal_resynth_factory())?;
    registry.register_or_match(three_band_eq_factory())?;
    registry.register_or_match(vocoder_factory())?;
    Ok(())
}

struct SpectralMaskNode(crate::spectral_mask::StereoMask);

impl CustomNode for SpectralMaskNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(programme) = ctx.input_audio(0) else {
            return;
        };
        let key = ctx.input_audio(1).unwrap_or([&[], &[]]);
        if let Some(out) = ctx.output_audio(0) {
            self.0.process_planar(programme, key, out);
        }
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

    fn tail_samples(&self) -> Option<u32> {
        Some(self.0.tail_samples())
    }

    fn reset(&mut self) {
        self.0.reset();
    }
}

pub struct SpectralMaskFactory(CustomNodeSpec);

impl CustomNodeFactory for SpectralMaskFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }
    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        use crate::spectral_mask::{DEFAULTS, StereoMask};
        if !(sr.is_finite() && sr > 0.0) {
            return Err(GraphError::InvalidPreparation);
        }
        Ok(Box::new(SpectralMaskNode(StereoMask::new(sr, DEFAULTS))))
    }
}

pub fn spectral_mask_factory() -> SpectralMaskFactory {
    use crate::spectral_mask::DEFAULTS;
    SpectralMaskFactory(CustomNodeSpec {
        type_id: "manifold/spectral-mask".into(),
        display_name: "Spectral Mask".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio"), CustomPortSpec::audio("key")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "amount", 0.0, 1.0, DEFAULTS[0], false),
            param(1, "strength", 0.0, 96.0, DEFAULTS[1], false),
            param(2, "floorDb", -96.0, 0.0, DEFAULTS[2], false),
        ],
    })
}

struct SpectralFreezeNode {
    inner: crate::spectral_freeze::SpectralFreeze,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
}

impl CustomNode for SpectralFreezeNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let Some(input) = ctx.input_audio(0) else {
            return;
        };
        let n = frames
            .min(input[0].len())
            .min(input[1].len())
            .min(self.scratch_l.len());
        if n == 0 {
            return;
        }
        self.inner.process_planar(
            [&input[0][..n], &input[1][..n]],
            [&mut self.scratch_l[..n], &mut self.scratch_r[..n]],
        );
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            let m = n.min(out_l.len()).min(out_r.len());
            out_l[..m].copy_from_slice(&self.scratch_l[..m]);
            out_r[..m].copy_from_slice(&self.scratch_r[..m]);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.inner.set_parameter(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.inner.parameter_target(id)
    }

    fn latency_samples(&self) -> usize {
        self.inner.latency_samples()
    }

    fn tail_samples(&self) -> Option<u32> {
        Some(self.inner.tail_samples())
    }

    fn reset(&mut self) {
        self.inner.reset();
    }
}

pub struct SpectralFreezeFactory(CustomNodeSpec);

impl CustomNodeFactory for SpectralFreezeFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        sr: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let cap = max_frames.max(64);
        Ok(Box::new(SpectralFreezeNode {
            inner: crate::spectral_freeze::SpectralFreeze::new(sr),
            scratch_l: vec![0.0; cap],
            scratch_r: vec![0.0; cap],
        }))
    }
}

pub fn spectral_freeze_factory() -> SpectralFreezeFactory {
    let d = crate::spectral_freeze::DEFAULTS;
    SpectralFreezeFactory(CustomNodeSpec {
        type_id: "manifold/spectral-freeze".into(),
        display_name: "Spectral Freeze".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("audio")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![
            param(0, "freeze", 0.0, 1.0, d[0], true),
            param(1, "decay", 0.0, 0.995, d[1], false),
            param(2, "tiltDb", -12.0, 12.0, d[2], false),
            param(3, "mix", 0.0, 1.0, d[3], false),
        ],
    })
}

#[cfg(all(feature = "module", target_arch = "wasm32"))]
manifold_node::export_node_module!(
    crate::warm::warm(eq8_factory),
    crate::warm::warm(fft_spectrum_factory),
    crate::warm::warm(granulator_factory),
    crate::warm::warm_with(harmonic_fm_shifter_factory, |n| {
        n.set_parameter(0, 7.0);
        n.set_parameter(2, 0.25);
    }),
    crate::warm::warm(partial_drive_factory),
    crate::warm::warm(partial_morph_factory),
    crate::warm::warm(partial_set_factory),
    crate::warm::warm(partial_shape_factory),
    crate::warm::warm_with(phase_vocoder_factory, |n| {
        n.set_parameter(1, 5.0);
        n.set_parameter(3, 1.0);
    }),
    crate::warm::warm(pitch_detector_factory),
    crate::warm::warm_with(pitch_sync_mangler_factory, |n| {
        n.set_parameter(0, 5.0);
    }),
    crate::warm::warm(scanned_bank_factory),
    crate::warm::warm(sine_bank_factory),
    crate::warm::warm_for(
        spectral_features_factory,
        crate::spectral_features::WINDOW + crate::spectral_features::HOP
    ),
    crate::warm::warm(spectral_freeze_factory),
    crate::warm::warm(spectral_mask_factory),
    crate::warm::warm_with(spectral_smear_factory, |n| {
        n.set_parameter(0, 0.5);
        n.set_parameter(1, 0.5);
    }),
    crate::warm::warm(spectrum_analyzer_factory),
    crate::warm::warm(temporal_resynth_factory),
    crate::warm::warm(three_band_eq_factory),
    crate::warm::warm(vocoder_factory),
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
    fn granulator_replays_on_reset_through_the_pack() {
        fn render(seed: u32) -> (Vec<f32>, Vec<f32>) {
            let mut h = host();
            let config = format!(r#"{{"resetSeed":{seed},"immediateFirstGrain":1}}"#);
            let id = h.create("manifold/granulator", &config, 48000., 128);
            assert_ne!(id, 0);
            let size = 9600;
            let ptr = h.resource_buffer(1 + size * 2);
            let src = unsafe { std::slice::from_raw_parts_mut(ptr, 1 + size * 2) };
            src[0] = 48000.;
            for i in 0..size {
                let x = (i as f32 * 0.071).sin() * 0.6;
                src[2 * i + 1] = x;
                src[2 * i + 2] = x;
            }
            assert_eq!(
                h.receive_resource(id, 0, resource::STEREO_PCM, 1, size * 2),
                1
            );
            let mut run = || {
                h.reset(id);
                let mut out = Vec::new();
                for _ in 0..88 {
                    assert_eq!(h.process(id, 128), 1);
                    out.extend_from_slice(unsafe {
                        std::slice::from_raw_parts(h.output_ptr(id, 0, 0), 128)
                    });
                }
                out
            };
            (run(), run())
        }
        let (a, b) = render(17);
        assert_eq!(a, b);
        assert!(a[..128].iter().any(|x| x.abs() > 1e-6));
        assert_ne!(a, render(18).0);
        let (a, b) = render(0);
        assert_ne!(a, b);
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
        assert_eq!(
            host.receive_resource(handle, 0, resource::STEREO_PCM, 1, frames * 2),
            1
        );
        // A wrong kind is rejected rather than misinterpreted.
        assert_eq!(host.receive_resource(handle, 0, 99, 1, frames * 2), 0);
        let mut energy = 0.0_f32;
        for _ in 0..40 {
            assert_eq!(host.process(handle, 128), 1);
            let out = unsafe { std::slice::from_raw_parts(host.output_ptr(handle, 0, 0), 128) };
            energy += out.iter().map(|s| s * s).sum::<f32>();
        }
        assert!(
            energy > 1e-3,
            "granulator produced no audio from uploaded PCM ({energy})"
        );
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

    #[test]
    fn moving_temporal_source_survives_transform_chain_and_revision_wrap() {
        let mut rev = 0x00ff_ffff;
        advance_revision(&mut rev);
        assert_eq!(rev, 1);
        advance_revision(&mut rev);
        assert_eq!(rev, 2);
        let mut h = host();
        let source = h.create("manifold/temporal-resynth", "{}", 48_000.0, 128);
        assert_ne!(source, 0);
        let chain = ["partial-shape", "partial-drive", "partial-morph"].map(|id| {
            let handle = h.create(&format!("manifold/{id}"), "{}", 48_000.0, 128);
            assert_ne!(handle, 0);
            handle
        });
        for (slot, freq) in [220.0, 660.0].into_iter().enumerate() {
            let ptr = h.resource_buffer(5);
            unsafe { std::slice::from_raw_parts_mut(ptr, 5) }
                .copy_from_slice(&[220.0, freq, 0.8, 0.0, 0.0]);
            assert_eq!(
                h.receive_resource(source, slot as u32, resource::PARTIAL_SET, 1, 4),
                1
            );
        }
        let mut pass = |pos: f32| {
            unsafe {
                *h.input_ptr(source, 0, 0) = pos;
            }
            assert_eq!(h.process(source, 128), 1);
            let mut buf = h.output_ptr(source, 0, 0);
            let mut ids = vec![unsafe { *buf }];
            for (i, node) in chain.iter().copied().enumerate() {
                let dst = h.input_ptr(node, usize::from(i == 2), 0);
                assert!(!dst.is_null());
                unsafe {
                    std::ptr::copy_nonoverlapping(buf, dst, PARTIALS_BLOCK_FLOATS);
                }
                assert_eq!(h.process(node, 128), 1);
                buf = h.output_ptr(node, 0, 0);
                ids.push(unsafe { *buf });
            }
            ids
        };
        let before = pass(0.0);
        assert_eq!(before, pass(0.0));
        let after = pass(1.0);
        assert!(before.iter().zip(&after).all(|(a, b)| a != b));
        assert_eq!(after, pass(1.0));
    }

    #[test]
    fn scan_time_belongs_to_the_renderer_and_crosses_callback_boundaries() {
        let render = |parts: &[usize], moving: bool| {
            let mut n = ScannedBank {
                bank: SineBank::new(48000., sine_bank::DEFAULTS),
                table: TemporalResynth::new(partial_nodes::TEMPORAL_DEFAULTS),
                remaining: 0,
            };
            for (index, freq) in [330., 880.].into_iter().enumerate() {
                assert!(n.receive_resource(
                    index as u32,
                    resource::PARTIAL_SET,
                    &[440.],
                    &[freq, 1., 0., 0.]
                ));
            }
            let mut left = vec![0.; 16385];
            let mut right = left.clone();
            let pos: Vec<_> = (0..left.len())
                .map(|i| {
                    if moving {
                        (i % 2048) as f32 / 2048.
                    } else {
                        0.
                    }
                })
                .collect();
            let mut i = 0;
            for &size in parts.iter().cycle() {
                let end = (i + size).min(pos.len());
                n.render(
                    Some(&pos[i..end]),
                    None,
                    [&mut left[i..end], &mut right[i..end]],
                );
                i = end;
                if i == pos.len() {
                    break;
                }
            }
            assert!(left.iter().all(|x| x.is_finite()));
            assert!(left.iter().any(|x| x.abs() > 0.1));
            assert_eq!(left, right);
            n.reset();
            assert_eq!(n.remaining, 0);
            assert_eq!(n.table.frames(), 2);
            assert!(n.apply_command(1, &[]));
            assert_eq!(n.table.frames(), 0);
            left
        };
        let fixed = render(&[128], true);
        let ragged = render(&[1, 63, 17, 127, 511, 3], true);
        let stationary = render(&[128], false);
        let diff = |a: &[f32], b: &[f32]| {
            a.iter()
                .zip(b)
                .map(|(x, y)| (x - y).abs())
                .fold(0f32, f32::max)
        };
        assert!(diff(&fixed, &stationary) > 0.2);
        let peak = diff(&fixed, &ragged);
        assert!(peak < 1e-5, "partition error {peak}");
    }

    #[test]
    fn sine_bank_prepare_matches_spec_defaults_and_reset_invalidates_seen_rev() {
        let factory = sine_bank_factory();
        let node = factory
            .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
            .unwrap();
        for p in &factory.spec().parameters {
            let actual = node.parameter_target(p.id);
            assert_eq!(
                actual,
                Some(p.default),
                "sine-bank param {} ({}) mismatch",
                p.id,
                p.name
            );
        }

        // Process rev=1 partial set (880 Hz) through ModuleHost, then overwrite via resource
        // (zero partials -> silence), reset, and verify re-sending rev=1 is NOT skipped.
        let mut host = host();
        let handle = host.create("manifold/sine-bank", "{}", 48_000.0, 128);
        assert_ne!(handle, 0);

        let mut set_880 = PartialSet {
            fundamental: 880.0,
            count: 1,
            ..PartialSet::default()
        };
        set_880.partials[0] = Partial {
            frequency: 880.0,
            amplitude: 1.0,
            phase: 0.0,
            decay_rate: 0.0,
        };
        let write_partials = |h: &mut ModuleHost| {
            let ptr = h.input_ptr(handle, 1, 0);
            assert!(!ptr.is_null());
            let buf = unsafe { std::slice::from_raw_parts_mut(ptr, PARTIALS_BLOCK_FLOATS) };
            pack_partial_set(&set_880, 1, buf);
        };

        write_partials(&mut host);
        assert_eq!(host.process(handle, 128), 1);
        let first: Vec<f32> =
            unsafe { std::slice::from_raw_parts(host.output_ptr(handle, 0, 0), 128) }.to_vec();
        assert!(first.iter().any(|s| s.abs() > 0.05));

        // Replace bank partials directly via resource (zero partials -> silence).
        let rptr = host.resource_buffer(2);
        let rbuf = unsafe { std::slice::from_raw_parts_mut(rptr, 2) };
        rbuf[0] = 440.0;
        rbuf[1] = 0.0;
        assert_eq!(
            host.receive_resource(handle, 0, resource::PARTIAL_SET, 2, 0),
            1
        );

        // Reset must invalidate seen_rev so the same rev=1 wire reloads 880 Hz.
        host.reset(handle);
        write_partials(&mut host);
        assert_eq!(host.process(handle, 128), 1);
        let after_reset: Vec<f32> =
            unsafe { std::slice::from_raw_parts(host.output_ptr(handle, 0, 0), 128) }.to_vec();
        assert!(
            after_reset.iter().any(|s| s.abs() > 0.05),
            "expected re-sent rev=1 partials to reload after reset"
        );
        let max_diff = first
            .iter()
            .zip(after_reset.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_diff < 1e-4,
            "expected identical output after reset + rev=1 reload, max_diff={max_diff}"
        );
    }
}
