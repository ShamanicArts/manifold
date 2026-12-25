//! Missing-package recovery proof (`#56`, built on `#52` & `#47`).
//!
//! Verifies:
//! 1. Opaque state, routing edges, and automation lanes survive save/reopen
//!    losslessly while a referenced package is missing, and relinking the
//!    matching package restores bit-exact automated PCM parity.
//! 2. Mismatched relinks (wrong `packageId`, incompatible bus layout, missing
//!    or outdated `#52` required pack, corrupt package bytes) are rejected
//!    without mutating opaque state, routing, or automation lanes.

use std::collections::BTreeMap;
use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::packs::register_official_packs;
use manifold_native::parameters::{HOST_SLOT_BASE, HostSurface, TimedAutomation, host_slots};
use manifold_native::project::NativeProject;
use manifold_project_js::automation_identity::LaneResolution;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::missing_package::{
    BusLayoutSpec, MAX_MISSING_RECORD_BYTES, MissingPackageError, MissingPackageRecord,
    MissingPackageSlot,
};
use manifold_project_js::pack_requirements::SemVer;
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::Value;

const VELVET_BYTES: &[u8] = include_bytes!("fixtures/velvet-chamber.manifold.json");
const KOTO_BYTES: &[u8] = include_bytes!("fixtures/koto-harp.manifold.json");
const MISSING_RECORD_BYTES: &[u8] = include_bytes!("fixtures/velvet-chamber.missing-package.json");
const CORRUPT_RECORD_BYTES: &[u8] =
    include_bytes!("fixtures/velvet-chamber-corrupt-state.missing-package.json");

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn installed_packs() -> BTreeMap<String, SemVer> {
    let mut packs = BTreeMap::new();
    packs.insert("manifold-fx".into(), SemVer::parse("0.2.46").unwrap());
    packs.insert("manifold-synth".into(), SemVer::parse("0.2.46").unwrap());
    packs
}

fn engine_version() -> SemVer {
    SemVer::parse("0.2.46").unwrap()
}

fn pcm_sha256(samples: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(samples.len() * 4);
    for &s in samples {
        assert!(s.is_finite());
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    sha256_hex(&bytes)
}

fn rms(samples: &[f32]) -> f64 {
    let sum_sq: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum_sq / samples.len().max(1) as f64).sqrt()
}

fn render_automated(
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
            let env = if f < 1024 {
                (1.0 - f as f32 / 1024.0).powi(2)
            } else {
                0.0
            };
            in_planar[i] = 0.5 * env * (std::f32::consts::TAU * 261.63 * t).sin();
            in_planar[BLOCK_FRAMES + i] = 0.5 * env * (std::f32::consts::TAU * 329.63 * t).sin();
        }
        block_auto.clear();
        for &(slot, pts) in slot_lanes {
            let param = slots
                .get(&(slot as usize))
                .and_then(|p| *p)
                .unwrap_or_else(|| panic!("host slot {slot} must exist"));
            for &(frame, physical) in pts {
                if frame >= base_frame && frame < base_frame + BLOCK_FRAMES as u64 {
                    let normalized = param
                        .to_normalized(physical as f32)
                        .unwrap_or_else(|| panic!("value {physical} out of range"));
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
fn missing_package_preserves_opaque_state_routing_and_lanes_and_restores_bit_exact_pcm() {
    let registry = full_registry();
    let packs = installed_packs();

    // 1. Parse versioned missing-package record and prove lossless save/reopen while unavailable.
    let record = MissingPackageRecord::parse(MISSING_RECORD_BYTES)
        .expect("parse valid missing-package record");
    assert_eq!(record.slot_id, "bus-reverb:insert-1");
    assert_eq!(record.package_id, "arts.shamanic.manifold.velvet-chamber");
    assert_eq!(
        record.bus_layout,
        BusLayoutSpec {
            input_channels: 2,
            output_channels: 2
        }
    );
    assert_eq!(record.routing.len(), 2);
    assert_eq!(record.automation_lanes.len(), 2);

    let rt_bytes = serde_json::to_vec(&record.to_canonical_json()).unwrap();
    let reopened_record =
        MissingPackageRecord::parse(&rt_bytes).expect("reopen saved missing-package record");
    assert_eq!(record, reopened_record);
    assert_eq!(
        record.opaque_state_json.as_bytes(),
        reopened_record.opaque_state_json.as_bytes()
    );

    // 2. Render reference directly from Velvet Chamber + the edited opaque state + saved lanes.
    let base_velvet =
        ProjectPackage::parse_with_registry(VELVET_BYTES, &registry).expect("parse velvet");
    let direct_bytes = base_velvet
        .save_with_state(reopened_record.opaque_state_json.as_bytes())
        .expect("save direct reference state");
    let direct_pkg =
        ProjectPackage::parse_with_registry(&direct_bytes, &registry).expect("parse direct");
    let ref_lanes: Vec<(u32, &[(u64, f64)])> = reopened_record
        .automation_lanes
        .iter()
        .map(|l| (l.saved_slot, l.points.as_slice()))
        .collect();
    let ref_pcm = render_automated(&direct_pkg, &ref_lanes, 32);
    assert!(
        rms(&ref_pcm) > 1e-2,
        "reference velvet render must be audible"
    );
    let ref_sha = pcm_sha256(&ref_pcm);

    // Also prove the preserved edited state differs from unmodified default Velvet Chamber.
    let default_pcm = render_automated(&base_velvet, &ref_lanes, 32);
    assert_ne!(
        ref_sha,
        pcm_sha256(&default_pcm),
        "preserved opaque state edits (outputLevel=0.55, driveDb=14.0, decaySec=4.2) must affect restored PCM"
    );

    // 3. Relink the missing slot when Velvet Chamber returns; verify routing, lanes, and
    //    bit-exact PCM parity.
    let mut slot = MissingPackageSlot::from_record(reopened_record.clone());
    let recovered = slot
        .relink(VELVET_BYTES, &packs, &registry, engine_version())
        .expect("matching package relink must succeed");
    assert_eq!(recovered.slot_id, "bus-reverb:insert-1");
    assert_eq!(recovered.routing, reopened_record.routing);
    assert_eq!(recovered.automation_report.resolutions.len(), 2);

    let mut restored_lanes: Vec<(u32, Vec<(u64, f64)>)> = Vec::new();
    for res in &recovered.automation_report.resolutions {
        match res {
            LaneResolution::Bound {
                target_slot,
                points,
                ..
            } => restored_lanes.push((*target_slot, points.clone())),
            other => panic!("expected Bound lane on relink, got {other:?}"),
        }
    }
    let restored_slices: Vec<(u32, &[(u64, f64)])> = restored_lanes
        .iter()
        .map(|(s, p)| (*s, p.as_slice()))
        .collect();
    let recovered_pcm = render_automated(&recovered.package, &restored_slices, 32);
    let max_diff = ref_pcm
        .iter()
        .zip(&recovered_pcm)
        .fold(0.0f32, |acc, (&a, &b)| acc.max((a - b).abs()));
    let recovered_sha = pcm_sha256(&recovered_pcm);
    assert_eq!(
        max_diff, 0.0,
        "relinked PCM must match reference sample-for-sample"
    );
    assert_eq!(
        ref_sha, recovered_sha,
        "relinked PCM SHA-256 must match bit-for-bit"
    );

    let routing_edges = recovered.routing.len();

    // Re-attempting relink on an already recovered slot fails cleanly.
    assert!(matches!(
        slot.relink(VELVET_BYTES, &packs, &registry, engine_version()),
        Err(MissingPackageError::AlreadyRecovered)
    ));

    let total_points: usize = restored_lanes.iter().map(|(_, p)| p.len()).sum();
    println!(
        "[#56] PASS recovery: routing_edges={routing_edges} | lanes=2/2 points={total_points}/{total_points} | max_diff={max_diff:.6} | pcm_sha256={recovered_sha}"
    );
}

#[test]
fn mismatched_relinks_rejected_without_mutating_state_routing_or_lanes() {
    let registry = full_registry();
    let packs = installed_packs();

    // 1. Versioned corrupt-state fixture fails closed on parse.
    assert!(matches!(
        MissingPackageRecord::parse(CORRUPT_RECORD_BYTES),
        Err(MissingPackageError::OpaqueStateDigestMismatch { .. })
    ));

    // 2. Bounded parse ceiling refuses oversized record before JSON decoding or hashing.
    assert_eq!(MAX_MISSING_RECORD_BYTES, 16 * 1024 * 1024);
    assert!(matches!(
        MissingPackageRecord::parse_with_max_bytes(MISSING_RECORD_BYTES, 128),
        Err(MissingPackageError::RecordTooLarge { bytes, limit: 128 }) if bytes == MISSING_RECORD_BYTES.len()
    ));

    // 3. Stateful slot: capture exact canonical JSON before every negative relink attempt
    //    and prove ZERO mutation after every single rejection.
    let record = MissingPackageRecord::parse(MISSING_RECORD_BYTES).expect("parse record");
    let before_bytes = serde_json::to_vec(&record.to_canonical_json()).unwrap();
    let mut slot = MissingPackageSlot::from_record(record);

    let assert_unmutated = |slot: &MissingPackageSlot| {
        let rec = slot
            .record()
            .expect("slot must remain Unavailable after rejected relink");
        let after_bytes = serde_json::to_vec(&rec.to_canonical_json()).unwrap();
        assert_eq!(
            before_bytes, after_bytes,
            "rejected relink must leave opaque state, routing, and lanes bit-for-bit untouched"
        );
    };

    // (a) Wrong packageId (Koto Harp offered for Velvet Chamber slot).
    assert!(matches!(
        slot.relink(KOTO_BYTES, &packs, &registry, engine_version()),
        Err(MissingPackageError::PackageIdMismatch { .. })
    ));
    assert_unmutated(&slot);

    // (b) Incompatible bus layout (0-in/2-out Koto disguised with Velvet's packageId).
    let mut wrong_bus: Value = serde_json::from_slice(KOTO_BYTES).unwrap();
    wrong_bus["packageId"] = Value::String("arts.shamanic.manifold.velvet-chamber".into());
    assert!(matches!(
        slot.relink(
            &serde_json::to_vec(&wrong_bus).unwrap(),
            &packs,
            &registry,
            engine_version()
        ),
        Err(MissingPackageError::BusLayoutMismatch {
            expected: BusLayoutSpec {
                input_channels: 2,
                output_channels: 2
            },
            actual: BusLayoutSpec {
                input_channels: 0,
                output_channels: 2
            },
        })
    ));
    assert_unmutated(&slot);

    // (c) Missing required #52 pack (`manifold-fx` absent from installed packs).
    let empty_packs = BTreeMap::new();
    assert!(matches!(
        slot.relink(VELVET_BYTES, &empty_packs, &registry, engine_version()),
        Err(MissingPackageError::PackIncompatible(_))
    ));
    assert_unmutated(&slot);

    // (d) Incompatible engine version (`0.1.0` fails `^0.2.46` #52 requirement).
    assert!(matches!(
        slot.relink(
            VELVET_BYTES,
            &packs,
            &registry,
            SemVer::parse("0.1.0").unwrap()
        ),
        Err(MissingPackageError::PackIncompatible(_))
    ));
    assert_unmutated(&slot);

    // (e) Corrupt candidate package bytes rejected cleanly.
    assert!(matches!(
        slot.relink(b"{corrupt", &packs, &registry, engine_version()),
        Err(MissingPackageError::CandidatePackageInvalid(_))
    ));
    assert_unmutated(&slot);

    // (f) Strict `manifold.package` v1 reader rejects inline `missingPackage` unchanged.
    let mut inline_pkg: Value = serde_json::from_slice(VELVET_BYTES).unwrap();
    inline_pkg["missingPackage"] = serde_json::from_slice(MISSING_RECORD_BYTES).unwrap();
    assert!(matches!(
        ProjectPackage::parse_with_registry(&serde_json::to_vec(&inline_pkg).unwrap(), &registry),
        Err(PackageError::Invalid("package format"))
    ));

    // (g) AutomationIncompatible & StateRestoreFailed zero-mutation controls, plus
    //     whitespace rejection in savedPath.
    let mut bad_path_doc: Value = serde_json::from_slice(MISSING_RECORD_BYTES).unwrap();
    bad_path_doc["automationLanes"][0]["savedPath"] = Value::String("/cutoff Hz".into());
    assert!(matches!(
        MissingPackageRecord::parse(&serde_json::to_vec(&bad_path_doc).unwrap()),
        Err(MissingPackageError::Invalid("automationLane.savedPath"))
    ));

    let mut bad_unit_doc: Value = serde_json::from_slice(MISSING_RECORD_BYTES).unwrap();
    bad_unit_doc["automationLanes"][0]["savedUnit"] = Value::String("semitones".into());
    let bad_unit_rec =
        MissingPackageRecord::parse(&serde_json::to_vec(&bad_unit_doc).unwrap()).unwrap();
    let bad_unit_before = serde_json::to_vec(&bad_unit_rec.to_canonical_json()).unwrap();
    let mut bad_unit_slot = MissingPackageSlot::from_record(bad_unit_rec);
    assert!(matches!(
        bad_unit_slot.relink(VELVET_BYTES, &packs, &registry, engine_version()),
        Err(MissingPackageError::AutomationIncompatible(_))
    ));
    assert_eq!(
        serde_json::to_vec(&bad_unit_slot.record().unwrap().to_canonical_json()).unwrap(),
        bad_unit_before
    );

    let mut uncompilable_doc: Value = serde_json::from_slice(MISSING_RECORD_BYTES).unwrap();
    let bad_state_str = r#"{"format":"manifold/graph","schemaVersion":1,"signal":{"nodes":[{"id":1,"type":"acme/missing-node"}]}}"#;
    uncompilable_doc["opaqueStateJson"] = Value::String(bad_state_str.into());
    uncompilable_doc["opaqueStateSha256"] = Value::String(sha256_hex(bad_state_str.as_bytes()));
    let uncompilable_rec =
        MissingPackageRecord::parse(&serde_json::to_vec(&uncompilable_doc).unwrap()).unwrap();
    let uncompilable_before = serde_json::to_vec(&uncompilable_rec.to_canonical_json()).unwrap();
    let mut uncompilable_slot = MissingPackageSlot::from_record(uncompilable_rec);
    assert!(matches!(
        uncompilable_slot.relink(VELVET_BYTES, &packs, &registry, engine_version()),
        Err(MissingPackageError::StateRestoreFailed(_))
    ));
    assert_eq!(
        serde_json::to_vec(&uncompilable_slot.record().unwrap().to_canonical_json()).unwrap(),
        uncompilable_before
    );

    // (h) After all failed relink attempts, the real matching Velvet Chamber still
    //     recovers cleanly!
    slot.relink(VELVET_BYTES, &packs, &registry, engine_version())
        .expect("valid relink must still succeed after rejected attempts");
}

fn patch_state_initial_params(state_json: &str, edits: &[(&str, f64)]) -> String {
    let mut doc: Value = serde_json::from_str(state_json).expect("parse opaque state");
    for &(path, val) in edits {
        let ep = doc["endpoints"]
            .as_array()
            .expect("endpoints")
            .iter()
            .find(|e| e["path"].as_str() == Some(path))
            .unwrap_or_else(|| panic!("missing endpoint {path}"));
        let node_id = ep["nodeId"].as_u64().unwrap();
        let param_id = ep["id"].as_u64().unwrap();
        let mut updated = false;
        for p in doc["signal"]["initialParameters"]
            .as_array_mut()
            .expect("initialParameters")
        {
            if p["nodeId"].as_u64() == Some(node_id) && p["id"].as_u64() == Some(param_id) {
                p["value"] = serde_json::json!(val);
                updated = true;
            }
        }
        assert!(updated, "missing initialParameter for {path}");
    }
    serde_json::to_string(&doc).expect("serialize patched state")
}

fn extract_bound_lanes(
    report: &manifold_project_js::automation_identity::ReconciliationReport,
) -> Vec<(u32, Vec<(u64, f64)>)> {
    report
        .resolutions
        .iter()
        .map(|res| match res {
            LaneResolution::Bound {
                target_slot,
                points,
                ..
            } => (*target_slot, points.clone()),
            other => panic!("expected Bound lane on relink, got {other:?}"),
        })
        .collect()
}

#[test]
fn dual_identical_label_siblings_reverse_relink_preserves_untouched_sibling() {
    let registry = full_registry();
    let packs = installed_packs();

    // 1. Construct two unavailable sibling slots sharing identical packageId, packageVersion,
    //    packageSha256, busLayout, and lane IDs/paths (identical display labels), but carrying
    //    distinct slotIds, distinct routing, distinct opaque states, and distinct automation curves.
    let rec_a = MissingPackageRecord::parse(MISSING_RECORD_BYTES).expect("parse sibling A");
    let mut doc_b: Value = serde_json::from_slice(MISSING_RECORD_BYTES).expect("json sibling B");
    doc_b["slotId"] = Value::String("bus-reverb:insert-2".into());
    let state_b = patch_state_initial_params(
        &rec_a.opaque_state_json,
        &[
            ("/outputLevel", 0.92),
            ("/driveDb", 2.0),
            ("/decaySec", 0.85),
            ("/cutoffHz", 9600.0),
        ],
    );
    doc_b["opaqueStateSha256"] = Value::String(sha256_hex(state_b.as_bytes()));
    doc_b["opaqueStateJson"] = Value::String(state_b);
    doc_b["routing"] = serde_json::json!([
        {
            "source": "track-vox:send-2",
            "destination": "bus-reverb:insert-2:in",
            "gainDb": -6.0
        },
        {
            "source": "bus-reverb:insert-2:out",
            "destination": "master:in",
            "gainDb": -1.5
        }
    ]);
    doc_b["automationLanes"][0]["points"] = serde_json::json!([[0, 9600.0], [1024, 3400.0]]);
    doc_b["automationLanes"][1]["points"] = serde_json::json!([[0, 0.20], [1024, 0.72]]);
    let rec_b =
        MissingPackageRecord::parse(&serde_json::to_vec(&doc_b).unwrap()).expect("parse sibling B");

    // Verify identical package labels + lane labels, distinct slot identity & opaque state.
    assert_eq!(rec_a.package_id, rec_b.package_id);
    assert_eq!(rec_a.package_version, rec_b.package_version);
    assert_eq!(rec_a.package_sha256, rec_b.package_sha256);
    assert_eq!(rec_a.bus_layout, rec_b.bus_layout);
    assert_eq!(
        rec_a.automation_lanes[0].lane_id,
        rec_b.automation_lanes[0].lane_id
    );
    assert_ne!(rec_a.slot_id, rec_b.slot_id);
    assert_ne!(rec_a.opaque_state_sha256, rec_b.opaque_state_sha256);

    // Lossless save/reopen of both unavailable siblings.
    let rec_a =
        MissingPackageRecord::parse(&serde_json::to_vec(&rec_a.to_canonical_json()).unwrap())
            .expect("reopen A");
    let rec_b =
        MissingPackageRecord::parse(&serde_json::to_vec(&rec_b.to_canonical_json()).unwrap())
            .expect("reopen B");
    let slot_a_before_bytes = serde_json::to_vec(&rec_a.to_canonical_json()).unwrap();

    // Direct ground-truth references for A and B before relinking either slot.
    let base_velvet =
        ProjectPackage::parse_with_registry(VELVET_BYTES, &registry).expect("parse velvet");
    let render_ref = |rec: &MissingPackageRecord| -> Vec<f32> {
        let saved = base_velvet
            .save_with_state(rec.opaque_state_json.as_bytes())
            .expect("save direct ref");
        let pkg = ProjectPackage::parse_with_registry(&saved, &registry).expect("parse direct ref");
        let lanes: Vec<(u32, &[(u64, f64)])> = rec
            .automation_lanes
            .iter()
            .map(|l| (l.saved_slot, l.points.as_slice()))
            .collect();
        render_automated(&pkg, &lanes, 32)
    };
    let ref_pcm_a = render_ref(&rec_a);
    let ref_pcm_b = render_ref(&rec_b);
    let ref_sha_a = pcm_sha256(&ref_pcm_a);
    let ref_sha_b = pcm_sha256(&ref_pcm_b);
    assert!(rms(&ref_pcm_a) > 1e-2 && rms(&ref_pcm_b) > 1e-2);
    assert_ne!(
        ref_sha_a, ref_sha_b,
        "siblings A and B must render audibly distinct PCM"
    );

    let mut slot_a = MissingPackageSlot::from_record(rec_a.clone());
    let mut slot_b = MissingPackageSlot::from_record(rec_b.clone());

    // 2. Relink Sibling B FIRST (reverse order): must restore B's exact state/routing/PCM
    //    while Sibling A remains Unavailable and bit-for-bit untouched.
    let recovered_b = slot_b
        .relink(VELVET_BYTES, &packs, &registry, engine_version())
        .expect("reverse-order relink of sibling B must succeed");
    assert_eq!(recovered_b.slot_id, "bus-reverb:insert-2");
    assert_eq!(recovered_b.routing, rec_b.routing);
    let lanes_b = extract_bound_lanes(&recovered_b.automation_report);
    let slices_b: Vec<(u32, &[(u64, f64)])> =
        lanes_b.iter().map(|(s, p)| (*s, p.as_slice())).collect();
    let rec_pcm_b = render_automated(&recovered_b.package, &slices_b, 32);
    assert_eq!(pcm_sha256(&rec_pcm_b), ref_sha_b);

    // Sibling A MUST still be Unavailable with byte-identical canonical state/routing/lanes!
    let untouched_a = slot_a
        .record()
        .expect("sibling A must remain Unavailable after sibling B is relinked");
    assert_eq!(
        serde_json::to_vec(&untouched_a.to_canonical_json()).unwrap(),
        slot_a_before_bytes,
        "relinking sibling B must leave sibling A bit-for-bit untouched"
    );

    // 3. Negative controls mid-recovery:
    //    - Wrong package offered to Sibling A fails closed without mutating A.
    //    - Re-relinking already-recovered Sibling B returns AlreadyRecovered without touching A.
    assert!(matches!(
        slot_a.relink(KOTO_BYTES, &packs, &registry, engine_version()),
        Err(MissingPackageError::PackageIdMismatch { .. })
    ));
    assert!(matches!(
        slot_b.relink(VELVET_BYTES, &packs, &registry, engine_version()),
        Err(MissingPackageError::AlreadyRecovered)
    ));
    assert_eq!(
        serde_json::to_vec(&slot_a.record().unwrap().to_canonical_json()).unwrap(),
        slot_a_before_bytes,
        "negative relink attempts must leave untouched sibling A bit-for-bit intact"
    );

    // 4. Now relink Sibling A: must restore A's exact routing/state/PCM bit-for-bit and
    //    remain distinct from Sibling B.
    let recovered_a = slot_a
        .relink(VELVET_BYTES, &packs, &registry, engine_version())
        .expect("subsequent relink of sibling A must succeed");
    assert_eq!(recovered_a.slot_id, "bus-reverb:insert-1");
    assert_eq!(recovered_a.routing, rec_a.routing);
    let lanes_a = extract_bound_lanes(&recovered_a.automation_report);
    let slices_a: Vec<(u32, &[(u64, f64)])> =
        lanes_a.iter().map(|(s, p)| (*s, p.as_slice())).collect();
    let rec_pcm_a = render_automated(&recovered_a.package, &slices_a, 32);
    let max_diff_a = ref_pcm_a
        .iter()
        .zip(&rec_pcm_a)
        .fold(0.0f32, |acc, (&x, &y)| acc.max((x - y).abs()));
    let max_diff_b = ref_pcm_b
        .iter()
        .zip(&rec_pcm_b)
        .fold(0.0f32, |acc, (&x, &y)| acc.max((x - y).abs()));
    assert_eq!(max_diff_a, 0.0);
    assert_eq!(max_diff_b, 0.0);
    assert_eq!(pcm_sha256(&rec_pcm_a), ref_sha_a);
    assert_ne!(pcm_sha256(&rec_pcm_a), pcm_sha256(&rec_pcm_b));

    println!(
        "[#56-verify-dual-siblings] PASS velvet_sha={} record_sha={} | reverse_order=B_then_A | sha_b={ref_sha_b} sha_a={ref_sha_a} | max_diff_a={max_diff_a:.1} max_diff_b={max_diff_b:.1} | sibling_a_preserved_exact=true",
        sha256_hex(VELVET_BYTES),
        sha256_hex(MISSING_RECORD_BYTES)
    );
}
