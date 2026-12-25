//! Versioned, canonical node port and parameter descriptor catalog.
//!
//! Built from a single source of truth: built-in `manifold-core` node kinds
//! (`WORKSPACE_TYPES` + `parameter_catalog`) combined with every factory in a
//! [`NodeRegistry`] (official packs and external third-party `manifold-node-v1`
//! nodes). Hosts use this catalog for authoring, reopen, CLI inspection, and
//! offline export without port-0 inference or silent signal-kind drops.
//!
//! Undeclared metadata fields (`unit`, `scale`, `step`, `choices`,
//! `smoothing_ms`, `automatable`) are represented explicitly as `None` (JSON
//! `null` / omitted) rather than synthesized defaults, so presentation and
//! migration layers can distinguish authoritative declarations from unknown
//! properties.

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value, json};

use crate::custom_node::{NodeCapabilities, NodeRegistry, decimal_f64};
use crate::graph::{NodeKind, SignalKind};
use crate::node_catalog::WORKSPACE_TYPES;
use crate::parameter_catalog::workspace_parameters;

/// Schema version of [`DescriptorCatalog`] JSON exports.
pub const DESCRIPTOR_CATALOG_SCHEMA_VERSION: u32 = 1;

/// Direction of a signal or parameter-modulation port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortDirection {
    Input,
    Output,
}

impl PortDirection {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
        }
    }
}

/// Stable descriptor for one input or output port on a node type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortDescriptor {
    pub index: usize,
    pub label: String,
    pub signal: SignalKind,
    pub direction: PortDirection,
    /// When `Some(id)`, this input port is a control-rate modulation port
    /// targeting node parameter `id`.
    pub parameter_id: Option<u32>,
}

impl PortDescriptor {
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("index".into(), Value::from(self.index));
        map.insert("label".into(), Value::from(self.label.as_str()));
        map.insert("signal".into(), Value::from(self.signal.name()));
        map.insert("direction".into(), Value::from(self.direction.as_str()));
        if let Some(parameter_id) = self.parameter_id {
            map.insert("parameterId".into(), Value::from(parameter_id));
        }
        Value::Object(map)
    }
}

/// Canonical response scaling curve for a numeric parameter (unified with
/// [`manifold_node::ParamScale`]).
pub use manifold_node::ParamScale as ParameterScale;

/// Stable discrete choice entry for stepped/enum parameters.
#[derive(Clone, Debug, PartialEq)]
pub struct ParameterChoice {
    pub value: f64,
    pub token: String,
    pub label: String,
}

impl ParameterChoice {
    pub fn to_json(&self) -> Value {
        json!({
            "value": self.value,
            "token": self.token,
            "label": self.label,
        })
    }
}

/// Complete, finite, host-facing descriptor for one node parameter.
///
/// Optional fields are `Some(...)` only when authoritatively declared by the
/// underlying parameter contract, and `None` when the source spec does not
/// declare that property (never silently synthesized).
#[derive(Clone, Debug, PartialEq)]
pub struct ParameterDescriptor {
    pub id: u32,
    pub key: String,
    pub label: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub unit: Option<String>,
    pub scale: Option<ParameterScale>,
    pub step: Option<f64>,
    pub choices: Option<Vec<ParameterChoice>>,
    pub smoothing_ms: Option<f64>,
    pub automatable: Option<bool>,
    pub discrete: bool,
}

impl ParameterDescriptor {
    pub fn validate(&self) -> Result<(), CatalogError> {
        if self.key.trim().is_empty() || self.label.trim().is_empty() {
            return Err(CatalogError::InvalidDescriptor {
                type_id: String::new(),
                reason: format!("parameter {} has empty key or label", self.id),
            });
        }
        if !self.min.is_finite()
            || !self.max.is_finite()
            || !self.default.is_finite()
            || self.min > self.max
            || self.default < self.min
            || self.default > self.max
        {
            return Err(CatalogError::InvalidDescriptor {
                type_id: String::new(),
                reason: format!(
                    "parameter `{}` has non-finite or out-of-range bounds [{}, {}] default {}",
                    self.key, self.min, self.max, self.default
                ),
            });
        }
        if let Some(unit) = &self.unit
            && unit.trim().is_empty()
        {
            return Err(CatalogError::InvalidDescriptor {
                type_id: String::new(),
                reason: format!(
                    "parameter `{}` declared an empty unit string (use None when unknown)",
                    self.key
                ),
            });
        }
        if let Some(step) = self.step
            && (!step.is_finite() || step <= 0.0)
        {
            return Err(CatalogError::InvalidDescriptor {
                type_id: String::new(),
                reason: format!("parameter `{}` has invalid step {step}", self.key),
            });
        }
        if let Some(smoothing_ms) = self.smoothing_ms
            && (!smoothing_ms.is_finite() || smoothing_ms < 0.0)
        {
            return Err(CatalogError::InvalidDescriptor {
                type_id: String::new(),
                reason: format!(
                    "parameter `{}` has invalid smoothing_ms {smoothing_ms}",
                    self.key
                ),
            });
        }
        if let Some(choices) = &self.choices {
            if choices.is_empty() {
                return Err(CatalogError::InvalidDescriptor {
                    type_id: String::new(),
                    reason: format!(
                        "parameter `{}` declared an empty choice list (use None when undeclared)",
                        self.key
                    ),
                });
            }
            let mut choice_tokens = HashSet::with_capacity(choices.len());
            for choice in choices {
                if !choice.value.is_finite()
                    || choice.value < self.min
                    || choice.value > self.max
                    || choice.token.trim().is_empty()
                    || choice.label.trim().is_empty()
                    || !choice_tokens.insert(choice.token.as_str())
                {
                    return Err(CatalogError::InvalidDescriptor {
                        type_id: String::new(),
                        reason: format!("parameter `{}` has invalid or duplicate choice", self.key),
                    });
                }
            }
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("id".into(), Value::from(self.id));
        map.insert("key".into(), Value::from(self.key.as_str()));
        map.insert("label".into(), Value::from(self.label.as_str()));
        map.insert("min".into(), Value::from(self.min));
        map.insert("max".into(), Value::from(self.max));
        map.insert("default".into(), Value::from(self.default));
        map.insert(
            "unit".into(),
            self.unit.as_deref().map_or(Value::Null, Value::from),
        );
        map.insert(
            "scale".into(),
            self.scale
                .map_or(Value::Null, |scale| Value::from(scale.as_str())),
        );
        map.insert("step".into(), self.step.map_or(Value::Null, Value::from));
        map.insert(
            "choices".into(),
            self.choices.as_ref().map_or(Value::Null, |choices| {
                Value::Array(choices.iter().map(ParameterChoice::to_json).collect())
            }),
        );
        map.insert(
            "smoothingMs".into(),
            self.smoothing_ms.map_or(Value::Null, Value::from),
        );
        map.insert(
            "automatable".into(),
            self.automatable.map_or(Value::Null, Value::from),
        );
        map.insert("discrete".into(), Value::from(self.discrete));
        Value::Object(map)
    }
}

/// Complete port, parameter, and capability descriptor for one node type.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeDescriptor {
    pub type_id: String,
    pub version: String,
    pub display_name: String,
    pub always_active: bool,
    pub capabilities: NodeCapabilities,
    pub inputs: Vec<PortDescriptor>,
    pub outputs: Vec<PortDescriptor>,
    pub parameters: Vec<ParameterDescriptor>,
}

impl NodeDescriptor {
    /// Resolve an input port strictly by its stable label AND expected signal
    /// kind. Never falls back to port 0 and never silently accepts a mismatched
    /// signal kind.
    pub fn resolve_input_port(
        &self,
        label: &str,
        expected_signal: SignalKind,
    ) -> Result<&PortDescriptor, CatalogError> {
        let port = self
            .inputs
            .iter()
            .find(|p| p.label == label)
            .ok_or_else(|| CatalogError::UnknownPort {
                type_id: self.type_id.clone(),
                direction: PortDirection::Input,
                label: label.to_owned(),
            })?;
        if port.signal != expected_signal {
            return Err(CatalogError::SignalKindMismatch {
                type_id: self.type_id.clone(),
                direction: PortDirection::Input,
                label: label.to_owned(),
                expected: expected_signal,
                actual: port.signal,
            });
        }
        Ok(port)
    }

    /// Resolve an output port strictly by its stable label AND expected signal
    /// kind. Never falls back to port 0 and never silently accepts a mismatched
    /// signal kind.
    pub fn resolve_output_port(
        &self,
        label: &str,
        expected_signal: SignalKind,
    ) -> Result<&PortDescriptor, CatalogError> {
        let port = self
            .outputs
            .iter()
            .find(|p| p.label == label)
            .ok_or_else(|| CatalogError::UnknownPort {
                type_id: self.type_id.clone(),
                direction: PortDirection::Output,
                label: label.to_owned(),
            })?;
        if port.signal != expected_signal {
            return Err(CatalogError::SignalKindMismatch {
                type_id: self.type_id.clone(),
                direction: PortDirection::Output,
                label: label.to_owned(),
                expected: expected_signal,
                actual: port.signal,
            });
        }
        Ok(port)
    }

    pub fn parameter_by_id(&self, id: u32) -> Option<&ParameterDescriptor> {
        self.parameters.iter().find(|p| p.id == id)
    }

    pub fn parameter_by_key(&self, key: &str) -> Option<&ParameterDescriptor> {
        self.parameters.iter().find(|p| p.key == key)
    }

    pub fn validate(&self) -> Result<(), CatalogError> {
        if self.type_id.trim().is_empty()
            || self.version.trim().is_empty()
            || self.display_name.trim().is_empty()
        {
            return Err(CatalogError::InvalidDescriptor {
                type_id: self.type_id.clone(),
                reason: "node descriptor has empty type_id, version, or display_name".into(),
            });
        }
        let mut in_labels = HashSet::with_capacity(self.inputs.len());
        for (idx, port) in self.inputs.iter().enumerate() {
            if port.direction != PortDirection::Input
                || port.index != idx
                || port.label.trim().is_empty()
                || !in_labels.insert(port.label.as_str())
            {
                return Err(CatalogError::InvalidDescriptor {
                    type_id: self.type_id.clone(),
                    reason: format!("invalid or duplicate input port `{}`", port.label),
                });
            }
        }
        let mut out_labels = HashSet::with_capacity(self.outputs.len());
        for (idx, port) in self.outputs.iter().enumerate() {
            if port.direction != PortDirection::Output
                || port.index != idx
                || port.label.trim().is_empty()
                || !out_labels.insert(port.label.as_str())
            {
                return Err(CatalogError::InvalidDescriptor {
                    type_id: self.type_id.clone(),
                    reason: format!("invalid or duplicate output port `{}`", port.label),
                });
            }
        }
        let mut param_ids = HashSet::with_capacity(self.parameters.len());
        let mut param_keys = HashSet::with_capacity(self.parameters.len());
        for param in &self.parameters {
            param.validate().map_err(|err| match err {
                CatalogError::InvalidDescriptor { reason, .. } => CatalogError::InvalidDescriptor {
                    type_id: self.type_id.clone(),
                    reason,
                },
                other => other,
            })?;
            if !param_ids.insert(param.id) || !param_keys.insert(param.key.as_str()) {
                return Err(CatalogError::InvalidDescriptor {
                    type_id: self.type_id.clone(),
                    reason: format!("duplicate parameter id {} or key `{}`", param.id, param.key),
                });
            }
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("typeId".into(), Value::from(self.type_id.as_str()));
        map.insert("version".into(), Value::from(self.version.as_str()));
        map.insert(
            "displayName".into(),
            Value::from(self.display_name.as_str()),
        );
        if self.always_active {
            map.insert("alwaysActive".into(), Value::Bool(true));
        }
        if !self.capabilities.is_none() {
            map.insert("capabilities".into(), self.capabilities.to_json());
        }
        map.insert(
            "inputs".into(),
            Value::Array(self.inputs.iter().map(PortDescriptor::to_json).collect()),
        );
        map.insert(
            "outputs".into(),
            Value::Array(self.outputs.iter().map(PortDescriptor::to_json).collect()),
        );
        map.insert(
            "parameters".into(),
            Value::Array(
                self.parameters
                    .iter()
                    .map(ParameterDescriptor::to_json)
                    .collect(),
            ),
        );
        Value::Object(map)
    }
}

/// Errors produced when building, querying, or validating a [`DescriptorCatalog`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogError {
    UnknownNodeType(String),
    DuplicateNodeType(String),
    UnknownPort {
        type_id: String,
        direction: PortDirection,
        label: String,
    },
    SignalKindMismatch {
        type_id: String,
        direction: PortDirection,
        label: String,
        expected: SignalKind,
        actual: SignalKind,
    },
    InvalidDescriptor {
        type_id: String,
        reason: String,
    },
}

/// Versioned catalog of every built-in `manifold-core` node plus every custom
/// or official-pack node registered in a [`NodeRegistry`].
#[derive(Clone, Debug, PartialEq)]
pub struct DescriptorCatalog {
    pub schema_version: u32,
    pub engine_version: String,
    pub nodes: Vec<NodeDescriptor>,
}

impl DescriptorCatalog {
    /// Build a deterministic, sorted descriptor catalog from `manifold-core`'s
    /// built-in nodes and all factories registered in `registry`.
    ///
    /// Rejects duplicate `type_id` entries explicitly via
    /// [`CatalogError::DuplicateNodeType`] rather than silently replacing an
    /// earlier node descriptor.
    pub fn try_build(registry: &NodeRegistry) -> Result<Self, CatalogError> {
        let engine_version = env!("CARGO_PKG_VERSION").to_owned();
        let mut by_id: BTreeMap<String, NodeDescriptor> = BTreeMap::new();

        for entry in WORKSPACE_TYPES {
            let Some(kind) = NodeKind::from_abi_code(entry.code, entry.a as f32, entry.b as f32)
            else {
                continue;
            };
            let descriptor = describe_core_kind(entry.id, &engine_version, &kind);
            if by_id.contains_key(&descriptor.type_id) {
                return Err(CatalogError::DuplicateNodeType(descriptor.type_id));
            }
            by_id.insert(descriptor.type_id.clone(), descriptor);
        }

        for (type_id, factory) in registry.iter() {
            if by_id.contains_key(type_id) {
                return Err(CatalogError::DuplicateNodeType(type_id.to_owned()));
            }
            let spec = factory.spec();
            let mut inputs = Vec::with_capacity(spec.inputs.len() + spec.parameters.len());
            for (index, port) in spec.inputs.iter().enumerate() {
                inputs.push(PortDescriptor {
                    index,
                    label: port.name.clone(),
                    signal: port.signal,
                    direction: PortDirection::Input,
                    parameter_id: None,
                });
            }
            for (offset, param) in spec.parameters.iter().enumerate() {
                inputs.push(PortDescriptor {
                    index: spec.inputs.len() + offset,
                    label: format!("parameter:{}", param.id),
                    signal: SignalKind::Control,
                    direction: PortDirection::Input,
                    parameter_id: Some(param.id),
                });
            }
            let outputs = spec
                .outputs
                .iter()
                .enumerate()
                .map(|(index, port)| PortDescriptor {
                    index,
                    label: port.name.clone(),
                    signal: port.signal,
                    direction: PortDirection::Output,
                    parameter_id: None,
                })
                .collect();
            let parameters = spec
                .parameters
                .iter()
                .map(|param| ParameterDescriptor {
                    id: param.id,
                    key: param.name.clone(),
                    label: param.label.clone(),
                    min: decimal_f64(param.min),
                    max: decimal_f64(param.max),
                    default: decimal_f64(param.default),
                    unit: (!param.unit.trim().is_empty()).then(|| param.unit.clone()),
                    // CustomParamSpec declares `discrete` only; continuous response
                    // curve, step increment, choice tokens, smoothing, and automation
                    // eligibility are unknown (`None`) unless explicitly authored.
                    scale: param.discrete.then_some(ParameterScale::Stepped),
                    step: None,
                    choices: None,
                    smoothing_ms: None,
                    automatable: None,
                    discrete: param.discrete,
                })
                .collect();
            let descriptor = NodeDescriptor {
                type_id: type_id.to_owned(),
                version: spec.version.clone(),
                display_name: spec.display_name.clone(),
                always_active: factory.always_active(),
                capabilities: factory.capabilities(),
                inputs,
                outputs,
                parameters,
            };
            by_id.insert(descriptor.type_id.clone(), descriptor);
        }

        let catalog = Self {
            schema_version: DESCRIPTOR_CATALOG_SCHEMA_VERSION,
            engine_version,
            nodes: by_id.into_values().collect(),
        };
        catalog.validate()?;
        Ok(catalog)
    }

    /// Build a validated catalog from an explicit list of node descriptors,
    /// rejecting duplicate `type_id` entries.
    pub fn from_nodes(
        engine_version: impl Into<String>,
        nodes: Vec<NodeDescriptor>,
    ) -> Result<Self, CatalogError> {
        let mut by_id = BTreeMap::new();
        for node in nodes {
            if by_id.contains_key(&node.type_id) {
                return Err(CatalogError::DuplicateNodeType(node.type_id));
            }
            by_id.insert(node.type_id.clone(), node);
        }
        let catalog = Self {
            schema_version: DESCRIPTOR_CATALOG_SCHEMA_VERSION,
            engine_version: engine_version.into(),
            nodes: by_id.into_values().collect(),
        };
        catalog.validate()?;
        Ok(catalog)
    }

    pub fn get(&self, type_id: &str) -> Option<&NodeDescriptor> {
        self.nodes
            .binary_search_by(|node| node.type_id.as_str().cmp(type_id))
            .ok()
            .map(|idx| &self.nodes[idx])
    }

    pub fn resolve_input_port(
        &self,
        type_id: &str,
        label: &str,
        expected_signal: SignalKind,
    ) -> Result<&PortDescriptor, CatalogError> {
        let node = self
            .get(type_id)
            .ok_or_else(|| CatalogError::UnknownNodeType(type_id.to_owned()))?;
        node.resolve_input_port(label, expected_signal)
    }

    pub fn resolve_output_port(
        &self,
        type_id: &str,
        label: &str,
        expected_signal: SignalKind,
    ) -> Result<&PortDescriptor, CatalogError> {
        let node = self
            .get(type_id)
            .ok_or_else(|| CatalogError::UnknownNodeType(type_id.to_owned()))?;
        node.resolve_output_port(label, expected_signal)
    }

    pub fn validate(&self) -> Result<(), CatalogError> {
        let mut seen = HashSet::with_capacity(self.nodes.len());
        for node in &self.nodes {
            if !seen.insert(node.type_id.as_str()) {
                return Err(CatalogError::DuplicateNodeType(node.type_id.clone()));
            }
            node.validate()?;
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "schemaVersion": self.schema_version,
            "engineVersion": self.engine_version,
            "nodes": self.nodes.iter().map(NodeDescriptor::to_json).collect::<Vec<_>>(),
        })
    }

    /// Canonical compact JSON encoding with deterministic key and node ordering.
    pub fn to_canonical_json(&self) -> String {
        serde_json::to_string(&self.to_json()).expect("descriptor catalog JSON serialization")
    }
}

fn describe_core_kind(type_id: &str, engine_version: &str, kind: &NodeKind) -> NodeDescriptor {
    let inputs = (0..kind.input_port_count())
        .filter_map(|index| {
            Some(PortDescriptor {
                index,
                label: kind.input_port_name(index)?,
                signal: kind.input_port_signal(index)?,
                direction: PortDirection::Input,
                parameter_id: kind.parameter_port(index),
            })
        })
        .collect();
    let outputs = (0..kind.output_port_count())
        .filter_map(|index| {
            Some(PortDescriptor {
                index,
                label: kind.output_port_label(index)?,
                signal: kind.output_port_signal(index)?,
                direction: PortDirection::Output,
                parameter_id: None,
            })
        })
        .collect();
    let parameters = workspace_parameters(type_id)
        .iter()
        .map(|spec| ParameterDescriptor {
            id: spec.id,
            key: format!("param_{}", spec.id),
            label: format!("Parameter {}", spec.id),
            min: spec.min,
            max: spec.max,
            default: spec.default,
            // Core numeric `ParameterSpec` declares numeric range, default, and
            // discrete flag only; units, curves, step increments, choice tokens,
            // smoothing, and automation eligibility remain explicitly unknown (`None`).
            unit: None,
            scale: spec.discrete.then_some(ParameterScale::Stepped),
            step: None,
            choices: None,
            smoothing_ms: None,
            automatable: None,
            discrete: spec.discrete,
        })
        .collect();
    let capabilities = match kind {
        NodeKind::MidiInput | NodeKind::MidiOutput | NodeKind::MidiVelocityMapper { .. } => {
            NodeCapabilities {
                supports_note_occurrence_id: true,
                supports_note_expression_id: true,
                supports_panic: true,
                supports_note_expression: true,
                supports_poly_pressure: true,
                ..NodeCapabilities::NONE
            }
        }
        NodeKind::MidiChannelSplit { .. }
        | NodeKind::MidiNoteSplit { .. }
        | NodeKind::MidiTranspose { .. }
        | NodeKind::MidiNoteFilter { .. }
        | NodeKind::MidiScaleQuantizer { .. } => NodeCapabilities {
            supports_note_occurrence_id: true,
            supports_note_expression_id: true,
            supports_panic: true,
            ..NodeCapabilities::NONE
        },
        NodeKind::VoiceSynth | NodeKind::VoiceAllocator { .. } => NodeCapabilities {
            supports_note_occurrence_id: true,
            supports_note_expression_id: true,
            supports_panic: true,
            supports_note_expression: true,
            supports_poly_pressure: true,
            ..NodeCapabilities::NONE
        },
        _ => NodeCapabilities::NONE,
    };
    NodeDescriptor {
        type_id: type_id.to_owned(),
        version: engine_version.to_owned(),
        display_name: type_id.to_owned(),
        always_active: false,
        capabilities,
        inputs,
        outputs,
        parameters,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custom_node::{
        CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
        CustomPortSpec, CustomProcessCtx,
    };
    use crate::graph::GraphError;

    struct DummyNode;
    impl CustomNode for DummyNode {
        fn process(&mut self, _ctx: &mut CustomProcessCtx<'_>) {}
        fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
            true
        }
        fn parameter_target(&self, _id: u32) -> Option<f32> {
            Some(0.5)
        }
    }

    struct DummyFactory(CustomNodeSpec);
    impl CustomNodeFactory for DummyFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }
        fn prepare(
            &self,
            _config: &CustomNodeConfig,
            _sample_rate: f32,
            _max_frames: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(DummyNode))
        }
    }

    #[test]
    fn catalog_distinguishes_declared_vs_unknown_metadata_and_rejects_duplicates() {
        let mut registry = NodeRegistry::new();
        registry
            .register(DummyFactory(CustomNodeSpec {
                type_id: "acme/stereo-fx".into(),
                display_name: "Stereo FX".into(),
                version: "1.2.0".into(),
                inputs: vec![CustomPortSpec::audio("in"), CustomPortSpec::audio("key")],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![CustomParamSpec::float(
                    0,
                    "cutoff_hz",
                    "Cutoff",
                    20.0,
                    20_000.0,
                    1_000.0,
                    "Hz",
                )],
            }))
            .unwrap();

        let catalog = DescriptorCatalog::try_build(&registry).unwrap();
        assert_eq!(catalog.schema_version, DESCRIPTOR_CATALOG_SCHEMA_VERSION);

        // Declared unit is preserved; undeclared scale/step/choices/smoothing/automatable are None.
        let fx = catalog.get("acme/stereo-fx").unwrap();
        let cutoff = fx.parameter_by_key("cutoff_hz").unwrap();
        assert_eq!(cutoff.unit.as_deref(), Some("Hz"));
        assert_eq!(cutoff.scale, None);
        assert_eq!(cutoff.step, None);
        assert_eq!(cutoff.choices, None);
        assert_eq!(cutoff.smoothing_ms, None);
        assert_eq!(cutoff.automatable, None);

        // Core node with undeclared unit/scale/automatable keeps them None (not synthesized).
        let gain = catalog.get("gain").unwrap();
        assert_eq!(gain.parameters[0].unit, None);
        assert_eq!(gain.parameters[0].scale, None);
        assert_eq!(gain.parameters[0].automatable, None);

        // Duplicate type_id colliding with built-in core node is rejected explicitly.
        let mut dup_reg = NodeRegistry::new();
        dup_reg
            .register(DummyFactory(CustomNodeSpec {
                type_id: "gain".into(),
                display_name: "Shadow Gain".into(),
                version: "1.0.0".into(),
                inputs: vec![CustomPortSpec::audio("audio")],
                outputs: vec![CustomPortSpec::audio("out")],
                parameters: vec![],
            }))
            .unwrap();
        assert_eq!(
            DescriptorCatalog::try_build(&dup_reg),
            Err(CatalogError::DuplicateNodeType("gain".into()))
        );

        // Signal mismatch and unknown port lookup never silently fall back.
        assert!(matches!(
            catalog.resolve_input_port("acme/stereo-fx", "key", SignalKind::Midi),
            Err(CatalogError::SignalKindMismatch { .. })
        ));
        assert!(matches!(
            catalog.resolve_input_port("acme/stereo-fx", "nonexistent", SignalKind::Audio),
            Err(CatalogError::UnknownPort { .. })
        ));

        // Capability negotiation: MidiNoteRouter-backed pitch transforms declare
        // native signed-occurrence and Panic support, while per-note expression
        // stays explicitly Unsupported (never implied by occurrence support).
        let transpose = catalog.get("midi-transpose").unwrap();
        assert_eq!(
            transpose.capabilities,
            NodeCapabilities {
                supports_note_occurrence_id: true,
                supports_note_expression_id: true,
                supports_panic: true,
                ..NodeCapabilities::NONE
            }
        );
        assert_eq!(
            transpose
                .capabilities
                .negotiate_event(crate::events::EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: -2,
                    velocity: 0.75,
                }),
            crate::custom_node::EventNegotiation::Native
        );
        assert_eq!(
            transpose
                .capabilities
                .negotiate_event(crate::events::EventKind::Panic),
            crate::custom_node::EventNegotiation::Native
        );
        assert_eq!(
            transpose
                .capabilities
                .negotiate_event(crate::events::EventKind::NoteExpression {
                    channel: 0,
                    note: 60,
                    expression_id: crate::events::note_expression::BRIGHTNESS,
                    value: 0.5,
                }),
            crate::custom_node::EventNegotiation::Unsupported
        );
        assert_eq!(
            transpose
                .capabilities
                .negotiate_event(crate::events::EventKind::PolyPressure {
                    channel: 0,
                    note: 60,
                    pressure: 90,
                }),
            crate::custom_node::EventNegotiation::Unsupported
        );

        // VoiceSynth preserves occurrence identity alongside key expression.
        let voice_synth = catalog.get("voice-synth").unwrap();
        assert_eq!(
            voice_synth.capabilities,
            NodeCapabilities {
                supports_note_occurrence_id: true,
                supports_note_expression_id: true,
                supports_panic: true,
                supports_note_expression: true,
                supports_poly_pressure: true,
                ..NodeCapabilities::NONE
            }
        );
        assert_eq!(
            voice_synth
                .capabilities
                .negotiate_event(crate::events::EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: -2,
                    velocity: 0.75,
                }),
            crate::custom_node::EventNegotiation::Native
        );
        assert_eq!(
            voice_synth
                .capabilities
                .negotiate_event(crate::events::EventKind::Panic),
            crate::custom_node::EventNegotiation::Native
        );
        assert_eq!(
            voice_synth
                .capabilities
                .negotiate_event(crate::events::EventKind::NoteExpression {
                    channel: 0,
                    note: 60,
                    expression_id: crate::events::note_expression::BRIGHTNESS,
                    value: 0.5,
                }),
            crate::custom_node::EventNegotiation::Native
        );
        assert_eq!(
            voice_synth
                .capabilities
                .negotiate_event(crate::events::EventKind::PolyPressure {
                    channel: 0,
                    note: 60,
                    pressure: 90,
                }),
            crate::custom_node::EventNegotiation::Native
        );
        let roundtrip_caps =
            NodeCapabilities::from_json(&voice_synth.capabilities.to_json()).unwrap();
        assert_eq!(roundtrip_caps, voice_synth.capabilities);

        let second = DescriptorCatalog::try_build(&registry).unwrap();
        assert_eq!(catalog.to_canonical_json(), second.to_canonical_json());
    }
}
