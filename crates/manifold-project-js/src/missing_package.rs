//! Companion missing-package recovery proposal (`#56`, built on `#52` & `#47`).
//!
//! Strictly additive beside canonical `manifold.package` v1 (leaves the strict
//! v1 reader untouched). Preserves an unavailable device slot's opaque state
//! bytes, host routing edges, automation lanes, bus layout, and `#52`
//! `PackRequirementsManifest` across save/reopen while the package is missing,
//! rejects mismatched or incompatible relinks with zero mutation, and restores
//! the live runnable device once a matching package is provided.

use std::collections::BTreeMap;
use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::project::NativeProject;
use serde_json::{Value, json};

use crate::automation_identity::{
    AutomationIdentityError, AutomationLane, ControlIdentitySnapshot, IdentityMigrationSpec,
    LaneResolution, ReconciliationReport, reconcile_automation_lanes,
};
use crate::deterministic_replay::sha256_hex;
use crate::pack_requirements::{
    PackCompatibilityDiagnostic, PackManifestParseError, PackRequirementsManifest,
    PackResolutionReport, SemVer,
};
use crate::package::{PackageError, ProjectPackage};

/// Default bounded byte limit (`16 MiB`) enforced before decoding a missing-package
/// recovery record.
pub const MAX_MISSING_RECORD_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusLayoutSpec {
    pub input_channels: usize,
    pub output_channels: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RoutingEdge {
    pub source: String,
    pub destination: String,
    pub gain_db: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MissingPackageRecord {
    pub slot_id: String,
    pub package_id: String,
    pub package_version: String,
    pub package_sha256: String,
    pub bus_layout: BusLayoutSpec,
    pub pack_requirements: PackRequirementsManifest,
    pub pack_requirements_raw: Value,
    pub opaque_state_json: String,
    pub opaque_state_sha256: String,
    pub routing: Vec<RoutingEdge>,
    pub automation_lanes: Vec<AutomationLane>,
}

#[derive(Debug)]
pub struct RelinkedDevice {
    pub slot_id: String,
    pub package: ProjectPackage,
    pub restored_package_bytes: Vec<u8>,
    pub pack_report: PackResolutionReport,
    pub routing: Vec<RoutingEdge>,
    pub automation_report: ReconciliationReport,
}

/// Stateful host slot wrapper demonstrating zero-mutation refusal on mismatched
/// relink attempts while preserving opaque state, routing, and lanes intact.
#[derive(Debug)]
pub enum MissingPackageSlot {
    Unavailable(Box<MissingPackageRecord>),
    Recovered(Box<RelinkedDevice>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum MissingPackageError {
    Json(String),
    Invalid(&'static str),
    RecordTooLarge {
        bytes: usize,
        limit: usize,
    },
    UnsupportedSchemaVersion(u64),
    PackManifest(PackManifestParseError),
    OpaqueStateDigestMismatch {
        expected: String,
        actual: String,
    },
    AlreadyRecovered,
    CandidatePackageInvalid(String),
    PackageIdMismatch {
        expected: String,
        actual: String,
    },
    PackIncompatible(Vec<PackCompatibilityDiagnostic>),
    BusLayoutMismatch {
        expected: BusLayoutSpec,
        actual: BusLayoutSpec,
    },
    StateRestoreFailed(String),
    AutomationIncompatible(String),
}

fn exact_keys(value: &Value, keys: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|obj| obj.len() == keys.len() && keys.iter().all(|k| obj.contains_key(*k)))
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn valid_label(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':'))
        })
        .map(str::to_owned)
}

fn valid_endpoint_name(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .map(str::to_owned)
}

impl MissingPackageRecord {
    /// Parse and cryptographically verify a missing-package recovery sidecar
    /// (`manifold.missing-package-record` v1) bounded by [`MAX_MISSING_RECORD_BYTES`].
    pub fn parse(bytes: &[u8]) -> Result<Self, MissingPackageError> {
        Self::parse_with_max_bytes(bytes, MAX_MISSING_RECORD_BYTES)
    }

    /// Parse with an explicit byte ceiling enforced before JSON decoding or hashing.
    pub fn parse_with_max_bytes(
        bytes: &[u8],
        max_bytes: usize,
    ) -> Result<Self, MissingPackageError> {
        if bytes.len() > max_bytes {
            return Err(MissingPackageError::RecordTooLarge {
                bytes: bytes.len(),
                limit: max_bytes,
            });
        }
        let doc: Value =
            serde_json::from_slice(bytes).map_err(|e| MissingPackageError::Json(e.to_string()))?;
        if let Some(v) = doc.get("schemaVersion").and_then(Value::as_u64)
            && v != 1
        {
            return Err(MissingPackageError::UnsupportedSchemaVersion(v));
        }
        if !exact_keys(
            &doc,
            &[
                "format",
                "schemaVersion",
                "slotId",
                "packageId",
                "packageVersion",
                "packageSha256",
                "busLayout",
                "packRequirements",
                "opaqueStateJson",
                "opaqueStateSha256",
                "routing",
                "automationLanes",
            ],
        ) || doc["format"] != "manifold.missing-package-record"
            || doc["schemaVersion"] != 1
        {
            return Err(MissingPackageError::Invalid("record format"));
        }

        let slot_id = valid_label(&doc["slotId"]).ok_or(MissingPackageError::Invalid("slotId"))?;
        let package_id =
            valid_label(&doc["packageId"]).ok_or(MissingPackageError::Invalid("packageId"))?;
        let package_version = valid_label(&doc["packageVersion"])
            .ok_or(MissingPackageError::Invalid("packageVersion"))?;
        let package_sha256 = doc["packageSha256"]
            .as_str()
            .filter(|s| is_sha256_hex(s))
            .map(str::to_ascii_lowercase)
            .ok_or(MissingPackageError::Invalid("packageSha256"))?;

        let bus = &doc["busLayout"];
        if !exact_keys(bus, &["inputChannels", "outputChannels"]) {
            return Err(MissingPackageError::Invalid("busLayout"));
        }
        let input_channels = bus["inputChannels"]
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .filter(|&v| v <= 32)
            .ok_or(MissingPackageError::Invalid("inputChannels"))?;
        let output_channels = bus["outputChannels"]
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .filter(|&v| (1..=32).contains(&v))
            .ok_or(MissingPackageError::Invalid("outputChannels"))?;
        let bus_layout = BusLayoutSpec {
            input_channels,
            output_channels,
        };

        let pack_requirements_raw = doc["packRequirements"].clone();
        let pack_req_bytes = serde_json::to_vec(&pack_requirements_raw)
            .map_err(|e| MissingPackageError::Json(e.to_string()))?;
        let pack_requirements = PackRequirementsManifest::parse(&pack_req_bytes)
            .map_err(MissingPackageError::PackManifest)?;
        if pack_requirements.package_id != package_id
            || pack_requirements.package_version != package_version
            || pack_requirements.package_sha256 != package_sha256
        {
            return Err(MissingPackageError::Invalid(
                "packRequirements binding mismatch",
            ));
        }

        let opaque_state_json = doc["opaqueStateJson"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(MissingPackageError::Invalid("opaqueStateJson"))?
            .to_owned();
        if opaque_state_json.len() > max_bytes {
            return Err(MissingPackageError::RecordTooLarge {
                bytes: opaque_state_json.len(),
                limit: max_bytes,
            });
        }
        let expected_state_sha = doc["opaqueStateSha256"]
            .as_str()
            .filter(|s| is_sha256_hex(s))
            .map(str::to_ascii_lowercase)
            .ok_or(MissingPackageError::Invalid("opaqueStateSha256"))?;
        let actual_state_sha = sha256_hex(opaque_state_json.as_bytes());
        if actual_state_sha != expected_state_sha {
            return Err(MissingPackageError::OpaqueStateDigestMismatch {
                expected: expected_state_sha,
                actual: actual_state_sha,
            });
        }

        let routing_arr = doc["routing"]
            .as_array()
            .ok_or(MissingPackageError::Invalid("routing"))?;
        let mut routing = Vec::with_capacity(routing_arr.len());
        for edge in routing_arr {
            if !exact_keys(edge, &["source", "destination", "gainDb"]) {
                return Err(MissingPackageError::Invalid("routing edge"));
            }
            let source = valid_endpoint_name(&edge["source"])
                .ok_or(MissingPackageError::Invalid("routing.source"))?;
            let destination = valid_endpoint_name(&edge["destination"])
                .ok_or(MissingPackageError::Invalid("routing.destination"))?;
            let gain_db = edge["gainDb"]
                .as_f64()
                .filter(|g| g.is_finite() && (-144.0..=24.0).contains(g))
                .ok_or(MissingPackageError::Invalid("routing.gainDb"))?;
            routing.push(RoutingEdge {
                source,
                destination,
                gain_db,
            });
        }

        let lanes_arr = doc["automationLanes"]
            .as_array()
            .ok_or(MissingPackageError::Invalid("automationLanes"))?;
        let mut automation_lanes = Vec::with_capacity(lanes_arr.len());
        for lane in lanes_arr {
            if !exact_keys(
                lane,
                &[
                    "laneId",
                    "savedSlot",
                    "savedPath",
                    "savedUnit",
                    "savedDiscrete",
                    "points",
                ],
            ) {
                return Err(MissingPackageError::Invalid("automationLane"));
            }
            let lane_id = valid_label(&lane["laneId"])
                .ok_or(MissingPackageError::Invalid("automationLane.laneId"))?;
            let saved_slot = lane["savedSlot"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or(MissingPackageError::Invalid("automationLane.savedSlot"))?;
            let saved_path = lane["savedPath"]
                .as_str()
                .filter(|s| s.starts_with('/') && s.len() > 1 && !s.contains(char::is_whitespace))
                .ok_or(MissingPackageError::Invalid("automationLane.savedPath"))?
                .to_owned();
            let saved_unit = match &lane["savedUnit"] {
                Value::Null => None,
                Value::String(s) => Some(s.clone()),
                _ => return Err(MissingPackageError::Invalid("automationLane.savedUnit")),
            };
            let saved_discrete = lane["savedDiscrete"]
                .as_bool()
                .ok_or(MissingPackageError::Invalid("automationLane.savedDiscrete"))?;
            let pts_arr = lane["points"]
                .as_array()
                .ok_or(MissingPackageError::Invalid("automationLane.points"))?;
            let mut points = Vec::with_capacity(pts_arr.len());
            for pt in pts_arr {
                let pair = pt
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .ok_or(MissingPackageError::Invalid("automationLane.point"))?;
                let frame = pair[0]
                    .as_u64()
                    .ok_or(MissingPackageError::Invalid("automationLane.point.frame"))?;
                let val = pair[1]
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .ok_or(MissingPackageError::Invalid("automationLane.point.value"))?;
                points.push((frame, val));
            }
            automation_lanes.push(AutomationLane {
                lane_id,
                saved_slot,
                saved_path,
                saved_unit,
                saved_discrete,
                points,
            });
        }

        Ok(Self {
            slot_id,
            package_id,
            package_version,
            package_sha256,
            bus_layout,
            pack_requirements,
            pack_requirements_raw,
            opaque_state_json,
            opaque_state_sha256: actual_state_sha,
            routing,
            automation_lanes,
        })
    }

    /// Serialize back to canonical JSON, preserving opaque state, routing,
    /// pack requirements, and automation lanes losslessly while unavailable.
    pub fn to_canonical_json(&self) -> Value {
        let routing: Vec<Value> = self
            .routing
            .iter()
            .map(|e| {
                json!({
                    "source": e.source,
                    "destination": e.destination,
                    "gainDb": e.gain_db,
                })
            })
            .collect();
        let lanes: Vec<Value> = self
            .automation_lanes
            .iter()
            .map(|l| {
                let pts: Vec<Value> = l.points.iter().map(|(f, v)| json!([f, v])).collect();
                json!({
                    "laneId": l.lane_id,
                    "savedSlot": l.saved_slot,
                    "savedPath": l.saved_path,
                    "savedUnit": l.saved_unit,
                    "savedDiscrete": l.saved_discrete,
                    "points": pts,
                })
            })
            .collect();
        json!({
            "format": "manifold.missing-package-record",
            "schemaVersion": 1,
            "slotId": self.slot_id,
            "packageId": self.package_id,
            "packageVersion": self.package_version,
            "packageSha256": self.package_sha256,
            "busLayout": {
                "inputChannels": self.bus_layout.input_channels,
                "outputChannels": self.bus_layout.output_channels,
            },
            "packRequirements": self.pack_requirements_raw,
            "opaqueStateJson": self.opaque_state_json,
            "opaqueStateSha256": self.opaque_state_sha256,
            "routing": routing,
            "automationLanes": lanes,
        })
    }

    /// Validate a candidate replacement package against this missing-package
    /// record and restore opaque state + routing + automation lanes without
    /// mutating `self`.
    pub fn attempt_relink(
        &self,
        candidate_bytes: &[u8],
        available_packs: &BTreeMap<String, SemVer>,
        registry: &Arc<NodeRegistry>,
        engine_version: SemVer,
    ) -> Result<RelinkedDevice, MissingPackageError> {
        let candidate_pkg = ProjectPackage::parse_with_registry(candidate_bytes, registry)
            .map_err(|e: PackageError| {
                MissingPackageError::CandidatePackageInvalid(format!("{e:?}"))
            })?;

        // 1. Package identity check.
        if candidate_pkg.id != self.package_id {
            return Err(MissingPackageError::PackageIdMismatch {
                expected: self.package_id.clone(),
                actual: candidate_pkg.id,
            });
        }

        // 2. Bus-layout compatibility check (input/output channel counts).
        let candidate_project = NativeProject::parse_with_registry(candidate_pkg.state(), registry)
            .map_err(|e| {
                MissingPackageError::CandidatePackageInvalid(format!("project parse: {e:?}"))
            })?;
        let io = candidate_project.io_layout().ok_or_else(|| {
            MissingPackageError::CandidatePackageInvalid("missing IO layout".into())
        })?;
        let actual_bus = BusLayoutSpec {
            input_channels: io.inputs.iter().map(|b| b.channels).sum(),
            output_channels: io.outputs.iter().map(|b| b.channels).sum(),
        };
        if actual_bus != self.bus_layout {
            return Err(MissingPackageError::BusLayoutMismatch {
                expected: self.bus_layout,
                actual: actual_bus,
            });
        }

        // 3. #52 Pack & node compatibility verification (also enforces exact package
        //    version, digest, custom-node declarations, installed packs, and engine).
        let pack_report = self
            .pack_requirements
            .verify_for_package(
                candidate_bytes,
                &candidate_pkg,
                available_packs,
                registry,
                engine_version,
            )
            .map_err(MissingPackageError::PackIncompatible)?;

        // 4. Restore opaque state into the candidate package and verify it parses,
        //    preserves `self.bus_layout`, and prepares cleanly against the relinked runtime.
        let restored_package_bytes = candidate_pkg
            .save_with_state(self.opaque_state_json.as_bytes())
            .map_err(|e| MissingPackageError::StateRestoreFailed(format!("{e:?}")))?;
        let restored_pkg =
            ProjectPackage::parse_with_registry(&restored_package_bytes, registry)
                .map_err(|e| MissingPackageError::StateRestoreFailed(format!("{e:?}")))?;
        let restored_project =
            NativeProject::parse_with_registry(restored_pkg.state(), registry)
                .map_err(|e| MissingPackageError::StateRestoreFailed(format!("{e:?}")))?;
        let restored_io = restored_project.io_layout().ok_or_else(|| {
            MissingPackageError::StateRestoreFailed("restored state missing IO layout".into())
        })?;
        let restored_bus = BusLayoutSpec {
            input_channels: restored_io.inputs.iter().map(|b| b.channels).sum(),
            output_channels: restored_io.outputs.iter().map(|b| b.channels).sum(),
        };
        if restored_bus != self.bus_layout {
            return Err(MissingPackageError::BusLayoutMismatch {
                expected: self.bus_layout,
                actual: restored_bus,
            });
        }
        let _prepared = restored_project
            .prepare_patchable_with_state(48_000.0, 128)
            .map_err(|e| MissingPackageError::StateRestoreFailed(format!("prepare: {e:?}")))?;

        // 5. Reconcile preserved automation lanes against the restored package's
        //    authoritative ControlIdentitySnapshot (`#47`), refusing any incompatible reuse.
        let snapshot = ControlIdentitySnapshot::from_package(&restored_pkg).map_err(
            |e: AutomationIdentityError| {
                MissingPackageError::AutomationIncompatible(format!("{e:?}"))
            },
        )?;
        let automation_report = reconcile_automation_lanes(
            &snapshot,
            &snapshot,
            &IdentityMigrationSpec::default(),
            &self.automation_lanes,
        )
        .map_err(|e| MissingPackageError::AutomationIncompatible(format!("{e:?}")))?;
        if !automation_report.revision_conflicts.is_empty()
            || automation_report.resolutions.iter().any(|r| {
                matches!(
                    r,
                    LaneResolution::RejectedIncompatibleReuse { .. }
                        | LaneResolution::Orphaned { .. }
                )
            })
        {
            return Err(MissingPackageError::AutomationIncompatible(format!(
                "preserved lanes could not bind cleanly: {:?}",
                automation_report
            )));
        }

        Ok(RelinkedDevice {
            slot_id: self.slot_id.clone(),
            package: restored_pkg,
            restored_package_bytes,
            pack_report,
            routing: self.routing.clone(),
            automation_report,
        })
    }
}

impl MissingPackageSlot {
    pub fn from_record(record: MissingPackageRecord) -> Self {
        Self::Unavailable(Box::new(record))
    }

    pub fn record(&self) -> Option<&MissingPackageRecord> {
        match self {
            Self::Unavailable(rec) => Some(rec),
            Self::Recovered(_) => None,
        }
    }

    /// Attempt to transition this slot from `Unavailable` to `Recovered`.
    /// On any error, `self` remains `Unavailable` with bit-for-bit untouched
    /// opaque state, routing edges, and automation lanes.
    pub fn relink(
        &mut self,
        candidate_bytes: &[u8],
        available_packs: &BTreeMap<String, SemVer>,
        registry: &Arc<NodeRegistry>,
        engine_version: SemVer,
    ) -> Result<&RelinkedDevice, MissingPackageError> {
        let Self::Unavailable(record) = self else {
            return Err(MissingPackageError::AlreadyRecovered);
        };
        let recovered =
            record.attempt_relink(candidate_bytes, available_packs, registry, engine_version)?;
        *self = Self::Recovered(Box::new(recovered));
        match self {
            Self::Recovered(dev) => Ok(dev),
            Self::Unavailable(_) => unreachable!(),
        }
    }
}
