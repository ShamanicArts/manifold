//! Real-time-safe custom DSP node contract and host-side registry.
//!
//! External crates implement [`CustomNode`] and [`CustomNodeFactory`], register
//! their factory in a [`NodeRegistry`], and pass that registry when compiling a
//! [`crate::graph::GraphDescription`] or preparing a native/Wasm project.
//!
//! Real-time guarantees:
//! - [`CustomNodeFactory::prepare`] runs off the audio thread; it owns all
//!   heap allocation for the prepared [`CustomNode`].
//! - [`CustomNode::process`] runs on the audio callback with stack-allocated
//!   planar slice descriptors ([`CustomProcessCtx`]) and must not allocate,
//!   lock, or perform I/O.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::events::EventKind;
use crate::graph::{GraphError, SignalKind};

/// Maximum number of signal input ports or output ports on a custom node.
/// Bounded so [`CustomProcessCtx`] stays completely stack-allocated in `process`.
pub const MAX_CUSTOM_PORTS: usize = 8;

/// Maximum number of parameters exposed by a custom node.
pub const MAX_CUSTOM_PARAMETERS: usize = 64;

/// Maximum number of initial configuration entries on a custom node.
pub const MAX_CUSTOM_CONFIG_ENTRIES: usize = 32;

/// Descriptor for one typed input or output port on a custom node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomPortSpec {
    pub name: String,
    pub signal: SignalKind,
}

impl CustomPortSpec {
    pub fn audio(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            signal: SignalKind::Audio,
        }
    }

    pub fn control(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            signal: SignalKind::Control,
        }
    }

    pub fn midi(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            signal: SignalKind::Midi,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "signal": self.signal.name(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self, String> {
        let obj = value
            .as_object()
            .ok_or_else(|| "custom port spec must be an object".to_string())?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| "custom port spec missing string `name`".to_string())?;
        let signal = match obj.get("signal").and_then(Value::as_str) {
            Some("audio") => SignalKind::Audio,
            Some("control") => SignalKind::Control,
            Some("midi") => SignalKind::Midi,
            Some("partials") => SignalKind::Partials,
            _ => return Err("custom port spec has invalid `signal`".to_string()),
        };
        Ok(Self {
            name: name.to_string(),
            signal,
        })
    }
}

/// Descriptor for one automatable/modulatable parameter on a custom node.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomParamSpec {
    pub id: u32,
    pub name: String,
    pub label: String,
    pub unit: String,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub discrete: bool,
}

impl CustomParamSpec {
    pub fn float(
        id: u32,
        name: impl Into<String>,
        label: impl Into<String>,
        min: f32,
        max: f32,
        default: f32,
        unit: impl Into<String>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            label: label.into(),
            unit: unit.into(),
            min,
            max,
            default,
            discrete: false,
        }
    }

    pub fn valid(&self) -> bool {
        is_valid_identifier(&self.name)
            && !self.label.trim().is_empty()
            && self.min.is_finite()
            && self.max.is_finite()
            && self.default.is_finite()
            && self.min <= self.max
            && self.default >= self.min
            && self.default <= self.max
    }

    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "label": self.label,
            "unit": self.unit,
            "min": self.min,
            "max": self.max,
            "default": self.default,
            "discrete": self.discrete,
        })
    }

    pub fn from_json(value: &Value) -> Result<Self, String> {
        let obj = value
            .as_object()
            .ok_or_else(|| "custom parameter spec must be an object".to_string())?;
        let id = obj
            .get("id")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| "custom parameter spec missing u32 `id`".to_string())?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| "custom parameter spec missing string `name`".to_string())?;
        let label = obj
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(name);
        let unit = obj.get("unit").and_then(Value::as_str).unwrap_or("");
        let min = obj
            .get("min")
            .and_then(Value::as_f64)
            .ok_or_else(|| "custom parameter spec missing numeric `min`".to_string())?
            as f32;
        let max = obj
            .get("max")
            .and_then(Value::as_f64)
            .ok_or_else(|| "custom parameter spec missing numeric `max`".to_string())?
            as f32;
        let default = obj
            .get("default")
            .and_then(Value::as_f64)
            .ok_or_else(|| "custom parameter spec missing numeric `default`".to_string())?
            as f32;
        let discrete = obj
            .get("discrete")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let spec = Self {
            id,
            name: name.to_string(),
            label: label.to_string(),
            unit: unit.to_string(),
            min,
            max,
            default,
            discrete,
        };
        if !spec.valid() {
            return Err(format!("invalid custom parameter spec `{name}`"));
        }
        Ok(spec)
    }
}

/// Complete portable metadata for a custom DSP node.
///
/// Serializes cleanly to JSON (`spec.json`) so JS/TS Device DSL hosts,
/// native CLAP/VST3 parameter banks, and package registries share one truth.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomNodeSpec {
    pub type_id: String,
    pub display_name: String,
    pub version: String,
    pub inputs: Vec<CustomPortSpec>,
    pub outputs: Vec<CustomPortSpec>,
    pub parameters: Vec<CustomParamSpec>,
}

impl CustomNodeSpec {
    pub fn valid(&self) -> bool {
        if !is_valid_type_id(&self.type_id)
            || self.display_name.trim().is_empty()
            || self.version.trim().is_empty()
            || self.inputs.len() > MAX_CUSTOM_PORTS
            || self.outputs.len() > MAX_CUSTOM_PORTS
            || self.parameters.len() > MAX_CUSTOM_PARAMETERS
        {
            return false;
        }
        let mut input_names = HashSet::with_capacity(self.inputs.len());
        for port in &self.inputs {
            if !is_valid_identifier(&port.name)
                || port.signal == SignalKind::Partials
                || !input_names.insert(port.name.as_str())
            {
                return false;
            }
        }
        let mut output_names = HashSet::with_capacity(self.outputs.len());
        for port in &self.outputs {
            if !is_valid_identifier(&port.name)
                || port.signal == SignalKind::Partials
                || !output_names.insert(port.name.as_str())
            {
                return false;
            }
        }
        let mut param_ids = HashSet::with_capacity(self.parameters.len());
        let mut param_names = HashSet::with_capacity(self.parameters.len());
        for param in &self.parameters {
            if !param.valid()
                || !param_ids.insert(param.id)
                || !param_names.insert(param.name.as_str())
            {
                return false;
            }
        }
        true
    }

    pub fn ports_match(&self, other: &Self) -> bool {
        self.type_id == other.type_id
            && self.inputs.len() == other.inputs.len()
            && self.outputs.len() == other.outputs.len()
            && self
                .inputs
                .iter()
                .zip(&other.inputs)
                .all(|(a, b)| a.signal == b.signal && a.name == b.name)
            && self
                .outputs
                .iter()
                .zip(&other.outputs)
                .all(|(a, b)| a.signal == b.signal && a.name == b.name)
    }

    pub fn accepts_midi(&self) -> bool {
        self.inputs.iter().any(|p| p.signal == SignalKind::Midi)
    }

    pub fn parameter_by_id(&self, id: u32) -> Option<&CustomParamSpec> {
        self.parameters.iter().find(|p| p.id == id)
    }

    pub fn parameter_by_name(&self, name: &str) -> Option<&CustomParamSpec> {
        self.parameters.iter().find(|p| p.name == name)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schemaVersion": 1,
            "typeId": self.type_id,
            "displayName": self.display_name,
            "version": self.version,
            "inputs": self.inputs.iter().map(CustomPortSpec::to_json).collect::<Vec<_>>(),
            "outputs": self.outputs.iter().map(CustomPortSpec::to_json).collect::<Vec<_>>(),
            "parameters": self.parameters.iter().map(CustomParamSpec::to_json).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(value: &Value) -> Result<Self, String> {
        let obj = value
            .as_object()
            .ok_or_else(|| "custom node spec must be a JSON object".to_string())?;
        let type_id = obj
            .get("typeId")
            .or_else(|| obj.get("type_id"))
            .and_then(Value::as_str)
            .ok_or_else(|| "custom node spec missing string `typeId`".to_string())?;
        let display_name = obj
            .get("displayName")
            .or_else(|| obj.get("display_name"))
            .and_then(Value::as_str)
            .unwrap_or(type_id);
        let version = obj
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("0.1.0");
        let inputs = obj
            .get("inputs")
            .and_then(Value::as_array)
            .ok_or_else(|| "custom node spec missing array `inputs`".to_string())?
            .iter()
            .map(CustomPortSpec::from_json)
            .collect::<Result<Vec<_>, _>>()?;
        let outputs = obj
            .get("outputs")
            .and_then(Value::as_array)
            .ok_or_else(|| "custom node spec missing array `outputs`".to_string())?
            .iter()
            .map(CustomPortSpec::from_json)
            .collect::<Result<Vec<_>, _>>()?;
        let parameters = obj
            .get("parameters")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(CustomParamSpec::from_json)
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?
            .unwrap_or_default();
        let spec = Self {
            type_id: type_id.to_string(),
            display_name: display_name.to_string(),
            version: version.to_string(),
            inputs,
            outputs,
            parameters,
        };
        if !spec.valid() {
            return Err(format!("invalid custom node spec `{type_id}`"));
        }
        Ok(spec)
    }
}

/// Bounded initial configuration values passed to [`CustomNodeFactory::prepare`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomNodeConfig {
    pub values: Vec<(String, f64)>,
}

impl CustomNodeConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with(mut self, key: impl Into<String>, value: f64) -> Self {
        let key = key.into();
        if let Some((_, existing)) = self.values.iter_mut().find(|(k, _)| k == &key) {
            *existing = value;
        } else {
            self.values.push((key, value));
        }
        self
    }

    pub fn get(&self, key: &str) -> Option<f64> {
        self.values.iter().find(|(k, _)| k == key).map(|(_, v)| *v)
    }

    pub fn get_f32(&self, key: &str) -> Option<f32> {
        self.get(key).map(|v| v as f32)
    }

    pub fn valid(&self) -> bool {
        self.values.len() <= MAX_CUSTOM_CONFIG_ENTRIES
            && self
                .values
                .iter()
                .all(|(k, v)| is_valid_identifier(k) && v.is_finite())
    }

    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        for (k, v) in &self.values {
            if let Some(num) = serde_json::Number::from_f64(*v) {
                map.insert(k.clone(), Value::Number(num));
            }
        }
        Value::Object(map)
    }

    pub fn from_json(value: &Value) -> Result<Self, String> {
        let obj = value
            .as_object()
            .ok_or_else(|| "custom node config must be a JSON object".to_string())?;
        let mut values = Vec::with_capacity(obj.len());
        for (k, v) in obj {
            let num = v
                .as_f64()
                .ok_or_else(|| format!("custom node config `{k}` must be numeric"))?;
            if !num.is_finite() {
                return Err(format!("custom node config `{k}` must be finite"));
            }
            values.push((k.clone(), num));
        }
        values.sort_by(|a, b| a.0.cmp(&b.0));
        let cfg = Self { values };
        if !cfg.valid() {
            return Err("custom node config exceeds bounds or has invalid key".to_string());
        }
        Ok(cfg)
    }
}

/// Stack-allocated planar audio/control buffer view passed into [`CustomNode::process`].
/// Zero heap allocations occur when constructing or accessing this context.
pub struct CustomProcessCtx<'a> {
    frames: usize,
    sample_rate: f32,
    max_frames: usize,
    input_count: usize,
    input_signals: [SignalKind; MAX_CUSTOM_PORTS],
    input_left: [&'a [f32]; MAX_CUSTOM_PORTS],
    input_right: [&'a [f32]; MAX_CUSTOM_PORTS],
    output_count: usize,
    output_signals: [SignalKind; MAX_CUSTOM_PORTS],
    out0_left: &'a mut [f32],
    out0_right: &'a mut [f32],
    extra_outputs: &'a mut [Vec<f32>],
}

impl<'a> CustomProcessCtx<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        frames: usize,
        sample_rate: f32,
        max_frames: usize,
        input_count: usize,
        input_signals: [SignalKind; MAX_CUSTOM_PORTS],
        input_left: [&'a [f32]; MAX_CUSTOM_PORTS],
        input_right: [&'a [f32]; MAX_CUSTOM_PORTS],
        output_count: usize,
        output_signals: [SignalKind; MAX_CUSTOM_PORTS],
        out0_left: &'a mut [f32],
        out0_right: &'a mut [f32],
        extra_outputs: &'a mut [Vec<f32>],
    ) -> Self {
        Self {
            frames,
            sample_rate,
            max_frames,
            input_count,
            input_signals,
            input_left,
            input_right,
            output_count,
            output_signals,
            out0_left,
            out0_right,
            extra_outputs,
        }
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn input_count(&self) -> usize {
        self.input_count
    }

    pub fn output_count(&self) -> usize {
        self.output_count
    }

    pub fn input_signal(&self, port: usize) -> Option<SignalKind> {
        (port < self.input_count).then(|| self.input_signals[port])
    }

    pub fn output_signal(&self, port: usize) -> Option<SignalKind> {
        (port < self.output_count).then(|| self.output_signals[port])
    }

    /// Stereo planar slices `[left, right]` for an audio input port.
    /// Returned slices carry `'a` so nodes can read inputs while writing outputs with zero copying.
    pub fn input_audio(&self, port: usize) -> Option<[&'a [f32]; 2]> {
        if port < self.input_count && self.input_signals[port] == SignalKind::Audio {
            Some([self.input_left[port], self.input_right[port]])
        } else {
            None
        }
    }

    /// Mono sample-rate control slice for a control input port.
    /// Returned slice carries `'a` so nodes can read inputs while writing outputs with zero copying.
    pub fn input_control(&self, port: usize) -> Option<&'a [f32]> {
        if port < self.input_count && self.input_signals[port] == SignalKind::Control {
            Some(self.input_left[port])
        } else {
            None
        }
    }

    /// Mutable stereo planar slices `[left, right]` for an audio output port.
    pub fn output_audio(&mut self, port: usize) -> Option<[&mut [f32]; 2]> {
        if port >= self.output_count || self.output_signals[port] != SignalKind::Audio {
            return None;
        }
        if port == 0 {
            Some([self.out0_left, self.out0_right])
        } else {
            let buf = self.extra_outputs.get_mut(port - 1)?;
            let (l, r) = buf.split_at_mut(self.max_frames);
            Some([&mut l[..self.frames], &mut r[..self.frames]])
        }
    }

    /// Mutable control slice for a control output port.
    pub fn output_control(&mut self, port: usize) -> Option<&mut [f32]> {
        if port >= self.output_count || self.output_signals[port] != SignalKind::Control {
            return None;
        }
        if port == 0 {
            Some(self.out0_left)
        } else {
            let buf = self.extra_outputs.get_mut(port - 1)?;
            Some(&mut buf[..self.frames])
        }
    }
}

/// Real-time audio processor trait for user-defined Rust DSP nodes.
///
/// Prepared once off the audio thread via [`CustomNodeFactory::prepare`], then
/// executed lock-free on the audio callback. `Sync` is required because
/// [`crate::graph::ExecutionPlan`] exposes read-only control snapshots
/// (`meter`, `parameter_target`) across host threads.
pub trait CustomNode: Send + Sync + 'static {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>);

    fn set_parameter(&mut self, id: u32, value: f32) -> bool;

    fn parameter_target(&self, id: u32) -> Option<f32>;

    fn send_event(&mut self, _event: EventKind) {}

    fn meter(&self, _band: usize) -> Option<f32> {
        None
    }

    fn reset(&mut self) {}
}

/// Control-thread factory that describes and prepares a [`CustomNode`].
pub trait CustomNodeFactory: Send + Sync + 'static {
    fn spec(&self) -> &CustomNodeSpec;

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        sample_rate: f32,
        max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError>;
}

/// Registry of external custom Rust DSP nodes keyed by namespaced `type_id`.
#[derive(Clone, Default)]
pub struct NodeRegistry {
    factories: BTreeMap<String, Arc<dyn CustomNodeFactory>>,
}

impl std::fmt::Debug for NodeRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeRegistry")
            .field("type_ids", &self.factories.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl NodeRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<F: CustomNodeFactory>(&mut self, factory: F) -> Result<(), GraphError> {
        self.register_arc(Arc::new(factory))
    }

    pub fn register_arc(&mut self, factory: Arc<dyn CustomNodeFactory>) -> Result<(), GraphError> {
        let spec = factory.spec();
        if !spec.valid() {
            return Err(GraphError::InvalidPreparation);
        }
        let id = spec.type_id.clone();
        if self.factories.contains_key(&id) {
            return Err(GraphError::DuplicateCustomNode(id));
        }
        self.factories.insert(id, factory);
        Ok(())
    }

    pub fn get(&self, type_id: &str) -> Option<&Arc<dyn CustomNodeFactory>> {
        self.factories.get(type_id)
    }

    pub fn contains(&self, type_id: &str) -> bool {
        self.factories.contains_key(type_id)
    }

    pub fn len(&self) -> usize {
        self.factories.len()
    }

    pub fn is_empty(&self) -> bool {
        self.factories.is_empty()
    }

    pub fn specs(&self) -> Vec<CustomNodeSpec> {
        self.factories.values().map(|f| f.spec().clone()).collect()
    }

    /// Export a portable JSON manifest of every registered custom node spec
    /// (consumed by JS/TS `defineCustomNode` and registry tooling).
    pub fn manifest_json(&self) -> Value {
        json!({
            "schemaVersion": 1,
            "nodes": self.factories.values().map(|f| f.spec().to_json()).collect::<Vec<_>>(),
        })
    }
}

fn is_valid_identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_valid_type_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && !s.starts_with('/')
        && !s.ends_with('/')
        && !s.contains("//")
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'/'
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::TimedEvent;
    use crate::graph::{Connection, GraphDescription, NodeKind, NodeSpec};

    struct SoftClipNode {
        drive: f32,
        last_peak: f32,
    }

    impl CustomNode for SoftClipNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let frames = ctx.frames();
            let input = ctx.input_audio(0);
            let drive = self.drive;
            let mut peak = 0.0f32;
            if let (Some([in_l, in_r]), Some([out_l, out_r])) = (input, ctx.output_audio(0)) {
                for i in 0..frames {
                    let yl = (in_l[i] * drive).tanh();
                    let yr = (in_r[i] * drive).tanh();
                    out_l[i] = yl;
                    out_r[i] = yr;
                    peak = peak.max(yl.abs()).max(yr.abs());
                }
            }
            self.last_peak = peak;
        }

        fn set_parameter(&mut self, id: u32, value: f32) -> bool {
            if id == 0 && value.is_finite() {
                self.drive = value.clamp(0.5, 20.0);
                true
            } else {
                false
            }
        }

        fn parameter_target(&self, id: u32) -> Option<f32> {
            (id == 0).then_some(self.drive)
        }

        fn meter(&self, band: usize) -> Option<f32> {
            (band == 0).then_some(self.last_peak)
        }

        fn reset(&mut self) {
            self.last_peak = 0.0;
        }
    }

    struct SoftClipFactory {
        spec: CustomNodeSpec,
    }

    impl SoftClipFactory {
        fn new() -> Self {
            Self {
                spec: CustomNodeSpec {
                    type_id: "shamanic/soft-clip".into(),
                    display_name: "Soft Clip".into(),
                    version: "0.1.0".into(),
                    inputs: vec![CustomPortSpec::audio("audio")],
                    outputs: vec![CustomPortSpec::audio("out")],
                    parameters: vec![CustomParamSpec::float(
                        0, "drive", "Drive", 0.5, 20.0, 2.0, "x",
                    )],
                },
            }
        }
    }

    impl CustomNodeFactory for SoftClipFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }

        fn prepare(
            &self,
            config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            let drive = config.get_f32("drive").unwrap_or(2.0).clamp(0.5, 20.0);
            Ok(Box::new(SoftClipNode {
                drive,
                last_peak: 0.0,
            }))
        }
    }

    struct MidiBlipNode {
        amp: f32,
    }

    impl CustomNode for MidiBlipNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let amp = self.amp;
            if let Some([out_l, out_r]) = ctx.output_audio(0) {
                out_l.fill(amp);
                out_r.fill(amp);
            }
        }

        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            false
        }

        fn parameter_target(&self, _id: u32) -> Option<f32> {
            None
        }

        fn send_event(&mut self, event: EventKind) {
            match event {
                EventKind::NoteOn { velocity, .. } => self.amp = velocity as f32 / 127.0,
                EventKind::NoteOff { .. } | EventKind::AllNotesOff => self.amp = 0.0,
                _ => {}
            }
        }
    }

    struct MidiBlipFactory {
        spec: CustomNodeSpec,
    }

    impl MidiBlipFactory {
        fn new() -> Self {
            Self {
                spec: CustomNodeSpec {
                    type_id: "shamanic/midi-blip".into(),
                    display_name: "MIDI Blip".into(),
                    version: "0.1.0".into(),
                    inputs: vec![CustomPortSpec::midi("midi")],
                    outputs: vec![CustomPortSpec::audio("out")],
                    parameters: vec![],
                },
            }
        }
    }

    impl CustomNodeFactory for MidiBlipFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.spec
        }

        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(MidiBlipNode { amp: 0.0 }))
        }
    }

    #[test]
    fn custom_audio_node_compiles_processes_meters_and_cv_modulates() {
        let factory = SoftClipFactory::new();
        let spec = Arc::new(factory.spec().clone());
        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec: spec.clone(),
                        config: CustomNodeConfig::new().with("drive", 4.0),
                    },
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::ControlValue { value: 8.0 },
                },
                NodeSpec {
                    id: 4,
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
                // Parameter port 1 = parameter id 0 ("drive") modulated by Constant(8.0)
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 2,
                    input_port: 1,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
            ],
        };

        let mut plan = graph
            .compile_with_registry(48_000.0, 64, true, None, &registry)
            .unwrap();
        assert_eq!(plan.parameter_target(2, 0), Some(4.0));

        let input = [0.25f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        plan.process([&input, &input], [&mut out_l, &mut out_r]);

        // Constant(8.0) modulated drive via parameter port 1 -> tanh(0.25 * 8.0) = tanh(2.0)
        let expected = (0.25f32 * 8.0).tanh();
        assert!((out_l[0] - expected).abs() < 1e-5);
        assert!((out_r[63] - expected).abs() < 1e-5);
        assert!((plan.node_meter(2, 0).unwrap() - expected).abs() < 1e-5);

        // Unplug modulation -> restores authored parameter & accepts direct set_parameter
        plan.set_route_from(2, 1, None).unwrap();
        assert!(plan.set_parameter(2, 0, 1.0));
        plan.process([&input, &input], [&mut out_l, &mut out_r]);
        assert!((out_l[0] - 0.25f32.tanh()).abs() < 1e-5);

        // Spec JSON round-trip
        let round = CustomNodeSpec::from_json(&spec.to_json()).unwrap();
        assert_eq!(round, *spec);
        assert_eq!(registry.manifest_json()["nodes"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn custom_midi_node_receives_sample_offset_events() {
        let factory = MidiBlipFactory::new();
        let spec = Arc::new(factory.spec().clone());
        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec,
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

        let mut plan = graph
            .compile_with_registry(48_000.0, 64, false, None, &registry)
            .unwrap();
        assert!(plan.accepts_events(2));

        let silence = [0.0f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        let events = [TimedEvent {
            offset: 20,
            node: 1,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        }];
        plan.process_with_events([&silence, &silence], [&mut out_l, &mut out_r], &events)
            .unwrap();
        assert_eq!(out_l[19], 0.0);
        assert!((out_l[20] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn custom_node_receives_routed_midi_on_non_zero_input_port() {
        struct AudioPlusMidiFactory(CustomNodeSpec);
        impl CustomNodeFactory for AudioPlusMidiFactory {
            fn spec(&self) -> &CustomNodeSpec {
                &self.0
            }
            fn prepare(
                &self,
                _config: &CustomNodeConfig,
                _sample_rate: f32,
                _max_frames: usize,
            ) -> Result<Box<dyn CustomNode>, GraphError> {
                Ok(Box::new(MidiBlipNode { amp: 0.0 }))
            }
        }

        let factory = AudioPlusMidiFactory(CustomNodeSpec {
            type_id: "shamanic/audio-plus-midi".into(),
            display_name: "Audio Plus MIDI".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in"), CustomPortSpec::midi("midi")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![],
        });
        let spec = Arc::new(factory.spec().clone());
        let mut registry = NodeRegistry::new();
        registry.register(factory).unwrap();

        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::MidiInput,
                },
                NodeSpec {
                    id: 3,
                    kind: NodeKind::Custom {
                        spec,
                        config: CustomNodeConfig::new(),
                    },
                },
                NodeSpec {
                    id: 4,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![
                Connection {
                    from: 1,
                    output_port: 0,
                    to: 3,
                    input_port: 0,
                },
                Connection {
                    from: 2,
                    output_port: 0,
                    to: 3,
                    input_port: 1,
                },
                Connection {
                    from: 3,
                    output_port: 0,
                    to: 4,
                    input_port: 0,
                },
            ],
        };

        let mut plan = graph
            .compile_with_registry(48_000.0, 64, false, None, &registry)
            .unwrap();
        let silence = [0.0f32; 64];
        let mut out_l = [0.0f32; 64];
        let mut out_r = [0.0f32; 64];
        let events = [TimedEvent {
            offset: 12,
            node: 2,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 127,
            },
        }];
        plan.process_with_events([&silence, &silence], [&mut out_l, &mut out_r], &events)
            .unwrap();
        assert_eq!(out_l[11], 0.0);
        assert!((out_l[12] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn missing_custom_node_returns_unknown_custom_node_error() {
        let spec = Arc::new(SoftClipFactory::new().spec().clone());
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::InputRaw,
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Custom {
                        spec,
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
        let err = graph.compile(48_000.0, 64).err().unwrap();
        assert_eq!(
            err,
            GraphError::UnknownCustomNode("shamanic/soft-clip".into())
        );
    }
}
