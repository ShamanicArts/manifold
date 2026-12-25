//! M1–M3 upstream compatibility tests for portable `manifold.package` v1
//! fixtures (`crates/manifold-project-js/tests/fixtures/compat-m1-m3/`).
//!
//! Verifies:
//! 1. Stable parameter identity, slot-to-path bindings, parameter readback,
//!    bit-exact audio render parity, and lossless save -> re-parse round-trip
//!    across reordered `endpoints`, `controls`, `presentation.view`,
//!    `initialParameters`, `hostBindings`, and `hostAssignments`.
//! 2. Safe fail-closed rejection of duplicate host slot claims.
//! 3. Deterministic missing-pack rejection against an empty/lean `NodeRegistry`
//!    and clean parse + prepare + audio execution when the matching pack
//!    factory (`manifold/plucked-string`) is registered.
//! 4. Pre-execution fail-closed rejection of forward envelope `schemaVersion: 2`,
//!    forward state `schemaVersion: 2`, and corrupted `control.sha256`,
//!    leaving original fixture bytes untouched.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::AudioBlock;
use manifold_native::parameters::{HostSurface, host_slots};
use manifold_native::project::{NativeProject, ProjectError};
use manifold_project_js::package::{PackageError, ProjectPackage};
use sha2::{Digest, Sha256};

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/compat-m1-m3")
        .join(name)
}

fn read_fixture(name: &str) -> (Vec<u8>, String) {
    let bytes = fs::read(fixture_path(name)).expect("fixture must exist");
    let sha = format!("{:x}", Sha256::digest(&bytes));
    (bytes, sha)
}

fn assert_fixture_unchanged(name: &str, expected_sha: &str) {
    let (_, actual_sha) = read_fixture(name);
    assert_eq!(
        actual_sha, expected_sha,
        "fixture {name} bytes must remain untouched"
    );
}

fn slot_path_map(project: &NativeProject) -> BTreeMap<u32, String> {
    let mut map = BTreeMap::new();
    for endpoint in project.parameter_endpoints() {
        if let Some(slot) = project.endpoint_host_slot(&endpoint.path) {
            let prev = map.insert(slot, endpoint.path.clone());
            assert!(prev.is_none(), "duplicate slot {slot} in validated project");
        }
    }
    map
}

fn parameter_readback_by_id(
    processor: &manifold_native::NativeProcessor,
) -> BTreeMap<u64, (u64, u32, f32)> {
    processor
        .host_parameters()
        .iter()
        .zip(processor.current_parameter_values().iter().copied())
        .map(|(param, value)| (param.id, (param.node, param.local_id, value)))
        .collect()
}

fn render_deterministic_stereo(
    processor: &mut manifold_native::NativeProcessor,
    sample_rate: f32,
    frames_per_block: usize,
    blocks: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut all_l = Vec::with_capacity(frames_per_block * blocks);
    let mut all_r = Vec::with_capacity(frames_per_block * blocks);
    let mut in_l = vec![0.0f32; frames_per_block];
    let mut in_r = vec![0.0f32; frames_per_block];
    let mut out_l = vec![0.0f32; frames_per_block];
    let mut out_r = vec![0.0f32; frames_per_block];

    for block in 0..blocks {
        for i in 0..frames_per_block {
            let n = block * frames_per_block + i;
            let t = n as f32 / sample_rate;
            let impulse = if n == 0 { 0.5 } else { 0.0 };
            in_l[i] = impulse + 0.35 * (std::f32::consts::TAU * 330.0 * t).sin();
            in_r[i] = impulse + 0.35 * (std::f32::consts::TAU * 440.0 * t).sin();
        }
        out_l.fill(0.0);
        out_r.fill(0.0);
        processor
            .process(AudioBlock {
                main: Some([&in_l, &in_r]),
                sidechain: None,
                output: [&mut out_l, &mut out_r],
                events: &[],
            })
            .expect("deterministic stereo render must succeed");
        all_l.extend_from_slice(&out_l);
        all_r.extend_from_slice(&out_r);
    }
    (all_l, all_r)
}

#[test]
fn reordered_package_preserves_parameter_identity_bit_exact_audio_and_round_trip() {
    let registry = Arc::new(NodeRegistry::new());
    let (bytes_a, sha_a) = read_fixture("param-identity-v1-a.manifold.json");
    let (bytes_b, sha_b) = read_fixture("param-identity-v1-b-reordered.manifold.json");

    let pkg_a = ProjectPackage::parse_with_registry(&bytes_a, &registry)
        .expect("v1-a must parse on empty/core registry");
    let pkg_b = ProjectPackage::parse_with_registry(&bytes_b, &registry)
        .expect("v1-b-reordered must parse on empty/core registry");

    assert_eq!(pkg_a.id, pkg_b.id);
    assert_eq!(pkg_a.version, pkg_b.version);
    assert_eq!(pkg_a.bundle_sha256, pkg_b.bundle_sha256);

    let proj_a = NativeProject::parse_with_registry(pkg_a.state(), &registry).unwrap();
    let proj_b = NativeProject::parse_with_registry(pkg_b.state(), &registry).unwrap();

    // Canonical slot-to-path identity is identical despite reordered arrays.
    let expected_slots = BTreeMap::from([
        (0u32, "/tone/cutoff".to_string()),
        (1u32, "/tone/resonance".to_string()),
        (2u32, "/output/level".to_string()),
    ]);
    assert_eq!(slot_path_map(&proj_a), expected_slots);
    assert_eq!(slot_path_map(&proj_b), expected_slots);

    // Exported host slot descriptors are identical across both fixtures.
    let exported_a = host_slots(&proj_a, HostSurface::Exported);
    let exported_b = host_slots(&proj_b, HostSurface::Exported);
    assert_eq!(exported_a, exported_b);
    assert_eq!(exported_a.len(), 3);

    // Normalized endpoints and script controls match identically.
    assert_eq!(proj_a.parameter_endpoints(), proj_b.parameter_endpoints());
    assert_eq!(proj_a.controls(), proj_b.controls());

    // Prepare both processors and verify identical parameter readback + bit-exact audio.
    let mut prepared_a = proj_a
        .prepare_with_state_and_registry(48_000.0, 128, &registry)
        .unwrap();
    let mut prepared_b = proj_b
        .prepare_with_state_and_registry(48_000.0, 128, &registry)
        .unwrap();

    assert_eq!(
        parameter_readback_by_id(&prepared_a.processor),
        parameter_readback_by_id(&prepared_b.processor),
    );

    let (left_a, right_a) =
        render_deterministic_stereo(&mut prepared_a.processor, 48_000.0, 128, 4);
    let (left_b, right_b) =
        render_deterministic_stereo(&mut prepared_b.processor, 48_000.0, 128, 4);

    assert!(left_a.iter().all(|s| s.is_finite()));
    assert!(right_a.iter().all(|s| s.is_finite()));
    assert!(
        left_a.iter().any(|s| s.abs() > 1e-4),
        "rendered audio must be non-silent"
    );
    assert_eq!(left_a.len(), left_b.len());
    for (idx, (a, b)) in left_a.iter().zip(left_b.iter()).enumerate() {
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "left sample {idx} differed between v1-a ({a}) and v1-b-reordered ({b})"
        );
    }
    for (idx, (a, b)) in right_a.iter().zip(right_b.iter()).enumerate() {
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "right sample {idx} differed between v1-a ({a}) and v1-b-reordered ({b})"
        );
    }

    // Lossless save -> re-parse round-trip preserves slot identity and readback.
    let saved_state_a = prepared_a.save_state().unwrap();
    let saved_pkg_a = pkg_a.save_with_state(&saved_state_a).unwrap();
    let reopened_pkg_a = ProjectPackage::parse_with_registry(&saved_pkg_a, &registry).unwrap();
    let reopened_proj_a =
        NativeProject::parse_with_registry(reopened_pkg_a.state(), &registry).unwrap();
    assert_eq!(slot_path_map(&reopened_proj_a), expected_slots);
    assert_eq!(
        host_slots(&reopened_proj_a, HostSurface::Exported),
        exported_a
    );

    let saved_state_b = prepared_b.save_state().unwrap();
    let saved_pkg_b = pkg_b.save_with_state(&saved_state_b).unwrap();
    let reopened_pkg_b = ProjectPackage::parse_with_registry(&saved_pkg_b, &registry).unwrap();
    let reopened_proj_b =
        NativeProject::parse_with_registry(reopened_pkg_b.state(), &registry).unwrap();
    assert_eq!(slot_path_map(&reopened_proj_b), expected_slots);
    assert_eq!(
        host_slots(&reopened_proj_b, HostSurface::Exported),
        exported_b
    );

    assert_fixture_unchanged("param-identity-v1-a.manifold.json", &sha_a);
    assert_fixture_unchanged("param-identity-v1-b-reordered.manifold.json", &sha_b);
}

#[test]
fn duplicate_host_slot_claim_fails_closed() {
    let registry = Arc::new(NodeRegistry::new());
    let (bytes, sha) = read_fixture("param-identity-duplicate-slot-invalid.manifold.json");

    let err = ProjectPackage::parse_with_registry(&bytes, &registry)
        .expect_err("duplicate host slot must fail closed");
    match err {
        PackageError::Project(message) => {
            assert!(
                message.contains("host binding target"),
                "expected host binding target error, got: {message}"
            );
        }
        other => panic!("expected PackageError::Project, got: {other:?}"),
    }

    assert_fixture_unchanged("param-identity-duplicate-slot-invalid.manifold.json", &sha);
}

#[test]
fn missing_pack_node_fails_closed_on_lean_registry_and_succeeds_when_registered() {
    let (bytes, sha) = read_fixture("missing-pack-node.manifold.json");
    let empty_registry = Arc::new(NodeRegistry::new());

    // 1. Lean/empty registry refuses the missing pack node deterministically.
    let err = ProjectPackage::parse_with_registry(&bytes, &empty_registry)
        .expect_err("missing pack node must fail closed on lean registry");
    match err {
        PackageError::Project(message) => {
            assert!(
                message.contains("UnsupportedNode(\"manifold/plucked-string\")"),
                "expected UnsupportedNode for manifold/plucked-string, got: {message}"
            );
        }
        other => panic!("expected PackageError::Project, got: {other:?}"),
    }

    // 2. Register ONLY the matching `manifold/plucked-string` pack factory.
    let mut synth_only = NodeRegistry::new();
    let plucked_factory = manifold_native::packs::official_registry()
        .get("manifold/plucked-string")
        .expect("official_registry must include manifold/plucked-string when pack-synth is enabled")
        .clone();
    synth_only
        .register_arc(plucked_factory)
        .expect("registering manifold/plucked-string must succeed");
    let synth_only = Arc::new(synth_only);

    // Parse, verify direct NativeProject refusal on empty registry vs acceptance on synth registry.
    let pkg = ProjectPackage::parse_with_registry(&bytes, &synth_only)
        .expect("missing-pack-node must parse when manifold/plucked-string is registered");
    assert!(matches!(
        NativeProject::parse_with_registry(pkg.state(), &empty_registry),
        Err(ProjectError::UnsupportedNode(ref kind)) if kind == "manifold/plucked-string"
    ));

    let project = NativeProject::parse_with_registry(pkg.state(), &synth_only).unwrap();
    assert_eq!(project.endpoint_host_slot("/string/freq"), Some(0));
    assert_eq!(project.endpoint_host_slot("/string/decay"), Some(1));

    let mut prepared = project
        .prepare_with_state_and_registry(48_000.0, 64, &synth_only)
        .expect("prepare_with_state_and_registry must succeed with registered pack factory");

    let (left, right) = render_deterministic_stereo(&mut prepared.processor, 48_000.0, 64, 2);
    assert!(left.iter().all(|s| s.is_finite()));
    assert!(right.iter().all(|s| s.is_finite()));

    // Save -> re-parse preserves pack requirement (accepted with pack, refused without).
    let saved_state = prepared.save_state().unwrap();
    let saved_pkg = pkg.save_with_state(&saved_state).unwrap();
    assert!(ProjectPackage::parse_with_registry(&saved_pkg, &empty_registry).is_err());
    assert!(ProjectPackage::parse_with_registry(&saved_pkg, &synth_only).is_ok());

    assert_fixture_unchanged("missing-pack-node.manifold.json", &sha);
}

#[test]
fn unsupported_schema_versions_and_corrupted_bundle_hash_fail_closed_before_execution() {
    let registry = Arc::new(NodeRegistry::new());

    // 1. Forward package envelope schemaVersion: 2 -> PackageError::Invalid("package format").
    let (pkg_v2_bytes, pkg_v2_sha) = read_fixture("unsupported-package-schema-v2.manifold.json");
    let pkg_v2_err = ProjectPackage::parse_with_registry(&pkg_v2_bytes, &registry)
        .expect_err("schemaVersion 2 package envelope must be refused");
    assert!(
        matches!(pkg_v2_err, PackageError::Invalid("package format")),
        "expected PackageError::Invalid(\"package format\"), got: {pkg_v2_err:?}"
    );
    assert_fixture_unchanged("unsupported-package-schema-v2.manifold.json", &pkg_v2_sha);

    // 2. Forward project state schemaVersion: 2 -> PackageError::Project("Invalid(\"project version\")").
    let (state_v2_bytes, state_v2_sha) = read_fixture("unsupported-state-schema-v2.manifold.json");
    let state_v2_err = ProjectPackage::parse_with_registry(&state_v2_bytes, &registry)
        .expect_err("state.schemaVersion 2 must be refused");
    match state_v2_err {
        PackageError::Project(message) => {
            assert!(
                message.contains("project version"),
                "expected project version error, got: {message}"
            );
        }
        other => panic!("expected PackageError::Project, got: {other:?}"),
    }
    assert_fixture_unchanged("unsupported-state-schema-v2.manifold.json", &state_v2_sha);

    // 3. Corrupted control.sha256 -> PackageError::BundleHash (before state parse or JS compile).
    let (bad_hash_bytes, bad_hash_sha) = read_fixture("corrupted-bundle-hash.manifold.json");
    let bad_hash_err = ProjectPackage::parse_with_registry(&bad_hash_bytes, &registry)
        .expect_err("corrupted control.sha256 must fail closed");
    assert!(
        matches!(bad_hash_err, PackageError::BundleHash),
        "expected PackageError::BundleHash, got: {bad_hash_err:?}"
    );
    assert_fixture_unchanged("corrupted-bundle-hash.manifold.json", &bad_hash_sha);
}
