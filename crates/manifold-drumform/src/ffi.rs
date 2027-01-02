//! Raw C ABI bindings matching `betweentwomidnights/drumform.cpp/include/drumform.h`.

#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_double, c_float, c_int, c_void};

pub const DRUMFORM_API_VERSION_MIN: c_int = 2;
pub const DRUMFORM_API_VERSION: c_int = 3;
pub const DRUMFORM_RATE: c_int = 44_100;
pub const DRUMFORM_PREROLL: c_int = 256;
pub const DRUMFORM_CONTROLS: usize = 12;

pub const DRUMFORM_KICK: c_int = 0;
pub const DRUMFORM_SNARE: c_int = 1;
pub const DRUMFORM_CLAP: c_int = 2;
pub const DRUMFORM_HAT: c_int = 3;
pub const DRUMFORM_CYMBAL: c_int = 4;
pub const DRUMFORM_PERC: c_int = 5;
pub const DRUMFORM_INSTRUMENTS: c_int = 6;

pub const DRUMFORM_ATTACK: usize = 0;
pub const DRUMFORM_BODY: usize = 1;
pub const DRUMFORM_DECAY: usize = 2;
pub const DRUMFORM_WIDTH: usize = 3;
pub const DRUMFORM_BASS: usize = 4;
pub const DRUMFORM_LOW_MID: usize = 5;
pub const DRUMFORM_UPPER_MID: usize = 6;
pub const DRUMFORM_AIR: usize = 7;
pub const DRUMFORM_RING: usize = 8;
pub const DRUMFORM_PITCH: usize = 9;
pub const DRUMFORM_RESONANCE: usize = 10;
pub const DRUMFORM_CREST: usize = 11;

pub const DRUMFORM_DETAIL_AUTO: c_int = -1;
pub const DRUMFORM_DETAIL_PLAIN: c_int = 0;
pub const DRUMFORM_DETAIL_MICRO: c_int = 1;
pub const DRUMFORM_DETAIL_NEEDLE: c_int = 2;
pub const DRUMFORM_DETAIL_BRIDGE: c_int = 3;
pub const DRUMFORM_DETAIL_FILAMENT: c_int = 4;
pub const DRUMFORM_DETAIL_LENS: c_int = 5;

pub const DRUMFORM_TAIL_AUTO: c_int = -1;
pub const DRUMFORM_TAIL_FIXED: c_int = 0;
pub const DRUMFORM_TAIL_NATURAL: c_int = 1;
pub const DRUMFORM_TAIL_MOTION: c_int = 2;

/// Opaque fine-tune adapter handle.
#[repr(C)]
pub struct drumform_adapter {
    _private: [u8; 0],
}

/// Opaque engine session handle.
#[repr(C)]
pub struct drumform_engine {
    _private: [u8; 0],
}

/// Cooperative cancellation callback polled between solver steps.
/// Return nonzero to stop generation.
pub type drumform_cancel = Option<unsafe extern "C" fn(user: *mut c_void) -> c_int>;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct drumform_request {
    pub size: u32,
    pub instrument: i32,
    pub prompt: *const c_char,
    pub seed: u32,
    pub style_seed: i64,
    pub amount: c_double,
    pub suggest: c_double,
    pub width: c_double,
    pub hz: c_double,
    pub semitones: c_double,
    pub keep_envelope: i32,
    pub detail: i32,
    pub tail: i32,
    pub dips: i32,
    pub held: u32,
    pub knobs: [c_float; DRUMFORM_CONTROLS],
    pub frozen: i32,
    pub base: [c_float; DRUMFORM_CONTROLS],
    pub timing: [c_double; 3],
    pub tone: [c_double; 4],
    pub pinned: i32,
    pub pin_times: [c_double; 3],
    pub pin_levels: [c_double; 4],
    pub adapter: *const drumform_adapter,
}

#[repr(C)]
#[derive(Debug)]
pub struct drumform_hit {
    pub frames: i32,
    pub channels: i32,
    pub audio: *const c_float,
    pub controls: [c_float; DRUMFORM_CONTROLS],
    pub proposed: [c_float; DRUMFORM_CONTROLS],
    pub times: [c_double; 3],
    pub levels: [c_double; 4],
    pub output_hz: c_double,
    pub cues: *const c_char,
    pub unmatched: *const c_char,
    pub notes: *const c_char,
    pub limited: *const c_char,
    pub preset: *const c_char,
    pub seconds: c_double,
}

unsafe extern "C" {
    pub fn drumform_api_version() -> c_int;
    pub fn drumform_version() -> *const c_char;

    pub fn drumform_open(
        model: *const c_char,
        device: *const c_char,
        threads: c_int,
        error: *mut c_char,
        error_size: usize,
    ) -> *mut drumform_engine;
    pub fn drumform_close(engine: *mut drumform_engine);
    pub fn drumform_backend(engine: *const drumform_engine) -> *const c_char;

    pub fn drumform_control_scale(
        engine: *const drumform_engine,
        instrument: c_int,
        control: c_int,
        center: *mut c_double,
        scale: *mut c_double,
    ) -> c_int;

    pub fn drumform_adapter_open(
        path: *const c_char,
        error: *mut c_char,
        error_size: usize,
    ) -> *mut drumform_adapter;
    pub fn drumform_adapter_close(adapter: *mut drumform_adapter);
    pub fn drumform_adapter_instrument(adapter: *const drumform_adapter) -> c_int;
    pub fn drumform_adapter_id(adapter: *const drumform_adapter) -> *const c_char;

    pub fn drumform_defaults(request: *mut drumform_request, instrument: c_int);
    pub fn drumform_starter(request: *mut drumform_request, instrument: c_int);

    pub fn drumform_render(
        engine: *mut drumform_engine,
        request: *const drumform_request,
        cancel: drumform_cancel,
        user: *mut c_void,
        error: *mut c_char,
        error_size: usize,
    ) -> *mut drumform_hit;

    pub fn drumform_plan(
        engine: *mut drumform_engine,
        request: *const drumform_request,
        error: *mut c_char,
        error_size: usize,
    ) -> *mut drumform_hit;

    pub fn drumform_refinish(
        hit: *const drumform_hit,
        request: *const drumform_request,
        error: *mut c_char,
        error_size: usize,
    ) -> *mut drumform_hit;

    pub fn drumform_hit_free(hit: *mut drumform_hit);

    pub fn drumform_write_wav(
        path: *const c_char,
        hit: *const drumform_hit,
        error: *mut c_char,
        error_size: usize,
    ) -> c_int;

    pub fn drumform_instrument_name(instrument: c_int) -> *const c_char;
    pub fn drumform_control_name(control: c_int) -> *const c_char;
}
