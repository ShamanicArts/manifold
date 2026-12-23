//! Proposed companion manifest (`manifold.pack-requirements` v1) declaring
//! required DSP packs, custom node IDs, and semver version ranges for a
//! `manifold.package` v1 device without modifying strict v1 package readers.
//!
//! Supported semver range syntax (comma-separated conjunctions):
//! - Exact: `=X.Y.Z` or bare `X.Y.Z`
//! - Caret (compatible): `^X.Y.Z`
//! - Tilde (patch-compatible): `~X.Y.Z`
//! - Bounds: `>=X.Y.Z`, `>X.Y.Z`, `<=X.Y.Z`, `<X.Y.Z`

use std::collections::{BTreeMap, BTreeSet};

use manifold_core::custom_node::NodeRegistry;
use serde_json::{Value, json};

use crate::deterministic_replay::sha256_hex;
use crate::package::ProjectPackage;

pub const PACK_REQUIREMENTS_FORMAT: &str = "manifold.pack-requirements";
pub const PACK_REQUIREMENTS_SCHEMA_VERSION: u64 = 1;

/// Strict `MAJOR.MINOR.PATCH` semantic version (no leading signs or leading zeros).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

fn parse_semver_component(raw: &str, full: &str) -> Result<u64, String> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("invalid semver `{full}`"));
    }
    if raw.len() > 1 && raw.starts_with('0') {
        return Err(format!("invalid semver `{full}` (leading zero)"));
    }
    raw.parse::<u64>()
        .map_err(|_| format!("invalid semver `{full}`"))
}

impl SemVer {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        let mut parts = trimmed.split('.');
        let major = parts
            .next()
            .ok_or_else(|| format!("invalid semver `{raw}`"))?;
        let minor = parts
            .next()
            .ok_or_else(|| format!("invalid semver `{raw}`"))?;
        let patch = parts
            .next()
            .ok_or_else(|| format!("invalid semver `{raw}`"))?;
        if parts.next().is_some() {
            return Err(format!("invalid semver `{raw}`"));
        }
        Ok(Self {
            major: parse_semver_component(major, raw)?,
            minor: parse_semver_component(minor, raw)?,
            patch: parse_semver_component(patch, raw)?,
        })
    }
}

impl std::fmt::Display for SemVer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ComparatorOp {
    Exact,
    Caret,
    Tilde,
    Gte,
    Gt,
    Lte,
    Lt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Comparator {
    op: ComparatorOp,
    version: SemVer,
}

impl Comparator {
    fn parse(raw: &str) -> Result<Self, String> {
        let s = raw.trim();
        let (op, rest) = if let Some(r) = s.strip_prefix(">=") {
            (ComparatorOp::Gte, r)
        } else if let Some(r) = s.strip_prefix("<=") {
            (ComparatorOp::Lte, r)
        } else if let Some(r) = s.strip_prefix('>') {
            (ComparatorOp::Gt, r)
        } else if let Some(r) = s.strip_prefix('<') {
            (ComparatorOp::Lt, r)
        } else if let Some(r) = s.strip_prefix('^') {
            (ComparatorOp::Caret, r)
        } else if let Some(r) = s.strip_prefix('~') {
            (ComparatorOp::Tilde, r)
        } else if let Some(r) = s.strip_prefix('=') {
            (ComparatorOp::Exact, r)
        } else {
            (ComparatorOp::Exact, s)
        };
        Ok(Self {
            op,
            version: SemVer::parse(rest)?,
        })
    }

    fn matches(self, candidate: SemVer) -> bool {
        let v = self.version;
        match self.op {
            ComparatorOp::Exact => candidate == v,
            ComparatorOp::Gte => candidate >= v,
            ComparatorOp::Gt => candidate > v,
            ComparatorOp::Lte => candidate <= v,
            ComparatorOp::Lt => candidate < v,
            ComparatorOp::Tilde => {
                candidate >= v && candidate.major == v.major && candidate.minor == v.minor
            }
            ComparatorOp::Caret => {
                if candidate < v {
                    return false;
                }
                if v.major > 0 {
                    candidate.major == v.major
                } else if v.minor > 0 {
                    candidate.major == 0 && candidate.minor == v.minor
                } else {
                    candidate == v
                }
            }
        }
    }
}

/// Parsed semver requirement expression (comma-separated conjunction).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionRange {
    pub raw: String,
    comparators: Vec<Comparator>,
}

impl VersionRange {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let mut comparators = Vec::new();
        for token in raw.split(',') {
            let trimmed = token.trim();
            if trimmed.is_empty() {
                return Err(format!("empty comparator in range `{raw}`"));
            }
            comparators.push(Comparator::parse(trimmed)?);
        }
        if comparators.is_empty() {
            return Err(format!("empty version range `{raw}`"));
        }
        Ok(Self {
            raw: raw.trim().to_owned(),
            comparators,
        })
    }

    pub fn matches(&self, candidate: SemVer) -> bool {
        self.comparators.iter().all(|c| c.matches(candidate))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeRequirement {
    pub type_id: String,
    pub version_range: VersionRange,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackRequirement {
    pub pack_id: String,
    pub version_range: VersionRange,
    pub nodes: Vec<NodeRequirement>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackRequirementsManifest {
    pub package_id: String,
    pub package_version: String,
    pub package_sha256: String,
    pub engine_range: VersionRange,
    pub packs: Vec<PackRequirement>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackManifestParseError {
    Json(String),
    UnsupportedFormat(String),
    UnsupportedSchemaVersion(u64),
    InvalidField(&'static str),
    InvalidVersionRange { field: String, reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackCompatibilityDiagnostic {
    PackageBindingMismatch {
        field: &'static str,
        expected: String,
        actual: String,
    },
    UndeclaredCustomNode {
        type_id: String,
    },
    IncompatibleEngine {
        required: String,
        available: String,
    },
    ConflictingPackConstraints {
        pack_id: String,
        ranges: Vec<String>,
    },
    ConflictingNodeConstraints {
        type_id: String,
        ranges: Vec<String>,
    },
    MissingPack {
        pack_id: String,
        required: String,
    },
    IncompatiblePackVersion {
        pack_id: String,
        required: String,
        available: String,
    },
    MissingNode {
        pack_id: String,
        type_id: String,
        required: String,
    },
    IncompatibleNodeVersion {
        pack_id: String,
        type_id: String,
        required: String,
        available: String,
    },
}

impl PackCompatibilityDiagnostic {
    pub fn to_json(&self) -> Value {
        match self {
            Self::PackageBindingMismatch {
                field,
                expected,
                actual,
            } => json!({
                "code": "package_binding_mismatch",
                "field": field,
                "expected": expected,
                "actual": actual,
            }),
            Self::UndeclaredCustomNode { type_id } => json!({
                "code": "undeclared_custom_node",
                "typeId": type_id,
            }),
            Self::IncompatibleEngine {
                required,
                available,
            } => json!({
                "code": "incompatible_engine",
                "required": required,
                "available": available,
            }),
            Self::ConflictingPackConstraints { pack_id, ranges } => json!({
                "code": "conflicting_pack_constraints",
                "packId": pack_id,
                "ranges": ranges,
            }),
            Self::ConflictingNodeConstraints { type_id, ranges } => json!({
                "code": "conflicting_node_constraints",
                "typeId": type_id,
                "ranges": ranges,
            }),
            Self::MissingPack { pack_id, required } => json!({
                "code": "missing_pack",
                "packId": pack_id,
                "required": required,
            }),
            Self::IncompatiblePackVersion {
                pack_id,
                required,
                available,
            } => json!({
                "code": "incompatible_pack_version",
                "packId": pack_id,
                "required": required,
                "available": available,
            }),
            Self::MissingNode {
                pack_id,
                type_id,
                required,
            } => json!({
                "code": "missing_node",
                "packId": pack_id,
                "typeId": type_id,
                "required": required,
            }),
            Self::IncompatibleNodeVersion {
                pack_id,
                type_id,
                required,
                available,
            } => json!({
                "code": "incompatible_node_version",
                "packId": pack_id,
                "typeId": type_id,
                "required": required,
                "available": available,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackResolutionReport {
    pub package_id: String,
    pub resolved_packs: BTreeMap<String, String>,
    pub resolved_nodes: BTreeMap<String, String>,
}

fn exact_keys(value: &Value, keys: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|obj| obj.len() == keys.len() && keys.iter().all(|key| obj.contains_key(*key)))
}

fn valid_sha256(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

impl PackRequirementsManifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, PackManifestParseError> {
        let doc: Value = serde_json::from_slice(bytes)
            .map_err(|e| PackManifestParseError::Json(e.to_string()))?;

        let format = doc
            .get("format")
            .and_then(Value::as_str)
            .ok_or(PackManifestParseError::InvalidField("format"))?;
        if format != PACK_REQUIREMENTS_FORMAT {
            return Err(PackManifestParseError::UnsupportedFormat(format.to_owned()));
        }

        let schema_version = doc
            .get("schemaVersion")
            .and_then(Value::as_u64)
            .ok_or(PackManifestParseError::InvalidField("schemaVersion"))?;
        if schema_version != PACK_REQUIREMENTS_SCHEMA_VERSION {
            return Err(PackManifestParseError::UnsupportedSchemaVersion(
                schema_version,
            ));
        }

        if !exact_keys(
            &doc,
            &[
                "format",
                "schemaVersion",
                "packageId",
                "packageVersion",
                "packageSha256",
                "engineRange",
                "packs",
            ],
        ) {
            return Err(PackManifestParseError::InvalidField("top-level keys"));
        }

        let package_id = doc["packageId"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(PackManifestParseError::InvalidField("packageId"))?
            .to_owned();
        let package_version = doc["packageVersion"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(PackManifestParseError::InvalidField("packageVersion"))?
            .to_owned();
        let package_sha256 = doc["packageSha256"]
            .as_str()
            .filter(|s| valid_sha256(s))
            .ok_or(PackManifestParseError::InvalidField("packageSha256"))?
            .to_ascii_lowercase();
        let engine_raw = doc["engineRange"]
            .as_str()
            .ok_or(PackManifestParseError::InvalidField("engineRange"))?;
        let engine_range = VersionRange::parse(engine_raw).map_err(|reason| {
            PackManifestParseError::InvalidVersionRange {
                field: "engineRange".into(),
                reason,
            }
        })?;

        let raw_packs = doc["packs"]
            .as_array()
            .ok_or(PackManifestParseError::InvalidField("packs"))?;
        let mut packs = Vec::with_capacity(raw_packs.len());
        for entry in raw_packs {
            if !exact_keys(entry, &["packId", "versionRange", "nodes"]) {
                return Err(PackManifestParseError::InvalidField("packs[] keys"));
            }
            let pack_id = entry["packId"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or(PackManifestParseError::InvalidField("packs[].packId"))?
                .to_owned();
            let vr_raw = entry["versionRange"]
                .as_str()
                .ok_or(PackManifestParseError::InvalidField("packs[].versionRange"))?;
            let version_range = VersionRange::parse(vr_raw).map_err(|reason| {
                PackManifestParseError::InvalidVersionRange {
                    field: format!("packs[{pack_id}].versionRange"),
                    reason,
                }
            })?;
            let raw_nodes = entry["nodes"]
                .as_array()
                .ok_or(PackManifestParseError::InvalidField("packs[].nodes"))?;
            let mut nodes = Vec::with_capacity(raw_nodes.len());
            for node in raw_nodes {
                if !exact_keys(node, &["typeId", "versionRange"]) {
                    return Err(PackManifestParseError::InvalidField("nodes[] keys"));
                }
                let type_id = node["typeId"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or(PackManifestParseError::InvalidField("nodes[].typeId"))?
                    .to_owned();
                let nvr_raw = node["versionRange"]
                    .as_str()
                    .ok_or(PackManifestParseError::InvalidField("nodes[].versionRange"))?;
                let node_range = VersionRange::parse(nvr_raw).map_err(|reason| {
                    PackManifestParseError::InvalidVersionRange {
                        field: format!("nodes[{type_id}].versionRange"),
                        reason,
                    }
                })?;
                nodes.push(NodeRequirement {
                    type_id,
                    version_range: node_range,
                });
            }
            packs.push(PackRequirement {
                pack_id,
                version_range,
                nodes,
            });
        }

        Ok(Self {
            package_id,
            package_version,
            package_sha256,
            engine_range,
            packs,
        })
    }

    /// Resolve every pack, node, and engine constraint offline against the host's
    /// installed pack table and `NodeRegistry`, and verify exact binding + full
    /// custom-node coverage against `package_bytes` / `package`.
    pub fn verify_for_package(
        &self,
        package_bytes: &[u8],
        package: &ProjectPackage,
        available_packs: &BTreeMap<String, SemVer>,
        registry: &NodeRegistry,
        engine_version: SemVer,
    ) -> Result<PackResolutionReport, Vec<PackCompatibilityDiagnostic>> {
        let mut binding_diags = Vec::new();
        if self.package_id != package.id {
            binding_diags.push(PackCompatibilityDiagnostic::PackageBindingMismatch {
                field: "packageId",
                expected: self.package_id.clone(),
                actual: package.id.clone(),
            });
        }
        if self.package_version != package.version {
            binding_diags.push(PackCompatibilityDiagnostic::PackageBindingMismatch {
                field: "packageVersion",
                expected: self.package_version.clone(),
                actual: package.version.clone(),
            });
        }
        let actual_sha = sha256_hex(package_bytes);
        if self.package_sha256 != actual_sha {
            binding_diags.push(PackCompatibilityDiagnostic::PackageBindingMismatch {
                field: "packageSha256",
                expected: self.package_sha256.clone(),
                actual: actual_sha,
            });
        }

        let declared_nodes: BTreeSet<&str> = self
            .packs
            .iter()
            .flat_map(|p| p.nodes.iter().map(|n| n.type_id.as_str()))
            .collect();
        if let Ok(state_doc) = serde_json::from_slice::<Value>(package.state())
            && let Some(nodes) = state_doc["signal"]["nodes"].as_array()
        {
            let mut missing_declared = BTreeSet::new();
            for node in nodes {
                let resolved_custom_id = node["type"].as_str().and_then(|ty| {
                    if ty.contains('/') {
                        Some(ty.to_owned())
                    } else if ty == "custom" {
                        node.get("custom")
                            .or_else(|| node.get("spec"))
                            .and_then(|c| c.get("typeId").or_else(|| c.get("type_id")))
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    } else {
                        let official = format!("manifold/{ty}");
                        registry.get(&official).is_some().then_some(official)
                    }
                });
                if let Some(custom_id) = resolved_custom_id
                    && !declared_nodes.contains(custom_id.as_str())
                    && missing_declared.insert(custom_id.clone())
                {
                    binding_diags.push(PackCompatibilityDiagnostic::UndeclaredCustomNode {
                        type_id: custom_id,
                    });
                }
            }
        }

        match self.verify_against(available_packs, registry, engine_version) {
            Ok(report) if binding_diags.is_empty() => Ok(report),
            Ok(_) => Err(binding_diags),
            Err(mut diags) => {
                binding_diags.append(&mut diags);
                Err(binding_diags)
            }
        }
    }

    /// Resolve every pack, node, and engine constraint offline against the host's
    /// installed pack table and `NodeRegistry`.
    pub fn verify_against(
        &self,
        available_packs: &BTreeMap<String, SemVer>,
        registry: &NodeRegistry,
        engine_version: SemVer,
    ) -> Result<PackResolutionReport, Vec<PackCompatibilityDiagnostic>> {
        let mut diagnostics = Vec::new();
        let mut resolved_packs = BTreeMap::new();
        let mut resolved_nodes = BTreeMap::new();

        if !self.engine_range.matches(engine_version) {
            diagnostics.push(PackCompatibilityDiagnostic::IncompatibleEngine {
                required: self.engine_range.raw.clone(),
                available: engine_version.to_string(),
            });
        }

        // Group constraints by pack_id and by node type_id to detect genuine
        // multi-range conflicts without duplicating MissingPack diagnostics.
        let mut pack_ranges: BTreeMap<&str, Vec<&VersionRange>> = BTreeMap::new();
        let mut node_entries: BTreeMap<&str, Vec<(&str, &VersionRange)>> = BTreeMap::new();
        for pack in &self.packs {
            pack_ranges
                .entry(pack.pack_id.as_str())
                .or_default()
                .push(&pack.version_range);
            for node in &pack.nodes {
                node_entries
                    .entry(node.type_id.as_str())
                    .or_default()
                    .push((pack.pack_id.as_str(), &node.version_range));
            }
        }

        for (pack_id, ranges) in &pack_ranges {
            let mut distinct_raw: Vec<String> = Vec::new();
            for r in ranges {
                if !distinct_raw.contains(&r.raw) {
                    distinct_raw.push(r.raw.clone());
                }
            }
            match available_packs.get(*pack_id) {
                None => {
                    if distinct_raw.len() > 1 {
                        diagnostics.push(PackCompatibilityDiagnostic::ConflictingPackConstraints {
                            pack_id: (*pack_id).to_owned(),
                            ranges: distinct_raw.clone(),
                        });
                    }
                    diagnostics.push(PackCompatibilityDiagnostic::MissingPack {
                        pack_id: (*pack_id).to_owned(),
                        required: distinct_raw.join(" & "),
                    });
                }
                Some(&installed) => {
                    let all_match = ranges.iter().all(|r| r.matches(installed));
                    if distinct_raw.len() > 1 && !all_match {
                        diagnostics.push(PackCompatibilityDiagnostic::ConflictingPackConstraints {
                            pack_id: (*pack_id).to_owned(),
                            ranges: distinct_raw.clone(),
                        });
                    }
                    if all_match {
                        resolved_packs.insert((*pack_id).to_owned(), installed.to_string());
                    } else {
                        for r in &distinct_raw {
                            let parsed = ranges.iter().find(|vr| &vr.raw == r).unwrap();
                            if !parsed.matches(installed) {
                                diagnostics.push(
                                    PackCompatibilityDiagnostic::IncompatiblePackVersion {
                                        pack_id: (*pack_id).to_owned(),
                                        required: r.clone(),
                                        available: installed.to_string(),
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }

        for (type_id, entries) in &node_entries {
            let mut distinct_raw: Vec<String> = Vec::new();
            for (_, r) in entries {
                if !distinct_raw.contains(&r.raw) {
                    distinct_raw.push(r.raw.clone());
                }
            }
            let first_pack = entries[0].0;
            match registry.get(type_id) {
                None => {
                    if distinct_raw.len() > 1 {
                        diagnostics.push(PackCompatibilityDiagnostic::ConflictingNodeConstraints {
                            type_id: (*type_id).to_owned(),
                            ranges: distinct_raw.clone(),
                        });
                    }
                    diagnostics.push(PackCompatibilityDiagnostic::MissingNode {
                        pack_id: first_pack.to_owned(),
                        type_id: (*type_id).to_owned(),
                        required: distinct_raw.join(" & "),
                    });
                }
                Some(factory) => {
                    let available_raw = &factory.spec().version;
                    let parsed_ver = SemVer::parse(available_raw).ok();
                    let all_match =
                        parsed_ver.is_some_and(|v| entries.iter().all(|(_, r)| r.matches(v)));
                    if distinct_raw.len() > 1 && !all_match {
                        diagnostics.push(PackCompatibilityDiagnostic::ConflictingNodeConstraints {
                            type_id: (*type_id).to_owned(),
                            ranges: distinct_raw.clone(),
                        });
                    }
                    if all_match {
                        resolved_nodes
                            .insert((*type_id).to_owned(), parsed_ver.unwrap().to_string());
                    } else {
                        for r in &distinct_raw {
                            let vr = entries.iter().find(|(_, vr)| &vr.raw == r).unwrap().1;
                            if !parsed_ver.is_some_and(|v| vr.matches(v)) {
                                diagnostics.push(
                                    PackCompatibilityDiagnostic::IncompatibleNodeVersion {
                                        pack_id: first_pack.to_owned(),
                                        type_id: (*type_id).to_owned(),
                                        required: r.clone(),
                                        available: available_raw.clone(),
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }

        if diagnostics.is_empty() {
            Ok(PackResolutionReport {
                package_id: self.package_id.clone(),
                resolved_packs,
                resolved_nodes,
            })
        } else {
            Err(diagnostics)
        }
    }
}
