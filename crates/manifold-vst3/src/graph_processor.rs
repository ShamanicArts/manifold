//! VST3 component for portable browser-authored graph bundles.
//! Preparation, JSON and asset decoding stay off the audio callback.

use std::ffi::CStr;
use std::ops::Deref;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::host_buffers::RawHostBlock;
use manifold_native::host_values::ValueBank;
use manifold_native::parameters::{HOST_SLOT_BASE, TimedAutomation};
#[cfg(test)]
use manifold_native::project::NativeProject;
#[cfg(feature = "scripting")]
use manifold_plugin_host::InstalledScript;
use manifold_plugin_host::{
    GraphHost, GraphRuntime, NetworkConfig, PackageUpdate, ProductMeta, QualityMode, StateSnapshot,
    attach_capture_worker, stable_offset_sort,
};
use manifold_project_js::package::ProjectPackage;
#[cfg(feature = "scripting")]
use manifold_project_js::worker::ProjectScriptWorker;
use vst3::{Class, ComPtr, ComRef, Steinberg::Vst::*, Steinberg::*, uid};

#[cfg(test)]
use crate::graph_contract::DEFAULT_PROJECT;
use crate::graph_contract::{
    BYPASS_PARAM_ID, PROGRAM_CHANGE_PARAM_ID, normalized_values, slot_descriptors,
};
use crate::graph_controller::GraphController;
use crate::util::{copy_wstring, read_project_stream, write_stream};

#[path = "graph_io.rs"]
mod io_ports;

// SDK enum constants are signed on Windows and unsigned on Unix. The ABI
// fields that carry these bit masks are always u32.
#[allow(clippy::unnecessary_cast)]
const DEFAULT_ACTIVE: u32 = BusInfo_::BusFlags_::kDefaultActive as u32;
#[allow(clippy::unnecessary_cast)]
const TEMPO_VALID: u32 = ProcessContext_::StatesAndFlags_::kTempoValid as u32;
#[allow(clippy::unnecessary_cast)]
const TSIG_VALID: u32 = ProcessContext_::StatesAndFlags_::kTimeSigValid as u32;
#[allow(clippy::unnecessary_cast)]
const PPQ_VALID: u32 = ProcessContext_::StatesAndFlags_::kProjectTimeMusicValid as u32;
#[allow(clippy::unnecessary_cast)]
const BAR_VALID: u32 = ProcessContext_::StatesAndFlags_::kBarPositionValid as u32;
#[allow(clippy::unnecessary_cast)]
const PLAYING_FLAG: u32 = ProcessContext_::StatesAndFlags_::kPlaying as u32;
#[allow(clippy::unnecessary_cast)]
const TRANSPORT_REQUEST: u32 = (IProcessContextRequirements_::Flags_::kNeedTempo
    | IProcessContextRequirements_::Flags_::kNeedTimeSignature
    | IProcessContextRequirements_::Flags_::kNeedTransportState
    | IProcessContextRequirements_::Flags_::kNeedProjectTimeMusic
    | IProcessContextRequirements_::Flags_::kNeedBarPositionMusic)
    as u32;

const MAX_MESSAGES: usize = 1024;

pub(crate) struct Vst3RuntimeExtra {
    pub layout: Arc<io_ports::ChannelLayout>,
    /// Pre-prepared factory preset slot lists `(param_id, normalized)` for RT `PROGRAM_CHANGE_PARAM_ID`.
    presets: Vec<Vec<(u64, f32)>>,
    /// Pre-allocated PDC-matched stereo dry delay ring for clickless `kIsBypass`.
    bypass_delay_l: Vec<f32>,
    bypass_delay_r: Vec<f32>,
    /// Pre-allocated dry snapshot buffers so in-place hosts (`in == out`) and
    /// explicit `IoLayout` graphs preserve untouched dry audio before rendering.
    bypass_dry_l: Vec<f32>,
    bypass_dry_r: Vec<f32>,
    bypass_write: usize,
    bypass_latency: usize,
    bypass_mix: f32,
    bypass_step: f32,
}

impl Vst3RuntimeExtra {
    fn new(layout: Arc<io_ports::ChannelLayout>, rate: f32) -> Self {
        let ramp_samples = (rate.max(1.0) * 0.005).round().max(1.0);
        Self {
            layout,
            presets: Vec::new(),
            bypass_delay_l: Vec::new(),
            bypass_delay_r: Vec::new(),
            bypass_dry_l: Vec::new(),
            bypass_dry_r: Vec::new(),
            bypass_write: 0,
            bypass_latency: 0,
            bypass_mix: 0.0,
            bypass_step: 1.0 / ramp_samples,
        }
    }

    fn init_after_prepare(
        &mut self,
        project: &manifold_native::project::NativeProject,
        latency: usize,
        max_frames: usize,
        initial_bypassed: bool,
    ) {
        let surface =
            manifold_native::parameters::HostSurface::for_product(crate::product::exported());
        self.presets = (0..project.presets().len())
            .map(|i| {
                project
                    .preset_host_values(i, surface)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(slot, norm)| {
                        (
                            u64::from(HOST_SLOT_BASE + slot as u32),
                            norm.clamp(0.0, 1.0) as f32,
                        )
                    })
                    .collect()
            })
            .collect();
        self.bypass_latency = latency;
        let cap = latency.saturating_add(1).max(2);
        self.bypass_delay_l = vec![0.0; cap];
        self.bypass_delay_r = vec![0.0; cap];
        self.bypass_dry_l = vec![0.0; max_frames];
        self.bypass_dry_r = vec![0.0; max_frames];
        self.bypass_write = 0;
        self.bypass_mix = if initial_bypassed { 1.0 } else { 0.0 };
    }
}

type Runtime = GraphRuntime<Vst3RuntimeExtra>;

pub(crate) struct GraphProcessor {
    core: GraphHost<Vst3RuntimeExtra>,
    audio_poisoned: AtomicBool,
    awaiting_io_restart: AtomicBool,
    ports: Mutex<io_ports::Ports>,
    sidechain_active: AtomicBool,
    sidechain_arrangement: AtomicU64,
    bypassed: AtomicBool,
    peer: Mutex<Option<ComPtr<IConnectionPoint>>>,
}

impl Deref for GraphProcessor {
    type Target = GraphHost<Vst3RuntimeExtra>;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

// VST3 serializes process calls for one component; only that callback mutates
// the current runtime while active. Control-thread replacement is atomic.
unsafe impl Sync for GraphProcessor {}

impl GraphProcessor {
    #[allow(dead_code)]
    pub const CID: TUID = uid(
        crate::product::COMPILED_PROCESSOR[0],
        crate::product::COMPILED_PROCESSOR[1],
        crate::product::COMPILED_PROCESSOR[2],
        crate::product::COMPILED_PROCESSOR[3],
    );

    pub fn cid() -> TUID {
        let p = crate::product::processor();
        uid(p[0], p[1], p[2], p[3])
    }

    pub fn new() -> Self {
        let product = ProductMeta {
            name: crate::product::name(),
            id: crate::product::id(),
            exported: crate::product::exported(),
        };
        let (core, _project, _descriptors, _bank) =
            GraphHost::new(crate::graph_contract::default_project(), product, 64);
        core.set_editor_definition(crate::product::editor());
        let instance = Self {
            core,
            audio_poisoned: AtomicBool::new(false),
            awaiting_io_restart: AtomicBool::new(false),
            ports: Mutex::new(io_ports::Ports::new(None, None).unwrap()),
            sidechain_active: AtomicBool::new(false),
            sidechain_arrangement: AtomicU64::new(SpeakerArr::kStereo),
            bypassed: AtomicBool::new(false),
            peer: Mutex::new(None),
        };
        if crate::product::exported() {
            assert_eq!(
                instance.restore_bytes(crate::product::default_package().to_vec()),
                kResultOk,
                "exported project load"
            );
        }
        instance
    }

    fn prepared(
        &self,
        bytes: &[u8],
        rate: f32,
        frames: usize,
        values: Arc<ValueBank>,
        ports: &io_ports::Ports,
    ) -> Option<Box<Runtime>> {
        let project = self.core.parse_project(bytes).ok()?;
        let extra = Vst3RuntimeExtra::new(Arc::clone(&ports.channels), rate);
        let mut runtime =
            self.core
                .prepare_runtime(bytes, rate, frames, values, extra, |project| {
                    crate::graph_contract::host_ids_fit(project)
                })?;
        let latency = runtime.prepared.processor.latency_samples();
        runtime.extra.init_after_prepare(
            &project,
            latency,
            frames,
            self.bypassed.load(Ordering::Acquire),
        );
        Some(runtime)
    }

    fn finish_capture(&self, instrument: u32, label: &str) -> Option<bool> {
        self.core.finish_capture(
            instrument,
            label,
            || self.capture_state(),
            |bytes| {
                self.restore_graph_locked(bytes, true, PackageUpdate::Preserve, None, None)
                    == kResultOk
            },
        )
    }

    fn capture_state(&self) -> Option<Vec<u8>> {
        self.core.current_state_bytes()
    }

    fn capture_published_state(&self) -> Option<Vec<u8>> {
        self.core.published_state_bytes()
    }

    fn apply_preset_by_index(&self, index: usize) -> bool {
        let Ok(state) = self.state.lock().map(|s| s.clone()) else {
            return false;
        };
        let Ok(project) = self.core.parse_project(&state) else {
            return false;
        };
        if index >= project.presets().len() {
            return false;
        }
        let surface =
            manifold_native::parameters::HostSurface::for_product(crate::product::exported());
        let Some(edits) = project.preset_host_values(index, surface) else {
            return false;
        };
        let has_pooled_resources = !project.resolve_preset_resources(index).is_empty();
        if has_pooled_resources {
            let Ok(_control) = self.control.lock() else {
                return false;
            };
            let Some(current) = self.core.current_state_bytes() else {
                return false;
            };
            let Ok(mut doc) = serde_json::from_slice::<serde_json::Value>(&current) else {
                return false;
            };
            if !project.patch_document_with_preset(&mut doc, index) {
                return false;
            }
            let Ok(updated) = serde_json::to_vec(&doc) else {
                return false;
            };
            let prev_program = if let Ok(bank) = self.values.lock() {
                let prev = bank.factory_program();
                bank.write_slots_and_program([], Some(index as u32));
                Some(prev)
            } else {
                None
            };
            let ok = self.restore_graph_locked(updated, true, PackageUpdate::Preserve, None, None)
                == kResultOk;
            if !ok
                && let Some(prev) = prev_program
                && let Ok(bank) = self.values.lock()
            {
                bank.write_slots_and_program([], Some(prev));
            }
            return ok;
        }
        let Ok(bank) = self.values.lock() else {
            return false;
        };
        bank.write_slots_and_program(
            edits.into_iter().map(|(slot, norm)| (slot, norm as f32)),
            Some(index as u32),
        );
        drop(bank);
        if let Some(routes) = project.preset_mod_routes_by_index(index) {
            let _ = self.core.apply_preset_mod_routes_to_state(index, routes);
        }
        true
    }

    fn apply_node_resource(
        &self,
        upload: &manifold_plugin_host::editor::NodeResourceUpload,
    ) -> bool {
        if upload.slot == 0
            && upload.kind == manifold_core::resource::MORPH_BANK
            && upload.node_ids.len() == 1
            && upload.node_ids[0] == 0
        {
            return self.core.install_morph_bank_from_resource(upload);
        }
        let Ok(_control) = self.control.lock() else {
            return false;
        };
        let Some(current) = self.core.current_state_bytes() else {
            return false;
        };
        let Some(updated) =
            GraphHost::<Vst3RuntimeExtra>::patch_node_resource_bytes(&current, upload)
        else {
            return false;
        };
        self.restore_graph_locked(updated, true, PackageUpdate::Preserve, None, None) == kResultOk
    }

    fn request_live_route(&self, to: u32, input: &str, from: Option<(u32, &str)>) -> Option<u64> {
        self.core.request_live_route(to, input, from, true)
    }

    fn replace_graph_from_script(&self, document: Vec<u8>, baseline: &[u8]) -> bool {
        self.restore_graph_with_parameter_baseline(
            document,
            false,
            PackageUpdate::Preserve,
            Some(baseline),
            None,
        ) == kResultOk
    }

    fn scripted_call(
        &self,
        method: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<u64, &'static str> {
        self.core.scripted_call(method, args, true, &|doc, base| {
            self.replace_graph_from_script(doc, base)
        })
    }

    fn creator_presentation(&self) -> Option<serde_json::Value> {
        self.core.creator_presentation(true, true, &|doc, base| {
            self.replace_graph_from_script(doc, base)
        })
    }

    fn scripted_status(&self, generation: u64) -> u8 {
        self.core
            .scripted_status(generation, true, true, true, &|doc, base| {
                self.replace_graph_from_script(doc, base)
            })
    }

    fn host_state_bytes(&self) -> Option<Vec<u8>> {
        let (bytes, program) =
            self.core
                .host_state_bytes_with_program(true, true, &|doc, base| {
                    self.replace_graph_from_script(doc, base)
                })?;
        let bypassed = self.bypassed.load(Ordering::Acquire);
        let bytes = if !bypassed && program == 0 {
            bytes
        } else {
            let mut doc = serde_json::from_slice::<serde_json::Value>(&bytes).ok()?;
            let state = if doc["format"] == "manifold.package" {
                &mut doc["state"]
            } else {
                &mut doc
            };
            if bypassed {
                state["vst3Bypass"] = true.into();
            }
            if program != 0 && state["presets"].get(program as usize).is_some() {
                state["vst3Program"] = program.into();
            }
            serde_json::to_vec(&doc).ok().unwrap_or(bytes)
        };
        Some(manifold_plugin_host::stamp_state_product_id(
            bytes,
            crate::product::exported(),
            crate::product::id(),
        ))
    }

    fn deactivate(&self) {
        self.awaiting_io_restart.store(false, Ordering::Release);
        let Ok(_control) = self.control.lock() else {
            return;
        };
        self.core.deactivate_locked(|_| {});
    }

    fn publish_pending(&self) {
        self.core.publish_pending(false, |_| {}, || {});
    }

    fn restore_bytes(&self, bytes: Vec<u8>) -> tresult {
        self.restore_bytes_admission(bytes, None)
    }

    fn restore_bytes_admission(&self, bytes: Vec<u8>, recalled_program: Option<u32>) -> tresult {
        let Some(bytes) = manifold_plugin_host::verify_and_strip_state_product_id(
            bytes,
            crate::product::exported(),
            crate::product::id(),
            crate::product::default_package(),
        ) else {
            return kResultFalse;
        };
        let packaged = serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .is_some_and(|document| document["format"] == "manifold.package");
        if packaged {
            let Ok(package) = ProjectPackage::parse_with_registry(&bytes, self.core.registry())
            else {
                return kResultFalse;
            };
            #[cfg(feature = "scripting")]
            let worker = match ProjectScriptWorker::start_with_registry(
                package.bundle.clone(),
                package.state().to_vec(),
                Arc::clone(self.core.registry()),
            ) {
                Ok(worker) => worker,
                Err(_) => return kResultFalse,
            };
            let Ok(mut script) = self.script.lock() else {
                return kResultFalse;
            };
            let state = package.state().to_vec();
            let package_arc = Arc::new(package);
            let result = self.restore_graph_with_parameter_baseline(
                state,
                false,
                PackageUpdate::Replace(Some(Arc::clone(&package_arc))),
                None,
                recalled_program,
            );
            if result == kResultOk {
                #[cfg(feature = "scripting")]
                {
                    let generation = self.next_generation.load(Ordering::Acquire) - 1;
                    *script = Some(InstalledScript {
                        package: Some(package_arc),
                        worker,
                        parameter_baseline: Vec::new(),
                        ready_generation: generation,
                        in_flight: None,
                        last_completed: None,
                        call_generation: None,
                    });
                }
                #[cfg(not(feature = "scripting"))]
                {
                    *script = None;
                }
            }
            result
        } else {
            let Ok(mut script) = self.script.lock() else {
                return kResultFalse;
            };
            let result = self.restore_graph_with_parameter_baseline(
                bytes,
                false,
                PackageUpdate::Replace(None),
                None,
                recalled_program,
            );
            if result == kResultOk {
                *script = None;
            }
            result
        }
    }

    fn restore_graph_with_parameter_baseline(
        &self,
        bytes: Vec<u8>,
        preserve_capture_history: bool,
        package_update: PackageUpdate,
        parameter_baseline: Option<&[u8]>,
        recalled_program: Option<u32>,
    ) -> tresult {
        let Ok(_control) = self.control.lock() else {
            return kResultFalse;
        };
        self.restore_graph_locked(
            bytes,
            preserve_capture_history,
            package_update,
            parameter_baseline,
            recalled_program,
        )
    }

    /// Caller owns control across reading the project and preparing its edit.
    fn restore_graph_locked(
        &self,
        bytes: Vec<u8>,
        preserve_capture_history: bool,
        package_update: PackageUpdate,
        parameter_baseline: Option<&[u8]>,
        recalled_program: Option<u32>,
    ) -> tresult {
        self.core.recover_rejected_live_edits();
        let Ok(project) = self.core.parse_project(&bytes) else {
            return kResultFalse;
        };
        if !crate::graph_contract::host_ids_fit(&project) {
            return kResultFalse;
        }
        let Ok(mut ports) = self.ports.lock() else {
            return kResultFalse;
        };
        let same_shape = ports.same_shape(project.io_layout());
        let restart = self.active.load(Ordering::Acquire)
            && (!same_shape || self.awaiting_io_restart.load(Ordering::Acquire));
        // Only host component state loads may renegotiate the I/O layout.
        // Imports and live edits have no recalled program (even program 0).
        if restart && recalled_program.is_none() {
            return kResultFalse;
        }
        let Some(next_ports) = io_ports::Ports::new(project.io_layout().cloned(), Some(&ports))
        else {
            return kResultFalse;
        };
        let descriptors = slot_descriptors(&project);
        let values = normalized_values(&descriptors);
        let bank = Arc::new(ValueBank::from_slots(
            values.into_iter().map(|(slot, value)| (slot, value as f32)),
        ));
        if restart {
            let Some((rate, frames)) = self.configuration.lock().ok().and_then(|c| *c) else {
                return kResultFalse;
            };
            if self
                .prepared(&bytes, rate, frames, Arc::clone(&bank), &next_ports)
                .is_none()
            {
                return kResultFalse;
            }
        }
        self.retire_old();
        let replacement = if self.active.load(Ordering::Acquire) && !restart {
            let Some((rate, frames)) = self.configuration.lock().ok().and_then(|guard| *guard)
            else {
                return kResultFalse;
            };
            let Some(mut runtime) =
                self.prepared(&bytes, rate, frames, Arc::clone(&bank), &next_ports)
            else {
                return kResultFalse;
            };
            if let Some(baseline) = parameter_baseline
                && runtime
                    .prepared
                    .plan_parameter_inheritance(baseline)
                    .is_err()
            {
                return kResultFalse;
            }
            runtime.preserve_capture_history = preserve_capture_history;
            let Ok(capture) = attach_capture_worker(&mut runtime, &bytes) else {
                return kResultFalse;
            };
            Some((runtime, capture))
        } else {
            None
        };
        let Ok(mut state) = self.state.lock() else {
            return kResultFalse;
        };
        let Ok(mut bound) = self.descriptors.lock() else {
            return kResultFalse;
        };
        let Ok(mut current_bank) = self.values.lock() else {
            return kResultFalse;
        };
        let Ok(mut publication) = self.publication.lock() else {
            return kResultFalse;
        };
        publication.acknowledge(self.published_generation.load(Ordering::Acquire));
        if publication.has_live_edit() {
            return kResultFalse;
        }
        // Initialize the replacement before publication. Only edits of the
        // same project inherit a selection. Plain imports start at zero.
        let program = match &package_update {
            PackageUpdate::Preserve => current_bank.factory_program(),
            PackageUpdate::Replace(_) => recalled_program.unwrap_or(0),
        };
        if program != 0 && (program as usize) < project.presets().len() {
            bank.write_slots_and_program([], Some(program));
        }
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        let state_bytes = Arc::new(bytes);
        let snapshot = StateSnapshot {
            bytes: Arc::clone(&state_bytes),
            descriptors: descriptors.clone(),
            values: Arc::clone(&bank),
            capture_mailbox: replacement
                .as_ref()
                .and_then(|(_, capture)| capture.clone()),
            loop_cache: replacement.as_ref().and_then(|(runtime, _)| {
                runtime.loop_mailbox.as_ref().map(|mailbox| mailbox.cache())
            }),
            package: match package_update {
                PackageUpdate::Preserve => publication.committed.package.clone(),
                PackageUpdate::Replace(package) => package,
            },
        };
        if restart {
            self.awaiting_io_restart.store(true, Ordering::Release);
            let old_pending = self.pending.swap(null_mut(), Ordering::AcqRel);
            if !old_pending.is_null() {
                unsafe { drop(Box::from_raw(old_pending)) };
            }
        }
        io_ports::trace(format_args!(
            "restore graph declared={} ready={} sameShape={same_shape}",
            next_ports.layout.is_some(),
            next_ports.ready()
        ));
        *ports = next_ports;
        *state = state_bytes;
        self.core.clear_mod_preset_state();
        *bound = descriptors;
        *current_bank = bank;
        if let Some((mut runtime, _)) = replacement {
            runtime.generation = generation;
            publication.staged.push((generation, snapshot));
            let previous = self.pending.swap(Box::into_raw(runtime), Ordering::AcqRel);
            if !previous.is_null() {
                publication
                    .staged
                    .retain(|(id, _)| *id != unsafe { (*previous).generation });
                unsafe { drop(Box::from_raw(previous)) };
            }
        } else if restart {
            publication.staged.clear();
            publication.staged.push((generation, snapshot));
            self.awaiting_io_restart.store(true, Ordering::Release);
        } else {
            publication.committed = snapshot;
            publication.staged.clear();
            self.published_generation
                .store(generation, Ordering::Release);
        }
        drop(publication);
        drop(current_bank);
        drop(bound);
        drop(state);
        drop(ports);
        if self.core.network_status().active {
            self.core.sync_network_parameters();
        }
        kResultOk
    }
}

impl Drop for GraphProcessor {
    fn drop(&mut self) {
        self.deactivate();
    }
}

impl Class for GraphProcessor {
    type Interfaces = (
        IComponent,
        IAudioProcessor,
        IProcessContextRequirements,
        IConnectionPoint,
    );
}

impl GraphProcessor {
    fn event_bus_count(&self, direction: BusDirection) -> i32 {
        let is_input = direction == BusDirections_::kInput as BusDirection;
        if let Some((in_count, out_count)) = self.published_midi_counts() {
            return if is_input {
                in_count as i32
            } else {
                out_count as i32
            };
        }
        let node_type = if is_input {
            "midi-input"
        } else {
            "midi-output"
        };
        let fallback = i32::from(is_input);
        self.state
            .lock()
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|doc| {
                doc["signal"]["nodes"].as_array().map(|nodes| {
                    let count = nodes.iter().filter(|n| n["type"] == node_type).count();
                    if is_input {
                        count.max(1) as i32
                    } else {
                        count as i32
                    }
                })
            })
            .unwrap_or(fallback)
    }
}

impl IPluginBaseTrait for GraphProcessor {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        if let Ok(mut peer) = self.peer.lock() {
            *peer = None;
        }
        self.deactivate();
        kResultOk
    }
}

impl IComponentTrait for GraphProcessor {
    unsafe fn getControllerClassId(&self, id: *mut TUID) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        unsafe { *id = GraphController::cid() };
        kResultOk
    }
    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }
    unsafe fn getBusCount(&self, media_type: MediaType, direction: BusDirection) -> i32 {
        io_ports::trace(format_args!(
            "getBusCount media={media_type} dir={direction}"
        ));
        if media_type == MediaTypes_::kAudio as MediaType {
            if let Ok(ports) = self.ports.lock()
                && ports.layout.is_some()
            {
                return ports.count(direction).unwrap_or(0) as i32;
            }
            if direction == BusDirections_::kInput as BusDirection {
                2
            } else {
                1
            }
        } else if media_type == MediaTypes_::kEvent as MediaType {
            self.event_bus_count(direction)
        } else {
            0
        }
    }
    unsafe fn getBusInfo(
        &self,
        media_type: MediaType,
        direction: BusDirection,
        index: i32,
        bus: *mut BusInfo,
    ) -> tresult {
        if bus.is_null() {
            return kInvalidArgument;
        }
        io_ports::trace(format_args!(
            "getBusInfo media={media_type} dir={direction} index={index}"
        ));
        let bus = unsafe { &mut *bus };
        if media_type == MediaTypes_::kAudio as MediaType {
            if let Ok(ports) = self.ports.lock()
                && ports.layout.is_some()
            {
                return ports.info(direction, index, bus);
            }
            if direction == BusDirections_::kInput as BusDirection && (0..=1).contains(&index) {
                bus.mediaType = media_type;
                bus.direction = direction;
                bus.channelCount = if index == 1
                    && self.sidechain_arrangement.load(Ordering::Acquire) == SpeakerArr::kMono
                {
                    1
                } else {
                    2
                };
                copy_wstring(
                    if index == 0 { "Main In" } else { "Sidechain" },
                    &mut bus.name,
                );
                bus.busType = if index == 0 {
                    BusTypes_::kMain
                } else {
                    BusTypes_::kAux
                } as BusType;
                bus.flags = if index == 0 { DEFAULT_ACTIVE } else { 0 };
                return kResultOk;
            }
            if direction == BusDirections_::kOutput as BusDirection && index == 0 {
                bus.mediaType = media_type;
                bus.direction = direction;
                bus.channelCount = 2;
                copy_wstring("Main Out", &mut bus.name);
                bus.busType = BusTypes_::kMain as BusType;
                bus.flags = DEFAULT_ACTIVE;
                return kResultOk;
            }
        } else if media_type == MediaTypes_::kEvent as MediaType {
            let count = self.event_bus_count(direction);
            if index >= 0 && index < count {
                bus.mediaType = media_type;
                bus.direction = direction;
                bus.channelCount = 16;
                let prefix = if direction == BusDirections_::kInput as BusDirection {
                    "MIDI In"
                } else {
                    "MIDI Out"
                };
                let label = if index == 0 {
                    prefix.to_owned()
                } else {
                    format!("{prefix} {}", index + 1)
                };
                copy_wstring(&label, &mut bus.name);
                bus.busType = if index == 0 {
                    BusTypes_::kMain
                } else {
                    BusTypes_::kAux
                } as BusType;
                bus.flags = DEFAULT_ACTIVE;
                return kResultOk;
            }
        }
        kInvalidArgument
    }
    unsafe fn getRoutingInfo(
        &self,
        _input: *mut RoutingInfo,
        _output: *mut RoutingInfo,
    ) -> tresult {
        kNotImplemented
    }
    unsafe fn activateBus(
        &self,
        media_type: MediaType,
        direction: BusDirection,
        index: i32,
        state: TBool,
    ) -> tresult {
        if media_type == MediaTypes_::kAudio as MediaType {
            let Ok(ports) = self.ports.lock() else {
                return kResultFalse;
            };
            if ports.layout.is_some() {
                let Some(count) = ports.count(direction) else {
                    return kInvalidArgument;
                };
                if index < 0 || index as usize >= count {
                    return kInvalidArgument;
                }
                ports.activate(direction, index as usize, state != 0);
                return kResultOk;
            }
        }
        if media_type == MediaTypes_::kAudio as MediaType
            && direction == BusDirections_::kInput as BusDirection
            && index == 1
        {
            self.sidechain_active.store(state != 0, Ordering::Release);
            return kResultOk;
        }
        if (media_type == MediaTypes_::kAudio as MediaType
            && ((direction == BusDirections_::kInput as BusDirection && index == 0)
                || (direction == BusDirections_::kOutput as BusDirection && index == 0)))
            || (media_type == MediaTypes_::kEvent as MediaType
                && index >= 0
                && index < self.event_bus_count(direction))
        {
            kResultOk
        } else {
            kInvalidArgument
        }
    }
    unsafe fn setActive(&self, active: TBool) -> tresult {
        io_ports::trace(format_args!(
            "setActive {active} ready={}",
            self.ports.lock().is_ok_and(|p| p.ready())
        ));
        if active == 0 {
            self.deactivate();
            return kResultOk;
        }
        if self.active.load(Ordering::Acquire) {
            return kResultFalse;
        }
        if !self.ports.lock().is_ok_and(|ports| ports.ready()) {
            return kResultFalse;
        }
        let Some((rate, frames)) = self.configuration.lock().ok().and_then(|guard| *guard) else {
            return kResultFalse;
        };
        let Some(state) = self.capture_state() else {
            return kResultFalse;
        };
        let Some(bank) = self.values.lock().ok().map(|bank| Arc::clone(&bank)) else {
            return kResultFalse;
        };
        let runtime = self
            .ports
            .lock()
            .ok()
            .and_then(|ports| self.prepared(&state, rate, frames, bank, &ports));
        let Some(mut runtime) = runtime else {
            return kResultFalse;
        };
        runtime.generation = self.published_generation.load(Ordering::Acquire);
        let Ok(capture) = attach_capture_worker(&mut runtime, &state) else {
            return kResultFalse;
        };
        if let Ok(mut publication) = self.publication.lock() {
            publication.acknowledge(runtime.generation);
            publication.committed.capture_mailbox = capture;
            publication.committed.loop_cache =
                runtime.loop_mailbox.as_ref().map(|mailbox| mailbox.cache());
        } else {
            return kResultFalse;
        }
        self.record_published_runtime_meta_control(&runtime);
        self.latency_changed.store(false, Ordering::Release);
        self.publish_snapshot(&runtime);
        self.current
            .store(Box::into_raw(runtime), Ordering::Release);
        self.audio_poisoned.store(false, Ordering::Release);
        self.active.store(true, Ordering::Release);
        kResultOk
    }
    unsafe fn setState(&self, stream: *mut IBStream) -> tresult {
        crate::ffi_guard(kResultFalse, || {
            io_ports::trace(format_args!(
                "setState active={}",
                self.active.load(Ordering::Acquire)
            ));
            let Some(bytes) = (unsafe { read_project_stream(stream) }) else {
                io_ports::trace(format_args!("setState unreadable stream"));
                return kResultFalse;
            };
            io_ports::trace(format_args!(
                "setState bytes={} prefix={:?}",
                bytes.len(),
                bytes.get(..8)
            ));
            let (restored_bypass, program, clean_bytes) =
                crate::graph_contract::strip_vst3_state(bytes);
            let result = self.restore_bytes_admission(clean_bytes, Some(program));
            if result == kResultOk {
                self.bypassed.store(restored_bypass, Ordering::Release);
            }
            io_ports::trace(format_args!("setState result={result}"));
            result
        })
    }
    unsafe fn getState(&self, stream: *mut IBStream) -> tresult {
        crate::ffi_guard(kResultFalse, || {
            let Some(bytes) = self.host_state_bytes() else {
                return kResultFalse;
            };
            if unsafe { write_stream(stream, &bytes) } {
                kResultOk
            } else {
                kResultFalse
            }
        })
    }
}

impl IConnectionPointTrait for GraphProcessor {
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        let Some(other) = (unsafe { ComRef::from_raw(other) }) else {
            return kInvalidArgument;
        };
        let Ok(mut peer) = self.peer.lock() else {
            return kResultFalse;
        };
        *peer = Some(other.to_com_ptr());
        kResultOk
    }
    unsafe fn disconnect(&self, _other: *mut IConnectionPoint) -> tresult {
        let Ok(mut peer) = self.peer.lock() else {
            return kResultFalse;
        };
        *peer = None;
        kResultOk
    }
    unsafe fn notify(&self, message: *mut IMessage) -> tresult {
        let Some(message) = (unsafe { ComRef::from_raw(message) }) else {
            return kInvalidArgument;
        };
        let id = unsafe { message.getMessageID() };
        if id.is_null() {
            return kResultFalse;
        }
        let kind = unsafe { CStr::from_ptr(id) }.to_bytes();
        let Some(attributes) = (unsafe { ComRef::from_raw(message.getAttributes()) }) else {
            return kResultFalse;
        };
        if kind == b"manifold.graph.midi.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"midi".as_ptr(), &mut data, &mut size) } != kResultOk
                || data.is_null()
                || size != 3
            {
                return kResultFalse;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 3) };
            let ev = match bytes[0] {
                0 => manifold_plugin_host::GuiMidiEvent::NoteOn {
                    note: bytes[1].min(127),
                    velocity: bytes[2].clamp(1, 127),
                },
                1 => manifold_plugin_host::GuiMidiEvent::NoteOff {
                    note: bytes[1].min(127),
                },
                _ => manifold_plugin_host::GuiMidiEvent::Panic,
            };
            self.core.push_gui_midi(ev);
            return kResultOk;
        }
        if kind == b"manifold.graph.analysis.v1" {
            self.core.editor_open.store(true, Ordering::Release);
            let Ok(bytes) = serde_json::to_vec(&self.core.analysis_json()) else {
                return kResultFalse;
            };
            if unsafe {
                attributes.setBinary(
                    c"analysis".as_ptr(),
                    bytes.as_ptr().cast(),
                    bytes.len() as u32,
                )
            } != kResultOk
            {
                return kResultFalse;
            }
            if let Some(mod_tel) = self.core.mod_telemetry_json()
                && let Ok(mod_bytes) = serde_json::to_vec(&mod_tel)
            {
                let _ = unsafe {
                    attributes.setBinary(
                        c"modTelemetry".as_ptr(),
                        mod_bytes.as_ptr().cast(),
                        mod_bytes.len() as u32,
                    )
                };
            }
            if let Some(morph_tel) = self.core.morph_telemetry_json()
                && let Ok(morph_bytes) = serde_json::to_vec(&morph_tel)
            {
                let _ = unsafe {
                    attributes.setBinary(
                        c"morph".as_ptr(),
                        morph_bytes.as_ptr().cast(),
                        morph_bytes.len() as u32,
                    )
                };
            }
            if let Some(node_meters) = self.core.node_meters_json()
                && let Ok(meter_bytes) = serde_json::to_vec(&node_meters)
            {
                let _ = unsafe {
                    attributes.setBinary(
                        c"nodeMeters".as_ptr(),
                        meter_bytes.as_ptr().cast(),
                        meter_bytes.len() as u32,
                    )
                };
            }
            if let Ok(net_bytes) = serde_json::to_vec(&self.core.network_status_json()) {
                let _ = unsafe {
                    attributes.setBinary(
                        c"network".as_ptr(),
                        net_bytes.as_ptr().cast(),
                        net_bytes.len() as u32,
                    )
                };
            }
            if let Ok(qual_bytes) = serde_json::to_vec(&self.core.quality_status_json()) {
                let _ = unsafe {
                    attributes.setBinary(
                        c"quality".as_ptr(),
                        qual_bytes.as_ptr().cast(),
                        qual_bytes.len() as u32,
                    )
                };
            }
            return kResultOk;
        }
        if kind == b"manifold.graph.network.configure.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"config".as_ptr(), &mut data, &mut size) }
                != kResultOk
                || data.is_null()
                || size == 0
                || size > 4096
            {
                return kResultFalse;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
            let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
                return kResultFalse;
            };
            let Some(config) = NetworkConfig::from_json(&value) else {
                return kResultFalse;
            };
            let status = self.core.set_network_config(config);
            let Ok(reply) = serde_json::to_vec(&status.to_json()) else {
                return kResultFalse;
            };
            return unsafe {
                attributes.setBinary(
                    c"network".as_ptr(),
                    reply.as_ptr().cast(),
                    reply.len() as u32,
                )
            };
        }
        if kind == b"manifold.graph.network.status.v1" {
            let Ok(reply) = serde_json::to_vec(&self.core.network_status_json()) else {
                return kResultFalse;
            };
            return unsafe {
                attributes.setBinary(
                    c"network".as_ptr(),
                    reply.as_ptr().cast(),
                    reply.len() as u32,
                )
            };
        }
        if kind == b"manifold.graph.quality.set.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"mode".as_ptr(), &mut data, &mut size) } != kResultOk
                || data.is_null()
                || size != 1
            {
                return kResultFalse;
            }
            let mode = QualityMode::from_u8(unsafe { *data.cast::<u8>() });
            self.core.set_quality_mode(mode);
            let Ok(reply) = serde_json::to_vec(&self.core.quality_status_json()) else {
                return kResultFalse;
            };
            return unsafe {
                attributes.setBinary(
                    c"quality".as_ptr(),
                    reply.as_ptr().cast(),
                    reply.len() as u32,
                )
            };
        }
        if kind == b"manifold.graph.mod.set.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"route".as_ptr(), &mut data, &mut size) } != kResultOk
                || data.is_null()
                || size == 0
                || size > 4096
            {
                return kResultFalse;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
            let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
                return kResultFalse;
            };
            let Some(edit) = manifold_plugin_host::editor::ModRouteEdit::from_json(&value) else {
                return kResultFalse;
            };
            return if self.core.apply_mod_route_set(&edit) {
                kResultOk
            } else {
                kResultFalse
            };
        }
        if kind == b"manifold.graph.mod.remove.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"slot".as_ptr(), &mut data, &mut size) } != kResultOk
                || data.is_null()
                || size != 4
            {
                return kResultFalse;
            }
            let slot = u32::from_le_bytes(
                unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 4) }
                    .try_into()
                    .unwrap(),
            );
            return if (slot as usize) < manifold_core::graph::MAX_MOD_ROUTES
                && self.core.apply_mod_route_remove(slot)
            {
                kResultOk
            } else {
                kResultFalse
            };
        }
        if kind == b"manifold.graph.mod.clear.v1" {
            return if self.core.apply_mod_routes_clear() {
                kResultOk
            } else {
                kResultFalse
            };
        }
        if kind == b"manifold.graph.preset.apply.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"index".as_ptr(), &mut data, &mut size) } != kResultOk
                || data.is_null()
                || size != 4
            {
                return kResultFalse;
            }
            let index = u32::from_le_bytes(
                unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 4) }
                    .try_into()
                    .unwrap(),
            ) as usize;
            return if self.apply_preset_by_index(index) {
                kResultOk
            } else {
                kResultFalse
            };
        }
        if kind == b"manifold.graph.node.resource.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"resource".as_ptr(), &mut data, &mut size) }
                != kResultOk
                || data.is_null()
                || size == 0
            {
                return kResultFalse;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
            let Some(upload) =
                manifold_plugin_host::editor::NodeResourceUpload::decode_binary(bytes)
            else {
                return kResultFalse;
            };
            return if self.apply_node_resource(&upload) {
                kResultOk
            } else {
                kResultFalse
            };
        }
        if kind == b"manifold.graph.node.command.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"command".as_ptr(), &mut data, &mut size) }
                != kResultOk
                || data.is_null()
                || size < 12
            {
                return kResultFalse;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
            let mut cur = 0usize;
            let read_u32 = |c: &mut usize| -> Option<u32> {
                let s = bytes.get(*c..*c + 4)?;
                *c += 4;
                Some(u32::from_le_bytes(s.try_into().ok()?))
            };
            let Some(node_count) = read_u32(&mut cur).map(|n| n as usize) else {
                return kResultFalse;
            };
            if node_count == 0 || node_count > 64 {
                return kResultFalse;
            }
            let mut node_ids = Vec::with_capacity(node_count);
            for _ in 0..node_count {
                let Some(id) = read_u32(&mut cur) else {
                    return kResultFalse;
                };
                node_ids.push(id);
            }
            let Some(op) = read_u32(&mut cur) else {
                return kResultFalse;
            };
            let allows_graph_node = (manifold_core::graph_cmd::MOD_REGISTER_SOURCE
                ..=manifold_core::graph_cmd::MOD_SET_TELEMETRY_ACTIVE)
                .contains(&op)
                || (manifold_core::graph_cmd::MORPH_BIND_AXES
                    ..=manifold_core::graph_cmd::MORPH_CLEAR)
                    .contains(&op);
            if node_ids.iter().any(|&id| id == 0 && !allows_graph_node) {
                return kResultFalse;
            }
            let Some(arg_len) = read_u32(&mut cur).map(|n| n as usize) else {
                return kResultFalse;
            };
            if arg_len > manifold_plugin_host::MAX_NODE_CMD_ARGS {
                return kResultFalse;
            }
            let mut args = Vec::with_capacity(arg_len);
            for _ in 0..arg_len {
                let Some(bits) = read_u32(&mut cur) else {
                    return kResultFalse;
                };
                let f = f32::from_bits(bits);
                if !f.is_finite() {
                    return kResultFalse;
                }
                args.push(f);
            }
            if cur != bytes.len() {
                return kResultFalse;
            }
            if op == manifold_core::graph_cmd::MORPH_CLEAR && node_ids.contains(&0) {
                let _ = self.core.clear_persisted_morph_bank();
            } else {
                for node_id in node_ids {
                    if let Some(cmd) =
                        manifold_plugin_host::LiveNodeCommand::apply(u64::from(node_id), op, &args)
                    {
                        let _ = self.core.push_live_node_command(cmd);
                    }
                }
            }
            return kResultOk;
        }
        if kind == b"manifold.graph.capture.start.v1" || kind == b"manifold.graph.capture.bars.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"request".as_ptr(), &mut data, &mut size) }
                != kResultOk
                || data.is_null()
                || size != 12
            {
                return kResultFalse;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 12) };
            let node = u32::from_le_bytes(bytes[..4].try_into().unwrap());
            let window = f64::from_le_bytes(bytes[4..12].try_into().unwrap());
            let accepted = if kind == b"manifold.graph.capture.bars.v1" {
                self.request_capture_bars(node, window)
            } else {
                self.request_capture_seconds(node, window)
            };
            return if accepted { kResultOk } else { kResultFalse };
        }
        if kind == b"manifold.graph.capture.free.arm.v1"
            || kind == b"manifold.graph.capture.free.stop.v1"
        {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"node".as_ptr(), &mut data, &mut size) } != kResultOk
                || data.is_null()
                || size != 4
            {
                return kResultFalse;
            }
            let node = u32::from_le_bytes(
                unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 4) }
                    .try_into()
                    .unwrap(),
            );
            let accepted = if kind == b"manifold.graph.capture.free.arm.v1" {
                self.request_capture_free_arm(node)
            } else {
                self.request_capture_free_stop(node)
            };
            return if accepted { kResultOk } else { kResultFalse };
        }
        if kind == b"manifold.graph.capture.finish.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"instrument".as_ptr(), &mut data, &mut size) }
                != kResultOk
                || data.is_null()
                || size != 4
            {
                return kResultFalse;
            }
            let instrument = u32::from_le_bytes(
                unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 4) }
                    .try_into()
                    .unwrap(),
            );
            let status = match self.finish_capture(instrument, "DAW capture") {
                None => 0_u8,
                Some(false) => 2,
                Some(true) => 1,
            };
            if status == 1 {
                let Some(bytes) = self.capture_state() else {
                    return kResultFalse;
                };
                if unsafe {
                    attributes.setBinary(
                        c"project".as_ptr(),
                        bytes.as_ptr().cast(),
                        bytes.len() as u32,
                    )
                } != kResultOk
                {
                    return kResultFalse;
                }
            }
            return if unsafe {
                attributes.setBinary(c"status".as_ptr(), (&status as *const u8).cast(), 1)
            } == kResultOk
            {
                kResultOk
            } else {
                kResultFalse
            };
        }
        if kind == b"manifold.graph.creator.presentation.v1" {
            let Some(view) = self.creator_presentation() else {
                return kResultFalse;
            };
            let Ok(bytes) = serde_json::to_vec(&view) else {
                return kResultFalse;
            };
            return unsafe {
                attributes.setBinary(
                    c"presentation".as_ptr(),
                    bytes.as_ptr().cast(),
                    bytes.len() as u32,
                )
            };
        }
        if kind == b"manifold.graph.script.call.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"call".as_ptr(), &mut data, &mut size) } != kResultOk
                || data.is_null()
                || !(1..=1024 * 1024).contains(&size)
            {
                return kResultFalse;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
            let Ok(call) = serde_json::from_slice::<serde_json::Value>(bytes) else {
                return kResultFalse;
            };
            let Some(method) = call["method"]
                .as_str()
                .filter(|method| !method.is_empty() && method.len() <= 128)
            else {
                return kResultFalse;
            };
            let Some(args) = call["args"].as_array() else {
                return kResultFalse;
            };
            let Ok(generation) = self.scripted_call(method, args.clone()) else {
                return kResultFalse;
            };
            return unsafe {
                attributes.setBinary(
                    c"generation".as_ptr(),
                    generation.to_le_bytes().as_ptr().cast(),
                    8,
                )
            };
        }
        if kind == b"manifold.graph.script.status.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"generation".as_ptr(), &mut data, &mut size) }
                != kResultOk
                || data.is_null()
                || size != 8
            {
                return kResultFalse;
            }
            let generation = u64::from_le_bytes(
                unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 8) }
                    .try_into()
                    .unwrap(),
            );
            let status = self.scripted_status(generation);
            if status == 1 {
                let Some(project) = self.host_state_bytes() else {
                    return kResultFalse;
                };
                if unsafe {
                    attributes.setBinary(
                        c"project".as_ptr(),
                        project.as_ptr().cast(),
                        project.len() as u32,
                    )
                } != kResultOk
                {
                    return kResultFalse;
                }
            }
            return unsafe {
                attributes.setBinary(c"status".as_ptr(), (&status as *const u8).cast(), 1)
            };
        }
        if kind == b"manifold.graph.route.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"route".as_ptr(), &mut data, &mut size) } != kResultOk
                || data.is_null()
                || size == 0
                || size > 512
            {
                return kResultFalse;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
            let Ok(route) = serde_json::from_slice::<serde_json::Value>(bytes) else {
                return kResultFalse;
            };
            let Some(to) = route["to"].as_u64().and_then(|n| u32::try_from(n).ok()) else {
                return kResultFalse;
            };
            let Some(input) = route["input"].as_str().filter(|s| s.len() <= 32) else {
                return kResultFalse;
            };
            let from = if route["from"].is_null() {
                Some(None)
            } else {
                route["from"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .zip(route["output"].as_str().filter(|s| s.len() <= 32))
                    .map(Some)
            };
            let Some(from) = from else {
                return kResultFalse;
            };
            let Some(generation) = self.request_live_route(to, input, from) else {
                return kResultFalse;
            };
            return unsafe {
                attributes.setBinary(
                    c"generation".as_ptr(),
                    generation.to_le_bytes().as_ptr().cast(),
                    8,
                )
            };
        }
        if kind == b"manifold.graph.route.status.v1" {
            let mut data: *const std::ffi::c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(c"generation".as_ptr(), &mut data, &mut size) }
                != kResultOk
                || data.is_null()
                || size != 8
            {
                return kResultFalse;
            }
            let generation = u64::from_le_bytes(
                unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 8) }
                    .try_into()
                    .unwrap(),
            );
            let status = if self.live_routes.rejected() == generation {
                2_u8
            } else if self.live_routes.accepted() == generation
                && self.published_generation.load(Ordering::Acquire) >= generation
            {
                1_u8
            } else {
                0_u8
            };
            if status == 1 {
                let Some(project) = self.capture_published_state() else {
                    return kResultFalse;
                };
                if unsafe {
                    attributes.setBinary(
                        c"project".as_ptr(),
                        project.as_ptr().cast(),
                        project.len() as u32,
                    )
                } != kResultOk
                {
                    return kResultFalse;
                }
            }
            return unsafe {
                attributes.setBinary(c"status".as_ptr(), (&status as *const u8).cast(), 1)
            };
        }
        if kind != b"manifold.graph.import.v1" {
            return kResultFalse;
        }
        let mut data: *const std::ffi::c_void = std::ptr::null();
        let mut size = 0;
        if unsafe { attributes.getBinary(c"project".as_ptr(), &mut data, &mut size) } != kResultOk
            || data.is_null()
            || size == 0
        {
            return kResultFalse;
        }
        let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
        self.restore_bytes(bytes.to_vec())
    }
}

impl IAudioProcessorTrait for GraphProcessor {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        n_inputs: i32,
        outputs: *mut SpeakerArrangement,
        n_outputs: i32,
    ) -> tresult {
        io_ports::trace(format_args!(
            "setBusArrangements inputs={n_inputs} outputs={n_outputs}"
        ));
        if self.active.load(Ordering::Acquire) {
            return kResultFalse;
        }
        let Ok(mut ports) = self.ports.lock() else {
            return kResultFalse;
        };
        if ports.layout.is_some() {
            if n_inputs < 0
                || n_outputs < 0
                || Some(n_inputs as usize) != ports.count(BusDirections_::kInput as i32)
                || Some(n_outputs as usize) != ports.count(BusDirections_::kOutput as i32)
                || (n_inputs > 0 && inputs.is_null())
                || (n_outputs > 0 && outputs.is_null())
            {
                return kResultFalse;
            }
            let inputs = if n_inputs == 0 {
                &[]
            } else {
                unsafe { std::slice::from_raw_parts(inputs, n_inputs as usize) }
            };
            let outputs = if n_outputs == 0 {
                &[]
            } else {
                unsafe { std::slice::from_raw_parts(outputs, n_outputs as usize) }
            };
            return if ports.negotiate(inputs, outputs) {
                kResultTrue
            } else {
                kResultFalse
            };
        }
        if !(1..=2).contains(&n_inputs)
            || n_outputs != 1
            || inputs.is_null()
            || outputs.is_null()
            || unsafe { *inputs != SpeakerArr::kStereo || *outputs != SpeakerArr::kStereo }
        {
            return kResultFalse;
        }
        let sidechain = if n_inputs == 2 {
            unsafe { *inputs.add(1) }
        } else {
            SpeakerArr::kStereo
        };
        if sidechain != SpeakerArr::kStereo && sidechain != SpeakerArr::kMono {
            return kResultFalse;
        }
        self.sidechain_arrangement
            .store(sidechain, Ordering::Release);
        kResultTrue
    }
    unsafe fn getBusArrangement(
        &self,
        direction: BusDirection,
        index: i32,
        arrangement: *mut SpeakerArrangement,
    ) -> tresult {
        if arrangement.is_null() {
            return kInvalidArgument;
        }
        io_ports::trace(format_args!(
            "getBusArrangement dir={direction} index={index}"
        ));
        let Ok(ports) = self.ports.lock() else {
            return kResultFalse;
        };
        if ports.layout.is_some() {
            return match ports.arrangement(direction, index) {
                Ok(value) => {
                    unsafe { *arrangement = value };
                    kResultOk
                }
                Err(error) => error,
            };
        }
        let value = if direction == BusDirections_::kInput as BusDirection && index == 1 {
            self.sidechain_arrangement.load(Ordering::Acquire)
        } else if index == 0
            && (direction == BusDirections_::kInput as BusDirection
                || direction == BusDirections_::kOutput as BusDirection)
        {
            SpeakerArr::kStereo
        } else {
            return kInvalidArgument;
        };
        unsafe { *arrangement = value };
        kResultOk
    }
    unsafe fn canProcessSampleSize(&self, size: i32) -> tresult {
        if size == SymbolicSampleSizes_::kSample32 as i32 {
            kResultTrue
        } else {
            kResultFalse
        }
    }
    unsafe fn getLatencySamples(&self) -> u32 {
        self.published_latency_samples()
    }
    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        if setup.is_null() || self.active.load(Ordering::Acquire) {
            return kResultFalse;
        }
        let setup = unsafe { &*setup };
        if setup.symbolicSampleSize != SymbolicSampleSizes_::kSample32 as i32
            || !setup.sampleRate.is_finite()
            || !(1_000. ..=768_000.).contains(&setup.sampleRate)
            || !(1..=65_536).contains(&setup.maxSamplesPerBlock)
        {
            return kResultFalse;
        }
        let Ok(mut configuration) = self.configuration.lock() else {
            return kResultFalse;
        };
        *configuration = Some((setup.sampleRate as f32, setup.maxSamplesPerBlock as usize));
        self.core
            .set_offline_rendering(setup.processMode == ProcessModes_::kOffline as i32);
        kResultOk
    }
    unsafe fn setProcessing(&self, state: TBool) -> tresult {
        self.processing.store(state != 0, Ordering::Release);
        if state == 0 {
            self.live_events.cancel_pending();
        }
        kResultOk
    }
    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        if self.audio_poisoned.load(Ordering::Acquire) {
            if !data.is_null() {
                unsafe { clear_vst3_outputs(&mut *data) };
            }
            return kResultFalse;
        }
        let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            self.process_inner(data)
        })) {
            Ok(res) => res,
            Err(_) => {
                self.audio_poisoned.store(true, Ordering::Release);
                kResultFalse
            }
        };
        if result != kResultOk && !data.is_null() {
            unsafe { clear_vst3_outputs(&mut *data) };
        }
        result
    }
    unsafe fn getTailSamples(&self) -> u32 {
        crate::ffi_guard(kInfiniteTail, || {
            if crate::product::exported()
                && let Some(samples) = self.published_tail_samples()
            {
                return samples;
            }
            kInfiniteTail
        })
    }
}

unsafe fn clear_vst3_outputs(data: &mut ProcessData) {
    if data.symbolicSampleSize != SymbolicSampleSizes_::kSample32 as i32
        || data.numSamples <= 0
        || data.numOutputs <= 0
        || data.outputs.is_null()
    {
        return;
    }
    let frames = data.numSamples as usize;
    for bus_idx in 0..data.numOutputs as usize {
        let out_bus = unsafe { &mut *data.outputs.add(bus_idx) };
        let out_ptrs = unsafe { out_bus.__field0.channelBuffers32 };
        if out_ptrs.is_null() || out_bus.numChannels <= 0 {
            continue;
        }
        for ch in 0..out_bus.numChannels as usize {
            let ptr = unsafe { *out_ptrs.add(ch) };
            if !ptr.is_null() {
                unsafe { std::ptr::write_bytes(ptr, 0, frames) };
            }
        }
    }
}

impl GraphProcessor {
    unsafe fn process_inner(&self, data: *mut ProcessData) -> tresult {
        if data.is_null()
            || !self.active.load(Ordering::Acquire)
            || self.awaiting_io_restart.load(Ordering::Acquire)
        {
            return kResultFalse;
        }
        let data = unsafe { &mut *data };
        if data.symbolicSampleSize != SymbolicSampleSizes_::kSample32 as i32 || data.numSamples < 0
        {
            return kResultFalse;
        }
        let pointer = self.current.load(Ordering::Acquire);
        if pointer.is_null() {
            return kResultFalse;
        }
        let current = unsafe { &*pointer };
        let frames = data.numSamples as usize;
        if frames > current.max_frames {
            return kResultFalse;
        }
        let has_io = frames > 0 && current.prepared.processor.io_layout().is_some();
        if has_io {
            let Some(channels) = (unsafe { io_ports::Channels::read(data, &current.extra.layout) })
            else {
                return kResultFalse;
            };
            if current
                .io_buffers
                .as_ref()
                .unwrap()
                .validate_buffers(&channels, &channels, frames)
                .is_err()
            {
                return kResultFalse;
            }
        }
        self.publish_pending();
        let pointer = self.current.load(Ordering::Acquire);
        if pointer.is_null() {
            return kResultFalse;
        }
        let runtime = unsafe { &mut *pointer };
        let block_start = std::time::Instant::now();
        let quality_mode = self.core.quality_mode();
        if runtime.prepared.processor.quality_mode() != quality_mode {
            runtime.prepared.processor.set_quality_mode(quality_mode);
        }
        let offline = self.core.is_offline_rendering();
        if runtime.prepared.processor.is_offline_rendering() != offline {
            runtime.prepared.processor.set_offline_rendering(offline);
        }
        self.core
            .set_effective_quality_tier(runtime.prepared.processor.effective_quality_tier());
        let _ = self.core.apply_pending_mod_preset(runtime);
        let _ = self.core.drain_live_node_commands(runtime);
        let network_changed = self.core.drain_network_parameters(runtime);
        while self.core.pop_network_host_event().is_some() {}
        if let Some((generation, accepted)) =
            self.live_routes.apply(&mut runtime.prepared.processor)
            && accepted
        {
            self.record_published_runtime_meta(runtime);
            self.published_generation
                .store(generation, Ordering::Release);
        }
        if let Some((generation, accepted)) =
            self.live_parameters.apply(&mut runtime.prepared.processor)
            && accepted
        {
            self.publish_snapshot(runtime);
            self.published_generation
                .store(generation, Ordering::Release);
        }
        let mut transport_state = manifold_core::TransportState::inactive();
        if !data.processContext.is_null() {
            let context = unsafe { &*data.processContext };
            let has_tempo = context.state & TEMPO_VALID != 0
                && context.tempo.is_finite()
                && context.tempo > 0.0;
            let has_tsig = context.state & TSIG_VALID != 0
                && context.timeSigNumerator > 0
                && context.timeSigDenominator > 0;
            let has_ppq = context.state & PPQ_VALID != 0 && context.projectTimeMusic.is_finite();
            let has_bar = context.state & BAR_VALID != 0 && context.barPositionMusic.is_finite();
            if has_tempo && has_tsig {
                self.bar_clock.publish(
                    runtime.sample_rate,
                    context.tempo,
                    context.timeSigNumerator,
                    context.timeSigDenominator,
                );
            } else {
                self.bar_clock.clear();
            }
            transport_state = manifold_core::TransportState {
                playing: context.state & PLAYING_FLAG != 0,
                tempo_bpm: if has_tempo { context.tempo } else { 120.0 },
                ppq_position: if has_ppq {
                    context.projectTimeMusic
                } else {
                    0.0
                },
                bar_start_ppq: if has_bar {
                    context.barPositionMusic
                } else {
                    0.0
                },
                time_sig_num: if has_tsig {
                    context.timeSigNumerator as u16
                } else {
                    4
                },
                time_sig_den: if has_tsig {
                    context.timeSigDenominator as u16
                } else {
                    4
                },
                valid: has_tempo || has_ppq,
            };
        } else {
            self.bar_clock.clear();
        }
        if !(transport_state.valid && transport_state.playing)
            && let Some(link_ts) = self.core.link_transport_state()
        {
            transport_state = link_ts;
            if link_ts.valid && link_ts.tempo_bpm.is_finite() && link_ts.tempo_bpm > 0.0 {
                self.bar_clock.publish(
                    runtime.sample_rate,
                    link_ts.tempo_bpm,
                    i32::from(link_ts.time_sig_num.max(1)),
                    i32::from(link_ts.time_sig_den.max(1)),
                );
            }
        }
        runtime.prepared.processor.set_transport(transport_state);

        if let Some(worker) = runtime.capture_worker.as_mut() {
            worker.service(&mut runtime.prepared.processor);
        }
        let frames = data.numSamples as usize;
        runtime.events.clear();
        let mut program = None;
        if !unsafe {
            collect_automation(
                data.inputParameterChanges,
                frames,
                runtime,
                &self.bypassed,
                &mut program,
            )
        } || !unsafe { collect_events(data.inputEvents, frames, runtime) }
        {
            return kResultFalse;
        }
        if let Some(index) = program {
            let _ = self.core.apply_mod_preset_on_audio(runtime, index as usize);
        }
        let changed = !runtime.automation.is_empty()
            || runtime.automation_has_value
            || program.is_some()
            || network_changed;
        let bypassed_now = self.bypassed.load(Ordering::Acquire);
        let dry =
            bypassed_now && runtime.extra.bypass_mix >= 1.0 && runtime.extra.bypass_latency == 0;
        if frames == 0 || dry {
            if (frames == 0 || changed)
                && runtime
                    .prepared
                    .processor
                    .flush_host_automation(&runtime.automation)
                    .is_err()
            {
                return kResultFalse;
            }
            if changed {
                self.publish_snapshot_with_program(runtime, program);
            }
            if frames != 0 {
                unsafe { passthrough_bypass_audio(data, frames) };
            }
            return kResultOk;
        }
        let need_bypass_stage =
            bypassed_now || runtime.extra.bypass_mix > 0.0 || runtime.extra.bypass_latency > 0;
        if need_bypass_stage && frames <= runtime.extra.bypass_dry_l.len() {
            let main_in = unsafe { audio_bus(data.inputs, data.numInputs, 0, true) };
            for frame in 0..frames {
                let (in_l, in_r) = match main_in {
                    Some([l, r]) => {
                        let lv = if l.is_null() {
                            0.0
                        } else {
                            unsafe { *l.add(frame) }
                        };
                        let rv = if r.is_null() {
                            lv
                        } else {
                            unsafe { *r.add(frame) }
                        };
                        (lv, rv)
                    }
                    None => (0.0, 0.0),
                };
                runtime.extra.bypass_dry_l[frame] = in_l;
                runtime.extra.bypass_dry_r[frame] = in_r;
            }
        }
        self.core.drain_gui_midi(runtime);
        let scripted_event =
            self.live_events
                .merge(&runtime.prepared.processor, &mut runtime.events, frames);
        let rendered = if has_io {
            // Publication retains the bus shape. Borrow only the adopted
            // runtime's mapping; never retain a view into a retired runtime.
            let Some(channels) = (unsafe { io_ports::Channels::read(data, &runtime.extra.layout) })
            else {
                return kResultFalse;
            };
            let Some(io_buffers) = runtime.io_buffers.as_mut() else {
                return kResultFalse;
            };
            unsafe {
                io_buffers.render_buffers(
                    &mut runtime.prepared.processor,
                    &channels,
                    &channels,
                    frames,
                    &runtime.events,
                    &runtime.automation,
                )
            }
        } else {
            let Some(main) = (unsafe { audio_bus(data.inputs, data.numInputs, 0, false) }) else {
                return kResultFalse;
            };
            let sidechain = if self.sidechain_active.load(Ordering::Acquire) {
                let Some(bus) = (unsafe { audio_bus(data.inputs, data.numInputs, 1, true) }) else {
                    return kResultFalse;
                };
                bus
            } else {
                [null_mut(), null_mut()]
            };
            let Some(output) = (unsafe { audio_bus(data.outputs, data.numOutputs, 0, false) })
            else {
                return kResultFalse;
            };
            unsafe {
                runtime.buffers.render(
                    &mut runtime.prepared.processor,
                    RawHostBlock {
                        frames,
                        main: [main[0].cast_const(), main[1].cast_const()],
                        sidechain: [sidechain[0].cast_const(), sidechain[1].cast_const()],
                        output,
                        events: &runtime.events,
                        automation: &runtime.automation,
                    },
                )
            }
        };
        if let Some(command) = scripted_event {
            self.live_events.complete(command, rendered.is_ok());
        }
        if rendered.is_err() {
            return kResultFalse;
        }
        // Maintain PDC-aligned dry delay ring and clickless 5 ms bypass crossfade
        // across both legacy stereo and explicit `IoLayout` bus configurations.
        if need_bypass_stage
            && frames <= runtime.extra.bypass_dry_l.len()
            && let Some(main_out) = unsafe { audio_bus(data.outputs, data.numOutputs, 0, false) }
        {
            let extra = &mut runtime.extra;
            let cap = extra.bypass_delay_l.len();
            let lat = extra.bypass_latency;
            let target_mix = if bypassed_now { 1.0f32 } else { 0.0f32 };
            let step = extra.bypass_step;
            let start_mix = extra.bypass_mix;
            let mut mix = start_mix;
            let mut write = extra.bypass_write;
            for frame in 0..frames {
                let in_l = extra.bypass_dry_l[frame];
                let in_r = extra.bypass_dry_r[frame];
                let (dry_l, dry_r) = if lat > 0 && cap > 1 {
                    let read = if write >= lat {
                        write - lat
                    } else {
                        write + cap - lat
                    };
                    let dl = extra.bypass_delay_l[read];
                    let dr = extra.bypass_delay_r[read];
                    extra.bypass_delay_l[write] = in_l;
                    extra.bypass_delay_r[write] = in_r;
                    write += 1;
                    if write == cap {
                        write = 0;
                    }
                    (dl, dr)
                } else {
                    (in_l, in_r)
                };
                if mix < target_mix {
                    mix = (mix + step).min(target_mix);
                } else if mix > target_mix {
                    mix = (mix - step).max(target_mix);
                }
                if mix > 0.0 {
                    if !main_out[0].is_null() {
                        let wet_l = unsafe { *main_out[0].add(frame) };
                        unsafe { *main_out[0].add(frame) = wet_l * (1.0 - mix) + dry_l * mix };
                    }
                    if !main_out[1].is_null() {
                        let wet_r = unsafe { *main_out[1].add(frame) };
                        unsafe { *main_out[1].add(frame) = wet_r * (1.0 - mix) + dry_r * mix };
                    }
                }
            }
            // Fade any auxiliary output buses (`bus_idx >= 1`) smoothly alongside bus 0.
            if data.numOutputs > 1 && !data.outputs.is_null() && (start_mix > 0.0 || mix > 0.0) {
                for bus_idx in 1..data.numOutputs as usize {
                    let out_bus = unsafe { &mut *data.outputs.add(bus_idx) };
                    let out_ptrs = unsafe { out_bus.__field0.channelBuffers32 };
                    if out_ptrs.is_null() || out_bus.numChannels <= 0 {
                        continue;
                    }
                    for ch in 0..out_bus.numChannels as usize {
                        let dst = unsafe { *out_ptrs.add(ch) };
                        if dst.is_null() {
                            continue;
                        }
                        let mut m = start_mix;
                        for frame in 0..frames {
                            if m < target_mix {
                                m = (m + step).min(target_mix);
                            } else if m > target_mix {
                                m = (m - step).max(target_mix);
                            }
                            if m > 0.0 {
                                let wet = unsafe { *dst.add(frame) };
                                unsafe { *dst.add(frame) = wet * (1.0 - m) };
                            }
                        }
                    }
                }
            }
            extra.bypass_mix = mix;
            extra.bypass_write = write;
        }
        if !data.outputEvents.is_null() && !runtime.midi_out_nodes.is_empty() {
            unsafe { emit_vst3_midi_output_events(data.outputEvents, runtime) };
        }
        self.core.service_audio_telemetry(runtime, frames);
        let _ = self
            .core
            .record_audio_block_timing(runtime, block_start.elapsed(), frames);
        if let Some(worker) = runtime.loop_worker.as_mut() {
            worker.service(&runtime.prepared.processor);
        }
        if changed {
            self.publish_snapshot_with_program(runtime, program);
        }
        if data.numOutputs > 0 && !data.outputs.is_null() {
            for i in 0..data.numOutputs as usize {
                unsafe { (*data.outputs.add(i)).silenceFlags = 0 };
            }
        }
        kResultOk
    }
}

impl IProcessContextRequirementsTrait for GraphProcessor {
    unsafe fn getProcessContextRequirements(&self) -> u32 {
        TRANSPORT_REQUEST
    }
}

/// Null or absent bus channels are silence/discarded output; one sidechain
/// channel is allowed, and the host's scratch is copied before output writes.
unsafe fn audio_bus(
    buses: *mut AudioBusBuffers,
    count: i32,
    index: i32,
    mono_allowed: bool,
) -> Option<[*mut f32; 2]> {
    if !(0..=2).contains(&count) || (count > 0 && buses.is_null()) {
        return None;
    }
    if index >= count {
        return Some([null_mut(), null_mut()]);
    }
    let bus = unsafe { &*buses.add(index as usize) };
    if bus.numChannels != 2 && !(mono_allowed && bus.numChannels == 1) {
        return None;
    }
    let pointers = unsafe { bus.__field0.channelBuffers32 };
    if pointers.is_null() {
        return Some([null_mut(), null_mut()]);
    }
    let left = unsafe { *pointers };
    let right = if bus.numChannels == 2 {
        unsafe { *pointers.add(1) }
    } else {
        null_mut()
    };
    Some([left, right])
}

unsafe fn passthrough_bypass_audio(data: &ProcessData, frames: usize) {
    if data.outputs.is_null() || data.numOutputs <= 0 {
        return;
    }
    for bus_idx in 0..data.numOutputs as usize {
        let out_bus = unsafe { &mut *data.outputs.add(bus_idx) };
        let out_ptrs = unsafe { out_bus.__field0.channelBuffers32 };
        if out_ptrs.is_null() || out_bus.numChannels <= 0 {
            continue;
        }
        let in_bus = if !data.inputs.is_null() && bus_idx < data.numInputs.max(0) as usize {
            Some(unsafe { &*data.inputs.add(bus_idx) })
        } else {
            None
        };
        for ch in 0..out_bus.numChannels as usize {
            let dst = unsafe { *out_ptrs.add(ch) };
            if dst.is_null() {
                continue;
            }
            let copied = in_bus.is_some_and(|ib| {
                let in_ptrs = unsafe { ib.__field0.channelBuffers32 };
                if !in_ptrs.is_null() && ch < ib.numChannels.max(0) as usize {
                    let src = unsafe { *in_ptrs.add(ch) };
                    if !src.is_null() {
                        if src != dst {
                            unsafe { std::ptr::copy_nonoverlapping(src, dst, frames) };
                        }
                        return true;
                    }
                }
                false
            });
            if !copied {
                unsafe { std::slice::from_raw_parts_mut(dst, frames).fill(0.0) };
            }
        }
        out_bus.silenceFlags = 0;
    }
}

unsafe fn collect_automation(
    changes: *mut IParameterChanges,
    frames: usize,
    runtime: &mut Runtime,
    bypassed: &AtomicBool,
    program: &mut Option<u32>,
) -> bool {
    runtime.automation.clear();
    runtime.automation_has_value = false;
    let Some(changes) = (unsafe { ComRef::from_raw(changes) }) else {
        return true;
    };
    let count = unsafe { changes.getParameterCount() };
    if count < 0 {
        return false;
    }
    for index in 0..count {
        let Some(queue) = (unsafe { ComRef::from_raw(changes.getParameterData(index)) }) else {
            return false;
        };
        let id = unsafe { queue.getParameterId() };
        if id == BYPASS_PARAM_ID {
            let count = unsafe { queue.getPointCount() };
            if count > 0 {
                let mut offset = 0_i32;
                let mut normalized = 0_f64;
                if unsafe { queue.getPoint(count - 1, &mut offset, &mut normalized) } == kResultOk
                    && normalized.is_finite()
                {
                    bypassed.store(normalized >= 0.5, Ordering::Release);
                }
            }
            continue;
        }
        if id == PROGRAM_CHANGE_PARAM_ID {
            let count = unsafe { queue.getPointCount() };
            if count > 0 && !runtime.extra.presets.is_empty() {
                let mut offset = 0_i32;
                let mut normalized = 0_f64;
                if unsafe { queue.getPoint(count - 1, &mut offset, &mut normalized) } == kResultOk
                    && normalized.is_finite()
                {
                    let len = runtime.extra.presets.len();
                    let preset_idx = if len <= 1 {
                        0
                    } else {
                        (normalized.clamp(0.0, 1.0) * (len - 1) as f64)
                            .round()
                            .clamp(0.0, (len - 1) as f64) as usize
                    };
                    let clamp_offset = if frames > 0 {
                        (offset.max(0) as usize).min(frames - 1)
                    } else {
                        0
                    };
                    for &(param_id, norm) in &runtime.extra.presets[preset_idx] {
                        let slot = (param_id as u32)
                            .checked_sub(HOST_SLOT_BASE)
                            .map(|value| value as usize);
                        if let Some(slot) = slot
                            && runtime.slot_indices.get(&slot).copied().flatten().is_none()
                        {
                            if runtime.slot_descriptors.contains_key(&slot) {
                                runtime.values.write_slot(slot, norm);
                                runtime.automation_has_value = true;
                            }
                        } else if runtime.automation.len() < MAX_MESSAGES {
                            runtime.automation.push(TimedAutomation {
                                offset: clamp_offset,
                                id: param_id,
                                normalized: norm,
                            });
                        }
                    }
                    *program = Some(preset_idx as u32);
                }
            }
            continue;
        }
        if let Some((bus, _)) = crate::graph_contract::decode_midi_param(id, 0.0) {
            let Some(&node) = runtime.midi_nodes.get(bus) else {
                continue;
            };
            let count = unsafe { queue.getPointCount() };
            if count < 0 || count as usize > MAX_MESSAGES.saturating_sub(runtime.events.len()) {
                return false;
            }
            for point in 0..count {
                let mut offset = 0_i32;
                let mut normalized = 0_f64;
                if unsafe { queue.getPoint(point, &mut offset, &mut normalized) } != kResultOk
                    || offset < 0
                    || (frames > 0 && offset as usize >= frames)
                    || (frames == 0 && offset != 0)
                    || !normalized.is_finite()
                {
                    return false;
                }
                if let Some((_, kind)) = crate::graph_contract::decode_midi_param(id, normalized) {
                    runtime.events.push(TimedEvent {
                        offset: offset as usize,
                        node,
                        kind,
                    });
                }
            }
            continue;
        }
        let Some(slot) = id.checked_sub(HOST_SLOT_BASE).map(|slot| slot as usize) else {
            continue;
        };
        let compiled = runtime.slot_indices.get(&slot).copied().flatten().is_some();
        if !compiled && !runtime.slot_descriptors.contains_key(&slot) {
            continue;
        }
        let count = unsafe { queue.getPointCount() };
        if count < 0 || (compiled && count as usize > MAX_MESSAGES - runtime.automation.len()) {
            return false;
        }
        let mut last_pruned = None;
        for point in 0..count {
            let mut offset = 0_i32;
            let mut normalized = 0_f64;
            if unsafe { queue.getPoint(point, &mut offset, &mut normalized) } != kResultOk
                || offset < 0
                || (frames > 0 && offset as usize >= frames)
                || (frames == 0 && offset != 0)
                || !normalized.is_finite()
                || !(0. ..=1.).contains(&normalized)
            {
                return false;
            }
            if compiled {
                runtime.automation.push(TimedAutomation {
                    offset: offset as usize,
                    id: u64::from(id),
                    normalized: normalized as f32,
                });
            } else {
                last_pruned = Some(normalized as f32);
            }
        }
        if let Some(value) = last_pruned {
            runtime.values.write_slot(slot, value);
            runtime.automation_has_value = true;
        }
    }
    stable_offset_sort(&mut runtime.automation, |point| point.offset);
    true
}

unsafe fn collect_events(events: *mut IEventList, frames: usize, runtime: &mut Runtime) -> bool {
    if runtime.midi_nodes.is_empty() {
        return true;
    }
    let Some(events) = (unsafe { ComRef::from_raw(events) }) else {
        stable_offset_sort(&mut runtime.events, |event| event.offset);
        return true;
    };
    let count = unsafe { events.getEventCount() };
    if count < 0 || count as usize > MAX_MESSAGES.saturating_sub(runtime.events.len()) {
        return false;
    }
    for index in 0..count {
        let mut event: Event = unsafe { std::mem::zeroed() };
        if unsafe { events.getEvent(index, &mut event) } != kResultOk
            || event.sampleOffset < 0
            || event.sampleOffset as usize >= frames
        {
            return false;
        }
        if event.busIndex < 0 {
            continue;
        }
        let Some(&node) = runtime.midi_nodes.get(event.busIndex as usize) else {
            continue;
        };
        let kind = match event.r#type as i32 {
            x if x == Event_::EventTypes_::kNoteOnEvent as i32 => {
                let note = unsafe { event.__field0.noteOn };
                if !(0..=15).contains(&note.channel)
                    || !(0..=127).contains(&note.pitch)
                    || !note.velocity.is_finite()
                    || !(0. ..=1.).contains(&note.velocity)
                {
                    return false;
                }
                let channel = note.channel as u8;
                let pitch = note.pitch as u8;
                match (note.noteId >= 0, note.velocity == 0.0) {
                    (true, false) => EventKind::NoteOnId {
                        channel,
                        note: pitch,
                        note_id: note.noteId,
                        velocity: note.velocity,
                    },
                    (true, true) => EventKind::NoteOffId {
                        channel,
                        note: pitch,
                        note_id: note.noteId,
                    },
                    (false, false) => EventKind::NoteOn {
                        channel,
                        note: pitch,
                        velocity: ((note.velocity * 127.0).round() as u8).max(1),
                    },
                    (false, true) => EventKind::NoteOff {
                        channel,
                        note: pitch,
                    },
                }
            }
            x if x == Event_::EventTypes_::kNoteOffEvent as i32 => {
                let note = unsafe { event.__field0.noteOff };
                if !(0..=15).contains(&note.channel) || !(0..=127).contains(&note.pitch) {
                    return false;
                }
                if note.noteId >= 0 {
                    EventKind::NoteOffId {
                        channel: note.channel as u8,
                        note: note.pitch as u8,
                        note_id: note.noteId,
                    }
                } else {
                    EventKind::NoteOff {
                        channel: note.channel as u8,
                        note: note.pitch as u8,
                    }
                }
            }
            x if x == Event_::EventTypes_::kPolyPressureEvent as i32 => {
                let poly = unsafe { event.__field0.polyPressure };
                if !(0..=15).contains(&poly.channel)
                    || !(0..=127).contains(&poly.pitch)
                    || !poly.pressure.is_finite()
                {
                    return false;
                }
                if poly.noteId >= 0 {
                    EventKind::NoteExpressionId {
                        channel: poly.channel as u8,
                        note: poly.pitch as u8,
                        note_id: poly.noteId,
                        expression_id: manifold_core::events::note_expression::PRESSURE,
                        value: f64::from(poly.pressure.clamp(0.0, 1.0)),
                    }
                } else {
                    EventKind::PolyPressure {
                        channel: poly.channel as u8,
                        note: poly.pitch as u8,
                        pressure: (poly.pressure.clamp(0.0, 1.0) * 127.0).round() as u8,
                    }
                }
            }
            x if x == Event_::EventTypes_::kNoteExpressionValueEvent as i32 => {
                let expr = unsafe { event.__field0.noteExpressionValue };
                if !expr.value.is_finite() {
                    return false;
                }
                // Map VST3 standard NoteExpressionTypeIDs (0=Volume, 1=Pan, 2=Tuning,
                // 3=Vibrato, 4=Expression, 5=Brightness) directly to Manifold/CLAP IDs.
                let (expression_id, mapped_value) = match expr.typeId {
                    0 => (
                        manifold_core::events::note_expression::VOLUME,
                        expr.value * 4.0,
                    ),
                    1 => (manifold_core::events::note_expression::PAN, expr.value),
                    2 => (
                        manifold_core::events::note_expression::TUNING,
                        (expr.value - 0.5) * 240.0,
                    ),
                    3 => (manifold_core::events::note_expression::VIBRATO, expr.value),
                    4 => (
                        manifold_core::events::note_expression::EXPRESSION,
                        expr.value,
                    ),
                    5 => (
                        manifold_core::events::note_expression::BRIGHTNESS,
                        expr.value,
                    ),
                    _ => continue,
                };
                // VST3 supplies an occurrence ID, not a key. Resolve it at
                // the owning router/voice instead of projecting it via a
                // global fixed-size key lookup shared by all input buses.
                if expr.noteId >= 0 {
                    EventKind::NoteExpressionId {
                        channel: 255,
                        note: 255,
                        note_id: expr.noteId,
                        expression_id,
                        value: mapped_value,
                    }
                } else if expr.noteId == -1 {
                    EventKind::NoteExpression {
                        channel: 255,
                        note: 255,
                        expression_id,
                        value: mapped_value,
                    }
                } else {
                    continue;
                }
            }
            _ => continue,
        };
        runtime.events.push(TimedEvent {
            offset: event.sampleOffset as usize,
            node,
            kind,
        });
    }
    stable_offset_sort(&mut runtime.events, |event| event.offset);
    true
}

unsafe fn emit_vst3_midi_output_events(out: *mut IEventList, runtime: &Runtime) {
    let Some(out) = (unsafe { ComRef::from_raw(out) }) else {
        return;
    };
    for event in runtime.prepared.processor.midi_output_events() {
        let Some(bus_index) = runtime
            .midi_out_nodes
            .iter()
            .position(|&id| id == event.node)
        else {
            continue;
        };
        let mut vst_event: Event = unsafe { std::mem::zeroed() };
        vst_event.busIndex = bus_index as i32;
        vst_event.sampleOffset = event.offset as i32;
        match event.kind {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => {
                vst_event.r#type = Event_::EventTypes_::kNoteOnEvent as u16;
                vst_event.__field0.noteOn = NoteOnEvent {
                    channel: i16::from(channel & 0x0F),
                    pitch: i16::from(note & 0x7F),
                    tuning: 0.0,
                    velocity: f32::from(velocity & 0x7F) / 127.0,
                    length: 0,
                    noteId: -1,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                velocity,
            } => {
                vst_event.r#type = Event_::EventTypes_::kNoteOnEvent as u16;
                vst_event.__field0.noteOn = NoteOnEvent {
                    channel: i16::from(channel & 0x0F),
                    pitch: i16::from(note & 0x7F),
                    tuning: 0.0,
                    velocity: if velocity.is_finite() {
                        velocity.clamp(0.0, 1.0)
                    } else {
                        0.0
                    },
                    length: 0,
                    noteId: note_id,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            EventKind::NoteOff { channel, note } => {
                vst_event.r#type = Event_::EventTypes_::kNoteOffEvent as u16;
                vst_event.__field0.noteOff = NoteOffEvent {
                    channel: i16::from(channel & 0x0F),
                    pitch: i16::from(note & 0x7F),
                    velocity: 0.0,
                    noteId: -1,
                    tuning: 0.0,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            EventKind::NoteOffId {
                channel,
                note,
                note_id,
            } => {
                vst_event.r#type = Event_::EventTypes_::kNoteOffEvent as u16;
                vst_event.__field0.noteOff = NoteOffEvent {
                    channel: i16::from(channel & 0x0F),
                    pitch: i16::from(note & 0x7F),
                    velocity: 0.0,
                    noteId: note_id,
                    tuning: 0.0,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            EventKind::Panic => {
                vst_event.r#type = Event_::EventTypes_::kLegacyMIDICCOutEvent as u16;
                vst_event.__field0.midiCCOut = LegacyMIDICCOutEvent {
                    controlNumber: 120, // All Sound Off
                    channel: 0,
                    value: 0,
                    value2: 0,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            EventKind::AllNotesOff => {
                vst_event.r#type = Event_::EventTypes_::kLegacyMIDICCOutEvent as u16;
                vst_event.__field0.midiCCOut = LegacyMIDICCOutEvent {
                    controlNumber: 123, // All Notes Off
                    channel: 0,
                    value: 0,
                    value2: 0,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            EventKind::PolyPressure {
                channel,
                note,
                pressure,
            } => {
                vst_event.r#type = Event_::EventTypes_::kPolyPressureEvent as u16;
                vst_event.__field0.polyPressure = PolyPressureEvent {
                    channel: i16::from(channel & 0x0F),
                    pitch: i16::from(note & 0x7F),
                    pressure: f32::from(pressure & 0x7F) / 127.0,
                    noteId: -1,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            EventKind::ControlChange {
                channel,
                controller,
                value,
            } => {
                vst_event.r#type = Event_::EventTypes_::kLegacyMIDICCOutEvent as u16;
                vst_event.__field0.midiCCOut = LegacyMIDICCOutEvent {
                    controlNumber: controller & 0x7F,
                    channel: (channel & 0x0F) as i8,
                    value: (value & 0x7F) as i8,
                    value2: 0,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            EventKind::ChannelPressure { channel, pressure } => {
                vst_event.r#type = Event_::EventTypes_::kLegacyMIDICCOutEvent as u16;
                vst_event.__field0.midiCCOut = LegacyMIDICCOutEvent {
                    controlNumber: 128, // kAfterTouch
                    channel: (channel & 0x0F) as i8,
                    value: (pressure & 0x7F) as i8,
                    value2: 0,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            EventKind::PitchBend { channel, value } => {
                let v = value & 0x3FFF;
                vst_event.r#type = Event_::EventTypes_::kLegacyMIDICCOutEvent as u16;
                vst_event.__field0.midiCCOut = LegacyMIDICCOutEvent {
                    controlNumber: 129, // kPitchBend
                    channel: (channel & 0x0F) as i8,
                    value: (v & 0x7F) as i8,
                    value2: ((v >> 7) & 0x7F) as i8,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            EventKind::NoteExpressionId {
                channel,
                note,
                note_id,
                expression_id: manifold_core::events::note_expression::PRESSURE,
                value,
            } if channel < 16 && note < 128 => {
                vst_event.r#type = Event_::EventTypes_::kPolyPressureEvent as u16;
                vst_event.__field0.polyPressure = PolyPressureEvent {
                    channel: i16::from(channel),
                    pitch: i16::from(note),
                    pressure: value.clamp(0.0, 1.0) as f32,
                    noteId: note_id,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            EventKind::NoteExpressionId {
                note,
                expression_id,
                value,
                ..
            }
            | EventKind::NoteExpression {
                note,
                expression_id,
                value,
                ..
            } => {
                let (type_id, norm) = match expression_id {
                    manifold_core::events::note_expression::VOLUME => {
                        (0, (value / 4.0).clamp(0.0, 1.0))
                    }
                    manifold_core::events::note_expression::PAN => (1, value.clamp(0.0, 1.0)),
                    manifold_core::events::note_expression::TUNING => {
                        (2, (value / 240.0 + 0.5).clamp(0.0, 1.0))
                    }
                    manifold_core::events::note_expression::VIBRATO => (3, value.clamp(0.0, 1.0)),
                    manifold_core::events::note_expression::EXPRESSION => {
                        (4, value.clamp(0.0, 1.0))
                    }
                    manifold_core::events::note_expression::BRIGHTNESS => {
                        (5, value.clamp(0.0, 1.0))
                    }
                    _ => continue,
                };
                vst_event.r#type = Event_::EventTypes_::kNoteExpressionValueEvent as u16;
                vst_event.__field0.noteExpressionValue = NoteExpressionValueEvent {
                    typeId: type_id,
                    noteId: match event.kind {
                        EventKind::NoteExpressionId { note_id, .. } => note_id,
                        _ if note <= 127 => i32::from(note),
                        _ => -1,
                    },
                    value: norm,
                };
                unsafe { out.addEvent(&mut vst_event) };
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "graph_processor_tests.rs"]
mod tests;
