//! Companion automation identity & revision reconciliation proposal (`#47`).
//!
//! Strictly additive beside canonical `manifold.package` v1 (leaves the strict
//! v1 package reader untouched). Builds authoritative control identity snapshots
//! directly from `NativeProject`'s `host_slots`, `host_parameter_displays`,
//! `host_bindings`, `endpoints`, and `hostAssignments` so DAW hosts can:
//! - keep automation lanes bound across control reordering and display-label renames,
//! - migrate automation lanes across explicit semantic renames when unit & domain match,
//! - preserve orphan lanes losslessly when controls are deleted, and
//! - reject incompatible semantic-ID / host-slot reuse (unit change, discreteness
//!   change, tombstoned ID re-addition, or slot hijacking) across reopen without
//!   corrupting saved automation data.

use std::collections::{BTreeMap, BTreeSet};

use manifold_native::parameters::{HostSurface, host_parameter_displays, host_slots};
use manifold_native::project::NativeProject;
use serde_json::Value;

use crate::package::ProjectPackage;

const MAX_RENAME_HOPS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutomationIdentityError {
    Project(String),
    InvalidState(&'static str),
    CrossDeviceMismatch { before: String, after: String },
    InvalidMigration(&'static str),
    InvalidLanePath(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ControlIdentity {
    pub path: String,
    pub slot: u32,
    pub graph_parameter: u64,
    pub node_id: u64,
    pub local_id: u32,
    pub label: String,
    pub unit: Option<String>,
    pub min: f32,
    pub max: f32,
    pub discrete: bool,
    pub default: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ControlIdentitySnapshot {
    pub package_id: String,
    pub package_version: String,
    pub controls: BTreeMap<String, ControlIdentity>,
    pub slot_to_path: BTreeMap<u32, String>,
    pub reserved_slots: BTreeMap<u32, Option<String>>,
}

fn normalize_unit(unit: &str) -> Option<String> {
    let trimmed = unit.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

fn valid_control_path(path: &str) -> bool {
    path.len() >= 2 && path.starts_with('/') && !path.contains(char::is_whitespace)
}

impl ControlIdentitySnapshot {
    /// Extract an authoritative automation-identity snapshot directly from a
    /// validated `manifold.package` v1 document and its `NativeProject`.
    pub fn from_package(package: &ProjectPackage) -> Result<Self, AutomationIdentityError> {
        let project = NativeProject::parse_with_registry(package.state(), package.registry())
            .map_err(|err| AutomationIdentityError::Project(format!("{err:?}")))?;
        let state_doc: Value = serde_json::from_slice(package.state())
            .map_err(|_| AutomationIdentityError::InvalidState("invalid state JSON"))?;

        let slots = host_slots(&project, HostSurface::Exported);
        let displays = host_parameter_displays(&project, &slots);

        let mut endpoint_by_gp: BTreeMap<u64, (&str, Option<String>)> = BTreeMap::new();
        if let Some(endpoints) = state_doc["endpoints"].as_array() {
            for ep in endpoints {
                let path = ep["path"]
                    .as_str()
                    .filter(|p| valid_control_path(p))
                    .ok_or(AutomationIdentityError::InvalidState(
                        "invalid endpoint path",
                    ))?;
                let node_id = ep["nodeId"]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or(AutomationIdentityError::InvalidState(
                        "invalid endpoint nodeId",
                    ))?;
                let local_id = ep["id"]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or(AutomationIdentityError::InvalidState("invalid endpoint id"))?;
                let unit = ep
                    .get("unit")
                    .and_then(Value::as_str)
                    .and_then(normalize_unit);
                let gp = manifold_native::parameters::graph_parameter_id(node_id, local_id);
                if endpoint_by_gp.insert(gp, (path, unit)).is_some() {
                    return Err(AutomationIdentityError::InvalidState(
                        "duplicate endpoint graph parameter",
                    ));
                }
            }
        }

        let mut reserved_slots: BTreeMap<u32, Option<String>> = BTreeMap::new();
        if let Some(assignments) = state_doc["hostAssignments"].as_array() {
            for entry in assignments {
                let slot = entry["slot"]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .ok_or(AutomationIdentityError::InvalidState(
                        "invalid hostAssignment slot",
                    ))?;
                let path = match entry.get("path") {
                    Some(Value::String(s)) if valid_control_path(s) => Some(s.clone()),
                    Some(Value::Null) | None => None,
                    _ => {
                        return Err(AutomationIdentityError::InvalidState(
                            "invalid hostAssignment path",
                        ));
                    }
                };
                if reserved_slots.insert(slot, path).is_some() {
                    return Err(AutomationIdentityError::InvalidState(
                        "duplicate hostAssignment slot",
                    ));
                }
            }
        }

        let mut view_meta_by_path: BTreeMap<String, (Option<String>, Option<String>)> =
            BTreeMap::new();
        if let Some(view) = package
            .presentation
            .as_ref()
            .and_then(|p| p.get("view"))
            .and_then(Value::as_array)
        {
            for entry in view {
                if entry.get("type").and_then(Value::as_str) != Some("parameter") {
                    continue;
                }
                let Some(path) = entry.get("path").and_then(Value::as_str) else {
                    continue;
                };
                if !valid_control_path(path) {
                    continue;
                }
                let label = entry
                    .get("label")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let unit = entry
                    .get("unit")
                    .and_then(Value::as_str)
                    .and_then(normalize_unit);
                view_meta_by_path.insert(path.to_owned(), (label, unit));
            }
        }

        let mut controls: BTreeMap<String, ControlIdentity> = BTreeMap::new();
        let mut slot_to_path: BTreeMap<u32, String> = BTreeMap::new();

        for (&slot_usize, param_opt) in &slots {
            let Some(param) = param_opt else {
                continue;
            };
            let slot = u32::try_from(slot_usize)
                .map_err(|_| AutomationIdentityError::InvalidState("slot overflow"))?;
            let display = displays
                .get(&slot_usize)
                .ok_or(AutomationIdentityError::InvalidState("missing display"))?;
            let (path_str, ep_unit) = endpoint_by_gp
                .get(&param.id)
                .map(|(p, u)| ((*p).to_owned(), u.clone()))
                .or_else(|| {
                    reserved_slots
                        .get(&slot)
                        .and_then(|opt| opt.as_ref().map(|p| (p.clone(), None)))
                })
                .ok_or(AutomationIdentityError::InvalidState(
                    "bound host slot lacks semantic path",
                ))?;
            let (view_label, view_unit) = view_meta_by_path
                .get(&path_str)
                .cloned()
                .unwrap_or((None, None));
            let label = view_label.unwrap_or_else(|| display.name.clone());
            let unit = view_unit
                .or(ep_unit)
                .or_else(|| normalize_unit(&display.unit));
            if slot_to_path.insert(slot, path_str.clone()).is_some() {
                return Err(AutomationIdentityError::InvalidState(
                    "duplicate bound slot",
                ));
            }
            let identity = ControlIdentity {
                path: path_str.clone(),
                slot,
                graph_parameter: param.id,
                node_id: param.node,
                local_id: param.local_id,
                label,
                unit,
                min: param.min,
                max: param.max,
                discrete: param.discrete,
                default: display.default_value,
            };
            if controls.insert(path_str, identity).is_some() {
                return Err(AutomationIdentityError::InvalidState(
                    "duplicate semantic path",
                ));
            }
        }

        Ok(Self {
            package_id: package.id.clone(),
            package_version: package.version.clone(),
            controls,
            slot_to_path,
            reserved_slots,
        })
    }
}

/// Companion migration policy declaring explicit semantic renames and
/// permanently tombstoned control paths across device revisions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IdentityMigrationSpec {
    pub renames: BTreeMap<String, String>,
    pub tombstones: BTreeSet<String>,
}

impl IdentityMigrationSpec {
    pub fn validate(&self) -> Result<(), AutomationIdentityError> {
        for path in &self.tombstones {
            if !valid_control_path(path) {
                return Err(AutomationIdentityError::InvalidMigration(
                    "invalid tombstone path",
                ));
            }
        }
        for (from, to) in &self.renames {
            if !valid_control_path(from) || !valid_control_path(to) {
                return Err(AutomationIdentityError::InvalidMigration(
                    "invalid rename path",
                ));
            }
            if from == to {
                return Err(AutomationIdentityError::InvalidMigration(
                    "self-referential rename",
                ));
            }
            if self.tombstones.contains(from) {
                return Err(AutomationIdentityError::InvalidMigration(
                    "path cannot be both renamed and tombstoned",
                ));
            }
            // Detect cycles and excessive hop depth.
            let mut visited = BTreeSet::new();
            visited.insert(from.as_str());
            let mut cursor = to.as_str();
            for _ in 0..MAX_RENAME_HOPS {
                if !visited.insert(cursor) {
                    return Err(AutomationIdentityError::InvalidMigration(
                        "cyclic rename chain",
                    ));
                }
                match self.renames.get(cursor) {
                    Some(next) => cursor = next.as_str(),
                    None => break,
                }
            }
            if self.renames.contains_key(cursor) {
                return Err(AutomationIdentityError::InvalidMigration(
                    "rename chain exceeds max depth or loops",
                ));
            }
        }
        Ok(())
    }

    fn resolve_path<'a>(&'a self, start: &'a str) -> (&'a str, bool) {
        let mut current = start;
        let mut hit_tombstone = self.tombstones.contains(current);
        for _ in 0..MAX_RENAME_HOPS {
            if hit_tombstone {
                break;
            }
            match self.renames.get(current) {
                Some(next) => {
                    current = next.as_str();
                    if self.tombstones.contains(current) {
                        hit_tombstone = true;
                        break;
                    }
                }
                None => break,
            }
        }
        (current, hit_tombstone)
    }
}

/// One saved DAW automation lane recorded against an earlier revision.
#[derive(Debug, Clone, PartialEq)]
pub struct AutomationLane {
    pub lane_id: String,
    pub saved_slot: u32,
    pub saved_path: String,
    pub saved_unit: Option<String>,
    pub saved_discrete: bool,
    pub points: Vec<(u64, f64)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OrphanReason {
    SlotReservedUnbound,
    ControlRemoved,
    ControlTombstoned,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IncompatibleReuseReason {
    UnitChanged {
        saved: Option<String>,
        actual: Option<String>,
    },
    DiscretenessChanged {
        saved: bool,
        actual: bool,
    },
    TombstonedIdReused {
        path: String,
    },
    SlotHijacked {
        slot: u32,
        saved_path: String,
        actual_path: String,
    },
    TargetCollision {
        target_path: String,
        target_slot: u32,
        first_lane_id: String,
    },
    RenamedSourceStillPresent {
        from: String,
        to: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RevisionConflict {
    TombstonedIdPresentInRevision {
        path: String,
        slot: u32,
    },
    RenamedSourceStillPresent {
        from: String,
        to: String,
        slot: u32,
    },
    SlotHijacked {
        slot: u32,
        previous_path: String,
        actual_path: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum LaneResolution {
    Bound {
        lane_id: String,
        target_slot: u32,
        target_path: String,
        graph_parameter: u64,
        points: Vec<(u64, f64)>,
    },
    Migrated {
        lane_id: String,
        from_path: String,
        to_path: String,
        from_slot: u32,
        to_slot: u32,
        graph_parameter: u64,
        points: Vec<(u64, f64)>,
    },
    Orphaned {
        lane: AutomationLane,
        reason: OrphanReason,
    },
    RejectedIncompatibleReuse {
        lane: AutomationLane,
        reason: IncompatibleReuseReason,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReconciliationReport {
    pub resolutions: Vec<LaneResolution>,
    pub revision_conflicts: Vec<RevisionConflict>,
}

/// Reconcile saved DAW automation lanes from `before` onto `after` using explicit
/// semantic `migrations`.
///
/// Guarantees:
/// - Compatible reorders and display-label renames remain `Bound` with identical points.
/// - Explicit semantic renames resolve to `Migrated` only when unit & discreteness match.
/// - Deleted controls produce `Orphaned` lanes with lossless point preservation.
/// - Incompatible unit changes, discreteness flips, tombstoned ID re-additions, and
///   unmigrated slot hijacks are rejected with explicit diagnostics while preserving
///   the original lane data intact.
pub fn reconcile_automation_lanes(
    before: &ControlIdentitySnapshot,
    after: &ControlIdentitySnapshot,
    migrations: &IdentityMigrationSpec,
    lanes: &[AutomationLane],
) -> Result<ReconciliationReport, AutomationIdentityError> {
    if before.package_id != after.package_id {
        return Err(AutomationIdentityError::CrossDeviceMismatch {
            before: before.package_id.clone(),
            after: after.package_id.clone(),
        });
    }
    migrations.validate()?;

    let mut revision_conflicts = Vec::new();
    for tombstoned in &migrations.tombstones {
        if let Some(ctrl) = after.controls.get(tombstoned) {
            revision_conflicts.push(RevisionConflict::TombstonedIdPresentInRevision {
                path: tombstoned.clone(),
                slot: ctrl.slot,
            });
        }
    }
    for (from, to) in &migrations.renames {
        if let Some(ctrl) = after.controls.get(from) {
            revision_conflicts.push(RevisionConflict::RenamedSourceStillPresent {
                from: from.clone(),
                to: to.clone(),
                slot: ctrl.slot,
            });
        }
    }
    // Check every slot bound or reserved in `before` for unmigrated slot hijacking in `after`.
    let mut prior_slots: BTreeMap<u32, &str> = BTreeMap::new();
    for (&slot, path) in &before.slot_to_path {
        prior_slots.insert(slot, path.as_str());
    }
    for (&slot, path_opt) in &before.reserved_slots {
        if let Some(path) = path_opt {
            prior_slots.entry(slot).or_insert(path.as_str());
        }
    }
    for (slot, prev_path) in prior_slots {
        if let Some(actual_path) = after.slot_to_path.get(&slot) {
            let (migrated_prev, _) = migrations.resolve_path(prev_path);
            if actual_path.as_str() != prev_path && actual_path.as_str() != migrated_prev {
                revision_conflicts.push(RevisionConflict::SlotHijacked {
                    slot,
                    previous_path: prev_path.to_owned(),
                    actual_path: actual_path.clone(),
                });
            }
        }
    }

    let mut resolutions = Vec::with_capacity(lanes.len());
    let mut claimed_targets: BTreeMap<String, String> = BTreeMap::new();

    for lane in lanes {
        if !valid_control_path(&lane.saved_path) {
            return Err(AutomationIdentityError::InvalidLanePath(
                lane.saved_path.clone(),
            ));
        }
        let (resolved_path, hit_tombstone) = migrations.resolve_path(&lane.saved_path);

        // 1. Tombstoned path check (including rename chains terminating in a tombstone).
        if hit_tombstone {
            if after.controls.contains_key(resolved_path) {
                resolutions.push(LaneResolution::RejectedIncompatibleReuse {
                    lane: lane.clone(),
                    reason: IncompatibleReuseReason::TombstonedIdReused {
                        path: resolved_path.to_owned(),
                    },
                });
            } else {
                resolutions.push(LaneResolution::Orphaned {
                    lane: lane.clone(),
                    reason: OrphanReason::ControlTombstoned,
                });
            }
            continue;
        }

        // 1b. If a rename migration declared `saved_path` renamed away, but `after` still
        //     exports `saved_path`, fail closed rather than silently migrating or emitting
        //     a bogus self-SlotHijacked diagnostic.
        if resolved_path != lane.saved_path && after.controls.contains_key(&lane.saved_path) {
            resolutions.push(LaneResolution::RejectedIncompatibleReuse {
                lane: lane.clone(),
                reason: IncompatibleReuseReason::RenamedSourceStillPresent {
                    from: lane.saved_path.clone(),
                    to: resolved_path.to_owned(),
                },
            });
            continue;
        }

        // 2. Active target lookup by resolved semantic path.
        if let Some(target) = after.controls.get(resolved_path) {
            // If another unrelated control hijacked the lane's original slot, refuse.
            if let Some(occupant) = after.slot_to_path.get(&lane.saved_slot)
                && occupant.as_str() != lane.saved_path.as_str()
                && occupant.as_str() != resolved_path
            {
                resolutions.push(LaneResolution::RejectedIncompatibleReuse {
                    lane: lane.clone(),
                    reason: IncompatibleReuseReason::SlotHijacked {
                        slot: lane.saved_slot,
                        saved_path: lane.saved_path.clone(),
                        actual_path: occupant.clone(),
                    },
                });
                continue;
            }
            if lane.saved_discrete != target.discrete {
                resolutions.push(LaneResolution::RejectedIncompatibleReuse {
                    lane: lane.clone(),
                    reason: IncompatibleReuseReason::DiscretenessChanged {
                        saved: lane.saved_discrete,
                        actual: target.discrete,
                    },
                });
                continue;
            }
            let normalized_saved_unit = lane.saved_unit.as_deref().and_then(normalize_unit);
            if normalized_saved_unit != target.unit {
                resolutions.push(LaneResolution::RejectedIncompatibleReuse {
                    lane: lane.clone(),
                    reason: IncompatibleReuseReason::UnitChanged {
                        saved: normalized_saved_unit,
                        actual: target.unit.clone(),
                    },
                });
                continue;
            }
            // Reject multi-lane convergence onto the same target path/slot.
            if let Some(first_lane_id) = claimed_targets.get(&target.path) {
                resolutions.push(LaneResolution::RejectedIncompatibleReuse {
                    lane: lane.clone(),
                    reason: IncompatibleReuseReason::TargetCollision {
                        target_path: target.path.clone(),
                        target_slot: target.slot,
                        first_lane_id: first_lane_id.clone(),
                    },
                });
                continue;
            }
            claimed_targets.insert(target.path.clone(), lane.lane_id.clone());
            if resolved_path == lane.saved_path {
                resolutions.push(LaneResolution::Bound {
                    lane_id: lane.lane_id.clone(),
                    target_slot: target.slot,
                    target_path: target.path.clone(),
                    graph_parameter: target.graph_parameter,
                    points: lane.points.clone(),
                });
            } else {
                resolutions.push(LaneResolution::Migrated {
                    lane_id: lane.lane_id.clone(),
                    from_path: lane.saved_path.clone(),
                    to_path: target.path.clone(),
                    from_slot: lane.saved_slot,
                    to_slot: target.slot,
                    graph_parameter: target.graph_parameter,
                    points: lane.points.clone(),
                });
            }
            continue;
        }

        // 3. Control not present in `after`: detect slot hijack vs clean orphan preservation.
        if let Some(occupant) = after.slot_to_path.get(&lane.saved_slot)
            && occupant.as_str() != lane.saved_path.as_str()
        {
            resolutions.push(LaneResolution::RejectedIncompatibleReuse {
                lane: lane.clone(),
                reason: IncompatibleReuseReason::SlotHijacked {
                    slot: lane.saved_slot,
                    saved_path: lane.saved_path.clone(),
                    actual_path: occupant.clone(),
                },
            });
            continue;
        }

        let reason = if after.reserved_slots.contains_key(&lane.saved_slot) {
            OrphanReason::SlotReservedUnbound
        } else {
            OrphanReason::ControlRemoved
        };
        resolutions.push(LaneResolution::Orphaned {
            lane: lane.clone(),
            reason,
        });
    }

    Ok(ReconciliationReport {
        resolutions,
        revision_conflicts,
    })
}
