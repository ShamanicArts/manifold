//! Three-tier Preset Library resolver (Option C — signed off by Lucas):
//! Tier 1 (embedded `.mfdevice` factory) → Tier 2 (installed `.mfbank` packs) →
//! Tier 3 (writable User presets + `annotations.json` overlay).

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value, json};

use crate::device_state_v1::{
    AssetResolver, DeviceContainer, OpenPolicy, ResolutionReport, StateSnapshot,
    validate_entry_path,
};

use super::{
    FileBranding, PresetBank, PresetLibraryError, PresetLibraryErrorCode, PresetMeta, PresetOrigin,
    PresetProvenance, UserAnnotation, UserAnnotations,
};

fn parse_state_bytes(
    bytes: &[u8],
    expected_device_id: &str,
) -> Result<StateSnapshot, PresetLibraryError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|err| PresetLibraryError::invalid(format!("preset JSON is not UTF-8: {err}")))?;
    let state = StateSnapshot::from_json_str(text)?;
    state.validate_for_device(expected_device_id, true)?;
    Ok(state)
}

/// Ordered discovery tier of a preset entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PresetTier {
    EmbeddedFactory = 1,
    ExternalBank = 2,
    UserLibrary = 3,
}

/// Merged, queryable preset entry across Tiers 1–3 with non-destructive
/// `UserAnnotation` overlay applied.
#[derive(Clone, Debug, PartialEq)]
pub struct LibraryEntry {
    pub tier: PresetTier,
    pub read_only: bool,
    pub device_id: String,
    pub preset_id: String,
    pub bank_id: Option<String>,
    pub source_label: String,
    pub meta: PresetMeta,
    pub annotation: Option<UserAnnotation>,
}

#[derive(Clone, Debug)]
struct EmbeddedPresetRecord {
    preset_id: String,
    path: String,
    device_id: String,
    meta: PresetMeta,
    state: StateSnapshot,
}

#[derive(Clone, Debug)]
struct EmbeddedDeviceSlot {
    device: DeviceContainer,
    presets: Vec<EmbeddedPresetRecord>,
}

#[derive(Clone, Debug)]
struct UserPresetRecord {
    key: String,
    preset_id: String,
    meta: PresetMeta,
    state: StateSnapshot,
}

/// Optional three-tier in-memory / host-mounted preset library.
///
/// Every tier is independently optional: hosts that do not want directory
/// scanning or bank mounts can feed individual snapshots directly or skip
/// `PresetLibrary` entirely.
#[derive(Clone, Debug, Default)]
pub struct PresetLibrary {
    branding: FileBranding,
    embedded_devices: BTreeMap<String, EmbeddedDeviceSlot>,
    banks: Vec<PresetBank>,
    user_presets: BTreeMap<String, UserPresetRecord>,
    annotations: UserAnnotations,
}

impl PresetLibrary {
    pub fn new(branding: FileBranding) -> Self {
        Self {
            branding,
            ..Self::default()
        }
    }

    pub fn branding(&self) -> &FileBranding {
        &self.branding
    }

    pub fn set_annotations(&mut self, annotations: UserAnnotations) {
        self.annotations = annotations;
    }

    pub fn annotations(&self) -> &UserAnnotations {
        &self.annotations
    }

    pub fn annotations_mut(&mut self) -> &mut UserAnnotations {
        &mut self.annotations
    }

    /// Mount Tier 1 embedded factory presets from a `.mfdevice` container
    /// (`presets/index.json` + `presets/*.mfstate.json`). Read-only.
    pub fn mount_embedded_device(
        &mut self,
        device: DeviceContainer,
    ) -> Result<usize, PresetLibraryError> {
        let device_id = device.manifest.device_id.clone();
        let mut records = Vec::new();
        let mut seen_ids = HashSet::new();

        if let Some(index_bytes) = device.entries().get("presets/index.json") {
            let value: Value = serde_json::from_slice(index_bytes).map_err(|err| {
                PresetLibraryError::invalid(format!("invalid embedded presets/index.json: {err}"))
            })?;
            let list = value
                .as_object()
                .and_then(|obj| obj.get("presets"))
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    PresetLibraryError::invalid("embedded presets/index.json missing `presets`")
                })?;
            for (idx, item) in list.iter().enumerate() {
                let ctx = format!("presets/index.json presets[{idx}]");
                let obj = item.as_object().ok_or_else(|| {
                    PresetLibraryError::invalid(format!("{ctx} must be a JSON object"))
                })?;
                let preset_id = obj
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
                        format!("duplicate embedded presetId {preset_id:?} in {device_id:?}"),
                    ));
                }
                let path = obj
                    .get("path")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        PresetLibraryError::invalid(format!("{ctx} missing string `path`"))
                    })?
                    .to_owned();
                validate_entry_path(&path)?;
                if !path.starts_with("presets/") {
                    return Err(PresetLibraryError::new(
                        PresetLibraryErrorCode::InvalidEntryPath,
                        format!("embedded preset path {path:?} must be inside `presets/`"),
                    ));
                }
                let raw = device.entries().get(&path).ok_or_else(|| {
                    PresetLibraryError::new(
                        PresetLibraryErrorCode::MissingPresetEntry,
                        format!("embedded preset {path:?} missing from device {device_id:?}"),
                    )
                })?;
                let state = parse_state_bytes(raw, &device_id)?;
                let mut meta = match obj.get("meta") {
                    Some(v) => PresetMeta::from_json_value(v, &format!("{ctx}.meta"))?,
                    None => extract_meta_from_state(&state, &preset_id, PresetOrigin::Factory)?,
                };
                if meta.preset_id.is_none() {
                    meta.preset_id = Some(preset_id.clone());
                }
                if meta.origin.is_none() {
                    meta.origin = Some(PresetOrigin::Factory);
                }
                records.push(EmbeddedPresetRecord {
                    preset_id,
                    path,
                    device_id: device_id.clone(),
                    meta,
                    state,
                });
            }
        } else {
            for (path, raw) in device.entries() {
                if !path.starts_with("presets/") || !path.ends_with(".json") {
                    continue;
                }
                let state = parse_state_bytes(raw, &device_id)?;
                let fallback_id = format!("{device_id}::{path}");
                let meta = extract_meta_from_state(&state, &fallback_id, PresetOrigin::Factory)?;
                let preset_id = meta.preset_id.clone().unwrap_or(fallback_id);
                if !seen_ids.insert(preset_id.clone()) {
                    return Err(PresetLibraryError::new(
                        PresetLibraryErrorCode::DuplicatePresetId,
                        format!("duplicate embedded presetId {preset_id:?} in {device_id:?}"),
                    ));
                }
                records.push(EmbeddedPresetRecord {
                    preset_id,
                    path: path.clone(),
                    device_id: device_id.clone(),
                    meta,
                    state,
                });
            }
        }

        let count = records.len();
        self.embedded_devices.insert(
            device_id,
            EmbeddedDeviceSlot {
                device,
                presets: records,
            },
        );
        Ok(count)
    }

    /// Mount a read-only Tier 2 external `.mfbank` expansion pack.
    pub fn mount_bank(&mut self, bank: PresetBank) {
        self.banks.push(bank);
    }

    /// Save or mount a writable Tier 3 loose User preset.
    pub fn save_user_preset(
        &mut self,
        storage_key: impl Into<String>,
        state: StateSnapshot,
    ) -> Result<String, PresetLibraryError> {
        let storage_key = storage_key.into();
        let meta = extract_meta_from_state(&state, &storage_key, PresetOrigin::User)?;
        let preset_id = meta
            .preset_id
            .clone()
            .unwrap_or_else(|| storage_key.clone());
        self.user_presets.insert(
            storage_key.clone(),
            UserPresetRecord {
                key: storage_key,
                preset_id: preset_id.clone(),
                meta,
                state,
            },
        );
        Ok(preset_id)
    }

    /// Guard against mutating read-only Tier 1 (embedded factory) or Tier 2
    /// (external bank) presets in place. Callers must use [`fork_to_user`].
    pub fn try_overwrite_entry(
        &mut self,
        entry: &LibraryEntry,
        updated_state: StateSnapshot,
    ) -> Result<(), PresetLibraryError> {
        if entry.read_only || entry.tier != PresetTier::UserLibrary {
            return Err(PresetLibraryError::new(
                PresetLibraryErrorCode::ReadOnlyPreset,
                format!(
                    "preset {:?} in tier {:?} is read-only; fork to User Library instead",
                    entry.preset_id, entry.tier
                ),
            ));
        }
        self.save_user_preset(entry.source_label.clone(), updated_state)?;
        Ok(())
    }

    /// Query all presets for `device_id` in deterministic 3-tier order:
    /// Tier 1 (embedded factory) → Tier 2 (external banks) → Tier 3 (user),
    /// with `UserAnnotations` overlaid non-destructively.
    pub fn list_for_device(&self, device_id: &str) -> Vec<LibraryEntry> {
        let mut out = Vec::new();

        if let Some(slot) = self.embedded_devices.get(device_id) {
            for rec in &slot.presets {
                let ann_key = UserAnnotations::key(device_id, &rec.preset_id);
                out.push(LibraryEntry {
                    tier: PresetTier::EmbeddedFactory,
                    read_only: true,
                    device_id: rec.device_id.clone(),
                    preset_id: rec.preset_id.clone(),
                    bank_id: None,
                    source_label: rec.path.clone(),
                    meta: rec.meta.clone(),
                    annotation: self.annotations.entries.get(&ann_key).cloned(),
                });
            }
        }

        for bank in &self.banks {
            for entry in &bank.manifest.presets {
                if entry.device_id != device_id {
                    continue;
                }
                let ann_key = UserAnnotations::key(device_id, &entry.preset_id);
                out.push(LibraryEntry {
                    tier: PresetTier::ExternalBank,
                    read_only: true,
                    device_id: entry.device_id.clone(),
                    preset_id: entry.preset_id.clone(),
                    bank_id: Some(bank.manifest.bank_id.clone()),
                    source_label: entry.path.clone(),
                    meta: entry.meta.clone(),
                    annotation: self.annotations.entries.get(&ann_key).cloned(),
                });
            }
        }

        for rec in self.user_presets.values() {
            if rec.state.device_id != device_id {
                continue;
            }
            let ann_key = UserAnnotations::key(device_id, &rec.preset_id);
            out.push(LibraryEntry {
                tier: PresetTier::UserLibrary,
                read_only: false,
                device_id: rec.state.device_id.clone(),
                preset_id: rec.preset_id.clone(),
                bank_id: None,
                source_label: rec.key.clone(),
                meta: rec.meta.clone(),
                annotation: self.annotations.entries.get(&ann_key).cloned(),
            });
        }

        out
    }

    /// Load a `StateSnapshot` and resolve all of its `MFR1` assets across:
    /// optional Tier 1 session resolver → Tier 2 bank/device embedded assets →
    /// optional Tier 3 host library resolvers.
    pub fn load_with_assets(
        &self,
        entry: &LibraryEntry,
        policy: OpenPolicy,
        session_resolver: Option<&dyn AssetResolver>,
        host_resolvers: &[&dyn AssetResolver],
    ) -> Result<(StateSnapshot, ResolutionReport), PresetLibraryError> {
        let mut resolvers: Vec<&dyn AssetResolver> = Vec::new();
        if let Some(session) = session_resolver {
            resolvers.push(session);
        }

        let state = match entry.tier {
            PresetTier::EmbeddedFactory => {
                let slot = self.embedded_devices.get(&entry.device_id).ok_or_else(|| {
                    PresetLibraryError::new(
                        PresetLibraryErrorCode::MissingPresetEntry,
                        format!("embedded device {:?} not mounted", entry.device_id),
                    )
                })?;
                resolvers.push(&slot.device);
                slot.presets
                    .iter()
                    .find(|p| p.preset_id == entry.preset_id)
                    .map(|p| p.state.clone())
                    .ok_or_else(|| {
                        PresetLibraryError::new(
                            PresetLibraryErrorCode::MissingPresetEntry,
                            format!("embedded preset {:?} not found", entry.preset_id),
                        )
                    })?
            }
            PresetTier::ExternalBank => {
                let bank_id = entry.bank_id.as_deref().unwrap_or("");
                let bank = self
                    .banks
                    .iter()
                    .find(|b| b.manifest.bank_id == bank_id)
                    .ok_or_else(|| {
                        PresetLibraryError::new(
                            PresetLibraryErrorCode::MissingPresetEntry,
                            format!("bank {bank_id:?} not mounted"),
                        )
                    })?;
                resolvers.push(bank);
                if let Some(slot) = self.embedded_devices.get(&entry.device_id) {
                    resolvers.push(&slot.device);
                }
                bank.load_preset(&entry.preset_id)?
            }
            PresetTier::UserLibrary => {
                if let Some(slot) = self.embedded_devices.get(&entry.device_id) {
                    resolvers.push(&slot.device);
                }
                for bank in &self.banks {
                    if bank.manifest.target_device_ids.contains(&entry.device_id) {
                        resolvers.push(bank);
                    }
                }
                self.user_presets
                    .get(&entry.source_label)
                    .map(|r| r.state.clone())
                    .ok_or_else(|| {
                        PresetLibraryError::new(
                            PresetLibraryErrorCode::MissingPresetEntry,
                            format!("user preset {:?} not found", entry.source_label),
                        )
                    })?
            }
        };

        resolvers.extend_from_slice(host_resolvers);
        let report = state.resolve_assets(policy, &resolvers)?;
        Ok((state, report))
    }
}

/// Fork a read-only Factory or Expansion `StateSnapshot` into a fresh Tier 3
/// User `StateSnapshot` with `derivedFrom` provenance, leaving the source untouched.
pub fn fork_to_user(
    source: &StateSnapshot,
    source_preset_id: &str,
    source_bank_id: Option<&str>,
    new_preset_id: &str,
    new_name: &str,
    timestamp_iso: Option<&str>,
) -> StateSnapshot {
    let mut forked = source.clone();
    forked.name = Some(new_name.to_owned());

    let existing_meta = source
        .extensions
        .as_object()
        .and_then(|ext| ext.get("manifold.preset"))
        .and_then(|v| PresetMeta::from_json_value(v, "manifold.preset").ok())
        .unwrap_or_default();

    let forked_meta = PresetMeta {
        preset_id: Some(new_preset_id.to_owned()),
        name: new_name.to_owned(),
        creators: existing_meta.creators,
        description: existing_meta.description,
        category: existing_meta.category,
        sub_category: existing_meta.sub_category,
        tags: existing_meta.tags,
        soundpack_id: None,
        origin: Some(PresetOrigin::User),
        flags: vec!["user".to_owned()],
        created_at: timestamp_iso
            .map(str::to_owned)
            .or(existing_meta.created_at),
        modified_at: timestamp_iso.map(str::to_owned),
        derived_from: Some(PresetProvenance {
            preset_id: source_preset_id.to_owned(),
            bank_id: source_bank_id.map(str::to_owned),
        }),
        extensions: existing_meta.extensions,
    };

    let mut ext_map = match forked.extensions {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    ext_map.insert("manifold.preset".to_owned(), forked_meta.to_json_value());
    forked.extensions = Value::Object(ext_map);
    forked
}

fn extract_meta_from_state(
    state: &StateSnapshot,
    fallback_preset_id: &str,
    default_origin: PresetOrigin,
) -> Result<PresetMeta, PresetLibraryError> {
    if let Some(raw) = state
        .extensions
        .as_object()
        .and_then(|ext| ext.get("manifold.preset"))
    {
        let mut meta = PresetMeta::from_json_value(raw, "state.extensions['manifold.preset']")?;
        if meta.preset_id.is_none() {
            meta.preset_id = Some(fallback_preset_id.to_owned());
        }
        if meta.name.is_empty() {
            meta.name = state.name.clone().unwrap_or_default();
        }
        if meta.origin.is_none() {
            meta.origin = Some(default_origin);
        }
        return Ok(meta);
    }

    Ok(PresetMeta {
        preset_id: Some(fallback_preset_id.to_owned()),
        name: state.name.clone().unwrap_or_default(),
        origin: Some(default_origin),
        flags: vec![default_origin.as_str().to_owned()],
        extensions: json!({}),
        ..PresetMeta::default()
    })
}
