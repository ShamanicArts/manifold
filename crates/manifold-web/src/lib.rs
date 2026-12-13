//! Thin, single-instance AudioWorklet ABI. Graph and buffers are allocated only at prepare.

#[cfg(feature = "pack-fx")]
use manifold_core::chorus;
#[cfg(feature = "pack-fx")]
use manifold_core::compressor;
#[cfg(feature = "pack-fx")]
use manifold_core::effect_slot;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_core::graph::{
    Connection, ExecutionPlan, GraphDescription, LiveStateRecord, NodeKind, NodeSpec,
};
use manifold_core::io::IoLayout;
#[cfg(feature = "pack-fx")]
use manifold_core::limiter;
use manifold_core::voice_bank::{MAX_MAIN_TEMPORAL_TARGETS, MainTemporalRecipe};
#[cfg(feature = "pack-fx")]
use manifold_core::phaser;
use manifold_core::sample_analysis::SampleSummary;
use manifold_core::sample_region::StereoSampleUpload;
use manifold_core::io::prepare_planar_buffer;
use manifold_core::sine_bank::{MAX_PARTIALS, Partial, PartialSet};
use manifold_core::spectral_targets::{AddFlavor, MorphRecipe, SpectralShape};
#[cfg(feature = "pack-fx")]
use manifold_core::stereo_delay;
use manifold_core::temporal_partials::{MAX_TEMPORAL_FRAMES, TemporalAnalysis, TemporalFrame};
use std::cell::RefCell;

#[cfg(feature = "prepared-worklet")]
mod prepared_worklet;
mod analysis_abi;
mod custom_abi;
mod external_abi;
pub use custom_abi::{register_custom_node_factory, with_custom_registry};
mod sample_abi;

struct WorkletEngine {
    plan: ExecutionPlan,
    capacity: usize,
    input: Vec<f32>,
    output: Vec<f32>,
    events: Vec<TimedEvent>,
    live_state: Vec<LiveStateRecord>,
    sample_upload: Option<(u32, f32, Vec<f32>)>,
    sample_replace_upload: Option<(u32, StereoSampleUpload)>,
    capture_publish: Option<CapturePublish>,
    partial_upload: Option<(u32, u32, PartialSet)>,
    temporal_upload: Option<(u32, Vec<f32>)>,
    temporal_raw_upload: Option<(u32, Vec<f32>, [f32; 10])>,
    resource_upload: Option<ResourceUpload>,
    command_args: Vec<f32>,
}

/// Staged typed resource for a pack/custom node (`CustomNode::receive_resource`).
struct ResourceUpload {
    node: u32,
    slot: u32,
    kind: u32,
    meta_len: usize,
    payload: Vec<f32>,
}

struct CapturePublish {
    capture: u32,
    instrument: u32,
    source_rate: f32,
    frames: usize,
    copied: usize,
    stereo: Vec<f32>,
}

struct AnalysisJob {
    source_rate: f32,
    stereo: Vec<f32>,
    result: Option<SampleSummary>,
    temporal: Option<TemporalAnalysis>,
    recipe: [f32; 11],
    target: Option<PartialSet>,
}

struct GraphBuilder {
    description: GraphDescription,
    expected_nodes: usize,
    expected_connections: usize,
    patchable: bool,
    io: Option<IoLayout>,
    io_upload: Vec<u8>,
}

thread_local! {
    static ENGINE: RefCell<Option<WorkletEngine>> = const { RefCell::new(None) };
    static GRAPH_BUILDER: RefCell<Option<GraphBuilder>> = const { RefCell::new(None) };
    static ANALYSIS: RefCell<Option<AnalysisJob>> = const { RefCell::new(None) };
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_version() -> u32 {
    5
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_begin(node_count: u32, connection_count: u32) -> u32 {
    if node_count == 0 {
        return 0;
    }
    GRAPH_BUILDER.with(|slot| {
        *slot.borrow_mut() = Some(GraphBuilder {
            description: GraphDescription {
                nodes: Vec::with_capacity(node_count as usize),
                connections: Vec::with_capacity(connection_count as usize),
            },
            expected_nodes: node_count as usize,
            expected_connections: connection_count as usize,
            patchable: false,
            io: None,
            io_upload: Vec::new(),
        });
    });
    1
}

/// Retain prepared kernels for bounded, allocation-free route edits after start.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_io_begin(bytes: u32) -> u32 {
    if bytes == 0 {
        return 0;
    }
    GRAPH_BUILDER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(builder) = slot.as_mut() else {
            return 0;
        };
        builder.io_upload = vec![0; bytes as usize];
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_io_ptr() -> *mut u8 {
    GRAPH_BUILDER.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .map_or(std::ptr::null_mut(), |b| b.io_upload.as_mut_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_io_commit() -> u32 {
    GRAPH_BUILDER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(builder) = slot.as_mut() else {
            return 0;
        };
        let Ok(layout) = IoLayout::from_json_bytes(&builder.io_upload, &builder.description) else {
            return 0;
        };
        builder.io = Some(layout);
        builder.io_upload.clear();
        1
    })
}

/// Retain prepared kernels for bounded, allocation-free route edits after start.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_patchable(enabled: u32) -> u32 {
    GRAPH_BUILDER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(builder) = slot.as_mut() else {
            return 0;
        };
        builder.patchable = enabled != 0;
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_node(id: u32, kind: u32, a: f32, b: f32) -> u32 {
    let Some(kind) = NodeKind::from_abi_code(kind, a, b) else {
        return 0;
    };
    add_node(id, kind)
}

fn add_node(id: u32, kind: NodeKind) -> u32 {
    GRAPH_BUILDER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(builder) = slot.as_mut() else {
            return 0;
        };
        if builder.description.nodes.len() >= builder.expected_nodes {
            return 0;
        }
        builder.description.nodes.push(NodeSpec {
            id: id.into(),
            kind,
        });
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_edge(from: u32, to: u32, input_port: u32) -> u32 {
    manifold_graph_edge_ports(from, 0, to, input_port)
}

/// Add a connection from an explicit source output to a target input.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_edge_ports(
    from: u32,
    output_port: u32,
    to: u32,
    input_port: u32,
) -> u32 {
    GRAPH_BUILDER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(builder) = slot.as_mut() else {
            return 0;
        };
        if builder.description.connections.len() >= builder.expected_connections {
            return 0;
        }
        builder.description.connections.push(Connection {
            from: from.into(),
            to: to.into(),
            input_port: input_port as usize,
            output_port: output_port as usize,
        });
        1
    })
}

/// Finish initial control application before loading resources or processing.
/// This resets a freshly prepared plan through the shared core lifecycle.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_reset_processing() -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            engine.plan.reset_processing();
            1
        })
    })
}

/// Set a node's authored value before graph compilation, without a smoothing ramp.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_initial_parameter(
    node_id: u32,
    parameter: u32,
    value: f32,
) -> u32 {
    if !value.is_finite() {
        return 0;
    }
    GRAPH_BUILDER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(builder) = slot.as_mut() else {
            return 0;
        };
        let Some(node) = builder
            .description
            .nodes
            .iter_mut()
            .find(|node| node.id == u64::from(node_id))
        else {
            return 0;
        };
        match (&mut node.kind, parameter) {
            (NodeKind::Gain { gain }, 0) => *gain = value.max(0.0),
            (NodeKind::Crossfader { position, .. }, 0) => *position = value.clamp(-1.0, 1.0),
            (NodeKind::Crossfader { curve, .. }, 1) => *curve = value.clamp(0.0, 1.0),
            (NodeKind::Crossfader { mix, .. }, 2) => *mix = value.clamp(0.0, 1.0),
            (NodeKind::Mixer { master, .. }, 0) => *master = value.clamp(0.0, 2.0),
            (NodeKind::Mixer { gains, .. }, id @ 1..=32) if (id as usize) <= gains.len() => {
                gains[id as usize - 1] = value.clamp(0.0, 2.0)
            }
            (NodeKind::Mixer { pans, .. }, id @ 33..=64) if (id as usize - 32) <= pans.len() => {
                pans[id as usize - 33] = value.clamp(-1.0, 1.0)
            }
            (NodeKind::Oscillator { waveform, .. }, 0) => {
                *waveform = value.round().clamp(0.0, 4.0) as u32
            }
            (NodeKind::Oscillator { frequency, .. }, 1) => *frequency = value.clamp(1.0, 20_000.0),
            (NodeKind::Oscillator { amplitude, .. }, 2) => *amplitude = value.clamp(0.0, 1.0),
            (NodeKind::NoiseGenerator { level, .. }, 0) => *level = value.clamp(0.0, 1.0),
            (NodeKind::NoiseGenerator { color, .. }, 1) => *color = value.clamp(0.0, 1.0),
            (NodeKind::Lfo { waveform, .. }, 0) => *waveform = value.round().clamp(0.0, 2.0) as u32,
            (NodeKind::Lfo { rate, .. }, 1) => *rate = value.clamp(0.05, 20.0),
            (NodeKind::ModulatedGain { base, .. }, 0) => *base = value.clamp(0.0, 2.0),
            (NodeKind::ModulatedGain { depth, .. }, 1) => *depth = value.clamp(-2.0, 2.0),
            (NodeKind::PhraseGain { amount, .. }, 0) => *amount = value.clamp(0.0, 1.0),
            (NodeKind::PhraseGain { reference, .. }, 1) => *reference = value.clamp(0.05, 0.6),
            (NodeKind::ModulatedSvf { depth_hz }, 3) => {
                *depth_hz = value.clamp(-20_000.0, 20_000.0)
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::Distortion { drive, .. }, 0) => *drive = value.clamp(1.0, 30.0),
            #[cfg(feature = "pack-fx")]
            (NodeKind::Distortion { mix, .. }, 1) => *mix = value.clamp(0.0, 1.0),
            #[cfg(feature = "pack-fx")]
            (NodeKind::Distortion { output, .. }, 2) => *output = value.clamp(0.0, 2.0),
            #[cfg(feature = "pack-fx")]
            (NodeKind::StereoDelay { params }, id) => {
                if !stereo_delay::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::Phaser { params }, id) => {
                if !phaser::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::Chorus { params }, id) => {
                if !chorus::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-spectral")]
            (NodeKind::Eq8 { params }, id @ 0..=41) => params[id as usize] = value,
            #[cfg(feature = "pack-fx")]
            (NodeKind::WaveShaper { params }, id @ 0..=7) => params[id as usize] = value,
            #[cfg(feature = "pack-fx")]
            (NodeKind::StereoWidener { params }, id @ 0..=2) => params[id as usize] = value,
            #[cfg(feature = "pack-spectral")]
            (NodeKind::LegacyFilter { params }, id @ 0..=2) => params[id as usize] = value,
            #[cfg(feature = "pack-fx")]
            (NodeKind::Reverb { params }, id @ 0..=4) => params[id as usize] = value,
            #[cfg(feature = "pack-fx")]
            (NodeKind::MultitapDelay { params }, id @ 0..=26) => {
                if !manifold_core::multitap_delay::set_value(params, id, value) {
                    return 0;
                }
            }
            (NodeKind::RingModulator { params }, id @ 0..=4) => {
                if !manifold_core::ring_modulator::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::TransientShaper { params }, id @ 0..=3) => {
                if !manifold_core::transient_shaper::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::BitCrusher { params }, id @ 0..=4) => {
                if !manifold_core::bitcrusher::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-spectral")]
            (NodeKind::LegacyEq { params }, id @ 0..=8) => {
                if !manifold_core::three_band_eq::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::FormantFilter { params }, id @ 0..=4) => {
                if !manifold_core::formant_filter::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::Resonator { params }, id @ 0..=2) => {
                if !manifold_core::resonator::set_value(params, id, value) {
                    return 0;
                }
            }
            (NodeKind::SineBank { params }, id @ 0..=10) => {
                if !manifold_core::sine_bank::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::ReverseDelay { params }, id @ 0..=3) => {
                if !manifold_core::reverse_delay::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::Stutter { params }, id @ 0..=7) => {
                if !manifold_core::stutter::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::PitchShifter { params }, id @ 0..=3) => {
                if !manifold_core::pitch_shifter::set_value(params, id, value) {
                    return 0;
                }
            }
            (NodeKind::PhaseVocoder { params }, id @ 0..=4) => {
                if !manifold_core::phase_vocoder::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::Shimmer { params }, id @ 0..=5) => {
                if !manifold_core::shimmer::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-spectral")]
            (NodeKind::Granulator { params }, id @ 0..=10) => {
                if !manifold_core::granulator::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (
                NodeKind::EffectSlot { selected, .. }
                | NodeKind::EffectSlotLegacy { selected, .. }
                | NodeKind::EffectSlotHostSwitch { selected, .. },
                0,
            ) => {
                let Some(kind) = effect_slot::supported_type(value) else {
                    return 0;
                };
                *selected = kind;
            }
            #[cfg(feature = "pack-fx")]
            (
                NodeKind::EffectSlot { mix, .. }
                | NodeKind::EffectSlotLegacy { mix, .. }
                | NodeKind::EffectSlotHostSwitch { mix, .. },
                1,
            ) => *mix = value.clamp(0.0, 1.0),
            #[cfg(feature = "pack-fx")]
            (
                NodeKind::EffectSlot { params, .. }
                | NodeKind::EffectSlotLegacy { params, .. }
                | NodeKind::EffectSlotHostSwitch { params, .. },
                id @ 2..=6,
            ) => params[id as usize - 2] = value.clamp(0.0, 1.0),
            #[cfg(feature = "pack-spectral")]
            (NodeKind::SpectrumAnalyzer { sensitivity, .. }, 0) => {
                *sensitivity = value.clamp(0.1, 8.0)
            }
            #[cfg(feature = "pack-spectral")]
            (NodeKind::SpectrumAnalyzer { smoothing, .. }, 1) => {
                *smoothing = value.clamp(0.0, 0.999)
            }
            #[cfg(feature = "pack-spectral")]
            (NodeKind::SpectrumAnalyzer { floor_db, .. }, 2) => {
                *floor_db = value.clamp(-96.0, -12.0)
            }
            #[cfg(feature = "pack-spectral")]
            (NodeKind::FftSpectrum { smoothing, .. }, 0) => *smoothing = value.clamp(0.0, 0.99),
            #[cfg(feature = "pack-spectral")]
            (NodeKind::FftSpectrum { floor_db, .. }, 1) => *floor_db = value.clamp(-96.0, -24.0),
            (NodeKind::SlewAudio { up, .. } | NodeKind::SlewControl { up, .. }, 0) => {
                *up = value.max(1.0)
            }
            (NodeKind::SlewAudio { down, .. } | NodeKind::SlewControl { down, .. }, 1) => {
                *down = value.max(1.0)
            }
            (NodeKind::AttenuverterBias { amount, .. }, 0) => *amount = value.clamp(-1.0, 1.0),
            (NodeKind::AttenuverterBias { bias, .. }, 1) => *bias = value.clamp(-1.0, 1.0),
            (NodeKind::SampleHold { mode }, 0) => *mode = value.round().clamp(0.0, 2.0) as u32,
            (NodeKind::CvMix { levels, .. }, id @ 0..=3) => {
                levels[id as usize] = value.clamp(0.0, 1.0)
            }
            (NodeKind::CvMix { offset, .. }, 4) => *offset = value.clamp(-1.0, 1.0),
            (NodeKind::CvCompare, id @ 0..=2) | (NodeKind::CvRange, id @ 0..=2) => {
                let _ = id;
                let _ = value;
                // These stateful control kernels receive initial values after prepare.
                return 0;
            }
            (
                NodeKind::EnvelopeFollower { attack_ms, .. }
                | NodeKind::EnvelopeControl { attack_ms, .. },
                0,
            ) => *attack_ms = value.clamp(0.01, 500.0),
            (
                NodeKind::EnvelopeFollower { release_ms, .. }
                | NodeKind::EnvelopeControl { release_ms, .. },
                1,
            ) => *release_ms = value.clamp(0.1, 5000.0),
            (
                NodeKind::EnvelopeFollower { sensitivity, .. }
                | NodeKind::EnvelopeControl { sensitivity, .. },
                2,
            ) => *sensitivity = value.clamp(0.01, 16.0),
            (
                NodeKind::EnvelopeFollower { highpass_hz, .. }
                | NodeKind::EnvelopeControl { highpass_hz, .. },
                3,
            ) => *highpass_hz = value.clamp(5.0, 4000.0),
            (
                NodeKind::EnvelopeFollower { mode, .. } | NodeKind::EnvelopeControl { mode, .. },
                4,
            ) => *mode = value.round().clamp(0.0, 2.0) as u32,
            #[cfg(feature = "pack-fx")]
            (NodeKind::Compressor { params }, id) => {
                if !compressor::set_value(params, id, value) {
                    return 0;
                }
            }
            #[cfg(feature = "pack-fx")]
            (NodeKind::Limiter { params }, id) => {
                if !limiter::set_value(params, id, value) {
                    return 0;
                }
            }
            _ => return 0,
        }
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_prepare(sample_rate: f32, max_frames: u32) -> u32 {
    if !sample_rate.is_finite()
        || !(8_000.0..=384_000.0).contains(&sample_rate)
        || !(1..=8192).contains(&max_frames)
    {
        return 0;
    }
    let capacity = max_frames as usize;
    let fallback = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Svf,
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 1,
                to: 2,
                input_port: 0,
                output_port: 0,
            },
            Connection {
                from: 2,
                to: 3,
                input_port: 0,
                output_port: 0,
            },
        ],
    };
    let description = GRAPH_BUILDER.with(|slot| {
        let mut slot = slot.borrow_mut();
        match slot.take() {
            Some(builder)
                if builder.description.nodes.len() == builder.expected_nodes
                    && builder.description.connections.len() == builder.expected_connections =>
            {
                Some((builder.description, builder.patchable, builder.io))
            }
            Some(_) => None,
            None => Some((fallback, false, None)),
        }
    });
    let Some((description, patchable, io)) = description else {
        return 0;
    };
    let plan = with_custom_registry(|registry| {
        description.compile_with_registry(sample_rate, capacity, patchable, io.as_ref(), registry)
    });
    let Ok(plan) = plan else {
        return 0;
    };
    let input_channels = io.as_ref().map_or(4, |l| l.inputs.iter().map(|b| b.channels).sum());
    let output_channels = io.as_ref().map_or(2, |l| l.outputs.iter().map(|b| b.channels).sum::<usize>().max(2));
    let Ok(input) = manifold_core::io::prepare_planar_buffer(input_channels, capacity) else { return 0; };
    let Ok(output) = manifold_core::io::prepare_planar_buffer(output_channels, capacity) else { return 0; };
    ENGINE.with(|slot| {
        *slot.borrow_mut() = Some(WorkletEngine {
            plan,
            capacity,
            input,
            output,
            events: Vec::with_capacity(256),
            live_state: vec![LiveStateRecord::default(); description.nodes.len()],
            sample_upload: None,
            resource_upload: None,
            command_args: Vec::new(),
            sample_replace_upload: None,
            capture_publish: None,
            partial_upload: None,
            temporal_upload: None,
            temporal_raw_upload: None,
        });
    });
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_input_ptr() -> *mut f32 {
    ENGINE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .map_or(std::ptr::null_mut(), |engine| engine.input.as_mut_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_output_ptr() -> *const f32 {
    ENGINE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or(std::ptr::null(), |engine| engine.output.as_ptr())
    })
}

/// Off-callback state bridge for independently prepared graph runtimes.
/// The returned records are valid until the next export or graph preparation.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_live_state_export() -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            engine
                .plan
                .export_live_state_records(&mut engine.live_state) as u32
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_live_state_ptr() -> *mut LiveStateRecord {
    ENGINE.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .map_or(std::ptr::null_mut(), |engine| {
                engine.live_state.as_mut_ptr()
            })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_live_state_import(count: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let count = count as usize;
            if count > engine.live_state.len() {
                return 0;
            }
            engine
                .plan
                .import_live_state_records(&engine.live_state[..count]) as u32
        })
    })
}

/// Reserve interleaved stereo storage before playback. Call commit after writing through the pointer.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_set_parameter(id: u32, value: f32) -> u32 {
    manifold_set_node_parameter(2, id, value)
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_set_node_parameter(node_id: u32, id: u32, value: f32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(engine.plan.set_parameter(node_id.into(), id, value))
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_directional_configure(oscillator_id: u32, sample_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(
                engine
                    .plan
                    .configure_main_directional(oscillator_id.into(), sample_id.into()),
            )
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_directional_parameter(id: u32, value: f32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(engine.plan.set_main_directional_parameter(id, value))
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_pitch_configure(vocoder_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(engine.plan.configure_main_pitch(vocoder_id.into()))
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_main_pitch_parameter(id: u32, value: f32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(engine.plan.set_main_pitch_parameter(id, value))
        })
    })
}

/// Bounded MIDI transform trace, read from a worklet message handler between process calls.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_midi_trace_count() -> u32 {
    ENGINE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or(0, |engine| engine.plan.midi_trace_count() as u32)
    })
}

/// Fields: sequence, node, frame offset, kind, channel, note/LSB, velocity/MSB, emitted.
/// Returns u32::MAX for an invalid index or field.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_midi_trace_field(index: u32, field: u32) -> u32 {
    ENGINE.with(|slot| {
        let slot = slot.borrow();
        let Some(entry) = slot
            .as_ref()
            .and_then(|engine| engine.plan.midi_trace_entry(index as usize))
        else {
            return u32::MAX;
        };
        midi_trace_field(entry, field)
    })
}

fn midi_trace_field(entry: manifold_core::graph::MidiTraceEntry, field: u32) -> u32 {
    let (kind, channel, note, velocity) = match entry.kind {
        EventKind::NoteOn {
            channel,
            note,
            velocity,
        } => (0, channel as u32, note as u32, velocity as u32),
        EventKind::NoteOff { channel, note } => (1, channel as u32, note as u32, 0),
        EventKind::AllNotesOff => (2, 0, 0, 0),
        EventKind::PitchBend { channel, value } => {
            (3, channel as u32, (value & 127) as u32, (value >> 7) as u32)
        }
        EventKind::ControlChange { channel, controller, value } => {
            (4, channel as u32, controller as u32, value as u32)
        }
        EventKind::Control { index, value } => (5, 0, index as u32, value.to_bits()),
    };
    match field {
        0 => entry.sequence,
        1 => entry.node as u32,
        2 => entry.offset as u32,
        3 => kind,
        4 => channel,
        5 => note,
        6 => velocity,
        7 => u32::from(entry.emitted),
        _ => u32::MAX,
    }
}

/// Source ID zero disconnects the target. Called between process blocks only.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_set_route(target_id: u32, port: u32, source_id: u32) -> u32 {
    manifold_set_route_from(target_id, port, source_id, 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_set_route_from(
    target_id: u32,
    port: u32,
    source_id: u32,
    output_port: u32,
) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(
                engine
                    .plan
                    .set_route_from(
                        target_id.into(),
                        port as usize,
                        (source_id != 0).then_some((source_id.into(), output_port as usize)),
                    )
                    .is_ok(),
            )
        })
    })
}

/// 1 means reachable from Output, 0 means parked, 2 means missing.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_node_active(node_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|engine| engine.plan.node_active(node_id.into()))
            .map_or(2, u32::from)
    })
}

/// Read one bounded meter value after a process block; NaN means no such meter.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_get_node_meter(node_id: u32, band: u32) -> f32 {
    ENGINE.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|engine| engine.plan.node_meter(node_id.into(), band as usize))
            .unwrap_or(f32::NAN)
    })
}

/// Read the prepared EQ8's effective transfer magnitude without changing DSP state.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_eq8_response_db(node_id: u32, frequency: f32) -> f32 {
    ENGINE.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|engine| engine.plan.eq8_response_db(node_id.into(), frequency))
            .unwrap_or(f32::NAN)
    })
}

/// A stopped loop take's frame count; zero means empty, recording, or wrong node.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_length(node_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|engine| engine.plan.capture_length(node_id.into()))
            .and_then(|frames| u32::try_from(frames).ok())
            .unwrap_or(0)
    })
}

/// The retrospective ring's next write offset. `u32::MAX` means unavailable;
/// zero is a valid offset at startup and after wrapping.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_write_offset(node_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|engine| engine.plan.retrospective_cursor(node_id.into()))
            .and_then(|(offset, _)| u32::try_from(offset).ok())
            .unwrap_or(u32::MAX)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_capacity(node_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|engine| engine.plan.capture_capacity(node_id.into()))
            .and_then(|capacity| u32::try_from(capacity).ok())
            .unwrap_or(0)
    })
}

/// The original free trigger measures one circular span between two cursor
/// reads. The host reads and stages both on the AudioWorklet thread.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_free_frames(start: u32, end: u32, capacity: u32) -> u32 {
    if start >= capacity || end >= capacity {
        return 0;
    }
    manifold_core::capture_timing::free_frames_from_offsets(
        i64::from(start),
        i64::from(end),
        capacity,
    )
    .unwrap_or(0)
}

/// Preallocate a bounded capture window before audio starts.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_stage_reserve(node_id: u32, frames: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(
                engine
                    .plan
                    .reserve_capture_staging(node_id.into(), frames as usize),
            )
        })
    })
}

/// Begin a frozen recording-window copy; later render blocks advance it in bounded slices.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_stage_begin(node_id: u32, requested_frames: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(
                engine
                    .plan
                    .begin_prepared_capture_staging(node_id.into(), requested_frames as usize),
            )
        })
    })
}

/// Convert a browser tempo and bar length to the original sample-synth frame
/// decision. Hosts with an explicit samples-per-bar value use the core helper.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_tempo_frames(
    sample_rate: f64,
    tempo_bpm: f64,
    bars: f64,
) -> u32 {
    manifold_core::capture_timing::samples_per_bar(None, sample_rate, tempo_bpm)
        .and_then(|samples| manifold_core::capture_timing::retrospective_frames(samples, bars))
        .unwrap_or(0)
}

/// Convert an explicit meter and tempo into the same bounded retrospective
/// frame decision used by native hosts.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_meter_frames(
    sample_rate: f64,
    tempo_bpm: f64,
    numerator: u32,
    denominator: u32,
    bars: f64,
) -> u32 {
    manifold_core::capture_timing::samples_per_bar_at_meter(
        sample_rate,
        tempo_bpm,
        numerator,
        denominator,
    )
    .and_then(|samples| manifold_core::capture_timing::retrospective_frames(samples, bars))
    .unwrap_or(0)
}

/// 0 idle/invalid, 1 copying, 2 ready.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_stage_status(node_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|engine| engine.plan.capture_staging_status(node_id.into()))
            .map_or(0, |ready| if ready { 2 } else { 1 })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_stage_length(node_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|engine| engine.plan.capture_staged_length(node_id.into()))
            .and_then(|frames| u32::try_from(frames).ok())
            .unwrap_or(0)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_stage_cancel(node_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            if engine
                .capture_publish
                .as_ref()
                .is_some_and(|job| job.capture == node_id)
            {
                engine.capture_publish = None;
            }
            u32::from(engine.plan.cancel_capture_staging(node_id.into()))
        })
    })
}

/// Allocate the destination vector once in a user-triggered message handler.
/// Its pages are filled in bounded slices after subsequent render blocks.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_stage_publish_begin(
    capture_id: u32,
    instrument_id: u32,
    source_rate: f32,
) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let Some(frames) = engine.plan.capture_staged_length(capture_id.into()) else {
                return 0;
            };
            if capture_id == instrument_id
                || !engine.plan.accepts_sample_instrument(instrument_id.into())
                || engine.capture_publish.is_some()
                || !source_rate.is_finite()
                || !(8_000.0..=384_000.0).contains(&source_rate)
                || frames == 0
            {
                return 0;
            }
            let Some(count) = frames.checked_mul(2) else { return 0; };
            let mut stereo = Vec::new();
            if stereo.try_reserve_exact(count).is_err() { return 0; }
            engine.capture_publish = Some(CapturePublish {
                capture: capture_id,
                instrument: instrument_id,
                source_rate,
                frames,
                copied: 0,
                stereo,
            });
            1
        })
    })
}

/// Copy at most 2,048 frames into already reserved storage after a render
/// block. Return 1 while copying, 2 when ready for control-side publication.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_stage_publish_step(max_frames: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let Some(job) = engine.capture_publish.as_mut() else {
                return 0;
            };
            if max_frames == 0
                || engine.plan.capture_staged_length(job.capture.into()) != Some(job.frames)
            {
                engine.capture_publish = None;
                return 0;
            }
            if job.copied == job.frames {
                return 2;
            }
            let next = (job.copied + (max_frames as usize).min(2048)).min(job.frames);
            job.stereo.resize(next * 2, 0.0);
            let copied = engine.plan.copy_capture_staged_interleaved(
                job.capture.into(),
                job.copied,
                &mut job.stereo[job.copied * 2..next * 2],
            );
            if copied != next - job.copied {
                engine.capture_publish = None;
                return 0;
            }
            job.copied = next;
            if next == job.frames { 2 } else { 1 }
        })
    })
}

/// Move the complete source into the instrument in a message handler. This
/// does no full-window PCM copy; held notes retain their previous source.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_stage_publish_finish() -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            let Some(job) = engine.capture_publish.take() else {
                return 0;
            };
            if job.copied != job.frames {
                engine.capture_publish = Some(job);
                return 0;
            }
            let accepted = engine.plan.publish_prepared_sample_to_instrument(
                job.instrument.into(),
                job.stereo,
                job.source_rate,
            );
            if accepted {
                engine.plan.cancel_capture_staging(job.capture.into());
            }
            u32::from(accepted)
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_stage_publish(capture_id: u32, instrument_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            if engine.capture_publish.is_some() {
                return 0;
            }
            u32::from(
                engine
                    .plan
                    .publish_staged_capture_to_instrument(capture_id.into(), instrument_id.into()),
            )
        })
    })
}

/// Copy a chunk as interleaved stereo into the prepared output scratch buffer.
/// Call only between process blocks; the next process() overwrites this buffer.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_copy(node_id: u32, start_frame: u32, frames: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            if frames == 0 || frames as usize > engine.capacity {
                return 0;
            }
            engine.plan.copy_capture_interleaved(
                node_id.into(),
                start_frame as usize,
                &mut engine.output[..frames as usize * 2],
            ) as u32
        })
    })
}

/// Copy a bounded chunk from the frozen window into prepared output scratch.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_stage_copy(node_id: u32, start_frame: u32, frames: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            if frames == 0 || frames as usize > engine.capacity {
                return 0;
            }
            engine.plan.copy_capture_staged_interleaved(
                node_id.into(),
                start_frame as usize,
                &mut engine.output[..frames as usize * 2],
            ) as u32
        })
    })
}

/// Publish a stopped loop take to a running sample instrument between blocks.
/// Returns zero for an empty/recording capture or a wrong destination.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_capture_publish(capture_id: u32, instrument_id: u32) -> u32 {
    ENGINE.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |engine| {
            u32::from(
                engine
                    .plan
                    .publish_capture_to_instrument(capture_id.into(), instrument_id.into()),
            )
        })
    })
}

/// Queue a typed event at a frame offset in the next process block.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_event_push(
    node_id: u32,
    offset: u32,
    kind: u32,
    channel: u32,
    note: u32,
    velocity: u32,
    value_bits: u32,
) -> u32 {
    let Some(kind) = decode_graph_event(kind, channel, note, velocity, value_bits) else {
        return 0;
    };
    ENGINE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(engine) = slot.as_mut() else {
            return 0;
        };
        push_graph_event(engine, node_id, offset, kind, engine.capacity as u32)
    })
}

/// `value_bits` carries an IEEE-754 f32 for kind 5; MIDI kinds ignore it.
fn decode_graph_event(
    kind: u32,
    channel: u32,
    note: u32,
    velocity: u32,
    value_bits: u32,
) -> Option<EventKind> {
    Some(match kind {
        0 if channel <= 15 && note <= 127 && velocity <= 127 => EventKind::NoteOn {
            channel: channel as u8,
            note: note as u8,
            velocity: velocity as u8,
        },
        1 if channel <= 15 && note <= 127 => EventKind::NoteOff {
            channel: channel as u8,
            note: note as u8,
        },
        2 => EventKind::AllNotesOff,
        3 if channel <= 15 && note <= 127 && velocity <= 127 => EventKind::PitchBend {
            channel: channel as u8,
            value: ((velocity << 7) | note) as u16,
        },
        4 if channel <= 15 && note <= 127 && velocity <= 127 => EventKind::ControlChange {
            channel: channel as u8,
            controller: note as u8,
            value: velocity as u8,
        },
        5 if note <= 255 && f32::from_bits(value_bits).is_finite() => EventKind::Control {
            index: note as u8,
            value: f32::from_bits(value_bits),
        },
        _ => return None,
    })
}

fn push_graph_event(
    engine: &mut WorkletEngine,
    node_id: u32,
    offset: u32,
    kind: EventKind,
    block_frames: u32,
) -> u32 {
    if block_frames == 0
        || block_frames > engine.capacity as u32
        || offset >= block_frames
        || engine.events.len() == engine.events.capacity()
        || engine
            .events
            .last()
            .is_some_and(|last| last.offset > offset as usize)
        || !engine.plan.accepts_events(node_id.into())
    {
        return 0;
    }
    engine.events.push(TimedEvent {
        node: node_id.into(),
        offset: offset as usize,
        kind,
    });
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_process(frames: u32) -> u32 {
    ENGINE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(engine) = slot.as_mut() else {
            return 0;
        };
        process_engine(engine, frames)
    })
}

fn process_engine(engine: &mut WorkletEngine, frames: u32) -> u32 {
    let frames = frames as usize;
    if frames > engine.capacity {
        return 0;
    }
    if let Some(layout) = engine.plan.io_layout() {
        let channels = layout.outputs.iter().map(|b| b.channels).sum::<usize>();
        let result = engine.plan.process_io_planar(
            &engine.input,
            &mut engine.output[..channels * engine.capacity],
            engine.capacity,
            frames,
            &engine.events,
        );
        engine.events.clear();
        if result.is_err() {
            engine.output.fill(0.0);
            return 0;
        }
        return 1;
    }
    let (main, sidechain) = engine.input.split_at(engine.capacity * 2);
    let (left_in, right_in) = main.split_at(engine.capacity);
    let (side_left, side_right) = sidechain.split_at(engine.capacity);
    let (left_out, right_out) = engine.output.split_at_mut(engine.capacity);
    let result = engine.plan.process_with_events_sidechain(
        [&left_in[..frames], &right_in[..frames]],
        Some([&side_left[..frames], &side_right[..frames]]),
        [&mut left_out[..frames], &mut right_out[..frames]],
        &engine.events,
    );
    engine.events.clear();
    if result.is_err() {
        left_out[..frames].fill(0.0);
        right_out[..frames].fill(0.0);
        return 0;
    }
    1
}
