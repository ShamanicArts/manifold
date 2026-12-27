//! Portable C ABI (`manifold-node-v1`) for dynamically loadable DSP node modules.
//!
//! Any crate implementing [`CustomNode`] + [`CustomNodeFactory`] — whether an
//! official pack or a user-authored custom node — can compile with **stable Rust**
//! (`cargo build --release --target wasm32-unknown-unknown`) into a standalone
//! `.wasm` module by invoking [`crate::export_node_module!`]:
//!
//! ```ignore
//! manifold_core::export_node_module!(factory);
//! // or multiple nodes in one pack:
//! manifold_core::export_node_module!(reverb::factory, shimmer::factory);
//! ```
//!
//! Real-time contract:
//! - `create` allocates the prepared [`CustomNode`] plus fixed planar staging
//!   buffers (`max_frames`) once off the audio thread.
//! - `process`, `set_parameter`, `parameter_target`, `send_event`, `reset`, and
//!   `meter` never allocate, lock, or perform I/O.

use std::cell::RefCell;

use crate::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomProcessCtx,
    MAX_CUSTOM_PORTS, NodeRegistry,
};
use crate::events::EventKind;
use crate::{FOA_CHANNELS, PARTIALS_BLOCK_FLOATS, SignalKind, TransportState};

/// ABI version exported by `manifold_node_abi_version`.
pub const NODE_ABI_VERSION: u32 = 1;

struct NodeSlot {
    node: Box<dyn CustomNode>,
    spec: CustomNodeSpec,
    sample_rate: f32,
    max_frames: usize,
    in_left: Vec<Vec<f32>>,
    in_right: Vec<Vec<f32>>,
    out0_left: Vec<f32>,
    out0_right: Vec<f32>,
    extra_outputs: Vec<Vec<f32>>,
    silence: Vec<f32>,
    input_connected_mask: u32,
}

/// Fixed inline staging for zero-alloc audio-thread `transfer_state_from` metadata.
pub const MAX_TRANSFER_META: usize = 16;

const EMPTY_PARTIALS_SLICE: [f32; PARTIALS_BLOCK_FLOATS] = [0.0; PARTIALS_BLOCK_FLOATS];

/// Max MIDI output events drained per `manifold_node_drain_midi` call (6 u32 words each).
pub const MAX_MIDI_OUT_EVENTS: usize = 32;
pub const MIDI_OUT_WORDS_PER_EVENT: usize = 6;

/// Hostile `manifold_node_buffer(len)` requests above this cap are rejected.
pub const MAX_STAGING_BYTES: usize = 16 * 1024 * 1024;

/// Hostile `manifold_node_resource_buffer(len)` requests above this cap
/// (10 minutes of 48 kHz stereo + 1024 floats metadata headroom) are rejected.
/// Shared across `manifold-node` dynamic packs and `manifold-web` core staging.
pub const MAX_RESOURCE_STAGING_FLOATS: usize = 48_000 * 600 * 2 + 1024;

/// Thread-local runtime backing a dynamically loaded `manifold-node-v1` module.
pub struct ModuleHost {
    registry: NodeRegistry,
    initialized: bool,
    slots: Vec<Option<NodeSlot>>,
    staging: Vec<u8>,
    resource_staging: Vec<f32>,
    export_meta_len: usize,
    export_data_len: usize,
    transfer_meta: [f32; MAX_TRANSFER_META],
    midi_out_words: [u32; MAX_MIDI_OUT_EVENTS * MIDI_OUT_WORDS_PER_EVENT],
    midi_out_offsets: [u32; MAX_MIDI_OUT_EVENTS],
    transport: TransportState,
    quality_tier: u8,
}

impl Default for ModuleHost {
    fn default() -> Self {
        Self::new()
    }
}

impl ModuleHost {
    pub const fn new_uninit() -> Self {
        Self {
            registry: NodeRegistry::new_const(),
            initialized: false,
            slots: Vec::new(),
            staging: Vec::new(),
            resource_staging: Vec::new(),
            export_meta_len: 0,
            export_data_len: 0,
            transfer_meta: [0.0; MAX_TRANSFER_META],
            midi_out_words: [0; MAX_MIDI_OUT_EVENTS * MIDI_OUT_WORDS_PER_EVENT],
            midi_out_offsets: [0; MAX_MIDI_OUT_EVENTS],
            transport: TransportState::inactive(),
            quality_tier: 0,
        }
    }

    pub fn new() -> Self {
        Self {
            registry: NodeRegistry::new(),
            initialized: false,
            slots: Vec::new(),
            staging: Vec::new(),
            resource_staging: Vec::new(),
            export_meta_len: 0,
            export_data_len: 0,
            transfer_meta: [0.0; MAX_TRANSFER_META],
            midi_out_words: [0; MAX_MIDI_OUT_EVENTS * MIDI_OUT_WORDS_PER_EVENT],
            midi_out_offsets: [0; MAX_MIDI_OUT_EVENTS],
            transport: TransportState::inactive(),
            quality_tier: 0,
        }
    }

    pub fn ensure_init(&mut self, register: impl FnOnce(&mut NodeRegistry)) {
        if !self.initialized {
            register(&mut self.registry);
            self.initialized = true;
        }
    }

    pub fn register<F: CustomNodeFactory>(&mut self, factory: F) -> bool {
        self.initialized = true;
        self.registry.register(factory).is_ok()
    }

    /// Reusable byte buffer for host->module string transfers off the audio thread.
    /// Oversized or OOM requests return null instead of panicking or aborting.
    pub fn buffer_ptr(&mut self, len: usize) -> *mut u8 {
        if len > MAX_STAGING_BYTES {
            return std::ptr::null_mut();
        }
        if len > self.staging.len() {
            let additional = len - self.staging.len();
            if self.staging.try_reserve_exact(additional).is_err() {
                return std::ptr::null_mut();
            }
        }
        self.staging.resize(len, 0);
        self.staging.as_mut_ptr()
    }

    /// Reusable f32 staging for resource/command payloads (`meta` then `data`).
    /// Control-path only: may allocate, never called from `process`.
    /// Oversized or OOM requests return null; zero-length requests return an
    /// aligned dangling pointer without allocating.
    pub fn resource_buffer(&mut self, len: usize) -> *mut f32 {
        if len > MAX_RESOURCE_STAGING_FLOATS {
            return std::ptr::null_mut();
        }
        if len == 0 {
            return std::ptr::NonNull::<f32>::dangling().as_ptr();
        }
        if self.resource_staging.len() < len {
            let additional = len - self.resource_staging.len();
            if self.resource_staging.try_reserve_exact(additional).is_err() {
                return std::ptr::null_mut();
            }
            self.resource_staging.resize(len, 0.0);
        }
        self.resource_staging.as_mut_ptr()
    }

    /// Deliver `resource_staging[..meta_len]` as meta and the following
    /// `data_len` floats as data to the node's [`CustomNode::receive_resource`].
    pub fn receive_resource(
        &mut self,
        handle: u32,
        slot: u32,
        kind: u32,
        meta_len: usize,
        data_len: usize,
    ) -> u32 {
        let Some(total) = meta_len.checked_add(data_len) else {
            return 0;
        };
        if total > self.resource_staging.len() {
            return 0;
        }
        let index = match handle.checked_sub(1) {
            Some(i) => i as usize,
            None => return 0,
        };
        let Some(Some(node_slot)) = self.slots.get_mut(index) else {
            return 0;
        };
        let (meta, rest) = self.resource_staging.split_at(meta_len);
        u32::from(
            node_slot
                .node
                .receive_resource(slot, kind, meta, &rest[..data_len]),
        )
    }

    /// Deliver `resource_staging[..args_len]` to [`CustomNode::apply_command`].
    pub fn apply_command(&mut self, handle: u32, opcode: u32, args_len: usize) -> u32 {
        if args_len > self.resource_staging.len() {
            return 0;
        }
        let index = match handle.checked_sub(1) {
            Some(i) => i as usize,
            None => return 0,
        };
        let Some(Some(node_slot)) = self.slots.get_mut(index) else {
            return 0;
        };
        u32::from(
            node_slot
                .node
                .apply_command(opcode, &self.resource_staging[..args_len]),
        )
    }

    /// Export a typed resource (or probe its `(total_meta, total_data)` size when
    /// `max_meta == 0 && max_data == 0`) into `resource_staging` as `[meta..., data...]`.
    /// Control-path only: never called from `process`.
    pub fn export_resource(
        &mut self,
        handle: u32,
        slot: u32,
        kind: u32,
        offset: u32,
        max_meta: usize,
        max_data: usize,
    ) -> u32 {
        self.export_meta_len = 0;
        self.export_data_len = 0;
        let Some(total) = max_meta.checked_add(max_data) else {
            return 0;
        };
        let index = match handle.checked_sub(1) {
            Some(i) => i as usize,
            None => return 0,
        };
        let Some(Some(node_slot)) = self.slots.get(index) else {
            return 0;
        };
        if total == 0 {
            let Some((meta_len, data_len)) =
                node_slot
                    .node
                    .export_resource(slot, kind, offset, &mut [], &mut [])
            else {
                return 0;
            };
            self.export_meta_len = meta_len;
            self.export_data_len = data_len;
            return 1;
        }
        if self.resource_staging.len() < total {
            self.resource_staging.resize(total, 0.0);
        }
        let (meta_buf, rest) = self.resource_staging.split_at_mut(max_meta);
        let data_buf = &mut rest[..max_data];
        let Some((meta_len, data_len)) = node_slot
            .node
            .export_resource(slot, kind, offset, meta_buf, data_buf)
        else {
            return 0;
        };
        if meta_len > max_meta || data_len > max_data {
            return 0;
        }
        // Pack data right after meta_len so `export_ptr()` is contiguous `[meta, data]`.
        if meta_len < max_meta && data_len > 0 {
            self.resource_staging
                .copy_within(max_meta..max_meta + data_len, meta_len);
        }
        self.export_meta_len = meta_len;
        self.export_data_len = data_len;
        1
    }

    pub fn export_meta_len(&self) -> usize {
        self.export_meta_len
    }

    pub fn export_data_len(&self) -> usize {
        self.export_data_len
    }

    pub fn export_ptr(&self) -> *const f32 {
        self.resource_staging.as_ptr()
    }

    /// Fixed zero-alloc buffer for `transfer_state` metadata (`<= MAX_TRANSFER_META` floats).
    pub fn transfer_meta_ptr(&mut self) -> *mut f32 {
        self.transfer_meta.as_mut_ptr()
    }

    /// Audio-thread safe, zero-allocation state transfer between two handles in this module.
    pub fn transfer_state(&mut self, next_handle: u32, prev_handle: u32, meta_len: usize) -> u32 {
        if meta_len > MAX_TRANSFER_META || next_handle == prev_handle {
            return 0;
        }
        let (Some(next_idx), Some(prev_idx)) = (
            next_handle.checked_sub(1).map(|i| i as usize),
            prev_handle.checked_sub(1).map(|i| i as usize),
        ) else {
            return 0;
        };
        if next_idx >= self.slots.len() || prev_idx >= self.slots.len() {
            return 0;
        }
        let (next_opt, prev_opt) = if next_idx < prev_idx {
            let (left, right) = self.slots.split_at_mut(prev_idx);
            (&mut left[next_idx], &mut right[0])
        } else {
            let (left, right) = self.slots.split_at_mut(next_idx);
            (&mut right[0], &mut left[prev_idx])
        };
        let (Some(next_slot), Some(prev_slot)) = (next_opt.as_mut(), prev_opt.as_mut()) else {
            return 0;
        };
        if next_slot.spec.type_id != prev_slot.spec.type_id {
            return 0;
        }
        u32::from(
            next_slot
                .node
                .transfer_state_from(prev_slot.node.as_mut(), &self.transfer_meta[..meta_len]),
        )
    }

    pub fn manifest_json(&self) -> String {
        self.registry.manifest_json().to_string()
    }

    pub fn manifest_len(&self) -> usize {
        self.manifest_json().len()
    }

    /// Copy UTF-8 manifest JSON into `ptr[..cap]`. Returns byte length or `0` on error.
    ///
    /// # Safety
    /// `ptr` must be valid for writes of `cap` bytes.
    pub unsafe fn manifest_copy(&self, ptr: *mut u8, cap: usize) -> usize {
        let json = self.manifest_json();
        if ptr.is_null() || cap < json.len() {
            return 0;
        }
        unsafe { ptr.copy_from_nonoverlapping(json.as_ptr(), json.len()) };
        json.len()
    }

    /// Prepare a node instance and pre-allocate its planar I/O staging buffers.
    /// Returns a 1-based handle, or `0` on failure.
    pub fn create(
        &mut self,
        type_id: &str,
        config_json: &str,
        sample_rate: f32,
        max_frames: usize,
    ) -> u32 {
        if !sample_rate.is_finite()
            || !(8_000.0..=384_000.0).contains(&sample_rate)
            || max_frames == 0
            || max_frames > 8192
        {
            return 0;
        }
        let Some(factory) = self.registry.get(type_id) else {
            return 0;
        };
        let config = if config_json.trim().is_empty() {
            CustomNodeConfig::new()
        } else {
            let Ok(value) = config_json.parse() else {
                return 0;
            };
            let Ok(cfg) = CustomNodeConfig::from_json(&value) else {
                return 0;
            };
            cfg
        };
        let spec = factory.spec().clone();
        let Ok(node) = factory.prepare(&config, sample_rate, max_frames) else {
            return 0;
        };

        let mut in_left = Vec::with_capacity(spec.inputs.len());
        let mut in_right = Vec::with_capacity(spec.inputs.len());
        for port in &spec.inputs {
            let len = match port.signal {
                SignalKind::Partials => PARTIALS_BLOCK_FLOATS,
                SignalKind::Ambisonics => max_frames * FOA_CHANNELS,
                _ => max_frames,
            };
            in_left.push(vec![0.0_f32; len]);
            if port.signal == SignalKind::Audio {
                in_right.push(vec![0.0_f32; max_frames]);
            } else {
                in_right.push(Vec::new());
            }
        }
        let out0_sig = spec.outputs.first().map(|p| p.signal);
        let out0_left = vec![
            0.0_f32;
            match out0_sig {
                Some(SignalKind::Partials) => max_frames.max(PARTIALS_BLOCK_FLOATS),
                Some(SignalKind::Ambisonics) => max_frames * FOA_CHANNELS,
                _ => max_frames,
            }
        ];
        let out0_right = vec![0.0_f32; max_frames];
        let extra_count = spec.outputs.len().saturating_sub(1);
        let mut extra_outputs = Vec::with_capacity(extra_count);
        for port in spec.outputs.iter().skip(1) {
            let len = match port.signal {
                SignalKind::Partials => PARTIALS_BLOCK_FLOATS,
                SignalKind::Ambisonics => max_frames * FOA_CHANNELS,
                _ => max_frames * 2,
            };
            extra_outputs.push(vec![0.0_f32; len]);
        }
        let silence = vec![0.0_f32; max_frames * FOA_CHANNELS];

        let slot = NodeSlot {
            node,
            spec,
            sample_rate,
            max_frames,
            in_left,
            in_right,
            out0_left,
            out0_right,
            extra_outputs,
            silence,
            input_connected_mask: 0,
        };
        for (index, entry) in self.slots.iter_mut().enumerate() {
            if entry.is_none() {
                *entry = Some(slot);
                return (index + 1) as u32;
            }
        }
        self.slots.push(Some(slot));
        self.slots.len() as u32
    }

    pub fn destroy(&mut self, handle: u32) {
        if let Some(index) = handle.checked_sub(1).map(|i| i as usize)
            && let Some(entry) = self.slots.get_mut(index)
        {
            *entry = None;
        }
    }

    fn slot(&self, handle: u32) -> Option<&NodeSlot> {
        let index = handle.checked_sub(1)? as usize;
        self.slots.get(index)?.as_ref()
    }

    fn slot_mut(&mut self, handle: u32) -> Option<&mut NodeSlot> {
        let index = handle.checked_sub(1)? as usize;
        self.slots.get_mut(index)?.as_mut()
    }

    pub fn input_ptr(&mut self, handle: u32, port: usize, channel: usize) -> *mut f32 {
        let Some(slot) = self.slot_mut(handle) else {
            return std::ptr::null_mut();
        };
        if port >= slot.spec.inputs.len() {
            return std::ptr::null_mut();
        }
        let ptr = match (slot.spec.inputs[port].signal, channel) {
            (
                SignalKind::Audio
                | SignalKind::Control
                | SignalKind::Partials
                | SignalKind::Ambisonics,
                0,
            ) => slot.in_left[port].as_mut_ptr(),
            (SignalKind::Audio, 1) => slot.in_right[port].as_mut_ptr(),
            _ => std::ptr::null_mut(),
        };
        if !ptr.is_null() && port < MAX_CUSTOM_PORTS {
            slot.input_connected_mask |= 1u32 << port;
        }
        ptr
    }

    pub fn input_signal(&self, handle: u32, port: usize) -> Option<SignalKind> {
        self.slot(handle)?.spec.inputs.get(port).map(|p| p.signal)
    }

    pub fn output_signal(&self, handle: u32, port: usize) -> Option<SignalKind> {
        self.slot(handle)?.spec.outputs.get(port).map(|p| p.signal)
    }

    pub fn output_ptr(&self, handle: u32, port: usize, channel: usize) -> *const f32 {
        let Some(slot) = self.slot(handle) else {
            return std::ptr::null();
        };
        if port >= slot.spec.outputs.len() {
            return std::ptr::null();
        }
        let signal = slot.spec.outputs[port].signal;
        if port == 0 {
            match (signal, channel) {
                (
                    SignalKind::Audio
                    | SignalKind::Control
                    | SignalKind::Partials
                    | SignalKind::Ambisonics,
                    0,
                ) => slot.out0_left.as_ptr(),
                (SignalKind::Audio, 1) => slot.out0_right.as_ptr(),
                _ => std::ptr::null(),
            }
        } else {
            let extra = &slot.extra_outputs[port - 1];
            match (signal, channel) {
                (
                    SignalKind::Audio
                    | SignalKind::Control
                    | SignalKind::Partials
                    | SignalKind::Ambisonics,
                    0,
                ) => extra.as_ptr(),
                (SignalKind::Audio, 1) => unsafe { extra.as_ptr().add(slot.max_frames) },
                _ => std::ptr::null(),
            }
        }
    }

    pub fn set_input_mask(&mut self, handle: u32, mask: u32) -> u32 {
        let Some(slot) = self.slot_mut(handle) else {
            return 0;
        };
        slot.input_connected_mask = mask;
        1
    }

    pub fn process(&mut self, handle: u32, frames: usize) -> u32 {
        let transport = self.transport;
        let quality_tier = self.quality_tier;
        let Some(slot) = self.slot_mut(handle) else {
            return 0;
        };
        if frames == 0 || frames > slot.max_frames {
            return 0;
        }
        let silence_slice = &slot.silence[..frames];
        let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let mut input_left = [silence_slice; MAX_CUSTOM_PORTS];
        let mut input_right = [silence_slice; MAX_CUSTOM_PORTS];
        let in_count = slot.spec.inputs.len().min(MAX_CUSTOM_PORTS);
        let in_mask = slot.input_connected_mask;
        for port in 0..in_count {
            let sig = slot.spec.inputs[port].signal;
            input_signals[port] = sig;
            let connected = (in_mask & (1u32 << port)) != 0;
            if !connected {
                input_left[port] = match sig {
                    SignalKind::Partials => &EMPTY_PARTIALS_SLICE,
                    SignalKind::Ambisonics => &slot.silence[..frames * FOA_CHANNELS],
                    _ => silence_slice,
                };
                input_right[port] = silence_slice;
                continue;
            }
            input_left[port] = match sig {
                SignalKind::Partials => &slot.in_left[port][..PARTIALS_BLOCK_FLOATS],
                SignalKind::Ambisonics => &slot.in_left[port][..frames * FOA_CHANNELS],
                _ => &slot.in_left[port][..frames],
            };
            input_right[port] = if sig == SignalKind::Audio {
                &slot.in_right[port][..frames]
            } else {
                silence_slice
            };
        }

        let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        let out_count = slot.spec.outputs.len().min(MAX_CUSTOM_PORTS);
        for (signal, output) in output_signals.iter_mut().zip(&slot.spec.outputs) {
            *signal = output.signal;
        }

        let out0_len = if out_count > 0 {
            match output_signals[0] {
                SignalKind::Partials => PARTIALS_BLOCK_FLOATS,
                SignalKind::Ambisonics => frames * FOA_CHANNELS,
                _ => frames,
            }
        } else {
            frames
        };
        slot.out0_left[..out0_len].fill(0.0);
        slot.out0_right[..frames].fill(0.0);
        for (idx, extra) in slot.extra_outputs.iter_mut().enumerate() {
            let sig = output_signals[idx + 1];
            match sig {
                SignalKind::Partials => extra[..PARTIALS_BLOCK_FLOATS].fill(0.0),
                SignalKind::Ambisonics => extra[..frames * FOA_CHANNELS].fill(0.0),
                _ => {
                    extra[..frames].fill(0.0);
                    extra[slot.max_frames..slot.max_frames + frames].fill(0.0);
                }
            }
        }

        let mut ctx = CustomProcessCtx::new(
            frames,
            slot.sample_rate,
            slot.max_frames,
            in_count,
            input_signals,
            input_left,
            input_right,
            out_count,
            output_signals,
            &mut slot.out0_left[..out0_len],
            &mut slot.out0_right[..frames],
            &mut slot.extra_outputs,
        )
        .with_input_connected_mask(in_mask)
        .with_transport(transport)
        .with_quality_tier(quality_tier);
        slot.node.process(&mut ctx);
        1
    }

    pub fn latency(&self, handle: u32) -> u32 {
        self.slot(handle)
            .map_or(0, |slot| slot.node.latency_samples() as u32)
    }

    /// Returns `u32::MAX` for infinite tail (`None`), otherwise finite tail samples.
    pub fn tail(&self, handle: u32) -> u32 {
        self.slot(handle)
            .and_then(|slot| slot.node.tail_samples())
            .unwrap_or(u32::MAX)
    }

    #[inline]
    pub fn set_quality_tier(&mut self, tier: u32) {
        self.quality_tier = tier.min(2) as u8;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_transport(
        &mut self,
        playing: u32,
        tempo_bpm: f64,
        ppq_position: f64,
        bar_start_ppq: f64,
        time_sig_num: u32,
        time_sig_den: u32,
        valid: u32,
    ) {
        self.transport = TransportState {
            playing: playing != 0,
            tempo_bpm: if tempo_bpm.is_finite() && tempo_bpm > 0.0 {
                tempo_bpm
            } else {
                120.0
            },
            ppq_position: if ppq_position.is_finite() {
                ppq_position
            } else {
                0.0
            },
            bar_start_ppq: if bar_start_ppq.is_finite() {
                bar_start_ppq
            } else {
                0.0
            },
            time_sig_num: time_sig_num.clamp(1, u16::MAX as u32) as u16,
            time_sig_den: time_sig_den.clamp(1, u16::MAX as u32) as u16,
            valid: valid != 0,
        };
    }

    pub fn set_parameter(&mut self, handle: u32, id: u32, value: f32) -> u32 {
        let Some(slot) = self.slot_mut(handle) else {
            return 0;
        };
        u32::from(slot.node.set_parameter(id, value))
    }

    pub fn set_parameter_stereo(&mut self, handle: u32, id: u32, left: f32, right: f32) -> u32 {
        let Some(slot) = self.slot_mut(handle) else {
            return 0;
        };
        u32::from(slot.node.set_parameter_stereo(id, left, right))
    }

    pub fn parameter_target(&self, handle: u32, id: u32) -> f32 {
        self.slot(handle)
            .and_then(|slot| slot.node.parameter_target(id))
            .unwrap_or(f32::NAN)
    }

    pub fn send_event(
        &mut self,
        handle: u32,
        kind: u32,
        a: u32,
        b: u32,
        c: u32,
        value: f32,
    ) -> u32 {
        let Some(slot) = self.slot_mut(handle) else {
            return 0;
        };
        let Some(event) = decode_event(kind, a, b, c, value) else {
            return 0;
        };
        slot.node.send_event(event);
        1
    }

    /// Drain MIDI events emitted by `handle` into the inline `midi_out_words` staging buffer.
    /// Returns the number of events written (6 u32 words per event: `[port, kind, a, b, c, value_bits]`).
    pub fn drain_midi(&mut self, handle: u32, max_events: usize) -> usize {
        let cap = max_events.min(MAX_MIDI_OUT_EVENTS);
        if cap == 0 {
            return 0;
        }
        let Some(index) = handle.checked_sub(1).map(|i| i as usize) else {
            return 0;
        };
        let Some(Some(slot)) = self.slots.get_mut(index) else {
            return 0;
        };
        let mut events = [(0usize, 0usize, EventKind::AllNotesOff); MAX_MIDI_OUT_EVENTS];
        let count = slot
            .node
            .drain_midi_output_timed(&mut events[..cap])
            .min(cap);
        for (i, &(port, offset, ev)) in events[..count].iter().enumerate() {
            self.midi_out_offsets[i] = offset as u32;
            let (kind, a, b, c, value) = encode_event(ev);
            let base = i * MIDI_OUT_WORDS_PER_EVENT;
            self.midi_out_words[base] = port as u32;
            self.midi_out_words[base + 1] = kind;
            self.midi_out_words[base + 2] = a;
            self.midi_out_words[base + 3] = b;
            self.midi_out_words[base + 4] = c;
            self.midi_out_words[base + 5] = value.to_bits();
        }
        count
    }

    /// One sample offset per event in the last drain. The v1 six-word payload
    /// and its stride stay unchanged for readers that do not use timing.
    pub fn midi_out_offsets_ptr(&self) -> *const u32 {
        self.midi_out_offsets.as_ptr()
    }

    pub fn midi_out_ptr(&self) -> *const u32 {
        self.midi_out_words.as_ptr()
    }

    pub fn reset(&mut self, handle: u32) {
        if let Some(slot) = self.slot_mut(handle) {
            slot.node.reset();
        }
    }

    pub fn meter(&self, handle: u32, band: usize) -> f32 {
        self.slot(handle)
            .and_then(|slot| slot.node.meter(band))
            .unwrap_or(f32::NAN)
    }
}

pub fn encode_event(event: EventKind) -> (u32, u32, u32, u32, f32) {
    match event {
        EventKind::NoteOn {
            channel,
            note,
            velocity,
        } => (
            0,
            u32::from(channel),
            u32::from(note),
            u32::from(velocity),
            0.0,
        ),
        EventKind::NoteOff { channel, note } => (1, u32::from(channel), u32::from(note), 0, 0.0),
        EventKind::AllNotesOff => (2, 0, 0, 0, 0.0),
        EventKind::NoteOnId {
            channel,
            note,
            note_id,
            velocity,
        } => (
            9,
            u32::from(channel),
            u32::from(note),
            note_id as u32,
            velocity,
        ),
        EventKind::NoteOffId {
            channel,
            note,
            note_id,
        } => (10, u32::from(channel), u32::from(note), note_id as u32, 0.0),
        EventKind::Panic => (11, 0, 0, 0, 0.0),
        EventKind::PitchBend { channel, value } => {
            (3, u32::from(channel), u32::from(value), 0, 0.0)
        }
        EventKind::ControlChange {
            channel,
            controller,
            value,
        } => (
            4,
            u32::from(channel),
            u32::from(controller),
            u32::from(value),
            0.0,
        ),
        EventKind::Control { index, value } => (5, u32::from(index), 0, 0, value),
        EventKind::ChannelPressure { channel, pressure } => {
            (6, u32::from(channel), u32::from(pressure), 0, 0.0)
        }
        EventKind::PolyPressure {
            channel,
            note,
            pressure,
        } => (
            7,
            u32::from(channel),
            u32::from(note),
            u32::from(pressure),
            0.0,
        ),
        // Extension tag 12 keeps all v1 fields and tags unchanged. The
        // address is two bytes. IDs travel in integer lanes, never as f32.
        EventKind::NoteExpressionId {
            channel,
            note,
            note_id,
            expression_id,
            value,
        } => (
            12,
            u32::from(channel) | (u32::from(note) << 8),
            expression_id,
            note_id as u32,
            value as f32,
        ),
        EventKind::NoteExpression {
            channel,
            note,
            expression_id,
            value,
        } => (
            8,
            u32::from(channel),
            u32::from(note),
            expression_id,
            value as f32,
        ),
    }
}

pub fn decode_event(kind: u32, a: u32, b: u32, c: u32, value: f32) -> Option<EventKind> {
    match kind {
        0 => Some(EventKind::NoteOn {
            channel: u8::try_from(a).ok()?,
            note: u8::try_from(b).ok()?,
            velocity: u8::try_from(c).ok()?,
        }),
        1 => Some(EventKind::NoteOff {
            channel: u8::try_from(a).ok()?,
            note: u8::try_from(b).ok()?,
        }),
        2 => Some(EventKind::AllNotesOff),
        9 if value.is_finite() && (0.0..=1.0).contains(&value) => Some(EventKind::NoteOnId {
            channel: u8::try_from(a).ok()?,
            note: u8::try_from(b).ok()?,
            note_id: c as i32,
            velocity: value,
        }),
        10 => Some(EventKind::NoteOffId {
            channel: u8::try_from(a).ok()?,
            note: u8::try_from(b).ok()?,
            note_id: c as i32,
        }),
        11 => Some(EventKind::Panic),
        12 if a <= u32::from(u16::MAX) => {
            let event = EventKind::NoteExpressionId {
                channel: a as u8,
                note: (a >> 8) as u8,
                note_id: c as i32,
                expression_id: b,
                value: f64::from(value),
            };
            event.is_valid().then_some(event)
        }
        3 => Some(EventKind::PitchBend {
            channel: u8::try_from(a).ok()?,
            value: u16::try_from(b).ok()?,
        }),
        4 => Some(EventKind::ControlChange {
            channel: u8::try_from(a).ok()?,
            controller: u8::try_from(b).ok()?,
            value: u8::try_from(c).ok()?,
        }),
        5 if value.is_finite() => Some(EventKind::Control {
            index: u8::try_from(a).ok()?,
            value,
        }),
        6 => Some(EventKind::ChannelPressure {
            channel: u8::try_from(a).ok()?,
            pressure: u8::try_from(b).ok()?,
        }),
        7 => Some(EventKind::PolyPressure {
            channel: u8::try_from(a).ok()?,
            note: u8::try_from(b).ok()?,
            pressure: u8::try_from(c).ok()?,
        }),
        8 if value.is_finite() => Some(EventKind::NoteExpression {
            channel: u8::try_from(a).ok()?,
            note: u8::try_from(b).ok()?,
            expression_id: c,
            value: f64::from(value),
        }),
        _ => None,
    }
}

/// Internal helper invoked by [`crate::export_node_module!`] to borrow a thread-local [`ModuleHost`].
pub fn with_host<R>(
    cell: &'static std::thread::LocalKey<RefCell<ModuleHost>>,
    register: impl FnOnce(&mut NodeRegistry),
    f: impl FnOnce(&mut ModuleHost) -> R,
) -> R {
    cell.with_borrow_mut(|host| {
        host.ensure_init(register);
        f(host)
    })
}

/// Export one or more [`CustomNodeFactory`] constructors as a dynamically loadable
/// `manifold-node-v1` Wasm (or C-ABI) node module.
///
/// ```ignore
/// manifold_core::export_node_module!(factory);
/// // Or a multi-node pack:
/// manifold_core::export_node_module!(node_a::factory, node_b::factory);
/// ```
#[macro_export]
macro_rules! export_node_module {
    ($($factory:expr),+ $(,)?) => {
        #[cfg(target_arch = "wasm32")]
        mod __manifold_node_v1_exports {
            use super::*;
            use std::cell::RefCell;
            use $crate::custom_node::NodeRegistry;
            use $crate::node_abi::{ModuleHost, NODE_ABI_VERSION, with_host};

            thread_local! {
                static HOST: RefCell<ModuleHost> = const { RefCell::new(ModuleHost::new_uninit()) };
            }

            fn init(registry: &mut NodeRegistry) {
                $(
                    let _ = registry.register($factory());
                )+
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_abi_version() -> u32 {
                NODE_ABI_VERSION
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_buffer(len: usize) -> *mut u8 {
                with_host(&HOST, init, |host| host.buffer_ptr(len))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_manifest_len() -> usize {
                with_host(&HOST, init, |host| host.manifest_len())
            }

            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn manifold_node_manifest_copy(ptr: *mut u8, cap: usize) -> usize {
                with_host(&HOST, init, |host| unsafe { host.manifest_copy(ptr, cap) })
            }

            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn manifold_node_create(
                type_ptr: *const u8,
                type_len: usize,
                cfg_ptr: *const u8,
                cfg_len: usize,
                sample_rate: f32,
                max_frames: usize,
            ) -> u32 {
                if type_ptr.is_null() || (cfg_len > 0 && cfg_ptr.is_null()) {
                    return 0;
                }
                let type_bytes = unsafe { std::slice::from_raw_parts(type_ptr, type_len) };
                let cfg_bytes = if cfg_len == 0 {
                    &[][..]
                } else {
                    unsafe { std::slice::from_raw_parts(cfg_ptr, cfg_len) }
                };
                let (Ok(type_id), Ok(cfg_json)) = (
                    std::str::from_utf8(type_bytes),
                    std::str::from_utf8(cfg_bytes),
                ) else {
                    return 0;
                };
                let type_owned = type_id.to_owned();
                let cfg_owned = cfg_json.to_owned();
                with_host(&HOST, init, |host| {
                    host.create(&type_owned, &cfg_owned, sample_rate, max_frames)
                })
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_destroy(handle: u32) {
                with_host(&HOST, init, |host| host.destroy(handle))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_input_ptr(handle: u32, port: usize, channel: usize) -> *mut f32 {
                with_host(&HOST, init, |host| host.input_ptr(handle, port, channel))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_output_ptr(handle: u32, port: usize, channel: usize) -> *const f32 {
                with_host(&HOST, init, |host| host.output_ptr(handle, port, channel))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_set_input_mask(handle: u32, mask: u32) -> u32 {
                with_host(&HOST, init, |host| host.set_input_mask(handle, mask))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_process(handle: u32, frames: usize) -> u32 {
                with_host(&HOST, init, |host| host.process(handle, frames))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_set_parameter(handle: u32, id: u32, value: f32) -> u32 {
                with_host(&HOST, init, |host| host.set_parameter(handle, id, value))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_set_parameter_stereo(
                handle: u32,
                id: u32,
                left: f32,
                right: f32,
            ) -> u32 {
                with_host(&HOST, init, |host| host.set_parameter_stereo(handle, id, left, right))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_parameter_target(handle: u32, id: u32) -> f32 {
                with_host(&HOST, init, |host| host.parameter_target(handle, id))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_send_event(
                handle: u32,
                kind: u32,
                a: u32,
                b: u32,
                c: u32,
                value: f32,
            ) -> u32 {
                with_host(&HOST, init, |host| host.send_event(handle, kind, a, b, c, value))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_reset(handle: u32) {
                with_host(&HOST, init, |host| host.reset(handle))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_meter(handle: u32, band: usize) -> f32 {
                with_host(&HOST, init, |host| host.meter(handle, band))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_latency(handle: u32) -> u32 {
                with_host(&HOST, init, |host| host.latency(handle))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_tail(handle: u32) -> u32 {
                with_host(&HOST, init, |host| host.tail(handle))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_drain_midi(handle: u32, max_events: usize) -> usize {
                with_host(&HOST, init, |host| host.drain_midi(handle, max_events))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_midi_out_offsets_ptr() -> *const u32 {
                with_host(&HOST, init, |host| host.midi_out_offsets_ptr())
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_midi_out_ptr() -> *const u32 {
                with_host(&HOST, init, |host| host.midi_out_ptr())
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_set_quality_tier(tier: u32) {
                with_host(&HOST, init, |host| host.set_quality_tier(tier))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_set_transport(
                playing: u32,
                tempo_bpm: f64,
                ppq_position: f64,
                bar_start_ppq: f64,
                time_sig_num: u32,
                time_sig_den: u32,
                valid: u32,
            ) {
                with_host(&HOST, init, |host| {
                    host.set_transport(
                        playing,
                        tempo_bpm,
                        ppq_position,
                        bar_start_ppq,
                        time_sig_num,
                        time_sig_den,
                        valid,
                    )
                })
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_resource_buffer(len: usize) -> *mut f32 {
                with_host(&HOST, init, |host| host.resource_buffer(len))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_receive_resource(
                handle: u32,
                slot: u32,
                kind: u32,
                meta_len: usize,
                data_len: usize,
            ) -> u32 {
                with_host(&HOST, init, |host| {
                    host.receive_resource(handle, slot, kind, meta_len, data_len)
                })
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_apply_command(handle: u32, opcode: u32, args_len: usize) -> u32 {
                with_host(&HOST, init, |host| host.apply_command(handle, opcode, args_len))
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_export_resource(
                handle: u32,
                slot: u32,
                kind: u32,
                offset: u32,
                max_meta: usize,
                max_data: usize,
            ) -> u32 {
                with_host(&HOST, init, |host| {
                    host.export_resource(handle, slot, kind, offset, max_meta, max_data)
                })
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_export_meta_len() -> usize {
                with_host(&HOST, init, |host| host.export_meta_len())
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_export_data_len() -> usize {
                with_host(&HOST, init, |host| host.export_data_len())
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_export_ptr() -> *const f32 {
                with_host(&HOST, init, |host| host.export_ptr())
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_transfer_meta_ptr() -> *mut f32 {
                with_host(&HOST, init, |host| host.transfer_meta_ptr())
            }

            #[unsafe(no_mangle)]
            pub extern "C" fn manifold_node_transfer_state(
                next_handle: u32,
                prev_handle: u32,
                meta_len: usize,
            ) -> u32 {
                with_host(&HOST, init, |host| {
                    host.transfer_state(next_handle, prev_handle, meta_len)
                })
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GraphError;
    use crate::custom_node::{CustomParamSpec, CustomPortSpec};

    struct GainNode {
        gain: f32,
        peak: f32,
    }

    // A stateful node: holds an uploaded PCM table and plays it as a DC offset.
    struct TableNode {
        table: Vec<f32>,
        offset: usize,
    }

    impl CustomNode for TableNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let frames = ctx.frames();
            let [out_l, out_r] = ctx.output_audio(0).unwrap();
            for i in 0..frames {
                let v = self.table.get(self.offset + i).copied().unwrap_or(0.0);
                out_l[i] = v;
                out_r[i] = v;
            }
        }
        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            false
        }
        fn parameter_target(&self, _id: u32) -> Option<f32> {
            None
        }
        fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
            if slot != 0
                || kind != crate::resource::STEREO_PCM
                || meta.len() != 1
                || !data.len().is_multiple_of(2)
            {
                return false;
            }
            self.table = data[..data.len() / 2].to_vec();
            true
        }
        fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
            match (opcode, args) {
                (1, [offset]) if *offset >= 0.0 => {
                    self.offset = *offset as usize;
                    true
                }
                _ => false,
            }
        }
        fn export_resource(
            &self,
            slot: u32,
            kind: u32,
            offset: u32,
            meta_out: &mut [f32],
            data_out: &mut [f32],
        ) -> Option<(usize, usize)> {
            if slot != 0 || kind != crate::resource::STEREO_PCM {
                return None;
            }
            if meta_out.is_empty() && data_out.is_empty() {
                return Some((1, self.table.len()));
            }
            let start = (offset as usize).min(self.table.len());
            let avail = &self.table[start..];
            let count = avail.len().min(data_out.len());
            if !meta_out.is_empty() {
                meta_out[0] = self.table.len() as f32;
            }
            data_out[..count].copy_from_slice(&avail[..count]);
            Some((usize::from(!meta_out.is_empty()), count))
        }
        fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, meta: &[f32]) -> bool {
            let Some(prev) = previous
                .as_any_mut()
                .and_then(|any| any.downcast_mut::<Self>())
            else {
                return false;
            };
            std::mem::swap(&mut self.table, &mut prev.table);
            self.offset = meta.first().map_or(prev.offset, |v| *v as usize);
            true
        }
        fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
            Some(self)
        }
    }

    struct TableFactory(CustomNodeSpec);
    impl CustomNodeFactory for TableFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }
        fn prepare(
            &self,
            _c: &CustomNodeConfig,
            _sr: f32,
            _mf: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(TableNode {
                table: Vec::new(),
                offset: 0,
            }))
        }
    }

    impl CustomNode for GainNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let frames = ctx.frames();
            let [in_l, in_r] = ctx.input_audio(0).unwrap();
            let [out_l, out_r] = ctx.output_audio(0).unwrap();
            let mut peak = 0.0_f32;
            for i in 0..frames {
                out_l[i] = in_l[i] * self.gain;
                out_r[i] = in_r[i] * self.gain;
                peak = peak.max(out_l[i].abs()).max(out_r[i].abs());
            }
            self.peak = peak;
        }

        fn set_parameter(&mut self, id: u32, value: f32) -> bool {
            if id == 0 && value.is_finite() && (0.0..=4.0).contains(&value) {
                self.gain = value;
                true
            } else {
                false
            }
        }

        fn parameter_target(&self, id: u32) -> Option<f32> {
            (id == 0).then_some(self.gain)
        }

        fn meter(&self, band: usize) -> Option<f32> {
            (band == 0).then_some(self.peak)
        }

        fn reset(&mut self) {
            self.peak = 0.0;
        }
    }

    struct GainFactory(CustomNodeSpec);

    impl CustomNodeFactory for GainFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }

        fn prepare(
            &self,
            config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(GainNode {
                gain: config.get_f32("gain").unwrap_or(1.0),
                peak: 0.0,
            }))
        }
    }

    fn gain_factory() -> GainFactory {
        GainFactory(CustomNodeSpec {
            type_id: "acme/gain".into(),
            display_name: "Gain".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(
                0, "gain", "Gain", 0.0, 4.0, 1.0, "x",
            )],
        })
    }

    #[test]
    fn stateful_node_receives_pcm_and_commands_through_resource_port() {
        let mut host = ModuleHost::new();
        assert!(host.register(TableFactory(CustomNodeSpec {
            type_id: "acme/table".into(),
            display_name: "Table".into(),
            version: "0.1.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        })));
        assert!(host.register(gain_factory()));
        let table = host.create("acme/table", "{}", 48_000.0, 4);
        let gain = host.create("acme/gain", "{}", 48_000.0, 4);

        // meta [rate] + planar stereo [L0..L5, R0..R5]
        let payload = [
            44_100.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 9.0, 9.0, 9.0, 9.0, 9.0, 9.0,
        ];
        let ptr = host.resource_buffer(payload.len());
        unsafe { std::slice::from_raw_parts_mut(ptr, payload.len()).copy_from_slice(&payload) };
        assert_eq!(
            host.receive_resource(table, 0, crate::resource::STEREO_PCM, 1, 12),
            1
        );
        // Nodes without a resource port reject uploads instead of breaking.
        assert_eq!(
            host.receive_resource(gain, 0, crate::resource::STEREO_PCM, 1, 12),
            0
        );
        // Out-of-range lengths are rejected before reaching the node.
        assert_eq!(
            host.receive_resource(table, 0, crate::resource::STEREO_PCM, 1, 9999),
            0
        );

        unsafe { *host.resource_buffer(1) = 2.0 };
        assert_eq!(host.apply_command(table, 1, 1), 1);
        assert_eq!(host.apply_command(gain, 1, 1), 0);
        assert_eq!(host.process(table, 4), 1);
        let out = unsafe { std::slice::from_raw_parts(host.output_ptr(table, 0, 0), 4) };
        assert_eq!(out, &[0.3, 0.4, 0.5, 0.6]);

        // Probe & export resource back out through the generic port.
        assert_eq!(
            host.export_resource(table, 0, crate::resource::STEREO_PCM, 0, 0, 0),
            1
        );
        assert_eq!((host.export_meta_len(), host.export_data_len()), (1, 6));
        assert_eq!(
            host.export_resource(table, 0, crate::resource::STEREO_PCM, 2, 1, 4),
            1
        );
        let exported = unsafe { std::slice::from_raw_parts(host.export_ptr(), 5) };
        assert_eq!(exported, &[6.0, 0.3, 0.4, 0.5, 0.6]);

        // Zero-alloc state transfer between sibling instances of the same type.
        let table2 = host.create("acme/table", "{}", 48_000.0, 4);
        unsafe { *host.transfer_meta_ptr() = 1.0 };
        assert_eq!(host.transfer_state(table2, table, 1), 1);
        // Cross-type transfer is rejected.
        assert_eq!(host.transfer_state(table2, gain, 0), 0);
        assert_eq!(host.process(table2, 4), 1);
        let out2 = unsafe { std::slice::from_raw_parts(host.output_ptr(table2, 0, 0), 4) };
        assert_eq!(out2, &[0.2, 0.3, 0.4, 0.5]);
    }

    #[test]
    fn module_host_runs_full_node_lifecycle_via_c_abi_buffers() {
        let mut host = ModuleHost::new();
        assert!(host.register(gain_factory()));
        assert!(host.manifest_json().contains("acme/gain"));

        let handle = host.create("acme/gain", r#"{"gain": 2.0}"#, 48_000.0, 64);
        assert_ne!(handle, 0);
        assert_eq!(host.parameter_target(handle, 0), 2.0);

        let in_l = host.input_ptr(handle, 0, 0);
        let in_r = host.input_ptr(handle, 0, 1);
        assert!(!in_l.is_null() && !in_r.is_null());
        unsafe {
            std::slice::from_raw_parts_mut(in_l, 8).fill(0.25);
            std::slice::from_raw_parts_mut(in_r, 8).fill(-0.125);
        }
        assert_eq!(host.process(handle, 8), 1);

        let out_l = unsafe { std::slice::from_raw_parts(host.output_ptr(handle, 0, 0), 8) };
        let out_r = unsafe { std::slice::from_raw_parts(host.output_ptr(handle, 0, 1), 8) };
        assert!(out_l.iter().all(|&s| (s - 0.5).abs() < 1e-6));
        assert!(out_r.iter().all(|&s| (s + 0.25).abs() < 1e-6));
        assert!((host.meter(handle, 0) - 0.5).abs() < 1e-6);

        assert_eq!(host.set_parameter(handle, 0, 3.0), 1);
        assert_eq!(host.set_parameter(handle, 0, 99.0), 0);
        host.reset(handle);
        assert_eq!(host.meter(handle, 0), 0.0);
        assert_eq!(host.parameter_target(handle, 0), 3.0);

        host.destroy(handle);
        assert_eq!(host.process(handle, 8), 0);
    }

    #[test]
    fn staging_buffers_reject_oversized_requests_without_growing() {
        let mut host = ModuleHost::new();

        let byte_ptr = host.buffer_ptr(16);
        assert!(!byte_ptr.is_null());
        unsafe { std::slice::from_raw_parts_mut(byte_ptr, 16).fill(0x5a) };
        assert!(host.staging[..16].iter().all(|&b| b == 0x5a));
        let byte_cap = host.staging.capacity();
        assert!(host.buffer_ptr(MAX_STAGING_BYTES + 1).is_null());
        assert!(host.buffer_ptr(usize::MAX).is_null());
        assert_eq!(host.staging.len(), 16);
        assert_eq!(host.staging.capacity(), byte_cap);

        let float_ptr = host.resource_buffer(8);
        assert!(!float_ptr.is_null());
        unsafe { std::slice::from_raw_parts_mut(float_ptr, 8).fill(1.25) };
        assert!(host.resource_staging[..8].iter().all(|&f| f == 1.25));
        let float_cap = host.resource_staging.capacity();
        assert!(
            host.resource_buffer(MAX_RESOURCE_STAGING_FLOATS + 1)
                .is_null()
        );
        assert!(host.resource_buffer(usize::MAX).is_null());
        // Documented 10-minute 48 kHz stereo PCM + metadata stays within the shared cap.
        const {
            assert!(48_000 * 600 * 2 + 16 <= MAX_RESOURCE_STAGING_FLOATS);
        }
        assert_eq!(host.resource_staging.len(), 8);
        assert_eq!(host.resource_staging.capacity(), float_cap);
    }

    #[test]
    fn zero_length_resource_buffer_is_aligned_non_null_without_allocating() {
        let mut host = ModuleHost::new();
        let ptr = host.resource_buffer(0);
        assert!(!ptr.is_null());
        assert!(ptr.is_aligned());
        assert_eq!(host.resource_staging.len(), 0);
        assert_eq!(host.resource_staging.capacity(), 0);
    }
}
