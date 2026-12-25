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
    fn ext_set_parameter(handle: u32, id: u32, value: f32) -> u32;
    fn ext_set_parameter_stereo(handle: u32, id: u32, left: f32, right: f32) -> u32;
    fn ext_parameter_target(handle: u32, id: u32) -> f32;
    fn ext_send_event(handle: u32, kind: u32, a: u32, b: u32, c: u32, value: f32);
    fn ext_reset(handle: u32);
    fn ext_meter(handle: u32, band: u32) -> f32;
    fn ext_latency(handle: u32) -> u32;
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
    use manifold_core::node_abi::ModuleHost;
    #[cfg(test)]
    use std::cell::Cell;
    use std::cell::RefCell;

    thread_local! {
        pub(super) static NATIVE_HOST: RefCell<ModuleHost> = RefCell::new(ModuleHost::new());
        #[cfg(test)]
        pub(super) static QUALITY_TIER_CALLS: Cell<usize> = const { Cell::new(0) };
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

    pub(super) unsafe fn ext_process(
        handle: u32,
        frames: usize,
        in_ptrs: *const usize,
        in_ports: usize,
        out_ptrs: *const usize,
        out_ports: usize,
    ) {
        NATIVE_HOST.with_borrow_mut(|h| {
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
                    let dst = h.input_ptr(handle, port, ch);
                    if !dst.is_null() {
                        unsafe {
                            std::ptr::copy_nonoverlapping(src_addr as *const f32, dst, copy_len);
                        }
                    }
                }
            }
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
        });
    }

    pub(super) unsafe fn ext_set_parameter(handle: u32, id: u32, value: f32) -> u32 {
        NATIVE_HOST.with_borrow_mut(|h| h.set_parameter(handle, id, value))
    }

    pub(super) unsafe fn ext_set_parameter_stereo(
        handle: u32,
        id: u32,
        left: f32,
        right: f32,
    ) -> u32 {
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
    ext_meter, ext_parameter_target, ext_process, ext_receive_resource, ext_reset, ext_send_event,
    ext_set_parameter, ext_set_parameter_stereo, ext_set_quality_tier, ext_set_transport,
    ext_transfer_state,
};

struct DynamicWasmNode {
    handle: u32,
    last_quality_tier: u8,
}

// Single-threaded Wasm audio engine / native test harness owns DynamicWasmNode inside ExecutionPlan.
unsafe impl Send for DynamicWasmNode {}
unsafe impl Sync for DynamicWasmNode {}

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

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        unsafe { ext_set_parameter(self.handle, id, value) == 1 }
    }

    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        unsafe { ext_set_parameter_stereo(self.handle, id, left, right) == 1 }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        let value = unsafe { ext_parameter_target(self.handle, id) };
        value.is_finite().then_some(value)
    }

    fn send_event(&mut self, event: EventKind) {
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
        let value = unsafe { ext_meter(self.handle, band as u32) };
        value.is_finite().then_some(value)
    }

    fn reset(&mut self) {
        unsafe { ext_reset(self.handle) };
    }

    fn latency_samples(&self) -> usize {
        unsafe { ext_latency(self.handle) as usize }
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        unsafe {
            ext_receive_resource(
                self.handle,
                slot,
                kind,
                meta.as_ptr(),
                meta.len(),
                data.as_ptr(),
                data.len(),
            ) == 1
        }
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        unsafe { ext_apply_command(self.handle, opcode, args.as_ptr(), args.len()) == 1 }
    }

    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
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
        unsafe { ext_transfer_state(self.handle, prev.handle, meta.as_ptr(), meta.len()) == 1 }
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
        Ok(Box::new(DynamicWasmNode {
            handle,
            last_quality_tier: u8::MAX,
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
    unsafe { super::custom_abi::add_custom_node(id, type_ptr, type_len, config_ptr, config_len) }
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
}
