//! Real-time-safe custom DSP node contract and host-side registry.
//!
//! External crates implement [`CustomNode`] and [`CustomNodeFactory`], register
//! their factory in a [`NodeRegistry`], and pass that registry when compiling a
//! `GraphDescription` or preparing a native/Wasm project.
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
use crate::{GraphError, SignalKind, TransportSpan, TransportState};

/// Maximum number of signal input ports or output ports on a custom node.
/// Bounded so [`CustomProcessCtx`] stays completely stack-allocated in `process`.
pub const MAX_CUSTOM_PORTS: usize = 16;

/// Maximum number of parameters exposed by a custom node.
pub const MAX_CUSTOM_PARAMETERS: usize = 64;

/// Maximum number of initial configuration entries on a custom node.
pub const MAX_CUSTOM_CONFIG_ENTRIES: usize = 32;

/// Shortest-decimal `f64` representation of an `f32` parameter bound or default
/// (e.g. `0.1_f32` -> `0.1_f64` rather than `0.10000000149011612_f64`).
/// Control-thread only; never call on the audio thread.
pub fn decimal_f64(value: f32) -> f64 {
    format!("{value}")
        .parse::<f64>()
        .unwrap_or(f64::from(value))
}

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

    pub fn partials(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            signal: SignalKind::Partials,
        }
    }

    pub fn ambisonics(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            signal: SignalKind::Ambisonics,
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
            Some("ambisonics") => SignalKind::Ambisonics,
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
        let label = obj.get("label").and_then(Value::as_str).unwrap_or(name);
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
            if !is_valid_identifier(&port.name) || !input_names.insert(port.name.as_str()) {
                return false;
            }
        }
        let mut output_names = HashSet::with_capacity(self.outputs.len());
        for port in &self.outputs {
            if !is_valid_identifier(&port.name) || !output_names.insert(port.name.as_str()) {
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

/// Outcome of negotiating whether a node (or downstream MIDI route) natively
/// supports a typed [`EventKind`], requires explicit legacy 7-bit / CC120
/// downgrading, or does not support the event kind at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventNegotiation {
    /// Target declares native support for this event kind (no semantic loss).
    Native,
    /// Target does not declare native support for this extended tag; callers
    /// must either downgrade via [`EventKind::into_legacy_midi`] (when 7-bit
    /// pitch collapse / CC120 is acceptable) or fail closed when exact
    /// signed-occurrence isolation or hard-silence [`EventKind::Panic`] is
    /// required.
    LegacyDowngradeRequired,
    /// Target does not declare support for this event kind and no safe legacy
    /// downgrade exists (for example per-note [`EventKind::NoteExpression`] or
    /// [`EventKind::PolyPressure`] must NEVER be silently broadcast as
    /// channel-wide pressure or modulation). Callers must refuse or omit
    /// delivery rather than silently broadcast.
    Unsupported,
}

/// Host-facing behaviour a node type opts into, declared by its factory
/// ([`CustomNodeFactory::capabilities`]) rather than inferred from its type id.
///
/// Project parsers, savers and live-edit/hand-off planners consult these flags
/// so third-party nodes get the same treatment as official packs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NodeCapabilities {
    /// Accepts an embedded stereo PCM project asset, delivered through
    /// [`CustomNode::receive_resource`]`(0, resource::STEREO_PCM, [source_rate], pcm)`.
    pub accepts_pcm_asset: bool,
    /// Number of partial-set target slots (`resource::PARTIAL_SET`, slot = target index).
    pub partial_target_slots: u8,
    /// Owns an audio capture ring: selectable as a capture source, staged and
    /// cancelled by hosts. Combined with `accepts_pcm_asset`, its take is saved
    /// back into the project as the node's asset.
    pub capture_ring: bool,
    /// Plays a recorded loop layer whose content is saved back as its asset.
    pub loop_layer: bool,
    /// Carries owned runtime state (assets, rings, voices) across a live
    /// hot-swap ([`CustomNode::transfer_state_from`]) when the host's prepared
    /// resource/loop table pairs the old and new instance.
    pub transfers_state: bool,
    /// Carries bounded processing history (filter/delay memories, transport or
    /// tempo state) across an identity-matched live edit through
    /// [`CustomNode::transfer_state_from`]`(previous, &[])`. Never moves assets;
    /// every surviving instance of the type is offered its predecessor.
    pub transfers_live_state: bool,
    /// Can share another node's asset through a project `sampleBindings` entry.
    pub supports_sample_sharing: bool,
    /// Natively preserves signed 32-bit `note_id` and `f32` normalized velocity
    /// on [`EventKind::NoteOnId`] / [`EventKind::NoteOffId`] for overlapping
    /// same-pitch note isolation (default `false`: legacy 7-bit MIDI semantics).
    pub supports_note_occurrence_id: bool,
    /// Natively handles [`EventKind::Panic`] as immediate hard silence (distinct
    /// from sustain-preserving [`EventKind::AllNotesOff`]; default `false`).
    pub supports_panic: bool,
    /// Natively handles per-note [`EventKind::NoteExpression`] without
    /// silently broadcasting to channel-wide modulation (separate from
    /// `supports_note_occurrence_id`; default `false`).
    pub supports_note_expression: bool,
    /// Preserves the occurrence address on [`EventKind::NoteExpressionId`].
    /// Older manifests omit this flag even when key expression is available.
    pub supports_note_expression_id: bool,
    /// Natively handles per-key [`EventKind::PolyPressure`] without silently
    /// broadcasting to channel-wide [`EventKind::ChannelPressure`] (separate
    /// from `supports_note_occurrence_id`; default `false`).
    pub supports_poly_pressure: bool,
    /// Guarantees that if [`CustomNode::validate_parameter`] returns `true` for
    /// `(id, value)`, then [`CustomNode::set_parameter`] will also succeed
    /// (`true`) during the same audio block. Required for multi-edit atomic
    /// parameter batches so no earlier edit can fire irreversible side effects
    /// (excitations, emitted MIDI) before a later edit refuses (default `false`).
    pub supports_atomic_parameter_commit: bool,
    /// Opt-in support for per-channel stereo parameter modulation via
    /// [`CustomNode::set_parameter_stereo`] (left/right parameter values).
    /// Nodes with `false` (default) receive the mono average via `set_parameter`.
    pub supports_stereo_params: bool,
}

impl NodeCapabilities {
    /// No capabilities (the default); usable in `const` struct-update syntax.
    pub const NONE: Self = Self {
        accepts_pcm_asset: false,
        partial_target_slots: 0,
        capture_ring: false,
        loop_layer: false,
        transfers_state: false,
        transfers_live_state: false,
        supports_sample_sharing: false,
        supports_note_occurrence_id: false,
        supports_panic: false,
        supports_note_expression: false,
        supports_note_expression_id: false,
        supports_poly_pressure: false,
        supports_atomic_parameter_commit: false,
        supports_stereo_params: false,
    };

    pub fn is_none(&self) -> bool {
        *self == Self::NONE
    }

    /// Combine two capability sets along a MIDI routing path by intersecting
    /// all event-fidelity flags (`&&`) so no downstream legacy or
    /// expression-blind sink can be hidden behind an upstream native router.
    pub const fn intersect_event_capabilities(self, other: Self) -> Self {
        Self {
            supports_note_occurrence_id: self.supports_note_occurrence_id
                && other.supports_note_occurrence_id,
            supports_panic: self.supports_panic && other.supports_panic,
            supports_note_expression: self.supports_note_expression
                && other.supports_note_expression,
            supports_note_expression_id: self.supports_note_expression_id
                && other.supports_note_expression_id,
            supports_poly_pressure: self.supports_poly_pressure && other.supports_poly_pressure,
            ..Self::NONE
        }
    }

    /// Negotiate whether a node (or effective MIDI path) declaring `self`
    /// natively supports `kind`, requires explicit legacy downgrading, or does
    /// not support `kind` at all (preventing silent per-note expression
    /// broadcast).
    pub const fn negotiate_event(&self, kind: EventKind) -> EventNegotiation {
        match kind {
            EventKind::NoteOnId { .. } | EventKind::NoteOffId { .. } => {
                if self.supports_note_occurrence_id {
                    EventNegotiation::Native
                } else {
                    EventNegotiation::LegacyDowngradeRequired
                }
            }
            EventKind::Panic => {
                if self.supports_panic {
                    EventNegotiation::Native
                } else {
                    EventNegotiation::LegacyDowngradeRequired
                }
            }
            EventKind::NoteExpressionId { .. } => {
                if self.supports_note_occurrence_id && self.supports_note_expression_id {
                    EventNegotiation::Native
                } else {
                    EventNegotiation::Unsupported
                }
            }
            EventKind::NoteExpression { .. } => {
                if self.supports_note_expression {
                    EventNegotiation::Native
                } else {
                    EventNegotiation::Unsupported
                }
            }
            EventKind::PolyPressure { .. } => {
                if self.supports_poly_pressure {
                    EventNegotiation::Native
                } else {
                    EventNegotiation::Unsupported
                }
            }
            _ => EventNegotiation::Native,
        }
    }

    /// JSON object holding only the enabled capabilities (manifest `"capabilities"`).
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        for (key, enabled) in [
            ("acceptsPcmAsset", self.accepts_pcm_asset),
            ("captureRing", self.capture_ring),
            ("loopLayer", self.loop_layer),
            ("transfersState", self.transfers_state),
            ("transfersLiveState", self.transfers_live_state),
            ("supportsSampleSharing", self.supports_sample_sharing),
            ("supportsNoteOccurrenceId", self.supports_note_occurrence_id),
            ("supportsPanic", self.supports_panic),
            ("supportsNoteExpression", self.supports_note_expression),
            ("supportsNoteExpressionId", self.supports_note_expression_id),
            ("supportsPolyPressure", self.supports_poly_pressure),
            (
                "supportsAtomicParameterCommit",
                self.supports_atomic_parameter_commit,
            ),
            ("supportsStereoParams", self.supports_stereo_params),
        ] {
            if enabled {
                map.insert(key.into(), Value::Bool(true));
            }
        }
        if self.partial_target_slots != 0 {
            map.insert(
                "partialTargetSlots".into(),
                Value::from(self.partial_target_slots),
            );
        }
        Value::Object(map)
    }

    /// Parse a manifest `"capabilities"` object; omitted keys stay disabled.
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let obj = value
            .as_object()
            .ok_or_else(|| "node capabilities must be a JSON object".to_string())?;
        let flag = |key: &str| -> Result<bool, String> {
            match obj.get(key) {
                None => Ok(false),
                Some(Value::Bool(value)) => Ok(*value),
                Some(_) => Err(format!("node capability `{key}` must be a boolean")),
            }
        };
        let partial_target_slots = match obj.get("partialTargetSlots") {
            None => 0,
            Some(value) => value
                .as_u64()
                .and_then(|slots| u8::try_from(slots).ok())
                .ok_or_else(|| {
                    "node capability `partialTargetSlots` must be 0..=255".to_string()
                })?,
        };
        Ok(Self {
            accepts_pcm_asset: flag("acceptsPcmAsset")?,
            partial_target_slots,
            capture_ring: flag("captureRing")?,
            loop_layer: flag("loopLayer")?,
            transfers_state: flag("transfersState")?,
            transfers_live_state: flag("transfersLiveState")?,
            supports_sample_sharing: flag("supportsSampleSharing")?,
            supports_note_occurrence_id: flag("supportsNoteOccurrenceId")?,
            supports_panic: flag("supportsPanic")?,
            supports_note_expression: flag("supportsNoteExpression")?,
            supports_note_expression_id: flag("supportsNoteExpressionId")?,
            supports_poly_pressure: flag("supportsPolyPressure")?,
            supports_atomic_parameter_commit: flag("supportsAtomicParameterCommit")?,
            supports_stereo_params: flag("supportsStereoParams")?,
        })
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

/// User-selected performance mode governing adaptive quality scaling (`PC-064`).
///
/// - `Auto` (`0`): default adaptive mode — follows runtime CPU overload hysteresis in real time
///   and automatically restores full `Studio` quality during offline DAW bounce/freeze.
/// - `Studio` (`1`): always run at full quality (`QualityTier::Studio`).
/// - `Live` (`2`): pin to balanced real-time quality (`QualityTier::Live`).
/// - `Eco` (`3`): pin to minimum CPU quality (`QualityTier::Eco`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum QualityMode {
    #[default]
    Auto = 0,
    Studio = 1,
    Live = 2,
    Eco = 3,
}

impl QualityMode {
    #[inline]
    pub const fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::Studio,
            2 => Self::Live,
            3 => Self::Eco,
            _ => Self::Auto,
        }
    }

    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Studio => "studio",
            Self::Live => "live",
            Self::Eco => "eco",
        }
    }
}

/// Active per-block quality tier passed to DSP nodes via [`CustomProcessCtx::quality_tier`].
///
/// Nodes reacting to `QualityTier` must only adjust zero-PDC-jump levers (such as unison voice
/// ceilings with gain compensation, spectral update hop cadence, or reverb diffusion passes) so
/// reported graph latency never jumps mid-playback.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum QualityTier {
    #[default]
    Studio = 0,
    Live = 1,
    Eco = 2,
}

impl QualityTier {
    #[inline]
    pub const fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::Live,
            2.. => Self::Eco,
            _ => Self::Studio,
        }
    }

    #[inline]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::Live => "live",
            Self::Eco => "eco",
        }
    }
}

/// Stack-allocated planar audio/control buffer view passed into [`CustomNode::process`].
/// Zero heap allocations occur when constructing or accessing this context.
pub struct CustomProcessCtx<'a> {
    frames: usize,
    sample_rate: f32,
    max_frames: usize,
    input_count: usize,
    input_connected_mask: u32,
    input_signals: [SignalKind; MAX_CUSTOM_PORTS],
    input_left: [&'a [f32]; MAX_CUSTOM_PORTS],
    input_right: [&'a [f32]; MAX_CUSTOM_PORTS],
    output_count: usize,
    output_signals: [SignalKind; MAX_CUSTOM_PORTS],
    out0_left: &'a mut [f32],
    out0_right: &'a mut [f32],
    extra_outputs: &'a mut [Vec<f32>],
    transport: TransportState,
    transport_span: TransportSpan,
    param_audio_ids: [u32; MAX_CUSTOM_PORTS],
    param_audio_bufs: [&'a [f32]; MAX_CUSTOM_PORTS],
    param_audio_count: usize,
    quality_tier: u8,
}

impl<'a> CustomProcessCtx<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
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
            input_connected_mask: u32::MAX,
            input_signals,
            input_left,
            input_right,
            output_count,
            output_signals,
            out0_left,
            out0_right,
            extra_outputs,
            transport: TransportState::inactive(),
            transport_span: TransportSpan::inactive(),
            param_audio_ids: [0; MAX_CUSTOM_PORTS],
            param_audio_bufs: [&[]; MAX_CUSTOM_PORTS],
            param_audio_count: 0,
            quality_tier: QualityTier::Studio.as_u8(),
        }
    }

    /// Attach the per-port connection bitmask (bit `p` = input port `p` is
    /// wired in the active graph). Defaults to `u32::MAX` for standalone callers.
    #[inline]
    pub fn with_input_connected_mask(mut self, mask: u32) -> Self {
        self.input_connected_mask = mask;
        self
    }

    /// Raw per-port connection bitmask (bit `p` = input port `p` is connected).
    #[inline]
    pub fn input_connected_mask(&self) -> u32 {
        self.input_connected_mask
    }

    /// True when input port `port` exists and is wired in the active graph.
    #[inline]
    pub fn is_input_connected(&self, port: usize) -> bool {
        port < self.input_count && (self.input_connected_mask & (1u32 << port)) != 0
    }

    /// Stereo planar slices `[left, right]` for an audio input port, or `None`
    /// when the port is absent, not audio, or unconnected in the graph.
    #[inline]
    pub fn connected_input_audio(&self, port: usize) -> Option<[&'a [f32]; 2]> {
        if self.is_input_connected(port) {
            self.input_audio(port)
        } else {
            None
        }
    }

    /// Mono sample-rate control slice for a control input port, or `None` when
    /// the port is absent, not control, or unconnected in the graph.
    #[inline]
    pub fn connected_input_control(&self, port: usize) -> Option<&'a [f32]> {
        if self.is_input_connected(port) {
            self.input_control(port)
        } else {
            None
        }
    }

    /// Attach the active per-block quality tier (`0` = Studio, `1` = Live, `2` = Eco).
    #[inline]
    pub fn with_quality_tier(mut self, tier: u8) -> Self {
        self.quality_tier = QualityTier::from_u8(tier).as_u8();
        self
    }

    /// Active per-block quality tier (`0` = Studio, `1` = Live, `2` = Eco).
    #[inline]
    pub fn quality_tier(&self) -> u8 {
        self.quality_tier
    }

    /// Typed view of the active per-block quality tier.
    #[inline]
    pub fn quality_tier_enum(&self) -> QualityTier {
        QualityTier::from_u8(self.quality_tier)
    }

    pub fn with_transport(mut self, transport: TransportState) -> Self {
        self.transport = transport;
        if !self.transport_span.valid {
            self.transport_span = transport.to_span(self.frames, f64::from(self.sample_rate));
        }
        self
    }

    pub fn transport(&self) -> TransportState {
        self.transport
    }

    pub fn with_transport_span(mut self, span: TransportSpan) -> Self {
        self.transport_span = span;
        self
    }

    pub fn transport_span(&self) -> TransportSpan {
        self.transport_span
    }

    /// Attach a per-sample modulation buffer for parameter `param_id` so nodes
    /// opting into audio-rate modulation can read all `frames` samples instead
    /// of the sub-block scalar snapshot. Zero heap allocations.
    pub fn push_param_audio(&mut self, param_id: u32, samples: &'a [f32]) {
        if self.param_audio_count < MAX_CUSTOM_PORTS {
            let slot = self.param_audio_count;
            self.param_audio_ids[slot] = param_id;
            self.param_audio_bufs[slot] = samples;
            self.param_audio_count = slot + 1;
        }
    }

    /// Opt-in audio-rate modulation buffer (`len == ctx.frames()`) for a
    /// plugged parameter port, or `None` when that parameter is not modulated.
    pub fn input_param_audio(&self, param_id: u32) -> Option<&[f32]> {
        for slot in 0..self.param_audio_count {
            if self.param_audio_ids[slot] == param_id {
                return Some(&self.param_audio_bufs[slot][..self.frames]);
            }
        }
        None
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

    /// Block-rate partial-set slice (`PARTIALS_BLOCK_FLOATS = 131` floats:
    /// `[revision, count, fundamental, f0, a0, p0, d0, ...]`) for a `Partials` input port.
    pub fn input_partials(&self, port: usize) -> Option<&'a [f32]> {
        if port < self.input_count && self.input_signals[port] == SignalKind::Partials {
            Some(self.input_left[port])
        } else {
            None
        }
    }

    /// Four planar First-Order Ambisonics slices `[W, Y, Z, X]` (ACN/SN3D, each length `frames`)
    /// for an `Ambisonics` input port.
    pub fn input_ambisonics(&self, port: usize) -> Option<[&'a [f32]; crate::FOA_CHANNELS]> {
        if port < self.input_count && self.input_signals[port] == SignalKind::Ambisonics {
            let f = self.frames;
            let buf = self.input_left[port];
            if buf.len() >= f * crate::FOA_CHANNELS {
                return Some([
                    &buf[..f],
                    &buf[f..f * 2],
                    &buf[f * 2..f * 3],
                    &buf[f * 3..f * 4],
                ]);
            }
        }
        None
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

    /// Mutable block-rate partial-set slice (`PARTIALS_BLOCK_FLOATS = 131` floats) for a `Partials` output port.
    pub fn output_partials(&mut self, port: usize) -> Option<&mut [f32]> {
        if port >= self.output_count || self.output_signals[port] != SignalKind::Partials {
            return None;
        }
        if port == 0 {
            Some(self.out0_left)
        } else {
            let buf = self.extra_outputs.get_mut(port - 1)?;
            Some(&mut buf[..crate::PARTIALS_BLOCK_FLOATS])
        }
    }

    /// Mutable four planar First-Order Ambisonics slices `[W, Y, Z, X]` (ACN/SN3D, each length `frames`)
    /// for an `Ambisonics` output port.
    pub fn output_ambisonics(&mut self, port: usize) -> Option<[&mut [f32]; crate::FOA_CHANNELS]> {
        if port >= self.output_count || self.output_signals[port] != SignalKind::Ambisonics {
            return None;
        }
        let f = self.frames;
        let total = f * crate::FOA_CHANNELS;
        let slab: &mut [f32] = if port == 0 {
            if self.out0_left.len() < total {
                return None;
            }
            &mut self.out0_left[..total]
        } else {
            let buf = self.extra_outputs.get_mut(port - 1)?;
            if buf.len() < total {
                return None;
            }
            &mut buf[..total]
        };
        let (w, rest) = slab.split_at_mut(f);
        let (y, rest) = rest.split_at_mut(f);
        let (z, x) = rest.split_at_mut(f);
        Some([w, y, z, x])
    }
}

/// Real-time audio processor trait for user-defined Rust DSP nodes.
///
/// Prepared once off the audio thread via [`CustomNodeFactory::prepare`], then
/// executed lock-free on the audio callback. Only `Send` is required because a
/// live node instance is exclusively owned by one `ExecutionPlan` and moved
/// across threads by ownership on swap/retirement (never shared concurrently),
/// allowing hosts to wrap `!Sync` processors such as CLAP/VST3/AU plugins
/// without audio-thread locks or `unsafe impl Sync`.
pub trait CustomNode: Send + 'static {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>);

    fn set_parameter(&mut self, id: u32, value: f32) -> bool;

    /// Optional per-channel stereo parameter setter for stereo modulation
    /// routes (`left` applied to L, `right` applied to R). Default falls back
    /// to mono average via [`Self::set_parameter`], preserving full back-compat.
    fn set_parameter_stereo(&mut self, id: u32, left: f32, right: f32) -> bool {
        self.set_parameter(id, 0.5 * (left + right))
    }

    /// Optional audio-thread pre-flight check invoked before applying an atomic
    /// multi-parameter batch. Nodes that may refuse a valid-range parameter due
    /// to internal state should return `false` here before mutating state so
    /// the host can reject the entire batch with zero partial commits.
    fn validate_parameter(&self, _id: u32, _value: f32) -> bool {
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32>;

    fn send_event(&mut self, _event: EventKind) {}

    /// Drain MIDI events emitted by this node (after `send_event` or `process`).
    /// Writes `(output_port, event)` pairs into `out` and returns the count.
    /// Must never allocate or lock. Default: emits nothing (`0`).
    fn drain_midi_output(&mut self, _out: &mut [(usize, EventKind)]) -> usize {
        0
    }

    /// Drain MIDI events emitted by this node with exact in-block sample offsets.
    /// Writes `(output_port, sample_offset, event)` tuples into `out` where
    /// `sample_offset` is 0-based relative to the start of the most recent
    /// `process` block (`0..frames`). Must never allocate or lock.
    ///
    /// Default delegates to [`Self::drain_midi_output`] at `sample_offset = 0`,
    /// preserving full compatibility with existing custom nodes.
    fn drain_midi_output_timed(&mut self, out: &mut [(usize, usize, EventKind)]) -> usize {
        let mut scratch = [(0usize, EventKind::AllNotesOff); 64];
        let limit = out.len().min(scratch.len());
        let count = self.drain_midi_output(&mut scratch[..limit]).min(limit);
        for (dst, &(port, event)) in out[..count].iter_mut().zip(&scratch[..count]) {
            *dst = (port, 0, event);
        }
        count
    }

    fn meter(&self, _band: usize) -> Option<f32> {
        None
    }

    fn reset(&mut self) {}

    /// Whether signal input `port` currently affects audio output.
    ///
    /// Returning `false` allows the graph engine's demand-liveness pass to sleep
    /// upstream audio branches feeding disabled modulation/FM/sidechain inputs
    /// (for example a `pm` input while `pmIndex == 0` or an `fm` input while
    /// `fmDepth == 0`). Must be O(1), lock-free, and zero-allocation.
    /// Default: `true`.
    fn input_port_demanded(&self, _port: usize) -> bool {
        true
    }

    /// Whether changing parameter `id` can change [`Self::input_port_demanded`].
    ///
    /// Used by the graph engine to mark upstream control ancestors as
    /// demand-gating and raise `demand_dirty` only on gating parameters (never on
    /// ordinary DSP sweeps). Must be O(1), lock-free, and zero-allocation.
    /// Default: `false`.
    fn param_affects_demand(&self, _id: u32) -> bool {
        false
    }

    /// Algorithmic processing latency in samples reported to hosts for Plugin
    /// Delay Compensation (PDC) and internal parallel-branch alignment.
    /// Must be deterministic and lock-free (never allocate). Default: `0`.
    fn latency_samples(&self) -> usize {
        0
    }

    /// Upper-bound tail length in samples after audio input ceases, reported to
    /// hosts via CLAP `CLAP_EXT_TAIL` and VST3 `getTailSamples()`.
    /// Return `None` for free-running generators, synths, loopers, samplers, or
    /// infinite-tail processors; `Some(0)` for stateless/memoryless processors.
    fn tail_samples(&self) -> Option<u32> {
        Some(self.latency_samples().min(u32::MAX as usize - 1) as u32)
    }

    /// Accept a typed resource (PCM, partial tables, wavetables, ...) between
    /// process blocks. Never called from `process`; implementations may
    /// allocate here and must publish the result before returning. `slot`
    /// selects one of a node's resource inputs, `kind` is a
    /// [`crate::resource`] kind, `meta` carries small kind-specific scalars and
    /// `data` the payload. Returns `false` for unsupported or invalid input.
    fn receive_resource(&mut self, _slot: u32, _kind: u32, _meta: &[f32], _data: &[f32]) -> bool {
        false
    }

    /// Apply a bounded, node-defined command between process blocks (arm,
    /// clear, seek, ...). Same threading contract as [`Self::receive_resource`].
    fn apply_command(&mut self, _opcode: u32, _args: &[f32]) -> bool {
        false
    }

    /// Off-callback readback of a typed resource slice (e.g., captured stereo PCM
    /// or loaded sample metadata/frames). Writes up to `meta_out.len()` metadata
    /// floats and up to `data_out.len()` payload floats starting at `offset` (in
    /// `f32` elements), returning `Some((meta_written, data_written))`.
    /// When both `meta_out` and `data_out` are empty, nodes may return
    /// `Some((total_meta, total_data))` as a size probe. Default: `None`.
    fn export_resource(
        &self,
        _slot: u32,
        _kind: u32,
        _offset: u32,
        _meta_out: &mut [f32],
        _data_out: &mut [f32],
    ) -> Option<(usize, usize)> {
        None
    }

    /// Audio-thread safe, zero-allocation state transfer from a previous instance
    /// of the same node during an atomic live-graph hot-swap. `meta` carries
    /// optional control-thread-prepared scalars (such as loop control intents).
    /// Must NEVER allocate, lock, or block. Default: `false`.
    fn transfer_state_from(&mut self, _previous: &mut dyn CustomNode, _meta: &[f32]) -> bool {
        false
    }

    /// Bind `target` (another node, normally of the same type) to this node's
    /// already prepared resource in `slot` without copying it, e.g. sample
    /// regions sharing one PCM allocation (`NodeCapabilities::supports_sample_sharing`).
    /// Control thread, between process blocks; the swapped-out resource of the
    /// target is released here, never in `process`. Default: `false`.
    fn share_resource_with(&self, _slot: u32, _target: &mut dyn CustomNode) -> bool {
        false
    }

    /// Downcast hook used inside [`Self::transfer_state_from`] to recover a
    /// sibling node of the same concrete type. Default returns `None`.
    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        None
    }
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

    /// Return `true` for nodes that must remain active even with nothing
    /// connected downstream (for example, retrospective audio capture rings or
    /// passive analyzers). Default: `false`.
    fn always_active(&self) -> bool {
        false
    }

    /// Host-facing behaviour this node type opts into (PCM assets, partial
    /// targets, capture rings, state transfer, ...). Default: none.
    fn capabilities(&self) -> NodeCapabilities {
        NodeCapabilities::NONE
    }

    /// Optional static GUI-free presentation metadata (`DevicePresentationSpec` v1)
    /// for native hosts and inspectors. Default: `None`.
    #[cfg(not(target_arch = "wasm32"))]
    fn presentation_spec(&self) -> Option<&'static crate::presentation::DevicePresentationSpec> {
        None
    }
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
    pub const fn new_const() -> Self {
        Self {
            factories: BTreeMap::new(),
        }
    }

    pub fn new() -> Self {
        Self::default()
    }

    pub fn register<F: CustomNodeFactory>(&mut self, factory: F) -> Result<(), GraphError> {
        self.register_arc(Arc::new(factory))
    }

    /// Register `factory`, or succeed idempotently if an identical spec is already registered.
    pub fn register_or_match<F: CustomNodeFactory>(
        &mut self,
        factory: F,
    ) -> Result<(), GraphError> {
        let spec = factory.spec();
        if !spec.valid() {
            return Err(GraphError::InvalidPreparation);
        }
        if let Some(existing) = self.factories.get(&spec.type_id) {
            if existing.spec() == spec {
                return Ok(());
            }
            return Err(GraphError::DuplicateCustomNode(spec.type_id.clone()));
        }
        self.factories
            .insert(spec.type_id.clone(), Arc::new(factory));
        Ok(())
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

    /// Insert `factory` or replace an existing registration with the same `type_id`.
    /// Returns `Ok(true)` if an existing factory was replaced, or `Ok(false)` if newly inserted.
    pub fn replace<F: CustomNodeFactory>(&mut self, factory: F) -> Result<bool, GraphError> {
        self.replace_arc(Arc::new(factory))
    }

    /// Insert `factory` or replace an existing registration with the same `type_id`.
    /// Returns `Ok(true)` if an existing factory was replaced, or `Ok(false)` if newly inserted.
    pub fn replace_arc(&mut self, factory: Arc<dyn CustomNodeFactory>) -> Result<bool, GraphError> {
        let spec = factory.spec();
        if !spec.valid() {
            return Err(GraphError::InvalidPreparation);
        }
        let id = spec.type_id.clone();
        Ok(self.factories.insert(id, factory).is_some())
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

    /// Look up a registered factory's optional static presentation spec by `type_id`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn presentation_spec(
        &self,
        type_id: &str,
    ) -> Option<&'static crate::presentation::DevicePresentationSpec> {
        self.factories.get(type_id)?.presentation_spec()
    }

    /// Iterate over all registered custom node factories in deterministic
    /// `type_id` order (backed by `BTreeMap`).
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Arc<dyn CustomNodeFactory>)> {
        self.factories.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// Export a portable JSON manifest of every registered custom node spec
    /// (consumed by JS/TS `defineCustomNode` and registry tooling).
    pub fn manifest_json(&self) -> Value {
        json!({
            "schemaVersion": 1,
            "nodes": self.factories.values().map(|f| {
                let mut spec = f.spec().to_json();
                if let Some(obj) = spec.as_object_mut() {
                    if f.always_active() {
                        obj.insert("alwaysActive".into(), Value::Bool(true));
                    }
                    let capabilities = f.capabilities();
                    if !capabilities.is_none() {
                        obj.insert("capabilities".into(), capabilities.to_json());
                    }
                }
                spec
            }).collect::<Vec<_>>(),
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
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'/')
}
