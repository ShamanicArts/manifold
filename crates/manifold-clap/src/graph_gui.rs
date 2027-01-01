//! X11 CLAP child editor using the same graph-module.html and compact widgets
//! as the VST3 Graph view. IPC readers never call host main-thread methods.

use std::ffi::{CStr, c_char};
#[cfg(target_os = "linux")]
use std::io::BufReader;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use clap_sys::ext::context_menu::{
    CLAP_CONTEXT_MENU_TARGET_KIND_PARAM, CLAP_EXT_CONTEXT_MENU, CLAP_EXT_CONTEXT_MENU_COMPAT,
    clap_context_menu_target, clap_host_context_menu,
};
use clap_sys::ext::gui::{clap_gui_resize_hints, clap_plugin_gui, clap_window};
use clap_sys::ext::params::{CLAP_EXT_PARAMS, clap_host_params};
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;
use crossbeam_queue::ArrayQueue;
use manifold_native::parameters::HOST_SLOT_BASE;
use manifold_plugin_host::editor::{
    CaptureLength, CreatorEdits, CreatorOutcome, EditorBackend, EditorBundle, EditorLink,
    EditorPreference, EditorRequest, EditorResizePolicy, EditorSession, HIDE_COMMAND, SHOW_COMMAND,
    creator_parameter_updates, preferred_size, resize_policy,
};

use crate::PLUGIN_PATH;
use crate::graph::{Instance, get};

#[cfg(target_os = "macos")]
use clap_sys::ext::gui::CLAP_WINDOW_API_COCOA as WINDOW_API;
#[cfg(target_os = "windows")]
use clap_sys::ext::gui::CLAP_WINDOW_API_WIN32 as WINDOW_API;
#[cfg(target_os = "linux")]
use clap_sys::ext::gui::CLAP_WINDOW_API_X11 as WINDOW_API;

pub(super) use manifold_plugin_host::editor::GestureKind as GuiMessageKind;

#[derive(Clone, Copy)]
pub(super) struct GuiMessage {
    pub kind: GuiMessageKind,
    pub id: u32,
    pub value: f32,
}

/// Requests applied on the host main thread (import, assign, route, creator,
/// modulation, presets, node resources).
const MAX_ACTIONS: usize = 64;

pub(super) struct GuiState {
    pub created: AtomicBool,
    pub refresh: AtomicBool,
    pub flush_retry: AtomicBool,
    pub events: ArrayQueue<GuiMessage>,
    route_pending: AtomicU64,
    creator: CreatorEdits,
    actions: Mutex<Vec<EditorRequest>>,
    link: EditorLink,
    width: AtomicU32,
    height: AtomicU32,
    scale_milli: AtomicU32,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    inbox: Mutex<manifold_plugin_host::editor::EditorInbox>,
}
impl GuiState {
    pub fn new() -> Self {
        let native = backend(false) == EditorBackend::Native;
        let (w, h) = preferred_size(crate::product::editor(), native);
        Self {
            created: AtomicBool::new(false),
            refresh: AtomicBool::new(false),
            flush_retry: AtomicBool::new(false),
            events: ArrayQueue::new(256),
            route_pending: AtomicU64::new(0),
            creator: CreatorEdits::new(),
            actions: Mutex::new(Vec::with_capacity(MAX_ACTIONS)),
            link: EditorLink::new(),
            width: AtomicU32::new(w),
            height: AtomicU32::new(h),
            scale_milli: AtomicU32::new(1000),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            inbox: Mutex::new(Default::default()),
        }
    }
    pub fn request_refresh(&self, host: *const clap_host) {
        if !self.created.load(Ordering::Acquire) {
            return;
        }
        if !self.refresh.swap(true, Ordering::AcqRel) {
            request_callback(host);
        }
    }
    pub fn enqueue(&self, host: *const clap_host, message: GuiMessage) -> bool {
        if self.events.push(message).is_err() {
            return false;
        }
        request_flush(host);
        true
    }
    fn submit(&self, host: *const clap_host, action: EditorRequest) {
        if let Ok(mut actions) = self.actions.lock() {
            if actions.len() < MAX_ACTIONS {
                actions.push(action);
            } else {
                return;
            }
        }
        request_callback(host);
    }
    fn snapshot(&self, instance: &Instance) {
        if !self.link.is_ready() {
            return;
        }
        let document = if self.link.is_creator() {
            instance.creator_presentation()
        } else {
            instance.presentation()
        };
        if let Some(mut document) = document {
            if let Some(obj) = document.as_object_mut() {
                obj.insert(
                    "hostContextMenu".to_owned(),
                    serde_json::Value::Bool(host_supports_context_menu(instance.host)),
                );
            }
            instance.push_remote_presentation(document.clone());
            self.link.send_state(document, crate::product::editor());
        }
    }
    pub fn main_thread(&self, instance: &Instance) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let Some(incoming) = self.link.poll() else {
                return;
            };
            if let Ok(mut inbox) = self.inbox.lock() {
                for line in incoming {
                    if let Some(request) = inbox.decode(&line) {
                        handle(instance, request);
                    }
                }
            }
            self.refresh.store(true, Ordering::Release);
        }
        if self.flush_retry.swap(false, Ordering::AcqRel) {
            request_flush(instance.host);
        }
        let actions = self
            .actions
            .lock()
            .ok()
            .map(|mut actions| std::mem::take(&mut *actions))
            .unwrap_or_default();
        for action in actions {
            match action {
                EditorRequest::Creator { id, command } => {
                    if let Some(failure) = self.creator.begin(id, command, |command| {
                        instance.scripted_call("request", vec![command])
                    }) {
                        self.creator_result(instance, failure);
                    }
                }
                EditorRequest::Import(Ok(import)) => {
                    if instance.restore(import.bytes) {
                        self.link
                            .status(&format!("Loaded {} into the CLAP graph.", import.name));
                    } else {
                        self.link
                            .status("Project unchanged: graph could not be prepared.");
                    }
                }
                EditorRequest::Import(Err(reason)) => {
                    self.link.status(&format!("Project unchanged: {reason}."));
                }
                EditorRequest::Assign { id, slot } => {
                    if let Some(bytes) = reassigned(instance, id, slot) {
                        if instance.restore(bytes) {
                            self.link.status(&format!("Assigned host slot {} to {}. Graph reloaded; voices and tails reset.",
                                id - HOST_SLOT_BASE + 1, slot + 1));
                        } else {
                            self.link
                                .status("Host slot unchanged: graph could not be prepared.");
                        }
                    } else {
                        self.link.status("Host slot unchanged: invalid binding.");
                    }
                }
                EditorRequest::Route { to, input, from } => {
                    if let Some(generation) = instance.request_live_route(
                        to,
                        &input,
                        from.as_ref().map(|(node, port)| (*node, port.as_str())),
                    ) {
                        self.route_pending.store(generation, Ordering::Release);
                        self.link.status("Updating graph route…");
                    } else {
                        self.link
                            .status("Graph route unchanged: invalid or unavailable.");
                    }
                }
                EditorRequest::ModRouteSet(edit) => {
                    if instance.apply_mod_route_set(&edit) {
                        self.refresh.store(true, Ordering::Release);
                    }
                }
                EditorRequest::ModRouteRemove { slot } => {
                    if instance.apply_mod_route_remove(slot) {
                        self.refresh.store(true, Ordering::Release);
                    }
                }
                EditorRequest::ModRoutesClear => {
                    if instance.apply_mod_routes_clear() {
                        self.refresh.store(true, Ordering::Release);
                    }
                }
                EditorRequest::PresetApply { index, name } => {
                    if instance.apply_preset(index, name.as_deref()) {
                        self.refresh.store(true, Ordering::Release);
                    } else {
                        self.link.status("Preset unchanged: unknown preset.");
                    }
                }
                EditorRequest::ResourceUpload { request_id, result } => match result {
                    Ok(upload) => {
                        if instance.apply_node_resource(&upload) {
                            self.link.resource_result(request_id, true, None);
                            self.refresh.store(true, Ordering::Release);
                        } else {
                            self.link.resource_result(
                                request_id,
                                false,
                                Some("node rejected the upload"),
                            );
                            self.link
                                .status("Resource unchanged: node rejected the upload.");
                        }
                    }
                    Err(reason) => {
                        self.link.resource_result(request_id, false, Some(reason));
                        self.link.status(&format!("Resource unchanged: {reason}."));
                    }
                },
                EditorRequest::NetworkConfigure(cfg) => {
                    let status = instance.set_network_config(cfg);
                    let _ = self.link.network_status(&status);
                    self.refresh.store(true, Ordering::Release);
                }
                EditorRequest::NetworkStatus => {
                    let status = instance.network_status();
                    let _ = self.link.network_status(&status);
                }
                EditorRequest::QualitySetMode(mode) => {
                    instance.set_quality_mode(mode);
                    let _ = self.link.quality_status(&instance.quality_status_json());
                    self.refresh.store(true, Ordering::Release);
                }
                EditorRequest::ParameterContextMenu { id, x, y } => {
                    #[cfg(any(target_os = "linux", target_os = "windows"))]
                    let (px, py) = {
                        let factor =
                            f64::from(self.scale_milli.load(Ordering::Acquire).max(500)) / 1000.0;
                        (
                            (f64::from(x) * factor).round() as i32,
                            (f64::from(y) * factor).round() as i32,
                        )
                    };
                    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
                    let (px, py) = (x, y);
                    popup_host_context_menu(instance.host, id, px, py);
                }
                _ => {}
            }
        }
        let outcome = self.creator.poll(
            |generation| match instance.scripted_status(generation) {
                0 => {
                    request_callback(instance.host);
                    None
                }
                status => Some(status == 1),
            },
            "Audio host rejected the creator edit",
        );
        if let Some(outcome) = outcome {
            self.creator_result(instance, outcome);
        }
        let route = self.route_pending.load(Ordering::Acquire);
        if route != 0
            && let Some(accepted) = instance.live_route_status(route)
        {
            self.route_pending.store(0, Ordering::Release);
            self.link.status(if accepted {
                "Graph route applied and saved."
            } else {
                "Graph route unchanged: audio host rejected it."
            });
        }
        if self.refresh.swap(false, Ordering::AcqRel) {
            self.snapshot(instance);
        }
    }
    pub fn stop(&self) {
        self.created.store(false, Ordering::Release);
        self.link.close();
        while self.events.pop().is_some() {}
        if let Ok(mut actions) = self.actions.lock() {
            actions.clear();
        }
    }

    fn creator_result(&self, instance: &Instance, outcome: CreatorOutcome) {
        let document = instance.creator_presentation();
        if outcome.error.is_none() {
            for (id, value) in creator_parameter_updates(document.as_ref(), &outcome.paths) {
                for kind in [
                    GuiMessageKind::Begin,
                    GuiMessageKind::Value,
                    GuiMessageKind::End,
                ] {
                    self.enqueue(
                        instance.host,
                        GuiMessage {
                            kind,
                            id,
                            value: value as f32,
                        },
                    );
                }
            }
        }
        self.link
            .creator_result(outcome.id, outcome.error, document.as_ref());
    }
}

fn request_callback(host: *const clap_host) {
    if !host.is_null()
        && let Some(callback) = unsafe { (*host).request_callback }
    {
        unsafe { callback(host) };
    }
}
pub(super) fn request_flush(host: *const clap_host) {
    if host.is_null() {
        return;
    }
    if let Some(get) = unsafe { (*host).get_extension } {
        let extension = unsafe { get(host, CLAP_EXT_PARAMS.as_ptr()) };
        if !extension.is_null() {
            let params = unsafe { &*(extension as *const clap_host_params) };
            if let Some(flush) = params.request_flush {
                unsafe { flush(host) }
            }
        }
    }
}

fn query_host_context_menu(host: *const clap_host) -> Option<&'static clap_host_context_menu> {
    if host.is_null() {
        return None;
    }
    let get = unsafe { (*host).get_extension }?;
    let mut extension = unsafe { get(host, CLAP_EXT_CONTEXT_MENU.as_ptr()) };
    if extension.is_null() {
        extension = unsafe { get(host, CLAP_EXT_CONTEXT_MENU_COMPAT.as_ptr()) };
    }
    if extension.is_null() {
        return None;
    }
    Some(unsafe { &*(extension as *const clap_host_context_menu) })
}

fn host_supports_context_menu(host: *const clap_host) -> bool {
    let Some(menu) = query_host_context_menu(host) else {
        return false;
    };
    if menu.popup.is_none() {
        return false;
    }
    menu.can_popup
        .is_none_or(|can_popup| unsafe { can_popup(host) })
}

fn popup_host_context_menu(host: *const clap_host, id: u32, x: i32, y: i32) -> bool {
    let Some(menu) = query_host_context_menu(host) else {
        return false;
    };
    if let Some(can_popup) = menu.can_popup
        && !unsafe { can_popup(host) }
    {
        return false;
    }
    let Some(popup) = menu.popup else {
        return false;
    };
    let target = clap_context_menu_target {
        kind: CLAP_CONTEXT_MENU_TARGET_KIND_PARAM,
        id,
    };
    unsafe { popup(host, &target, 0, x, y) }
}
#[cfg(target_os = "linux")]
fn bundle_with_probes() -> (
    Option<EditorBundle>,
    Vec<String>,
    Option<std::path::PathBuf>,
) {
    let Some(module) = PLUGIN_PATH.get().and_then(|p| p.canonicalize().ok()) else {
        return (None, vec!["<PLUGIN_PATH unset>".into()], None);
    };
    let Some(directory) = module.parent() else {
        return (None, vec![module.display().to_string()], Some(module));
    };
    let (bundle, probed) = manifold_plugin_host::editor::probe_child_editor_bundle(
        directory,
        directory.join("assets"),
    );
    (bundle, probed, Some(module))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn bundle_with_probes() -> (
    Option<EditorBundle>,
    Vec<String>,
    Option<std::path::PathBuf>,
) {
    let Some(module) = PLUGIN_PATH.get().and_then(|p| p.canonicalize().ok()) else {
        return (None, vec!["<PLUGIN_PATH unset>".into()], None);
    };
    #[cfg(target_os = "macos")]
    let assets = if module.is_dir() {
        module.join("Contents/Resources/assets")
    } else {
        let Some(p) = module.parent().and_then(|p| p.parent()) else {
            return (None, vec![module.display().to_string()], Some(module));
        };
        p.join("Resources/assets")
    };
    #[cfg(target_os = "windows")]
    let assets = {
        let Some(p) = module.parent() else {
            return (None, vec![module.display().to_string()], Some(module));
        };
        p.join("assets")
    };
    let (bundle, probed) =
        manifold_plugin_host::editor::probe_native_editor_bundle(module.clone(), assets);
    (bundle, probed, Some(module))
}

fn bundle() -> Option<EditorBundle> {
    bundle_with_probes().0
}

/// Native egui for the standard face, WebView for authored web faces,
/// creator mode and the Studio graph editor.
fn backend(creator: bool) -> EditorBackend {
    EditorBackend::select(
        crate::product::editor(),
        creator,
        EditorPreference::parse(crate::product::editor_backend()),
    )
}

/// An editor can open: natively (including automatic WebView fallback), or
/// from the installed WebView bundle.
fn editor_available() -> bool {
    manifold_plugin_host::editor::NATIVE_PRESENTER
        || backend(false) == EditorBackend::Native
        || bundle().is_some()
}

fn reassigned(instance: &Instance, source: u32, destination: u32) -> Option<Vec<u8>> {
    let source = source.checked_sub(HOST_SLOT_BASE)?;
    if source > u32::MAX - HOST_SLOT_BASE
        || destination > u32::MAX - HOST_SLOT_BASE
        || !crate::product::exported()
            && destination >= manifold_native::parameters::STUDIO_HOST_SLOT_COUNT as u32
    {
        return None;
    }
    let bytes = instance.state_bytes()?;
    let project = instance.parse_project(&bytes).ok()?;
    let mut bindings = project.host_bindings().to_vec();
    let current = bindings.iter().position(|binding| binding.slot == source)?;
    if let Some(displaced) = bindings
        .iter()
        .position(|binding| binding.slot == destination)
    {
        bindings[displaced].slot = source;
    }
    bindings[current].slot = destination;
    let mut document: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    manifold_native::parameters::swap_host_assignments(&mut document, source, destination);
    document["hostBindings"] = serde_json::Value::Array(
        bindings
            .iter()
            .map(|binding| {
                serde_json::json!({"slot":binding.slot,"nodeId":binding.graph_parameter >> 32,
            "id":binding.graph_parameter & u32::MAX as u64})
            })
            .collect(),
    );
    serde_json::to_vec(&document).ok()
}

/// Apply one editor request off the host main thread: capture and gesture
/// requests go straight to their lock-free mailboxes; everything that
/// rebuilds the graph waits for the host's main-thread callback.
pub(crate) fn handle(instance: &Instance, request: EditorRequest) {
    let gui = &instance.gui;
    match request {
        EditorRequest::Ready => {
            instance.editor_open.store(true, Ordering::Release);
            gui.link.mark_ready();
            gui.request_refresh(instance.host);
            request_callback(instance.host);
        }
        EditorRequest::CaptureStart { node, length } => {
            let accepted = match length {
                Some(CaptureLength::Bars(bars)) => instance.request_capture_bars(node, bars),
                Some(CaptureLength::Seconds(seconds)) => {
                    instance.request_capture_seconds(node, seconds)
                }
                None => false,
            };
            if accepted {
                gui.link.status("Freezing the selected source…");
            } else {
                gui.link.capture_result(
                    false,
                    "Capture could not start. Play the DAW transport for bar timing, or choose a shorter window.",
                );
            }
        }
        EditorRequest::CaptureFinish { instrument } => {
            match instance.finish_capture(instrument, "DAW capture") {
                Some(true) => {
                    gui.snapshot(instance);
                    gui.link.capture_result(true, "Captured source published. New notes use this take; compatible capture history was retained.");
                }
                Some(false) => gui
                    .link
                    .capture_result(false, "Capture failed; the project was not changed."),
                None => {}
            }
        }
        EditorRequest::CaptureFreeArm { node } => {
            if instance.request_capture_free_arm(node) {
                gui.link
                    .status("Free capture armed. Press Stop free capture to publish.");
            } else {
                gui.link.capture_result(false, "Free capture request was rejected. Keep the DAW processing audio and try again.");
            }
        }
        EditorRequest::CaptureFreeStop { node } => {
            if instance.request_capture_free_stop(node) {
                gui.link.status("Freezing free capture…");
            } else {
                gui.link.capture_result(false, "Free capture request was rejected. Keep the DAW processing audio and try again.");
            }
        }
        EditorRequest::Gesture { kind, id, value } => {
            let message = GuiMessage {
                kind,
                id,
                value: value as f32,
            };
            while gui.created.load(Ordering::Acquire) && !gui.enqueue(instance.host, message) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        EditorRequest::MidiNote { on, note, velocity } => {
            let ev = if on {
                manifold_plugin_host::GuiMidiEvent::NoteOn { note, velocity }
            } else {
                manifold_plugin_host::GuiMidiEvent::NoteOff { note }
            };
            instance.push_gui_midi(ev);
        }
        EditorRequest::MidiPanic => {
            instance.push_gui_midi(manifold_plugin_host::GuiMidiEvent::Panic);
        }
        EditorRequest::NodeCommand { node_ids, op, args } => {
            if op == manifold_core::graph_cmd::MORPH_CLEAR && node_ids.contains(&0) {
                let _ = instance.clear_persisted_morph_bank();
                gui.refresh.store(true, Ordering::Release);
                if let Some(host) = unsafe { instance.host.as_ref() }
                    && let Some(request_callback) = host.request_callback
                {
                    unsafe { request_callback(instance.host) };
                }
            } else {
                for node_id in node_ids {
                    if let Some(cmd) =
                        manifold_plugin_host::LiveNodeCommand::apply(u64::from(node_id), op, &args)
                    {
                        let _ = instance.push_live_node_command(cmd);
                    }
                }
            }
        }
        EditorRequest::EditorStateSet { state, merge } => {
            // Persist immediately off the audio thread so rapid close-after-edit
            // or a full action queue can never discard editor UI state.
            let _ = instance.set_editor_state(state, merge);
        }
        action @ (EditorRequest::Creator { .. }
        | EditorRequest::Import(_)
        | EditorRequest::Assign { .. }
        | EditorRequest::Route { .. }
        | EditorRequest::ModRouteSet(_)
        | EditorRequest::ModRouteRemove { .. }
        | EditorRequest::ModRoutesClear
        | EditorRequest::PresetApply { .. }
        | EditorRequest::ResourceUpload { .. }
        | EditorRequest::NetworkConfigure(_)
        | EditorRequest::NetworkStatus
        | EditorRequest::QualitySetMode(_)
        | EditorRequest::ParameterContextMenu { .. }) => gui.submit(instance.host, action),
    }
}

pub(crate) static GUI: clap_plugin_gui = clap_plugin_gui {
    is_api_supported: Some(supported),
    get_preferred_api: Some(preferred),
    create: Some(create),
    destroy: Some(destroy),
    set_scale: Some(scale),
    get_size: Some(size),
    can_resize: Some(can_resize),
    get_resize_hints: Some(resize_hints),
    adjust_size: Some(adjust),
    set_size: Some(set_size),
    set_parent: Some(parent),
    set_transient: None,
    suggest_title: None,
    show: Some(show),
    hide: Some(hide),
};
unsafe extern "C" fn supported(
    _plugin: *const clap_plugin,
    api: *const c_char,
    floating: bool,
) -> bool {
    crate::ffi_guard(false, || {
        !floating && !api.is_null() && unsafe { CStr::from_ptr(api) } == WINDOW_API
    })
}
unsafe extern "C" fn preferred(
    _plugin: *const clap_plugin,
    api: *mut *const c_char,
    floating: *mut bool,
) -> bool {
    crate::ffi_guard(false, || {
        if api.is_null() || floating.is_null() {
            return false;
        }
        unsafe {
            *api = WINDOW_API.as_ptr();
            *floating = false;
        }
        true
    })
}
unsafe extern "C" fn create(
    plugin: *const clap_plugin,
    api: *const c_char,
    floating: bool,
) -> bool {
    crate::ffi_guard(false, || {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return false;
        };
        if !unsafe { supported(plugin, api, floating) } || !editor_available() {
            return false;
        }
        instance
            .gui
            .created
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    })
}
unsafe extern "C" fn destroy(plugin: *const clap_plugin) {
    crate::ffi_guard_void(|| {
        if let Some(instance) = unsafe { get(plugin) } {
            instance.editor_open.store(false, Ordering::Release);
            instance.gui.stop()
        }
    });
}
unsafe extern "C" fn scale(plugin: *const clap_plugin, value: f64) -> bool {
    crate::ffi_guard(false, || unsafe { scale_inner(plugin, value) })
}
fn logical_to_surface_size(logical_w: u32, logical_h: u32, scale_milli: u32) -> (u32, u32) {
    // Per CLAP gui spec, X11 and Win32 report physical pixels; Cocoa uses logical points.
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        let factor = f64::from(scale_milli.max(500)) / 1000.0;
        (
            (f64::from(logical_w) * factor).round().max(1.0) as u32,
            (f64::from(logical_h) * factor).round().max(1.0) as u32,
        )
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = scale_milli;
        (logical_w, logical_h)
    }
}

fn surface_to_logical_size(surface_w: u32, surface_h: u32, scale_milli: u32) -> (u32, u32) {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        let factor = f64::from(scale_milli.max(500)) / 1000.0;
        (
            (f64::from(surface_w) / factor).round().max(1.0) as u32,
            (f64::from(surface_h) / factor).round().max(1.0) as u32,
        )
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = scale_milli;
        (surface_w, surface_h)
    }
}

unsafe fn scale_inner(plugin: *const clap_plugin, value: f64) -> bool {
    let Some(instance) = (unsafe { get(plugin) }) else {
        return false;
    };
    if !value.is_finite() || !(0.5..=4.0).contains(&value) {
        return false;
    }
    if backend(instance.has_creator()) != EditorBackend::Native {
        return false;
    }
    let scale_milli = (value * 1000.0).round() as u32;
    instance
        .gui
        .scale_milli
        .store(scale_milli, Ordering::Release);
    if instance.gui.link.is_open() {
        instance.gui.link.set_scale(value as f32);
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            let (phys_w, phys_h) = logical_to_surface_size(
                instance.gui.width.load(Ordering::Acquire),
                instance.gui.height.load(Ordering::Acquire),
                scale_milli,
            );
            instance.gui.link.resize(phys_w, phys_h);
        }
    }
    true
}
unsafe extern "C" fn size(plugin: *const clap_plugin, width: *mut u32, height: *mut u32) -> bool {
    crate::ffi_guard(false, || unsafe { size_inner(plugin, width, height) })
}
unsafe fn size_inner(plugin: *const clap_plugin, width: *mut u32, height: *mut u32) -> bool {
    let Some(instance) = (unsafe { get(plugin) }) else {
        return false;
    };
    if width.is_null() || height.is_null() {
        return false;
    }
    let logical_w = instance.gui.width.load(Ordering::Acquire);
    let logical_h = instance.gui.height.load(Ordering::Acquire);
    let scale_milli = instance.gui.scale_milli.load(Ordering::Acquire);
    let (out_w, out_h) = logical_to_surface_size(logical_w, logical_h, scale_milli);
    unsafe {
        *width = out_w;
        *height = out_h;
    }
    true
}
fn instance_resize_policy(instance: &Instance) -> EditorResizePolicy {
    let native = backend(instance.has_creator()) == EditorBackend::Native;
    resize_policy(crate::product::editor(), native)
}

unsafe extern "C" fn can_resize(plugin: *const clap_plugin) -> bool {
    crate::ffi_guard(false, || {
        unsafe { get(plugin) }.is_some_and(|instance| instance_resize_policy(instance).resizable)
    })
}
unsafe extern "C" fn resize_hints(
    plugin: *const clap_plugin,
    hints: *mut clap_gui_resize_hints,
) -> bool {
    crate::ffi_guard(false, || {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return false;
        };
        if hints.is_null() {
            return false;
        }
        let policy = instance_resize_policy(instance);
        unsafe {
            *hints = clap_gui_resize_hints {
                can_resize_horizontally: policy.resizable,
                can_resize_vertically: policy.resizable,
                preserve_aspect_ratio: policy.preserve_aspect_ratio,
                aspect_ratio_width: policy.aspect_width,
                aspect_ratio_height: policy.aspect_height,
            };
        }
        true
    })
}
unsafe extern "C" fn adjust(plugin: *const clap_plugin, width: *mut u32, height: *mut u32) -> bool {
    crate::ffi_guard(false, || {
        let Some(instance) = (unsafe { get(plugin) }) else {
            return false;
        };
        if width.is_null() || height.is_null() {
            return false;
        }
        let policy = instance_resize_policy(instance);
        if !policy.resizable {
            return unsafe { size(plugin, width, height) };
        }
        let cur_w = instance.gui.width.load(Ordering::Acquire);
        let cur_h = instance.gui.height.load(Ordering::Acquire);
        let scale_milli = instance.gui.scale_milli.load(Ordering::Acquire);
        let prop_logical =
            surface_to_logical_size(unsafe { *width }, unsafe { *height }, scale_milli);
        let (lw, lh) = policy.constrain_size((cur_w, cur_h), prop_logical);
        let (out_w, out_h) = logical_to_surface_size(lw, lh, scale_milli);
        unsafe {
            *width = out_w;
            *height = out_h;
        }
        true
    })
}
unsafe extern "C" fn set_size(plugin: *const clap_plugin, width: u32, height: u32) -> bool {
    crate::ffi_guard(false, || unsafe { set_size_inner(plugin, width, height) })
}
unsafe fn set_size_inner(plugin: *const clap_plugin, width: u32, height: u32) -> bool {
    let Some(instance) = (unsafe { get(plugin) }) else {
        return false;
    };
    if width == 0 || height == 0 {
        return false;
    }
    let policy = instance_resize_policy(instance);
    if !policy.resizable {
        let mut expected_w = 0;
        let mut expected_h = 0;
        if !unsafe { size(plugin, &mut expected_w, &mut expected_h) }
            || width != expected_w
            || height != expected_h
        {
            return false;
        }
        if instance.gui.link.is_open() {
            instance.gui.link.resize(width, height);
        }
        return true;
    }
    let scale_milli = instance.gui.scale_milli.load(Ordering::Acquire);
    let (logical_w, logical_h) = surface_to_logical_size(width, height, scale_milli);
    if logical_w < policy.min_width
        || logical_w > policy.max_width
        || logical_h < policy.min_height
        || logical_h > policy.max_height
    {
        return false;
    }
    // Apply host-negotiated dimensions verbatim without running a second rounding pass.
    instance.gui.width.store(logical_w, Ordering::Release);
    instance.gui.height.store(logical_h, Ordering::Release);
    if instance.gui.link.is_open() {
        instance.gui.link.resize(width, height);
    }
    true
}
unsafe extern "C" fn parent(plugin: *const clap_plugin, window: *const clap_window) -> bool {
    crate::ffi_guard(false, || unsafe { parent_inner(plugin, window) })
}
unsafe fn parent_inner(plugin: *const clap_plugin, window: *const clap_window) -> bool {
    let Some(instance) = (unsafe { get(plugin) }) else {
        return false;
    };
    if !instance.gui.created.load(Ordering::Acquire) || window.is_null() {
        return false;
    }
    let window = unsafe { &*window };
    if !unsafe { supported(plugin, window.api, false) } {
        return false;
    }
    if instance.gui.link.is_open() {
        return false;
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let (session, creator) = {
        let creator = instance.has_creator();
        #[cfg(target_os = "macos")]
        let parent = unsafe { window.specific.cocoa } as usize;
        #[cfg(target_os = "windows")]
        let parent = unsafe { window.specific.win32 } as usize;
        if parent == 0 {
            return false;
        }
        let mut phys_w = 0;
        let mut phys_h = 0;
        let _ = unsafe { size(plugin, &mut phys_w, &mut phys_h) };
        let host = instance.host as usize;
        let (found_bundle, probed_paths, module_path) = bundle_with_probes();
        let ctx = manifold_plugin_host::editor::EditorOpenContext {
            surface: "clap",
            device_name: crate::product::name().to_owned(),
            assets_hint: found_bundle.as_ref().map(|b| b.assets.clone()),
            module_path,
            probed_paths,
        };
        let Some(session) = (unsafe {
            EditorSession::open_embedded_with_context(
                backend(creator),
                found_bundle.as_ref(),
                parent,
                (phys_w, phys_h),
                creator,
                ctx,
                move || request_callback(host as *const clap_host),
            )
        }) else {
            return false;
        };
        (session, creator)
    };
    #[cfg(target_os = "linux")]
    let (session, creator) = {
        let xid = unsafe { window.specific.x11 };
        if xid == 0 {
            return false;
        }
        let creator = instance.has_creator();
        let mut phys_w = 0;
        let mut phys_h = 0;
        let _ = unsafe { size(plugin, &mut phys_w, &mut phys_h) };
        let address = instance as *const Instance as usize;
        let (found_bundle, probed_paths, module_path) = bundle_with_probes();
        let ctx = manifold_plugin_host::editor::EditorOpenContext {
            surface: "clap",
            device_name: crate::product::name().to_owned(),
            assets_hint: found_bundle.as_ref().map(|b| b.assets.clone()),
            module_path,
            probed_paths,
        };
        let Some(session) = EditorSession::open_with_context(
            backend(creator),
            found_bundle.as_ref(),
            xid as usize,
            (phys_w, phys_h),
            creator,
            ctx,
            move |output, _running| {
                let instance = unsafe { &*(address as *const Instance) };
                manifold_plugin_host::editor::read_requests(BufReader::new(output), |request| {
                    handle(instance, request);
                    true
                });
            },
        ) else {
            return false;
        };
        (session, creator)
    };
    if !instance.gui.link.install(session, creator) {
        return false;
    }
    let scale_val = instance.gui.scale_milli.load(Ordering::Acquire) as f32 / 1000.0;
    if (scale_val - 1.0).abs() > 1e-3 {
        instance.gui.link.set_scale(scale_val);
    }
    true
}
unsafe extern "C" fn show(plugin: *const clap_plugin) -> bool {
    crate::ffi_guard(false, || {
        unsafe { get(plugin) }.is_some_and(|instance| instance.gui.link.command(SHOW_COMMAND))
    })
}
unsafe extern "C" fn hide(plugin: *const clap_plugin) -> bool {
    crate::ffi_guard(false, || {
        unsafe { get(plugin) }.is_some_and(|instance| instance.gui.link.command(HIDE_COMMAND))
    })
}

#[cfg(test)]
mod assignment_tests {
    use super::*;
    mod fixture {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../manifold-native/tests/support/mixer_scale.rs"
        ));
    }

    #[test]
    fn mixer_wide_local_ids_survive_slot_swap_and_move() {
        let instance = Instance::new(std::ptr::null(), crate::graph_descriptor());
        assert!(instance.restore(fixture::wide_mixer()));
        let swapped = reassigned(&instance, HOST_SLOT_BASE, 1).unwrap();
        fixture::assert_mixer_assignments(&swapped, 1, 0);
        assert!(instance.restore(swapped));
        let moved = reassigned(&instance, HOST_SLOT_BASE + 1, 17).unwrap();
        fixture::assert_mixer_assignments(&moved, 17, 0);
        assert!(instance.restore(moved));
    }
    #[test]
    fn clap_host_context_menu_popup_forwards_param_target_and_falls_back_gracefully() {
        use std::ffi::c_void;
        use std::sync::Mutex;

        #[derive(Debug, PartialEq, Eq)]
        struct PopupCall {
            kind: u32,
            id: u32,
            screen: i32,
            x: i32,
            y: i32,
        }

        static LAST_CALL: Mutex<Option<PopupCall>> = Mutex::new(None);
        static CAN_POPUP: AtomicBool = AtomicBool::new(true);

        unsafe extern "C" fn mock_can_popup(_host: *const clap_host) -> bool {
            CAN_POPUP.load(Ordering::Acquire)
        }
        unsafe extern "C" fn mock_popup(
            _host: *const clap_host,
            target: *const clap_context_menu_target,
            screen_index: i32,
            x: i32,
            y: i32,
        ) -> bool {
            let t = unsafe { *target };
            *LAST_CALL.lock().unwrap() = Some(PopupCall {
                kind: t.kind,
                id: t.id,
                screen: screen_index,
                x,
                y,
            });
            true
        }
        static MENU_EXT: clap_host_context_menu = clap_host_context_menu {
            populate: None,
            perform: None,
            can_popup: Some(mock_can_popup),
            popup: Some(mock_popup),
        };
        unsafe extern "C" fn mock_get_ext(
            _host: *const clap_host,
            ext_id: *const c_char,
        ) -> *const c_void {
            if !ext_id.is_null() && unsafe { CStr::from_ptr(ext_id) } == CLAP_EXT_CONTEXT_MENU {
                &MENU_EXT as *const clap_host_context_menu as *const c_void
            } else {
                std::ptr::null()
            }
        }
        let host = clap_host {
            clap_version: clap_sys::version::CLAP_VERSION,
            host_data: std::ptr::null_mut(),
            name: c"TestHost".as_ptr(),
            vendor: c"Test".as_ptr(),
            url: c"".as_ptr(),
            version: c"1.0".as_ptr(),
            get_extension: Some(mock_get_ext),
            request_restart: None,
            request_process: None,
            request_callback: None,
        };

        CAN_POPUP.store(true, Ordering::Release);
        *LAST_CALL.lock().unwrap() = None;
        assert!(popup_host_context_menu(&host, HOST_SLOT_BASE + 3, 180, 72));
        assert_eq!(
            *LAST_CALL.lock().unwrap(),
            Some(PopupCall {
                kind: CLAP_CONTEXT_MENU_TARGET_KIND_PARAM,
                id: HOST_SLOT_BASE + 3,
                screen: 0,
                x: 180,
                y: 72,
            })
        );

        CAN_POPUP.store(false, Ordering::Release);
        assert!(!popup_host_context_menu(&host, HOST_SLOT_BASE + 3, 180, 72));
        assert!(!popup_host_context_menu(
            std::ptr::null(),
            HOST_SLOT_BASE,
            0,
            0
        ));
    }

    #[test]
    fn clap_gui_exposes_resize_hints_and_updates_size() {
        let instance = Instance::new(std::ptr::null(), crate::graph_descriptor());
        let plugin = clap_plugin {
            desc: crate::graph_descriptor(),
            plugin_data: &*instance as *const Instance as *mut std::ffi::c_void,
            init: None,
            destroy: None,
            activate: None,
            deactivate: None,
            start_processing: None,
            stop_processing: None,
            reset: None,
            process: None,
            get_extension: None,
            on_main_thread: None,
        };
        assert!(unsafe { can_resize(&plugin) });
        let mut hints = clap_gui_resize_hints {
            can_resize_horizontally: false,
            can_resize_vertically: false,
            preserve_aspect_ratio: true,
            aspect_ratio_width: 0,
            aspect_ratio_height: 0,
        };
        assert!(unsafe { resize_hints(&plugin, &mut hints) });
        assert!(hints.can_resize_horizontally);
        assert!(hints.can_resize_vertically);
        assert!(hints.aspect_ratio_width > 0 && hints.aspect_ratio_height > 0);

        let mut w = 900;
        let mut h = 540;
        assert!(unsafe { adjust(&plugin, &mut w, &mut h) });
        assert!(unsafe { set_size(&plugin, w, h) });
        let mut got_w = 0;
        let mut got_h = 0;
        assert!(unsafe { size(&plugin, &mut got_w, &mut got_h) });
        assert_eq!((got_w, got_h), (w, h));

        // High-DPI physical sizing preserves 16:9 aspect ratio (1600x900 @ 2x -> 3200x1800).
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            assert_eq!(logical_to_surface_size(1600, 900, 2000), (3200, 1800));
            assert_eq!(surface_to_logical_size(3200, 1800, 2000), (1600, 900));
        }
    }
}
