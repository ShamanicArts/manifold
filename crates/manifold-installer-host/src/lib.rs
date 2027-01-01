//! Generic, reusable installer host adapters over [`manifold_installer_core::InstallerPort`].
//!
//! Downstream studios and open-source plug-in distributors plug their own UI
//! into one of three swappable adapters:
//! - **Zero-WebView Native Window Host ([`host`], [`platform`]):** Implement
//!   [`NativeInstallerApp`] and call [`run_native_app`] to render any `egui 0.36`
//!   UI straight into a CPU framebuffer (`x11rb` on Linux, Win32 GDI on Windows,
//!   Cocoa `NSWindow` + `CGImage` on macOS) — zero WebKitGTK, zero WebView2,
//!   zero GTK, zero GPU driver required.
//! - **Stock Utility UI ([`default_ui::StockInstallerApp`]):** Minimal,
//!   brand-neutral Manifold installer UI for generic SDK consumers.
//! - **Headless CLI ([`headless`]):** Non-interactive `preflight`, `purge`,
//!   `manifest`, `install`, `diag`, and `package` automation (`--json`).
//! - **Optional WebView Host ([`webview`], `--features webview-ui`):** Hosts
//!   consumer HTML/CSS/JS over [`InstallerRpcBridge`], returning `Err` if the
//!   system WebView runtime is absent so callers can fall back cleanly to Native.

pub mod default_ui;
pub mod headless;
pub mod host;
pub mod platform;
pub mod webview;

pub use default_ui::StockInstallerApp;
pub use host::{NativeHostRunner, NativeInstallerApp, NativeWindowConfig};
pub use manifold_installer_core as core;
pub use manifold_native_gui::egui;
pub use manifold_native_gui::raster::Raster;
pub use platform::run_native_app;
pub use webview::InstallerRpcBridge;

use std::path::PathBuf;
use std::sync::Arc;

use manifold_installer_core::{
    DefaultInstallerEngine, InstallPaths, InstallerPort, SystemHttpTransport, TargetOs,
    VendorAdapter,
};

use crate::headless::{flag_value, run_headless};

/// Generic CLI entry point for the stock `manifold-installer-host` binary.
pub fn run_stock_cli(vendor: Arc<dyn VendorAdapter>, args: &[String]) -> Result<(), String> {
    let paths = resolve_install_paths(args);
    let port: Arc<dyn InstallerPort> = Arc::new(DefaultInstallerEngine::with_transport(
        paths,
        vendor.stale_shell_names(),
        Arc::new(SystemHttpTransport),
    ));

    if args.iter().any(|a| a == "--headless") {
        let filtered: Vec<String> = args
            .iter()
            .filter(|a| a.as_str() != "--headless")
            .cloned()
            .collect();
        return run_headless(port, vendor, &filtered);
    }

    let hub = flag_value(args, "--hub").or_else(|| vendor.default_hub_origin().map(str::to_owned));
    let token = flag_value(args, "--token").or_else(|| std::env::var("MANIFOLD_HUB_TOKEN").ok());

    if let Some(html_path) = flag_value(args, "--webview-html") {
        let html = std::fs::read_to_string(&html_path)
            .map_err(|e| format!("failed to read --webview-html `{html_path}`: {e}"))?;
        let cfg = NativeWindowConfig::new(vendor.product_line(), 680, 440, false);
        match webview::try_run_webview(Arc::clone(&port), &cfg, &html) {
            Ok(()) => return Ok(()),
            Err(err) => {
                eprintln!(
                    "[manifold-installer-host] WebView unavailable ({err}); falling back to native UI."
                );
            }
        }
    }

    let app = StockInstallerApp::new(vendor, Arc::clone(&port), hub, token);
    run_native_app(app, port)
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
