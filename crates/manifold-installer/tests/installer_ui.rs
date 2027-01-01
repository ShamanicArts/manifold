use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use manifold_installer::ui::{ActiveTab, InstallerApp, WINDOW_HEIGHT, WINDOW_WIDTH};
use manifold_installer::webview::InstallerRpcBridge;
use manifold_installer_core::{
    AccountSummary, DefaultInstallerEngine, GenericBrandAdapter, InboxFix, InstallPaths,
    InstallerManifest, InstallerPort, ManifestPlugin, SimulatedAudioDeck,
};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let p = std::env::temp_dir().join(format!(
        "manifold-installer-ui-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&p).unwrap();
    p
}

fn sample_manifest() -> InstallerManifest {
    InstallerManifest {
        schema_version: 1,
        hub_origin: "https://hub.example.org".to_owned(),
        release_id: "2027.01.01-n4".to_owned(),
        shell_version: "0.2.70-nightly.20270101.4".to_owned(),
        os: "linux".to_owned(),
        account: AccountSummary {
            id: "acc_1".to_owned(),
            handle: "operator".to_owned(),
            display_name: "Operator".to_owned(),
            token_prefix: "MFLD-OPER-48A1".to_owned(),
        },
        inbox_fixes: vec![InboxFix {
            code: "FIX-104".to_owned(),
            plugin_slug: "chimera".to_owned(),
            plugin_name: "Chimera".to_owned(),
            status: "fixed".to_owned(),
            summary: "Auto-enabled XWayland DMABUF guard on Linux".to_owned(),
            tester_reply: "Confirmed working cleanly in REAPER".to_owned(),
            fixed_in_release: "0.2.70-nightly.20270101.4".to_owned(),
            updated_at: "2027-01-01T21:00:00Z".to_owned(),
        }],
        plugins: vec![
            ManifestPlugin {
                slug: "chimera".to_owned(),
                name: "Chimera".to_owned(),
                group: "FX & Modulation".to_owned(),
                category: "Harmonizer".to_owned(),
                tagline: "4-voice MIDI spectral harmonizer & granular texture engine.".to_owned(),
                dev_notes: "Includes FIX-104: XWayland DMABUF guard enabled automatically."
                    .to_owned(),
                plugin_version: "0.2.0".to_owned(),
                rev: "d19e134e".to_owned(),
                badge: "FIX FIX-104".to_owned(),
                ..ManifestPlugin::default()
            },
            ManifestPlugin {
                slug: "morphulator".to_owned(),
                name: "Morphulator".to_owned(),
                group: "Flagship Instruments".to_owned(),
                category: "Synth".to_owned(),
                tagline: "Voronoi kinetic morphing spectral synthesizer.".to_owned(),
                dev_notes: "Multi-slot MorphBank + live orbit physics.".to_owned(),
                plugin_version: "0.2.0".to_owned(),
                rev: "d19e134e".to_owned(),
                badge: "n.4".to_owned(),
                ..ManifestPlugin::default()
            },
            ManifestPlugin {
                slug: "vigor".to_owned(),
                name: "Vigor".to_owned(),
                group: "Flagship Instruments".to_owned(),
                category: "Synth".to_owned(),
                tagline: "Wavetable + physical modeling hybrid synthesizer.".to_owned(),
                dev_notes: "Validated across 18 presets with zero runaway tails.".to_owned(),
                plugin_version: "0.2.0".to_owned(),
                rev: "d19e134e".to_owned(),
                badge: "n.4".to_owned(),
                ..ManifestPlugin::default()
            },
            ManifestPlugin {
                slug: "glyph".to_owned(),
                name: "GLYPH".to_owned(),
                group: "Flagship Instruments".to_owned(),
                category: "Live Code".to_owned(),
                tagline: "Live-scripting DSP instrument with atomic hot-swap.".to_owned(),
                dev_notes: "Supports pure JS & YDSP JIT adapters.".to_owned(),
                plugin_version: "0.2.0".to_owned(),
                rev: "d19e134e".to_owned(),
                badge: "NEW".to_owned(),
                ..ManifestPlugin::default()
            },
        ],
        ..InstallerManifest::default()
    }
}

#[test]
fn native_framebuffer_renders_all_three_skins_and_four_tabs_at_locked_680x420() {
    let root = temp_dir("render-skins");
    let paths = InstallPaths {
        vst3_dir: root.join("vst3"),
        clap_dir: root.join("clap"),
        state_dir: root.join("state"),
    };
    fs::create_dir_all(&paths.vst3_dir).unwrap();
    fs::create_dir_all(&paths.clap_dir).unwrap();
    // Seed a stale shell so preflight badge is visible
    fs::create_dir_all(paths.vst3_dir.join("Manifold Graph.vst3")).unwrap();

    let port: Arc<dyn InstallerPort> = Arc::new(DefaultInstallerEngine::new(paths));
    let brand = Arc::new(GenericBrandAdapter);
    let audio = Box::new(SimulatedAudioDeck::new(true));
    let mut app = InstallerApp::new(port, brand, audio, None, Some("mfb_demo_token".to_owned()));
    app.set_manifest_for_preview(sample_manifest());

    let mut png_bytes = Vec::new();
    for skin in ["metal", "pc98", "manga"] {
        let out = root.join(format!("{skin}.png"));
        app.save_preview_png(skin, &out).expect("render png");
        let raw = fs::read(&out).unwrap();
        assert!(raw.len() > 2_000, "expected non-trivial PNG for {skin}");
        let decoder = png::Decoder::new(std::io::Cursor::new(&raw));
        let reader = decoder.read_info().unwrap();
        assert_eq!(reader.info().width, WINDOW_WIDTH);
        assert_eq!(reader.info().height, WINDOW_HEIGHT);
        png_bytes.push(raw);
    }

    // All 3 skins must render visually distinct frames
    assert_ne!(png_bytes[0], png_bytes[1]);
    assert_ne!(png_bytes[1], png_bytes[2]);
    assert_ne!(png_bytes[0], png_bytes[2]);

    // Switching across all 4 tabs + Backrooms Installing Takeover never changes 680x420
    for tab in [
        ActiveTab::Payloads,
        ActiveTab::Preflight,
        ActiveTab::Terminal,
        ActiveTab::Dip,
    ] {
        app.set_tab(tab);
        app.step_frame(Vec::new(), 0.5);
        assert_eq!(
            app.raster.size(),
            (WINDOW_WIDTH as usize, WINDOW_HEIGHT as usize)
        );
    }

    app.set_install_takeover_preview(true);
    let takeover_out = root.join("installing.png");
    app.save_preview_png("metal", &takeover_out)
        .expect("render installing takeover png");
    let takeover_bytes = fs::read(&takeover_out).unwrap();
    assert_ne!(takeover_bytes, png_bytes[0]);
    assert_eq!(
        app.raster.size(),
        (WINDOW_WIDTH as usize, WINDOW_HEIGHT as usize)
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rpc_bridge_and_headless_cli_drive_same_installer_port() {
    let root = temp_dir("rpc-headless");
    let paths = InstallPaths {
        vst3_dir: root.join("vst3"),
        clap_dir: root.join("clap"),
        state_dir: root.join("state"),
    };
    fs::create_dir_all(&paths.vst3_dir).unwrap();
    fs::create_dir_all(&paths.clap_dir).unwrap();
    fs::create_dir_all(paths.vst3_dir.join("Manifold Graph.vst3")).unwrap();

    let port: Arc<dyn InstallerPort> = Arc::new(DefaultInstallerEngine::new(paths.clone()));
    let bridge = InstallerRpcBridge::new(Arc::clone(&port));

    let scan = bridge.handle_json(r#"{"id":1,"method":"preflightScan","params":{}}"#);
    assert_eq!(scan["ok"], true);
    assert_eq!(scan["result"]["staleShells"].as_array().unwrap().len(), 1);

    let diag =
        bridge.handle_json(r#"{"id":2,"method":"setDiagKillSwitch","params":{"enabled":false}}"#);
    assert_eq!(diag["ok"], true);
    assert_eq!(diag["result"]["enabled"], false);

    let unknown = bridge.handle_json(r#"{"id":3,"method":"bogus","params":{}}"#);
    assert_eq!(unknown["ok"], false);

    // Headless CLI purge clears the stale shell through the exact same port
    let brand = Arc::new(GenericBrandAdapter);
    manifold_installer::headless::run_headless(
        Arc::clone(&port),
        brand.clone(),
        &["purge".to_owned(), "--json".to_owned()],
    )
    .expect("headless purge");
    assert!(port.preflight_scan().stale_shells.is_empty());

    // TUI adapter renders Kitty Graphics APC G and 24-bit half-block fallback + ANSI portal
    let rgba = vec![
        255u8, 64, 32, 255, 16, 200, 128, 255, 32, 48, 240, 255, 220, 220, 20, 255,
    ];
    let kitty = manifold_installer::tui::encode_kitty_graphics_rgba(&rgba, 2, 2, 4, 2);
    assert!(kitty.starts_with("\x1b_Ga=T,f=32,s=2,v=2"));
    let half = manifold_installer::tui::render_rgba_halfblock(&rgba, 2, 2, 2, 1);
    assert_eq!(half.len(), 1);
    assert!(half[0].contains('▀'));

    let selected_empty = std::collections::BTreeSet::new();
    let tui_install =
        manifold_installer::tui::render_tui_frame(&manifold_installer::tui::TuiFrameState {
            brand: brand.as_ref(),
            port: port.as_ref(),
            skin_id: "metal",
            portal_kind: manifold_installer_core::PortalKind::TorrentHorizon,
            manifest: None,
            selected: &selected_empty,
            install_mode: true,
            status_line: "SHA-256 VERIFIED",
            use_kitty: false,
        });
    assert!(tui_install.contains("06 TORRENT HORIZON"));
    assert!(tui_install.contains("PIECES ["));

    let _ = fs::remove_dir_all(&root);
}
