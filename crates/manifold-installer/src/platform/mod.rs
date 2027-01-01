//! Native zero-WebView top-level `680x420` strictly non-resizable window presenters.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod win32;
#[cfg(target_os = "linux")]
mod x11;

use crate::ui::InstallerApp;

/// Open the strictly fixed `680x420` non-resizable native installer window and
/// run until closed. Zero WebKitGTK, zero WebView2, zero GTK, zero GL.
pub fn run_native_window(app: InstallerApp) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        x11::run(app)
    }
    #[cfg(target_os = "windows")]
    {
        win32::run(app)
    }
    #[cfg(target_os = "macos")]
    {
        macos::run(app)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = app;
        Err("native top-level presenter not implemented for this OS; use --headless".into())
    }
}
