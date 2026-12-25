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
