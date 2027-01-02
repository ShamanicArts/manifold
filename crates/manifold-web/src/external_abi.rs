//! Dynamic `manifold-node-v1` external module adapter for `manifold-web`.
//!
//! Allows the core `manifold.wasm` runtime to load and execute standalone
//! `.wasm` node modules (official packs or user-authored custom Rust nodes)
//! through the standard [`CustomNode`] / [`CustomNodeFactory`] port without
//! rebuilding `manifold.wasm`.

use manifold_core::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomProcessCtx,
    MAX_CUSTOM_PORTS, NodeCapabilities,
};
use manifold_core::events::EventKind;
use manifold_core::graph::{GraphError, SignalKind};
use manifold_core::node_abi::encode_event;
use serde_json::Value;
use std::cell::Cell;

use crate::ffi_guard;

/// Maximum parameter updates buffered on a [`DynamicWasmNode`] before flushing
/// in one batched `ext_process_with_params` FFI crossing (zero RT allocations).
pub(crate) const MAX_BATCHED_PARAMS: usize = 32;

/// Packed 16-byte parameter update record passed in core linear memory to
/// `manifold_ext::ext_process_with_params`.
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct PendingParam {
    pub(crate) id: u32,
    /// `0` = mono (`left`), `1` = stereo (`left`, `right`).
    pub(crate) flags: u32,
    pub(crate) left: f32,
    pub(crate) right: f32,
}

impl PendingParam {
    const EMPTY: Self = Self {
        id: 0,
        flags: 0,
        left: 0.0,
        right: 0.0,
    };
}

#[derive(Clone, Copy)]
struct ParamSpecEntry {
    id: u32,
    min: f32,
    max: f32,
    discrete: bool,
}

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "manifold_ext")]
unsafe extern "C" {
    fn ext_create(
        type_ptr: *const u8,
        type_len: usize,
        cfg_ptr: *const u8,
        cfg_len: usize,
        sample_rate: f32,
        max_frames: usize,
    ) -> u32;
    fn ext_destroy(handle: u32);
    fn ext_process(
        handle: u32,
        frames: usize,
        in_ptrs: *const u32,
        in_ports: usize,
        out_ptrs: *const u32,
        out_ports: usize,
    );
    fn ext_process_with_params(
        handle: u32,
        frames: usize,
        in_ptrs: *const u32,
        in_ports: usize,
        out_ptrs: *const u32,
        out_ports: usize,
        param_buf: *const PendingParam,
        param_count: usize,
    );
    fn ext_set_parameter(handle: u32, id: u32, value: f32) -> u32;
    fn ext_set_parameter_stereo(handle: u32, id: u32, left: f32, right: f32) -> u32;
    fn ext_parameter_target(handle: u32, id: u32) -> f32;
    fn ext_send_event(handle: u32, kind: u32, a: u32, b: u32, c: u32, value: f32);
    fn ext_reset(handle: u32);
    fn ext_meter(handle: u32, band: u32) -> f32;
    fn ext_latency(handle: u32) -> u32;
    fn ext_tail(handle: u32) -> u32;
    fn ext_set_quality_tier(handle: u32, tier: u32);
    fn ext_set_transport(
        handle: u32,
        playing: u32,
        tempo_bpm: f64,
        ppq_position: f64,
        bar_start_ppq: f64,
        time_sig_num: u32,
        time_sig_den: u32,
        valid: u32,
    );
    fn ext_receive_resource(
        handle: u32,
        slot: u32,
        kind: u32,
        meta_ptr: *const f32,
        meta_len: usize,
        data_ptr: *const f32,
        data_len: usize,
    ) -> u32;
    fn ext_apply_command(handle: u32, opcode: u32, args_ptr: *const f32, args_len: usize) -> u32;
    fn ext_export_resource(
        handle: u32,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_ptr: *mut f32,
        meta_cap: usize,
        data_ptr: *mut f32,
        data_cap: usize,
        out_lens_ptr: *mut u32,
    ) -> u32;
    fn ext_transfer_state(
        next_handle: u32,
        prev_handle: u32,
        meta_ptr: *const f32,
        meta_len: usize,
    ) -> u32;
    fn ext_drain_midi(
        handle: u32,
        out_words: *mut u32,
        max_events: usize,
        offsets: *mut u32,
    ) -> usize;
}

// Native fallback bridge (allows full native unit tests via ModuleHost).
// Both wasm32 runtimes (`manifold.wasm` and shared-memory `manifold-prepared.wasm`)
// import the real `manifold_ext` host bridge; in prepared mode the compiler Worker
// and the AudioWorklet each provide their own bridge over the same handle space.
#[cfg(not(target_arch = "wasm32"))]
mod native_bridge {
    use super::PendingParam;
    use manifold_core::node_abi::ModuleHost;
    #[cfg(test)]
    use std::cell::Cell;
    use std::cell::RefCell;

    thread_local! {
        pub(super) static NATIVE_HOST: RefCell<ModuleHost> = RefCell::new(ModuleHost::new());
        #[cfg(test)]
        pub(super) static QUALITY_TIER_CALLS: Cell<usize> = const { Cell::new(0) };
        #[cfg(test)]
        pub(super) static EXT_SET_PARAM_CALLS: Cell<usize> = const { Cell::new(0) };
        #[cfg(test)]
        pub(super) static EXT_SET_PARAM_STEREO_CALLS: Cell<usize> = const { Cell::new(0) };
        #[cfg(test)]
        pub(super) static EXT_PROCESS_CALLS: Cell<usize> = const { Cell::new(0) };
        #[cfg(test)]
        pub(super) static EXT_PROCESS_WITH_PARAMS_CALLS: Cell<usize> = const { Cell::new(0) };
        #[cfg(test)]
        pub(super) static EXT_BATCHED_PARAM_ITEMS: Cell<usize> = const { Cell::new(0) };
    }

    #[cfg(test)]
    pub(super) fn reset_ffi_counters() {
        EXT_SET_PARAM_CALLS.set(0);
        EXT_SET_PARAM_STEREO_CALLS.set(0);
        EXT_PROCESS_CALLS.set(0);
        EXT_PROCESS_WITH_PARAMS_CALLS.set(0);
        EXT_BATCHED_PARAM_ITEMS.set(0);
    }

    pub(super) unsafe fn ext_create(
        type_ptr: *const u8,
        type_len: usize,
        cfg_ptr: *const u8,
        cfg_len: usize,
        sample_rate: f32,
        max_frames: usize,
    ) -> u32 {
        if type_len > 0 && type_ptr.is_null() {
            return 0;
        }
        if cfg_len > 0 && cfg_ptr.is_null() {
            return 0;
        }
        let type_bytes = if type_len == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(type_ptr, type_len) }
        };
        let cfg_bytes = if cfg_len == 0 {
            b"{}".as_slice()
        } else {
            unsafe { std::slice::from_raw_parts(cfg_ptr, cfg_len) }
        };
        let type_id = std::str::from_utf8(type_bytes).unwrap_or("");
        let cfg = std::str::from_utf8(cfg_bytes).unwrap_or("{}");
        NATIVE_HOST.with_borrow_mut(|h| h.create(type_id, cfg, sample_rate, max_frames))
    }

    pub(super) unsafe fn ext_destroy(handle: u32) {
        NATIVE_HOST.with_borrow_mut(|h| h.destroy(handle));
    }

    unsafe fn process_native_locked(
        h: &mut ModuleHost,
        handle: u32,
        frames: usize,
        in_ptrs: *const usize,
        in_ports: usize,
        out_ptrs: *const usize,
        out_ports: usize,
    ) {
        let Some(in_len) = in_ports.checked_mul(2) else {
            return;
        };
        if in_len > 0 && in_ptrs.is_null() {
            return;
        }
        let in_slice = if in_len == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(in_ptrs, in_len) }
        };
        let mut in_mask = 0u32;
        for port in 0..in_ports {
            let copy_len = match h.input_signal(handle, port) {
                Some(manifold_core::graph::SignalKind::Partials) => {
                    manifold_core::PARTIALS_BLOCK_FLOATS
                }
                Some(manifold_core::graph::SignalKind::Ambisonics) => {
                    frames * manifold_core::FOA_CHANNELS
                }
                _ => frames,
            };
            for ch in 0..2 {
                let src_addr = in_slice[port * 2 + ch];
                if src_addr == 0 {
                    continue;
                }
                in_mask |= 1u32 << port;
                let dst = h.input_ptr(handle, port, ch);
                if !dst.is_null() {
                    unsafe {
                        std::ptr::copy_nonoverlapping(src_addr as *const f32, dst, copy_len);
                    }
                }
            }
        }
        h.set_input_mask(handle, in_mask);
        if h.process(handle, frames) != 1 {
            return;
        }
        let Some(out_len) = out_ports.checked_mul(2) else {
            return;
        };
        if out_len > 0 && out_ptrs.is_null() {
            return;
        }
        let out_slice = if out_len == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(out_ptrs, out_len) }
        };
        for port in 0..out_ports {
            let copy_len = match h.output_signal(handle, port) {
                Some(manifold_core::graph::SignalKind::Partials) => {
                    manifold_core::PARTIALS_BLOCK_FLOATS
                }
                Some(manifold_core::graph::SignalKind::Ambisonics) => {
                    frames * manifold_core::FOA_CHANNELS
                }
                _ => frames,
            };
            for ch in 0..2 {
                let dst_addr = out_slice[port * 2 + ch];
                if dst_addr == 0 {
                    continue;
                }
                let src = h.output_ptr(handle, port, ch);
                if !src.is_null() {
                    unsafe {
                        std::ptr::copy_nonoverlapping(src, dst_addr as *mut f32, copy_len);
                    }
                }
            }
        }
    }

    pub(super) unsafe fn ext_process(
        handle: u32,
        frames: usize,
        in_ptrs: *const usize,
        in_ports: usize,
        out_ptrs: *const usize,
        out_ports: usize,
    ) {
        #[cfg(test)]
        EXT_PROCESS_CALLS.set(EXT_PROCESS_CALLS.get() + 1);
        NATIVE_HOST.with_borrow_mut(|h| unsafe {
            process_native_locked(h, handle, frames, in_ptrs, in_ports, out_ptrs, out_ports);
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn ext_process_with_params(
        handle: u32,
        frames: usize,
        in_ptrs: *const usize,
        in_ports: usize,
        out_ptrs: *const usize,
        out_ports: usize,
        param_buf: *const PendingParam,
        param_count: usize,
    ) {
        #[cfg(test)]
        {
            EXT_PROCESS_WITH_PARAMS_CALLS.set(EXT_PROCESS_WITH_PARAMS_CALLS.get() + 1);
            EXT_BATCHED_PARAM_ITEMS.set(EXT_BATCHED_PARAM_ITEMS.get() + param_count);
        }
        NATIVE_HOST.with_borrow_mut(|h| unsafe {
            if param_count > 0 && !param_buf.is_null() {
                let params = std::slice::from_raw_parts(param_buf, param_count);
                for entry in params {
                    if entry.flags == 1 {
                        h.set_parameter_stereo(handle, entry.id, entry.left, entry.right);
                    } else {
                        h.set_parameter(handle, entry.id, entry.left);
                    }
                }
            }
            process_native_locked(h, handle, frames, in_ptrs, in_ports, out_ptrs, out_ports);
        });
    }

    pub(super) unsafe fn ext_set_parameter(handle: u32, id: u32, value: f32) -> u32 {
        #[cfg(test)]
        EXT_SET_PARAM_CALLS.set(EXT_SET_PARAM_CALLS.get() + 1);
        NATIVE_HOST.with_borrow_mut(|h| h.set_parameter(handle, id, value))
    }

    pub(super) unsafe fn ext_set_parameter_stereo(
        handle: u32,
        id: u32,
        left: f32,
        right: f32,
    ) -> u32 {
        #[cfg(test)]
        EXT_SET_PARAM_STEREO_CALLS.set(EXT_SET_PARAM_STEREO_CALLS.get() + 1);
        NATIVE_HOST.with_borrow_mut(|h| h.set_parameter_stereo(handle, id, left, right))
    }

    pub(super) unsafe fn ext_parameter_target(handle: u32, id: u32) -> f32 {
        NATIVE_HOST.with_borrow(|h| h.parameter_target(handle, id))
    }

    pub(super) unsafe fn ext_send_event(
        handle: u32,
        kind: u32,
        a: u32,
        b: u32,
        c: u32,
        value: f32,
    ) {
        NATIVE_HOST.with_borrow_mut(|h| {
            h.send_event(handle, kind, a, b, c, value);
        });
    }

    pub(super) unsafe fn ext_drain_midi(
        handle: u32,
        out_words: *mut u32,
        max_events: usize,
        offsets: *mut u32,
    ) -> usize {
        NATIVE_HOST.with_borrow_mut(|h| {
            let count = h.drain_midi(handle, max_events);
            if count > 0 && !out_words.is_null() {
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        h.midi_out_ptr(),
                        out_words,
                        count * manifold_core::node_abi::MIDI_OUT_WORDS_PER_EVENT,
                    );
                    if !offsets.is_null() {
                        std::ptr::copy_nonoverlapping(h.midi_out_offsets_ptr(), offsets, count);
                    }
                }
            }
            count
        })
    }

    pub(super) unsafe fn ext_reset(handle: u32) {
        NATIVE_HOST.with_borrow_mut(|h| h.reset(handle));
    }

    pub(super) unsafe fn ext_meter(handle: u32, band: u32) -> f32 {
        NATIVE_HOST.with_borrow(|h| h.meter(handle, band as usize))
    }

    pub(super) unsafe fn ext_latency(handle: u32) -> u32 {
        NATIVE_HOST.with_borrow(|h| h.latency(handle))
    }

    pub(super) unsafe fn ext_tail(handle: u32) -> u32 {
        NATIVE_HOST.with_borrow(|h| h.tail(handle))
    }

    pub(super) unsafe fn ext_set_quality_tier(_handle: u32, tier: u32) {
        #[cfg(test)]
        QUALITY_TIER_CALLS.set(QUALITY_TIER_CALLS.get() + 1);
        NATIVE_HOST.with_borrow_mut(|h| {
            h.set_quality_tier(tier);
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn ext_set_transport(
        _handle: u32,
        playing: u32,
        tempo_bpm: f64,
        ppq_position: f64,
        bar_start_ppq: f64,
        time_sig_num: u32,
        time_sig_den: u32,
        valid: u32,
    ) {
        NATIVE_HOST.with_borrow_mut(|h| {
            h.set_transport(
                playing,
                tempo_bpm,
                ppq_position,
                bar_start_ppq,
                time_sig_num,
                time_sig_den,
                valid,
            );
        });
    }

    pub(super) unsafe fn ext_receive_resource(
        handle: u32,
        slot: u32,
        kind: u32,
        meta_ptr: *const f32,
        meta_len: usize,
        data_ptr: *const f32,
        data_len: usize,
    ) -> u32 {
        NATIVE_HOST.with_borrow_mut(|h| {
            let Some(total) = meta_len.checked_add(data_len) else {
                return 0;
            };
            let dst = h.resource_buffer(total);
            unsafe {
                std::ptr::copy_nonoverlapping(meta_ptr, dst, meta_len);
                std::ptr::copy_nonoverlapping(data_ptr, dst.add(meta_len), data_len);
            }
            h.receive_resource(handle, slot, kind, meta_len, data_len)
        })
    }

    pub(super) unsafe fn ext_apply_command(
        handle: u32,
        opcode: u32,
        args_ptr: *const f32,
        args_len: usize,
    ) -> u32 {
        NATIVE_HOST.with_borrow_mut(|h| {
            let dst = h.resource_buffer(args_len);
            unsafe { std::ptr::copy_nonoverlapping(args_ptr, dst, args_len) };
            h.apply_command(handle, opcode, args_len)
        })
    }

    #[allow(clippy::too_many_arguments)] // flat Wasm ABI: pointer/capacity pairs cannot be grouped
    pub(super) unsafe fn ext_export_resource(
        handle: u32,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_ptr: *mut f32,
        meta_cap: usize,
        data_ptr: *mut f32,
        data_cap: usize,
        out_lens_ptr: *mut u32,
    ) -> u32 {
        NATIVE_HOST.with_borrow_mut(|h| {
            if h.export_resource(handle, slot, kind, offset, meta_cap, data_cap) != 1 {
                return 0;
            }
            let meta_len = h.export_meta_len();
            let data_len = h.export_data_len();
            let src = h.export_ptr();
            if meta_cap > 0 && meta_len > 0 {
                unsafe { std::ptr::copy_nonoverlapping(src, meta_ptr, meta_len.min(meta_cap)) };
            }
            if data_cap > 0 && data_len > 0 {
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        src.add(meta_len),
                        data_ptr,
                        data_len.min(data_cap),
                    )
                };
            }
            unsafe {
                *out_lens_ptr = meta_len as u32;
                *out_lens_ptr.add(1) = data_len as u32;
            }
            1
        })
    }

    pub(super) unsafe fn ext_transfer_state(
        next_handle: u32,
        prev_handle: u32,
        meta_ptr: *const f32,
        meta_len: usize,
    ) -> u32 {
        NATIVE_HOST.with_borrow_mut(|h| {
            if meta_len > manifold_core::node_abi::MAX_TRANSFER_META {
                return 0;
            }
            if meta_len > 0 {
                let dst = h.transfer_meta_ptr();
                unsafe { std::ptr::copy_nonoverlapping(meta_ptr, dst, meta_len) };
            }
            h.transfer_state(next_handle, prev_handle, meta_len)
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
use native_bridge::{
    ext_apply_command, ext_create, ext_destroy, ext_drain_midi, ext_export_resource, ext_latency,
    ext_meter, ext_parameter_target, ext_process, ext_process_with_params, ext_receive_resource,
    ext_reset, ext_send_event, ext_set_parameter, ext_set_parameter_stereo, ext_set_quality_tier,
    ext_set_transport, ext_tail, ext_transfer_state,
};

struct DynamicWasmNode {
    handle: u32,
    last_quality_tier: u8,
    param_specs: Box<[ParamSpecEntry]>,
    cached_targets: Box<[Cell<f32>]>,
    pending_params: [Cell<PendingParam>; MAX_BATCHED_PARAMS],
    pending_len: Cell<usize>,
}

// Single-threaded Wasm audio engine / native test harness owns DynamicWasmNode inside ExecutionPlan.
unsafe impl Send for DynamicWasmNode {}
unsafe impl Sync for DynamicWasmNode {}

impl DynamicWasmNode {
    #[inline]
    fn find_param_slot(&self, id: u32) -> Option<usize> {
        let idx = id as usize;
        if let Some(entry) = self.param_specs.get(idx)
            && entry.id == id
        {
            return Some(idx);
        }
        self.param_specs.iter().position(|entry| entry.id == id)
    }

    #[inline]
    fn invalidate_target_cache(&self) {
        for slot in self.cached_targets.iter() {
            slot.set(f32::NAN);
        }
    }

    /// Flush any queued parameter writes via individual `ext_set_parameter*` calls
    /// before out-of-band operations (`send_event`, `reset`, `parameter_target`,
    /// `receive_resource`, `apply_command`, `export_resource`, `transfer_state_from`).
    fn flush_pending(&self) {
        let count = self.pending_len.get();
        if count == 0 {
            return;
        }
        self.pending_len.set(0);
        for slot in &self.pending_params[..count] {
            let p = slot.get();
            let ok = if p.flags == 1 {
                unsafe { ext_set_parameter_stereo(self.handle, p.id, p.left, p.right) }
            } else {
                unsafe { ext_set_parameter(self.handle, p.id, p.left) }
            };
            if (ok != 1 || p.flags == 1)
                && let Some(idx) = self.find_param_slot(p.id)
            {
                self.cached_targets[idx].set(f32::NAN);
            }
        }
    }

    fn queue_or_send_param(&mut self, id: u32, left: f32, right: f32, is_stereo: bool) -> bool {
        if !left.is_finite() || (is_stereo && !right.is_finite()) {
            return false;
        }
        if let Some(slot) = self.find_param_slot(id) {
            let spec = self.param_specs[slot];
            let in_range = left >= spec.min
                && left <= spec.max
                && (!is_stereo || (right >= spec.min && right <= spec.max));
            if in_range {
                let mut len = self.pending_len.get();
                if len >= MAX_BATCHED_PARAMS {
                    self.flush_pending();
                    len = 0;
                }
                self.pending_params[len].set(PendingParam {
                    id,
                    flags: u32::from(is_stereo),
                    left,
                    right,
                });
                self.pending_len.set(len + 1);
                if is_stereo {
                    self.cached_targets[slot].set(f32::NAN);
                } else {
                    let target = if spec.discrete { left.round() } else { left };
                    self.cached_targets[slot].set(target);
                }
                return true;
            }
            // Out-of-range values cross synchronously so pack-specific clamping vs rejection
            // stays 100% bit-identical to unbatched calls.
            self.flush_pending();
            self.cached_targets[slot].set(f32::NAN);
            return if is_stereo {
                unsafe { ext_set_parameter_stereo(self.handle, id, left, right) == 1 }
            } else {
                unsafe { ext_set_parameter(self.handle, id, left) == 1 }
            };
        }
        self.flush_pending();
        if is_stereo {
            unsafe { ext_set_parameter_stereo(self.handle, id, left, right) == 1 }
        } else {
            unsafe { ext_set_parameter(self.handle, id, left) == 1 }
        }
    }
}

impl Drop for DynamicWasmNode {
    fn drop(&mut self) {
        if self.handle != 0 {
            unsafe { ext_destroy(self.handle) };
        }
    }
}

impl CustomNode for DynamicWasmNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames();
        let in_ports = ctx.input_count().min(MAX_CUSTOM_PORTS);
        let out_ports = ctx.output_count().min(MAX_CUSTOM_PORTS);

        #[cfg(target_arch = "wasm32")]
        type Addr = u32;
        #[cfg(not(target_arch = "wasm32"))]
        type Addr = usize;

        let mut in_ptrs = [0 as Addr; MAX_CUSTOM_PORTS * 2];
        for port in 0..in_ports {
            if !ctx.is_input_connected(port) {
                continue;
            }
            match ctx.input_signal(port) {
                Some(SignalKind::Audio) => {
                    if let Some([l, r]) = ctx.input_audio(port) {
                        in_ptrs[port * 2] = l.as_ptr() as Addr;
                        in_ptrs[port * 2 + 1] = r.as_ptr() as Addr;
                    }
                }
                Some(SignalKind::Control) => {
                    if let Some(c) = ctx.input_control(port) {
                        in_ptrs[port * 2] = c.as_ptr() as Addr;
                    }
                }
                Some(SignalKind::Partials) => {
                    if let Some(p) = ctx.input_partials(port) {
                        in_ptrs[port * 2] = p.as_ptr() as Addr;
                    }
                }
                Some(SignalKind::Ambisonics) => {
                    if let Some([w, _, _, _]) = ctx.input_ambisonics(port) {
                        in_ptrs[port * 2] = w.as_ptr() as Addr;
                    }
                }
                _ => {}
            }
        }

        let mut out_ptrs = [0 as Addr; MAX_CUSTOM_PORTS * 2];
        for port in 0..out_ports {
            match ctx.output_signal(port) {
                Some(SignalKind::Audio) => {
                    if let Some([l, r]) = ctx.output_audio(port) {
                        out_ptrs[port * 2] = l.as_mut_ptr() as Addr;
                        out_ptrs[port * 2 + 1] = r.as_mut_ptr() as Addr;
                    }
                }
                Some(SignalKind::Control) => {
                    if let Some(c) = ctx.output_control(port) {
                        out_ptrs[port * 2] = c.as_mut_ptr() as Addr;
                    }
                }
                Some(SignalKind::Partials) => {
                    if let Some(p) = ctx.output_partials(port) {
                        out_ptrs[port * 2] = p.as_mut_ptr() as Addr;
                    }
                }
                Some(SignalKind::Ambisonics) => {
                    if let Some([w, _, _, _]) = ctx.output_ambisonics(port) {
                        out_ptrs[port * 2] = w.as_mut_ptr() as Addr;
                    }
                }
                _ => {}
            }
        }

        let tier = ctx.quality_tier();
        let tr = ctx.transport();
        unsafe {
            if tier != self.last_quality_tier {
                ext_set_quality_tier(self.handle, u32::from(tier));
                self.last_quality_tier = tier;
            }
            if tr.valid {
                ext_set_transport(
                    self.handle,
                    u32::from(tr.playing),
                    tr.tempo_bpm,
                    tr.ppq_position,
                    tr.bar_start_ppq,
                    u32::from(tr.time_sig_num),
                    u32::from(tr.time_sig_den),
                    1,
                );
            }
            let pending_count = self.pending_len.get();
            if pending_count > 0 {
                self.pending_len.set(0);
                ext_process_with_params(
                    self.handle,
                    frames,
                    in_ptrs.as_ptr(),
                    in_ports,
                    out_ptrs.as_ptr(),
                    out_ports,
                    self.pending_params.as_ptr().cast::<PendingParam>(),
                    pending_count,
                );
            } else {
                ext_process(
                    self.handle,
                    frames,
                    in_ptrs.as_ptr(),
                    in_ports,
                    out_ptrs.as_ptr(),
                    out_ports,
                );
            }
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        self.queue_or_send_param(id, value, value, false)
    }

    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        self.queue_or_send_param(id, left, right, true)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.flush_pending();
        if let Some(slot) = self.find_param_slot(id) {
            let cached = self.cached_targets[slot].get();
            if cached.is_finite() {
                return Some(cached);
            }
            let value = unsafe { ext_parameter_target(self.handle, id) };
            if value.is_finite() {
                self.cached_targets[slot].set(value);
                return Some(value);
            }
            return None;
        }
        let value = unsafe { ext_parameter_target(self.handle, id) };
        value.is_finite().then_some(value)
    }

    fn send_event(&mut self, event: EventKind) {
        self.flush_pending();
        let (kind, a, b, c, value) = encode_event(event);
        unsafe { ext_send_event(self.handle, kind, a, b, c, value) };
    }

    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let mut scratch =
            [(0, 0, EventKind::AllNotesOff); manifold_core::node_abi::MAX_MIDI_OUT_EVENTS];
        let len = out.len().min(scratch.len());
        let count = self.drain_midi_output_timed(&mut scratch[..len]);
        for (dst, &(port, _, event)) in out.iter_mut().zip(&scratch[..count]) {
            *dst = (port, event);
        }
        count
    }

    fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
        let cap = out.len().min(manifold_core::node_abi::MAX_MIDI_OUT_EVENTS);
        if cap == 0 {
            return 0;
        }
        let mut words = [0u32;
            manifold_core::node_abi::MAX_MIDI_OUT_EVENTS
                * manifold_core::node_abi::MIDI_OUT_WORDS_PER_EVENT];
        // Older bridges ignore the optional final argument. A new buffer
        // initialized to zero gives their events the historical block start.
        let mut offsets = [0u32; manifold_core::node_abi::MAX_MIDI_OUT_EVENTS];
        let count =
            unsafe { ext_drain_midi(self.handle, words.as_mut_ptr(), cap, offsets.as_mut_ptr()) }
                .min(cap);
        let mut written = 0usize;
        for (i, &offset) in offsets[..count].iter().enumerate() {
            let base = i * manifold_core::node_abi::MIDI_OUT_WORDS_PER_EVENT;
            let port = words[base] as usize;
            let kind = words[base + 1];
            let a = words[base + 2];
            let b = words[base + 3];
            let c = words[base + 4];
            let value = f32::from_bits(words[base + 5]);
            if let Some(ev) = manifold_core::node_abi::decode_event(kind, a, b, c, value) {
                out[written] = (port, offset as usize, ev);
                written += 1;
            }
        }
        written
    }

    fn meter(&self, band: usize) -> Option<f32> {
        self.flush_pending();
        let value = unsafe { ext_meter(self.handle, band as u32) };
        value.is_finite().then_some(value)
    }

    fn reset(&mut self) {
        self.flush_pending();
        unsafe { ext_reset(self.handle) };
        self.invalidate_target_cache();
    }

    fn latency_samples(&self) -> usize {
        self.flush_pending();
        unsafe { ext_latency(self.handle) as usize }
    }

    fn tail_samples(&self) -> Option<u32> {
        self.flush_pending();
        let raw = unsafe { ext_tail(self.handle) };
        (raw != u32::MAX).then_some(raw)
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        self.flush_pending();
        let ok = unsafe {
            ext_receive_resource(
                self.handle,
                slot,
                kind,
                meta.as_ptr(),
                meta.len(),
                data.as_ptr(),
                data.len(),
            ) == 1
        };
        self.invalidate_target_cache();
        ok
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        self.flush_pending();
        let ok = unsafe { ext_apply_command(self.handle, opcode, args.as_ptr(), args.len()) == 1 };
        self.invalidate_target_cache();
        ok
    }

    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        self.flush_pending();
        let mut lens = [0u32; 2];
        let ok = unsafe {
            ext_export_resource(
                self.handle,
                slot,
                kind,
                offset,
                meta_out.as_mut_ptr(),
                meta_out.len(),
                data_out.as_mut_ptr(),
                data_out.len(),
                lens.as_mut_ptr(),
            )
        };
        (ok == 1).then_some((lens[0] as usize, lens[1] as usize))
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, meta: &[f32]) -> bool {
        let Some(prev) = previous
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<DynamicWasmNode>())
        else {
            return false;
        };
        prev.flush_pending();
        self.flush_pending();
        let ok =
            unsafe { ext_transfer_state(self.handle, prev.handle, meta.as_ptr(), meta.len()) == 1 };
        self.invalidate_target_cache();
        ok
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

struct DynamicWasmFactory {
    spec: CustomNodeSpec,
    always_active: bool,
    capabilities: NodeCapabilities,
}

impl CustomNodeFactory for DynamicWasmFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn always_active(&self) -> bool {
        self.always_active
    }

    fn capabilities(&self) -> NodeCapabilities {
        self.capabilities
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let type_id = self.spec.type_id.as_bytes();
        let cfg_json = config.to_json().to_string();
        let cfg_bytes = cfg_json.as_bytes();
        let handle = unsafe {
            ext_create(
                type_id.as_ptr(),
                type_id.len(),
                cfg_bytes.as_ptr(),
                cfg_bytes.len(),
                sample_rate,
                max_frames,
            )
        };
        if handle == 0 {
            return Err(GraphError::InvalidPreparation);
        }
        let param_specs: Box<[ParamSpecEntry]> = self
            .spec
            .parameters
            .iter()
            .map(|p| ParamSpecEntry {
                id: p.id,
                min: p.min,
                max: p.max,
                discrete: p.discrete,
            })
            .collect();
        let cached_targets: Box<[Cell<f32>]> = (0..param_specs.len())
            .map(|_| Cell::new(f32::NAN))
            .collect();
        Ok(Box::new(DynamicWasmNode {
            handle,
            last_quality_tier: u8::MAX,
            param_specs,
            cached_targets,
            pending_params: [const { Cell::new(PendingParam::EMPTY) }; MAX_BATCHED_PARAMS],
            pending_len: Cell::new(0),
        }))
    }
}

/// Register one external [`CustomNodeSpec`] or a `{ schemaVersion: 1, nodes: [...] }`
/// manifest JSON from a dynamically loaded `manifold-node-v1` module.
///
/// Returns `1` on success, `0` on invalid JSON/spec or conflicting type ID.
///
/// # Safety
/// `json_ptr` must be valid for reads of `json_len` UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_register_external_node(
    json_ptr: *const u8,
    json_len: usize,
) -> u32 {
    ffi_guard(0, || {
        if json_ptr.is_null() || json_len == 0 {
            return 0;
        }
        let bytes = unsafe { std::slice::from_raw_parts(json_ptr, json_len) };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return 0;
        };
        let Ok(value) = text.parse::<Value>() else {
            return 0;
        };
        let parse_entry = |entry: &Value| -> Option<DynamicWasmFactory> {
            Some(DynamicWasmFactory {
                spec: CustomNodeSpec::from_json(entry).ok()?,
                always_active: entry
                    .get("alwaysActive")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                capabilities: match entry.get("capabilities") {
                    None => NodeCapabilities::NONE,
                    Some(value) => NodeCapabilities::from_json(value).ok()?,
                },
            })
        };
        let factories: Vec<DynamicWasmFactory> =
            if let Some(nodes) = value.get("nodes").and_then(Value::as_array) {
                let mut parsed = Vec::with_capacity(nodes.len());
                for entry in nodes {
                    let Some(factory) = parse_entry(entry) else {
                        return 0;
                    };
                    parsed.push(factory);
                }
                parsed
            } else {
                let Some(factory) = parse_entry(&value) else {
                    return 0;
                };
                vec![factory]
            };

        for factory in factories {
            if super::custom_abi::register_custom_node_factory_or_match(factory).is_err() {
                return 0;
            }
        }
        1
    })
}

/// Add a registered custom/external node to the active `manifold_graph_begin` builder.
///
/// # Safety
/// Both pointers must be readable for their corresponding byte lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn manifold_graph_custom_node(
    id: u32,
    type_ptr: *const u8,
    type_len: usize,
    config_ptr: *const u8,
    config_len: usize,
) -> u32 {
    ffi_guard(0, || unsafe {
        super::custom_abi::add_custom_node(id, type_ptr, type_len, config_ptr, config_len)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        manifold_get_node_meter, manifold_graph_begin, manifold_graph_edge_ports,
        manifold_graph_node, manifold_input_ptr, manifold_output_ptr, manifold_prepare,
        manifold_process, manifold_set_node_parameter,
    };
    use manifold_core::custom_node::{CustomParamSpec, CustomPortSpec};

    struct ScaleNode {
        gain: f32,
        peak: f32,
    }

    impl CustomNode for ScaleNode {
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
            if id == 0 && value.is_finite() && (0.0..=8.0).contains(&value) {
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
    }

    struct ScaleFactory(CustomNodeSpec);
    impl CustomNodeFactory for ScaleFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }
        fn prepare(
            &self,
            config: &CustomNodeConfig,
            _sr: f32,
            _frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(ScaleNode {
                gain: config.get_f32("gain").unwrap_or(1.0),
                peak: 0.0,
            }))
        }
    }

    #[test]
    fn dynamic_external_node_runs_end_to_end_inside_graph() {
        let factory = ScaleFactory(CustomNodeSpec {
            type_id: "acme/ext-scale".into(),
            display_name: "Ext Scale".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("audio")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(
                0, "gain", "Gain", 0.0, 8.0, 1.0, "x",
            )],
        });
        let manifest = native_bridge::NATIVE_HOST.with_borrow_mut(|host| {
            assert!(host.register(factory));
            host.manifest_json()
        });
        unsafe {
            assert_eq!(
                manifold_register_external_node(manifest.as_ptr(), manifest.len()),
                1
            );
            // Re-registering identical manifest is idempotent.
            assert_eq!(
                manifold_register_external_node(manifest.as_ptr(), manifest.len()),
                1
            );
        }

        assert_eq!(manifold_graph_begin(3, 2), 1);
        assert_eq!(manifold_graph_node(1, 0, 0.0, 0.0), 1); // input.raw
        let type_id = b"acme/ext-scale";
        let cfg = br#"{"gain": 2.5}"#;
        unsafe {
            assert_eq!(
                manifold_graph_custom_node(
                    2,
                    type_id.as_ptr(),
                    type_id.len(),
                    cfg.as_ptr(),
                    cfg.len()
                ),
                1
            );
        }
        assert_eq!(manifold_graph_node(3, 7, 0.0, 0.0), 1); // output
        assert_eq!(manifold_graph_edge_ports(1, 0, 2, 0), 1);
        assert_eq!(manifold_graph_edge_ports(2, 0, 3, 0), 1);
        assert_eq!(manifold_prepare(48_000.0, 128), 1);

        let frames = 16usize;
        unsafe {
            let input = std::slice::from_raw_parts_mut(manifold_input_ptr(), 128 * 4);
            input[..frames].fill(0.2);
            input[128..128 + frames].fill(-0.1);
        }
        assert_eq!(manifold_process(frames as u32), 1);
        let output = unsafe { std::slice::from_raw_parts(manifold_output_ptr(), 128 * 2) };
        assert!(output[..frames].iter().all(|&s| (s - 0.5).abs() < 1e-6));
        assert!(
            output[128..128 + frames]
                .iter()
                .all(|&s| (s + 0.25).abs() < 1e-6)
        );
        assert!((manifold_get_node_meter(2, 0) - 0.5).abs() < 1e-6);

        // Live parameter change flows across the dynamic ABI.
        assert_eq!(manifold_set_node_parameter(2, 0, 4.0), 1);
        assert_eq!(manifold_set_node_parameter(2, 0, 99.0), 0);
        assert_eq!(manifold_process(frames as u32), 1);
        let output = unsafe { std::slice::from_raw_parts(manifold_output_ptr(), 128 * 2) };
        assert!(output[..frames].iter().all(|&s| (s - 0.8).abs() < 1e-6));
    }

    #[test]
    fn dynamic_external_node_forwards_quality_tier_only_on_change() {
        struct TierEchoNode {
            last_tier: f32,
        }
        impl CustomNode for TierEchoNode {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                self.last_tier = f32::from(ctx.quality_tier());
                let frames = ctx.frames();
                let [out_l, out_r] = ctx.output_audio(0).unwrap();
                out_l[..frames].fill(self.last_tier);
                out_r[..frames].fill(self.last_tier);
            }
            fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
                false
            }
            fn parameter_target(&self, _id: u32) -> Option<f32> {
                None
            }
            fn meter(&self, band: usize) -> Option<f32> {
                (band == 0).then_some(self.last_tier)
            }
        }
        struct TierEchoFactory(CustomNodeSpec);
        impl CustomNodeFactory for TierEchoFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _config: &CustomNodeConfig,
                _sr: f32,
                _frames: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(TierEchoNode { last_tier: -1.0 }))
            }
        }

        let factory = TierEchoFactory(CustomNodeSpec {
            type_id: "acme/ext-tier-echo".into(),
            display_name: "Ext Tier Echo".into(),
            version: "0.1.0".into(),
            inputs: vec![],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let manifest = native_bridge::NATIVE_HOST.with_borrow_mut(|host| {
            let _ = host.register(factory);
            host.manifest_json()
        });
        unsafe {
            assert_eq!(
                manifold_register_external_node(manifest.as_ptr(), manifest.len()),
                1
            );
        }

        assert_eq!(manifold_graph_begin(2, 1), 1);
        let type_id = b"acme/ext-tier-echo";
        let cfg = b"{}";
        unsafe {
            assert_eq!(
                manifold_graph_custom_node(
                    1,
                    type_id.as_ptr(),
                    type_id.len(),
                    cfg.as_ptr(),
                    cfg.len(),
                ),
                1
            );
        }
        assert_eq!(manifold_graph_node(2, 7, 0.0, 0.0), 1); // output
        assert_eq!(manifold_graph_edge_ports(1, 0, 2, 0), 1);
        assert_eq!(manifold_prepare(48_000.0, 64), 1);

        native_bridge::QUALITY_TIER_CALLS.set(0);
        // First process sends initial tier (0 = Studio); steady-state second block does NOT re-call.
        assert_eq!(manifold_process(16), 1);
        assert_eq!(manifold_get_node_meter(1, 0), 0.0);
        assert_eq!(native_bridge::QUALITY_TIER_CALLS.get(), 1);
        assert_eq!(manifold_process(16), 1);
        assert_eq!(native_bridge::QUALITY_TIER_CALLS.get(), 1);

        // Switch plan quality mode to Live (2 -> QualityTier::Live = 1), then Eco (3 -> 2).
        crate::ENGINE.with(|slot| {
            slot.borrow_mut().as_mut().unwrap().plan.set_quality_mode(2);
        });
        assert_eq!(manifold_process(16), 1);
        assert_eq!(manifold_get_node_meter(1, 0), 1.0);
        assert_eq!(native_bridge::QUALITY_TIER_CALLS.get(), 2);
        assert_eq!(manifold_process(16), 1);
        assert_eq!(native_bridge::QUALITY_TIER_CALLS.get(), 2);

        crate::ENGINE.with(|slot| {
            slot.borrow_mut().as_mut().unwrap().plan.set_quality_mode(3);
        });
        assert_eq!(manifold_process(16), 1);
        assert_eq!(manifold_get_node_meter(1, 0), 2.0);
        assert_eq!(native_bridge::QUALITY_TIER_CALLS.get(), 3);

        #[cfg(feature = "prepared-worklet")]
        {
            use crate::prepared_worklet::{
                manifold_prepared_node_meter, manifold_prepared_process, manifold_prepared_release,
                manifold_prepared_set_overload_tier, manifold_prepared_set_quality_mode,
                manifold_prepared_take,
            };
            let handle = manifold_prepared_take();
            assert!(!handle.is_null());
            unsafe {
                // Null handle fails closed.
                assert_eq!(
                    manifold_prepared_set_quality_mode(std::ptr::null_mut(), 1),
                    0
                );
                // Mode 1 (Studio) overrides overload_tier 2 -> tier 0.
                assert_eq!(manifold_prepared_set_overload_tier(handle, 2), 1);
                assert_eq!(manifold_prepared_set_quality_mode(handle, 1), 1);
                assert_eq!(manifold_prepared_process(handle, 16), 1);
                assert_eq!(manifold_prepared_node_meter(handle, 1, 0), 0.0);
                // Mode 0 (Auto) returns to overload_tier 2 -> tier 2.
                assert_eq!(manifold_prepared_set_quality_mode(handle, 0), 1);
                assert_eq!(manifold_prepared_process(handle, 16), 1);
                assert_eq!(manifold_prepared_node_meter(handle, 1, 0), 2.0);
                manifold_prepared_release(handle);
            }
        }
    }

    #[test]
    fn pc068_batched_param_dispatch_cuts_ffi_crossings_and_flushes_on_ordering_barriers() {
        use std::sync::{Arc, Mutex};

        #[derive(Debug, PartialEq)]
        enum Op {
            Mono(u32, f32),
            Stereo(u32, f32, f32),
            Event(u8),
            Reset,
            Cmd(u32),
            Process,
        }

        struct BatchAuditNode {
            gains_l: [f32; 12],
            gains_r: [f32; 12],
            log: Arc<Mutex<Vec<Op>>>,
        }

        impl CustomNode for BatchAuditNode {
            fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
                self.log.lock().unwrap().push(Op::Process);
                let frames = ctx.frames();
                let [in_l, in_r] = ctx.input_audio(0).unwrap();
                let [out_l, out_r] = ctx.output_audio(0).unwrap();
                let sum_l: f32 = self.gains_l.iter().sum();
                let sum_r: f32 = self.gains_r.iter().sum();
                for i in 0..frames {
                    out_l[i] = in_l[i] * sum_l;
                    out_r[i] = in_r[i] * sum_r;
                }
            }
            fn set_parameter(&mut self, id: u32, value: f32) -> bool {
                let idx = id as usize;
                if idx < self.gains_l.len() && value.is_finite() && (0.0..=10.0).contains(&value) {
                    self.gains_l[idx] = value;
                    self.gains_r[idx] = value;
                    self.log.lock().unwrap().push(Op::Mono(id, value));
                    true
                } else {
                    false
                }
            }
            fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
                let idx = id as usize;
                if idx < self.gains_l.len()
                    && left.is_finite()
                    && right.is_finite()
                    && (0.0..=10.0).contains(&left)
                    && (0.0..=10.0).contains(&right)
                {
                    self.gains_l[idx] = left;
                    self.gains_r[idx] = right;
                    self.log.lock().unwrap().push(Op::Stereo(id, left, right));
                    true
                } else {
                    false
                }
            }
            fn parameter_target(&self, id: u32) -> Option<f32> {
                self.gains_l.get(id as usize).copied()
            }
            fn send_event(&mut self, event: EventKind) {
                if let EventKind::NoteOn { note, .. } = event {
                    self.log.lock().unwrap().push(Op::Event(note));
                }
            }
            fn reset(&mut self) {
                self.log.lock().unwrap().push(Op::Reset);
            }
            fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
                self.log.lock().unwrap().push(Op::Cmd(opcode));
                true
            }
            fn meter(&self, _band: usize) -> Option<f32> {
                None
            }
        }

        struct BatchAuditFactory {
            spec: CustomNodeSpec,
            log: Arc<Mutex<Vec<Op>>>,
        }
        impl CustomNodeFactory for BatchAuditFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.spec
            }
            fn prepare(
                &self,
                _config: &CustomNodeConfig,
                _sr: f32,
                _frames: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(BatchAuditNode {
                    gains_l: [0.0; 12],
                    gains_r: [0.0; 12],
                    log: Arc::clone(&self.log),
                }))
            }
        }

        let log = Arc::new(Mutex::new(Vec::new()));
        let params: Vec<CustomParamSpec> = (0..12)
            .map(|id| {
                CustomParamSpec::float(id, format!("p{id}"), format!("P{id}"), 0.0, 10.0, 0.0, "")
            })
            .collect();
        let factory = BatchAuditFactory {
            spec: CustomNodeSpec {
                type_id: "acme/ext-batch-audit".into(),
                display_name: "Batch Audit".into(),
                version: "0.1.0".into(),
                inputs: vec![CustomPortSpec::audio("audio")],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: params,
            },
            log: Arc::clone(&log),
        };
        let manifest = native_bridge::NATIVE_HOST.with_borrow_mut(|host| {
            let _ = host.register(factory);
            host.manifest_json()
        });
        unsafe {
            assert_eq!(
                manifold_register_external_node(manifest.as_ptr(), manifest.len()),
                1
            );
        }

        // Build a direct DynamicWasmNode via the registered factory to verify mono, stereo,
        // FFI crossing counts, and every ordering barrier directly.
        let mut node = crate::with_custom_registry(|reg| {
            reg.get("acme/ext-batch-audit")
                .unwrap()
                .prepare(&CustomNodeConfig::default(), 48_000.0, 64)
                .unwrap()
        });
        log.lock().unwrap().clear();
        native_bridge::reset_ffi_counters();

        // 1. Queue 10 parameter writes (7 mono + 3 stereo) before one process() call:
        //    must cross FFI ONCE via ext_process_with_params instead of 11 times!
        for id in 0..7u32 {
            assert!(node.set_parameter(id, (id + 1) as f32 * 0.5));
        }
        assert!(node.set_parameter_stereo(7, 1.0, 2.0));
        assert!(node.set_parameter_stereo(8, 0.5, 1.5));
        assert!(node.set_parameter_stereo(9, 2.0, 4.0));

        // Zero FFI crossings before process!
        assert_eq!(native_bridge::EXT_SET_PARAM_CALLS.get(), 0);
        assert_eq!(native_bridge::EXT_SET_PARAM_STEREO_CALLS.get(), 0);

        let in_l = [1.0f32; 16];
        let in_r = [1.0f32; 16];
        let mut out_l = [0.0f32; 16];
        let mut out_r = [0.0f32; 16];
        let mut extra_outputs: Vec<Vec<f32>> = Vec::new();
        let run_block = |node: &mut Box<dyn CustomNode>,
                         out_l: &mut [f32; 16],
                         out_r: &mut [f32; 16],
                         extra: &mut Vec<Vec<f32>>| {
            let mut in_left: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
            let mut in_right: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
            in_left[0] = &in_l[..];
            in_right[0] = &in_r[..];
            let mut ctx = CustomProcessCtx::new(
                16,
                48_000.0,
                64,
                1,
                [SignalKind::Audio; MAX_CUSTOM_PORTS],
                in_left,
                in_right,
                1,
                [SignalKind::Audio; MAX_CUSTOM_PORTS],
                &mut out_l[..],
                &mut out_r[..],
                extra.as_mut_slice(),
            );
            node.process(&mut ctx);
        };
        run_block(&mut node, &mut out_l, &mut out_r, &mut extra_outputs);
        assert_eq!(native_bridge::EXT_SET_PARAM_CALLS.get(), 0);
        assert_eq!(native_bridge::EXT_SET_PARAM_STEREO_CALLS.get(), 0);
        assert_eq!(native_bridge::EXT_PROCESS_CALLS.get(), 0);
        assert_eq!(native_bridge::EXT_PROCESS_WITH_PARAMS_CALLS.get(), 1);
        assert_eq!(native_bridge::EXT_BATCHED_PARAM_ITEMS.get(), 10);

        // Expected sum_l = (0.5+1.0+1.5+2.0+2.5+3.0+3.5) + (1.0+0.5+2.0) = 14.0 + 3.5 = 17.5
        // Expected sum_r = 14.0 + (2.0+1.5+4.0) = 21.5
        assert!((out_l[0] - 17.5).abs() < 1e-5, "got out_l={}", out_l[0]);
        assert!((out_r[0] - 21.5).abs() < 1e-5, "got out_r={}", out_r[0]);
        {
            let ops = log.lock().unwrap();
            assert_eq!(ops.len(), 11);
            assert_eq!(ops[0], Op::Mono(0, 0.5));
            assert_eq!(ops[6], Op::Mono(6, 3.5));
            assert_eq!(ops[7], Op::Stereo(7, 1.0, 2.0));
            assert_eq!(ops[8], Op::Stereo(8, 0.5, 1.5));
            assert_eq!(ops[9], Op::Stereo(9, 2.0, 4.0));
            assert_eq!(ops[10], Op::Process);
        }

        // 2. Steady-state block with no parameter changes uses fast ext_process directly.
        run_block(&mut node, &mut out_l, &mut out_r, &mut extra_outputs);
        assert_eq!(native_bridge::EXT_PROCESS_CALLS.get(), 1);
        assert_eq!(native_bridge::EXT_PROCESS_WITH_PARAMS_CALLS.get(), 1);

        // 3. Ordering barriers: send_event, reset, apply_command, parameter_target all flush first.
        log.lock().unwrap().clear();
        assert!(node.set_parameter(0, 2.25));
        node.send_event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        });
        assert!(node.set_parameter(1, 3.25));
        node.reset();
        assert!(node.set_parameter(2, 4.25));
        assert!(node.apply_command(7, &[1.0]));
        assert!(node.set_parameter(3, 5.25));
        assert_eq!(node.parameter_target(3), Some(5.25));
        {
            let ops = log.lock().unwrap();
            assert_eq!(
                *ops,
                vec![
                    Op::Mono(0, 2.25),
                    Op::Event(60),
                    Op::Mono(1, 3.25),
                    Op::Reset,
                    Op::Mono(2, 4.25),
                    Op::Cmd(7),
                    Op::Mono(3, 5.25),
                ]
            );
        }

        // 4. Out-of-range value is rejected synchronously without corrupting earlier queued params.
        log.lock().unwrap().clear();
        assert!(node.set_parameter(4, 6.0));
        assert!(!node.set_parameter(4, 99.0));
        assert_eq!(node.parameter_target(4), Some(6.0));
        assert_eq!(*log.lock().unwrap(), vec![Op::Mono(4, 6.0)]);

        // 5. Overflowing MAX_BATCHED_PARAMS (32) auto-flushes with zero dropped updates.
        log.lock().unwrap().clear();
        native_bridge::reset_ffi_counters();
        for i in 0..(MAX_BATCHED_PARAMS + 5) {
            let id = (i % 10) as u32;
            let val = (i as f32 * 0.1).min(9.9);
            assert!(node.set_parameter(id, val));
        }
        assert_eq!(native_bridge::EXT_SET_PARAM_CALLS.get(), MAX_BATCHED_PARAMS);
        run_block(&mut node, &mut out_l, &mut out_r, &mut extra_outputs);
        assert_eq!(native_bridge::EXT_PROCESS_WITH_PARAMS_CALLS.get(), 1);
        assert_eq!(native_bridge::EXT_BATCHED_PARAM_ITEMS.get(), 5);
        assert_eq!(log.lock().unwrap().len(), MAX_BATCHED_PARAMS + 5 + 1);
    }
}
