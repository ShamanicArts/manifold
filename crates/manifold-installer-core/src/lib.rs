//! MIT-clean core packaging factory and Studio Sync installer engine for Manifold.
//!
//! Designed strictly with Ports & Adapters and **zero hardcoded brand strings,
//! URLs, or secrets**:
//! - [`BrandAdapter`] / [`BrandConfig`]: pluggable vendor identity, default
//!   skin art, audio loop, and window metadata.
//! - [`SigningHook`] / [`CommandSigningHook`]: optional developer-owned code
//!   signing (`signtool`, `codesign`, `gpg`).
//! - [`PackagingFactory`]: emits standalone OS installers (Linux `.tar.gz` +
//!   `install.sh` + optional Nix `flake.nix`/`default.nix`, Windows `.cmd`/`.ps1`
//!   kit, macOS `.pkg`/`.dmg` staging) **and** a Studio Sync `manifest.json`
//!   from a single [`PackagingPlan`].
//! - [`InstallerPort`] / [`DefaultInstallerEngine`]: zero-CMake HTTP transport
//!   (`TcpStream` / `WinHttp` / `curl`), SHA-256 verification, atomic plugin
//!   swaps that never touch user presets or DAW projects, OS preflight checks,
//!   stale shell purging, inbox fix summaries, and diagnostics kill-switch
//!   control.
//! - [`AudioDeckPort`]: optional native `cpal` + pure-Rust Ogg/Vorbis deck
//!   feeding a lock-free SPSC PCM ring buffer for oscilloscope rendering and
//!   snare-transient detection.

pub mod archive;
pub mod audio;
pub mod engine;
pub mod http;
pub mod model;
pub mod packaging;
pub mod portal;
pub mod preflight;

#[cfg(feature = "audio-deck")]
pub use audio::CpalOggAudioDeck;
pub use audio::{
    AudioDeckPort, AudioDeckSnapshot, PcmRingBuffer, SCOPE_SAMPLES, SilentAudioDeck,
    SimulatedAudioDeck,
};
pub use engine::DefaultInstallerEngine;
pub use http::{DownloadResult, HttpResponse, HttpTransport, SystemHttpTransport};
pub use model::*;
pub use packaging::{
    NixPackagingOptions, PackageArtifactInput, PackagePluginSpec, PackagingFactory,
    PackagingOutputs, PackagingPlan,
};
pub use portal::{
    AsciiPortalBuffer, CellTone, DEFAULT_PORTAL_COLS, DEFAULT_PORTAL_ROWS, PortalCell, PortalDeck,
    PortalKind, PortalOverlayStatus, tone_rgba,
};
pub use preflight::{default_stale_shell_names, run_preflight_scan};
