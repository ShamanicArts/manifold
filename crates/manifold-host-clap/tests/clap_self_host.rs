use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_MIDI, CLAP_EVENT_NOTE_OFF, CLAP_EVENT_NOTE_ON,
    CLAP_EVENT_PARAM_VALUE, clap_event_header, clap_event_midi, clap_event_note,
    clap_event_param_value, clap_input_events, clap_output_events,
};
use clap_sys::ext::audio_ports::{
    CLAP_AUDIO_PORT_IS_MAIN, CLAP_EXT_AUDIO_PORTS, CLAP_PORT_STEREO, clap_audio_port_info,
    clap_plugin_audio_ports,
};
use clap_sys::ext::latency::{CLAP_EXT_LATENCY, clap_plugin_latency};
use clap_sys::ext::note_ports::{
    CLAP_EXT_NOTE_PORTS, CLAP_NOTE_DIALECT_CLAP, CLAP_NOTE_DIALECT_MIDI, clap_note_port_info,
    clap_plugin_note_ports,
};
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, CLAP_PARAM_IS_AUTOMATABLE, CLAP_PARAM_IS_STEPPED, clap_param_info,
    clap_plugin_params,
};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_plugin_state};
use clap_sys::ext::tail::{CLAP_EXT_TAIL, clap_plugin_tail};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::host::clap_host;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::process::{
    CLAP_PROCESS_CONTINUE, CLAP_PROCESS_ERROR, clap_process, clap_process_status,
};
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::version::CLAP_VERSION;
use manifold_core::TransportState;
use manifold_core::graph::{Connection, ExecutionPlan, GraphDescription, NodeKind, NodeSpec};
use manifold_host_clap::{
    ClapHostBackend, ClapLibrary, HostedMainThreadRequests, HostedPluginBackend,
    HostedPluginFactory, HostedPluginInfo, HostedPluginNode,
};
use manifold_node::SignalKind;
use manifold_node::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, NodeRegistry,
};
use manifold_node::{CustomProcessCtx, EventKind, MAX_CUSTOM_PORTS, TimedEvent};

static ON_MAIN_THREAD_CALLS: AtomicU32 = AtomicU32::new(0);
static ENTRY_INIT_CALLS: AtomicU32 = AtomicU32::new(0);
static ENTRY_DEINIT_CALLS: AtomicU32 = AtomicU32::new(0);

const TEST_ID: &CStr = c"test.host-clap.gain-sine";

#[repr(C)]
struct Features([*const c_char; 2]);
unsafe impl Sync for Features {}

static TEST_FEATURES: Features = Features([c"audio-effect".as_ptr(), null()]);

static TEST_DESCRIPTOR: clap_plugin_descriptor = clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: TEST_ID.as_ptr(),
    name: c"Host Clap Gain Sine".as_ptr(),
    vendor: c"Manifold Tests".as_ptr(),
    url: c"https://example.test".as_ptr(),
    manual_url: c"https://example.test".as_ptr(),
    support_url: c"https://example.test".as_ptr(),
    version: c"1.0.0".as_ptr(),
    description: c"Deterministic gain and MIDI sine test plugin".as_ptr(),
    features: TEST_FEATURES.0.as_ptr(),
};

#[repr(C)]
struct TestPlugin {
    plugin: clap_plugin,
    host: *const clap_host,
    gain: f32,
    tone: f32,
    gate: bool,
    phase: f64,
    frequency: f64,
    note_id: i32,
    velocity: f32,
    current_key: i16,
    active: bool,
    processing: bool,
    sample_rate: f64,
    main_thread_calls: u32,
}

unsafe fn instance(plugin: *const clap_plugin) -> Option<&'static mut TestPlugin> {
    if plugin.is_null() {
        return None;
    }
    let pointer = unsafe { (*plugin).plugin_data } as *mut TestPlugin;
    if pointer.is_null() {
        None
    } else {
        Some(unsafe { &mut *pointer })
    }
}

fn copy_name(destination: &mut [c_char], text: &str) {
    destination.fill(0);
    let capacity = destination.len().saturating_sub(1);
    for (slot, byte) in destination.iter_mut().take(capacity).zip(text.bytes()) {
        *slot = byte as c_char;
    }
}

unsafe extern "C" fn test_count(factory: *const clap_plugin_factory) -> u32 {
    if factory.is_null() { 0 } else { 1 }
}

unsafe extern "C" fn test_descriptor(
    _factory: *const clap_plugin_factory,
    index: u32,
) -> *const clap_plugin_descriptor {
    if index == 0 { &TEST_DESCRIPTOR } else { null() }
}

unsafe extern "C" fn test_create(
    _factory: *const clap_plugin_factory,
    host: *const clap_host,
    id: *const c_char,
) -> *const clap_plugin {
    if host.is_null() || id.is_null() {
        return null();
    }
    let requested = unsafe { CStr::from_ptr(id) };
    if requested != TEST_ID {
        return null();
    }
    let instance = Box::new(TestPlugin {
        plugin: clap_plugin {
            desc: &TEST_DESCRIPTOR,
            plugin_data: null_mut(),
            init: Some(test_init),
            destroy: Some(test_destroy),
            activate: Some(test_activate),
            deactivate: Some(test_deactivate),
            start_processing: Some(test_start_processing),
            stop_processing: Some(test_stop_processing),
            reset: Some(test_reset),
            process: Some(test_process),
            get_extension: Some(test_get_extension),
            on_main_thread: Some(test_on_main_thread),
        },
        host,
        gain: 1.0,
        tone: 0.5,
        gate: false,
        phase: 0.0,
        frequency: 440.0,
        note_id: -1,
        velocity: 1.0,
        current_key: -1,
        active: false,
        processing: false,
        sample_rate: 48_000.0,
        main_thread_calls: 0,
    });
    let raw = Box::into_raw(instance);
    unsafe {
        (*raw).plugin.plugin_data = raw as *mut c_void;
        &(*raw).plugin as *const clap_plugin
    }
}

static TEST_FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(test_count),
    get_plugin_descriptor: Some(test_descriptor),
    create_plugin: Some(test_create),
};

unsafe extern "C" fn test_init(plugin: *const clap_plugin) -> bool {
    unsafe { instance(plugin) }.is_some()
}

unsafe extern "C" fn test_destroy(plugin: *const clap_plugin) {
    if plugin.is_null() {
        return;
    }
    let pointer = unsafe { (*plugin).plugin_data } as *mut TestPlugin;
    if !pointer.is_null() {
        unsafe {
            drop(Box::from_raw(pointer));
        }
    }
}

unsafe extern "C" fn test_activate(
    plugin: *const clap_plugin,
    sample_rate: f64,
    _min_frames: u32,
    max_frames: u32,
) -> bool {
    let Some(instance) = (unsafe { instance(plugin) }) else {
        return false;
    };
    if !sample_rate.is_finite() || sample_rate <= 0.0 || max_frames == 0 {
        return false;
    }
    instance.sample_rate = sample_rate;
    instance.active = true;
    true
}

unsafe extern "C" fn test_deactivate(plugin: *const clap_plugin) {
    if let Some(instance) = unsafe { instance(plugin) } {
        instance.active = false;
        instance.processing = false;
    }
}

unsafe extern "C" fn test_start_processing(plugin: *const clap_plugin) -> bool {
    let Some(instance) = (unsafe { instance(plugin) }) else {
        return false;
    };
    if !instance.active {
        return false;
    }
    instance.processing = true;
    true
}

unsafe extern "C" fn test_stop_processing(plugin: *const clap_plugin) {
    if let Some(instance) = unsafe { instance(plugin) } {
        instance.processing = false;
    }
}

unsafe extern "C" fn test_reset(plugin: *const clap_plugin) {
    if let Some(instance) = unsafe { instance(plugin) } {
        instance.phase = 0.0;
        instance.gate = false;
    }
}

unsafe extern "C" fn test_audio_ports_count(_plugin: *const clap_plugin, _input: bool) -> u32 {
    1
}

unsafe extern "C" fn test_audio_ports_get(
    _plugin: *const clap_plugin,
    index: u32,
    input: bool,
    out: *mut clap_audio_port_info,
) -> bool {
    if index != 0 || out.is_null() {
        return false;
    }
    let mut info: clap_audio_port_info = unsafe { std::mem::MaybeUninit::zeroed().assume_init() };
    info.id = u32::from(!input);
    info.flags = CLAP_AUDIO_PORT_IS_MAIN;
    info.channel_count = 2;
    info.port_type = CLAP_PORT_STEREO.as_ptr();
    info.in_place_pair = u32::MAX;
    copy_name(&mut info.name, if input { "Main In" } else { "Main Out" });
    unsafe { *out = info };
    true
}

static TEST_AUDIO_PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports {
    count: Some(test_audio_ports_count),
    get: Some(test_audio_ports_get),
};

unsafe extern "C" fn test_note_ports_count(_plugin: *const clap_plugin, _input: bool) -> u32 {
    1
}

unsafe extern "C" fn test_note_ports_get(
    _plugin: *const clap_plugin,
    index: u32,
    _input: bool,
    out: *mut clap_note_port_info,
) -> bool {
    if index != 0 || out.is_null() {
        return false;
    }
    let mut info: clap_note_port_info = unsafe { std::mem::MaybeUninit::zeroed().assume_init() };
    info.id = index;
    info.supported_dialects = CLAP_NOTE_DIALECT_CLAP | CLAP_NOTE_DIALECT_MIDI;
    info.preferred_dialect = CLAP_NOTE_DIALECT_CLAP;
    copy_name(&mut info.name, "Notes");
    unsafe { *out = info };
    true
}

static TEST_NOTE_PORTS: clap_plugin_note_ports = clap_plugin_note_ports {
    count: Some(test_note_ports_count),
    get: Some(test_note_ports_get),
};

unsafe extern "C" fn test_param_count(_plugin: *const clap_plugin) -> u32 {
    2
}

unsafe extern "C" fn test_param_info(
    _plugin: *const clap_plugin,
    index: u32,
    out: *mut clap_param_info,
) -> bool {
    if out.is_null() || index > 1 {
        return false;
    }
    let mut info: clap_param_info = unsafe { std::mem::MaybeUninit::zeroed().assume_init() };
    info.id = index;
    info.flags = CLAP_PARAM_IS_AUTOMATABLE | if index == 1 { CLAP_PARAM_IS_STEPPED } else { 0 };
    info.cookie = null_mut();
    match index {
        0 => {
            info.min_value = 0.0;
            info.max_value = 4.0;
            info.default_value = 1.0;
            copy_name(&mut info.name, "Gain");
            copy_name(&mut info.module, "Main");
        }
        _ => {
            info.min_value = 0.0;
            info.max_value = 1.0;
            info.default_value = 0.5;
            copy_name(&mut info.name, "Tone");
            copy_name(&mut info.module, "Main");
        }
    }
    unsafe { *out = info };
    true
}

unsafe extern "C" fn test_param_value(plugin: *const clap_plugin, id: u32, out: *mut f64) -> bool {
    let Some(instance) = (unsafe { instance(plugin) }) else {
        return false;
    };
    if out.is_null() {
        return false;
    }
    let value = match id {
        0 => f64::from(instance.gain),
        1 => f64::from(instance.tone),
        _ => return false,
    };
    unsafe { *out = value };
    true
}

fn apply_param_value(instance: &mut TestPlugin, id: u32, value: f64) {
    if !value.is_finite() {
        return;
    }
    match id {
        0 => instance.gain = (value as f32).clamp(0.0, 4.0),
        1 => instance.tone = (value as f32).clamp(0.0, 1.0),
        _ => {}
    }
}

unsafe fn apply_param_events(instance: &mut TestPlugin, list: *const clap_input_events) {
    if list.is_null() {
        return;
    }
    let (Some(size), Some(get)) = (unsafe { (*list).size }, unsafe { (*list).get }) else {
        return;
    };
    let count = unsafe { size(list) };
    for index in 0..count {
        let header = unsafe { get(list, index) };
        if header.is_null() {
            continue;
        }
        let header = unsafe { &*header };
        if header.space_id != CLAP_CORE_EVENT_SPACE_ID
            || header.type_ != CLAP_EVENT_PARAM_VALUE
            || (header.size as usize) < std::mem::size_of::<clap_event_param_value>()
        {
            continue;
        }
        let event =
            unsafe { &*(header as *const clap_event_header as *const clap_event_param_value) };
        apply_param_value(instance, event.param_id, event.value);
    }
}

unsafe extern "C" fn test_param_flush(
    plugin: *const clap_plugin,
    input: *const clap_input_events,
    _output: *const clap_output_events,
) {
    if let Some(instance) = unsafe { instance(plugin) } {
        unsafe { apply_param_events(instance, input) };
    }
}

static TEST_PARAMS: clap_plugin_params = clap_plugin_params {
    count: Some(test_param_count),
    get_info: Some(test_param_info),
    get_value: Some(test_param_value),
    value_to_text: None,
    text_to_value: None,
    flush: Some(test_param_flush),
};

unsafe extern "C" fn test_latency_get(_plugin: *const clap_plugin) -> u32 {
    32
}

static TEST_LATENCY: clap_plugin_latency = clap_plugin_latency {
    get: Some(test_latency_get),
};

unsafe extern "C" fn test_tail_get(_plugin: *const clap_plugin) -> u32 {
    128
}

static TEST_TAIL: clap_plugin_tail = clap_plugin_tail {
    get: Some(test_tail_get),
};

unsafe extern "C" fn test_state_save(
    plugin: *const clap_plugin,
    stream: *const clap_ostream,
) -> bool {
    let Some(instance) = (unsafe { instance(plugin) }) else {
        return false;
    };
    if stream.is_null() {
        return false;
    }
    let Some(write) = (unsafe { (*stream).write }) else {
        return false;
    };
    let mut bytes = [0u8; 29];
    bytes[0..4].copy_from_slice(&instance.gain.to_le_bytes());
    bytes[4..8].copy_from_slice(&instance.tone.to_le_bytes());
    bytes[8..16].copy_from_slice(&instance.phase.to_le_bytes());
    bytes[16..24].copy_from_slice(&instance.frequency.to_le_bytes());
    bytes[24] = u8::from(instance.gate);
    bytes[25..29].copy_from_slice(&instance.note_id.to_le_bytes());
    let written = unsafe { write(stream, bytes.as_ptr() as *const c_void, bytes.len() as u64) };
    written == bytes.len() as i64
}

unsafe extern "C" fn test_state_load(
    plugin: *const clap_plugin,
    stream: *const clap_istream,
) -> bool {
    let Some(instance) = (unsafe { instance(plugin) }) else {
        return false;
    };
    if stream.is_null() {
        return false;
    }
    let Some(read) = (unsafe { (*stream).read }) else {
        return false;
    };
    let mut bytes = [0u8; 29];
    let count = unsafe {
        read(
            stream,
            bytes.as_mut_ptr() as *mut c_void,
            bytes.len() as u64,
        )
    };
    if count != bytes.len() as i64 {
        return false;
    }
    instance.gain = f32::from_le_bytes(bytes[0..4].try_into().expect("gain bytes"));
    instance.tone = f32::from_le_bytes(bytes[4..8].try_into().expect("tone bytes"));
    instance.phase = f64::from_le_bytes(bytes[8..16].try_into().expect("phase bytes"));
    instance.frequency = f64::from_le_bytes(bytes[16..24].try_into().expect("frequency bytes"));
    instance.gate = bytes[24] != 0;
    instance.note_id = i32::from_le_bytes(bytes[25..29].try_into().expect("note bytes"));
    true
}

static TEST_STATE: clap_plugin_state = clap_plugin_state {
    save: Some(test_state_save),
    load: Some(test_state_load),
};

unsafe extern "C" fn test_on_main_thread(plugin: *const clap_plugin) {
    if let Some(instance) = unsafe { instance(plugin) } {
        instance.main_thread_calls += 1;
        ON_MAIN_THREAD_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe extern "C" fn test_get_extension(
    _plugin: *const clap_plugin,
    id: *const c_char,
) -> *const c_void {
    if id.is_null() {
        return null();
    }
    let id = unsafe { CStr::from_ptr(id) };
    if id == CLAP_EXT_AUDIO_PORTS {
        &TEST_AUDIO_PORTS as *const _ as *const c_void
    } else if id == CLAP_EXT_NOTE_PORTS {
        &TEST_NOTE_PORTS as *const _ as *const c_void
    } else if id == CLAP_EXT_PARAMS {
        &TEST_PARAMS as *const _ as *const c_void
    } else if id == CLAP_EXT_LATENCY {
        &TEST_LATENCY as *const _ as *const c_void
    } else if id == CLAP_EXT_TAIL {
        &TEST_TAIL as *const _ as *const c_void
    } else if id == CLAP_EXT_STATE {
        &TEST_STATE as *const _ as *const c_void
    } else {
        null()
    }
}

unsafe fn emit_note_output(
    out_events: *const clap_output_events,
    type_: u16,
    channel: i16,
    key: i16,
    velocity: f64,
) {
    if out_events.is_null() {
        return;
    }
    let Some(try_push) = (unsafe { (*out_events).try_push }) else {
        return;
    };
    let event = clap_event_note {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_note>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_,
            flags: 0,
        },
        note_id: -1,
        port_index: 0,
        channel,
        key,
        velocity,
    };
    unsafe { try_push(out_events, &event.header as *const clap_event_header) };
}

unsafe fn handle_note_on(instance: &mut TestPlugin, channel: i16, key: i16, velocity: f64) {
    if key == 120 {
        if !instance.host.is_null()
            && let Some(request_callback) = unsafe { (*instance.host).request_callback }
        {
            unsafe { request_callback(instance.host) };
        }
        return;
    }
    instance.gate = true;
    instance.current_key = key;
    instance.frequency = 440.0 * 2.0_f64.powf((f64::from(key) - 69.0) / 12.0);
    instance.velocity = velocity.clamp(0.0, 1.0) as f32;
    instance.note_id = -1;
    let _ = channel;
}

unsafe fn handle_note_off(instance: &mut TestPlugin, _channel: i16, key: i16, _note_id: i32) {
    if key == instance.current_key {
        instance.gate = false;
    }
}

unsafe extern "C" fn test_process(
    plugin: *const clap_plugin,
    block: *const clap_process,
) -> clap_process_status {
    let Some(instance) = (unsafe { instance(plugin) }) else {
        return CLAP_PROCESS_ERROR;
    };
    if block.is_null() || !instance.active || !instance.processing {
        return CLAP_PROCESS_ERROR;
    }
    let block = unsafe { &*block };
    let frames = block.frames_count as usize;
    if frames == 0 {
        return CLAP_PROCESS_CONTINUE;
    }
    let out_events = block.out_events;
    if !block.in_events.is_null() {
        let (Some(size), Some(get)) = (unsafe { (*block.in_events).size }, unsafe {
            (*block.in_events).get
        }) else {
            return CLAP_PROCESS_ERROR;
        };
        let count = unsafe { size(block.in_events) };
        for index in 0..count {
            let header = unsafe { get(block.in_events, index) };
            if header.is_null() {
                return CLAP_PROCESS_ERROR;
            }
            let header = unsafe { &*header };
            if header.space_id != CLAP_CORE_EVENT_SPACE_ID {
                continue;
            }
            match header.type_ {
                CLAP_EVENT_PARAM_VALUE => {
                    if (header.size as usize) < std::mem::size_of::<clap_event_param_value>() {
                        return CLAP_PROCESS_ERROR;
                    }
                    let event = unsafe {
                        &*(header as *const clap_event_header as *const clap_event_param_value)
                    };
                    apply_param_value(instance, event.param_id, event.value);
                }
                CLAP_EVENT_NOTE_ON => {
                    if (header.size as usize) < std::mem::size_of::<clap_event_note>() {
                        return CLAP_PROCESS_ERROR;
                    }
                    let event =
                        unsafe { &*(header as *const clap_event_header as *const clap_event_note) };
                    unsafe { handle_note_on(instance, event.channel, event.key, event.velocity) };
                    if event.key == 60 {
                        unsafe {
                            emit_note_output(
                                out_events,
                                CLAP_EVENT_NOTE_ON,
                                event.channel,
                                72,
                                0.5,
                            );
                        }
                    }
                }
                CLAP_EVENT_NOTE_OFF => {
                    if (header.size as usize) < std::mem::size_of::<clap_event_note>() {
                        return CLAP_PROCESS_ERROR;
                    }
                    let event =
                        unsafe { &*(header as *const clap_event_header as *const clap_event_note) };
                    unsafe {
                        handle_note_off(instance, event.channel, event.key, event.note_id);
                    }
                    if event.key == 60 {
                        unsafe {
                            emit_note_output(
                                out_events,
                                CLAP_EVENT_NOTE_OFF,
                                event.channel,
                                72,
                                0.0,
                            );
                        }
                    }
                }
                CLAP_EVENT_MIDI => {
                    if (header.size as usize) < std::mem::size_of::<clap_event_midi>() {
                        return CLAP_PROCESS_ERROR;
                    }
                    let event =
                        unsafe { &*(header as *const clap_event_header as *const clap_event_midi) };
                    let status = event.data[0] & 0xF0;
                    let channel = (event.data[0] & 0x0F) as i16;
                    match status {
                        0x90 if event.data[2] > 0 => unsafe {
                            handle_note_on(
                                instance,
                                channel,
                                event.data[1] as i16,
                                f64::from(event.data[2]) / 127.0,
                            );
                        },
                        0x80 | 0x90 => unsafe {
                            handle_note_off(instance, channel, event.data[1] as i16, -1);
                        },
                        0xB0 if event.data[1] == 120 || event.data[1] == 123 => {
                            instance.gate = false;
                            instance.current_key = -1;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    let phase_step = 2.0 * std::f64::consts::PI * instance.frequency / instance.sample_rate;
    let gain = instance.gain;
    let tone_amp = 0.1 + 0.3 * instance.tone;
    let velocity = instance.velocity;
    let gate_on = instance.gate;
    let mut phase = instance.phase;

    let output_bus = if !block.audio_outputs.is_null() && block.audio_outputs_count > 0 {
        Some(unsafe { &*block.audio_outputs })
    } else {
        None
    };
    let Some(output_bus) = output_bus else {
        return CLAP_PROCESS_ERROR;
    };
    if output_bus.channel_count < 2 || output_bus.data32.is_null() {
        return CLAP_PROCESS_ERROR;
    }
    let out_left = unsafe { *output_bus.data32.add(0) };
    let out_right = unsafe { *output_bus.data32.add(1) };
    if out_left.is_null() || out_right.is_null() {
        return CLAP_PROCESS_ERROR;
    }
    let input_bus = if !block.audio_inputs.is_null() && block.audio_inputs_count > 0 {
        Some(unsafe { &*block.audio_inputs })
    } else {
        None
    };
    let (in_left, in_right) = match input_bus {
        Some(bus) if bus.channel_count >= 2 && !bus.data32.is_null() => {
            let left = unsafe { *bus.data32.add(0) };
            let right = unsafe { *bus.data32.add(1) };
            if left.is_null() || right.is_null() {
                (null(), null())
            } else {
                (left as *const f32, right as *const f32)
            }
        }
        _ => (null(), null()),
    };
    for frame in 0..frames {
        let input_l = if in_left.is_null() {
            0.0
        } else {
            unsafe { *in_left.add(frame) }
        };
        let input_r = if in_right.is_null() {
            0.0
        } else {
            unsafe { *in_right.add(frame) }
        };
        let tone = if gate_on {
            let value = phase.sin() as f32 * velocity * tone_amp;
            phase += phase_step;
            if phase > 2.0 * std::f64::consts::PI {
                phase -= 2.0 * std::f64::consts::PI;
            }
            value
        } else {
            0.0
        };
        unsafe {
            *out_left.add(frame) = input_l * gain + tone;
            *out_right.add(frame) = input_r * gain + tone;
        }
    }
    instance.phase = phase;
    CLAP_PROCESS_CONTINUE
}

unsafe extern "C" fn test_entry_init(_plugin_path: *const c_char) -> bool {
    ENTRY_INIT_CALLS.fetch_add(1, Ordering::Relaxed);
    true
}

unsafe extern "C" fn test_entry_deinit() {
    ENTRY_DEINIT_CALLS.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn test_entry_factory(id: *const c_char) -> *const c_void {
    if id.is_null() {
        return null();
    }
    if unsafe { CStr::from_ptr(id) } == CLAP_PLUGIN_FACTORY_ID {
        &TEST_FACTORY as *const _ as *const c_void
    } else {
        null()
    }
}

static TEST_ENTRY: clap_plugin_entry = clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(test_entry_init),
    deinit: Some(test_entry_deinit),
    get_factory: Some(test_entry_factory),
};

fn compile_plan(registry: &NodeRegistry, spec: &CustomNodeSpec) -> ExecutionPlan {
    let mut nodes = vec![
        NodeSpec {
            id: 1,
            kind: NodeKind::InputRaw,
        },
        NodeSpec {
            id: 2,
            kind: NodeKind::Custom {
                spec: Arc::new(spec.clone()),
                config: CustomNodeConfig::new(),
            },
        },
        NodeSpec {
            id: 3,
            kind: NodeKind::Output,
        },
    ];
    let mut connections = vec![
        Connection {
            from: 1,
            output_port: 0,
            to: 2,
            input_port: 0,
        },
        Connection {
            from: 2,
            output_port: 0,
            to: 3,
            input_port: 0,
        },
    ];
    if let Some(midi_in) = spec
        .inputs
        .iter()
        .position(|port| port.signal == SignalKind::Midi)
    {
        nodes.push(NodeSpec {
            id: 4,
            kind: NodeKind::MidiInput,
        });
        connections.push(Connection {
            from: 4,
            output_port: 0,
            to: 2,
            input_port: midi_in,
        });
    }
    if let Some(midi_out) = spec
        .outputs
        .iter()
        .position(|port| port.signal == SignalKind::Midi)
    {
        nodes.push(NodeSpec {
            id: 5,
            kind: NodeKind::MidiOutput,
        });
        connections.push(Connection {
            from: 2,
            output_port: midi_out,
            to: 5,
            input_port: 0,
        });
    }
    GraphDescription { nodes, connections }
        .compile_with_registry(48_000.0, 128, false, None, registry)
        .expect("compile hosted plugin plan")
}

fn render_block(
    plan: &mut ExecutionPlan,
    input: [f32; 128],
    events: &[TimedEvent],
) -> ([f32; 128], [f32; 128]) {
    let mut output_left = [0.0f32; 128];
    let mut output_right = [0.0f32; 128];
    if events.is_empty() {
        plan.process([&input, &input], [&mut output_left, &mut output_right]);
    } else {
        plan.process_with_events(
            [&input, &input],
            [&mut output_left, &mut output_right],
            events,
        )
        .expect("process events");
    }
    (output_left, output_right)
}

fn make_ctx<'a>(
    frames: usize,
    max_frames: usize,
    input_left: &'a [f32],
    input_right: &'a [f32],
    output_left: &'a mut [f32],
    output_right: &'a mut [f32],
    extra_outputs: &'a mut [Vec<f32>],
) -> CustomProcessCtx<'a> {
    let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    input_signals[0] = SignalKind::Audio;
    let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    output_signals[0] = SignalKind::Audio;
    let input_left_slices = [input_left; MAX_CUSTOM_PORTS];
    let input_right_slices = [input_right; MAX_CUSTOM_PORTS];
    CustomProcessCtx::new(
        frames,
        48_000.0,
        max_frames,
        1,
        input_signals,
        input_left_slices,
        input_right_slices,
        1,
        output_signals,
        output_left,
        output_right,
        extra_outputs,
    )
    .with_transport(TransportState::inactive())
}

#[test]
fn clap_self_host_contract_audio_params_midi_latency_state_and_requests() {
    let init_before = ENTRY_INIT_CALLS.load(Ordering::Relaxed);
    let deinit_before = ENTRY_DEINIT_CALLS.load(Ordering::Relaxed);
    {
        let mut registry = NodeRegistry::new();
        let parameters = {
            let backend =
                ClapHostBackend::from_static_entry(&TEST_ENTRY, Some("test.host-clap.gain-sine"))
                    .expect("instantiate test plugin");
            assert_eq!(backend.info().id, "test.host-clap.gain-sine");
            assert_eq!(backend.info().audio_inputs, 1);
            assert_eq!(backend.info().audio_outputs, 1);
            assert!(backend.info().supports_midi_in);
            assert!(backend.info().supports_midi_out);
            assert_eq!(backend.parameters().len(), 2);
            assert_eq!(backend.latency_samples(), 32);
            assert_eq!(backend.tail_samples(), Some(128));
            backend.parameters().to_vec()
        };
        let info = HostedPluginInfo {
            id: "test.host-clap.gain-sine".into(),
            name: "Host Clap Gain Sine".into(),
            vendor: "Manifold Tests".into(),
            version: "1.0.0".into(),
            audio_inputs: 1,
            audio_outputs: 1,
            supports_midi_in: true,
            supports_midi_out: true,
        };
        let factory = HostedPluginFactory::new(info.clone(), parameters, || {
            ClapHostBackend::from_static_entry(&TEST_ENTRY, Some("test.host-clap.gain-sine"))
        })
        .expect("factory from plugin info");
        let spec = factory.spec().clone();
        assert_eq!(spec.type_id, "hosted/test.host-clap.gain-sine");
        assert_eq!(spec.parameters.len(), 2);
        registry.register(factory).unwrap();

        let mut plan = compile_plan(&registry, &spec);
        assert_eq!(plan.latency_samples(), 32);
        assert_eq!(plan.parameter_target(2, 0), Some(1.0));

        // Non-silent audio and accurate parameter automation.
        let (left, right) = render_block(&mut plan, [0.25; 128], &[]);
        assert!(left.iter().all(|sample| sample.is_finite()));
        assert!(right.iter().all(|sample| sample.is_finite()));
        assert!((left[0] - 0.25).abs() < 1e-5);
        assert!((right[0] - 0.25).abs() < 1e-5);

        assert!(plan.set_parameter(2, 0, 2.5));
        assert_eq!(plan.parameter_target(2, 0), Some(2.5));
        assert!(!plan.set_parameter(2, 0, f32::NAN));
        assert!(!plan.set_parameter(2, 0, 9.0));
        assert!(!plan.set_parameter(2, 99, 1.0));
        let (left, right) = render_block(&mut plan, [0.25; 128], &[]);
        assert!((left[0] - 0.625).abs() < 1e-5);
        assert!((right[0] - 0.625).abs() < 1e-5);

        // MIDI note triggers the tone and emits a translated MIDI output event.
        let note_on = [TimedEvent {
            offset: 0,
            node: 2,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        }];
        let (left, _) = render_block(&mut plan, [0.0; 128], &note_on);
        let peak = left
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        assert!(peak > 0.05, "note-on tone should be audible, peak={peak}");
        assert!(
            plan.midi_output_events()
                .iter()
                .any(|event| event.node == 5
                    && matches!(event.kind, EventKind::NoteOn { note: 72, .. })),
            "plugin note output routed to MidiOutput: {:?}",
            plan.midi_output_events()
        );

        let note_off = [TimedEvent {
            offset: 0,
            node: 2,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        }];
        let (left, _) = render_block(&mut plan, [0.0; 128], &note_off);
        assert!(
            left.iter().all(|sample| sample.abs() < 1e-6),
            "note-off should release tone cleanly"
        );

        // Request_callback sets lock-free host flags and runs plugin.on_main_thread.
        let callback_before = ON_MAIN_THREAD_CALLS.load(Ordering::Relaxed);
        let trigger = [TimedEvent {
            offset: 0,
            node: 2,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 120,
                velocity: 127,
            },
        }];
        let _ = render_block(&mut plan, [0.0; 128], &trigger);
        let mut callback_calls = 0u32;
        // The plan owns the node instance; exercise the same callback through a
        // directly managed node/backend pair for explicit request inspection.
        let mut backend =
            ClapHostBackend::from_static_entry(&TEST_ENTRY, Some("test.host-clap.gain-sine"))
                .unwrap();
        backend.activate(48_000.0, 1, 128).unwrap();
        backend.start_processing().unwrap();
        let mut node = HostedPluginNode::new(backend, 128);
        let in_left = [0.0f32; 128];
        let in_right = [0.0f32; 128];
        let mut out_left = [0.0f32; 128];
        let mut out_right = [0.0f32; 128];
        let mut extra = Vec::new();
        node.send_event(EventKind::NoteOn {
            channel: 0,
            note: 120,
            velocity: 127,
        });
        {
            let mut ctx = make_ctx(
                128,
                128,
                &in_left,
                &in_right,
                &mut out_left,
                &mut out_right,
                &mut extra,
            );
            node.process(&mut ctx);
        }
        let requests = node.backend().take_main_thread_requests();
        assert!(requests.callback);
        assert!(
            requests
                == HostedMainThreadRequests {
                    callback: true,
                    ..Default::default()
                }
        );
        assert_eq!(
            ON_MAIN_THREAD_CALLS.load(Ordering::Relaxed),
            callback_before
        );
        node.flush_main_thread_callbacks();
        callback_calls += 1;
        assert_eq!(
            ON_MAIN_THREAD_CALLS.load(Ordering::Relaxed),
            callback_before + callback_calls
        );

        // State save/restore round-trip on the direct node, with cache refresh.
        assert!(node.set_parameter(0, 2.5));
        let saved = node.save_state().expect("save plugin state");
        assert!(!saved.is_empty());
        assert!(node.set_parameter(0, 0.25));
        node.flush_main_thread_callbacks();
        {
            let mut ctx = make_ctx(
                128,
                128,
                &in_left,
                &in_right,
                &mut out_left,
                &mut out_right,
                &mut extra,
            );
            node.process(&mut ctx);
        }
        node.load_state(&saved).expect("load plugin state");
        assert_eq!(node.parameter_target(0), Some(2.5));
        assert!(node.load_state(&[1, 2, 3]).is_err());
        assert_eq!(node.tail_samples(), Some(128));
        assert_eq!(node.latency_samples(), 32);

        // Bit-exact audio parity after save/load into two fresh graph plans.
        let mut state_backend =
            ClapHostBackend::from_static_entry(&TEST_ENTRY, Some("test.host-clap.gain-sine"))
                .unwrap();
        assert!(state_backend.set_parameter_immediate(0, 2.5));
        let saved_bytes = state_backend.save_state().expect("save standalone state");

        let mut registry_a = NodeRegistry::new();
        let factory_a = HostedPluginFactory::new(
            info.clone(),
            {
                let b = ClapHostBackend::from_static_entry(
                    &TEST_ENTRY,
                    Some("test.host-clap.gain-sine"),
                )
                .unwrap();
                b.parameters().to_vec()
            },
            || ClapHostBackend::from_static_entry(&TEST_ENTRY, Some("test.host-clap.gain-sine")),
        )
        .unwrap();
        let spec_a = factory_a.spec().clone();
        registry_a.register(factory_a).unwrap();
        let mut plan_a = compile_plan(&registry_a, &spec_a);
        assert!(plan_a.set_parameter(2, 0, 2.5));
        let (left_a, right_a) = render_block(&mut plan_a, [0.25; 128], &[]);

        let mut registry_b = NodeRegistry::new();
        let saved_for_b = saved_bytes.clone();
        let params_b = {
            let b =
                ClapHostBackend::from_static_entry(&TEST_ENTRY, Some("test.host-clap.gain-sine"))
                    .unwrap();
            b.parameters().to_vec()
        };
        let factory_b = HostedPluginFactory::new(info.clone(), params_b, move || {
            let mut b =
                ClapHostBackend::from_static_entry(&TEST_ENTRY, Some("test.host-clap.gain-sine"))?;
            b.load_state(&saved_for_b)?;
            Ok(b)
        })
        .unwrap();
        let spec_b = factory_b.spec().clone();
        registry_b.register(factory_b).unwrap();
        let mut plan_b = compile_plan(&registry_b, &spec_b);
        let (left_b, right_b) = render_block(&mut plan_b, [0.25; 128], &[]);
        assert_eq!(left_a, left_b);
        assert_eq!(right_a, right_b);

        // Fail-closed paths: missing plugin, bad library path, invalid config.
        assert_eq!(
            ClapHostBackend::from_static_entry(&TEST_ENTRY, Some("missing.plugin"))
                .err()
                .unwrap(),
            manifold_host_clap::HostedPluginError::PluginNotFound
        );
        assert!(matches!(
            ClapLibrary::open("/definitely/missing/libfixture_clap.so"),
            Err(manifold_host_clap::HostedPluginError::LibraryLoad(_))
        ));
        let mut invalid =
            ClapHostBackend::from_static_entry(&TEST_ENTRY, Some("test.host-clap.gain-sine"))
                .unwrap();
        assert_eq!(
            invalid.activate(f64::NAN, 1, 128).err().unwrap(),
            manifold_host_clap::HostedPluginError::InvalidConfig
        );
        assert_eq!(
            invalid.activate(48_000.0, 256, 128).err().unwrap(),
            manifold_host_clap::HostedPluginError::InvalidConfig
        );
        assert_eq!(
            invalid.start_processing().err().unwrap(),
            manifold_host_clap::HostedPluginError::NotActive
        );
        invalid.activate(48_000.0, 1, 128).unwrap();
        invalid.start_processing().unwrap();
        assert_eq!(
            invalid.activate(48_000.0, 1, 128).err().unwrap(),
            manifold_host_clap::HostedPluginError::AlreadyActive
        );
        invalid.reset();

        // Short caller slices fail closed with zeroed outputs instead of UB.
        let mut slice_backend =
            ClapHostBackend::from_static_entry(&TEST_ENTRY, Some("test.host-clap.gain-sine"))
                .unwrap();
        slice_backend.activate(48_000.0, 1, 128).unwrap();
        slice_backend.start_processing().unwrap();
        let short = [0.5f32; 64];
        let mut out_sl = [1.0f32; 128];
        let mut out_sr = [1.0f32; 128];
        let mut midi_out = Vec::new();
        slice_backend.process(
            &[&short, &short],
            &mut [&mut out_sl[..], &mut out_sr[..]],
            &[],
            &[],
            &mut midi_out,
            TransportState::inactive(),
            128,
        );
        assert!(out_sl.iter().all(|sample| *sample == 0.0));
        assert!(out_sr.iter().all(|sample| *sample == 0.0));
        let full = [0.5f32; 128];
        let mut short_out_l = [1.0f32; 64];
        let mut short_out_r = [1.0f32; 64];
        slice_backend.process(
            &[&full, &full],
            &mut [&mut short_out_l[..], &mut short_out_r[..]],
            &[],
            &[],
            &mut midi_out,
            TransportState::inactive(),
            128,
        );
        assert!(short_out_l.iter().all(|sample| *sample == 0.0));
        assert!(short_out_r.iter().all(|sample| *sample == 0.0));
    }
    let init_after = ENTRY_INIT_CALLS.load(Ordering::Relaxed) - init_before;
    let deinit_after = ENTRY_DEINIT_CALLS.load(Ordering::Relaxed) - deinit_before;
    assert!(init_after > 0);
    assert_eq!(init_after, deinit_after);
    assert_eq!(
        ENTRY_INIT_CALLS.load(Ordering::Relaxed),
        ENTRY_DEINIT_CALLS.load(Ordering::Relaxed)
    );
}

#[test]
fn clap_hosts_real_manifold_clap_library_inside_execution_plan() {
    #[cfg(not(unix))]
    {
        println!(
            "skipping Manifold.clap self-host: dynamic CLAP loading is unsupported on this platform"
        );
        return;
    }
    #[cfg(unix)]
    {
        let library_name = format!(
            "{}manifold_clap{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        );
        let mut candidates = Vec::new();
        if let Some(path) = std::env::var_os("MANIFOLD_CLAP_LIB") {
            candidates.push(std::path::PathBuf::from(path));
        }
        if let Some(target_dir) = std::env::var_os("CARGO_TARGET_DIR") {
            let target_dir = std::path::PathBuf::from(target_dir);
            candidates.push(target_dir.join("debug").join(&library_name));
            candidates.push(target_dir.join("release").join(&library_name));
        }
        let workspace_target =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
        candidates.push(workspace_target.join("debug").join(&library_name));
        candidates.push(workspace_target.join("release").join(&library_name));
        if let Ok(exe) = std::env::current_exe()
            && let Some(debug_dir) = exe.parent().and_then(|path| path.parent())
        {
            candidates.push(debug_dir.join(&library_name));
        }
        let Some(library_path) = candidates.into_iter().find(|path| path.is_file()) else {
            println!(
                "skipping Manifold.clap self-host: {library_name} not found \
                 (set MANIFOLD_CLAP_LIB or prebuild manifold-clap)"
            );
            return;
        };
        let library = ClapLibrary::open(&library_path).expect("open Manifold.clap library");
        let plugins = library.list_plugins().expect("list Manifold plugins");
        assert!(!plugins.is_empty(), "Manifold library exposed no plugins");
        let found = plugins
            .iter()
            .find(|plugin| {
                plugin.id == "arts.shamanic.manifold.graph"
                    || plugin.id.contains("manifold")
                    || plugin.name.to_ascii_lowercase().contains("manifold")
            })
            .expect("Manifold Graph plugin descriptor missing");
        assert_eq!(found.id, "arts.shamanic.manifold.graph");
        assert!(found.audio_inputs >= 1);
        assert!(found.audio_outputs >= 1);

        let mut backend = library
            .instantiate(Some(&found.id))
            .expect("instantiate Manifold Graph plugin");
        let info = backend.info().clone();
        assert_eq!(info.id, found.id);
        assert!(info.audio_inputs >= 1);
        assert!(info.audio_outputs >= 1);
        let parameters = backend.parameters().to_vec();
        assert!(
            !parameters.is_empty(),
            "Manifold Graph should expose host parameters"
        );
        let first_parameter = parameters[0].clone();
        assert!(backend.get_parameter(first_parameter.id).is_some());

        backend
            .activate(48_000.0, 128, 128)
            .expect("activate Manifold.clap");
        backend.start_processing().expect("start Manifold.clap");
        let saved_state = backend.save_state().expect("save Manifold.clap state");
        assert!(!saved_state.is_empty());
        backend
            .load_state(&saved_state)
            .expect("load Manifold.clap state round-trip");
        let whole_seen_latency = backend.latency_samples();
        let _ = whole_seen_latency;
        let _ = backend.tail_samples();

        let library_for_factory = library.clone();
        let plugin_id = found.id.clone();
        let factory = HostedPluginFactory::new(info.clone(), parameters.clone(), move || {
            library_for_factory.instantiate(Some(&plugin_id))
        })
        .expect("factory for Manifold.clap");
        let spec = factory.spec().clone();
        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();
        let mut plan = compile_plan(&registry, &spec);

        let input_left = [0.2f32; 128];
        let input_right = [-0.2f32; 128];
        let mut output_left = [0.0f32; 128];
        let mut output_right = [0.0f32; 128];
        let note_on = [TimedEvent {
            offset: 0,
            node: 2,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        }];
        let mut peak = 0.0f32;
        for block in 0..8 {
            let events: &[TimedEvent] = if block == 0 { &note_on } else { &[] };
            if events.is_empty() {
                plan.process(
                    [&input_left, &input_right],
                    [&mut output_left, &mut output_right],
                );
            } else {
                plan.process_with_events(
                    [&input_left, &input_right],
                    [&mut output_left, &mut output_right],
                    events,
                )
                .expect("process Manifold.clap plan events");
            }
            for &sample in output_left.iter().chain(output_right.iter()) {
                assert!(sample.is_finite(), "non-finite output in block {block}");
                peak = peak.max(sample.abs());
            }
        }
        assert!(
            peak > 1e-3,
            "Manifold.clap default graph should produce audible NoteOn output, peak={peak}"
        );
        println!("Manifold.clap self-host measured peak={peak}");
        assert!(
            plan.parameter_target(2, first_parameter.id).is_some(),
            "host parameter readback missing"
        );
        // Verify generic manifold-node-v1 resource port (OPAQUE_STATE) & meter(0)
        // on the real self-hosted Manifold.clap instance!
        assert!(plan.node_meter(2, 0).is_some());
        assert!(plan.apply_node_command(2, manifold_host_clap::CMD_SNAPSHOT_STATE, &[]));
        let (meta_len, data_len) = plan
            .export_node_resource(
                2,
                0,
                manifold_node::resource::OPAQUE_STATE,
                0,
                &mut [],
                &mut [],
            )
            .expect("probe OPAQUE_STATE size on Manifold.clap");
        assert_eq!(meta_len, 2);
        assert!(data_len > 0);
        let mut meta = vec![0.0f32; meta_len];
        let mut data = vec![0.0f32; data_len];
        let (mw, dw) = plan
            .export_node_resource(
                2,
                0,
                manifold_node::resource::OPAQUE_STATE,
                0,
                &mut meta,
                &mut data,
            )
            .expect("export OPAQUE_STATE from Manifold.clap");
        assert_eq!((mw, dw), (2, data_len));
        assert!(
            plan.load_node_resource(2, 0, manifold_node::resource::OPAQUE_STATE, &meta, &data,)
        );

        // Verify zero-alloc live hot-swap via transfer_live_state_from.
        let mut plan_b = compile_plan(&registry, &spec);
        let transferred = plan_b.transfer_live_state_from(&mut plan);
        assert!(
            transferred >= 1,
            "expected HostedPluginNode to transfer live state"
        );
        let _ = plan_b.latency_samples();
        drop(backend);
        drop(plan);
        drop(plan_b);
        drop(library);
    }
}

/// Multi-bus mock backend (2 stereo inputs, 2 stereo outputs) verifying typed multi-bus
/// routing, TempoMap TransportSpan forwarding, OPAQUE_STATE resource port, meter(0), and
/// live state transfer without any bespoke core backdoors.
struct DualBusMockBackend {
    info: HostedPluginInfo,
    params: Vec<manifold_host_clap::HostedParamInfo>,
    gain_bus0: f64,
    gain_bus1: f64,
    last_bpm: f64,
    active: bool,
    processing: bool,
}

impl DualBusMockBackend {
    fn new() -> Self {
        Self {
            info: HostedPluginInfo {
                id: "test.dual-bus".into(),
                name: "Dual Bus Mock".into(),
                vendor: "Manifold Test".into(),
                version: "1.0.0".into(),
                audio_inputs: 2,
                audio_outputs: 2,
                supports_midi_in: false,
                supports_midi_out: false,
            },
            params: vec![
                manifold_host_clap::HostedParamInfo {
                    id: 1,
                    name: "gain0".into(),
                    module: String::new(),
                    min: 0.0,
                    max: 2.0,
                    default: 1.0,
                    stepped: false,
                    automatable: true,
                    readonly: false,
                },
                manifold_host_clap::HostedParamInfo {
                    id: 2,
                    name: "gain1".into(),
                    module: String::new(),
                    min: 0.0,
                    max: 2.0,
                    default: 0.5,
                    stepped: false,
                    automatable: true,
                    readonly: false,
                },
            ],
            gain_bus0: 1.0,
            gain_bus1: 0.5,
            last_bpm: 0.0,
            active: false,
            processing: false,
        }
    }
}

impl HostedPluginBackend for DualBusMockBackend {
    fn info(&self) -> &HostedPluginInfo {
        &self.info
    }
    fn parameters(&self) -> &[manifold_host_clap::HostedParamInfo] {
        &self.params
    }
    fn activate(
        &mut self,
        _sr: f64,
        _min: u32,
        _max: u32,
    ) -> Result<(), manifold_host_clap::HostedPluginError> {
        self.active = true;
        Ok(())
    }
    fn deactivate(&mut self) {
        self.processing = false;
        self.active = false;
    }
    fn start_processing(&mut self) -> Result<(), manifold_host_clap::HostedPluginError> {
        self.processing = true;
        Ok(())
    }
    fn stop_processing(&mut self) {
        self.processing = false;
    }
    fn process(
        &mut self,
        inputs: &[&[f32]],
        outputs: &mut [&mut [f32]],
        _midi_in: &[(usize, EventKind)],
        param_changes: &[(u32, f64)],
        _midi_out: &mut Vec<(usize, EventKind)>,
        transport: TransportState,
        frames: usize,
    ) {
        for &(id, value) in param_changes {
            if id == 1 {
                self.gain_bus0 = value;
            } else if id == 2 {
                self.gain_bus1 = value;
            }
        }
        if transport.valid {
            self.last_bpm = transport.tempo_bpm;
        }
        assert!(inputs.len() >= 4 && outputs.len() >= 4);
        let g0 = self.gain_bus0 as f32;
        let g1 = self.gain_bus1 as f32;
        for i in 0..frames {
            // Bus 0 output = bus 0 input * g0
            outputs[0][i] = inputs[0][i] * g0;
            outputs[1][i] = inputs[1][i] * g0;
            // Bus 1 output = bus 1 input * g1
            outputs[2][i] = inputs[2][i] * g1;
            outputs[3][i] = inputs[3][i] * g1;
        }
    }
    fn set_parameter_immediate(&mut self, id: u32, value: f64) -> bool {
        match id {
            1 => self.gain_bus0 = value,
            2 => self.gain_bus1 = value,
            _ => return false,
        }
        true
    }
    fn get_parameter(&self, id: u32) -> Option<f64> {
        match id {
            1 => Some(self.gain_bus0),
            2 => Some(self.gain_bus1),
            _ => None,
        }
    }
    fn latency_samples(&self) -> u32 {
        0
    }
    fn tail_samples(&self) -> Option<u32> {
        Some(0)
    }
    fn save_state(&mut self) -> Result<Vec<u8>, manifold_host_clap::HostedPluginError> {
        let mut bytes = Vec::with_capacity(24);
        bytes.extend_from_slice(&self.gain_bus0.to_le_bytes());
        bytes.extend_from_slice(&self.gain_bus1.to_le_bytes());
        bytes.extend_from_slice(&self.last_bpm.to_le_bytes());
        Ok(bytes)
    }
    fn load_state(&mut self, bytes: &[u8]) -> Result<(), manifold_host_clap::HostedPluginError> {
        if bytes.len() != 24 {
            return Err(manifold_host_clap::HostedPluginError::StateLoadFailed);
        }
        self.gain_bus0 = f64::from_le_bytes(bytes[0..8].try_into().unwrap());
        self.gain_bus1 = f64::from_le_bytes(bytes[8..16].try_into().unwrap());
        self.last_bpm = f64::from_le_bytes(bytes[16..24].try_into().unwrap());
        Ok(())
    }
    fn is_processing(&self) -> bool {
        self.processing
    }
    fn take_main_thread_requests(&self) -> manifold_host_clap::HostedMainThreadRequests {
        Default::default()
    }
    fn flush_main_thread_callbacks(&mut self) {}
    fn reset(&mut self) {}
}

#[test]
fn hosted_plugin_multibus_ports_opaque_state_meter_and_live_swap() {
    let prototype = DualBusMockBackend::new();
    let factory = HostedPluginFactory::new(
        prototype.info().clone(),
        prototype.parameters().to_vec(),
        || Ok(DualBusMockBackend::new()),
    )
    .unwrap();
    let spec = Arc::new(factory.spec().clone());
    assert_eq!(spec.inputs.len(), 2);
    assert_eq!(spec.inputs[0].name, "audio");
    assert_eq!(spec.inputs[1].name, "audio_1");
    assert_eq!(spec.outputs.len(), 2);
    assert_eq!(spec.outputs[0].name, "out");
    assert_eq!(spec.outputs[1].name, "out_1");

    let mut registry = NodeRegistry::new();
    registry.register(factory).unwrap();

    // Wire InputRaw -> bus 0, InputSidechain -> bus 1; sum bus 0 + bus 1 into Output.
    let graph = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::InputSidechain,
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Custom {
                    spec: spec.clone(),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 4,
                kind: NodeKind::Sum2 {
                    gain_a: 1.0,
                    gain_b: 1.0,
                },
            },
            NodeSpec {
                id: 5,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 1,
                output_port: 0,
                to: 3,
                input_port: 0,
            },
            Connection {
                from: 2,
                output_port: 0,
                to: 3,
                input_port: 1,
            },
            Connection {
                from: 3,
                output_port: 0,
                to: 4,
                input_port: 0,
            },
            Connection {
                from: 3,
                output_port: 1,
                to: 4,
                input_port: 1,
            },
            Connection {
                from: 4,
                output_port: 0,
                to: 5,
                input_port: 0,
            },
        ],
    };

    let mut plan = graph
        .compile_with_registry(48_000.0, 64, false, None, &registry)
        .unwrap();
    let map = manifold_node::TempoMap::new(
        vec![manifold_node::TempoPoint {
            ppq: 0.0,
            bpm: 137.5,
            curve: manifold_node::TempoCurve::Step,
        }],
        Vec::new(),
    )
    .unwrap();
    plan.set_tempo_map(Some(map));
    plan.set_transport(TransportState {
        playing: true,
        tempo_bpm: 120.0,
        ppq_position: 0.0,
        bar_start_ppq: 0.0,
        time_sig_num: 4,
        time_sig_den: 4,
        valid: true,
    });
    assert!(plan.set_parameter(3, 1, 0.25));
    assert!(plan.set_parameter(3, 2, 0.75));

    let main_in = [0.4f32; 64];
    let sc_in = [0.2f32; 64];
    let mut out_l = [0.0f32; 64];
    let mut out_r = [0.0f32; 64];
    plan.process_with_sidechain(
        [&main_in, &main_in],
        [&sc_in, &sc_in],
        [&mut out_l, &mut out_r],
    );

    // Bus 0: 0.4 * 0.25 = 0.10; Bus 1: 0.2 * 0.75 = 0.15; Sum = 0.25!
    assert!((out_l[0] - 0.25).abs() < 1e-6, "got {}", out_l[0]);
    assert!((out_r[0] - 0.25).abs() < 1e-6, "got {}", out_r[0]);
    // Meter(0) reports bus 0 output peak (0.10).
    let meter0 = plan.node_meter(3, 0).expect("meter(0)");
    assert!((meter0 - 0.10).abs() < 1e-5, "got meter0={meter0}");

    // Export OPAQUE_STATE through generic manifold-node-v1 resource port!
    assert!(plan.apply_node_command(3, manifold_host_clap::CMD_SNAPSHOT_STATE, &[]));
    let (ml, dl) = plan
        .export_node_resource(
            3,
            0,
            manifold_node::resource::OPAQUE_STATE,
            0,
            &mut [],
            &mut [],
        )
        .unwrap();
    assert_eq!((ml, dl), (2, 12)); // 24 bytes = 12 floats
    let mut meta = [0.0f32; 2];
    let mut data = [0.0f32; 12];
    let (mw, dw) = plan
        .export_node_resource(
            3,
            0,
            manifold_node::resource::OPAQUE_STATE,
            0,
            &mut meta,
            &mut data,
        )
        .unwrap();
    assert_eq!((mw, dw), (2, 12));
    let mut decoded = Vec::new();
    assert!(manifold_node::resource::decode_opaque_bytes(
        &meta,
        &data,
        &mut decoded
    ));
    let bpm_seen = f64::from_le_bytes(decoded[16..24].try_into().unwrap());
    assert!(
        (bpm_seen - 137.5).abs() < 1e-9,
        "TempoMap BPM should reach hosted plugin via TransportSpan, got {bpm_seen}"
    );

    // Load exported OPAQUE_STATE into a fresh plan via generic load_node_resource.
    let mut fresh = graph
        .compile_with_registry(48_000.0, 64, false, None, &registry)
        .unwrap();
    assert!(fresh.load_node_resource(3, 0, manifold_node::resource::OPAQUE_STATE, &meta, &data,));
    fresh.process_with_sidechain(
        [&main_in, &main_in],
        [&sc_in, &sc_in],
        [&mut out_l, &mut out_r],
    );
    assert!((out_l[0] - 0.25).abs() < 1e-6);

    // Live hot-swap transfers the active plugin instance O(1) without losing params!
    let mut swapped = graph
        .compile_with_registry(48_000.0, 64, false, None, &registry)
        .unwrap();
    assert_eq!(swapped.transfer_live_state_from(&mut fresh), 1);
    swapped.process_with_sidechain(
        [&main_in, &main_in],
        [&sc_in, &sc_in],
        [&mut out_l, &mut out_r],
    );
    assert!((out_l[0] - 0.25).abs() < 1e-6);
}
