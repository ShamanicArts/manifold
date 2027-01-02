//! Default [`InstallerPort`] implementation: manifest sync, origin-pinned auth,
//! mandatory SHA-256 verification, transactional atomic swaps preserving user
//! presets/projects, inbox notices, and diagnostics kill-switch toggling.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::archive::{extract_zip_file, is_valid_sha256_hex};
use crate::http::{
    DEFAULT_DOWNLOAD_TIMEOUT, DEFAULT_JSON_TIMEOUT, HttpTransport, OriginKey, SystemHttpTransport,
    scoped_bearer_for_url,
};
use crate::model::{
    DiagSwitchStatus, InboxFix, InstallItemResult, InstallPaths, InstallProgress, InstallReport,
    InstallRequest, InstallerError, InstallerManifest, InstallerPort, PluginFormat,
    PreflightReport, PurgeReport, TargetOs,
};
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
    #[serde(default)]
    owned_asset_files: Vec<PathBuf>,
}

/// Generic [`InstallerPort`] implementation backed by any [`HttpTransport`].
pub struct DefaultInstallerEngine {
    paths: InstallPaths,
    stale_shell_names: Vec<String>,
    transport: Arc<dyn HttpTransport>,
    cached_inbox_fixes: Mutex<Vec<InboxFix>>,
    diag_enabled_cache: Mutex<bool>,
    pinned_auth_origin: Mutex<Option<OriginKey>>,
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
            pinned_auth_origin: Mutex::new(None),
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
        let origin_raw = hub_origin.trim().trim_end_matches('/');
        if origin_raw.is_empty() {
            return Err(InstallerError::InvalidInput(
                "hub_origin cannot be empty".into(),
            ));
        }
        let origin_key = OriginKey::parse(origin_raw)?;
        if !bearer_token.trim().is_empty() && !origin_key.allows_credentials() {
            return Err(InstallerError::Http(format!(
                "refusing to send bearer token over non-loopback plain HTTP ({origin_raw})"
            )));
        }
        let url = format!("{origin_raw}/api/v1/installer/manifest?os={}", os.as_str());
        let tok = (!bearer_token.trim().is_empty()).then_some(bearer_token.trim());
        let resp = self.transport.get_bytes(&url, tok, DEFAULT_JSON_TIMEOUT)?;
        if !(200..300).contains(&resp.status) {
            let body = String::from_utf8_lossy(&resp.body);
            return Err(InstallerError::Http(format!(
                "manifest request failed (HTTP {}): {}",
                resp.status,
                body.trim()
            )));
        }
        let mut manifest: InstallerManifest = serde_json::from_slice(&resp.body).map_err(|e| {
            InstallerError::Http(format!("failed to parse installer manifest JSON: {e}"))
        })?;
        // Pin caller's authenticated origin independently of server-supplied JSON.
        manifest.hub_origin = origin_key.base_url();
        if let Ok(mut guard) = self.pinned_auth_origin.lock() {
            *guard = Some(origin_key);
        }
        self.set_cached_inbox_fixes(manifest.inbox_fixes.clone());
        Ok(manifest)
    }

    fn preflight_scan(&self) -> PreflightReport {
        run_preflight_scan(&self.paths, &self.stale_shell_names)
    }

    fn purge_stale(&self, paths: &[PathBuf]) -> Result<PurgeReport, InstallerError> {
        purge_stale_shells(paths, &self.paths, &self.stale_shell_names)
    }

    fn install_payloads(
        &self,
        request: &InstallRequest,
        progress: &mut dyn FnMut(InstallProgress),
    ) -> Result<InstallReport, InstallerError> {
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

        let pinned_origin = self
            .pinned_auth_origin
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .or_else(|| OriginKey::parse(&request.manifest.hub_origin).ok());

        let dl_dir = self.paths.state_dir.join("downloads");
        fs::create_dir_all(&dl_dir)?;

        let total = work_items.len();
        let mut results = Vec::with_capacity(total);
        let mut state = load_installed_state(&self.paths);
        state.release_id = request.manifest.release_id.clone();

        let mut tx = SwapTransaction::default();

        let run_result: Result<(), InstallerError> = (|| {
            for (idx, (plugin, format, artifact)) in work_items.into_iter().enumerate() {
                let url = resolve_download_url(
                    pinned_origin.as_ref(),
                    &request.manifest,
                    &plugin.slug,
                    request.os,
                    format,
                    artifact,
                )?;
                let bearer_for_req = if let Some(ref pinned) = pinned_origin {
                    scoped_bearer_for_url(pinned, &url, &request.bearer_token)?
                } else {
                    let target_origin = OriginKey::parse(&url)?;
                    if !request.bearer_token.trim().is_empty()
                        && !target_origin.allows_credentials()
                    {
                        return Err(InstallerError::Http(format!(
                            "refusing to send bearer token over non-loopback HTTP ({url})"
                        )));
                    }
                    (!request.bearer_token.trim().is_empty()).then_some(request.bearer_token.trim())
                };

                progress(InstallProgress {
                    completed: idx,
                    total,
                    slug: plugin.slug.clone(),
                    format,
                    stage: format!("Downloading {} ({})", plugin.name, format.upper()),
                });

                let zip_part = dl_dir.join(format!(
                    "{}-{}-{}-{}.zip.part",
                    plugin.slug,
                    request.os.as_str(),
                    format.as_str(),
                    unique_stamp()
                ));
                let dl = match self.transport.download_to_file(
                    &url,
                    bearer_for_req,
                    &zip_part,
                    DEFAULT_DOWNLOAD_TIMEOUT,
                ) {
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

                progress(InstallProgress {
                    completed: idx,
                    total,
                    slug: plugin.slug.clone(),
                    format,
                    stage: format!("Verifying SHA-256 for {}", plugin.name),
                });

                if let Err(err) = verify_required_digest(
                    &plugin.slug,
                    format,
                    artifact,
                    dl.header("x-manifold-sha256"),
                    &dl.sha256_hex,
                ) {
                    let _ = fs::remove_file(&zip_part);
                    return Err(err);
                }

                progress(InstallProgress {
                    completed: idx,
                    total,
                    slug: plugin.slug.clone(),
                    format,
                    stage: format!("Installing {} ({})", plugin.name, format.upper()),
                });

                let target_root = self.paths.dir_for(format);
                let prev_owned_assets = state
                    .plugins
                    .get(&plugin.slug)
                    .and_then(|m| m.get(format.as_str()))
                    .map(|meta| meta.owned_asset_files.clone())
                    .unwrap_or_default();
                let other_owned_assets =
                    collect_other_owned_assets(&state, &plugin.slug, format.as_str());

                let swap_out = extract_and_swap_tx(
                    &zip_part,
                    target_root,
                    format,
                    &prev_owned_assets,
                    &other_owned_assets,
                    &mut tx,
                );
                let _ = fs::remove_file(&zip_part);
                let (installed_paths, new_owned_assets) = swap_out?;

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
                            owned_asset_files: new_owned_assets,
                        },
                    );

                results.push(InstallItemResult {
                    slug: plugin.slug.clone(),
                    format,
                    sha256: dl.sha256_hex,
                    grant_id,
                    installed_paths,
                    bytes_downloaded: dl.bytes_written,
                });

                progress(InstallProgress {
                    completed: idx + 1,
                    total,
                    slug: plugin.slug.clone(),
                    format,
                    stage: format!("Installed {} ({})", plugin.name, format.upper()),
                });
            }

            // Re-apply persistent diagnostics opt-out onto any newly installed
            // bundle JSON so updating a plug-in never silently re-enables telemetry.
            if read_killswitch_env_disabled(&self.paths) {
                for cfg_path in discover_diagnostics_configs(&self.paths) {
                    let _ = update_diagnostics_json_enabled(&cfg_path, false);
                }
            }

            save_installed_state(&self.paths, &state)?;
            Ok(())
        })();

        match run_result {
            Ok(()) => {
                tx.commit();
                Ok(InstallReport {
                    items: results,
                    release_id: request.manifest.release_id.clone(),
                })
            }
            Err(err) => {
                let rollback_errs = tx.rollback();
                if rollback_errs.is_empty() {
                    Err(err)
                } else {
                    Err(InstallerError::Io(format!(
                        "{err}; rollback also encountered errors: {}",
                        rollback_errs.join("; ")
                    )))
                }
            }
        }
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
        let tmp = env_file.with_extension(format!("env.tmp.{}", unique_stamp()));
        fs::write(&tmp, env_line)?;
        fs::rename(&tmp, &env_file)?;

        let mut updated_configs = Vec::new();
        for cfg_path in discover_diagnostics_configs(&self.paths) {
            if update_diagnostics_json_enabled(&cfg_path, enabled)? {
                updated_configs.push(cfg_path);
            }
        }

        if let Ok(mut guard) = self.diag_enabled_cache.lock() {
            *guard = enabled;
        }

        let env_off = env_diag_disabled();
        Ok(DiagSwitchStatus {
            enabled: enabled && !env_off,
            env_override_disabled: env_off,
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
        let env_off = env_diag_disabled();
        DiagSwitchStatus {
            enabled: enabled && !env_off,
            env_override_disabled: env_off,
            updated_configs: discover_diagnostics_configs(&self.paths),
            env_file: self.paths.diag_killswitch_env_path(),
        }
    }
}

fn verify_required_digest(
    slug: &str,
    format: PluginFormat,
    artifact: &crate::model::FormatArtifact,
    header_digest: Option<&str>,
    actual_sha256: &str,
) -> Result<(), InstallerError> {
    let artifact_label = format!("{slug}/{}", format.as_str());
    let hdr = header_digest.map(str::trim).filter(|s| !s.is_empty());

    if artifact.provisioned {
        let expected = hdr.ok_or_else(|| {
            InstallerError::Http(format!(
                "missing required X-Manifold-Sha256 header for provisioned artifact {artifact_label}"
            ))
        })?;
        if !is_valid_sha256_hex(expected) {
            return Err(InstallerError::IntegrityMismatch {
                artifact: artifact_label,
                expected: expected.to_owned(),
                actual: actual_sha256.to_owned(),
            });
        }
        if !expected.eq_ignore_ascii_case(actual_sha256) {
            return Err(InstallerError::IntegrityMismatch {
                artifact: artifact_label,
                expected: expected.to_owned(),
                actual: actual_sha256.to_owned(),
            });
        }
        return Ok(());
    }

    let raw_expected = artifact.raw_sha256.trim();
    if !is_valid_sha256_hex(raw_expected) {
        return Err(InstallerError::IntegrityMismatch {
            artifact: artifact_label,
            expected: if raw_expected.is_empty() {
                "<missing rawSha256>".to_owned()
            } else {
                raw_expected.to_owned()
            },
            actual: actual_sha256.to_owned(),
        });
    }
    if !raw_expected.eq_ignore_ascii_case(actual_sha256) {
        return Err(InstallerError::IntegrityMismatch {
            artifact: artifact_label,
            expected: raw_expected.to_owned(),
            actual: actual_sha256.to_owned(),
        });
    }
    if let Some(expected_hdr) = hdr
        && (!is_valid_sha256_hex(expected_hdr) || !expected_hdr.eq_ignore_ascii_case(actual_sha256))
    {
        return Err(InstallerError::IntegrityMismatch {
            artifact: artifact_label,
            expected: expected_hdr.to_owned(),
            actual: actual_sha256.to_owned(),
        });
    }
    Ok(())
}

fn resolve_download_url(
    pinned_origin: Option<&OriginKey>,
    manifest: &InstallerManifest,
    slug: &str,
    os: TargetOs,
    format: PluginFormat,
    artifact: &crate::model::FormatArtifact,
) -> Result<String, InstallerError> {
    if artifact.download_url.starts_with("http://") || artifact.download_url.starts_with("https://")
    {
        return Ok(artifact.download_url.clone());
    }
    let origin = pinned_origin
        .map(OriginKey::base_url)
        .unwrap_or_else(|| manifest.hub_origin.trim().trim_end_matches('/').to_owned());
    if origin.is_empty() {
        return Err(InstallerError::InvalidInput(format!(
            "cannot resolve relative download URL for {slug} without hub_origin"
        )));
    }
    if artifact.download_url.starts_with('/') {
        return Ok(format!("{origin}{}", artifact.download_url));
    }
    Ok(format!(
        "{origin}/api/v1/installer/download/{slug}/{}/{}",
        os.as_str(),
        format.as_str()
    ))
}

#[derive(Default)]
struct SwapTransaction {
    /// `(final_dst, backup_path)` entries created before replacing existing paths.
    backups: Vec<(PathBuf, PathBuf)>,
    /// Newly created file/dir destinations that did not exist prior to the transaction.
    created: Vec<PathBuf>,
    /// Stage directories cleaned up on commit or rollback.
    stage_dirs: Vec<PathBuf>,
}

impl SwapTransaction {
    fn swap_path(&mut self, src: &Path, dst: &Path, stamp: u128) -> Result<(), InstallerError> {
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        let had_existing = fs::symlink_metadata(dst).is_ok();
        let backup = if had_existing {
            let name = dst
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("payload");
            let bak = dst.parent().unwrap_or_else(|| Path::new(".")).join(format!(
                ".manifold-bak-{name}-{stamp}-{}",
                self.backups.len()
            ));
            fs::rename(dst, &bak)?;
            Some(bak)
        } else {
            None
        };

        // Stage is inside target_root (same filesystem), so fs::rename is atomic.
        match fs::rename(src, dst) {
            Ok(()) => {
                if let Some(bak) = backup {
                    self.backups.push((dst.to_path_buf(), bak));
                } else {
                    self.created.push(dst.to_path_buf());
                }
                Ok(())
            }
            Err(err) => {
                if let Some(bak) = backup {
                    let _ = fs::rename(&bak, dst);
                }
                Err(err.into())
            }
        }
    }

    fn remove_owned_path(&mut self, dst: &Path, stamp: u128) -> Result<(), InstallerError> {
        if fs::symlink_metadata(dst).is_err() {
            return Ok(());
        }
        let name = dst
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("obsolete");
        let bak = dst.parent().unwrap_or_else(|| Path::new(".")).join(format!(
            ".manifold-del-{name}-{stamp}-{}",
            self.backups.len()
        ));
        fs::rename(dst, &bak)?;
        self.backups.push((dst.to_path_buf(), bak));
        Ok(())
    }

    fn commit(self) {
        for (_, bak) in self.backups {
            remove_any_path(&bak);
        }
        for stage in self.stage_dirs {
            let _ = fs::remove_dir_all(&stage);
        }
    }

    fn rollback(self) -> Vec<String> {
        let mut errors = Vec::new();
        // Remove newly created files/dirs in reverse order.
        for path in self.created.into_iter().rev() {
            if fs::symlink_metadata(&path).is_ok()
                && let Err(e) = remove_any_path_result(&path)
            {
                errors.push(format!("remove {}: {e}", path.display()));
            }
        }
        // Restore backups in reverse order.
        for (dst, bak) in self.backups.into_iter().rev() {
            if fs::symlink_metadata(&dst).is_ok() {
                let _ = remove_any_path_result(&dst);
            }
            if let Err(e) = fs::rename(&bak, &dst) {
                errors.push(format!(
                    "restore {} from {}: {e}",
                    dst.display(),
                    bak.display()
                ));
            }
        }
        for stage in self.stage_dirs {
            let _ = fs::remove_dir_all(&stage);
        }
        errors
    }
}

fn remove_any_path(path: &Path) {
    let _ = remove_any_path_result(path);
}

fn remove_any_path_result(path: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

fn collect_other_owned_assets(
    state: &InstalledStateRecord,
    current_slug: &str,
    current_format: &str,
) -> BTreeSet<PathBuf> {
    let mut set = BTreeSet::new();
    for (slug, formats) in &state.plugins {
        for (fmt, meta) in formats {
            if slug == current_slug && fmt == current_format {
                continue;
            }
            for p in &meta.owned_asset_files {
                set.insert(p.clone());
            }
        }
    }
    set
}

fn extract_and_swap_tx(
    zip_path: &Path,
    target_root: &Path,
    format: PluginFormat,
    prev_owned_assets: &[PathBuf],
    other_owned_assets: &BTreeSet<PathBuf>,
    tx: &mut SwapTransaction,
) -> Result<(Vec<PathBuf>, Vec<PathBuf>), InstallerError> {
    fs::create_dir_all(target_root)?;
    let stamp = unique_stamp();
    let stage_dir = target_root.join(format!(".manifold-stage-{stamp}"));
    tx.stage_dirs.push(stage_dir.clone());

    extract_zip_file(zip_path, &stage_dir)?;
    let payload_root = unwrap_single_wrapper_dir(&stage_dir, format);
    let items = collect_installable_items(&payload_root, format)?;
    if items.is_empty() {
        return Err(InstallerError::Archive(format!(
            "archive contained no installable {} payloads",
            format.upper()
        )));
    }

    if format == PluginFormat::Clap {
        let has_clap_binary = items.iter().any(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".clap"))
        });
        if !has_clap_binary {
            return Err(InstallerError::Archive(
                "CLAP archive contained no .clap plug-in binary or bundle".into(),
            ));
        }
    }

    let mut installed = Vec::with_capacity(items.len());
    let mut new_owned_assets = Vec::new();
    let prev_owned_set: BTreeSet<PathBuf> = prev_owned_assets.iter().cloned().collect();

    for src in items {
        let Some(name) = src.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if format == PluginFormat::Clap && name == "assets" && src.is_dir() {
            let dst_assets = target_root.join("assets");
            let mut staged_files = Vec::new();
            collect_relative_files(&src, Path::new(""), &mut staged_files)?;

            // Check that incoming files do not clobber unowned user files unless they
            // are already tracked by Manifold or known shared diagnostics configs.
            for rel in &staged_files {
                let dst_file = dst_assets.join(rel);
                if fs::symlink_metadata(&dst_file).is_ok()
                    && !prev_owned_set.contains(rel)
                    && !other_owned_assets.contains(rel)
                    && !is_shared_manifold_asset(rel)
                {
                    return Err(InstallerError::Io(format!(
                        "refusing to overwrite unowned file in shared CLAP assets: {}",
                        dst_file.display()
                    )));
                }
            }

            // Merge incoming files transactionally, preserving every unowned file/preset.
            for rel in &staged_files {
                let src_file = src.join(rel);
                let dst_file = dst_assets.join(rel);
                tx.swap_path(&src_file, &dst_file, stamp)?;
            }

            // Remove obsolete files previously owned exclusively by this plug-in.
            let new_set: BTreeSet<&PathBuf> = staged_files.iter().collect();
            for old_rel in prev_owned_assets {
                if !new_set.contains(old_rel) && !other_owned_assets.contains(old_rel) {
                    let old_dst = dst_assets.join(old_rel);
                    tx.remove_owned_path(&old_dst, stamp)?;
                }
            }

            new_owned_assets = staged_files;
            installed.push(dst_assets);
        } else {
            let dst = target_root.join(name);
            tx.swap_path(&src, &dst, stamp)?;
            installed.push(dst);
        }
    }

    Ok((installed, new_owned_assets))
}

fn is_shared_manifold_asset(rel: &Path) -> bool {
    matches!(
        rel.file_name().and_then(|s| s.to_str()),
        Some("manifold-diagnostics.json" | "hub-provision-config.js")
    )
}

fn collect_relative_files(
    dir: &Path,
    rel_prefix: &Path,
    out: &mut Vec<PathBuf>,
) -> Result<(), InstallerError> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        let rel = if rel_prefix.as_os_str().is_empty() {
            PathBuf::from(entry.file_name())
        } else {
            rel_prefix.join(entry.file_name())
        };
        if meta.is_dir() && !meta.file_type().is_symlink() {
            collect_relative_files(&path, &rel, out)?;
        } else if meta.is_file() {
            out.push(rel);
        }
    }
    Ok(())
}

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

fn discover_diagnostics_configs(paths: &InstallPaths) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let clap_diag = paths
        .clap_dir
        .join("assets")
        .join("manifold-diagnostics.json");
    if clap_diag.is_file() {
        found.push(clap_diag);
    }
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
    #[cfg(target_os = "windows")]
    if path.exists() {
        let _ = fs::remove_file(path);
    }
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
        .map(|raw| {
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
        })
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
    #[cfg(target_os = "windows")]
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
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
