use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_NOTE_OFF, CLAP_EVENT_NOTE_ON, CLAP_EVENT_PARAM_VALUE,
    clap_event_header, clap_event_note, clap_event_param_value, clap_input_events,
    clap_output_events,
};
use clap_sys::ext::audio_ports::{
    CLAP_AUDIO_PORT_IS_MAIN, CLAP_EXT_AUDIO_PORTS, CLAP_PORT_STEREO, clap_audio_port_info,
    clap_plugin_audio_ports,
};
use clap_sys::ext::note_ports::{
    CLAP_EXT_NOTE_PORTS, CLAP_NOTE_DIALECT_CLAP, CLAP_NOTE_DIALECT_MIDI, clap_note_port_info,
    clap_plugin_note_ports,
};
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, CLAP_PARAM_IS_AUTOMATABLE, clap_param_info, clap_plugin_params,
};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::host::clap_host;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::process::{
    CLAP_PROCESS_CONTINUE, CLAP_PROCESS_ERROR, clap_process, clap_process_status,
};
use clap_sys::version::CLAP_VERSION;
use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
use manifold_host_clap::{ClapHostBackend, HostedPluginFactory};
use manifold_node::SignalKind;
use manifold_node::custom_node::{CustomNodeConfig, CustomNodeFactory, NodeRegistry};
use manifold_node::{EventKind, TimedEvent};

// Keep process totals for diagnostics. libtest and unrelated threads can
// allocate while this test runs. This fixture uses the serial ExecutionPlan
// path, so all host work runs on the calling thread. Also measure each mock
// process callback on the thread that actually enters it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    allocations: usize,
    deallocations: usize,
}

impl Counts {
    const ZERO: Self = Self {
        allocations: 0,
        deallocations: 0,
    };

    fn since(self, start: Self) -> Self {
        Self {
            allocations: self.allocations.wrapping_sub(start.allocations),
            deallocations: self.deallocations.wrapping_sub(start.deallocations),
        }
    }
}

thread_local! {
    // No dynamic initialization or destructor in the allocator.
    static CALLER: Cell<Counts> = const { Cell::new(Counts::ZERO) };
}

#[derive(Default)]
struct Totals {
    allocations: AtomicUsize,
    deallocations: AtomicUsize,
}

impl Totals {
    const fn new() -> Self {
        Self {
            allocations: AtomicUsize::new(0),
            deallocations: AtomicUsize::new(0),
        }
    }

    fn read(&self) -> Counts {
        Counts {
            allocations: self.allocations.load(Ordering::Relaxed),
            deallocations: self.deallocations.load(Ordering::Relaxed),
        }
    }

    fn add(&self, counts: Counts) {
        if counts.allocations != 0 {
            self.allocations
                .fetch_add(counts.allocations, Ordering::Relaxed);
        }
        if counts.deallocations != 0 {
            self.deallocations
                .fetch_add(counts.deallocations, Ordering::Relaxed);
        }
    }

    fn measure<T>(&self, callback: impl FnOnce() -> T) -> T {
        let before = CALLER.get();
        let result = callback();
        self.add(CALLER.get().since(before));
        result
    }
}

static PROCESS: Totals = Totals::new();
static CALLBACK: Totals = Totals::new();
static CALLS: AtomicUsize = AtomicUsize::new(0);

struct CountingAllocator;

fn record(allocations: usize, deallocations: usize) {
    PROCESS.add(Counts {
        allocations,
        deallocations,
    });
    let _ = CALLER.try_with(|local| {
        let current = local.get();
        local.set(Counts {
            allocations: current.allocations.wrapping_add(allocations),
            deallocations: current.deallocations.wrapping_add(deallocations),
        });
    });
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(1, 0);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        record(0, 1);
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(1, 0);
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record(1, 1);
        unsafe { System.realloc(pointer, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

#[test]
fn scoped_counters_distinguish_callback_and_host_traffic() {
    let callback = Totals::new();
    let layout = Layout::new::<u32>();
    let large = Layout::new::<[u32; 2]>();
    let before = CALLER.get();
    // Call the allocator directly so optimization cannot elide a Box or Vec.
    // SAFETY: all layouts are non-empty, reallocation keeps the alignment
    // and each successful allocation is freed once with its final layout.
    unsafe {
        let host = GLOBAL_ALLOCATOR.alloc(layout);
        assert!(!host.is_null());
        callback.measure(|| {
            let plugin = GLOBAL_ALLOCATOR.alloc_zeroed(layout);
            assert!(!plugin.is_null());
            let resized = GLOBAL_ALLOCATOR.realloc(plugin, layout, large.size());
            assert!(!resized.is_null());
            GLOBAL_ALLOCATOR.dealloc(resized, large);
        });
        GLOBAL_ALLOCATOR.dealloc(host, layout);
    }
    let caller = CALLER.get().since(before);
    assert_eq!(
        callback.read(),
        Counts {
            allocations: 2,
            deallocations: 2
        }
    );
    assert_eq!(
        caller,
        Counts {
            allocations: 3,
            deallocations: 3
        }
    );
}

const ZERO_ALLOC_ID: &CStr = c"test.host-clap.zero-alloc";

#[repr(C)]
struct Features([*const c_char; 2]);
unsafe impl Sync for Features {}

static ZERO_FEATURES: Features = Features([c"audio-effect".as_ptr(), null()]);

static ZERO_DESCRIPTOR: clap_plugin_descriptor = clap_plugin_descriptor {
    clap_version: CLAP_VERSION,
    id: ZERO_ALLOC_ID.as_ptr(),
    name: c"Zero Alloc Gain".as_ptr(),
    vendor: c"Manifold Tests".as_ptr(),
    url: c"https://example.test".as_ptr(),
    manual_url: c"https://example.test".as_ptr(),
    support_url: c"https://example.test".as_ptr(),
    version: c"1.0.0".as_ptr(),
    description: c"Zero allocation stereo gain test plugin".as_ptr(),
    features: ZERO_FEATURES.0.as_ptr(),
};

#[repr(C)]
struct ZeroPlugin {
    plugin: clap_plugin,
    active: bool,
    processing: bool,
    gain: f32,
    resets: u32,
}

fn copy_name(destination: &mut [c_char], text: &str) {
    destination.fill(0);
    let capacity = destination.len().saturating_sub(1);
    for (slot, byte) in destination.iter_mut().take(capacity).zip(text.bytes()) {
        *slot = byte as c_char;
    }
}

unsafe fn instance(plugin: *const clap_plugin) -> Option<&'static mut ZeroPlugin> {
    if plugin.is_null() {
        return None;
    }
    let pointer = unsafe { (*plugin).plugin_data } as *mut ZeroPlugin;
    if pointer.is_null() {
        None
    } else {
        Some(unsafe { &mut *pointer })
    }
}

unsafe extern "C" fn zero_count(_factory: *const clap_plugin_factory) -> u32 {
    1
}

unsafe extern "C" fn zero_descriptor(
    _factory: *const clap_plugin_factory,
    index: u32,
) -> *const clap_plugin_descriptor {
    if index == 0 { &ZERO_DESCRIPTOR } else { null() }
}

unsafe extern "C" fn zero_create(
    _factory: *const clap_plugin_factory,
    host: *const clap_host,
    id: *const c_char,
) -> *const clap_plugin {
    if host.is_null() || id.is_null() {
        return null();
    }
    if unsafe { CStr::from_ptr(id) } != ZERO_ALLOC_ID {
        return null();
    }
    let instance = Box::new(ZeroPlugin {
        plugin: clap_plugin {
            desc: &ZERO_DESCRIPTOR,
            plugin_data: null_mut(),
            init: Some(zero_init),
            destroy: Some(zero_destroy),
            activate: Some(zero_activate),
            deactivate: Some(zero_deactivate),
            start_processing: Some(zero_start),
            stop_processing: Some(zero_stop),
            reset: Some(zero_reset),
            process: Some(zero_process),
            get_extension: Some(zero_get_extension),
            on_main_thread: None,
        },
        active: false,
        processing: false,
        gain: 1.0,
        resets: 0,
    });
    let raw = Box::into_raw(instance);
    unsafe {
        (*raw).plugin.plugin_data = raw as *mut c_void;
        &(*raw).plugin as *const clap_plugin
    }
}

static ZERO_FACTORY: clap_plugin_factory = clap_plugin_factory {
    get_plugin_count: Some(zero_count),
    get_plugin_descriptor: Some(zero_descriptor),
    create_plugin: Some(zero_create),
};

unsafe extern "C" fn zero_init(plugin: *const clap_plugin) -> bool {
    unsafe { instance(plugin) }.is_some()
}

unsafe extern "C" fn zero_destroy(plugin: *const clap_plugin) {
    if plugin.is_null() {
        return;
    }
    let pointer = unsafe { (*plugin).plugin_data } as *mut ZeroPlugin;
    if !pointer.is_null() {
        unsafe {
            drop(Box::from_raw(pointer));
        }
    }
}

unsafe extern "C" fn zero_activate(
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
    instance.active = true;
    true
}

unsafe extern "C" fn zero_deactivate(plugin: *const clap_plugin) {
    if let Some(instance) = unsafe { instance(plugin) } {
        instance.active = false;
        instance.processing = false;
    }
}

unsafe extern "C" fn zero_start(plugin: *const clap_plugin) -> bool {
    let Some(instance) = (unsafe { instance(plugin) }) else {
        return false;
    };
    if !instance.active {
        return false;
    }
    instance.processing = true;
    true
}

unsafe extern "C" fn zero_stop(plugin: *const clap_plugin) {
    if let Some(instance) = unsafe { instance(plugin) } {
        instance.processing = false;
    }
}

unsafe extern "C" fn zero_reset(plugin: *const clap_plugin) {
    if let Some(instance) = unsafe { instance(plugin) } {
        instance.resets = instance.resets.wrapping_add(1);
    }
}

unsafe fn zero_emit_note(
    out_events: *const clap_output_events,
    type_: u16,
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
        channel: 0,
        key,
        velocity,
    };
    unsafe { try_push(out_events, &event.header as *const clap_event_header) };
}

unsafe extern "C" fn zero_process(
    plugin: *const clap_plugin,
    block: *const clap_process,
) -> clap_process_status {
    CALLS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: forward the original CLAP callback pointers synchronously.
    CALLBACK.measure(|| unsafe { zero_process_inner(plugin, block) })
}

unsafe fn zero_process_inner(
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
                    if event.param_id == 0 && event.value.is_finite() {
                        instance.gain = (event.value as f32).clamp(0.0, 2.0);
                    }
                }
                CLAP_EVENT_NOTE_ON => {
                    if (header.size as usize) < std::mem::size_of::<clap_event_note>() {
                        return CLAP_PROCESS_ERROR;
                    }
                    let event =
                        unsafe { &*(header as *const clap_event_header as *const clap_event_note) };
                    if event.key == 60 {
                        unsafe {
                            zero_emit_note(block.out_events, CLAP_EVENT_NOTE_ON, 72, 0.5);
                        }
                    }
                }
                CLAP_EVENT_NOTE_OFF => {
                    if (header.size as usize) < std::mem::size_of::<clap_event_note>() {
                        return CLAP_PROCESS_ERROR;
                    }
                    let event =
                        unsafe { &*(header as *const clap_event_header as *const clap_event_note) };
                    if event.key == 60 {
                        unsafe {
                            zero_emit_note(block.out_events, CLAP_EVENT_NOTE_OFF, 72, 0.0);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if block.audio_outputs.is_null() || block.audio_outputs_count == 0 {
        return CLAP_PROCESS_ERROR;
    }
    let output = unsafe { &*block.audio_outputs };
    if output.channel_count < 2 || output.data32.is_null() {
        return CLAP_PROCESS_ERROR;
    }
    let out_left = unsafe { *output.data32.add(0) };
    let out_right = unsafe { *output.data32.add(1) };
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
    let gain = instance.gain;
    for frame in 0..frames {
        let left = if in_left.is_null() {
            0.0
        } else {
            unsafe { *in_left.add(frame) }
        };
        let right = if in_right.is_null() {
            0.0
        } else {
            unsafe { *in_right.add(frame) }
        };
        unsafe {
            *out_left.add(frame) = left * gain;
            *out_right.add(frame) = right * gain;
        }
    }
    CLAP_PROCESS_CONTINUE
}

unsafe extern "C" fn zero_audio_count(_plugin: *const clap_plugin, _input: bool) -> u32 {
    1
}

unsafe extern "C" fn zero_audio_get(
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
    unsafe { *out = info };
    true
}

static ZERO_AUDIO_PORTS: clap_plugin_audio_ports = clap_plugin_audio_ports {
    count: Some(zero_audio_count),
    get: Some(zero_audio_get),
};

unsafe extern "C" fn zero_param_count(_plugin: *const clap_plugin) -> u32 {
    1
}

unsafe extern "C" fn zero_param_info(
    _plugin: *const clap_plugin,
    index: u32,
    out: *mut clap_param_info,
) -> bool {
    if index != 0 || out.is_null() {
        return false;
    }
    let mut info: clap_param_info = unsafe { std::mem::MaybeUninit::zeroed().assume_init() };
    info.id = 0;
    info.flags = CLAP_PARAM_IS_AUTOMATABLE;
    info.min_value = 0.0;
    info.max_value = 2.0;
    info.default_value = 1.0;
    copy_name(&mut info.name, "Gain");
    copy_name(&mut info.module, "Main");
    unsafe { *out = info };
    true
}

unsafe extern "C" fn zero_param_value(plugin: *const clap_plugin, id: u32, out: *mut f64) -> bool {
    let Some(instance) = (unsafe { instance(plugin) }) else {
        return false;
    };
    if out.is_null() || id != 0 {
        return false;
    }
    unsafe { *out = f64::from(instance.gain) };
    true
}

unsafe fn zero_apply_param_inputs(instance: &mut ZeroPlugin, list: *const clap_input_events) {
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
        if event.param_id == 0 && event.value.is_finite() {
            instance.gain = (event.value as f32).clamp(0.0, 2.0);
        }
    }
}

unsafe extern "C" fn zero_param_flush(
    plugin: *const clap_plugin,
    input: *const clap_input_events,
    _output: *const clap_output_events,
) {
    if let Some(instance) = unsafe { instance(plugin) } {
        unsafe { zero_apply_param_inputs(instance, input) };
    }
}

static ZERO_PARAMS: clap_plugin_params = clap_plugin_params {
    count: Some(zero_param_count),
    get_info: Some(zero_param_info),
    get_value: Some(zero_param_value),
    value_to_text: None,
    text_to_value: None,
    flush: Some(zero_param_flush),
};

unsafe extern "C" fn zero_note_count(_plugin: *const clap_plugin, _input: bool) -> u32 {
    1
}

unsafe extern "C" fn zero_note_get(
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

static ZERO_NOTE_PORTS: clap_plugin_note_ports = clap_plugin_note_ports {
    count: Some(zero_note_count),
    get: Some(zero_note_get),
};

unsafe extern "C" fn zero_get_extension(
    _plugin: *const clap_plugin,
    id: *const c_char,
) -> *const c_void {
    if id.is_null() {
        return null();
    }
    let id = unsafe { CStr::from_ptr(id) };
    if id == CLAP_EXT_AUDIO_PORTS {
        &ZERO_AUDIO_PORTS as *const _ as *const c_void
    } else if id == CLAP_EXT_PARAMS {
        &ZERO_PARAMS as *const _ as *const c_void
    } else if id == CLAP_EXT_NOTE_PORTS {
        &ZERO_NOTE_PORTS as *const _ as *const c_void
    } else {
        null()
    }
}

unsafe extern "C" fn zero_entry_init(_path: *const c_char) -> bool {
    true
}

unsafe extern "C" fn zero_entry_deinit() {}

unsafe extern "C" fn zero_entry_factory(id: *const c_char) -> *const c_void {
    if id.is_null() {
        return null();
    }
    if unsafe { CStr::from_ptr(id) } == CLAP_PLUGIN_FACTORY_ID {
        &ZERO_FACTORY as *const _ as *const c_void
    } else {
        null()
    }
}

static ZERO_ENTRY: clap_plugin_entry = clap_plugin_entry {
    clap_version: CLAP_VERSION,
    init: Some(zero_entry_init),
    deinit: Some(zero_entry_deinit),
    get_factory: Some(zero_entry_factory),
};

#[test]
fn hosted_plugin_node_process_inside_execution_plan_is_zero_alloc() {
    let template =
        ClapHostBackend::from_static_entry(&ZERO_ENTRY, Some("test.host-clap.zero-alloc"))
            .expect("host zero alloc plugin");
    let info = template.info().clone();
    let parameters = template.parameters().to_vec();
    drop(template);

    let factory = HostedPluginFactory::new(info, parameters, || {
        ClapHostBackend::from_static_entry(&ZERO_ENTRY, Some("test.host-clap.zero-alloc"))
    })
    .expect("zero alloc factory");
    let spec = factory.spec().clone();
    let mut registry = NodeRegistry::new();
    registry.register(factory).unwrap();
    let midi_in_port = spec
        .inputs
        .iter()
        .position(|port| port.signal == SignalKind::Midi)
        .expect("zero alloc spec exposes MIDI input port");
    let midi_out_port = spec
        .outputs
        .iter()
        .position(|port| port.signal == SignalKind::Midi)
        .expect("zero alloc spec exposes MIDI output port");
    assert_eq!(
        spec.inputs
            .iter()
            .filter(|port| port.signal == SignalKind::Audio)
            .count(),
        1
    );
    let graph = GraphDescription {
        nodes: vec![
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
            NodeSpec {
                id: 4,
                kind: NodeKind::MidiInput,
            },
            NodeSpec {
                id: 5,
                kind: NodeKind::MidiOutput,
            },
        ],
        connections: vec![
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
            Connection {
                from: 4,
                output_port: 0,
                to: 2,
                input_port: midi_in_port,
            },
            Connection {
                from: 2,
                output_port: midi_out_port,
                to: 5,
                input_port: 0,
            },
        ],
    };
    let mut plan = graph
        .compile_with_registry(48_000.0, 128, false, None, &registry)
        .expect("compile zero alloc plan");
    assert_eq!(plan.parameter_target(2, 0), Some(1.0));

    let input_left = [0.25f32; 128];
    let input_right = [-0.25f32; 128];
    let mut output_left = [0.0f32; 128];
    let mut output_right = [0.0f32; 128];
    let note_on = [TimedEvent {
        offset: 0,
        node: 2,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        },
    }];
    let note_off = [TimedEvent {
        offset: 0,
        node: 2,
        kind: EventKind::NoteOff {
            channel: 0,
            note: 60,
        },
    }];

    let process_before = PROCESS.read();
    let callbacks_before = CALLBACK.read();
    let calls_before = CALLS.load(Ordering::Relaxed);
    let caller_before = CALLER.get();
    let mut params_ok = true;
    let mut midi_seen = 0u32;
    for iteration in 0..200usize {
        let value = if iteration & 1 == 0 { 0.75 } else { 0.5 };
        params_ok &= plan.set_parameter(2, 0, value);
        match iteration % 4 {
            0 => {
                plan.process_with_events(
                    [&input_left, &input_right],
                    [&mut output_left, &mut output_right],
                    &note_on,
                )
                .expect("note-on block");
            }
            1 => {
                plan.process_with_events(
                    [&input_left, &input_right],
                    [&mut output_left, &mut output_right],
                    &note_off,
                )
                .expect("note-off block");
            }
            _ => {
                plan.process(
                    [&input_left, &input_right],
                    [&mut output_left, &mut output_right],
                );
            }
        }
        if !plan.midi_output_events().is_empty() {
            midi_seen += 1;
        }
        if iteration % 8 == 7 {
            plan.reset_processing();
        }
    }
    let caller = CALLER.get().since(caller_before);
    let calls = CALLS.load(Ordering::Relaxed) - calls_before;
    let callback = CALLBACK.read().since(callbacks_before);
    let process = PROCESS.read().since(process_before);

    eprintln!(
        "alloc/free process={}/{} caller={}/{} callback={}/{} calls={}",
        process.allocations,
        process.deallocations,
        caller.allocations,
        caller.deallocations,
        callback.allocations,
        callback.deallocations,
        calls,
    );
    assert!(params_ok, "set_parameter must succeed");
    assert!(
        midi_seen > 0,
        "MIDI input/output translation must be exercised"
    );
    assert!(calls >= 200, "each block must invoke the CLAP callback");
    assert_eq!(
        callback,
        Counts::ZERO,
        "CLAP process must not allocate or free"
    );
    assert_eq!(
        caller,
        Counts::ZERO,
        "the full render loop must not allocate or free"
    );
    assert!(output_left.iter().all(|sample| sample.is_finite()));
    assert!(output_right.iter().all(|sample| sample.is_finite()));
    assert!((output_left[0] - 0.125).abs() < 1e-6);
    assert!((output_right[0] + 0.125).abs() < 1e-6);
}
