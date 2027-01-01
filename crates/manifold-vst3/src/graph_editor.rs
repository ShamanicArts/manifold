//! VST3 editor view: the standard face drawn natively (Linux) or the web
//! editor (authored web faces, creator mode, Studio graph editor), with host
//! edits delivered on VST3's UI run-loop timer.

use std::ffi::{CStr, c_char, c_void};
#[cfg(target_os = "linux")]
use std::io::BufReader;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crossbeam_queue::ArrayQueue;
use manifold_plugin_host::GuiMidiEvent;
use manifold_plugin_host::editor::{
    CaptureLength, CreatorEdits, CreatorOutcome, EditorBackend, EditorBundle, EditorLink,
    EditorPreference, EditorRequest, EditorResizePolicy, EditorSession, GestureKind,
    creator_parameter_updates, preferred_size, resize_policy,
};
#[cfg(target_os = "linux")]
use vst3::ComRef;
use vst3::{Class, ComPtr, ComWrapper, Steinberg::Vst::*, Steinberg::*};

use crate::graph_controller::GraphShared;
use manifold_native::parameters::HOST_SLOT_BASE;
#[cfg(target_os = "linux")]
use vst3::Steinberg::Linux::*;

#[cfg(target_os = "linux")]
const PLATFORM_TYPE: FIDString = kPlatformTypeX11EmbedWindowID;
#[cfg(target_os = "macos")]
const PLATFORM_TYPE: FIDString = kPlatformTypeNSView;
#[cfg(target_os = "windows")]
const PLATFORM_TYPE: FIDString = kPlatformTypeHWND;

const MAX_MESSAGES: usize = 256;

#[derive(Clone, Copy)]
struct Message {
    kind: GestureKind,
    id: u32,
    value: f64,
}

struct State {
    shared: Arc<GraphShared>,
    messages: ArrayQueue<Message>,
    midi_events: ArrayQueue<GuiMidiEvent>,
    /// Non-gesture requests, applied on the UI run-loop tick.
    actions: ArrayQueue<EditorRequest>,
    link: EditorLink,
    last_sent: AtomicU64,
    pending_route: Mutex<Option<u64>>,
    creator: CreatorEdits,
    creator_tick: AtomicU64,
    plug_view: AtomicUsize,
    attached: AtomicBool,
    scale_milli: AtomicU32,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    inbox: Mutex<manifold_plugin_host::editor::EditorInbox>,
}

impl State {
    fn new(shared: Arc<GraphShared>) -> Arc<Self> {
        Arc::new(Self {
            shared,
            messages: ArrayQueue::new(MAX_MESSAGES),
            midi_events: ArrayQueue::new(128),
            actions: ArrayQueue::new(64),
            link: EditorLink::new(),
            last_sent: AtomicU64::new(u64::MAX),
            pending_route: Mutex::new(None),
            creator: CreatorEdits::new(),
            creator_tick: AtomicU64::new(0),
            plug_view: AtomicUsize::new(0),
            attached: AtomicBool::new(false),
            scale_milli: AtomicU32::new(1000),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            inbox: Mutex::new(Default::default()),
        })
    }

    fn supports_host_context_menu(&self) -> bool {
        let handler = self
            .shared
            .handler
            .lock()
            .ok()
            .and_then(|handler| handler.clone());
        handler
            .and_then(|h| h.cast::<IComponentHandler3>())
            .is_some()
    }

    fn popup_host_context_menu(&self, id: u32, x: i32, y: i32) -> bool {
        if !self.attached.load(Ordering::Acquire) {
            return false;
        }
        let plug_view = self.plug_view.load(Ordering::Acquire) as *mut IPlugView;
        if plug_view.is_null() {
            return false;
        }
        let handler = self
            .shared
            .handler
            .lock()
            .ok()
            .and_then(|handler| handler.clone());
        let Some(handler) = handler else {
            return false;
        };
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        let (px, py) = {
            let factor = f64::from(self.scale_milli.load(Ordering::Acquire).max(500)) / 1000.0;
            (
                (f64::from(x) * factor).round() as i32,
                (f64::from(y) * factor).round() as i32,
            )
        };
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        let (px, py) = (x, y);
        popup_vst3_context_menu(&handler, plug_view, id, px, py)
    }

    /// Route one decoded editor request into the tick's queues. `retry`
    /// says whether a full queue may be waited on (reader thread) or the
    /// request dropped (UI thread).
    fn accept(&self, request: EditorRequest, retry: &dyn Fn() -> bool) {
        match request {
            EditorRequest::Ready => {
                self.last_sent.store(u64::MAX, Ordering::Release);
                self.link.mark_ready();
            }
            EditorRequest::CaptureStart { length: None, .. } => {}
            EditorRequest::Gesture { kind, id, value } => {
                let message = Message { kind, id, value };
                while self.messages.push(message).is_err() && retry() {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            EditorRequest::MidiNote { on, note, velocity } => {
                let ev = if on {
                    GuiMidiEvent::NoteOn { note, velocity }
                } else {
                    GuiMidiEvent::NoteOff { note }
                };
                let _ = self.midi_events.push(ev);
            }
            EditorRequest::MidiPanic => {
                let _ = self.midi_events.push(GuiMidiEvent::Panic);
            }
            EditorRequest::EditorStateSet { state, merge } => {
                // Commit immediately to GraphShared's off-audio Mutex so closing the
                // editor before the next UI timer tick never loses the final update.
                let _ = self.shared.set_editor_state(state, merge);
            }
            mut action => {
                while let Err(rejected) = self.actions.push(action) {
                    if !retry() {
                        return;
                    }
                    action = rejected;
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
        }
    }

    fn send_snapshot(&self) -> bool {
        let document = if self.link.is_creator() {
            self.shared.creator_presentation()
        } else {
            self.shared.snapshot()
        };
        document.is_some_and(|mut document| {
            if let Some(obj) = document.as_object_mut() {
                obj.insert(
                    "hostContextMenu".to_owned(),
                    serde_json::Value::Bool(self.supports_host_context_menu()),
                );
            }
            self.link.send_state(document, crate::product::editor())
        })
    }

    fn tick(&self) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let Some(incoming) = self.link.poll() else {
                return;
            };
            if let Ok(mut inbox) = self.inbox.lock() {
                for line in incoming {
                    if let Some(request) = inbox.decode(&line) {
                        self.accept(request, &|| false);
                    }
                }
            }
        }
        let mut action_status = None;
        for _ in 0..16 {
            let Some(action) = self.actions.pop() else {
                break;
            };
            let heavy = matches!(
                action,
                EditorRequest::Creator { .. }
                    | EditorRequest::Import(_)
                    | EditorRequest::Assign { .. }
                    | EditorRequest::Route { .. }
                    | EditorRequest::ResourceUpload { .. }
            );
            let status = match action {
                EditorRequest::Creator { id, command } => {
                    if let Some(failure) = self
                        .creator
                        .begin(id, command, |command| self.shared.creator_request(command))
                    {
                        self.creator_result(failure);
                    }
                    None
                }
                EditorRequest::Import(Ok(import)) => Some((
                    match self.shared.import_project(&import.bytes) {
                        Ok(()) => format!("Loaded {} into the DAW graph.", import.name),
                        Err(reason) => format!("Project unchanged: {reason}."),
                    },
                    None,
                )),
                EditorRequest::Import(Err(reason)) => {
                    Some((format!("Project unchanged: {reason}."), None))
                }
                EditorRequest::Assign { id, slot } => Some((
                    match self.shared.reassign_slot(id, slot) {
                        Ok(()) => format!(
                            "Assigned host slot {} to slot {}. Graph reloaded; active voices and effect tails reset. Existing automation may reach a different control.",
                            id - HOST_SLOT_BASE + 1,
                            slot + 1
                        ),
                        Err(reason) => format!("Host slot unchanged: {reason}."),
                    },
                    None,
                )),
                EditorRequest::Route { to, input, from } => Some((
                    match self.shared.request_route(
                        to,
                        &input,
                        from.as_ref().map(|(node, port)| (*node, port.as_str())),
                    ) {
                        Ok(generation) => {
                            if let Ok(mut pending) = self.pending_route.lock() {
                                *pending = Some(generation);
                            }
                            "Route queued for the next audio block.".to_owned()
                        }
                        Err(reason) => format!("Route unchanged: {reason}."),
                    },
                    None,
                )),
                EditorRequest::CaptureStart {
                    node,
                    length: Some(CaptureLength::Seconds(seconds)),
                } => Some(match self.shared.capture_start(node, seconds) {
                    Ok(()) => (
                        format!("Freezing {seconds} seconds from capture node {node}…"),
                        None,
                    ),
                    Err(reason) => (format!("Capture failed: {reason}."), Some(false)),
                }),
                EditorRequest::CaptureStart {
                    node,
                    length: Some(CaptureLength::Bars(bars)),
                } => Some(match self.shared.capture_start_bars(node, bars) {
                    Ok(()) => (
                        format!("Freezing {bars} bars from capture node {node}…"),
                        None,
                    ),
                    Err(reason) => (
                        format!(
                            "Capture failed: {reason}. Play the DAW transport to supply tempo and meter."
                        ),
                        Some(false),
                    ),
                }),
                EditorRequest::CaptureFreeArm { node } => {
                    Some(match self.shared.capture_free_arm(node) {
                        Ok(()) => (
                            format!(
                                "Free capture armed from node {node}. Press Stop free capture to publish."
                            ),
                            None,
                        ),
                        Err(reason) => (format!("Capture failed: {reason}."), Some(false)),
                    })
                }
                EditorRequest::CaptureFreeStop { node } => {
                    Some(match self.shared.capture_free_stop(node) {
                        Ok(()) => (format!("Freezing free capture from node {node}…"), None),
                        Err(reason) => (format!("Capture failed: {reason}."), Some(false)),
                    })
                }
                EditorRequest::CaptureFinish { instrument } => {
                    match self.shared.capture_finish(instrument) {
                        Ok(None) => None,
                        Ok(Some(true)) => Some((
                            "Captured source published. New notes use this take; compatible capture history was retained."
                                .to_owned(),
                            Some(true),
                        )),
                        Ok(Some(false)) => Some((
                            "Capture failed; the project was not changed.".to_owned(),
                            Some(false),
                        )),
                        Err(reason) => Some((format!("Capture failed: {reason}."), Some(false))),
                    }
                }
                EditorRequest::ModRouteSet(edit) => match self.shared.mod_route_set(&edit) {
                    Ok(()) => None,
                    Err(reason) => Some((format!("Modulation unchanged: {reason}."), None)),
                },
                EditorRequest::ModRouteRemove { slot } => {
                    match self.shared.mod_route_remove(slot) {
                        Ok(()) => None,
                        Err(reason) => Some((format!("Modulation unchanged: {reason}."), None)),
                    }
                }
                EditorRequest::ModRoutesClear => match self.shared.mod_routes_clear() {
                    Ok(()) => None,
                    Err(reason) => Some((format!("Modulation unchanged: {reason}."), None)),
                },
                EditorRequest::PresetApply { index, name } => {
                    match self.shared.apply_preset(index, name.as_deref()) {
                        Ok(()) => None,
                        Err(reason) => Some((format!("Preset unchanged: {reason}."), None)),
                    }
                }
                EditorRequest::ResourceUpload { request_id, result } => match result {
                    Ok(upload) => match self.shared.upload_node_resource(&upload) {
                        Ok(()) => {
                            self.link.resource_result(request_id, true, None);
                            None
                        }
                        Err(reason) => {
                            self.link.resource_result(request_id, false, Some(reason));
                            Some((format!("Resource unchanged: {reason}."), None))
                        }
                    },
                    Err(reason) => {
                        self.link.resource_result(request_id, false, Some(reason));
                        Some((format!("Resource unchanged: {reason}."), None))
                    }
                },
                EditorRequest::NodeCommand { node_ids, op, args } => {
                    match self.shared.send_node_command(&node_ids, op, &args) {
                        Ok(()) => None,
                        Err(reason) => Some((format!("Node command failed: {reason}."), None)),
                    }
                }
                EditorRequest::NetworkConfigure(cfg) => match self.shared.network_configure(&cfg) {
                    Ok(status) => {
                        let _ = self.link.network_status(&status);
                        None
                    }
                    Err(reason) => Some((format!("Network configuration failed: {reason}."), None)),
                },
                EditorRequest::NetworkStatus => match self.shared.network_status() {
                    Ok(status) => {
                        let _ = self.link.network_status(&status);
                        None
                    }
                    Err(reason) => Some((format!("Network status unavailable: {reason}."), None)),
                },
                EditorRequest::QualitySetMode(mode) => match self.shared.quality_set_mode(mode) {
                    Ok(quality) => {
                        let _ = self.link.quality_status(&quality);
                        None
                    }
                    Err(reason) => Some((format!("Quality mode unchanged: {reason}."), None)),
                },
                EditorRequest::ParameterContextMenu { id, x, y } => {
                    self.popup_host_context_menu(id, x, y);
                    None
                }
                EditorRequest::Ready
                | EditorRequest::Gesture { .. }
                | EditorRequest::MidiNote { .. }
                | EditorRequest::MidiPanic
                | EditorRequest::EditorStateSet { .. }
                | EditorRequest::CaptureStart { length: None, .. } => None,
            };
            if status.is_some() {
                action_status = status;
            }
            if heavy {
                break;
            }
        }
        let outcome = self.creator.poll(
            |generation| match self.shared.creator_status(generation) {
                Ok(0) => None,
                status => Some(matches!(status, Ok(1))),
            },
            "Native host rejected the creator edit",
        );
        if let Some(outcome) = outcome {
            self.creator_result(outcome);
        }
        while let Some(ev) = self.midi_events.pop() {
            self.shared.send_gui_midi(ev);
        }
        let handler = self
            .shared
            .handler
            .lock()
            .ok()
            .and_then(|handler| handler.clone());
        if let Some(handler) = handler.as_ref() {
            while let Some(message) = self.messages.pop() {
                match message.kind {
                    GestureKind::Begin => {
                        unsafe { handler.beginEdit(message.id) };
                    }
                    GestureKind::Value => {
                        if unsafe { handler.performEdit(message.id, message.value) } == kResultOk {
                            self.shared.set_value(message.id, message.value);
                        }
                    }
                    GestureKind::End => {
                        unsafe { handler.endEdit(message.id) };
                    }
                }
            }
        }
        if !self.link.is_ready() {
            return;
        }
        let route_status = self.pending_route.lock().ok().and_then(|mut pending| {
            let generation = (*pending)?;
            match self.shared.finish_route(generation) {
                Ok(None) => None,
                Ok(Some(true)) => {
                    *pending = None;
                    Some("Graph route applied and saved.".to_owned())
                }
                Ok(Some(false)) => {
                    *pending = None;
                    Some("Graph route rejected; project unchanged.".to_owned())
                }
                Err(reason) => {
                    *pending = None;
                    Some(format!("Route status failed: {reason}."))
                }
            }
        });
        let current = self.shared.version();
        let tick_n = self.creator_tick.fetch_add(1, Ordering::Relaxed);
        let periodic_refresh = if self.link.is_creator() {
            tick_n.is_multiple_of(6)
        } else {
            tick_n.is_multiple_of(12)
        };
        if (self.last_sent.load(Ordering::Acquire) != current || periodic_refresh)
            && self.send_snapshot()
        {
            self.last_sent.store(current, Ordering::Release);
        }
        match action_status {
            Some((message, Some(ok))) => self.link.capture_result(ok, &message),
            Some((message, None)) => self.link.status(&message),
            None => {}
        }
        if let Some(message) = route_status {
            self.link.status(&message);
        }
    }

    fn creator_result(&self, outcome: CreatorOutcome) {
        let document = self.shared.creator_presentation();
        if outcome.error.is_none() {
            for (id, value) in creator_parameter_updates(document.as_ref(), &outcome.paths) {
                if let Some(handler) = self
                    .shared
                    .handler
                    .lock()
                    .ok()
                    .and_then(|handler| handler.clone())
                {
                    unsafe {
                        handler.beginEdit(id);
                        handler.performEdit(id, value);
                        handler.endEdit(id);
                    }
                    self.shared.set_value(id, value);
                }
            }
        }
        self.link
            .creator_result(outcome.id, outcome.error, document.as_ref());
    }

    fn stop(&self) {
        self.last_sent.store(u64::MAX, Ordering::Release);
        self.link.close();
        while self.messages.pop().is_some() {}
        while self.midi_events.pop().is_some() {}
        while self.actions.pop().is_some() {}
    }
}

#[cfg(target_os = "linux")]
struct Timer(Arc<State>);
#[cfg(target_os = "linux")]
impl Class for Timer {
    type Interfaces = (ITimerHandler,);
}
#[cfg(target_os = "linux")]
impl ITimerHandlerTrait for Timer {
    unsafe fn onTimer(&self) {
        self.0.tick();
    }
}

#[cfg(target_os = "linux")]
struct TimerRegistration {
    loop_ref: ComPtr<IRunLoop>,
    handler: ComPtr<ITimerHandler>,
}
#[cfg(target_os = "linux")]
impl TimerRegistration {
    fn stop(self) {
        unsafe {
            self.loop_ref.unregisterTimer(self.handler.as_ptr());
        }
    }
}
#[cfg(any(target_os = "macos", target_os = "windows"))]
struct TimerRegistration;
#[cfg(any(target_os = "macos", target_os = "windows"))]
impl TimerRegistration {
    fn stop(self) {}
}

struct View {
    state: Arc<State>,
    timer: Mutex<Option<TimerRegistration>>,
    width: AtomicU32,
    height: AtomicU32,
    scale_milli: AtomicU32,
}
impl View {
    fn new(shared: Arc<GraphShared>) -> Self {
        let native = backend(shared.has_creator()) == EditorBackend::Native;
        let (w, h) = preferred_size(crate::product::editor(), native);
        Self {
            state: State::new(shared),
            timer: Mutex::new(None),
            width: AtomicU32::new(w),
            height: AtomicU32::new(h),
            scale_milli: AtomicU32::new(1000),
        }
    }
    fn resize_policy(&self) -> EditorResizePolicy {
        let native = backend(self.state.shared.has_creator()) == EditorBackend::Native;
        resize_policy(crate::product::editor(), native)
    }
    fn stop_timer(&self) {
        if let Ok(mut timer) = self.timer.lock()
            && let Some(timer) = timer.take()
        {
            timer.stop();
        }
    }
}
impl Drop for View {
    fn drop(&mut self) {
        self.state.plug_view.store(0, Ordering::Release);
        self.stop_timer();
        self.state.stop();
    }
}
impl Class for View {
    type Interfaces = (IPlugView, IPlugViewContentScaleSupport);
}

impl IPlugViewContentScaleSupportTrait for View {
    unsafe fn setContentScaleFactor(
        &self,
        factor: IPlugViewContentScaleSupport_::ScaleFactor,
    ) -> tresult {
        if !factor.is_finite() || !(0.5..=4.0).contains(&factor) {
            return kInvalidArgument;
        }
        if backend(self.state.shared.has_creator()) != EditorBackend::Native {
            return kResultFalse;
        }
        let milli = (factor * 1000.0).round() as u32;
        self.scale_milli.store(milli, Ordering::Release);
        self.state.scale_milli.store(milli, Ordering::Release);
        if self.state.link.is_open() {
            self.state.link.set_scale(factor);
        }
        kResultOk
    }
}

impl IPlugViewTrait for View {
    unsafe fn isPlatformTypeSupported(&self, kind: FIDString) -> tresult {
        if kind.is_null() {
            return kResultFalse;
        }
        if unsafe { CStr::from_ptr(kind) } == unsafe { CStr::from_ptr(PLATFORM_TYPE) } {
            kResultTrue
        } else {
            kResultFalse
        }
    }

    unsafe fn attached(&self, parent: *mut c_void, kind: FIDString) -> tresult {
        if parent.is_null() || unsafe { self.isPlatformTypeSupported(kind) } != kResultTrue {
            return kResultFalse;
        }
        if self.state.link.is_open() {
            return kResultFalse;
        }
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let (session, creator) = {
            let creator = self.state.shared.has_creator();
            let initial_size = (
                self.width.load(Ordering::Acquire),
                self.height.load(Ordering::Acquire),
            );
            let state = Arc::downgrade(&self.state);
            let (found_bundle, probed_paths, module_path) = bundle_with_probes();
            let ctx = manifold_plugin_host::editor::EditorOpenContext {
                surface: "vst3",
                device_name: crate::product::name().to_owned(),
                assets_hint: found_bundle.as_ref().map(|b| b.assets.clone()),
                module_path,
                probed_paths,
            };
            let Some(session) = (unsafe {
                EditorSession::open_embedded_with_context(
                    backend(creator),
                    found_bundle.as_ref(),
                    parent as usize,
                    initial_size,
                    creator,
                    ctx,
                    move || {
                        if let Some(state) = state.upgrade() {
                            state.tick();
                        }
                    },
                )
            }) else {
                return kResultFalse;
            };
            (session, creator)
        };
        #[cfg(target_os = "linux")]
        let (session, creator) = {
            let creator = self.state.shared.has_creator();
            let state = self.state.clone();
            let initial_size = (
                self.width.load(Ordering::Acquire),
                self.height.load(Ordering::Acquire),
            );
            let (found_bundle, probed_paths, module_path) = bundle_with_probes();
            let ctx = manifold_plugin_host::editor::EditorOpenContext {
                surface: "vst3",
                device_name: crate::product::name().to_owned(),
                assets_hint: found_bundle.as_ref().map(|b| b.assets.clone()),
                module_path,
                probed_paths,
            };
            let Some(session) = EditorSession::open_with_context(
                backend(creator),
                found_bundle.as_ref(),
                parent as usize,
                initial_size,
                creator,
                ctx,
                move |output, running| {
                    let live = || running.load(Ordering::Acquire);
                    manifold_plugin_host::editor::read_requests(
                        BufReader::new(output),
                        |request| {
                            if !live() {
                                return false;
                            }
                            state.accept(request, &live);
                            true
                        },
                    );
                },
            ) else {
                return kResultFalse;
            };
            (session, creator)
        };
        if self.state.link.install(session, creator) {
            self.state.attached.store(true, Ordering::Release);
            let scale = self.scale_milli.load(Ordering::Acquire) as f32 / 1000.0;
            if (scale - 1.0).abs() > 1e-3 {
                self.state.link.set_scale(scale);
            }
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn removed(&self) -> tresult {
        self.state.attached.store(false, Ordering::Release);
        self.state.stop();
        kResultOk
    }
    unsafe fn onWheel(&self, _distance: f32) -> tresult {
        kResultFalse
    }
    unsafe fn onKeyDown(&self, key: char16, key_code: int16, modifiers: int16) -> tresult {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let (code, text, mod_bits) = translate_vst3_key(key, key_code, modifiers);
            if self.state.link.handle_key(code, text, true, mod_bits) {
                self.state.tick();
                return kResultOk;
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (key, key_code, modifiers);
        kResultFalse
    }
    unsafe fn onKeyUp(&self, key: char16, key_code: int16, modifiers: int16) -> tresult {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let (code, text, mod_bits) = translate_vst3_key(key, key_code, modifiers);
            if self.state.link.handle_key(code, text, false, mod_bits) {
                self.state.tick();
                return kResultOk;
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = (key, key_code, modifiers);
        kResultFalse
    }
    unsafe fn getSize(&self, size: *mut ViewRect) -> tresult {
        if size.is_null() {
            return kInvalidArgument;
        }
        unsafe {
            *size = ViewRect {
                left: 0,
                top: 0,
                right: self.width.load(Ordering::Acquire) as i32,
                bottom: self.height.load(Ordering::Acquire) as i32,
            };
        }
        kResultOk
    }
    unsafe fn onSize(&self, size: *mut ViewRect) -> tresult {
        if size.is_null() {
            return kInvalidArgument;
        }
        let size = unsafe { &*size };
        let w = (size.right - size.left).max(0) as u32;
        let h = (size.bottom - size.top).max(0) as u32;
        let policy = self.resize_policy();
        let cur_w = self.width.load(Ordering::Acquire);
        let cur_h = self.height.load(Ordering::Acquire);
        if !policy.resizable {
            return if w == cur_w && h == cur_h {
                if self.state.link.is_open() {
                    self.state.link.resize(w, h);
                }
                kResultOk
            } else {
                kResultFalse
            };
        }
        if w < policy.min_width
            || w > policy.max_width
            || h < policy.min_height
            || h > policy.max_height
        {
            return kResultFalse;
        }
        // Apply host-negotiated dimensions verbatim without running a second rounding pass.
        self.width.store(w, Ordering::Release);
        self.height.store(h, Ordering::Release);
        if self.state.link.is_open() {
            self.state.link.resize(w, h);
        }
        kResultOk
    }
    unsafe fn onFocus(&self, state: TBool) -> tresult {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        self.state.link.set_focus(state != 0);
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = state;
        kResultOk
    }
    unsafe fn setFrame(&self, frame: *mut IPlugFrame) -> tresult {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let _ = frame;
            return kResultOk;
        }
        #[cfg(target_os = "linux")]
        {
            self.stop_timer();
            let Some(frame) = (unsafe { ComRef::from_raw(frame) }) else {
                return kResultOk;
            };
            let Some(loop_ref) = frame.cast::<IRunLoop>() else {
                return kResultFalse;
            };
            let handler = ComWrapper::new(Timer(self.state.clone()))
                .to_com_ptr::<ITimerHandler>()
                .unwrap();
            if unsafe { loop_ref.registerTimer(handler.as_ptr(), 16) } != kResultOk {
                return kResultFalse;
            }
            if let Ok(mut timer) = self.timer.lock() {
                *timer = Some(TimerRegistration { loop_ref, handler });
                kResultOk
            } else {
                unsafe {
                    loop_ref.unregisterTimer(handler.as_ptr());
                }
                kResultFalse
            }
        }
    }
    unsafe fn canResize(&self) -> tresult {
        if self.resize_policy().resizable {
            kResultTrue
        } else {
            kResultFalse
        }
    }
    unsafe fn checkSizeConstraint(&self, size: *mut ViewRect) -> tresult {
        if size.is_null() {
            return kInvalidArgument;
        }
        let policy = self.resize_policy();
        if !policy.resizable {
            return unsafe { self.getSize(size) };
        }
        let rect = unsafe { &mut *size };
        let cur = (
            self.width.load(Ordering::Acquire),
            self.height.load(Ordering::Acquire),
        );
        let prop = (
            (rect.right - rect.left).max(0) as u32,
            (rect.bottom - rect.top).max(0) as u32,
        );
        let (w, h) = policy.constrain_size(cur, prop);
        rect.right = rect.left + w as i32;
        rect.bottom = rect.top + h as i32;
        kResultOk
    }
}

fn popup_vst3_context_menu(
    handler: &ComPtr<IComponentHandler>,
    plug_view: *mut IPlugView,
    id: u32,
    x: i32,
    y: i32,
) -> bool {
    if plug_view.is_null() {
        return false;
    }
    let Some(handler3) = handler.cast::<IComponentHandler3>() else {
        return false;
    };
    let param_id: ParamID = id;
    let raw_menu = unsafe { handler3.createContextMenu(plug_view, &param_id) };
    let Some(menu) = (unsafe { ComPtr::from_raw(raw_menu) }) else {
        return false;
    };
    unsafe { menu.popup(x, y) == kResultOk }
}

pub(crate) fn create_view(name: *const c_char, shared: Arc<GraphShared>) -> *mut IPlugView {
    if name.is_null()
        || unsafe { CStr::from_ptr(name) }.to_bytes() != b"editor"
        || !(manifold_plugin_host::editor::NATIVE_PRESENTER
            || backend(false) == EditorBackend::Native
            || bundle().is_some())
    {
        return null_mut();
    }
    let view = View::new(shared);
    let state = view.state.clone();
    let ptr = ComWrapper::new(view)
        .to_com_ptr::<IPlugView>()
        .unwrap()
        .into_raw();
    state.plug_view.store(ptr as usize, Ordering::Release);
    ptr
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

/// VST3 bundle: `Contents/<arch>/Plugin.so|.dylib|.vst3` beside
/// `Contents/Resources/assets`.
fn bundle_with_probes() -> (
    Option<EditorBundle>,
    Vec<String>,
    Option<std::path::PathBuf>,
) {
    let Some(module) = manifold_plugin_host::editor::loaded_module_path() else {
        return (None, vec!["<loaded_module_path unavailable>".into()], None);
    };
    let Some(module_parent) = module.parent() else {
        return (None, vec![module.display().to_string()], Some(module));
    };
    let Some(contents_dir) = module_parent.parent() else {
        return (None, vec![module.display().to_string()], Some(module));
    };
    let assets = contents_dir.join("Resources/assets");
    #[cfg(target_os = "linux")]
    let (bundle, probed) =
        manifold_plugin_host::editor::probe_child_editor_bundle(module_parent, assets);
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let (bundle, probed) =
        manifold_plugin_host::editor::probe_native_editor_bundle(module.clone(), assets);
    (bundle, probed, Some(module))
}

fn bundle() -> Option<EditorBundle> {
    bundle_with_probes().0
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn translate_vst3_key(key: char16, key_code: int16, modifiers: int16) -> (u32, Option<char>, u32) {
    let vk = key_code as VirtualKeyCodes;
    let mut code = match vk {
        VirtualKeyCodes_::KEY_TAB => 1,
        VirtualKeyCodes_::KEY_RETURN | VirtualKeyCodes_::KEY_ENTER => 2,
        VirtualKeyCodes_::KEY_SPACE => 3,
        VirtualKeyCodes_::KEY_ESCAPE => 4,
        VirtualKeyCodes_::KEY_BACK => 5,
        VirtualKeyCodes_::KEY_DELETE => 6,
        VirtualKeyCodes_::KEY_LEFT => 7,
        VirtualKeyCodes_::KEY_RIGHT => 8,
        VirtualKeyCodes_::KEY_UP => 9,
        VirtualKeyCodes_::KEY_DOWN => 10,
        VirtualKeyCodes_::KEY_HOME => 11,
        VirtualKeyCodes_::KEY_END => 12,
        VirtualKeyCodes_::KEY_PAGEUP => 13,
        VirtualKeyCodes_::KEY_PAGEDOWN => 14,
        _ => 0,
    };
    let text = char::from_u32(u32::from(key));
    if code == 0
        && let Some(ch) = text
    {
        code = match ch {
            '\t' => 1,
            '\r' | '\n' => 2,
            ' ' => 3,
            '\u{001B}' => 4,
            '\u{0008}' => 5,
            '\u{007F}' => 6,
            ';' => 15,
            '0'..='9' => ch as u32,
            'a'..='z' => ch.to_ascii_uppercase() as u32,
            'A'..='Z' => ch as u32,
            _ => 0,
        };
    }
    let m = modifiers as KeyModifier;
    let mut mod_bits = 0u32;
    if m & KeyModifier_::kShiftKey != 0 {
        mod_bits |= 1;
    }
    if m & KeyModifier_::kControlKey != 0 {
        mod_bits |= 2;
    }
    if m & KeyModifier_::kAlternateKey != 0 {
        mod_bits |= 4;
    }
    if m & KeyModifier_::kCommandKey != 0 {
        mod_bits |= 8;
    }
    (code, text, mod_bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vst3_key_translation_maps_navigation_and_modifiers() {
        assert_eq!(
            translate_vst3_key(0, VirtualKeyCodes_::KEY_TAB as i16, 0),
            (1, Some('\0'), 0)
        );
        assert_eq!(
            translate_vst3_key(
                0,
                VirtualKeyCodes_::KEY_UP as i16,
                KeyModifier_::kShiftKey as i16
            ),
            (9, Some('\0'), 1)
        );
        assert_eq!(translate_vst3_key(b'\t' as u16, 0, 0), (1, Some('\t'), 0));
    }
    struct MockContextMenu {
        popped: Arc<Mutex<Option<(i32, i32)>>>,
        dropped: Arc<std::sync::atomic::AtomicBool>,
    }
    impl Drop for MockContextMenu {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::Release);
        }
    }
    impl Class for MockContextMenu {
        type Interfaces = (IContextMenu,);
    }
    impl IContextMenuTrait for MockContextMenu {
        unsafe fn getItemCount(&self) -> int32 {
            0
        }
        unsafe fn getItem(
            &self,
            _index: int32,
            _item: *mut IContextMenu_::Item,
            _target: *mut *mut IContextMenuTarget,
        ) -> tresult {
            kResultFalse
        }
        unsafe fn addItem(
            &self,
            _item: *const IContextMenu_::Item,
            _target: *mut IContextMenuTarget,
        ) -> tresult {
            kResultOk
        }
        unsafe fn removeItem(
            &self,
            _item: *const IContextMenu_::Item,
            _target: *mut IContextMenuTarget,
        ) -> tresult {
            kResultOk
        }
        unsafe fn popup(&self, x: UCoord, y: UCoord) -> tresult {
            *self.popped.lock().unwrap() = Some((x, y));
            kResultOk
        }
    }

    struct MockHandlerWithMenu {
        seen_param: Arc<Mutex<Option<(usize, u32)>>>,
        popped: Arc<Mutex<Option<(i32, i32)>>>,
        menu_dropped: Arc<std::sync::atomic::AtomicBool>,
        return_null: bool,
    }
    impl Class for MockHandlerWithMenu {
        type Interfaces = (IComponentHandler, IComponentHandler3);
    }
    impl IComponentHandlerTrait for MockHandlerWithMenu {
        unsafe fn beginEdit(&self, _id: ParamID) -> tresult {
            kResultOk
        }
        unsafe fn performEdit(&self, _id: ParamID, _value: ParamValue) -> tresult {
            kResultOk
        }
        unsafe fn endEdit(&self, _id: ParamID) -> tresult {
            kResultOk
        }
        unsafe fn restartComponent(&self, _flags: int32) -> tresult {
            kResultOk
        }
    }
    impl IComponentHandler3Trait for MockHandlerWithMenu {
        unsafe fn createContextMenu(
            &self,
            plug_view: *mut IPlugView,
            param_id: *const ParamID,
        ) -> *mut IContextMenu {
            let pid = unsafe { *param_id };
            *self.seen_param.lock().unwrap() = Some((plug_view as usize, pid));
            if self.return_null {
                return null_mut();
            }
            ComWrapper::new(MockContextMenu {
                popped: self.popped.clone(),
                dropped: self.menu_dropped.clone(),
            })
            .to_com_ptr::<IContextMenu>()
            .unwrap()
            .into_raw()
        }
    }

    struct MockBasicHandler;
    impl Class for MockBasicHandler {
        type Interfaces = (IComponentHandler,);
    }
    impl IComponentHandlerTrait for MockBasicHandler {
        unsafe fn beginEdit(&self, _id: ParamID) -> tresult {
            kResultOk
        }
        unsafe fn performEdit(&self, _id: ParamID, _value: ParamValue) -> tresult {
            kResultOk
        }
        unsafe fn endEdit(&self, _id: ParamID) -> tresult {
            kResultOk
        }
        unsafe fn restartComponent(&self, _flags: int32) -> tresult {
            kResultOk
        }
    }

    #[test]
    fn vst3_context_menu_invokes_handler3_popup_and_releases_menu() {
        let seen_param = Arc::new(Mutex::new(None));
        let popped = Arc::new(Mutex::new(None));
        let menu_dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let handler = ComWrapper::new(MockHandlerWithMenu {
            seen_param: seen_param.clone(),
            popped: popped.clone(),
            menu_dropped: menu_dropped.clone(),
            return_null: false,
        })
        .to_com_ptr::<IComponentHandler>()
        .unwrap();
        let fake_view = 0x1234usize as *mut IPlugView;
        assert!(popup_vst3_context_menu(
            &handler,
            fake_view,
            HOST_SLOT_BASE + 5,
            210,
            95
        ));
        assert_eq!(
            *seen_param.lock().unwrap(),
            Some((0x1234, HOST_SLOT_BASE + 5))
        );
        assert_eq!(*popped.lock().unwrap(), Some((210, 95)));
        assert!(
            menu_dropped.load(Ordering::Acquire),
            "IContextMenu COM ref must be released after popup"
        );

        let null_handler = ComWrapper::new(MockHandlerWithMenu {
            seen_param: Arc::new(Mutex::new(None)),
            popped: Arc::new(Mutex::new(None)),
            menu_dropped: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            return_null: true,
        })
        .to_com_ptr::<IComponentHandler>()
        .unwrap();
        assert!(!popup_vst3_context_menu(
            &null_handler,
            fake_view,
            HOST_SLOT_BASE,
            10,
            20
        ));

        let basic_handler = ComWrapper::new(MockBasicHandler)
            .to_com_ptr::<IComponentHandler>()
            .unwrap();
        assert!(!popup_vst3_context_menu(
            &basic_handler,
            fake_view,
            HOST_SLOT_BASE,
            10,
            20
        ));
    }

    #[test]
    fn vst3_check_size_constraint_handles_side_grips_and_aspect_ratio() {
        let policy = EditorResizePolicy::from_editor_json(
            br#"{"presentation":{"webView":{"width":960,"height":600,"resizable":true,"preserveAspectRatio":true,"minWidth":640,"minHeight":400,"maxWidth":1600,"maxHeight":1000}}}"#,
            false,
        );
        // Simulate VST3 checkSizeConstraint on horizontal-only, vertical-only, and corner drags.
        let mut rect = ViewRect {
            left: 10,
            top: 20,
            right: 10 + 1120,
            bottom: 20 + 600,
        };
        let (w, h) = policy.constrain_size(
            (960, 600),
            (
                (rect.right - rect.left) as u32,
                (rect.bottom - rect.top) as u32,
            ),
        );
        rect.right = rect.left + w as i32;
        rect.bottom = rect.top + h as i32;
        assert_eq!(
            (rect.right - rect.left, rect.bottom - rect.top),
            (1120, 700)
        );

        // Vertical edge drag
        let (w2, h2) = policy.constrain_size((1120, 700), (1120, 800));
        assert_eq!((w2, h2), (1280, 800));
    }
}
