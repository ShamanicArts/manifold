//! Cross-platform WebView editor host and embedded standard web face runtime.
//! All WebView methods run on the DAW/application UI thread.

pub mod assets;
pub mod file_drag;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod agent;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod embedded;
#[cfg(any(test, target_os = "macos", target_os = "windows"))]
mod inbox;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod timer;

pub use assets::{WebAssetServer, embedded_asset, has_embedded_assets, write_embedded_assets};
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use embedded::NativeView;
pub use file_drag::{
    DragEndResult, DragStageDir, FileDragError, StagedDragFile, StartFileDragRequest,
};
#[cfg(target_os = "linux")]
pub use linux::run as run_linux_editor;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use timer::NativeTimer;
