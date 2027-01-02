//! Thin, single-instance AudioWorklet ABI. Graph and buffers are allocated only at prepare.

use manifold_core::events::{EventKind, TimedEvent};
use manifold_core::graph::{
    Connection, ExecutionPlan, GraphDescription, LiveStateRecord, ModulationConfig, NodeKind,
    NodeSpec,
};
use manifold_core::io::IoLayout;
use manifold_core::io::prepare_planar_buffer;
use std::cell::RefCell;

mod custom_abi;
mod external_abi;
#[cfg(feature = "prepared-worklet")]
mod prepared_worklet;
pub use custom_abi::{register_custom_node_factory, with_custom_registry};
mod sample_abi;

struct WorkletEngine {
    plan: ExecutionPlan,
    capacity: usize,
    input: Vec<f32>,
    output: Vec<f32>,
    events: Vec<TimedEvent>,
    live_state: Vec<LiveStateRecord>,
    resource_upload: Option<ResourceUpload>,
    resource_export: Vec<f32>,
    resource_export_meta_len: usize,
    resource_export_data_len: usize,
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

struct GraphBuilder {
    description: GraphDescription,
    expected_nodes: usize,
    expected_connections: usize,
    patchable: bool,
    io: Option<IoLayout>,
    io_upload: Vec<u8>,
    modulation: ModulationConfig,
    command_args: Vec<f32>,
}

thread_local! {
    static ENGINE: RefCell<Option<WorkletEngine>> = const { RefCell::new(None) };
    static GRAPH_BUILDER: RefCell<Option<GraphBuilder>> = const { RefCell::new(None) };
}

/// Zero-allocation panic containment for C ABI entrypoints.
#[inline]
pub(crate) fn ffi_guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(fallback)
}

/// Zero-allocation panic containment for void C ABI entrypoints.
#[inline]
pub(crate) fn ffi_guard_void(f: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_version() -> u32 {
    ffi_guard(0, || 5)
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_begin(node_count: u32, connection_count: u32) -> u32 {
    ffi_guard(0, || {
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
                modulation: ModulationConfig::default(),
                command_args: Vec::new(),
            });
        });
        1
    })
}

/// Retain prepared kernels for bounded, allocation-free route edits after start.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_io_begin(bytes: u32) -> u32 {
    ffi_guard(0, || {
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
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_io_ptr() -> *mut u8 {
    ffi_guard(std::ptr::null_mut(), || {
        GRAPH_BUILDER.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .map_or(std::ptr::null_mut(), |b| b.io_upload.as_mut_ptr())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_io_commit() -> u32 {
    ffi_guard(0, || {
        GRAPH_BUILDER.with(|slot| {
            let mut slot = slot.borrow_mut();
            let Some(builder) = slot.as_mut() else {
                return 0;
            };
            let Ok(layout) = IoLayout::from_json_bytes(&builder.io_upload, &builder.description)
            else {
                return 0;
            };
            builder.io = Some(layout);
            builder.io_upload.clear();
            1
        })
    })
}

/// Retain prepared kernels for bounded, allocation-free route edits after start.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_patchable(enabled: u32) -> u32 {
    ffi_guard(0, || {
        GRAPH_BUILDER.with(|slot| {
            let mut slot = slot.borrow_mut();
            let Some(builder) = slot.as_mut() else {
                return 0;
            };
            builder.patchable = enabled != 0;
            1
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_node(id: u32, kind: u32, a: f32, b: f32) -> u32 {
    ffi_guard(0, || {
        let Some(kind) = NodeKind::from_abi_code(kind, a, b) else {
            return 0;
        };
        add_node(id, kind)
    })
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
    ffi_guard(0, || manifold_graph_edge_ports(from, 0, to, input_port))
}

/// Add a connection from an explicit source output to a target input.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_edge_ports(
    from: u32,
    output_port: u32,
    to: u32,
    input_port: u32,
) -> u32 {
    ffi_guard(0, || {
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
    })
}

/// Finish initial control application before loading resources or processing.
/// This resets a freshly prepared plan through the shared core lifecycle.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_reset_processing() -> u32 {
    ffi_guard(0, || {
        ENGINE.with(|slot| {
            slot.borrow_mut().as_mut().map_or(0, |engine| {
                engine.plan.reset_processing();
                1
            })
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
    ffi_guard(0, || {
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
                (NodeKind::Mixer { pans, .. }, id @ 33..=64)
                    if (id as usize - 32) <= pans.len() =>
                {
                    pans[id as usize - 33] = value.clamp(-1.0, 1.0)
                }
                (NodeKind::Oscillator { waveform, .. }, 0) => {
                    *waveform = value.round().clamp(0.0, 4.0) as u32
                }
                (NodeKind::Oscillator { frequency, .. }, 1) => {
                    *frequency = value.clamp(1.0, 20_000.0)
                }
                (NodeKind::Oscillator { amplitude, .. }, 2) => *amplitude = value.clamp(0.0, 1.0),
                (NodeKind::NoiseGenerator { level, .. }, 0) => *level = value.clamp(0.0, 1.0),
                (NodeKind::NoiseGenerator { color, .. }, 1) => *color = value.clamp(0.0, 1.0),
                (NodeKind::NoiseGenerator { .. }, 2) => {
                    if (value - 1.0).abs() > 1e-6 {
                        return 0;
                    }
                }
                (NodeKind::Lfo { waveform, .. }, 0) => {
                    *waveform = value.round().clamp(0.0, 2.0) as u32
                }
                (NodeKind::Lfo { rate, .. }, 1) => *rate = value.clamp(0.05, 20.0),
                (NodeKind::ModulatedGain { base, .. }, 0) => *base = value.clamp(0.0, 2.0),
                (NodeKind::ModulatedGain { depth, .. }, 1) => *depth = value.clamp(-2.0, 2.0),
                (NodeKind::PhraseGain { amount, .. }, 0) => *amount = value.clamp(0.0, 1.0),
                (NodeKind::PhraseGain { reference, .. }, 1) => *reference = value.clamp(0.05, 0.6),
                (NodeKind::ModulatedSvf { depth_hz }, 3) => {
                    *depth_hz = value.clamp(-20_000.0, 20_000.0)
                }
                (NodeKind::RingModulator { params }, id @ 0..=4) => {
                    if !manifold_core::ring_modulator::set_value(params, id, value) {
                        return 0;
                    }
                }
                (NodeKind::SlewAudio { up, .. } | NodeKind::SlewControl { up, .. }, 0) => {
                    *up = value.max(0.0)
                }
                (NodeKind::SlewAudio { down, .. } | NodeKind::SlewControl { down, .. }, 1) => {
                    *down = value.max(0.0)
                }
                (NodeKind::SlewAudio { .. } | NodeKind::SlewControl { .. }, 2) => {
                    if value >= 0.5 {
                        return 0;
                    }
                }
                (NodeKind::AttenuverterBias { amount, .. }, 0) => *amount = value.clamp(-1.0, 1.0),
                (NodeKind::AttenuverterBias { bias, .. }, 1) => *bias = value.clamp(-1.0, 1.0),
                (NodeKind::AttenuverterBias { .. }, 2) => {
                    if value >= 0.5 {
                        return 0;
                    }
                }
                (NodeKind::SampleHold { mode }, 0) => *mode = value.round().clamp(0.0, 2.0) as u32,
                (NodeKind::CvMix { levels, .. }, id @ 0..=3) => {
                    levels[id as usize] = value.clamp(0.0, 1.0)
                }
                (NodeKind::CvMix { offset, .. }, 4) => *offset = value.clamp(-1.0, 1.0),
                (NodeKind::CvMix { .. }, 5) => {
                    if value >= 0.5 {
                        return 0;
                    }
                }
                (NodeKind::VoiceAllocator { .. }, 4) => {
                    if value > 0.0 {
                        return 0;
                    }
                }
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
                    NodeKind::EnvelopeFollower { mode, .. }
                    | NodeKind::EnvelopeControl { mode, .. },
                    4,
                ) => *mode = value.round().clamp(0.0, 2.0) as u32,
                _ => return 0,
            }
            1
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_prepare(sample_rate: f32, max_frames: u32) -> u32 {
    ffi_guard(0, || {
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
                        && builder.description.connections.len()
                            == builder.expected_connections =>
                {
                    Some((
                        builder.description,
                        builder.patchable,
                        builder.io,
                        builder.modulation,
                    ))
                }
                Some(_) => None,
                None => Some((fallback, false, None, ModulationConfig::default())),
            }
        });
        let Some((description, patchable, io, modulation)) = description else {
            return 0;
        };
        let plan = with_custom_registry(|registry| {
            if modulation.is_non_empty() {
                description.compile_with_modulation(
                    sample_rate,
                    capacity,
                    patchable,
                    io.as_ref(),
                    registry,
                    &modulation,
                )
            } else {
                description.compile_with_registry(
                    sample_rate,
                    capacity,
                    patchable,
                    io.as_ref(),
                    registry,
                )
            }
        });
        let Ok(plan) = plan else {
            return 0;
        };
        let input_channels = io
            .as_ref()
            .map_or(4, |l| l.inputs.iter().map(|b| b.channels).sum());
        let output_channels = io.as_ref().map_or(2, |l| {
            l.outputs.iter().map(|b| b.channels).sum::<usize>().max(2)
        });
        let Ok(input) = manifold_core::io::prepare_planar_buffer(input_channels, capacity) else {
            return 0;
        };
        let Ok(output) = manifold_core::io::prepare_planar_buffer(output_channels, capacity) else {
            return 0;
        };
        // Mutated inside the wasm32 off-clock warm-up block below.
        #[allow(unused_mut)]
        let mut engine = WorkletEngine {
            plan,
            capacity,
            input,
            output,
            events: Vec::with_capacity(256),
            live_state: vec![LiveStateRecord::default(); description.nodes.len()],
            resource_upload: None,
            resource_export: vec![0.0; (capacity * 2 + 16).max(1408)],
            resource_export_meta_len: 0,
            resource_export_data_len: 0,
            command_args: vec![0.0; 2563],
        };
        #[cfg(target_arch = "wasm32")]
        {
            // Trigger lazy Wasm/JS-bridge JIT compilation of the core process loop
            // once off-clock at prepare time so the first audio callback never spikes.
            let warm_frames = 128.min(engine.capacity) as u32;
            process_engine(&mut engine, warm_frames);
            engine.plan.reset_processing();
            engine.output.fill(0.0);
        }
        ENGINE.with(|slot| {
            *slot.borrow_mut() = Some(engine);
        });
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_input_ptr() -> *mut f32 {
    ffi_guard(std::ptr::null_mut(), || {
        ENGINE.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .map_or(std::ptr::null_mut(), |engine| engine.input.as_mut_ptr())
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_output_ptr() -> *const f32 {
    ffi_guard(std::ptr::null(), || {
        ENGINE.with(|slot| {
            slot.borrow()
                .as_ref()
                .map_or(std::ptr::null(), |engine| engine.output.as_ptr())
        })
    })
}

/// Off-callback state bridge for independently prepared graph runtimes.
/// The returned records are valid until the next export or graph preparation.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_live_state_export() -> u32 {
    ffi_guard(0, || {
        ENGINE.with(|slot| {
            slot.borrow_mut().as_mut().map_or(0, |engine| {
                engine
                    .plan
                    .export_live_state_records(&mut engine.live_state) as u32
            })
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_live_state_ptr() -> *mut LiveStateRecord {
    ffi_guard(std::ptr::null_mut(), || {
        ENGINE.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .map_or(std::ptr::null_mut(), |engine| {
                    engine.live_state.as_mut_ptr()
                })
        })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_graph_live_state_import(count: u32) -> u32 {
    ffi_guard(0, || {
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
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_set_node_parameter(node_id: u32, id: u32, value: f32) -> u32 {
    ffi_guard(0, || {
        ENGINE.with(|slot| {
            slot.borrow_mut().as_mut().map_or(0, |engine| {
                u32::from(engine.plan.set_parameter(node_id.into(), id, value))
            })
        })
    })
}

/// Bounded MIDI transform trace, read from a worklet message handler between process calls.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_midi_trace_count() -> u32 {
    ffi_guard(0, || {
        ENGINE.with(|slot| {
            slot.borrow()
                .as_ref()
                .map_or(0, |engine| engine.plan.midi_trace_count() as u32)
        })
    })
}

/// Fields: sequence, node, frame offset, kind, channel, note/LSB, velocity/MSB, emitted.
/// Returns u32::MAX for an invalid index or field.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_midi_trace_field(index: u32, field: u32) -> u32 {
    ffi_guard(u32::MAX, || {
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
        EventKind::NoteOnId {
            channel,
            note,
            velocity,
            ..
        } => (
            0,
            channel as u32,
            note as u32,
            (velocity.clamp(0.0, 1.0) * 127.0).round() as u32,
        ),
        EventKind::NoteOffId { channel, note, .. } => (1, channel as u32, note as u32, 0),
        EventKind::AllNotesOff | EventKind::Panic => (2, 0, 0, 0),
        EventKind::PitchBend { channel, value } => {
            (3, channel as u32, (value & 127) as u32, (value >> 7) as u32)
        }
        EventKind::ControlChange {
            channel,
            controller,
            value,
        } => (4, channel as u32, controller as u32, value as u32),
        EventKind::Control { index, value } => (5, 0, index as u32, value.to_bits()),
        EventKind::ChannelPressure { channel, pressure } => (6, channel as u32, pressure as u32, 0),
        EventKind::PolyPressure {
            channel,
            note,
            pressure,
        } => (7, channel as u32, note as u32, pressure as u32),
        EventKind::NoteExpression {
            channel,
            note,
            expression_id,
            ..
        } => (8, channel as u32, note as u32, expression_id),
        EventKind::NoteExpressionId {
            channel,
            note,
            expression_id,
            ..
        } => (12, channel as u32, note as u32, expression_id),
        _ => (u32::MAX, 0, 0, 0),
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
pub extern "C" fn manifold_set_route_from(
    target_id: u32,
    port: u32,
    source_id: u32,
    output_port: u32,
) -> u32 {
    ffi_guard(0, || {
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
    })
}

/// 1 means reachable from Output, 0 means parked, 2 means missing.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_node_active(node_id: u32) -> u32 {
    ffi_guard(2, || {
        ENGINE.with(|slot| {
            slot.borrow()
                .as_ref()
                .and_then(|engine| engine.plan.node_active(node_id.into()))
                .map_or(2, u32::from)
        })
    })
}

/// Total critical-path processing latency of the compiled graph in samples (PDC).
#[unsafe(no_mangle)]
pub extern "C" fn manifold_latency() -> u32 {
    ffi_guard(0, || {
        ENGINE.with(|slot| {
            slot.borrow()
                .as_ref()
                .map_or(0, |engine| engine.plan.latency_samples() as u32)
        })
    })
}

/// Update host transport state before the next process block. Zero allocation.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_set_transport(
    playing: u32,
    tempo_bpm: f64,
    ppq_position: f64,
    bar_start_ppq: f64,
    time_sig_num: u32,
    time_sig_den: u32,
    valid: u32,
) {
    ffi_guard_void(|| {
        ENGINE.with(|slot| {
            if let Some(engine) = slot.borrow_mut().as_mut() {
                engine.plan.set_transport(manifold_core::TransportState {
                    playing: playing != 0,
                    tempo_bpm: if tempo_bpm.is_finite() && tempo_bpm > 0.0 {
                        tempo_bpm
                    } else {
                        120.0
                    },
                    ppq_position: if ppq_position.is_finite() {
                        ppq_position
                    } else {
                        0.0
                    },
                    bar_start_ppq: if bar_start_ppq.is_finite() {
                        bar_start_ppq
                    } else {
                        0.0
                    },
                    time_sig_num: time_sig_num.clamp(1, u16::MAX as u32) as u16,
                    time_sig_den: time_sig_den.clamp(1, u16::MAX as u32) as u16,
                    valid: valid != 0,
                });
            }
        });
    });
}

/// Enable or disable universal opt-in zero-CPU idle sleep for unused/silent FX branches.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_set_idle_sleep(enabled: u32) {
    ffi_guard_void(|| {
        ENGINE.with(|slot| {
            if let Some(engine) = slot.borrow_mut().as_mut() {
                engine.plan.set_idle_sleep(enabled != 0);
            }
        });
    });
}

/// Read one bounded meter value after a process block; NaN means no such meter.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_get_node_meter(node_id: u32, band: u32) -> f32 {
    ffi_guard(f32::NAN, || {
        ENGINE.with(|slot| {
            slot.borrow()
                .as_ref()
                .and_then(|engine| engine.plan.node_meter(node_id.into(), band as usize))
                .unwrap_or(f32::NAN)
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
    ffi_guard(0, || {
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
    })
}

/// Kinds 9–12 share the typed manifold-node-v1 codec. Kind 12 packs
/// channel | (note << 8) in the first word, expression ID in the second,
/// note ID in the third. `value_bits` is IEEE-754 f32 for kinds 5, 8, 9, 12.
fn decode_graph_event(
    kind: u32,
    channel: u32,
    note: u32,
    velocity: u32,
    value_bits: u32,
) -> Option<EventKind> {
    Some(match kind {
        9 if channel <= 15 && note <= 127 => {
            return manifold_core::node_abi::decode_event(
                kind,
                channel,
                note,
                velocity,
                f32::from_bits(value_bits),
            );
        }
        10 if (channel <= 15 || channel == 255) && (note <= 127 || note == 255) => {
            return manifold_core::node_abi::decode_event(
                kind,
                channel,
                note,
                velocity,
                f32::from_bits(value_bits),
            );
        }
        11 | 12 => {
            return manifold_core::node_abi::decode_event(
                kind,
                channel,
                note,
                velocity,
                f32::from_bits(value_bits),
            );
        }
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
        6 if channel <= 15 && note <= 127 => EventKind::ChannelPressure {
            channel: channel as u8,
            pressure: note as u8,
        },
        7 if channel <= 15 && note <= 127 && velocity <= 127 => EventKind::PolyPressure {
            channel: channel as u8,
            note: note as u8,
            pressure: velocity as u8,
        },
        8 if (channel <= 15 || channel == 255)
            && (note <= 127 || note == 255)
            && f32::from_bits(value_bits).is_finite() =>
        {
            EventKind::NoteExpression {
                channel: channel as u8,
                note: note as u8,
                expression_id: velocity,
                value: f64::from(f32::from_bits(value_bits)),
            }
        }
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
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ENGINE.with(|slot| {
            let mut slot = slot.borrow_mut();
            let Some(engine) = slot.as_mut() else {
                return 0;
            };
            process_engine(engine, frames)
        })
    })) {
        Ok(code) => code,
        Err(_) => {
            zero_engine_output(frames);
            0
        }
    }
}

/// Zero the active output buffer after a caught audio-thread panic.
/// Allocation-free and lock-free: safe to run inside the audio callback.
fn zero_engine_output(frames: u32) {
    ENGINE.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && let Some(engine) = slot.as_mut()
        {
            let frames = frames as usize;
            if frames > 0 && frames <= engine.capacity {
                engine.output.fill(0.0);
            }
        }
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_guard_catches_simulated_panic_and_returns_fallback() {
        let result = ffi_guard(42_u32, || -> u32 { panic!("simulated FFI panic") });
        assert_eq!(result, 42);
    }

    #[test]
    fn ffi_guard_void_catches_simulated_panic() {
        ffi_guard_void(|| panic!("simulated FFI panic"));
    }

    #[test]
    fn ffi_guard_returns_normal_value() {
        assert_eq!(ffi_guard(0, || 7), 7);
    }
}
