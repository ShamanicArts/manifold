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
//!   consumer HTML/CSS/JS over capability-gated [`InstallerRpcBridge`],
//!   returning `Err` if WebView initialization fails so callers can fall back
//!   cleanly to Native.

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
pub use webview::{InstallerRpcBridge, validate_rpc_http_request};

use std::sync::Arc;

use manifold_installer_core::{
    DefaultInstallerEngine, InstallPaths, InstallerPort, SystemHttpTransport, TargetOs,
    VendorAdapter,
};

use crate::headless::{ParsedCli, parse_cli_args, run_headless_parsed};

/// Generic CLI entry point for the stock `manifold-installer-host` binary.
pub fn run_stock_cli(vendor: Arc<dyn VendorAdapter>, args: &[String]) -> Result<(), String> {
    let parsed = parse_cli_args(args)?;
    let paths = resolve_install_paths(&parsed);
    let port: Arc<dyn InstallerPort> = Arc::new(DefaultInstallerEngine::with_transport(
        paths,
        vendor.stale_shell_names(),
        Arc::new(SystemHttpTransport),
    ));

    if parsed.headless {
        return run_headless_parsed(port, vendor, &parsed);
    }
    if let Some(extra) = &parsed.command {
        return Err(format!(
            "unexpected positional command `{extra}` without --headless"
        ));
    }

    let hub = parsed
        .hub
        .or_else(|| vendor.default_hub_origin().map(str::to_owned));
    let token = parsed
        .token
        .or_else(|| std::env::var("MANIFOLD_HUB_TOKEN").ok());

    if let Some(html_path) = &parsed.webview_html {
        let html = std::fs::read_to_string(html_path).map_err(|e| {
            format!(
                "failed to read --webview-html `{}`: {e}",
                html_path.display()
            )
        })?;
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

fn resolve_install_paths(parsed: &ParsedCli) -> InstallPaths {
    let mut paths = InstallPaths::default_for(TargetOs::current());
    if let Some(vst3) = &parsed.vst3_dir {
        paths.vst3_dir = vst3.clone();
    }
    if let Some(clap) = &parsed.clap_dir {
        paths.clap_dir = clap.clone();
    }
    if let Some(state) = &parsed.state_dir {
        paths.state_dir = state.clone();
    }
    paths
}
