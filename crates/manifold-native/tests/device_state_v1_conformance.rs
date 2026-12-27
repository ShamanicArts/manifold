//! Cross-runtime Layer 1 (`device-and-state-v1`) conformance test suite.
//!
//! Runs every positive and refusal fixture in `tests/fixtures/device-and-state-v1/`
//! against `manifold_native::device_state_v1` and verifies exact byte/digest parity
//! with `index.json` (shared identically with `web/tests/device-state-v1-conformance.test.js`).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use manifold_native::device_state_v1::{
    AssetRef, AssetResolver, DeviceContainer, DeviceKind, DeviceStateError, DeviceStateErrorCode,
    MemoryAssetResolver, Mfr1Resource, OpenPolicy, PlaceholderNode, StateSnapshot,
    collect_liveness_digests, decode_mfr1, decode_store_zip, encode_mfr1, encode_store_zip,
};
use manifold_node::{CustomNode, CustomProcessCtx, MAX_CUSTOM_PORTS, NodeRegistry, SignalKind};
use serde_json::Value;

fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/device-and-state-v1")
        .canonicalize()
        .expect("tests/fixtures/device-and-state-v1 must exist")
}

fn load_index() -> Value {
    let raw = fs::read_to_string(fixtures_dir().join("index.json")).unwrap();
    serde_json::from_str(&raw).unwrap()
}

fn load_tier3_resolver() -> MemoryAssetResolver {
    let mut resolver = MemoryAssetResolver::new();
    let dir = fixtures_dir().join("tier3-library");
    for entry in fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) == Some("mfr1") {
            let bytes = fs::read(&path).unwrap();
            resolver.insert_mfr1_bytes(bytes).unwrap();
        }
    }
    resolver
}

#[test]
fn positive_fixtures_and_digests_match_index() {
    let dir = fixtures_dir();
    let index = load_index();
    let digests = &index["digests"];

    // 1. minimal-effect.mfdevice + minimal-effect.mfstate.json (byte-exact canonical JSON)
    let eff_bytes = fs::read(dir.join("positive/minimal-effect.mfdevice")).unwrap();
    let eff = DeviceContainer::from_zip_bytes(&eff_bytes, Some(DeviceKind::Effect)).unwrap();
    assert_eq!(
        eff.manifest.device_id,
        "arts.shamanic.fixture.minimal-effect"
    );
    assert_eq!(eff.manifest.kind, DeviceKind::Effect);
    assert_eq!(
        eff.manifest.graph_sha256,
        digests["effectGraphSha256"].as_str().unwrap()
    );
    assert!(
        eff.source_in_sync(),
        "sourceSha256 should match graphDerivedFromSourceSha256"
    );

    let eff_rt = eff.to_zip_bytes().unwrap();
    assert_eq!(
        eff_rt, eff_bytes,
        "canonical ZIP round-trip must be byte-exact"
    );

    let eff_state_raw =
        fs::read_to_string(dir.join("positive/minimal-effect.mfstate.json")).unwrap();
    let eff_state = StateSnapshot::from_json_str(&eff_state_raw).unwrap();
    eff_state
        .validate_for_device(&eff.manifest.device_id, true)
        .unwrap();
    assert_eq!(eff_state.parameters.get("/gain/gain").copied(), Some(0.5));
    assert_eq!(
        eff_state.to_json_string().unwrap(),
        eff_state_raw,
        "Rust canonical state JSON must match JS-generated fixture byte-for-byte"
    );

    // 2. poly-instrument-with-wavetable.mfdevice + MFR1 -0.0 -> +0.0 canonicalization
    let poly_bytes =
        fs::read(dir.join("positive/poly-instrument-with-wavetable.mfdevice")).unwrap();
    let poly = DeviceContainer::from_zip_bytes(&poly_bytes, Some(DeviceKind::Instrument)).unwrap();
    assert_eq!(poly.manifest.kind, DeviceKind::Instrument);
    assert!(poly.source_in_sync());
    let wt_digest = digests["wavetableMfr1"].as_str().unwrap();
    let wt_bytes = poly
        .embedded_asset(wt_digest)
        .expect("wavetable asset embedded");
    let wt_res = decode_mfr1(wt_bytes).unwrap();
    assert_eq!(wt_res.kind, 7);
    assert_eq!(wt_res.meta, vec![1.0, 8.0]);
    assert_eq!(wt_res.data.len(), 8);

    let neg_zero_mfr1 = encode_mfr1(&Mfr1Resource {
        kind: 7,
        meta: vec![1.0, 8.0],
        data: vec![-0.0, 0.5, 1.0, 0.5, 0.0, -0.5, -1.0, -0.5],
    })
    .unwrap();
    assert_eq!(neg_zero_mfr1.sha256_hex(), wt_digest);

    // 3. shared-asset-dedup.mfstate + shared Arc<[u8]> backing buffer
    let dedup_bytes = fs::read(dir.join("positive/shared-asset-dedup.mfstate")).unwrap();
    let (dedup_state, dedup_assets) = StateSnapshot::from_zip_bytes(&dedup_bytes).unwrap();
    assert_eq!(dedup_state.resources.len(), 2);
    assert_eq!(
        dedup_assets.len(),
        1,
        "shared digest stored once in archive"
    );
    let resolved = dedup_state
        .resolve_assets(OpenPolicy::Strict, &[&dedup_assets as &dyn AssetResolver])
        .unwrap();
    assert_eq!(resolved.resolved.len(), 2);
    assert!(resolved.missing.is_empty());
    assert!(
        Arc::ptr_eq(&resolved.resolved[0].bytes, &resolved.resolved[1].bytes),
        "duplicate references to same digest must share one Arc<[u8]> allocation"
    );

    // 4. extensions-roundtrip.mfstate.json — byte-for-byte preservation
    let ext_raw =
        fs::read_to_string(dir.join("positive/extensions-roundtrip.mfstate.json")).unwrap();
    let ext_state = StateSnapshot::from_json_str(&ext_raw).unwrap();
    let ext_out = ext_state.to_json_string().unwrap();
    assert_eq!(
        ext_out, ext_raw,
        "extensions-roundtrip.mfstate.json must round-trip byte-for-byte in Rust"
    );

    // 5. relocatable-tier3-asset.mfstate.json
    let t3_raw =
        fs::read_to_string(dir.join("positive/relocatable-tier3-asset.mfstate.json")).unwrap();
    let t3_state = StateSnapshot::from_json_str(&t3_raw).unwrap();
    assert_eq!(t3_state.to_json_string().unwrap(), t3_raw);
    let tier3 = load_tier3_resolver();
    let t3_res = t3_state
        .resolve_assets(OpenPolicy::Strict, &[&tier3 as &dyn AssetResolver])
        .unwrap();
    assert_eq!(t3_res.resolved.len(), 1);
    assert_eq!(
        t3_res.resolved[0].digest,
        digests["tier3PcmMfr1"].as_str().unwrap()
    );

    // 6. retained-extension-assets.mfstate — open -> re-bundle -> reopen Strict byte-exact
    let ret_bytes = fs::read(dir.join("positive/retained-extension-assets.mfstate")).unwrap();
    let (ret_state, ret_assets) = StateSnapshot::from_zip_bytes(&ret_bytes).unwrap();
    let liveness = collect_liveness_digests(&ret_state);
    assert!(liveness.contains(digests["morphBankMfr1"].as_str().unwrap()));
    assert!(liveness.contains(digests["retainedTakeMfr1"].as_str().unwrap()));
    assert_eq!(liveness.len(), 2);

    let rebundled = ret_state
        .to_zip_bytes(&[&ret_assets as &dyn AssetResolver])
        .unwrap();
    assert_eq!(
        rebundled, ret_bytes,
        "open -> to_zip_bytes must preserve every liveness-root asset byte-for-byte"
    );
    let (reopened_state, reopened_assets) = StateSnapshot::from_zip_bytes(&rebundled).unwrap();
    let reopened_res = reopened_state
        .resolve_assets(
            OpenPolicy::Strict,
            &[&reopened_assets as &dyn AssetResolver],
        )
        .unwrap();
    assert!(reopened_res.missing.is_empty());
    assert_eq!(reopened_res.resolved.len(), 2);
}

#[test]
fn refusal_fixtures_fail_with_exact_canonical_error_codes() {
    let dir = fixtures_dir();
    let index = load_index();
    let refusals = index["refusals"].as_object().unwrap();

    let assert_code = |path: &str, err: DeviceStateError| {
        let expected = refusals[path].as_str().unwrap();
        assert_eq!(
            err.code().as_str(),
            expected,
            "fixture {path}: expected code {expected}, got {:?} ({err})",
            err.code()
        );
    };

    let b1 = fs::read(dir.join("refusal/bad-zip-deflate.mfdevice")).unwrap();
    assert_code(
        "refusal/bad-zip-deflate.mfdevice",
        decode_store_zip(&b1).unwrap_err(),
    );

    let b2 = fs::read(dir.join("refusal/bad-zip-traversal.mfdevice")).unwrap();
    assert_code(
        "refusal/bad-zip-traversal.mfdevice",
        decode_store_zip(&b2).unwrap_err(),
    );

    let b3 = fs::read(dir.join("refusal/bad-zip-duplicate.mfdevice")).unwrap();
    assert_code(
        "refusal/bad-zip-duplicate.mfdevice",
        decode_store_zip(&b3).unwrap_err(),
    );

    let r4 = fs::read_to_string(dir.join("refusal/bad-mfr1-digest-mismatch.mfstate.json")).unwrap();
    assert_code(
        "refusal/bad-mfr1-digest-mismatch.mfstate.json",
        StateSnapshot::from_json_str(&r4).unwrap_err(),
    );

    let b5 = fs::read(dir.join("refusal/bad-mfr1-nonfinite.mfr1")).unwrap();
    assert_code(
        "refusal/bad-mfr1-nonfinite.mfr1",
        decode_mfr1(&b5).unwrap_err(),
    );

    let r6 = fs::read_to_string(dir.join("refusal/bad-dangling-asset-ref.mfstate.json")).unwrap();
    let s6 = StateSnapshot::from_json_str(&r6).unwrap();
    let empty = MemoryAssetResolver::new();
    let err6 = s6
        .resolve_assets(OpenPolicy::Strict, &[&empty as &dyn AssetResolver])
        .unwrap_err();
    assert_eq!(err6.missing_assets().len(), 1);
    assert_code("refusal/bad-dangling-asset-ref.mfstate.json", err6);

    let rec = s6
        .resolve_assets(OpenPolicy::Recoverable, &[&empty as &dyn AssetResolver])
        .unwrap();
    assert_eq!(rec.missing.len(), 1);
    assert_eq!(
        rec.missing[0].hint.as_deref(),
        Some("missing/never-existed.mfr1")
    );

    let r7 = fs::read_to_string(dir.join("refusal/bad-device-id-mismatch.mfstate.json")).unwrap();
    let s7 = StateSnapshot::from_json_str(&r7).unwrap();
    assert_code(
        "refusal/bad-device-id-mismatch.mfstate.json",
        s7.validate_for_device("arts.shamanic.fixture.minimal-effect", true)
            .unwrap_err(),
    );
    s7.validate_for_device("arts.shamanic.fixture.minimal-effect", false)
        .unwrap();

    let b8 = fs::read(dir.join("refusal/bad-kind-mismatch.mfdevice")).unwrap();
    assert_code(
        "refusal/bad-kind-mismatch.mfdevice",
        DeviceContainer::from_zip_bytes(&b8, Some(DeviceKind::Effect)).unwrap_err(),
    );
}

#[test]
fn adversarial_hardening_zip_schema_unknown_keys_and_resolver_fallback() {
    // H1: Overlapping ZIP entry bomb is refused with INVALID_FORMAT
    let mut valid_zip = encode_store_zip(&[
        ("a.txt", b"hello-world".as_slice()),
        ("b.txt", b"second-entry".as_slice()),
    ])
    .unwrap();
    // Corrupt second central-directory entry's local_offset to 0 (overlapping entry 0)
    let eocd_pos = valid_zip.len() - 22;
    let cd_offset =
        u32::from_le_bytes(valid_zip[eocd_pos + 16..eocd_pos + 20].try_into().unwrap()) as usize;
    let second_cd = cd_offset + 46 + "a.txt".len();
    valid_zip[second_cd + 42..second_cd + 46].copy_from_slice(&0u32.to_le_bytes());
    let overlap_err = decode_store_zip(&valid_zip).unwrap_err();
    assert_eq!(overlap_err.code(), DeviceStateErrorCode::InvalidFormat);

    // M1: Directory entry (`source/`) rejected with INVALID_ENTRY_PATH
    let dir_err = encode_store_zip(&[("source/", b"".as_slice())]).unwrap_err();
    assert_eq!(dir_err.code(), DeviceStateErrorCode::InvalidEntryPath);

    // M1: CRC mismatch returns DIGEST_MISMATCH
    let mut bad_crc_zip = encode_store_zip(&[("a.txt", b"hello".as_slice())]).unwrap();
    let payload_offset = 30 + "a.txt".len();
    bad_crc_zip[payload_offset] ^= 0xff;
    let crc_err = decode_store_zip(&bad_crc_zip).unwrap_err();
    assert_eq!(crc_err.code(), DeviceStateErrorCode::DigestMismatch);

    // H2 + H3 + M2: Float integers (`1.0`, `0.0`, `7e0`), `-0.0` / `1450.0` canonical formatting,
    // nested unknown fields & top-level unknown key warnings + strict refusal.
    let wt = encode_mfr1(&Mfr1Resource {
        kind: 7,
        meta: vec![1.0, 4.0],
        data: vec![0.0, 0.5, -0.5, 0.0],
    })
    .unwrap();
    let state_json = format!(
        r#"{{
  "format": "manifold.state",
  "schemaVersion": 1.0,
  "deviceId": "arts.shamanic.test",
  "parameters": {{ "/cutoff": 1450.0, "/zero": -0.0 }},
  "switches": {{}},
  "modRoutes": [{{ "id": "r1", "source": "/lfo", "target": "/cutoff", "amount": 0.5, "bipolar": true, "extraRoute": 1 }}],
  "resources": [{{
    "extraBinding": "keep-me",
    "target": {{ "nodeKey": "osc1", "slot": 0.0, "targetMeta": "keep-target" }},
    "asset": {{
      "scheme": "sha256",
      "digest": "{}",
      "kind": 7e0,
      "byteLength": {},
      "assetMeta": "keep-asset"
    }}
  }}],
  "retainedAssets": [],
  "extensions": {{}},
  "futureTopLevel": {{ "z": 1, "a": 2 }}
}}"#,
        wt.sha256_hex(),
        wt.bytes.len()
    );
    let strict_err = StateSnapshot::from_json_str_with_options(&state_json, true).unwrap_err();
    assert_eq!(strict_err.code(), DeviceStateErrorCode::InvalidFormat);
    assert!(strict_err.message().contains("$.futureTopLevel"));

    let parsed = StateSnapshot::from_json_str(&state_json).unwrap();
    assert_eq!(
        parsed.warnings,
        vec!["unknown top-level key $.futureTopLevel"]
    );
    let serialized = parsed.to_json_string().unwrap();
    assert!(
        serialized.contains("\"/cutoff\": 1450\n") || serialized.contains("\"/cutoff\": 1450,")
    );
    assert!(serialized.contains("\"/zero\": 0"));
    assert!(serialized.contains("\"extraBinding\": \"keep-me\""));
    assert!(serialized.contains("\"targetMeta\": \"keep-target\""));
    assert!(serialized.contains("\"assetMeta\": \"keep-asset\""));
    assert!(serialized.contains("\"extraRoute\": 1"));
    assert!(serialized.contains("\"futureTopLevel\""));

    // M2: `1e999` maps to NON_FINITE_DATA
    let inf_json =
        r#"{"format":"manifold.state","schemaVersion":1,"deviceId":"x","parameters":{"a":1e999}}"#;
    let inf_err = StateSnapshot::from_json_str(inf_json).unwrap_err();
    assert_eq!(inf_err.code(), DeviceStateErrorCode::NonFiniteData);

    // M4 + M6: Device without source has `source_in_sync == true`; effect with audioInputs=0 rejected
    let graph_bytes = br#"{"nodes":[],"edges":[]}"#;
    let graph_sha = {
        use sha2::{Digest, Sha256};
        let d = Sha256::digest(graph_bytes);
        d.iter().map(|b| format!("{b:02x}")).collect::<String>()
    };
    let no_src_manifest = format!(
        r#"{{"format":"manifold.device","schemaVersion":1,"deviceId":"arts.shamanic.nosrc","kind":"effect","io":{{"audioInputs":2,"audioOutputs":2}},"graphSha256":"{graph_sha}"}}"#
    );
    let no_src_zip = encode_store_zip(&[
        ("graph.json", graph_bytes.as_slice()),
        ("manifest.json", no_src_manifest.as_bytes()),
    ])
    .unwrap();
    let no_src_dev =
        DeviceContainer::from_zip_bytes(&no_src_zip, Some(DeviceKind::Effect)).unwrap();
    assert!(no_src_dev.source_in_sync());

    let bad_io_manifest = format!(
        r#"{{"format":"manifold.device","schemaVersion":1,"deviceId":"arts.shamanic.badio","kind":"effect","io":{{"audioInputs":0,"audioOutputs":2}},"graphSha256":"{graph_sha}"}}"#
    );
    let bad_io_zip = encode_store_zip(&[
        ("graph.json", graph_bytes.as_slice()),
        ("manifest.json", bad_io_manifest.as_bytes()),
    ])
    .unwrap();
    let bad_io_err =
        DeviceContainer::from_zip_bytes(&bad_io_zip, Some(DeviceKind::Effect)).unwrap_err();
    assert_eq!(bad_io_err.code(), DeviceStateErrorCode::InvalidFormat);

    // M5: Corrupted Tier 1 falls back cleanly to valid Tier 2; Strict refusal lists ALL missing assets
    let mut bad_tier1 = MemoryAssetResolver::new();
    bad_tier1.insert_raw(wt.sha256_hex(), b"corrupted-cache-bytes");
    let mut good_tier2 = MemoryAssetResolver::new();
    good_tier2.insert_mfr1_bytes(&wt.bytes).unwrap();
    let resolved = parsed
        .resolve_assets(
            OpenPolicy::Strict,
            &[
                &bad_tier1 as &dyn AssetResolver,
                &good_tier2 as &dyn AssetResolver,
            ],
        )
        .unwrap();
    assert_eq!(resolved.resolved.len(), 1);
    assert_eq!(resolved.resolved[0].bytes.as_ref(), wt.bytes.as_slice());

    let two_missing_json = r#"{
  "format": "manifold.state",
  "schemaVersion": 1,
  "deviceId": "arts.shamanic.test",
  "resources": [
    { "target": { "nodeKey": "a", "slot": 0 }, "asset": { "scheme": "sha256", "digest": "1111111111111111111111111111111111111111111111111111111111111111", "kind": 7, "byteLength": 24, "hint": "a.mfr1" } },
    { "target": { "nodeKey": "b", "slot": 0 }, "asset": { "scheme": "sha256", "digest": "2222222222222222222222222222222222222222222222222222222222222222", "kind": 7, "byteLength": 24, "hint": "b.mfr1" } }
  ]
}"#;
    let two_missing = StateSnapshot::from_json_str(two_missing_json).unwrap();
    let empty = MemoryAssetResolver::new();
    let miss_err = two_missing
        .resolve_assets(OpenPolicy::Strict, &[&empty as &dyn AssetResolver])
        .unwrap_err();
    assert_eq!(miss_err.code(), DeviceStateErrorCode::MissingAsset);
    assert_eq!(miss_err.missing_assets().len(), 2);
}

#[test]
fn placeholder_node_passes_audio_through_zero_latency_and_preserves_metadata() {
    let raw_node = serde_json::json!({
        "id": "mystery1",
        "type": "vendor/missing-pack-node",
        "params": { "drive": 0.65 }
    });
    let mut ph = PlaceholderNode::new("vendor/missing-pack-node", raw_node.clone());
    assert_eq!(ph.original_type_id(), "vendor/missing-pack-node");
    assert_eq!(ph.preserved_json(), &raw_node);
    assert_eq!(ph.latency_samples(), 0);

    let in_l = [0.25_f32, -0.5, 0.75, 0.125];
    let in_r = [-0.125_f32, 0.5, -0.25, 0.875];
    let empty: &[f32] = &[];
    let mut in_left = [empty; MAX_CUSTOM_PORTS];
    let mut in_right = [empty; MAX_CUSTOM_PORTS];
    in_left[0] = &in_l;
    in_right[0] = &in_r;
    let mut out_l = [0.0_f32; 4];
    let mut out_r = [0.0_f32; 4];
    let mut extra_outputs: Vec<Vec<f32>> = Vec::new();
    let mut ctx = CustomProcessCtx::new(
        4,
        48_000.0,
        4,
        1,
        [SignalKind::Audio; MAX_CUSTOM_PORTS],
        in_left,
        in_right,
        1,
        [SignalKind::Audio; MAX_CUSTOM_PORTS],
        &mut out_l,
        &mut out_r,
        &mut extra_outputs,
    );
    ph.process(&mut ctx);
    assert_eq!(out_l, in_l);
    assert_eq!(out_r, in_r);

    let _ = (
        DeviceStateErrorCode::UnsupportedCompression,
        encode_store_zip,
        HashMap::<String, AssetRef>::new,
        NodeRegistry::new,
    );
}
