//! MIT-licensed Apple Audio Unit v3 (AUv3) runtime + zero-WebView native egui
//! view bridge for Manifold.
//!
//! Exports a minimal, real-time-safe C ABI (`include/manifold_auv3.h`) linked
//! as a static library (`libmanifold_auv3.a`) into the thin Objective-C++
//! `AUAudioUnit` / `AUViewController` App Extension (`macos/`).
//!
//! Real-time audio thread discipline:
//! - `manifold_auv3_render` never acquires locks, allocates/frees heap memory,
//!   or touches Objective-C/UI state.
//! - Parameter edits from the host or native UI cross a lock-free
//!   `ArrayQueue` into the audio thread; `allocate` / `deallocate` prepare and
//!   retire `GraphRuntime` off the audio thread.

mod ramps;

#[allow(dead_code)]
mod product {
    include!(concat!(env!("OUT_DIR"), "/plugin-export.rs"));
}

use std::collections::BTreeMap;
use std::ffi::c_char;
use std::ptr::{self, null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crossbeam_queue::ArrayQueue;
use manifold_core::TransportState;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::host_buffers::{RawHostBlock, RawInputs, RawOutputs};
use manifold_native::parameters::{
    HOST_SLOT_BASE, HostParameter, HostParameterDisplay, HostSurface, TimedAutomation,
    host_parameter_displays, host_slots, normalized_host_values,
};
use manifold_native::project::NativeProject;
#[cfg(feature = "native-gui")]
use manifold_plugin_host::GuiMidiEvent;
#[cfg(feature = "scripting")]
use manifold_plugin_host::InstalledScript;
#[cfg(feature = "native-gui")]
use manifold_plugin_host::editor::{EditorInbox, EditorRequest, GestureKind};
use manifold_plugin_host::{
    GraphHost, ProductMeta, attach_capture_worker, build_presentation as shared_build_presentation,
    stable_offset_sort,
};
use manifold_project_js::package::ProjectPackage;
#[cfg(feature = "scripting")]
use manifold_project_js::worker::ProjectScriptWorker;

#[cfg(feature = "native-gui")]
use manifold_native_gui::ManifoldGui;

const DEFAULT_GRAPH: &[u8] = product::DEFAULT_GRAPH;
const PARAM_QUEUE_CAP: usize = 1024;

#[repr(C)]
pub struct ManifoldAuv3ParamInfo {
    pub address: u64,
    pub min_value: f32,
    pub max_value: f32,
    pub default_value: f32,
    pub discrete: bool,
    pub name: [c_char; 128],
    pub module: [c_char; 128],
    pub unit: [c_char; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ManifoldAuv3Transport {
    pub valid: bool,
    pub playing: bool,
    pub tempo_bpm: f64,
    pub ppq_position: f64,
    pub bar_start_ppq: f64,
    pub time_sig_num: u16,
    pub time_sig_den: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ManifoldAuv3MidiEvent {
    pub sample_offset: u32,
    pub status: u8,
    pub data1: u8,
    pub data2: u8,
    pub port_index: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ManifoldAuv3ParamEvent {
    pub sample_offset: u32,
    pub address: u64,
    pub value: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ManifoldAuv3GuiGesture {
    pub kind: u8,
    pub address: u64,
    pub value: f32,
}

struct PendingParam {
    slot: usize,
    normalized: f32,
}

struct PresetEntry {
    name: String,
    values: Vec<(usize, f32)>,
}

#[derive(Default)]
struct Auv3IoShape {
    ramps: ramps::Queue,
    input_channels: Vec<usize>,
    output_channels: Vec<usize>,
}

impl Auv3IoShape {
    fn prepare(processor: &manifold_native::NativeProcessor, parameters: usize) -> Self {
        let mut shape = Self {
            ramps: ramps::Queue::prepare(parameters),
            ..Self::default()
        };
        if let Some(layout) = processor.io_layout() {
            shape.input_channels = layout.inputs.iter().map(|b| b.channels).collect();
            shape.output_channels = layout.outputs.iter().map(|b| b.channels).collect();
        }
        shape
    }
}

struct Auv3IoView<'a> {
    shape: &'a Auv3IoShape,
    in_ch: [*const f32; 2],
    out_ch: [*mut f32; 2],
}

impl RawInputs for Auv3IoView<'_> {
    fn bus_count(&self) -> usize {
        self.shape.input_channels.len()
    }

    fn channel_count(&self, bus: usize) -> usize {
        self.shape.input_channels[bus]
    }

    fn channel(&self, bus: usize, channel: usize) -> *const f32 {
        if bus == 0 {
            self.in_ch.get(channel).copied().unwrap_or(null())
        } else {
            null()
        }
    }
}

impl RawOutputs for Auv3IoView<'_> {
    fn bus_count(&self) -> usize {
        self.shape.output_channels.len()
    }

    fn channel_count(&self, bus: usize) -> usize {
        self.shape.output_channels[bus]
    }

    fn channel(&self, bus: usize, channel: usize) -> *mut f32 {
        if bus == 0 {
            self.out_ch.get(channel).copied().unwrap_or(null_mut())
        } else {
            null_mut()
        }
    }
}

pub struct ManifoldAuv3 {
    core: GraphHost<Auv3IoShape>,
    bound_slots: Vec<usize>,
    displays: BTreeMap<usize, HostParameterDisplay>,
    presets: Vec<PresetEntry>,
    param_queue: ArrayQueue<PendingParam>,
    pending_reset: AtomicBool,
    audio_poisoned: AtomicBool,
    sample_rate_bits: AtomicU64,
    has_audio_input: bool,
    has_midi_output: bool,
    #[cfg_attr(not(feature = "native-gui"), allow(dead_code))]
    editor_json: Vec<u8>,
    presentation: serde_json::Value,
}

fn copy_cstr<const N: usize>(dst: &mut [c_char; N], src: &str) {
    dst.fill(0);
    let max_len = N.saturating_sub(1);
    for (slot, byte) in dst.iter_mut().take(max_len).zip(src.bytes()) {
        *slot = byte as c_char;
    }
}

fn copy_str_to_buf(src: &str, out_buf: *mut c_char, out_cap: usize) -> usize {
    if out_buf.is_null() || out_cap < 2 {
        return 0;
    }
    let bytes = src.as_bytes();
    let len = bytes.len().min(out_cap - 1);
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf as *mut u8, len);
        *out_buf.add(len) = 0;
    }
    len
}

fn to_physical(parameter: Option<HostParameter>, normalized: f32) -> f32 {
    parameter
        .and_then(|p| p.from_normalized(normalized))
        .unwrap_or(normalized)
}

fn to_normalized(parameter: Option<HostParameter>, physical: f32) -> Option<f32> {
    if !physical.is_finite() {
        return None;
    }
    let Some(p) = parameter else {
        return Some(physical.clamp(0.0, 1.0));
    };
    let clamped = if p.discrete {
        physical.round().clamp(p.min, p.max)
    } else {
        physical.clamp(p.min, p.max)
    };
    p.to_normalized(clamped)
}

fn build_fallback_editor_json(name: &str, bytes: &[u8]) -> Vec<u8> {
    if !product::EDITOR.is_empty() {
        return product::EDITOR.to_vec();
    }
    let Ok(doc) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Vec::new();
    };
    let endpoints = doc["endpoints"].as_array().cloned().unwrap_or_default();
    let view: Vec<serde_json::Value> = endpoints
        .iter()
        .filter_map(|ep| {
            let path = ep["path"].as_str()?;
            Some(serde_json::json!({
                "type": "slider",
                "path": path,
                "label": ep["label"].as_str().unwrap_or(path),
            }))
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "name": name,
        "presentation": { "theme": "manifold-slate", "view": view },
        "endpoints": endpoints,
        "initialParameters": doc["signal"]["initialParameters"],
        "presets": doc["presets"],
    }))
    .unwrap_or_default()
}

fn extract_presets(project: &NativeProject) -> Vec<PresetEntry> {
    let surface = HostSurface::for_product(product::EXPORTED);
    project
        .presets()
        .iter()
        .enumerate()
        .filter_map(|(idx, preset)| {
            let vals = project.preset_host_values(idx, surface)?;
            Some(PresetEntry {
                name: preset.name.clone(),
                values: vals
                    .into_iter()
                    .map(|(slot, norm)| (slot, norm as f32))
                    .collect(),
            })
        })
        .collect()
}

fn inspect_graph_io(bytes: &[u8]) -> (bool, bool) {
    let Ok(doc) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return (!product::INSTRUMENT, false);
    };
    let nodes = doc["signal"]["nodes"].as_array();
    let has_io_inputs = doc["signal"]["io"]["inputs"]
        .as_array()
        .is_some_and(|list| !list.is_empty());
    let has_audio_in = has_io_inputs
        || nodes.is_some_and(|list| {
            list.iter()
                .any(|n| matches!(n["type"].as_str(), Some("audio-input" | "sidechain-input")))
        });
    let has_midi_out = nodes.is_some_and(|list| {
        list.iter()
            .any(|n| n["type"].as_str() == Some("midi-output"))
    });
    (has_audio_in || !product::INSTRUMENT, has_midi_out)
}

fn parse_midi_bytes(
    event: ManifoldAuv3MidiEvent,
    midi_nodes: &[u64],
    frames: usize,
) -> Option<TimedEvent> {
    let node_id = midi_nodes
        .get(event.port_index as usize)
        .or_else(|| midi_nodes.first())
        .copied()? as u32;
    let status = event.status;
    let kind_nibble = status & 0xF0;
    let channel = status & 0x0F;
    let kind = match kind_nibble {
        0x90 => {
            if event.data2 == 0 {
                EventKind::NoteOff {
                    channel,
                    note: event.data1 & 0x7F,
                }
            } else {
                EventKind::NoteOn {
                    channel,
                    note: event.data1 & 0x7F,
                    velocity: event.data2 & 0x7F,
                }
            }
        }
        0x80 => EventKind::NoteOff {
            channel,
            note: event.data1 & 0x7F,
        },
        0xA0 => EventKind::PolyPressure {
            channel,
            note: event.data1 & 0x7F,
            pressure: event.data2 & 0x7F,
        },
        0xB0 => {
            let cc = event.data1 & 0x7F;
            if cc == 123 || cc == 120 {
                EventKind::AllNotesOff
            } else {
                EventKind::ControlChange {
                    channel,
                    controller: cc,
                    value: event.data2 & 0x7F,
                }
            }
        }
        0xD0 => EventKind::ChannelPressure {
            channel,
            pressure: event.data1 & 0x7F,
        },
        0xE0 => {
            let value = ((event.data2 as u16 & 0x7F) << 7) | (event.data1 as u16 & 0x7F);
            EventKind::PitchBend { channel, value }
        }
        _ => return None,
    };
    let offset = (event.sample_offset as usize).min(frames.saturating_sub(1));
    Some(TimedEvent {
        offset,
        node: node_id.into(),
        kind,
    })
}

fn encode_midi_out(event: &TimedEvent, port_index: u8) -> Option<ManifoldAuv3MidiEvent> {
    let sample_offset = event.offset as u32;
    let (status, data1, data2) = match event.kind {
        EventKind::NoteOn {
            channel,
            note,
            velocity,
        } => (0x90 | (channel & 0x0F), note & 0x7F, velocity & 0x7F),
        EventKind::NoteOff { channel, note } | EventKind::NoteOffId { channel, note, .. } => {
            (0x80 | (channel & 0x0F), note & 0x7F, 0)
        }
        EventKind::NoteOnId {
            channel,
            note,
            velocity,
            ..
        } => {
            let v = if !velocity.is_finite() || velocity <= 0.0 {
                0
            } else {
                ((velocity.clamp(0.0, 1.0) * 127.0).round() as u8).max(1)
            };
            (0x90 | (channel & 0x0F), note & 0x7F, v & 0x7F)
        }
        EventKind::ControlChange {
            channel,
            controller,
            value,
        } => (0xB0 | (channel & 0x0F), controller & 0x7F, value & 0x7F),
        EventKind::PitchBend { channel, value } => (
            0xE0 | (channel & 0x0F),
            (value & 0x7F) as u8,
            ((value >> 7) & 0x7F) as u8,
        ),
        EventKind::ChannelPressure { channel, pressure } => {
            (0xD0 | (channel & 0x0F), pressure & 0x7F, 0)
        }
        EventKind::PolyPressure {
            channel,
            note,
            pressure,
        } => (0xA0 | (channel & 0x0F), note & 0x7F, pressure & 0x7F),
        EventKind::AllNotesOff => (0xB0, 123, 0),
        EventKind::Panic => (0xB0, 120, 0),
        _ => return None,
    };
    Some(ManifoldAuv3MidiEvent {
        sample_offset,
        status,
        data1,
        data2,
        port_index,
    })
}

impl ManifoldAuv3 {
    pub fn new() -> Box<Self> {
        let parsed_package = if product::EXPORTED && !product::DEFAULT_PACKAGE.is_empty() {
            ProjectPackage::parse_with_registry(
                product::DEFAULT_PACKAGE,
                &manifold_plugin_host::default_node_registry(),
            )
            .ok()
        } else {
            None
        };
        let initial_bytes = parsed_package
            .as_ref()
            .map(|pkg| pkg.state().to_vec())
            .unwrap_or_else(|| DEFAULT_GRAPH.to_vec());
        let inst = Self::from_initial_bytes(initial_bytes);
        #[cfg(feature = "scripting")]
        if let Some(pkg) = parsed_package
            && let Ok(worker) = ProjectScriptWorker::start_with_registry(
                pkg.bundle.clone(),
                pkg.state().to_vec(),
                Arc::clone(inst.core.registry()),
            )
            && let Ok(mut script) = inst.core.script.lock()
        {
            *script = Some(InstalledScript {
                package: Some(Arc::new(pkg)),
                worker,
                parameter_baseline: Vec::new(),
                ready_generation: inst.core.next_generation.load(Ordering::Acquire),
                in_flight: None,
                last_completed: None,
                call_generation: None,
            });
        }
        inst
    }

    fn from_initial_bytes(initial_bytes: Vec<u8>) -> Box<Self> {
        let product = ProductMeta {
            name: product::NAME,
            id: product::CLAP_ID.to_str().unwrap_or("manifold.auv3"),
            exported: product::EXPORTED,
        };

        let (core, parsed, descriptors, _bank) = GraphHost::new(&initial_bytes, product, 2);
        let displays = host_parameter_displays(&parsed, &descriptors);
        let bound_slots: Vec<usize> = descriptors
            .iter()
            .filter_map(|(&slot, param)| param.map(|_| slot))
            .collect();
        let presets = extract_presets(&parsed);
        let (has_audio_input, has_midi_output) = inspect_graph_io(&initial_bytes);
        let editor_json = build_fallback_editor_json(product::NAME, &initial_bytes);
        let presentation = shared_build_presentation(&initial_bytes, &parsed, product::EXPORTED)
            .unwrap_or_else(|| serde_json::json!({}));

        Box::new(Self {
            core,
            bound_slots,
            displays,
            presets,
            param_queue: ArrayQueue::new(PARAM_QUEUE_CAP),
            pending_reset: AtomicBool::new(false),
            audio_poisoned: AtomicBool::new(false),
            sample_rate_bits: AtomicU64::new(48_000.0f64.to_bits()),
            has_audio_input,
            has_midi_output,
            editor_json,
            presentation,
        })
    }

    pub fn allocate(&mut self, sample_rate: f64, max_frames: usize) -> bool {
        if !sample_rate.is_finite() || sample_rate <= 0.0 || max_frames == 0 {
            return false;
        }
        let Ok(_control) = self.core.control.lock() else {
            return false;
        };
        self.deallocate_locked();
        let bytes = match self.core.state.lock() {
            Ok(s) => s.clone(),
            Err(_) => return false,
        };
        let values = match self.core.values.lock() {
            Ok(v) => Arc::clone(&v),
            Err(_) => return false,
        };
        let Some(mut runtime) = self.core.prepare_runtime(
            &bytes,
            sample_rate as f32,
            max_frames,
            values,
            Auv3IoShape::default(),
            |_| true,
        ) else {
            return false;
        };
        runtime.extra = Auv3IoShape::prepare(&runtime.prepared.processor, runtime.param_base.len());
        let _ = attach_capture_worker(&mut runtime, &bytes);
        let generation = self.core.next_generation.fetch_add(1, Ordering::AcqRel);
        runtime.generation = generation;
        // Apply current ValueBank values into the freshly prepared processor.
        let bank_values = runtime.values.read_all();
        for (&slot, &index_opt) in &runtime.slot_indices {
            if let Some(index) = index_opt
                && let Some(&norm) = bank_values.get(&slot)
            {
                runtime.param_base[index] = norm;
                let desc = runtime.prepared.processor.host_parameters()[index];
                if let Some(physical) = desc.from_normalized(norm) {
                    let _ = runtime.prepared.processor.set_parameter(
                        (desc.node as u32).into(),
                        desc.local_id,
                        physical,
                    );
                }
            }
        }
        let latency = runtime.prepared.processor.latency_samples();
        self.core.record_published_latency(latency);
        let ptr = Box::into_raw(runtime);
        let old = self.core.current.swap(ptr, Ordering::AcqRel);
        if !old.is_null() {
            unsafe { drop(Box::from_raw(old)) };
        }
        if let Ok(mut cfg) = self.core.configuration.lock() {
            *cfg = Some((sample_rate as f32, max_frames));
        }
        self.sample_rate_bits
            .store(sample_rate.to_bits(), Ordering::Release);
        self.core.active.store(true, Ordering::Release);
        true
    }

    fn deallocate_locked(&self) {
        self.core.active.store(false, Ordering::Release);
        self.pending_reset.store(false, Ordering::Release);
        self.audio_poisoned.store(false, Ordering::Release);
        for slot in [&self.core.current, &self.core.pending] {
            let old = slot.swap(null_mut(), Ordering::AcqRel);
            if !old.is_null() {
                unsafe { drop(Box::from_raw(old)) };
            }
        }
        self.core.retire_old();
    }

    pub fn deallocate(&self) {
        if let Ok(_control) = self.core.control.lock() {
            self.deallocate_locked();
        }
    }

    /// Signal the audio render thread to reset processing state before the next
    /// rendered block. Never dereferences `self.core.current` off the render
    /// thread so `!Sync` `CustomNode` instances maintain strict exclusive
    /// audio-thread ownership even if a host invokes `reset` concurrently.
    pub fn reset(&self) {
        self.pending_reset.store(true, Ordering::Release);
        self.audio_poisoned.store(false, Ordering::Release);
    }

    /// Real-time audio callback: zero locks, zero heap allocations.
    ///
    /// # Safety
    /// Any non-null audio/MIDI buffer pointers must be valid for `frames`
    /// samples (or `out_midi_capacity` events) for the duration of this call.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn render(
        &self,
        in_left: *const f32,
        in_right: *const f32,
        out_left: *mut f32,
        out_right: *mut f32,
        frames: usize,
        transport: Option<&ManifoldAuv3Transport>,
        midi_events: &[ManifoldAuv3MidiEvent],
        param_events: &[ManifoldAuv3ParamEvent],
        out_midi_events: *mut ManifoldAuv3MidiEvent,
        out_midi_capacity: usize,
    ) -> Option<usize> {
        unsafe {
            self.render_with_durations(
                in_left,
                in_right,
                out_left,
                out_right,
                frames,
                transport,
                midi_events,
                param_events,
                &[],
                out_midi_events,
                out_midi_capacity,
            )
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn render_with_durations(
        &self,
        in_left: *const f32,
        in_right: *const f32,
        out_left: *mut f32,
        out_right: *mut f32,
        frames: usize,
        transport: Option<&ManifoldAuv3Transport>,
        midi_events: &[ManifoldAuv3MidiEvent],
        param_events: &[ManifoldAuv3ParamEvent],
        durations: &[u32],
        out_midi_events: *mut ManifoldAuv3MidiEvent,
        out_midi_capacity: usize,
    ) -> Option<usize> {
        self.core.publish_pending(false, |_| {}, || {});
        let ptr = self.core.current.load(Ordering::Acquire);
        if ptr.is_null() || out_left.is_null() {
            return None;
        }
        let runtime = unsafe { &mut *ptr };
        if self.pending_reset.swap(false, Ordering::AcqRel) {
            runtime.prepared.processor.reset_processing();
            runtime.extra.ramps.clear();
            runtime.events.clear();
            runtime.automation.clear();
        }
        if frames == 0 {
            return Some(0);
        }
        if frames > runtime.max_frames {
            return None;
        }

        let _ = self.core.apply_live_control(runtime, |_| {});

        if let Some(t) = transport {
            runtime.prepared.processor.set_transport(TransportState {
                playing: t.playing,
                tempo_bpm: if t.tempo_bpm.is_finite() && t.tempo_bpm > 0.0 {
                    t.tempo_bpm
                } else {
                    120.0
                },
                ppq_position: if t.ppq_position.is_finite() {
                    t.ppq_position
                } else {
                    0.0
                },
                bar_start_ppq: if t.bar_start_ppq.is_finite() {
                    t.bar_start_ppq
                } else {
                    0.0
                },
                time_sig_num: if t.time_sig_num > 0 {
                    t.time_sig_num
                } else {
                    4
                },
                time_sig_den: if t.time_sig_den > 0 {
                    t.time_sig_den
                } else {
                    4
                },
                valid: t.valid,
            });
        } else {
            runtime
                .prepared
                .processor
                .set_transport(TransportState::inactive());
        }

        runtime.events.clear();
        runtime.automation.clear();
        runtime.automation_has_value = false;

        // 1. Drain lock-free UI/host parameter queue at sample offset 0.
        while let Some(item) = self.param_queue.pop() {
            if let Some(index) = runtime.slot_indices.get(&item.slot).copied().flatten() {
                runtime.extra.ramps.cancel(index);
                runtime.param_base[index] = item.normalized;
                let desc = runtime.prepared.processor.host_parameters()[index];
                if let Some(physical) = desc.from_normalized(item.normalized) {
                    let _ = runtime.prepared.processor.set_parameter(
                        (desc.node as u32).into(),
                        desc.local_id,
                        physical,
                    );
                }
                runtime.automation_has_value = true;
            }
        }

        // 2. Sample-accurate AUv3 parameter events.
        if param_events.len() > runtime.automation.capacity() {
            return None;
        }
        let ramped = runtime.extra.ramps.active() || durations.iter().any(|&d| d > 0);
        if ramped {
            runtime.extra.ramps.schedule(
                frames,
                param_events,
                durations,
                &runtime.slot_indices,
                runtime.prepared.processor.host_parameters(),
                &mut runtime.param_base,
            )?;
            runtime.automation_has_value |= !runtime.extra.ramps.spans.is_empty();
        } else {
            for ev in param_events {
                let slot = ev.address as usize;
                let Some(index) = runtime.slot_indices.get(&slot).copied().flatten() else {
                    continue;
                };
                let desc = runtime.prepared.processor.host_parameters()[index];
                let Some(norm) = to_normalized(Some(desc), ev.value) else {
                    continue;
                };
                runtime.param_base[index] = norm;
                runtime.automation.push(TimedAutomation {
                    offset: (ev.sample_offset as usize).min(frames.saturating_sub(1)),
                    id: u64::from(HOST_SLOT_BASE) + slot as u64,
                    normalized: norm,
                });
                runtime.automation_has_value = true;
            }
            stable_offset_sort(&mut runtime.automation, |a| a.offset);
        }
        // 3. Sample-accurate MIDI events + lock-free GUI keyboard & scripted events.
        if !runtime.midi_nodes.is_empty() {
            for &ev in midi_events {
                if runtime.events.len() >= runtime.events.capacity() {
                    break;
                }
                if let Some(timed) = parse_midi_bytes(ev, &runtime.midi_nodes, frames) {
                    runtime.events.push(timed);
                }
            }
            self.core.drain_gui_midi(runtime);
            stable_offset_sort(&mut runtime.events, |e| e.offset);
        }
        let scripted_event =
            self.core
                .live_events
                .merge(&runtime.prepared.processor, &mut runtime.events, frames);

        let main_in = [
            in_left,
            if in_right.is_null() {
                in_left
            } else {
                in_right
            },
        ];
        let rendered = if let Some(io_buffers) = runtime.io_buffers.as_mut() {
            let view = Auv3IoView {
                shape: &runtime.extra,
                in_ch: main_in,
                out_ch: [out_left, out_right],
            };
            unsafe {
                if ramped {
                    io_buffers.render_ramped_buffers(
                        &mut runtime.prepared.processor,
                        &view,
                        &view,
                        frames,
                        &runtime.events,
                        &runtime.extra.ramps.spans,
                    )
                } else {
                    io_buffers.render_buffers(
                        &mut runtime.prepared.processor,
                        &view,
                        &view,
                        frames,
                        &runtime.events,
                        &runtime.automation,
                    )
                }
            }
        } else {
            let raw = RawHostBlock {
                frames,
                main: main_in,
                sidechain: [null(); 2],
                output: [out_left, out_right],
                events: &runtime.events,
                automation: &runtime.automation,
            };
            unsafe {
                if ramped {
                    runtime.buffers.render_ramped(
                        &mut runtime.prepared.processor,
                        raw,
                        &runtime.extra.ramps.spans,
                    )
                } else {
                    runtime.buffers.render(&mut runtime.prepared.processor, raw)
                }
            }
        };
        if let Some(command) = scripted_event {
            self.core.live_events.complete(command, rendered.is_ok());
        }
        if rendered.is_err() {
            return None;
        }

        let mut midi_written = 0usize;
        if !out_midi_events.is_null() && out_midi_capacity > 0 && !runtime.midi_out_nodes.is_empty()
        {
            for ev in runtime.prepared.processor.midi_output_events() {
                if midi_written >= out_midi_capacity {
                    break;
                }
                let port_idx = runtime
                    .midi_out_nodes
                    .iter()
                    .position(|&id| id == ev.node)
                    .unwrap_or(0) as u8;
                if let Some(encoded) = encode_midi_out(ev, port_idx) {
                    unsafe { *out_midi_events.add(midi_written) = encoded };
                    midi_written += 1;
                }
            }
        }

        self.core.service_audio_telemetry(runtime, frames);
        if runtime.automation_has_value {
            self.core.publish_snapshot(runtime);
        }
        Some(midi_written)
    }

    pub fn param_get(&self, address: u64) -> f32 {
        let slot = address as usize;
        let norm = self
            .core
            .values
            .lock()
            .ok()
            .map(|bank| bank.read_slot(slot))
            .unwrap_or(0.0);
        let desc = self.displays.get(&slot).and_then(|d| d.parameter);
        to_physical(desc, norm)
    }

    pub fn param_set(&self, address: u64, value: f32) -> bool {
        let slot = address as usize;
        let desc = self.displays.get(&slot).and_then(|d| d.parameter);
        let Some(norm) = to_normalized(desc, value) else {
            return false;
        };
        if let Ok(bank) = self.core.values.lock() {
            bank.write_slot(slot, norm);
        }
        let _ = self.param_queue.push(PendingParam {
            slot,
            normalized: norm,
        });
        true
    }

    pub fn select_preset(&self, index: usize) -> bool {
        let Some(preset) = self.presets.get(index) else {
            return false;
        };
        if let Ok(bank) = self.core.values.lock() {
            for &(slot, norm) in &preset.values {
                bank.write_slot(slot, norm);
                let _ = self.param_queue.push(PendingParam {
                    slot,
                    normalized: norm,
                });
            }
        }
        true
    }

    pub fn state_save(&self) -> Option<Vec<u8>> {
        self.core.current_state_bytes()
    }

    pub fn state_restore(&self, bytes: &[u8]) -> bool {
        let Ok(_control) = self.core.control.lock() else {
            return false;
        };
        self.core.retire_old();
        let Ok(project) = self.core.parse_project(bytes) else {
            return false;
        };
        let slots = host_slots(&project, HostSurface::for_product(product::EXPORTED));
        let normalized = normalized_host_values(&slots);
        let values = match self.core.values.lock() {
            Ok(bank) => {
                for (&slot, &norm) in &normalized {
                    if bank.contains(slot) {
                        bank.write_slot(slot, norm);
                        let _ = self.param_queue.push(PendingParam {
                            slot,
                            normalized: norm,
                        });
                    }
                }
                Arc::clone(&bank)
            }
            Err(_) => return false,
        };
        let restored = Arc::new(bytes.to_vec());
        if let Ok(mut state) = self.core.state.lock() {
            *state = Arc::clone(&restored);
        }
        if let Ok(mut publication) = self.core.publication.lock() {
            publication.committed.bytes = Arc::clone(&restored);
        }
        let cfg = self.core.configuration.lock().ok().and_then(|c| *c);
        if self.core.active.load(Ordering::Acquire)
            && let Some((sample_rate, max_frames)) = cfg
            && let Some(mut runtime) = self.core.prepare_runtime(
                &restored,
                sample_rate,
                max_frames,
                values,
                Auv3IoShape::default(),
                |_| true,
            )
        {
            runtime.extra =
                Auv3IoShape::prepare(&runtime.prepared.processor, runtime.param_base.len());
            let _ = attach_capture_worker(&mut runtime, &restored);
            let generation = self.core.next_generation.fetch_add(1, Ordering::AcqRel);
            runtime.generation = generation;
            let bank_values = runtime.values.read_all();
            for (&slot, &index_opt) in &runtime.slot_indices {
                if let Some(index) = index_opt
                    && let Some(&norm) = bank_values.get(&slot)
                {
                    runtime.param_base[index] = norm;
                    let desc = runtime.prepared.processor.host_parameters()[index];
                    if let Some(physical) = desc.from_normalized(norm) {
                        let _ = runtime.prepared.processor.set_parameter(
                            (desc.node as u32).into(),
                            desc.local_id,
                            physical,
                        );
                    }
                }
            }
            let old_pending = self
                .core
                .pending
                .swap(Box::into_raw(runtime), Ordering::AcqRel);
            if !old_pending.is_null() {
                unsafe { drop(Box::from_raw(old_pending)) };
            }
        }
        true
    }

    pub fn presentation_document(&self) -> Option<serde_json::Value> {
        let mut document = self.presentation.clone();
        let values = self.core.values.lock().ok()?.read_all();
        if let Some(controls) = document["controls"].as_array_mut() {
            for control in controls {
                let Some(id) = control["id"].as_u64().and_then(|v| u32::try_from(v).ok()) else {
                    continue;
                };
                if let Some(slot) = id.checked_sub(HOST_SLOT_BASE)
                    && let Some(&norm) = values.get(&(slot as usize))
                {
                    control["normalized"] = serde_json::Value::from(norm);
                }
            }
        }
        document["analysis"] = self.core.analysis_json();
        Some(document)
    }

    pub fn latency_seconds(&self) -> f64 {
        let samples = self.core.published_latency_samples() as f64;
        let rate = f64::from_bits(self.sample_rate_bits.load(Ordering::Acquire)).max(1.0);
        samples / rate
    }
}

pub struct ManifoldAuv3View {
    #[cfg(feature = "native-gui")]
    gui: ManifoldGui,
    #[cfg(feature = "native-gui")]
    inbox: EditorInbox,
    #[cfg(feature = "native-gui")]
    sent_device: bool,
}

// =========================================================================
// C ABI Exports
// =========================================================================

/// Zero-allocation panic containment for C ABI entrypoints.
#[inline]
fn ffi_guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(fallback)
}

/// Zero-allocation panic containment for void C ABI entrypoints.
#[inline]
fn ffi_guard_void(f: impl FnOnce()) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_product_name() -> *const c_char {
    ffi_guard(product::NAME_C.as_ptr(), || product::NAME_C.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_product_vendor() -> *const c_char {
    ffi_guard(product::VENDOR_C.as_ptr(), || product::VENDOR_C.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_product_id() -> *const c_char {
    ffi_guard(product::CLAP_ID.as_ptr(), || product::CLAP_ID.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_product_is_instrument() -> bool {
    ffi_guard(product::INSTRUMENT, || product::INSTRUMENT)
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_new() -> *mut ManifoldAuv3 {
    ffi_guard(null_mut(), || Box::into_raw(ManifoldAuv3::new()))
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_free(inst: *mut ManifoldAuv3) {
    ffi_guard_void(|| {
        if !inst.is_null() {
            let boxed = unsafe { Box::from_raw(inst) };
            boxed.deallocate();
        }
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_allocate(
    inst: *mut ManifoldAuv3,
    sample_rate: f64,
    max_frames: u32,
) -> bool {
    ffi_guard(false, || {
        if inst.is_null() {
            return false;
        }
        unsafe { &mut *inst }.allocate(sample_rate, max_frames as usize)
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_deallocate(inst: *mut ManifoldAuv3) {
    ffi_guard_void(|| {
        if !inst.is_null() {
            unsafe { &mut *inst }.deallocate();
        }
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref)] // FFI entry point checked for null
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_reset(inst: *mut ManifoldAuv3) {
    ffi_guard_void(|| {
        if !inst.is_null() {
            unsafe { &*inst }.reset();
        }
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref, clippy::too_many_arguments)] // C ABI audio callback
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_render(
    inst: *mut ManifoldAuv3,
    in_left: *const f32,
    in_right: *const f32,
    out_left: *mut f32,
    out_right: *mut f32,
    frames: u32,
    transport: *const ManifoldAuv3Transport,
    midi_events: *const ManifoldAuv3MidiEvent,
    midi_event_count: usize,
    param_events: *const ManifoldAuv3ParamEvent,
    param_event_count: usize,
    out_midi_events: *mut ManifoldAuv3MidiEvent,
    out_midi_capacity: usize,
    out_midi_written: *mut usize,
) -> bool {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        manifold_auv3_render_v2(
            inst,
            in_left,
            in_right,
            out_left,
            out_right,
            frames,
            transport,
            midi_events,
            midi_event_count,
            param_events,
            param_event_count,
            null(),
            out_midi_events,
            out_midi_capacity,
            out_midi_written,
        )
    })) {
        Ok(rendered) => rendered,
        Err(_) => {
            zero_audio_output(out_left, frames);
            zero_audio_output(out_right, frames);
            false
        }
    }
}

/// Zero an audio-thread output buffer after a caught panic. Allocation-free and lock-free.
fn zero_audio_output(ptr: *mut f32, frames: u32) {
    if !ptr.is_null() && frames > 0 {
        unsafe { std::ptr::write_bytes(ptr, 0, frames as usize) };
    }
}

/// The optional parallel duration array keeps the original event layout and
/// entry point ABI intact. Each element is zero for a point, positive for a ramp.
#[allow(clippy::not_unsafe_ptr_arg_deref, clippy::too_many_arguments)] // C ABI audio callback
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_render_v2(
    inst: *mut ManifoldAuv3,
    in_left: *const f32,
    in_right: *const f32,
    out_left: *mut f32,
    out_right: *mut f32,
    frames: u32,
    transport: *const ManifoldAuv3Transport,
    midi_events: *const ManifoldAuv3MidiEvent,
    midi_event_count: usize,
    param_events: *const ManifoldAuv3ParamEvent,
    param_event_count: usize,
    ramp_frames: *const u32,
    out_midi_events: *mut ManifoldAuv3MidiEvent,
    out_midi_capacity: usize,
    out_midi_written: *mut usize,
) -> bool {
    if !inst.is_null() && unsafe { &*inst }.audio_poisoned.load(Ordering::Acquire) {
        zero_audio_output(out_left, frames);
        zero_audio_output(out_right, frames);
        return false;
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if inst.is_null() {
            return false;
        }
        let inst = unsafe { &*inst };
        let transport_ref = if transport.is_null() {
            None
        } else {
            Some(unsafe { &*transport })
        };
        let midi_slice = if midi_events.is_null() || midi_event_count == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(midi_events, midi_event_count) }
        };
        let param_slice = if param_events.is_null() || param_event_count == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(param_events, param_event_count) }
        };
        let durations = if ramp_frames.is_null() || param_slice.is_empty() {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(ramp_frames, param_slice.len()) }
        };
        let Some(written) = (unsafe {
            inst.render_with_durations(
                in_left,
                in_right,
                out_left,
                out_right,
                frames as usize,
                transport_ref,
                midi_slice,
                param_slice,
                durations,
                out_midi_events,
                out_midi_capacity,
            )
        }) else {
            return false;
        };
        if !out_midi_written.is_null() {
            unsafe { *out_midi_written = written };
        }
        true
    })) {
        Ok(rendered) => rendered,
        Err(_) => {
            if !inst.is_null() {
                unsafe { &*inst }
                    .audio_poisoned
                    .store(true, Ordering::Release);
            }
            zero_audio_output(out_left, frames);
            zero_audio_output(out_right, frames);
            false
        }
    }
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_param_count(inst: *const ManifoldAuv3) -> u32 {
    ffi_guard(0, || {
        if inst.is_null() {
            return 0;
        }
        unsafe { &*inst }.bound_slots.len() as u32
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_param_info(
    inst: *const ManifoldAuv3,
    index: u32,
    out_info: *mut ManifoldAuv3ParamInfo,
) -> bool {
    ffi_guard(false, || {
        if inst.is_null() || out_info.is_null() {
            return false;
        }
        let inst = unsafe { &*inst };
        let Some(&slot) = inst.bound_slots.get(index as usize) else {
            return false;
        };
        let Some(display) = inst.displays.get(&slot) else {
            return false;
        };
        let (min_value, max_value, discrete) = match display.parameter {
            Some(p) => (p.min, p.max, p.discrete),
            None => (0.0, 1.0, false),
        };
        let info = unsafe { &mut *out_info };
        info.address = slot as u64;
        info.min_value = min_value;
        info.max_value = max_value;
        info.default_value = display.default_value.clamp(min_value, max_value);
        info.discrete = discrete;
        copy_cstr(&mut info.name, &display.name);
        copy_cstr(&mut info.module, &display.module);
        copy_cstr(&mut info.unit, &display.unit);
        true
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_param_get(inst: *const ManifoldAuv3, address: u64) -> f32 {
    ffi_guard(0.0, || {
        if inst.is_null() {
            return 0.0;
        }
        unsafe { &*inst }.param_get(address)
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_param_set(
    inst: *mut ManifoldAuv3,
    address: u64,
    value: f32,
) -> bool {
    ffi_guard(false, || {
        if inst.is_null() {
            return false;
        }
        unsafe { &*inst }.param_set(address, value)
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_param_format(
    inst: *const ManifoldAuv3,
    address: u64,
    value: f32,
    out_buf: *mut c_char,
    out_cap: usize,
) -> usize {
    ffi_guard(0, || {
        if inst.is_null() {
            return 0;
        }
        let inst = unsafe { &*inst };
        let slot = address as usize;
        let Some(display) = inst.displays.get(&slot) else {
            return 0;
        };
        let formatted = display.text_from_physical(f64::from(value));
        copy_str_to_buf(&formatted, out_buf, out_cap)
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_preset_count(inst: *const ManifoldAuv3) -> u32 {
    ffi_guard(0, || {
        if inst.is_null() {
            return 0;
        }
        unsafe { &*inst }.presets.len() as u32
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_preset_name(
    inst: *const ManifoldAuv3,
    index: u32,
    out_buf: *mut c_char,
    out_cap: usize,
) -> usize {
    ffi_guard(0, || {
        if inst.is_null() {
            return 0;
        }
        let inst = unsafe { &*inst };
        let Some(preset) = inst.presets.get(index as usize) else {
            return 0;
        };
        copy_str_to_buf(&preset.name, out_buf, out_cap)
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_preset_select(inst: *mut ManifoldAuv3, index: u32) -> bool {
    ffi_guard(false, || {
        if inst.is_null() {
            return false;
        }
        unsafe { &*inst }.select_preset(index as usize)
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_state_save(
    inst: *const ManifoldAuv3,
    out_len: *mut usize,
) -> *mut u8 {
    ffi_guard(null_mut(), || {
        if inst.is_null() || out_len.is_null() {
            return null_mut();
        }
        let Some(bytes) = unsafe { &*inst }.state_save() else {
            return null_mut();
        };
        let mut boxed = bytes.into_boxed_slice();
        let len = boxed.len();
        let ptr = boxed.as_mut_ptr();
        std::mem::forget(boxed);
        unsafe { *out_len = len };
        ptr
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_state_restore(
    inst: *mut ManifoldAuv3,
    data: *const u8,
    len: usize,
) -> bool {
    ffi_guard(false, || {
        if inst.is_null() || data.is_null() || len == 0 {
            return false;
        }
        let slice = unsafe { std::slice::from_raw_parts(data, len) };
        unsafe { &*inst }.state_restore(slice)
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_bytes_free(ptr: *mut u8, len: usize) {
    ffi_guard_void(|| {
        if !ptr.is_null() && len > 0 {
            unsafe {
                let slice = std::ptr::slice_from_raw_parts_mut(ptr, len);
                drop(Box::from_raw(slice));
            }
        }
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_latency_seconds(inst: *const ManifoldAuv3) -> f64 {
    ffi_guard(0.0, || {
        if inst.is_null() {
            return 0.0;
        }
        unsafe { &*inst }.latency_seconds()
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_tail_seconds(_inst: *const ManifoldAuv3) -> f64 {
    // Allow generous tail clearance for ambient reverbs/delays.
    ffi_guard(4.0, || 4.0)
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_has_audio_input(inst: *const ManifoldAuv3) -> bool {
    ffi_guard(false, || {
        if inst.is_null() {
            return false;
        }
        unsafe { &*inst }.has_audio_input
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_has_midi_output(inst: *const ManifoldAuv3) -> bool {
    ffi_guard(false, || {
        if inst.is_null() {
            return false;
        }
        unsafe { &*inst }.has_midi_output
    })
}

// =========================================================================
// Zero-WebView Native egui View Bridge
// =========================================================================

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_view_new(
    inst: *mut ManifoldAuv3,
    width: u32,
    height: u32,
    scale: f32,
) -> *mut ManifoldAuv3View {
    ffi_guard(null_mut(), || {
        #[cfg(feature = "native-gui")]
        {
            if inst.is_null() {
                return null_mut();
            }
            let mut view = Box::new(ManifoldAuv3View {
                gui: ManifoldGui::new(width as usize, height as usize, scale),
                inbox: EditorInbox::new(),
                sent_device: false,
            });
            manifold_auv3_view_sync_state(&mut *view, inst);
            Box::into_raw(view)
        }
        #[cfg(not(feature = "native-gui"))]
        {
            let _ = (inst, width, height, scale);
            null_mut()
        }
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_view_free(view: *mut ManifoldAuv3View) {
    ffi_guard_void(|| {
        if !view.is_null() {
            unsafe { drop(Box::from_raw(view)) };
        }
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_view_sync_state(
    view: *mut ManifoldAuv3View,
    inst: *const ManifoldAuv3,
) {
    ffi_guard_void(|| {
        #[cfg(feature = "native-gui")]
        {
            if view.is_null() || inst.is_null() {
                return;
            }
            let view = unsafe { &mut *view };
            let inst = unsafe { &*inst };
            let Some(mut doc) = inst.presentation_document() else {
                return;
            };
            if !view.sent_device
                && !inst.editor_json.is_empty()
                && let Ok(device) = serde_json::from_slice::<serde_json::Value>(&inst.editor_json)
            {
                doc["device"] = device;
                view.sent_device = true;
            }
            let line = serde_json::json!({ "kind": "state", "document": doc }).to_string();
            let _ = view.gui.receive_line(&line);
        }
        #[cfg(not(feature = "native-gui"))]
        {
            let _ = (view, inst);
        }
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_view_resize(
    view: *mut ManifoldAuv3View,
    width: u32,
    height: u32,
    scale: f32,
) {
    ffi_guard_void(|| {
        #[cfg(feature = "native-gui")]
        if !view.is_null() {
            unsafe { &mut *view }
                .gui
                .resize(width as usize, height as usize, scale);
        }
        #[cfg(not(feature = "native-gui"))]
        let _ = (view, width, height, scale);
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_view_pointer_move(view: *mut ManifoldAuv3View, x: f32, y: f32) {
    ffi_guard_void(|| {
        #[cfg(feature = "native-gui")]
        if !view.is_null() {
            unsafe { &mut *view }.gui.pointer_move(x, y);
        }
        #[cfg(not(feature = "native-gui"))]
        let _ = (view, x, y);
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_view_pointer_gone(view: *mut ManifoldAuv3View) {
    ffi_guard_void(|| {
        #[cfg(feature = "native-gui")]
        if !view.is_null() {
            unsafe { &mut *view }.gui.pointer_gone();
        }
        #[cfg(not(feature = "native-gui"))]
        let _ = view;
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_view_pointer_button(
    view: *mut ManifoldAuv3View,
    x: f32,
    y: f32,
    button: i32,
    pressed: bool,
    modifiers: u32,
) {
    ffi_guard_void(|| {
        #[cfg(feature = "native-gui")]
        if !view.is_null() {
            unsafe { &mut *view }
                .gui
                .pointer_button(x, y, button, pressed, modifiers);
        }
        #[cfg(not(feature = "native-gui"))]
        let _ = (view, x, y, button, pressed, modifiers);
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_view_scroll(
    view: *mut ManifoldAuv3View,
    dx: f32,
    dy: f32,
    modifiers: u32,
) {
    ffi_guard_void(|| {
        #[cfg(feature = "native-gui")]
        if !view.is_null() {
            unsafe { &mut *view }.gui.scroll(dx, dy, modifiers);
        }
        #[cfg(not(feature = "native-gui"))]
        let _ = (view, dx, dy, modifiers);
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_view_preferred_size(
    view: *const ManifoldAuv3View,
    out_w: *mut u32,
    out_h: *mut u32,
) -> bool {
    ffi_guard(false, || {
        #[cfg(feature = "native-gui")]
        {
            if view.is_null() || out_w.is_null() || out_h.is_null() {
                return false;
            }
            let Some((w, h)) = unsafe { &*view }.gui.view().preferred_size() else {
                return false;
            };
            unsafe {
                *out_w = w;
                *out_h = h;
            }
            true
        }
        #[cfg(not(feature = "native-gui"))]
        {
            let _ = (view, out_w, out_h);
            false
        }
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_view_render(
    view: *mut ManifoldAuv3View,
    time_secs: f64,
    force: bool,
    out_rgba: *mut u8,
    out_len: usize,
) -> bool {
    ffi_guard(false, || {
        #[cfg(feature = "native-gui")]
        {
            if view.is_null() || out_rgba.is_null() {
                return false;
            }
            let slice = unsafe { std::slice::from_raw_parts_mut(out_rgba, out_len) };
            unsafe { &mut *view }
                .gui
                .render_into(time_secs, force, slice)
        }
        #[cfg(not(feature = "native-gui"))]
        {
            let _ = (view, time_secs, force, out_rgba, out_len);
            false
        }
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_view_pop_gesture(
    view: *mut ManifoldAuv3View,
    inst: *const ManifoldAuv3,
    out_gesture: *mut ManifoldAuv3GuiGesture,
) -> bool {
    ffi_guard(false, || {
        #[cfg(feature = "native-gui")]
        {
            if view.is_null() || inst.is_null() || out_gesture.is_null() {
                return false;
            }
            let view = unsafe { &mut *view };
            let inst = unsafe { &*inst };
            while let Some(line) = view.gui.pop_outbound() {
                match view.inbox.decode(&line) {
                    Some(EditorRequest::Gesture { kind, id, value }) => {
                        let slot = id.saturating_sub(HOST_SLOT_BASE) as usize;
                        let desc = inst.displays.get(&slot).and_then(|d| d.parameter);
                        let physical = to_physical(desc, value as f32);
                        let kind_code = match kind {
                            GestureKind::Begin => 1,
                            GestureKind::Value => 2,
                            GestureKind::End => 3,
                        };
                        unsafe {
                            *out_gesture = ManifoldAuv3GuiGesture {
                                kind: kind_code,
                                address: slot as u64,
                                value: physical,
                            };
                        }
                        return true;
                    }
                    Some(EditorRequest::MidiNote { on, note, velocity }) => {
                        let ev = if on {
                            GuiMidiEvent::NoteOn { note, velocity }
                        } else {
                            GuiMidiEvent::NoteOff { note }
                        };
                        inst.core.push_gui_midi(ev);
                    }
                    Some(EditorRequest::MidiPanic) => {
                        inst.core.push_gui_midi(GuiMidiEvent::Panic);
                    }
                    _ => {}
                }
            }
            false
        }
        #[cfg(not(feature = "native-gui"))]
        {
            let _ = (view, inst, out_gesture);
            false
        }
    })
}

pub type ManifoldAuv3GestureCallback =
    Option<unsafe extern "C" fn(*mut std::ffi::c_void, *const ManifoldAuv3GuiGesture)>;

#[cfg(all(
    target_os = "macos",
    any(feature = "native-gui", feature = "webview-editor")
))]
mod macos_host {
    use super::*;
    use std::ffi::c_void;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    use manifold_plugin_host::editor::{
        EditorBackend, EditorBundle, EditorPreference, EditorSession, SHOW_COMMAND,
        loaded_module_path, native_editor_bundle, preferred_size,
    };

    struct Shared {
        inst: usize,
        editor: Mutex<Option<EditorSession>>,
        inbox: Mutex<EditorInbox>,
        sent_device: AtomicBool,
        on_gesture: ManifoldAuv3GestureCallback,
        on_gesture_ctx: usize,
    }

    pub struct ManifoldAuv3MacosHost {
        shared: Arc<Shared>,
    }

    fn discover_auv3_bundle() -> Option<EditorBundle> {
        let module = loaded_module_path()?;
        // `.appex/Contents/MacOS/<Name>AU` -> `.appex/Contents/Resources/assets`
        let contents = module.parent()?.parent()?;
        native_editor_bundle(module.clone(), contents.join("Resources").join("assets"))
    }

    fn send_state(
        shared: &Shared,
        editor: &mut EditorSession,
        inst: &ManifoldAuv3,
        force_device: bool,
    ) {
        if let Some(mut doc) = inst.presentation_document() {
            if (force_device || !shared.sent_device.load(Ordering::Acquire))
                && !inst.editor_json.is_empty()
                && let Ok(device) = serde_json::from_slice::<serde_json::Value>(&inst.editor_json)
            {
                doc["device"] = device;
                shared.sent_device.store(true, Ordering::Release);
            }
            let line = serde_json::json!({ "kind": "state", "document": doc }).to_string();
            let _ = editor.send(&line);
        }
    }

    fn tick(shared: &Shared) {
        let inst_ptr = shared.inst as *const ManifoldAuv3;
        if inst_ptr.is_null() {
            return;
        }
        let inst = unsafe { &*inst_ptr };
        let outbound = {
            let Ok(mut guard) = shared.editor.lock() else {
                return;
            };
            let Some(editor) = guard.as_mut() else {
                return;
            };
            send_state(shared, editor, inst, false);
            editor.poll()
        };
        let Ok(mut inbox) = shared.inbox.lock() else {
            return;
        };
        let mut needs_resend = false;
        for line in outbound {
            match inbox.decode(&line) {
                Some(EditorRequest::Ready) => {
                    needs_resend = true;
                }
                Some(EditorRequest::Gesture { kind, id, value }) => {
                    let slot = id.saturating_sub(HOST_SLOT_BASE) as usize;
                    let desc = inst.displays.get(&slot).and_then(|d| d.parameter);
                    let physical = to_physical(desc, value as f32);
                    let kind_code = match kind {
                        GestureKind::Begin => 1,
                        GestureKind::Value => 2,
                        GestureKind::End => 3,
                    };
                    let gesture = ManifoldAuv3GuiGesture {
                        kind: kind_code,
                        address: slot as u64,
                        value: physical,
                    };
                    if let Some(cb) = shared.on_gesture {
                        unsafe { cb(shared.on_gesture_ctx as *mut c_void, &gesture) };
                    }
                }
                Some(EditorRequest::MidiNote { on, note, velocity }) => {
                    let ev = if on {
                        GuiMidiEvent::NoteOn { note, velocity }
                    } else {
                        GuiMidiEvent::NoteOff { note }
                    };
                    inst.core.push_gui_midi(ev);
                }
                Some(EditorRequest::MidiPanic) => {
                    inst.core.push_gui_midi(GuiMidiEvent::Panic);
                }
                _ => {}
            }
        }
        if needs_resend
            && let Ok(mut guard) = shared.editor.lock()
            && let Some(editor) = guard.as_mut()
        {
            send_state(shared, editor, inst, true);
            let _ = editor.send(SHOW_COMMAND);
        }
    }

    pub fn attach(
        inst: *mut ManifoldAuv3,
        parent_nsview: *mut c_void,
        out_w: *mut u32,
        out_h: *mut u32,
        on_gesture: ManifoldAuv3GestureCallback,
        on_gesture_ctx: *mut c_void,
    ) -> *mut ManifoldAuv3MacosHost {
        if inst.is_null() || parent_nsview.is_null() {
            return null_mut();
        }
        let inst_ref = unsafe { &*inst };
        let pref = EditorPreference::parse(product::EDITOR_BACKEND);
        let backend = EditorBackend::select(&inst_ref.editor_json, false, pref);
        let (w, h) = preferred_size(&inst_ref.editor_json, backend == EditorBackend::Native);
        if !out_w.is_null() {
            unsafe { *out_w = w };
        }
        if !out_h.is_null() {
            unsafe { *out_h = h };
        }
        let bundle = (backend == EditorBackend::WebView)
            .then(discover_auv3_bundle)
            .flatten();
        let shared = Arc::new(Shared {
            inst: inst as usize,
            editor: Mutex::new(None),
            inbox: Mutex::new(EditorInbox::new()),
            sent_device: AtomicBool::new(false),
            on_gesture,
            on_gesture_ctx: on_gesture_ctx as usize,
        });
        let tick_shared = Arc::clone(&shared);
        let ctx = manifold_plugin_host::editor::EditorOpenContext {
            surface: "auv3",
            device_name: "Manifold AUv3".to_owned(),
            assets_hint: bundle.as_ref().map(|b| b.assets.clone()),
            module_path: loaded_module_path(),
            probed_paths: Vec::new(),
        };
        let Some(mut editor) = (unsafe {
            EditorSession::open_embedded_with_context(
                backend,
                bundle.as_ref(),
                parent_nsview as usize,
                (w, h),
                false,
                ctx,
                move || tick(&tick_shared),
            )
        }) else {
            return null_mut();
        };
        let _ = editor.send(SHOW_COMMAND);
        if let Ok(mut guard) = shared.editor.lock() {
            *guard = Some(editor);
        }
        tick(&shared);
        Box::into_raw(Box::new(ManifoldAuv3MacosHost { shared }))
    }

    pub fn resize(host: *mut ManifoldAuv3MacosHost, width: u32, height: u32) {
        if host.is_null() || width == 0 || height == 0 {
            return;
        }
        let host_ref = unsafe { &*host };
        if let Ok(mut guard) = host_ref.shared.editor.lock()
            && let Some(editor) = guard.as_mut()
        {
            let line = serde_json::json!({
                "kind": "resize",
                "width": width,
                "height": height,
            })
            .to_string();
            let _ = editor.send(&line);
        }
    }

    pub fn detach(host: *mut ManifoldAuv3MacosHost) {
        if host.is_null() {
            return;
        }
        let host = unsafe { Box::from_raw(host) };
        if let Ok(mut guard) = host.shared.editor.lock()
            && let Some(editor) = guard.take()
        {
            editor.stop();
        }
    }
}

#[cfg(all(
    target_os = "macos",
    any(feature = "native-gui", feature = "webview-editor")
))]
pub use macos_host::ManifoldAuv3MacosHost;

#[cfg(not(all(
    target_os = "macos",
    any(feature = "native-gui", feature = "webview-editor")
)))]
pub struct ManifoldAuv3MacosHost {
    _private: (),
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_macos_view_attach(
    inst: *mut ManifoldAuv3,
    parent_nsview: *mut std::ffi::c_void,
    out_w: *mut u32,
    out_h: *mut u32,
    on_gesture: ManifoldAuv3GestureCallback,
    on_gesture_ctx: *mut std::ffi::c_void,
) -> *mut ManifoldAuv3MacosHost {
    ffi_guard(null_mut(), || {
        #[cfg(all(
            target_os = "macos",
            any(feature = "native-gui", feature = "webview-editor")
        ))]
        {
            macos_host::attach(
                inst,
                parent_nsview,
                out_w,
                out_h,
                on_gesture,
                on_gesture_ctx,
            )
        }
        #[cfg(not(all(
            target_os = "macos",
            any(feature = "native-gui", feature = "webview-editor")
        )))]
        {
            let _ = (
                inst,
                parent_nsview,
                out_w,
                out_h,
                on_gesture,
                on_gesture_ctx,
            );
            null_mut()
        }
    })
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_macos_view_resize(
    host: *mut ManifoldAuv3MacosHost,
    width: u32,
    height: u32,
) {
    ffi_guard_void(|| {
        #[cfg(all(
            target_os = "macos",
            any(feature = "native-gui", feature = "webview-editor")
        ))]
        {
            macos_host::resize(host, width, height);
        }
        #[cfg(not(all(
            target_os = "macos",
            any(feature = "native-gui", feature = "webview-editor")
        )))]
        {
            let _ = (host, width, height);
        }
    });
}

#[allow(clippy::not_unsafe_ptr_arg_deref)]
#[unsafe(no_mangle)]
pub extern "C" fn manifold_auv3_macos_view_detach(host: *mut ManifoldAuv3MacosHost) {
    ffi_guard_void(|| {
        #[cfg(all(
            target_os = "macos",
            any(feature = "native-gui", feature = "webview-editor")
        ))]
        {
            macos_host::detach(host);
        }
        #[cfg(not(all(
            target_os = "macos",
            any(feature = "native-gui", feature = "webview-editor")
        )))]
        {
            let _ = host;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_guard_catches_simulated_panic_and_returns_fallback() {
        let result = ffi_guard(99_u32, || -> u32 { panic!("simulated FFI panic") });
        assert_eq!(result, 99);
    }

    #[test]
    fn ffi_guard_void_catches_simulated_panic() {
        ffi_guard_void(|| panic!("simulated FFI panic"));
    }

    #[test]
    fn ffi_guard_returns_normal_value() {
        assert_eq!(ffi_guard(0, || 7), 7);
    }

    #[test]
    fn auv3_lifecycle_renders_audio_on_midi_note_and_roundtrips_state() {
        let inst = manifold_auv3_new();
        assert!(!inst.is_null());
        assert!(manifold_auv3_allocate(inst, 48_000.0, 256));

        let param_count = manifold_auv3_param_count(inst);
        assert!(param_count > 0, "default graph should expose parameters");
        let mut info = unsafe { std::mem::zeroed::<ManifoldAuv3ParamInfo>() };
        assert!(manifold_auv3_param_info(inst, 0, &mut info));

        let mut out_l = vec![0.0f32; 256];
        let mut out_r = vec![0.0f32; 256];
        let note_on = ManifoldAuv3MidiEvent {
            sample_offset: 0,
            status: 0x90,
            data1: 60,
            data2: 110,
            port_index: 0,
        };
        let param_ev = ManifoldAuv3ParamEvent {
            sample_offset: 16,
            address: info.address,
            value: info.default_value,
        };
        let transport = ManifoldAuv3Transport {
            valid: true,
            playing: true,
            tempo_bpm: 120.0,
            ppq_position: 0.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
        };
        let mut peak = 0.0f32;
        for block in 0..8 {
            let midi = if block == 0 {
                &note_on as *const _
            } else {
                null()
            };
            let midi_count = usize::from(block == 0);
            let param = if block == 1 {
                &param_ev as *const _
            } else {
                null()
            };
            let param_count = usize::from(block == 1);
            assert!(manifold_auv3_render(
                inst,
                null(),
                null(),
                out_l.as_mut_ptr(),
                out_r.as_mut_ptr(),
                256,
                &transport,
                midi,
                midi_count,
                param,
                param_count,
                null_mut(),
                0,
                null_mut(),
            ));
            for &s in out_l.iter().chain(out_r.iter()) {
                assert!(s.is_finite());
                peak = peak.max(s.abs());
            }
        }
        assert!(
            peak > 1e-3,
            "expected audible output from default graph after MIDI note-on, got peak={peak}"
        );

        let mut len = 0usize;
        let saved = manifold_auv3_state_save(inst, &mut len);
        assert!(!saved.is_null() && len > 0);
        assert!(manifold_auv3_state_restore(inst, saved, len));
        manifold_auv3_bytes_free(saved, len);

        // Zero-WebView native egui view renders real pixels
        #[cfg(feature = "native-gui")]
        {
            let view = manifold_auv3_view_new(inst, 560, 320, 1.0);
            assert!(!view.is_null());
            let mut rgba = vec![0u8; 560 * 320 * 4];
            assert!(manifold_auv3_view_render(
                view,
                0.0,
                true,
                rgba.as_mut_ptr(),
                rgba.len()
            ));
            assert!(rgba.iter().any(|&b| b != 0));
            manifold_auv3_view_free(view);
        }

        manifold_auv3_deallocate(inst);
        manifold_auv3_free(inst);
    }

    #[test]
    fn auv3_renders_declared_io_instrument_and_effect() {
        let instrument_json = serde_json::json!({
            "format": "manifold.project",
            "schemaVersion": 1,
            "projectId": "manifold.graph-workspace",
            "signal": {
                "inputs": 0,
                "outputs": 2,
                "inputSource": "none",
                "io": {
                    "version": 1,
                    "inputs": [],
                    "outputs": [{ "id": "audio", "name": "audio", "channels": 2, "optional": false }],
                    "inputBindings": [{ "nodeId": 1, "channels": [null, null] }],
                    "outputBindings": [
                        { "nodeId": 5, "outputPort": 0, "channel": 0 },
                        { "nodeId": 5, "outputPort": 0, "channel": 1 }
                    ]
                },
                "nodes": [
                    { "id": 1, "type": "input.raw" },
                    { "id": 3, "type": "output" },
                    { "id": 4, "type": "midi-input" },
                    { "id": 5, "type": "voice-synth" }
                ],
                "connections": [
                    { "from": 4, "to": 5, "inputPort": 0 },
                    { "from": 5, "to": 3, "inputPort": 0 }
                ],
                "initialParameters": [
                    { "nodeId": 5, "id": 0, "value": 0 },
                    { "nodeId": 5, "id": 1, "value": 0.005 },
                    { "nodeId": 5, "id": 2, "value": 0.1 },
                    { "nodeId": 5, "id": 3, "value": 0.7 },
                    { "nodeId": 5, "id": 4, "value": 0.15 },
                    { "nodeId": 5, "id": 5, "value": 0.3 }
                ]
            }
        });
        let inst = Box::into_raw(ManifoldAuv3::from_initial_bytes(
            serde_json::to_vec(&instrument_json).unwrap(),
        ));
        assert!(manifold_auv3_allocate(inst, 48_000.0, 512));
        let mut out_l = vec![0.0f32; 512];
        let mut out_r = vec![0.0f32; 512];
        let note_on = ManifoldAuv3MidiEvent {
            sample_offset: 0,
            status: 0x90,
            data1: 60,
            data2: 110,
            port_index: 0,
        };
        let mut peak = 0.0f32;
        for block in 0..4 {
            let midi = if block == 0 {
                &note_on as *const _
            } else {
                null()
            };
            assert!(manifold_auv3_render(
                inst,
                null(),
                null(),
                out_l.as_mut_ptr(),
                out_r.as_mut_ptr(),
                512,
                null(),
                midi,
                usize::from(block == 0),
                null(),
                0,
                null_mut(),
                0,
                null_mut(),
            ));
            for &s in out_l.iter().chain(out_r.iter()) {
                assert!(s.is_finite());
                peak = peak.max(s.abs());
            }
        }
        assert!(
            peak > 1e-3,
            "declared-io instrument should render audible output, got peak={peak}"
        );
        manifold_auv3_deallocate(inst);
        manifold_auv3_free(inst);

        let effect_json = serde_json::json!({
            "format": "manifold.project",
            "schemaVersion": 1,
            "projectId": "manifold.graph-workspace",
            "signal": {
                "inputs": 2,
                "outputs": 2,
                "inputSource": "external",
                "io": {
                    "version": 1,
                    "inputs": [{ "id": "audio", "name": "audio", "channels": 2, "optional": false }],
                    "outputs": [{ "id": "audio", "name": "audio", "channels": 2, "optional": false }],
                    "inputBindings": [{
                        "nodeId": 1,
                        "channels": [{ "bus": 0, "channel": 0 }, { "bus": 0, "channel": 1 }]
                    }],
                    "outputBindings": [
                        { "nodeId": 4, "outputPort": 0, "channel": 0 },
                        { "nodeId": 4, "outputPort": 0, "channel": 1 }
                    ]
                },
                "nodes": [
                    { "id": 1, "type": "input.raw" },
                    { "id": 3, "type": "output" },
                    { "id": 4, "type": "svf" }
                ],
                "connections": [
                    { "from": 1, "to": 4, "inputPort": 0 },
                    { "from": 4, "to": 3, "inputPort": 0 }
                ],
                "initialParameters": [
                    { "nodeId": 4, "id": 0, "value": 0 },
                    { "nodeId": 4, "id": 1, "value": 8000.0 },
                    { "nodeId": 4, "id": 2, "value": 0.707 }
                ]
            }
        });
        let fx = Box::into_raw(ManifoldAuv3::from_initial_bytes(
            serde_json::to_vec(&effect_json).unwrap(),
        ));
        assert!(manifold_auv3_has_audio_input(fx));
        assert!(manifold_auv3_allocate(fx, 48_000.0, 256));
        let in_l: Vec<f32> = (0..256)
            .map(|i| 0.5 * (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin())
            .collect();
        let in_r = in_l.clone();
        let mut fx_l = vec![0.0f32; 256];
        let mut fx_r = vec![0.0f32; 256];
        assert!(manifold_auv3_render(
            fx,
            in_l.as_ptr(),
            in_r.as_ptr(),
            fx_l.as_mut_ptr(),
            fx_r.as_mut_ptr(),
            256,
            null(),
            null(),
            0,
            null(),
            0,
            null_mut(),
            0,
            null_mut(),
        ));
        assert!(
            fx_l.iter().any(|&s| s.abs() > 0.1),
            "declared-io effect should pass processed audio"
        );
        manifold_auv3_deallocate(fx);
        manifold_auv3_free(fx);
    }

    #[test]
    fn auv3_gui_midi_populates_analysis_and_state_restore_swaps_graph() {
        let inst = manifold_auv3_new();
        assert!(!inst.is_null());
        assert!(manifold_auv3_allocate(inst, 48_000.0, 256));

        let inst_ref = unsafe { &*inst };
        inst_ref
            .core
            .push_gui_midi(manifold_plugin_host::GuiMidiEvent::NoteOn {
                note: 64,
                velocity: 112,
            });

        let mut out_l = vec![0.0f32; 256];
        let mut out_r = vec![0.0f32; 256];
        let mut peak = 0.0f32;
        for _ in 0..8 {
            assert!(manifold_auv3_render(
                inst,
                null(),
                null(),
                out_l.as_mut_ptr(),
                out_r.as_mut_ptr(),
                256,
                null(),
                null(),
                0,
                null(),
                0,
                null_mut(),
                0,
                null_mut(),
            ));
            for &s in out_l.iter().chain(out_r.iter()) {
                peak = peak.max(s.abs());
            }
        }
        assert!(
            peak > 1e-3,
            "GUI keyboard MIDI note should render audible audio, got peak={peak}"
        );
        let doc = inst_ref
            .presentation_document()
            .expect("presentation document");
        let rms = doc["analysis"]["rms"].as_f64().unwrap_or(0.0);
        assert!(
            rms > 1e-4,
            "presentation_document() must include live analysis RMS, got {rms}"
        );

        // Modify saved state and verify state_restore swaps atomically while active.
        let mut saved_doc: serde_json::Value =
            serde_json::from_slice(&inst_ref.state_save().expect("state_save")).unwrap();
        saved_doc["signal"]["initialParameters"][0]["value"] = serde_json::json!(12);
        let modified = serde_json::to_vec(&saved_doc).unwrap();
        assert!(manifold_auv3_state_restore(
            inst,
            modified.as_ptr(),
            modified.len()
        ));
        assert!(manifold_auv3_render(
            inst,
            null(),
            null(),
            out_l.as_mut_ptr(),
            out_r.as_mut_ptr(),
            256,
            null(),
            null(),
            0,
            null(),
            0,
            null_mut(),
            0,
            null_mut(),
        ));
        let roundtrip: serde_json::Value =
            serde_json::from_slice(&inst_ref.state_save().expect("state_save after restore"))
                .unwrap();
        assert_eq!(
            roundtrip["signal"]["initialParameters"][0]["value"].as_f64(),
            Some(12.0)
        );

        manifold_auv3_deallocate(inst);
        manifold_auv3_free(inst);
    }
}
