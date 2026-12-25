//! Offline verification of the proposed `manifold.pack-requirements` v1 manifest (`#52`)
//! for both pilots (`koto-harp`, `velvet-chamber`) plus unavailable-pack, conflicting-version,
//! and unsupported-schema refusal fixtures while leaving strict v1 package readers unchanged.

use std::collections::BTreeMap;
use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::packs::register_official_packs;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::pack_requirements::{
    PackCompatibilityDiagnostic, PackManifestParseError, PackRequirementsManifest, SemVer,
};
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::Value;

const KOTO_PKG: &[u8] = include_bytes!("fixtures/koto-harp.manifold.json");
const VELVET_PKG: &[u8] = include_bytes!("fixtures/velvet-chamber.manifold.json");
const KOTO_REQ: &[u8] = include_bytes!("fixtures/koto-harp.pack-requirements.json");
const VELVET_REQ: &[u8] = include_bytes!("fixtures/velvet-chamber.pack-requirements.json");
const CONFLICT_REQ: &[u8] = include_bytes!("fixtures/pack-requirements-conflict.json");
const UNAVAILABLE_REQ: &[u8] = include_bytes!("fixtures/pack-requirements-unavailable.json");

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn installed_official_packs() -> (SemVer, BTreeMap<String, SemVer>) {
    let ver = SemVer::parse(env!("CARGO_PKG_VERSION")).expect("crate semver");
    let mut map = BTreeMap::new();
    for pack in [
        "manifold-fx",
        "manifold-synth",
        "manifold-spatial",
        "manifold-daw",
        "manifold-compose",
        "manifold-spectral",
        "manifold-sampler",
        "manifold-looper",
        "manifold-tape",
        "manifold-main",
    ] {
        map.insert(pack.to_owned(), ver);
    }
    (ver, map)
}

#[test]
fn both_pilot_pack_manifests_bind_canonical_sha256_and_resolve_cleanly_offline() {
    let registry = full_registry();
    let (engine_ver, available_packs) = installed_official_packs();

    for (name, pkg_bytes, req_bytes, expected_packs, expected_nodes) in [
        (
            "koto-harp",
            KOTO_PKG,
            KOTO_REQ,
            vec!["manifold-fx", "manifold-synth"],
            vec!["manifold/modal-bank", "manifold/plucked-string"],
        ),
        (
            "velvet-chamber",
            VELVET_PKG,
            VELVET_REQ,
            vec!["manifold-fx"],
            vec![
                "manifold/analog-filter",
                "manifold/diffuser",
                "manifold/fdn-tank",
            ],
        ),
    ] {
        let pkg = ProjectPackage::parse_with_registry(pkg_bytes, &registry)
            .expect("strict v1 package still parses unchanged");
        let manifest = PackRequirementsManifest::parse(req_bytes)
            .unwrap_or_else(|e| panic!("manifest parse failed for {name}: {e:?}"));
        assert_eq!(manifest.package_id, pkg.id);
        assert_eq!(manifest.package_version, pkg.version);
        assert_eq!(manifest.package_sha256, sha256_hex(pkg_bytes));

        let report = manifest
            .verify_for_package(pkg_bytes, &pkg, &available_packs, &registry, engine_ver)
            .unwrap_or_else(|d| panic!("manifest verify_for_package failed for {name}: {d:?}"));
        let got_packs: Vec<&str> = report.resolved_packs.keys().map(String::as_str).collect();
        let got_nodes: Vec<&str> = report.resolved_nodes.keys().map(String::as_str).collect();
        assert_eq!(got_packs, expected_packs);
        assert_eq!(got_nodes, expected_nodes);
        eprintln!(
            "pack-requirements PASS ({name}): manifest_sha256={} packs={:?} nodes={:?}",
            sha256_hex(req_bytes),
            report.resolved_packs,
            report.resolved_nodes
        );
    }

    // Strict v1 package reader remains unchanged and rejects inline extension keys
    let mut polluted: Value = serde_json::from_slice(KOTO_PKG).unwrap();
    polluted["packRequirements"] = serde_json::from_slice(KOTO_REQ).unwrap();
    assert!(matches!(
        ProjectPackage::parse_with_registry(&serde_json::to_vec(&polluted).unwrap(), &registry),
        Err(PackageError::Invalid("package format"))
    ));
}

#[test]
fn missing_conflicting_and_unsupported_pack_versions_produce_structured_diagnostics() {
    let registry = full_registry();
    let (engine_ver, available_packs) = installed_official_packs();

    // 1. Unavailable pack + missing node
    let unavail = PackRequirementsManifest::parse(UNAVAILABLE_REQ).expect("parse unavailable");
    let unavail_diags = unavail
        .verify_against(&available_packs, &registry, engine_ver)
        .expect_err("unavailable pack must fail offline resolution");
    assert!(unavail_diags.iter().any(|d| matches!(
        d,
        PackCompatibilityDiagnostic::MissingPack { pack_id, .. } if pack_id == "acme-quantum-reverb"
    )));
    assert!(unavail_diags.iter().any(|d| matches!(
        d,
        PackCompatibilityDiagnostic::MissingNode { type_id, .. } if type_id == "acme/quantum-hall"
    )));

    // 2. Conflicting pack ranges + incompatible pack & node versions
    let conflict = PackRequirementsManifest::parse(CONFLICT_REQ).expect("parse conflict");
    let conflict_diags = conflict
        .verify_against(&available_packs, &registry, engine_ver)
        .expect_err("conflicting pack versions must fail offline resolution");
    assert!(conflict_diags.iter().any(|d| matches!(
        d,
        PackCompatibilityDiagnostic::ConflictingPackConstraints { pack_id, .. } if pack_id == "manifold-fx"
    )));
    assert!(conflict_diags.iter().any(|d| matches!(
        d,
        PackCompatibilityDiagnostic::IncompatiblePackVersion { pack_id, .. } if pack_id == "manifold-fx"
    )));
    assert!(conflict_diags.iter().any(|d| matches!(
        d,
        PackCompatibilityDiagnostic::IncompatibleNodeVersion { type_id, .. } if type_id == "manifold/analog-filter"
    )));

    // 3. Unsupported engine version (simulate older host engine 0.1.0)
    let koto = PackRequirementsManifest::parse(KOTO_REQ).unwrap();
    let old_engine_diags = koto
        .verify_against(&available_packs, &registry, SemVer::parse("0.1.0").unwrap())
        .expect_err("incompatible engine version must fail");
    assert!(
        old_engine_diags
            .iter()
            .any(|d| matches!(d, PackCompatibilityDiagnostic::IncompatibleEngine { .. }))
    );

    // 4. Unsupported manifest schemaVersion 2 rejected at parse time
    let mut future_doc: Value = serde_json::from_slice(KOTO_REQ).unwrap();
    future_doc["schemaVersion"] = Value::from(2);
    assert_eq!(
        PackRequirementsManifest::parse(&serde_json::to_vec(&future_doc).unwrap()),
        Err(PackManifestParseError::UnsupportedSchemaVersion(2))
    );

    // 5. verify_for_package catches tampered package bytes / wrong package & undeclared custom nodes
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_PKG, &registry).unwrap();
    let velvet_manifest = PackRequirementsManifest::parse(VELVET_REQ).unwrap();
    let wrong_pkg_diags = velvet_manifest
        .verify_for_package(KOTO_PKG, &koto_pkg, &available_packs, &registry, engine_ver)
        .expect_err("velvet manifest must fail binding & node coverage on koto-harp package");
    assert!(wrong_pkg_diags.iter().any(|d| matches!(
        d,
        PackCompatibilityDiagnostic::PackageBindingMismatch {
            field: "packageSha256",
            ..
        }
    )));
    assert!(wrong_pkg_diags.iter().any(|d| matches!(
        d,
        PackCompatibilityDiagnostic::UndeclaredCustomNode { type_id }
            if type_id == "manifold/plucked-string"
    )));

    // 6. Identical duplicate pack entries on a missing pack emit ONE MissingPack and ZERO false conflicts
    let mut dup_missing: Value = serde_json::from_slice(UNAVAILABLE_REQ).unwrap();
    let entry = dup_missing["packs"][0].clone();
    dup_missing["packs"].as_array_mut().unwrap().push(entry);
    let dup_manifest =
        PackRequirementsManifest::parse(&serde_json::to_vec(&dup_missing).unwrap()).unwrap();
    let dup_diags = dup_manifest
        .verify_against(&available_packs, &registry, engine_ver)
        .unwrap_err();
    assert_eq!(
        dup_diags
            .iter()
            .filter(|d| matches!(d, PackCompatibilityDiagnostic::MissingPack { .. }))
            .count(),
        1,
        "identical duplicate missing pack must not emit duplicate MissingPack"
    );
    assert!(
        !dup_diags.iter().any(|d| matches!(
            d,
            PackCompatibilityDiagnostic::ConflictingPackConstraints { .. }
        )),
        "identical duplicate ranges must not trigger false ConflictingPackConstraints"
    );

    // 7. Strict SemVer rejects leading signs and leading zeros
    assert!(SemVer::parse("+0.2.46").is_err());
    assert!(SemVer::parse("00.02.046").is_err());
    assert!(SemVer::parse("0.2.46").is_ok());

    eprintln!(
        "pack-requirements refusals PASS: unavailable={} conflict={}",
        sha256_hex(UNAVAILABLE_REQ),
        sha256_hex(CONFLICT_REQ)
    );
}
