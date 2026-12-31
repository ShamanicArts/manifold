//! Manifold node adapter and planar audio bridge.
use crate::{
    port::*,
    worker::{self, Graph, PendingGraph, YdspLiveHandle},
};
use manifold_node::{GraphError, custom_node::*, events::EventKind};
use std::sync::{Arc, atomic::Ordering};

pub const MAX_YDSP_CHANNELS: usize = 16;

#[derive(Clone, Debug)]
pub struct YdspNodeConfig {
    pub type_id: String,
    pub display_name: String,
    pub initial_source: String,
    pub compile_options: YdspCompileOptions,
    pub audio_inputs: usize,
    pub audio_outputs: usize,
    pub enable_midi: bool,
    pub parameter_slots: usize,
}

impl Default for YdspNodeConfig {
    fn default() -> Self {
        Self {
            type_id: "ydsp/live".into(),
            display_name: "YDSP Live".into(),
            initial_source: String::new(),
            compile_options: Default::default(),
            audio_inputs: 2,
            audio_outputs: 2,
            enable_midi: true,
            parameter_slots: MAX_CUSTOM_PARAMETERS,
        }
    }
}

pub struct YdspNodeFactory {
    spec: CustomNodeSpec,
    metadata: Arc<YdspGraphMetadata>,
    live: YdspLiveHandle,
    midi: bool,
    block: usize,
}

fn ports(channels: usize) -> Vec<CustomPortSpec> {
    (0..channels.div_ceil(2))
        .map(|i| {
            let name = if i == 0 {
                "audio".into()
            } else {
                format!("audio_{i}")
            };
            CustomPortSpec::audio(name)
        })
        .collect()
}

fn identifier(raw: &str, id: usize, existing: &[CustomParamSpec]) -> String {
    let mut name = raw
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("_")
        .to_ascii_lowercase();
    if name.is_empty() || name.as_bytes()[0].is_ascii_digit() {
        name.insert_str(0, "p_");
    }
    name.truncate(64);
    if existing.iter().any(|p| p.name == name) {
        let mut suffix = id;
        loop {
            let candidate = format!("p_{suffix}");
            if !existing.iter().any(|p| p.name == candidate) {
                return candidate;
            }
            suffix += 1;
        }
    }
    name
}

impl YdspNodeFactory {
    pub fn new(
        backend: Arc<dyn YdspCompilerBackend>,
        config: YdspNodeConfig,
    ) -> Result<(Self, YdspLiveHandle), YdspError> {
        let options = config.compile_options;
        if config.audio_inputs > MAX_YDSP_CHANNELS
            || !(1..=MAX_YDSP_CHANNELS).contains(&config.audio_outputs)
            || config.parameter_slots > MAX_CUSTOM_PARAMETERS
            || options.max_block_size == 0
            || !options.sample_rate.is_finite()
            || options.sample_rate <= 0.0
        {
            return Err(YdspError::new("Invalid YDSP node configuration"));
        }
        let initial = backend.compile(&config.initial_source, &options)?;
        worker::validate(initial.metadata())?;
        let metadata = Arc::new(initial.metadata().clone());
        let mut inputs = ports(config.audio_inputs);
        if config.enable_midi {
            inputs.push(CustomPortSpec::midi("midi"));
        }
        let mut parameters = Vec::new();
        for (id, p) in metadata
            .parameters
            .iter()
            .take(config.parameter_slots)
            .enumerate()
        {
            let name = identifier(&p.name, id, &parameters);
            let label = if p.display_name.trim().is_empty() {
                &name
            } else {
                &p.display_name
            };
            let mut spec =
                CustomParamSpec::float(id as u32, &name, label, p.min, p.max, p.default, &p.unit);
            spec.discrete = !p.discrete_labels.is_empty() || p.step >= 1.0;
            parameters.push(spec);
        }
        let spec = CustomNodeSpec {
            type_id: config.type_id,
            display_name: config.display_name,
            version: env!("CARGO_PKG_VERSION").into(),
            inputs,
            outputs: ports(config.audio_outputs),
            parameters,
        };
        if !spec.valid() {
            return Err(YdspError::new("Invalid YDSP node specification"));
        }
        let block = options.max_block_size;
        let live = YdspLiveHandle::new(backend, options, config.initial_source, initial)?;
        Ok((
            Self {
                spec,
                metadata,
                live: live.clone(),
                midi: config.enable_midi,
                block,
            },
            live,
        ))
    }

    pub fn metadata(&self) -> &YdspGraphMetadata {
        &self.metadata
    }
}

impl CustomNodeFactory for YdspNodeFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        if max_frames == 0 || !sample_rate.is_finite() || sample_rate <= 0.0 {
            return Err(GraphError::InvalidPreparation);
        }
        let active = self
            .live
            .prepare(sample_rate.into())
            .map_err(|_| GraphError::InvalidPreparation)?;
        let block = self.block.min(max_frames);
        let mut node = YdspLiveNode {
            live: self.live.clone(),
            active,
            overflow: None,
            metadata: self.metadata.clone(),
            slots: vec![Slot::default(); self.spec.parameters.len()],
            meters: [None; MAX_CUSTOM_PARAMETERS],
            midi: self.midi,
            reset_pending: false,
            event_pending: false,
            block,
            inputs: vec![vec![0.; block]; MAX_YDSP_CHANNELS],
            outputs: vec![vec![0.; block]; MAX_YDSP_CHANNELS],
        };
        node.bind();
        for p in &self.spec.parameters {
            if let Some(value) = config.get_f32(&p.name) {
                node.set_parameter(p.id, value);
            }
        }
        Ok(Box::new(node))
    }
}

#[derive(Clone, Copy, Default)]
struct Slot {
    position: Option<usize>,
    value: f32,
    edited: bool,
}

pub struct YdspLiveNode {
    live: YdspLiveHandle,
    active: PendingGraph,
    overflow: Option<Graph>,
    metadata: Arc<YdspGraphMetadata>,
    slots: Vec<Slot>,
    meters: [Option<f32>; MAX_CUSTOM_PARAMETERS],
    midi: bool,
    reset_pending: bool,
    event_pending: bool,
    block: usize,
    inputs: Vec<Vec<f32>>,
    outputs: Vec<Vec<f32>>,
}

impl YdspLiveNode {
    fn bind(&mut self) {
        let graph = &mut self.active.graph;
        for (id, slot) in self.slots.iter_mut().enumerate() {
            let params = &graph.metadata().parameters;
            let original = &self.metadata.parameters[id];
            // Reserve name matches before letting renamed controls reuse an index.
            slot.position = params
                .iter()
                .position(|p| p.name == original.name)
                .or_else(|| {
                    params.iter().position(|p| {
                        p.index == original.index
                            && !self
                                .metadata
                                .parameters
                                .iter()
                                .any(|old| old.name == p.name)
                    })
                });
            if let Some(pos) = slot.position {
                let p = &params[pos];
                let index = p.index;
                if slot.edited {
                    slot.value = slot.value.clamp(p.min, p.max);
                    graph.set_parameter(index, slot.value);
                } else {
                    slot.value = graph.parameter_value(p.index).unwrap_or(p.default);
                }
            } else if !slot.edited {
                slot.value = original.default;
            }
        }
    }

    fn begin_block(&mut self) {
        if self.event_pending {
            return;
        }
        let exchange = &self.live.0;
        if let Some(old) = self.overflow.take() {
            self.overflow = exchange.retired.push(old).err();
        }
        // Bound work even if the producer keeps compiling during this callback.
        let count = exchange
            .incoming
            .len()
            .min(exchange.retired.capacity() - exchange.retired.len());
        for remaining in (0..count).rev() {
            if self.overflow.is_some() || self.live.0.retired.is_full() {
                break;
            }
            let Some(mut next) = self.live.0.incoming.pop() else {
                break;
            };
            if remaining == 0
                && next.rate == self.active.rate
                && next.generation > self.active.generation
            {
                next.graph
                    .transfer_persistent_state_from(&*self.active.graph);
                std::mem::swap(&mut self.active, &mut next);
                self.bind();
            }
            self.overflow = self.live.0.retired.push(next.graph).err();
        }
        self.live
            .0
            .active
            .fetch_max(self.active.generation, Ordering::Release);
        if self.reset_pending {
            self.reset();
        }
    }

    fn render(&mut self, ctx: &mut CustomProcessCtx<'_>, offset: usize, n: usize) {
        let range = offset..offset + n;
        let meta = self.active.graph.metadata();
        let ni = meta.num_audio_inputs;
        let no = meta.num_audio_outputs;
        for (port, pair) in self.inputs[..ni].chunks_mut(2).enumerate() {
            if let Some([left, right]) = ctx.input_audio(port) {
                if pair.len() == 1 {
                    for (dst, i) in pair[0][..n].iter_mut().zip(range.clone()) {
                        *dst = 0.5 * (left[i] + right[i]);
                    }
                } else {
                    pair[0][..n].copy_from_slice(&left[range.clone()]);
                    pair[1][..n].copy_from_slice(&right[range.clone()]);
                }
            } else {
                for channel in pair {
                    channel[..n].fill(0.);
                }
            }
        }
        let mut inputs: [&[f32]; MAX_YDSP_CHANNELS] = [&[]; MAX_YDSP_CHANNELS];
        let mut outputs: [&mut [f32]; MAX_YDSP_CHANNELS] = Default::default();
        for (dst, src) in inputs.iter_mut().zip(&self.inputs[..ni]) {
            *dst = &src[..n];
        }
        for (dst, src) in outputs.iter_mut().zip(&mut self.outputs[..no]) {
            src[..n].fill(0.);
            *dst = &mut src[..n];
        }
        self.active
            .graph
            .process(&inputs[..ni], &mut outputs[..no], n);
        for port in 0..ctx.output_count() {
            if let Some([left, right]) = ctx.output_audio(port) {
                let ch = 2 * port;
                if ch < no {
                    left[range.clone()].copy_from_slice(&self.outputs[ch][..n]);
                    right[range.clone()].copy_from_slice(&self.outputs[(ch + 1).min(no - 1)][..n]);
                } else {
                    left[range.clone()].fill(0.);
                    right[range.clone()].fill(0.);
                }
            }
        }
    }
}

impl CustomNode for YdspLiveNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        self.begin_block();
        self.event_pending = false;
        let frames = ctx.frames();
        for offset in (0..frames).step_by(self.block) {
            self.render(ctx, offset, self.block.min(frames - offset));
        }
        self.meters.fill(None);
        for meter in &self.active.graph.metadata().meters {
            if let Some(dst) = self.meters.get_mut(meter.index) {
                *dst = self.active.graph.meter(meter.index);
            }
        }
    }

    fn validate_parameter(&self, id: u32, value: f32) -> bool {
        value.is_finite() && (id as usize) < self.slots.len()
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !self.validate_parameter(id, value) {
            return false;
        }
        let slot = &mut self.slots[id as usize];
        slot.edited = true;
        slot.value = value;
        if let Some(pos) = slot.position {
            let p = &self.active.graph.metadata().parameters[pos];
            let index = p.index;
            slot.value = value.clamp(p.min, p.max);
            self.active.graph.set_parameter(index, slot.value);
        }
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.slots.get(id as usize).map(|s| s.value)
    }

    fn send_event(&mut self, event: EventKind) {
        if self.midi {
            self.begin_block();
            self.active.graph.push_midi(0, event);
            self.event_pending = true;
        }
    }

    fn meter(&self, band: usize) -> Option<f32> {
        self.meters.get(band).copied().flatten()
    }

    fn latency_samples(&self) -> usize {
        self.active.graph.metadata().latency_samples
    }

    fn reset(&mut self) {
        self.reset_pending = false;
        self.event_pending = false;
        self.active.graph.reset();
        self.meters.fill(None);
        self.bind();
    }

    fn apply_command(&mut self, opcode: u32, args: &[f32]) -> bool {
        match (opcode, args) {
            (cmd::RESET, []) => self.reset_pending = true,
            (cmd::SET_FAST_MATH, [value]) if matches!(*value, 0.0 | 1.0) => {
                self.live.0.fast_math.store(*value == 1., Ordering::Relaxed)
            }
            _ => return false,
        }
        true
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, _meta: &[f32], data: &[f32]) -> bool {
        slot == 0 && kind == RESOURCE_YDSP_SOURCE && self.live.resource(data)
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(old) = previous.as_any_mut().and_then(|p| p.downcast_mut::<Self>()) else {
            return false;
        };
        if !Arc::ptr_eq(&self.live.0, &old.live.0) {
            return false;
        }
        self.slots.copy_from_slice(&old.slots);
        if self.active.rate == old.active.rate && self.active.generation <= old.active.generation {
            std::mem::swap(&mut self.active, &mut old.active);
            self.event_pending = old.event_pending;
        } else {
            self.active
                .graph
                .transfer_persistent_state_from(&*old.active.graph);
        }
        self.reset_pending = old.reset_pending;
        self.bind();
        true
    }
}
