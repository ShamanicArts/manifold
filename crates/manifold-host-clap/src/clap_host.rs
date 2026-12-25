//! MIT-clean CLAP host backend over `clap-sys` with an RT-safe `process` path.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_MIDI, CLAP_EVENT_NOTE_EXPRESSION, CLAP_EVENT_NOTE_OFF,
    CLAP_EVENT_NOTE_ON, CLAP_EVENT_PARAM_VALUE, CLAP_EVENT_TRANSPORT,
    CLAP_TRANSPORT_HAS_BEATS_TIMELINE, CLAP_TRANSPORT_HAS_SECONDS_TIMELINE,
    CLAP_TRANSPORT_HAS_TEMPO, CLAP_TRANSPORT_HAS_TIME_SIGNATURE, CLAP_TRANSPORT_IS_PLAYING,
    clap_event_header, clap_event_midi, clap_event_note, clap_event_note_expression,
    clap_event_param_value, clap_event_transport, clap_input_events, clap_output_events,
};
use clap_sys::ext::audio_ports::{
    CLAP_EXT_AUDIO_PORTS, clap_audio_port_info, clap_host_audio_ports, clap_plugin_audio_ports,
};
use clap_sys::ext::latency::{CLAP_EXT_LATENCY, clap_host_latency, clap_plugin_latency};
use clap_sys::ext::log::{CLAP_EXT_LOG, clap_host_log, clap_log_severity};
use clap_sys::ext::note_ports::{
    CLAP_EXT_NOTE_PORTS, CLAP_NOTE_DIALECT_CLAP, CLAP_NOTE_DIALECT_MIDI, clap_host_note_ports,
    clap_plugin_note_ports,
};
use clap_sys::ext::params::{
    CLAP_EXT_PARAMS, CLAP_PARAM_IS_AUTOMATABLE, CLAP_PARAM_IS_READONLY, CLAP_PARAM_IS_STEPPED,
    clap_host_params, clap_param_info, clap_plugin_params,
};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_host_state, clap_plugin_state};
use clap_sys::ext::tail::{CLAP_EXT_TAIL, clap_host_tail, clap_plugin_tail};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::fixedpoint::{CLAP_BEATTIME_FACTOR, CLAP_SECTIME_FACTOR};
use clap_sys::host::clap_host;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::process::{CLAP_PROCESS_ERROR, clap_process, clap_process_status};
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::string_sizes::CLAP_NAME_SIZE;
use clap_sys::version::{CLAP_VERSION, clap_version_is_compatible};
use manifold_node::{EventKind, TransportState};

use crate::backend::{
    HostedAudioConfig, HostedMainThreadRequests, HostedParamInfo, HostedPluginBackend,
    HostedPluginError, HostedPluginInfo,
};

const MAX_STATE_BYTES: usize = 64 * 1024 * 1024;
const MAX_AUDIO_PORTS: usize = 16;
const MAX_PORT_CHANNELS: usize = 2;
const MAX_IN_EVENTS: usize = 512;

#[repr(C)]
#[derive(Clone, Copy)]
union ClapInEvent {
    param: clap_event_param_value,
    note: clap_event_note,
    note_expression: clap_event_note_expression,
    midi: clap_event_midi,
}

impl ClapInEvent {
    fn header_ptr(&self) -> *const clap_event_header {
        self as *const Self as *const clap_event_header
    }
}

#[repr(C)]
struct ClapInputEventsCtx {
    events: *const ClapInEvent,
    len: u32,
}

#[repr(C)]
struct ClapOutputEventsCtx {
    midi_out: *mut Vec<(usize, EventKind)>,
    frames: usize,
}

unsafe extern "C" fn input_size(list: *const clap_input_events) -> u32 {
    if list.is_null() {
        return 0;
    }
    let ctx = unsafe { (*list).ctx as *const ClapInputEventsCtx };
    if ctx.is_null() {
        0
    } else {
        unsafe { (*ctx).len }
    }
}

unsafe extern "C" fn input_get(
    list: *const clap_input_events,
    index: u32,
) -> *const clap_event_header {
    if list.is_null() {
        return null();
    }
    let ctx = unsafe { (*list).ctx as *const ClapInputEventsCtx };
    if ctx.is_null() || index >= unsafe { (*ctx).len } {
        return null();
    }
    let event = unsafe { &*(*ctx).events.add(index as usize) };
    event.header_ptr()
}

fn translate_midi_bytes(data: [u8; 3]) -> Option<EventKind> {
    let status = data[0];
    let kind = status & 0xF0;
    let channel = status & 0x0F;
    let data1 = data[1] & 0x7F;
    let data2 = data[2] & 0x7F;
    match kind {
        0x80 => Some(EventKind::NoteOff {
            channel,
            note: data1,
        }),
        0x90 if data2 == 0 => Some(EventKind::NoteOff {
            channel,
            note: data1,
        }),
        0x90 => Some(EventKind::NoteOn {
            channel,
            note: data1,
            velocity: data2.min(127),
        }),
        0xA0 => Some(EventKind::PolyPressure {
            channel,
            note: data1,
            pressure: data2,
        }),
        0xB0 => Some(EventKind::ControlChange {
            channel,
            controller: data1,
            value: data2,
        }),
        0xD0 => Some(EventKind::ChannelPressure {
            channel,
            pressure: data1,
        }),
        0xE0 => Some(EventKind::PitchBend {
            channel,
            value: u16::from(data1) | (u16::from(data2) << 7),
        }),
        _ => None,
    }
}

unsafe extern "C" fn output_try_push(
    list: *const clap_output_events,
    event: *const clap_event_header,
) -> bool {
    if list.is_null() || event.is_null() {
        return false;
    }
    let ctx = unsafe { (*list).ctx as *mut ClapOutputEventsCtx };
    if ctx.is_null() || unsafe { (*ctx).midi_out.is_null() } {
        return false;
    }
    let header = unsafe { &*event };
    if header.space_id != CLAP_CORE_EVENT_SPACE_ID {
        return true;
    }
    let frames = unsafe { (*ctx).frames };
    let offset = if frames == 0 {
        0
    } else {
        (header.time as usize).min(frames - 1)
    };
    let translated = match header.type_ {
        CLAP_EVENT_NOTE_ON => {
            if (header.size as usize) < std::mem::size_of::<clap_event_note>() {
                return false;
            }
            let note = unsafe { &*(event as *const clap_event_note) };
            let channel = note.channel.clamp(0, 15) as u8;
            let key = note.key.clamp(0, 127) as u8;
            let velocity = (note.velocity.clamp(0.0, 1.0) * 127.0).round().min(127.0) as u8;
            Some(EventKind::NoteOn {
                channel: channel & 0x0F,
                note: key & 0x7F,
                velocity,
            })
        }
        CLAP_EVENT_NOTE_OFF => {
            if (header.size as usize) < std::mem::size_of::<clap_event_note>() {
                return false;
            }
            let note = unsafe { &*(event as *const clap_event_note) };
            let channel = note.channel.clamp(0, 15) as u8;
            let key = note.key.clamp(0, 127) as u8;
            Some(EventKind::NoteOff {
                channel: channel & 0x0F,
                note: key & 0x7F,
            })
        }
        CLAP_EVENT_MIDI => {
            if (header.size as usize) < std::mem::size_of::<clap_event_midi>() {
                return false;
            }
            let midi = unsafe { &*(event as *const clap_event_midi) };
            translate_midi_bytes(midi.data)
        }
        _ => None,
    };
    let Some(translated) = translated else {
        return true;
    };
    let out = unsafe { &mut *(*ctx).midi_out };
    if out.len() >= out.capacity() {
        return false;
    }
    out.push((offset, translated));
    true
}

unsafe extern "C" fn ignore_output_push(
    _list: *const clap_output_events,
    _event: *const clap_event_header,
) -> bool {
    true
}

fn event_header(size: u32, time: u32, type_: u16) -> clap_event_header {
    clap_event_header {
        size,
        time,
        space_id: CLAP_CORE_EVENT_SPACE_ID,
        type_,
        flags: 0,
    }
}

fn midi_event(time: u32, data: [u8; 3]) -> ClapInEvent {
    ClapInEvent {
        midi: clap_event_midi {
            header: event_header(
                std::mem::size_of::<clap_event_midi>() as u32,
                time,
                CLAP_EVENT_MIDI,
            ),
            port_index: 0,
            data,
        },
    }
}

fn note_event(time: u32, type_: u16, note: clap_event_note) -> ClapInEvent {
    ClapInEvent {
        note: clap_event_note {
            header: event_header(std::mem::size_of::<clap_event_note>() as u32, time, type_),
            ..note
        },
    }
}

fn make_clap_event(time: u32, event: EventKind) -> Option<ClapInEvent> {
    match event {
        EventKind::NoteOn {
            channel,
            note,
            velocity,
        } => Some(note_event(
            time,
            CLAP_EVENT_NOTE_ON,
            clap_event_note {
                header: clap_event_header {
                    size: 0,
                    time: 0,
                    space_id: 0,
                    type_: 0,
                    flags: 0,
                },
                note_id: -1,
                port_index: 0,
                channel: i16::from(channel & 0x0F),
                key: i16::from(note & 0x7F),
                velocity: f64::from(velocity.min(127)) / 127.0,
            },
        )),
        EventKind::NoteOff { channel, note } => Some(note_event(
            time,
            CLAP_EVENT_NOTE_OFF,
            clap_event_note {
                header: clap_event_header {
                    size: 0,
                    time: 0,
                    space_id: 0,
                    type_: 0,
                    flags: 0,
                },
                note_id: -1,
                port_index: 0,
                channel: i16::from(channel & 0x0F),
                key: i16::from(note & 0x7F),
                velocity: 0.0,
            },
        )),
        EventKind::NoteOnId {
            channel,
            note,
            note_id,
            velocity,
        } if velocity.is_finite() => Some(note_event(
            time,
            CLAP_EVENT_NOTE_ON,
            clap_event_note {
                header: clap_event_header {
                    size: 0,
                    time: 0,
                    space_id: 0,
                    type_: 0,
                    flags: 0,
                },
                note_id,
                port_index: 0,
                channel: i16::from(channel & 0x0F),
                key: i16::from(note & 0x7F),
                velocity: f64::from(velocity.clamp(0.0, 1.0)),
            },
        )),
        EventKind::NoteOffId {
            channel,
            note,
            note_id,
        } => Some(note_event(
            time,
            CLAP_EVENT_NOTE_OFF,
            clap_event_note {
                header: clap_event_header {
                    size: 0,
                    time: 0,
                    space_id: 0,
                    type_: 0,
                    flags: 0,
                },
                note_id,
                port_index: 0,
                channel: i16::from(channel & 0x0F),
                key: i16::from(note & 0x7F),
                velocity: 0.0,
            },
        )),
        EventKind::ControlChange {
            channel,
            controller,
            value,
        } => Some(midi_event(
            time,
            [0xB0 | (channel & 0x0F), controller & 0x7F, value & 0x7F],
        )),
        EventKind::PitchBend { channel, value } => Some(midi_event(
            time,
            [
                0xE0 | (channel & 0x0F),
                (value & 0x7F) as u8,
                ((value >> 7) & 0x7F) as u8,
            ],
        )),
        EventKind::ChannelPressure { channel, pressure } => Some(midi_event(
            time,
            [0xD0 | (channel & 0x0F), pressure & 0x7F, 0],
        )),
        EventKind::PolyPressure {
            channel,
            note,
            pressure,
        } => Some(midi_event(
            time,
            [0xA0 | (channel & 0x0F), note & 0x7F, pressure & 0x7F],
        )),
        EventKind::AllNotesOff => Some(midi_event(time, [0xB0, 123, 0])),
        EventKind::Panic => Some(midi_event(time, [0xB0, 120, 0])),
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
        } if event.is_valid() => Some(ClapInEvent {
            note_expression: clap_event_note_expression {
                header: event_header(
                    std::mem::size_of::<clap_event_note_expression>() as u32,
                    time,
                    CLAP_EVENT_NOTE_EXPRESSION,
                ),
                expression_id: i32::try_from(expression_id).unwrap_or(i32::MAX),
                note_id: match event {
                    EventKind::NoteExpressionId { note_id, .. } => note_id,
                    _ => -1,
                },
                port_index: 0,
                channel: if channel == 255 {
                    -1
                } else {
                    i16::from(channel)
                },
                key: if note == 255 { -1 } else { i16::from(note) },
                value,
            },
        }),
        _ => None,
    }
}

fn beattime(value: f64) -> i64 {
    if !value.is_finite() {
        return 0;
    }
    (value * CLAP_BEATTIME_FACTOR as f64).clamp(i64::MIN as f64, i64::MAX as f64) as i64
}

fn sectime(value: f64) -> i64 {
    if !value.is_finite() {
        return 0;
    }
    (value * CLAP_SECTIME_FACTOR as f64).clamp(i64::MIN as f64, i64::MAX as f64) as i64
}

fn make_transport(transport: TransportState) -> clap_event_transport {
    let tempo_ok = transport.tempo_bpm.is_finite() && transport.tempo_bpm > 0.0;
    let beats_ok = transport.ppq_position.is_finite();
    let tsig_ok = transport.time_sig_num > 0 && transport.time_sig_den > 0;
    let mut flags = 0u32;
    if transport.valid {
        if tempo_ok {
            flags |= CLAP_TRANSPORT_HAS_TEMPO;
        }
        if beats_ok {
            flags |= CLAP_TRANSPORT_HAS_BEATS_TIMELINE;
        }
        if tempo_ok && beats_ok {
            flags |= CLAP_TRANSPORT_HAS_SECONDS_TIMELINE;
        }
        if tsig_ok {
            flags |= CLAP_TRANSPORT_HAS_TIME_SIGNATURE;
        }
        if transport.playing {
            flags |= CLAP_TRANSPORT_IS_PLAYING;
        }
    }
    let ppq = if beats_ok {
        transport.ppq_position
    } else {
        0.0
    };
    let tempo = if tempo_ok { transport.tempo_bpm } else { 120.0 };
    let seconds = if tempo_ok { ppq / tempo * 60.0 } else { 0.0 };
    let bar_start = if transport.bar_start_ppq.is_finite() {
        transport.bar_start_ppq
    } else {
        0.0
    };
    clap_event_transport {
        header: event_header(
            std::mem::size_of::<clap_event_transport>() as u32,
            0,
            CLAP_EVENT_TRANSPORT,
        ),
        flags,
        song_pos_beats: beattime(ppq),
        song_pos_seconds: sectime(seconds),
        tempo,
        tempo_inc: 0.0,
        loop_start_beats: 0,
        loop_end_beats: 0,
        loop_start_seconds: 0,
        loop_end_seconds: 0,
        bar_start: beattime(bar_start),
        bar_number: 0,
        tsig_num: if tsig_ok { transport.time_sig_num } else { 4 },
        tsig_denom: if tsig_ok { transport.time_sig_den } else { 4 },
    }
}

struct ClapHostState {
    host: clap_host,
    request_restart: AtomicU32,
    request_process: AtomicU32,
    request_callback: AtomicU32,
    params_rescan: AtomicU32,
    latency_changed: AtomicU32,
    tail_changed: AtomicU32,
    callback_work: AtomicU32,
    latency_work: AtomicU32,
    tail_work: AtomicU32,
}

impl ClapHostState {
    fn new() -> *mut Self {
        let state = Box::new(Self {
            host: clap_host {
                clap_version: CLAP_VERSION,
                host_data: null_mut(),
                name: c"Manifold Host".as_ptr(),
                vendor: c"Shamanic Arts".as_ptr(),
                url: c"https://github.com/ShamanicArts/manifold".as_ptr(),
                version: c"0.1.0".as_ptr(),
                get_extension: Some(host_get_extension),
                request_restart: Some(host_request_restart),
                request_process: Some(host_request_process),
                request_callback: Some(host_request_callback),
            },
            request_restart: AtomicU32::new(0),
            request_process: AtomicU32::new(0),
            request_callback: AtomicU32::new(0),
            params_rescan: AtomicU32::new(0),
            latency_changed: AtomicU32::new(0),
            tail_changed: AtomicU32::new(0),
            callback_work: AtomicU32::new(0),
            latency_work: AtomicU32::new(0),
            tail_work: AtomicU32::new(0),
        });
        let pointer = Box::into_raw(state);
        unsafe {
            (*pointer).host.host_data = pointer as *mut c_void;
        }
        pointer
    }

    fn take_requests(&self) -> HostedMainThreadRequests {
        HostedMainThreadRequests {
            restart: self.request_restart.swap(0, Ordering::AcqRel) != 0,
            process: self.request_process.swap(0, Ordering::AcqRel) != 0,
            callback: self.request_callback.swap(0, Ordering::AcqRel) != 0,
            params_rescan: self.params_rescan.swap(0, Ordering::AcqRel) != 0,
            latency_changed: self.latency_changed.swap(0, Ordering::AcqRel) != 0,
            tail_changed: self.tail_changed.swap(0, Ordering::AcqRel) != 0,
        }
    }
}

unsafe fn state_from_host<'a>(host: *const clap_host) -> Option<&'a ClapHostState> {
    if host.is_null() {
        return None;
    }
    let data = unsafe { (*host).host_data } as *const ClapHostState;
    if data.is_null() {
        None
    } else {
        Some(unsafe { &*data })
    }
}

static HOST_LOG: clap_host_log = clap_host_log {
    log: Some(host_log),
};
static HOST_PARAMS: clap_host_params = clap_host_params {
    rescan: Some(host_params_rescan),
    clear: Some(host_params_clear),
    request_flush: Some(host_params_request_flush),
};
static HOST_LATENCY: clap_host_latency = clap_host_latency {
    changed: Some(host_latency_changed),
};
static HOST_TAIL: clap_host_tail = clap_host_tail {
    changed: Some(host_tail_changed),
};
static HOST_STATE: clap_host_state = clap_host_state {
    mark_dirty: Some(host_state_mark_dirty),
};
static HOST_AUDIO_PORTS: clap_host_audio_ports = clap_host_audio_ports {
    is_rescan_flag_supported: Some(host_audio_ports_flag_supported),
    rescan: Some(host_audio_ports_rescan),
};
static HOST_NOTE_PORTS: clap_host_note_ports = clap_host_note_ports {
    supported_dialects: Some(host_note_ports_dialects),
    rescan: Some(host_note_ports_rescan),
};

unsafe extern "C" fn host_get_extension(
    host: *const clap_host,
    extension_id: *const c_char,
) -> *const c_void {
    if unsafe { state_from_host(host) }.is_none() || extension_id.is_null() {
        return null();
    }
    let id = unsafe { CStr::from_ptr(extension_id) };
    if id == CLAP_EXT_LOG {
        &HOST_LOG as *const _ as *const c_void
    } else if id == CLAP_EXT_PARAMS {
        &HOST_PARAMS as *const _ as *const c_void
    } else if id == CLAP_EXT_LATENCY {
        &HOST_LATENCY as *const _ as *const c_void
    } else if id == CLAP_EXT_TAIL {
        &HOST_TAIL as *const _ as *const c_void
    } else if id == CLAP_EXT_STATE {
        &HOST_STATE as *const _ as *const c_void
    } else if id == CLAP_EXT_AUDIO_PORTS {
        &HOST_AUDIO_PORTS as *const _ as *const c_void
    } else if id == CLAP_EXT_NOTE_PORTS {
        &HOST_NOTE_PORTS as *const _ as *const c_void
    } else {
        null()
    }
}

unsafe extern "C" fn host_request_restart(host: *const clap_host) {
    if let Some(state) = unsafe { state_from_host(host) } {
        state.request_restart.store(1, Ordering::Release);
    }
}

unsafe extern "C" fn host_request_process(host: *const clap_host) {
    if let Some(state) = unsafe { state_from_host(host) } {
        state.request_process.store(1, Ordering::Release);
    }
}

unsafe extern "C" fn host_request_callback(host: *const clap_host) {
    if let Some(state) = unsafe { state_from_host(host) } {
        state.request_callback.store(1, Ordering::Release);
        state.callback_work.store(1, Ordering::Release);
    }
}

unsafe extern "C" fn host_log(
    _host: *const clap_host,
    _severity: clap_log_severity,
    _message: *const c_char,
) {
    // Host logging must stay lock-free and allocation-free on every thread.
}

unsafe extern "C" fn host_params_rescan(host: *const clap_host, _flags: u32) {
    if let Some(state) = unsafe { state_from_host(host) } {
        state.params_rescan.store(1, Ordering::Release);
    }
}

unsafe extern "C" fn host_params_clear(host: *const clap_host, _param_id: u32, _flags: u32) {
    let _ = unsafe { state_from_host(host) };
}

unsafe extern "C" fn host_params_request_flush(host: *const clap_host) {
    if let Some(state) = unsafe { state_from_host(host) } {
        state.request_callback.store(1, Ordering::Release);
        state.callback_work.store(1, Ordering::Release);
    }
}

unsafe extern "C" fn host_latency_changed(host: *const clap_host) {
    if let Some(state) = unsafe { state_from_host(host) } {
        state.latency_changed.store(1, Ordering::Release);
        state.latency_work.store(1, Ordering::Release);
    }
}

unsafe extern "C" fn host_tail_changed(host: *const clap_host) {
    if let Some(state) = unsafe { state_from_host(host) } {
        state.tail_changed.store(1, Ordering::Release);
        state.tail_work.store(1, Ordering::Release);
    }
}

unsafe extern "C" fn host_state_mark_dirty(host: *const clap_host) {
    if let Some(state) = unsafe { state_from_host(host) } {
        state.request_callback.store(1, Ordering::Release);
        state.callback_work.store(1, Ordering::Release);
    }
}

unsafe extern "C" fn host_audio_ports_flag_supported(_host: *const clap_host, _flag: u32) -> bool {
    false
}

unsafe extern "C" fn host_audio_ports_rescan(host: *const clap_host, _flags: u32) {
    if let Some(state) = unsafe { state_from_host(host) } {
        state.request_callback.store(1, Ordering::Release);
        state.callback_work.store(1, Ordering::Release);
    }
}

unsafe extern "C" fn host_note_ports_dialects(_host: *const clap_host) -> u32 {
    CLAP_NOTE_DIALECT_CLAP | CLAP_NOTE_DIALECT_MIDI
}

unsafe extern "C" fn host_note_ports_rescan(host: *const clap_host, _flags: u32) {
    if let Some(state) = unsafe { state_from_host(host) } {
        state.request_callback.store(1, Ordering::Release);
        state.callback_work.store(1, Ordering::Release);
    }
}

/// Safe wrapper around a dynamically loaded CLAP library.
#[derive(Clone)]
pub struct ClapLibrary {
    inner: Arc<ClapLibraryInner>,
}

struct ClapLibraryInner {
    #[cfg(unix)]
    handle: *mut c_void,
    entry: *const clap_plugin_entry,
}

impl Drop for ClapLibraryInner {
    fn drop(&mut self) {
        if !self.entry.is_null()
            && let Some(deinit) = unsafe { (*self.entry).deinit }
        {
            unsafe { deinit() };
        }
        #[cfg(unix)]
        {
            if !self.handle.is_null() {
                unsafe { libc::dlclose(self.handle) };
            }
        }
    }
}

unsafe impl Send for ClapLibraryInner {}
unsafe impl Sync for ClapLibraryInner {}

impl ClapLibrary {
    #[cfg(unix)]
    pub fn open(path: impl AsRef<Path>) -> Result<Self, HostedPluginError> {
        use std::os::unix::ffi::OsStrExt;

        let path = path.as_ref();
        let path_c = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| HostedPluginError::LibraryLoad("path contains NUL byte".into()))?;
        let handle = unsafe { libc::dlopen(path_c.as_ptr(), libc::RTLD_LOCAL | libc::RTLD_LAZY) };
        if handle.is_null() {
            let message = dlerror_message();
            return Err(HostedPluginError::LibraryLoad(message));
        }
        let symbol = unsafe { libc::dlsym(handle, c"clap_entry".as_ptr()) };
        if symbol.is_null() {
            unsafe { libc::dlclose(handle) };
            return Err(HostedPluginError::MissingEntry);
        }
        let entry = symbol as *const clap_plugin_entry;
        let entry_ref = unsafe { &*entry };
        if !clap_version_is_compatible(entry_ref.clap_version) {
            unsafe { libc::dlclose(handle) };
            return Err(HostedPluginError::LibraryLoad(
                "incompatible CLAP entry version".into(),
            ));
        }
        if let Some(init) = entry_ref.init
            && !unsafe { init(path_c.as_ptr()) }
        {
            unsafe { libc::dlclose(handle) };
            return Err(HostedPluginError::InitFailed);
        }
        Ok(Self {
            inner: Arc::new(ClapLibraryInner { handle, entry }),
        })
    }

    #[cfg(not(unix))]
    pub fn open(_path: impl AsRef<Path>) -> Result<Self, HostedPluginError> {
        Err(HostedPluginError::LibraryLoad(
            "dynamic CLAP loading is only supported on Unix".into(),
        ))
    }

    pub fn list_plugins(&self) -> Result<Vec<HostedPluginInfo>, HostedPluginError> {
        let entry = self.inner.entry;
        let factory = unsafe {
            if entry.is_null() {
                return Err(HostedPluginError::MissingEntry);
            }
            let entry_ref = &*entry;
            let get_factory = entry_ref
                .get_factory
                .ok_or(HostedPluginError::FactoryMissing)?;
            get_factory(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory
        };
        if factory.is_null() {
            return Err(HostedPluginError::FactoryMissing);
        }
        let factory_ref = unsafe { &*factory };
        let count_fn = factory_ref
            .get_plugin_count
            .ok_or(HostedPluginError::FactoryMissing)?;
        let desc_fn = factory_ref
            .get_plugin_descriptor
            .ok_or(HostedPluginError::FactoryMissing)?;
        let count = unsafe { count_fn(factory) };
        let mut plugins = Vec::with_capacity((count as usize).min(4096));
        for index in 0..count {
            let desc = unsafe { desc_fn(factory, index) };
            if desc.is_null() {
                continue;
            }
            let id = unsafe { cstr_or_empty((*desc).id) };
            if id.is_empty() {
                continue;
            }
            let Ok((plugin, host_state)) = create_plugin_instance(entry, Some(&id)) else {
                continue;
            };
            let info = unsafe { plugin_info_from_descriptor(plugin, desc) };
            unsafe {
                if let Some(destroy) = (*plugin).destroy {
                    destroy(plugin);
                }
                drop(Box::from_raw(host_state));
            }
            plugins.push(info);
        }
        Ok(plugins)
    }

    pub fn instantiate(
        &self,
        plugin_id: Option<&str>,
    ) -> Result<ClapHostBackend, HostedPluginError> {
        ClapHostBackend::from_library(self, plugin_id)
    }

    fn entry_ptr(&self) -> *const clap_plugin_entry {
        self.inner.entry
    }
}

#[cfg(unix)]
fn dlerror_message() -> String {
    let pointer = unsafe { libc::dlerror() };
    if pointer.is_null() {
        "dlopen failed".into()
    } else {
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned()
    }
}

unsafe fn cstr_or_empty(pointer: *const c_char) -> String {
    if pointer.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned()
    }
}

fn c_char_array_to_string(bytes: &[c_char]) -> String {
    let len = bytes
        .iter()
        .position(|&value| value == 0)
        .unwrap_or(bytes.len());
    let raw: Vec<u8> = bytes[..len].iter().map(|&value| value as u8).collect();
    String::from_utf8_lossy(&raw).into_owned()
}

unsafe fn plugin_extension(plugin: *const clap_plugin, id: *const c_char) -> *const c_void {
    if plugin.is_null() {
        return null();
    }
    match unsafe { (*plugin).get_extension } {
        Some(get_extension) => unsafe { get_extension(plugin, id) },
        None => null(),
    }
}

unsafe fn query_audio_port_channels(
    plugin: *const clap_plugin,
    extension: *const c_void,
    input: bool,
) -> Result<Vec<u32>, HostedPluginError> {
    if extension.is_null() {
        return Ok(Vec::new());
    }
    let ports = unsafe { &*(extension as *const clap_plugin_audio_ports) };
    let (Some(count), Some(get)) = (ports.count, ports.get) else {
        return Ok(Vec::new());
    };
    let port_count = unsafe { count(plugin, input) } as usize;
    if port_count > MAX_AUDIO_PORTS {
        return Err(HostedPluginError::InvalidConfig);
    }
    let mut channels = Vec::with_capacity(port_count);
    for index in 0..port_count {
        let mut info: clap_audio_port_info =
            unsafe { std::mem::MaybeUninit::zeroed().assume_init() };
        if !unsafe { get(plugin, index as u32, input, &mut info) } {
            return Err(HostedPluginError::InvalidConfig);
        }
        if info.channel_count == 0 || info.channel_count as usize > MAX_PORT_CHANNELS {
            return Err(HostedPluginError::InvalidConfig);
        }
        channels.push(info.channel_count);
    }
    Ok(channels)
}

unsafe fn query_parameters(
    plugin: *const clap_plugin,
    extension: *const c_void,
) -> Vec<HostedParamInfo> {
    if extension.is_null() {
        return Vec::new();
    }
    let params = unsafe { &*(extension as *const clap_plugin_params) };
    let (Some(count), Some(get_info)) = (params.count, params.get_info) else {
        return Vec::new();
    };
    let parameter_count = unsafe { count(plugin) };
    let mut parameters = Vec::with_capacity((parameter_count as usize).min(4096));
    for index in 0..parameter_count {
        let mut info: clap_param_info = unsafe { std::mem::MaybeUninit::zeroed().assume_init() };
        if !unsafe { get_info(plugin, index, &mut info) } {
            continue;
        }
        parameters.push(HostedParamInfo {
            id: info.id,
            name: c_char_array_to_string(&info.name),
            module: c_char_array_to_string(&info.module),
            min: info.min_value,
            max: info.max_value,
            default: info.default_value,
            stepped: info.flags & CLAP_PARAM_IS_STEPPED != 0,
            automatable: info.flags & CLAP_PARAM_IS_AUTOMATABLE != 0,
            readonly: info.flags & CLAP_PARAM_IS_READONLY != 0,
        });
    }
    parameters
}

unsafe fn query_note_ports(plugin: *const clap_plugin, extension: *const c_void) -> (bool, bool) {
    if extension.is_null() {
        return (false, false);
    }
    let ports = unsafe { &*(extension as *const clap_plugin_note_ports) };
    let Some(count) = ports.count else {
        return (false, false);
    };
    (
        unsafe { count(plugin, true) } > 0,
        unsafe { count(plugin, false) } > 0,
    )
}

unsafe fn plugin_info_from_descriptor(
    plugin: *const clap_plugin,
    descriptor: *const clap_plugin_descriptor,
) -> HostedPluginInfo {
    let (audio_inputs, audio_outputs, supports_midi_in, supports_midi_out) =
        if plugin.is_null() || descriptor.is_null() {
            (0, 0, false, false)
        } else {
            let audio_ext = unsafe { plugin_extension(plugin, CLAP_EXT_AUDIO_PORTS.as_ptr()) };
            let input_channels =
                unsafe { query_audio_port_channels(plugin, audio_ext, true) }.unwrap_or_default();
            let output_channels =
                unsafe { query_audio_port_channels(plugin, audio_ext, false) }.unwrap_or_default();
            let note_ext = unsafe { plugin_extension(plugin, CLAP_EXT_NOTE_PORTS.as_ptr()) };
            let (midi_in, midi_out) = unsafe { query_note_ports(plugin, note_ext) };
            (
                input_channels.len() as u32,
                output_channels.len() as u32,
                midi_in,
                midi_out,
            )
        };
    if descriptor.is_null() {
        return HostedPluginInfo {
            id: String::new(),
            name: String::new(),
            vendor: String::new(),
            version: String::new(),
            audio_inputs,
            audio_outputs,
            supports_midi_in,
            supports_midi_out,
        };
    }
    let descriptor = unsafe { &*descriptor };
    HostedPluginInfo {
        id: unsafe { cstr_or_empty(descriptor.id) },
        name: unsafe { cstr_or_empty(descriptor.name) },
        vendor: unsafe { cstr_or_empty(descriptor.vendor) },
        version: unsafe { cstr_or_empty(descriptor.version) },
        audio_inputs,
        audio_outputs,
        supports_midi_in,
        supports_midi_out,
    }
}

fn create_plugin_instance(
    entry: *const clap_plugin_entry,
    plugin_id: Option<&str>,
) -> Result<(*const clap_plugin, *mut ClapHostState), HostedPluginError> {
    unsafe {
        if entry.is_null() {
            return Err(HostedPluginError::MissingEntry);
        }
        let entry_ref = &*entry;
        if !clap_version_is_compatible(entry_ref.clap_version) {
            return Err(HostedPluginError::InvalidConfig);
        }
        let get_factory = entry_ref
            .get_factory
            .ok_or(HostedPluginError::FactoryMissing)?;
        let factory = get_factory(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory;
        if factory.is_null() {
            return Err(HostedPluginError::FactoryMissing);
        }
        let factory_ref = &*factory;
        let count_fn = factory_ref
            .get_plugin_count
            .ok_or(HostedPluginError::FactoryMissing)?;
        let desc_fn = factory_ref
            .get_plugin_descriptor
            .ok_or(HostedPluginError::FactoryMissing)?;
        let create_fn = factory_ref
            .create_plugin
            .ok_or(HostedPluginError::FactoryMissing)?;
        let count = count_fn(factory);
        if count == 0 {
            return Err(HostedPluginError::PluginNotFound);
        }
        let owned_id;
        let id_ptr: *const c_char = if let Some(requested) = plugin_id {
            if requested.as_bytes().contains(&0) {
                return Err(HostedPluginError::InvalidConfig);
            }
            let mut found = false;
            for index in 0..count {
                let desc = desc_fn(factory, index);
                if desc.is_null() || (*desc).id.is_null() {
                    continue;
                }
                if CStr::from_ptr((*desc).id).to_bytes() == requested.as_bytes() {
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(HostedPluginError::PluginNotFound);
            }
            owned_id = CString::new(requested).map_err(|_| HostedPluginError::InvalidConfig)?;
            owned_id.as_ptr()
        } else {
            let desc = desc_fn(factory, 0);
            if desc.is_null() || (*desc).id.is_null() {
                return Err(HostedPluginError::PluginNotFound);
            }
            (*desc).id
        };
        let host_state = ClapHostState::new();
        let host_ptr = std::ptr::addr_of!((*host_state).host);
        let plugin = create_fn(factory, host_ptr, id_ptr);
        if plugin.is_null() {
            drop(Box::from_raw(host_state));
            return Err(HostedPluginError::InstantiateFailed);
        }
        let initialized = match (*plugin).init {
            Some(init) => init(plugin),
            None => false,
        };
        if !initialized {
            if let Some(destroy) = (*plugin).destroy {
                destroy(plugin);
            }
            drop(Box::from_raw(host_state));
            return Err(HostedPluginError::InitFailed);
        }
        Ok((plugin, host_state))
    }
}

struct PendingPlugin {
    plugin: *const clap_plugin,
    host_state: *mut ClapHostState,
}

impl Drop for PendingPlugin {
    fn drop(&mut self) {
        if !self.plugin.is_null() {
            unsafe {
                if let Some(destroy) = (*self.plugin).destroy {
                    destroy(self.plugin);
                }
            }
            self.plugin = null();
        }
        if !self.host_state.is_null() {
            unsafe { drop(Box::from_raw(self.host_state)) };
            self.host_state = null_mut();
        }
    }
}

struct StateWriter {
    bytes: Vec<u8>,
    failed: bool,
}

struct StateReader<'a> {
    bytes: &'a [u8],
    offset: usize,
    failed: bool,
}

unsafe extern "C" fn state_write(
    stream: *const clap_ostream,
    data: *const c_void,
    size: u64,
) -> i64 {
    if stream.is_null() || unsafe { (*stream).ctx.is_null() } {
        return -1;
    }
    let writer = unsafe { &mut *((*stream).ctx as *mut StateWriter) };
    if writer.failed {
        return -1;
    }
    if size == 0 {
        return 0;
    }
    if data.is_null() {
        writer.failed = true;
        return -1;
    }
    let Ok(size) = usize::try_from(size) else {
        writer.failed = true;
        return -1;
    };
    let Some(new_len) = writer.bytes.len().checked_add(size) else {
        writer.failed = true;
        return -1;
    };
    if new_len > MAX_STATE_BYTES {
        writer.failed = true;
        return -1;
    }
    let slice = unsafe { std::slice::from_raw_parts(data as *const u8, size) };
    writer.bytes.extend_from_slice(slice);
    size as i64
}

unsafe extern "C" fn state_read(
    stream: *const clap_istream,
    output: *mut c_void,
    size: u64,
) -> i64 {
    if stream.is_null() || unsafe { (*stream).ctx.is_null() } {
        return -1;
    }
    let reader = unsafe { &mut *((*stream).ctx as *mut StateReader<'_>) };
    if reader.failed {
        return -1;
    }
    if size == 0 {
        return 0;
    }
    if output.is_null() {
        reader.failed = true;
        return -1;
    }
    let remaining = reader.bytes.len().saturating_sub(reader.offset);
    let count = (size.min(remaining as u64)) as usize;
    if count > 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(
                reader.bytes.as_ptr().add(reader.offset),
                output as *mut u8,
                count,
            );
        }
        reader.offset += count;
    }
    count as i64
}

/// In-process CLAP host backend using the same C-ABI path as loaded libraries.
pub struct ClapHostBackend {
    info: HostedPluginInfo,
    parameters: Vec<HostedParamInfo>,
    plugin: *const clap_plugin,
    entry: *const clap_plugin_entry,
    host_state: *mut ClapHostState,
    library: Option<ClapLibrary>,
    static_lifecycle: bool,
    active: bool,
    processing: bool,
    params_ext: *const clap_plugin_params,
    latency_ext: *const clap_plugin_latency,
    tail_ext: *const clap_plugin_tail,
    state_ext: *const clap_plugin_state,
    input_port_channels: Vec<u32>,
    output_port_channels: Vec<u32>,
    latency: u32,
    tail: Option<u32>,
    steady_time: i64,
    in_events: Vec<ClapInEvent>,
    silence: Vec<f32>,
    discard_output: Vec<f32>,
    discard_slots: usize,
    max_frames: usize,
}

unsafe impl Send for ClapHostBackend {}

impl ClapHostBackend {
    pub fn from_static_entry(
        entry: &'static clap_plugin_entry,
        plugin_id: Option<&str>,
    ) -> Result<Self, HostedPluginError> {
        let entry_ptr: *const clap_plugin_entry = entry;
        let version_ok = unsafe { clap_version_is_compatible((*entry_ptr).clap_version) };
        if !version_ok {
            return Err(HostedPluginError::InvalidConfig);
        }
        if let Some(init) = entry.init
            && !unsafe { init(c"in-process".as_ptr()) }
        {
            return Err(HostedPluginError::InitFailed);
        }
        match Self::instantiate_entry(entry_ptr, None, plugin_id, true) {
            Ok(backend) => Ok(backend),
            Err(error) => {
                if let Some(deinit) = entry.deinit {
                    unsafe { deinit() };
                }
                Err(error)
            }
        }
    }

    pub fn from_library(
        library: &ClapLibrary,
        plugin_id: Option<&str>,
    ) -> Result<Self, HostedPluginError> {
        Self::instantiate_entry(library.entry_ptr(), Some(library.clone()), plugin_id, false)
    }

    fn instantiate_entry(
        entry: *const clap_plugin_entry,
        library: Option<ClapLibrary>,
        plugin_id: Option<&str>,
        static_lifecycle: bool,
    ) -> Result<Self, HostedPluginError> {
        let (plugin, host_state) = create_plugin_instance(entry, plugin_id)?;
        let mut pending = PendingPlugin { plugin, host_state };
        let descriptor = unsafe { (*plugin).desc };
        if descriptor.is_null() {
            return Err(HostedPluginError::InstantiateFailed);
        }
        let audio_ext = unsafe { plugin_extension(plugin, CLAP_EXT_AUDIO_PORTS.as_ptr()) };
        let input_port_channels = unsafe { query_audio_port_channels(plugin, audio_ext, true) }?;
        let output_port_channels = unsafe { query_audio_port_channels(plugin, audio_ext, false) }?;
        let note_ext = unsafe { plugin_extension(plugin, CLAP_EXT_NOTE_PORTS.as_ptr()) };
        let (supports_midi_in, supports_midi_out) = unsafe { query_note_ports(plugin, note_ext) };
        let params_ext = unsafe { plugin_extension(plugin, CLAP_EXT_PARAMS.as_ptr()) }
            as *const clap_plugin_params;
        let parameters = unsafe { query_parameters(plugin, params_ext as *const c_void) };
        let latency_ext = unsafe { plugin_extension(plugin, CLAP_EXT_LATENCY.as_ptr()) }
            as *const clap_plugin_latency;
        let tail_ext =
            unsafe { plugin_extension(plugin, CLAP_EXT_TAIL.as_ptr()) } as *const clap_plugin_tail;
        let state_ext = unsafe { plugin_extension(plugin, CLAP_EXT_STATE.as_ptr()) }
            as *const clap_plugin_state;
        let descriptor_ref = unsafe { &*descriptor };
        let info = HostedPluginInfo {
            id: unsafe { cstr_or_empty(descriptor_ref.id) },
            name: unsafe { cstr_or_empty(descriptor_ref.name) },
            vendor: unsafe { cstr_or_empty(descriptor_ref.vendor) },
            version: unsafe { cstr_or_empty(descriptor_ref.version) },
            audio_inputs: input_port_channels.len() as u32,
            audio_outputs: output_port_channels.len() as u32,
            supports_midi_in,
            supports_midi_out,
        };
        let host_state = pending.host_state;
        pending.host_state = null_mut();
        let plugin = pending.plugin;
        pending.plugin = null();
        let mut backend = Self {
            info,
            parameters,
            plugin,
            entry,
            host_state,
            library,
            static_lifecycle,
            active: false,
            processing: false,
            params_ext,
            latency_ext,
            tail_ext,
            state_ext,
            input_port_channels,
            output_port_channels,
            latency: 0,
            tail: Some(0),
            steady_time: 0,
            in_events: Vec::with_capacity(MAX_IN_EVENTS),
            silence: Vec::new(),
            discard_output: Vec::new(),
            discard_slots: 1,
            max_frames: 0,
        };
        backend.refresh_latency_tail();
        Ok(backend)
    }

    fn refresh_latency_tail(&mut self) {
        if !self.latency_ext.is_null() {
            let extension = unsafe { &*self.latency_ext };
            if let Some(get) = extension.get {
                self.latency = unsafe { get(self.plugin) };
            }
        }
        if !self.tail_ext.is_null() {
            let extension = unsafe { &*self.tail_ext };
            if let Some(get) = extension.get {
                let raw = unsafe { get(self.plugin) };
                self.tail = if raw >= i32::MAX as u32 {
                    None
                } else {
                    Some(raw)
                };
            } else {
                self.tail = Some(0);
            }
        } else {
            self.tail = Some(0);
        }
    }

    fn pause_processing(&mut self) -> bool {
        let was_processing = self.processing;
        if was_processing {
            self.stop_processing();
        }
        was_processing
    }

    fn resume_processing(&mut self, was_processing: bool) -> Result<(), HostedPluginError> {
        if was_processing {
            self.start_processing()
        } else {
            Ok(())
        }
    }

    fn save_state_raw(&mut self) -> Result<Vec<u8>, HostedPluginError> {
        if self.state_ext.is_null() {
            return Err(HostedPluginError::StateUnavailable);
        }
        let extension = unsafe { &*self.state_ext };
        let Some(save) = extension.save else {
            return Err(HostedPluginError::StateUnavailable);
        };
        let mut writer = StateWriter {
            bytes: Vec::new(),
            failed: false,
        };
        let stream = clap_ostream {
            ctx: &mut writer as *mut StateWriter as *mut c_void,
            write: Some(state_write),
        };
        let ok = unsafe { save(self.plugin, &stream as *const clap_ostream) };
        if !ok || writer.failed {
            return Err(HostedPluginError::StateSaveFailed);
        }
        Ok(writer.bytes)
    }

    fn load_state_raw(&mut self, bytes: &[u8]) -> Result<(), HostedPluginError> {
        if bytes.len() > MAX_STATE_BYTES {
            return Err(HostedPluginError::StateLoadFailed);
        }
        if self.state_ext.is_null() {
            return Err(HostedPluginError::StateUnavailable);
        }
        let extension = unsafe { &*self.state_ext };
        let Some(load) = extension.load else {
            return Err(HostedPluginError::StateUnavailable);
        };
        let mut reader = StateReader {
            bytes,
            offset: 0,
            failed: false,
        };
        let stream = clap_istream {
            ctx: &mut reader as *mut StateReader<'_> as *mut c_void,
            read: Some(state_read),
        };
        let ok = unsafe { load(self.plugin, &stream as *const clap_istream) };
        if !ok || reader.failed {
            return Err(HostedPluginError::StateLoadFailed);
        }
        Ok(())
    }

    fn params_flush(&mut self, event: &ClapInEvent) -> bool {
        if self.params_ext.is_null() || self.processing {
            return false;
        }
        let extension = unsafe { &*self.params_ext };
        let Some(flush) = extension.flush else {
            return false;
        };
        let list_ctx = ClapInputEventsCtx {
            events: event as *const ClapInEvent,
            len: 1,
        };
        let events = clap_input_events {
            ctx: &list_ctx as *const _ as *mut c_void,
            size: Some(input_size),
            get: Some(input_get),
        };
        let out = clap_output_events {
            ctx: null_mut(),
            try_push: Some(ignore_output_push),
        };
        unsafe { flush(self.plugin, &events, &out) };
        true
    }
}

impl ClapHostBackend {
    pub fn info(&self) -> &HostedPluginInfo {
        <Self as HostedPluginBackend>::info(self)
    }

    pub fn parameters(&self) -> &[HostedParamInfo] {
        <Self as HostedPluginBackend>::parameters(self)
    }

    pub fn latency_samples(&self) -> u32 {
        <Self as HostedPluginBackend>::latency_samples(self)
    }

    pub fn tail_samples(&self) -> Option<u32> {
        <Self as HostedPluginBackend>::tail_samples(self)
    }

    pub fn set_parameter_immediate(&mut self, id: u32, value: f64) -> bool {
        <Self as HostedPluginBackend>::set_parameter_immediate(self, id, value)
    }

    pub fn get_parameter(&self, id: u32) -> Option<f64> {
        <Self as HostedPluginBackend>::get_parameter(self, id)
    }

    pub fn save_state(&mut self) -> Result<Vec<u8>, HostedPluginError> {
        <Self as HostedPluginBackend>::save_state(self)
    }

    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), HostedPluginError> {
        <Self as HostedPluginBackend>::load_state(self, bytes)
    }

    pub fn take_main_thread_requests(&self) -> HostedMainThreadRequests {
        <Self as HostedPluginBackend>::take_main_thread_requests(self)
    }

    pub fn flush_main_thread_callbacks(&mut self) {
        <Self as HostedPluginBackend>::flush_main_thread_callbacks(self)
    }
}

impl HostedPluginBackend for ClapHostBackend {
    fn info(&self) -> &HostedPluginInfo {
        &self.info
    }

    fn parameters(&self) -> &[HostedParamInfo] {
        &self.parameters
    }

    fn activate(
        &mut self,
        sample_rate: f64,
        min_frames: u32,
        max_frames: u32,
    ) -> Result<(), HostedPluginError> {
        if self.active {
            return Err(HostedPluginError::AlreadyActive);
        }
        let config = HostedAudioConfig {
            sample_rate,
            min_frames,
            max_frames,
            audio_inputs: self.info.audio_inputs,
            audio_outputs: self.info.audio_outputs,
        };
        if !config.valid() {
            return Err(HostedPluginError::InvalidConfig);
        }
        let max_frames_usize = max_frames as usize;
        let total_output_channels: usize = self
            .output_port_channels
            .iter()
            .map(|&channels| channels as usize)
            .sum();
        let discard_slots = total_output_channels.max(1);
        let discard_len = max_frames_usize
            .checked_mul(discard_slots)
            .ok_or(HostedPluginError::InvalidConfig)?;
        let activate_fn = unsafe {
            (*self.plugin)
                .activate
                .ok_or(HostedPluginError::ActivateFailed)?
        };
        if !unsafe { activate_fn(self.plugin, sample_rate, min_frames, max_frames) } {
            return Err(HostedPluginError::ActivateFailed);
        }
        self.max_frames = max_frames_usize;
        self.discard_slots = discard_slots;
        self.silence.clear();
        self.silence.resize(max_frames_usize, 0.0);
        self.discard_output.clear();
        self.discard_output.resize(discard_len, 0.0);
        self.active = true;
        self.processing = false;
        self.refresh_latency_tail();
        Ok(())
    }

    fn deactivate(&mut self) {
        if !self.active {
            return;
        }
        if self.processing {
            self.stop_processing();
        }
        if let Some(deactivate) = unsafe { (*self.plugin).deactivate } {
            unsafe { deactivate(self.plugin) };
        }
        self.active = false;
        self.processing = false;
    }

    fn start_processing(&mut self) -> Result<(), HostedPluginError> {
        if !self.active {
            return Err(HostedPluginError::NotActive);
        }
        if self.processing {
            return Err(HostedPluginError::AlreadyActive);
        }
        let start = unsafe {
            (*self.plugin)
                .start_processing
                .ok_or(HostedPluginError::ActivateFailed)?
        };
        if !unsafe { start(self.plugin) } {
            return Err(HostedPluginError::ActivateFailed);
        }
        self.processing = true;
        Ok(())
    }

    fn stop_processing(&mut self) {
        if !self.processing {
            return;
        }
        if let Some(stop) = unsafe { (*self.plugin).stop_processing } {
            unsafe { stop(self.plugin) };
        }
        self.processing = false;
    }

    fn process(
        &mut self,
        inputs: &[&[f32]],
        outputs: &mut [&mut [f32]],
        midi_in: &[(usize, EventKind)],
        param_changes: &[(u32, f64)],
        midi_out: &mut Vec<(usize, EventKind)>,
        transport: TransportState,
        frames: usize,
    ) {
        if self.plugin.is_null()
            || !self.active
            || !self.processing
            || frames == 0
            || frames > self.max_frames
        {
            for output in outputs.iter_mut() {
                output.fill(0.0);
            }
            return;
        }

        let input_port_count = self.input_port_channels.len().min(MAX_AUDIO_PORTS);
        for (port_idx, &ch_count) in self
            .input_port_channels
            .iter()
            .take(input_port_count)
            .enumerate()
        {
            let channels = (ch_count as usize).min(MAX_PORT_CHANNELS);
            let base = port_idx * MAX_PORT_CHANNELS;
            for ch in 0..channels {
                if let Some(slice) = inputs.get(base + ch)
                    && slice.len() < frames
                {
                    for output in outputs.iter_mut() {
                        output.fill(0.0);
                    }
                    return;
                }
            }
        }
        let output_port_count = self.output_port_channels.len().min(MAX_AUDIO_PORTS);
        for (port_idx, &ch_count) in self
            .output_port_channels
            .iter()
            .take(output_port_count)
            .enumerate()
        {
            let channels = (ch_count as usize).min(MAX_PORT_CHANNELS);
            let required = if channels == 1 { 2 } else { channels };
            let base = port_idx * MAX_PORT_CHANNELS;
            for ch in 0..required {
                if let Some(slice) = outputs.get(base + ch)
                    && slice.len() < frames
                {
                    for output in outputs.iter_mut() {
                        output.fill(0.0);
                    }
                    return;
                }
            }
        }

        self.in_events.clear();
        let max_offset = frames.saturating_sub(1) as u32;
        for &(offset, event) in midi_in {
            if self.in_events.len() >= self.in_events.capacity() {
                break;
            }
            let time = offset.min(max_offset as usize) as u32;
            if let Some(clap_event) = make_clap_event(time, event) {
                self.in_events.push(clap_event);
            }
        }
        for &(id, value) in param_changes {
            if self.in_events.len() >= self.in_events.capacity() {
                break;
            }
            if !value.is_finite() {
                continue;
            }
            self.in_events.push(ClapInEvent {
                param: clap_event_param_value {
                    header: event_header(
                        std::mem::size_of::<clap_event_param_value>() as u32,
                        0,
                        CLAP_EVENT_PARAM_VALUE,
                    ),
                    param_id: id,
                    cookie: null_mut(),
                    note_id: -1,
                    port_index: -1,
                    channel: -1,
                    key: -1,
                    value,
                },
            });
        }
        let event_len = self.in_events.len();
        for index in 1..event_len {
            let key_time = unsafe { (*self.in_events[index].header_ptr()).time };
            let mut cursor = index;
            while cursor > 0 {
                let previous_time = unsafe { (*self.in_events[cursor - 1].header_ptr()).time };
                if previous_time <= key_time {
                    break;
                }
                self.in_events.swap(cursor - 1, cursor);
                cursor -= 1;
            }
        }

        let max_frames = self.max_frames;
        let silence_ptr = self.silence.as_mut_ptr();
        let discard_ptr = self.discard_output.as_mut_ptr();
        let events_ptr = self.in_events.as_ptr();

        let mut input_buffers = [clap_audio_buffer {
            data32: null_mut(),
            data64: null_mut(),
            channel_count: 0,
            latency: 0,
            constant_mask: 0,
        }; MAX_AUDIO_PORTS];
        let mut input_ptrs = [[null_mut::<f32>(); MAX_PORT_CHANNELS]; MAX_AUDIO_PORTS];
        for index in 0..input_port_count {
            let channels = (self.input_port_channels[index] as usize).min(MAX_PORT_CHANNELS);
            let base = index * MAX_PORT_CHANNELS;
            for (channel, slot) in input_ptrs[index].iter_mut().enumerate().take(channels) {
                *slot = if let Some(slice) = inputs.get(base + channel) {
                    slice.as_ptr() as *mut f32
                } else {
                    silence_ptr
                };
            }
            input_buffers[index] = clap_audio_buffer {
                data32: input_ptrs[index].as_mut_ptr(),
                data64: null_mut(),
                channel_count: channels as u32,
                latency: 0,
                constant_mask: 0,
            };
        }

        let mut output_buffers = [clap_audio_buffer {
            data32: null_mut(),
            data64: null_mut(),
            channel_count: 0,
            latency: 0,
            constant_mask: 0,
        }; MAX_AUDIO_PORTS];
        let mut output_ptrs = [[null_mut::<f32>(); MAX_PORT_CHANNELS]; MAX_AUDIO_PORTS];
        let mut discard_index = 0usize;
        for index in 0..output_port_count {
            let channels = (self.output_port_channels[index] as usize).min(MAX_PORT_CHANNELS);
            let base = index * MAX_PORT_CHANNELS;
            for (channel, slot) in output_ptrs[index].iter_mut().enumerate().take(channels) {
                *slot = if let Some(slice) = outputs.get_mut(base + channel) {
                    slice.as_mut_ptr()
                } else {
                    let discard_slot = discard_index.min(self.discard_slots.saturating_sub(1));
                    discard_index += 1;
                    unsafe { discard_ptr.add(discard_slot * max_frames) }
                };
            }
            output_buffers[index] = clap_audio_buffer {
                data32: output_ptrs[index].as_mut_ptr(),
                data64: null_mut(),
                channel_count: channels as u32,
                latency: 0,
                constant_mask: 0,
            };
        }

        let transport = make_transport(transport);
        let in_ctx = ClapInputEventsCtx {
            events: events_ptr,
            len: event_len as u32,
        };
        let in_events = clap_input_events {
            ctx: &in_ctx as *const _ as *mut c_void,
            size: Some(input_size),
            get: Some(input_get),
        };
        let out_ctx = ClapOutputEventsCtx {
            midi_out: midi_out as *mut Vec<(usize, EventKind)>,
            frames,
        };
        let out_events = clap_output_events {
            ctx: &out_ctx as *const _ as *mut c_void,
            try_push: Some(output_try_push),
        };
        let steady_time = self.steady_time;
        self.steady_time = self.steady_time.saturating_add(frames as i64);
        let process = clap_process {
            steady_time,
            frames_count: frames as u32,
            transport: &transport as *const clap_event_transport,
            audio_inputs: if input_port_count > 0 {
                input_buffers.as_ptr()
            } else {
                null()
            },
            audio_outputs: if output_port_count > 0 {
                output_buffers.as_mut_ptr()
            } else {
                null_mut()
            },
            audio_inputs_count: input_port_count as u32,
            audio_outputs_count: output_port_count as u32,
            in_events: &in_events as *const clap_input_events,
            out_events: &out_events as *const clap_output_events,
        };
        let status: clap_process_status =
            if let Some(process_fn) = unsafe { (*self.plugin).process } {
                unsafe { process_fn(self.plugin, &process as *const clap_process) }
            } else {
                CLAP_PROCESS_ERROR
            };
        if status == CLAP_PROCESS_ERROR {
            for output in outputs.iter_mut() {
                output.fill(0.0);
            }
            return;
        }
        for (port_idx, &ch_count) in self
            .output_port_channels
            .iter()
            .enumerate()
            .take(output_port_count)
        {
            if ch_count == 1 {
                let base = port_idx * MAX_PORT_CHANNELS;
                if base + 1 < outputs.len() {
                    let (left_half, right_half) = outputs.split_at_mut(base + 1);
                    let count = frames.min(left_half[base].len()).min(right_half[0].len());
                    right_half[0][..count].copy_from_slice(&left_half[base][..count]);
                }
            }
        }
    }

    fn set_parameter_immediate(&mut self, id: u32, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        let Some(parameter) = self.parameters.iter().find(|parameter| parameter.id == id) else {
            return false;
        };
        if parameter.readonly || value < parameter.min || value > parameter.max {
            return false;
        }
        let event = ClapInEvent {
            param: clap_event_param_value {
                header: event_header(
                    std::mem::size_of::<clap_event_param_value>() as u32,
                    0,
                    CLAP_EVENT_PARAM_VALUE,
                ),
                param_id: id,
                cookie: null_mut(),
                note_id: -1,
                port_index: -1,
                channel: -1,
                key: -1,
                value,
            },
        };
        let was_processing = self.pause_processing();
        let flushed = self.params_flush(&event);
        let restart = self.resume_processing(was_processing);
        flushed && restart.is_ok()
    }

    fn get_parameter(&self, id: u32) -> Option<f64> {
        if self.params_ext.is_null() {
            return None;
        }
        let extension = unsafe { &*self.params_ext };
        let get_value = extension.get_value?;
        let mut value = 0.0f64;
        if !unsafe { get_value(self.plugin, id, &mut value) } {
            return None;
        }
        value.is_finite().then_some(value)
    }

    fn latency_samples(&self) -> u32 {
        self.latency
    }

    fn tail_samples(&self) -> Option<u32> {
        self.tail
    }

    fn save_state(&mut self) -> Result<Vec<u8>, HostedPluginError> {
        let was_processing = self.pause_processing();
        let result = self.save_state_raw();
        let restart = self.resume_processing(was_processing);
        match result {
            Ok(bytes) => {
                restart?;
                Ok(bytes)
            }
            Err(error) => {
                let _ = restart;
                Err(error)
            }
        }
    }

    fn load_state(&mut self, bytes: &[u8]) -> Result<(), HostedPluginError> {
        let was_processing = self.pause_processing();
        let result = self.load_state_raw(bytes);
        if result.is_ok() {
            self.refresh_latency_tail();
        }
        let restart = self.resume_processing(was_processing);
        match result {
            Ok(()) => {
                restart?;
                Ok(())
            }
            Err(error) => {
                let _ = restart;
                Err(error)
            }
        }
    }

    fn is_processing(&self) -> bool {
        self.processing
    }

    fn take_main_thread_requests(&self) -> HostedMainThreadRequests {
        if self.host_state.is_null() {
            HostedMainThreadRequests::default()
        } else {
            unsafe { (*self.host_state).take_requests() }
        }
    }

    fn flush_main_thread_callbacks(&mut self) {
        if self.host_state.is_null() {
            return;
        }
        let (refresh, callback) = {
            let state = unsafe { &*self.host_state };
            let refresh = state.latency_work.swap(0, Ordering::AcqRel) != 0
                || state.tail_work.swap(0, Ordering::AcqRel) != 0;
            let callback = state.callback_work.swap(0, Ordering::AcqRel) != 0;
            (refresh, callback)
        };
        if refresh {
            self.refresh_latency_tail();
        }
        if callback
            && !self.plugin.is_null()
            && let Some(on_main_thread) = unsafe { (*self.plugin).on_main_thread }
        {
            unsafe { on_main_thread(self.plugin) };
        }
    }

    fn reset(&mut self) {
        if !self.plugin.is_null()
            && let Some(reset) = unsafe { (*self.plugin).reset }
        {
            unsafe { reset(self.plugin) };
        }
        self.in_events.clear();
    }
}

impl Drop for ClapHostBackend {
    fn drop(&mut self) {
        if !self.plugin.is_null() {
            if self.processing {
                if let Some(stop) = unsafe { (*self.plugin).stop_processing } {
                    unsafe { stop(self.plugin) };
                }
                self.processing = false;
            }
            if self.active {
                if let Some(deactivate) = unsafe { (*self.plugin).deactivate } {
                    unsafe { deactivate(self.plugin) };
                }
                self.active = false;
            }
            if let Some(destroy) = unsafe { (*self.plugin).destroy } {
                unsafe { destroy(self.plugin) };
            }
            self.plugin = null();
        }
        if self.static_lifecycle
            && !self.entry.is_null()
            && let Some(deinit) = unsafe { (*self.entry).deinit }
        {
            unsafe { deinit() };
        }
        if !self.host_state.is_null() {
            unsafe { drop(Box::from_raw(self.host_state)) };
            self.host_state = null_mut();
        }
        drop(self.library.take());
    }
}

// Keep the unused CLAP_NAME_SIZE import tied to this module's ABI surface.
const _: usize = CLAP_NAME_SIZE;
