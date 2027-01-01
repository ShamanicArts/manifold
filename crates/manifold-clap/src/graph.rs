//! CLAP graph adapter. Project parsing and runtime replacement happen off the
//! audio callback, which only uses prepared, bounded storage.

use std::cell::UnsafeCell;
use std::collections::BTreeMap;
use std::ffi::{CStr, c_char, c_void};
use std::ops::Deref;
use std::ptr::{self, null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
use crate::graph_gui::{GuiMessage, GuiMessageKind, GuiState};
use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::events::{
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_MIDI, CLAP_EVENT_NOTE_CHOKE, CLAP_EVENT_NOTE_EXPRESSION,
    CLAP_EVENT_NOTE_OFF, CLAP_EVENT_NOTE_ON, CLAP_EVENT_PARAM_GESTURE_BEGIN,
    CLAP_EVENT_PARAM_GESTURE_END, CLAP_EVENT_PARAM_MOD, CLAP_EVENT_PARAM_VALUE,
    CLAP_TRANSPORT_HAS_BEATS_TIMELINE, CLAP_TRANSPORT_HAS_TEMPO, CLAP_TRANSPORT_HAS_TIME_SIGNATURE,
    CLAP_TRANSPORT_IS_PLAYING, clap_event_header, clap_event_midi, clap_event_note,
    clap_event_note_expression, clap_event_param_gesture, clap_event_param_mod,
    clap_event_param_value, clap_input_events, clap_output_events,
};
use clap_sys::ext::audio_ports::{
    CLAP_AUDIO_PORT_IS_MAIN, CLAP_EXT_AUDIO_PORTS, CLAP_PORT_STEREO, clap_audio_port_info,
    clap_plugin_audio_ports,
};
use clap_sys::ext::latency::{CLAP_EXT_LATENCY, clap_host_latency, clap_plugin_latency};
use clap_sys::ext::note_ports::{
    CLAP_EXT_NOTE_PORTS, CLAP_NOTE_DIALECT_CLAP, CLAP_NOTE_DIALECT_MIDI,
    CLAP_NOTE_DIALECT_MIDI_MPE, clap_note_port_info, clap_plugin_note_ports,
};
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, CLAP_PARAM_CLEAR_ALL, CLAP_PARAM_IS_AUTOMATABLE, CLAP_PARAM_IS_HIDDEN,
    CLAP_PARAM_IS_MODULATABLE, CLAP_PARAM_IS_MODULATABLE_PER_NOTE_ID, CLAP_PARAM_IS_READONLY,
    CLAP_PARAM_IS_STEPPED, CLAP_PARAM_RESCAN_ALL, CLAP_PARAM_RESCAN_INFO, CLAP_PARAM_RESCAN_TEXT,
    CLAP_PARAM_RESCAN_VALUES, clap_host_params, clap_param_info, clap_plugin_params,
};
use clap_sys::ext::preset_load::{
    CLAP_EXT_PRESET_LOAD, CLAP_EXT_PRESET_LOAD_COMPAT, clap_plugin_preset_load,
};
use clap_sys::ext::render::{
    CLAP_EXT_RENDER, CLAP_RENDER_OFFLINE, CLAP_RENDER_REALTIME, clap_plugin_render,
    clap_plugin_render_mode,
};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_plugin_state};
use clap_sys::ext::tail::{CLAP_EXT_TAIL, clap_plugin_tail};
use clap_sys::fixedpoint::CLAP_BEATTIME_FACTOR;
use clap_sys::host::clap_host;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::process::{
    CLAP_PROCESS_CONTINUE, CLAP_PROCESS_ERROR, clap_process, clap_process_status,
};
use clap_sys::stream::{clap_istream, clap_ostream};
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::host_buffers::RawHostBlock;
#[path = "graph_io.rs"]
mod io_ports;
use manifold_native::host_values::ValueBank;
use manifold_native::parameters::{
    HOST_SLOT_BASE, HostParameter, HostParameterDisplay, HostSlots, HostSurface, TimedAutomation,
    host_parameter_displays, host_slots, normalized_host_values,
};
use manifold_native::project::NativeProject;
#[cfg(feature = "scripting")]
use manifold_plugin_host::InstalledScript;
use manifold_plugin_host::{
    GraphHost, GraphRuntime, MAX_AUTOMATION, MAX_NOTES, PackageUpdate, ProductMeta, StateSnapshot,
    attach_capture_worker, build_presentation as shared_build_presentation,
};
use manifold_project_js::package::ProjectPackage;
#[cfg(feature = "scripting")]
use manifold_project_js::worker::ProjectScriptWorker;

fn default_graph() -> &'static [u8] {
    crate::product::default_graph()
}
#[derive(Clone, Copy)]
struct PendingPolyMod {
    param_index: usize,
    note_id: i32,
    delta_physical: f32,
}

const MAX_TRACKED_VOICES: usize = 64;
/// Capacity held back from non-release MIDI/expression event bursts so
/// NoteOff, AllNotesOff, and Panic events in the same block are never dropped.
const NOTE_RELEASE_RESERVE: usize = 64;
const _: () = assert!(MAX_NOTES > NOTE_RELEASE_RESERVE);

pub(crate) struct ClapRuntimeExtra {
    pending_note_ons: Vec<(u8, u8, i32)>,
    pending_poly_mods: Vec<PendingPolyMod>,
    voice_last_note_id: [i32; MAX_TRACKED_VOICES],
}

impl ClapRuntimeExtra {
    fn new() -> Self {
        Self {
            pending_note_ons: Vec::with_capacity(MAX_NOTES),
            pending_poly_mods: Vec::with_capacity(MAX_AUTOMATION),
            voice_last_note_id: [-1; MAX_TRACKED_VOICES],
        }
    }
}

type Runtime = GraphRuntime<ClapRuntimeExtra>;

pub(crate) struct Instance {
    pub plugin: clap_plugin,
    pub(super) host: *const clap_host,
    core: GraphHost<ClapRuntimeExtra>,
    audio_poisoned: AtomicBool,
    awaiting_parameter_restart: AtomicBool,
    parameter_rescan: AtomicU32,
    ports: Mutex<io_ports::PortLayout>,
    displays: Mutex<BTreeMap<usize, HostParameterDisplay>>,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    presentation: Mutex<serde_json::Value>,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub(super) gui: GuiState,
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    gui_retry: UnsafeCell<Option<GuiMessage>>,
}

impl Deref for Instance {
    type Target = GraphHost<ClapRuntimeExtra>;
    fn deref(&self) -> &Self::Target {
        &self.core
    }
}

// CLAP serializes processing for an instance. The control mutex serializes
// host lifecycle and editor project changes; the audio callback owns the
// published runtime while active.
unsafe impl Sync for Instance {}

fn slots(project: &NativeProject) -> HostSlots {
    host_slots(
        project,
        HostSurface::for_product(crate::product::exported()),
    )
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn build_presentation(bytes: &[u8], project: &NativeProject) -> Option<serde_json::Value> {
    shared_build_presentation(bytes, project, crate::product::exported())
}

impl Instance {
    pub(crate) fn new(
        host: *const clap_host,
        descriptor: *const clap_plugin_descriptor,
    ) -> Box<Self> {
        let product = ProductMeta {
            name: crate::product::name(),
            id: crate::product::id(),
            exported: crate::product::exported(),
        };
        let (core, parsed, descriptors, _bank) = GraphHost::new(default_graph(), product, 1);
        core.set_editor_definition(crate::product::editor());
        if let Some(dir) = manifold_plugin_host::editor::discover_full_ui_dir(
            crate::PLUGIN_PATH.get().map(std::path::PathBuf::as_path),
        ) {
            core.set_full_ui_dir(Some(dir));
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        let presentation =
            build_presentation(default_graph(), &parsed).expect("authored graph presentation");
        let displays = host_parameter_displays(&parsed, &descriptors);
        let mut value = Box::new(Self {
            plugin: clap_plugin {
                desc: descriptor,
                plugin_data: null_mut(),
                init: Some(init),
                destroy: Some(destroy),
                activate: Some(activate),
                deactivate: Some(deactivate),
                start_processing: Some(start),
                stop_processing: Some(stop),
                reset: Some(reset),
                process: Some(process),
                get_extension: Some(extension),
                on_main_thread: Some(main_thread),
            },
            host,
            core,
            audio_poisoned: AtomicBool::new(false),
            awaiting_parameter_restart: AtomicBool::new(false),
            parameter_rescan: AtomicU32::new(0),
            ports: Mutex::new(
                io_ports::PortLayout::new(parsed.io_layout()).expect("default layout"),
            ),
            displays: Mutex::new(displays),
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            presentation: Mutex::new(presentation),
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            gui: GuiState::new(),
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            gui_retry: UnsafeCell::new(None),
        });
        value.plugin.plugin_data = &mut *value as *mut Instance as *mut c_void;
        if crate::product::exported() {
            assert!(
                value.restore(crate::product::default_package().to_vec()),
                "exported project load"
            );
        }
        value
    }

    fn prepare(
        &self,
        bytes: &[u8],
        rate: f32,
        max: usize,
        values: Arc<ValueBank>,
    ) -> Option<Box<Runtime>> {
        self.core
            .prepare_runtime(bytes, rate, max, values, ClapRuntimeExtra::new(), |_| true)
    }

    fn snapshot(&self, runtime: &Runtime) {
        self.core.publish_snapshot(runtime);
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        self.gui.request_refresh(self.host);
    }

    pub(super) fn state_bytes(&self) -> Option<Vec<u8>> {
        if self.awaiting_parameter_restart.load(Ordering::Acquire) {
            return self.core.published_state_bytes();
        }
        self.core.current_state_bytes()
    }

    pub(super) fn apply_preset(&self, index: Option<usize>, name: Option<&str>) -> bool {
        let Ok(state) = self.state.lock().map(|s| s.clone()) else {
            return false;
        };
        let Ok(project) = NativeProject::parse_with_registry(&state, self.core.registry()) else {
            return false;
        };
        let resolved = index.filter(|&i| i < project.presets().len()).or_else(|| {
            let target = name?;
            project
                .presets()
                .iter()
                .position(|p| p.name == target)
                .or_else(|| {
                    let lower = target.to_ascii_lowercase();
                    project
                        .presets()
                        .iter()
                        .position(|p| p.name.to_ascii_lowercase() == lower)
                })
        });
        let Some(preset_idx) = resolved else {
            return false;
        };
        let Some(edits) = project.preset_host_values(
            preset_idx,
            HostSurface::for_product(crate::product::exported()),
        ) else {
            return false;
        };
        let has_pooled_resources = !project.resolve_preset_resources(preset_idx).is_empty();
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
            if !project.patch_document_with_preset(&mut doc, preset_idx) {
                return false;
            }
            let Ok(updated) = serde_json::to_vec(&doc) else {
                return false;
            };
            if !self.restore_locked(updated, true, false, PackageUpdate::Preserve) {
                return false;
            }
        } else {
            if let Ok(bank) = self.values.lock() {
                for &(slot, norm) in &edits {
                    bank.write_slot(slot, norm as f32);
                }
            }
            if let Some(routes) = project.preset_mod_routes_by_index(preset_idx) {
                let _ = self
                    .core
                    .apply_preset_mod_routes_to_state(preset_idx, routes);
            }
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            for (slot, norm) in edits {
                let id = HOST_SLOT_BASE + slot as u32;
                let _ = self.gui.events.push(GuiMessage {
                    kind: GuiMessageKind::Value,
                    id,
                    value: norm as f32,
                });
            }
            crate::graph_gui::request_flush(self.host);
            self.gui.request_refresh(self.host);
        }
        self.request_parameter_rescan(CLAP_PARAM_RESCAN_VALUES);
        true
    }

    pub(super) fn apply_node_resource(
        &self,
        upload: &manifold_plugin_host::editor::NodeResourceUpload,
    ) -> bool {
        if upload.slot == 0
            && upload.kind == manifold_core::resource::MORPH_BANK
            && upload.node_ids.len() == 1
            && upload.node_ids[0] == 0
        {
            let ok = self.core.install_morph_bank_from_resource(upload);
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            if ok {
                self.gui.request_refresh(self.host);
            }
            return ok;
        }
        let Ok(_control) = self.control.lock() else {
            return false;
        };
        let Some(current) = self.core.current_state_bytes() else {
            return false;
        };
        let Some(updated) =
            GraphHost::<ClapRuntimeExtra>::patch_node_resource_bytes(&current, upload)
        else {
            return false;
        };
        let ok = self.restore_locked(updated, true, false, PackageUpdate::Preserve);
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if ok {
            self.gui.request_refresh(self.host);
        }
        ok
    }

    pub(super) fn clear_persisted_morph_bank(&self) -> bool {
        self.core.clear_persisted_morph_bank()
    }

    pub(super) fn finish_capture(&self, instrument: u32, label: &str) -> Option<bool> {
        self.core.finish_capture(
            instrument,
            label,
            || self.state_bytes(),
            |bytes| self.restore_locked(bytes, true, false, PackageUpdate::Preserve),
        )
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub(super) fn presentation(&self) -> Option<serde_json::Value> {
        let _control = self.control.lock().ok()?;
        let published_bytes = self.core.published_state_bytes()?;
        let published: serde_json::Value = serde_json::from_slice(&published_bytes).ok()?;
        let (morph_editor_meta, morph_bank_slots) =
            GraphHost::<()>::morph_editor_state_from_bytes(&published_bytes);
        let view = self.presentation.lock().ok()?;
        let mut document = view.clone();
        document["connections"] = published["signal"]["connections"].clone();
        if let Some(modulation) = published.get("modulation") {
            document["modulation"] = modulation.clone();
        }
        if let Some(presets) = published.get("presets") {
            document["presets"] = presets.clone();
        }
        if let Some(instances) = published.get("instances") {
            document["instances"] = instances.clone();
        }
        document["morphBankSlots"] = serde_json::json!(morph_bank_slots);
        document["morphEditorMeta"] = morph_editor_meta.unwrap_or(serde_json::Value::Null);
        document["editorState"] = self.core.editor_state_json();
        let values = self.values.lock().ok()?.read_all();
        for control in document["controls"].as_array_mut()? {
            let id = u32::try_from(control["id"].as_u64()?).ok()?;
            let slot = id.checked_sub(HOST_SLOT_BASE)? as usize;
            control["normalized"] = serde_json::Value::from(*values.get(&slot)?);
        }
        document["analysis"] = self.core.analysis_json();
        if let Some(mod_telemetry) = self.core.mod_telemetry_json() {
            document["modTelemetry"] = mod_telemetry;
        }
        if let Some(morph_telemetry) = self.core.morph_telemetry_json() {
            document["morph"] = morph_telemetry;
        }
        if let Some(node_meters) = self.core.node_meters_json() {
            document["nodeMeters"] = node_meters;
        }
        document["network"] = self.core.network_status_json();
        document["quality"] = self.core.quality_status_json();
        Some(document)
    }

    pub(super) fn set_editor_state(
        &self,
        state: serde_json::Value,
        merge: bool,
    ) -> Result<serde_json::Value, &'static str> {
        self.core.set_editor_state(state, merge)
    }

    pub(super) fn restore(&self, bytes: Vec<u8>) -> bool {
        let Some(bytes) = manifold_plugin_host::verify_and_strip_state_product_id(
            bytes,
            crate::product::exported(),
            crate::product::id(),
            crate::product::default_package(),
        ) else {
            return false;
        };
        if serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .is_some_and(|document| document["format"] == "manifold.package")
        {
            return self.restore_package(&bytes);
        }
        let Ok(mut script) = self.script.lock() else {
            return false;
        };
        let Ok(_control) = self.control.lock() else {
            return false;
        };
        if !self.restore_locked(bytes, false, true, PackageUpdate::Replace(None)) {
            return false;
        }
        *script = None;
        true
    }

    fn restore_package(&self, bytes: &[u8]) -> bool {
        let Ok(package) = ProjectPackage::parse_with_registry(bytes, self.core.registry()) else {
            return false;
        };
        #[cfg(feature = "scripting")]
        let worker = match ProjectScriptWorker::start_with_registry(
            package.bundle.clone(),
            package.state().to_vec(),
            Arc::clone(self.core.registry()),
        ) {
            Ok(worker) => worker,
            Err(_) => return false,
        };
        let Ok(mut script) = self.script.lock() else {
            return false;
        };
        let Ok(_control) = self.control.lock() else {
            return false;
        };
        let state = package.state().to_vec();
        let package_arc = Arc::new(package);
        if !self.restore_locked(
            state,
            false,
            true,
            PackageUpdate::Replace(Some(Arc::clone(&package_arc))),
        ) {
            return false;
        }
        #[cfg(feature = "scripting")]
        {
            *script = Some(InstalledScript {
                package: Some(package_arc),
                worker,
                parameter_baseline: Vec::new(),
                ready_generation: self.next_generation.load(Ordering::Acquire) - 1,
                in_flight: None,
                last_completed: None,
                call_generation: None,
            });
        }
        #[cfg(not(feature = "scripting"))]
        {
            *script = None;
        }
        true
    }

    fn replace_graph_from_script(&self, document: Vec<u8>, baseline: &[u8]) -> bool {
        let Ok(_control) = self.control.lock() else {
            return false;
        };
        self.restore_locked_with_parameter_baseline(
            document,
            false,
            true,
            PackageUpdate::Preserve,
            Some(baseline),
        )
    }

    pub(super) fn scripted_set_path(&self, path: &str, value: f64) -> Result<u64, &'static str> {
        self.core
            .scripted_set_path(path, value, false, &|doc, base| {
                self.replace_graph_from_script(doc, base)
            })
    }

    pub(super) fn scripted_call(
        &self,
        method: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<u64, &'static str> {
        self.core.scripted_call(method, args, false, &|doc, base| {
            self.replace_graph_from_script(doc, base)
        })
    }

    pub(super) fn scripted_finish(&self) -> Option<bool> {
        self.core.scripted_finish(false, false, &|doc, base| {
            self.replace_graph_from_script(doc, base)
        })
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    pub(super) fn creator_presentation(&self) -> Option<serde_json::Value> {
        self.core.creator_presentation(false, false, &|doc, base| {
            self.replace_graph_from_script(doc, base)
        })
    }

    pub(super) fn scripted_status(&self, generation: u64) -> u32 {
        self.core
            .scripted_status(generation, false, false, false, &|doc, base| {
                self.replace_graph_from_script(doc, base)
            }) as u32
    }

    fn host_state_bytes(&self) -> Option<Vec<u8>> {
        self.core
            .host_state_bytes(false, false, &|doc, base| {
                self.replace_graph_from_script(doc, base)
            })
            .map(|bytes| {
                manifold_plugin_host::stamp_state_product_id(
                    bytes,
                    crate::product::exported(),
                    crate::product::id(),
                )
            })
    }

    pub(super) fn request_live_route(
        &self,
        to: u32,
        input: &str,
        from: Option<(u32, &str)>,
    ) -> Option<u64> {
        self.core.request_live_route(to, input, from, false)
    }

    pub(super) fn live_route_status(&self, generation: u64) -> Option<bool> {
        self.core.live_route_status(generation, false)
    }

    fn restore_locked(
        &self,
        bytes: Vec<u8>,
        preserve_capture_history: bool,
        notify_host: bool,
        package_update: PackageUpdate,
    ) -> bool {
        self.restore_locked_with_parameter_baseline(
            bytes,
            preserve_capture_history,
            notify_host,
            package_update,
            None,
        )
    }

    fn restore_locked_with_parameter_baseline(
        &self,
        bytes: Vec<u8>,
        preserve_capture_history: bool,
        notify_host: bool,
        package_update: PackageUpdate,
        parameter_baseline: Option<&[u8]>,
    ) -> bool {
        self.core.recover_rejected_live_edits();
        let Ok(project) = self.core.parse_project(&bytes) else {
            return false;
        };
        if !manifold_native::parameters::host_ids_fit(
            &project,
            HostSurface::for_product(crate::product::exported()),
            u32::MAX - 1,
        ) {
            return false;
        }
        let Some(next_ports) = io_ports::PortLayout::new(project.io_layout()) else {
            return false;
        };
        let port_flags = {
            let Ok(current) = self.ports.lock() else {
                return false;
            };
            if self.active.load(Ordering::Acquire) && !current.same_shape(&next_ports) {
                io_ports::trace(format_args!("restore rejected active shape change"));
                return false;
            }
            current.changes(&next_ports)
        };
        if !self.accepts_port_changes(port_flags) {
            return false;
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        let Some(presentation) = build_presentation(&bytes, &project) else {
            return false;
        };
        let descriptors = slots(&project);
        let displays = host_parameter_displays(&project, &descriptors);
        let Ok(current) = self.descriptors.lock() else {
            return false;
        };
        let Ok(current_displays) = self.displays.lock() else {
            return false;
        };
        let surface_changed = !descriptors.keys().eq(current.keys())
            || crate::product::exported()
                && descriptors.iter().any(|(slot, next)| {
                    next.map(|p| (p.min, p.max, p.discrete))
                        != current
                            .get(slot)
                            .copied()
                            .flatten()
                            .map(|p| (p.min, p.max, p.discrete))
                        || displays.get(slot).map(|d| (d.default_value, d.poly))
                            != current_displays
                                .get(slot)
                                .map(|d| (d.default_value, d.poly))
                });
        drop(current_displays);
        drop(current);
        let restart = !self.host.is_null()
            && self.active.load(Ordering::Acquire)
            && (surface_changed || self.awaiting_parameter_restart.load(Ordering::Acquire));
        if restart && unsafe { (*self.host).request_restart.is_none() } {
            return false;
        }
        let bank = Arc::new(ValueBank::from_slots(normalized_host_values(&descriptors)));
        self.retire_old();
        let config = self.configuration.lock().ok().and_then(|value| *value);
        let prepared = if let Some((rate, max)) = config {
            let Some(mut value) = self.prepare(&bytes, rate, max, Arc::clone(&bank)) else {
                return false;
            };
            if let Some(baseline) = parameter_baseline
                && value.prepared.plan_parameter_inheritance(baseline).is_err()
            {
                return false;
            }
            value.preserve_capture_history = preserve_capture_history;
            let Ok(capture) = attach_capture_worker(&mut value, &bytes) else {
                return false;
            };
            Some((value, capture))
        } else {
            None
        };
        let Ok(mut ports) = self.ports.lock() else {
            return false;
        };
        let Ok(mut state) = self.state.lock() else {
            return false;
        };
        let Ok(mut bound) = self.descriptors.lock() else {
            return false;
        };
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        let Ok(mut view) = self.presentation.lock() else {
            return false;
        };
        let Ok(mut publication) = self.publication.lock() else {
            return false;
        };
        publication.acknowledge(self.published_generation.load(Ordering::Acquire));
        if publication.has_live_edit() {
            return false;
        }
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        let state_bytes = Arc::new(bytes);
        let snapshot = StateSnapshot {
            bytes: Arc::clone(&state_bytes),
            descriptors: descriptors.clone(),
            values: Arc::clone(&bank),
            capture_mailbox: prepared.as_ref().and_then(|(_, capture)| capture.clone()),
            loop_cache: prepared.as_ref().and_then(|(runtime, _)| {
                runtime.loop_mailbox.as_ref().map(|mailbox| mailbox.cache())
            }),
            package: match package_update {
                PackageUpdate::Preserve => publication.committed.package.clone(),
                PackageUpdate::Replace(package) => package,
            },
        };
        *ports = next_ports;
        *state = state_bytes;
        self.core.clear_mod_preset_state();
        if !restart {
            *bound = descriptors;
            if let Ok(mut d) = self.displays.lock() {
                *d = displays;
            }
            if let Ok(mut v) = self.values.lock() {
                *v = bank;
            }
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            *view = presentation;
        }
        if restart {
            self.awaiting_parameter_restart
                .store(true, Ordering::Release);
        }
        if let Some((mut prepared, _)) = prepared {
            prepared.generation = generation;
            publication.staged.push((generation, snapshot));
            let previous = self.pending.swap(Box::into_raw(prepared), Ordering::AcqRel);
            if !previous.is_null() {
                publication
                    .staged
                    .retain(|(id, _)| *id != unsafe { (*previous).generation });
                unsafe { drop(Box::from_raw(previous)) };
            }
        } else {
            publication.committed = snapshot;
            publication.staged.clear();
            self.published_generation
                .store(generation, Ordering::Release);
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        drop(view);
        drop(bound);
        drop(state);
        drop(publication);
        drop(ports);
        if self.core.network_status().active {
            self.core.sync_network_parameters();
        }
        self.notify_port_changes(port_flags);
        if restart {
            unsafe {
                if let Some(request_restart) = (*self.host).request_restart {
                    request_restart(self.host);
                }
            }
        } else if notify_host {
            self.request_parameter_rescan(if self.active.load(Ordering::Acquire) {
                CLAP_PARAM_RESCAN_VALUES | CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_TEXT
            } else {
                CLAP_PARAM_RESCAN_ALL
            });
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if notify_host {
            self.gui.request_refresh(self.host);
        }
        true
    }

    fn request_parameter_rescan(&self, flags: u32) {
        if self.host.is_null() {
            return;
        }
        self.parameter_rescan.fetch_or(flags, Ordering::Release);
        if let Some(callback) = unsafe { (*self.host).request_callback } {
            unsafe { callback(self.host) };
        }
    }

    fn rescan_parameters_on_main_thread(&self) {
        if self.host.is_null() {
            return;
        }
        let flags = self.parameter_rescan.swap(0, Ordering::AcqRel);
        if flags == 0 {
            return;
        }
        if self.active.load(Ordering::Acquire) && flags & CLAP_PARAM_RESCAN_ALL != 0 {
            self.parameter_rescan.fetch_or(flags, Ordering::Release);
            return;
        }
        if let Some(get) = unsafe { (*self.host).get_extension } {
            let extension = unsafe { get(self.host, CLAP_EXT_PARAMS.as_ptr()) };
            if let Some(params) = unsafe { (extension as *const clap_host_params).as_ref() }
                && let Some(rescan) = params.rescan
            {
                unsafe { rescan(self.host, flags) };
            }
        }
    }

    fn deactivate(&self) {
        let Ok(_control) = self.control.lock() else {
            return;
        };
        self.deactivate_locked();
    }

    fn deactivate_locked(&self) {
        self.core.deactivate_locked(|_| {
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            self.gui.request_refresh(self.host);
        });
        if let Ok(mut config) = self.configuration.lock() {
            *config = None;
        }
        if self
            .awaiting_parameter_restart
            .swap(false, Ordering::AcqRel)
        {
            let publication = self
                .publication
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            let previous = std::mem::replace(
                &mut *self
                    .descriptors
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner()),
                publication.committed.descriptors.clone(),
            );
            *self
                .values
                .lock()
                .unwrap_or_else(|poison| poison.into_inner()) =
                Arc::clone(&publication.committed.values);
            if let Ok(project) = self
                .core
                .parse_project(publication.committed.bytes.as_slice())
            {
                *self
                    .displays
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner()) =
                    host_parameter_displays(&project, &publication.committed.descriptors);
            }
            let removed: Vec<_> = previous
                .keys()
                .filter(|slot| !publication.committed.descriptors.contains_key(slot))
                .copied()
                .collect();
            drop(publication);
            if !self.host.is_null()
                && let Some(get) = unsafe { (*self.host).get_extension }
            {
                let extension = unsafe { get(self.host, CLAP_EXT_PARAMS.as_ptr()) };
                if let Some(params) = unsafe { (extension as *const clap_host_params).as_ref() }
                    && let Some(clear) = params.clear
                {
                    for slot in removed {
                        unsafe {
                            clear(
                                self.host,
                                HOST_SLOT_BASE + slot as u32,
                                CLAP_PARAM_CLEAR_ALL,
                            );
                        }
                    }
                }
            }
            self.parameter_rescan
                .fetch_or(CLAP_PARAM_RESCAN_ALL, Ordering::Release);
            self.rescan_parameters_on_main_thread();
        }
    }

    fn publish(&self) {
        let blocked = self.awaiting_parameter_restart.load(Ordering::Acquire);
        self.core.publish_pending(
            blocked,
            |_| {
                #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
                self.gui.request_refresh(self.host);
            },
            || {
                if !self.host.is_null()
                    && let Some(callback) = unsafe { (*self.host).request_callback }
                {
                    unsafe { callback(self.host) };
                }
            },
        );
    }
}

pub(super) unsafe fn get<'a>(plugin: *const clap_plugin) -> Option<&'a Instance> {
    if plugin.is_null() {
        return None;
    }
    let data = unsafe { (*plugin).plugin_data as *const Instance };
    if data.is_null() {
        None
    } else {
        Some(unsafe { &*data })
    }
}
unsafe extern "C" fn init(plugin: *const clap_plugin) -> bool {
    crate::ffi_guard(false, || unsafe { get(plugin).is_some() })
}
unsafe extern "C" fn destroy(plugin: *const clap_plugin) {
    crate::ffi_guard_void(|| {
        if let Some(instance) = unsafe { get(plugin) } {
            instance.core.editor_open.store(false, Ordering::Release);
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            instance.gui.stop();
            instance.deactivate();
            unsafe { drop(Box::from_raw(instance as *const Instance as *mut Instance)) };
        }
    });
}
unsafe extern "C" fn activate(plugin: *const clap_plugin, rate: f64, _min: u32, max: u32) -> bool {
    crate::ffi_guard(false, || unsafe { activate_inner(plugin, rate, max) })
}
unsafe fn activate_inner(plugin: *const clap_plugin, rate: f64, max: u32) -> bool {
    let Some(instance) = (unsafe { get(plugin) }) else {
        return false;
    };
    io_ports::trace(format_args!("activate rate={rate} max={max}"));
    let Ok(_control) = instance.control.lock() else {
        return false;
    };
    if !rate.is_finite()
        || !(1_000. ..=768_000.).contains(&rate)
        || max == 0
        || max > 65_536
        || instance.active.load(Ordering::Acquire)
    {
        return false;
    }
    instance.rescan_parameters_on_main_thread();
    let Some(state) = instance.state_bytes() else {
        return false;
    };
    let Ok(bank) = instance.values.lock().map(|bank| Arc::clone(&bank)) else {
        return false;
    };
    let Some(mut runtime) = instance.prepare(&state, rate as f32, max as usize, bank) else {
        return false;
    };
    runtime.generation = instance.published_generation.load(Ordering::Acquire);
    let Ok(capture) = attach_capture_worker(&mut runtime, &state) else {
        return false;
    };
    if let Ok(mut publication) = instance.publication.lock() {
        publication.acknowledge(runtime.generation);
        publication.committed.capture_mailbox = capture;
        publication.committed.loop_cache =
            runtime.loop_mailbox.as_ref().map(|mailbox| mailbox.cache());
    } else {
        return false;
    }
    instance.record_published_runtime_meta_control(&runtime);
    instance
        .core
        .pending_mod_preset
        .store(-1, Ordering::Release);
    instance.latency_changed.store(false, Ordering::Release);
    instance.snapshot(&runtime);
    instance
        .current
        .store(Box::into_raw(runtime), Ordering::Release);
    if let Ok(mut config) = instance.configuration.lock() {
        *config = Some((rate as f32, max as usize));
    } else {
        instance.deactivate_locked();
        return false;
    }
    instance.active.store(true, Ordering::Release);
    instance.audio_poisoned.store(false, Ordering::Release);
    true
}
unsafe extern "C" fn deactivate(plugin: *const clap_plugin) {
    crate::ffi_guard_void(|| {
        if let Some(instance) = unsafe { get(plugin) } {
            io_ports::trace(format_args!("deactivate"));
            instance.deactivate()
        }
    });
}
unsafe extern "C" fn start(plugin: *const clap_plugin) -> bool {
    crate::ffi_guard(false, || {
        unsafe { get(plugin) }.is_some_and(|instance| {
            let active = instance.active.load(Ordering::Acquire);
            instance.processing.store(active, Ordering::Release);
            active
        })
    })
}
unsafe extern "C" fn stop(plugin: *const clap_plugin) {
    crate::ffi_guard_void(|| {
        if let Some(instance) = unsafe { get(plugin) } {
            instance.processing.store(false, Ordering::Release);
            instance.live_events.cancel_pending();
        }
    });
}
unsafe extern "C" fn reset(plugin: *const clap_plugin) {
    crate::ffi_guard_void(|| {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return;
        };
        instance.audio_poisoned.store(false, Ordering::Release);
        let pointer = instance.current.load(Ordering::Acquire);
        if pointer.is_null() {
            return;
        }
        // CLAP calls reset while process is stopped; the prepared runtime belongs
        // to this audio thread. Keep project state, bindings, and host values.
        let runtime = unsafe { &mut *pointer };
        if let Some(worker) = runtime.capture_worker.as_mut() {
            worker.service(&mut runtime.prepared.processor);
        }
        runtime.prepared.processor.reset_processing();
        if let Some(worker) = runtime.loop_worker.as_mut() {
            worker.service(&runtime.prepared.processor);
        }
        runtime.events.clear();
        runtime.automation.clear();
        runtime.extra.pending_note_ons.clear();
        runtime.extra.pending_poly_mods.clear();
        runtime.extra.voice_last_note_id.fill(-1);
    });
}
unsafe extern "C" fn main_thread(plugin: *const clap_plugin) {
    crate::ffi_guard_void(|| {
        if let Some(instance) = unsafe { get(plugin) } {
            instance.retire_old();
            instance.rescan_parameters_on_main_thread();
            if instance.latency_changed.swap(false, Ordering::AcqRel)
                && !instance.host.is_null()
                && let Some(get_ext) = unsafe { (*instance.host).get_extension }
            {
                let ext = unsafe { get_ext(instance.host, CLAP_EXT_LATENCY.as_ptr()) };
                if !ext.is_null() {
                    let host_latency = unsafe { &*(ext as *const clap_host_latency) };
                    if let Some(changed) = host_latency.changed {
                        unsafe { changed(instance.host) };
                    }
                }
            }
            instance.scripted_finish();
            #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
            instance.gui.main_thread(instance);
        }
    });
}

#[repr(C)]
struct ClapProjectScript {
    set_path:
        Option<unsafe extern "C" fn(*const clap_plugin, *const c_char, f64, *mut u64) -> bool>,
    status: Option<unsafe extern "C" fn(*const clap_plugin, u64) -> u32>,
    call_json: Option<
        unsafe extern "C" fn(*const clap_plugin, *const c_char, *const u8, usize, *mut u64) -> bool,
    >,
}

unsafe extern "C" fn script_set_path(
    plugin: *const clap_plugin,
    path: *const c_char,
    value: f64,
    generation: *mut u64,
) -> bool {
    crate::ffi_guard(false, || {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return false;
        };
        if path.is_null() || generation.is_null() {
            return false;
        }
        let Ok(path) = (unsafe { CStr::from_ptr(path) }).to_str() else {
            return false;
        };
        if path.len() > 512 {
            return false;
        }
        let Ok(published) = instance.scripted_set_path(path, value) else {
            return false;
        };
        unsafe {
            *generation = published;
        }
        true
    })
}

unsafe extern "C" fn script_status(plugin: *const clap_plugin, generation: u64) -> u32 {
    crate::ffi_guard(2, || {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return 2;
        };
        instance.scripted_status(generation)
    })
}

unsafe extern "C" fn script_call_json(
    plugin: *const clap_plugin,
    method: *const c_char,
    args_json: *const u8,
    args_len: usize,
    generation: *mut u64,
) -> bool {
    crate::ffi_guard(false, || {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return false;
        };
        if method.is_null() || args_json.is_null() || generation.is_null() || args_len > 64 * 1024 {
            return false;
        }
        let Ok(method) = (unsafe { CStr::from_ptr(method) }).to_str() else {
            return false;
        };
        if method.is_empty() || method.len() > 128 {
            return false;
        }
        let bytes = unsafe { std::slice::from_raw_parts(args_json, args_len) };
        let Ok(args) = serde_json::from_slice::<Vec<serde_json::Value>>(bytes) else {
            return false;
        };
        let Ok(published) = instance.scripted_call(method, args) else {
            return false;
        };
        unsafe {
            *generation = published;
        }
        true
    })
}

static PROJECT_SCRIPT: ClapProjectScript = ClapProjectScript {
    set_path: Some(script_set_path),
    status: Some(script_status),
    call_json: Some(script_call_json),
};

unsafe extern "C" fn extension(_plugin: *const clap_plugin, id: *const c_char) -> *const c_void {
    crate::ffi_guard(null(), || {
        if id.is_null() {
            return null();
        }
        let id = unsafe { CStr::from_ptr(id) };
        if id == c"manifold.project.script.v1" {
            return &PROJECT_SCRIPT as *const _ as *const c_void;
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        if id == clap_sys::ext::gui::CLAP_EXT_GUI {
            return &crate::graph_gui::GUI as *const _ as *const c_void;
        }
        if id == clap_sys::ext::audio_ports_config::CLAP_EXT_AUDIO_PORTS_CONFIG {
            return &io_ports::CONFIG as *const _ as *const c_void;
        }
        if id == clap_sys::ext::audio_ports_config::CLAP_EXT_AUDIO_PORTS_CONFIG_INFO
            || id == clap_sys::ext::audio_ports_config::CLAP_EXT_AUDIO_PORTS_CONFIG_INFO_COMPAT
        {
            return &io_ports::CONFIG_INFO as *const _ as *const c_void;
        }
        if id == CLAP_EXT_AUDIO_PORTS {
            &AUDIO_PORTS as *const _ as *const c_void
        } else if id == CLAP_EXT_NOTE_PORTS {
            &NOTE_PORTS as *const _ as *const c_void
        } else if id == CLAP_EXT_PARAMS {
            &PARAMS as *const _ as *const c_void
        } else if id == CLAP_EXT_STATE {
            &STATE as *const _ as *const c_void
        } else if id == CLAP_EXT_TAIL {
            &TAIL as *const _ as *const c_void
        } else if id == CLAP_EXT_LATENCY {
            &LATENCY as *const _ as *const c_void
        } else if id == CLAP_EXT_RENDER {
            &RENDER as *const _ as *const c_void
        } else if id == CLAP_EXT_PRESET_LOAD || id == CLAP_EXT_PRESET_LOAD_COMPAT {
            &PRESET_LOAD as *const _ as *const c_void
        } else {
            null()
        }
    })
}

unsafe extern "C" fn render_has_hard_realtime_requirement(_plugin: *const clap_plugin) -> bool {
    false
}

unsafe extern "C" fn render_set(plugin: *const clap_plugin, mode: clap_plugin_render_mode) -> bool {
    crate::ffi_guard(false, || {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return false;
        };
        match mode {
            CLAP_RENDER_REALTIME => {
                instance.core.set_offline_rendering(false);
                true
            }
            CLAP_RENDER_OFFLINE => {
                instance.core.set_offline_rendering(true);
                true
            }
            _ => false,
        }
    })
}

static RENDER: clap_plugin_render = clap_plugin_render {
    has_hard_realtime_requirement: Some(render_has_hard_realtime_requirement),
    set: Some(render_set),
};

unsafe extern "C" fn preset_from_location(
    plugin: *const clap_plugin,
    _location_kind: u32,
    _location: *const c_char,
    load_key: *const c_char,
) -> bool {
    crate::ffi_guard(false, || {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return false;
        };
        if load_key.is_null() {
            return false;
        }
        let Ok(key) = unsafe { CStr::from_ptr(load_key) }.to_str() else {
            return false;
        };
        let parsed_index = key.parse::<usize>().ok();
        instance.apply_preset(parsed_index, Some(key))
    })
}

static PRESET_LOAD: clap_plugin_preset_load = clap_plugin_preset_load {
    from_location: Some(preset_from_location),
};

unsafe extern "C" fn latency_get(plugin: *const clap_plugin) -> u32 {
    crate::ffi_guard(0, || {
        unsafe { get(plugin) }.map_or(0, |instance| instance.published_latency_samples())
    })
}

static LATENCY: clap_plugin_latency = clap_plugin_latency {
    get: Some(latency_get),
};

/// Studio graphs can add a free-running generator or looper live, so they
/// report infinite tail (`>= INT32_MAX`). Exported plug-ins report their real
/// graph-derived tail (0 / PDC samples for stateless FX, finite decay for
/// delays/reverbs, infinite only when generators/loopers/feedback exist).
unsafe extern "C" fn tail(plugin: *const clap_plugin) -> u32 {
    crate::ffi_guard(i32::MAX as u32, || {
        if crate::product::exported()
            && let Some(instance) = (unsafe { get(plugin) })
            && let Some(samples) = instance.published_tail_samples()
        {
            return samples.min(i32::MAX as u32);
        }
        i32::MAX as u32
    })
}

static TAIL: clap_plugin_tail = clap_plugin_tail { get: Some(tail) };

static AUDIO_PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports {
    count: Some(io_ports::count),
    get: Some(io_ports::port),
};
unsafe extern "C" fn note_count(plugin: *const clap_plugin, input: bool) -> u32 {
    crate::ffi_guard(u32::from(input), || {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return u32::from(input);
        };
        if let Some((in_count, out_count)) = instance.published_midi_counts() {
            return if input { in_count } else { out_count };
        }
        let node_type = if input { "midi-input" } else { "midi-output" };
        let fallback = u32::from(input);
        instance
            .state
            .lock()
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|doc| {
                doc["signal"]["nodes"].as_array().map(|nodes| {
                    let count = nodes.iter().filter(|n| n["type"] == node_type).count();
                    if input {
                        count.max(1) as u32
                    } else {
                        count as u32
                    }
                })
            })
            .unwrap_or(fallback)
    })
}
unsafe extern "C" fn note_info(
    plugin: *const clap_plugin,
    index: u32,
    input: bool,
    info: *mut clap_note_port_info,
) -> bool {
    crate::ffi_guard(false, || {
        if info.is_null() {
            return false;
        }
        let count = unsafe { note_count(plugin, input) };
        if index >= count {
            return false;
        }
        let info = unsafe { &mut *info };
        info.id = index;
        info.supported_dialects =
            CLAP_NOTE_DIALECT_CLAP | CLAP_NOTE_DIALECT_MIDI | CLAP_NOTE_DIALECT_MIDI_MPE;
        info.preferred_dialect = CLAP_NOTE_DIALECT_CLAP;
        info.name.fill(0);
        let prefix = if input { "Notes In" } else { "Notes Out" };
        let label = if index == 0 {
            prefix.to_owned()
        } else {
            format!("{prefix} {}", index + 1)
        };
        for (dst, src) in info.name.iter_mut().take(255).zip(label.bytes()) {
            *dst = src as c_char
        }
        true
    })
}
static NOTE_PORTS: clap_plugin_note_ports = clap_plugin_note_ports {
    count: Some(note_count),
    get: Some(note_info),
};

// Studio's generic 0..1 slots are stable. Exported CLAP products expose physical
// ranges; conversion to the engine's normalized automation stays in this adapter.
fn host_value(parameter: Option<HostParameter>, normalized: f32) -> f64 {
    if crate::product::exported() {
        parameter
            .and_then(|p| p.from_normalized(normalized))
            .unwrap_or(normalized) as f64
    } else {
        normalized as f64
    }
}
fn normalized_value(parameter: Option<HostParameter>, value: f64) -> Option<f32> {
    if !value.is_finite() {
        return None;
    }
    if crate::product::exported() {
        let p = parameter?;
        let physical = if p.discrete {
            (value as f32).round()
        } else {
            value as f32
        };
        p.to_normalized(physical.clamp(p.min, p.max))
    } else {
        (0. ..=1.).contains(&value).then_some(value as f32)
    }
}
fn clamped_normalized_value(parameter: Option<HostParameter>, value: f64) -> Option<f32> {
    if !value.is_finite() {
        return None;
    }
    if crate::product::exported() {
        normalized_value(parameter, value)
    } else {
        Some(value.clamp(0.0, 1.0) as f32)
    }
}

unsafe extern "C" fn param_count(plugin: *const clap_plugin) -> u32 {
    crate::ffi_guard(0, || {
        unsafe { get(plugin) }
            .and_then(|instance| {
                instance
                    .descriptors
                    .lock()
                    .ok()
                    .map(|slots| slots.len() as u32)
            })
            .unwrap_or(0)
    })
}
unsafe extern "C" fn param_info(
    plugin: *const clap_plugin,
    index: u32,
    info: *mut clap_param_info,
) -> bool {
    crate::ffi_guard(false, || unsafe { param_info_inner(plugin, index, info) })
}
unsafe fn param_info_inner(
    plugin: *const clap_plugin,
    index: u32,
    info: *mut clap_param_info,
) -> bool {
    let Some(instance) = (unsafe { get(plugin) }) else {
        return false;
    };
    if info.is_null() {
        return false;
    }
    let Some((slot, descriptor)) = instance.descriptors.lock().ok().and_then(|slots| {
        slots
            .iter()
            .nth(index as usize)
            .map(|(&slot, &descriptor)| (slot, descriptor))
    }) else {
        return false;
    };
    let Ok(displays) = instance.displays.lock() else {
        return false;
    };
    let Some(display) = displays.get(&slot) else {
        return false;
    };
    let info = unsafe { &mut *info };
    info.id = HOST_SLOT_BASE + slot as u32;
    info.flags = if descriptor.is_some() {
        CLAP_PARAM_IS_AUTOMATABLE
            | CLAP_PARAM_IS_MODULATABLE
            | if display.poly {
                CLAP_PARAM_IS_MODULATABLE_PER_NOTE_ID
            } else {
                0
            }
            | if crate::product::exported()
                && descriptor.is_some_and(|descriptor| descriptor.discrete)
            {
                CLAP_PARAM_IS_STEPPED
            } else {
                0
            }
    } else {
        CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_READONLY
    };
    info.cookie = null_mut();
    info.name.fill(0);
    info.module.fill(0);
    for (dst, src) in info.name.iter_mut().take(255).zip(display.name.bytes()) {
        *dst = src as c_char;
    }
    for (dst, src) in info
        .module
        .iter_mut()
        .take(1023)
        .zip(display.module.bytes())
    {
        *dst = src as c_char;
    }
    let physical = crate::product::exported() && descriptor.is_some();
    info.min_value = if physical {
        descriptor.unwrap().min as f64
    } else {
        0.
    };
    info.max_value = if physical {
        descriptor.unwrap().max as f64
    } else {
        1.
    };
    info.default_value = if physical {
        display.default_value as f64
    } else if let Some(p) = descriptor {
        p.to_normalized(display.default_value).unwrap_or(0.0) as f64
    } else {
        0.
    };
    true
}
unsafe extern "C" fn param_value(plugin: *const clap_plugin, id: u32, output: *mut f64) -> bool {
    crate::ffi_guard(false, || unsafe { param_value_inner(plugin, id, output) })
}
unsafe fn param_value_inner(plugin: *const clap_plugin, id: u32, output: *mut f64) -> bool {
    let Some(instance) = (unsafe { get(plugin) }) else {
        return false;
    };
    let Some(slot) = id.checked_sub(HOST_SLOT_BASE).map(|value| value as usize) else {
        return false;
    };
    if output.is_null() {
        return false;
    }
    let Ok(descriptors) = instance.descriptors.lock() else {
        return false;
    };
    let Ok(bank) = instance.values.lock() else {
        return false;
    };
    if !bank.contains(slot) {
        return false;
    }
    unsafe {
        *output = host_value(
            descriptors.get(&slot).copied().flatten(),
            bank.read_slot(slot),
        )
    };
    true
}
unsafe extern "C" fn to_text(
    plugin: *const clap_plugin,
    id: u32,
    value: f64,
    output: *mut c_char,
    capacity: u32,
) -> bool {
    crate::ffi_guard(false, || unsafe {
        to_text_inner(plugin, id, value, output, capacity)
    })
}
unsafe fn to_text_inner(
    plugin: *const clap_plugin,
    id: u32,
    value: f64,
    output: *mut c_char,
    capacity: u32,
) -> bool {
    if output.is_null() {
        return false;
    }
    let Some(instance) = (unsafe { get(plugin) }) else {
        return false;
    };
    let Some(slot) = id.checked_sub(HOST_SLOT_BASE) else {
        return false;
    };
    let Ok(displays) = instance.displays.lock() else {
        return false;
    };
    let Some(display) = displays.get(&(slot as usize)) else {
        return false;
    };
    let text = if crate::product::exported()
        && let Some(p) = display.parameter
    {
        if !value.is_finite() || value < f64::from(p.min) || value > f64::from(p.max) {
            return false;
        }
        display.text_from_physical(value)
    } else {
        let Some(normalized) = normalized_value(display.parameter, value) else {
            return false;
        };
        display.text(normalized as f64)
    };
    if text.len() + 1 > capacity as usize {
        return false;
    }
    unsafe {
        ptr::copy_nonoverlapping(text.as_ptr(), output as *mut u8, text.len());
        *output.add(text.len()) = 0;
    }
    true
}
unsafe extern "C" fn from_text(
    plugin: *const clap_plugin,
    id: u32,
    text: *const c_char,
    output: *mut f64,
) -> bool {
    crate::ffi_guard(false, || unsafe {
        from_text_inner(plugin, id, text, output)
    })
}
unsafe fn from_text_inner(
    plugin: *const clap_plugin,
    id: u32,
    text: *const c_char,
    output: *mut f64,
) -> bool {
    if text.is_null() || output.is_null() {
        return false;
    }
    let Some(instance) = (unsafe { get(plugin) }) else {
        return false;
    };
    let Some(slot) = id.checked_sub(HOST_SLOT_BASE) else {
        return false;
    };
    let Ok(displays) = instance.displays.lock() else {
        return false;
    };
    let Some(display) = displays.get(&(slot as usize)) else {
        return false;
    };
    let Ok(text) = (unsafe { CStr::from_ptr(text) }).to_str() else {
        return false;
    };
    if crate::product::exported() && display.parameter.is_some() {
        let Some(physical) = display.physical(text) else {
            return false;
        };
        unsafe {
            *output = physical;
        }
        return true;
    }
    let Some(normalized) = display
        .normalized(text)
        .filter(|v| v.is_finite() && (0. ..=1.).contains(v))
    else {
        return false;
    };
    unsafe {
        *output = host_value(display.parameter, normalized as f32);
    }
    true
}
static PARAMS: clap_plugin_params = clap_plugin_params {
    count: Some(param_count),
    get_info: Some(param_info),
    get_value: Some(param_value),
    value_to_text: Some(to_text),
    text_to_value: Some(from_text),
    flush: Some(flush),
};

/// Clear stale per-note modulation offsets for any voice lane whose previously
/// tracked `note_id` has finished releasing, been stolen, or been shed. Zero allocs.
fn reconcile_voice_note_ids(runtime: &mut Runtime) {
    let lane_count = runtime
        .prepared
        .processor
        .poly_voice_lane_count()
        .min(MAX_TRACKED_VOICES);
    for lane in 0..lane_count {
        let prev = runtime.extra.voice_last_note_id[lane];
        if prev >= 0 && runtime.prepared.processor.voice_for_note_id(prev) != Some(lane) {
            runtime
                .prepared
                .processor
                .clear_poly_param_mod_for_voice(lane);
            runtime.extra.voice_last_note_id[lane] = -1;
        }
    }
}

/// Apply `record_note_on_id` for new CLAP notes in this block (clearing stale
/// per-note offsets on newly assigned/stolen lanes) and flush any same-block
/// per-note `CLAP_EVENT_PARAM_MOD` events that arrived alongside `NOTE_ON`.
fn finalize_poly_note_mods(runtime: &mut Runtime) {
    for i in 0..runtime.extra.pending_note_ons.len() {
        let (ch, key, note_id) = runtime.extra.pending_note_ons[i];
        if let Some(voice_lane) = runtime
            .prepared
            .processor
            .record_note_on_id(ch, key, note_id)
            && voice_lane < MAX_TRACKED_VOICES
            && runtime.extra.voice_last_note_id[voice_lane] != note_id
        {
            runtime
                .prepared
                .processor
                .clear_poly_param_mod_for_voice(voice_lane);
            runtime.extra.voice_last_note_id[voice_lane] = note_id;
        }
    }
    runtime.extra.pending_note_ons.clear();
    for i in 0..runtime.extra.pending_poly_mods.len() {
        let pending = runtime.extra.pending_poly_mods[i];
        let _ = runtime.prepared.processor.apply_poly_param_mod(
            pending.param_index,
            pending.note_id,
            pending.delta_physical,
        );
    }
    runtime.extra.pending_poly_mods.clear();
    reconcile_voice_note_ids(runtime);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClapEventPriority {
    Release,
    NoteOrPedalDown,
    Continuous,
}

#[inline]
fn clap_event_priority(kind: EventKind) -> ClapEventPriority {
    match kind {
        EventKind::NoteOff { .. }
        | EventKind::NoteOffId { .. }
        | EventKind::AllNotesOff
        | EventKind::Panic
        | EventKind::ControlChange {
            controller: 120 | 123,
            ..
        } => ClapEventPriority::Release,
        EventKind::ControlChange {
            controller: 64 | 66,
            value,
            ..
        } => {
            if value < 64 {
                ClapEventPriority::Release
            } else {
                ClapEventPriority::NoteOrPedalDown
            }
        }
        EventKind::NoteOn { .. } | EventKind::NoteOnId { .. } => ClapEventPriority::NoteOrPedalDown,
        _ => ClapEventPriority::Continuous,
    }
}

#[cfg(test)]
fn is_release_or_panic(kind: EventKind) -> bool {
    clap_event_priority(kind) == ClapEventPriority::Release
}

/// Push one collected event with 3-tier priority shedding:
/// - Releases/Panic/pedal-up (`CC64`/`CC66` `< 64`) may use the full `MAX_NOTES`
///   capacity and evict newest continuous events first, then NoteOns only as
///   a last resort.
/// - NoteOns and pedal-down stay below `MAX_NOTES - NOTE_RELEASE_RESERVE`,
///   evicting newest continuous events if congestion filled the main region.
/// - Continuous events stay below `MAX_NOTES - NOTE_RELEASE_RESERVE` and never
///   evict higher-priority events.
///
/// Zero heap allocation.
fn push_timed_event(runtime: &mut Runtime, event: TimedEvent) -> bool {
    let priority = clap_event_priority(event.kind);
    let limit = match priority {
        ClapEventPriority::Release => MAX_NOTES,
        ClapEventPriority::NoteOrPedalDown | ClapEventPriority::Continuous => {
            MAX_NOTES - NOTE_RELEASE_RESERVE
        }
    };
    if runtime.events.len() < limit {
        runtime.events.push(event);
        return true;
    }
    if priority == ClapEventPriority::Continuous {
        return false;
    }
    let evict_index = runtime
        .events
        .iter()
        .rposition(|queued| clap_event_priority(queued.kind) == ClapEventPriority::Continuous)
        .or_else(|| {
            if priority == ClapEventPriority::Release {
                runtime.events.iter().rposition(|queued| {
                    clap_event_priority(queued.kind) != ClapEventPriority::Release
                })
            } else {
                None
            }
        });
    let Some(index) = evict_index else {
        return false;
    };
    // Shed the chosen lower-priority event and append this event in input
    // order. In-place shift, zero allocation.
    runtime.events.remove(index);
    runtime.events.push(event);
    true
}

unsafe fn collect(list: *const clap_input_events, frames: usize, runtime: &mut Runtime) -> bool {
    runtime.automation.clear();
    runtime.automation_has_value = false;
    runtime.events.clear();
    runtime.extra.pending_note_ons.clear();
    runtime.extra.pending_poly_mods.clear();
    if list.is_null() {
        return true;
    }
    let (Some(size), Some(get)) = (unsafe { (*list).size }, unsafe { (*list).get }) else {
        return false;
    };
    let count = unsafe { size(list) };
    for index in 0..count {
        let header = unsafe { get(list, index) };
        if header.is_null() {
            return false;
        }
        let header = unsafe { &*header };
        if header.space_id != CLAP_CORE_EVENT_SPACE_ID {
            continue;
        }
        let offset = header.time as usize;
        if (frames == 0 && offset != 0) || (frames > 0 && offset >= frames) {
            return false;
        }
        match header.type_ {
            CLAP_EVENT_PARAM_VALUE => {
                if header.size < std::mem::size_of::<clap_event_param_value>() as u32 {
                    return false;
                }
                let event = unsafe {
                    &*(header as *const clap_event_header as *const clap_event_param_value)
                };
                if event.note_id != -1
                    || event.port_index != -1
                    || event.channel != -1
                    || event.key != -1
                {
                    continue;
                }
                let Some(slot) = event
                    .param_id
                    .checked_sub(HOST_SLOT_BASE)
                    .map(|value| value as usize)
                else {
                    continue;
                };
                if let Some(index) = runtime.slot_indices.get(&slot).copied().flatten() {
                    let parameter = runtime.prepared.processor.host_parameters()[index];
                    let Some(normalized) = clamped_normalized_value(Some(parameter), event.value)
                    else {
                        return false;
                    };
                    runtime.param_base[index] = normalized;
                    runtime.automation_has_value = true;
                    let effective = (normalized + runtime.param_mod[index]).clamp(0.0, 1.0);
                    if runtime.automation.len() < MAX_AUTOMATION {
                        runtime.automation.push(TimedAutomation {
                            offset,
                            id: u64::from(event.param_id),
                            normalized: effective,
                        });
                    } else if let Some(last) = runtime.automation.last_mut() {
                        *last = TimedAutomation {
                            offset,
                            id: u64::from(event.param_id),
                            normalized: effective,
                        };
                    }
                } else if let Some(&Some(descriptor)) = runtime.slot_descriptors.get(&slot) {
                    let Some(normalized) = clamped_normalized_value(Some(descriptor), event.value)
                    else {
                        return false;
                    };
                    runtime.values.write_slot(slot, normalized);
                    runtime.automation_has_value = true;
                } else if !event.value.is_finite() {
                    return false;
                } else {
                    continue;
                }
            }
            CLAP_EVENT_PARAM_MOD => {
                if header.size < std::mem::size_of::<clap_event_param_mod>() as u32 {
                    return false;
                }
                let event = unsafe {
                    &*(header as *const clap_event_header as *const clap_event_param_mod)
                };
                if !event.amount.is_finite() {
                    return false;
                }
                let Some(slot) = event
                    .param_id
                    .checked_sub(HOST_SLOT_BASE)
                    .map(|value| value as usize)
                else {
                    continue;
                };
                let Some(index) = runtime.slot_indices.get(&slot).copied().flatten() else {
                    continue;
                };
                let parameter = runtime.prepared.processor.host_parameters()[index];
                if event.note_id >= 0 {
                    if runtime.prepared.processor.host_parameter_is_poly(index) {
                        let delta_physical = if crate::product::exported() {
                            event.amount as f32
                        } else {
                            (event.amount * f64::from(parameter.max - parameter.min)) as f32
                        };
                        if !runtime.prepared.processor.apply_poly_param_mod(
                            index,
                            event.note_id,
                            delta_physical,
                        ) && runtime.extra.pending_poly_mods.len()
                            < runtime.extra.pending_poly_mods.capacity()
                        {
                            runtime.extra.pending_poly_mods.push(PendingPolyMod {
                                param_index: index,
                                note_id: event.note_id,
                                delta_physical,
                            });
                        }
                    }
                    continue;
                }
                if event.note_id != -1
                    || event.port_index != -1
                    || event.channel != -1
                    || event.key != -1
                {
                    continue;
                }
                let delta_norm = if crate::product::exported() {
                    let span = f64::from(parameter.max - parameter.min);
                    if span > 0.0 { event.amount / span } else { 0.0 }
                } else {
                    event.amount
                };
                runtime.param_mod[index] = delta_norm as f32;
                let effective =
                    (runtime.param_base[index] + runtime.param_mod[index]).clamp(0.0, 1.0);
                if runtime.automation.len() < MAX_AUTOMATION {
                    runtime.automation.push(TimedAutomation {
                        offset,
                        id: u64::from(event.param_id),
                        normalized: effective,
                    });
                } else if let Some(last) = runtime.automation.last_mut() {
                    *last = TimedAutomation {
                        offset,
                        id: u64::from(event.param_id),
                        normalized: effective,
                    };
                }
            }
            CLAP_EVENT_NOTE_ON | CLAP_EVENT_NOTE_OFF | CLAP_EVENT_NOTE_CHOKE
                if !runtime.midi_nodes.is_empty() =>
            {
                if header.size < std::mem::size_of::<clap_event_note>() as u32 {
                    return false;
                }
                let event =
                    unsafe { &*(header as *const clap_event_header as *const clap_event_note) };
                let max_port = (runtime.midi_nodes.len() as i16).saturating_sub(1);
                if event.port_index < -1 || event.port_index > max_port {
                    return false;
                }
                let target_node = if event.port_index < 0 {
                    runtime.midi_nodes[0]
                } else {
                    runtime.midi_nodes[event.port_index as usize]
                };
                let on = header.type_ == CLAP_EVENT_NOTE_ON;
                if (on
                    && (!(0..=15).contains(&event.channel)
                        || !(0..=127).contains(&event.key)
                        || !event.velocity.is_finite()
                        || !(0. ..=1.).contains(&event.velocity)))
                    || (!on
                        && (!(-1..=15).contains(&event.channel)
                            || !(-1..=127).contains(&event.key)))
                {
                    return false;
                }
                // Per CLAP `events.h`, native `CLAP_EVENT_NOTE_ON` preserves
                // `note_id` and explicitly allows `velocity == 0.0` as an attack
                // (raw MIDI 1.0 `0x90 vel=0` release is handled separately in
                // the `CLAP_EVENT_MIDI` branch below).
                let kind = if on {
                    EventKind::NoteOnId {
                        channel: event.channel as u8,
                        note: event.key as u8,
                        note_id: event.note_id,
                        velocity: event.velocity as f32,
                    }
                } else if event.note_id < 0 && event.channel == -1 && event.key == -1 {
                    EventKind::AllNotesOff
                } else {
                    EventKind::NoteOffId {
                        channel: if event.channel < 0 {
                            255
                        } else {
                            event.channel as u8
                        },
                        note: if event.key < 0 { 255 } else { event.key as u8 },
                        note_id: event.note_id,
                    }
                };
                if !push_timed_event(
                    runtime,
                    TimedEvent {
                        offset,
                        node: target_node,
                        kind,
                    },
                ) {
                    continue;
                }
                if header.type_ == CLAP_EVENT_NOTE_CHOKE {
                    if event.note_id >= 0 {
                        if let Some(lane) =
                            runtime.prepared.processor.voice_for_note_id(event.note_id)
                        {
                            runtime
                                .prepared
                                .processor
                                .clear_poly_param_mod_for_voice(lane);
                            if lane < MAX_TRACKED_VOICES {
                                runtime.extra.voice_last_note_id[lane] = -1;
                            }
                        }
                        runtime.prepared.processor.clear_note_id(event.note_id);
                    } else if event.channel == -1 && event.key == -1 {
                        runtime.prepared.processor.clear_node_param_offsets();
                        runtime.extra.voice_last_note_id.fill(-1);
                    }
                }
            }
            CLAP_EVENT_MIDI if !runtime.midi_nodes.is_empty() => {
                if header.size < std::mem::size_of::<clap_event_midi>() as u32 {
                    return false;
                }
                let event =
                    unsafe { &*(header as *const clap_event_header as *const clap_event_midi) };
                let port = usize::from(event.port_index);
                if port >= runtime.midi_nodes.len() {
                    continue;
                }
                let status = event.data[0];
                let d1 = event.data[1] & 0x7F;
                let d2 = event.data[2] & 0x7F;
                let channel = status & 0x0F;
                let kind = match status & 0xF0 {
                    0x80 => Some(EventKind::NoteOff { channel, note: d1 }),
                    0x90 if d2 == 0 => Some(EventKind::NoteOff { channel, note: d1 }),
                    0x90 => Some(EventKind::NoteOn {
                        channel,
                        note: d1,
                        velocity: d2,
                    }),
                    0xA0 => Some(EventKind::PolyPressure {
                        channel,
                        note: d1,
                        pressure: d2,
                    }),
                    0xB0 if d1 == 120 => Some(EventKind::Panic),
                    0xB0 if d1 == 123 => Some(EventKind::AllNotesOff),
                    0xB0 => Some(EventKind::ControlChange {
                        channel,
                        controller: d1,
                        value: d2,
                    }),
                    0xD0 => Some(EventKind::ChannelPressure {
                        channel,
                        pressure: d1,
                    }),
                    0xE0 => Some(EventKind::PitchBend {
                        channel,
                        value: u16::from(d1) | (u16::from(d2) << 7),
                    }),
                    _ => None,
                };
                if let Some(kind) = kind {
                    let node = runtime.midi_nodes[port];
                    let _ = push_timed_event(runtime, TimedEvent { offset, node, kind });
                }
            }
            CLAP_EVENT_NOTE_EXPRESSION if !runtime.midi_nodes.is_empty() => {
                if header.size < std::mem::size_of::<clap_event_note_expression>() as u32 {
                    return false;
                }
                let event = unsafe {
                    &*(header as *const clap_event_header as *const clap_event_note_expression)
                };
                if !event.value.is_finite()
                    || !(-1..=15).contains(&event.channel)
                    || !(-1..=127).contains(&event.key)
                    || event.note_id < -1
                    || event.port_index < -1
                {
                    continue;
                }
                let target_node = if event.port_index < 0 {
                    runtime.midi_nodes[0]
                } else if (event.port_index as usize) < runtime.midi_nodes.len() {
                    runtime.midi_nodes[event.port_index as usize]
                } else {
                    continue;
                };
                let channel = if (0..=15).contains(&event.channel) {
                    event.channel as u8
                } else {
                    255
                };
                let note = if (0..=127).contains(&event.key) {
                    event.key as u8
                } else {
                    255
                };
                let kind = if event.note_id >= 0 {
                    EventKind::NoteExpressionId {
                        channel,
                        note,
                        note_id: event.note_id,
                        expression_id: event.expression_id as u32,
                        value: event.value,
                    }
                } else {
                    EventKind::NoteExpression {
                        channel,
                        note,
                        expression_id: event.expression_id as u32,
                        value: event.value,
                    }
                };
                let _ = push_timed_event(
                    runtime,
                    TimedEvent {
                        offset,
                        node: target_node,
                        kind,
                    },
                );
            }
            _ => {}
        }
    }
    // Populate `pending_note_ons` strictly from the FINAL admitted event queue
    // so an evicted NoteOnId never leaves stale note-ID bookkeeping or clears
    // modulation on an unrelated surviving voice.
    for index in 0..runtime.events.len() {
        if let EventKind::NoteOnId {
            channel,
            note,
            note_id,
            ..
        } = runtime.events[index].kind
            && note_id >= 0
        {
            if let Some(existing_lane) = runtime.prepared.processor.voice_for_note_id(note_id) {
                runtime
                    .prepared
                    .processor
                    .clear_poly_param_mod_for_voice(existing_lane);
            }
            if runtime.extra.pending_note_ons.len() < runtime.extra.pending_note_ons.capacity() {
                runtime
                    .extra
                    .pending_note_ons
                    .push((channel, note, note_id));
            }
        }
    }
    true
}

unsafe fn emit_midi_output_events(out: *const clap_output_events, runtime: &Runtime) {
    let Some(try_push) = (unsafe { (*out).try_push }) else {
        return;
    };
    for event in runtime.prepared.processor.midi_output_events() {
        let Some(port_index) = runtime
            .midi_out_nodes
            .iter()
            .position(|&id| id == event.node)
        else {
            continue;
        };
        let port_u16 = port_index as u16;
        let port_i16 = port_index as i16;
        let time = event.offset as u32;
        match event.kind {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } => {
                let vel7 = velocity & 0x7F;
                let (type_, vel) = if vel7 == 0 {
                    (CLAP_EVENT_NOTE_OFF, 0.0)
                } else {
                    (CLAP_EVENT_NOTE_ON, f64::from(vel7) / 127.0)
                };
                let ev = clap_event_note {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_note>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_,
                        flags: 0,
                    },
                    note_id: -1,
                    port_index: port_i16,
                    channel: i16::from(channel & 0x0F),
                    key: i16::from(note & 0x7F),
                    velocity: vel,
                };
                unsafe { try_push(out, &ev.header) };
            }
            EventKind::NoteOff { channel, note } => {
                let ev = clap_event_note {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_note>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_: CLAP_EVENT_NOTE_OFF,
                        flags: 0,
                    },
                    note_id: -1,
                    port_index: port_i16,
                    channel: i16::from(channel & 0x0F),
                    key: i16::from(note & 0x7F),
                    velocity: 0.0,
                };
                unsafe { try_push(out, &ev.header) };
            }
            EventKind::NoteOnId {
                channel,
                note,
                note_id,
                velocity,
            } => {
                // Per CLAP `events.h`, typed `NoteOnId` keeps `CLAP_EVENT_NOTE_ON`
                // even at `velocity == 0.0`.
                let vel = if velocity.is_finite() {
                    f64::from(velocity.clamp(0.0, 1.0))
                } else {
                    0.0
                };
                let ev = clap_event_note {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_note>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_: CLAP_EVENT_NOTE_ON,
                        flags: 0,
                    },
                    note_id,
                    port_index: port_i16,
                    channel: i16::from(channel & 0x0F),
                    key: i16::from(note & 0x7F),
                    velocity: vel,
                };
                unsafe { try_push(out, &ev.header) };
            }
            EventKind::NoteOffId {
                channel,
                note,
                note_id,
            } => {
                let ev = clap_event_note {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_note>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_: CLAP_EVENT_NOTE_OFF,
                        flags: 0,
                    },
                    note_id,
                    port_index: port_i16,
                    channel: if channel == 255 {
                        -1
                    } else {
                        i16::from(channel & 0x0F)
                    },
                    key: if note == 255 {
                        -1
                    } else {
                        i16::from(note & 0x7F)
                    },
                    velocity: 0.0,
                };
                unsafe { try_push(out, &ev.header) };
            }
            EventKind::Panic => {
                let ev = clap_event_midi {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_midi>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_: CLAP_EVENT_MIDI,
                        flags: 0,
                    },
                    port_index: port_u16,
                    data: [0xB0, 120, 0],
                };
                unsafe { try_push(out, &ev.header) };
            }
            EventKind::ControlChange {
                channel,
                controller,
                value,
            } => {
                let ev = clap_event_midi {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_midi>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_: CLAP_EVENT_MIDI,
                        flags: 0,
                    },
                    port_index: port_u16,
                    data: [0xB0 | (channel & 0x0F), controller & 0x7F, value & 0x7F],
                };
                unsafe { try_push(out, &ev.header) };
            }
            EventKind::PitchBend { channel, value } => {
                let lsb = (value & 0x7F) as u8;
                let msb = ((value >> 7) & 0x7F) as u8;
                let ev = clap_event_midi {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_midi>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_: CLAP_EVENT_MIDI,
                        flags: 0,
                    },
                    port_index: port_u16,
                    data: [0xE0 | (channel & 0x0F), lsb, msb],
                };
                unsafe { try_push(out, &ev.header) };
            }
            EventKind::ChannelPressure { channel, pressure } => {
                let ev = clap_event_midi {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_midi>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_: CLAP_EVENT_MIDI,
                        flags: 0,
                    },
                    port_index: port_u16,
                    data: [0xD0 | (channel & 0x0F), pressure & 0x7F, 0],
                };
                unsafe { try_push(out, &ev.header) };
            }
            EventKind::AllNotesOff => {
                let ev = clap_event_midi {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_midi>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_: CLAP_EVENT_MIDI,
                        flags: 0,
                    },
                    port_index: port_u16,
                    data: [0xB0, 123, 0],
                };
                unsafe { try_push(out, &ev.header) };
            }
            EventKind::PolyPressure {
                channel,
                note,
                pressure,
            } => {
                let ev = clap_event_midi {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_midi>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_: CLAP_EVENT_MIDI,
                        flags: 0,
                    },
                    port_index: port_u16,
                    data: [0xA0 | (channel & 0x0F), note & 0x7F, pressure & 0x7F],
                };
                unsafe { try_push(out, &ev.header) };
            }
            EventKind::NoteExpressionId {
                channel,
                note,
                expression_id,
                value,
                ..
            }
            | EventKind::NoteExpression {
                channel,
                note,
                expression_id,
                value,
            } => {
                let ev = clap_event_note_expression {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_note_expression>() as u32,
                        time,
                        space_id: CLAP_CORE_EVENT_SPACE_ID,
                        type_: CLAP_EVENT_NOTE_EXPRESSION,
                        flags: 0,
                    },
                    expression_id: expression_id as i32,
                    note_id: match event.kind {
                        EventKind::NoteExpressionId { note_id, .. } => note_id,
                        _ => -1,
                    },
                    port_index: port_i16,
                    channel: if channel == 255 {
                        -1
                    } else {
                        i16::from(channel & 0x0F)
                    },
                    key: if note == 255 {
                        -1
                    } else {
                        i16::from(note & 0x7F)
                    },
                    value,
                };
                unsafe { try_push(out, &ev.header) };
            }
            _ => {}
        }
    }
}

unsafe fn channels(buffers: *const clap_audio_buffer, count: u32, index: usize) -> [*const f32; 2] {
    if buffers.is_null() || index >= count as usize {
        return [null(); 2];
    }
    let port = unsafe { &*buffers.add(index) };
    if port.data32.is_null() {
        return [null(); 2];
    }
    std::array::from_fn(|channel| {
        if channel < port.channel_count as usize {
            unsafe { *port.data32.add(channel) }
        } else {
            null()
        }
    })
}
unsafe fn out_channels(buffers: *mut clap_audio_buffer, count: u32) -> Option<[*mut f32; 2]> {
    if buffers.is_null() || count == 0 {
        return None;
    }
    let port = unsafe { &*buffers };
    if port.data32.is_null() {
        return None;
    }
    Some(std::array::from_fn(|channel| {
        if channel < port.channel_count as usize {
            unsafe { *port.data32.add(channel) }
        } else {
            null_mut()
        }
    }))
}

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn drain_gui(
    instance: &Instance,
    output: *const clap_output_events,
    mut runtime: Option<&mut Runtime>,
) -> bool {
    if output.is_null() {
        return false;
    }
    let Some(push) = (unsafe { (*output).try_push }) else {
        return false;
    };
    let retry = unsafe { &mut *instance.gui_retry.get() };
    let mut changed = false;
    while let Some(message) = retry.take().or_else(|| instance.gui.events.pop()) {
        let header = clap_event_header {
            size: 0,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: 0,
            flags: 0,
        };
        let accepted = match message.kind {
            GuiMessageKind::Begin | GuiMessageKind::End => {
                let event = clap_event_param_gesture {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_param_gesture>() as u32,
                        type_: if matches!(message.kind, GuiMessageKind::Begin) {
                            CLAP_EVENT_PARAM_GESTURE_BEGIN
                        } else {
                            CLAP_EVENT_PARAM_GESTURE_END
                        },
                        ..header
                    },
                    param_id: message.id,
                };
                unsafe { push(output, &event.header) }
            }
            GuiMessageKind::Value => {
                let slot = (message.id - HOST_SLOT_BASE) as usize;
                let parameter = if let Some(runtime) = runtime.as_deref() {
                    runtime
                        .slot_indices
                        .get(&slot)
                        .copied()
                        .flatten()
                        .map(|index| runtime.prepared.processor.host_parameters()[index])
                        .or_else(|| runtime.slot_descriptors.get(&slot).copied().flatten())
                } else {
                    instance
                        .descriptors
                        .lock()
                        .ok()
                        .and_then(|slots| slots.get(&slot).copied().flatten())
                };
                let event = clap_event_param_value {
                    header: clap_event_header {
                        size: std::mem::size_of::<clap_event_param_value>() as u32,
                        type_: CLAP_EVENT_PARAM_VALUE,
                        ..header
                    },
                    param_id: message.id,
                    cookie: null_mut(),
                    note_id: -1,
                    port_index: -1,
                    channel: -1,
                    key: -1,
                    value: host_value(parameter, message.value),
                };
                unsafe { push(output, &event.header) }
            }
        };
        if !accepted {
            *retry = Some(message);
            instance.gui.flush_retry.store(true, Ordering::Release);
            if !instance.host.is_null()
                && let Some(callback) = unsafe { (*instance.host).request_callback }
            {
                unsafe { callback(instance.host) };
            }
            break;
        }
        if matches!(message.kind, GuiMessageKind::Value) {
            let slot = (message.id - HOST_SLOT_BASE) as usize;
            if let Some(runtime) = runtime.as_deref_mut() {
                if let Some(index) = runtime.slot_indices.get(&slot).copied().flatten() {
                    runtime.param_base[index] = message.value;
                    let effective = (message.value + runtime.param_mod[index]).clamp(0.0, 1.0);
                    let descriptor = runtime.prepared.processor.host_parameters()[index];
                    if let Some(physical) = descriptor.from_normalized(effective) {
                        let _ = runtime.prepared.processor.set_parameter(
                            (descriptor.node as u32).into(),
                            descriptor.local_id,
                            physical,
                        );
                    }
                } else if runtime.slot_descriptors.contains_key(&slot) {
                    runtime.values.write_slot(slot, message.value);
                }
            } else if let Ok(bank) = instance.values.lock() {
                bank.write_slot(slot, message.value);
            }
            changed = true;
        }
    }
    if changed {
        instance.gui.request_refresh(instance.host);
    }
    changed
}
unsafe fn clear_clap_outputs(block: *const clap_process) {
    if block.is_null() {
        return;
    }
    let block = unsafe { &*block };
    let frames = block.frames_count as usize;
    if frames == 0 || block.audio_outputs.is_null() || block.audio_outputs_count == 0 {
        return;
    }
    for bus_idx in 0..block.audio_outputs_count as usize {
        let bus = unsafe { &*block.audio_outputs.add(bus_idx) };
        if bus.data32.is_null() || bus.channel_count == 0 {
            continue;
        }
        for ch in 0..bus.channel_count as usize {
            let ptr = unsafe { *bus.data32.add(ch) };
            if !ptr.is_null() {
                unsafe { std::ptr::write_bytes(ptr, 0, frames) };
            }
        }
    }
}

unsafe extern "C" fn process(
    plugin: *const clap_plugin,
    block: *const clap_process,
) -> clap_process_status {
    if let Some(instance) = unsafe { get(plugin) }
        && instance.audio_poisoned.load(Ordering::Acquire)
    {
        unsafe { clear_clap_outputs(block) };
        return CLAP_PROCESS_ERROR;
    }
    let panicked = std::cell::Cell::new(true);
    let status = crate::ffi_guard_rt(CLAP_PROCESS_ERROR, || {
        let out = unsafe { process_inner(plugin, block) };
        panicked.set(false);
        out
    });
    if panicked.get()
        && let Some(instance) = unsafe { get(plugin) }
    {
        instance.audio_poisoned.store(true, Ordering::Release);
    }
    if status == CLAP_PROCESS_ERROR {
        unsafe { clear_clap_outputs(block) };
    }
    status
}

unsafe fn process_inner(
    plugin: *const clap_plugin,
    block: *const clap_process,
) -> clap_process_status {
    let Some(instance) = (unsafe { get(plugin) }) else {
        return CLAP_PROCESS_ERROR;
    };
    if block.is_null() {
        return CLAP_PROCESS_ERROR;
    }
    let block = unsafe { &*block };
    let current = instance.current.load(Ordering::Acquire);
    if current.is_null() {
        return CLAP_PROCESS_ERROR;
    }
    // Reject malformed audio buffers before consuming a pending publication or
    // control mailbox. Active edits are required to retain the same bus shape.
    let current = unsafe { &*current };
    let io_channels = if let Some(layout) = current.prepared.processor.io_layout() {
        let Some(channels) = (unsafe { io_ports::Channels::read(block, layout) }) else {
            return CLAP_PROCESS_ERROR;
        };
        Some(channels)
    } else {
        None
    };
    if let Some(channels) = &io_channels {
        let Some(io_buffers) = current.io_buffers.as_ref() else {
            return CLAP_PROCESS_ERROR;
        };
        if io_buffers
            .validate_buffers(channels, channels, block.frames_count as usize)
            .is_err()
        {
            return CLAP_PROCESS_ERROR;
        }
    }
    instance.publish();
    let pointer = instance.current.load(Ordering::Acquire);
    if pointer.is_null() {
        return CLAP_PROCESS_ERROR;
    }
    let runtime = unsafe { &mut *pointer };
    let block_start = std::time::Instant::now();
    let quality_mode = instance.core.quality_mode();
    if runtime.prepared.processor.quality_mode() != quality_mode {
        runtime.prepared.processor.set_quality_mode(quality_mode);
    }
    let offline = instance.core.is_offline_rendering();
    if runtime.prepared.processor.is_offline_rendering() != offline {
        runtime.prepared.processor.set_offline_rendering(offline);
    }
    instance
        .core
        .set_effective_quality_tier(runtime.prepared.processor.effective_quality_tier());
    reconcile_voice_note_ids(runtime);
    let _ = instance.core.apply_pending_mod_preset(runtime);
    let _ = instance.core.drain_live_node_commands(runtime);
    let (route_changed, scripted_parameter_changed) = instance
        .core
        .apply_live_control(runtime, |rt| instance.snapshot(rt));
    while let Some(net_event) = instance.core.pop_network_host_event() {
        if !block.out_events.is_null()
            && let Some(push) = unsafe { (*block.out_events).try_push }
        {
            match net_event {
                manifold_plugin_host::NetworkHostEvent::GestureBegin { slot }
                | manifold_plugin_host::NetworkHostEvent::GestureEnd { slot } => {
                    let event = clap_event_param_gesture {
                        header: clap_event_header {
                            size: std::mem::size_of::<clap_event_param_gesture>() as u32,
                            time: 0,
                            space_id: CLAP_CORE_EVENT_SPACE_ID,
                            type_: if matches!(
                                net_event,
                                manifold_plugin_host::NetworkHostEvent::GestureBegin { .. }
                            ) {
                                CLAP_EVENT_PARAM_GESTURE_BEGIN
                            } else {
                                CLAP_EVENT_PARAM_GESTURE_END
                            },
                            flags: 0,
                        },
                        param_id: HOST_SLOT_BASE + slot as u32,
                    };
                    unsafe { push(block.out_events, &event.header) };
                }
                manifold_plugin_host::NetworkHostEvent::Parameter { slot, normalized } => {
                    let parameter = runtime
                        .slot_indices
                        .get(&slot)
                        .copied()
                        .flatten()
                        .map(|index| runtime.prepared.processor.host_parameters()[index])
                        .or_else(|| runtime.slot_descriptors.get(&slot).copied().flatten());
                    let event = clap_event_param_value {
                        header: clap_event_header {
                            size: std::mem::size_of::<clap_event_param_value>() as u32,
                            time: 0,
                            space_id: CLAP_CORE_EVENT_SPACE_ID,
                            type_: CLAP_EVENT_PARAM_VALUE,
                            flags: 0,
                        },
                        param_id: HOST_SLOT_BASE + slot as u32,
                        cookie: null_mut(),
                        note_id: -1,
                        port_index: -1,
                        channel: -1,
                        key: -1,
                        value: host_value(parameter, normalized),
                    };
                    unsafe { push(block.out_events, &event.header) };
                }
            }
        }
    }
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    if route_changed || scripted_parameter_changed {
        instance.gui.request_refresh(instance.host);
    }
    let mut transport_state = manifold_core::TransportState::inactive();
    if !block.transport.is_null() {
        let transport = unsafe { &*block.transport };
        let has_tempo = transport.flags & CLAP_TRANSPORT_HAS_TEMPO != 0
            && transport.tempo.is_finite()
            && transport.tempo > 0.0;
        let has_tsig = transport.flags & CLAP_TRANSPORT_HAS_TIME_SIGNATURE != 0
            && transport.tsig_num > 0
            && transport.tsig_denom > 0;
        let has_beats = transport.flags & CLAP_TRANSPORT_HAS_BEATS_TIMELINE != 0;
        if has_tempo && has_tsig {
            instance.bar_clock.publish(
                runtime.sample_rate,
                transport.tempo,
                i32::from(transport.tsig_num),
                i32::from(transport.tsig_denom),
            );
        } else {
            instance.bar_clock.clear();
        }
        transport_state = manifold_core::TransportState {
            playing: transport.flags & CLAP_TRANSPORT_IS_PLAYING != 0,
            tempo_bpm: if has_tempo { transport.tempo } else { 120.0 },
            ppq_position: if has_beats {
                transport.song_pos_beats as f64 / CLAP_BEATTIME_FACTOR as f64
            } else {
                0.0
            },
            bar_start_ppq: if has_beats {
                transport.bar_start as f64 / CLAP_BEATTIME_FACTOR as f64
            } else {
                0.0
            },
            time_sig_num: if has_tsig { transport.tsig_num } else { 4 },
            time_sig_den: if has_tsig { transport.tsig_denom } else { 4 },
            valid: has_tempo || has_beats,
        };
    } else {
        instance.bar_clock.clear();
    }
    if !(transport_state.valid && transport_state.playing)
        && let Some(link_ts) = instance.core.link_transport_state()
    {
        transport_state = link_ts;
        if link_ts.valid && link_ts.tempo_bpm.is_finite() && link_ts.tempo_bpm > 0.0 {
            instance.bar_clock.publish(
                runtime.sample_rate,
                link_ts.tempo_bpm,
                i32::from(link_ts.time_sig_num.max(1)),
                i32::from(link_ts.time_sig_den.max(1)),
            );
        }
    }
    runtime.prepared.processor.set_transport(transport_state);
    if !unsafe { collect(block.in_events, block.frames_count as usize, runtime) } {
        return CLAP_PROCESS_ERROR;
    }
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    let gui_changed = drain_gui(instance, block.out_events, Some(runtime));
    let output = if io_channels.is_none() {
        let Some(output) =
            (unsafe { out_channels(block.audio_outputs, block.audio_outputs_count) })
        else {
            return CLAP_PROCESS_ERROR;
        };
        Some(output)
    } else {
        None
    };
    instance.core.drain_gui_midi(runtime);
    let scripted_event = instance.live_events.merge(
        &runtime.prepared.processor,
        &mut runtime.events,
        block.frames_count as usize,
    );
    let rendered = if let Some(channels) = &io_channels {
        let Some(io_buffers) = runtime.io_buffers.as_mut() else {
            return CLAP_PROCESS_ERROR;
        };
        unsafe {
            io_buffers.render_buffers(
                &mut runtime.prepared.processor,
                channels,
                channels,
                block.frames_count as usize,
                &runtime.events,
                &runtime.automation,
            )
        }
    } else {
        let Some(output) = output else {
            return CLAP_PROCESS_ERROR;
        };
        let raw = RawHostBlock {
            frames: block.frames_count as usize,
            main: unsafe { channels(block.audio_inputs, block.audio_inputs_count, 0) },
            sidechain: unsafe { channels(block.audio_inputs, block.audio_inputs_count, 1) },
            output,
            events: &runtime.events,
            automation: &runtime.automation,
        };
        unsafe { runtime.buffers.render(&mut runtime.prepared.processor, raw) }
    };
    if let Some(command) = scripted_event {
        instance.live_events.complete(command, rendered.is_ok());
    }
    if rendered.is_err() {
        return CLAP_PROCESS_ERROR;
    }
    finalize_poly_note_mods(runtime);
    if !block.out_events.is_null() && !runtime.midi_out_nodes.is_empty() {
        unsafe { emit_midi_output_events(block.out_events, runtime) };
    }
    instance
        .core
        .service_audio_telemetry(runtime, block.frames_count as usize);
    if instance.core.record_audio_block_timing(
        runtime,
        block_start.elapsed(),
        block.frames_count as usize,
    ) {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        instance.gui.refresh.store(true, Ordering::Release);
        if !instance.host.is_null()
            && let Some(callback) = unsafe { (*instance.host).request_callback }
        {
            unsafe { callback(instance.host) };
        }
    }
    if let Some(worker) = runtime.loop_worker.as_mut() {
        worker.service(&runtime.prepared.processor);
    }
    if scripted_parameter_changed || runtime.automation_has_value || {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            gui_changed
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            false
        }
    } {
        instance.snapshot(runtime)
    }
    CLAP_PROCESS_CONTINUE
}
unsafe extern "C" fn flush(
    plugin: *const clap_plugin,
    events: *const clap_input_events,
    out: *const clap_output_events,
) {
    crate::ffi_guard_void(|| unsafe { flush_inner(plugin, events, out) });
}
unsafe fn flush_inner(
    plugin: *const clap_plugin,
    events: *const clap_input_events,
    out: *const clap_output_events,
) {
    let Some(instance) = (unsafe { get(plugin) }) else {
        return;
    };
    instance.publish();
    let pointer = instance.current.load(Ordering::Acquire);
    if pointer.is_null() {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        let _ = drain_gui(instance, out, None);
        // Inactive flush is a main-thread call. Keep incoming host values so
        // activation and state save both start with the last automation value.
        if !events.is_null() {
            let (Some(size), Some(get)) = (unsafe { (*events).size }, unsafe { (*events).get })
            else {
                return;
            };
            let Ok(descriptors) = instance.descriptors.lock() else {
                return;
            };
            for index in 0..unsafe { size(events) }.min((MAX_AUTOMATION * 4) as u32) {
                let header = unsafe { get(events, index) };
                if header.is_null() {
                    return;
                }
                let header = unsafe { &*header };
                if header.space_id != CLAP_CORE_EVENT_SPACE_ID
                    || header.type_ != CLAP_EVENT_PARAM_VALUE
                    || header.size < std::mem::size_of::<clap_event_param_value>() as u32
                {
                    continue;
                }
                let value = unsafe {
                    &*(header as *const clap_event_header as *const clap_event_param_value)
                };
                let Some(slot) = value
                    .param_id
                    .checked_sub(HOST_SLOT_BASE)
                    .map(|slot| slot as usize)
                else {
                    continue;
                };
                let Some(&Some(parameter)) = descriptors.get(&slot) else {
                    continue;
                };
                let Some(normalized) = clamped_normalized_value(Some(parameter), value.value)
                else {
                    continue;
                };
                if value.note_id == -1
                    && value.port_index == -1
                    && value.channel == -1
                    && value.key == -1
                    && let Ok(bank) = instance.values.lock()
                {
                    bank.write_slot(slot, normalized);
                }
            }
        }
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        instance.gui.request_refresh(instance.host);
        return;
    }
    let runtime = unsafe { &mut *pointer };
    let _ = instance.core.apply_pending_mod_preset(runtime);
    let _ = instance.core.drain_live_node_commands(runtime);
    if !unsafe { collect(events, 0, runtime) } {
        return;
    }
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    let _ = drain_gui(instance, out, Some(runtime));
    if runtime
        .prepared
        .processor
        .flush_host_automation(&runtime.automation)
        .is_ok()
    {
        instance.snapshot(runtime)
    }
}

const MAX_STATE_BYTES: usize = 128 * 1024 * 1024;

unsafe extern "C" fn save(plugin: *const clap_plugin, stream: *const clap_ostream) -> bool {
    crate::ffi_guard(false, || {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return false;
        };
        if stream.is_null() {
            return false;
        }
        let Some(write) = (unsafe { (*stream).write }) else {
            return false;
        };
        let Some(state) = instance.host_state_bytes() else {
            return false;
        };
        let mut offset = 0;
        while offset < state.len() {
            let count = unsafe {
                write(
                    stream,
                    state[offset..].as_ptr() as *const c_void,
                    (state.len() - offset) as u64,
                )
            };
            if count <= 0 || count as usize > state.len() - offset {
                return false;
            }
            offset += count as usize;
        }
        true
    })
}
unsafe extern "C" fn load(plugin: *const clap_plugin, stream: *const clap_istream) -> bool {
    crate::ffi_guard(false, || {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return false;
        };
        if stream.is_null() {
            return false;
        }
        let Some(read) = (unsafe { (*stream).read }) else {
            return false;
        };
        let mut bytes = Vec::new();
        let mut chunk = [0_u8; 4096];
        loop {
            let count = unsafe {
                read(
                    stream,
                    chunk.as_mut_ptr() as *mut c_void,
                    chunk.len() as u64,
                )
            };
            if count < 0 || count as usize > chunk.len() {
                return false;
            }
            if count == 0 {
                break;
            }
            if bytes.len().saturating_add(count as usize) > MAX_STATE_BYTES {
                return false;
            }
            bytes.extend_from_slice(&chunk[..count as usize]);
        }
        io_ports::trace(format_args!(
            "state.load bytes={} active={}",
            bytes.len(),
            instance.active.load(Ordering::Acquire)
        ));
        let result = instance.restore(bytes);
        io_ports::trace(format_args!("state.load result={result}"));
        result
    })
}
static STATE: clap_plugin_state = clap_plugin_state {
    save: Some(save),
    load: Some(load),
};

#[cfg(test)]
#[path = "graph_tests.rs"]
mod tests;
