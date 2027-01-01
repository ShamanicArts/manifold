//! Default [`InstallerPort`] implementation: manifest sync, SHA-256 verified
//! downloads, atomic binary swaps preserving user presets/projects, inbox fix
//! tracking, and diagnostics kill-switch toggling.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::archive::extract_zip_file;
use crate::http::{
    DEFAULT_DOWNLOAD_TIMEOUT, DEFAULT_JSON_TIMEOUT, HttpTransport, SystemHttpTransport,
};
use crate::model::{
    DiagSwitchStatus, InboxFix, InscribeItemResult, InscribeProgress, InscribeReport,
    InscribeRequest, InstallPaths, InstallerError, InstallerManifest, InstallerPort,
    InstallerThemeSpec, PluginFormat, PreflightReport, PurgeReport, TargetOs,
};
use crate::packaging::copy_dir_recursive;
use crate::preflight::{default_stale_shell_names, purge_stale_shells, run_preflight_scan};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstalledStateRecord {
    release_id: String,
    plugins: BTreeMap<String, BTreeMap<String, InstalledPayloadMeta>>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstalledPayloadMeta {
    sha256: String,
    grant_id: Option<String>,
    installed_paths: Vec<PathBuf>,
}

/// Production [`InstallerPort`] engine backed by any [`HttpTransport`].
pub struct DefaultInstallerEngine {
    paths: InstallPaths,
    stale_shell_names: Vec<String>,
    transport: Arc<dyn HttpTransport>,
    cached_inbox_fixes: Mutex<Vec<InboxFix>>,
    diag_enabled_cache: Mutex<bool>,
}

impl DefaultInstallerEngine {
    pub fn new(paths: InstallPaths) -> Self {
        Self::with_transport(
            paths,
            default_stale_shell_names(),
            Arc::new(SystemHttpTransport),
        )
    }

    pub fn with_transport(
        paths: InstallPaths,
        stale_shell_names: Vec<String>,
        transport: Arc<dyn HttpTransport>,
    ) -> Self {
        let initial_diag = !env_diag_disabled() && !read_killswitch_env_disabled(&paths);
        Self {
            paths,
            stale_shell_names,
            transport,
            cached_inbox_fixes: Mutex::new(Vec::new()),
            diag_enabled_cache: Mutex::new(initial_diag),
        }
    }

    pub fn set_cached_inbox_fixes(&self, fixes: Vec<InboxFix>) {
        if let Ok(mut guard) = self.cached_inbox_fixes.lock() {
            *guard = fixes;
        }
    }
}

impl InstallerPort for DefaultInstallerEngine {
    fn install_paths(&self) -> &InstallPaths {
        &self.paths
    }

    fn fetch_manifest(
        &self,
        hub_origin: &str,
        bearer_token: &str,
        os: TargetOs,
    ) -> Result<InstallerManifest, InstallerError> {
        let origin = hub_origin.trim().trim_end_matches('/');
        if origin.is_empty() {
            return Err(InstallerError::InvalidInput(
                "hub_origin cannot be empty".into(),
            ));
        }
        let url = format!("{origin}/api/v1/installer/manifest?os={}", os.as_str());
        let resp = self
            .transport
            .get_bytes(&url, Some(bearer_token), DEFAULT_JSON_TIMEOUT)?;
        if !(200..300).contains(&resp.status) {
            let body = String::from_utf8_lossy(&resp.body);
            return Err(InstallerError::Http(format!(
                "manifest request failed (HTTP {}): {}",
                resp.status,
                body.trim()
            )));
        }
        let manifest: InstallerManifest = serde_json::from_slice(&resp.body).map_err(|e| {
            InstallerError::Http(format!("failed to parse installer manifest JSON: {e}"))
        })?;
        self.set_cached_inbox_fixes(manifest.inbox_fixes.clone());
        Ok(manifest)
    }

    fn fetch_theme(
        &self,
        theme_url: &str,
        bearer_token: &str,
    ) -> Result<InstallerThemeSpec, InstallerError> {
        let url = theme_url.trim();
        if url.is_empty() {
            return Err(InstallerError::InvalidInput(
                "theme_url cannot be empty".into(),
            ));
        }
        let token = if bearer_token.trim().is_empty() {
            None
        } else {
            Some(bearer_token)
        };
        let resp = self.transport.get_bytes(url, token, DEFAULT_JSON_TIMEOUT)?;
        if !(200..300).contains(&resp.status) {
            return Err(InstallerError::Http(format!(
                "theme request failed (HTTP {})",
                resp.status
            )));
        }
        let mut spec: InstallerThemeSpec = serde_json::from_slice(&resp.body).map_err(|e| {
            InstallerError::Http(format!("failed to parse installer theme JSON: {e}"))
        })?;
        spec.enforce_fixed_window();
        Ok(spec)
    }

    fn preflight_scan(&self) -> PreflightReport {
        run_preflight_scan(&self.paths, &self.stale_shell_names)
    }

    fn purge_stale(&self, paths: &[PathBuf]) -> Result<PurgeReport, InstallerError> {
        purge_stale_shells(paths, &self.paths, &self.stale_shell_names)
    }

    fn inscribe_payloads(
        &self,
        request: &InscribeRequest,
        progress: &mut dyn FnMut(InscribeProgress),
    ) -> Result<InscribeReport, InstallerError> {
        let mut work_items = Vec::new();
        for slug in &request.slugs {
            let Some(plugin) = request.manifest.plugins.iter().find(|p| p.slug == *slug) else {
                return Err(InstallerError::InvalidInput(format!(
                    "plugin `{slug}` not found in manifest"
                )));
            };
            for &format in &request.formats {
                if let Some(artifact) = plugin.formats.artifact(request.os, format) {
                    work_items.push((plugin, format, artifact));
                }
            }
        }

        if work_items.is_empty() {
            return Err(InstallerError::InvalidInput(
                "no matching plugin/format artifacts selected for target OS".into(),
            ));
        }

        let dl_dir = self.paths.state_dir.join("downloads");
        fs::create_dir_all(&dl_dir)?;

        let total = work_items.len();
        let mut results = Vec::with_capacity(total);
        let mut state = load_installed_state(&self.paths);
        state.release_id = request.manifest.release_id.clone();

        for (idx, (plugin, format, artifact)) in work_items.into_iter().enumerate() {
            let url = resolve_download_url(
                &request.manifest,
                &plugin.slug,
                request.os,
                format,
                artifact,
            );
            progress(InscribeProgress {
                completed: idx,
                total,
                slug: plugin.slug.clone(),
                format,
                stage: format!("DOWNLOADING {} ({})", plugin.name, format.upper()),
            });

            let zip_part = dl_dir.join(format!(
                "{}-{}-{}-{}.zip.part",
                plugin.slug,
                request.os.as_str(),
                format.as_str(),
                unique_stamp()
            ));
            let dl_res = self.transport.download_to_file(
                &url,
                Some(&request.bearer_token),
                &zip_part,
                DEFAULT_DOWNLOAD_TIMEOUT,
            );
            let dl = match dl_res {
                Ok(dl) => dl,
                Err(err) => {
                    let _ = fs::remove_file(&zip_part);
                    return Err(err);
                }
            };
            if !(200..300).contains(&dl.status) {
                let _ = fs::remove_file(&zip_part);
                return Err(InstallerError::Http(format!(
                    "download failed for {}/{} (HTTP {})",
                    plugin.slug,
                    format.as_str(),
                    dl.status
                )));
            }

            progress(InscribeProgress {
                completed: idx,
                total,
                slug: plugin.slug.clone(),
                format,
                stage: format!("VERIFYING SHA-256 {}", plugin.name),
            });

            if let Some(expected_hdr) = dl
                .header("x-manifold-sha256")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                && !expected_hdr.eq_ignore_ascii_case(&dl.sha256_hex)
            {
                let _ = fs::remove_file(&zip_part);
                return Err(InstallerError::IntegrityMismatch {
                    artifact: format!("{}/{}", plugin.slug, format.as_str()),
                    expected: expected_hdr.to_owned(),
                    actual: dl.sha256_hex,
                });
            }

            if !artifact.provisioned
                && !artifact.raw_sha256.trim().is_empty()
                && !artifact
                    .raw_sha256
                    .trim()
                    .eq_ignore_ascii_case(&dl.sha256_hex)
            {
                let _ = fs::remove_file(&zip_part);
                return Err(InstallerError::IntegrityMismatch {
                    artifact: format!("{}/{}", plugin.slug, format.as_str()),
                    expected: artifact.raw_sha256.clone(),
                    actual: dl.sha256_hex,
                });
            }

            progress(InscribeProgress {
                completed: idx,
                total,
                slug: plugin.slug.clone(),
                format,
                stage: format!("INSCRIBING {} -> {}", plugin.name, format.upper()),
            });

            let target_root = self.paths.dir_for(format);
            let installed_paths = extract_and_swap_atomic(&zip_part, target_root, format);
            let _ = fs::remove_file(&zip_part);
            let installed_paths = installed_paths?;

            let grant_id = dl.header("x-manifold-grant-id").map(str::to_owned);
            state
                .plugins
                .entry(plugin.slug.clone())
                .or_default()
                .insert(
                    format.as_str().to_owned(),
                    InstalledPayloadMeta {
                        sha256: dl.sha256_hex.clone(),
                        grant_id: grant_id.clone(),
                        installed_paths: installed_paths.clone(),
                    },
                );

            results.push(InscribeItemResult {
                slug: plugin.slug.clone(),
                format,
                sha256: dl.sha256_hex,
                grant_id,
                installed_paths,
                bytes_downloaded: dl.bytes_written,
            });

            progress(InscribeProgress {
                completed: idx + 1,
                total,
                slug: plugin.slug.clone(),
                format,
                stage: format!("INSCRIBED {} ({})", plugin.name, format.upper()),
            });
        }

        save_installed_state(&self.paths, &state)?;
        Ok(InscribeReport {
            items: results,
            release_id: request.manifest.release_id.clone(),
        })
    }

    fn read_inbox_fixes(&self) -> Vec<InboxFix> {
        self.cached_inbox_fixes
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    fn set_diag_kill_switch(&self, enabled: bool) -> Result<DiagSwitchStatus, InstallerError> {
        fs::create_dir_all(&self.paths.state_dir)?;
        let env_file = self.paths.diag_killswitch_env_path();
        let env_line = if enabled {
            "MANIFOLD_DIAGNOSTICS=1\n"
        } else {
            "MANIFOLD_DIAGNOSTICS=0\n"
        };
        fs::write(&env_file, env_line)?;

        let mut updated_configs = Vec::new();
        for cfg_path in discover_diagnostics_configs(&self.paths) {
            if update_diagnostics_json_enabled(&cfg_path, enabled)? {
                updated_configs.push(cfg_path);
            }
        }

        if let Ok(mut guard) = self.diag_enabled_cache.lock() {
            *guard = enabled;
        }

        Ok(DiagSwitchStatus {
            enabled,
            env_override_disabled: env_diag_disabled(),
            updated_configs,
            env_file,
        })
    }

    fn diag_kill_switch_status(&self) -> DiagSwitchStatus {
        let enabled = self
            .diag_enabled_cache
            .lock()
            .map(|g| *g)
            .unwrap_or_else(|_| !read_killswitch_env_disabled(&self.paths));
        DiagSwitchStatus {
            enabled: enabled && !env_diag_disabled(),
            env_override_disabled: env_diag_disabled(),
            updated_configs: discover_diagnostics_configs(&self.paths),
            env_file: self.paths.diag_killswitch_env_path(),
        }
    }
}

fn resolve_download_url(
    manifest: &InstallerManifest,
    slug: &str,
    os: TargetOs,
    format: PluginFormat,
    artifact: &crate::model::FormatArtifact,
) -> String {
    if artifact.download_url.starts_with("http://") || artifact.download_url.starts_with("https://")
    {
        return artifact.download_url.clone();
    }
    let origin = manifest.hub_origin.trim().trim_end_matches('/');
    if artifact.download_url.starts_with('/') && !origin.is_empty() {
        return format!("{origin}{}", artifact.download_url);
    }
    format!(
        "{origin}/api/v1/installer/download/{slug}/{}/{}",
        os.as_str(),
        format.as_str()
    )
}

fn extract_and_swap_atomic(
    zip_path: &Path,
    target_root: &Path,
    format: PluginFormat,
) -> Result<Vec<PathBuf>, InstallerError> {
    fs::create_dir_all(target_root)?;
    let stamp = unique_stamp();
    let stage_dir = target_root.join(format!(".manifold-stage-{stamp}"));

    let result = (|| -> Result<Vec<PathBuf>, InstallerError> {
        extract_zip_file(zip_path, &stage_dir)?;
        let payload_root = unwrap_single_wrapper_dir(&stage_dir, format);
        let items = collect_installable_items(&payload_root, format)?;
        if items.is_empty() {
            return Err(InstallerError::Archive(format!(
                "archive contained no installable {} payloads",
                format.upper()
            )));
        }
        let mut installed = Vec::with_capacity(items.len());
        for src in items {
            let Some(name) = src.file_name() else {
                continue;
            };
            let dst = target_root.join(name);
            atomic_replace_entry(&src, &dst, stamp)?;
            installed.push(dst);
        }
        Ok(installed)
    })();

    let _ = fs::remove_dir_all(&stage_dir);
    result
}

/// If a ZIP puts all files inside one top-level folder (not itself a `.vst3`
/// bundle), descend one level so we install the actual plugin items.
fn unwrap_single_wrapper_dir(stage_dir: &Path, format: PluginFormat) -> PathBuf {
    if !collect_installable_items(stage_dir, format)
        .unwrap_or_default()
        .is_empty()
    {
        return stage_dir.to_path_buf();
    }
    let Ok(entries) = fs::read_dir(stage_dir) else {
        return stage_dir.to_path_buf();
    };
    let dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| !n.starts_with('.') && n != "__MACOSX")
        })
        .collect();
    if dirs.len() == 1 {
        dirs[0].clone()
    } else {
        stage_dir.to_path_buf()
    }
}

fn collect_installable_items(
    root: &Path,
    format: PluginFormat,
) -> Result<Vec<PathBuf>, InstallerError> {
    let mut items = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.starts_with('.') || name == "__MACOSX" {
            continue;
        }
        let include = match format {
            PluginFormat::Vst3 => path.is_dir() && name.ends_with(".vst3"),
            PluginFormat::Clap => {
                (path.is_file()
                    && (name.ends_with(".clap")
                        || name == "manifold-editor"
                        || name == "manifold-editor.exe"
                        || name == "WebView2Loader.dll"))
                    || (path.is_dir() && (name.ends_with(".clap") || name == "assets"))
            }
        };
        if include {
            items.push(path);
        }
    }
    items.sort();
    Ok(items)
}

/// Atomically swap `src` into `dst` (same filesystem), backing up any existing
/// binary/bundle and restoring on failure so DAW folders are never half-written.
fn atomic_replace_entry(src: &Path, dst: &Path, stamp: u128) -> Result<(), InstallerError> {
    let backup = if dst.exists() {
        let name = dst
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("payload");
        let bak = dst
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!(".manifold-bak-{name}-{stamp}"));
        fs::rename(dst, &bak)?;
        Some(bak)
    } else {
        None
    };

    let install_res = fs::rename(src, dst).or_else(|_| {
        if src.is_dir() {
            copy_dir_recursive(src, dst)
        } else {
            fs::copy(src, dst).map(|_| ()).map_err(InstallerError::from)
        }
    });

    match install_res {
        Ok(()) => {
            if let Some(bak) = backup {
                if bak.is_dir() {
                    let _ = fs::remove_dir_all(&bak);
                } else {
                    let _ = fs::remove_file(&bak);
                }
            }
            Ok(())
        }
        Err(err) => {
            if let Some(bak) = backup {
                let _ = fs::rename(&bak, dst);
            }
            Err(err)
        }
    }
}

fn discover_diagnostics_configs(paths: &InstallPaths) -> Vec<PathBuf> {
    let mut found = Vec::new();
    // CLAP shared assets
    let clap_diag = paths
        .clap_dir
        .join("assets")
        .join("manifold-diagnostics.json");
    if clap_diag.is_file() {
        found.push(clap_diag);
    }
    // VST3 bundle assets
    if let Ok(entries) = fs::read_dir(&paths.vst3_dir) {
        for entry in entries.filter_map(Result::ok) {
            let p = entry.path();
            if p.is_dir() && p.extension().and_then(|e| e.to_str()) == Some("vst3") {
                for rel in [
                    "Contents/Resources/assets/manifold-diagnostics.json",
                    "Contents/assets/manifold-diagnostics.json",
                ] {
                    let candidate = p.join(rel);
                    if candidate.is_file() {
                        found.push(candidate);
                    }
                }
            }
        }
    }
    found.sort();
    found
}

fn update_diagnostics_json_enabled(path: &Path, enabled: bool) -> Result<bool, InstallerError> {
    let raw = fs::read_to_string(path)?;
    let mut val: Value = serde_json::from_str(&raw).map_err(|e| {
        InstallerError::InvalidInput(format!("invalid JSON in {}: {e}", path.display()))
    })?;
    let Some(obj) = val.as_object_mut() else {
        return Ok(false);
    };
    obj.insert("enabled".to_owned(), Value::Bool(enabled));
    let next = serde_json::to_string_pretty(&val)
        .map_err(|e| InstallerError::Io(format!("serialize error: {e}")))?;
    let tmp = path.with_extension(format!("json.tmp.{}", unique_stamp()));
    fs::write(&tmp, next)?;
    fs::rename(&tmp, path)?;
    Ok(true)
}

fn env_diag_disabled() -> bool {
    match std::env::var("MANIFOLD_DIAGNOSTICS") {
        Ok(v) => matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        Err(_) => false,
    }
}

fn read_killswitch_env_disabled(paths: &InstallPaths) -> bool {
    fs::read_to_string(paths.diag_killswitch_env_path())
        .map(|raw| raw.contains("MANIFOLD_DIAGNOSTICS=0"))
        .unwrap_or(false)
}

fn load_installed_state(paths: &InstallPaths) -> InstalledStateRecord {
    fs::read_to_string(paths.installed_manifest_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_installed_state(
    paths: &InstallPaths,
    state: &InstalledStateRecord,
) -> Result<(), InstallerError> {
    fs::create_dir_all(&paths.state_dir)?;
    let path = paths.installed_manifest_path();
    let tmp = path.with_extension(format!("json.tmp.{}", unique_stamp()));
    let json = serde_json::to_string_pretty(state)
        .map_err(|e| InstallerError::Io(format!("serialize state error: {e}")))?;
    fs::write(&tmp, json)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

fn unique_stamp() -> u128 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    nanos ^ (std::process::id() as u128)
}
