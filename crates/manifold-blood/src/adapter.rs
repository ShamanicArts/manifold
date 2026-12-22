//! [`CustomNodeFactory`] and [`CustomNode`] adapters wrapping Blood `manifold-node-v1` packs.
//!
//! Real-time discipline:
//! - [`BloodNodeFactory::prepare`] runs off the audio thread, instantiates the
//!   Blood node via `manifold_node_create`, and caches every input/output buffer
//!   pointer once up front.
//! - [`BloodNodeAdapter::process`] performs **zero heap allocations**, zero
//!   locks, zero I/O, and zero pointer discovery — it copies planar audio/control
//!   slices into the cached Blood buffers, calls `manifold_node_process`, and
//!   copies output slices back into `CustomProcessCtx`.

use std::sync::Arc;

use manifold_node::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomProcessCtx,
    MAX_CUSTOM_PORTS, NodeCapabilities,
};
use manifold_node::events::EventKind;
use manifold_node::{FOA_CHANNELS, GraphError, PARTIALS_BLOCK_FLOATS, SignalKind};

use crate::abi::{BloodNodeHandle, BloodNodeVtable};
use crate::dynamic::BloodLibraryHandle;

/// Factory bridging a single node type inside a Blood `manifold-node-v1` pack into
/// Manifold's [`manifold_node::custom_node::NodeRegistry`].
pub struct BloodNodeFactory {
    spec: CustomNodeSpec,
    capabilities: NodeCapabilities,
    vtable: BloodNodeVtable,
    library: Option<Arc<BloodLibraryHandle>>,
}

impl BloodNodeFactory {
    /// Construct a factory backed by statically linked Blood `manifold-node-v1` symbols.
    pub fn from_static(
        spec: CustomNodeSpec,
        capabilities: NodeCapabilities,
        vtable: BloodNodeVtable,
    ) -> Self {
        Self {
            spec,
            capabilities,
            vtable,
            library: None,
        }
    }

    pub(crate) fn from_dynamic(
        spec: CustomNodeSpec,
        capabilities: NodeCapabilities,
        vtable: BloodNodeVtable,
        library: Arc<BloodLibraryHandle>,
    ) -> Self {
        Self {
            spec,
            capabilities,
            vtable,
            library: Some(library),
        }
    }
}

impl CustomNodeFactory for BloodNodeFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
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

        let mut in_ptrs = [[std::ptr::null_mut::<f32>(); FOA_CHANNELS]; MAX_CUSTOM_PORTS];
        for (port, port_spec) in self.spec.inputs.iter().enumerate().take(MAX_CUSTOM_PORTS) {
            let channels = signal_channels(port_spec.signal);
            for (ch, slot) in in_ptrs[port].iter_mut().enumerate().take(channels) {
                *slot = unsafe { (self.vtable.input_ptr)(handle, port, ch) };
            }
        }

        let mut out_ptrs = [[std::ptr::null::<f32>(); FOA_CHANNELS]; MAX_CUSTOM_PORTS];
        for (port, port_spec) in self.spec.outputs.iter().enumerate().take(MAX_CUSTOM_PORTS) {
            let channels = signal_channels(port_spec.signal);
            for (ch, slot) in out_ptrs[port].iter_mut().enumerate().take(channels) {
                *slot = unsafe { (self.vtable.output_ptr)(handle, port, ch) };
            }
        }

        Ok(Box::new(BloodNodeAdapter {
            handle,
            vtable: self.vtable,
            _library: self.library.clone(),
            max_frames,
            in_ptrs,
            out_ptrs,
            input_count: self.spec.inputs.len().min(MAX_CUSTOM_PORTS),
            output_count: self.spec.outputs.len().min(MAX_CUSTOM_PORTS),
        }))
    }
}

/// Real-time-safe prepared instance of a Blood DSP node.
pub struct BloodNodeAdapter {
    handle: BloodNodeHandle,
    vtable: BloodNodeVtable,
    _library: Option<Arc<BloodLibraryHandle>>,
    max_frames: usize,
    in_ptrs: [[*mut f32; FOA_CHANNELS]; MAX_CUSTOM_PORTS],
    out_ptrs: [[*const f32; FOA_CHANNELS]; MAX_CUSTOM_PORTS],
    input_count: usize,
    output_count: usize,
}

// Each BloodNodeAdapter owns its unique opaque handle exclusively and is never
// invoked concurrently on two threads (`CustomNode: Send`).
unsafe impl Send for BloodNodeAdapter {}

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

        if let Some(set_transport) = self.vtable.set_transport {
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

        for port in 0..self.input_count {
            match ctx.input_signal(port) {
                Some(SignalKind::Audio) => {
                    if let Some([in_l, in_r]) = ctx.input_audio(port) {
                        copy_into_raw(self.in_ptrs[port][0], &in_l[..frames]);
                        copy_into_raw(self.in_ptrs[port][1], &in_r[..frames]);
                    }
                }
                Some(SignalKind::Control) => {
                    if let Some(src) = ctx.input_control(port) {
                        copy_into_raw(self.in_ptrs[port][0], &src[..frames]);
                    }
                }
                Some(SignalKind::Ambisonics) => {
                    if let Some(planes) = ctx.input_ambisonics(port) {
                        for (dst, src) in self.in_ptrs[port].iter().zip(planes.iter()) {
                            copy_into_raw(*dst, &src[..frames]);
                        }
                    }
                }
                Some(SignalKind::Partials) => {
                    if let Some(src) = ctx.input_partials(port) {
                        let n = src.len().min(PARTIALS_BLOCK_FLOATS);
                        copy_into_raw(self.in_ptrs[port][0], &src[..n]);
                    }
                }
                Some(SignalKind::Midi) | None => {}
            }
        }

        let ok = unsafe { (self.vtable.process)(self.handle, frames) };
        if ok == 0 {
            zero_outputs(ctx, self.output_count, frames);
            return;
        }

        for port in 0..self.output_count {
            match ctx.output_signal(port) {
                Some(SignalKind::Audio) => {
                    if let Some([out_l, out_r]) = ctx.output_audio(port) {
                        copy_from_raw(self.out_ptrs[port][0], &mut out_l[..frames]);
                        copy_from_raw(self.out_ptrs[port][1], &mut out_r[..frames]);
                    }
                }
                Some(SignalKind::Control) => {
                    if let Some(dst) = ctx.output_control(port) {
                        copy_from_raw(self.out_ptrs[port][0], &mut dst[..frames]);
                    }
                }
                Some(SignalKind::Ambisonics) => {
                    if let Some(planes) = ctx.output_ambisonics(port) {
                        for (src, dst) in self.out_ptrs[port].iter().zip(planes) {
                            copy_from_raw(*src, &mut dst[..frames]);
                        }
                    }
                }
                Some(SignalKind::Partials) => {
                    if let Some(dst) = ctx.output_partials(port) {
                        let n = dst.len().min(PARTIALS_BLOCK_FLOATS);
                        copy_from_raw(self.out_ptrs[port][0], &mut dst[..n]);
                    }
                }
                Some(SignalKind::Midi) | None => {}
            }
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if self.handle.is_null() {
            return false;
        }
        unsafe { (self.vtable.set_parameter)(self.handle, id, value) != 0 }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        if self.handle.is_null() {
            return None;
        }
        let v = unsafe { (self.vtable.parameter_target)(self.handle, id) };
        v.is_finite().then_some(v)
    }

    fn send_event(&mut self, event: EventKind) {
        let Some(send_fn) = self.vtable.send_event else {
            return;
        };
        if self.handle.is_null() {
            return;
        }
        let (kind, a, b, c, value) = manifold_node::node_abi::encode_event(event);
        unsafe {
            let _ = send_fn(self.handle, kind, a, b, c, value);
        }
    }

    fn reset(&mut self) {
        if !self.handle.is_null() {
            unsafe { (self.vtable.reset)(self.handle) };
        }
    }

    fn meter(&self, band: usize) -> Option<f32> {
        let meter_fn = self.vtable.meter?;
        if self.handle.is_null() {
            return None;
        }
        let v = unsafe { meter_fn(self.handle, band) };
        v.is_finite().then_some(v)
    }

    fn latency_samples(&self) -> usize {
        self.vtable
            .latency
            .map_or(0, |f| unsafe { f(self.handle) as usize })
    }

    fn tail_samples(&self) -> Option<u32> {
        self.vtable.tail.map(|f| unsafe { f(self.handle) })
    }
}

fn signal_channels(signal: SignalKind) -> usize {
    match signal {
        SignalKind::Audio => 2,
        SignalKind::Control | SignalKind::Partials => 1,
        SignalKind::Ambisonics => FOA_CHANNELS,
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
fn copy_from_raw(src: *const f32, dst: &mut [f32]) {
    if !src.is_null() && !dst.is_empty() {
        unsafe {
            std::ptr::copy_nonoverlapping(src, dst.as_mut_ptr(), dst.len());
        }
    } else {
        dst.fill(0.0);
    }
}

fn zero_outputs(ctx: &mut CustomProcessCtx<'_>, output_count: usize, frames: usize) {
    for port in 0..output_count {
        match ctx.output_signal(port) {
            Some(SignalKind::Audio) => {
                if let Some([out_l, out_r]) = ctx.output_audio(port) {
                    out_l[..frames].fill(0.0);
                    out_r[..frames].fill(0.0);
                }
            }
            Some(SignalKind::Control) => {
                if let Some(dst) = ctx.output_control(port) {
                    dst[..frames].fill(0.0);
                }
            }
            Some(SignalKind::Ambisonics) => {
                if let Some(mut planes) = ctx.output_ambisonics(port) {
                    for plane in &mut planes {
                        plane[..frames].fill(0.0);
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
}
