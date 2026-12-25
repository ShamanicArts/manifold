//! Proposed portable preset bank schema (`manifold.preset-bank` v1) carrying
//! named presets with semantic control identities, units, bounds, migration
//! mappings, and per-entry fault isolation without altering strict v1 package readers.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::pack_requirements::{SemVer, VersionRange};
use crate::package::ProjectPackage;

pub const PRESET_BANK_FORMAT: &str = "manifold.preset-bank";
pub const PRESET_BANK_SCHEMA_VERSION: u64 = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct BankControlSpec {
    pub id: String,
    pub min: f64,
    pub max: f64,
    pub unit: Option<String>,
    pub discrete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ControlMigration {
    Rename { from: String, to: String },
    Tombstone { id: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BankPresetValue {
    pub value: f64,
    pub unit: Option<String>,
    /// True when the authored entry used the explicit `{ "value", "unit" }` object form
    /// rather than a bare numeric shorthand.
    pub explicit_unit: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BankPresetEntry {
    pub id: String,
    pub name: String,
    pub values: BTreeMap<String, BankPresetValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PresetBank {
    pub bank_id: String,
    pub bank_version: String,
    pub device_id: String,
    pub device_version_range: VersionRange,
    pub controls: Vec<BankControlSpec>,
    pub migrations: Vec<ControlMigration>,
    pub presets: Vec<BankPresetEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresetBankParseError {
    Json(String),
    UnsupportedFormat(String),
    UnsupportedSchemaVersion(u64),
    InvalidField(&'static str),
    InvalidVersionRange(String),
    DuplicateControlId(String),
    InvalidMigration(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BankCompatibilityDiagnostic {
    DeviceIdMismatch { expected: String, actual: String },
    DeviceVersionIncompatible { required: String, actual: String },
}

impl BankCompatibilityDiagnostic {
    pub fn to_json(&self) -> Value {
        match self {
            Self::DeviceIdMismatch { expected, actual } => json!({
                "code": "device_id_mismatch",
                "expected": expected,
                "actual": actual,
            }),
            Self::DeviceVersionIncompatible { required, actual } => json!({
                "code": "device_version_incompatible",
                "required": required,
                "actual": actual,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PresetEntryDiagnostic {
    DuplicatePresetId {
        preset_id: String,
    },
    DuplicatePresetName {
        name: String,
    },
    MigrationCollision {
        control_id: String,
    },
    UnknownEndpoint {
        control_id: String,
    },
    TombstonedControl {
        control_id: String,
    },
    NonFiniteValue {
        control_id: String,
    },
    NonDiscreteValue {
        control_id: String,
        value: f64,
    },
    OutOfRangeValue {
        control_id: String,
        value: f64,
        min: f64,
        max: f64,
    },
    UnitMismatch {
        control_id: String,
        expected: Option<String>,
        actual: Option<String>,
    },
}

impl PresetEntryDiagnostic {
    pub fn to_json(&self) -> Value {
        match self {
            Self::DuplicatePresetId { preset_id } => json!({
                "code": "duplicate_preset_id",
                "presetId": preset_id,
            }),
            Self::DuplicatePresetName { name } => json!({
                "code": "duplicate_preset_name",
                "name": name,
            }),
            Self::MigrationCollision { control_id } => json!({
                "code": "migration_collision",
                "controlId": control_id,
            }),
            Self::UnknownEndpoint { control_id } => json!({
                "code": "unknown_endpoint",
                "controlId": control_id,
            }),
            Self::TombstonedControl { control_id } => json!({
                "code": "tombstoned_control",
                "controlId": control_id,
            }),
            Self::NonFiniteValue { control_id } => json!({
                "code": "non_finite_value",
                "controlId": control_id,
            }),
            Self::NonDiscreteValue { control_id, value } => json!({
                "code": "non_discrete_value",
                "controlId": control_id,
                "value": value,
            }),
            Self::OutOfRangeValue {
                control_id,
                value,
                min,
                max,
            } => json!({
                "code": "out_of_range",
                "controlId": control_id,
                "value": value,
                "min": min,
                "max": max,
            }),
            Self::UnitMismatch {
                control_id,
                expected,
                actual,
            } => json!({
                "code": "unit_mismatch",
                "controlId": control_id,
                "expected": expected,
                "actual": actual,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AcceptedPreset {
    pub id: String,
    pub name: String,
    /// Resolved canonical semantic control ID -> validated numeric value.
    pub resolved_values: BTreeMap<String, f64>,
    /// Any `(old_id, new_id)` renames applied during schema migration.
    pub applied_migrations: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IsolatedPresetFailure {
    pub index: usize,
    pub id: String,
    pub name: String,
    pub diagnostics: Vec<PresetEntryDiagnostic>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BankValidationOutcome {
    pub bank_diagnostics: Vec<BankCompatibilityDiagnostic>,
    pub accepted: Vec<AcceptedPreset>,
    pub isolated: Vec<IsolatedPresetFailure>,
}

fn exact_keys(value: &Value, keys: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|obj| obj.len() == keys.len() && keys.iter().all(|key| obj.contains_key(*key)))
}

impl PresetBank {
    pub fn parse(bytes: &[u8]) -> Result<Self, PresetBankParseError> {
        let doc: Value =
            serde_json::from_slice(bytes).map_err(|e| PresetBankParseError::Json(e.to_string()))?;

        let format = doc
            .get("format")
            .and_then(Value::as_str)
            .ok_or(PresetBankParseError::InvalidField("format"))?;
        if format != PRESET_BANK_FORMAT {
            return Err(PresetBankParseError::UnsupportedFormat(format.to_owned()));
        }

        let schema_version = doc
            .get("schemaVersion")
            .and_then(Value::as_u64)
            .ok_or(PresetBankParseError::InvalidField("schemaVersion"))?;
        if schema_version != PRESET_BANK_SCHEMA_VERSION {
            return Err(PresetBankParseError::UnsupportedSchemaVersion(
                schema_version,
            ));
        }

        if !exact_keys(
            &doc,
            &[
                "format",
                "schemaVersion",
                "bankId",
                "bankVersion",
                "deviceId",
                "deviceVersionRange",
                "controls",
                "migrations",
                "presets",
            ],
        ) {
            return Err(PresetBankParseError::InvalidField("top-level keys"));
        }

        let bank_id = doc["bankId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(PresetBankParseError::InvalidField("bankId"))?
            .to_owned();
        let bank_version = doc["bankVersion"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(PresetBankParseError::InvalidField("bankVersion"))?
            .to_owned();
        let device_id = doc["deviceId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(PresetBankParseError::InvalidField("deviceId"))?
            .to_owned();
        let dvr_raw = doc["deviceVersionRange"]
            .as_str()
            .ok_or(PresetBankParseError::InvalidField("deviceVersionRange"))?;
        let device_version_range =
            VersionRange::parse(dvr_raw).map_err(PresetBankParseError::InvalidVersionRange)?;

        let raw_controls = doc["controls"]
            .as_array()
            .ok_or(PresetBankParseError::InvalidField("controls"))?;
        let mut controls = Vec::with_capacity(raw_controls.len());
        let mut seen_controls = BTreeSet::new();
        for entry in raw_controls {
            if !exact_keys(entry, &["id", "min", "max", "unit", "discrete"]) {
                return Err(PresetBankParseError::InvalidField("controls[] keys"));
            }
            let id = entry["id"]
                .as_str()
                .filter(|s| s.starts_with('/'))
                .ok_or(PresetBankParseError::InvalidField("controls[].id"))?
                .to_owned();
            if !seen_controls.insert(id.clone()) {
                return Err(PresetBankParseError::DuplicateControlId(id));
            }
            let min = entry["min"]
                .as_f64()
                .filter(|v| v.is_finite())
                .ok_or(PresetBankParseError::InvalidField("controls[].min"))?;
            let max = entry["max"]
                .as_f64()
                .filter(|v| v.is_finite() && *v >= min)
                .ok_or(PresetBankParseError::InvalidField("controls[].max"))?;
            let unit = match &entry["unit"] {
                Value::Null => None,
                Value::String(u) if !u.is_empty() => Some(u.clone()),
                _ => return Err(PresetBankParseError::InvalidField("controls[].unit")),
            };
            let discrete = entry["discrete"]
                .as_bool()
                .ok_or(PresetBankParseError::InvalidField("controls[].discrete"))?;
            controls.push(BankControlSpec {
                id,
                min,
                max,
                unit,
                discrete,
            });
        }

        let raw_migrations = doc["migrations"]
            .as_array()
            .ok_or(PresetBankParseError::InvalidField("migrations"))?;
        let mut migrations = Vec::with_capacity(raw_migrations.len());
        let mut rename_map: BTreeMap<String, String> = BTreeMap::new();
        let mut seen_tombstones: BTreeSet<String> = BTreeSet::new();
        for entry in raw_migrations {
            let kind = entry
                .get("kind")
                .and_then(Value::as_str)
                .ok_or(PresetBankParseError::InvalidField("migrations[].kind"))?;
            match kind {
                "rename" => {
                    if !exact_keys(entry, &["kind", "from", "to"]) {
                        return Err(PresetBankParseError::InvalidField("migrations[] keys"));
                    }
                    let from = entry["from"]
                        .as_str()
                        .filter(|s| s.starts_with('/'))
                        .ok_or(PresetBankParseError::InvalidField("migrations[].from"))?
                        .to_owned();
                    let to = entry["to"]
                        .as_str()
                        .filter(|s| s.starts_with('/'))
                        .ok_or(PresetBankParseError::InvalidField("migrations[].to"))?
                        .to_owned();
                    if from == to {
                        return Err(PresetBankParseError::InvalidMigration(format!(
                            "self-rename `{from}`"
                        )));
                    }
                    if rename_map.insert(from.clone(), to.clone()).is_some() {
                        return Err(PresetBankParseError::InvalidMigration(format!(
                            "duplicate rename source `{from}`"
                        )));
                    }
                    migrations.push(ControlMigration::Rename { from, to });
                }
                "tombstone" => {
                    if !exact_keys(entry, &["kind", "id"]) {
                        return Err(PresetBankParseError::InvalidField("migrations[] keys"));
                    }
                    let id = entry["id"]
                        .as_str()
                        .filter(|s| s.starts_with('/'))
                        .ok_or(PresetBankParseError::InvalidField("migrations[].id"))?
                        .to_owned();
                    if !seen_tombstones.insert(id.clone()) {
                        return Err(PresetBankParseError::InvalidMigration(format!(
                            "duplicate tombstone `{id}`"
                        )));
                    }
                    migrations.push(ControlMigration::Tombstone { id });
                }
                _ => return Err(PresetBankParseError::InvalidField("migrations[].kind")),
            }
        }
        // Reject cyclic rename chains at parse time.
        for start in rename_map.keys() {
            let mut visited = BTreeSet::new();
            let mut cur = start.as_str();
            while let Some(next) = rename_map.get(cur) {
                if !visited.insert(cur) {
                    return Err(PresetBankParseError::InvalidMigration(format!(
                        "cyclic rename chain involving `{start}`"
                    )));
                }
                cur = next.as_str();
            }
        }

        let raw_presets = doc["presets"]
            .as_array()
            .ok_or(PresetBankParseError::InvalidField("presets"))?;
        let mut presets = Vec::with_capacity(raw_presets.len());
        for entry in raw_presets {
            if !exact_keys(entry, &["id", "name", "values"]) {
                return Err(PresetBankParseError::InvalidField("presets[] keys"));
            }
            let id = entry["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or(PresetBankParseError::InvalidField("presets[].id"))?
                .to_owned();
            let name = entry["name"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .ok_or(PresetBankParseError::InvalidField("presets[].name"))?
                .to_owned();
            let val_obj = entry["values"]
                .as_object()
                .ok_or(PresetBankParseError::InvalidField("presets[].values"))?;
            let mut values = BTreeMap::new();
            for (ctrl_id, raw_val) in val_obj {
                let (value, unit, explicit_unit) = if let Some(num) = raw_val.as_f64() {
                    (num, None, false)
                } else if raw_val.is_object() {
                    if !exact_keys(raw_val, &["value", "unit"]) {
                        return Err(PresetBankParseError::InvalidField("presets[].values keys"));
                    }
                    let v = raw_val["value"]
                        .as_f64()
                        .ok_or(PresetBankParseError::InvalidField("presets[].values.value"))?;
                    let u = match &raw_val["unit"] {
                        Value::Null => None,
                        Value::String(s) if !s.is_empty() => Some(s.clone()),
                        _ => {
                            return Err(PresetBankParseError::InvalidField(
                                "presets[].values.unit",
                            ));
                        }
                    };
                    (v, u, true)
                } else {
                    return Err(PresetBankParseError::InvalidField("presets[].values[]"));
                };
                values.insert(
                    ctrl_id.clone(),
                    BankPresetValue {
                        value,
                        unit,
                        explicit_unit,
                    },
                );
            }
            presets.push(BankPresetEntry { id, name, values });
        }

        Ok(Self {
            bank_id,
            bank_version,
            device_id,
            device_version_range,
            controls,
            migrations,
            presets,
        })
    }

    pub fn to_canonical_json(&self) -> Vec<u8> {
        let controls: Vec<Value> = self
            .controls
            .iter()
            .map(|c| {
                json!({
                    "id": c.id,
                    "min": c.min,
                    "max": c.max,
                    "unit": c.unit,
                    "discrete": c.discrete,
                })
            })
            .collect();
        let migrations: Vec<Value> = self
            .migrations
            .iter()
            .map(|m| match m {
                ControlMigration::Rename { from, to } => json!({
                    "kind": "rename",
                    "from": from,
                    "to": to,
                }),
                ControlMigration::Tombstone { id } => json!({
                    "kind": "tombstone",
                    "id": id,
                }),
            })
            .collect();
        let presets: Vec<Value> = self
            .presets
            .iter()
            .map(|p| {
                let mut map = Map::new();
                for (k, v) in &p.values {
                    map.insert(
                        k.clone(),
                        json!({
                            "value": v.value,
                            "unit": v.unit,
                        }),
                    );
                }
                json!({
                    "id": p.id,
                    "name": p.name,
                    "values": Value::Object(map),
                })
            })
            .collect();
        let doc = json!({
            "format": PRESET_BANK_FORMAT,
            "schemaVersion": PRESET_BANK_SCHEMA_VERSION,
            "bankId": self.bank_id,
            "bankVersion": self.bank_version,
            "deviceId": self.device_id,
            "deviceVersionRange": self.device_version_range.raw,
            "controls": controls,
            "migrations": migrations,
            "presets": presets,
        });
        let mut out = serde_json::to_vec_pretty(&doc).expect("serialize preset bank");
        out.push(b'\n');
        out
    }

    /// Validate bank compatibility (`deviceId` and `deviceVersionRange`) and every
    /// preset entry against a target `ProjectPackage` v1, isolating duplicate,
    /// collision, unknown-endpoint, tombstoned, unit-mismatched, non-discrete, or
    /// out-of-range entries while admitting valid entries (including multi-hop renames).
    pub fn validate_against_package(&self, package: &ProjectPackage) -> BankValidationOutcome {
        let mut bank_diagnostics = Vec::new();
        if self.device_id != package.id {
            bank_diagnostics.push(BankCompatibilityDiagnostic::DeviceIdMismatch {
                expected: self.device_id.clone(),
                actual: package.id.clone(),
            });
        }
        let version_ok = SemVer::parse(&package.version)
            .ok()
            .is_some_and(|v| self.device_version_range.matches(v));
        if !version_ok {
            bank_diagnostics.push(BankCompatibilityDiagnostic::DeviceVersionIncompatible {
                required: self.device_version_range.raw.clone(),
                actual: package.version.clone(),
            });
        }
        if !bank_diagnostics.is_empty() {
            return BankValidationOutcome {
                bank_diagnostics,
                accepted: Vec::new(),
                isolated: Vec::new(),
            };
        }

        let state: Value = serde_json::from_slice(package.state()).unwrap_or(Value::Null);
        let mut pkg_endpoints: BTreeMap<String, (f64, f64, bool)> = BTreeMap::new();
        if let Some(eps) = state["endpoints"].as_array() {
            for ep in eps {
                if let (Some(path), Some(min), Some(max)) =
                    (ep["path"].as_str(), ep["min"].as_f64(), ep["max"].as_f64())
                {
                    let discrete = ep.get("discrete").and_then(Value::as_bool).unwrap_or(false);
                    pkg_endpoints.insert(path.to_owned(), (min, max, discrete));
                }
            }
        }
        let bank_controls: BTreeMap<&str, &BankControlSpec> =
            self.controls.iter().map(|c| (c.id.as_str(), c)).collect();

        let mut renames: BTreeMap<&str, &str> = BTreeMap::new();
        let mut tombstones: BTreeSet<&str> = BTreeSet::new();
        for m in &self.migrations {
            match m {
                ControlMigration::Rename { from, to } => {
                    renames.insert(from.as_str(), to.as_str());
                }
                ControlMigration::Tombstone { id } => {
                    tombstones.insert(id.as_str());
                }
            }
        }

        let mut seen_ids = BTreeSet::new();
        let mut seen_names = BTreeSet::new();
        let mut accepted = Vec::new();
        let mut isolated = Vec::new();

        for (index, entry) in self.presets.iter().enumerate() {
            let mut diags = Vec::new();
            if !seen_ids.insert(entry.id.clone()) {
                diags.push(PresetEntryDiagnostic::DuplicatePresetId {
                    preset_id: entry.id.clone(),
                });
            }
            if !seen_names.insert(entry.name.clone()) {
                diags.push(PresetEntryDiagnostic::DuplicatePresetName {
                    name: entry.name.clone(),
                });
            }

            let mut resolved_values = BTreeMap::new();
            let mut applied_migrations = Vec::new();

            for (raw_ctrl_id, pv) in &entry.values {
                // Follow multi-hop renames and check tombstones at every hop including target.
                let mut cur = raw_ctrl_id.as_str();
                let mut hit_tombstone = None;
                let mut hops = 0usize;
                loop {
                    if tombstones.contains(cur) {
                        hit_tombstone = Some(cur.to_owned());
                        break;
                    }
                    if let Some(&next) = renames.get(cur) {
                        hops += 1;
                        if hops > renames.len() {
                            break;
                        }
                        cur = next;
                    } else {
                        break;
                    }
                }
                if let Some(tomb_id) = hit_tombstone {
                    diags.push(PresetEntryDiagnostic::TombstonedControl {
                        control_id: tomb_id,
                    });
                    continue;
                }
                let canonical_id = cur.to_owned();
                if canonical_id != *raw_ctrl_id {
                    applied_migrations.push((raw_ctrl_id.clone(), canonical_id.clone()));
                }

                let Some(&(pkg_min, pkg_max, pkg_discrete)) = pkg_endpoints.get(&canonical_id)
                else {
                    diags.push(PresetEntryDiagnostic::UnknownEndpoint {
                        control_id: canonical_id,
                    });
                    continue;
                };

                if resolved_values.contains_key(&canonical_id) {
                    diags.push(PresetEntryDiagnostic::MigrationCollision {
                        control_id: canonical_id,
                    });
                    continue;
                }

                if !pv.value.is_finite() {
                    diags.push(PresetEntryDiagnostic::NonFiniteValue {
                        control_id: canonical_id,
                    });
                    continue;
                }

                let (min, max, expected_unit, discrete) =
                    match bank_controls.get(canonical_id.as_str()) {
                        Some(spec) => (
                            pkg_min.max(spec.min),
                            pkg_max.min(spec.max),
                            spec.unit.clone(),
                            spec.discrete || pkg_discrete,
                        ),
                        None => (pkg_min, pkg_max, None, pkg_discrete),
                    };

                // Reject mismatched unit whenever a unit was supplied OR when the explicit
                // `{ value, unit: null }` object form omitted a required unit.
                let unit_mismatch = if pv.unit.is_some() {
                    pv.unit != expected_unit
                } else {
                    pv.explicit_unit && expected_unit.is_some()
                };
                if unit_mismatch {
                    diags.push(PresetEntryDiagnostic::UnitMismatch {
                        control_id: canonical_id.clone(),
                        expected: expected_unit,
                        actual: pv.unit.clone(),
                    });
                    continue;
                }

                if discrete && (pv.value - pv.value.round()).abs() > 1e-6 {
                    diags.push(PresetEntryDiagnostic::NonDiscreteValue {
                        control_id: canonical_id,
                        value: pv.value,
                    });
                    continue;
                }

                if pv.value < min || pv.value > max {
                    diags.push(PresetEntryDiagnostic::OutOfRangeValue {
                        control_id: canonical_id,
                        value: pv.value,
                        min,
                        max,
                    });
                    continue;
                }
                resolved_values.insert(canonical_id, pv.value);
            }

            if diags.is_empty() {
                accepted.push(AcceptedPreset {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    resolved_values,
                    applied_migrations,
                });
            } else {
                isolated.push(IsolatedPresetFailure {
                    index,
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    diagnostics: diags,
                });
            }
        }

        BankValidationOutcome {
            bank_diagnostics,
            accepted,
            isolated,
        }
    }
}
