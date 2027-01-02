use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use manifold_installer_core::archive::{ZipBuilder, extract_zip_file, sha256_bytes_hex};
use manifold_installer_core::{
    DefaultInstallerEngine, GenericVendorAdapter, InstallPaths, InstallRequest, InstallerError,
    InstallerManifest, InstallerPort, NixPackagingOptions, NoopSigningHook, PackageArtifactInput,
    PackagePluginSpec, PackagingFactory, PackagingPlan, PluginFormat, SigningArtifact, SigningHook,
    TargetOs, VendorConfig,
};

fn temp_test_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "manifold-installer-core-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn spawn_mock_server(
    manifest_json: String,
    downloads: BTreeMap<String, (Vec<u8>, String, Option<String>)>,
    expected_token: String,
    max_requests: usize,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
    let port = listener.local_addr().unwrap().port();
    let origin = format!("http://127.0.0.1:{port}");
    let manifest_with_origin = manifest_json.replace("__ORIGIN__", &origin);

    let handle = thread::spawn(move || {
        for _ in 0..max_requests {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut req_line = String::new();
            if reader.read_line(&mut req_line).is_err() {
                continue;
            }
            let path = req_line.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let mut auth_header = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("authorization")
                {
                    auth_header = v.trim().to_owned();
                }
            }

            if auth_header != format!("Bearer {expected_token}") {
                let body = b"{\"error\":\"unauthorized\"}";
                let resp = format!(
                    "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(body);
                continue;
            }

            if path.starts_with("/api/v1/installer/manifest") {
                let body = manifest_with_origin.as_bytes();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(body);
            } else if let Some((bytes, sha_hdr, grant_id)) = downloads.get(&path) {
                let mut hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nX-Manifold-Sha256: {sha_hdr}\r\n",
                    bytes.len()
                );
                if let Some(g) = grant_id {
                    hdr.push_str(&format!("X-Manifold-Grant-Id: {g}\r\n"));
                }
                hdr.push_str("Connection: close\r\n\r\n");
                let _ = stream.write_all(hdr.as_bytes());
                let _ = stream.write_all(bytes);
            } else {
                let body = b"{\"error\":\"not found\"}";
                let resp = format!(
                    "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(body);
            }
        }
    });

    (origin, handle)
}

#[test]
fn manifest_sync_and_atomic_install_preserve_user_presets_and_toggle_diagnostics() {
    let root = temp_test_dir("atomic-install");
    let paths = InstallPaths {
        vst3_dir: root.join("vst3"),
        clap_dir: root.join("clap"),
        state_dir: root.join("state"),
    };
    fs::create_dir_all(&paths.vst3_dir).unwrap();
    fs::create_dir_all(&paths.clap_dir).unwrap();

    let old_vst3 = paths.vst3_dir.join("DemoSynth.vst3/Contents/x86_64-linux");
    fs::create_dir_all(&old_vst3).unwrap();
    fs::write(old_vst3.join("DemoSynth.so"), b"OLD_BINARY").unwrap();

    let unrelated = paths.vst3_dir.join("OtherPlugin.vst3");
    fs::create_dir_all(&unrelated).unwrap();
    fs::write(unrelated.join("keep.txt"), b"DO_NOT_TOUCH").unwrap();

    let user_presets = paths.vst3_dir.join("UserPresets");
    fs::create_dir_all(&user_presets).unwrap();
    fs::write(user_presets.join("patch.json"), b"{\"cutoff\":0.42}").unwrap();

    let mut zip = ZipBuilder::default();
    zip.add_file(
        "DemoSynth.vst3/Contents/x86_64-linux/DemoSynth.so",
        0o755,
        b"NEW_BINARY_V2".to_vec(),
    );
    zip.add_file(
        "DemoSynth.vst3/Contents/Resources/assets/manifold-diagnostics.json",
        0o644,
        br#"{"schemaVersion":1,"enabled":true,"endpoint":"https://example.invalid/reports"}"#
            .to_vec(),
    );
    let zip_bytes = zip.finish().unwrap();
    let zip_sha = sha256_bytes_hex(&zip_bytes);

    let manifest_json = format!(
        r#"{{
  "schemaVersion": 1,
  "hubOrigin": "__ORIGIN__",
  "releaseId": "rel-2027-01-01",
  "shellVersion": "0.2.70",
  "os": "linux",
  "account": {{ "id": "acc_1", "handle": "tester", "displayName": "Tester", "tokenPrefix": "MFLD-001" }},
  "capabilities": {{ "bugReport": true, "autoErrorCapture": true, "sentryTracing": false }},
  "inboxFixes": [
    {{
      "code": "FIX-42",
      "pluginSlug": "demo-synth",
      "pluginName": "Demo Synth",
      "status": "fixed",
      "summary": "Auto-enabled XWayland DMABUF guard",
      "fixedInRelease": "0.2.70"
    }}
  ],
  "plugins": [
    {{
      "slug": "demo-synth",
      "name": "Demo Synth",
      "group": "Instruments",
      "category": "Synth",
      "tagline": "Generic polyphonic wavetable synth",
      "devNotes": "Includes FIX-42",
      "pluginVersion": "0.2.1",
      "rev": "abc1234",
      "badge": "FIX FIX-42",
      "formats": {{
        "vst3": {{
          "filename": "demo-synth-linux-vst3.zip",
          "downloadUrl": "__ORIGIN__/api/v1/installer/download/demo-synth/linux/vst3",
          "sizeBytes": {},
          "rawSha256": "raw-pre-provision-hash",
          "provisioned": true
        }}
      }}
    }}
  ]
}}"#,
        zip_bytes.len()
    );

    let mut downloads = BTreeMap::new();
    downloads.insert(
        "/api/v1/installer/download/demo-synth/linux/vst3".to_owned(),
        (zip_bytes, zip_sha.clone(), Some("grt_test_99".to_owned())),
    );

    let (origin, server) = spawn_mock_server(manifest_json, downloads, "tok_123".to_owned(), 2);

    let engine = DefaultInstallerEngine::new(paths.clone());
    let manifest = engine
        .fetch_manifest(&origin, "tok_123", TargetOs::Linux)
        .expect("fetch manifest");
    assert_eq!(manifest.plugins.len(), 1);
    assert_eq!(engine.read_inbox_fixes().len(), 1);
    assert_eq!(engine.read_inbox_fixes()[0].code, "FIX-42");

    let mut stages = Vec::new();
    let report = engine
        .install_payloads(
            &InstallRequest {
                manifest,
                bearer_token: "tok_123".to_owned(),
                os: TargetOs::Linux,
                slugs: vec!["demo-synth".to_owned()],
                formats: vec![PluginFormat::Vst3],
            },
            &mut |p| stages.push(p.stage),
        )
        .expect("install payloads");

    server.join().unwrap();

    assert_eq!(report.items.len(), 1);
    assert_eq!(report.items[0].sha256, zip_sha);
    assert_eq!(report.items[0].grant_id.as_deref(), Some("grt_test_99"));
    assert!(stages.iter().any(|s| s.contains("SHA-256")));

    assert_eq!(
        fs::read(
            paths
                .vst3_dir
                .join("DemoSynth.vst3/Contents/x86_64-linux/DemoSynth.so")
        )
        .unwrap(),
        b"NEW_BINARY_V2"
    );
    assert_eq!(
        fs::read(user_presets.join("patch.json")).unwrap(),
        b"{\"cutoff\":0.42}"
    );
    assert_eq!(
        fs::read(unrelated.join("keep.txt")).unwrap(),
        b"DO_NOT_TOUCH"
    );

    let off = engine.set_diag_kill_switch(false).unwrap();
    assert!(!off.enabled);
    assert_eq!(off.updated_configs.len(), 1);
    let diag_raw = fs::read_to_string(
        paths
            .vst3_dir
            .join("DemoSynth.vst3/Contents/Resources/assets/manifold-diagnostics.json"),
    )
    .unwrap();
    assert!(diag_raw.contains("\"enabled\": false"));

    let on = engine.set_diag_kill_switch(true).unwrap();
    assert!(on.enabled);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn tampered_sha256_is_rejected_before_touching_installed_plugin() {
    let root = temp_test_dir("sha-tamper");
    let paths = InstallPaths {
        vst3_dir: root.join("vst3"),
        clap_dir: root.join("clap"),
        state_dir: root.join("state"),
    };
    let existing = paths.vst3_dir.join("DemoSynth.vst3/Contents/x86_64-linux");
    fs::create_dir_all(&existing).unwrap();
    fs::write(existing.join("DemoSynth.so"), b"KNOWN_GOOD").unwrap();

    let mut zip = ZipBuilder::default();
    zip.add_file(
        "DemoSynth.vst3/Contents/x86_64-linux/DemoSynth.so",
        0o755,
        b"CORRUPTED".to_vec(),
    );
    let zip_bytes = zip.finish().unwrap();

    let manifest_json = format!(
        r#"{{
  "schemaVersion": 1,
  "hubOrigin": "__ORIGIN__",
  "releaseId": "rel-1",
  "plugins": [{{
    "slug": "demo-synth",
    "name": "Demo Synth",
    "formats": {{
      "vst3": {{
        "filename": "demo.zip",
        "downloadUrl": "__ORIGIN__/api/v1/installer/download/demo-synth/linux/vst3",
        "sizeBytes": {},
        "rawSha256": "0000000000000000000000000000000000000000000000000000000000000000",
        "provisioned": false
      }}
    }}
  }}]
}}"#,
        zip_bytes.len()
    );

    let mut downloads = BTreeMap::new();
    downloads.insert(
        "/api/v1/installer/download/demo-synth/linux/vst3".to_owned(),
        (
            zip_bytes,
            "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef".to_owned(),
            None,
        ),
    );

    let (origin, server) = spawn_mock_server(manifest_json, downloads, "tok".to_owned(), 2);
    let engine = DefaultInstallerEngine::new(paths.clone());
    let manifest = engine
        .fetch_manifest(&origin, "tok", TargetOs::Linux)
        .unwrap();

    let err = engine
        .install_payloads(
            &InstallRequest {
                manifest,
                bearer_token: "tok".to_owned(),
                os: TargetOs::Linux,
                slugs: vec!["demo-synth".to_owned()],
                formats: vec![PluginFormat::Vst3],
            },
            &mut |_| {},
        )
        .expect_err("tampered download must fail");

    server.join().unwrap();
    assert!(matches!(err, InstallerError::IntegrityMismatch { .. }));
    assert_eq!(
        fs::read(existing.join("DemoSynth.so")).unwrap(),
        b"KNOWN_GOOD"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn zip_slip_path_traversal_is_rejected() {
    let root = temp_test_dir("zip-slip");
    let mut zip = ZipBuilder::default();
    zip.add_file("../escape.txt", 0o644, b"bad".to_vec());
    let zip_path = root.join("bad.zip");
    fs::write(&zip_path, zip.finish().unwrap()).unwrap();

    let err = extract_zip_file(&zip_path, &root.join("out")).expect_err("must reject traversal");
    assert!(matches!(err, InstallerError::Archive(_)));
    assert!(!root.join("escape.txt").exists());
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn preflight_detects_and_purges_stale_shells_but_blocks_arbitrary_paths() {
    let root = temp_test_dir("preflight-purge");
    let paths = InstallPaths {
        vst3_dir: root.join("vst3"),
        clap_dir: root.join("clap"),
        state_dir: root.join("state"),
    };
    let stale_vst3 = paths.vst3_dir.join("Manifold Graph.vst3");
    fs::create_dir_all(&stale_vst3).unwrap();
    fs::write(stale_vst3.join("old.bin"), b"stale").unwrap();
    let keep_file = root.join("important.txt");
    fs::write(&keep_file, b"keep").unwrap();

    let engine = DefaultInstallerEngine::new(paths.clone());
    let report = engine.preflight_scan();
    assert_eq!(report.stale_shells.len(), 1);
    assert_eq!(report.stale_shells[0].path, stale_vst3);

    assert!(
        engine
            .purge_stale(std::slice::from_ref(&keep_file))
            .is_err()
    );
    assert!(keep_file.exists());

    let purge = engine
        .purge_stale(std::slice::from_ref(&stale_vst3))
        .unwrap();
    assert_eq!(purge.purged, vec![stale_vst3.clone()]);
    assert!(!stale_vst3.exists());
    assert!(engine.preflight_scan().stale_shells.is_empty());

    let _ = fs::remove_dir_all(&root);
}

struct RecordingSigner(Arc<Mutex<Vec<SigningArtifact>>>);
impl SigningHook for RecordingSigner {
    fn sign(&self, artifact: &SigningArtifact) -> Result<(), InstallerError> {
        self.0.lock().unwrap().push(artifact.clone());
        Ok(())
    }
}

#[test]
fn packaging_factory_emits_standalone_os_packages_nix_flake_and_sync_manifest() {
    let root = temp_test_dir("packaging-factory");
    let src_linux_vst3 = root.join("inputs/Demo.vst3");
    fs::create_dir_all(src_linux_vst3.join("Contents/x86_64-linux")).unwrap();
    fs::write(
        src_linux_vst3.join("Contents/x86_64-linux/Demo.so"),
        b"ELF_STUB",
    )
    .unwrap();

    let src_win_clap = root.join("inputs/win-clap");
    fs::create_dir_all(src_win_clap.join("assets")).unwrap();
    fs::write(src_win_clap.join("Demo.clap"), b"PE_STUB").unwrap();
    fs::write(src_win_clap.join("assets/index.html"), b"<html></html>").unwrap();

    let src_mac_vst3 = root.join("inputs/mac/Demo.vst3");
    fs::create_dir_all(src_mac_vst3.join("Contents/MacOS")).unwrap();
    fs::write(src_mac_vst3.join("Contents/MacOS/Demo"), b"MACHO_STUB").unwrap();

    let plan = PackagingPlan {
        release_id: "rel-0.2.70".to_owned(),
        shell_version: "0.2.70".to_owned(),
        published_at: "2027-01-01T22:00:00Z".to_owned(),
        hub_origin: "https://plugins.example.org".to_owned(),
        plugins: vec![PackagePluginSpec {
            slug: "demo-synth".to_owned(),
            name: "Demo Synth".to_owned(),
            group: "Instruments".to_owned(),
            category: "Synth".to_owned(),
            tagline: "Demo wavetable synthesizer.".to_owned(),
            preview_url: String::new(),
            dev_notes: "Initial release.".to_owned(),
            plugin_version: "1.0.0".to_owned(),
            rev: "deadbee".to_owned(),
            artifacts: vec![
                PackageArtifactInput {
                    os: TargetOs::Linux,
                    format: PluginFormat::Vst3,
                    source_path: src_linux_vst3,
                    filename: None,
                    download_url: None,
                },
                PackageArtifactInput {
                    os: TargetOs::Windows,
                    format: PluginFormat::Clap,
                    source_path: src_win_clap,
                    filename: None,
                    download_url: None,
                },
                PackageArtifactInput {
                    os: TargetOs::Macos,
                    format: PluginFormat::Vst3,
                    source_path: src_mac_vst3,
                    filename: None,
                    download_url: None,
                },
            ],
        }],
        nix: NixPackagingOptions::default(),
    };

    let vendor = VendorConfig {
        vendor_name: "Acme Sound".to_owned(),
        product_line: "Acme Plug-Ins".to_owned(),
        ..VendorConfig::default()
    };
    let signed = Arc::new(Mutex::new(Vec::new()));
    let signer = RecordingSigner(Arc::clone(&signed));
    let out_dir = root.join("dist");

    let factory = PackagingFactory::new(&vendor, &signer);
    let outputs = factory.emit(&plan, &out_dir).expect("emit packages");

    assert_eq!(outputs.linux_tarballs.len(), 1);
    assert!(outputs.linux_tarballs[0].is_file());
    assert_eq!(outputs.windows_kits.len(), 1);
    assert!(outputs.windows_kits[0].join("Install-CLAP.cmd").is_file());
    assert_eq!(outputs.macos_staging_dirs.len(), 1);
    assert!(outputs.macos_staging_dirs[0].join("build-pkg.sh").is_file());
    assert_eq!(signed.lock().unwrap().len(), 3);

    let flake = fs::read_to_string(outputs.nix_flake_path.as_ref().unwrap()).unwrap();
    assert!(flake.contains("webkitgtk_4_1"));
    assert!(flake.contains("gtk3"));
    assert!(flake.contains("libsoup_3"));
    assert!(flake.contains("glib"));
    assert!(flake.contains("''${WEBKIT_DISABLE_DMABUF_RENDERER:-${defaultDisableDmabuf}}"));
    assert!(flake.contains("reaper-wrapped"));
    assert!(!flake.contains("packages.${system} = {\n        default = pkgs.callPackage ./default.nix { inherit runtimeLibs; defaultDisableDmabuf"));

    let ps1 = fs::read_to_string(outputs.windows_kits[0].join("Install-CLAP.ps1")).unwrap();
    assert!(ps1.is_ascii());
    assert!(ps1.contains("\r\n"));
    assert!(ps1.contains("manifold-editor.exe"));
    assert!(ps1.contains("WebView2Loader.dll"));

    let manifest_raw = fs::read_to_string(&outputs.manifest_path).unwrap();
    let parsed: InstallerManifest = serde_json::from_str(&manifest_raw).unwrap();
    assert_eq!(parsed.release_id, "rel-0.2.70");
    let linux_art = parsed.plugins[0]
        .formats
        .artifact(TargetOs::Linux, PluginFormat::Vst3)
        .expect("linux vst3 artifact");
    assert!(linux_art.filename.ends_with(".zip"));
    assert_eq!(outputs.sync_zips.len(), 3);

    // Round-trip: serve the factory's own sync ZIP and manifest through DefaultInstallerEngine.
    let linux_zip_bytes = fs::read(&outputs.sync_zips[0]).unwrap();
    let mut downloads = BTreeMap::new();
    downloads.insert(
        "/api/v1/installer/download/demo-synth/linux/vst3".to_owned(),
        (linux_zip_bytes, linux_art.raw_sha256.clone(), None),
    );
    let rt_manifest_json = manifest_raw.replace("https://plugins.example.org", "__ORIGIN__");
    let (origin, server) = spawn_mock_server(rt_manifest_json, downloads, "tok_rt".to_owned(), 2);
    let rt_paths = InstallPaths {
        vst3_dir: root.join("rt-vst3"),
        clap_dir: root.join("rt-clap"),
        state_dir: root.join("rt-state"),
    };
    let engine = DefaultInstallerEngine::new(rt_paths.clone());
    let fetched = engine
        .fetch_manifest(&origin, "tok_rt", TargetOs::Linux)
        .expect("fetch factory manifest");
    let rt_report = engine
        .install_payloads(
            &InstallRequest {
                manifest: fetched,
                bearer_token: "tok_rt".to_owned(),
                os: TargetOs::Linux,
                slugs: vec!["demo-synth".to_owned()],
                formats: vec![PluginFormat::Vst3],
            },
            &mut |_| {},
        )
        .expect("install factory sync zip");
    server.join().unwrap();
    assert_eq!(rt_report.items.len(), 1);
    assert_eq!(
        fs::read(
            rt_paths
                .vst3_dir
                .join("Demo.vst3/Contents/x86_64-linux/Demo.so")
        )
        .unwrap(),
        b"ELF_STUB"
    );

    let generic = GenericVendorAdapter;
    let generic_out = root.join("dist-generic");
    let _ = PackagingFactory::new(&generic, &NoopSigningHook)
        .emit(&plan, &generic_out)
        .unwrap();
    let generic_flake = fs::read_to_string(generic_out.join("nix/flake.nix")).unwrap();
    assert!(!generic_flake.contains("Acme Sound"));
    assert!(generic_flake.contains("Manifold Audio"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn clap_assets_merge_preserves_user_presets_and_rolls_back_on_partial_failure() {
    let root = temp_test_dir("clap-merge-rollback");
    let paths = InstallPaths {
        vst3_dir: root.join("vst3"),
        clap_dir: root.join("clap"),
        state_dir: root.join("state"),
    };
    fs::create_dir_all(paths.clap_dir.join("assets/UserPresets")).unwrap();
    fs::write(
        paths.clap_dir.join("assets/UserPresets/my-patch.json"),
        b"{\"user\":true}",
    )
    .unwrap();
    fs::write(paths.clap_dir.join("Alpha.clap"), b"OLD_ALPHA").unwrap();

    let mut zip = ZipBuilder::default();
    zip.add_file("Alpha.clap", 0o755, b"NEW_ALPHA".to_vec());
    zip.add_file("assets/alpha/ui.html", 0o644, b"<h1>Alpha</h1>".to_vec());
    let zip_bytes = zip.finish().unwrap();
    let zip_sha = sha256_bytes_hex(&zip_bytes);

    let manifest_json = format!(
        r#"{{
  "schemaVersion": 1,
  "hubOrigin": "__ORIGIN__",
  "releaseId": "rel-2",
  "plugins": [
    {{
      "slug": "alpha",
      "name": "Alpha",
      "formats": {{
        "clap": {{
          "filename": "alpha.zip",
          "downloadUrl": "/api/v1/installer/download/alpha/linux/clap",
          "sizeBytes": {},
          "rawSha256": "{zip_sha}",
          "provisioned": false
        }}
      }}
    }},
    {{
      "slug": "beta",
      "name": "Beta",
      "formats": {{
        "clap": {{
          "filename": "beta.zip",
          "downloadUrl": "/api/v1/installer/download/beta/linux/clap",
          "sizeBytes": 10,
          "rawSha256": "{zip_sha}",
          "provisioned": false
        }}
      }}
    }}
  ]
}}"#,
        zip_bytes.len()
    );

    // 1. Install alpha + missing beta -> beta 404 rolls back Alpha.clap AND preserves UserPresets!
    let mut downloads = BTreeMap::new();
    downloads.insert(
        "/api/v1/installer/download/alpha/linux/clap".to_owned(),
        (zip_bytes.clone(), zip_sha.clone(), None),
    );
    let (origin, server) = spawn_mock_server(manifest_json.clone(), downloads, "tok".to_owned(), 3);
    let engine = DefaultInstallerEngine::new(paths.clone());
    let manifest = engine
        .fetch_manifest(&origin, "tok", TargetOs::Linux)
        .unwrap();
    let err = engine
        .install_payloads(
            &InstallRequest {
                manifest: manifest.clone(),
                bearer_token: "tok".to_owned(),
                os: TargetOs::Linux,
                slugs: vec!["alpha".to_owned(), "beta".to_owned()],
                formats: vec![PluginFormat::Clap],
            },
            &mut |_| {},
        )
        .expect_err("second artifact 404 must roll back first");
    server.join().unwrap();
    assert!(matches!(err, InstallerError::Http(_)));
    assert_eq!(
        fs::read(paths.clap_dir.join("Alpha.clap")).unwrap(),
        b"OLD_ALPHA"
    );
    assert!(!paths.clap_dir.join("assets/alpha/ui.html").exists());
    assert_eq!(
        fs::read(paths.clap_dir.join("assets/UserPresets/my-patch.json")).unwrap(),
        b"{\"user\":true}"
    );

    // 2. Install alpha alone -> succeeds and preserves assets/UserPresets/my-patch.json!
    let mut downloads2 = BTreeMap::new();
    downloads2.insert(
        "/api/v1/installer/download/alpha/linux/clap".to_owned(),
        (zip_bytes, zip_sha, None),
    );
    let (origin2, server2) = spawn_mock_server(manifest_json, downloads2, "tok".to_owned(), 2);
    let manifest2 = engine
        .fetch_manifest(&origin2, "tok", TargetOs::Linux)
        .unwrap();
    engine
        .install_payloads(
            &InstallRequest {
                manifest: manifest2,
                bearer_token: "tok".to_owned(),
                os: TargetOs::Linux,
                slugs: vec!["alpha".to_owned()],
                formats: vec![PluginFormat::Clap],
            },
            &mut |_| {},
        )
        .expect("single alpha clap install");
    server2.join().unwrap();
    assert_eq!(
        fs::read(paths.clap_dir.join("Alpha.clap")).unwrap(),
        b"NEW_ALPHA"
    );
    assert_eq!(
        fs::read(paths.clap_dir.join("assets/alpha/ui.html")).unwrap(),
        b"<h1>Alpha</h1>"
    );
    assert_eq!(
        fs::read(paths.clap_dir.join("assets/UserPresets/my-patch.json")).unwrap(),
        b"{\"user\":true}"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn bearer_token_is_stripped_for_cross_origin_downloads() {
    let root = temp_test_dir("cross-origin-bearer");
    let paths = InstallPaths {
        vst3_dir: root.join("vst3"),
        clap_dir: root.join("clap"),
        state_dir: root.join("state"),
    };

    let mut zip = ZipBuilder::default();
    zip.add_file(
        "CdnSynth.vst3/Contents/x86_64-linux/CdnSynth.so",
        0o755,
        b"CDN_BIN".to_vec(),
    );
    let zip_bytes = zip.finish().unwrap();
    let zip_sha = sha256_bytes_hex(&zip_bytes);

    // Separate "CDN" listener on a distinct port that records whether Authorization was leaked.
    let cdn_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let cdn_port = cdn_listener.local_addr().unwrap().port();
    let cdn_saw_auth = Arc::new(Mutex::new(false));
    let cdn_saw_auth_clone = Arc::clone(&cdn_saw_auth);
    let zip_bytes_cdn = zip_bytes.clone();
    let cdn_handle = thread::spawn(move || {
        let (mut stream, _) = cdn_listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
                break;
            }
            if line.to_ascii_lowercase().starts_with("authorization:") {
                *cdn_saw_auth_clone.lock().unwrap() = true;
            }
        }
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            zip_bytes_cdn.len()
        );
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.write_all(&zip_bytes_cdn);
    });

    let manifest_json = format!(
        r#"{{
  "schemaVersion": 1,
  "hubOrigin": "__ORIGIN__",
  "releaseId": "rel-cdn",
  "plugins": [{{
    "slug": "cdn-synth",
    "name": "CDN Synth",
    "formats": {{
      "vst3": {{
        "filename": "cdn.zip",
        "downloadUrl": "http://127.0.0.1:{cdn_port}/cdn/cdn-synth.zip",
        "sizeBytes": {},
        "rawSha256": "{zip_sha}",
        "provisioned": false
      }}
    }}
  }}]
}}"#,
        zip_bytes.len()
    );
    let (hub_origin, hub_server) = spawn_mock_server(
        manifest_json,
        BTreeMap::new(),
        "secret_hub_tok".to_owned(),
        1,
    );

    let engine = DefaultInstallerEngine::new(paths.clone());
    let manifest = engine
        .fetch_manifest(&hub_origin, "secret_hub_tok", TargetOs::Linux)
        .unwrap();
    engine
        .install_payloads(
            &InstallRequest {
                manifest,
                bearer_token: "secret_hub_tok".to_owned(),
                os: TargetOs::Linux,
                slugs: vec!["cdn-synth".to_owned()],
                formats: vec![PluginFormat::Vst3],
            },
            &mut |_| {},
        )
        .expect("cross-origin CDN download without bearer succeeds");

    hub_server.join().unwrap();
    cdn_handle.join().unwrap();
    assert!(
        !*cdn_saw_auth.lock().unwrap(),
        "Hub Bearer token must NEVER be sent to a different origin/port!"
    );

    let _ = fs::remove_dir_all(&root);
}
