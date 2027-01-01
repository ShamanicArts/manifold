//! Swappable Studio Sync Installer UI frontends driving [`manifold_installer_core::InstallerPort`].
//!
//! - **Default (`native-ui`):** Zero-WebView `egui 0.36` + CPU framebuffer (`680x420`
//!   strictly non-resizable) on pure `x11rb` / Win32 GDI / AppKit.
//! - **Headless (`--headless`):** Same `InstallerPort` for CI, SSH, and NixOS automation.
//! - **Opt-In WebView (`--features webview-ui`):** `wry` HTML/CSS/JS frontend over
//!   [`InstallerRpcBridge`], automatically falling back to Native if WebKitGTK/WebView2
//!   is absent.

pub mod headless;
pub mod platform;
pub mod sprite;
pub mod tui;
pub mod ui;
pub mod webview;

use std::path::PathBuf;
use std::sync::Arc;

use manifold_installer_core::{
    AudioDeckPort, BrandAdapter, DefaultInstallerEngine, InstallPaths, InstallerPort,
    SilentAudioDeck, SimulatedAudioDeck, TargetOs,
};

use crate::headless::{flag_value, run_headless};
use crate::ui::InstallerApp;

/// Launch entry point shared by the generic `manifold-installer` binary and
/// branded downstream consumers (which pass their own [`BrandAdapter`]).
pub fn run_cli(brand: Arc<dyn BrandAdapter>, args: &[String]) -> Result<(), String> {
    let paths = resolve_install_paths(args);
    let port: Arc<dyn InstallerPort> = Arc::new(DefaultInstallerEngine::with_transport(
        paths,
        brand.stale_shell_names(),
        Arc::new(manifold_installer_core::SystemHttpTransport),
    ));

    if args.iter().any(|a| a == "--headless") {
        let filtered: Vec<String> = args
            .iter()
            .filter(|a| a.as_str() != "--headless")
            .cloned()
            .collect();
        return run_headless(port, brand, &filtered);
    }

    if args.iter().any(|a| a == "--tui") {
        return tui::run_tui(
            port,
            brand,
            flag_value(args, "--hub"),
            flag_value(args, "--token").or_else(|| std::env::var("MANIFOLD_HUB_TOKEN").ok()),
            args.iter().any(|a| a == "--render-frame"),
            args.iter().any(|a| a == "--kitty-graphics"),
        );
    }

    if let Some(preview_dir) = flag_value(args, "--render-preview") {
        let dir = PathBuf::from(preview_dir);
        let audio: Box<dyn AudioDeckPort> = Box::new(SimulatedAudioDeck::new(true));
        let mut app = InstallerApp::new(
            Arc::clone(&port),
            Arc::clone(&brand),
            audio,
            flag_value(args, "--hub"),
            flag_value(args, "--token"),
        );
        app.set_manifest_for_preview(demo_preview_manifest());
        for skin_id in ["metal", "pc98", "manga"] {
            let out_path = dir.join(format!("installer-{skin_id}.png"));
            app.save_preview_png(skin_id, &out_path)?;
        }
        app.set_install_takeover_preview(true);
        for (idx, kind) in manifold_installer_core::PortalKind::ALL.iter().enumerate() {
            app.set_portal_kind(*kind);
            app.save_preview_png(
                "metal",
                &dir.join(format!("installer-portal-{}.png", idx + 1)),
            )?;
        }
        app.set_portal_kind(manifold_installer_core::PortalKind::VoidCorridor);
        app.save_preview_png("metal", &dir.join("installer-installing.png"))?;
        return Ok(());
    }

    if let Some(html_path) = flag_value(args, "--webview-html") {
        let html = std::fs::read_to_string(&html_path)
            .map_err(|e| format!("failed to read --webview-html `{html_path}`: {e}"))?;
        match webview::try_run_webview(Arc::clone(&port), brand.window_title(), &html) {
            Ok(()) => return Ok(()),
            Err(err) => {
                eprintln!(
                    "[manifold-installer] WebView unavailable ({err}); launching zero-WebView native frontend."
                );
            }
        }
    }

    let audio = build_audio_deck(brand.as_ref());
    let app = InstallerApp::new(
        port,
        brand,
        audio,
        flag_value(args, "--hub"),
        flag_value(args, "--token").or_else(|| std::env::var("MANIFOLD_HUB_TOKEN").ok()),
    );
    platform::run_native_window(app)
}

fn build_audio_deck(brand: &dyn BrandAdapter) -> Box<dyn AudioDeckPort> {
    #[cfg(feature = "audio-deck")]
    if let Some(ogg) = brand.audio_track_ogg() {
        match manifold_installer_core::CpalOggAudioDeck::from_ogg_bytes(ogg, false) {
            Ok(deck) => return Box::new(deck),
            Err(err) => {
                eprintln!("[manifold-installer] audio deck unavailable ({err}); continuing muted.");
            }
        }
    }
    let _ = brand;
    Box::new(SilentAudioDeck::default())
}

fn demo_preview_manifest() -> manifold_installer_core::InstallerManifest {
    use manifold_installer_core::{AccountSummary, InboxFix, InstallerManifest, ManifestPlugin};
    InstallerManifest {
        schema_version: 1,
        release_id: "2027.01.01-n4".to_owned(),
        shell_version: "0.2.70-nightly.20270101.4".to_owned(),
        os: TargetOs::current().as_str().to_owned(),
        account: AccountSummary {
            id: "demo".to_owned(),
            handle: "operator".to_owned(),
            display_name: "Operator".to_owned(),
            token_prefix: "MFLD-OPER-0001".to_owned(),
        },
        inbox_fixes: vec![InboxFix {
            code: "BUG-0001".to_owned(),
            plugin_slug: "spectral-fx".to_owned(),
            plugin_name: "Spectral FX".to_owned(),
            status: "fixed".to_owned(),
            summary: "Auto-enabled XWayland DMABUF guard on Linux".to_owned(),
            tester_reply: "Verified clean on NixOS REAPER".to_owned(),
            fixed_in_release: "0.2.70-nightly.20270101.4".to_owned(),
            updated_at: "2027-01-01T21:00:00Z".to_owned(),
        }],
        plugins: vec![
            ManifestPlugin {
                slug: "wavetable-synth".to_owned(),
                name: "Wavetable Synth".to_owned(),
                group: "Flagship Instruments".to_owned(),
                category: "Synth".to_owned(),
                tagline: "Polyphonic wavetable & morphing spectral instrument.".to_owned(),
                dev_notes: "Atomic VST3/CLAP swap. Zero runaway feedback tails verified."
                    .to_owned(),
                plugin_version: "0.2.70".to_owned(),
                rev: "862d9787".to_owned(),
                badge: "n.4".to_owned(),
                ..ManifestPlugin::default()
            },
            ManifestPlugin {
                slug: "live-script-synth".to_owned(),
                name: "Live Script Synth".to_owned(),
                group: "Flagship Instruments".to_owned(),
                category: "Live Code".to_owned(),
                tagline: "Hot-swappable JS & YDSP JIT authoring synthesizer.".to_owned(),
                dev_notes: "Includes atomic rollback keeping audio glitch-free on edit.".to_owned(),
                plugin_version: "0.2.70".to_owned(),
                rev: "862d9787".to_owned(),
                badge: "NEW".to_owned(),
                ..ManifestPlugin::default()
            },
            ManifestPlugin {
                slug: "spectral-fx".to_owned(),
                name: "Spectral FX".to_owned(),
                group: "FX & Modulation".to_owned(),
                category: "Harmonizer".to_owned(),
                tagline: "4-voice MIDI spectral harmonizer & granular bus.".to_owned(),
                dev_notes: "Includes BUG-0001: XWayland auto-DMABUF guard active.".to_owned(),
                plugin_version: "0.2.70".to_owned(),
                rev: "862d9787".to_owned(),
                badge: "FIX BUG-0001".to_owned(),
                ..ManifestPlugin::default()
            },
            ManifestPlugin {
                slug: "tape-delay".to_owned(),
                name: "Tape Delay".to_owned(),
                group: "FX & Modulation".to_owned(),
                category: "Delay".to_owned(),
                tagline: "Unity small-signal saturated varispeed dub delay.".to_owned(),
                dev_notes: "Calibrated saturation curve eliminates feedback ringing.".to_owned(),
                plugin_version: "0.2.70".to_owned(),
                rev: "862d9787".to_owned(),
                badge: "n.4".to_owned(),
                ..ManifestPlugin::default()
            },
        ],
        ..InstallerManifest::default()
    }
}

fn resolve_install_paths(args: &[String]) -> InstallPaths {
    let mut paths = InstallPaths::default_for(TargetOs::current());
    if let Some(vst3) = flag_value(args, "--vst3-dir") {
        paths.vst3_dir = PathBuf::from(vst3);
    }
    if let Some(clap) = flag_value(args, "--clap-dir") {
        paths.clap_dir = PathBuf::from(clap);
    }
    if let Some(state) = flag_value(args, "--state-dir") {
        paths.state_dir = PathBuf::from(state);
    }
    paths
}
