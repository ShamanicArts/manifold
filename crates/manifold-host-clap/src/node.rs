//! `HostedPluginNode` adapter onto Manifold's public `CustomNode` port.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, EventKind, GraphError, MAX_CUSTOM_PARAMETERS,
};

use crate::backend::{
    HostedAudioConfig, HostedParamInfo, HostedPluginBackend, HostedPluginError, HostedPluginInfo,
};

pub const PENDING_MIDI_CAPACITY: usize = 256;
pub const PENDING_PARAM_CAPACITY: usize = 256;
pub const MIDI_OUT_CAPACITY: usize = 256;

#[derive(Clone, Copy)]
struct ParamRule {
    min: f64,
    max: f64,
    readonly: bool,
}

fn clamp_parameter(value: f64, min: f64, max: f64) -> f64 {
    if !value.is_finite() {
        return min;
    }
    if !min.is_finite() || !max.is_finite() || min > max {
        return 0.0;
    }
    if value < min {
        min
    } else if value > max {
        max
    } else {
        value
    }
}

fn sanitize_parameter_name(raw: &str, id: u32, used: &mut HashSet<String>) -> String {
    let mut name: String = raw
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .take(56)
        .collect();
    if name.is_empty() {
        name = format!("param_{id}");
    }
    if used.insert(name.clone()) {
        return name;
    }
    let base = format!("{name}_{id}");
    let mut candidate = base.clone();
    let mut suffix = 1u32;
    while !used.insert(candidate.clone()) {
        candidate = format!("{base}_{suffix}");
        suffix = suffix.saturating_add(1);
    }
    candidate
}

pub(crate) fn build_node_spec(
    info: &HostedPluginInfo,
    parameters: &[HostedParamInfo],
) -> Result<CustomNodeSpec, HostedPluginError> {
    let mut inputs = Vec::new();
    if info.audio_inputs > 0 {
        inputs.push(CustomPortSpec::audio("audio"));
    }
    if info.supports_midi_in {
        inputs.push(CustomPortSpec::midi("midi"));
    }
    let mut outputs = Vec::new();
    if info.audio_outputs > 0 {
        outputs.push(CustomPortSpec::audio("out"));
    }
    if info.supports_midi_out {
        outputs.push(CustomPortSpec::midi("midi_out"));
    }

    let mut used_names = HashSet::with_capacity(parameters.len().min(MAX_CUSTOM_PARAMETERS));
    let mut specs = Vec::with_capacity(parameters.len().min(MAX_CUSTOM_PARAMETERS));
    for parameter in parameters.iter().take(MAX_CUSTOM_PARAMETERS) {
        if !parameter.min.is_finite()
            || !parameter.max.is_finite()
            || !parameter.default.is_finite()
            || parameter.min > parameter.max
        {
            return Err(HostedPluginError::InvalidConfig);
        }
        let min = parameter.min as f32;
        let max = parameter.max as f32;
        if !min.is_finite() || !max.is_finite() || min > max {
            return Err(HostedPluginError::InvalidConfig);
        }
        let default = (parameter.default as f32).clamp(min, max);
        let name = sanitize_parameter_name(&parameter.name, parameter.id, &mut used_names);
        let label = if parameter.name.trim().is_empty() {
            name.clone()
        } else {
            parameter.name.trim().to_owned()
        };
        let spec = CustomParamSpec {
            id: parameter.id,
            name,
            label,
            unit: String::new(),
            min,
            max,
            default,
            discrete: parameter.stepped,
        };
        if !spec.valid() {
            return Err(HostedPluginError::InvalidConfig);
        }
        specs.push(spec);
    }

    let spec = CustomNodeSpec {
        type_id: format!("hosted/{}", info.id),
        display_name: if info.name.trim().is_empty() {
            info.id.clone()
        } else {
            info.name.clone()
        },
        version: if info.version.trim().is_empty() {
            "0.1.0".to_owned()
        } else {
            info.version.clone()
        },
        inputs,
        outputs,
        parameters: specs,
    };
    if !spec.valid() {
        return Err(HostedPluginError::InvalidConfig);
    }
    Ok(spec)
}

/// Real-time-safe `CustomNode` adapter around any [`HostedPluginBackend`].
pub struct HostedPluginNode<B: HostedPluginBackend> {
    backend: B,
    info: HostedPluginInfo,
    parameters: Vec<HostedParamInfo>,
    param_values: HashMap<u32, f64>,
    param_rules: HashMap<u32, ParamRule>,
    max_frames: usize,
    input_scratch: Vec<f32>,
    output_scratch: Vec<f32>,
    pending_midi: [(usize, EventKind); PENDING_MIDI_CAPACITY],
    pending_midi_len: usize,
    pending_params: [(u32, f64); PENDING_PARAM_CAPACITY],
    pending_params_len: usize,
    midi_out: Vec<(usize, EventKind)>,
    audio_in_port: Option<usize>,
    audio_out_port: Option<usize>,
    midi_out_port: Option<usize>,
}

impl<B: HostedPluginBackend> HostedPluginNode<B> {
    pub fn new(backend: B, max_frames: usize) -> Self {
        let max_frames = max_frames.max(1);
        let info = backend.info().clone();
        let parameters = backend.parameters().to_vec();
        let mut param_values = HashMap::with_capacity(parameters.len());
        let mut param_rules = HashMap::with_capacity(parameters.len());
        for parameter in &parameters {
            let value = clamp_parameter(
                backend
                    .get_parameter(parameter.id)
                    .filter(|value| value.is_finite())
                    .unwrap_or(parameter.default),
                parameter.min,
                parameter.max,
            );
            param_values.insert(parameter.id, value);
            param_rules.insert(
                parameter.id,
                ParamRule {
                    min: parameter.min,
                    max: parameter.max,
                    readonly: parameter.readonly,
                },
            );
        }
        let audio_in_port = (info.audio_inputs > 0).then_some(0);
        let audio_out_port = (info.audio_outputs > 0).then_some(0);
        let midi_out_port = info
            .supports_midi_out
            .then_some(usize::from(info.audio_outputs > 0));
        Self {
            backend,
            info,
            parameters,
            param_values,
            param_rules,
            max_frames,
            input_scratch: vec![0.0; max_frames.saturating_mul(2)],
            output_scratch: vec![0.0; max_frames.saturating_mul(2)],
            pending_midi: [(0, EventKind::AllNotesOff); PENDING_MIDI_CAPACITY],
            pending_midi_len: 0,
            pending_params: [(0, 0.0); PENDING_PARAM_CAPACITY],
            pending_params_len: 0,
            midi_out: Vec::with_capacity(MIDI_OUT_CAPACITY),
            audio_in_port,
            audio_out_port,
            midi_out_port,
        }
    }

    pub fn backend(&self) -> &B {
        &self.backend
    }

    pub fn backend_mut(&mut self) -> &mut B {
        &mut self.backend
    }

    pub fn latency_samples(&self) -> usize {
        self.backend.latency_samples() as usize
    }

    pub fn tail_samples(&self) -> Option<u32> {
        self.backend.tail_samples()
    }

    pub fn save_state(&mut self) -> Result<Vec<u8>, HostedPluginError> {
        let was_processing = self.backend.is_processing();
        if was_processing {
            self.backend.stop_processing();
        }
        for slot in &self.pending_params[..self.pending_params_len] {
            let _ = self.backend.set_parameter_immediate(slot.0, slot.1);
        }
        self.pending_params_len = 0;
        let result = self.backend.save_state();
        let restart = if was_processing {
            self.backend.start_processing()
        } else {
            Ok(())
        };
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

    pub fn load_state(&mut self, bytes: &[u8]) -> Result<(), HostedPluginError> {
        let was_processing = self.backend.is_processing();
        if was_processing {
            self.backend.stop_processing();
        }
        let result = self.backend.load_state(bytes);
        let restart = if was_processing {
            self.backend.start_processing()
        } else {
            Ok(())
        };
        match result {
            Ok(()) => {
                self.pending_params_len = 0;
                self.pending_midi_len = 0;
                self.midi_out.clear();
                self.refresh_parameter_cache();
                restart?;
                Ok(())
            }
            Err(error) => {
                let _ = restart;
                Err(error)
            }
        }
    }

    pub fn flush_main_thread_callbacks(&mut self) {
        self.backend.flush_main_thread_callbacks();
    }

    fn refresh_parameter_cache(&mut self) {
        for parameter in &self.parameters {
            let value = clamp_parameter(
                self.backend
                    .get_parameter(parameter.id)
                    .filter(|value| value.is_finite())
                    .unwrap_or(parameter.default),
                parameter.min,
                parameter.max,
            );
            if let Some(slot) = self.param_values.get_mut(&parameter.id) {
                *slot = value;
            }
        }
    }

    fn parameter_valid(&self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        let Some(rule) = self.param_rules.get(&id) else {
            return false;
        };
        if rule.readonly {
            return false;
        }
        let min = rule.min as f32;
        let max = rule.max as f32;
        value >= min && value <= max
    }
}

impl<B: HostedPluginBackend + 'static> CustomNode for HostedPluginNode<B> {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.max_frames);
        if frames == 0 {
            return;
        }
        let max_frames = self.max_frames;
        let transport = ctx.transport();
        let audio_in_port = self.audio_in_port;
        let audio_out_port = self.audio_out_port;
        let has_audio_in = self.info.audio_inputs > 0;
        let has_audio_out = self.info.audio_outputs > 0;

        {
            let scratch = &mut self.input_scratch;
            let (left, right) = scratch.split_at_mut(max_frames);
            left[..frames].fill(0.0);
            right[..frames].fill(0.0);
            if let Some(port) = audio_in_port
                && let Some([src_left, src_right]) = ctx.input_audio(port)
            {
                let count = frames.min(src_left.len()).min(src_right.len());
                left[..count].copy_from_slice(&src_left[..count]);
                right[..count].copy_from_slice(&src_right[..count]);
            }
        }

        let Self {
            backend,
            input_scratch,
            output_scratch,
            pending_midi,
            pending_midi_len,
            pending_params,
            pending_params_len,
            midi_out,
            ..
        } = self;
        let midi_len = (*pending_midi_len).min(PENDING_MIDI_CAPACITY);
        let param_len = (*pending_params_len).min(PENDING_PARAM_CAPACITY);
        {
            let (in_left, in_right) = input_scratch.split_at_mut(max_frames);
            let (out_left, out_right) = output_scratch.split_at_mut(max_frames);
            out_left[..frames].fill(0.0);
            out_right[..frames].fill(0.0);
            let inputs_array: [&[f32]; 2] = [&in_left[..frames], &in_right[..frames]];
            let mut outputs_array: [&mut [f32]; 2] =
                [&mut out_left[..frames], &mut out_right[..frames]];
            let input_count = if has_audio_in { 2 } else { 0 };
            let output_count = if has_audio_out { 2 } else { 0 };
            midi_out.clear();
            backend.process(
                &inputs_array[..input_count],
                &mut outputs_array[..output_count],
                &pending_midi[..midi_len],
                &pending_params[..param_len],
                midi_out,
                transport,
                frames,
            );
            *pending_midi_len = 0;
            *pending_params_len = 0;
        }

        if let Some(port) = audio_out_port
            && let Some([dst_left, dst_right]) = ctx.output_audio(port)
        {
            let count = frames.min(dst_left.len()).min(dst_right.len());
            let (out_left, out_right) = self.output_scratch.split_at(max_frames);
            dst_left[..count].copy_from_slice(&out_left[..count]);
            dst_right[..count].copy_from_slice(&out_right[..count]);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !self.parameter_valid(id, value) {
            return false;
        }
        let Some(rule) = self.param_rules.get(&id).copied() else {
            return false;
        };
        let value_f64 = clamp_parameter(f64::from(value), rule.min, rule.max);
        let mut coalesced = false;
        for slot in &mut self.pending_params[..self.pending_params_len] {
            if slot.0 == id {
                slot.1 = value_f64;
                coalesced = true;
                break;
            }
        }
        if !coalesced {
            if self.pending_params_len >= PENDING_PARAM_CAPACITY {
                return false;
            }
            self.pending_params[self.pending_params_len] = (id, value_f64);
            self.pending_params_len += 1;
        }
        if let Some(slot) = self.param_values.get_mut(&id) {
            *slot = value_f64;
        }
        true
    }

    fn validate_parameter(&self, id: u32, value: f32) -> bool {
        self.parameter_valid(id, value)
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.param_values.get(&id).map(|value| *value as f32)
    }

    fn send_event(&mut self, event: EventKind) {
        if self.pending_midi_len < PENDING_MIDI_CAPACITY {
            self.pending_midi[self.pending_midi_len] = (0, event);
            self.pending_midi_len += 1;
        }
    }

    fn drain_midi_output(&mut self, out: &mut [(usize, EventKind)]) -> usize {
        let Some(port) = self.midi_out_port else {
            self.midi_out.clear();
            return 0;
        };
        let count = self.midi_out.len().min(out.len());
        for (slot, &(_, event)) in out[..count].iter_mut().zip(&self.midi_out[..count]) {
            *slot = (port, event);
        }
        self.midi_out.clear();
        count
    }

    fn reset(&mut self) {
        self.pending_midi_len = 0;
        self.pending_params_len = 0;
        self.midi_out.clear();
        self.backend.reset();
    }

    fn latency_samples(&self) -> usize {
        self.backend.latency_samples() as usize
    }

    fn tail_samples(&self) -> Option<u32> {
        self.backend.tail_samples()
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

/// `CustomNodeFactory` for any [`HostedPluginBackend`] type.
pub struct HostedPluginFactory<B: HostedPluginBackend + 'static> {
    spec: CustomNodeSpec,
    info: HostedPluginInfo,
    parameters: Vec<HostedParamInfo>,
    build: Arc<dyn Fn() -> Result<B, HostedPluginError> + Send + Sync>,
}

impl<B: HostedPluginBackend + 'static> HostedPluginFactory<B> {
    pub fn new(
        info: HostedPluginInfo,
        parameters: Vec<HostedParamInfo>,
        build: impl Fn() -> Result<B, HostedPluginError> + Send + Sync + 'static,
    ) -> Result<Self, HostedPluginError> {
        let spec = build_node_spec(&info, &parameters)?;
        Ok(Self {
            spec,
            info,
            parameters,
            build: Arc::new(build),
        })
    }

    pub fn info(&self) -> &HostedPluginInfo {
        &self.info
    }

    pub fn parameters(&self) -> &[HostedParamInfo] {
        &self.parameters
    }
}

impl<B: HostedPluginBackend + 'static> CustomNodeFactory for HostedPluginFactory<B> {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let config_valid = HostedAudioConfig {
            sample_rate: f64::from(sample_rate),
            min_frames: 1,
            max_frames: u32::try_from(max_frames).map_err(|_| GraphError::InvalidPreparation)?,
            audio_inputs: self.info.audio_inputs,
            audio_outputs: self.info.audio_outputs,
        };
        if !config_valid.valid() {
            return Err(GraphError::InvalidPreparation);
        }
        let mut backend = (self.build)().map_err(|_| GraphError::InvalidPreparation)?;
        backend
            .activate(
                config_valid.sample_rate,
                config_valid.min_frames,
                config_valid.max_frames,
            )
            .map_err(|_| GraphError::InvalidPreparation)?;
        if backend.start_processing().is_err() {
            backend.deactivate();
            return Err(GraphError::InvalidPreparation);
        }
        let mut node = HostedPluginNode::new(backend, max_frames);
        for (name, value) in &config.values {
            if let Some(parameter) = self.spec.parameters.iter().find(|p| p.name == *name) {
                let _ = node.set_parameter(parameter.id, *value as f32);
            }
        }
        Ok(Box::new(node))
    }
}
