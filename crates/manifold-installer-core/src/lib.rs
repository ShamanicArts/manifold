//! Generic, brand-free MIT packaging factory and plug-in installer engine for Manifold.
//!
//! Strictly Ports & Adapters with zero GUI dependencies and zero hardcoded
//! vendor branding, URLs, or secrets:
//! - [`VendorAdapter`] / [`VendorConfig`]: pluggable vendor name, product line,
//!   support URL, and legacy shell cleanup list.
//! - [`SigningHook`] / [`CommandSigningHook`]: optional developer-owned code
//!   signing (`signtool`, `codesign`, `gpg`).
//! - [`PackagingFactory`]: emits standalone OS packages (Linux `.tar.gz` +
//!   `install.sh` + optional Nix `flake.nix`/`default.nix`, Windows `.cmd`/`.ps1`
//!   kit, macOS `.pkg`/`.dmg` staging) and a sync `manifest.json` from a single
//!   [`PackagingPlan`].
//! - [`InstallerPort`] / [`DefaultInstallerEngine`]: zero-CMake HTTP transport
//!   (`TcpStream` / `WinHttp` / `curl`), SHA-256 verification, atomic VST3/CLAP
//!   installation preserving user presets and DAW projects, OS preflight checks,
//!   stale shell purging, inbox notices, and diagnostics kill-switch control.

pub mod archive;
pub mod engine;
pub mod http;
pub mod model;
pub mod packaging;
pub mod preflight;

pub use engine::DefaultInstallerEngine;
pub use http::{DownloadResult, HttpResponse, HttpTransport, SystemHttpTransport};
pub use model::*;
pub use packaging::{
    NixPackagingOptions, PackageArtifactInput, PackagePluginSpec, PackagingFactory,
    PackagingOutputs, PackagingPlan,
};
pub use preflight::{default_stale_shell_names, run_preflight_scan};
