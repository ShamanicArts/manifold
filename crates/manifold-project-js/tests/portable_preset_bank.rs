//! Portable preset bank schema verification (`#53`) covering both pilots
//! (`koto-harp`, `velvet-chamber`), semantic control IDs, units, bounds,
//! `#47`-aligned rename/tombstone migrations, canonical round-trip, audio parity
//! against inline package presets, and per-entry fault isolation.

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::packs::register_official_packs;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::package::{PackageError, ProjectPackage};
use manifold_project_js::preset_bank::{
    BankCompatibilityDiagnostic, PresetBank, PresetBankParseError, PresetEntryDiagnostic,
};
use serde_json::Value;

const KOTO_PKG: &[u8] = include_bytes!("fixtures/koto-harp.manifold.json");
const VELVET_PKG: &[u8] = include_bytes!("fixtures/velvet-chamber.manifold.json");
const KOTO_BANK: &[u8] = include_bytes!("fixtures/koto-harp.preset-bank.json");
const VELVET_BANK: &[u8] = include_bytes!("fixtures/velvet-chamber.preset-bank.json");
const FAULT_BANK: &[u8] = include_bytes!("fixtures/preset-bank-fault-isolation.json");

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

#[test]
fn canonical_pilot_banks_round_trip_validate_and_match_inline_audio_bit_for_bit() {
    let registry = full_registry();

    for (name, pkg_bytes, bank_bytes, expected_count) in [
        ("koto-harp", KOTO_PKG, KOTO_BANK, 2usize),
        ("velvet-chamber", VELVET_PKG, VELVET_BANK, 2usize),
    ] {
        let pkg = ProjectPackage::parse_with_registry(pkg_bytes, &registry).unwrap();
        let bank = PresetBank::parse(bank_bytes)
            .unwrap_or_else(|e| panic!("bank parse failed for {name}: {e:?}"));
        assert_eq!(bank.device_id, pkg.id);

        // Canonical JSON round-trip preserves exact structure
        let canonical = bank.to_canonical_json();
        let reparsed = PresetBank::parse(&canonical).expect("reparse canonical bank");
        assert_eq!(reparsed, bank);

        let outcome = bank.validate_against_package(&pkg);
        assert!(
            outcome.bank_diagnostics.is_empty(),
            "canonical bank for {name} must match device & version: {:?}",
            outcome.bank_diagnostics
        );
        assert!(
            outcome.isolated.is_empty(),
            "canonical bank for {name} must have zero isolated failures: {:?}",
            outcome.isolated
        );
        assert_eq!(outcome.accepted.len(), expected_count);
        eprintln!(
            "preset-bank round-trip PASS ({name}): bank_sha256={} accepted={}",
            sha256_hex(bank_bytes),
            outcome.accepted.len()
        );
    }

    // Apply Bronze Temple Bell from portable bank vs inline package preset and assert bit-exact audio
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_PKG, &registry).unwrap();
    let koto_bank = PresetBank::parse(KOTO_BANK).unwrap();
    let outcome = koto_bank.validate_against_package(&koto_pkg);
    let bank_bell = outcome
        .accepted
        .iter()
        .find(|p| p.name == "Bronze Temple Bell")
        .expect("Bronze Temple Bell in portable bank");

    let doc: Value = serde_json::from_slice(koto_pkg.state()).unwrap();
    let midi_node = doc["signal"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["type"] == "midi-input")
        .and_then(|n| n["id"].as_u64())
        .unwrap();
    let inline_bell = doc["presets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "Bronze Temple Bell")
        .unwrap()["values"]
        .as_object()
        .unwrap();

    let render_with_map = |pairs: Vec<(String, f64)>| -> String {
        let (mut ctrl, mut audio) = koto_pkg.prepare_native(48_000.0, 128).unwrap();
        let mut scratch = vec![0.0f32; 256];
        for (path, val) in pairs {
            ctrl.begin_set_path(&path, val).unwrap();
            audio
                .process_io_planar(&[], &mut scratch, 128, 128, &[])
                .unwrap();
            let _ = ctrl.poll().unwrap();
        }
        audio.reset_processing();
        let mut bytes = Vec::new();
        for blk in 0..64 {
            let events = if blk == 0 {
                vec![TimedEvent {
                    offset: 0,
                    node: midi_node,
                    kind: EventKind::NoteOn {
                        channel: 0,
                        note: 60,
                        velocity: 110,
                    },
                }]
            } else {
                Vec::new()
            };
            scratch.fill(0.0);
            audio
                .process_io_planar(&[], &mut scratch, 128, 128, &events)
                .unwrap();
            for &s in &scratch {
                let c = if s == 0.0 { 0.0f32 } else { s };
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        sha256_hex(&bytes)
    };

    let sha_bank = render_with_map(
        bank_bell
            .resolved_values
            .iter()
            .map(|(k, &v)| (k.clone(), v))
            .collect(),
    );
    let sha_inline = render_with_map(
        inline_bell
            .iter()
            .map(|(k, v)| (k.clone(), v.as_f64().unwrap()))
            .collect(),
    );
    assert_eq!(
        sha_bank, sha_inline,
        "portable bank preset must render bit-for-bit identical audio to inline preset"
    );
}

#[test]
fn fault_isolation_admits_valid_and_migrated_presets_while_quarantining_invalid_entries() {
    let registry = full_registry();
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_PKG, &registry).unwrap();
    let fault_sha_before = sha256_hex(FAULT_BANK);
    let bank = PresetBank::parse(FAULT_BANK).expect("fault-isolation fixture parses as v1 bank");

    let outcome = bank.validate_against_package(&koto_pkg);
    assert_eq!(
        outcome.accepted.len(),
        2,
        "two valid entries must be admitted"
    );
    assert_eq!(
        outcome.isolated.len(),
        4,
        "four invalid entries must be isolated"
    );

    // Migrated entry cleanly remaps /stringDecay -> /decay
    let migrated = outcome
        .accepted
        .iter()
        .find(|p| p.id == "valid-migrated")
        .expect("migrated entry admitted");
    assert_eq!(migrated.resolved_values.get("/decay"), Some(&3.5));
    assert_eq!(
        migrated.applied_migrations,
        vec![("/stringDecay".to_owned(), "/decay".to_owned())]
    );

    // Every bad entry is isolated with exact structured diagnostics
    let has_diag = |id: &str, pred: &dyn Fn(&PresetEntryDiagnostic) -> bool| {
        outcome
            .isolated
            .iter()
            .find(|f| f.id == id)
            .is_some_and(|f| f.diagnostics.iter().any(pred))
    };
    assert!(has_diag("dup-name-entry", &|d| matches!(
        d,
        PresetEntryDiagnostic::DuplicatePresetName { name } if name == "Valid Clean"
    )));
    assert!(has_diag("out-of-range-entry", &|d| matches!(
        d,
        PresetEntryDiagnostic::OutOfRangeValue { control_id, .. } if control_id == "/decay"
    )));
    assert!(has_diag("unit-mismatch-entry", &|d| matches!(
        d,
        PresetEntryDiagnostic::UnitMismatch { control_id, .. } if control_id == "/toneCutoff"
    )));
    assert!(has_diag("unknown-and-tombstoned", &|d| matches!(
        d,
        PresetEntryDiagnostic::UnknownEndpoint { control_id } if control_id == "/doesNotExist"
    )));
    assert!(has_diag("unknown-and-tombstoned", &|d| matches!(
        d,
        PresetEntryDiagnostic::TombstonedControl { control_id } if control_id == "/legacyWarmth"
    )));

    // Unsupported future schemaVersion 2 is rejected without mutating original bytes
    let mut future: Value = serde_json::from_slice(FAULT_BANK).unwrap();
    future["schemaVersion"] = Value::from(2);
    assert_eq!(
        PresetBank::parse(&serde_json::to_vec(&future).unwrap()),
        Err(PresetBankParseError::UnsupportedSchemaVersion(2))
    );
    assert_eq!(sha256_hex(FAULT_BANK), fault_sha_before);

    // Strict manifold.package v1 reader stays unchanged and rejects inline presetBank key
    let mut polluted: Value = serde_json::from_slice(KOTO_PKG).unwrap();
    polluted["presetBank"] = serde_json::from_slice(KOTO_BANK).unwrap();
    assert!(matches!(
        ProjectPackage::parse_with_registry(&serde_json::to_vec(&polluted).unwrap(), &registry),
        Err(PackageError::Invalid("package format"))
    ));

    // P0 #1 regressions:
    // a) Wrong deviceId & incompatible deviceVersionRange admit ZERO presets
    let velvet_bank = PresetBank::parse(VELVET_BANK).unwrap();
    let wrong_device = velvet_bank.validate_against_package(&koto_pkg);
    assert!(wrong_device.accepted.is_empty());
    assert!(
        wrong_device
            .bank_diagnostics
            .iter()
            .any(|d| matches!(d, BankCompatibilityDiagnostic::DeviceIdMismatch { .. }))
    );

    let mut future_dev_doc: Value = serde_json::from_slice(KOTO_BANK).unwrap();
    future_dev_doc["deviceVersionRange"] = Value::from("^2.0.0");
    let future_dev_bank = PresetBank::parse(&serde_json::to_vec(&future_dev_doc).unwrap()).unwrap();
    let wrong_ver = future_dev_bank.validate_against_package(&koto_pkg);
    assert!(wrong_ver.accepted.is_empty());
    assert!(wrong_ver.bank_diagnostics.iter().any(|d| matches!(
        d,
        BankCompatibilityDiagnostic::DeviceVersionIncompatible { .. }
    )));

    // b) Rename collision, unitless+unit mismatch, unit:null on Hz, multi-hop rename to tombstone, non-discrete
    let mut edge_doc: Value = serde_json::from_slice(KOTO_BANK).unwrap();
    edge_doc["migrations"] = serde_json::json!([
        { "kind": "rename", "from": "/hop1", "to": "/hop2" },
        { "kind": "rename", "from": "/hop2", "to": "/decay" },
        { "kind": "rename", "from": "/deadAlias", "to": "/legacyWarmth" },
        { "kind": "tombstone", "id": "/legacyWarmth" }
    ]);
    edge_doc["presets"] = serde_json::json!([
        {
            "id": "multihop-ok",
            "name": "Multi-hop Valid",
            "values": { "/hop1": { "value": 2.5, "unit": "s" } }
        },
        {
            "id": "rename-collision",
            "name": "Collision",
            "values": {
                "/hop1": { "value": 3.0, "unit": "s" },
                "/decay": { "value": 1.0, "unit": "s" }
            }
        },
        {
            "id": "unit-on-unitless",
            "name": "Unit On Unitless",
            "values": { "/outputLevel": { "value": 0.5, "unit": "ms" } }
        },
        {
            "id": "null-unit-on-hz",
            "name": "Null Unit On Hz",
            "values": { "/toneCutoff": { "value": 1000.0, "unit": null } }
        },
        {
            "id": "rename-to-tombstone",
            "name": "Rename To Tombstone",
            "values": { "/deadAlias": { "value": 0.5, "unit": null } }
        },
        {
            "id": "fractional-discrete",
            "name": "Fractional Discrete",
            "values": { "/bodyGeometry": { "value": 1.5, "unit": null } }
        }
    ]);
    let edge_bank = PresetBank::parse(&serde_json::to_vec(&edge_doc).unwrap()).unwrap();
    let edge_out = edge_bank.validate_against_package(&koto_pkg);
    assert_eq!(edge_out.accepted.len(), 1);
    assert_eq!(
        edge_out.accepted[0].resolved_values.get("/decay"),
        Some(&2.5)
    );
    assert_eq!(edge_out.isolated.len(), 5);
    let edge_has = |id: &str, pred: &dyn Fn(&PresetEntryDiagnostic) -> bool| {
        edge_out
            .isolated
            .iter()
            .find(|f| f.id == id)
            .is_some_and(|f| f.diagnostics.iter().any(pred))
    };
    assert!(edge_has("rename-collision", &|d| matches!(
        d,
        PresetEntryDiagnostic::MigrationCollision { control_id } if control_id == "/decay"
    )));
    assert!(edge_has("unit-on-unitless", &|d| matches!(
        d,
        PresetEntryDiagnostic::UnitMismatch { control_id, .. } if control_id == "/outputLevel"
    )));
    assert!(edge_has("null-unit-on-hz", &|d| matches!(
        d,
        PresetEntryDiagnostic::UnitMismatch { control_id, .. } if control_id == "/toneCutoff"
    )));
    assert!(edge_has("rename-to-tombstone", &|d| matches!(
        d,
        PresetEntryDiagnostic::TombstonedControl { control_id } if control_id == "/legacyWarmth"
    )));
    assert!(edge_has("fractional-discrete", &|d| matches!(
        d,
        PresetEntryDiagnostic::NonDiscreteValue { control_id, .. } if control_id == "/bodyGeometry"
    )));

    // c) Parse-time strictness: reject typo keys and cyclic migrations
    let mut typo_doc: Value = serde_json::from_slice(KOTO_BANK).unwrap();
    typo_doc["controls"][0]["unite"] = Value::from("s");
    assert!(matches!(
        PresetBank::parse(&serde_json::to_vec(&typo_doc).unwrap()),
        Err(PresetBankParseError::InvalidField("controls[] keys"))
    ));
    let mut cycle_doc: Value = serde_json::from_slice(KOTO_BANK).unwrap();
    cycle_doc["migrations"] = serde_json::json!([
        { "kind": "rename", "from": "/a", "to": "/b" },
        { "kind": "rename", "from": "/b", "to": "/a" }
    ]);
    assert!(matches!(
        PresetBank::parse(&serde_json::to_vec(&cycle_doc).unwrap()),
        Err(PresetBankParseError::InvalidMigration(_))
    ));

    eprintln!(
        "preset-bank fault-isolation PASS: fixture={fault_sha_before} accepted={} isolated={}",
        outcome.accepted.len(),
        outcome.isolated.len()
    );
}
