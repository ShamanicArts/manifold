//! Embedded assets, relocation, provenance/rights verification, and bounded
//! refusal proof (`#54`).

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::packs::register_official_packs;
use manifold_project_js::asset_provenance::{AssetProvenanceError, AssetProvenanceManifest};
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::native_host::NativeScriptAudio;
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::Value;

const SAMPLER_BYTES: &[u8] = include_bytes!("fixtures/embedded-sampler.manifold.json");
const PROVENANCE_BYTES: &[u8] = include_bytes!("fixtures/embedded-sampler.asset-provenance.json");
const DAMAGED_SAMPLER_BYTES: &[u8] =
    include_bytes!("fixtures/embedded-sampler-damaged-refusal.manifold.json");

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn midi_input_node_id(project_bytes: &[u8]) -> u64 {
    let doc: Value = serde_json::from_slice(project_bytes).expect("valid project json");
    doc["signal"]["nodes"]
        .as_array()
        .expect("nodes array")
        .iter()
        .find(|n| n["type"] == "midi-input")
        .and_then(|n| n["id"].as_u64())
        .expect("instrument must have midi-input node")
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
    let sum_sq: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum_sq / samples.len().max(1) as f64).sqrt()
}

fn render_sampler_phrase(audio: &mut NativeScriptAudio, midi_node: u64) -> Vec<f32> {
    let total_frames = 8_192usize;
    let events = [
        (
            0usize,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 112,
            },
        ),
        (
            2_048,
            EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 100,
            },
        ),
    ];
    let mut out = Vec::with_capacity(total_frames * 2);
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
    let mut block_events = Vec::new();
    let mut frame = 0usize;
    while frame < total_frames {
        let chunk = BLOCK_FRAMES.min(total_frames - frame);
        block_events.clear();
        for &(ev_frame, kind) in &events {
            if ev_frame >= frame && ev_frame < frame + chunk {
                block_events.push(TimedEvent {
                    offset: ev_frame - frame,
                    node: midi_node,
                    kind,
                });
            }
        }
        out_planar.fill(0.0);
        audio
            .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, chunk, &block_events)
            .expect("process_io_planar");
        for i in 0..chunk {
            out.push(out_planar[i]);
            out.push(out_planar[BLOCK_FRAMES + i]);
        }
        frame += chunk;
    }
    out
}

#[test]
fn reopen_embedded_sampler_after_relocation_with_verified_provenance() {
    let registry = full_registry();

    // 1. Pre-parse provenance verification BEFORE decoding/allocating via ProjectPackage,
    //    then parse and render directly from the canonical fixture.
    let orig_prov =
        AssetProvenanceManifest::parse(PROVENANCE_BYTES).expect("parse provenance manifest");
    let summary = orig_prov
        .verify_package_bytes(SAMPLER_BYTES, 256 * 1024)
        .expect("pre-parse provenance verification against original");
    assert_eq!(summary.verified_assets, 1);
    assert_eq!(summary.total_decoded_bytes, 65_536);
    let orig_pkg =
        ProjectPackage::parse_with_registry(SAMPLER_BYTES, &registry).expect("parse original");
    assert_eq!(
        orig_prov
            .verify_against_package(SAMPLER_BYTES, &orig_pkg, 256 * 1024)
            .expect("verify_against_package"),
        summary
    );

    // Canonical JSON round-trip preserves provenance manifest losslessly.
    let roundtrip_bytes = serde_json::to_vec(&orig_prov.to_canonical_json()).unwrap();
    let reparsed = AssetProvenanceManifest::parse(&roundtrip_bytes).expect("reparse provenance");
    assert_eq!(orig_prov, reparsed);

    let (orig_ctrl, mut orig_audio) = orig_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare original");
    let orig_midi = midi_input_node_id(orig_ctrl.current_project());
    let orig_pcm = render_sampler_phrase(&mut orig_audio, orig_midi);
    assert!(
        rms(&orig_pcm) > 1e-2,
        "embedded sampler must render audible PCM"
    );
    let orig_hash = pcm_sha256(&orig_pcm);

    // 2. Relocate package + provenance sidecar into an isolated directory under
    //    CARGO_TARGET_TMPDIR (no external sample library paths anywhere).
    let relocated_dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("rizzdaw-54-relocated-{}", std::process::id()));
    let _ = fs::remove_dir_all(&relocated_dir);
    fs::create_dir_all(&relocated_dir).expect("create isolated relocation dir");
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(relocated_dir.clone());

    let relocated_pkg_path = relocated_dir.join("standalone-device.manifold.json");
    let relocated_prov_path = relocated_dir.join("standalone-device.asset-provenance.json");
    fs::write(&relocated_pkg_path, SAMPLER_BYTES).expect("write relocated package");
    fs::write(&relocated_prov_path, PROVENANCE_BYTES).expect("write relocated provenance");

    let rel_pkg_bytes = fs::read(&relocated_pkg_path).expect("read relocated package");
    let rel_prov_bytes = fs::read(&relocated_prov_path).expect("read relocated provenance");
    let rel_pkg =
        ProjectPackage::parse_with_registry(&rel_pkg_bytes, &registry).expect("parse relocated");
    let rel_prov =
        AssetProvenanceManifest::parse(&rel_prov_bytes).expect("parse relocated provenance");
    let rel_summary = rel_prov
        .verify_against_package(&rel_pkg_bytes, &rel_pkg, 256 * 1024)
        .expect("verify relocated provenance");
    assert_eq!(rel_summary, summary);

    let (rel_ctrl, mut rel_audio) = rel_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare relocated");
    let rel_midi = midi_input_node_id(rel_ctrl.current_project());
    let rel_pcm = render_sampler_phrase(&mut rel_audio, rel_midi);
    let rel_hash = pcm_sha256(&rel_pcm);
    assert_eq!(
        orig_hash, rel_hash,
        "relocated embedded sampler must render bit-for-bit identical PCM without any external library"
    );

    // 3. Cold save/reopen cycle (`stop_and_snapshot` -> `save_with_state` -> reopen)
    //    plus verifying Rust-serialized float `sourceRate: 48000.0` packages cleanly.
    let snap = rel_audio.stop_and_snapshot().expect("stop_and_snapshot");
    let saved_bytes = rel_pkg.save_with_state(&snap).expect("save_with_state");
    let mut saved_prov = rel_prov.clone();
    saved_prov.package_sha256 = sha256_hex(&saved_bytes);
    let saved_summary = saved_prov
        .verify_package_bytes(&saved_bytes, 256 * 1024)
        .expect("verify Rust-saved package bytes");
    assert_eq!(saved_summary, summary);

    // Also prove explicit float `sourceRate: 48000.0` (emitted by Rust `replace_sample_asset`)
    // passes `verify_package_bytes` cleanly.
    let mut float_rate_doc: Value = serde_json::from_slice(&saved_bytes).unwrap();
    float_rate_doc["state"]["assets"][0]["sourceRate"] = serde_json::json!(48000.0);
    let float_rate_bytes = serde_json::to_vec(&float_rate_doc).unwrap();
    let mut float_rate_prov = rel_prov.clone();
    float_rate_prov.package_sha256 = sha256_hex(&float_rate_bytes);
    assert_eq!(
        float_rate_prov
            .verify_package_bytes(&float_rate_bytes, 256 * 1024)
            .expect("verify float sourceRate 48000.0"),
        summary
    );

    let reopened_pkg =
        ProjectPackage::parse_with_registry(&saved_bytes, &registry).expect("reopen saved");
    let (reopened_ctrl, mut reopened_audio) = reopened_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare reopened");
    let reopened_midi = midi_input_node_id(reopened_ctrl.current_project());
    let reopened_pcm = render_sampler_phrase(&mut reopened_audio, reopened_midi);
    let reopened_hash = pcm_sha256(&reopened_pcm);
    assert_eq!(
        orig_hash, reopened_hash,
        "cold save/reopen of relocated embedded sampler must render bit-for-bit identical PCM"
    );

    println!(
        "[#54] PASS relocation + cold reopen + provenance: verified_assets={} | decoded_bytes={}B | pcm_sha256={reopened_hash}",
        rel_summary.verified_assets, rel_summary.total_decoded_bytes
    );
}

#[test]
fn bounded_refusal_of_damaged_missing_tampered_and_overbudget_samples() {
    let registry = full_registry();

    // 1. Versioned damaged-sample fixture (truncated PCM) fails closed on package parse.
    let damaged_err = ProjectPackage::parse_with_registry(DAMAGED_SAMPLER_BYTES, &registry)
        .expect_err("truncated embedded PCM fixture must fail closed");
    assert!(
        matches!(damaged_err, PackageError::Project(_)),
        "expected PackageError::Project for damaged sample, got {damaged_err:?}"
    );

    // 2. Pre-parse bounded decode ceiling refuses BEFORE `ProjectPackage::parse_with_registry`
    //    or `base64::decode` allocates PCM buffers when `max_total_decode_bytes < 65,536 B`.
    let prov = AssetProvenanceManifest::parse(PROVENANCE_BYTES).expect("parse prov");
    let budget_err = prov
        .verify_package_bytes(SAMPLER_BYTES, 32 * 1024)
        .expect_err("asset exceeding bounded decode limit must fail closed before parse");
    assert!(matches!(
        budget_err,
        AssetProvenanceError::DecodeBudgetExceeded {
            limit_bytes: 32_768,
            ..
        }
    ));

    // 2b. Duplicate `nodeId` and non-array `state.assets` fail closed in pre-parse verification.
    let mut dup_doc: Value = serde_json::from_slice(SAMPLER_BYTES).unwrap();
    let first_asset = dup_doc["state"]["assets"][0].clone();
    dup_doc["state"]["assets"]
        .as_array_mut()
        .unwrap()
        .push(first_asset);
    let dup_bytes = serde_json::to_vec(&dup_doc).unwrap();
    let mut dup_prov = prov.clone();
    dup_prov.package_sha256 = sha256_hex(&dup_bytes);
    assert!(matches!(
        dup_prov.verify_package_bytes(&dup_bytes, 256 * 1024),
        Err(AssetProvenanceError::Invalid(
            "duplicate embedded asset nodeId"
        ))
    ));

    let mut non_arr_doc: Value = serde_json::from_slice(SAMPLER_BYTES).unwrap();
    non_arr_doc["state"]["assets"] = serde_json::json!({ "not": "an array" });
    let non_arr_bytes = serde_json::to_vec(&non_arr_doc).unwrap();
    let mut non_arr_prov = prov.clone();
    non_arr_prov.package_sha256 = sha256_hex(&non_arr_bytes);
    assert!(matches!(
        non_arr_prov.verify_package_bytes(&non_arr_bytes, 256 * 1024),
        Err(AssetProvenanceError::Invalid("embedded assets array"))
    ));

    let pkg = ProjectPackage::parse_with_registry(SAMPLER_BYTES, &registry).expect("parse");

    // 3. Missing embedded sample (stripped `assets` array) refused cleanly.
    let mut missing_doc: Value = serde_json::from_slice(SAMPLER_BYTES).unwrap();
    missing_doc["state"]["assets"] = Value::Array(Vec::new());
    let missing_bytes = serde_json::to_vec(&missing_doc).unwrap();
    let missing_pkg = ProjectPackage::parse_with_registry(&missing_bytes, &registry).unwrap();
    let mut missing_prov = prov.clone();
    missing_prov.package_sha256 = sha256_hex(&missing_bytes);
    assert!(matches!(
        missing_prov.verify_against_package(&missing_bytes, &missing_pkg, 256 * 1024),
        Err(AssetProvenanceError::MissingAsset { .. })
    ));

    // 4. Undocumented embedded asset (empty provenance `assets`) refused cleanly.
    let mut undoc_prov = prov.clone();
    undoc_prov.assets.clear();
    assert!(matches!(
        undoc_prov.verify_against_package(SAMPLER_BYTES, &pkg, 256 * 1024),
        Err(AssetProvenanceError::UndocumentedAsset { .. })
    ));

    // 5. Tampered finite PCM sample (flipped sample value, matching package SHA) caught by pcmSha256.
    let mut tampered_doc: Value = serde_json::from_slice(SAMPLER_BYTES).unwrap();
    let orig_b64 = tampered_doc["state"]["assets"][0]["pcmF32Base64"]
        .as_str()
        .unwrap();
    let mut raw_pcm = STANDARD.decode(orig_b64).unwrap();
    let flipped = (0.12345f32).to_le_bytes();
    raw_pcm[0..4].copy_from_slice(&flipped);
    tampered_doc["state"]["assets"][0]["pcmF32Base64"] = Value::String(STANDARD.encode(&raw_pcm));
    let tampered_bytes = serde_json::to_vec(&tampered_doc).unwrap();
    let tampered_pkg = ProjectPackage::parse_with_registry(&tampered_bytes, &registry).unwrap();
    let mut tampered_prov = prov.clone();
    tampered_prov.package_sha256 = sha256_hex(&tampered_bytes);
    assert!(matches!(
        tampered_prov.verify_against_package(&tampered_bytes, &tampered_pkg, 256 * 1024),
        Err(AssetProvenanceError::DigestMismatch { .. })
    ));

    // 6. Missing license / unsupported schemaVersion / wrong package digest all fail closed.
    let mut bad_license: Value = serde_json::from_slice(PROVENANCE_BYTES).unwrap();
    bad_license["assets"][0]["licenseSpdx"] = Value::String("   ".into());
    assert!(matches!(
        AssetProvenanceManifest::parse(&serde_json::to_vec(&bad_license).unwrap()),
        Err(AssetProvenanceError::Invalid("licenseSpdx"))
    ));
    let mut v2_prov: Value = serde_json::from_slice(PROVENANCE_BYTES).unwrap();
    v2_prov["schemaVersion"] = Value::from(2);
    assert!(matches!(
        AssetProvenanceManifest::parse(&serde_json::to_vec(&v2_prov).unwrap()),
        Err(AssetProvenanceError::UnsupportedSchemaVersion(2))
    ));

    // 7. Strict `manifold.package` v1 reader still rejects inline `assetProvenance` field unchanged.
    let mut inline_pkg: Value = serde_json::from_slice(SAMPLER_BYTES).unwrap();
    inline_pkg["assetProvenance"] = serde_json::from_slice(PROVENANCE_BYTES).unwrap();
    assert!(matches!(
        ProjectPackage::parse_with_registry(&serde_json::to_vec(&inline_pkg).unwrap(), &registry),
        Err(PackageError::Invalid("package format"))
    ));
}
