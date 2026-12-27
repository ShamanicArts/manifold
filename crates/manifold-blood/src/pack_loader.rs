//! Drop-in directory loader for oracle-promoted Blood DSP packs (`promotion-manifest.json`
//! + native `.so` / `.dylib` / `.dll` libraries).
//!
//! A downstream host (DAW, native plugin, headless runner) points [`BloodPromotionPack::open_dir`]
//! at a directory containing `promotion-manifest.json` and its compiled Blood shared libraries:
//! 1. Only entries matching BOTH `target == DeploymentTarget::current_host()` AND
//!    `backend == "blood"` are loaded (when `DeploymentTarget::current_host().blood_supported()`).
//! 2. Entries for other targets or marked `"rust"` are recorded in [`BloodPromotionPack::skipped`]
//!    and stay on their Rust factories automatically.
//! 3. Calling [`BloodPromotionPack::prime_current_thread`] on an audio worker thread primes
//!    every loaded pack before real-time processing begins.
//! 4. Calling [`BloodPromotionPack::apply_overrides`] replaces matching Rust factories in an
//!    existing [`NodeRegistry`] ONLY when the Blood factory's [`CustomNodeSpec`] matches the
//!    existing spec verbatim — failing closed on any port or parameter mismatch.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use manifold_node::custom_node::{CustomNodeFactory, NodeRegistry};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::abi::BloodLoadError;
use crate::adapter::BloodNodeFactory;
use crate::dynamic::BloodDynamicPack;
use crate::promotion::DeploymentTarget;

/// Why a manifest entry was not activated as Blood on the current host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    /// Entry declared `"backend": "rust"` (oracle kept Rust).
    KeptRust,
    /// Entry targeted a different OS/architecture (`entry_target`).
    DifferentTarget(String),
    /// Current host target does not enable production Blood promotion.
    TargetUnsupported(DeploymentTarget),
    /// Promoted entry's artifact file was missing (only emitted by [`BloodPromotionPack::open_dir_lenient`]).
    MissingArtifact(String),
}

/// Diagnostic record for a manifest entry that cleanly stayed on Rust.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedPromotionEntry {
    pub type_id: String,
    pub target: String,
    pub backend: String,
    pub reason: SkipReason,
}

/// Loaded, target-filtered collection of oracle-promoted Blood DSP factories from one directory.
pub struct BloodPromotionPack {
    target: DeploymentTarget,
    packs: Vec<Arc<BloodDynamicPack>>,
    factories: Vec<(String, Arc<BloodNodeFactory>)>,
    skipped: Vec<SkippedPromotionEntry>,
}

impl std::fmt::Debug for BloodPromotionPack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BloodPromotionPack")
            .field("target", &self.target)
            .field("loaded_libraries", &self.packs.len())
            .field(
                "promoted_type_ids",
                &self
                    .factories
                    .iter()
                    .map(|(id, _)| id.as_str())
                    .collect::<Vec<_>>(),
            )
            .field("skipped", &self.skipped.len())
            .finish()
    }
}

impl BloodPromotionPack {
    /// Open `dir/promotion-manifest.json` and strictly load every Blood artifact promoted for
    /// [`DeploymentTarget::current_host()`].
    ///
    /// Returns an error if `promotion-manifest.json` is missing/malformed, contains an unsafe
    /// artifact path (absolute or `..`), or if any promoted artifact for the current host fails
    /// to open or lacks the declared `typeId`.
    ///
    /// # Safety
    /// Native shared libraries listed in `promotion-manifest.json` are loaded into the process
    /// via `dlopen` / `LoadLibraryW` and must be trusted `manifold-node-v1` Blood builds.
    pub unsafe fn open_dir(dir: impl AsRef<Path>) -> Result<Self, BloodLoadError> {
        unsafe { Self::open_dir_impl(dir.as_ref(), false) }
    }

    /// Same as [`Self::open_dir`], except a missing artifact file for a promoted entry is
    /// recorded in [`Self::skipped`] (`SkipReason::MissingArtifact`) instead of failing the
    /// whole directory load — allowing partial packs to fall back cleanly to Rust per node.
    ///
    /// # Safety
    /// Native shared libraries listed in `promotion-manifest.json` are loaded into the process
    /// via `dlopen` / `LoadLibraryW` and must be trusted `manifold-node-v1` Blood builds.
    pub unsafe fn open_dir_lenient(dir: impl AsRef<Path>) -> Result<Self, BloodLoadError> {
        unsafe { Self::open_dir_impl(dir.as_ref(), true) }
    }

    unsafe fn open_dir_impl(dir: &Path, allow_missing: bool) -> Result<Self, BloodLoadError> {
        let manifest_path = dir.join("promotion-manifest.json");
        let raw = std::fs::read_to_string(&manifest_path).map_err(|err| {
            BloodLoadError::InvalidManifest(format!(
                "failed to read `{}`: {err}",
                manifest_path.display()
            ))
        })?;
        let parsed: Value = serde_json::from_str(&raw).map_err(|err| {
            BloodLoadError::InvalidManifest(format!(
                "invalid JSON in `{}`: {err}",
                manifest_path.display()
            ))
        })?;
        let schema_version = parsed
            .get("schemaVersion")
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                BloodLoadError::InvalidManifest(
                    "promotion-manifest.json missing integer `schemaVersion`".into(),
                )
            })?;
        if schema_version != 1 {
            return Err(BloodLoadError::InvalidManifest(format!(
                "unsupported promotion-manifest.json schemaVersion {schema_version} (expected 1)"
            )));
        }
        let entries = parsed
            .get("entries")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                BloodLoadError::InvalidManifest(
                    "promotion-manifest.json missing `entries` array".into(),
                )
            })?;

        let host = DeploymentTarget::current_host();
        let host_str = host.as_str();
        let mut packs: Vec<Arc<BloodDynamicPack>> = Vec::new();
        let mut pack_by_path: HashMap<PathBuf, (Arc<BloodDynamicPack>, String)> = HashMap::new();
        let mut factories: Vec<(String, Arc<BloodNodeFactory>)> = Vec::new();
        let mut seen_type_ids: HashMap<String, usize> = HashMap::new();
        let mut skipped: Vec<SkippedPromotionEntry> = Vec::new();

        for (idx, item) in entries.iter().enumerate() {
            let type_id = item
                .get("typeId")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    BloodLoadError::InvalidManifest(format!(
                        "promotion-manifest.json entry[{idx}] missing non-empty `typeId`"
                    ))
                })?;
            let target = item
                .get("target")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    BloodLoadError::InvalidManifest(format!(
                        "promotion-manifest.json entry[{idx}] (`{type_id}`) missing `target`"
                    ))
                })?;
            let backend = item.get("backend").and_then(Value::as_str).ok_or_else(|| {
                BloodLoadError::InvalidManifest(format!(
                    "promotion-manifest.json entry[{idx}] (`{type_id}`) missing `backend`"
                ))
            })?;

            if target != host_str {
                skipped.push(SkippedPromotionEntry {
                    type_id: type_id.to_string(),
                    target: target.to_string(),
                    backend: backend.to_string(),
                    reason: SkipReason::DifferentTarget(target.to_string()),
                });
                continue;
            }
            if backend != "blood" {
                skipped.push(SkippedPromotionEntry {
                    type_id: type_id.to_string(),
                    target: target.to_string(),
                    backend: backend.to_string(),
                    reason: SkipReason::KeptRust,
                });
                continue;
            }
            if !host.blood_supported() {
                skipped.push(SkippedPromotionEntry {
                    type_id: type_id.to_string(),
                    target: target.to_string(),
                    backend: backend.to_string(),
                    reason: SkipReason::TargetUnsupported(host),
                });
                continue;
            }

            let artifact_path = resolve_artifact_path(dir, type_id, item.get("artifact"))?;
            if !artifact_path.exists() {
                if allow_missing {
                    skipped.push(SkippedPromotionEntry {
                        type_id: type_id.to_string(),
                        target: target.to_string(),
                        backend: backend.to_string(),
                        reason: SkipReason::MissingArtifact(artifact_path.display().to_string()),
                    });
                    continue;
                }
                return Err(BloodLoadError::OpenFailed(format!(
                    "promoted Blood artifact for `{type_id}` not found at `{}`",
                    artifact_path.display()
                )));
            }

            let expected_sha = if let Some(expected_value) = item.get("sha256") {
                let expected = expected_value.as_str().ok_or_else(|| {
                    BloodLoadError::InvalidManifest(format!(
                        "promotion-manifest.json entry[{idx}] (`{type_id}`) has non-string `sha256`"
                    ))
                })?;
                if !is_sha256_hex(expected) {
                    return Err(BloodLoadError::InvalidManifest(format!(
                        "promotion-manifest.json entry[{idx}] (`{type_id}`) `sha256` must be a 64-character hex string"
                    )));
                }
                Some(expected.to_ascii_lowercase())
            } else {
                None
            };

            let canon = std::fs::canonicalize(&artifact_path).unwrap_or(artifact_path);
            let pack = if let Some((existing, recorded_sha)) = pack_by_path.get(&canon) {
                if let Some(expected_lower) = expected_sha
                    && recorded_sha != &expected_lower
                {
                    return Err(BloodLoadError::ChecksumMismatch {
                        artifact: canon.display().to_string(),
                        expected: expected_lower,
                        actual: recorded_sha.clone(),
                    });
                }
                Arc::clone(existing)
            } else {
                let actual = sha256_file_hex(&canon)?;
                if let Some(expected_lower) = expected_sha
                    && actual != expected_lower
                {
                    return Err(BloodLoadError::ChecksumMismatch {
                        artifact: canon.display().to_string(),
                        expected: expected_lower,
                        actual,
                    });
                }
                let opened = Arc::new(unsafe { BloodDynamicPack::open(&canon)? });
                pack_by_path.insert(canon, (Arc::clone(&opened), actual));
                packs.push(Arc::clone(&opened));
                opened
            };

            let factory = pack.factory(type_id).ok_or_else(|| {
                BloodLoadError::InvalidManifest(format!(
                    "promoted Blood artifact for `{type_id}` does not export that typeId"
                ))
            })?;
            pack.vtable().validate_spec(factory.spec())?;

            let factory = Arc::new(factory);
            if let Some(&existing_slot) = seen_type_ids.get(type_id) {
                factories[existing_slot] = (type_id.to_string(), factory);
            } else {
                seen_type_ids.insert(type_id.to_string(), factories.len());
                factories.push((type_id.to_string(), factory));
            }
        }

        Ok(Self {
            target: host,
            packs,
            factories,
            skipped,
        })
    }

    /// Host target that this pack was filtered for.
    pub fn target(&self) -> DeploymentTarget {
        self.target
    }

    /// Number of distinct native Blood shared libraries currently loaded.
    pub fn loaded_library_count(&self) -> usize {
        self.packs.len()
    }

    /// Number of promoted Blood node factories ready to register.
    pub fn promoted_count(&self) -> usize {
        self.factories.len()
    }

    /// Promoted node `type_id`s active on this host.
    pub fn promoted_type_ids(&self) -> Vec<&str> {
        self.factories.iter().map(|(id, _)| id.as_str()).collect()
    }

    /// Manifest entries that stayed on Rust (wrong target, `"rust"` backend, or missing artifact).
    pub fn skipped(&self) -> &[SkippedPromotionEntry] {
        &self.skipped
    }

    /// Look up one promoted Blood factory by `type_id`.
    pub fn factory(&self, type_id: &str) -> Option<Arc<BloodNodeFactory>> {
        self.factories
            .iter()
            .find(|(id, _)| id == type_id)
            .map(|(_, f)| Arc::clone(f))
    }

    /// Prime every loaded Blood library on the calling thread (e.g. audio worker startup)
    /// so TLS initialization never happens inside real-time `process()`.
    pub fn prime_current_thread(&self) -> Result<(), BloodLoadError> {
        for pack in &self.packs {
            if !pack.prime_current_thread() {
                return Err(BloodLoadError::OpenFailed(
                    "failed to prime Blood native library on current thread".into(),
                ));
            }
        }
        Ok(())
    }

    /// Register all promoted Blood factories into a fresh (or non-overlapping) `registry`.
    ///
    /// Call this BEFORE `manifold_pack_fx::register_pack(&mut registry)` /
    /// `manifold_pack_synth::register_pack(&mut registry)` so Rust packs fill in all
    /// non-promoted nodes via `register_or_match` while promoted nodes run on Blood.
    pub fn register_promoted(
        &self,
        registry: &mut NodeRegistry,
    ) -> Result<Vec<String>, BloodLoadError> {
        let mut registered = Vec::with_capacity(self.factories.len());
        for (type_id, factory) in &self.factories {
            let dyn_factory = Arc::clone(factory) as Arc<dyn CustomNodeFactory>;
            registry.register_arc(dyn_factory).map_err(|err| {
                BloodLoadError::InvalidManifest(format!(
                    "failed to register promoted Blood node `{type_id}`: {err:?}"
                ))
            })?;
            registered.push(type_id.clone());
        }
        Ok(registered)
    }

    /// Upgrade an already-populated `registry` in-place, replacing matching Rust factories
    /// with their promoted Blood implementations while leaving all non-promoted nodes untouched.
    ///
    /// Fails closed if a promoted Blood factory's `CustomNodeSpec` does not match an already
    /// registered Rust factory's spec (preventing silent port/parameter ABI drift).
    pub fn apply_overrides(
        &self,
        registry: &mut NodeRegistry,
    ) -> Result<Vec<String>, BloodLoadError> {
        let mut applied = Vec::with_capacity(self.factories.len());
        for (type_id, factory) in &self.factories {
            if let Some(existing) = registry.get(type_id)
                && existing.spec() != factory.spec()
            {
                return Err(BloodLoadError::InvalidManifest(format!(
                    "promoted Blood node `{type_id}` spec does not match existing registry spec"
                )));
            }
            let dyn_factory = Arc::clone(factory) as Arc<dyn CustomNodeFactory>;
            registry.replace_arc(dyn_factory).map_err(|err| {
                BloodLoadError::InvalidManifest(format!(
                    "failed to apply promoted Blood override for `{type_id}`: {err:?}"
                ))
            })?;
            applied.push(type_id.clone());
        }
        Ok(applied)
    }
}

/// Compute the lowercase SHA-256 hex digest of an artifact file.
pub fn sha256_file_hex(path: &Path) -> Result<String, BloodLoadError> {
    let bytes = std::fs::read(path).map_err(|err| {
        BloodLoadError::OpenFailed(format!(
            "failed to read Blood artifact `{}` for SHA-256 verification: {err}",
            path.display()
        ))
    })?;
    let digest = Sha256::digest(&bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn native_lib_ext() -> &'static str {
    if cfg!(target_os = "macos") {
        "dylib"
    } else if cfg!(target_os = "windows") {
        "dll"
    } else {
        "so"
    }
}

fn validate_relative_artifact(rel: &str) -> Result<PathBuf, BloodLoadError> {
    let p = Path::new(rel);
    if p.is_absolute() || rel.is_empty() {
        return Err(BloodLoadError::InvalidManifest(format!(
            "artifact path `{rel}` must be a non-empty path relative to the manifest directory"
        )));
    }
    for comp in p.components() {
        match comp {
            Component::Normal(_) | Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(BloodLoadError::InvalidManifest(format!(
                    "artifact path `{rel}` escapes manifest directory"
                )));
            }
        }
    }
    Ok(p.to_path_buf())
}

fn resolve_artifact_path(
    dir: &Path,
    type_id: &str,
    explicit: Option<&Value>,
) -> Result<PathBuf, BloodLoadError> {
    if let Some(val) = explicit {
        let rel = val.as_str().ok_or_else(|| {
            BloodLoadError::InvalidManifest(format!(
                "manifest entry for `{type_id}` has non-string `artifact`"
            ))
        })?;
        return Ok(dir.join(validate_relative_artifact(rel)?));
    }

    let ext = native_lib_ext();
    let slug = type_id
        .rsplit('/')
        .next()
        .unwrap_or(type_id)
        .replace('-', "_");
    let candidates = [
        dir.join(format!("lowered_{slug}")).join(format!(
            "{}lowered_{slug}.{ext}",
            if cfg!(target_os = "windows") {
                ""
            } else {
                "lib"
            }
        )),
        dir.join(format!(
            "{}{slug}.{ext}",
            if cfg!(target_os = "windows") {
                ""
            } else {
                "lib"
            }
        )),
        dir.join(format!("{slug}.{ext}")),
    ];
    for c in &candidates {
        if c.exists() {
            return Ok(c.clone());
        }
    }
    Ok(candidates[0].clone())
}
