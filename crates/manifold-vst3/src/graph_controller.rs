//! Project-sized VST3 parameter surface for arbitrary authored graph projects.

use std::collections::BTreeMap;
use std::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use manifold_native::parameters::{HOST_SLOT_BASE, HostParameterDisplay, host_parameter_displays};
use manifold_native::project::NativeProject;
use manifold_plugin_host::{NetworkConfig, NetworkStatus, QualityMode};
use manifold_project_js::package::ProjectPackage;
use vst3::{Class, ComPtr, ComRef, Steinberg::Vst::*, Steinberg::*, uid};

#[cfg(test)]
use crate::graph_contract::DEFAULT_PROJECT;
use crate::graph_contract::{
    BYPASS_PARAM_ID, MIDI_CONTROLLERS, MIDI_CTRL_AFTERTOUCH, MIDI_CTRL_PITCH_BEND,
    MIDI_PARAMS_PER_BUS, PROGRAM_CHANGE_PARAM_ID, decode_midi_param_coords, encode_midi_param,
    normalized_values, slot_descriptors,
};
use crate::util::{copy_wstring, read_project_stream, utf16_string};

/// The controller shares the processor's process-wide custom node registry.
fn parse_project(bytes: &[u8]) -> Result<NativeProject, manifold_native::project::ProjectError> {
    NativeProject::parse_with_registry(bytes, &manifold_plugin_host::default_node_registry())
}

pub(crate) struct GraphController {
    pub(crate) shared: Arc<GraphShared>,
}

type ControllerPreset = (String, Vec<(usize, f64)>);

pub(crate) struct GraphShared {
    parameters: Mutex<ControllerParameters>,
    presets: Mutex<Vec<ControllerPreset>>,
    project: Mutex<Vec<u8>>,
    pub handler: Mutex<Option<ComPtr<IComponentHandler>>>,
    host: Mutex<Option<ComPtr<IHostApplication>>>,
    peer: Mutex<Option<ComPtr<IConnectionPoint>>>,
    presentation: Mutex<serde_json::Value>,
    version: AtomicU64,
    bypassed: AtomicBool,
    selected_program: AtomicU32,
    midi_input_buses: AtomicI32,
    midi_param_values: Mutex<BTreeMap<u32, f64>>,
    editor_state: Mutex<serde_json::Value>,
}

fn count_midi_input_buses(bytes: &[u8]) -> i32 {
    serde_json::from_slice::<serde_json::Value>(bytes)
        .ok()
        .and_then(|doc| {
            doc["signal"]["nodes"].as_array().map(|nodes| {
                nodes
                    .iter()
                    .filter(|n| n["type"].as_str() == Some("midi-input"))
                    .count()
            })
        })
        .unwrap_or(1)
        .max(1) as i32
}

struct ControllerParameters {
    normalized: BTreeMap<usize, f64>,
    defaults: BTreeMap<usize, f64>,
    displays: BTreeMap<usize, HostParameterDisplay>,
}

#[derive(Default)]
pub(crate) struct ProcessorTelemetry {
    pub analysis: Option<serde_json::Value>,
    pub mod_telemetry: Option<serde_json::Value>,
    pub morph_telemetry: Option<serde_json::Value>,
    pub node_meters: Option<serde_json::Value>,
    pub network: Option<serde_json::Value>,
    pub quality: Option<serde_json::Value>,
}

fn network_status_from_json(value: &serde_json::Value) -> Option<NetworkStatus> {
    NetworkStatus::from_json(value)
}

impl GraphShared {
    fn replace_parameters(&self, values: BTreeMap<usize, f64>, project: &NativeProject) -> bool {
        let Ok(mut current) = self.parameters.lock() else {
            return false;
        };
        let displays = host_parameter_displays(project, &slot_descriptors(project));
        let changed = !current.normalized.keys().eq(values.keys())
            || crate::product::exported()
                && displays.iter().any(|(slot, display)| {
                    display.parameter.map(|p| (p.min, p.max, p.discrete))
                        != current
                            .displays
                            .get(slot)
                            .and_then(|d| d.parameter)
                            .map(|p| (p.min, p.max, p.discrete))
                        || Some(display.default_value)
                            != current.displays.get(slot).map(|d| d.default_value)
                });
        *current = ControllerParameters {
            displays,
            defaults: values.clone(),
            normalized: values,
        };
        if let Ok(mut presets) = self.presets.lock() {
            let surface =
                manifold_native::parameters::HostSurface::for_product(crate::product::exported());
            *presets = project
                .presets()
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    (
                        p.name.clone(),
                        project.preset_host_values(i, surface).unwrap_or_default(),
                    )
                })
                .collect();
        }
        changed
    }

    pub fn has_parameter(&self, id: u32) -> bool {
        if id == BYPASS_PARAM_ID {
            return true;
        }
        if id == PROGRAM_CHANGE_PARAM_ID {
            return self.presets.lock().is_ok_and(|p| !p.is_empty());
        }
        if let Some((bus, _, _)) = decode_midi_param_coords(id) {
            return (0..self.midi_input_buses.load(Ordering::Acquire)).contains(&bus);
        }
        GraphController::slot(id).is_some_and(|slot| {
            self.parameters
                .lock()
                .is_ok_and(|p| p.normalized.contains_key(&slot))
        })
    }

    fn notify_parameters(&self, changed: bool, io_changed: bool) {
        if let Some(handler) = self.handler.lock().ok().and_then(|handler| handler.clone()) {
            unsafe {
                handler.restartComponent(
                    RestartFlags_::kParamValuesChanged
                        | RestartFlags_::kParamTitlesChanged
                        | RestartFlags_::kLatencyChanged
                        | if changed {
                            RestartFlags_::kReloadComponent
                        } else {
                            0
                        }
                        | if io_changed {
                            RestartFlags_::kIoChanged
                        } else {
                            0
                        },
                );
            }
        }
    }

    fn script_message(
        &self,
        kind: &std::ffi::CStr,
        key: &std::ffi::CStr,
        bytes: &[u8],
        reply: &std::ffi::CStr,
    ) -> Result<Vec<u8>, &'static str> {
        let (message, peer) = self.capture_message(kind)?;
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        if !bytes.is_empty()
            && unsafe {
                attributes.setBinary(key.as_ptr(), bytes.as_ptr().cast(), bytes.len() as u32)
            } != kResultOk
        {
            return Err("host rejected creator message");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("Native creator rejected the request");
        }
        let mut data: *const c_void = std::ptr::null();
        let mut size = 0;
        if unsafe { attributes.getBinary(reply.as_ptr(), &mut data, &mut size) } != kResultOk
            || data.is_null()
            || size == 0
        {
            return Err("missing creator reply");
        }
        Ok(unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) }.to_vec())
    }

    pub fn has_creator(&self) -> bool {
        self.project
            .lock()
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|project| project["liveAuthoring"]["format"] == "manifold.live-project")
    }

    pub fn creator_presentation(&self) -> Option<serde_json::Value> {
        let bytes = self
            .script_message(
                c"manifold.graph.creator.presentation.v1",
                c"unused",
                &[],
                c"presentation",
            )
            .ok()?;
        let view: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        let mut graph = view["graph"].clone();
        graph["liveAuthoring"] = serde_json::json!({"format":"manifold.live-project","version":1,"source":view["source"],"view":view["view"],"eventState":view["eventState"],"eventStateSchema":view["eventStateSchema"]});
        let graph = serde_json::to_vec(&graph).ok()?;
        let project = parse_project(&graph).ok()?;
        let mut current = self.project.lock().ok()?;
        if *current == graph {
            return Some(view);
        }
        *current = graph.clone();
        drop(current);
        *self.presentation.lock().ok()? = presentation(&graph, &project)?;
        self.midi_input_buses
            .store(count_midi_input_buses(&graph), Ordering::Release);
        let values = normalized_values(&slot_descriptors(&project));
        let changed = self.replace_parameters(values, &project);
        self.notify_parameters(changed, false);
        Some(view)
    }

    pub fn creator_request(&self, command: serde_json::Value) -> Result<u64, &'static str> {
        let bytes = serde_json::to_vec(&serde_json::json!({"method":"request","args":[command]}))
            .map_err(|_| "invalid creator request")?;
        let generation = self.script_message(
            c"manifold.graph.script.call.v1",
            c"call",
            &bytes,
            c"generation",
        )?;
        Ok(u64::from_le_bytes(
            generation
                .as_slice()
                .try_into()
                .map_err(|_| "invalid creator generation")?,
        ))
    }

    pub fn creator_status(&self, generation: u64) -> Result<u8, &'static str> {
        let status = self.script_message(
            c"manifold.graph.script.status.v1",
            c"generation",
            &generation.to_le_bytes(),
            c"status",
        )?;
        status.first().copied().ok_or("missing creator status")
    }

    pub fn request_route(
        &self,
        to: u32,
        input: &str,
        from: Option<(u32, &str)>,
    ) -> Result<u64, &'static str> {
        let (message, peer) = self.capture_message(c"manifold.graph.route.v1")?;
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        let route = serde_json::json!({"to":to,"input":input,"from":from.map(|(node, _)| node),
            "output":from.map(|(_, output)| output)});
        let bytes = serde_json::to_vec(&route).map_err(|_| "invalid route")?;
        if unsafe {
            attributes.setBinary(c"route".as_ptr(), bytes.as_ptr().cast(), bytes.len() as u32)
        } != kResultOk
        {
            return Err("host rejected route message");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor rejected route");
        }
        let mut data: *const c_void = std::ptr::null();
        let mut size = 0;
        if unsafe { attributes.getBinary(c"generation".as_ptr(), &mut data, &mut size) }
            != kResultOk
            || data.is_null()
            || size != 8
        {
            return Err("missing route generation");
        }
        Ok(u64::from_le_bytes(
            unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 8) }
                .try_into()
                .unwrap(),
        ))
    }

    /// The processor supplies the published document only after the callback applies the route.
    pub fn finish_route(&self, generation: u64) -> Result<Option<bool>, &'static str> {
        let (message, peer) = self.capture_message(c"manifold.graph.route.status.v1")?;
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        if unsafe {
            attributes.setBinary(
                c"generation".as_ptr(),
                generation.to_le_bytes().as_ptr().cast(),
                8,
            )
        } != kResultOk
        {
            return Err("host rejected route status request");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor route status unavailable");
        }
        let mut data: *const c_void = std::ptr::null();
        let mut size = 0;
        if unsafe { attributes.getBinary(c"status".as_ptr(), &mut data, &mut size) } != kResultOk
            || data.is_null()
            || size != 1
        {
            return Err("missing route status");
        }
        match unsafe { *data.cast::<u8>() } {
            0 => Ok(None),
            2 => Ok(Some(false)),
            1 => {
                let mut project_data: *const c_void = std::ptr::null();
                let mut project_size = 0;
                if unsafe {
                    attributes.getBinary(c"project".as_ptr(), &mut project_data, &mut project_size)
                } != kResultOk
                    || project_data.is_null()
                    || project_size == 0
                {
                    return Err("missing published route project");
                }
                let bytes = unsafe {
                    std::slice::from_raw_parts(project_data.cast::<u8>(), project_size as usize)
                };
                let project =
                    parse_project(bytes).map_err(|_| "invalid published route project")?;
                let next = presentation(bytes, &project).ok_or("invalid route presentation")?;
                *self
                    .presentation
                    .lock()
                    .map_err(|_| "presentation unavailable")? = next;
                *self.project.lock().map_err(|_| "project unavailable")? = bytes.to_vec();
                self.version.fetch_add(1, Ordering::Release);
                Ok(Some(true))
            }
            _ => Err("invalid route status"),
        }
    }

    fn capture_message(
        &self,
        id: &std::ffi::CStr,
    ) -> Result<(ComPtr<IMessage>, ComPtr<IConnectionPoint>), &'static str> {
        let host = self
            .host
            .lock()
            .map_err(|_| "host unavailable")?
            .clone()
            .ok_or("host message service unavailable")?;
        let peer = self
            .peer
            .lock()
            .map_err(|_| "processor unavailable")?
            .clone()
            .ok_or("processor connection unavailable")?;
        let mut cid = IMessage_iid;
        let mut iid = IMessage_iid;
        let mut raw: *mut c_void = std::ptr::null_mut();
        if unsafe { host.createInstance(&mut cid, &mut iid, &mut raw) } != kResultOk {
            return Err("host cannot create a capture message");
        }
        let message = unsafe { ComPtr::<IMessage>::from_raw(raw as *mut IMessage) }
            .ok_or("host returned an empty capture message")?;
        unsafe { message.setMessageID(id.as_ptr()) };
        Ok((message, peer))
    }

    pub fn capture_start(&self, node: u32, seconds: f64) -> Result<(), &'static str> {
        if node == 0 || !seconds.is_finite() || seconds <= 0.0 {
            return Err("invalid capture window");
        }
        self.capture_window(node, seconds, c"manifold.graph.capture.start.v1")
    }

    pub fn capture_start_bars(&self, node: u32, bars: f64) -> Result<(), &'static str> {
        if node == 0 || !bars.is_finite() || bars <= 0.0 {
            return Err("invalid bar window");
        }
        self.capture_window(node, bars, c"manifold.graph.capture.bars.v1")
    }

    pub fn capture_free_arm(&self, node: u32) -> Result<(), &'static str> {
        self.capture_free_command(node, c"manifold.graph.capture.free.arm.v1")
    }

    pub fn capture_free_stop(&self, node: u32) -> Result<(), &'static str> {
        self.capture_free_command(node, c"manifold.graph.capture.free.stop.v1")
    }

    fn capture_free_command(&self, node: u32, kind: &std::ffi::CStr) -> Result<(), &'static str> {
        if node == 0 {
            return Err("invalid capture source");
        }
        let (message, peer) = self.capture_message(kind)?;
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        let request = node.to_le_bytes();
        if unsafe { attributes.setBinary(c"node".as_ptr(), request.as_ptr().cast(), 4) }
            != kResultOk
        {
            return Err("host rejected free capture request");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor rejected free capture request");
        }
        Ok(())
    }

    fn capture_window(
        &self,
        node: u32,
        window: f64,
        kind: &std::ffi::CStr,
    ) -> Result<(), &'static str> {
        let (message, peer) = self.capture_message(kind)?;
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        let mut request = [0_u8; 12];
        request[..4].copy_from_slice(&node.to_le_bytes());
        request[4..].copy_from_slice(&window.to_le_bytes());
        if unsafe { attributes.setBinary(c"request".as_ptr(), request.as_ptr().cast(), 12) }
            != kResultOk
        {
            return Err("host rejected capture request");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor rejected capture request");
        }
        Ok(())
    }

    /// None means still freezing; true means portable state was returned and
    /// adopted by this controller. The processor owns the prepared graph swap.
    pub fn capture_finish(&self, instrument: u32) -> Result<Option<bool>, &'static str> {
        if instrument == 0 {
            return Err("invalid sample instrument");
        }
        let (message, peer) = self.capture_message(c"manifold.graph.capture.finish.v1")?;
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        let request = instrument.to_le_bytes();
        if unsafe { attributes.setBinary(c"instrument".as_ptr(), request.as_ptr().cast(), 4) }
            != kResultOk
        {
            return Err("host rejected capture result request");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor could not finish capture");
        }
        let mut data: *const c_void = std::ptr::null();
        let mut size = 0;
        if unsafe { attributes.getBinary(c"status".as_ptr(), &mut data, &mut size) } != kResultOk
            || data.is_null()
            || size != 1
        {
            return Err("missing capture status");
        }
        let status = unsafe { *(data.cast::<u8>()) };
        if status == 0 {
            return Ok(None);
        }
        if status == 2 {
            return Ok(Some(false));
        }
        if status != 1 {
            return Err("invalid capture status");
        }
        let mut project_data: *const c_void = std::ptr::null();
        let mut project_size = 0;
        if unsafe {
            attributes.getBinary(c"project".as_ptr(), &mut project_data, &mut project_size)
        } != kResultOk
            || project_data.is_null()
            || project_size == 0
        {
            return Err("missing captured project");
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(project_data.cast::<u8>(), project_size as usize) };
        let project = parse_project(bytes).map_err(|_| "invalid captured project")?;
        let next = presentation(bytes, &project).ok_or("unsupported captured presentation")?;
        self.midi_input_buses
            .store(count_midi_input_buses(bytes), Ordering::Release);
        let values = normalized_values(&slot_descriptors(&project));
        *self
            .presentation
            .lock()
            .map_err(|_| "presentation unavailable")? = next;
        *self.project.lock().map_err(|_| "project unavailable")? = bytes.to_vec();
        let parameters_changed = self.replace_parameters(values, &project);
        self.version.fetch_add(1, Ordering::Release);
        self.notify_parameters(parameters_changed, false);
        Ok(Some(true))
    }

    pub fn import_project(&self, bytes: &[u8]) -> Result<(), &'static str> {
        let project = parse_project(bytes).map_err(|_| "invalid graph project")?;
        let next = presentation(bytes, &project).ok_or("unsupported graph presentation")?;
        let io_changed = {
            let previous = self.project.lock().map_err(|_| "project unavailable")?;
            let previous = parse_project(&previous).map_err(|_| "previous project unavailable")?;
            match (previous.io_layout(), project.io_layout()) {
                (None, None) => false,
                (Some(a), Some(b)) => a.inputs != b.inputs || a.outputs != b.outputs,
                _ => true,
            }
        };
        let host = self
            .host
            .lock()
            .map_err(|_| "host unavailable")?
            .clone()
            .ok_or("host message service unavailable")?;
        let peer = self
            .peer
            .lock()
            .map_err(|_| "processor unavailable")?
            .clone()
            .ok_or("processor connection unavailable")?;
        let mut cid = IMessage_iid;
        let mut iid = IMessage_iid;
        let mut raw: *mut c_void = std::ptr::null_mut();
        if unsafe { host.createInstance(&mut cid, &mut iid, &mut raw) } != kResultOk {
            return Err("host cannot create a project message");
        }
        let message = unsafe { ComPtr::<IMessage>::from_raw(raw as *mut IMessage) }
            .ok_or("host returned an empty project message")?;
        unsafe { message.setMessageID(c"manifold.graph.import.v1".as_ptr()) };
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        let len = u32::try_from(bytes.len()).map_err(|_| "project too large")?;
        if unsafe { attributes.setBinary(c"project".as_ptr(), bytes.as_ptr().cast(), len) }
            != kResultOk
        {
            return Err("host rejected project data");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor rejected project");
        }
        self.midi_input_buses
            .store(count_midi_input_buses(bytes), Ordering::Release);
        let values = normalized_values(&slot_descriptors(&project));
        let mut current = self
            .presentation
            .lock()
            .map_err(|_| "presentation unavailable")?;
        *current = next;
        *self.project.lock().map_err(|_| "project unavailable")? = bytes.to_vec();
        let parameters_changed = self.replace_parameters(values, &project);
        self.selected_program.store(0, Ordering::Release);
        self.version.fetch_add(1, Ordering::Release);
        drop(current);
        self.notify_parameters(parameters_changed, io_changed);
        Ok(())
    }

    pub fn reassign_slot(&self, id: u32, slot: u32) -> Result<(), &'static str> {
        let source = GraphController::slot(id).ok_or("invalid source slot")? as u32;
        if slot > u32::MAX - HOST_SLOT_BASE {
            return Err("invalid destination slot");
        }
        if source == slot {
            return Ok(());
        }
        let bytes = self
            .project
            .lock()
            .map_err(|_| "project unavailable")?
            .clone();
        let values = self
            .parameters
            .lock()
            .map_err(|_| "parameters unavailable")?
            .normalized
            .clone();
        let updated = reassigned_project(&bytes, source, slot, &values)?;
        self.import_project(&updated)
    }

    pub fn value(&self, id: u32) -> f64 {
        if id == BYPASS_PARAM_ID {
            return if self.bypassed.load(Ordering::Acquire) {
                1.0
            } else {
                0.0
            };
        }
        if id == PROGRAM_CHANGE_PARAM_ID {
            let count = self.presets.lock().map(|p| p.len()).unwrap_or(0);
            if count <= 1 {
                return 0.0;
            }
            let idx = (self.selected_program.load(Ordering::Acquire) as usize).min(count - 1);
            return idx as f64 / (count - 1) as f64;
        }
        if let Some((bus, _, ctrl)) = decode_midi_param_coords(id) {
            if !(0..self.midi_input_buses.load(Ordering::Acquire)).contains(&bus) {
                return 0.0;
            }
            let default = if ctrl == MIDI_CTRL_PITCH_BEND {
                0.5
            } else {
                0.0
            };
            return self
                .midi_param_values
                .lock()
                .ok()
                .and_then(|values| values.get(&id).copied())
                .unwrap_or(default);
        }
        GraphController::slot(id)
            .and_then(|slot| self.parameters.lock().ok()?.normalized.get(&slot).copied())
            .unwrap_or(0.0)
    }

    pub fn set_value(&self, id: u32, value: f64) -> bool {
        if !value.is_finite() || !(0. ..=1.).contains(&value) {
            return false;
        }
        if id == BYPASS_PARAM_ID {
            self.bypassed.store(value >= 0.5, Ordering::Release);
            self.version.fetch_add(1, Ordering::Release);
            return true;
        }
        if id == PROGRAM_CHANGE_PARAM_ID {
            let preset_opt = self.presets.lock().ok().and_then(|presets| {
                if presets.is_empty() {
                    return None;
                }
                let idx = if presets.len() == 1 {
                    0
                } else {
                    (value * (presets.len() - 1) as f64)
                        .round()
                        .clamp(0.0, (presets.len() - 1) as f64) as usize
                };
                self.selected_program.store(idx as u32, Ordering::Release);
                presets.get(idx).map(|(_, vals)| vals.clone())
            });
            let Some(slot_values) = preset_opt else {
                return false;
            };
            if let Ok(mut parameters) = self.parameters.lock() {
                for (slot, norm) in slot_values {
                    if let Some(entry) = parameters.normalized.get_mut(&slot) {
                        *entry = norm.clamp(0.0, 1.0);
                    }
                }
            }
            self.version.fetch_add(1, Ordering::Release);
            return true;
        }
        if let Some((bus, _, _)) = decode_midi_param_coords(id) {
            if !(0..self.midi_input_buses.load(Ordering::Acquire)).contains(&bus) {
                return false;
            }
            if let Ok(mut values) = self.midi_param_values.lock() {
                values.insert(id, value);
                return true;
            }
            return false;
        }
        let Some(slot) = GraphController::slot(id) else {
            return false;
        };
        let Ok(mut parameters) = self.parameters.lock() else {
            return false;
        };
        let Some(current) = parameters.normalized.get_mut(&slot) else {
            return false;
        };
        *current = value;
        self.version.fetch_add(1, Ordering::Release);
        true
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    pub fn send_gui_midi(&self, event: manifold_plugin_host::GuiMidiEvent) {
        let Ok((message, peer)) = self.capture_message(c"manifold.graph.midi.v1") else {
            return;
        };
        let Some(attributes) = (unsafe { ComRef::from_raw(message.getAttributes()) }) else {
            return;
        };
        let payload: [u8; 3] = match event {
            manifold_plugin_host::GuiMidiEvent::NoteOn { note, velocity } => [0, note, velocity],
            manifold_plugin_host::GuiMidiEvent::NoteOff { note } => [1, note, 0],
            manifold_plugin_host::GuiMidiEvent::Panic => [2, 0, 0],
        };
        if unsafe {
            attributes.setBinary(
                c"midi".as_ptr(),
                payload.as_ptr().cast(),
                payload.len() as u32,
            )
        } == kResultOk
        {
            let _ = unsafe { peer.notify(message.as_ptr()) };
        }
    }

    pub fn fetch_processor_telemetry(&self) -> ProcessorTelemetry {
        let Ok((message, peer)) = self.capture_message(c"manifold.graph.analysis.v1") else {
            return ProcessorTelemetry::default();
        };
        let Some(attributes) = (unsafe { ComRef::from_raw(message.getAttributes()) }) else {
            return ProcessorTelemetry::default();
        };
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return ProcessorTelemetry::default();
        }
        let read_json = |key: &std::ffi::CStr| -> Option<serde_json::Value> {
            let mut data: *const c_void = std::ptr::null();
            let mut size = 0;
            if unsafe { attributes.getBinary(key.as_ptr(), &mut data, &mut size) } != kResultOk
                || data.is_null()
                || size == 0
            {
                return None;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
            serde_json::from_slice(bytes).ok()
        };
        ProcessorTelemetry {
            analysis: read_json(c"analysis"),
            mod_telemetry: read_json(c"modTelemetry"),
            morph_telemetry: read_json(c"morph"),
            node_meters: read_json(c"nodeMeters"),
            network: read_json(c"network"),
            quality: read_json(c"quality"),
        }
    }

    pub fn network_configure(&self, config: &NetworkConfig) -> Result<NetworkStatus, &'static str> {
        let bytes = serde_json::to_vec(&config.to_json()).map_err(|_| "invalid network config")?;
        let reply = self.script_message(
            c"manifold.graph.network.configure.v1",
            c"config",
            &bytes,
            c"network",
        )?;
        let value = serde_json::from_slice::<serde_json::Value>(&reply)
            .map_err(|_| "invalid network status reply")?;
        let status = network_status_from_json(&value).ok_or("malformed network status reply")?;
        self.version.fetch_add(1, Ordering::Release);
        Ok(status)
    }

    pub fn network_status(&self) -> Result<NetworkStatus, &'static str> {
        let reply = self.script_message(
            c"manifold.graph.network.status.v1",
            c"unused",
            &[],
            c"network",
        )?;
        let value = serde_json::from_slice::<serde_json::Value>(&reply)
            .map_err(|_| "invalid network status reply")?;
        network_status_from_json(&value).ok_or("malformed network status reply")
    }

    pub fn quality_set_mode(&self, mode: QualityMode) -> Result<serde_json::Value, &'static str> {
        let payload = [mode.as_u8()];
        let reply = self.script_message(
            c"manifold.graph.quality.set.v1",
            c"mode",
            &payload,
            c"quality",
        )?;
        let value = serde_json::from_slice::<serde_json::Value>(&reply)
            .map_err(|_| "invalid quality status reply")?;
        self.version.fetch_add(1, Ordering::Release);
        Ok(value)
    }

    pub fn mod_route_set(
        &self,
        edit: &manifold_plugin_host::editor::ModRouteEdit,
    ) -> Result<(), &'static str> {
        let route_json = edit.to_json();
        let bytes = serde_json::to_vec(&route_json).map_err(|_| "invalid modulation route")?;
        let (message, peer) = self.capture_message(c"manifold.graph.mod.set.v1")?;
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        if unsafe {
            attributes.setBinary(c"route".as_ptr(), bytes.as_ptr().cast(), bytes.len() as u32)
        } != kResultOk
        {
            return Err("host rejected modulation route message");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor rejected modulation route");
        }
        if let Ok(mut pres) = self.presentation.lock() {
            let mod_obj = pres
                .as_object_mut()
                .map(|o| {
                    o.entry("modulation".to_owned())
                        .or_insert_with(|| serde_json::json!({ "sources": [], "routes": [] }))
                })
                .and_then(serde_json::Value::as_object_mut);
            if let Some(mod_obj) = mod_obj
                && let Some(routes) = mod_obj
                    .entry("routes".to_owned())
                    .or_insert_with(|| serde_json::Value::Array(Vec::new()))
                    .as_array_mut()
            {
                let slot = u64::from(edit.slot);
                if let Some(existing) = routes.iter_mut().find(|r| r["slot"].as_u64() == Some(slot))
                {
                    *existing = route_json;
                } else {
                    routes.push(route_json);
                }
            }
        }
        self.version.fetch_add(1, Ordering::Release);
        Ok(())
    }

    pub fn mod_route_remove(&self, slot: u32) -> Result<(), &'static str> {
        let (message, peer) = self.capture_message(c"manifold.graph.mod.remove.v1")?;
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        let payload = slot.to_le_bytes();
        if unsafe { attributes.setBinary(c"slot".as_ptr(), payload.as_ptr().cast(), 4) }
            != kResultOk
        {
            return Err("host rejected modulation remove message");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor rejected modulation remove");
        }
        if let Ok(mut pres) = self.presentation.lock()
            && let Some(routes) = pres
                .get_mut("modulation")
                .and_then(|m| m.get_mut("routes"))
                .and_then(serde_json::Value::as_array_mut)
        {
            routes.retain(|r| r["slot"].as_u64() != Some(u64::from(slot)));
        }
        self.version.fetch_add(1, Ordering::Release);
        Ok(())
    }

    pub fn mod_routes_clear(&self) -> Result<(), &'static str> {
        let (message, peer) = self.capture_message(c"manifold.graph.mod.clear.v1")?;
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor rejected modulation clear");
        }
        if let Ok(mut pres) = self.presentation.lock()
            && let Some(routes) = pres
                .get_mut("modulation")
                .and_then(|m| m.get_mut("routes"))
                .and_then(serde_json::Value::as_array_mut)
        {
            routes.clear();
        }
        self.version.fetch_add(1, Ordering::Release);
        Ok(())
    }

    pub fn apply_preset(
        &self,
        index: Option<usize>,
        name: Option<&str>,
    ) -> Result<(), &'static str> {
        let (preset_idx, slot_values) = {
            let presets = self.presets.lock().map_err(|_| "presets unavailable")?;
            let resolved = index
                .filter(|&i| i < presets.len())
                .or_else(|| {
                    let target = name?;
                    presets.iter().position(|(n, _)| n == target).or_else(|| {
                        let lower = target.to_ascii_lowercase();
                        presets
                            .iter()
                            .position(|(n, _)| n.to_ascii_lowercase() == lower)
                    })
                })
                .ok_or("unknown preset")?;
            (resolved, presets[resolved].1.clone())
        };
        let (message, peer) = self.capture_message(c"manifold.graph.preset.apply.v1")?;
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        let payload = (preset_idx as u32).to_le_bytes();
        if unsafe { attributes.setBinary(c"index".as_ptr(), payload.as_ptr().cast(), 4) }
            != kResultOk
        {
            return Err("host rejected preset apply message");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor rejected preset apply");
        }
        self.selected_program
            .store(preset_idx as u32, Ordering::Release);
        let handler = self.handler.lock().ok().and_then(|h| h.clone());
        if let Ok(mut parameters) = self.parameters.lock() {
            for &(slot, norm) in &slot_values {
                let clamped = norm.clamp(0.0, 1.0);
                if let Some(entry) = parameters.normalized.get_mut(&slot) {
                    *entry = clamped;
                }
            }
        }
        if let Some(handler) = handler.as_ref() {
            for (slot, norm) in slot_values {
                let id = HOST_SLOT_BASE + slot as u32;
                let clamped = norm.clamp(0.0, 1.0);
                unsafe {
                    handler.beginEdit(id);
                    handler.performEdit(id, clamped);
                    handler.endEdit(id);
                }
            }
        }
        if let Ok(project_bytes) = self.project.lock()
            && let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&project_bytes)
            && let Some(routes) = doc["presets"]
                .as_array()
                .and_then(|presets| presets.get(preset_idx))
                .and_then(|preset| preset.get("modRoutes"))
                .cloned()
            && let Ok(mut pres) = self.presentation.lock()
            && let Some(mod_obj) = pres
                .as_object_mut()
                .map(|o| {
                    o.entry("modulation".to_owned())
                        .or_insert_with(|| serde_json::json!({ "sources": [], "routes": [] }))
                })
                .and_then(serde_json::Value::as_object_mut)
        {
            mod_obj.insert("routes".to_owned(), routes);
        }
        self.version.fetch_add(1, Ordering::Release);
        Ok(())
    }

    pub fn upload_node_resource(
        &self,
        upload: &manifold_plugin_host::editor::NodeResourceUpload,
    ) -> Result<(), &'static str> {
        let payload = upload.encode_binary();
        let len = u32::try_from(payload.len()).map_err(|_| "node resource too large")?;
        let (message, peer) = self.capture_message(c"manifold.graph.node.resource.v1")?;
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        if unsafe { attributes.setBinary(c"resource".as_ptr(), payload.as_ptr().cast(), len) }
            != kResultOk
        {
            return Err("host rejected node resource message");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor rejected node resource");
        }
        if upload.slot == 0
            && upload.kind == manifold_core::resource::MORPH_BANK
            && upload.node_ids.len() == 1
            && upload.node_ids[0] == 0
            && let Ok(mut pres) = self.presentation.lock()
        {
            let slots =
                manifold_core::morph::extract_morph_bank_route_slots(&upload.meta, &upload.data)
                    .unwrap_or_default();
            pres["morphBankSlots"] = serde_json::json!(slots);
            pres["morphEditorMeta"] = upload
                .editor_meta
                .clone()
                .unwrap_or(serde_json::Value::Null);
        }
        self.version.fetch_add(1, Ordering::Release);
        Ok(())
    }

    pub fn send_node_command(
        &self,
        node_ids: &[u32],
        op: u32,
        args: &[f32],
    ) -> Result<(), &'static str> {
        let mut payload = Vec::with_capacity(4 * (3 + node_ids.len() + args.len()));
        payload.extend_from_slice(&(node_ids.len() as u32).to_le_bytes());
        for &id in node_ids {
            payload.extend_from_slice(&id.to_le_bytes());
        }
        payload.extend_from_slice(&op.to_le_bytes());
        payload.extend_from_slice(&(args.len() as u32).to_le_bytes());
        for &v in args {
            payload.extend_from_slice(&v.to_le_bytes());
        }
        let (message, peer) = self.capture_message(c"manifold.graph.node.command.v1")?;
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }
            .ok_or("host message has no attributes")?;
        if unsafe {
            attributes.setBinary(
                c"command".as_ptr(),
                payload.as_ptr().cast(),
                payload.len() as u32,
            )
        } != kResultOk
        {
            return Err("host rejected node command message");
        }
        if unsafe { peer.notify(message.as_ptr()) } != kResultOk {
            return Err("processor rejected node command");
        }
        if op == manifold_core::graph_cmd::MORPH_CLEAR
            && node_ids.contains(&0)
            && let Ok(mut pres) = self.presentation.lock()
        {
            pres["morphBankSlots"] = serde_json::json!([]);
            pres["morphEditorMeta"] = serde_json::Value::Null;
            self.version.fetch_add(1, Ordering::Release);
        }
        Ok(())
    }

    pub fn snapshot(&self) -> Option<serde_json::Value> {
        let mut presentation = self.presentation.lock().ok()?.clone();
        for item in presentation["controls"].as_array_mut()? {
            item["normalized"] = serde_json::Value::from(self.value(item["id"].as_u64()? as u32));
        }
        let telemetry = self.fetch_processor_telemetry();
        if let Some(analysis) = telemetry.analysis {
            presentation["analysis"] = analysis;
        }
        if let Some(mod_telemetry) = telemetry.mod_telemetry {
            presentation["modTelemetry"] = mod_telemetry;
        }
        if let Some(morph_telemetry) = telemetry.morph_telemetry {
            presentation["morph"] = morph_telemetry;
        }
        if let Some(node_meters) = telemetry.node_meters {
            presentation["nodeMeters"] = node_meters;
        }
        presentation["network"] = telemetry
            .network
            .unwrap_or_else(|| NetworkStatus::default().to_json());
        presentation["quality"] = telemetry.quality.unwrap_or_else(|| {
            serde_json::json!({
                "mode": "auto",
                "effectiveTier": "studio",
                "offline": false,
            })
        });
        presentation["editorState"] = self.editor_state_json();
        Some(presentation)
    }

    pub fn editor_state_json(&self) -> serde_json::Value {
        self.editor_state
            .lock()
            .ok()
            .map(|guard| guard.clone())
            .unwrap_or_else(|| serde_json::json!({}))
    }

    pub fn set_editor_state(
        &self,
        state: serde_json::Value,
        merge: bool,
    ) -> Result<serde_json::Value, &'static str> {
        let mut guard = self
            .editor_state
            .lock()
            .map_err(|_| "editor state lock poisoned")?;
        manifold_plugin_host::editor::apply_editor_state_update(&mut guard, state, merge)
    }
}

fn presentation(bytes: &[u8], project: &NativeProject) -> Option<serde_json::Value> {
    if !crate::graph_contract::host_ids_fit(project) {
        return None;
    }
    let document: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let nodes: Vec<_> = document["signal"]["nodes"]
        .as_array()?
        .iter()
        .map(|node| {
            let mut obj = serde_json::json!({"id": node["id"], "type": node["type"]});
            if let Some(cfg) = node.get("configuration")
                && !cfg.is_null()
            {
                obj["configuration"] = cfg.clone();
            }
            obj
        })
        .collect();
    let descriptors = slot_descriptors(project);
    let controls: Vec<_> = descriptors
        .iter()
        .filter_map(|(&slot, descriptor)| {
            descriptor.map(|descriptor| {
                serde_json::json!({
                    "id": HOST_SLOT_BASE + slot as u32,
                    "nodeId": descriptor.node,
                    "parameterId": descriptor.local_id,
                    "min": descriptor.min,
                    "max": descriptor.max,
                    "discrete": descriptor.discrete,
                })
            })
        })
        .collect();
    let (morph_editor_meta, morph_bank_slots) =
        manifold_plugin_host::GraphHost::<()>::morph_editor_state_from_bytes(bytes);
    let mut pres = serde_json::json!({"schemaVersion":1,"id":"manifold.graph","hostSlotCount":if crate::product::exported() { None } else { Some(manifold_native::parameters::STUDIO_HOST_SLOT_COUNT) },"nodes":nodes,"controls":controls,"captureGesture":true,"resourceAck":true,
        "liveRoutes":project.supports_live_routes(),
        "connections":document["signal"]["connections"],
        "captureSources":document["signal"]["captureSources"],
        "selectedCaptureNodeId":document["signal"]["selectedCaptureNodeId"],
        "morphBankSlots": morph_bank_slots,
        "morphEditorMeta": morph_editor_meta.unwrap_or(serde_json::Value::Null)});
    if let Some(modulation) = document.get("modulation") {
        pres["modulation"] = modulation.clone();
    }
    if let Some(presets) = document.get("presets") {
        pres["presets"] = presets.clone();
    }
    if let Some(instances) = document.get("instances") {
        pres["instances"] = instances.clone();
    }
    Some(pres)
}

fn reassigned_project(
    bytes: &[u8],
    source: u32,
    destination: u32,
    values: &BTreeMap<usize, f64>,
) -> Result<Vec<u8>, &'static str> {
    if source > u32::MAX - HOST_SLOT_BASE
        || destination > u32::MAX - HOST_SLOT_BASE
        || !crate::product::exported()
            && destination >= manifold_native::parameters::STUDIO_HOST_SLOT_COUNT as u32
    {
        return Err("invalid host slot");
    }
    let project = parse_project(bytes).map_err(|_| "invalid graph project")?;
    let mut bindings = project.host_bindings().to_vec();
    let current = bindings
        .iter()
        .position(|binding| binding.slot == source)
        .ok_or("source slot is unbound")?;
    let mut document: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| "invalid graph project")?;
    let parameters = document["signal"]["initialParameters"]
        .as_array_mut()
        .ok_or("invalid graph parameters")?;
    for binding in &bindings {
        let descriptor = project
            .host_parameters()
            .iter()
            .find(|parameter| parameter.id == binding.graph_parameter)
            .ok_or("invalid host binding")?;
        let Some(value) = values.get(&(binding.slot as usize)) else {
            continue;
        };
        let physical = descriptor
            .from_normalized(*value as f32)
            .ok_or("invalid host value")?;
        let entry = parameters
            .iter_mut()
            .find(|entry| entry["nodeId"] == descriptor.node && entry["id"] == descriptor.local_id)
            .ok_or("missing graph parameter")?;
        entry["value"] = serde_json::Value::from(physical);
    }
    if let Some(displaced) = bindings
        .iter()
        .position(|binding| binding.slot == destination)
    {
        bindings[displaced].slot = source;
    }
    bindings[current].slot = destination;
    manifold_native::parameters::swap_host_assignments(&mut document, source, destination);
    document["hostBindings"] = serde_json::Value::Array(
        bindings
            .iter()
            .map(|binding| {
                serde_json::json!({"slot":binding.slot,
                    "nodeId":binding.graph_parameter >> 32,
                    "id":binding.graph_parameter & u32::MAX as u64})
            })
            .collect(),
    );
    serde_json::to_vec(&document).map_err(|_| "project serialization failed")
}

impl GraphController {
    #[allow(dead_code)]
    pub const CID: TUID = uid(
        crate::product::COMPILED_CONTROLLER[0],
        crate::product::COMPILED_CONTROLLER[1],
        crate::product::COMPILED_CONTROLLER[2],
        crate::product::COMPILED_CONTROLLER[3],
    );

    pub fn cid() -> TUID {
        let c = crate::product::controller();
        uid(c[0], c[1], c[2], c[3])
    }

    pub fn new() -> Self {
        let default_bytes = crate::graph_contract::default_project();
        let project = parse_project(default_bytes).expect("authored default graph");
        let defaults = normalized_values(&slot_descriptors(&project));
        Self {
            shared: Arc::new(GraphShared {
                parameters: Mutex::new(ControllerParameters {
                    displays: host_parameter_displays(&project, &slot_descriptors(&project)),
                    normalized: defaults.clone(),
                    defaults,
                }),
                presets: Mutex::new({
                    let surface = manifold_native::parameters::HostSurface::for_product(
                        crate::product::exported(),
                    );
                    project
                        .presets()
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            (
                                p.name.clone(),
                                project.preset_host_values(i, surface).unwrap_or_default(),
                            )
                        })
                        .collect()
                }),
                project: Mutex::new(default_bytes.to_vec()),
                handler: Mutex::new(None),
                host: Mutex::new(None),
                peer: Mutex::new(None),
                presentation: Mutex::new(
                    presentation(default_bytes, &project).expect("authored graph presentation"),
                ),
                version: AtomicU64::new(0),
                bypassed: AtomicBool::new(false),
                selected_program: AtomicU32::new(0),
                midi_input_buses: AtomicI32::new(count_midi_input_buses(default_bytes)),
                midi_param_values: Mutex::new(BTreeMap::new()),
                editor_state: Mutex::new(serde_json::json!({})),
            }),
        }
    }

    fn slot(id: u32) -> Option<usize> {
        id.checked_sub(HOST_SLOT_BASE).map(|slot| slot as usize)
    }
}

impl Class for GraphController {
    type Interfaces = (
        IEditController,
        IConnectionPoint,
        IMidiMapping,
        IUnitInfo,
        INoteExpressionController,
    );
}

const NOTE_EXPRESSIONS: &[(NoteExpressionTypeID, &str, &str, &str, bool)] = &[
    (0, "Volume", "Vol", "", false),
    (1, "Pan", "Pan", "", true),
    (2, "Tuning", "Tune", "st", true),
    (3, "Vibrato", "Vib", "", false),
    (4, "Expression", "Expr", "", false),
    (5, "Brightness", "Bright", "", false),
];

impl INoteExpressionControllerTrait for GraphController {
    unsafe fn getNoteExpressionCount(&self, bus_index: int32, channel: int16) -> int32 {
        let buses = self.shared.midi_input_buses.load(Ordering::Acquire);
        if (0..buses).contains(&bus_index) && (0..16).contains(&channel) {
            NOTE_EXPRESSIONS.len() as int32
        } else {
            0
        }
    }

    unsafe fn getNoteExpressionInfo(
        &self,
        bus_index: int32,
        channel: int16,
        note_expression_index: int32,
        info: *mut NoteExpressionTypeInfo,
    ) -> tresult {
        let buses = self.shared.midi_input_buses.load(Ordering::Acquire);
        if info.is_null()
            || !(0..buses).contains(&bus_index)
            || !(0..16).contains(&channel)
            || note_expression_index < 0
        {
            return kInvalidArgument;
        }
        let Some(&(type_id, title, short_title, units, bipolar)) =
            NOTE_EXPRESSIONS.get(note_expression_index as usize)
        else {
            return kInvalidArgument;
        };
        let info = unsafe { &mut *info };
        info.typeId = type_id;
        copy_wstring(title, &mut info.title);
        copy_wstring(short_title, &mut info.shortTitle);
        copy_wstring(units, &mut info.units);
        info.unitId = kRootUnitId;
        info.valueDesc = NoteExpressionValueDescription {
            defaultValue: if bipolar { 0.5 } else { 0.0 },
            minimum: 0.0,
            maximum: 1.0,
            stepCount: 0,
        };
        info.associatedParameterId = kNoParamId;
        info.flags = if bipolar {
            NoteExpressionTypeInfo_::NoteExpressionTypeFlags_::kIsBipolar as i32
        } else {
            0
        };
        kResultOk
    }

    unsafe fn getNoteExpressionStringByValue(
        &self,
        _bus_index: int32,
        _channel: int16,
        id: NoteExpressionTypeID,
        value_normalized: NoteExpressionValue,
        string: *mut String128,
    ) -> tresult {
        if string.is_null() || !value_normalized.is_finite() {
            return kInvalidArgument;
        }
        let text = match id {
            2 => format!("{:+.2} st", (value_normalized - 0.5) * 240.0),
            _ => format!("{:.2}", value_normalized),
        };
        copy_wstring(&text, unsafe { &mut *string });
        kResultOk
    }

    unsafe fn getNoteExpressionValueByString(
        &self,
        _bus_index: int32,
        _channel: int16,
        id: NoteExpressionTypeID,
        string: *const TChar,
        value_normalized: *mut NoteExpressionValue,
    ) -> tresult {
        if value_normalized.is_null() {
            return kInvalidArgument;
        }
        let Some(text) = (unsafe { utf16_string(string, 128) }) else {
            return kInvalidArgument;
        };
        let trimmed = text.trim().trim_end_matches("st").trim();
        let Ok(parsed) = trimmed.parse::<f64>() else {
            return kInvalidArgument;
        };
        let norm = match id {
            2 => (parsed / 240.0 + 0.5).clamp(0.0, 1.0),
            _ => parsed.clamp(0.0, 1.0),
        };
        unsafe { *value_normalized = norm };
        kResultOk
    }
}

impl IUnitInfoTrait for GraphController {
    unsafe fn getUnitCount(&self) -> int32 {
        1
    }

    unsafe fn getUnitInfo(&self, unit_index: int32, info: *mut UnitInfo) -> tresult {
        if unit_index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        let has_presets = self
            .shared
            .presets
            .lock()
            .is_ok_and(|presets| !presets.is_empty());
        let info = unsafe { &mut *info };
        info.id = kRootUnitId;
        info.parentUnitId = kNoParentUnitId;
        copy_wstring(crate::product::name(), &mut info.name);
        info.programListId = if has_presets { 0 } else { kNoProgramListId };
        kResultOk
    }

    unsafe fn getProgramListCount(&self) -> int32 {
        self.shared
            .presets
            .lock()
            .map(|presets| i32::from(!presets.is_empty()))
            .unwrap_or(0)
    }

    unsafe fn getProgramListInfo(&self, list_index: int32, info: *mut ProgramListInfo) -> tresult {
        if list_index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        let Ok(presets) = self.shared.presets.lock() else {
            return kResultFalse;
        };
        if presets.is_empty() {
            return kInvalidArgument;
        }
        let info = unsafe { &mut *info };
        info.id = 0;
        copy_wstring("Factory Presets", &mut info.name);
        info.programCount = presets.len() as i32;
        kResultOk
    }

    unsafe fn getProgramName(
        &self,
        list_id: ProgramListID,
        program_index: int32,
        name: *mut String128,
    ) -> tresult {
        if list_id != 0 || program_index < 0 || name.is_null() {
            return kInvalidArgument;
        }
        let Ok(presets) = self.shared.presets.lock() else {
            return kResultFalse;
        };
        let Some(preset) = presets.get(program_index as usize) else {
            return kInvalidArgument;
        };
        copy_wstring(&preset.0, unsafe { &mut *name });
        kResultOk
    }

    unsafe fn getProgramInfo(
        &self,
        _list_id: ProgramListID,
        _program_index: int32,
        _attribute_id: vst3::Steinberg::Vst::CString,
        _attribute_value: *mut String128,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn hasProgramPitchNames(
        &self,
        _list_id: ProgramListID,
        _program_index: int32,
    ) -> tresult {
        kResultFalse
    }

    unsafe fn getProgramPitchName(
        &self,
        _list_id: ProgramListID,
        _program_index: int32,
        _midi_pitch: int16,
        _name: *mut String128,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn getSelectedUnit(&self) -> UnitID {
        kRootUnitId
    }

    unsafe fn selectUnit(&self, unit_id: UnitID) -> tresult {
        if unit_id == kRootUnitId {
            kResultOk
        } else {
            kInvalidArgument
        }
    }

    unsafe fn getUnitByBus(
        &self,
        _kind: MediaType,
        _dir: BusDirection,
        _bus_index: int32,
        _channel: int32,
        unit_id: *mut UnitID,
    ) -> tresult {
        if unit_id.is_null() {
            return kInvalidArgument;
        }
        unsafe { *unit_id = kRootUnitId };
        kResultOk
    }

    unsafe fn setUnitProgramData(
        &self,
        _list_or_unit_id: int32,
        _program_index: int32,
        _data: *mut IBStream,
    ) -> tresult {
        kNotImplemented
    }
}

impl IMidiMappingTrait for GraphController {
    unsafe fn getMidiControllerAssignment(
        &self,
        bus_index: i32,
        channel: i16,
        midi_controller_number: CtrlNumber,
        id: *mut ParamID,
    ) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        let buses = self.shared.midi_input_buses.load(Ordering::Acquire);
        if !(0..buses).contains(&bus_index) {
            return kResultFalse;
        }
        let Some(param_id) =
            crate::graph_contract::encode_midi_param(bus_index, channel, midi_controller_number)
        else {
            return kResultFalse;
        };
        unsafe { *id = param_id };
        kResultOk
    }
}

impl IPluginBaseTrait for GraphController {
    unsafe fn initialize(&self, context: *mut FUnknown) -> tresult {
        if let Ok(mut host) = self.shared.host.lock() {
            *host = unsafe { ComRef::from_raw(context) }
                .and_then(|context| context.cast::<IHostApplication>());
        }
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        if let Ok(mut peer) = self.shared.peer.lock() {
            *peer = None;
        }
        if let Ok(mut host) = self.shared.host.lock() {
            *host = None;
        }
        kResultOk
    }
}

impl IConnectionPointTrait for GraphController {
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        let Some(other) = (unsafe { ComRef::from_raw(other) }) else {
            return kInvalidArgument;
        };
        let Ok(mut peer) = self.shared.peer.lock() else {
            return kResultFalse;
        };
        *peer = Some(other.to_com_ptr());
        kResultOk
    }
    unsafe fn disconnect(&self, _other: *mut IConnectionPoint) -> tresult {
        let Ok(mut peer) = self.shared.peer.lock() else {
            return kResultFalse;
        };
        *peer = None;
        kResultOk
    }
    unsafe fn notify(&self, message: *mut IMessage) -> tresult {
        let Some(message) = (unsafe { ComRef::from_raw(message) }) else {
            return kInvalidArgument;
        };
        let id_ptr = unsafe { message.getMessageID() };
        if id_ptr.is_null() {
            return kResultFalse;
        }
        if unsafe { std::ffi::CStr::from_ptr(id_ptr) } == c"manifold.graph.latency.v1" {
            if let Some(handler) = self.shared.handler.lock().ok().and_then(|h| h.clone()) {
                unsafe { handler.restartComponent(RestartFlags_::kLatencyChanged) };
            }
            return kResultOk;
        }
        kResultFalse
    }
}

impl IEditControllerTrait for GraphController {
    unsafe fn setComponentState(&self, stream: *mut IBStream) -> tresult {
        let Some(raw_bytes) = (unsafe { read_project_stream(stream) }) else {
            return kResultFalse;
        };
        let (restored_bypass, program, clean_bytes) =
            crate::graph_contract::strip_vst3_state(raw_bytes);
        let Some(clean_bytes) = manifold_plugin_host::verify_and_strip_state_product_id(
            clean_bytes,
            crate::product::exported(),
            crate::product::id(),
            crate::product::default_package(),
        ) else {
            return kResultFalse;
        };
        let bytes = if serde_json::from_slice::<serde_json::Value>(&clean_bytes)
            .ok()
            .is_some_and(|document| document["format"] == "manifold.package")
        {
            let Ok(package) = ProjectPackage::parse_with_registry(
                &clean_bytes,
                &manifold_plugin_host::default_node_registry(),
            ) else {
                return kResultFalse;
            };
            package.state().to_vec()
        } else {
            clean_bytes
        };
        let Ok(project) = parse_project(&bytes) else {
            return kResultFalse;
        };
        let Some(presentation) = presentation(&bytes, &project) else {
            return kResultFalse;
        };
        let io_changed = self
            .shared
            .project
            .lock()
            .ok()
            .and_then(|bytes| parse_project(&bytes).ok())
            .is_some_and(
                |previous| match (previous.io_layout(), project.io_layout()) {
                    (None, None) => false,
                    (Some(a), Some(b)) => a.inputs != b.inputs || a.outputs != b.outputs,
                    _ => true,
                },
            );
        self.shared
            .bypassed
            .store(restored_bypass, Ordering::Release);
        self.shared
            .midi_input_buses
            .store(count_midi_input_buses(&bytes), Ordering::Release);
        let values = normalized_values(&slot_descriptors(&project));
        let Ok(mut current) = self.shared.presentation.lock() else {
            return kResultFalse;
        };
        *current = presentation;
        let Ok(mut saved_project) = self.shared.project.lock() else {
            return kResultFalse;
        };
        *saved_project = bytes;
        let parameters_changed = self.shared.replace_parameters(values, &project);
        // Do not call set_value(PROGRAM_CHANGE_PARAM_ID): it would overwrite saved edits.
        self.shared
            .selected_program
            .store(program, Ordering::Release);
        self.shared.version.fetch_add(1, Ordering::Release);
        drop(saved_project);
        drop(current);
        self.shared
            .notify_parameters(parameters_changed, io_changed);
        kResultOk
    }

    unsafe fn setState(&self, _stream: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn getState(&self, _stream: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn getParameterCount(&self) -> i32 {
        let base = self
            .shared
            .parameters
            .lock()
            .map(|p| p.normalized.len() as i32 + 1)
            .unwrap_or(1);
        let has_presets = self
            .shared
            .presets
            .lock()
            .is_ok_and(|presets| !presets.is_empty());
        let midi_buses = self.shared.midi_input_buses.load(Ordering::Acquire).max(0);
        base + i32::from(has_presets) + midi_buses * (MIDI_PARAMS_PER_BUS as i32)
    }

    unsafe fn getParameterInfo(&self, index: i32, info: *mut ParameterInfo) -> tresult {
        if index < 0 || info.is_null() {
            return kInvalidArgument;
        }
        let Ok(parameters) = self.shared.parameters.lock() else {
            return kResultFalse;
        };
        let slot_count = parameters.defaults.len();
        if index as usize == slot_count {
            let info = unsafe { &mut *info };
            info.id = BYPASS_PARAM_ID;
            copy_wstring("Bypass", &mut info.title);
            copy_wstring("Bypass", &mut info.shortTitle);
            copy_wstring("", &mut info.units);
            info.stepCount = 1;
            info.defaultNormalizedValue = 0.0;
            info.unitId = 0;
            info.flags = ParameterInfo_::ParameterFlags_::kCanAutomate
                | ParameterInfo_::ParameterFlags_::kIsBypass;
            return kResultOk;
        }
        let has_presets = self
            .shared
            .presets
            .lock()
            .is_ok_and(|presets| !presets.is_empty());
        if has_presets && index as usize == slot_count + 1 {
            let Ok(presets) = self.shared.presets.lock() else {
                return kResultFalse;
            };
            let info = unsafe { &mut *info };
            info.id = PROGRAM_CHANGE_PARAM_ID;
            copy_wstring("Preset", &mut info.title);
            copy_wstring("Preset", &mut info.shortTitle);
            copy_wstring("", &mut info.units);
            info.stepCount = presets.len().saturating_sub(1) as i32;
            info.defaultNormalizedValue = 0.0;
            info.unitId = kRootUnitId;
            info.flags = ParameterInfo_::ParameterFlags_::kCanAutomate
                | ParameterInfo_::ParameterFlags_::kIsProgramChange
                | ParameterInfo_::ParameterFlags_::kIsList;
            return kResultOk;
        }
        let midi_start = slot_count + 1 + usize::from(has_presets);
        if index as usize >= midi_start {
            let rel = index as usize - midi_start;
            let midi_buses = self.shared.midi_input_buses.load(Ordering::Acquire).max(0) as usize;
            let bus = rel / MIDI_PARAMS_PER_BUS;
            if bus >= midi_buses {
                return kInvalidArgument;
            }
            let rem = rel % MIDI_PARAMS_PER_BUS;
            let channel = (rem / MIDI_CONTROLLERS) as i16;
            let ctrl = (rem % MIDI_CONTROLLERS) as i16;
            let Some(param_id) = encode_midi_param(bus as i32, channel, ctrl) else {
                return kInvalidArgument;
            };
            let (title, short_title) = match ctrl {
                MIDI_CTRL_AFTERTOUCH => (
                    format!("MIDI Ch {} Aftertouch", channel + 1),
                    String::from("AT"),
                ),
                MIDI_CTRL_PITCH_BEND => (
                    format!("MIDI Ch {} Pitch Bend", channel + 1),
                    String::from("PB"),
                ),
                cc => (
                    format!("MIDI Ch {} CC {cc}", channel + 1),
                    format!("CC {cc}"),
                ),
            };
            let info = unsafe { &mut *info };
            info.id = param_id;
            copy_wstring(&title, &mut info.title);
            copy_wstring(&short_title, &mut info.shortTitle);
            copy_wstring("", &mut info.units);
            info.stepCount = 0;
            info.defaultNormalizedValue = if ctrl == MIDI_CTRL_PITCH_BEND {
                0.5
            } else {
                0.0
            };
            info.unitId = kRootUnitId;
            info.flags = ParameterInfo_::ParameterFlags_::kIsHidden;
            return kResultOk;
        }
        let Some((&slot, _)) = parameters.defaults.iter().nth(index as usize) else {
            return kInvalidArgument;
        };
        let info = unsafe { &mut *info };
        info.id = HOST_SLOT_BASE + slot as u32;
        let Some(display) = parameters.displays.get(&slot) else {
            return kInvalidArgument;
        };
        let title = if display.module.is_empty() {
            display.name.clone()
        } else {
            format!("{} / {}", display.module, display.name)
        };
        copy_wstring(&title, &mut info.title);
        copy_wstring(&display.name, &mut info.shortTitle);
        copy_wstring(&display.unit, &mut info.units);
        info.stepCount = if crate::product::exported() {
            display
                .parameter
                .filter(|p| p.discrete)
                .map(|p| (p.max - p.min) as i32)
                .unwrap_or(0)
        } else {
            0
        };
        info.defaultNormalizedValue = if crate::product::exported() {
            display
                .parameter
                .and_then(|p| p.to_normalized(display.default_value))
                .unwrap_or(0.) as f64
        } else {
            0.
        };
        info.unitId = 0;
        info.flags = ParameterInfo_::ParameterFlags_::kCanAutomate;
        kResultOk
    }

    unsafe fn getParamStringByValue(&self, id: u32, value: f64, result: *mut String128) -> tresult {
        if !self.shared.has_parameter(id)
            || result.is_null()
            || !value.is_finite()
            || !(0. ..=1.).contains(&value)
        {
            return kInvalidArgument;
        }
        if id == BYPASS_PARAM_ID {
            copy_wstring(if value >= 0.5 { "On" } else { "Off" }, unsafe {
                &mut *result
            });
            return kResultOk;
        }
        if id == PROGRAM_CHANGE_PARAM_ID {
            let Ok(presets) = self.shared.presets.lock() else {
                return kResultFalse;
            };
            if presets.is_empty() {
                return kInvalidArgument;
            }
            let idx = if presets.len() == 1 {
                0
            } else {
                (value * (presets.len() - 1) as f64)
                    .round()
                    .clamp(0.0, (presets.len() - 1) as f64) as usize
            };
            copy_wstring(&presets[idx].0, unsafe { &mut *result });
            return kResultOk;
        }
        if decode_midi_param_coords(id).is_some() {
            copy_wstring(&format!("{:.1}%", value * 100.0), unsafe { &mut *result });
            return kResultOk;
        }
        let Ok(parameters) = self.shared.parameters.lock() else {
            return kResultFalse;
        };
        let Some(display) = Self::slot(id).and_then(|slot| parameters.displays.get(&slot)) else {
            return kInvalidArgument;
        };
        copy_wstring(&display.text(value), unsafe { &mut *result });
        kResultOk
    }

    unsafe fn getParamValueByString(
        &self,
        id: u32,
        string: *mut TChar,
        result: *mut f64,
    ) -> tresult {
        if !self.shared.has_parameter(id) || result.is_null() {
            return kInvalidArgument;
        }
        if id == BYPASS_PARAM_ID {
            let Some(text) = (unsafe { utf16_string(string, 128) }) else {
                return kInvalidArgument;
            };
            let norm = match text.trim().to_ascii_lowercase().as_str() {
                "on" | "1" | "true" | "bypass" | "bypassed" => 1.0,
                "off" | "0" | "false" | "active" => 0.0,
                _ => return kInvalidArgument,
            };
            unsafe { *result = norm };
            return kResultOk;
        }
        if id == PROGRAM_CHANGE_PARAM_ID {
            let Some(text) = (unsafe { utf16_string(string, 128) }) else {
                return kInvalidArgument;
            };
            let needle = text.trim();
            let Ok(presets) = self.shared.presets.lock() else {
                return kResultFalse;
            };
            let Some(idx) = presets
                .iter()
                .position(|(name, _)| name.eq_ignore_ascii_case(needle))
                .or_else(|| needle.parse::<usize>().ok().filter(|&i| i < presets.len()))
            else {
                return kInvalidArgument;
            };
            let norm = if presets.len() <= 1 {
                0.0
            } else {
                idx as f64 / (presets.len() - 1) as f64
            };
            unsafe { *result = norm };
            return kResultOk;
        }
        if decode_midi_param_coords(id).is_some() {
            let Some(text) = (unsafe { utf16_string(string, 128) }) else {
                return kInvalidArgument;
            };
            let trimmed = text.trim();
            let parsed = if let Some(pct) = trimmed.strip_suffix('%') {
                pct.trim().parse::<f64>().ok().map(|v| v / 100.0)
            } else {
                trimmed.parse::<f64>().ok()
            };
            let Some(val) = parsed.filter(|v| v.is_finite() && (0.0..=1.0).contains(v)) else {
                return kInvalidArgument;
            };
            unsafe { *result = val };
            return kResultOk;
        }
        let Ok(parameters) = self.shared.parameters.lock() else {
            return kResultFalse;
        };
        let Some(display) = Self::slot(id).and_then(|slot| parameters.displays.get(&slot)) else {
            return kInvalidArgument;
        };
        let Some(value) = (unsafe { utf16_string(string, 128) })
            .and_then(|text| display.normalized(&text))
            .filter(|value| value.is_finite() && (0. ..=1.).contains(value))
        else {
            return kInvalidArgument;
        };
        unsafe { *result = value };
        kResultOk
    }

    unsafe fn normalizedParamToPlain(&self, id: u32, value: f64) -> f64 {
        if !crate::product::exported() {
            return value;
        }
        self.shared
            .parameters
            .lock()
            .ok()
            .and_then(|parameters| {
                let p = parameters.displays.get(&Self::slot(id)?)?.parameter?;
                p.from_normalized(value as f32).map(f64::from)
            })
            .unwrap_or(value)
    }
    unsafe fn plainParamToNormalized(&self, id: u32, value: f64) -> f64 {
        if !crate::product::exported() {
            return value;
        }
        self.shared
            .parameters
            .lock()
            .ok()
            .and_then(|parameters| {
                let p = parameters.displays.get(&Self::slot(id)?)?.parameter?;
                p.to_normalized(value as f32).map(f64::from)
            })
            .unwrap_or(value)
    }
    unsafe fn getParamNormalized(&self, id: u32) -> f64 {
        self.shared.value(id)
    }
    unsafe fn setParamNormalized(&self, id: u32, value: f64) -> tresult {
        if self.shared.set_value(id, value) {
            kResultOk
        } else {
            kInvalidArgument
        }
    }
    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        let Ok(mut slot) = self.shared.handler.lock() else {
            return kResultFalse;
        };
        *slot = unsafe { ComRef::from_raw(handler) }.map(|handler| handler.to_com_ptr());
        kResultOk
    }
    unsafe fn createView(&self, name: *const c_char) -> *mut IPlugView {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        {
            crate::graph_editor::create_view(name, self.shared.clone())
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let _ = name;
            std::ptr::null_mut()
        }
    }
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
        let source = fixture::wide_mixer();
        let swapped =
            reassigned_project(&source, 0, 1, &BTreeMap::from([(0, 0.25), (1, 0.5)])).unwrap();
        fixture::assert_mixer_assignments(&swapped, 1, 0);
        let parsed = NativeProject::parse(&swapped).unwrap();
        let moved = reassigned_project(
            &swapped,
            1,
            17,
            &normalized_values(&slot_descriptors(&parsed)),
        )
        .unwrap();
        fixture::assert_mixer_assignments(&moved, 17, 0);
        let parsed = NativeProject::parse(&moved).unwrap();
        assert_eq!(
            parsed
                .host_parameters()
                .iter()
                .find(|p| p.node == 4 && p.local_id == 256)
                .unwrap()
                .initial,
            -0.5
        );
        assert_eq!(
            parsed
                .host_parameters()
                .iter()
                .find(|p| p.node == 5 && p.local_id == 0)
                .unwrap()
                .initial,
            4.
        );
    }

    #[test]
    fn assignment_moves_and_swaps_fixed_slots_with_current_control_values() {
        let source = NativeProject::parse(DEFAULT_PROJECT).unwrap();
        let descriptors = slot_descriptors(&source);
        let first = descriptors[&0].unwrap();
        let second = descriptors[&1].unwrap();
        let mut values = normalized_values(&descriptors);
        values.insert(0, 0.75);
        let moved = reassigned_project(DEFAULT_PROJECT, 0, 17, &values).unwrap();
        let parsed = NativeProject::parse(&moved).unwrap();
        assert!(
            parsed
                .host_bindings()
                .iter()
                .any(|binding| binding.slot == 17 && binding.graph_parameter == first.id)
        );
        assert!(
            !parsed
                .host_bindings()
                .iter()
                .any(|binding| binding.slot == 0)
        );
        let document: serde_json::Value = serde_json::from_slice(&moved).unwrap();
        let value = document["signal"]["initialParameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["nodeId"] == first.node && entry["id"] == first.local_id)
            .unwrap()["value"]
            .as_f64()
            .unwrap();
        assert!((value - first.from_normalized(0.75).unwrap() as f64).abs() < 1e-5);
        let swapped = reassigned_project(
            &moved,
            17,
            1,
            &normalized_values(&slot_descriptors(&parsed)),
        )
        .unwrap();
        let parsed = NativeProject::parse(&swapped).unwrap();
        assert!(
            parsed
                .host_bindings()
                .iter()
                .any(|binding| binding.slot == 1 && binding.graph_parameter == first.id)
        );
        assert!(
            parsed
                .host_bindings()
                .iter()
                .any(|binding| binding.slot == 17 && binding.graph_parameter == second.id)
        );
        assert!(reassigned_project(&swapped, 99, 1, &values).is_err());
    }
}
