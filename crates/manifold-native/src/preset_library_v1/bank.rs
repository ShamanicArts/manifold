//! Store-only Canonical ZIP Preset Bank archive (`.mfbank`, or any white-labeled
//! extension identified via content sniffing).

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::device_state_v1::{
    AssetResolver, MAX_MANIFEST_BYTES, StateSnapshot, decode_mfr1, decode_store_zip,
    encode_store_zip, is_sha256_hex, json_as_u32, sha256_hex, to_canonical_json_string,
    validate_entry_path,
};

use super::{
    PresetLibraryError, PresetLibraryErrorCode, PresetMeta, PresetOrigin, optional_str,
    optional_str_vec,
};

/// Indexed preset descriptor inside a `.mfbank` `manifest.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct BankPresetEntry {
    pub preset_id: String,
    pub path: String,
    pub device_id: String,
    pub meta: PresetMeta,
}

/// Parsed `manifest.json` of a `.mfbank` archive (`format: "manifold.bank"`).
#[derive(Clone, Debug, PartialEq)]
pub struct BankManifest {
    pub format: String,
    pub schema_version: u32,
    pub bank_id: String,
    pub bank_version: String,
    pub name: String,
    pub vendor: String,
    pub description: Option<String>,
    pub target_device_ids: Vec<String>,
    pub origin: PresetOrigin,
    pub presets: Vec<BankPresetEntry>,
    pub extensions: Value,
}

/// Validated `.mfbank` archive with O(1) manifest index and bank-wide
/// SHA-256 deduplicated `MFR1` assets.
#[derive(Clone, Debug)]
pub struct PresetBank {
    pub manifest: BankManifest,
    entries: BTreeMap<String, Vec<u8>>,
}

fn parse_state_bytes(
    bytes: &[u8],
    expected_device_id: Option<&str>,
) -> Result<StateSnapshot, PresetLibraryError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|err| PresetLibraryError::invalid(format!("preset JSON is not UTF-8: {err}")))?;
    let state = StateSnapshot::from_json_str(text)?;
    if let Some(expected) = expected_device_id {
        state.validate_for_device(expected, true)?;
    }
    Ok(state)
}

fn validate_preset_subpath(path: &str) -> Result<(), PresetLibraryError> {
    validate_entry_path(path)?;
    if !path.starts_with("presets/") || path == "presets/" {
        return Err(PresetLibraryError::new(
            PresetLibraryErrorCode::InvalidEntryPath,
            format!("bank preset path {path:?} must be inside `presets/`"),
        ));
    }
    Ok(())
}

fn parse_bank_manifest(bytes: &[u8]) -> Result<BankManifest, PresetLibraryError> {
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(PresetLibraryError::new(
            PresetLibraryErrorCode::LimitExceeded,
            format!(
                "bank manifest.json is {} bytes, limit is {MAX_MANIFEST_BYTES}",
                bytes.len()
            ),
        ));
    }
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|err| PresetLibraryError::invalid(format!("invalid bank manifest.json: {err}")))?;
    let obj = value
        .as_object()
        .ok_or_else(|| PresetLibraryError::invalid("bank manifest.json must be a JSON object"))?;
    let format = obj
        .get("format")
        .and_then(Value::as_str)
        .ok_or_else(|| PresetLibraryError::invalid("bank manifest missing string `format`"))?;
    if format != "manifold.bank" {
        return Err(PresetLibraryError::invalid(format!(
            "bank manifest format must be `manifold.bank`, got {format:?}"
        )));
    }
    let schema_version = obj
        .get("schemaVersion")
        .and_then(json_as_u32)
        .ok_or_else(|| PresetLibraryError::invalid("bank manifest missing `schemaVersion`"))?;
    if schema_version != 1 {
        return Err(PresetLibraryError::invalid(format!(
            "unsupported bank manifest schemaVersion {schema_version}"
        )));
    }
    let bank_id = obj
        .get("bankId")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| PresetLibraryError::invalid("bank manifest missing non-empty `bankId`"))?
        .to_owned();
    let bank_version = optional_str(obj, "bankVersion", "bank manifest")?.unwrap_or_default();
    let name = optional_str(obj, "name", "bank manifest")?.unwrap_or_default();
    let vendor = optional_str(obj, "vendor", "bank manifest")?.unwrap_or_default();
    let description = optional_str(obj, "description", "bank manifest")?;
    let target_device_ids = optional_str_vec(obj, "targetDeviceIds", "bank manifest")?;
    if target_device_ids.is_empty() {
        return Err(PresetLibraryError::invalid(
            "bank manifest `targetDeviceIds` must list at least one deviceId",
        ));
    }
    let origin = match optional_str(obj, "origin", "bank manifest")? {
        None => PresetOrigin::Factory,
        Some(s) => PresetOrigin::parse(&s).ok_or_else(|| {
            PresetLibraryError::invalid(format!("bank manifest invalid origin {s:?}"))
        })?,
    };

    let raw_presets = obj
        .get("presets")
        .and_then(Value::as_array)
        .ok_or_else(|| PresetLibraryError::invalid("bank manifest missing array `presets`"))?;
    let mut seen_ids = HashSet::with_capacity(raw_presets.len());
    let mut presets = Vec::with_capacity(raw_presets.len());
    for (idx, item) in raw_presets.iter().enumerate() {
        let ctx = format!("bank manifest presets[{idx}]");
        let entry_obj = item
            .as_object()
            .ok_or_else(|| PresetLibraryError::invalid(format!("{ctx} must be an object")))?;
        let preset_id = entry_obj
            .get("presetId")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                PresetLibraryError::invalid(format!("{ctx} missing non-empty `presetId`"))
            })?
            .to_owned();
        if !seen_ids.insert(preset_id.clone()) {
            return Err(PresetLibraryError::new(
                PresetLibraryErrorCode::DuplicatePresetId,
                format!("duplicate presetId {preset_id:?} in bank {bank_id:?}"),
            ));
        }
        let path = entry_obj
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| PresetLibraryError::invalid(format!("{ctx} missing string `path`")))?
            .to_owned();
        validate_preset_subpath(&path)?;
        let device_id = entry_obj
            .get("deviceId")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                PresetLibraryError::invalid(format!("{ctx} missing non-empty `deviceId`"))
            })?
            .to_owned();
        if !target_device_ids.contains(&device_id) {
            return Err(PresetLibraryError::new(
                PresetLibraryErrorCode::DeviceIdMismatch,
                format!(
                    "preset {preset_id:?} deviceId {device_id:?} is not in bank targetDeviceIds"
                ),
            ));
        }
        let meta_val = entry_obj
            .get("meta")
            .ok_or_else(|| PresetLibraryError::invalid(format!("{ctx} missing `meta`")))?;
        let mut meta = PresetMeta::from_json_value(meta_val, &format!("{ctx}.meta"))?;
        if meta.preset_id.is_none() {
            meta.preset_id = Some(preset_id.clone());
        }
        if meta.soundpack_id.is_none() {
            meta.soundpack_id = Some(bank_id.clone());
        }
        if meta.origin.is_none() {
            meta.origin = Some(origin);
        }
        presets.push(BankPresetEntry {
            preset_id,
            path,
            device_id,
            meta,
        });
    }

    let extensions = match obj.get("extensions") {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(v) if v.is_object() => v.clone(),
        Some(_) => {
            return Err(PresetLibraryError::invalid(
                "bank manifest `extensions` must be an object",
            ));
        }
    };

    Ok(BankManifest {
        format: format.to_owned(),
        schema_version,
        bank_id,
        bank_version,
        name,
        vendor,
        description,
        target_device_ids,
        origin,
        presets,
        extensions,
    })
}

impl PresetBank {
    /// O(1) browser/CLAP discovery scan: validates Store-only ZIP structure and
    /// parses only `manifest.json` without decoding preset JSONs or `MFR1` assets.
    pub fn read_manifest_only(bytes: &[u8]) -> Result<BankManifest, PresetLibraryError> {
        let entries = decode_store_zip(bytes)?;
        let manifest_bytes = entries
            .get("manifest.json")
            .ok_or_else(|| PresetLibraryError::invalid("preset bank missing `manifest.json`"))?;
        let manifest = parse_bank_manifest(manifest_bytes)?;
        for entry in &manifest.presets {
            if !entries.contains_key(&entry.path) {
                return Err(PresetLibraryError::new(
                    PresetLibraryErrorCode::MissingPresetEntry,
                    format!(
                        "bank {:?} manifest references missing preset entry {:?}",
                        manifest.bank_id, entry.path
                    ),
                ));
            }
        }
        Ok(manifest)
    }

    /// Full strict validation of a `.mfbank` archive (manifest, every referenced
    /// preset entry, and every deduplicated `assets/sha256-*.mfr1` payload).
    pub fn from_zip_bytes(bytes: &[u8]) -> Result<Self, PresetLibraryError> {
        let entries = decode_store_zip(bytes)?;
        let manifest_bytes = entries
            .get("manifest.json")
            .ok_or_else(|| PresetLibraryError::invalid("preset bank missing `manifest.json`"))?;
        let manifest = parse_bank_manifest(manifest_bytes)?;

        for entry in &manifest.presets {
            let preset_bytes = entries.get(&entry.path).ok_or_else(|| {
                PresetLibraryError::new(
                    PresetLibraryErrorCode::MissingPresetEntry,
                    format!(
                        "bank {:?} manifest references missing preset entry {:?}",
                        manifest.bank_id, entry.path
                    ),
                )
            })?;
            let state = parse_state_bytes(preset_bytes, Some(&entry.device_id))?;
            if !manifest.target_device_ids.contains(&state.device_id) {
                return Err(PresetLibraryError::new(
                    PresetLibraryErrorCode::DeviceIdMismatch,
                    format!(
                        "preset {:?} deviceId {:?} not allowed by bank targetDeviceIds",
                        entry.preset_id, state.device_id
                    ),
                ));
            }
        }

        for (name, asset_bytes) in &entries {
            let Some(rest) = name.strip_prefix("assets/") else {
                continue;
            };
            let digest = rest
                .strip_prefix("sha256-")
                .and_then(|value| value.strip_suffix(".mfr1"))
                .filter(|value| is_sha256_hex(value))
                .ok_or_else(|| {
                    PresetLibraryError::new(
                        PresetLibraryErrorCode::InvalidEntryPath,
                        format!(
                            "bank asset entry {name:?} must match assets/sha256-<64-lower-hex>.mfr1"
                        ),
                    )
                })?;
            let actual = sha256_hex(asset_bytes);
            if actual != digest {
                return Err(PresetLibraryError::new(
                    PresetLibraryErrorCode::DigestMismatch,
                    format!("bank asset {name:?} digest {actual} does not match filename"),
                ));
            }
            decode_mfr1(asset_bytes)?;
        }

        Ok(Self { manifest, entries })
    }

    /// Build a new canonical `.mfbank` in memory from a manifest, preset snapshots,
    /// and deduplicated `MFR1` asset bytes.
    pub fn build(
        manifest: BankManifest,
        preset_snapshots: &BTreeMap<String, StateSnapshot>,
        assets_by_digest: &BTreeMap<String, Vec<u8>>,
    ) -> Result<Self, PresetLibraryError> {
        let mut entries = BTreeMap::new();
        let mut presets_json = Vec::with_capacity(manifest.presets.len());
        let mut seen_ids = HashSet::new();
        for entry in &manifest.presets {
            if !seen_ids.insert(entry.preset_id.clone()) {
                return Err(PresetLibraryError::new(
                    PresetLibraryErrorCode::DuplicatePresetId,
                    format!("duplicate presetId {:?}", entry.preset_id),
                ));
            }
            validate_preset_subpath(&entry.path)?;
            if !manifest.target_device_ids.contains(&entry.device_id) {
                return Err(PresetLibraryError::new(
                    PresetLibraryErrorCode::DeviceIdMismatch,
                    format!("preset {:?} deviceId mismatch", entry.preset_id),
                ));
            }
            let snap = preset_snapshots.get(&entry.path).ok_or_else(|| {
                PresetLibraryError::new(
                    PresetLibraryErrorCode::MissingPresetEntry,
                    format!("missing snapshot payload for {:?}", entry.path),
                )
            })?;
            if snap.device_id != entry.device_id {
                return Err(PresetLibraryError::new(
                    PresetLibraryErrorCode::DeviceIdMismatch,
                    format!(
                        "snapshot deviceId {:?} does not match entry {:?}",
                        snap.device_id, entry.device_id
                    ),
                ));
            }
            entries.insert(entry.path.clone(), snap.to_json_string()?.into_bytes());
            presets_json.push(json!({
                "presetId": entry.preset_id,
                "path": entry.path,
                "deviceId": entry.device_id,
                "meta": entry.meta.to_json_value(),
            }));
        }

        for (digest, bytes) in assets_by_digest {
            if !is_sha256_hex(digest) {
                return Err(PresetLibraryError::new(
                    PresetLibraryErrorCode::InvalidEntryPath,
                    format!("invalid asset digest {digest:?}"),
                ));
            }
            decode_mfr1(bytes)?;
            let actual = sha256_hex(bytes);
            if actual != *digest {
                return Err(PresetLibraryError::new(
                    PresetLibraryErrorCode::DigestMismatch,
                    format!("asset digest mismatch: expected {digest}, got {actual}"),
                ));
            }
            entries.insert(format!("assets/sha256-{digest}.mfr1"), bytes.clone());
        }

        let mut manifest_obj = Map::new();
        manifest_obj.insert("format".to_owned(), json!("manifold.bank"));
        manifest_obj.insert("schemaVersion".to_owned(), json!(1));
        manifest_obj.insert("bankId".to_owned(), json!(manifest.bank_id));
        manifest_obj.insert("bankVersion".to_owned(), json!(manifest.bank_version));
        manifest_obj.insert("name".to_owned(), json!(manifest.name));
        manifest_obj.insert("vendor".to_owned(), json!(manifest.vendor));
        if let Some(desc) = &manifest.description {
            manifest_obj.insert("description".to_owned(), json!(desc));
        }
        manifest_obj.insert(
            "targetDeviceIds".to_owned(),
            json!(manifest.target_device_ids),
        );
        manifest_obj.insert("origin".to_owned(), json!(manifest.origin.as_str()));
        manifest_obj.insert("presets".to_owned(), Value::Array(presets_json));
        manifest_obj.insert("extensions".to_owned(), manifest.extensions.clone());
        let manifest_text = to_canonical_json_string(&Value::Object(manifest_obj))?;
        entries.insert("manifest.json".to_owned(), manifest_text.into_bytes());

        Ok(Self { manifest, entries })
    }

    /// Load and validate one preset snapshot by `presetId`.
    pub fn load_preset(&self, preset_id: &str) -> Result<StateSnapshot, PresetLibraryError> {
        let entry = self
            .manifest
            .presets
            .iter()
            .find(|item| item.preset_id == preset_id)
            .ok_or_else(|| {
                PresetLibraryError::new(
                    PresetLibraryErrorCode::MissingPresetEntry,
                    format!(
                        "presetId {preset_id:?} not found in bank {:?}",
                        self.manifest.bank_id
                    ),
                )
            })?;
        let bytes = self.entries.get(&entry.path).ok_or_else(|| {
            PresetLibraryError::new(
                PresetLibraryErrorCode::MissingPresetEntry,
                format!("preset entry {:?} missing from bank archive", entry.path),
            )
        })?;
        parse_state_bytes(bytes, Some(&entry.device_id))
    }

    /// Embedded bank `MFR1` asset bytes by lowercase SHA-256 digest.
    pub fn embedded_asset(&self, digest: &str) -> Option<&[u8]> {
        let path = format!("assets/sha256-{digest}.mfr1");
        self.entries.get(&path).map(Vec::as_slice)
    }

    /// All sorted entries of this bank archive.
    pub fn entries(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.entries
    }

    /// Serialize back to a canonical Store-only ZIP archive.
    pub fn to_zip_bytes(&self) -> Result<Vec<u8>, PresetLibraryError> {
        Ok(encode_store_zip(&self.entries)?)
    }
}

impl AssetResolver for PresetBank {
    fn resolve(&self, digest: &str) -> Option<Arc<[u8]>> {
        self.embedded_asset(digest).map(Arc::from)
    }
}
