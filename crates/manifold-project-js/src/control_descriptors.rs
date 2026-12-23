//! Companion native control-descriptor contract (`#57`, built on `#47`).
//!
//! Strictly additive beside canonical `manifold.package` v1 (leaves the strict
//! v1 reader untouched). Extracts a deterministic, UI-agnostic descriptor set
//! from a `ProjectPackage`'s `presentation.view`, `state.endpoints`, and
//! authoritative `HostParameter` / `host_slots` metadata so downstream UI hosts
//! (e.g. Rune) can render controls, format units/defaults/readback, reject
//! unknown control types fail-closed, and target stable `HOST_SLOT_BASE + slot`
//! automation IDs.

use std::collections::{BTreeMap, BTreeSet};

use manifold_native::parameters::{HOST_SLOT_BASE, HostSurface, host_slots};
use manifold_native::project::NativeProject;
use serde_json::{Value, json};

use crate::automation_identity::ControlIdentitySnapshot;
use crate::package::ProjectPackage;

/// Default bounded byte ceiling (`16 MiB`) enforced before parsing a descriptor set.
pub const MAX_DESCRIPTOR_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlKind {
    Continuous,
    DiscreteChoice,
    Toggle,
    Keyboard,
}

impl ControlKind {
    fn parse(raw: &str) -> Result<Self, ControlDescriptorError> {
        match raw {
            "continuous" => Ok(Self::Continuous),
            "discrete-choice" => Ok(Self::DiscreteChoice),
            "toggle" => Ok(Self::Toggle),
            "keyboard" => Ok(Self::Keyboard),
            other => Err(ControlDescriptorError::UnknownControlType(other.to_owned())),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Continuous => "continuous",
            Self::DiscreteChoice => "discrete-choice",
            Self::Toggle => "toggle",
            Self::Keyboard => "keyboard",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlScale {
    Linear,
    Log,
}

impl ControlScale {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "linear" => Some(Self::Linear),
            "log" => Some(Self::Log),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Log => "log",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ControlDescriptor {
    pub id: String,
    pub kind: ControlKind,
    pub label: String,
    pub group: String,
    pub path: Option<String>,
    pub unit: Option<String>,
    pub scale: ControlScale,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub default: Option<f64>,
    pub discrete: bool,
    pub choices: Vec<String>,
    pub choice_values: Vec<f64>,
    pub host_slot: Option<u32>,
    pub automation_id: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ControlDescriptorSet {
    pub package_id: String,
    pub package_version: String,
    pub controls: Vec<ControlDescriptor>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ControlDescriptorError {
    Json(String),
    Invalid(&'static str),
    TooLarge {
        bytes: usize,
        limit: usize,
    },
    UnsupportedSchemaVersion(u64),
    UnknownControlType(String),
    DuplicateId(String),
    PackageMismatch {
        field: &'static str,
        expected: String,
        actual: String,
    },
    ControlMismatch {
        id: String,
        field: &'static str,
    },
    ExtractionFailed(String),
}

fn exact_keys(value: &Value, keys: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|obj| obj.len() == keys.len() && keys.iter().all(|k| obj.contains_key(*k)))
}

fn valid_label(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .map(str::to_owned)
}

fn opt_f64(value: &Value, field: &'static str) -> Result<Option<f64>, ControlDescriptorError> {
    match value {
        Value::Null => Ok(None),
        Value::Number(n) => n
            .as_f64()
            .filter(|v| v.is_finite())
            .map(Some)
            .ok_or(ControlDescriptorError::Invalid(field)),
        _ => Err(ControlDescriptorError::Invalid(field)),
    }
}

fn f64_close(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => (x - y).abs() <= 1e-5 * x.abs().max(y.abs()).max(1.0),
        _ => false,
    }
}

impl ControlDescriptorSet {
    /// Extract canonical control descriptors directly from a parsed `ProjectPackage`,
    /// binding each parameter control to its authoritative `#47` `host_slot` and
    /// `HOST_SLOT_BASE + slot` automation ID, and rejecting any unknown
    /// `presentation.view[].type` fail-closed.
    pub fn from_package(pkg: &ProjectPackage) -> Result<Self, ControlDescriptorError> {
        let snap = ControlIdentitySnapshot::from_package(pkg)
            .map_err(|e| ControlDescriptorError::ExtractionFailed(format!("{e:?}")))?;
        let project = NativeProject::parse_with_registry(pkg.state(), pkg.registry())
            .map_err(|e| ControlDescriptorError::ExtractionFailed(format!("{e:?}")))?;
        let exported = host_slots(&project, HostSurface::Exported);
        let state_doc: Value = serde_json::from_slice(pkg.state())
            .map_err(|e| ControlDescriptorError::Json(e.to_string()))?;
        let mut defaults_by_path: BTreeMap<String, (f64, f64, f64)> = BTreeMap::new();
        if let Some(eps) = state_doc["endpoints"].as_array() {
            for ep in eps {
                if let (Some(path), Some(min), Some(max), Some(def)) = (
                    ep["path"].as_str(),
                    ep["min"].as_f64(),
                    ep["max"].as_f64(),
                    ep["default"].as_f64(),
                ) {
                    defaults_by_path.insert(path.to_owned(), (min, max, def));
                }
            }
        }

        let view = pkg
            .presentation
            .as_ref()
            .and_then(|p| p.get("view"))
            .and_then(Value::as_array)
            .ok_or(ControlDescriptorError::Invalid("presentation.view"))?;

        let mut seen_ids = BTreeSet::new();
        let mut controls = Vec::with_capacity(view.len());
        for item in view {
            let id = valid_label(&item["id"]).ok_or(ControlDescriptorError::Invalid("view.id"))?;
            if !seen_ids.insert(id.clone()) {
                return Err(ControlDescriptorError::DuplicateId(id));
            }
            let raw_type = item["type"]
                .as_str()
                .ok_or(ControlDescriptorError::Invalid("view.type"))?;
            let group = item
                .get("group")
                .and_then(valid_label)
                .unwrap_or_else(|| "Controls".to_owned());

            match raw_type {
                "keyboard" => {
                    let label = item
                        .get("label")
                        .and_then(valid_label)
                        .unwrap_or_else(|| "Keyboard".to_owned());
                    controls.push(ControlDescriptor {
                        id,
                        kind: ControlKind::Keyboard,
                        label,
                        group,
                        path: None,
                        unit: None,
                        scale: ControlScale::Linear,
                        min: None,
                        max: None,
                        default: None,
                        discrete: false,
                        choices: Vec::new(),
                        choice_values: Vec::new(),
                        host_slot: None,
                        automation_id: None,
                    });
                }
                "parameter" => {
                    let path = item["path"]
                        .as_str()
                        .filter(|s| {
                            s.starts_with('/') && s.len() > 1 && !s.contains(char::is_whitespace)
                        })
                        .ok_or(ControlDescriptorError::Invalid("view.path"))?
                        .to_owned();
                    let identity = snap.controls.get(&path).ok_or_else(|| {
                        ControlDescriptorError::ExtractionFailed(format!(
                            "view path {path} missing from ControlIdentitySnapshot"
                        ))
                    })?;
                    let slot = identity.slot;
                    let host_param =
                        exported
                            .get(&(slot as usize))
                            .and_then(|p| *p)
                            .ok_or_else(|| {
                                ControlDescriptorError::ExtractionFailed(format!(
                                    "host slot {slot} for {path} not bound in exported host_slots"
                                ))
                            })?;
                    let (min, max, default) = defaults_by_path.get(&path).copied().unwrap_or((
                        f64::from(host_param.min),
                        f64::from(host_param.max),
                        f64::from(host_param.initial),
                    ));
                    let choices: Vec<String> = item
                        .get("choices")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| v.as_str().map(str::to_owned))
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut choice_values: Vec<f64> = item
                        .get("choiceValues")
                        .and_then(Value::as_array)
                        .map(|arr| arr.iter().filter_map(Value::as_f64).collect())
                        .unwrap_or_default();
                    if !choices.is_empty() && choice_values.is_empty() {
                        choice_values = (0..choices.len()).map(|i| i as f64).collect();
                    } else if choices.len() != choice_values.len() {
                        return Err(ControlDescriptorError::Invalid(
                            "choices/choiceValues length",
                        ));
                    }
                    let discrete = identity.discrete;
                    let kind = if !choices.is_empty() {
                        ControlKind::DiscreteChoice
                    } else if discrete && (min - 0.0).abs() < 1e-6 && (max - 1.0).abs() < 1e-6 {
                        ControlKind::Toggle
                    } else {
                        ControlKind::Continuous
                    };
                    let scale = match item.get("scale").and_then(Value::as_str) {
                        Some("log") => ControlScale::Log,
                        None | Some("linear") => ControlScale::Linear,
                        Some(_) => return Err(ControlDescriptorError::Invalid("view.scale")),
                    };
                    controls.push(ControlDescriptor {
                        id,
                        kind,
                        label: identity.label.clone(),
                        group,
                        path: Some(path),
                        unit: identity.unit.clone(),
                        scale,
                        min: Some(min),
                        max: Some(max),
                        default: Some(default),
                        discrete,
                        choices,
                        choice_values,
                        host_slot: Some(slot),
                        automation_id: Some(u64::from(HOST_SLOT_BASE) + u64::from(slot)),
                    });
                }
                other => {
                    return Err(ControlDescriptorError::UnknownControlType(other.to_owned()));
                }
            }
        }

        Ok(Self {
            package_id: pkg.id.clone(),
            package_version: pkg.version.clone(),
            controls,
        })
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, ControlDescriptorError> {
        Self::parse_with_max_bytes(bytes, MAX_DESCRIPTOR_BYTES)
    }

    pub fn parse_with_max_bytes(
        bytes: &[u8],
        max_bytes: usize,
    ) -> Result<Self, ControlDescriptorError> {
        if bytes.len() > max_bytes {
            return Err(ControlDescriptorError::TooLarge {
                bytes: bytes.len(),
                limit: max_bytes,
            });
        }
        let doc: Value = serde_json::from_slice(bytes)
            .map_err(|e| ControlDescriptorError::Json(e.to_string()))?;
        if let Some(v) = doc.get("schemaVersion").and_then(Value::as_u64)
            && v != 1
        {
            return Err(ControlDescriptorError::UnsupportedSchemaVersion(v));
        }
        if !exact_keys(
            &doc,
            &[
                "format",
                "schemaVersion",
                "packageId",
                "packageVersion",
                "controls",
            ],
        ) || doc["format"] != "manifold.control-descriptors"
            || doc["schemaVersion"] != 1
        {
            return Err(ControlDescriptorError::Invalid("descriptor format"));
        }
        let package_id =
            valid_label(&doc["packageId"]).ok_or(ControlDescriptorError::Invalid("packageId"))?;
        let package_version = valid_label(&doc["packageVersion"])
            .ok_or(ControlDescriptorError::Invalid("packageVersion"))?;
        let arr = doc["controls"]
            .as_array()
            .ok_or(ControlDescriptorError::Invalid("controls"))?;

        let mut seen_ids = BTreeSet::new();
        let mut seen_slots = BTreeSet::new();
        let mut seen_paths = BTreeSet::new();
        let mut controls = Vec::with_capacity(arr.len());
        for item in arr {
            if !exact_keys(
                item,
                &[
                    "id",
                    "kind",
                    "label",
                    "group",
                    "path",
                    "unit",
                    "scale",
                    "min",
                    "max",
                    "default",
                    "discrete",
                    "choices",
                    "choiceValues",
                    "hostSlot",
                    "automationId",
                ],
            ) {
                return Err(ControlDescriptorError::Invalid("control keys"));
            }
            let id = valid_label(&item["id"]).ok_or(ControlDescriptorError::Invalid("id"))?;
            if !seen_ids.insert(id.clone()) {
                return Err(ControlDescriptorError::DuplicateId(id));
            }
            let raw_kind = item["kind"]
                .as_str()
                .ok_or(ControlDescriptorError::Invalid("kind"))?;
            let kind = ControlKind::parse(raw_kind)?;
            let label =
                valid_label(&item["label"]).ok_or(ControlDescriptorError::Invalid("label"))?;
            let group =
                valid_label(&item["group"]).ok_or(ControlDescriptorError::Invalid("group"))?;
            let path = match &item["path"] {
                Value::Null => None,
                Value::String(s)
                    if s.starts_with('/') && s.len() > 1 && !s.contains(char::is_whitespace) =>
                {
                    Some(s.clone())
                }
                _ => return Err(ControlDescriptorError::Invalid("path")),
            };
            let unit = match &item["unit"] {
                Value::Null => None,
                Value::String(s) if !s.is_empty() && s.trim() == s && s.len() <= 32 => {
                    Some(s.clone())
                }
                _ => return Err(ControlDescriptorError::Invalid("unit")),
            };
            let scale = item["scale"]
                .as_str()
                .and_then(ControlScale::parse)
                .ok_or(ControlDescriptorError::Invalid("scale"))?;
            let min = opt_f64(&item["min"], "min")?;
            let max = opt_f64(&item["max"], "max")?;
            let default = opt_f64(&item["default"], "default")?;
            if let (Some(lo), Some(hi)) = (min, max) {
                if lo > hi {
                    return Err(ControlDescriptorError::Invalid("bounds/default"));
                }
                if let Some(def) = default
                    && (def < lo || def > hi)
                {
                    return Err(ControlDescriptorError::Invalid("bounds/default"));
                }
            }
            let discrete = item["discrete"]
                .as_bool()
                .ok_or(ControlDescriptorError::Invalid("discrete"))?;
            let choices_arr = item["choices"]
                .as_array()
                .ok_or(ControlDescriptorError::Invalid("choices"))?;
            let mut choices = Vec::with_capacity(choices_arr.len());
            for c in choices_arr {
                choices.push(
                    c.as_str()
                        .ok_or(ControlDescriptorError::Invalid("choice"))?
                        .to_owned(),
                );
            }
            let cv_arr = item["choiceValues"]
                .as_array()
                .ok_or(ControlDescriptorError::Invalid("choiceValues"))?;
            let mut choice_values = Vec::with_capacity(cv_arr.len());
            for cv in cv_arr {
                choice_values.push(
                    cv.as_f64()
                        .filter(|v| v.is_finite())
                        .ok_or(ControlDescriptorError::Invalid("choiceValue"))?,
                );
            }
            if choices.len() != choice_values.len() {
                return Err(ControlDescriptorError::Invalid(
                    "choices/choiceValues length",
                ));
            }
            let host_slot = match &item["hostSlot"] {
                Value::Null => None,
                Value::Number(n) => n
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .map(Some)
                    .ok_or(ControlDescriptorError::Invalid("hostSlot"))?,
                _ => return Err(ControlDescriptorError::Invalid("hostSlot")),
            };
            let automation_id = match &item["automationId"] {
                Value::Null => None,
                Value::Number(n) => n
                    .as_u64()
                    .map(Some)
                    .ok_or(ControlDescriptorError::Invalid("automationId"))?,
                _ => return Err(ControlDescriptorError::Invalid("automationId")),
            };
            if let Some(slot) = host_slot {
                let expected_auto = u64::from(HOST_SLOT_BASE) + u64::from(slot);
                if automation_id != Some(expected_auto) {
                    return Err(ControlDescriptorError::Invalid(
                        "automationId != HOST_SLOT_BASE + hostSlot",
                    ));
                }
                if !seen_slots.insert(slot) {
                    return Err(ControlDescriptorError::Invalid("duplicate hostSlot"));
                }
            } else if automation_id.is_some() {
                return Err(ControlDescriptorError::Invalid(
                    "automationId without hostSlot",
                ));
            }
            if let Some(ref p) = path
                && !seen_paths.insert(p.clone())
            {
                return Err(ControlDescriptorError::Invalid("duplicate path"));
            }
            match kind {
                ControlKind::Keyboard => {
                    if path.is_some()
                        || min.is_some()
                        || max.is_some()
                        || default.is_some()
                        || host_slot.is_some()
                        || automation_id.is_some()
                        || discrete
                        || !choices.is_empty()
                    {
                        return Err(ControlDescriptorError::Invalid("keyboard invariants"));
                    }
                }
                ControlKind::Continuous => {
                    if path.is_none()
                        || min.is_none()
                        || max.is_none()
                        || default.is_none()
                        || host_slot.is_none()
                        || automation_id.is_none()
                        || discrete
                        || !choices.is_empty()
                    {
                        return Err(ControlDescriptorError::Invalid("continuous invariants"));
                    }
                }
                ControlKind::DiscreteChoice => {
                    if path.is_none()
                        || min.is_none()
                        || max.is_none()
                        || default.is_none()
                        || host_slot.is_none()
                        || automation_id.is_none()
                        || !discrete
                        || choices.is_empty()
                    {
                        return Err(ControlDescriptorError::Invalid(
                            "discrete-choice invariants",
                        ));
                    }
                }
                ControlKind::Toggle => {
                    if path.is_none()
                        || min.is_none()
                        || max.is_none()
                        || default.is_none()
                        || host_slot.is_none()
                        || automation_id.is_none()
                        || !discrete
                    {
                        return Err(ControlDescriptorError::Invalid("toggle invariants"));
                    }
                }
            }
            controls.push(ControlDescriptor {
                id,
                kind,
                label,
                group,
                path,
                unit,
                scale,
                min,
                max,
                default,
                discrete,
                choices,
                choice_values,
                host_slot,
                automation_id,
            });
        }

        Ok(Self {
            package_id,
            package_version,
            controls,
        })
    }

    pub fn to_canonical_json(&self) -> Value {
        let controls: Vec<Value> = self
            .controls
            .iter()
            .map(|c| {
                json!({
                    "id": c.id,
                    "kind": c.kind.as_str(),
                    "label": c.label,
                    "group": c.group,
                    "path": c.path,
                    "unit": c.unit,
                    "scale": c.scale.as_str(),
                    "min": c.min,
                    "max": c.max,
                    "default": c.default,
                    "discrete": c.discrete,
                    "choices": c.choices,
                    "choiceValues": c.choice_values,
                    "hostSlot": c.host_slot,
                    "automationId": c.automation_id,
                })
            })
            .collect();
        json!({
            "format": "manifold.control-descriptors",
            "schemaVersion": 1,
            "packageId": self.package_id,
            "packageVersion": self.package_version,
            "controls": controls,
        })
    }

    /// Verify this descriptor set matches the live extracted descriptors of `pkg`
    /// across identity, control kind, unit, bounds/default, choices, host slot,
    /// and stable `HOST_SLOT_BASE + slot` automation targeting.
    pub fn verify_against_package(
        &self,
        pkg: &ProjectPackage,
    ) -> Result<(), ControlDescriptorError> {
        let extracted = Self::from_package(pkg)?;
        if self.package_id != extracted.package_id {
            return Err(ControlDescriptorError::PackageMismatch {
                field: "packageId",
                expected: self.package_id.clone(),
                actual: extracted.package_id,
            });
        }
        if self.package_version != extracted.package_version {
            return Err(ControlDescriptorError::PackageMismatch {
                field: "packageVersion",
                expected: self.package_version.clone(),
                actual: extracted.package_version,
            });
        }
        let by_id: BTreeMap<&str, &ControlDescriptor> = extracted
            .controls
            .iter()
            .map(|c| (c.id.as_str(), c))
            .collect();
        if self.controls.len() != extracted.controls.len() {
            return Err(ControlDescriptorError::PackageMismatch {
                field: "controls.len",
                expected: self.controls.len().to_string(),
                actual: extracted.controls.len().to_string(),
            });
        }
        for c in &self.controls {
            let Some(live) = by_id.get(c.id.as_str()) else {
                return Err(ControlDescriptorError::ControlMismatch {
                    id: c.id.clone(),
                    field: "id",
                });
            };
            if c.kind != live.kind {
                return Err(ControlDescriptorError::ControlMismatch {
                    id: c.id.clone(),
                    field: "kind",
                });
            }
            if c.path != live.path {
                return Err(ControlDescriptorError::ControlMismatch {
                    id: c.id.clone(),
                    field: "path",
                });
            }
            if c.unit != live.unit {
                return Err(ControlDescriptorError::ControlMismatch {
                    id: c.id.clone(),
                    field: "unit",
                });
            }
            if c.scale != live.scale {
                return Err(ControlDescriptorError::ControlMismatch {
                    id: c.id.clone(),
                    field: "scale",
                });
            }
            if !f64_close(c.min, live.min)
                || !f64_close(c.max, live.max)
                || !f64_close(c.default, live.default)
            {
                return Err(ControlDescriptorError::ControlMismatch {
                    id: c.id.clone(),
                    field: "bounds/default",
                });
            }
            if c.discrete != live.discrete
                || c.choices != live.choices
                || c.choice_values != live.choice_values
            {
                return Err(ControlDescriptorError::ControlMismatch {
                    id: c.id.clone(),
                    field: "discrete/choices",
                });
            }
            if c.host_slot != live.host_slot || c.automation_id != live.automation_id {
                return Err(ControlDescriptorError::ControlMismatch {
                    id: c.id.clone(),
                    field: "hostSlot/automationId",
                });
            }
        }
        Ok(())
    }
}
