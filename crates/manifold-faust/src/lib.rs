//! Pure-MIT opt-in adapter bridging Faust-compiled Rust DSP into Manifold's
//! `manifold-node-v1` (`CustomNode` + `CustomNodeFactory`) port.
//!
//! # Licensing boundary
//!
//! This crate is 100% MIT-licensed and depends **only** on `manifold-node`.
//! Manifold ships zero GPL/LGPL/AGPL code and never links `libfaust` or any
//! copyleft compiler library into the core workspace. Downstream authors who
//! choose to compile `.dsp` files with `faust -lang rust` (or embed `libfaust`
//! under their own chosen license) can drop any [`FaustDsp`] implementation
//! straight into Manifold graphs, dynamic `.wasm` packs, or CLAP/VST3/AUv3
//! plug-ins through [`FaustNodeFactory`] and [`FaustNodeAdapter`].
//!
//! # Real-time audio thread discipline
//!
//! - [`FaustNodeFactory::prepare`] runs off the audio thread, initializes the
//!   Faust DSP instance, and preallocates bounded planar staging buffers.
//! - [`FaustNodeAdapter::process`] performs **zero heap allocations**, zero
//!   locks, and zero I/O. Stack-allocated slice views bridge Manifold's planar
//!   `CustomProcessCtx` directly into `FaustDsp::compute`.
//! - If a Faust DSP declares the standard Faust polyphony parameters (`freq`,
//!   `gate`, and optionally `gain`), the adapter automatically exposes a typed
//!   `midi` input port and translates `NoteOn`/`NoteOff`/`AllNotesOff` events
//!   into `freq` (Hz), `gate` (`0.0`/`1.0`), and `gain` (`0.0..=1.0`).

use std::sync::Arc;

use manifold_node::GraphError;
use manifold_node::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, MAX_CUSTOM_PARAMETERS, MAX_CUSTOM_PORTS,
};
use manifold_node::events::EventKind;

/// Maximum planar audio channels bridged per Faust DSP instance (8 stereo ports = 16 channels).
pub const MAX_FAUST_CHANNELS: usize = MAX_CUSTOM_PORTS * 2;

/// Kind of Faust UI control declared in `build_user_interface`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaustParamKind {
    Slider,
    NumEntry,
    Toggle,
    Button,
}

/// Metadata collected from a Faust `build_user_interface` walk.
#[derive(Clone, Debug, PartialEq)]
pub struct FaustParamMeta {
    pub index: usize,
    pub path: String,
    pub name: String,
    pub label: String,
    pub unit: String,
    pub min: f32,
    pub max: f32,
    pub init: f32,
    pub step: f32,
    pub kind: FaustParamKind,
}

/// Minimal UI builder trait matching Faust's `UI` reflection callbacks.
pub trait FaustUi {
    fn open_tab_box(&mut self, _label: &str) {}
    fn open_horizontal_box(&mut self, _label: &str) {}
    fn open_vertical_box(&mut self, _label: &str) {}
    fn close_box(&mut self) {}

    fn declare(&mut self, _param_index: Option<usize>, _key: &str, _value: &str) {}

    fn add_button(&mut self, label: &str, param_index: usize);
    fn add_check_button(&mut self, label: &str, param_index: usize);

    #[allow(clippy::too_many_arguments)]
    fn add_vertical_slider(
        &mut self,
        label: &str,
        param_index: usize,
        init: f32,
        min: f32,
        max: f32,
        step: f32,
    );

    #[allow(clippy::too_many_arguments)]
    fn add_horizontal_slider(
        &mut self,
        label: &str,
        param_index: usize,
        init: f32,
        min: f32,
        max: f32,
        step: f32,
    );

    #[allow(clippy::too_many_arguments)]
    fn add_num_entry(
        &mut self,
        label: &str,
        param_index: usize,
        init: f32,
        min: f32,
        max: f32,
        step: f32,
    );
}

/// Portable DSP trait mirroring the structs emitted by `faust -lang rust`.
pub trait FaustDsp: Send + Sync + 'static {
    fn get_num_inputs(&self) -> i32;
    fn get_num_outputs(&self) -> i32;
    fn init(&mut self, sample_rate: i32);
    fn instance_clear(&mut self);
    fn instance_reset_user_interface(&mut self);
    fn build_user_interface(&mut self, ui: &mut dyn FaustUi);
    fn get_param(&self, index: usize) -> Option<f32>;
    fn set_param(&mut self, index: usize, value: f32);
    fn compute(&mut self, count: i32, inputs: &[&[f32]], outputs: &mut [&mut [f32]]);

    /// Optional algorithmic latency reported to Manifold PDC (default `0`).
    fn latency_samples(&self) -> usize {
        0
    }
}

/// Collects Faust UI declarations into Manifold-compatible parameter metadata.
#[derive(Default)]
pub struct FaustUiCollector {
    groups: Vec<String>,
    pending_unit: Option<String>,
    params: Vec<FaustParamMeta>,
}

impl FaustUiCollector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn params(&self) -> &[FaustParamMeta] {
        &self.params
    }

    pub fn into_params(self) -> Vec<FaustParamMeta> {
        self.params
    }

    #[allow(clippy::too_many_arguments)]
    fn push_param(
        &mut self,
        label: &str,
        param_index: usize,
        init: f32,
        min: f32,
        max: f32,
        step: f32,
        kind: FaustParamKind,
    ) {
        if self.params.len() >= MAX_CUSTOM_PARAMETERS {
            self.pending_unit = None;
            return;
        }
        let unit = self.pending_unit.take().unwrap_or_default();
        let path = if self.groups.is_empty() {
            label.to_string()
        } else {
            format!("{}/{}", self.groups.join("/"), label)
        };
        let base_name = sanitize_identifier(label);
        let mut name = base_name.clone();
        let mut suffix = 2usize;
        while self.params.iter().any(|p| p.name == name) {
            name = format!("{base_name}_{suffix}");
            suffix += 1;
        }
        let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
        let clamped_init = init.clamp(lo, hi);
        self.params.push(FaustParamMeta {
            index: param_index,
            path,
            name,
            label: if label.trim().is_empty() {
                format!("Param {param_index}")
            } else {
                label.trim().to_string()
            },
            unit,
            min: lo,
            max: hi,
            init: clamped_init,
            step: step.max(0.0),
            kind,
        });
    }
}

impl FaustUi for FaustUiCollector {
    fn open_tab_box(&mut self, label: &str) {
        self.groups.push(label.to_string());
    }

    fn open_horizontal_box(&mut self, label: &str) {
        self.groups.push(label.to_string());
    }

    fn open_vertical_box(&mut self, label: &str) {
        self.groups.push(label.to_string());
    }

    fn close_box(&mut self) {
        self.groups.pop();
    }

    fn declare(&mut self, _param_index: Option<usize>, key: &str, value: &str) {
        if key.eq_ignore_ascii_case("unit") {
            self.pending_unit = Some(value.to_string());
        }
    }

    fn add_button(&mut self, label: &str, param_index: usize) {
        self.push_param(
            label,
            param_index,
            0.0,
            0.0,
            1.0,
            1.0,
            FaustParamKind::Button,
        );
    }

    fn add_check_button(&mut self, label: &str, param_index: usize) {
        self.push_param(
            label,
            param_index,
            0.0,
            0.0,
            1.0,
            1.0,
            FaustParamKind::Toggle,
        );
    }

    fn add_vertical_slider(
        &mut self,
        label: &str,
        param_index: usize,
        init: f32,
        min: f32,
        max: f32,
        step: f32,
    ) {
        self.push_param(
            label,
            param_index,
            init,
            min,
            max,
            step,
            FaustParamKind::Slider,
        );
    }

    fn add_horizontal_slider(
        &mut self,
        label: &str,
        param_index: usize,
        init: f32,
        min: f32,
        max: f32,
        step: f32,
    ) {
        self.push_param(
            label,
            param_index,
            init,
            min,
            max,
            step,
            FaustParamKind::Slider,
        );
    }

    fn add_num_entry(
        &mut self,
        label: &str,
        param_index: usize,
        init: f32,
        min: f32,
        max: f32,
        step: f32,
    ) {
        self.push_param(
            label,
            param_index,
            init,
            min,
            max,
            step,
            FaustParamKind::NumEntry,
        );
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct MidiParamBinding {
    freq_param: Option<usize>,
    gate_param: Option<usize>,
    gain_param: Option<usize>,
    bend_semitones: f32,
}

impl MidiParamBinding {
    fn detect(params: &[FaustParamMeta]) -> Self {
        let mut binding = Self {
            freq_param: None,
            gate_param: None,
            gain_param: None,
            bend_semitones: 2.0,
        };
        for p in params {
            match p.name.as_str() {
                "freq" | "frequency" => binding.freq_param = Some(p.index),
                "gate" => binding.gate_param = Some(p.index),
                "gain" | "vel" | "velocity" => binding.gain_param = Some(p.index),
                _ => {}
            }
        }
        binding
    }

    fn has_midi(&self) -> bool {
        self.freq_param.is_some() || self.gate_param.is_some()
    }
}

/// Real-time-safe Manifold [`CustomNode`] wrapping any [`FaustDsp`].
pub struct FaustNodeAdapter<D: FaustDsp> {
    dsp: D,
    num_inputs: usize,
    num_outputs: usize,
    params: Arc<[FaustParamMeta]>,
    midi: MidiParamBinding,
    active_note: Option<u8>,
    pitch_bend_ratio: f32,
    in_bufs: Vec<Vec<f32>>,
    out_bufs: Vec<Vec<f32>>,
    max_frames: usize,
}

impl<D: FaustDsp> FaustNodeAdapter<D> {
    fn new(
        mut dsp: D,
        params: Arc<[FaustParamMeta]>,
        midi: MidiParamBinding,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Self, GraphError> {
        let num_inputs = dsp.get_num_inputs().max(0) as usize;
        let num_outputs = dsp.get_num_outputs().max(0) as usize;
        if num_inputs > MAX_FAUST_CHANNELS || num_outputs > MAX_FAUST_CHANNELS {
            return Err(GraphError::InvalidPreparation);
        }
        dsp.init(sample_rate.round().max(1.0) as i32);
        dsp.instance_reset_user_interface();
        let cap = max_frames.max(1);
        let in_bufs = (0..num_inputs).map(|_| vec![0.0; cap]).collect();
        let out_bufs = (0..num_outputs).map(|_| vec![0.0; cap]).collect();
        Ok(Self {
            dsp,
            num_inputs,
            num_outputs,
            params,
            midi,
            active_note: None,
            pitch_bend_ratio: 1.0,
            in_bufs,
            out_bufs,
            max_frames: cap,
        })
    }

    fn apply_midi_freq(&mut self, note: u8) {
        if let Some(freq_idx) = self.midi.freq_param {
            let hz = 440.0 * 2.0_f32.powf((f32::from(note) - 69.0) / 12.0) * self.pitch_bend_ratio;
            let clamped = self
                .params
                .iter()
                .find(|p| p.index == freq_idx)
                .map_or(hz, |m| hz.clamp(m.min, m.max));
            self.dsp.set_param(freq_idx, clamped);
        }
    }
}

impl<D: FaustDsp> CustomNode for FaustNodeAdapter<D> {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = ctx.frames().min(self.max_frames);
        if frames == 0 {
            return;
        }

        // Gather planar audio inputs from Manifold stereo ports into Faust channels.
        let mut ch = 0usize;
        for port in 0..ctx.input_count() {
            if ch >= self.num_inputs {
                break;
            }
            if let Some([l, r]) = ctx.input_audio(port) {
                let remaining = self.num_inputs - ch;
                if remaining == 1 {
                    // Mono Faust input receives mono sum of stereo input port.
                    let dst = &mut self.in_bufs[ch][..frames];
                    for i in 0..frames {
                        dst[i] = 0.5 * (l[i] + r[i]);
                    }
                    ch += 1;
                } else {
                    self.in_bufs[ch][..frames].copy_from_slice(&l[..frames]);
                    self.in_bufs[ch + 1][..frames].copy_from_slice(&r[..frames]);
                    ch += 2;
                }
            }
        }
        while ch < self.num_inputs {
            self.in_bufs[ch][..frames].fill(0.0);
            ch += 1;
        }

        // Stack-allocated slice arrays — zero heap allocation on the audio thread.
        let mut in_slices: [&[f32]; MAX_FAUST_CHANNELS] = [&[]; MAX_FAUST_CHANNELS];
        for (i, buf) in self.in_bufs.iter().enumerate() {
            in_slices[i] = &buf[..frames];
        }

        let mut out_slices: [&mut [f32]; MAX_FAUST_CHANNELS] = Default::default();
        for (i, buf) in self.out_bufs.iter_mut().enumerate() {
            let slice = &mut buf[..frames];
            slice.fill(0.0);
            out_slices[i] = slice;
        }

        self.dsp.compute(
            frames as i32,
            &in_slices[..self.num_inputs],
            &mut out_slices[..self.num_outputs],
        );

        // Scatter Faust planar outputs back into Manifold stereo audio output ports.
        let mut out_ch = 0usize;
        for port in 0..ctx.output_count() {
            if let Some([out_l, out_r]) = ctx.output_audio(port) {
                if out_ch >= self.num_outputs {
                    out_l[..frames].fill(0.0);
                    out_r[..frames].fill(0.0);
                } else if self.num_outputs - out_ch == 1 {
                    // Mono Faust output mirrors cleanly across L/R stereo bus.
                    let mono = &self.out_bufs[out_ch][..frames];
                    out_l[..frames].copy_from_slice(mono);
                    out_r[..frames].copy_from_slice(mono);
                    out_ch += 1;
                } else {
                    out_l[..frames].copy_from_slice(&self.out_bufs[out_ch][..frames]);
                    out_r[..frames].copy_from_slice(&self.out_bufs[out_ch + 1][..frames]);
                    out_ch += 2;
                }
            }
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        let Some(meta) = self.params.get(id as usize) else {
            return false;
        };
        self.dsp
            .set_param(meta.index, value.clamp(meta.min, meta.max));
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        let meta = self.params.get(id as usize)?;
        self.dsp.get_param(meta.index)
    }

    fn send_event(&mut self, event: EventKind) {
        if !self.midi.has_midi() {
            return;
        }
        match event {
            EventKind::NoteOn { note, velocity, .. } => {
                if velocity == 0 {
                    if self.active_note == Some(note) {
                        self.active_note = None;
                        if let Some(gate_idx) = self.midi.gate_param {
                            self.dsp.set_param(gate_idx, 0.0);
                        }
                    }
                    return;
                }
                self.active_note = Some(note);
                self.apply_midi_freq(note);
                if let Some(gain_idx) = self.midi.gain_param {
                    let norm_vel = (f32::from(velocity) / 127.0).clamp(0.0, 1.0);
                    let v = self
                        .params
                        .iter()
                        .find(|p| p.index == gain_idx)
                        .map_or(norm_vel, |m| m.min + norm_vel * (m.max - m.min));
                    self.dsp.set_param(gain_idx, v);
                }
                if let Some(gate_idx) = self.midi.gate_param {
                    self.dsp.set_param(gate_idx, 1.0);
                }
            }
            EventKind::NoteOff { note, .. } => {
                if self.active_note == Some(note) {
                    self.active_note = None;
                    if let Some(gate_idx) = self.midi.gate_param {
                        self.dsp.set_param(gate_idx, 0.0);
                    }
                }
            }
            EventKind::PitchBend { value, .. } => {
                let norm = ((f32::from(value) - 8192.0) / 8192.0).clamp(-1.0, 1.0);
                self.pitch_bend_ratio = 2.0_f32.powf((norm * self.midi.bend_semitones) / 12.0);
                if let Some(note) = self.active_note {
                    self.apply_midi_freq(note);
                }
            }
            EventKind::AllNotesOff => {
                self.active_note = None;
                if let Some(gate_idx) = self.midi.gate_param {
                    self.dsp.set_param(gate_idx, 0.0);
                }
            }
            _ => {}
        }
    }

    fn reset(&mut self) {
        self.dsp.instance_clear();
        self.active_note = None;
        if let Some(gate_idx) = self.midi.gate_param {
            self.dsp.set_param(gate_idx, 0.0);
        }
    }

    fn latency_samples(&self) -> usize {
        self.dsp.latency_samples()
    }
}

/// [`CustomNodeFactory`] that reflects a [`FaustDsp`] constructor into a
/// portable Manifold [`CustomNodeSpec`] and prepares [`FaustNodeAdapter`] nodes.
pub struct FaustNodeFactory<D, F>
where
    D: FaustDsp,
    F: Fn() -> D + Send + Sync + 'static,
{
    ctor: F,
    spec: CustomNodeSpec,
    params: Arc<[FaustParamMeta]>,
    midi: MidiParamBinding,
}

impl<D, F> FaustNodeFactory<D, F>
where
    D: FaustDsp,
    F: Fn() -> D + Send + Sync + 'static,
{
    /// Reflect a Faust DSP constructor into a Manifold custom node factory.
    ///
    /// Automatically inspects `get_num_inputs`, `get_num_outputs`, and
    /// `build_user_interface` to generate typed audio ports, an optional `midi`
    /// input port (when `freq`/`gate` parameters exist), and clamped parameter specs.
    pub fn new(
        type_id: impl Into<String>,
        display_name: impl Into<String>,
        version: impl Into<String>,
        ctor: F,
    ) -> Result<Self, GraphError> {
        let mut probe = ctor();
        let num_in = probe.get_num_inputs().max(0) as usize;
        let num_out = probe.get_num_outputs().max(0) as usize;
        if num_in > MAX_FAUST_CHANNELS || num_out > MAX_FAUST_CHANNELS {
            return Err(GraphError::InvalidPreparation);
        }

        let mut ui = FaustUiCollector::new();
        probe.build_user_interface(&mut ui);
        let params_vec = ui.into_params();
        let midi = MidiParamBinding::detect(&params_vec);

        let in_ports_count = num_in.div_ceil(2);
        let out_ports_count = num_out.div_ceil(2);
        let midi_ports = usize::from(midi.has_midi());
        if in_ports_count + midi_ports > MAX_CUSTOM_PORTS || out_ports_count > MAX_CUSTOM_PORTS {
            return Err(GraphError::InvalidPreparation);
        }

        let mut inputs = Vec::with_capacity(in_ports_count + midi_ports);
        for i in 0..in_ports_count {
            let name = if i == 0 {
                "audio".to_string()
            } else {
                format!("audio_{i}")
            };
            inputs.push(CustomPortSpec::audio(name));
        }
        if midi.has_midi() {
            inputs.push(CustomPortSpec::midi("midi"));
        }

        let mut outputs = Vec::with_capacity(out_ports_count);
        for i in 0..out_ports_count {
            let name = if i == 0 {
                "audio".to_string()
            } else {
                format!("audio_{i}")
            };
            outputs.push(CustomPortSpec::audio(name));
        }

        let parameters = params_vec
            .iter()
            .enumerate()
            .map(|(id, meta)| {
                let mut spec = CustomParamSpec::float(
                    id as u32,
                    &meta.name,
                    &meta.label,
                    meta.min,
                    meta.max,
                    meta.init,
                    &meta.unit,
                );
                spec.discrete =
                    matches!(meta.kind, FaustParamKind::Button | FaustParamKind::Toggle);
                spec
            })
            .collect();

        let spec = CustomNodeSpec {
            type_id: type_id.into(),
            display_name: display_name.into(),
            version: version.into(),
            inputs,
            outputs,
            parameters,
        };
        if !spec.valid() {
            return Err(GraphError::InvalidPreparation);
        }

        Ok(Self {
            ctor,
            spec,
            params: Arc::from(params_vec),
            midi,
        })
    }

    pub fn faust_params(&self) -> &[FaustParamMeta] {
        &self.params
    }
}

impl<D, F> CustomNodeFactory for FaustNodeFactory<D, F>
where
    D: FaustDsp,
    F: Fn() -> D + Send + Sync + 'static,
{
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let mut adapter = FaustNodeAdapter::new(
            (self.ctor)(),
            Arc::clone(&self.params),
            self.midi,
            sample_rate,
            max_frames,
        )?;
        // Apply any initial config entries matching parameter names.
        for (id, meta) in self.params.iter().enumerate() {
            if let Some(val) = config.get_f32(&meta.name) {
                adapter.set_parameter(id as u32, val);
            }
        }
        Ok(Box::new(adapter))
    }
}

fn sanitize_identifier(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_underscore = false;
    for ch in raw.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() || out.as_bytes()[0].is_ascii_digit() {
        format!("p_{out}")
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifold_core::events::TimedEvent;
    use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
    use manifold_node::custom_node::NodeRegistry;
    use std::f32::consts::TAU;

    /// Hand-compiled equivalent of:
    /// `import("stdfaust.lib"); drive = hslider("Drive", 2.0, 1.0, 12.0, 0.01); process = _*drive : ma.tanh, _*drive : ma.tanh;`
    struct FaustStereoDrive {
        sample_rate: i32,
        drive: f32,
        mix: f32,
    }

    impl FaustStereoDrive {
        fn new() -> Self {
            Self {
                sample_rate: 48_000,
                drive: 2.0,
                mix: 1.0,
            }
        }
    }

    impl FaustDsp for FaustStereoDrive {
        fn get_num_inputs(&self) -> i32 {
            2
        }
        fn get_num_outputs(&self) -> i32 {
            2
        }
        fn init(&mut self, sample_rate: i32) {
            self.sample_rate = sample_rate;
        }
        fn instance_clear(&mut self) {}
        fn instance_reset_user_interface(&mut self) {
            self.drive = 2.0;
            self.mix = 1.0;
        }
        fn build_user_interface(&mut self, ui: &mut dyn FaustUi) {
            ui.open_vertical_box("FaustDrive");
            ui.add_horizontal_slider("Drive", 0, 2.0, 1.0, 12.0, 0.01);
            ui.add_horizontal_slider("Mix", 1, 1.0, 0.0, 1.0, 0.01);
            ui.close_box();
        }
        fn get_param(&self, index: usize) -> Option<f32> {
            match index {
                0 => Some(self.drive),
                1 => Some(self.mix),
                _ => None,
            }
        }
        fn set_param(&mut self, index: usize, value: f32) {
            match index {
                0 => self.drive = value,
                1 => self.mix = value,
                _ => {}
            }
        }
        fn compute(&mut self, count: i32, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
            let n = count as usize;
            let wet = self.mix;
            let dry = 1.0 - wet;
            for ch in 0..2 {
                for i in 0..n {
                    let x = inputs[ch][i];
                    outputs[ch][i] = dry * x + wet * (x * self.drive).tanh();
                }
            }
        }
    }

    /// Hand-compiled equivalent of a Faust MIDI-playable mono sine synth declaring `freq`, `gain`, `gate`.
    struct FaustMonoSynth {
        sample_rate: f32,
        phase: f32,
        freq: f32,
        gain: f32,
        gate: f32,
    }

    impl FaustMonoSynth {
        fn new() -> Self {
            Self {
                sample_rate: 48_000.0,
                phase: 0.0,
                freq: 440.0,
                gain: 0.5,
                gate: 0.0,
            }
        }
    }

    impl FaustDsp for FaustMonoSynth {
        fn get_num_inputs(&self) -> i32 {
            0
        }
        fn get_num_outputs(&self) -> i32 {
            1
        }
        fn init(&mut self, sample_rate: i32) {
            self.sample_rate = sample_rate as f32;
            self.phase = 0.0;
        }
        fn instance_clear(&mut self) {
            self.phase = 0.0;
        }
        fn instance_reset_user_interface(&mut self) {
            self.freq = 440.0;
            self.gain = 0.5;
            self.gate = 0.0;
        }
        fn build_user_interface(&mut self, ui: &mut dyn FaustUi) {
            ui.open_vertical_box("FaustSynth");
            ui.declare(Some(0), "unit", "Hz");
            ui.add_horizontal_slider("freq", 0, 440.0, 20.0, 20_000.0, 0.1);
            ui.add_horizontal_slider("gain", 1, 0.5, 0.0, 1.0, 0.01);
            ui.add_button("gate", 2);
            ui.close_box();
        }
        fn get_param(&self, index: usize) -> Option<f32> {
            match index {
                0 => Some(self.freq),
                1 => Some(self.gain),
                2 => Some(self.gate),
                _ => None,
            }
        }
        fn set_param(&mut self, index: usize, value: f32) {
            match index {
                0 => self.freq = value,
                1 => self.gain = value,
                2 => self.gate = value,
                _ => {}
            }
        }
        fn compute(&mut self, count: i32, _inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
            let inc = self.freq / self.sample_rate;
            for sample in &mut outputs[0][..count as usize] {
                *sample = (self.phase * TAU).sin() * self.gain * self.gate;
                self.phase = (self.phase + inc).fract();
            }
        }
    }

    #[test]
    fn faust_stereo_fx_runs_inside_manifold_graph() {
        let factory = FaustNodeFactory::new(
            "faust/stereo-drive",
            "Faust Drive",
            "1.0.0",
            FaustStereoDrive::new,
        )
        .unwrap();
        let spec = factory.spec().clone();
        assert_eq!(spec.inputs.len(), 1);
        assert_eq!(spec.outputs.len(), 1);
        assert_eq!(spec.parameters.len(), 2);

        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();

        let g = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: Arc::new(spec),
                        config: CustomNodeConfig::new().with("drive", 6.0),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
            ],
        };

        let mut plan = g
            .compile_with_registry(48_000.0, 128, false, None, &registry)
            .unwrap();
        let in_l = [0.5_f32; 128];
        let in_r = [-0.5_f32; 128];
        let mut out_l = [0.0_f32; 128];
        let mut out_r = [0.0_f32; 128];
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);

        let expected = (0.5_f32 * 6.0).tanh();
        assert!((out_l[64] - expected).abs() < 1e-5);
        assert!((out_r[64] + expected).abs() < 1e-5);
    }

    #[test]
    fn faust_mono_midi_synth_auto_maps_freq_gate_gain() {
        let factory = FaustNodeFactory::new(
            "faust/mono-synth",
            "Faust Synth",
            "1.0.0",
            FaustMonoSynth::new,
        )
        .unwrap();
        let spec = factory.spec().clone();
        assert_eq!(spec.inputs.len(), 1);
        assert_eq!(spec.inputs[0].name, "midi");
        assert_eq!(spec.parameters[0].unit, "Hz");

        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();

        let g = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: Arc::new(spec),
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 2,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
            ],
        };

        let mut plan = g
            .compile_with_registry(48_000.0, 256, false, None, &registry)
            .unwrap();
        let silence = [0.0_f32; 256];
        let mut out_l = [0.0_f32; 256];
        let mut out_r = [0.0_f32; 256];

        // Gate off -> silent
        plan.process([&silence, &silence], [&mut out_l, &mut out_r]);
        assert!(out_l.iter().all(|&s| s == 0.0));

        // NoteOn A4 (69 -> 440 Hz), vel 102 (~0.8) -> mirrored stereo sine
        let note_on = [TimedEvent {
            offset: 0,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 69,
                velocity: 102,
            },
        }];
        plan.process_with_events([&silence, &silence], [&mut out_l, &mut out_r], &note_on)
            .unwrap();
        let peak = out_l.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(
            (peak - (102.0 / 127.0)).abs() < 0.02,
            "expected ~0.8 peak, got {peak}"
        );
        assert_eq!(out_l[10], out_r[10]);

        // NoteOff -> silent again
        let note_off = [TimedEvent {
            offset: 0,
            node: 1,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 69,
            },
        }];
        plan.process_with_events([&silence, &silence], [&mut out_l, &mut out_r], &note_off)
            .unwrap();
        assert!(out_l.iter().all(|&s| s == 0.0));
    }
}
