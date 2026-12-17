//! Zero-WebView native plug-in editor for Manifold.
//!
//! Plug-ins that use the standard Manifold presentation (no authored
//! `webView` face) draw `manifold_ui::ProjectView` (the same egui client as
//! the browser `ProjectView` look) straight into the DAW's plug-in window.
//! No browser engine, no GTK, no GL driver, no companion process.
//!
//! The crate has three layers:
//! - [`face`]: projects host controls onto a `ViewSnapshot` and turns egui
//!   parameter commands back into host-slot gestures (Rust twin of
//!   `web/src/plugin-runtime.js`).
//! - [`view`]: the editor without a window, speaking the shared editor
//!   protocol lines (`state`/`show`/`hide`/`quit` in; `editor-ready`,
//!   `gesture-begin`/`parameter`/`gesture-end` out) and painting egui's
//!   triangles with [`raster`].
//! - Platform presenters (`x11` on Linux) that own a child window of the
//!   host's window on their own thread, feed input in and blit pixels out.
//!
//! Everything here runs on a UI thread. Nothing touches the audio thread:
//! gestures leave as protocol lines and reach the processor through the
//! format adapter's existing lock-free queue.

pub mod face;
pub mod ffi;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod raster;
pub mod view;
#[cfg(target_os = "windows")]
pub mod win32;
#[cfg(target_os = "linux")]
pub mod x11;

pub use egui;
pub use face::{HostGesture, PluginFace};
pub use ffi::ManifoldGui;
pub use view::{Frame, Inbound, PluginView};
