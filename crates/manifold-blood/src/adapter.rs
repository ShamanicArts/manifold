//! [`CustomNodeFactory`] and [`CustomNode`] adapters wrapping Blood `manifold-node-v1` packs.
//!
//! Real-time discipline:
//! - [`BloodNodeFactory::prepare`] runs off the audio thread, validates port shapes
//!   and ABI exports, instantiates the Blood node via `manifold_node_create`, and
//!   caches every input/output buffer pointer and prepared [`SignalKind`] up front.
//! - [`BloodNodeAdapter::process`] performs **zero heap allocations**, zero locks,
//!   zero I/O, zero pointer discovery, and enforces both prepared signal/capacity
//!   bounds and dynamic-library TLS thread-priming before entering FFI.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use manifold_node::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomProcessCtx,
    MAX_CUSTOM_PORTS, NodeCapabilities,
};
use manifold_node::events::EventKind;
use manifold_node::node_abi::{MIDI_OUT_WORDS_PER_EVENT, decode_event};
use manifold_node::{FOA_CHANNELS, GraphError, PARTIALS_BLOCK_FLOATS, SignalKind};

use crate::abi::{BloodNodeHandle, BloodNodeVtable};
use crate::dynamic::BloodLibraryHandle;

static NEXT_FACTORY_INSTANCE_ID: AtomicU64 = AtomicU64::new(1);

/// Non-reusable identity for a verified [`BloodNodeFactory`] artifact.
///
/// - For dynamically loaded packs, retains `Arc<BloodLibraryHandle>` so the
///   evaluated `.so`/`.dylib` cannot be unloaded and remapped at the same address
///   before registration, and matches by strictly monotonic `library_id`.
/// - For statically linked packs, binds to the exact `factory_instance_id` and
///   full vtable + spec fingerprint.
#[derive(Clone)]
pub(crate) enum BloodArtifactIdentity {
    Dynamic {
        library_id: u64,
        _library: Arc<BloodLibraryHandle>,
        spec_fingerprint: u64,
        vtable_fingerprint: u64,
    },
    Static {
        factory_instance_id: u64,
        spec_fingerprint: u64,
        vtable_fingerprint: u64,
    },
}

impl PartialEq for BloodArtifactIdentity {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Dynamic {
                    library_id: a,
                    spec_fingerprint: sa,
                    vtable_fingerprint: va,
                    ..
                },
                Self::Dynamic {
                    library_id: b,
                    spec_fingerprint: sb,
                    vtable_fingerprint: vb,
                    ..
                },
            ) => a == b && sa == sb && va == vb,
            (
                Self::Static {
                    factory_instance_id: a,
                    spec_fingerprint: sa,
                    vtable_fingerprint: va,
                },
                Self::Static {
                    factory_instance_id: b,
                    spec_fingerprint: sb,
                    vtable_fingerprint: vb,
                },
            ) => a == b && sa == sb && va == vb,
            _ => false,
        }
    }
}

impl Eq for BloodArtifactIdentity {}

impl std::fmt::Debug for BloodArtifactIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Dynamic {
                library_id,
                spec_fingerprint,
                vtable_fingerprint,
                ..
            } => f
                .debug_struct("Dynamic")
                .field("library_id", library_id)
                .field("spec_fingerprint", spec_fingerprint)
                .field("vtable_fingerprint", vtable_fingerprint)
                .finish(),
            Self::Static {
                factory_instance_id,
                spec_fingerprint,
                vtable_fingerprint,
            } => f
                .debug_struct("Static")
                .field("factory_instance_id", factory_instance_id)
                .field("spec_fingerprint", spec_fingerprint)
                .field("vtable_fingerprint", vtable_fingerprint)
                .finish(),
        }
    }
}

/// Maximum inline stack buffer for zero-alloc live hot-reload state transfer
/// (comfortably holds `dsp` + `Oversampler8x` = ~5.6 KB, 16-byte aligned).
pub const MAX_HOT_RELOAD_STATE_BYTES: usize = 8192;

/// Factory bridging a single node type inside a Blood `manifold-node-v1` pack into
/// Manifold's [`manifold_node::custom_node::NodeRegistry`].
pub struct BloodNodeFactory {
    instance_id: u64,
    spec: CustomNodeSpec,
    capabilities: NodeCapabilities,
    always_active: bool,
    vtable: BloodNodeVtable,
    library: Option<Arc<BloodLibraryHandle>>,
}

impl BloodNodeFactory {
    /// Construct a factory backed by statically linked Blood `manifold-node-v1` symbols.
    ///
    /// For dynamically loaded packs, use [`crate::BloodDynamicPack::factory`] or
    /// [`crate::BloodDynamicPack::factories`] so the returned factory retains the
    /// library's `Arc<BloodLibraryHandle>`.
    ///
    /// # Safety
    /// Every function pointer in `vtable` must remain valid for `'static` (for example,
    /// statically linked via `blood build --emit staticlib`) and must obey the
    /// `manifold-node-v1` C ABI contract. Passing function pointers obtained from a
    /// dynamically loaded library that may later be unloaded is undefined behavior.
    pub unsafe fn from_static(
        spec: CustomNodeSpec,
        mut capabilities: NodeCapabilities,
        vtable: BloodNodeVtable,
    ) -> Self {
        capabilities.transfers_live_state = vtable.supports_state_handoff();
        Self {
            instance_id: NEXT_FACTORY_INSTANCE_ID.fetch_add(1, Ordering::Relaxed),
            spec,
            capabilities,
            always_active: false,
            vtable,
            library: None,
        }
    }

    /// Opt this static factory into [`CustomNodeFactory::always_active`].
    pub fn with_always_active(mut self, always_active: bool) -> Self {
        self.always_active = always_active;
        self
    }

    pub(crate) fn from_dynamic(
        spec: CustomNodeSpec,
        mut capabilities: NodeCapabilities,
        always_active: bool,
        vtable: BloodNodeVtable,
        library: Arc<BloodLibraryHandle>,
    ) -> Self {
        // Never advertise `transfers_live_state` unless all 4 schema-checked handoff
        // symbols are actually exported by the loaded library.
        capabilities.transfers_live_state = vtable.supports_state_handoff();
        Self {
            instance_id: NEXT_FACTORY_INSTANCE_ID.fetch_add(1, Ordering::Relaxed),
            spec,
            capabilities,
            always_active,
            vtable,
            library: Some(library),
        }
    }

    /// Off-RT helper: materialize this factory's dynamic `.so` TLS block on the calling
    /// thread before entering the real-time audio loop. No-op (`true`) for static packs.
    pub fn prime_current_thread(&self) -> bool {
        match &self.library {
            Some(lib) => lib.prime_current_thread_with(self.vtable.abi_version),
            None => true,
        }
    }

    /// Non-reusable internal identity binding this factory to its loaded library handle
    /// (for dynamic packs) or exact factory instance (for static packs).
    pub(crate) fn artifact_identity(&self) -> BloodArtifactIdentity {
        let spec_fingerprint =
            crate::promotion::spec_capabilities_fingerprint(&self.spec, self.capabilities);
        let vtable_fingerprint = self.artifact_fingerprint();
        match &self.library {
            Some(lib) => BloodArtifactIdentity::Dynamic {
                library_id: lib.handle_id(),
                _library: Arc::clone(lib),
                spec_fingerprint,
                vtable_fingerprint,
            },
            None => BloodArtifactIdentity::Static {
                factory_instance_id: self.instance_id,
                spec_fingerprint,
                vtable_fingerprint,
            },
        }
    }

    /// Stable process-local identity binding this factory's specification, capabilities,
    /// and loaded native artifact code addresses for promotion verification.
    pub fn artifact_fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |acc: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *acc ^= u64::from(b);
                *acc = acc.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        let mix_opt = |acc: &mut u64, addr: Option<usize>| match addr {
            Some(a) => {
                mix(acc, &[1]);
                mix(acc, &a.to_le_bytes());
            }
            None => mix(acc, &[0]),
        };
        let spec_json = self.spec.to_json().to_string();
        mix(&mut h, spec_json.as_bytes());
        let cap_json = self.capabilities.to_json().to_string();
        mix(&mut h, cap_json.as_bytes());
        mix(&mut h, &[u8::from(self.always_active)]);
        mix(&mut h, &(self.vtable.abi_version as usize).to_le_bytes());
        mix(&mut h, &(self.vtable.create as usize).to_le_bytes());
        mix(&mut h, &(self.vtable.destroy as usize).to_le_bytes());
        mix(&mut h, &(self.vtable.input_ptr as usize).to_le_bytes());
        mix(&mut h, &(self.vtable.output_ptr as usize).to_le_bytes());
        mix(&mut h, &(self.vtable.process as usize).to_le_bytes());
        mix(&mut h, &(self.vtable.set_parameter as usize).to_le_bytes());
        mix(
            &mut h,
            &(self.vtable.parameter_target as usize).to_le_bytes(),
        );
        mix(&mut h, &(self.vtable.reset as usize).to_le_bytes());
        mix_opt(&mut h, self.vtable.send_event.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.drain_midi.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.midi_out_ptr.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.handle_midi_out_ptr.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.meter.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.latency.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.tail.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.set_transport.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.set_handle_transport.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.set_port_masks.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.state_schema.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.state_size.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.export_state.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.import_state.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.transfer_state.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.receive_resource.map(|f| f as usize));
        mix_opt(&mut h, self.vtable.apply_command.map(|f| f as usize));
        h
    }
}

impl CustomNodeFactory for BloodNodeFactory {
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
        if !sample_rate.is_finite() || sample_rate <= 0.0 || max_frames == 0 {
            return Err(GraphError::InvalidPreparation);
        }
        if self.vtable.validate_spec(&self.spec).is_err() {
            return Err(GraphError::InvalidPreparation);
        }
        // `prepare()` runs off the audio thread (graph compiler / control thread).
        // Prime the compilation thread automatically so subsequent off-RT metadata
        // queries (`latency_samples`, `tail_samples`, `parameter_target`) on this
        // thread work immediately, while any unprimed pre-existing audio thread
        // remains guarded against lazy TLS allocation.
        if let Some(lib) = &self.library
            && !lib.prime_current_thread_with(self.vtable.abi_version)
        {
            return Err(GraphError::InvalidPreparation);
        }
        let cfg_json = config.to_json().to_string();
        let type_bytes = self.spec.type_id.as_bytes();
        let cfg_bytes = cfg_json.as_bytes();
        let handle = unsafe {
            (self.vtable.create)(
                type_bytes.as_ptr(),
                type_bytes.len(),
                cfg_bytes.as_ptr(),
                cfg_bytes.len(),
                sample_rate,
                max_frames,
            )
        };
        if handle.is_null() {
            return Err(GraphError::InvalidPreparation);
        }

        let input_count = self.spec.inputs.len();
        let output_count = self.spec.outputs.len();
        let mut input_signals = [None; MAX_CUSTOM_PORTS];
        let mut in_ptrs = [[std::ptr::null_mut::<f32>(); 2]; MAX_CUSTOM_PORTS];
        for (port, port_spec) in self.spec.inputs.iter().enumerate() {
            input_signals[port] = Some(port_spec.signal);
            let channels = abi_channels_for_signal(port_spec.signal);
            for (ch, slot) in in_ptrs[port].iter_mut().enumerate().take(channels) {
                *slot = unsafe { (self.vtable.input_ptr)(handle, port, ch) };
            }
        }

        let mut output_signals = [None; MAX_CUSTOM_PORTS];
        let mut out_ptrs = [[std::ptr::null::<f32>(); 2]; MAX_CUSTOM_PORTS];
        for (port, port_spec) in self.spec.outputs.iter().enumerate() {
            output_signals[port] = Some(port_spec.signal);
            let channels = abi_channels_for_signal(port_spec.signal);
            for (ch, slot) in out_ptrs[port].iter_mut().enumerate().take(channels) {
                *slot = unsafe { (self.vtable.output_ptr)(handle, port, ch) };
            }
        }

        Ok(Box::new(BloodNodeAdapter {
            handle,
            type_id: self.spec.type_id.clone(),
            vtable: self.vtable,
            library: self.library.clone(),
            max_frames,
            input_signals,
            output_signals,
            in_ptrs,
            out_ptrs,
            input_count,
            output_count,
        }))
    }
}

/// Real-time-safe prepared instance of a Blood DSP node.
pub struct BloodNodeAdapter {
    handle: BloodNodeHandle,
    type_id: String,
    vtable: BloodNodeVtable,
    library: Option<Arc<BloodLibraryHandle>>,
    max_frames: usize,
    input_signals: [Option<SignalKind>; MAX_CUSTOM_PORTS],
    output_signals: [Option<SignalKind>; MAX_CUSTOM_PORTS],
    in_ptrs: [[*mut f32; 2]; MAX_CUSTOM_PORTS],
    out_ptrs: [[*const f32; 2]; MAX_CUSTOM_PORTS],
    input_count: usize,
    output_count: usize,
}

// Each BloodNodeAdapter owns its unique opaque handle exclusively and is never
// invoked concurrently on two threads (`CustomNode: Send`).
unsafe impl Send for BloodNodeAdapter {}

impl BloodNodeAdapter {
    /// Off-RT helper: materialize this node's dynamic `.so` TLS block on the calling
    /// thread so subsequent real-time `process()` callbacks perform zero TLS allocations.
    pub fn prime_current_thread(&mut self) -> bool {
        match &self.library {
            Some(lib) => lib.prime_current_thread_with(self.vtable.abi_version),
            None => true,
        }
    }

    /// Wait-free, zero-allocation check whether the calling thread is admitted to enter
    /// this node's FFI.
    #[inline]
    fn ensure_rt_thread_primed(&self) -> bool {
        self.library
            .as_ref()
            .is_none_or(|lib| lib.is_current_thread_primed())
    }
}

impl Drop for BloodNodeAdapter {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { (self.vtable.destroy)(self.handle) };
            self.handle = std::ptr::null_mut();
        }
    }
}

impl CustomNode for BloodNodeAdapter {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.max_frames);
        if frames == 0 || self.handle.is_null() {
            return;
        }
        if !self.ensure_rt_thread_primed() {
            zero_outputs(ctx, self.output_count, frames);
            return;
        }

        if let Some(set_handle_transport) = self.vtable.set_handle_transport {
            let t = ctx.transport();
            unsafe {
                set_handle_transport(
                    self.handle,
                    u32::from(t.playing),
                    t.tempo_bpm,
                    t.ppq_position,
                    t.bar_start_ppq,
                    u32::from(t.time_sig_num),
                    u32::from(t.time_sig_den),
                    u32::from(t.valid),
                );
            }
        } else if let Some(set_transport) = self.vtable.set_transport {
            let t = ctx.transport();
            unsafe {
                set_transport(
                    u32::from(t.playing),
                    t.tempo_bpm,
                    t.ppq_position,
                    t.bar_start_ppq,
                    u32::from(t.time_sig_num),
                    u32::from(t.time_sig_den),
                    u32::from(t.valid),
                );
            }
        }

        let mut in_mask: u32 = 0;
        for port in 0..self.input_count {
            let Some(expected_sig) = self.input_signals[port] else {
                continue;
            };
            let matched = ctx.input_signal(port) == Some(expected_sig);
            match expected_sig {
                SignalKind::Audio => {
                    if matched && let Some([in_l, in_r]) = ctx.input_audio(port) {
                        let n_l = frames.min(in_l.len()).min(self.max_frames);
                        let n_r = frames.min(in_r.len()).min(self.max_frames);
                        copy_into_raw(self.in_ptrs[port][0], &in_l[..n_l]);
                        zero_raw_tail(self.in_ptrs[port][0], n_l, frames);
                        copy_into_raw(self.in_ptrs[port][1], &in_r[..n_r]);
                        zero_raw_tail(self.in_ptrs[port][1], n_r, frames);
                        in_mask |= 1u32 << port;
                    } else {
                        zero_raw(self.in_ptrs[port][0], frames);
                        zero_raw(self.in_ptrs[port][1], frames);
                    }
                }
                SignalKind::Control => {
                    if matched && let Some(src) = ctx.input_control(port) {
                        let n = frames.min(src.len()).min(self.max_frames);
                        copy_into_raw(self.in_ptrs[port][0], &src[..n]);
                        zero_raw_tail(self.in_ptrs[port][0], n, frames);
                        in_mask |= 1u32 << port;
                    } else {
                        zero_raw(self.in_ptrs[port][0], frames);
                    }
                }
                SignalKind::Ambisonics => {
                    // Canonical `manifold-node-v1` FOA layout: 4 contiguous planes `[W, Y, Z, X]`
                    // of stride `frames` through channel 0 (allocated capacity `FOA_CHANNELS * max_frames`).
                    let base = self.in_ptrs[port][0];
                    if !base.is_null() {
                        if matched && let Some(planes) = ctx.input_ambisonics(port) {
                            for (ch, src) in planes.iter().enumerate() {
                                let n = frames.min(src.len()).min(self.max_frames);
                                // SAFETY: `frames <= self.max_frames` and `ch < FOA_CHANNELS`, so
                                // `ch * frames + n <= FOA_CHANNELS * self.max_frames`.
                                let dst = unsafe { base.add(ch * frames) };
                                copy_into_raw(dst, &src[..n]);
                                zero_raw_tail(dst, n, frames);
                            }
                            in_mask |= 1u32 << port;
                        } else {
                            zero_raw(base, frames * FOA_CHANNELS);
                        }
                    }
                }
                SignalKind::Partials => {
                    if matched && let Some(src) = ctx.input_partials(port) {
                        let n = src.len().min(PARTIALS_BLOCK_FLOATS);
                        copy_into_raw(self.in_ptrs[port][0], &src[..n]);
                        zero_raw_tail(self.in_ptrs[port][0], n, PARTIALS_BLOCK_FLOATS);
                        in_mask |= 1u32 << port;
                    } else {
                        zero_raw(self.in_ptrs[port][0], PARTIALS_BLOCK_FLOATS);
                    }
                }
                SignalKind::Midi => {
                    if matched {
                        in_mask |= 1u32 << port;
                    }
                }
            }
        }

        let mut out_mask: u32 = 0;
        for (port, expected_sig) in self
            .output_signals
            .iter()
            .enumerate()
            .take(self.output_count)
        {
            let Some(expected_sig) = *expected_sig else {
                continue;
            };
            if ctx.output_signal(port) != Some(expected_sig) {
                continue;
            }
            let present = match expected_sig {
                SignalKind::Audio => ctx.output_audio(port).is_some(),
                SignalKind::Control => ctx.output_control(port).is_some(),
                SignalKind::Ambisonics => ctx.output_ambisonics(port).is_some(),
                SignalKind::Partials => ctx.output_partials(port).is_some(),
                SignalKind::Midi => true,
            };
            if present {
                out_mask |= 1u32 << port;
            }
        }

        if let Some(set_masks) = self.vtable.set_port_masks {
            unsafe { set_masks(self.handle, in_mask, out_mask) };
        }

        let ok = unsafe { (self.vtable.process)(self.handle, frames) };
        if ok == 0 {
            zero_outputs(ctx, self.output_count, frames);
            return;
        }

        for (port, expected_sig) in self
            .output_signals
            .iter()
            .enumerate()
            .take(self.output_count)
        {
            let Some(expected_sig) = *expected_sig else {
                continue;
            };
            if ctx.output_signal(port) != Some(expected_sig) {
                zero_single_output(ctx, port, frames);
                continue;
            }
            match expected_sig {
                SignalKind::Audio => {
                    if let Some([out_l, out_r]) = ctx.output_audio(port) {
                        let n_l = frames.min(out_l.len()).min(self.max_frames);
                        let n_r = frames.min(out_r.len()).min(self.max_frames);
                        copy_from_raw(self.out_ptrs[port][0], &mut out_l[..n_l]);
                        copy_from_raw(self.out_ptrs[port][1], &mut out_r[..n_r]);
                    }
                }
                SignalKind::Control => {
                    if let Some(dst) = ctx.output_control(port) {
                        let n = frames.min(dst.len()).min(self.max_frames);
                        copy_from_raw(self.out_ptrs[port][0], &mut dst[..n]);
                    }
                }
                SignalKind::Ambisonics => {
                    let base = self.out_ptrs[port][0];
                    if let Some(planes) = ctx.output_ambisonics(port) {
                        if !base.is_null() {
                            for (ch, dst) in planes.into_iter().enumerate() {
                                let n = frames.min(dst.len()).min(self.max_frames);
                                // SAFETY: `frames <= self.max_frames` and `ch < FOA_CHANNELS`.
                                let src = unsafe { base.add(ch * frames) };
                                copy_from_raw(src, &mut dst[..n]);
                            }
                        } else {
                            for dst in planes {
                                let n = frames.min(dst.len());
                                dst[..n].fill(0.0);
                            }
                        }
                    }
                }
                SignalKind::Partials => {
                    if let Some(dst) = ctx.output_partials(port) {
                        let n = dst.len().min(PARTIALS_BLOCK_FLOATS);
                        copy_from_raw(self.out_ptrs[port][0], &mut dst[..n]);
                    }
                }
                SignalKind::Midi => {}
            }
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if self.handle.is_null() || !self.ensure_rt_thread_primed() {
            return false;
        }
        unsafe { (self.vtable.set_parameter)(self.handle, id, value) != 0 }
    }

    fn validate_parameter(&self, id: u32, value: f32) -> bool {
        value.is_finite() && self.parameter_target(id).is_some()
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        if self.handle.is_null() {
            return None;
        }
        if let Some(lib) = &self.library
            && !lib.is_current_thread_primed()
        {
            return None;
        }
        let v = unsafe { (self.vtable.parameter_target)(self.handle, id) };
        v.is_finite().then_some(v)
    }

    fn send_event(&mut self, event: EventKind) {
        let Some(send_fn) = self.vtable.send_event else {
            return;
        };
        if self.handle.is_null() || !self.ensure_rt_thread_primed() {
            return;
        }
        let (kind, a, b, c, value) = manifold_node::node_abi::encode_event(event);
        unsafe {
            let _ = send_fn(self.handle, kind, a, b, c, value);
        }
    }

    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        if out.is_empty() || self.handle.is_null() || !self.ensure_rt_thread_primed() {
            return 0;
        }
        let Some(drain_fn) = self.vtable.drain_midi else {
            return 0;
        };
        if self.vtable.handle_midi_out_ptr.is_none() && self.vtable.midi_out_ptr.is_none() {
            return 0;
        }
        let count = unsafe { drain_fn(self.handle, out.len()) }.min(out.len());
        if count == 0 {
            return 0;
        }
        let words_ptr = if let Some(hptr_fn) = self.vtable.handle_midi_out_ptr {
            unsafe { hptr_fn(self.handle) }
        } else if let Some(ptr_fn) = self.vtable.midi_out_ptr {
            unsafe { ptr_fn() }
        } else {
            std::ptr::null()
        };
        if words_ptr.is_null() {
            return 0;
        }
        let words =
            unsafe { std::slice::from_raw_parts(words_ptr, count * MIDI_OUT_WORDS_PER_EVENT) };
        let mut written = 0usize;
        for i in 0..count {
            let base = i * MIDI_OUT_WORDS_PER_EVENT;
            let port = words[base] as usize;
            let kind = words[base + 1];
            let a = words[base + 2];
            let b = words[base + 3];
            let c = words[base + 4];
            let val = f32::from_bits(words[base + 5]);
            if port < self.output_count
                && self.output_signals[port] == Some(SignalKind::Midi)
                && let Some(ev) = decode_event(kind, a, b, c, val)
            {
                out[written] = (port, ev);
                written += 1;
            }
        }
        written
    }

    fn reset(&mut self) {
        if !self.handle.is_null() && self.ensure_rt_thread_primed() {
            unsafe { (self.vtable.reset)(self.handle) };
        }
    }

    fn meter(&self, band: usize) -> Option<f32> {
        let meter_fn = self.vtable.meter?;
        if self.handle.is_null() {
            return None;
        }
        if let Some(lib) = &self.library
            && !lib.is_current_thread_primed()
        {
            return None;
        }
        let v = unsafe { meter_fn(self.handle, band) };
        v.is_finite().then_some(v)
    }

    fn latency_samples(&self) -> usize {
        if let Some(lib) = &self.library
            && !lib.is_current_thread_primed()
        {
            return 0;
        }
        self.vtable
            .latency
            .map_or(0, |f| unsafe { f(self.handle) as usize })
    }

    fn tail_samples(&self) -> Option<u32> {
        if let Some(lib) = &self.library
            && !lib.is_current_thread_primed()
        {
            return None;
        }
        match self.vtable.tail {
            Some(f) => {
                // Canonical `manifold-node-v1` ABI sentinel: `u32::MAX` denotes infinite tail (`None`).
                let raw = unsafe { f(self.handle) };
                (raw != u32::MAX).then_some(raw)
            }
            None => Some(self.latency_samples().min(u32::MAX as usize - 1) as u32),
        }
    }

    /// Zero-allocation, schema-checked live state transfer across sibling instances
    /// — including across two independently compiled hot-reloaded Blood `.so`/`.dylib`
    /// versions (`v1.so` → `v2.so`)!
    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous
            .as_any_mut()
            .and_then(|any| any.downcast_mut::<Self>())
        else {
            return false;
        };
        if self.handle.is_null() || prev.handle.is_null() {
            return false;
        }
        if !self.ensure_rt_thread_primed() || !prev.ensure_rt_thread_primed() {
            return false;
        }
        // O(1) same-library handle-to-handle state transfer for heap-owning live-state
        // nodes (`Ring`/`BlockAllpass`/`DelayBank`): swaps buffer ownership in place
        // with zero aliasing, zero allocation, and zero multi-KB memcpy.
        if let Some(transfer_fn) = self.vtable.transfer_state
            && self.handle != prev.handle
            && self.type_id == prev.type_id
        {
            let same_library = match (&self.library, &prev.library) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => prev
                    .vtable
                    .transfer_state
                    .is_some_and(|pf| std::ptr::fn_addr_eq(transfer_fn, pf)),
                _ => false,
            };
            if same_library {
                return unsafe { transfer_fn(self.handle, prev.handle) != 0 };
            }
        }
        let (Some(prev_schema_fn), Some(prev_size_fn), Some(prev_export_fn)) = (
            prev.vtable.state_schema,
            prev.vtable.state_size,
            prev.vtable.export_state,
        ) else {
            return false;
        };
        let (Some(cur_schema_fn), Some(cur_size_fn), Some(cur_import_fn)) = (
            self.vtable.state_schema,
            self.vtable.state_size,
            self.vtable.import_state,
        ) else {
            return false;
        };

        let prev_schema = unsafe { prev_schema_fn(prev.handle) };
        let cur_schema = unsafe { cur_schema_fn(self.handle) };
        let prev_size = unsafe { prev_size_fn(prev.handle) };
        let cur_size = unsafe { cur_size_fn(self.handle) };
        if prev_schema == 0
            || prev_schema != cur_schema
            || prev_size == 0
            || prev_size != cur_size
            || prev_size > MAX_HOT_RELOAD_STATE_BYTES
        {
            return false;
        }

        #[repr(C, align(16))]
        struct AlignedStateBuf([u8; MAX_HOT_RELOAD_STATE_BYTES]);

        let mut stack_buf = AlignedStateBuf([0u8; MAX_HOT_RELOAD_STATE_BYTES]);
        let copied = unsafe { prev_export_fn(prev.handle, stack_buf.0.as_mut_ptr(), prev_size) };
        if copied != prev_size {
            return false;
        }
        unsafe { cur_import_fn(self.handle, prev_schema, stack_buf.0.as_ptr(), copied) != 0 }
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        let Some(f) = self.vtable.receive_resource else {
            return false;
        };
        if self.handle.is_null() || !self.ensure_rt_thread_primed() {
            return false;
        }
        // Rust slice `.as_ptr()` is always non-null and aligned (even for empty slices),
        // matching Blood's `@export` non-null contract for `std.ffi.Ptr<f32>`.
        unsafe {
            f(
                self.handle,
                slot,
                kind,
                meta.as_ptr(),
                meta.len(),
                data.as_ptr(),
                data.len(),
            ) != 0
        }
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        let Some(f) = self.vtable.apply_command else {
            return false;
        };
        if self.handle.is_null() || !self.ensure_rt_thread_primed() {
            return false;
        }
        // Rust slice `.as_ptr()` is always non-null and aligned (even for empty slices).
        unsafe { f(self.handle, opcode, args.as_ptr(), args.len()) != 0 }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

/// Number of distinct channel pointers requested via `manifold_node_input_ptr`/`output_ptr`
/// per port in the canonical `manifold-node-v1` ABI (`crates/manifold-node/src/node_abi.rs`).
///
/// Notably, `SignalKind::Ambisonics` packs all `FOA_CHANNELS = 4` planes contiguously at
/// channel `0`, so only channel `0` is queried.
fn abi_channels_for_signal(signal: SignalKind) -> usize {
    match signal {
        SignalKind::Audio => 2,
        SignalKind::Control | SignalKind::Partials | SignalKind::Ambisonics => 1,
        SignalKind::Midi => 0,
    }
}

#[inline]
fn copy_into_raw(dst: *mut f32, src: &[f32]) {
    if !dst.is_null() && !src.is_empty() {
        unsafe {
            std::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len());
        }
    }
}

#[inline]
fn zero_raw(dst: *mut f32, len: usize) {
    if !dst.is_null() && len > 0 {
        unsafe {
            std::ptr::write_bytes(dst, 0, len);
        }
    }
}

#[inline]
fn zero_raw_tail(dst: *mut f32, filled: usize, total: usize) {
    if !dst.is_null() && filled < total {
        unsafe {
            std::ptr::write_bytes(dst.add(filled), 0, total - filled);
        }
    }
}

#[inline]
fn copy_from_raw(src: *const f32, dst: &mut [f32]) {
    if !src.is_null() && !dst.is_empty() {
        unsafe {
            std::ptr::copy_nonoverlapping(src, dst.as_mut_ptr(), dst.len());
        }
    } else {
        dst.fill(0.0);
    }
}

fn zero_single_output(ctx: &mut CustomProcessCtx<'_>, port: usize, frames: usize) {
    match ctx.output_signal(port) {
        Some(SignalKind::Audio) => {
            if let Some([out_l, out_r]) = ctx.output_audio(port) {
                let n_l = frames.min(out_l.len());
                let n_r = frames.min(out_r.len());
                out_l[..n_l].fill(0.0);
                out_r[..n_r].fill(0.0);
            }
        }
        Some(SignalKind::Control) => {
            if let Some(dst) = ctx.output_control(port) {
                let n = frames.min(dst.len());
                dst[..n].fill(0.0);
            }
        }
        Some(SignalKind::Ambisonics) => {
            if let Some(mut planes) = ctx.output_ambisonics(port) {
                for plane in &mut planes {
                    let n = frames.min(plane.len());
                    plane[..n].fill(0.0);
                }
            }
        }
        Some(SignalKind::Partials) => {
            if let Some(dst) = ctx.output_partials(port) {
                dst.fill(0.0);
            }
        }
        Some(SignalKind::Midi) | None => {}
    }
}

fn zero_outputs(ctx: &mut CustomProcessCtx<'_>, output_count: usize, frames: usize) {
    let _ = FOA_CHANNELS;
    for port in 0..output_count {
        zero_single_output(ctx, port, frames);
    }
}
