//! Domain models and Ports & Adapters traits for `manifold-installer-core`.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

/// Supported desktop operating systems for plug-in installation and packaging.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetOs {
    Windows,
    Linux,
    Macos,
}

impl TargetOs {
    pub const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Macos
        } else {
            Self::Linux
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Macos => "macos",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "windows" | "win" | "win64" | "win32" => Some(Self::Windows),
            "linux" => Some(Self::Linux),
            "macos" | "darwin" | "osx" => Some(Self::Macos),
            _ => None,
        }
    }
}

impl fmt::Display for TargetOs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Supported native audio plug-in bundle formats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginFormat {
    Vst3,
    Clap,
}

impl PluginFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vst3 => "vst3",
            Self::Clap => "clap",
        }
    }

    pub const fn upper(self) -> &'static str {
        match self {
            Self::Vst3 => "VST3",
            Self::Clap => "CLAP",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "vst3" => Some(Self::Vst3),
            "clap" => Some(Self::Clap),
            _ => None,
        }
    }
}

impl fmt::Display for PluginFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Unified error type returned by installer and packaging operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallerError {
    InvalidInput(String),
    Http(String),
    IntegrityMismatch {
        artifact: String,
        expected: String,
        actual: String,
    },
    Archive(String),
    Io(String),
    Signing(String),
    Unsupported(String),
}

impl fmt::Display for InstallerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(msg) => write!(f, "invalid input: {msg}"),
            Self::Http(msg) => write!(f, "http error: {msg}"),
            Self::IntegrityMismatch {
                artifact,
                expected,
                actual,
            } => write!(
                f,
                "SHA-256 mismatch for {artifact}: expected {expected}, got {actual}"
            ),
            Self::Archive(msg) => write!(f, "archive error: {msg}"),
            Self::Io(msg) => write!(f, "filesystem error: {msg}"),
            Self::Signing(msg) => write!(f, "signing error: {msg}"),
            Self::Unsupported(msg) => write!(f, "unsupported: {msg}"),
        }
    }
}

impl std::error::Error for InstallerError {}

impl From<std::io::Error> for InstallerError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

/// Authenticated account summary returned in `/api/v1/installer/manifest`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSummary {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub token_prefix: String,
}

/// Account capability flags returned in `/api/v1/installer/manifest`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerCapabilities {
    #[serde(default)]
    pub bug_report: bool,
    #[serde(default)]
    pub auto_error_capture: bool,
    #[serde(default)]
    pub sentry_tracing: bool,
}

/// Resolved or triaged bug report fix surfaced to the tester in the installer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxFix {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub plugin_slug: String,
    #[serde(default)]
    pub plugin_name: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub tester_reply: String,
    #[serde(default)]
    pub fixed_in_release: String,
    #[serde(default)]
    pub updated_at: String,
}

/// Downloadable format artifact entry inside a manifest plugin record.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatArtifact {
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub download_url: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default, alias = "sha256")]
    pub raw_sha256: String,
    #[serde(default)]
    pub provisioned: bool,
}

/// Per-OS format map (`{ vst3, clap }`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OsFormatMap {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vst3: Option<FormatArtifact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clap: Option<FormatArtifact>,
}

impl OsFormatMap {
    pub fn get(&self, format: PluginFormat) -> Option<&FormatArtifact> {
        match format {
            PluginFormat::Vst3 => self.vst3.as_ref(),
            PluginFormat::Clap => self.clap.as_ref(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.vst3.is_none() && self.clap.is_none()
    }
}

/// Formats field on a manifest plugin entry: either direct `{ vst3, clap }`
/// (when `?os=<os>` was queried) or OS-keyed `{ windows: {...}, linux: {...} }`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ManifestFormats {
    SingleOs(OsFormatMap),
    ByOs(BTreeMap<String, OsFormatMap>),
}

impl Default for ManifestFormats {
    fn default() -> Self {
        Self::SingleOs(OsFormatMap::default())
    }
}

impl ManifestFormats {
    pub fn for_os(&self, os: TargetOs) -> Option<&OsFormatMap> {
        match self {
            Self::SingleOs(map) => {
                if map.is_empty() {
                    None
                } else {
                    Some(map)
                }
            }
            Self::ByOs(by_os) => by_os.get(os.as_str()),
        }
    }

    pub fn artifact(&self, os: TargetOs, format: PluginFormat) -> Option<&FormatArtifact> {
        self.for_os(os)?.get(format)
    }
}

/// Single plugin entry inside [`InstallerManifest`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManifestPlugin {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub tagline: String,
    #[serde(default)]
    pub preview_url: String,
    #[serde(default)]
    pub dev_notes: String,
    #[serde(default)]
    pub plugin_version: String,
    #[serde(default)]
    pub rev: String,
    #[serde(default)]
    pub badge: String,
    #[serde(default)]
    pub formats: ManifestFormats,
}

/// Studio Sync manifest returned by `GET /api/v1/installer/manifest?os=...`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub hub_origin: String,
    #[serde(default)]
    pub release_id: String,
    #[serde(default)]
    pub shell_version: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub account: AccountSummary,
    #[serde(default)]
    pub capabilities: InstallerCapabilities,
    #[serde(default)]
    pub inbox_fixes: Vec<InboxFix>,
    #[serde(default)]
    pub plugins: Vec<ManifestPlugin>,
    #[serde(default)]
    pub egui_theme_spec_url: String,
}

const fn default_schema_version() -> u32 {
    1
}

/// Locked fixed window geometry in [`InstallerThemeSpec`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSpec {
    pub width: u32,
    pub height: u32,
    pub resizable: bool,
    pub title: String,
}

/// Fixed pixel rectangle in the `680x420` bone grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoneRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Fixed pixel rectangle for the segmented progress bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressBoneRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    #[serde(default = "default_segments")]
    pub segments: u32,
}

const fn default_segments() -> u32 {
    24
}

/// Fixed pixel rectangle + cell grid dimensions for the Installing ANSI Portal (`88x28`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnsiGridBoneRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    #[serde(default = "default_ansi_cols")]
    pub cols: u32,
    #[serde(default = "default_ansi_rows")]
    pub rows: u32,
}

const fn default_ansi_cols() -> u32 {
    88
}
const fn default_ansi_rows() -> u32 {
    28
}

/// Exact non-resizable bone layout for the `820x520` installer frame (`schemaVersion: 3`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoneLayout {
    pub top_bar: BoneRect,
    pub left_col: BoneRect,
    pub art_frame: BoneRect,
    pub operator_box: BoneRect,
    pub scope_rect: BoneRect,
    pub right_col: BoneRect,
    #[serde(default = "default_identifier_strip", alias = "keyStrip")]
    pub identifier_strip: BoneRect,
    #[serde(default = "default_notification_area")]
    pub notification_area: BoneRect,
    pub tab_rail: BoneRect,
    pub viewport: BoneRect,
    #[serde(default = "default_payload_tree")]
    pub payload_tree: BoneRect,
    #[serde(default = "default_plugin_inspector")]
    pub plugin_inspector: BoneRect,
    #[serde(default = "default_inspector_thumb")]
    pub inspector_thumb: BoneRect,
    #[serde(default = "default_inspector_dev_notes")]
    pub inspector_dev_notes: BoneRect,
    #[serde(default = "default_install_ansi_grid")]
    pub install_ansi_grid: AnsiGridBoneRect,
    pub footer: BoneRect,
    pub progress_blocks: ProgressBoneRect,
    pub cta_button: BoneRect,
}

const fn default_identifier_strip() -> BoneRect {
    BoneRect {
        x: 254,
        y: 38,
        w: 336,
        h: 34,
    }
}
const fn default_notification_area() -> BoneRect {
    BoneRect {
        x: 598,
        y: 38,
        w: 208,
        h: 34,
    }
}
const fn default_payload_tree() -> BoneRect {
    BoneRect {
        x: 254,
        y: 108,
        w: 246,
        h: 342,
    }
}
const fn default_plugin_inspector() -> BoneRect {
    BoneRect {
        x: 500,
        y: 108,
        w: 306,
        h: 342,
    }
}
const fn default_inspector_thumb() -> BoneRect {
    BoneRect {
        x: 508,
        y: 116,
        w: 290,
        h: 136,
    }
}
const fn default_inspector_dev_notes() -> BoneRect {
    BoneRect {
        x: 508,
        y: 310,
        w: 290,
        h: 132,
    }
}
const fn default_install_ansi_grid() -> AnsiGridBoneRect {
    AnsiGridBoneRect {
        x: 254,
        y: 108,
        w: 552,
        h: 342,
        cols: 88,
        rows: 28,
    }
}

const fn default_ascii_bg() -> [u8; 4] {
    [6, 10, 8, 255]
}
const fn default_ascii_fg() -> [u8; 4] {
    [102, 245, 163, 255]
}
const fn default_ascii_dim() -> [u8; 4] {
    [46, 138, 88, 255]
}

/// Single command tab descriptor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabSpec {
    pub id: String,
    pub key: String,
    pub label: String,
}

/// Complete RGBA `[r, g, b, a]` palette for one installer skin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkinColors {
    pub bg: [u8; 4],
    pub bg_panel: [u8; 4],
    pub bg_row: [u8; 4],
    pub bg_row_hover: [u8; 4],
    pub bg_bar_top: [u8; 4],
    pub bg_bar_bot: [u8; 4],
    pub border_outer: [u8; 4],
    pub border_inner: [u8; 4],
    pub border_strong: [u8; 4],
    pub text: [u8; 4],
    pub text_dim: [u8; 4],
    pub text_term: [u8; 4],
    pub accent: [u8; 4],
    pub accent_hi: [u8; 4],
    pub accent_fg: [u8; 4],
    pub ok: [u8; 4],
    pub warn: [u8; 4],
    pub upd: [u8; 4],
    pub wave: [u8; 4],
    #[serde(default = "default_ascii_bg")]
    pub ascii_bg: [u8; 4],
    #[serde(default = "default_ascii_fg")]
    pub ascii_fg: [u8; 4],
    #[serde(default = "default_ascii_dim")]
    pub ascii_dim: [u8; 4],
    pub cta_bg: [u8; 4],
    pub cta_border: [u8; 4],
    pub cta_fg: [u8; 4],
}

/// Single named visual skin (`metal`, `pc98`, `manga`, or custom consumer skin).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkinSpec {
    pub label: String,
    #[serde(default)]
    pub rivets: bool,
    #[serde(default)]
    pub double_border: bool,
    #[serde(default)]
    pub hard_drop_shadow: bool,
    #[serde(default)]
    pub scanline_alpha: f32,
    pub colors: SkinColors,
}

/// Data-driven `egui` skin & fixed-bone specification (`GET /api/v1/installer/theme`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerThemeSpec {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_renderer_target")]
    pub renderer_target: String,
    pub window: WindowSpec,
    pub bones: BoneLayout,
    pub tabs: Vec<TabSpec>,
    pub default_skin: String,
    pub skins: BTreeMap<String, SkinSpec>,
}

fn default_renderer_target() -> String {
    "egui-0.36-framebuffer".to_owned()
}

impl InstallerThemeSpec {
    /// Returns the canonical generic `680x420` fixed-bone theme spec with
    /// `metal`, `pc98`, and `manga` skins and zero brand-specific strings.
    pub fn default_generic(window_title: impl Into<String>) -> Self {
        let mut skins = BTreeMap::new();
        skins.insert(
            "metal".to_owned(),
            SkinSpec {
                label: "METAL".to_owned(),
                rivets: true,
                double_border: false,
                hard_drop_shadow: false,
                scanline_alpha: 0.14,
                colors: SkinColors {
                    bg: [20, 23, 29, 255],
                    bg_panel: [12, 14, 19, 255],
                    bg_row: [18, 21, 28, 255],
                    bg_row_hover: [27, 34, 48, 255],
                    bg_bar_top: [43, 49, 60, 255],
                    bg_bar_bot: [23, 27, 34, 255],
                    border_outer: [58, 66, 80, 255],
                    border_inner: [39, 45, 56, 255],
                    border_strong: [78, 89, 107, 255],
                    text: [220, 226, 236, 255],
                    text_dim: [127, 139, 156, 255],
                    text_term: [115, 232, 156, 255],
                    accent: [224, 60, 40, 255],
                    accent_hi: [255, 89, 67, 255],
                    accent_fg: [255, 255, 255, 255],
                    ok: [76, 227, 132, 255],
                    warn: [255, 176, 32, 255],
                    upd: [255, 124, 92, 255],
                    wave: [255, 89, 67, 255],
                    ascii_bg: [6, 10, 8, 255],
                    ascii_fg: [102, 245, 163, 255],
                    ascii_dim: [46, 138, 88, 255],
                    cta_bg: [216, 56, 36, 255],
                    cta_border: [255, 119, 101, 255],
                    cta_fg: [255, 255, 255, 255],
                },
            },
        );
        skins.insert(
            "pc98".to_owned(),
            SkinSpec {
                label: "PC-98".to_owned(),
                rivets: false,
                double_border: true,
                hard_drop_shadow: false,
                scanline_alpha: 0.22,
                colors: SkinColors {
                    bg: [12, 13, 10, 255],
                    bg_panel: [7, 9, 7, 255],
                    bg_row: [13, 17, 12, 255],
                    bg_row_hover: [26, 36, 23, 255],
                    bg_bar_top: [29, 26, 16, 255],
                    bg_bar_bot: [17, 16, 10, 255],
                    border_outer: [201, 168, 92, 255],
                    border_inner: [57, 68, 48, 255],
                    border_strong: [201, 168, 92, 255],
                    text: [230, 219, 180, 255],
                    text_dim: [139, 148, 120, 255],
                    text_term: [102, 242, 138, 255],
                    accent: [217, 180, 90, 255],
                    accent_hi: [242, 207, 116, 255],
                    accent_fg: [18, 16, 7, 255],
                    ok: [102, 242, 138, 255],
                    warn: [240, 182, 73, 255],
                    upd: [255, 140, 82, 255],
                    wave: [102, 242, 138, 255],
                    ascii_bg: [5, 8, 5, 255],
                    ascii_fg: [114, 255, 155, 255],
                    ascii_dim: [76, 109, 69, 255],
                    cta_bg: [209, 170, 82, 255],
                    cta_border: [255, 226, 148, 255],
                    cta_fg: [18, 16, 7, 255],
                },
            },
        );
        skins.insert(
            "manga".to_owned(),
            SkinSpec {
                label: "MANGA".to_owned(),
                rivets: false,
                double_border: false,
                hard_drop_shadow: true,
                scanline_alpha: 0.05,
                colors: SkinColors {
                    bg: [234, 230, 220, 255],
                    bg_panel: [226, 221, 209, 255],
                    bg_row: [242, 239, 230, 255],
                    bg_row_hover: [255, 255, 255, 255],
                    bg_bar_top: [22, 22, 22, 255],
                    bg_bar_bot: [14, 14, 14, 255],
                    border_outer: [20, 20, 20, 255],
                    border_inner: [168, 162, 147, 255],
                    border_strong: [20, 20, 20, 255],
                    text: [21, 21, 21, 255],
                    text_dim: [92, 87, 77, 255],
                    text_term: [24, 110, 59, 255],
                    accent: [217, 43, 33, 255],
                    accent_hi: [240, 56, 46, 255],
                    accent_fg: [255, 255, 255, 255],
                    ok: [19, 120, 61, 255],
                    warn: [184, 102, 0, 255],
                    upd: [217, 43, 33, 255],
                    wave: [20, 20, 20, 255],
                    ascii_bg: [20, 20, 20, 255],
                    ascii_fg: [242, 239, 230, 255],
                    ascii_dim: [138, 133, 121, 255],
                    cta_bg: [20, 20, 20, 255],
                    cta_border: [20, 20, 20, 255],
                    cta_fg: [244, 241, 232, 255],
                },
            },
        );

        Self {
            schema_version: 3,
            renderer_target: default_renderer_target(),
            window: WindowSpec {
                width: 820,
                height: 520,
                resizable: false,
                title: window_title.into(),
            },
            bones: BoneLayout {
                top_bar: BoneRect {
                    x: 0,
                    y: 0,
                    w: 820,
                    h: 30,
                },
                left_col: BoneRect {
                    x: 0,
                    y: 30,
                    w: 244,
                    h: 428,
                },
                art_frame: BoneRect {
                    x: 8,
                    y: 38,
                    w: 228,
                    h: 324,
                },
                operator_box: BoneRect {
                    x: 8,
                    y: 368,
                    w: 228,
                    h: 82,
                },
                scope_rect: BoneRect {
                    x: 16,
                    y: 410,
                    w: 212,
                    h: 34,
                },
                right_col: BoneRect {
                    x: 244,
                    y: 30,
                    w: 572,
                    h: 428,
                },
                identifier_strip: default_identifier_strip(),
                notification_area: default_notification_area(),
                tab_rail: BoneRect {
                    x: 254,
                    y: 78,
                    w: 552,
                    h: 24,
                },
                viewport: BoneRect {
                    x: 254,
                    y: 108,
                    w: 552,
                    h: 342,
                },
                payload_tree: default_payload_tree(),
                plugin_inspector: default_plugin_inspector(),
                inspector_thumb: default_inspector_thumb(),
                inspector_dev_notes: default_inspector_dev_notes(),
                install_ansi_grid: default_install_ansi_grid(),
                footer: BoneRect {
                    x: 0,
                    y: 458,
                    w: 820,
                    h: 58,
                },
                progress_blocks: ProgressBoneRect {
                    x: 14,
                    y: 494,
                    w: 636,
                    h: 12,
                    segments: 24,
                },
                cta_button: BoneRect {
                    x: 660,
                    y: 468,
                    w: 146,
                    h: 38,
                },
            },
            tabs: vec![
                TabSpec {
                    id: "payloads".to_owned(),
                    key: "1".to_owned(),
                    label: "[1] PAYLOADS".to_owned(),
                },
                TabSpec {
                    id: "preflight".to_owned(),
                    key: "2".to_owned(),
                    label: "[2] PREFLIGHT".to_owned(),
                },
                TabSpec {
                    id: "terminal".to_owned(),
                    key: "3".to_owned(),
                    label: "[3] .NFO/LOG".to_owned(),
                },
                TabSpec {
                    id: "dip".to_owned(),
                    key: "4".to_owned(),
                    label: "[4] DIP-SW".to_owned(),
                },
            ],
            default_skin: "metal".to_owned(),
            skins,
        }
    }

    pub fn skin_or_default(&self, skin_id: &str) -> (&str, &SkinSpec) {
        if let Some((k, v)) = self.skins.get_key_value(skin_id) {
            return (k.as_str(), v);
        }
        if let Some((k, v)) = self.skins.get_key_value(&self.default_skin) {
            return (k.as_str(), v);
        }
        let (k, v) = self
            .skins
            .iter()
            .next()
            .expect("InstallerThemeSpec must contain at least one skin");
        (k.as_str(), v)
    }

    /// Enforce the Hard Fixed-Window Law (`820x520`, non-resizable).
    pub fn enforce_fixed_window(&mut self) {
        self.window.width = 820;
        self.window.height = 520;
        self.window.resizable = false;
    }
}

/// Optional consumer brand adapter injected into packaging and installer UI.
///
/// Core Manifold ships only [`GenericBrandAdapter`]; third-party studios
/// supply their own vendor name, window title, theme, art, and audio track.
pub trait BrandAdapter: Send + Sync {
    fn vendor_name(&self) -> &str;
    fn product_line(&self) -> &str;
    fn window_title(&self) -> &str;
    fn bundle_identifier_prefix(&self) -> &str {
        "org.manifold-audio"
    }
    fn support_url(&self) -> Option<&str> {
        None
    }
    fn default_hub_origin(&self) -> Option<&str> {
        None
    }
    fn stale_shell_names(&self) -> Vec<String> {
        vec![
            "Manifold Graph.vst3".to_owned(),
            "Manifold Graph.clap".to_owned(),
        ]
    }
    fn theme_spec(&self) -> InstallerThemeSpec {
        InstallerThemeSpec::default_generic(self.window_title())
    }
    fn skin_art_png(&self, _skin_id: &str) -> Option<&[u8]> {
        None
    }
    fn audio_track_ogg(&self) -> Option<&[u8]> {
        None
    }
    /// Optional brand-specific monospace Unicode ASCII frames displayed in the
    /// `464x138` Installing Takeover viewport (`schemaVersion: 2`).
    fn install_ascii_frames(&self) -> Vec<String> {
        default_install_ascii_frames()
    }
}

/// Brand-neutral monospace Unicode block-shaded ASCII frames shown during
/// atomic payload inscription.
pub fn default_install_ascii_frames() -> Vec<String> {
    vec![
        concat!(
            "simulator@manifold:~/$ cat /dev/signal_loom --inscribe\n",
            "  .   .   .   ┌───────────────────────────────┐   .   .\n",
            "      ░░▒▓█   │    SIGNAL MEMBRANE OPENED     │   █▓▒░░\n",
            "    ░▒▓███▓▒░ │   [BUS: ATOMIC] [RT: CLEAN]   │ ░▒▓███▓▒░\n",
            "      ░░▒▓█   │    verifying binary spine...  │   █▓▒░░\n",
            "  .   .   .   └───────────────────────────────┘   .   ."
        )
        .to_owned(),
        concat!(
            "simulator@manifold:~/$ mount -o atomic /dev/dsp_spine\n",
            "        ▄█████████▄         ┌──────────────────────┐\n",
            "      ▄██▓▓▒▒░░░▒▒▓▓██▄     │  THE LOOM COMPILES   │\n",
            "     ██▓▒░   ◈◈◈   ░▒▓██ -> │  PURE SIGNAL GRAPH   │\n",
            "      ▀██▓▓▒▒░░░▒▒▓▓██▀     │  [SHA-256 VERIFIED]  │\n",
            "        ▀█████████▀         └──────────────────────┘"
        )
        .to_owned(),
        concat!(
            "simulator@manifold:~/$ render --mode=atomic --bus=vst3\n",
            "   ┌───────────────────────────────────────────────────┐\n",
            "   │ ░▒▓█  ▄█▀    PAYLOAD CHECKSUM VERIFIED    ▀█▄ █▓▒░│\n",
            "   │ ░▒▓█ ██  ❖   staging atomic bundle swap   ❖ ██ █▓▒░│\n",
            "   │ ░▒▓█  ▀█▄    zero daemons · zero lock-in   ▄█▀ █▓▒░│\n",
            "   └───────────────────────────────────────────────────┘"
        )
        .to_owned(),
        concat!(
            "simulator@manifold:~/$ sync --preserve-user-presets --force\n",
            "   .  ░▒▓   ┌─────────────────────────────────┐   ▓▒░  .\n",
            "     ▒▓███  │  [████████████░░░░░░] INSCRIBING│  ███▓▒\n",
            "   . ▓█◈◈█▓ │  swapping binaries atomically   │ ▓█◈◈█▓ .\n",
            "     ▒▓███  │  user presets & projects intact │  ███▓▒\n",
            "   .  ░▒▓   └─────────────────────────────────┘   ▓▒░  ."
        )
        .to_owned(),
        concat!(
            "simulator@manifold:~/$ status --seal=VERIFIED\n",
            "   ┌───────────────────────────────────────────────────┐\n",
            "   │  ▀▄▀▄  TRANSMISSION COMPLETE · SIGNAL LOCKED  ▄▀▄▀│\n",
            "   │  ██▓▒░  ALL PAYLOADS INSCRIBED ATOMICALLY   ░▒▓██ │\n",
            "   │  ░░░░░  USER PRESETS UNTOUCHED · RE-SCAN DAW ░░░░ │\n",
            "   └───────────────────────────────────────────────────┘"
        )
        .to_owned(),
    ]
}

/// Default brand-neutral MIT adapter shipped in core Manifold.
#[derive(Clone, Debug, Default)]
pub struct GenericBrandAdapter;

impl BrandAdapter for GenericBrandAdapter {
    fn vendor_name(&self) -> &str {
        "Manifold Audio"
    }

    fn product_line(&self) -> &str {
        "Manifold Studio Sync"
    }

    fn window_title(&self) -> &str {
        "MANIFOLD // STUDIO SYNC"
    }
}

/// Data-driven brand adapter for downstream consumers that supply custom
/// metadata, optional embedded PNG sprites, and an optional Ogg audio loop.
#[derive(Clone, Debug)]
pub struct BrandConfig {
    pub vendor_name: String,
    pub product_line: String,
    pub window_title: String,
    pub bundle_identifier_prefix: String,
    pub support_url: Option<String>,
    pub default_hub_origin: Option<String>,
    pub stale_shell_names: Vec<String>,
    pub theme_override: Option<InstallerThemeSpec>,
    pub skin_art_pngs: BTreeMap<String, Vec<u8>>,
    pub audio_track_ogg: Option<Vec<u8>>,
}

impl Default for BrandConfig {
    fn default() -> Self {
        Self {
            vendor_name: "Manifold Audio".to_owned(),
            product_line: "Manifold Studio Sync".to_owned(),
            window_title: "MANIFOLD // STUDIO SYNC".to_owned(),
            bundle_identifier_prefix: "org.manifold-audio".to_owned(),
            support_url: None,
            default_hub_origin: None,
            stale_shell_names: vec![
                "Manifold Graph.vst3".to_owned(),
                "Manifold Graph.clap".to_owned(),
            ],
            theme_override: None,
            skin_art_pngs: BTreeMap::new(),
            audio_track_ogg: None,
        }
    }
}

impl BrandAdapter for BrandConfig {
    fn vendor_name(&self) -> &str {
        &self.vendor_name
    }

    fn product_line(&self) -> &str {
        &self.product_line
    }

    fn window_title(&self) -> &str {
        &self.window_title
    }

    fn bundle_identifier_prefix(&self) -> &str {
        &self.bundle_identifier_prefix
    }

    fn support_url(&self) -> Option<&str> {
        self.support_url.as_deref()
    }

    fn default_hub_origin(&self) -> Option<&str> {
        self.default_hub_origin.as_deref()
    }

    fn stale_shell_names(&self) -> Vec<String> {
        self.stale_shell_names.clone()
    }

    fn theme_spec(&self) -> InstallerThemeSpec {
        self.theme_override
            .clone()
            .unwrap_or_else(|| InstallerThemeSpec::default_generic(&self.window_title))
    }

    fn skin_art_png(&self, skin_id: &str) -> Option<&[u8]> {
        self.skin_art_pngs.get(skin_id).map(Vec::as_slice)
    }

    fn audio_track_ogg(&self) -> Option<&[u8]> {
        self.audio_track_ogg.as_deref()
    }
}

/// Artifact passed to a developer-owned [`SigningHook`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SigningArtifact {
    pub os: TargetOs,
    pub kind: String,
    pub path: PathBuf,
}

/// Optional developer-owned signing hook (`signtool` / `codesign` / `gpg`).
pub trait SigningHook: Send + Sync {
    fn sign(&self, artifact: &SigningArtifact) -> Result<(), InstallerError>;
}

/// No-op signing hook for unsigned local/dev builds.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSigningHook;

impl SigningHook for NoopSigningHook {
    fn sign(&self, _artifact: &SigningArtifact) -> Result<(), InstallerError> {
        Ok(())
    }
}

/// Command-backed signing adapter where `{path}` in `args` is replaced with
/// the target artifact path.
#[derive(Clone, Debug)]
pub struct CommandSigningHook {
    pub program: String,
    pub args: Vec<String>,
}

impl CommandSigningHook {
    /// Windows `signtool.exe` template (caller supplies certificate thumbprint / timestamp URL).
    pub fn windows_signtool(
        cert_sha1: impl Into<String>,
        timestamp_url: impl Into<String>,
    ) -> Self {
        Self {
            program: "signtool".to_owned(),
            args: vec![
                "sign".to_owned(),
                "/fd".to_owned(),
                "SHA256".to_owned(),
                "/sha1".to_owned(),
                cert_sha1.into(),
                "/tr".to_owned(),
                timestamp_url.into(),
                "/td".to_owned(),
                "SHA256".to_owned(),
                "{path}".to_owned(),
            ],
        }
    }

    /// macOS `codesign` template (caller supplies Developer ID identity).
    pub fn macos_codesign(identity: impl Into<String>) -> Self {
        Self {
            program: "codesign".to_owned(),
            args: vec![
                "--force".to_owned(),
                "--timestamp".to_owned(),
                "--options".to_owned(),
                "runtime".to_owned(),
                "--sign".to_owned(),
                identity.into(),
                "{path}".to_owned(),
            ],
        }
    }

    /// Linux detached GPG signature template (caller supplies key ID).
    pub fn linux_gpg(key_id: impl Into<String>) -> Self {
        Self {
            program: "gpg".to_owned(),
            args: vec![
                "--batch".to_owned(),
                "--yes".to_owned(),
                "--armor".to_owned(),
                "--detach-sign".to_owned(),
                "--local-user".to_owned(),
                key_id.into(),
                "{path}".to_owned(),
            ],
        }
    }
}

impl SigningHook for CommandSigningHook {
    fn sign(&self, artifact: &SigningArtifact) -> Result<(), InstallerError> {
        let path_str = artifact.path.to_string_lossy();
        let resolved_args: Vec<String> = self
            .args
            .iter()
            .map(|arg| arg.replace("{path}", &path_str))
            .collect();
        let output = Command::new(&self.program)
            .args(&resolved_args)
            .output()
            .map_err(|e| {
                InstallerError::Signing(format!(
                    "failed to invoke signing tool `{}` for {}: {e}",
                    self.program,
                    artifact.path.display()
                ))
            })?;
        if output.status.success() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(InstallerError::Signing(format!(
                "`{}` failed ({}): {}",
                self.program,
                output.status,
                stderr.trim()
            )))
        }
    }
}

/// Target directories for plug-in installation and installer state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallPaths {
    pub vst3_dir: PathBuf,
    pub clap_dir: PathBuf,
    pub state_dir: PathBuf,
}

impl InstallPaths {
    pub fn default_for(os: TargetOs) -> Self {
        match os {
            TargetOs::Windows => {
                let common = std::env::var_os("CommonProgramFiles")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(r"C:\Program Files\Common Files"));
                let local_app_data = std::env::var_os("LOCALAPPDATA")
                    .or_else(|| std::env::var_os("APPDATA"))
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from(r"C:\Users\Public\AppData\Local"));
                Self {
                    vst3_dir: common.join("VST3"),
                    clap_dir: common.join("CLAP"),
                    state_dir: local_app_data.join("Manifold").join("installer"),
                }
            }
            TargetOs::Macos => {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("/tmp"));
                Self {
                    vst3_dir: home
                        .join("Library")
                        .join("Audio")
                        .join("Plug-Ins")
                        .join("VST3"),
                    clap_dir: home
                        .join("Library")
                        .join("Audio")
                        .join("Plug-Ins")
                        .join("CLAP"),
                    state_dir: home
                        .join("Library")
                        .join("Application Support")
                        .join("Manifold")
                        .join("installer"),
                }
            }
            TargetOs::Linux => {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("/tmp"));
                let cache = std::env::var_os("XDG_CACHE_HOME")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(".cache"));
                Self {
                    vst3_dir: home.join(".vst3"),
                    clap_dir: home.join(".clap"),
                    state_dir: cache.join("manifold").join("installer"),
                }
            }
        }
    }

    pub fn dir_for(&self, format: PluginFormat) -> &Path {
        match format {
            PluginFormat::Vst3 => &self.vst3_dir,
            PluginFormat::Clap => &self.clap_dir,
        }
    }

    pub fn installed_manifest_path(&self) -> PathBuf {
        self.state_dir.join("installed-manifest.json")
    }

    pub fn diag_killswitch_env_path(&self) -> PathBuf {
        self.state_dir.join("diagnostics-killswitch.env")
    }
}

/// Severity of a single preflight probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreflightStatus {
    Ok,
    Warn,
    Fail,
}

/// One structured check inside [`PreflightReport`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightCheck {
    pub id: String,
    pub label: String,
    pub status: PreflightStatus,
    pub badge: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remediation: Option<String>,
}

/// Stale legacy plug-in shell detected on disk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StaleShell {
    pub name: String,
    pub format: PluginFormat,
    pub path: PathBuf,
}

/// Complete preflight scan result returned by [`InstallerPort::preflight_scan`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreflightReport {
    pub os: TargetOs,
    pub distro: String,
    pub is_nixos: bool,
    pub display_server: String,
    pub glibc_version: Option<String>,
    pub checks: Vec<PreflightCheck>,
    pub stale_shells: Vec<StaleShell>,
}

impl PreflightReport {
    pub fn has_failures(&self) -> bool {
        self.checks
            .iter()
            .any(|check| check.status == PreflightStatus::Fail)
    }

    pub fn has_warnings(&self) -> bool {
        self.checks
            .iter()
            .any(|check| check.status == PreflightStatus::Warn)
    }
}

/// Result of purging stale legacy shells.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurgeReport {
    pub purged: Vec<PathBuf>,
    pub skipped: Vec<PathBuf>,
}

/// Request passed to [`InstallerPort::inscribe_payloads`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InscribeRequest {
    pub manifest: InstallerManifest,
    pub bearer_token: String,
    pub os: TargetOs,
    pub slugs: Vec<String>,
    pub formats: Vec<PluginFormat>,
}

/// Live progress update emitted during [`InstallerPort::inscribe_payloads`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InscribeProgress {
    pub completed: usize,
    pub total: usize,
    pub slug: String,
    pub format: PluginFormat,
    pub stage: String,
}

/// Result for a single inscribed `(slug, format)` payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InscribeItemResult {
    pub slug: String,
    pub format: PluginFormat,
    pub sha256: String,
    pub grant_id: Option<String>,
    pub installed_paths: Vec<PathBuf>,
    pub bytes_downloaded: u64,
}

/// Aggregate result returned by [`InstallerPort::inscribe_payloads`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InscribeReport {
    pub items: Vec<InscribeItemResult>,
    pub release_id: String,
}

/// State of the diagnostics kill switch after inspection or toggle.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagSwitchStatus {
    pub enabled: bool,
    pub env_override_disabled: bool,
    pub updated_configs: Vec<PathBuf>,
    pub env_file: PathBuf,
}

/// Core Hexagonal Port driving every installer frontend (Native `egui`,
/// Headless CLI, and opt-in `wry` WebView).
pub trait InstallerPort: Send + Sync {
    fn install_paths(&self) -> &InstallPaths;

    fn fetch_manifest(
        &self,
        hub_origin: &str,
        bearer_token: &str,
        os: TargetOs,
    ) -> Result<InstallerManifest, InstallerError>;

    fn fetch_theme(
        &self,
        theme_url: &str,
        bearer_token: &str,
    ) -> Result<InstallerThemeSpec, InstallerError>;

    fn preflight_scan(&self) -> PreflightReport;

    fn purge_stale(&self, paths: &[PathBuf]) -> Result<PurgeReport, InstallerError>;

    fn inscribe_payloads(
        &self,
        request: &InscribeRequest,
        progress: &mut dyn FnMut(InscribeProgress),
    ) -> Result<InscribeReport, InstallerError>;

    fn read_inbox_fixes(&self) -> Vec<InboxFix>;

    fn set_diag_kill_switch(&self, enabled: bool) -> Result<DiagSwitchStatus, InstallerError>;

    fn diag_kill_switch_status(&self) -> DiagSwitchStatus;
}
