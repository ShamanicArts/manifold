//! Generic domain models and Ports & Adapters traits for `manifold-installer-core`.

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

/// Resolved or triaged issue notice surfaced in the manifest.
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

/// Downloadable format artifact entry inside a manifest plug-in record.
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

/// Formats field on a manifest plug-in entry: either direct `{ vst3, clap }`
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

/// Single plug-in entry inside [`InstallerManifest`].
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

/// Release sync manifest returned by `GET /api/v1/installer/manifest?os=...`.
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
}

const fn default_schema_version() -> u32 {
    1
}

/// Pluggable vendor identity injected into packaging and generic installer hosts.
///
/// Core Manifold ships only [`GenericVendorAdapter`]; studios supply their own
/// metadata via [`VendorConfig`] or a custom implementation.
pub trait VendorAdapter: Send + Sync {
    fn vendor_name(&self) -> &str;
    fn product_line(&self) -> &str;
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
}

/// Default brand-neutral MIT vendor adapter shipped in core Manifold.
#[derive(Clone, Copy, Debug, Default)]
pub struct GenericVendorAdapter;

impl VendorAdapter for GenericVendorAdapter {
    fn vendor_name(&self) -> &str {
        "Manifold Audio"
    }

    fn product_line(&self) -> &str {
        "Manifold Plug-In Installer"
    }
}

/// Data-driven vendor adapter for downstream distributors.
#[derive(Clone, Debug)]
pub struct VendorConfig {
    pub vendor_name: String,
    pub product_line: String,
    pub bundle_identifier_prefix: String,
    pub support_url: Option<String>,
    pub default_hub_origin: Option<String>,
    pub stale_shell_names: Vec<String>,
}

impl Default for VendorConfig {
    fn default() -> Self {
        Self {
            vendor_name: "Manifold Audio".to_owned(),
            product_line: "Manifold Plug-In Installer".to_owned(),
            bundle_identifier_prefix: "org.manifold-audio".to_owned(),
            support_url: None,
            default_hub_origin: None,
            stale_shell_names: vec![
                "Manifold Graph.vst3".to_owned(),
                "Manifold Graph.clap".to_owned(),
            ],
        }
    }
}

impl VendorAdapter for VendorConfig {
    fn vendor_name(&self) -> &str {
        &self.vendor_name
    }

    fn product_line(&self) -> &str {
        &self.product_line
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

/// Request passed to [`InstallerPort::install_payloads`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallRequest {
    pub manifest: InstallerManifest,
    pub bearer_token: String,
    pub os: TargetOs,
    pub slugs: Vec<String>,
    pub formats: Vec<PluginFormat>,
}

/// Live progress update emitted during [`InstallerPort::install_payloads`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallProgress {
    pub completed: usize,
    pub total: usize,
    pub slug: String,
    pub format: PluginFormat,
    pub stage: String,
}

/// Result for a single installed `(slug, format)` payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallItemResult {
    pub slug: String,
    pub format: PluginFormat,
    pub sha256: String,
    pub grant_id: Option<String>,
    pub installed_paths: Vec<PathBuf>,
    pub bytes_downloaded: u64,
}

/// Aggregate result returned by [`InstallerPort::install_payloads`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallReport {
    pub items: Vec<InstallItemResult>,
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

/// Core Hexagonal Port driving any installer frontend (custom native `egui`,
/// stock utility UI, headless CLI, or opt-in WebView).
pub trait InstallerPort: Send + Sync {
    fn install_paths(&self) -> &InstallPaths;

    fn fetch_manifest(
        &self,
        hub_origin: &str,
        bearer_token: &str,
        os: TargetOs,
    ) -> Result<InstallerManifest, InstallerError>;

    fn preflight_scan(&self) -> PreflightReport;

    fn purge_stale(&self, paths: &[PathBuf]) -> Result<PurgeReport, InstallerError>;

    fn install_payloads(
        &self,
        request: &InstallRequest,
        progress: &mut dyn FnMut(InstallProgress),
    ) -> Result<InstallReport, InstallerError>;

    fn read_inbox_fixes(&self) -> Vec<InboxFix>;

    fn set_diag_kill_switch(&self, enabled: bool) -> Result<DiagSwitchStatus, InstallerError>;

    fn diag_kill_switch_status(&self) -> DiagSwitchStatus;
}
