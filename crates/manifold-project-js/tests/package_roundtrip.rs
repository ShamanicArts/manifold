//! Native ↔ JS `manifold.package` v1 round-trip verification (`#51`).
//!
//! Cross-reads both canonical pilot fixtures (`koto-harp`, `velvet-chamber`) in
//! both Rust (`ProjectPackage::parse_with_registry`) and JS (`readProjectPackage`),
//! compares authored source regeneration, IDs, defaults, presets, and asset
//! inventory, and verifies both implementations reject malformed v1 and newer
//! schema v2 envelopes without mutating original bytes.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::packs::register_official_packs;
use manifold_project_js::deterministic_replay::{resource_inventory_digest, sha256_hex};
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::{Value, json};

const KOTO_HARP_BYTES: &[u8] = include_bytes!("fixtures/koto-harp.manifold.json");
const VELVET_CHAMBER_BYTES: &[u8] = include_bytes!("fixtures/velvet-chamber.manifold.json");
const MALFORMED_BYTES: &[u8] = include_bytes!("fixtures/malformed-package-v1.manifold.json");
const NEWER_V2_BYTES: &[u8] = include_bytes!("fixtures/newer-schema-v2.manifold.json");

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn extract_rust_summary(pkg: &ProjectPackage) -> Value {
    let state: Value = serde_json::from_slice(pkg.state()).expect("valid state json");
    let mut endpoints: Vec<Value> = state["endpoints"]
        .as_array()
        .expect("endpoints")
        .iter()
        .map(|ep| {
            json!({
                "path": ep["path"],
                "min": ep["min"],
                "max": ep["max"],
                "default": ep["default"],
            })
        })
        .collect();
    endpoints.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));

    let mut presets: Vec<String> = state["presets"]
        .as_array()
        .expect("presets")
        .iter()
        .map(|p| p["name"].as_str().expect("preset name").to_owned())
        .collect();
    presets.sort();

    let node_count = state["signal"]["nodes"].as_array().map_or(0, Vec::len);
    let connection_count = state["signal"]["connections"]
        .as_array()
        .map_or(0, Vec::len);

    json!({
        "packageId": pkg.id,
        "packageVersion": pkg.version,
        "bundleSha256": pkg.bundle_sha256,
        "endpoints": endpoints,
        "presets": presets,
        "nodeCount": node_count,
        "connectionCount": connection_count,
        "resourceInventorySha256": resource_inventory_digest(pkg.state()),
    })
}

fn run_node_js_reader(package_json: &str) -> Result<Value, String> {
    let root = repo_root();
    let script = r#"
import { readProjectPackage } from './packages/manifold/package.js';
import { createHash } from 'node:crypto';

let input = '';
for await (const chunk of process.stdin) input += chunk;
const parsed = JSON.parse(input);
const pkg = await readProjectPackage(parsed);
const endpoints = (pkg.state.endpoints ?? []).map((ep) => ({
  path: ep.path,
  min: ep.min,
  max: ep.max,
  default: ep.default,
})).sort((a, b) => a.path.localeCompare(b.path));
const presets = (pkg.state.presets ?? []).map((p) => p.name).sort();
const inventory = {
  assets: pkg.state.assets ?? [],
  nodeResources: pkg.state.nodeResources ?? [],
  partialTargets: pkg.state.partialTargets ?? [],
  sampleBindings: pkg.state.sampleBindings ?? [],
};
const resourceInventorySha256 = createHash('sha256')
  .update(JSON.stringify(inventory))
  .digest('hex');
process.stdout.write(JSON.stringify({
  packageId: pkg.packageId,
  packageVersion: pkg.packageVersion,
  bundleSha256: pkg.control.sha256,
  endpoints,
  presets,
  nodeCount: (pkg.state.signal?.nodes ?? []).length,
  connectionCount: (pkg.state.signal?.connections ?? []).length,
  resourceInventorySha256,
}));
"#;
    let mut child = Command::new("node")
        .arg("--input-type=module")
        .arg("-e")
        .arg(script)
        .current_dir(&root)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn node");
    {
        use std::io::Write;
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(package_json.as_bytes())
            .unwrap();
    }
    let output = child.wait_with_output().expect("wait node");
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("bad js stdout: {e}"))
}

#[test]
fn canonical_pilot_fixtures_match_authored_js_sources_and_round_trip_rust_and_js() {
    let registry = full_registry();
    let root = repo_root();

    for (name, source_rel, fixture_bytes) in [
        (
            "koto-harp",
            "examples/native-devices/koto-harp.mjs",
            KOTO_HARP_BYTES,
        ),
        (
            "velvet-chamber",
            "examples/native-devices/velvet-chamber.mjs",
            VELVET_CHAMBER_BYTES,
        ),
    ] {
        // 1. Re-lowering the JS Device source must reproduce the committed fixture byte-for-byte
        let regen_script = format!(
            "import dev from './{source_rel}';\n\
             import {{ createDevicePackage }} from './packages/manifold/package.js';\n\
             const pkg = await createDevicePackage(dev, {{ packageId: 'arts.shamanic.manifold.{name}', packageVersion: '1.0.0' }});\n\
             process.stdout.write(JSON.stringify(pkg, null, 2) + '\\n');"
        );
        let regen = Command::new("node")
            .arg("--input-type=module")
            .arg("-e")
            .arg(&regen_script)
            .current_dir(&root)
            .output()
            .expect("spawn node source regen");
        assert!(
            regen.status.success(),
            "JS source regeneration failed for {name}: {}",
            String::from_utf8_lossy(&regen.stderr)
        );
        assert_eq!(
            sha256_hex(&regen.stdout),
            sha256_hex(fixture_bytes),
            "committed fixture {name} drifted from authored JS source {source_rel}"
        );

        // 2. Parse canonical fixture in BOTH Rust and JS and assert exact semantic equality
        let rust_pkg = ProjectPackage::parse_with_registry(fixture_bytes, &registry)
            .unwrap_or_else(|e| panic!("Rust parse failed for {name}: {e:?}"));
        let rust_summary = extract_rust_summary(&rust_pkg);
        let js_summary = run_node_js_reader(std::str::from_utf8(fixture_bytes).unwrap())
            .unwrap_or_else(|e| panic!("JS readProjectPackage failed for {name}: {e}"));
        assert_eq!(
            rust_summary, js_summary,
            "Rust vs JS canonical read mismatch for {name}"
        );

        // 3. Rust save_with_state -> JS readProjectPackage -> Rust parse_with_registry
        let saved_by_rust = rust_pkg
            .save_with_state(rust_pkg.state())
            .unwrap_or_else(|e| panic!("Rust save_with_state failed for {name}: {e:?}"));
        let js_after_rust_save = run_node_js_reader(std::str::from_utf8(&saved_by_rust).unwrap())
            .unwrap_or_else(|e| panic!("JS rejected Rust-saved v1 package for {name}: {e}"));
        let rust_after_save = ProjectPackage::parse_with_registry(&saved_by_rust, &registry)
            .unwrap_or_else(|e| panic!("Rust re-parse failed for {name}: {e:?}"));
        assert_eq!(
            js_after_rust_save, rust_summary,
            "JS read after Rust save drifted for {name}"
        );
        assert_eq!(
            extract_rust_summary(&rust_after_save),
            rust_summary,
            "Rust re-parse after save drifted for {name}"
        );
        eprintln!(
            "round-trip PASS ({name}): fixture_sha256={} controls={} presets={}",
            sha256_hex(fixture_bytes),
            rust_summary["endpoints"].as_array().unwrap().len(),
            rust_summary["presets"]
        );
    }
}

#[test]
fn malformed_v1_and_newer_v2_envelopes_rejected_in_both_rust_and_js_without_mutating_bytes() {
    let registry = full_registry();

    // 1. Malformed v1 fixture
    let malformed_sha_before = sha256_hex(MALFORMED_BYTES);
    let malformed_copy = MALFORMED_BYTES.to_vec();
    assert!(
        matches!(
            ProjectPackage::parse_with_registry(&malformed_copy, &registry),
            Err(PackageError::BundleHash)
        ),
        "Rust strict v1 reader must reject malformed bundle hash"
    );
    assert!(
        run_node_js_reader(std::str::from_utf8(&malformed_copy).unwrap()).is_err(),
        "JS strict v1 reader must reject malformed v1 fixture"
    );
    assert_eq!(
        sha256_hex(&malformed_copy),
        malformed_sha_before,
        "malformed fixture bytes must remain intact"
    );

    // 2. Newer schema v2 fixture
    let newer_sha_before = sha256_hex(NEWER_V2_BYTES);
    let newer_copy = NEWER_V2_BYTES.to_vec();
    assert!(
        matches!(
            ProjectPackage::parse_with_registry(&newer_copy, &registry),
            Err(PackageError::Invalid("package format"))
        ),
        "Rust strict v1 reader must reject schemaVersion 2 envelope"
    );
    assert!(
        run_node_js_reader(std::str::from_utf8(&newer_copy).unwrap()).is_err(),
        "JS strict v1 reader must reject schemaVersion 2 envelope"
    );
    assert_eq!(
        sha256_hex(&newer_copy),
        newer_sha_before,
        "newer v2 fixture bytes must remain intact"
    );

    eprintln!(
        "envelope refusal PASS: malformed={malformed_sha_before} newer_v2={newer_sha_before}"
    );
}
