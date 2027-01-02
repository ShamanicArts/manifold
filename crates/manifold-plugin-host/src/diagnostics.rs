//! Pure-MIT, pluggable host observability and startup fault reporting.
//!
//! Designed strictly **off the audio thread** with zero hardcoded URLs or
//! secrets and three independent kill switches:
//! 1. **Config file opt-in:** reads optional `assets/manifold-diagnostics.json`
//!    (or `MANIFOLD_DIAGNOSTICS_CONFIG`, or `assets/hub-provision-config.js`
//!    fallback when `capabilities.autoErrorCapture == true`). When absent or
//!    `enabled: false`, outbound reporting is completely dormant (zero threads,
//!    zero network).
//! 2. **Runtime env kill switch:** `MANIFOLD_DIAGNOSTICS=0` disables all
//!    outbound HTTP reporting immediately while keeping local stderr, rotating
//!    `faults.log`, and the user-facing fallback UI banner active.
//! 3. **Compile-time Cargo feature:** `host-diagnostics` strips outbound
//!    network transport cleanly when disabled.

use std::collections::BTreeMap;
#[cfg(any(feature = "host-diagnostics", test))]
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

#[cfg(any(feature = "host-diagnostics", test))]
const MAX_OUTBOUND_REPORTS_PER_PROCESS: usize = 5;
#[cfg(feature = "host-diagnostics")]
const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_FAULTS_LOG_BYTES: u64 = 512 * 1024;
const MAX_STDERR_REPORT_BYTES: usize = 8 * 1024;

/// Identifies the plug-in / device that experienced a host fault.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginIdentity {
    pub slug: String,
    pub name: String,
    pub version: String,
    pub rev: String,
    pub shell_version: String,
}

impl PluginIdentity {
    fn from_json(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let slug = obj
            .get("slug")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if slug.is_empty() && name.is_empty() {
            return None;
        }
        let resolved_slug = if slug.is_empty() {
            slugify(&name)
        } else {
            slug
        };
        let resolved_name = if name.is_empty() {
            resolved_slug.clone()
        } else {
            name
        };
        Some(Self {
            slug: resolved_slug,
            name: resolved_name,
            version: obj
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            rev: obj
                .get("rev")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            shell_version: obj
                .get("shellVersion")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        })
    }

    fn to_json(&self) -> Value {
        json!({
            "slug": self.slug,
            "name": self.name,
            "version": self.version,
            "rev": self.rev,
            "shellVersion": self.shell_version,
        })
    }

    fn fallback_for(device_name: &str) -> Self {
        let name = if device_name.trim().is_empty() {
            "Manifold".to_owned()
        } else {
            device_name.trim().to_owned()
        };
        Self {
            slug: slugify(&name),
            name,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            rev: String::new(),
            shell_version: env!("CARGO_PKG_VERSION").to_owned(),
        }
    }
}

/// Optional host diagnostics configuration discovered from disk.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticsConfig {
    pub schema_version: u32,
    pub enabled: bool,
    pub endpoint: String,
    pub bearer_token: String,
    pub grant_id: String,
    pub surface: String,
    pub os: String,
    pub plugin: Option<PluginIdentity>,
    pub plugins: BTreeMap<String, PluginIdentity>,
}

impl DiagnosticsConfig {
    /// Parse `assets/manifold-diagnostics.json`.
    pub fn from_json_str(raw: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(raw).ok()?;
        let obj = value.as_object()?;
        let schema_version = obj
            .get("schemaVersion")
            .and_then(Value::as_u64)
            .unwrap_or(1) as u32;
        let enabled = obj.get("enabled").and_then(Value::as_bool).unwrap_or(false);
        let endpoint = obj
            .get("endpoint")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let bearer_token = obj
            .get("bearerToken")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let grant_id = obj
            .get("grantId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let surface = obj
            .get("surface")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let os = obj
            .get("os")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let plugin = obj.get("plugin").and_then(PluginIdentity::from_json);
        let mut plugins = BTreeMap::new();
        if let Some(map) = obj.get("plugins").and_then(Value::as_object) {
            for (k, v) in map {
                if let Some(identity) = PluginIdentity::from_json(v) {
                    plugins.insert(k.clone(), identity);
                }
            }
        }
        Some(Self {
            schema_version,
            enabled,
            endpoint,
            bearer_token,
            grant_id,
            surface,
            os,
            plugin,
            plugins,
        })
    }

    /// Fallback parser for `assets/hub-provision-config.js` when
    /// `capabilities.autoErrorCapture == true`.
    pub fn from_hub_provision_js(raw: &str) -> Option<Self> {
        let start = raw.find('{')?;
        let end = raw.rfind('}')?;
        if end <= start {
            return None;
        }
        let value: Value = serde_json::from_str(&raw[start..=end]).ok()?;
        let obj = value.as_object()?;
        let auto_capture = obj
            .get("capabilities")
            .and_then(|c| c.get("autoErrorCapture"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !auto_capture {
            return None;
        }
        let endpoint = obj
            .get("endpoint")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                obj.get("apiBase")
                    .and_then(Value::as_str)
                    .map(|base| format!("{}/api/v1/reports", base.trim_end_matches('/')))
            })?;
        let bearer_token = obj
            .get("bearerToken")
            .or_else(|| obj.get("token"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let grant_id = obj
            .get("grantId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let surface = obj
            .get("surface")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let os = obj
            .get("os")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let plugin = obj.get("plugin").and_then(PluginIdentity::from_json);
        let mut plugins = BTreeMap::new();
        if let Some(map) = obj.get("plugins").and_then(Value::as_object) {
            for (k, v) in map {
                if let Some(identity) = PluginIdentity::from_json(v) {
                    plugins.insert(k.clone(), identity);
                }
            }
        }
        Some(Self {
            schema_version: 1,
            enabled: true,
            endpoint,
            bearer_token,
            grant_id,
            surface,
            os,
            plugin,
            plugins,
        })
    }

    /// Resolve `plugin` identity for a given `device_name` (supports shared
    /// CLAP `assets/` packs via the `plugins` lookup map).
    pub fn resolve_plugin(&self, device_name: &str) -> PluginIdentity {
        if !device_name.is_empty() {
            if let Some(exact) = self.plugins.get(device_name) {
                return exact.clone();
            }
            let lower = device_name.to_ascii_lowercase();
            if let Some((_, found)) = self
                .plugins
                .iter()
                .find(|(k, _)| k.to_ascii_lowercase() == lower)
            {
                return found.clone();
            }
        }
        self.plugin
            .clone()
            .unwrap_or_else(|| PluginIdentity::fallback_for(device_name))
    }

    /// Discover diagnostics config from `MANIFOLD_DIAGNOSTICS_CONFIG` or next
    /// to the plug-in's UI assets directory.
    pub fn discover(assets_hint: Option<&Path>, module_path: Option<&Path>) -> Option<Self> {
        let env_path = std::env::var_os("MANIFOLD_DIAGNOSTICS_CONFIG")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Self::discover_with_env(assets_hint, module_path, env_path.as_deref())
    }

    fn discover_with_env(
        assets_hint: Option<&Path>,
        module_path: Option<&Path>,
        env_override: Option<&Path>,
    ) -> Option<Self> {
        if let Some(path) = env_override
            && let Some(cfg) = Self::load_from_file(path)
        {
            return Some(cfg);
        }

        let mut dirs = Vec::new();
        if let Some(hint) = assets_hint
            && hint != Path::new("--embedded")
        {
            dirs.push(hint.to_path_buf());
        }
        if let Some(ui_dir) = crate::editor::discover_full_ui_dir(module_path)
            && !dirs.iter().any(|d| d == &ui_dir)
        {
            dirs.push(ui_dir);
        }
        if let Some(module) = module_path
            .map(Path::to_path_buf)
            .or_else(crate::editor::loaded_module_path)
        {
            let canonical = module.canonicalize().unwrap_or(module);
            if canonical.is_dir() {
                dirs.push(canonical.join("Contents").join("Resources").join("assets"));
                dirs.push(canonical.join("assets"));
            }
            if let Some(contents) = canonical.parent().and_then(Path::parent)
                && contents.file_name().is_some_and(|n| n == "Contents")
            {
                dirs.push(contents.join("Resources").join("assets"));
            }
            if let Some(parent) = canonical.parent() {
                dirs.push(parent.join("assets"));
            }
        }

        for dir in dirs {
            let json_path = dir.join("manifold-diagnostics.json");
            if let Some(cfg) = Self::load_from_file(&json_path) {
                return Some(cfg);
            }
            let js_path = dir.join("hub-provision-config.js");
            if let Some(cfg) = Self::load_from_file(&js_path) {
                return Some(cfg);
            }
        }
        None
    }

    fn load_from_file(path: &Path) -> Option<Self> {
        let raw = fs::read_to_string(path).ok()?;
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("js"))
        {
            Self::from_hub_provision_js(&raw)
        } else {
            Self::from_json_str(&raw)
        }
    }
}

/// Structured host fault emitted off the audio thread.
#[derive(Clone, Debug, Default)]
pub struct HostFault {
    pub fault_kind: String,
    pub category: String,
    pub severity: String,
    pub surface: String,
    pub device_name: String,
    pub summary: String,
    pub details: String,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub stderr: Option<String>,
    pub probed_paths: Vec<String>,
    pub errors: Vec<String>,
}

impl HostFault {
    pub fn fingerprint(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.fault_kind,
            self.exit_code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "-".into()),
            self.signal
                .map(|s| s.to_string())
                .unwrap_or_else(|| "-".into()),
            self.summary
        )
    }

    /// Build the exact JSON POST payload for `/api/v1/reports`.
    pub fn to_report_payload(&self, config: &DiagnosticsConfig, env: &HostEnvInfo) -> Value {
        let plugin = config.resolve_plugin(&self.device_name);
        let surface = if !self.surface.is_empty() {
            self.surface.as_str()
        } else if !config.surface.is_empty() {
            config.surface.as_str()
        } else {
            "host"
        };
        let os = if !config.os.is_empty() {
            config.os.as_str()
        } else {
            env.os.as_str()
        };
        let mut errors: Vec<Value> = self
            .errors
            .iter()
            .map(|msg| {
                json!({
                    "source": "manifold-plugin-host",
                    "message": msg,
                })
            })
            .collect();
        if errors.is_empty() {
            errors.push(json!({
                "source": "manifold-plugin-host",
                "message": if self.details.is_empty() { &self.summary } else { &self.details },
            }));
        }

        let mut diag = serde_json::Map::new();
        diag.insert("faultKind".into(), json!(self.fault_kind));
        if let Some(code) = self.exit_code {
            diag.insert("exitCode".into(), json!(code));
        }
        if let Some(sig) = self.signal {
            diag.insert("signal".into(), json!(sig));
        }
        if let Some(stderr) = &self.stderr
            && !stderr.is_empty()
        {
            diag.insert(
                "stderr".into(),
                json!(truncate_tail(stderr, MAX_STDERR_REPORT_BYTES)),
            );
        }
        if !env.distro.is_empty() {
            diag.insert("distro".into(), json!(env.distro));
        }
        diag.insert("displayServer".into(), json!(env.display_server));
        if !self.probed_paths.is_empty() {
            diag.insert("probedPaths".into(), json!(self.probed_paths));
        }
        diag.insert("errors".into(), Value::Array(errors));

        json!({
            "schemaVersion": 1,
            "kind": "auto_error",
            "category": if self.category.is_empty() { "crash" } else { &self.category },
            "severity": if self.severity.is_empty() { "blocker" } else { &self.severity },
            "grantId": config.grant_id,
            "plugin": plugin.to_json(),
            "surface": surface,
            "os": os,
            "summary": self.summary,
            "details": self.details,
            "diagnostics": Value::Object(diag),
        })
    }
}

/// Plain-English warning banner displayed inside the zero-WebView native
/// fallback UI (`manifold-native-gui`) whenever WebView launch fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticBanner {
    pub title: String,
    pub summary: String,
    pub remediation: String,
    pub details: String,
    pub reported: bool,
}

impl DiagnosticBanner {
    /// Protocol line understood by `manifold-native-gui`'s `PluginView`.
    pub fn to_protocol_line(&self) -> String {
        json!({
            "version": 1,
            "kind": "diagnostic-banner",
            "title": self.title,
            "summary": self.summary,
            "remediation": self.remediation,
            "details": self.details,
            "reported": self.reported,
        })
        .to_string()
    }
}

/// Outcome returned synchronously by [`report_fault`].
#[derive(Clone, Debug)]
pub struct FaultReportOutcome {
    pub logged: bool,
    pub outbound_queued: bool,
    pub banner: DiagnosticBanner,
}

/// Captured host OS / distro / display-server context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostEnvInfo {
    pub os: String,
    pub distro: String,
    pub is_nixos: bool,
    pub display_server: String,
}

impl HostEnvInfo {
    pub fn detect() -> Self {
        let os = if cfg!(target_os = "linux") {
            "linux"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else if cfg!(target_os = "windows") {
            "windows"
        } else {
            std::env::consts::OS
        }
        .to_owned();

        let (distro, is_nixos) = detect_distro();
        let display_server = detect_display_server();
        Self {
            os,
            distro,
            is_nixos,
            display_server,
        }
    }
}

/// Pluggable HTTP transport port for outbound diagnostics reports.
pub trait DiagnosticsTransport: Send + Sync {
    fn post_json(
        &self,
        endpoint: &str,
        bearer_token: &str,
        body: &str,
        timeout: Duration,
    ) -> Result<u16, String>;
}

/// Default zero-CMake system transport:
/// - `http://` -> pure-Rust `TcpStream` HTTP/1.1 POST
/// - `https://` on Windows -> `WinHttp` via `windows-sys`
/// - `https://` on Linux/macOS -> `curl` probing standard + NixOS paths
#[derive(Default)]
pub struct SystemDiagnosticsTransport;

impl DiagnosticsTransport for SystemDiagnosticsTransport {
    fn post_json(
        &self,
        endpoint: &str,
        bearer_token: &str,
        body: &str,
        timeout: Duration,
    ) -> Result<u16, String> {
        if endpoint.starts_with("http://") {
            return post_plain_http(endpoint, bearer_token, body, timeout);
        }
        if endpoint.starts_with("https://") {
            #[cfg(target_os = "windows")]
            {
                return post_winhttp(endpoint, bearer_token, body, timeout);
            }
            #[cfg(unix)]
            {
                return post_curl(endpoint, bearer_token, body, timeout);
            }
            #[cfg(not(any(unix, target_os = "windows")))]
            {
                let _ = (bearer_token, body, timeout);
                return Err("HTTPS transport unavailable on this target".into());
            }
        }
        Err(format!(
            "Unsupported diagnostics endpoint scheme: {endpoint}"
        ))
    }
}

#[cfg(any(feature = "host-diagnostics", test))]
struct ReporterState {
    seen: HashSet<(String, String)>,
    sent_count: usize,
}

#[cfg(any(feature = "host-diagnostics", test))]
impl ReporterState {
    fn new() -> Self {
        Self {
            seen: HashSet::new(),
            sent_count: 0,
        }
    }

    fn try_reserve(&mut self, fault_kind: &str, fingerprint: &str) -> bool {
        if self.sent_count >= MAX_OUTBOUND_REPORTS_PER_PROCESS {
            return false;
        }
        let key = (fault_kind.to_owned(), fingerprint.to_owned());
        if !self.seen.insert(key) {
            return false;
        }
        self.sent_count += 1;
        true
    }
}

#[cfg(feature = "host-diagnostics")]
static REPORTER_STATE: OnceLock<Mutex<ReporterState>> = OnceLock::new();
static CUSTOM_TRANSPORT: OnceLock<Mutex<Option<Arc<dyn DiagnosticsTransport>>>> = OnceLock::new();

#[cfg(feature = "host-diagnostics")]
fn reporter_state() -> &'static Mutex<ReporterState> {
    REPORTER_STATE.get_or_init(|| Mutex::new(ReporterState::new()))
}

/// Install or clear a custom [`DiagnosticsTransport`] adapter (for downstream
/// hosts or deterministic unit tests).
pub fn set_custom_transport(transport: Option<Arc<dyn DiagnosticsTransport>>) {
    let slot = CUSTOM_TRANSPORT.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = transport;
    }
}

fn active_transport() -> Arc<dyn DiagnosticsTransport> {
    if let Some(slot) = CUSTOM_TRANSPORT.get()
        && let Ok(guard) = slot.lock()
        && let Some(custom) = guard.as_ref()
    {
        return Arc::clone(custom);
    }
    Arc::new(SystemDiagnosticsTransport)
}

/// Runtime env kill switch (`MANIFOLD_DIAGNOSTICS=0` / `false` / `off`) plus
/// the installer's persistent opt-out file (`diagnostics-killswitch.env`).
pub fn outbound_enabled_by_env() -> bool {
    if let Ok(v) = std::env::var("MANIFOLD_DIAGNOSTICS")
        && matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        )
    {
        return false;
    }
    !persistent_killswitch_disabled()
}

fn persistent_killswitch_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)?;
        Some(
            base.join("Manifold")
                .join("installer")
                .join("diagnostics-killswitch.env"),
        )
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        Some(
            home.join("Library")
                .join("Application Support")
                .join("Manifold")
                .join("installer")
                .join("diagnostics-killswitch.env"),
        )
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let cache = std::env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
        Some(
            cache
                .join("manifold")
                .join("installer")
                .join("diagnostics-killswitch.env"),
        )
    }
    #[cfg(not(any(unix, target_os = "windows")))]
    {
        None
    }
}

fn persistent_killswitch_disabled() -> bool {
    let Some(path) = persistent_killswitch_path() else {
        return false;
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    raw.lines().any(|line| {
        line.trim()
            .strip_prefix("MANIFOLD_DIAGNOSTICS=")
            .is_some_and(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "0" | "false" | "off" | "no"
                )
            })
    })
}

/// Log a host fault locally (stderr + rotating `faults.log`), optionally queue
/// a detached outbound HTTP report when all 3 opt-in gates allow it, and
/// return a plain-English [`DiagnosticBanner`] for fallback UI presentation.
///
/// Strictly off the audio thread. Never blocks on network I/O.
pub fn report_fault(
    fault: HostFault,
    assets_hint: Option<&Path>,
    module_path: Option<&Path>,
) -> FaultReportOutcome {
    let env = HostEnvInfo::detect();
    let config = DiagnosticsConfig::discover(assets_hint, module_path);
    report_fault_with(fault, config, &env, active_transport(), false)
}

fn report_fault_with(
    fault: HostFault,
    config: Option<DiagnosticsConfig>,
    env: &HostEnvInfo,
    transport: Arc<dyn DiagnosticsTransport>,
    sync_send: bool,
) -> FaultReportOutcome {
    eprintln!(
        "[Manifold host fault] kind={} surface={} plugin={} summary={}",
        fault.fault_kind, fault.surface, fault.device_name, fault.summary
    );
    if !fault.details.is_empty() {
        eprintln!("[Manifold host fault] details: {}", fault.details);
    }
    let logged = append_fault_log(&fault, env);

    #[cfg(feature = "host-diagnostics")]
    let outbound_queued = {
        let mut queued = false;
        if outbound_enabled_by_env()
            && let Some(cfg) = config
            && cfg.enabled
            && !cfg.endpoint.is_empty()
        {
            let fp = fault.fingerprint();
            let reserved = reporter_state()
                .lock()
                .map(|mut st| st.try_reserve(&fault.fault_kind, &fp))
                .unwrap_or(false);
            if reserved {
                let payload = fault.to_report_payload(&cfg, env).to_string();
                let endpoint = cfg.endpoint;
                let token = cfg.bearer_token;
                if sync_send {
                    if let Err(err) = transport.post_json(&endpoint, &token, &payload, HTTP_TIMEOUT)
                    {
                        eprintln!("[Manifold diagnostics] outbound report failed: {err}");
                    }
                    queued = true;
                } else {
                    let spawn_res = std::thread::Builder::new()
                        .name("manifold-diag".into())
                        .spawn(move || {
                            if let Err(err) =
                                transport.post_json(&endpoint, &token, &payload, HTTP_TIMEOUT)
                            {
                                eprintln!("[Manifold diagnostics] outbound report failed: {err}");
                            }
                        });
                    queued = spawn_res.is_ok();
                }
            }
        }
        queued
    };
    #[cfg(not(feature = "host-diagnostics"))]
    let outbound_queued = {
        let _ = (config, transport, sync_send);
        false
    };

    let banner = build_diagnostic_banner(&fault, env, outbound_queued);
    FaultReportOutcome {
        logged,
        outbound_queued,
        banner,
    }
}

/// Parse a Linux `ld.so` missing shared library line from `stderr`, e.g.:
/// `error while loading shared libraries: libwebkit2gtk-4.1.so.0: cannot open shared object file`
pub fn extract_missing_shared_library(stderr: &str) -> Option<String> {
    const MARKER: &str = "error while loading shared libraries:";
    for line in stderr.lines() {
        if let Some(idx) = line.find(MARKER) {
            let rest = line[idx + MARKER.len()..].trim();
            let lib = rest.split(':').next().unwrap_or(rest).trim();
            if !lib.is_empty() {
                return Some(lib.to_owned());
            }
        }
    }
    None
}

/// Build a user-facing fallback UI warning banner with concrete remediation.
pub fn build_diagnostic_banner(
    fault: &HostFault,
    env: &HostEnvInfo,
    reported: bool,
) -> DiagnosticBanner {
    let title = "WebView UI unavailable — running in fallback mode".to_owned();
    let stderr = fault.stderr.as_deref().unwrap_or_default();

    let (summary, remediation) = match fault.fault_kind.as_str() {
        "editor.bundle_missing" => {
            let remediation = if env.os == "linux" {
                "Incomplete plug-in installation: keep `manifold-editor` and the `assets/` folder next to the `.clap` file (or reinstall the full `.vst3` bundle / run `./install-linux.sh`).".to_owned()
            } else if env.os == "windows" {
                "Incomplete plug-in installation: keep the `assets/` folder next to the `.clap` file (or reinstall the full `.vst3` bundle).".to_owned()
            } else {
                "Incomplete plug-in installation: reinstall the complete plug-in bundle including `Contents/Resources/assets/`.".to_owned()
            };
            (
                if fault.summary.is_empty() {
                    "WebView UI assets or companion binary not found".to_owned()
                } else {
                    fault.summary.clone()
                },
                remediation,
            )
        }
        "editor.spawn_failed" => {
            let is_enoent = fault.details.contains("No such file or directory")
                || fault.details.contains("os error 2");
            let remediation = if env.os == "linux" && is_enoent && env.is_nixos {
                "NixOS dynamic loader missing for `manifold-editor`. Enable nix-ld in configuration.nix:\n  programs.nix-ld.enable = true;\n  programs.nix-ld.libraries = with pkgs; [ webkitgtk_4_1 gtk3 libsoup_3 glib ];".to_owned()
            } else if env.os == "linux" && is_enoent {
                "Could not execute `manifold-editor` (missing binary or dynamic loader). Ensure `manifold-editor` is executable (`chmod +x`) next to the plug-in, or run `./install-linux.sh`.".to_owned()
            } else {
                "Ensure `manifold-editor` is present and executable beside the plug-in binary."
                    .to_owned()
            };
            (fault.summary.clone(), remediation)
        }
        "editor.child_exited" | "editor.child_crashed" => {
            if let Some(missing_lib) = extract_missing_shared_library(stderr) {
                let summary = format!("WebView UI failed to launch: missing {missing_lib}");
                let remediation = if env.is_nixos {
                    format!(
                        "Missing system library `{missing_lib}` on NixOS.\n  REAPER (Home Manager / NixOS): programs.reaper.packages = with pkgs; [ webkitgtk_4_1 gtk3 libsoup_3 glib ];\n  Or system-wide nix-ld:         programs.nix-ld.enable = true; programs.nix-ld.libraries = with pkgs; [ webkitgtk_4_1 gtk3 libsoup_3 glib ];"
                    )
                } else {
                    format!(
                        "Install `{missing_lib}` (typically `libwebkit2gtk-4.1` and `libgtk-3` from your distribution's package manager), then reopen the plug-in window."
                    )
                };
                (summary, remediation)
            } else {
                let remediation = if env.is_nixos {
                    "WebView helper exited unexpectedly on NixOS. Add WebKitGTK libraries:\n  REAPER: programs.reaper.packages = with pkgs; [ webkitgtk_4_1 gtk3 libsoup_3 glib ];\n  Or nix-ld: programs.nix-ld.libraries = with pkgs; [ webkitgtk_4_1 gtk3 libsoup_3 glib ];".to_owned()
                } else {
                    "The WebView UI helper exited unexpectedly. Native fallback controls remain active below; inspect `~/.cache/manifold/faults.log` for full output.".to_owned()
                };
                (fault.summary.clone(), remediation)
            }
        }
        "editor.startup_timeout" => (
            "WebView UI did not respond within 8 seconds".to_owned(),
            "Switched to native fallback controls. Check GPU/WebKitGTK drivers or set `WEBKIT_DISABLE_DMABUF_RENDERER=1` if running under Wayland/NVIDIA.".to_owned(),
        ),
        "editor.embedded_open_failed" => {
            let remediation = if env.os == "windows" {
                "WebView2 failed to initialize. Install or repair the Microsoft Edge WebView2 Runtime (https://developer.microsoft.com/microsoft-edge/webview2/), then reopen the plug-in window.".to_owned()
            } else {
                "Embedded WebView failed to initialize. Native fallback controls remain active below.".to_owned()
            };
            (fault.summary.clone(), remediation)
        }
        _ => (
            fault.summary.clone(),
            "Native fallback controls remain active below.".to_owned(),
        ),
    };

    let mut details_parts = Vec::new();
    if !fault.details.is_empty() {
        details_parts.push(fault.details.clone());
    }
    if !stderr.is_empty() {
        details_parts.push(truncate_tail(stderr, 1024).to_owned());
    }
    if !fault.probed_paths.is_empty() {
        details_parts.push(format!(
            "Probed paths:\n  {}",
            fault.probed_paths.join("\n  ")
        ));
    }

    DiagnosticBanner {
        title,
        summary,
        remediation,
        details: details_parts.join("\n\n"),
        reported,
    }
}

/// Bounded ring buffer capturing the trailing ~8 KiB of child stderr.
#[derive(Default)]
pub struct StderrRing {
    buf: String,
    max_bytes: usize,
}

impl StderrRing {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            buf: String::new(),
            max_bytes: max_bytes.max(256),
        }
    }

    pub fn push_line(&mut self, line: &str) {
        if !self.buf.is_empty() {
            self.buf.push('\n');
        }
        self.buf.push_str(line);
        if self.buf.len() > self.max_bytes {
            let excess = self.buf.len() - self.max_bytes;
            let mut cut = excess;
            while cut < self.buf.len() && !self.buf.is_char_boundary(cut) {
                cut += 1;
            }
            self.buf.drain(..cut);
        }
    }

    pub fn as_str(&self) -> &str {
        &self.buf
    }
}

fn truncate_tail(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut start = text.len() - max_bytes;
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_owned()
}

fn detect_distro() -> (String, bool) {
    #[cfg(target_os = "linux")]
    {
        if let Ok(content) = fs::read_to_string("/etc/os-release") {
            let mut pretty = String::new();
            let mut id = String::new();
            for line in content.lines() {
                if let Some(val) = line.strip_prefix("PRETTY_NAME=") {
                    pretty = val.trim().trim_matches('"').to_owned();
                } else if let Some(val) = line.strip_prefix("ID=") {
                    id = val.trim().trim_matches('"').to_ascii_lowercase();
                }
            }
            let is_nixos = id == "nixos" || pretty.to_ascii_lowercase().contains("nixos");
            return (if pretty.is_empty() { id } else { pretty }, is_nixos);
        }
        (String::new(), false)
    }
    #[cfg(target_os = "macos")]
    {
        ("macOS".to_owned(), false)
    }
    #[cfg(target_os = "windows")]
    {
        ("Windows".to_owned(), false)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        (std::env::consts::OS.to_owned(), false)
    }
}

fn detect_display_server() -> String {
    #[cfg(target_os = "linux")]
    {
        if let Ok(session) = std::env::var("XDG_SESSION_TYPE") {
            let lower = session.trim().to_ascii_lowercase();
            if lower == "wayland" || lower == "x11" {
                return lower;
            }
        }
        if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
            return "wayland".to_owned();
        }
        if std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) {
            return "x11".to_owned();
        }
        "unknown".to_owned()
    }
    #[cfg(target_os = "macos")]
    {
        "cocoa".to_owned()
    }
    #[cfg(target_os = "windows")]
    {
        "win32".to_owned()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        "unknown".to_owned()
    }
}

fn faults_log_path() -> Option<PathBuf> {
    if let Some(override_path) = std::env::var_os("MANIFOLD_FAULTS_LOG").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(override_path));
    }
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)?;
        Some(base.join("Manifold").join("faults.log"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
        Some(base.join("manifold").join("faults.log"))
    }
}

fn append_fault_log(fault: &HostFault, env: &HostEnvInfo) -> bool {
    let Some(path) = faults_log_path() else {
        return false;
    };
    if let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return false;
    }
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() >= MAX_FAULTS_LOG_BYTES
    {
        let backup = path.with_extension("log.1");
        let _ = fs::rename(&path, backup);
    }
    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let record = json!({
        "tsMs": ts_ms,
        "faultKind": fault.fault_kind,
        "surface": fault.surface,
        "plugin": fault.device_name,
        "summary": fault.summary,
        "details": fault.details,
        "exitCode": fault.exit_code,
        "signal": fault.signal,
        "stderr": fault.stderr.as_deref().map(|s| truncate_tail(s, 2048)),
        "probedPaths": fault.probed_paths,
        "distro": env.distro,
        "displayServer": env.display_server,
    });
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) else {
        return false;
    };
    writeln!(file, "{record}").is_ok()
}

fn post_plain_http(
    endpoint: &str,
    bearer_token: &str,
    body: &str,
    timeout: Duration,
) -> Result<u16, String> {
    use std::io::Read;
    use std::net::{TcpStream, ToSocketAddrs};

    let rest = endpoint
        .strip_prefix("http://")
        .ok_or_else(|| "expected http:// URL".to_owned())?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, addr_str) = if host_port.contains(':') {
        (host_port, host_port.to_owned())
    } else {
        (host_port, format!("{host_port}:80"))
    };
    let addr = addr_str
        .to_socket_addrs()
        .map_err(|e| format!("DNS resolve failed for {addr_str}: {e}"))?
        .next()
        .ok_or_else(|| format!("no socket address for {addr_str}"))?;
    let mut stream =
        TcpStream::connect_timeout(&addr, timeout).map_err(|e| format!("connect failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if !bearer_token.is_empty() {
        req.push_str(&format!("Authorization: Bearer {bearer_token}\r\n"));
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.write_all(body.as_bytes()))
        .and_then(|_| stream.flush())
        .map_err(|e| format!("write failed: {e}"))?;

    let mut resp = [0u8; 512];
    let n = stream
        .read(&mut resp)
        .map_err(|e| format!("read failed: {e}"))?;
    let head = String::from_utf8_lossy(&resp[..n]);
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("invalid HTTP response: {head}"))?;
    if (200..300).contains(&status) {
        Ok(status)
    } else {
        Err(format!("HTTP {status}"))
    }
}

#[cfg(unix)]
fn post_curl(
    endpoint: &str,
    bearer_token: &str,
    body: &str,
    timeout: Duration,
) -> Result<u16, String> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::process::{Command, Stdio};

    let curl_bin = find_curl_binary().ok_or_else(|| "curl binary not found".to_owned())?;
    let secs = timeout.as_secs().max(1).to_string();

    // Keep the bearer token out of process argv (`ps`) using a mode-0600
    // temporary curl config file removed immediately on drop.
    struct TempGuard(Option<PathBuf>);
    impl Drop for TempGuard {
        fn drop(&mut self) {
            if let Some(p) = self.0.take() {
                let _ = fs::remove_file(p);
            }
        }
    }

    let mut cmd = Command::new(&curl_bin);
    cmd.args([
        "--silent",
        "--show-error",
        "--max-time",
        &secs,
        "--connect-timeout",
        &secs,
        "-X",
        "POST",
        "-H",
        "Content-Type: application/json",
        "--output",
        "/dev/null",
        "--write-out",
        "%{http_code}",
        "--data-binary",
        "@-",
    ]);

    let mut _cfg_guard = TempGuard(None);
    if !bearer_token.is_empty() {
        let escaped = bearer_token.replace('\\', "\\\\").replace('"', "\\\"");
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let cfg_path =
            std::env::temp_dir().join(format!("manifold-diag-{}-{ts}.cfg", std::process::id()));
        if let Ok(mut f) = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&cfg_path)
            && writeln!(f, "header = \"Authorization: Bearer {escaped}\"").is_ok()
        {
            cmd.arg("--config").arg(&cfg_path);
            _cfg_guard.0 = Some(cfg_path);
        } else {
            cmd.arg("-H")
                .arg(format!("Authorization: Bearer {bearer_token}"));
        }
    }

    cmd.arg(endpoint)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to spawn {}: {e}", curl_bin.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(body.as_bytes());
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("curl wait failed: {e}"))?;
    let status_text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let status = status_text.parse::<u16>().unwrap_or(0);
    if output.status.success() && (200..300).contains(&status) {
        Ok(status)
    } else {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(format!("curl failed (http={status}): {err}"))
    }
}

#[cfg(unix)]
fn find_curl_binary() -> Option<PathBuf> {
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join("curl");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for fixed in [
        "/run/current-system/sw/bin/curl",
        "/usr/bin/curl",
        "/usr/local/bin/curl",
        "/opt/homebrew/bin/curl",
    ] {
        let p = PathBuf::from(fixed);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn post_winhttp(
    endpoint: &str,
    bearer_token: &str,
    body: &str,
    timeout: Duration,
) -> Result<u16, String> {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
        WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReceiveResponse, WinHttpSendRequest,
        WinHttpSetTimeouts,
    };

    let rest = endpoint
        .strip_prefix("https://")
        .ok_or_else(|| "expected https:// URL".to_owned())?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port): (&str, u16) = match host_port.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) => {
            (h, p.parse::<u16>().unwrap_or(443))
        }
        _ => (host_port, 443),
    };

    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let agent = wide("Manifold-Diagnostics/1.0");
    let host_w = wide(host);
    let method_w = wide("POST");
    let path_w = wide(path);
    let mut headers = String::from("Content-Type: application/json\r\n");
    if !bearer_token.is_empty() {
        headers.push_str(&format!("Authorization: Bearer {bearer_token}\r\n"));
    }
    let headers_w = wide(&headers);
    let timeout_ms = timeout.as_millis().min(i32::MAX as u128) as i32;

    struct WinHttpHandle(*mut c_void);
    impl Drop for WinHttpHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let session = WinHttpHandle(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            null(),
            null(),
            0,
        )
    });
    if session.0.is_null() {
        return Err("WinHttpOpen failed".into());
    }
    unsafe {
        WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
    }
    let connect = WinHttpHandle(unsafe { WinHttpConnect(session.0, host_w.as_ptr(), port, 0) });
    if connect.0.is_null() {
        return Err("WinHttpConnect failed".into());
    }
    let request = WinHttpHandle(unsafe {
        WinHttpOpenRequest(
            connect.0,
            method_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        )
    });
    if request.0.is_null() {
        return Err("WinHttpOpenRequest failed".into());
    }
    let _ = unsafe {
        WinHttpAddRequestHeaders(
            request.0,
            headers_w.as_ptr(),
            (headers_w.len() - 1) as u32,
            WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
        )
    };
    let ok = unsafe {
        WinHttpSendRequest(
            request.0,
            null(),
            0,
            body.as_ptr() as *const c_void,
            body.len() as u32,
            body.len() as u32,
            0,
        )
    };
    if ok == 0 {
        return Err("WinHttpSendRequest failed".into());
    }
    if unsafe { WinHttpReceiveResponse(request.0, null_mut()) } == 0 {
        return Err("WinHttpReceiveResponse failed".into());
    }
    let mut status_code: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let qok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status_code as *mut u32).cast(),
            &mut size,
            null_mut(),
        )
    };
    if qok == 0 {
        return Err("WinHttpQueryHeaders failed".into());
    }
    let status = status_code as u16;
    if (200..300).contains(&status) {
        Ok(status)
    } else {
        Err(format!("HTTP {status}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::TcpListener;

    fn sample_nixos_env() -> HostEnvInfo {
        HostEnvInfo {
            os: "linux".into(),
            distro: "NixOS 25.05 (Warbler)".into(),
            is_nixos: true,
            display_server: "wayland".into(),
        }
    }

    #[test]
    fn parses_diagnostics_config_and_maps_shared_pack_plugins() {
        let raw = r#"{
            "schemaVersion": 1,
            "enabled": true,
            "endpoint": "https://example.invalid/api/v1/reports",
            "bearerToken": "tok_test",
            "grantId": "grt_123",
            "surface": "vst3",
            "os": "linux",
            "plugin": { "slug": "default", "name": "Default", "version": "0.1.0", "rev": "aaa", "shellVersion": "0.2.70" },
            "plugins": {
                "Chimera": { "slug": "chimera", "name": "Chimera", "version": "0.2.0", "rev": "f1e69dc3", "shellVersion": "0.2.70-nightly.20270101.2" }
            }
        }"#;
        let cfg = DiagnosticsConfig::from_json_str(raw).expect("valid config");
        assert!(cfg.enabled);
        assert_eq!(cfg.grant_id, "grt_123");
        let chimera = cfg.resolve_plugin("Chimera");
        assert_eq!(chimera.slug, "chimera");
        assert_eq!(chimera.rev, "f1e69dc3");
        let fallback = cfg.resolve_plugin("UnknownSynth");
        assert_eq!(fallback.slug, "default");
    }

    #[test]
    fn parses_hub_provision_config_js_fallback_when_auto_capture_enabled() {
        let enabled_js = r#"window.__MANIFOLD_HUB_PROVISION__ = {
            "apiBase": "https://example.invalid",
            "token": "mfb_abc",
            "grantId": "grt_js",
            "capabilities": { "autoErrorCapture": true },
            "plugin": { "slug": "chimera", "name": "Chimera", "version": "0.2.0", "rev": "123", "shellVersion": "0.2.70" }
        };"#;
        let cfg = DiagnosticsConfig::from_hub_provision_js(enabled_js).expect("parsed js");
        assert!(cfg.enabled);
        assert_eq!(cfg.endpoint, "https://example.invalid/api/v1/reports");
        assert_eq!(cfg.bearer_token, "mfb_abc");

        let disabled_js = r#"window.__MANIFOLD_HUB_PROVISION__ = {
            "apiBase": "https://example.invalid",
            "capabilities": { "autoErrorCapture": false }
        };"#;
        assert!(DiagnosticsConfig::from_hub_provision_js(disabled_js).is_none());
    }

    #[test]
    fn extracts_missing_shared_lib_and_builds_nixos_remediation_banner() {
        let stderr = "manifold-editor: error while loading shared libraries: libwebkit2gtk-4.1.so.0: cannot open shared object file: No such file or directory\n";
        assert_eq!(
            extract_missing_shared_library(stderr).as_deref(),
            Some("libwebkit2gtk-4.1.so.0")
        );
        let fault = HostFault {
            fault_kind: "editor.child_exited".into(),
            category: "crash".into(),
            severity: "blocker".into(),
            surface: "vst3".into(),
            device_name: "Chimera".into(),
            summary: "manifold-editor exited with status 127".into(),
            exit_code: Some(127),
            stderr: Some(stderr.into()),
            ..Default::default()
        };
        let banner = build_diagnostic_banner(&fault, &sample_nixos_env(), true);
        assert!(banner.summary.contains("libwebkit2gtk-4.1.so.0"));
        assert!(banner.remediation.contains("programs.nix-ld.libraries"));
        assert!(banner.remediation.contains("webkitgtk_4_1"));
        assert!(banner.reported);
        let parsed: Value = serde_json::from_str(&banner.to_protocol_line()).unwrap();
        assert_eq!(parsed["kind"], "diagnostic-banner");
        assert_eq!(parsed["reported"], true);
    }

    #[test]
    fn stderr_ring_keeps_trailing_bytes_within_bound() {
        let mut ring = StderrRing::new(256);
        for i in 0..40 {
            ring.push_line(&format!("stderr line number {i:02} with extra payload"));
        }
        assert!(ring.as_str().len() <= 256);
        assert!(ring.as_str().contains("stderr line number 39"));
    }

    #[test]
    fn posts_exact_report_schema_over_local_http_and_respects_kill_switches() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut raw = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        raw.extend_from_slice(&chunk[..n]);
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&raw[..pos]);
                            let content_len = head
                                .lines()
                                .find_map(|l| {
                                    let (k, v) = l.split_once(':')?;
                                    k.eq_ignore_ascii_case("content-length")
                                        .then(|| v.trim().parse::<usize>().ok())
                                        .flatten()
                                })
                                .unwrap_or(0);
                            if raw.len() >= pos + 4 + content_len {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
            String::from_utf8_lossy(&raw).into_owned()
        });

        let cfg = DiagnosticsConfig {
            schema_version: 1,
            enabled: true,
            endpoint: format!("http://{addr}/api/v1/reports"),
            bearer_token: "mfb_secret_123".into(),
            grant_id: "grt_test".into(),
            surface: "vst3".into(),
            os: "linux".into(),
            plugin: Some(PluginIdentity {
                slug: "chimera".into(),
                name: "Chimera".into(),
                version: "0.2.0".into(),
                rev: "f1e69dc3".into(),
                shell_version: "0.2.70".into(),
            }),
            plugins: BTreeMap::new(),
        };
        let fault = HostFault {
            fault_kind: "test.http_report_schema".into(),
            category: "crash".into(),
            severity: "blocker".into(),
            surface: "vst3".into(),
            device_name: "Chimera".into(),
            summary: "Test HTTP schema verification for missing lib".into(),
            details: "manifold-editor exited early".into(),
            exit_code: Some(127),
            stderr: Some("error while loading shared libraries: libwebkit2gtk-4.1.so.0".into()),
            probed_paths: vec!["/opt/vst3/manifold-editor".into()],
            ..Default::default()
        };

        // Disabled config must stay dormant (no network traffic).
        let mut disabled_cfg = cfg.clone();
        disabled_cfg.enabled = false;
        let dormant = report_fault_with(
            fault.clone(),
            Some(disabled_cfg),
            &sample_nixos_env(),
            Arc::new(SystemDiagnosticsTransport),
            true,
        );
        assert!(!dormant.outbound_queued);

        // Enabled config POSTs exact payload synchronously in test mode.
        let outcome = report_fault_with(
            fault,
            Some(cfg),
            &sample_nixos_env(),
            Arc::new(SystemDiagnosticsTransport),
            true,
        );
        assert!(outcome.outbound_queued);

        let raw_http = server.join().unwrap();
        assert!(raw_http.contains("POST /api/v1/reports HTTP/1.1"));
        assert!(raw_http.contains("Authorization: Bearer mfb_secret_123"));
        let (_, body) = raw_http.split_once("\r\n\r\n").unwrap();
        let json: Value = serde_json::from_str(body).unwrap();
        assert_eq!(json["schemaVersion"], 1);
        assert_eq!(json["kind"], "auto_error");
        assert_eq!(json["category"], "crash");
        assert_eq!(json["severity"], "blocker");
        assert_eq!(json["grantId"], "grt_test");
        assert_eq!(json["plugin"]["slug"], "chimera");
        assert_eq!(json["surface"], "vst3");
        assert_eq!(json["os"], "linux");
        assert_eq!(json["diagnostics"]["faultKind"], "test.http_report_schema");
        assert_eq!(json["diagnostics"]["exitCode"], 127);
        assert_eq!(json["diagnostics"]["displayServer"], "wayland");
        assert!(
            json["diagnostics"]["distro"]
                .as_str()
                .unwrap()
                .contains("NixOS")
        );
        assert_eq!(
            json["diagnostics"]["probedPaths"][0],
            "/opt/vst3/manifold-editor"
        );
        assert!(json["diagnostics"]["errors"].as_array().unwrap().len() == 1);
    }

    #[test]
    fn reporter_dedups_identical_faults_and_enforces_per_process_cap() {
        let mut st = ReporterState::new();
        assert!(st.try_reserve("editor.child_exited", "fp-1"));
        assert!(!st.try_reserve("editor.child_exited", "fp-1"));
        assert!(st.try_reserve("editor.child_exited", "fp-2"));
        assert!(st.try_reserve("editor.spawn_failed", "fp-3"));
        assert!(st.try_reserve("editor.bundle_missing", "fp-4"));
        assert!(st.try_reserve("editor.startup_timeout", "fp-5"));
        // 6th distinct fault exceeds MAX_OUTBOUND_REPORTS_PER_PROCESS (5).
        assert!(!st.try_reserve("host.network_bind_failed", "fp-6"));
    }
}
