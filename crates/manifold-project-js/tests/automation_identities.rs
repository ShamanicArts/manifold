//! Stable automation identities across device revisions (`#47`).
//!
//! Exercises Manifold's real `lowerDevice(..., { previous })` before/after fixtures
//! (`automation-identity-v1`, `v2`, `v3-incompatible`) paired with Manifold's real
//! `NativeProcessor::process_io_planar_host_automated` (`HOST_SLOT_BASE + slot`)
//! and the companion `automation_identity` reconciler across:
//! - Reordered controls and renamed display labels (identical host slots & bit-exact
//!   `TimedAutomation` PCM SHA-256 parity vs unautomated reference)
//! - Semantic key rename migration (`/decaySec` -> `/reverbDecaySec`) with bit-exact
//!   automation playback parity through `HOST_SLOT_BASE + target_slot`
//! - Deleted control (`/resonance`) orphan lane preservation, `UnknownParameter`
//!   refusal on orphaned slot `HOST_SLOT_BASE + 3`, and fresh slot allocation for `/driveDb`
//! - Incompatible reuse rejection across reopen: unit change, continuous->discrete flip,
//!   tombstoned ID re-addition, unmigrated slot hijack, multi-lane target collisions,
//!   renamed-source-still-present conflicts, unit whitespace normalization, invalid lane
//!   paths, cyclic migrations, and cross-device mismatches.

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::NativeError;
use manifold_native::packs::register_official_packs;
use manifold_native::parameters::{
    AutomationError, HOST_SLOT_BASE, HostSurface, TimedAutomation, host_slots,
};
use manifold_native::project::NativeProject;
use manifold_project_js::automation_identity::{
    AutomationIdentityError, AutomationLane, ControlIdentitySnapshot, IdentityMigrationSpec,
    IncompatibleReuseReason, LaneResolution, OrphanReason, RevisionConflict,
    reconcile_automation_lanes,
};
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::package::ProjectPackage;

const V1_BYTES: &[u8] = include_bytes!("fixtures/automation-identity-v1.manifold.json");
const V2_BYTES: &[u8] = include_bytes!("fixtures/automation-identity-v2.manifold.json");
const V3_BYTES: &[u8] =
    include_bytes!("fixtures/automation-identity-v3-incompatible.manifold.json");

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn pcm_sha256(samples: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(samples.len() * 4);
    for &sample in samples {
        assert!(sample.is_finite());
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    sha256_hex(&bytes)
}

fn rms(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum_sq / samples.len() as f64).sqrt()
}

/// Render a deterministic stereo chirp through `NativeProcessor::process_io_planar_host_automated`
/// driving real host-slot `TimedAutomation` (`HOST_SLOT_BASE + target_slot`).
fn render_with_host_slot_automation(
    pkg: &ProjectPackage,
    slot_lanes: &[(u32, &[(u64, f64)])],
    blocks: usize,
) -> Vec<f32> {
    let project =
        NativeProject::parse_with_registry(pkg.state(), pkg.registry()).expect("parse project");
    let slots = host_slots(&project, HostSurface::Exported);
    let mut prepared = project
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare project");
    let mut out = Vec::with_capacity(blocks * BLOCK_FRAMES * 2);
    let mut in_planar = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut out_planar = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut block_auto: Vec<TimedAutomation> = Vec::new();

    for b in 0..blocks {
        let base_frame = (b * BLOCK_FRAMES) as u64;
        for i in 0..BLOCK_FRAMES {
            let f = base_frame as usize + i;
            let t = f as f32 / SAMPLE_RATE;
            let env = if f < 2048 {
                (1.0 - f as f32 / 2048.0).powi(2)
            } else {
                0.0
            };
            in_planar[i] = 0.4 * env * (std::f32::consts::TAU * 330.0 * t).sin();
            in_planar[BLOCK_FRAMES + i] = 0.4 * env * (std::f32::consts::TAU * 440.0 * t).sin();
        }
        block_auto.clear();
        for &(slot, pts) in slot_lanes {
            let param = slots
                .get(&(slot as usize))
                .and_then(|p| *p)
                .unwrap_or_else(|| panic!("host slot {slot} must be bound"));
            for &(frame, physical) in pts {
                if frame >= base_frame && frame < base_frame + BLOCK_FRAMES as u64 {
                    let normalized = param
                        .to_normalized(physical as f32)
                        .unwrap_or_else(|| panic!("value {physical} out of range for slot {slot}"));
                    block_auto.push(TimedAutomation {
                        offset: (frame - base_frame) as usize,
                        id: u64::from(HOST_SLOT_BASE) + u64::from(slot),
                        normalized,
                    });
                }
            }
        }
        block_auto.sort_by_key(|a| a.offset);
        out_planar.fill(0.0);
        prepared
            .processor
            .process_io_planar_host_automated(
                &in_planar,
                &mut out_planar,
                BLOCK_FRAMES,
                BLOCK_FRAMES,
                &[],
                &block_auto,
            )
            .expect("process_io_planar_host_automated");
        for i in 0..BLOCK_FRAMES {
            out.push(out_planar[i]);
            out.push(out_planar[BLOCK_FRAMES + i]);
        }
    }
    out
}

#[test]
fn reorder_label_rename_semantic_migration_and_orphan_preservation_v1_to_v2() {
    let registry = full_registry();
    let v1_pkg = ProjectPackage::parse_with_registry(V1_BYTES, &registry).expect("parse v1");
    let v2_pkg = ProjectPackage::parse_with_registry(V2_BYTES, &registry).expect("parse v2");

    let v1 = ControlIdentitySnapshot::from_package(&v1_pkg).expect("snapshot v1");
    let v2 = ControlIdentitySnapshot::from_package(&v2_pkg).expect("snapshot v2");

    // 1. Verify upstream `lowerDevice(..., { previous })` preserved exact host slots
    //    despite reordering and display-label renames, kept deleted/renamed slots reserved,
    //    and allocated brand-new slots for `/driveDb` and `/reverbDecaySec`.
    assert_eq!(v1.controls["/cutoffHz"].slot, 0);
    assert_eq!(v2.controls["/cutoffHz"].slot, 0);
    assert_eq!(v1.controls["/cutoffHz"].label, "Cutoff");
    assert_eq!(v2.controls["/cutoffHz"].label, "Filter Frequency");

    assert_eq!(v1.controls["/outputLevel"].slot, 2);
    assert_eq!(v2.controls["/outputLevel"].slot, 2);
    assert_eq!(v2.controls["/outputLevel"].label, "Master Gain");

    assert_eq!(v1.controls["/wetMix"].slot, 4);
    assert_eq!(v2.controls["/wetMix"].slot, 4);
    assert_eq!(v2.controls["/wetMix"].label, "Chamber Mix");

    // Deleted `/resonance` (slot 3) and old `/decaySec` (slot 1) stay reserved in hostAssignments
    // and unbound in hostBindings; newly added `/driveDb` and `/reverbDecaySec` take fresh slots 5 & 6.
    assert!(!v2.controls.contains_key("/resonance"));
    assert!(!v2.slot_to_path.contains_key(&3));
    assert_eq!(
        v2.reserved_slots.get(&3),
        Some(&Some("/resonance".to_owned()))
    );
    assert!(!v2.slot_to_path.contains_key(&1));
    assert_eq!(
        v2.reserved_slots.get(&1),
        Some(&Some("/decaySec".to_owned()))
    );
    assert_eq!(v2.controls["/driveDb"].slot, 5);
    assert_eq!(v2.controls["/reverbDecaySec"].slot, 6);

    // Cross-check authoritative `host_slots` and verify orphaned slot `HOST_SLOT_BASE + 3`
    // is rejected cleanly by `process_io_planar_host_automated` (`UnknownParameter`).
    let v2_project = NativeProject::parse_with_registry(v2_pkg.state(), &registry).unwrap();
    let exported_slots = host_slots(&v2_project, HostSurface::Exported);
    assert!(exported_slots.contains_key(&0));
    assert!(!exported_slots.contains_key(&1));
    assert!(!exported_slots.contains_key(&3));
    assert!(exported_slots.contains_key(&5));
    assert!(exported_slots.contains_key(&6));

    let mut v2_prepared = v2_project
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare v2");
    let zeros_in = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut zeros_out = vec![0.0f32; BLOCK_FRAMES * 2];
    let orphan_err = v2_prepared
        .processor
        .process_io_planar_host_automated(
            &zeros_in,
            &mut zeros_out,
            BLOCK_FRAMES,
            BLOCK_FRAMES,
            &[],
            &[TimedAutomation {
                offset: 0,
                id: u64::from(HOST_SLOT_BASE) + 3,
                normalized: 0.5,
            }],
        )
        .expect_err("sending automation to orphaned slot 3 must fail with UnknownParameter");
    assert!(
        matches!(
            orphan_err,
            NativeError::Automation(AutomationError::UnknownParameter)
        ),
        "expected AutomationError::UnknownParameter, got {orphan_err:?}"
    );

    // 2. Reconcile saved DAW automation lanes recorded against v1 onto v2 with
    //    explicit semantic rename `/decaySec -> /reverbDecaySec`.
    //    Also exercise whitespace-trimmed `saved_unit` normalization (`" Hz "`, `"  "`).
    let cutoff_pts = vec![(0, 600.0), (256, 9800.0), (768, 1400.0)];
    let decay_pts = vec![(0, 0.4), (512, 3.2)];
    let wet_pts = vec![(0, 0.15), (384, 0.85)];
    let resonance_pts = vec![(0, 0.15), (640, 0.55)];

    let saved_lanes = vec![
        AutomationLane {
            lane_id: "lane-cutoff".into(),
            saved_slot: v1.controls["/cutoffHz"].slot,
            saved_path: "/cutoffHz".into(),
            saved_unit: Some(" Hz ".into()),
            saved_discrete: v1.controls["/cutoffHz"].discrete,
            points: cutoff_pts.clone(),
        },
        AutomationLane {
            lane_id: "lane-decay".into(),
            saved_slot: v1.controls["/decaySec"].slot,
            saved_path: "/decaySec".into(),
            saved_unit: v1.controls["/decaySec"].unit.clone(),
            saved_discrete: v1.controls["/decaySec"].discrete,
            points: decay_pts.clone(),
        },
        AutomationLane {
            lane_id: "lane-wet".into(),
            saved_slot: v1.controls["/wetMix"].slot,
            saved_path: "/wetMix".into(),
            saved_unit: Some("   ".into()),
            saved_discrete: v1.controls["/wetMix"].discrete,
            points: wet_pts.clone(),
        },
        AutomationLane {
            lane_id: "lane-resonance".into(),
            saved_slot: v1.controls["/resonance"].slot,
            saved_path: "/resonance".into(),
            saved_unit: v1.controls["/resonance"].unit.clone(),
            saved_discrete: v1.controls["/resonance"].discrete,
            points: resonance_pts.clone(),
        },
    ];

    let mut migrations = IdentityMigrationSpec::default();
    migrations
        .renames
        .insert("/decaySec".into(), "/reverbDecaySec".into());

    let report = reconcile_automation_lanes(&v1, &v2, &migrations, &saved_lanes)
        .expect("reconcile v1 -> v2");
    assert!(
        report.revision_conflicts.is_empty(),
        "clean v1 -> v2 revision must have zero slot/tombstone conflicts: {:?}",
        report.revision_conflicts
    );

    let v2_slot_cutoff = match &report.resolutions[0] {
        LaneResolution::Bound {
            lane_id,
            target_slot: 0,
            target_path,
            ..
        } if lane_id == "lane-cutoff" && target_path == "/cutoffHz" => 0u32,
        other => panic!("expected Bound(slot 0), got {other:?}"),
    };
    let v2_slot_decay = match &report.resolutions[1] {
        LaneResolution::Migrated {
            lane_id,
            from_path,
            to_path,
            from_slot: 1,
            to_slot: 6,
            ..
        } if lane_id == "lane-decay"
            && from_path == "/decaySec"
            && to_path == "/reverbDecaySec" =>
        {
            6u32
        }
        other => panic!("expected Migrated(slot 1 -> 6), got {other:?}"),
    };
    let v2_slot_wet = match &report.resolutions[2] {
        LaneResolution::Bound {
            lane_id,
            target_slot: 4,
            target_path,
            ..
        } if lane_id == "lane-wet" && target_path == "/wetMix" => 4u32,
        other => panic!("expected Bound(slot 4), got {other:?}"),
    };
    assert!(matches!(
        &report.resolutions[3],
        LaneResolution::Orphaned {
            lane,
            reason: OrphanReason::SlotReservedUnbound,
        } if lane.lane_id == "lane-resonance" && lane.points == resonance_pts
    ));

    // 3. Prove bit-exact host-slot `TimedAutomation` audio parity AND prove the
    //    automation actually moved the DSP (distinct from unautomated baseline).
    let v1_unautomated = render_with_host_slot_automation(&v1_pkg, &[], 20);
    let v1_audio = render_with_host_slot_automation(
        &v1_pkg,
        &[
            (v1.controls["/cutoffHz"].slot, &cutoff_pts),
            (v1.controls["/decaySec"].slot, &decay_pts),
            (v1.controls["/wetMix"].slot, &wet_pts),
        ],
        20,
    );
    let v2_audio = render_with_host_slot_automation(
        &v2_pkg,
        &[
            (v2_slot_cutoff, &cutoff_pts),
            (v2_slot_decay, &decay_pts),
            (v2_slot_wet, &wet_pts),
        ],
        20,
    );

    assert!(rms(&v1_audio) > 1e-3, "automated render must be audible");
    let h_unauto = pcm_sha256(&v1_unautomated);
    let h1 = pcm_sha256(&v1_audio);
    let h2 = pcm_sha256(&v2_audio);
    assert_ne!(
        h1, h_unauto,
        "TimedAutomation lanes must audibly alter rendered PCM vs unautomated baseline"
    );
    assert_eq!(
        h1, h2,
        "reconciled v2 host-slot TimedAutomation must render bit-for-bit identical PCM to v1"
    );

    println!(
        "[#47] PASS v1->v2: bit-exact TimedAutomation parity sha256={h1} (unautomated={h_unauto}) | orphan=/resonance refused on slot 3 | migrated /decaySec(1)->/reverbDecaySec(6)"
    );
}

#[test]
fn reject_incompatible_reuse_collisions_live_rename_sources_and_invalid_lanes() {
    let registry = full_registry();
    let v1_pkg = ProjectPackage::parse_with_registry(V1_BYTES, &registry).expect("parse v1");
    let v2_pkg = ProjectPackage::parse_with_registry(V2_BYTES, &registry).expect("parse v2");
    let v3_pkg = ProjectPackage::parse_with_registry(V3_BYTES, &registry).expect("parse v3");

    let v1 = ControlIdentitySnapshot::from_package(&v1_pkg).expect("snapshot v1");
    let v2 = ControlIdentitySnapshot::from_package(&v2_pkg).expect("snapshot v2");
    let v3 = ControlIdentitySnapshot::from_package(&v3_pkg).expect("snapshot v3");

    // Confirm v3 actually reclaimed slot 3 for `/resonance` (discrete `mode`) and
    // mutated `/cutoffHz` unit from `Hz` to `semitones`.
    assert_eq!(v3.controls["/resonance"].slot, 3);
    assert!(v3.controls["/resonance"].discrete);
    assert_eq!(v3.controls["/resonance"].unit.as_deref(), Some("mode"));
    assert_eq!(v3.controls["/cutoffHz"].slot, 0);
    assert_eq!(v3.controls["/cutoffHz"].unit.as_deref(), Some("semitones"));

    let lanes = vec![
        AutomationLane {
            lane_id: "lane-cutoff".into(),
            saved_slot: 0,
            saved_path: "/cutoffHz".into(),
            saved_unit: Some("Hz".into()),
            saved_discrete: false,
            points: vec![(0, 2400.0), (512, 8000.0)],
        },
        AutomationLane {
            lane_id: "lane-resonance".into(),
            saved_slot: 3,
            saved_path: "/resonance".into(),
            saved_unit: None,
            saved_discrete: false,
            points: vec![(0, 0.2), (512, 0.65)],
        },
        AutomationLane {
            lane_id: "lane-wet".into(),
            saved_slot: 4,
            saved_path: "/wetMix".into(),
            saved_unit: None,
            saved_discrete: false,
            points: vec![(0, 0.3), (512, 0.6)],
        },
    ];

    // 1. Without tombstones: `/cutoffHz` fails UnitChanged, `/resonance` fails
    //    DiscretenessChanged, while unaffected `/wetMix` still binds cleanly.
    let report = reconcile_automation_lanes(&v1, &v3, &IdentityMigrationSpec::default(), &lanes)
        .expect("reconcile v1 -> v3");
    assert!(matches!(
        &report.resolutions[0],
        LaneResolution::RejectedIncompatibleReuse {
            lane,
            reason: IncompatibleReuseReason::UnitChanged { saved, actual },
        } if lane.lane_id == "lane-cutoff"
            && lane.points == lanes[0].points
            && saved.as_deref() == Some("Hz")
            && actual.as_deref() == Some("semitones")
    ));
    assert!(matches!(
        &report.resolutions[1],
        LaneResolution::RejectedIncompatibleReuse {
            lane,
            reason: IncompatibleReuseReason::DiscretenessChanged {
                saved: false,
                actual: true,
            },
        } if lane.lane_id == "lane-resonance" && lane.points == lanes[1].points
    ));
    assert!(matches!(
        &report.resolutions[2],
        LaneResolution::Bound {
            lane_id,
            target_slot: 4,
            ..
        } if lane_id == "lane-wet"
    ));

    // 2. With `/resonance` explicitly tombstoned: revision conflict AND lane rejection
    //    explicitly report `TombstonedIdReused`.
    let mut tombstoned = IdentityMigrationSpec::default();
    tombstoned.tombstones.insert("/resonance".into());
    let tomb_report =
        reconcile_automation_lanes(&v1, &v3, &tombstoned, &lanes).expect("tombstone reconcile");
    assert!(tomb_report.revision_conflicts.contains(
        &RevisionConflict::TombstonedIdPresentInRevision {
            path: "/resonance".into(),
            slot: 3,
        }
    ));
    assert!(matches!(
        &tomb_report.resolutions[1],
        LaneResolution::RejectedIncompatibleReuse {
            reason: IncompatibleReuseReason::TombstonedIdReused { path },
            ..
        } if path == "/resonance"
    ));

    // 3. Unmigrated slot hijack (`/shimmer` taking slot 3 from `/resonance`).
    let mut hijacked_after = v3.clone();
    let mut shimmer = hijacked_after.controls.remove("/resonance").unwrap();
    shimmer.path = "/shimmer".into();
    hijacked_after.controls.insert("/shimmer".into(), shimmer);
    hijacked_after.slot_to_path.insert(3, "/shimmer".into());

    let hijack_report = reconcile_automation_lanes(
        &v1,
        &hijacked_after,
        &IdentityMigrationSpec::default(),
        &lanes,
    )
    .expect("hijack reconcile");
    assert!(
        hijack_report
            .revision_conflicts
            .contains(&RevisionConflict::SlotHijacked {
                slot: 3,
                previous_path: "/resonance".into(),
                actual_path: "/shimmer".into(),
            })
    );
    assert!(matches!(
        &hijack_report.resolutions[1],
        LaneResolution::RejectedIncompatibleReuse {
            reason: IncompatibleReuseReason::SlotHijacked {
                slot: 3,
                saved_path,
                actual_path,
            },
            ..
        } if saved_path == "/resonance" && actual_path == "/shimmer"
    ));

    // 4. Multi-lane target collision: BOTH rename convergence (`/decaySec` + `/reverbDecaySec`)
    //    AND duplicate-path lanes (`/cutoffHz` twice) must admit the first lane and reject
    //    the second with `TargetCollision` while preserving its points intact.
    let mut rename_spec = IdentityMigrationSpec::default();
    rename_spec
        .renames
        .insert("/decaySec".into(), "/reverbDecaySec".into());
    let colliding_lanes = vec![
        AutomationLane {
            lane_id: "legacy-decay".into(),
            saved_slot: 1,
            saved_path: "/decaySec".into(),
            saved_unit: Some("s".into()),
            saved_discrete: false,
            points: vec![(0, 1.0)],
        },
        AutomationLane {
            lane_id: "new-decay".into(),
            saved_slot: 6,
            saved_path: "/reverbDecaySec".into(),
            saved_unit: Some("s".into()),
            saved_discrete: false,
            points: vec![(0, 2.5)],
        },
        AutomationLane {
            lane_id: "cutoff-a".into(),
            saved_slot: 0,
            saved_path: "/cutoffHz".into(),
            saved_unit: Some("Hz".into()),
            saved_discrete: false,
            points: vec![(0, 1000.0)],
        },
        AutomationLane {
            lane_id: "cutoff-b".into(),
            saved_slot: 0,
            saved_path: "/cutoffHz".into(),
            saved_unit: Some("Hz".into()),
            saved_discrete: false,
            points: vec![(0, 4000.0)],
        },
    ];
    let col_report = reconcile_automation_lanes(&v1, &v2, &rename_spec, &colliding_lanes)
        .expect("collision reconcile");
    assert!(matches!(
        &col_report.resolutions[0],
        LaneResolution::Migrated { lane_id, to_slot: 6, .. } if lane_id == "legacy-decay"
    ));
    assert!(matches!(
        &col_report.resolutions[1],
        LaneResolution::RejectedIncompatibleReuse {
            lane,
            reason: IncompatibleReuseReason::TargetCollision {
                target_path,
                target_slot: 6,
                first_lane_id,
            },
        } if lane.lane_id == "new-decay"
            && lane.points == vec![(0, 2.5)]
            && target_path == "/reverbDecaySec"
            && first_lane_id == "legacy-decay"
    ));
    assert!(matches!(
        &col_report.resolutions[2],
        LaneResolution::Bound { lane_id, target_slot: 0, .. } if lane_id == "cutoff-a"
    ));
    assert!(matches!(
        &col_report.resolutions[3],
        LaneResolution::RejectedIncompatibleReuse {
            lane,
            reason: IncompatibleReuseReason::TargetCollision {
                target_path,
                target_slot: 0,
                first_lane_id,
            },
        } if lane.lane_id == "cutoff-b"
            && lane.points == vec![(0, 4000.0)]
            && target_path == "/cutoffHz"
            && first_lane_id == "cutoff-a"
    ));

    // 5. Renamed-away source still present in `after`:
    //    (a) target missing while old `/decaySec` stays active -> `RenamedSourceStillPresent`
    //        (NEVER bogus self-`SlotHijacked`)
    //    (b) both `/decaySec` and `/reverbDecaySec` present -> flagged in `revision_conflicts`
    //        and lane rejected with `RenamedSourceStillPresent`.
    let decay_lane = vec![AutomationLane {
        lane_id: "lane-decay".into(),
        saved_slot: 1,
        saved_path: "/decaySec".into(),
        saved_unit: Some("s".into()),
        saved_discrete: false,
        points: vec![(0, 1.5)],
    }];
    let missing_target_report =
        reconcile_automation_lanes(&v1, &v1, &rename_spec, &decay_lane).expect("reconcile");
    assert!(missing_target_report.revision_conflicts.contains(
        &RevisionConflict::RenamedSourceStillPresent {
            from: "/decaySec".into(),
            to: "/reverbDecaySec".into(),
            slot: 1,
        }
    ));
    assert!(matches!(
        &missing_target_report.resolutions[0],
        LaneResolution::RejectedIncompatibleReuse {
            reason: IncompatibleReuseReason::RenamedSourceStillPresent { from, to },
            ..
        } if from == "/decaySec" && to == "/reverbDecaySec"
    ));

    let mut both_present = v2.clone();
    both_present
        .controls
        .insert("/decaySec".into(), v1.controls["/decaySec"].clone());
    both_present.slot_to_path.insert(1, "/decaySec".into());
    let both_report = reconcile_automation_lanes(&v1, &both_present, &rename_spec, &decay_lane)
        .expect("both present reconcile");
    assert!(both_report.revision_conflicts.contains(
        &RevisionConflict::RenamedSourceStillPresent {
            from: "/decaySec".into(),
            to: "/reverbDecaySec".into(),
            slot: 1,
        }
    ));
    assert!(matches!(
        &both_report.resolutions[0],
        LaneResolution::RejectedIncompatibleReuse {
            reason: IncompatibleReuseReason::RenamedSourceStillPresent { from, to },
            ..
        } if from == "/decaySec" && to == "/reverbDecaySec"
    ));

    // 6. Malformed `lane.saved_path`, cyclic migration specs, and cross-device mismatches fail closed.
    for bad_path in ["", "cutoffHz", "/has space"] {
        let bad_lane = vec![AutomationLane {
            lane_id: "bad".into(),
            saved_slot: 0,
            saved_path: bad_path.into(),
            saved_unit: None,
            saved_discrete: false,
            points: vec![(0, 0.5)],
        }];
        assert!(matches!(
            reconcile_automation_lanes(&v1, &v2, &IdentityMigrationSpec::default(), &bad_lane),
            Err(AutomationIdentityError::InvalidLanePath(_))
        ));
    }

    let mut cyclic = IdentityMigrationSpec::default();
    cyclic.renames.insert("/a".into(), "/b".into());
    cyclic.renames.insert("/b".into(), "/a".into());
    assert!(matches!(
        reconcile_automation_lanes(&v1, &v3, &cyclic, &lanes),
        Err(AutomationIdentityError::InvalidMigration(_))
    ));

    let mut wrong_device = v3.clone();
    wrong_device.package_id = "arts.shamanic.manifold.other-device".into();
    assert!(matches!(
        reconcile_automation_lanes(
            &v1,
            &wrong_device,
            &IdentityMigrationSpec::default(),
            &lanes
        ),
        Err(AutomationIdentityError::CrossDeviceMismatch { .. })
    ));

    println!(
        "[#47] PASS incompatible reuse: UnitChanged, DiscretenessChanged, TombstonedIdReused, SlotHijacked, TargetCollision, RenamedSourceStillPresent, InvalidLanePath, cycles, and cross-device mismatches all refused cleanly"
    );
}

#[test]
fn replay_automation_across_revision_rollback_preserves_exact_points_and_pcm() {
    let registry = full_registry();
    let v1_pkg = ProjectPackage::parse_with_registry(V1_BYTES, &registry).expect("parse v1");
    let v2_pkg = ProjectPackage::parse_with_registry(V2_BYTES, &registry).expect("parse v2");

    let v1 = ControlIdentitySnapshot::from_package(&v1_pkg).expect("snapshot v1");
    let v2 = ControlIdentitySnapshot::from_package(&v2_pkg).expect("snapshot v2");

    // 1. Original v1 automation lanes (including `/resonance` on slot 3, which v2 deletes,
    //    and `/decaySec` on slot 1, which v2 renames to `/reverbDecaySec` on slot 6).
    let cutoff_pts = vec![(0, 600.0), (192, 9800.0), (768, 1400.0), (1536, 4200.0)];
    let decay_pts = vec![(0, 0.4), (512, 3.2), (1024, 1.1)];
    let wet_pts = vec![(0, 0.15), (384, 0.85), (1280, 0.50)];
    let resonance_pts = vec![(0, 0.12), (640, 0.62), (1408, 0.24)];

    let v1_lanes = vec![
        AutomationLane {
            lane_id: "lane-cutoff".into(),
            saved_slot: v1.controls["/cutoffHz"].slot,
            saved_path: "/cutoffHz".into(),
            saved_unit: v1.controls["/cutoffHz"].unit.clone(),
            saved_discrete: v1.controls["/cutoffHz"].discrete,
            points: cutoff_pts.clone(),
        },
        AutomationLane {
            lane_id: "lane-decay".into(),
            saved_slot: v1.controls["/decaySec"].slot,
            saved_path: "/decaySec".into(),
            saved_unit: v1.controls["/decaySec"].unit.clone(),
            saved_discrete: v1.controls["/decaySec"].discrete,
            points: decay_pts.clone(),
        },
        AutomationLane {
            lane_id: "lane-wet".into(),
            saved_slot: v1.controls["/wetMix"].slot,
            saved_path: "/wetMix".into(),
            saved_unit: v1.controls["/wetMix"].unit.clone(),
            saved_discrete: v1.controls["/wetMix"].discrete,
            points: wet_pts.clone(),
        },
        AutomationLane {
            lane_id: "lane-resonance".into(),
            saved_slot: v1.controls["/resonance"].slot,
            saved_path: "/resonance".into(),
            saved_unit: v1.controls["/resonance"].unit.clone(),
            saved_discrete: v1.controls["/resonance"].discrete,
            points: resonance_pts.clone(),
        },
    ];

    // Baseline v1 render with all 4 automation lanes active + unautomated control reference.
    let v1_baseline = render_with_host_slot_automation(
        &v1_pkg,
        &[
            (v1.controls["/cutoffHz"].slot, &cutoff_pts),
            (v1.controls["/decaySec"].slot, &decay_pts),
            (v1.controls["/wetMix"].slot, &wet_pts),
            (v1.controls["/resonance"].slot, &resonance_pts),
        ],
        24,
    );
    let v1_unautomated = render_with_host_slot_automation(&v1_pkg, &[], 24);
    assert!(
        rms(&v1_baseline) > 1e-2,
        "automated v1 baseline must be audible"
    );
    let h_v1_baseline = pcm_sha256(&v1_baseline);
    assert_ne!(
        h_v1_baseline,
        pcm_sha256(&v1_unautomated),
        "automation lanes must audibly change v1 PCM output"
    );

    // 2. Forward upgrade v1 -> v2: carry migrated & bound lanes forward and retain the
    //    orphaned `/resonance` lane intact (simulating a DAW project saved on v2).
    let mut forward_mig = IdentityMigrationSpec::default();
    forward_mig
        .renames
        .insert("/decaySec".into(), "/reverbDecaySec".into());
    let forward_report =
        reconcile_automation_lanes(&v1, &v2, &forward_mig, &v1_lanes).expect("reconcile v1 -> v2");
    assert!(forward_report.revision_conflicts.is_empty());

    let mut stored_on_v2: Vec<AutomationLane> = Vec::with_capacity(v1_lanes.len());
    for res in &forward_report.resolutions {
        match res {
            LaneResolution::Bound {
                lane_id,
                target_slot,
                target_path,
                points,
                ..
            } => {
                let ctrl = &v2.controls[target_path];
                stored_on_v2.push(AutomationLane {
                    lane_id: lane_id.clone(),
                    saved_slot: *target_slot,
                    saved_path: target_path.clone(),
                    saved_unit: ctrl.unit.clone(),
                    saved_discrete: ctrl.discrete,
                    points: points.clone(),
                });
            }
            LaneResolution::Migrated {
                lane_id,
                to_slot,
                to_path,
                points,
                ..
            } => {
                let ctrl = &v2.controls[to_path];
                stored_on_v2.push(AutomationLane {
                    lane_id: lane_id.clone(),
                    saved_slot: *to_slot,
                    saved_path: to_path.clone(),
                    saved_unit: ctrl.unit.clone(),
                    saved_discrete: ctrl.discrete,
                    points: points.clone(),
                });
            }
            LaneResolution::Orphaned { lane, reason } => {
                assert_eq!(lane.lane_id, "lane-resonance");
                assert_eq!(*reason, OrphanReason::SlotReservedUnbound);
                assert_eq!(
                    lane.points, resonance_pts,
                    "orphaned resonance lane must preserve exact (frame, value) points on v2"
                );
                stored_on_v2.push(lane.clone());
            }
            other @ LaneResolution::RejectedIncompatibleReuse { .. } => {
                panic!("unexpected incompatible reuse on clean v1 -> v2 upgrade: {other:?}");
            }
        }
    }

    // Verify v2 itself plays cleanly with its 3 active lanes.
    let v2_pcm = render_with_host_slot_automation(
        &v2_pkg,
        &[
            (stored_on_v2[0].saved_slot, &stored_on_v2[0].points),
            (stored_on_v2[1].saved_slot, &stored_on_v2[1].points),
            (stored_on_v2[2].saved_slot, &stored_on_v2[2].points),
        ],
        24,
    );
    assert!(rms(&v2_pcm) > 1e-2, "v2 forward playback must be audible");

    // 3. Rollback v2 -> v1 with inverse semantic rename `/reverbDecaySec -> /decaySec`.
    //    Every single lane — including the previously orphaned `/resonance` lane — must
    //    re-bind to its exact v1 host slot with bit-identical (frame, value) points.
    let mut rollback_mig = IdentityMigrationSpec::default();
    rollback_mig
        .renames
        .insert("/reverbDecaySec".into(), "/decaySec".into());
    let rollback_report = reconcile_automation_lanes(&v2, &v1, &rollback_mig, &stored_on_v2)
        .expect("reconcile rollback v2 -> v1");
    assert!(
        rollback_report.revision_conflicts.is_empty(),
        "rollback v2 -> v1 must report zero conflicts: {:?}",
        rollback_report.revision_conflicts
    );

    let mut replayed_lanes: Vec<(u32, Vec<(u64, f64)>)> = Vec::new();
    for (idx, res) in rollback_report.resolutions.iter().enumerate() {
        match (idx, res) {
            (
                0,
                LaneResolution::Bound {
                    lane_id,
                    target_slot: 0,
                    target_path,
                    points,
                    ..
                },
            ) => {
                assert_eq!(lane_id, "lane-cutoff");
                assert_eq!(target_path, "/cutoffHz");
                assert_eq!(points, &cutoff_pts);
                replayed_lanes.push((0, points.clone()));
            }
            (
                1,
                LaneResolution::Migrated {
                    lane_id,
                    from_path,
                    to_path,
                    from_slot: 6,
                    to_slot: 1,
                    points,
                    ..
                },
            ) => {
                assert_eq!(lane_id, "lane-decay");
                assert_eq!(from_path, "/reverbDecaySec");
                assert_eq!(to_path, "/decaySec");
                assert_eq!(points, &decay_pts);
                replayed_lanes.push((1, points.clone()));
            }
            (
                2,
                LaneResolution::Bound {
                    lane_id,
                    target_slot: 4,
                    target_path,
                    points,
                    ..
                },
            ) => {
                assert_eq!(lane_id, "lane-wet");
                assert_eq!(target_path, "/wetMix");
                assert_eq!(points, &wet_pts);
                replayed_lanes.push((4, points.clone()));
            }
            (
                3,
                LaneResolution::Bound {
                    lane_id,
                    target_slot: 3,
                    target_path,
                    points,
                    ..
                },
            ) => {
                assert_eq!(lane_id, "lane-resonance");
                assert_eq!(target_path, "/resonance");
                assert_eq!(points, &resonance_pts);
                replayed_lanes.push((3, points.clone()));
            }
            other => panic!("unexpected rollback resolution at index {idx}: {other:?}"),
        }
    }

    let slot_slices: Vec<(u32, &[(u64, f64)])> = replayed_lanes
        .iter()
        .map(|(slot, pts)| (*slot, pts.as_slice()))
        .collect();
    let v1_rollback = render_with_host_slot_automation(&v1_pkg, &slot_slices, 24);
    let h_v1_rollback = pcm_sha256(&v1_rollback);
    let max_diff = v1_baseline
        .iter()
        .zip(&v1_rollback)
        .fold(0.0f32, |acc, (&a, &b)| acc.max((a - b).abs()));
    assert_eq!(
        max_diff, 0.0,
        "rolled-back v1 automation replay must match original v1 sample-for-sample"
    );
    assert_eq!(
        h_v1_baseline, h_v1_rollback,
        "rolled-back v1 automation replay must match original v1 SHA-256 bit-for-bit"
    );

    // 4. Negative control: rollback WITHOUT the inverse rename migration must NOT silently
    //    misbind `/reverbDecaySec`; it must preserve `lane-decay` losslessly as Orphaned.
    let no_mig_rollback =
        reconcile_automation_lanes(&v2, &v1, &IdentityMigrationSpec::default(), &stored_on_v2)
            .expect("rollback without inverse rename");
    match &no_mig_rollback.resolutions[1] {
        LaneResolution::Orphaned { lane, reason } => {
            assert_eq!(lane.lane_id, "lane-decay");
            assert_eq!(*reason, OrphanReason::ControlRemoved);
            assert_eq!(lane.points, decay_pts);
        }
        other => panic!("expected Orphaned(ControlDeleted) without inverse rename, got {other:?}"),
    }

    let total_points: usize = replayed_lanes.iter().map(|(_, p)| p.len()).sum();
    println!(
        "[#47-ROLLBACK] PASS v1->v2->v1: lanes=4/4 points={total_points}/{total_points} max_diff={max_diff:.6} pcm_sha256={h_v1_rollback} (unautomated_differs=true, unmigrated_orphan_preserved=true)"
    );
}
