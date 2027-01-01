use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use manifold_installer_core::archive::{ZipBuilder, extract_zip_file, sha256_bytes_hex};
use manifold_installer_core::audio::{
    AudioDeckPort, PcmRingBuffer, ScopeAnalyzer, SimulatedAudioDeck,
};
use manifold_installer_core::{
    BrandConfig, DefaultInstallerEngine, GenericBrandAdapter, InscribeRequest, InstallPaths,
    InstallerError, InstallerPort, InstallerThemeSpec, NixPackagingOptions, NoopSigningHook,
    PackageArtifactInput, PackagePluginSpec, PackagingFactory, PackagingPlan, PluginFormat,
    SigningArtifact, SigningHook, TargetOs,
};

fn temp_test_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "manifold-installer-core-test-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn spawn_mock_hub(
    manifest_json: String,
    theme_json: String,
    downloads: BTreeMap<String, (Vec<u8>, String, Option<String>)>,
    expected_token: String,
    max_requests: usize,
) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock hub");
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

            if path == "/api/v1/installer/theme" {
                let body = theme_json.as_bytes();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.write_all(body);
                continue;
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
fn hub_manifest_theme_and_atomic_inscribe_preserve_user_presets() {
    let root = temp_test_dir("atomic-inscribe");
    let paths = InstallPaths {
        vst3_dir: root.join("vst3"),
        clap_dir: root.join("clap"),
        state_dir: root.join("state"),
    };
    fs::create_dir_all(&paths.vst3_dir).unwrap();
    fs::create_dir_all(&paths.clap_dir).unwrap();

    // Seed an existing older VST3 bundle, an unrelated plugin, and user presets.
    let old_vst3 = paths.vst3_dir.join("Chimera.vst3/Contents/x86_64-linux");
    fs::create_dir_all(&old_vst3).unwrap();
    fs::write(old_vst3.join("Chimera.so"), b"OLD_BINARY").unwrap();

    let unrelated = paths.vst3_dir.join("UnrelatedSynth.vst3");
    fs::create_dir_all(&unrelated).unwrap();
    fs::write(unrelated.join("keep.txt"), b"DO_NOT_TOUCH").unwrap();

    let user_presets = paths.vst3_dir.join("UserPresets");
    fs::create_dir_all(&user_presets).unwrap();
    fs::write(user_presets.join("my-bass.json"), b"{\"cutoff\":0.42}").unwrap();

    // Build a valid provisioned VST3 ZIP payload.
    let mut zip = ZipBuilder::default();
    zip.add_file(
        "Chimera.vst3/Contents/x86_64-linux/Chimera.so",
        0o755,
        b"NEW_BINARY_V2".to_vec(),
    );
    zip.add_file(
        "Chimera.vst3/Contents/Resources/assets/manifold-diagnostics.json",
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
  "shellVersion": "0.2.70-nightly.20270101.4",
  "publishedAt": "2027-01-01T21:00:00Z",
  "os": "linux",
  "account": {{ "id": "acc_1", "handle": "tester", "displayName": "Tester", "tokenPrefix": "MFLD-TEST-001" }},
  "capabilities": {{ "bugReport": true, "autoErrorCapture": true, "sentryTracing": false }},
  "inboxFixes": [
    {{
      "code": "FIX-42",
      "pluginSlug": "chimera",
      "pluginName": "Chimera",
      "status": "fixed",
      "summary": "XWayland DMABUF guard enabled automatically",
      "testerReply": "Verified on NixOS REAPER",
      "fixedInRelease": "0.2.70-nightly.20270101.4",
      "updatedAt": "2027-01-01T20:00:00Z"
    }}
  ],
  "plugins": [
    {{
      "slug": "chimera",
      "name": "Chimera",
      "category": "FX",
      "pluginVersion": "0.2.1",
      "rev": "abc1234",
      "badge": "FIX FIX-42",
      "formats": {{
        "vst3": {{
          "filename": "chimera-linux-vst3.zip",
          "downloadUrl": "__ORIGIN__/api/v1/installer/download/chimera/linux/vst3",
          "sizeBytes": {},
          "rawSha256": "raw-pre-provision-hash",
          "provisioned": true
        }}
      }}
    }}
  ],
  "eguiThemeSpecUrl": "__ORIGIN__/api/v1/installer/theme"
}}"#,
        zip_bytes.len()
    );

    let mut theme = InstallerThemeSpec::default_generic("TEST // SYNC");
    theme.window.width = 999; // Verify enforce_fixed_window locks back to 820x520!
    theme.window.resizable = true;
    let theme_json = serde_json::to_string(&theme).unwrap();

    let mut downloads = BTreeMap::new();
    downloads.insert(
        "/api/v1/installer/download/chimera/linux/vst3".to_owned(),
        (zip_bytes, zip_sha.clone(), Some("grt_test_99".to_owned())),
    );

    let (origin, server) = spawn_mock_hub(
        manifest_json,
        theme_json,
        downloads,
        "tok_secret_123".to_owned(),
        3,
    );

    let engine = DefaultInstallerEngine::new(paths.clone());
    let manifest = engine
        .fetch_manifest(&origin, "tok_secret_123", TargetOs::Linux)
        .expect("fetch manifest");
    assert_eq!(manifest.plugins.len(), 1);
    assert_eq!(engine.read_inbox_fixes().len(), 1);
    assert_eq!(engine.read_inbox_fixes()[0].code, "FIX-42");

    let fetched_theme = engine
        .fetch_theme(&manifest.egui_theme_spec_url, "tok_secret_123")
        .expect("fetch theme");
    assert_eq!(fetched_theme.window.width, 820);
    assert_eq!(fetched_theme.window.height, 520);
    assert!(!fetched_theme.window.resizable);

    let mut stages = Vec::new();
    let report = engine
        .inscribe_payloads(
            &InscribeRequest {
                manifest,
                bearer_token: "tok_secret_123".to_owned(),
                os: TargetOs::Linux,
                slugs: vec!["chimera".to_owned()],
                formats: vec![PluginFormat::Vst3],
            },
            &mut |p| stages.push(p.stage),
        )
        .expect("inscribe payloads");

    server.join().unwrap();

    assert_eq!(report.items.len(), 1);
    assert_eq!(report.items[0].sha256, zip_sha);
    assert_eq!(report.items[0].grant_id.as_deref(), Some("grt_test_99"));
    assert!(stages.iter().any(|s| s.contains("VERIFYING SHA-256")));

    // Binary updated atomically
    assert_eq!(
        fs::read(
            paths
                .vst3_dir
                .join("Chimera.vst3/Contents/x86_64-linux/Chimera.so")
        )
        .unwrap(),
        b"NEW_BINARY_V2"
    );
    // User presets & unrelated plugins untouched
    assert_eq!(
        fs::read(user_presets.join("my-bass.json")).unwrap(),
        b"{\"cutoff\":0.42}"
    );
    assert_eq!(
        fs::read(unrelated.join("keep.txt")).unwrap(),
        b"DO_NOT_TOUCH"
    );

    // Toggle diagnostics kill switch OFF then ON and verify JSON file updates
    let off = engine.set_diag_kill_switch(false).unwrap();
    assert!(!off.enabled);
    assert_eq!(off.updated_configs.len(), 1);
    let diag_raw = fs::read_to_string(
        paths
            .vst3_dir
            .join("Chimera.vst3/Contents/Resources/assets/manifold-diagnostics.json"),
    )
    .unwrap();
    assert!(diag_raw.contains("\"enabled\": false"));

    let on = engine.set_diag_kill_switch(true).unwrap();
    assert!(on.enabled);
    let diag_raw_on = fs::read_to_string(
        paths
            .vst3_dir
            .join("Chimera.vst3/Contents/Resources/assets/manifold-diagnostics.json"),
    )
    .unwrap();
    assert!(diag_raw_on.contains("\"enabled\": true"));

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
    let existing = paths.vst3_dir.join("Chimera.vst3/Contents/x86_64-linux");
    fs::create_dir_all(&existing).unwrap();
    fs::write(existing.join("Chimera.so"), b"KNOWN_GOOD").unwrap();

    let mut zip = ZipBuilder::default();
    zip.add_file(
        "Chimera.vst3/Contents/x86_64-linux/Chimera.so",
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
    "slug": "chimera",
    "name": "Chimera",
    "formats": {{
      "vst3": {{
        "filename": "chimera.zip",
        "downloadUrl": "__ORIGIN__/api/v1/installer/download/chimera/linux/vst3",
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
        "/api/v1/installer/download/chimera/linux/vst3".to_owned(),
        (
            zip_bytes,
            "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef".to_owned(),
            None,
        ),
    );

    let (origin, server) = spawn_mock_hub(
        manifest_json,
        "{}".to_owned(),
        downloads,
        "tok".to_owned(),
        2,
    );
    let engine = DefaultInstallerEngine::new(paths.clone());
    let manifest = engine
        .fetch_manifest(&origin, "tok", TargetOs::Linux)
        .unwrap();

    let err = engine
        .inscribe_payloads(
            &InscribeRequest {
                manifest,
                bearer_token: "tok".to_owned(),
                os: TargetOs::Linux,
                slugs: vec!["chimera".to_owned()],
                formats: vec![PluginFormat::Vst3],
            },
            &mut |_| {},
        )
        .expect_err("tampered download must fail");

    server.join().unwrap();
    assert!(matches!(err, InstallerError::IntegrityMismatch { .. }));
    assert_eq!(
        fs::read(existing.join("Chimera.so")).unwrap(),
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

    // Refusing out-of-root / non-stale path
    assert!(
        engine
            .purge_stale(std::slice::from_ref(&keep_file))
            .is_err()
    );
    assert!(keep_file.exists());

    // Valid stale shell purges cleanly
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
            group: "Flagship Instruments".to_owned(),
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

    let brand = BrandConfig {
        vendor_name: "Acme Sound".to_owned(),
        product_line: "Acme Studio".to_owned(),
        window_title: "ACME // SYNC".to_owned(),
        ..BrandConfig::default()
    };
    let signed = Arc::new(Mutex::new(Vec::new()));
    let signer = RecordingSigner(Arc::clone(&signed));
    let out_dir = root.join("dist");

    let factory = PackagingFactory::new(&brand, &signer);
    let outputs = factory.emit(&plan, &out_dir).expect("emit packages");

    assert_eq!(outputs.linux_tarballs.len(), 1);
    assert!(outputs.linux_tarballs[0].is_file());
    assert_eq!(outputs.windows_kits.len(), 1);
    assert!(outputs.windows_kits[0].join("Install-CLAP.cmd").is_file());
    assert_eq!(outputs.macos_staging_dirs.len(), 1);
    assert!(outputs.macos_staging_dirs[0].join("build-pkg.sh").is_file());
    assert_eq!(signed.lock().unwrap().len(), 3);

    // Nix derivation bundles WebKitGTK 4.1 + GTK3 + libsoup_3 + glib + DMABUF env override
    let flake = fs::read_to_string(outputs.nix_flake_path.as_ref().unwrap()).unwrap();
    assert!(flake.contains("webkitgtk_4_1"));
    assert!(flake.contains("gtk3"));
    assert!(flake.contains("libsoup_3"));
    assert!(flake.contains("glib"));
    assert!(flake.contains("WEBKIT_DISABLE_DMABUF_RENDERER"));
    assert!(flake.contains("reaper-wrapped"));

    // Windows scripts are pure ASCII with CRLF line endings
    let ps1 = fs::read_to_string(outputs.windows_kits[0].join("Install-CLAP.ps1")).unwrap();
    assert!(ps1.is_ascii());
    assert!(ps1.contains("\r\n"));

    // Studio Sync manifest round-trips cleanly
    let manifest_raw = fs::read_to_string(&outputs.manifest_path).unwrap();
    let parsed: manifold_installer_core::InstallerManifest =
        serde_json::from_str(&manifest_raw).unwrap();
    assert_eq!(parsed.release_id, "rel-0.2.70");
    assert_eq!(parsed.plugins.len(), 1);
    assert!(
        parsed.plugins[0]
            .formats
            .artifact(TargetOs::Linux, PluginFormat::Vst3)
            .is_some()
    );

    // Verify generic brand adapter contains zero custom consumer branding
    let generic = GenericBrandAdapter;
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
fn lock_free_pcm_ring_and_snare_analyzer_work_without_hardware() {
    let ring = PcmRingBuffer::new(256);
    for i in 0..512 {
        let s = if i % 2 == 0 { 0.85 } else { -0.85 };
        ring.push(s);
    }
    let mut out = [0.0f32; 128];
    let n = ring.drain_latest(&mut out);
    assert_eq!(n, 128);

    let mut analyzer = ScopeAnalyzer::new();
    let mut snap = analyzer.ingest(true, &out[..n]);
    for _ in 0..4 {
        snap = analyzer.ingest(true, &out[..n]);
    }
    assert!(snap.playing);
    assert!(snap.rms > 0.5);
    assert!(snap.snare_energy > 0.5);

    let mut sim = SimulatedAudioDeck::new(true);
    let sim_snap = sim.snapshot();
    assert!(sim_snap.playing);
    assert!(sim_snap.waveform.iter().any(|&v| v.abs() > 0.05));
    let _ = Path::new(".");
}

#[test]
fn ascii_portal_buffer_renders_all_six_portals_and_carves_ansi_box() {
    use manifold_installer_core::{
        AsciiPortalBuffer, DEFAULT_PORTAL_COLS, DEFAULT_PORTAL_ROWS, PortalKind,
        PortalOverlayStatus,
    };

    let theme = InstallerThemeSpec::default_generic("TEST");
    let (_, skin) = theme.skin_or_default("metal");
    let mut buf = AsciiPortalBuffer::new(DEFAULT_PORTAL_COLS, DEFAULT_PORTAL_ROWS);
    let overlay = PortalOverlayStatus {
        header: "SYNC // TEST-REL".to_owned(),
        progress: 0.75,
        pieces_done: 48,
        pieces_total: 64,
        lines: vec![
            "[OK] demo.vst3 12.1 MiB sha256:7d82b63b..".to_owned(),
            "[SWAP] atomic -> ~/.vst3/Demo.vst3".to_owned(),
        ],
    };

    let mut plain_outputs = Vec::new();
    for kind in PortalKind::ALL {
        buf.render(kind, 1.5, Some(&overlay));
        let lines = buf.to_plain_lines();
        assert_eq!(lines.len(), DEFAULT_PORTAL_ROWS);
        for line in &lines {
            assert_eq!(line.chars().count(), DEFAULT_PORTAL_COLS);
        }
        let joined = lines.join("\n");
        assert!(joined.contains('┌') && joined.contains('┘'));
        assert!(joined.contains("PIECES ["));
        assert!(joined.contains(kind.label()));

        let ansi = buf.to_ansi_24bit(skin);
        assert!(ansi.contains("\x1b[38;2;"));
        plain_outputs.push(joined);
    }

    // All 6 portals must produce distinct visuals
    for i in 0..plain_outputs.len() {
        for j in (i + 1)..plain_outputs.len() {
            assert_ne!(plain_outputs[i], plain_outputs[j]);
        }
    }

    // Non-repeating shuffle bag visits all 6 portals per cycle with zero back-to-back repeats
    let mut deck = manifold_installer_core::PortalDeck::from_seed(42);
    let mut prev = None;
    for _cycle in 0..3 {
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..PortalKind::ALL.len() {
            let pick = deck.next_portal();
            assert_ne!(prev, Some(pick), "consecutive repeat across portal draws");
            seen.insert(pick as u8);
            prev = Some(pick);
        }
        assert_eq!(seen.len(), PortalKind::ALL.len());
    }
}
