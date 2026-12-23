//! Native control descriptor contract & readback proof (`#57`, built on `#47`).
//!
//! Verifies:
//! 1. Versioned `glass-viola.control-descriptors.json` matches live extraction
//!    from `glass-viola.manifold.json` across continuous, unit-bearing, log-scale,
//!    discrete-choice, and keyboard descriptors.
//! 2. Physical write + live readback parity (`begin_set_path` -> `current_project`
//!    + `host_parameters` normalized round-trip).
//! 3. Stable automation targeting across revisions (`v1 -> v2` reordered/relabeled
//!    controls keep identical `automationId == HOST_SLOT_BASE + hostSlot` and
//!    audibly steer `NativeProcessor::process_io_planar_host_automated`).
//! 4. Fail-closed refusal of unknown control types (both sidecar fixture and
//!    package `presentation.view`), unit/slot/automation mismatches, oversized
//!    payloads, and inline `manifold.package` v1 pollution.

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::packs::register_official_packs;
use manifold_native::parameters::{HOST_SLOT_BASE, HostSurface, TimedAutomation, host_slots};
use manifold_native::project::NativeProject;
use manifold_project_js::control_descriptors::{
    ControlDescriptorError, ControlDescriptorSet, ControlKind, ControlScale, MAX_DESCRIPTOR_BYTES,
};
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::Value;

const GLASS_VIOLA_BYTES: &[u8] = include_bytes!("fixtures/glass-viola.manifold.json");
const VIOLA_DESC_BYTES: &[u8] = include_bytes!("fixtures/glass-viola.control-descriptors.json");
const UNKNOWN_TYPE_BYTES: &[u8] =
    include_bytes!("fixtures/control-descriptors-unknown-type-refusal.json");
const AUTO_V1_BYTES: &[u8] = include_bytes!("fixtures/automation-identity-v1.manifold.json");
const AUTO_V2_BYTES: &[u8] = include_bytes!("fixtures/automation-identity-v2.manifold.json");

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn read_param_value(project_bytes: &[u8], path: &str) -> f64 {
    let doc: Value = serde_json::from_slice(project_bytes).unwrap();
    let ep = doc["endpoints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"].as_str() == Some(path))
        .unwrap();
    let node_id = ep["nodeId"].as_u64().unwrap();
    let param_id = ep["id"].as_u64().unwrap();
    doc["signal"]["initialParameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["nodeId"].as_u64() == Some(node_id) && p["id"].as_u64() == Some(param_id))
        .and_then(|p| p["value"].as_f64())
        .unwrap()
}

fn pcm_sha256(samples: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(samples.len() * 4);
    for &s in samples {
        assert!(s.is_finite());
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    sha256_hex(&bytes)
}

#[test]
fn extract_verify_readback_and_stable_automation_targeting() {
    let registry = full_registry();
    let viola_pkg =
        ProjectPackage::parse_with_registry(GLASS_VIOLA_BYTES, &registry).expect("parse viola");

    // 1. Parse versioned descriptor fixture and verify 100% parity with live package extraction.
    let desc = ControlDescriptorSet::parse(VIOLA_DESC_BYTES).expect("parse viola descriptors");
    let extracted =
        ControlDescriptorSet::from_package(&viola_pkg).expect("extract viola descriptors");
    assert_eq!(desc, extracted);
    desc.verify_against_package(&viola_pkg)
        .expect("descriptors must verify cleanly against live package");
    assert_eq!(desc.controls.len(), 13); // 12 parameters + 1 keyboard widget

    // Canonical JSON round-trip is lossless.
    let rt_bytes = serde_json::to_vec(&desc.to_canonical_json()).unwrap();
    assert_eq!(ControlDescriptorSet::parse(&rt_bytes).unwrap(), desc);

    // Check specific unit / scale / discrete-choice / keyboard descriptors.
    let cutoff = desc.controls.iter().find(|c| c.id == "toneCutoff").unwrap();
    assert_eq!(cutoff.kind, ControlKind::Continuous);
    assert_eq!(cutoff.unit.as_deref(), Some("Hz"));
    assert_eq!(cutoff.scale, ControlScale::Log);
    assert_eq!(
        cutoff.automation_id,
        Some(u64::from(HOST_SLOT_BASE) + u64::from(cutoff.host_slot.unwrap()))
    );

    let geom = desc
        .controls
        .iter()
        .find(|c| c.id == "chamberGeometry")
        .unwrap();
    assert_eq!(geom.kind, ControlKind::DiscreteChoice);
    assert!(geom.discrete);
    assert_eq!(geom.choices.len(), 7);
    assert_eq!(geom.choices[2], "Bell");

    let kbd = desc.controls.iter().find(|c| c.id == "keyboard").unwrap();
    assert_eq!(kbd.kind, ControlKind::Keyboard);
    assert!(kbd.host_slot.is_none() && kbd.automation_id.is_none());

    // 2. Live write & readback parity across continuous unit-bearing, unitless, and discrete controls.
    let viola_proj = NativeProject::parse_with_registry(viola_pkg.state(), &registry).unwrap();
    let viola_slots = host_slots(&viola_proj, HostSurface::Exported);
    let (mut ctrl, mut audio) = viola_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare viola");
    let mut out = [0.0f32; BLOCK_FRAMES * 2];
    for &(path, target_val) in &[
        ("/toneCutoff", 2400.0),
        ("/bowVelocity", 0.82),
        ("/chamberGeometry", 2.0),
    ] {
        ctrl.begin_set_path(path, target_val).expect("set path");
        audio
            .process_io_planar(&[], &mut out, BLOCK_FRAMES, BLOCK_FRAMES, &[])
            .expect("process");
        let _ = ctrl.poll().expect("poll");
        let readback = read_param_value(ctrl.current_project(), path);
        assert!(
            (readback - target_val).abs() < 1e-4,
            "live readback mismatch for {path}: expected {target_val}, got {readback}"
        );
        // Verify normalized round-trip via authoritative HostParameter matches descriptor bounds
        // and is present on the live audio runtime's host_parameters() table.
        let cd = desc
            .controls
            .iter()
            .find(|c| c.path.as_deref() == Some(path))
            .unwrap();
        let hp = viola_slots[&(cd.host_slot.unwrap() as usize)]
            .expect("exported host slot must bind a HostParameter");
        assert!(
            audio.host_parameters().iter().any(|p| p.id == hp.id),
            "live audio host_parameters must include parameter id {} for {path}",
            hp.id
        );
        let norm = hp.to_normalized(target_val as f32).expect("to_normalized");
        let back = f64::from(hp.from_normalized(norm).expect("from_normalized"));
        assert!(
            (back - target_val).abs() < 1e-2,
            "HostParameter normalized round-trip mismatch for {path}: expected {target_val}, got {back}"
        );
    }

    // 3. Stable automation targeting across revisions (`#47` v1 -> v2): reordered and
    //    relabeled `/cutoffHz` and `/wetMix` keep identical `automationId`s and steer PCM.
    let v1_pkg = ProjectPackage::parse_with_registry(AUTO_V1_BYTES, &registry).unwrap();
    let v2_pkg = ProjectPackage::parse_with_registry(AUTO_V2_BYTES, &registry).unwrap();
    let v1_desc = ControlDescriptorSet::from_package(&v1_pkg).unwrap();
    let v2_desc = ControlDescriptorSet::from_package(&v2_pkg).unwrap();

    for path in ["/cutoffHz", "/wetMix", "/outputLevel"] {
        let d1 = v1_desc
            .controls
            .iter()
            .find(|c| c.path.as_deref() == Some(path))
            .unwrap();
        let d2 = v2_desc
            .controls
            .iter()
            .find(|c| c.path.as_deref() == Some(path))
            .unwrap();
        assert_eq!(d1.host_slot, d2.host_slot, "{path} slot must remain stable");
        assert_eq!(
            d1.automation_id, d2.automation_id,
            "{path} automationId must remain stable across label/order revision"
        );
    }

    // Drive `process_io_planar_host_automated` directly from `v2_desc`'s `automation_id`.
    let v2_cutoff = v2_desc
        .controls
        .iter()
        .find(|c| c.path.as_deref() == Some("/cutoffHz"))
        .unwrap();
    let v2_auto_id = v2_cutoff.automation_id.unwrap();
    let v2_proj = NativeProject::parse_with_registry(v2_pkg.state(), &registry).unwrap();
    let v2_slots = host_slots(&v2_proj, HostSurface::Exported);
    let cutoff_hp = v2_slots[&(v2_cutoff.host_slot.unwrap() as usize)].unwrap();

    let render_v2 = |automated: bool| -> Vec<f32> {
        let proj = NativeProject::parse_with_registry(v2_pkg.state(), &registry).unwrap();
        let mut prep = proj
            .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
            .unwrap();
        let mut in_p = vec![0.0f32; BLOCK_FRAMES * 2];
        let mut out_p = vec![0.0f32; BLOCK_FRAMES * 2];
        let mut pcm = Vec::new();
        for b in 0..16 {
            for i in 0..BLOCK_FRAMES {
                let t = (b * BLOCK_FRAMES + i) as f32 / SAMPLE_RATE;
                let s = 0.4 * (std::f32::consts::TAU * 440.0 * t).sin();
                in_p[i] = s;
                in_p[BLOCK_FRAMES + i] = s;
            }
            let auto = if automated && b == 0 {
                vec![TimedAutomation {
                    offset: 0,
                    id: v2_auto_id,
                    normalized: cutoff_hp.to_normalized(260.0).unwrap(),
                }]
            } else {
                Vec::new()
            };
            out_p.fill(0.0);
            prep.processor
                .process_io_planar_host_automated(
                    &in_p,
                    &mut out_p,
                    BLOCK_FRAMES,
                    BLOCK_FRAMES,
                    &[],
                    &auto,
                )
                .unwrap();
            pcm.extend_from_slice(&out_p);
        }
        pcm
    };
    let v2_unauto = render_v2(false);
    let v2_auto = render_v2(true);
    assert_ne!(
        pcm_sha256(&v2_unauto),
        pcm_sha256(&v2_auto),
        "descriptor automationId must audibly steer live DSP on v2"
    );

    println!(
        "[#57] PASS descriptors={} (12 params + 1 keyboard) | readback=3/3 | stable_v1_v2_slots=3/3 | auto_id={v2_auto_id}",
        desc.controls.len()
    );
}

#[test]
fn unknown_type_and_malformed_descriptor_refusals() {
    let registry = full_registry();
    let viola_pkg =
        ProjectPackage::parse_with_registry(GLASS_VIOLA_BYTES, &registry).expect("parse viola");

    // 1. Versioned unknown-type fixture (`"kind": "hologram-dial"`) fails closed.
    assert_eq!(
        ControlDescriptorSet::parse(UNKNOWN_TYPE_BYTES),
        Err(ControlDescriptorError::UnknownControlType(
            "hologram-dial".into()
        ))
    );

    // 2. Unknown `presentation.view[].type` inside a package fails closed on extraction.
    let mut bad_view_pkg = viola_pkg.clone();
    let mut pres = bad_view_pkg.presentation.clone().unwrap();
    pres["view"][0]["type"] = Value::String("radial-plasma".into());
    bad_view_pkg.presentation = Some(pres);
    assert_eq!(
        ControlDescriptorSet::from_package(&bad_view_pkg),
        Err(ControlDescriptorError::UnknownControlType(
            "radial-plasma".into()
        ))
    );

    // 3. Mismatched unit or hostSlot/automationId caught by verify_against_package / parse.
    let mut bad_unit: Value = serde_json::from_slice(VIOLA_DESC_BYTES).unwrap();
    bad_unit["controls"][3]["unit"] = Value::String("ms".into());
    let parsed_bad_unit =
        ControlDescriptorSet::parse(&serde_json::to_vec(&bad_unit).unwrap()).unwrap();
    assert!(matches!(
        parsed_bad_unit.verify_against_package(&viola_pkg),
        Err(ControlDescriptorError::ControlMismatch { field: "unit", .. })
    ));

    let mut bad_auto: Value = serde_json::from_slice(VIOLA_DESC_BYTES).unwrap();
    bad_auto["controls"][0]["automationId"] = serde_json::json!(42);
    assert!(matches!(
        ControlDescriptorSet::parse(&serde_json::to_vec(&bad_auto).unwrap()),
        Err(ControlDescriptorError::Invalid(
            "automationId != HOST_SLOT_BASE + hostSlot"
        ))
    ));

    // 3b. Duplicate hostSlot, untrimmed unit, and broken kind invariants fail closed.
    let mut dup_slot: Value = serde_json::from_slice(VIOLA_DESC_BYTES).unwrap();
    let slot0 = dup_slot["controls"][0]["hostSlot"].clone();
    let auto0 = dup_slot["controls"][0]["automationId"].clone();
    dup_slot["controls"][1]["hostSlot"] = slot0;
    dup_slot["controls"][1]["automationId"] = auto0;
    assert_eq!(
        ControlDescriptorSet::parse(&serde_json::to_vec(&dup_slot).unwrap()),
        Err(ControlDescriptorError::Invalid("duplicate hostSlot"))
    );

    let mut untrimmed_unit: Value = serde_json::from_slice(VIOLA_DESC_BYTES).unwrap();
    untrimmed_unit["controls"][3]["unit"] = Value::String(" Hz ".into());
    assert_eq!(
        ControlDescriptorSet::parse(&serde_json::to_vec(&untrimmed_unit).unwrap()),
        Err(ControlDescriptorError::Invalid("unit"))
    );

    let mut bad_kbd: Value = serde_json::from_slice(VIOLA_DESC_BYTES).unwrap();
    let kbd_idx = bad_kbd["controls"].as_array().unwrap().len() - 1;
    bad_kbd["controls"][kbd_idx]["path"] = Value::String("/keyboard".into());
    assert_eq!(
        ControlDescriptorSet::parse(&serde_json::to_vec(&bad_kbd).unwrap()),
        Err(ControlDescriptorError::Invalid("keyboard invariants"))
    );

    let mut bad_cont: Value = serde_json::from_slice(VIOLA_DESC_BYTES).unwrap();
    bad_cont["controls"][0]["path"] = Value::Null;
    assert_eq!(
        ControlDescriptorSet::parse(&serde_json::to_vec(&bad_cont).unwrap()),
        Err(ControlDescriptorError::Invalid("continuous invariants"))
    );

    // 4. Bounded pre-parse size ceiling + unsupported schemaVersion: 2 + inline v1 pollution.
    assert_eq!(MAX_DESCRIPTOR_BYTES, 16 * 1024 * 1024);
    assert!(matches!(
        ControlDescriptorSet::parse_with_max_bytes(VIOLA_DESC_BYTES, 128),
        Err(ControlDescriptorError::TooLarge { limit: 128, .. })
    ));
    let mut v2: Value = serde_json::from_slice(VIOLA_DESC_BYTES).unwrap();
    v2["schemaVersion"] = Value::from(2);
    assert_eq!(
        ControlDescriptorSet::parse(&serde_json::to_vec(&v2).unwrap()),
        Err(ControlDescriptorError::UnsupportedSchemaVersion(2))
    );
    let mut inline_pkg: Value = serde_json::from_slice(GLASS_VIOLA_BYTES).unwrap();
    inline_pkg["controlDescriptors"] = serde_json::from_slice(VIOLA_DESC_BYTES).unwrap();
    assert!(matches!(
        ProjectPackage::parse_with_registry(&serde_json::to_vec(&inline_pkg).unwrap(), &registry),
        Err(PackageError::Invalid("package format"))
    ));
}

fn render_automated_fx(
    pkg: &ProjectPackage,
    registry: &Arc<NodeRegistry>,
    lanes: &[(u64, f32)],
) -> Vec<f32> {
    let proj = NativeProject::parse_with_registry(pkg.state(), registry).expect("parse proj");
    let mut prep = proj
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare");
    let mut in_p = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut out_p = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut pcm = Vec::with_capacity(24 * BLOCK_FRAMES * 2);
    for b in 0..24 {
        for i in 0..BLOCK_FRAMES {
            let t = (b * BLOCK_FRAMES + i) as f32 / SAMPLE_RATE;
            let s = 0.35 * (std::f32::consts::TAU * 330.0 * t).sin()
                + 0.25 * (std::f32::consts::TAU * 1320.0 * t).sin();
            in_p[i] = s;
            in_p[BLOCK_FRAMES + i] = s;
        }
        let auto: Vec<TimedAutomation> = if b == 0 {
            lanes
                .iter()
                .map(|&(id, normalized)| TimedAutomation {
                    offset: 0,
                    id,
                    normalized,
                })
                .collect()
        } else {
            Vec::new()
        };
        out_p.fill(0.0);
        prep.processor
            .process_io_planar_host_automated(
                &in_p,
                &mut out_p,
                BLOCK_FRAMES,
                BLOCK_FRAMES,
                &[],
                &auto,
            )
            .expect("process");
        pcm.extend_from_slice(&out_p);
    }
    pcm
}

#[test]
fn descriptor_ordering_changes_cannot_retarget_automation_and_duplicate_ids_fail_closed() {
    let registry = full_registry();
    let v1_pkg = ProjectPackage::parse_with_registry(AUTO_V1_BYTES, &registry).expect("parse v1");
    let v1_desc = ControlDescriptorSet::from_package(&v1_pkg).expect("extract v1 descriptors");
    let v1_proj = NativeProject::parse_with_registry(v1_pkg.state(), &registry).unwrap();
    let v1_slots = host_slots(&v1_proj, HostSurface::Exported);

    // 1. Capture saved automation IDs and baseline automated PCM on original order.
    fn lookup<'a>(
        set: &'a ControlDescriptorSet,
        path: &str,
    ) -> &'a manifold_project_js::control_descriptors::ControlDescriptor {
        set.controls
            .iter()
            .find(|c| c.path.as_deref() == Some(path))
            .unwrap_or_else(|| panic!("missing descriptor for {path}"))
    }
    let orig_cutoff = lookup(&v1_desc, "/cutoffHz");
    let orig_wet = lookup(&v1_desc, "/wetMix");
    let cutoff_norm = v1_slots[&(orig_cutoff.host_slot.unwrap() as usize)]
        .unwrap()
        .to_normalized(260.0)
        .unwrap();
    let wet_norm = v1_slots[&(orig_wet.host_slot.unwrap() as usize)]
        .unwrap()
        .to_normalized(0.90)
        .unwrap();
    let saved_lanes = [
        (orig_cutoff.automation_id.unwrap(), cutoff_norm),
        (orig_wet.automation_id.unwrap(), wet_norm),
    ];

    let baseline_unauto = render_automated_fx(&v1_pkg, &registry, &[]);
    let baseline_auto = render_automated_fx(&v1_pkg, &registry, &saved_lanes);
    let sha_unauto = pcm_sha256(&baseline_unauto);
    let sha_auto = pcm_sha256(&baseline_auto);
    assert_ne!(
        sha_unauto, sha_auto,
        "saved automation lanes must audibly alter rendered PCM"
    );

    // 2. Reversing and rotating `presentation.view` inside the package changes descriptor
    //    display order, yet every control keeps identical hostSlot + automationId and
    //    renders bit-exact PCM under saved automation lanes.
    let orig_ids: Vec<String> = v1_desc.controls.iter().map(|c| c.id.clone()).collect();
    for (perm_name, perm_fn) in [
        (
            "reversed",
            (|v: &mut Vec<Value>| v.reverse()) as fn(&mut Vec<Value>),
        ),
        (
            "rotated_2",
            (|v: &mut Vec<Value>| v.rotate_left(2)) as fn(&mut Vec<Value>),
        ),
    ] {
        let mut doc: Value = serde_json::from_slice(AUTO_V1_BYTES).unwrap();
        let view = doc["presentation"]["view"].as_array_mut().unwrap();
        perm_fn(view);
        let perm_pkg =
            ProjectPackage::parse_with_registry(&serde_json::to_vec(&doc).unwrap(), &registry)
                .expect("parse permuted package");
        let perm_desc =
            ControlDescriptorSet::from_package(&perm_pkg).expect("extract permuted descriptors");
        let perm_ids: Vec<String> = perm_desc.controls.iter().map(|c| c.id.clone()).collect();
        assert_ne!(
            perm_ids, orig_ids,
            "{perm_name} must actually change presentation descriptor order"
        );
        for orig_c in &v1_desc.controls {
            let perm_c = perm_desc
                .controls
                .iter()
                .find(|c| c.id == orig_c.id)
                .unwrap();
            assert_eq!(
                perm_c.host_slot, orig_c.host_slot,
                "{perm_name}: hostSlot drifted for {}",
                orig_c.id
            );
            assert_eq!(
                perm_c.automation_id, orig_c.automation_id,
                "{perm_name}: automationId drifted for {}",
                orig_c.id
            );
        }
        let perm_pcm = render_automated_fx(&perm_pkg, &registry, &saved_lanes);
        assert_eq!(
            pcm_sha256(&perm_pcm),
            sha_auto,
            "{perm_name}: saved automation must render bit-exact PCM regardless of view order"
        );
    }

    // 3. Reordering the standalone sidecar `manifold.control-descriptors` JSON (`controls`
    //    reversed & rotated) still verifies cleanly against the unmodified package and
    //    resolves identical automation IDs.
    let mut sidecar_doc = v1_desc.to_canonical_json();
    sidecar_doc["controls"].as_array_mut().unwrap().reverse();
    let rev_sidecar =
        ControlDescriptorSet::parse(&serde_json::to_vec(&sidecar_doc).unwrap()).expect("parse rev");
    rev_sidecar
        .verify_against_package(&v1_pkg)
        .expect("reversed sidecar must verify cleanly against package");
    let sidecar_lanes = [
        (
            lookup(&rev_sidecar, "/cutoffHz").automation_id.unwrap(),
            cutoff_norm,
        ),
        (
            lookup(&rev_sidecar, "/wetMix").automation_id.unwrap(),
            wet_norm,
        ),
    ];
    assert_eq!(sidecar_lanes, saved_lanes);
    let sidecar_pcm = render_automated_fx(&v1_pkg, &registry, &sidecar_lanes);
    assert_eq!(pcm_sha256(&sidecar_pcm), sha_auto);

    // Also confirm reversed Glass Viola sidecar (`VIOLA_DESC_BYTES`) verifies against package.
    let viola_pkg = ProjectPackage::parse_with_registry(GLASS_VIOLA_BYTES, &registry).unwrap();
    let mut viola_sidecar: Value = serde_json::from_slice(VIOLA_DESC_BYTES).unwrap();
    viola_sidecar["controls"].as_array_mut().unwrap().reverse();
    let rev_viola_desc = ControlDescriptorSet::parse(&serde_json::to_vec(&viola_sidecar).unwrap())
        .expect("parse reversed viola sidecar");
    rev_viola_desc
        .verify_against_package(&viola_pkg)
        .expect("reversed viola sidecar must verify cleanly");

    // 4. Negative retargeting check: proving a hypothetical index-based host (using the
    //    control's reversed array index as slot instead of `automation_id`) would mis-route
    //    automation and produce different PCM!
    let rev_cutoff_idx = rev_sidecar
        .controls
        .iter()
        .position(|c| c.path.as_deref() == Some("/cutoffHz"))
        .unwrap() as u64;
    let rev_wet_idx = rev_sidecar
        .controls
        .iter()
        .position(|c| c.path.as_deref() == Some("/wetMix"))
        .unwrap() as u64;
    let buggy_index_lanes = [
        (u64::from(HOST_SLOT_BASE) + rev_cutoff_idx, cutoff_norm),
        (u64::from(HOST_SLOT_BASE) + rev_wet_idx, wet_norm),
    ];
    assert_ne!(buggy_index_lanes, saved_lanes);
    let buggy_pcm = render_automated_fx(&v1_pkg, &registry, &buggy_index_lanes);
    assert_ne!(
        pcm_sha256(&buggy_pcm),
        sha_auto,
        "index-based targeting after reorder would mis-route automation; stable automationId prevents this"
    );

    // 5. Negative controls: duplicate IDs rejected fail-closed in BOTH sidecar parse AND
    //    package `from_package` extraction (including parameter-parameter and parameter-keyboard).
    let mut dup_sidecar: Value = serde_json::from_slice(VIOLA_DESC_BYTES).unwrap();
    let id0 = dup_sidecar["controls"][0]["id"].clone();
    dup_sidecar["controls"][1]["id"] = id0.clone();
    assert_eq!(
        ControlDescriptorSet::parse(&serde_json::to_vec(&dup_sidecar).unwrap()),
        Err(ControlDescriptorError::DuplicateId(
            id0.as_str().unwrap().to_owned()
        ))
    );

    // Duplicate ID colliding between parameter and keyboard widget in sidecar.
    let mut dup_kbd_sidecar: Value = serde_json::from_slice(VIOLA_DESC_BYTES).unwrap();
    let last_idx = dup_kbd_sidecar["controls"].as_array().unwrap().len() - 1;
    dup_kbd_sidecar["controls"][last_idx]["id"] = Value::String("toneCutoff".into());
    assert_eq!(
        ControlDescriptorSet::parse(&serde_json::to_vec(&dup_kbd_sidecar).unwrap()),
        Err(ControlDescriptorError::DuplicateId("toneCutoff".into()))
    );

    // Duplicate ID inside package `presentation.view` fails closed during `from_package`.
    let mut dup_view_pkg = viola_pkg.clone();
    let mut pres = dup_view_pkg.presentation.clone().unwrap();
    let view_id0 = pres["view"][0]["id"].clone();
    pres["view"][1]["id"] = view_id0.clone();
    dup_view_pkg.presentation = Some(pres);
    assert_eq!(
        ControlDescriptorSet::from_package(&dup_view_pkg),
        Err(ControlDescriptorError::DuplicateId(
            view_id0.as_str().unwrap().to_owned()
        ))
    );

    println!(
        "[#57-verify-order-invariance] PASS v1_sha={} viola_desc_sha={} | perms=reversed+rotated+sidecar_rev sha={sha_auto} | neg_index_differs=true | dup_id_refusals=3/3",
        sha256_hex(AUTO_V1_BYTES),
        sha256_hex(VIOLA_DESC_BYTES)
    );
}

#[test]
fn removed_control_and_reused_display_label_reject_stale_automation_binding() {
    use manifold_native::NativeError;
    use manifold_native::parameters::AutomationError;
    use manifold_project_js::automation_identity::{
        AutomationLane, ControlIdentitySnapshot, IdentityMigrationSpec, LaneResolution,
        OrphanReason, reconcile_automation_lanes,
    };

    let registry = full_registry();
    let v1_pkg = ProjectPackage::parse_with_registry(AUTO_V1_BYTES, &registry).expect("parse v1");
    let v1_desc = ControlDescriptorSet::from_package(&v1_pkg).expect("extract v1 desc");
    let v1_res = v1_desc
        .controls
        .iter()
        .find(|c| c.id == "resonance")
        .expect("v1 resonance control");
    assert_eq!(v1_res.label, "Resonance");
    assert_eq!(v1_res.host_slot, Some(3));
    let stale_res_auto_id = v1_res.automation_id.unwrap();
    assert_eq!(stale_res_auto_id, u64::from(HOST_SLOT_BASE) + 3);

    // 1. Construct `v2_reused`: `/resonance` (slot 3) is REMOVED and the newly added `/driveDb`
    //    control (slot 5) reuses the exact display label `"Resonance"`.
    let mut v2_doc: Value = serde_json::from_slice(AUTO_V2_BYTES).expect("parse v2 json");
    let mut reused = false;
    for item in v2_doc["presentation"]["view"].as_array_mut().unwrap() {
        if item["path"].as_str() == Some("/driveDb") {
            item["label"] = Value::String("Resonance".into());
            reused = true;
        }
    }
    assert!(
        reused,
        "must relabel /driveDb to reused display label 'Resonance'"
    );
    let v2_reused_bytes = serde_json::to_vec(&v2_doc).unwrap();
    let v2_pkg =
        ProjectPackage::parse_with_registry(&v2_reused_bytes, &registry).expect("parse v2 reused");
    let v2_desc = ControlDescriptorSet::from_package(&v2_pkg).expect("extract v2 reused desc");

    // Verify old `resonance` ID is gone and new control with reused label `"Resonance"` has
    // distinct ID, path, hostSlot, and automationId.
    assert!(
        !v2_desc.controls.iter().any(|c| c.id == "resonance"),
        "removed control 'resonance' must not appear in v2 descriptors"
    );
    let new_reused = v2_desc
        .controls
        .iter()
        .find(|c| c.label == "Resonance")
        .expect("reused display label 'Resonance' must exist on /driveDb");
    assert_eq!(new_reused.id, "driveDb");
    assert_eq!(new_reused.path.as_deref(), Some("/driveDb"));
    assert_eq!(new_reused.host_slot, Some(5));
    assert_ne!(new_reused.automation_id, v1_res.automation_id);

    // 2. Stale v1 descriptor set MUST fail closed against v2_reused (`verify_against_package`).
    assert!(
        v1_desc.verify_against_package(&v2_pkg).is_err(),
        "stale v1 descriptors referencing removed 'resonance' must fail verify_against_package on v2"
    );

    // 3. Reconciling a saved v1 automation lane for removed `/resonance` against v2_reused
    //    MUST orphan the lane — NEVER bind it to `/driveDb` despite the reused display label!
    let v1_snap = ControlIdentitySnapshot::from_package(&v1_pkg).expect("v1 snapshot");
    let v2_snap = ControlIdentitySnapshot::from_package(&v2_pkg).expect("v2 snapshot");
    let stale_lane = AutomationLane {
        lane_id: "lane-resonance".into(),
        saved_slot: 3,
        saved_path: "/resonance".into(),
        saved_unit: None,
        saved_discrete: false,
        points: vec![(0, 0.25), (1_024, 0.75)],
    };
    let migration = IdentityMigrationSpec {
        renames: std::collections::BTreeMap::new(),
        tombstones: vec!["/resonance".into()].into_iter().collect(),
    };
    let report = reconcile_automation_lanes(&v1_snap, &v2_snap, &migration, &[stale_lane])
        .expect("reconcile stale lane");
    assert_eq!(report.resolutions.len(), 1);
    assert!(
        matches!(
            &report.resolutions[0],
            LaneResolution::Orphaned {
                lane,
                reason: OrphanReason::ControlTombstoned | OrphanReason::SlotReservedUnbound,
            } if lane.lane_id == "lane-resonance" && lane.saved_slot == 3
        ),
        "removed control must resolve to Orphaned even when another control reuses its label, got {:?}",
        report.resolutions[0]
    );

    // 4. Driving live `NativeProcessor::process_io_planar_host_automated` with v1's stale
    //    `automation_id` (`HOST_SLOT_BASE + 3`) MUST fail closed with `UnknownParameter`
    //    (cannot silently retarget `/driveDb`), while `/driveDb`'s own `automation_id`
    //    (`HOST_SLOT_BASE + 5`) and surviving `/cutoffHz` (`HOST_SLOT_BASE + 0`) work cleanly!
    let v2_proj = NativeProject::parse_with_registry(v2_pkg.state(), &registry).unwrap();
    let v2_slots = host_slots(&v2_proj, HostSurface::Exported);
    let mut prep = v2_proj
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .unwrap();
    let in_p = vec![0.25f32; BLOCK_FRAMES * 2];
    let mut out_p = vec![0.0f32; BLOCK_FRAMES * 2];
    let stale_auto = [TimedAutomation {
        offset: 0,
        id: stale_res_auto_id,
        normalized: 0.75,
    }];
    let stale_err = prep
        .processor
        .process_io_planar_host_automated(
            &in_p,
            &mut out_p,
            BLOCK_FRAMES,
            BLOCK_FRAMES,
            &[],
            &stale_auto,
        )
        .expect_err("stale automation_id for removed slot 3 must fail closed on v2");
    assert!(
        matches!(
            stale_err,
            NativeError::Automation(AutomationError::UnknownParameter)
        ),
        "expected AutomationError::UnknownParameter for removed slot 3, got {stale_err:?}"
    );

    // Contrast: real `/driveDb` (`HOST_SLOT_BASE + 5`) and surviving `/cutoffHz` (`HOST_SLOT_BASE + 0`)
    // both succeed and audibly move PCM.
    let drive_norm = v2_slots[&(new_reused.host_slot.unwrap() as usize)]
        .unwrap()
        .to_normalized(18.0)
        .unwrap();
    let v2_cutoff = v2_desc
        .controls
        .iter()
        .find(|c| c.path.as_deref() == Some("/cutoffHz"))
        .unwrap();
    let cutoff_norm = v2_slots[&(v2_cutoff.host_slot.unwrap() as usize)]
        .unwrap()
        .to_normalized(300.0)
        .unwrap();
    let sha_unauto = pcm_sha256(&render_automated_fx(&v2_pkg, &registry, &[]));
    let sha_drive = pcm_sha256(&render_automated_fx(
        &v2_pkg,
        &registry,
        &[(new_reused.automation_id.unwrap(), drive_norm)],
    ));
    let sha_cutoff = pcm_sha256(&render_automated_fx(
        &v2_pkg,
        &registry,
        &[(v2_cutoff.automation_id.unwrap(), cutoff_norm)],
    ));
    assert_ne!(sha_unauto, sha_drive);
    assert_ne!(sha_unauto, sha_cutoff);
    assert_ne!(sha_drive, sha_cutoff);

    println!(
        "[#57-verify-removed-reused] PASS v1_sha={} v2_sha={} | stale_slot=3->Orphaned+UnknownParameter | reused_label='Resonance'->/driveDb(slot=5) distinct_audio=true",
        sha256_hex(AUTO_V1_BYTES),
        sha256_hex(AUTO_V2_BYTES)
    );
}
