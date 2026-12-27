//! `HostedPluginNode` adapter onto Manifold's public `CustomNode` port.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, EventKind, GraphError, MAX_CUSTOM_PARAMETERS,
    MAX_CUSTOM_PORTS, NodeCapabilities, TransportState, resource,
};

use crate::backend::{
    HostedAudioConfig, HostedParamInfo, HostedPluginBackend, HostedPluginError, HostedPluginInfo,
};

pub const PENDING_MIDI_CAPACITY: usize = 256;
/// Headroom reserved inside `PENDING_MIDI_CAPACITY` so dense coalesced
/// continuous control/expression bursts never drop NoteOff, AllNotesOff,
/// Panic, or sustain/sostenuto pedal-up events.
const HOSTED_MIDI_RELEASE_RESERVE: usize = 32;
pub const PENDING_PARAM_CAPACITY: usize = 256;
pub const MIDI_OUT_CAPACITY: usize = 256;
/// Command opcode for [`HostedPluginNode::apply_command`]: capture plugin state into the
/// node's `resource::OPAQUE_STATE` export buffer. **Main-thread only** — call only while
/// the caller owns the plan off the real-time audio thread.
pub const CMD_SNAPSHOT_STATE: u32 = 1;
/// Command opcode for [`HostedPluginNode::apply_command`]: flush pending main-thread callbacks
/// requested by the hosted plugin. **Main-thread only** — call only while the caller owns
/// the plan off the real-time audio thread.
pub const CMD_FLUSH_MAIN_THREAD: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum MidiPriority {
    Release,
    NoteOrPedalDown,
    Continuous,
}

#[inline]
fn midi_priority(kind: EventKind) -> MidiPriority {
    match kind {
        EventKind::NoteOff { .. }
        | EventKind::NoteOffId { .. }
        | EventKind::AllNotesOff
        | EventKind::Panic
        | EventKind::ControlChange {
            controller: 120 | 123,
            ..
        } => MidiPriority::Release,
        EventKind::ControlChange {
            controller: 64 | 66,
            value,
            ..
        } => {
            if value < 64 {
                MidiPriority::Release
            } else {
                MidiPriority::NoteOrPedalDown
            }
        }
        EventKind::NoteOn { .. } | EventKind::NoteOnId { .. } => MidiPriority::NoteOrPedalDown,
        _ => MidiPriority::Continuous,
    }
}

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
    let max_audio_in = MAX_CUSTOM_PORTS.saturating_sub(usize::from(info.supports_midi_in));
    let audio_in_ports = (info.audio_inputs as usize).min(max_audio_in);
    let mut inputs = Vec::with_capacity(audio_in_ports + usize::from(info.supports_midi_in));
    for bus in 0..audio_in_ports {
        if bus == 0 {
            inputs.push(CustomPortSpec::audio("audio"));
        } else {
            inputs.push(CustomPortSpec::audio(format!("audio_{bus}")));
        }
    }
    if info.supports_midi_in {
        inputs.push(CustomPortSpec::midi("midi"));
    }

    let max_audio_out = MAX_CUSTOM_PORTS.saturating_sub(usize::from(info.supports_midi_out));
    let audio_out_ports = (info.audio_outputs as usize).min(max_audio_out);
    let mut outputs = Vec::with_capacity(audio_out_ports + usize::from(info.supports_midi_out));
    for bus in 0..audio_out_ports {
        if bus == 0 {
            outputs.push(CustomPortSpec::audio("out"));
        } else {
            outputs.push(CustomPortSpec::audio(format!("out_{bus}")));
        }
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
    audio_in_ports: usize,
    audio_out_ports: usize,
    midi_out_port: Option<usize>,
    last_peak: f32,
    state_snapshot: Option<Vec<u8>>,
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
        let max_audio_in = MAX_CUSTOM_PORTS.saturating_sub(usize::from(info.supports_midi_in));
        let audio_in_ports = (info.audio_inputs as usize).min(max_audio_in);
        let max_audio_out = MAX_CUSTOM_PORTS.saturating_sub(usize::from(info.supports_midi_out));
        let audio_out_ports = (info.audio_outputs as usize).min(max_audio_out);
        let midi_out_port = info.supports_midi_out.then_some(audio_out_ports);
        Self {
            backend,
            info,
            parameters,
            param_values,
            param_rules,
            max_frames,
            input_scratch: vec![0.0; audio_in_ports.saturating_mul(2).saturating_mul(max_frames)],
            output_scratch: vec![0.0; audio_out_ports.saturating_mul(2).saturating_mul(max_frames)],
            pending_midi: [(0, EventKind::AllNotesOff); PENDING_MIDI_CAPACITY],
            pending_midi_len: 0,
            pending_params: [(0, 0.0); PENDING_PARAM_CAPACITY],
            pending_params_len: 0,
            midi_out: Vec::with_capacity(MIDI_OUT_CAPACITY),
            audio_in_ports,
            audio_out_ports,
            midi_out_port,
            last_peak: 0.0,
            state_snapshot: None,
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
                self.state_snapshot = Some(bytes.clone());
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
                self.state_snapshot = Some(bytes.to_vec());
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
            self.last_peak = 0.0;
            return;
        }
        let max_frames = self.max_frames;
        let base_transport = ctx.transport();
        let span = ctx.transport_span();
        let transport = if span.valid {
            TransportState {
                playing: base_transport.playing
                    || span.end_ppq > span.start_ppq
                    || span.loop_wrap_sample >= 0,
                tempo_bpm: span.start_bpm,
                ppq_position: span.start_ppq,
                bar_start_ppq: span.bar_start_ppq,
                time_sig_num: span.time_sig_num,
                time_sig_den: span.time_sig_den,
                valid: true,
            }
        } else {
            base_transport
        };
        let audio_in_ports = self.audio_in_ports;
        let audio_out_ports = self.audio_out_ports;

        for bus in 0..audio_in_ports {
            let l_base = (bus * 2) * max_frames;
            let r_base = (bus * 2 + 1) * max_frames;
            self.input_scratch[l_base..l_base + frames].fill(0.0);
            self.input_scratch[r_base..r_base + frames].fill(0.0);
            if let Some([src_left, src_right]) = ctx.input_audio(bus) {
                let count = frames.min(src_left.len()).min(src_right.len());
                self.input_scratch[l_base..l_base + count].copy_from_slice(&src_left[..count]);
                self.input_scratch[r_base..r_base + count].copy_from_slice(&src_right[..count]);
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
        let input_count = audio_in_ports * 2;
        let output_count = audio_out_ports * 2;
        {
            for ch in 0..output_count {
                let base = ch * max_frames;
                output_scratch[base..base + frames].fill(0.0);
            }
            let mut inputs_array: [&[f32]; MAX_CUSTOM_PORTS * 2] = [&[]; MAX_CUSTOM_PORTS * 2];
            for (slot, chunk) in inputs_array
                .iter_mut()
                .zip(input_scratch.chunks_exact(max_frames))
                .take(input_count)
            {
                *slot = &chunk[..frames];
            }
            let mut outputs_array: [&mut [f32]; MAX_CUSTOM_PORTS * 2] =
                std::array::from_fn(|_| &mut [][..]);
            for (slot, chunk) in outputs_array
                .iter_mut()
                .zip(output_scratch.chunks_exact_mut(max_frames))
                .take(output_count)
            {
                *slot = &mut chunk[..frames];
            }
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

        let mut peak = 0.0f32;
        for bus in 0..audio_out_ports {
            let l_base = (bus * 2) * max_frames;
            let r_base = (bus * 2 + 1) * max_frames;
            if bus == 0 {
                for &s in &self.output_scratch[l_base..l_base + frames] {
                    if s.is_finite() {
                        peak = peak.max(s.abs());
                    }
                }
                for &s in &self.output_scratch[r_base..r_base + frames] {
                    if s.is_finite() {
                        peak = peak.max(s.abs());
                    }
                }
            }
            if let Some([dst_left, dst_right]) = ctx.output_audio(bus) {
                let count = frames.min(dst_left.len()).min(dst_right.len());
                dst_left[..count].copy_from_slice(&self.output_scratch[l_base..l_base + count]);
                dst_right[..count].copy_from_slice(&self.output_scratch[r_base..r_base + count]);
            }
        }
        self.last_peak = peak;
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
        let priority = midi_priority(event);
        let limit = match priority {
            MidiPriority::Release => PENDING_MIDI_CAPACITY,
            MidiPriority::NoteOrPedalDown | MidiPriority::Continuous => {
                PENDING_MIDI_CAPACITY - HOSTED_MIDI_RELEASE_RESERVE
            }
        };
        if self.pending_midi_len < limit {
            self.pending_midi[self.pending_midi_len] = (0, event);
            self.pending_midi_len += 1;
            return;
        }
        if priority == MidiPriority::Continuous {
            return;
        }
        // Shed the newest continuous event first; releases may shed a NoteOn
        // only as a last resort so NoteOff/Panic/pedal-up never drop.
        let evict_index = self.pending_midi[..self.pending_midi_len]
            .iter()
            .rposition(|&(_, queued)| midi_priority(queued) == MidiPriority::Continuous)
            .or_else(|| {
                if priority == MidiPriority::Release {
                    self.pending_midi[..self.pending_midi_len]
                        .iter()
                        .rposition(|&(_, queued)| midi_priority(queued) != MidiPriority::Release)
                } else {
                    None
                }
            });
        if let Some(index) = evict_index {
            self.pending_midi
                .copy_within(index + 1..self.pending_midi_len, index);
            self.pending_midi[self.pending_midi_len - 1] = (0, event);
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

    fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
        let Some(port) = self.midi_out_port else {
            self.midi_out.clear();
            return 0;
        };
        let count = self.midi_out.len().min(out.len());
        for (slot, &(offset, event)) in out[..count].iter_mut().zip(&self.midi_out[..count]) {
            *slot = (port, offset, event);
        }
        self.midi_out.clear();
        count
    }

    fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.last_peak),
            _ => None,
        }
    }

    fn reset(&mut self) {
        self.pending_midi_len = 0;
        self.pending_params_len = 0;
        self.midi_out.clear();
        self.last_peak = 0.0;
        self.backend.reset();
    }

    fn latency_samples(&self) -> usize {
        self.backend.latency_samples() as usize
    }

    fn tail_samples(&self) -> Option<u32> {
        self.backend.tail_samples()
    }

    /// Main-thread-only host commands (`CMD_SNAPSHOT_STATE`, `CMD_FLUSH_MAIN_THREAD`).
    /// Callers must invoke these off the real-time audio thread while owning the plan.
    fn apply_command(&mut self, opcode: u32, _args: &[f32]) -> bool {
        match opcode {
            CMD_SNAPSHOT_STATE => self.save_state().is_ok(),
            CMD_FLUSH_MAIN_THREAD => {
                self.flush_main_thread_callbacks();
                true
            }
            _ => false,
        }
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        if slot != 0 || kind != resource::OPAQUE_STATE {
            return false;
        }
        let mut bytes = Vec::new();
        if !resource::decode_opaque_bytes(meta, data, &mut bytes) {
            return false;
        }
        self.load_state(&bytes).is_ok()
    }

    fn export_resource(
        &self,
        slot: u32,
        kind: u32,
        offset: u32,
        meta_out: &mut [f32],
        data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        if slot != 0 || kind != resource::OPAQUE_STATE {
            return None;
        }
        let bytes = self.state_snapshot.as_deref()?;
        let total_floats = resource::opaque_state_float_len(bytes.len());
        if meta_out.is_empty() && data_out.is_empty() {
            return Some((2, total_floats));
        }
        let meta = resource::encode_opaque_meta(bytes.len());
        let meta_written = meta.len().min(meta_out.len());
        meta_out[..meta_written].copy_from_slice(&meta[..meta_written]);
        let data_written = resource::encode_opaque_bytes_at(bytes, offset as usize, data_out);
        Some((meta_written, data_written))
    }

    fn transfer_state_from(&mut self, previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        let Some(prev) = previous.as_any_mut().and_then(|a| a.downcast_mut::<Self>()) else {
            return false;
        };
        if self.info.id != prev.info.id
            || self.max_frames != prev.max_frames
            || self.audio_in_ports != prev.audio_in_ports
            || self.audio_out_ports != prev.audio_out_ports
        {
            return false;
        }
        // O(1) audio-thread-safe swap: moves the live plugin backend and caches
        // across the graph hot-swap with zero allocation, zero locks, and zero
        // main-thread CLAP calls on the audio callback.
        std::mem::swap(&mut self.backend, &mut prev.backend);
        std::mem::swap(&mut self.param_values, &mut prev.param_values);
        std::mem::swap(&mut self.pending_midi, &mut prev.pending_midi);
        std::mem::swap(&mut self.pending_midi_len, &mut prev.pending_midi_len);
        std::mem::swap(&mut self.pending_params, &mut prev.pending_params);
        std::mem::swap(&mut self.pending_params_len, &mut prev.pending_params_len);
        std::mem::swap(&mut self.midi_out, &mut prev.midi_out);
        std::mem::swap(&mut self.last_peak, &mut prev.last_peak);
        std::mem::swap(&mut self.state_snapshot, &mut prev.state_snapshot);
        true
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

    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities {
            transfers_state: true,
            transfers_live_state: true,
            ..NodeCapabilities::NONE
        }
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::ThreadId;

    use manifold_node::TransportState;

    use super::*;
    use crate::backend::HostedMainThreadRequests;

    #[derive(Clone)]
    struct ThreadTrackingBackend {
        info: HostedPluginInfo,
        save_calls: Arc<AtomicUsize>,
        flush_calls: Arc<AtomicUsize>,
        save_threads: Arc<Mutex<Vec<ThreadId>>>,
        flush_threads: Arc<Mutex<Vec<ThreadId>>>,
    }

    impl ThreadTrackingBackend {
        fn new() -> Self {
            Self {
                info: HostedPluginInfo {
                    id: "test.thread-tracking".into(),
                    name: "Thread Tracking".into(),
                    vendor: "Manifold".into(),
                    version: "1.0.0".into(),
                    audio_inputs: 1,
                    audio_outputs: 1,
                    supports_midi_in: false,
                    supports_midi_out: false,
                },
                save_calls: Arc::new(AtomicUsize::new(0)),
                flush_calls: Arc::new(AtomicUsize::new(0)),
                save_threads: Arc::new(Mutex::new(Vec::new())),
                flush_threads: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl HostedPluginBackend for ThreadTrackingBackend {
        fn info(&self) -> &HostedPluginInfo {
            &self.info
        }

        fn parameters(&self) -> &[HostedParamInfo] {
            &[]
        }

        fn activate(&mut self, _: f64, _: u32, _: u32) -> Result<(), HostedPluginError> {
            Ok(())
        }

        fn deactivate(&mut self) {}

        fn start_processing(&mut self) -> Result<(), HostedPluginError> {
            Ok(())
        }

        fn stop_processing(&mut self) {}

        fn process(
            &mut self,
            _: &[&[f32]],
            _: &mut [&mut [f32]],
            _: &[(usize, EventKind)],
            _: &[(u32, f64)],
            _: &mut Vec<(usize, EventKind)>,
            _: TransportState,
            _: usize,
        ) {
        }

        fn set_parameter_immediate(&mut self, _: u32, _: f64) -> bool {
            false
        }

        fn get_parameter(&self, _: u32) -> Option<f64> {
            None
        }

        fn latency_samples(&self) -> u32 {
            0
        }

        fn tail_samples(&self) -> Option<u32> {
            None
        }

        fn save_state(&mut self) -> Result<Vec<u8>, HostedPluginError> {
            self.save_calls.fetch_add(1, Ordering::AcqRel);
            self.save_threads
                .lock()
                .unwrap()
                .push(std::thread::current().id());
            Ok(vec![1, 2, 3])
        }

        fn load_state(&mut self, _: &[u8]) -> Result<(), HostedPluginError> {
            Ok(())
        }

        fn take_main_thread_requests(&self) -> HostedMainThreadRequests {
            HostedMainThreadRequests::default()
        }

        fn flush_main_thread_callbacks(&mut self) {
            self.flush_calls.fetch_add(1, Ordering::AcqRel);
            self.flush_threads
                .lock()
                .unwrap()
                .push(std::thread::current().id());
        }

        fn reset(&mut self) {}
    }

    #[test]
    fn send_event_preserves_releases_pedals_and_note_ons_under_continuous_burst() {
        let backend = ThreadTrackingBackend::new();
        let mut node = HostedPluginNode::new(backend, 64);

        // Flood with 256 continuous events (exceeding PENDING_MIDI_CAPACITY).
        for i in 0..PENDING_MIDI_CAPACITY {
            node.send_event(EventKind::PitchBend {
                channel: 0,
                value: (i as u16) * 32,
            });
        }
        assert_eq!(
            node.pending_midi_len,
            PENDING_MIDI_CAPACITY - HOSTED_MIDI_RELEASE_RESERVE
        );

        // Subsequent NoteOn, sustain pedal-up (CC64=0), and NoteOff must all be admitted.
        let note_on = EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        };
        let pedal_up = EventKind::ControlChange {
            channel: 0,
            controller: 64,
            value: 0,
        };
        let note_off = EventKind::NoteOff {
            channel: 0,
            note: 60,
        };
        node.send_event(note_on);
        node.send_event(pedal_up);
        node.send_event(note_off);

        let queued = &node.pending_midi[..node.pending_midi_len];
        assert!(queued.iter().any(|&(_, ev)| ev == note_on));
        assert!(queued.iter().any(|&(_, ev)| ev == pedal_up));
        assert!(queued.iter().any(|&(_, ev)| ev == note_off));
    }
}
