//! Layer 2 (`preset-library-v1`) opt-in preset library, bank archive (`.mfbank`),
//! white-labeling (`FileBranding` + content-sniffed readers), 1:1 CLAP
//! `preset-discovery` metadata, and 3-tier Option C resolution.
//!
//! Built strictly on top of Layer 1 (`crate::device_state_v1`). Layer 0
//! (`manifold-core`) and Layer 1 have zero dependency on this module.

pub mod bank;
pub mod library;

pub use bank::{BankManifest, BankPresetEntry, PresetBank};
pub use library::{LibraryEntry, PresetLibrary, PresetTier, fork_to_user};

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::device_state_v1::{
    DeviceStateError, DeviceStateErrorCode, decode_store_zip, json_as_u32, to_canonical_json_string,
};

/// Standard recommended (non-locking) instrument preset categories.
pub const INSTRUMENT_CATEGORIES: &[&str] = &[
    "Bass",
    "Lead",
    "Pad",
    "Pluck",
    "Keys",
    "Brass",
    "Strings",
    "Woodwind",
    "Organ",
    "Bell / Mallet",
    "Percussion",
    "Drums",
    "Seq / Arp",
    "Vocal / Choir",
    "Atmosphere",
    "SFX",
    "Init",
];

/// Standard recommended (non-locking) effect preset categories.
pub const EFFECT_CATEGORIES: &[&str] = &[
    "Reverb",
    "Delay",
    "Modulation",
    "Filter",
    "EQ",
    "Dynamics",
    "Distortion",
    "Spectral",
    "Pitch / Time",
    "Spatial",
    "Looper",
    "Utility",
    "Init",
];

/// Standard recommended (non-locking) character tags.
pub const CHARACTER_TAGS: &[&str] = &[
    "analog",
    "digital",
    "warm",
    "bright",
    "dark",
    "aggressive",
    "soft",
    "evolving",
    "percussive",
    "wide",
    "mono",
    "tempo-sync",
    "mpe",
    "poly",
    "legato",
];

/// Structured error codes for Layer 2 (`preset-library-v1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PresetLibraryErrorCode {
    UnsupportedCompression,
    InvalidEntryPath,
    DuplicateEntry,
    DigestMismatch,
    NonFiniteData,
    MissingAsset,
    DeviceIdMismatch,
    KindMismatch,
    InvalidFormat,
    LimitExceeded,
    Io,
    DuplicatePresetId,
    MissingPresetEntry,
    ReadOnlyPreset,
}

impl PresetLibraryErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnsupportedCompression => "UNSUPPORTED_COMPRESSION",
            Self::InvalidEntryPath => "INVALID_ENTRY_PATH",
            Self::DuplicateEntry => "DUPLICATE_ENTRY",
            Self::DigestMismatch => "DIGEST_MISMATCH",
            Self::NonFiniteData => "NON_FINITE_DATA",
            Self::MissingAsset => "MISSING_ASSET",
            Self::DeviceIdMismatch => "DEVICE_ID_MISMATCH",
            Self::KindMismatch => "KIND_MISMATCH",
            Self::InvalidFormat => "INVALID_FORMAT",
            Self::LimitExceeded => "LIMIT_EXCEEDED",
            Self::Io => "IO",
            Self::DuplicatePresetId => "DUPLICATE_PRESET_ID",
            Self::MissingPresetEntry => "MISSING_PRESET_ENTRY",
            Self::ReadOnlyPreset => "READ_ONLY_PRESET",
        }
    }
}

impl From<DeviceStateErrorCode> for PresetLibraryErrorCode {
    fn from(code: DeviceStateErrorCode) -> Self {
        match code {
            DeviceStateErrorCode::UnsupportedCompression => Self::UnsupportedCompression,
            DeviceStateErrorCode::InvalidEntryPath => Self::InvalidEntryPath,
            DeviceStateErrorCode::DuplicateEntry => Self::DuplicateEntry,
            DeviceStateErrorCode::DigestMismatch => Self::DigestMismatch,
            DeviceStateErrorCode::NonFiniteData => Self::NonFiniteData,
            DeviceStateErrorCode::MissingAsset => Self::MissingAsset,
            DeviceStateErrorCode::DeviceIdMismatch => Self::DeviceIdMismatch,
            DeviceStateErrorCode::KindMismatch => Self::KindMismatch,
            DeviceStateErrorCode::InvalidFormat => Self::InvalidFormat,
            DeviceStateErrorCode::LimitExceeded => Self::LimitExceeded,
            DeviceStateErrorCode::Io => Self::Io,
        }
    }
}

impl std::fmt::Display for PresetLibraryErrorCode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.as_str())
    }
}

/// Structured Layer 2 error with canonical wire code shared across Rust and JS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetLibraryError {
    code: PresetLibraryErrorCode,
    message: String,
}

impl PresetLibraryError {
    pub fn new(code: PresetLibraryErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn code(&self) -> PresetLibraryErrorCode {
        self.code
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::new(PresetLibraryErrorCode::InvalidFormat, message)
    }
}

impl std::fmt::Display for PresetLibraryError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for PresetLibraryError {}

impl From<DeviceStateError> for PresetLibraryError {
    fn from(error: DeviceStateError) -> Self {
        Self::new(error.code().into(), error.message().to_owned())
    }
}

/// Configurable file extension and vendor namespace branding for white-labeling.
///
/// Readers NEVER reject files by extension (see [`sniff_format`]); `FileBranding`
/// governs default filenames emitted by writers, file dialogs, and directory scanners.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileBranding {
    pub device_ext: String,
    pub state_ext: String,
    pub state_json_ext: String,
    pub bank_ext: String,
    pub vendor_namespace: String,
}

impl Default for FileBranding {
    fn default() -> Self {
        Self {
            device_ext: ".mfdevice".to_owned(),
            state_ext: ".mfstate".to_owned(),
            state_json_ext: ".mfstate.json".to_owned(),
            bank_ext: ".mfbank".to_owned(),
            vendor_namespace: "arts.shamanic".to_owned(),
        }
    }
}

impl FileBranding {
    /// Whether `filename` matches either the branded extension or (when
    /// `accept_canonical_mf` is true) Manifold's default `.mf*` extensions.
    pub fn matches_bank_filename(&self, filename: &str, accept_canonical_mf: bool) -> bool {
        let lower = filename.to_ascii_lowercase();
        lower.ends_with(&self.bank_ext.to_ascii_lowercase())
            || (accept_canonical_mf && lower.ends_with(".mfbank"))
    }

    pub fn matches_state_filename(&self, filename: &str, accept_canonical_mf: bool) -> bool {
        let lower = filename.to_ascii_lowercase();
        lower.ends_with(&self.state_ext.to_ascii_lowercase())
            || lower.ends_with(&self.state_json_ext.to_ascii_lowercase())
            || (accept_canonical_mf
                && (lower.ends_with(".mfstate") || lower.ends_with(".mfstate.json")))
    }

    pub fn matches_device_filename(&self, filename: &str, accept_canonical_mf: bool) -> bool {
        let lower = filename.to_ascii_lowercase();
        lower.ends_with(&self.device_ext.to_ascii_lowercase())
            || (accept_canonical_mf && lower.ends_with(".mfdevice"))
    }
}

/// Container/document type identified strictly from file contents (never extension).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SniffedFormat {
    DeviceContainer,
    StateArchive,
    StateJson,
    PresetBank,
    UserAnnotations,
}

/// Inspect raw bytes (ignoring any filename extension) to identify the canonical
/// Manifold Layer 1 or Layer 2 format.
pub fn sniff_format(bytes: &[u8]) -> Result<SniffedFormat, PresetLibraryError> {
    if bytes.len() >= 4 && &bytes[0..4] == b"PK\x03\x04" {
        let entries = decode_store_zip(bytes)?;
        if let Some(manifest_bytes) = entries.get("manifest.json") {
            let value: Value = serde_json::from_slice(manifest_bytes).map_err(|err| {
                PresetLibraryError::invalid(format!("invalid manifest.json: {err}"))
            })?;
            let format = value
                .as_object()
                .and_then(|obj| obj.get("format"))
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    PresetLibraryError::invalid("archive manifest.json missing string `format`")
                })?;
            return match format {
                "manifold.device" => Ok(SniffedFormat::DeviceContainer),
                "manifold.bank" => Ok(SniffedFormat::PresetBank),
                "manifold.state" => Ok(SniffedFormat::StateArchive),
                other => Err(PresetLibraryError::invalid(format!(
                    "unrecognized archive manifest format {other:?}"
                ))),
            };
        }
        if let Some(state_bytes) = entries.get("state.json") {
            let value: Value = serde_json::from_slice(state_bytes)
                .map_err(|err| PresetLibraryError::invalid(format!("invalid state.json: {err}")))?;
            let format = value
                .as_object()
                .and_then(|obj| obj.get("format"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if format == "manifold.state" {
                return Ok(SniffedFormat::StateArchive);
            }
        }
        return Err(PresetLibraryError::invalid(
            "ZIP container has neither recognized `manifest.json` nor `state.json`",
        ));
    }

    let trimmed = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .map(|start| &bytes[start..])
        .unwrap_or(&[]);
    if trimmed.first() == Some(&b'{') {
        let value: Value = serde_json::from_slice(trimmed)
            .map_err(|err| PresetLibraryError::invalid(format!("invalid JSON document: {err}")))?;
        let format = value
            .as_object()
            .and_then(|obj| obj.get("format"))
            .and_then(Value::as_str)
            .ok_or_else(|| PresetLibraryError::invalid("JSON document missing string `format`"))?;
        return match format {
            "manifold.state" => Ok(SniffedFormat::StateJson),
            "manifold.preset.annotations" => Ok(SniffedFormat::UserAnnotations),
            other => Err(PresetLibraryError::invalid(format!(
                "unrecognized JSON document format {other:?}"
            ))),
        };
    }

    Err(PresetLibraryError::invalid(
        "unrecognized binary header (expected Store-only ZIP or JSON)",
    ))
}

/// Preset origin tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PresetOrigin {
    Factory,
    Expansion,
    User,
}

impl PresetOrigin {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "factory" => Some(Self::Factory),
            "expansion" => Some(Self::Expansion),
            "user" => Some(Self::User),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Factory => "factory",
            Self::Expansion => "expansion",
            Self::User => "user",
        }
    }
}

/// Provenance recorded when a read-only factory/expansion preset is forked to User.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetProvenance {
    pub preset_id: String,
    pub bank_id: Option<String>,
}

/// CLAP `preset-discovery`-aligned metadata stored under
/// `StateSnapshot.extensions["manifold.preset"]` and `.mfbank` `manifest.json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetMeta {
    pub preset_id: Option<String>,
    pub name: String,
    pub creators: Vec<String>,
    pub description: Option<String>,
    pub category: Option<String>,
    pub sub_category: Option<String>,
    pub tags: Vec<String>,
    pub soundpack_id: Option<String>,
    pub origin: Option<PresetOrigin>,
    pub flags: Vec<String>,
    pub created_at: Option<String>,
    pub modified_at: Option<String>,
    pub derived_from: Option<PresetProvenance>,
    pub extensions: Value,
}

/// 1:1 projection onto `clap_preset_discovery_metadata_receiver_t` fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClapPresetDiscoveryRecord {
    pub plugin_abi: &'static str,
    pub plugin_id: String,
    pub name: String,
    pub soundpack_id: Option<String>,
    pub flags: u32,
    pub creators: Vec<String>,
    pub description: Option<String>,
    pub features: Vec<String>,
    pub extra_info: BTreeMap<String, String>,
}

/// Bitmasks matching `clap_preset_discovery_flags` in the CLAP C ABI.
pub const CLAP_FLAG_IS_FACTORY_CONTENT: u32 = 1 << 0;
pub const CLAP_FLAG_IS_USER_CONTENT: u32 = 1 << 1;
pub const CLAP_FLAG_IS_DEMO_CONTENT: u32 = 1 << 2;
pub const CLAP_FLAG_IS_FAVORITE: u32 = 1 << 3;

impl PresetMeta {
    pub fn from_json_value(value: &Value, context: &str) -> Result<Self, PresetLibraryError> {
        let obj = value.as_object().ok_or_else(|| {
            PresetLibraryError::invalid(format!("{context} must be a JSON object"))
        })?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let preset_id = optional_str(obj, "presetId", context)?;
        let creators = optional_str_vec(obj, "creators", context)?;
        let description = optional_str(obj, "description", context)?;
        let category = optional_str(obj, "category", context)?;
        let sub_category = optional_str(obj, "subCategory", context)?;
        let tags = optional_str_vec(obj, "tags", context)?;
        let soundpack_id = optional_str(obj, "soundpackId", context)?;
        let origin = match optional_str(obj, "origin", context)? {
            None => None,
            Some(s) => Some(PresetOrigin::parse(&s).ok_or_else(|| {
                PresetLibraryError::invalid(format!("{context} invalid origin {s:?}"))
            })?),
        };
        let flags = optional_str_vec(obj, "flags", context)?;
        let created_at = optional_str(obj, "createdAt", context)?;
        let modified_at = optional_str(obj, "modifiedAt", context)?;
        let derived_from = match obj.get("derivedFrom") {
            None | Some(Value::Null) => None,
            Some(v) => {
                let d_obj = v.as_object().ok_or_else(|| {
                    PresetLibraryError::invalid(format!("{context}.derivedFrom must be an object"))
                })?;
                let pid = d_obj
                    .get("presetId")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        PresetLibraryError::invalid(format!(
                            "{context}.derivedFrom missing string `presetId`"
                        ))
                    })?
                    .to_owned();
                let bid = optional_str(d_obj, "bankId", &format!("{context}.derivedFrom"))?;
                Some(PresetProvenance {
                    preset_id: pid,
                    bank_id: bid,
                })
            }
        };
        let extensions = match obj.get("extensions") {
            None | Some(Value::Null) => Value::Object(Map::new()),
            Some(v) if v.is_object() => v.clone(),
            Some(_) => {
                return Err(PresetLibraryError::invalid(format!(
                    "{context}.extensions must be an object"
                )));
            }
        };
        Ok(Self {
            preset_id,
            name,
            creators,
            description,
            category,
            sub_category,
            tags,
            soundpack_id,
            origin,
            flags,
            created_at,
            modified_at,
            derived_from,
            extensions,
        })
    }

    pub fn to_json_value(&self) -> Value {
        let mut map = Map::new();
        if let Some(pid) = &self.preset_id {
            map.insert("presetId".to_owned(), json!(pid));
        }
        map.insert("name".to_owned(), json!(self.name));
        if !self.creators.is_empty() {
            map.insert("creators".to_owned(), json!(self.creators));
        }
        if let Some(desc) = &self.description {
            map.insert("description".to_owned(), json!(desc));
        }
        if let Some(cat) = &self.category {
            map.insert("category".to_owned(), json!(cat));
        }
        if let Some(sub) = &self.sub_category {
            map.insert("subCategory".to_owned(), json!(sub));
        }
        if !self.tags.is_empty() {
            map.insert("tags".to_owned(), json!(self.tags));
        }
        if let Some(sp) = &self.soundpack_id {
            map.insert("soundpackId".to_owned(), json!(sp));
        }
        if let Some(orig) = self.origin {
            map.insert("origin".to_owned(), json!(orig.as_str()));
        }
        if !self.flags.is_empty() {
            map.insert("flags".to_owned(), json!(self.flags));
        }
        if let Some(ts) = &self.created_at {
            map.insert("createdAt".to_owned(), json!(ts));
        }
        if let Some(ts) = &self.modified_at {
            map.insert("modifiedAt".to_owned(), json!(ts));
        }
        if let Some(prov) = &self.derived_from {
            let mut p = Map::new();
            p.insert("presetId".to_owned(), json!(prov.preset_id));
            if let Some(bid) = &prov.bank_id {
                p.insert("bankId".to_owned(), json!(bid));
            }
            map.insert("derivedFrom".to_owned(), Value::Object(p));
        }
        if let Some(ext) = self.extensions.as_object()
            && !ext.is_empty()
        {
            map.insert("extensions".to_owned(), self.extensions.clone());
        }
        Value::Object(map)
    }

    /// Project this metadata 1:1 onto CLAP `preset-discovery` fields.
    pub fn to_clap_discovery(
        &self,
        device_id: &str,
        favorite_override: Option<bool>,
    ) -> ClapPresetDiscoveryRecord {
        let mut flags = 0u32;
        for f in &self.flags {
            match f.as_str() {
                "factory" => flags |= CLAP_FLAG_IS_FACTORY_CONTENT,
                "user" => flags |= CLAP_FLAG_IS_USER_CONTENT,
                "demo" => flags |= CLAP_FLAG_IS_DEMO_CONTENT,
                "favorite" => flags |= CLAP_FLAG_IS_FAVORITE,
                _ => {}
            }
        }
        match self.origin {
            Some(PresetOrigin::Factory | PresetOrigin::Expansion) => {
                flags |= CLAP_FLAG_IS_FACTORY_CONTENT;
            }
            Some(PresetOrigin::User) => flags |= CLAP_FLAG_IS_USER_CONTENT,
            None => {}
        }
        if let Some(fav) = favorite_override {
            if fav {
                flags |= CLAP_FLAG_IS_FAVORITE;
            } else {
                flags &= !CLAP_FLAG_IS_FAVORITE;
            }
        }

        let mut features = Vec::new();
        if let Some(cat) = &self.category {
            features.push(cat.clone());
        }
        if let Some(sub) = &self.sub_category {
            features.push(sub.clone());
        }
        for tag in &self.tags {
            if !features.contains(tag) {
                features.push(tag.clone());
            }
        }

        let mut extra_info = BTreeMap::new();
        if let Some(obj) = self.extensions.as_object() {
            for (k, v) in obj {
                let s = match v {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                };
                extra_info.insert(k.clone(), s);
            }
        }

        ClapPresetDiscoveryRecord {
            plugin_abi: "clap",
            plugin_id: device_id.to_owned(),
            name: self.name.clone(),
            soundpack_id: self.soundpack_id.clone(),
            flags,
            creators: self.creators.clone(),
            description: self.description.clone(),
            features,
            extra_info,
        }
    }
}

/// Per-preset user curation overlay (`★ favorite`, personal tags, rating, recency)
/// kept outside read-only Factory/Expansion containers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserAnnotation {
    pub favorite: bool,
    pub user_tags: Vec<String>,
    pub rating: Option<u32>,
    pub color: Option<String>,
    pub last_used_at: Option<String>,
}

/// Writable `annotations.json` sidecar (`format: "manifold.preset.annotations"`).
#[derive(Clone, Debug, PartialEq)]
pub struct UserAnnotations {
    pub format: String,
    pub schema_version: u32,
    pub entries: BTreeMap<String, UserAnnotation>,
    pub extensions: Value,
}

impl Default for UserAnnotations {
    fn default() -> Self {
        Self {
            format: "manifold.preset.annotations".to_owned(),
            schema_version: 1,
            entries: BTreeMap::new(),
            extensions: Value::Object(Map::new()),
        }
    }
}

impl UserAnnotations {
    /// Canonical annotation lookup key `<deviceId>::<presetId>`.
    pub fn key(device_id: &str, preset_id: &str) -> String {
        format!("{device_id}::{preset_id}")
    }

    pub fn from_json_bytes(bytes: &[u8]) -> Result<Self, PresetLibraryError> {
        let value: Value = serde_json::from_slice(bytes).map_err(|err| {
            PresetLibraryError::invalid(format!("invalid annotations JSON: {err}"))
        })?;
        let obj = value
            .as_object()
            .ok_or_else(|| PresetLibraryError::invalid("annotations root must be a JSON object"))?;
        let format = obj
            .get("format")
            .and_then(Value::as_str)
            .ok_or_else(|| PresetLibraryError::invalid("annotations missing string `format`"))?;
        if format != "manifold.preset.annotations" {
            return Err(PresetLibraryError::invalid(format!(
                "annotations format must be `manifold.preset.annotations`, got {format:?}"
            )));
        }
        let schema_version = obj
            .get("schemaVersion")
            .and_then(json_as_u32)
            .ok_or_else(|| PresetLibraryError::invalid("annotations missing `schemaVersion`"))?;
        if schema_version != 1 {
            return Err(PresetLibraryError::invalid(format!(
                "unsupported annotations schemaVersion {schema_version}"
            )));
        }

        let mut entries = BTreeMap::new();
        if let Some(raw_entries) = obj.get("entries") {
            let map = raw_entries.as_object().ok_or_else(|| {
                PresetLibraryError::invalid("annotations `entries` must be a JSON object")
            })?;
            for (k, v) in map {
                let e_obj = v.as_object().ok_or_else(|| {
                    PresetLibraryError::invalid(format!("annotation entry {k:?} must be an object"))
                })?;
                let favorite = match e_obj.get("favorite") {
                    None | Some(Value::Null) => false,
                    Some(Value::Bool(b)) => *b,
                    Some(_) => {
                        return Err(PresetLibraryError::invalid(format!(
                            "annotation entry {k:?} `favorite` must be boolean"
                        )));
                    }
                };
                let user_tags = optional_str_vec(e_obj, "userTags", &format!("annotation {k:?}"))?;
                let rating = match e_obj.get("rating") {
                    None | Some(Value::Null) => None,
                    Some(v) => {
                        let r = json_as_u32(v).ok_or_else(|| {
                            PresetLibraryError::invalid(format!(
                                "annotation {k:?} `rating` must be an integer 0..=5"
                            ))
                        })?;
                        if r > 5 {
                            return Err(PresetLibraryError::invalid(format!(
                                "annotation {k:?} `rating` must be in 0..=5, got {r}"
                            )));
                        }
                        Some(r)
                    }
                };
                let color = optional_str(e_obj, "color", &format!("annotation {k:?}"))?;
                let last_used_at = optional_str(e_obj, "lastUsedAt", &format!("annotation {k:?}"))?;
                entries.insert(
                    k.clone(),
                    UserAnnotation {
                        favorite,
                        user_tags,
                        rating,
                        color,
                        last_used_at,
                    },
                );
            }
        }

        let extensions = match obj.get("extensions") {
            None | Some(Value::Null) => Value::Object(Map::new()),
            Some(v) if v.is_object() => v.clone(),
            Some(_) => {
                return Err(PresetLibraryError::invalid(
                    "annotations `extensions` must be an object",
                ));
            }
        };

        Ok(Self {
            format: format.to_owned(),
            schema_version,
            entries,
            extensions,
        })
    }

    pub fn to_canonical_json_bytes(&self) -> Result<Vec<u8>, PresetLibraryError> {
        let mut entries_map = Map::new();
        for (k, ann) in &self.entries {
            let mut e = Map::new();
            e.insert("favorite".to_owned(), json!(ann.favorite));
            if !ann.user_tags.is_empty() {
                e.insert("userTags".to_owned(), json!(ann.user_tags));
            }
            if let Some(r) = ann.rating {
                e.insert("rating".to_owned(), json!(r));
            }
            if let Some(c) = &ann.color {
                e.insert("color".to_owned(), json!(c));
            }
            if let Some(ts) = &ann.last_used_at {
                e.insert("lastUsedAt".to_owned(), json!(ts));
            }
            entries_map.insert(k.clone(), Value::Object(e));
        }
        let value = json!({
            "format": self.format,
            "schemaVersion": self.schema_version,
            "entries": Value::Object(entries_map),
            "extensions": self.extensions,
        });
        let text = to_canonical_json_string(&value)?;
        Ok(text.into_bytes())
    }
}

pub(crate) fn optional_str(
    object: &Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<String>, PresetLibraryError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(PresetLibraryError::invalid(format!(
            "{context} `{key}` must be a string"
        ))),
    }
}

pub(crate) fn optional_str_vec(
    object: &Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Vec<String>, PresetLibraryError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let s = item.as_str().ok_or_else(|| {
                    PresetLibraryError::invalid(format!(
                        "{context} `{key}` entries must be strings"
                    ))
                })?;
                out.push(s.to_owned());
            }
            Ok(out)
        }
        Some(_) => Err(PresetLibraryError::invalid(format!(
            "{context} `{key}` must be an array of strings"
        ))),
    }
}
