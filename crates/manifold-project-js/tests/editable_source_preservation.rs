//! Editable source preservation & lossless unbuildable-draft round-trip proof (`#55`).

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::packs::register_official_packs;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::editable_source::{
    BuildStatus, EditableSourceEnvelope, EditableSourceError, MAX_SOURCE_BYTES, SourceDialect,
};
use manifold_project_js::native_host::NativeScriptAudio;
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::Value;

const KOTO_PKG_BYTES: &[u8] = include_bytes!("fixtures/koto-harp.manifold.json");
const VELVET_PKG_BYTES: &[u8] = include_bytes!("fixtures/velvet-chamber.manifold.json");
const KOTO_SOURCE_BYTES: &[u8] = include_bytes!("fixtures/koto-harp.editable-source.json");
const KOTO_DRAFT_BYTES: &[u8] =
    include_bytes!("fixtures/koto-harp-unbuildable-draft.editable-source.json");
const CORRUPT_HASH_BYTES: &[u8] =
    include_bytes!("fixtures/editable-source-corrupt-hash-refusal.json");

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

fn render_koto_hash(pkg: &ProjectPackage) -> String {
    let (ctrl, mut audio): (_, NativeScriptAudio) = pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare koto");
    let midi = midi_input_node_id(ctrl.current_project());
    let total_frames = 4_096usize;
    let mut out = Vec::with_capacity(total_frames * 2);
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
    let mut frame = 0usize;
    while frame < total_frames {
        let chunk = BLOCK_FRAMES.min(total_frames - frame);
        let events = if frame == 0 {
            vec![TimedEvent {
                offset: 0,
                node: midi,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 64,
                    velocity: 108,
                },
            }]
        } else {
            Vec::new()
        };
        out_planar.fill(0.0);
        audio
            .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, chunk, &events)
            .expect("process_io_planar");
        for i in 0..chunk {
            out.push(out_planar[i]);
            out.push(out_planar[BLOCK_FRAMES + i]);
        }
        frame += chunk;
    }
    assert!(
        out.iter().any(|s| s.abs() > 1e-3),
        "koto harp must produce audible non-silent output before hashing"
    );
    let mut bytes = Vec::with_capacity(out.len() * 4);
    for s in out {
        assert!(s.is_finite());
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    sha256_hex(&bytes)
}

#[test]
fn lossless_roundtrip_of_comments_unicode_and_unbuildable_draft_with_unchanged_sound() {
    let registry = full_registry();
    let koto_pkg =
        ProjectPackage::parse_with_registry(KOTO_PKG_BYTES, &registry).expect("parse koto");
    let baseline_audio_hash = render_koto_hash(&koto_pkg);

    // 1. Built editable source sidecar: exact byte round-trip + verified build relationship.
    let built = EditableSourceEnvelope::parse(KOTO_SOURCE_BYTES).expect("parse built source");
    built
        .verify_relationship(KOTO_PKG_BYTES, &koto_pkg)
        .expect("built source relationship must match koto-harp.manifold.json");
    assert_eq!(built.dialect, SourceDialect::ManifoldJsEsm);
    assert_eq!(built.build_status, BuildStatus::Built);
    assert_ne!(built.source_id, koto_pkg.id);
    assert_ne!(built.source_sha256, koto_pkg.bundle_sha256);
    assert_ne!(
        built.source_sha256,
        built.build_relationship.generated_package_sha256
    );
    assert!(built.source_text.contains("// Original 4-voice"));
    assert!(built.source_text.contains("箏"));
    assert!(built.source_text.contains("Übung"));
    assert!(built.source_text.contains("Δφ"));

    let built_rt_bytes = serde_json::to_vec(&built.to_canonical_json()).unwrap();
    let built_rt = EditableSourceEnvelope::parse(&built_rt_bytes).expect("reparse built");
    assert_eq!(
        built.source_text.as_bytes(),
        built_rt.source_text.as_bytes()
    );
    assert_eq!(built, built_rt);

    // 2. Unbuildable draft sidecar: contains comments, multi-script Unicode, broken JS syntax,
    //    and a `while (true) {}` execution trap — opens instantaneously with ZERO execution,
    //    round-trips byte-for-byte losslessly, and leaves the generated runnable audio identical!
    let draft = EditableSourceEnvelope::parse(KOTO_DRAFT_BYTES).expect("parse unbuildable draft");
    draft
        .verify_relationship(KOTO_PKG_BYTES, &koto_pkg)
        .expect("draft relationship remains bound to last-known-good koto-harp.manifold.json");
    assert_eq!(draft.dialect, SourceDialect::ManifoldTsEsm);
    assert_eq!(draft.build_status, BuildStatus::UnbuildableDraft);
    assert!(draft.source_text.contains("/* WIP draft"));
    assert!(draft.source_text.contains("箏"));
    assert!(draft.source_text.contains("🎵"));
    assert!(
        draft
            .source_text
            .contains("export function brokenDraft( {{{")
    );
    assert!(draft.source_text.contains("while (true) {}"));

    let draft_rt_bytes = serde_json::to_vec(&draft.to_canonical_json()).unwrap();
    let draft_rt = EditableSourceEnvelope::parse(&draft_rt_bytes).expect("reparse draft");
    assert_eq!(
        draft.source_text.as_bytes(),
        draft_rt.source_text.as_bytes()
    );
    assert_eq!(draft, draft_rt);

    // 2b. Explicit CRLF (`\r\n`) byte preservation across canonical round-trip.
    let mut crlf_doc: Value = serde_json::from_slice(KOTO_DRAFT_BYTES).unwrap();
    let crlf_text = "// CRLF line 1\r\n// 箏 line 2\r\nexport const x = (\r\n";
    crlf_doc["sourceText"] = Value::String(crlf_text.to_owned());
    crlf_doc["sourceSha256"] = Value::String(sha256_hex(crlf_text.as_bytes()));
    let crlf_env =
        EditableSourceEnvelope::parse(&serde_json::to_vec(&crlf_doc).unwrap()).expect("parse crlf");
    let crlf_rt_bytes = serde_json::to_vec(&crlf_env.to_canonical_json()).unwrap();
    let crlf_rt = EditableSourceEnvelope::parse(&crlf_rt_bytes).expect("reparse crlf");
    assert_eq!(crlf_rt.source_text.as_bytes(), crlf_text.as_bytes());
    assert!(crlf_rt.source_text.contains("\r\n"));

    // Runnable generated device sound is bit-for-bit unchanged.
    let reopened_pkg =
        ProjectPackage::parse_with_registry(KOTO_PKG_BYTES, &registry).expect("reopen koto");
    let after_draft_audio_hash = render_koto_hash(&reopened_pkg);
    assert_eq!(
        baseline_audio_hash, after_draft_audio_hash,
        "attaching/round-tripping an unbuildable draft must leave runnable audio bit-for-bit identical"
    );

    println!(
        "[#55] PASS lossless round-trip: built_sha={} | draft_sha={} | runnable_pcm_sha={after_draft_audio_hash}",
        built.source_sha256, draft.source_sha256
    );
}

#[test]
fn refuse_corrupt_hash_identity_collision_wrong_package_and_inline_v1_pollution() {
    let registry = full_registry();

    // 1. Versioned corrupt-hash fixture fails closed.
    let corrupt_err = EditableSourceEnvelope::parse(CORRUPT_HASH_BYTES)
        .expect_err("tampered sourceSha256 must fail closed");
    assert!(matches!(
        corrupt_err,
        EditableSourceError::DigestMismatch { .. }
    ));

    // 2. Verifying Koto's editable source against Velvet Chamber fails closed.
    let built = EditableSourceEnvelope::parse(KOTO_SOURCE_BYTES).expect("parse built");
    let koto_pkg =
        ProjectPackage::parse_with_registry(KOTO_PKG_BYTES, &registry).expect("parse koto");
    let velvet_pkg =
        ProjectPackage::parse_with_registry(VELVET_PKG_BYTES, &registry).expect("parse velvet");
    assert!(matches!(
        built.verify_relationship(VELVET_PKG_BYTES, &velvet_pkg),
        Err(EditableSourceError::PackageIdentityMismatch { .. })
    ));

    // 2b. Package digest mismatch (same id, version, and bundle_sha256, different package bytes).
    let mut padded_koto = KOTO_PKG_BYTES.to_vec();
    padded_koto.push(b'\n');
    let padded_pkg =
        ProjectPackage::parse_with_registry(&padded_koto, &registry).expect("parse padded koto");
    assert_eq!(padded_pkg.id, koto_pkg.id);
    assert_eq!(padded_pkg.version, koto_pkg.version);
    assert_eq!(padded_pkg.bundle_sha256, koto_pkg.bundle_sha256);
    assert!(matches!(
        built.verify_relationship(&padded_koto, &padded_pkg),
        Err(EditableSourceError::PackageDigestMismatch { .. })
    ));

    // 2c. Bundle digest mismatch (matching id, version, and package_sha256, mismatched bundle hash).
    let mut bad_bundle_env = built.clone();
    bad_bundle_env.build_relationship.generated_bundle_sha256 = "0".repeat(64);
    assert!(matches!(
        bad_bundle_env.verify_relationship(KOTO_PKG_BYTES, &koto_pkg),
        Err(EditableSourceError::BundleDigestMismatch { .. })
    ));

    // 2d. Oversized sidecar fails closed before JSON decode or hashing.
    assert_eq!(MAX_SOURCE_BYTES, 16 * 1024 * 1024);
    assert!(matches!(
        EditableSourceEnvelope::parse_with_max_bytes(KOTO_SOURCE_BYTES, 128),
        Err(EditableSourceError::SourceTooLarge {
            bytes,
            limit: 128
        }) if bytes == KOTO_SOURCE_BYTES.len()
    ));

    // 3. Source ID colliding with generatedPackageId must be refused.
    let mut colliding: Value = serde_json::from_slice(KOTO_SOURCE_BYTES).unwrap();
    colliding["sourceId"] = colliding["buildRelationship"]["generatedPackageId"].clone();
    assert!(matches!(
        EditableSourceEnvelope::parse(&serde_json::to_vec(&colliding).unwrap()),
        Err(EditableSourceError::SourceIdentityCollidesWithPackage(_))
    ));

    // 4. Unknown dialect and unsupported schemaVersion: 2 fail closed.
    let mut bad_dialect: Value = serde_json::from_slice(KOTO_SOURCE_BYTES).unwrap();
    bad_dialect["dialect"] = Value::String("python-3".into());
    assert!(matches!(
        EditableSourceEnvelope::parse(&serde_json::to_vec(&bad_dialect).unwrap()),
        Err(EditableSourceError::Invalid("dialect"))
    ));
    let mut v2: Value = serde_json::from_slice(KOTO_SOURCE_BYTES).unwrap();
    v2["schemaVersion"] = Value::from(2);
    assert!(matches!(
        EditableSourceEnvelope::parse(&serde_json::to_vec(&v2).unwrap()),
        Err(EditableSourceError::UnsupportedSchemaVersion(2))
    ));

    // 5. Strict `manifold.package` v1 reader still rejects inline `editableSource` unchanged.
    let mut inline_pkg: Value = serde_json::from_slice(KOTO_PKG_BYTES).unwrap();
    inline_pkg["editableSource"] = serde_json::from_slice(KOTO_SOURCE_BYTES).unwrap();
    assert!(matches!(
        ProjectPackage::parse_with_registry(&serde_json::to_vec(&inline_pkg).unwrap(), &registry),
        Err(PackageError::Invalid("package format"))
    ));
}
