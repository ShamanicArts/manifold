//! Generic zero-WebView top-level `egui 0.36` CPU-framebuffer window presenters.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod win32;
#[cfg(target_os = "linux")]
mod x11;

use std::sync::Arc;

use manifold_installer_core::InstallerPort;

use crate::host::{NativeHostRunner, NativeInstallerApp};

/// Host any [`NativeInstallerApp`] inside a zero-WebView native OS window
/// (Linux pure-Rust `x11rb`, Windows Win32 GDI, macOS Cocoa `NSWindow`/`CGImage`).
pub fn run_native_app<A: NativeInstallerApp>(
    app: A,
    engine: Arc<dyn InstallerPort>,
) -> Result<(), String> {
    let runner = NativeHostRunner::new(app, engine);
    run_native_runner(runner)
}

/// Host an already-constructed [`NativeHostRunner`] until the window closes.
pub fn run_native_runner<A: NativeInstallerApp>(runner: NativeHostRunner<A>) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        x11::run(runner)
    }
    #[cfg(target_os = "windows")]
    {
        win32::run(runner)
    }
    #[cfg(target_os = "macos")]
    {
        macos::run(runner)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = runner;
        Err("native top-level presenter not implemented for this OS; use --headless".into())
    }
}
