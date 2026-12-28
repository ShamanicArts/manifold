//! `DeviceContainer` (`.mfdevice`) parsing and canonical round-trip.

use std::collections::BTreeMap;

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::zip::{MAX_GRAPH_BYTES, MAX_MANIFEST_BYTES};
use super::{
    DeviceStateError, DeviceStateErrorCode, decode_mfr1, decode_store_zip, encode_store_zip,
    hex_encode, is_sha256_hex, json_as_u32, sha256_hex,
};

/// Device role declared by `manifest.kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeviceKind {
    Instrument,
    Effect,
    Utility,
}

impl DeviceKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "instrument" => Some(Self::Instrument),
            "effect" => Some(Self::Effect),
            "utility" => Some(Self::Utility),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Instrument => "instrument",
            Self::Effect => "effect",
            Self::Utility => "utility",
        }
    }
}

impl std::fmt::Display for DeviceKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.as_str())
    }
}

/// Declared audio/MIDI I/O shape of a device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeviceIo {
    pub audio_inputs: u32,
    pub audio_outputs: u32,
    pub midi_inputs: u32,
    pub midi_outputs: u32,
}

/// Required official pack dependency declared by a device manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequiredPack {
    pub id: String,
    pub min_abi: u32,
}

/// Editable source provenance recorded in `manifest.source`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceSource {
    pub entry: Option<String>,
    pub source_sha256: Option<String>,
    pub graph_derived_from_source_sha256: Option<String>,
}

/// Parsed `manifest.json` of a `DeviceContainer`.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceManifest {
    pub format: String,
    pub schema_version: u32,
    pub device_id: String,
    pub device_version: String,
    pub kind: DeviceKind,
    pub name: String,
    pub vendor: String,
    pub io: DeviceIo,
    pub required_packs: Vec<RequiredPack>,
    pub graph_sha256: String,
    pub source: Option<DeviceSource>,
    pub extensions: Value,
}

/// Portable immutable device definition loaded from a Store-only `.mfdevice` ZIP.
#[derive(Clone, Debug)]
pub struct DeviceContainer {
    pub manifest: DeviceManifest,
    entries: BTreeMap<String, Vec<u8>>,
}

fn as_object<'a>(
    value: &'a Value,
    context: &str,
) -> Result<&'a Map<String, Value>, DeviceStateError> {
    value
        .as_object()
        .ok_or_else(|| DeviceStateError::invalid(format!("{context} must be a JSON object")))
}

fn required_str<'a>(
    object: &'a Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<&'a str, DeviceStateError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| DeviceStateError::invalid(format!("{context} missing string `{key}`")))
}

fn optional_str(
    object: &Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<Option<String>, DeviceStateError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(DeviceStateError::invalid(format!(
            "{context} `{key}` must be a string"
        ))),
    }
}

fn optional_u32(
    object: &Map<String, Value>,
    key: &str,
    context: &str,
) -> Result<u32, DeviceStateError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(0),
        Some(value) => json_as_u32(value)
            .ok_or_else(|| DeviceStateError::invalid(format!("{context} `{key}` must be a u32"))),
    }
}

fn validate_kind_io(kind: DeviceKind, io: DeviceIo) -> Result<(), DeviceStateError> {
    match kind {
        DeviceKind::Effect => {
            if io.audio_inputs < 1 || io.audio_outputs < 1 {
                return Err(DeviceStateError::invalid(
                    "effect manifest.io must declare audioInputs >= 1 and audioOutputs >= 1",
                ));
            }
        }
        DeviceKind::Instrument => {
            if io.audio_outputs < 1 {
                return Err(DeviceStateError::invalid(
                    "instrument manifest.io must declare audioOutputs >= 1",
                ));
            }
        }
        DeviceKind::Utility => {}
    }
    Ok(())
}

fn parse_device_manifest(bytes: &[u8]) -> Result<DeviceManifest, DeviceStateError> {
    let value: Value = serde_json::from_slice(bytes)
        .map_err(|error| DeviceStateError::invalid(format!("invalid manifest.json: {error}")))?;
    let object = as_object(&value, "manifest.json")?;
    let format = required_str(object, "format", "manifest.json")?.to_owned();
    if format != "manifold.device" {
        return Err(DeviceStateError::invalid(format!(
            "manifest format must be `manifold.device`, got {format:?}"
        )));
    }
    let schema_version = object
        .get("schemaVersion")
        .and_then(json_as_u32)
        .ok_or_else(|| DeviceStateError::invalid("manifest missing `schemaVersion`"))?;
    if schema_version != 1 {
        return Err(DeviceStateError::invalid(format!(
            "unsupported manifest schemaVersion {schema_version}"
        )));
    }
    let device_id = required_str(object, "deviceId", "manifest.json")?.to_owned();
    if device_id.trim().is_empty() {
        return Err(DeviceStateError::invalid("manifest `deviceId` is empty"));
    }
    let kind_str = required_str(object, "kind", "manifest.json")?;
    let kind = DeviceKind::parse(kind_str)
        .ok_or_else(|| DeviceStateError::invalid(format!("invalid manifest kind {kind_str:?}")))?;
    let graph_sha256 = required_str(object, "graphSha256", "manifest.json")?.to_owned();
    if !is_sha256_hex(&graph_sha256) {
        return Err(DeviceStateError::invalid(
            "manifest `graphSha256` must be 64 lowercase hex characters",
        ));
    }

    let io = match object.get("io") {
        None | Some(Value::Null) => DeviceIo::default(),
        Some(value) => {
            let io_obj = as_object(value, "manifest.io")?;
            DeviceIo {
                audio_inputs: optional_u32(io_obj, "audioInputs", "manifest.io")?,
                audio_outputs: optional_u32(io_obj, "audioOutputs", "manifest.io")?,
                midi_inputs: optional_u32(io_obj, "midiInputs", "manifest.io")?,
                midi_outputs: optional_u32(io_obj, "midiOutputs", "manifest.io")?,
            }
        }
    };
    validate_kind_io(kind, io)?;

    let mut required_packs = Vec::new();
    if let Some(packs_value) = object.get("requiredPacks")
        && !packs_value.is_null()
    {
        let packs = packs_value.as_array().ok_or_else(|| {
            DeviceStateError::invalid("manifest `requiredPacks` must be an array")
        })?;
        for pack in packs {
            let pack_obj = as_object(pack, "manifest.requiredPacks entry")?;
            let id = required_str(pack_obj, "id", "manifest.requiredPacks entry")?.to_owned();
            if id.trim().is_empty() {
                return Err(DeviceStateError::invalid(
                    "manifest.requiredPacks entry `id` must be non-empty",
                ));
            }
            let min_abi = optional_u32(pack_obj, "minAbi", "manifest.requiredPacks entry")?;
            required_packs.push(RequiredPack { id, min_abi });
        }
    }

    let source = match object.get("source") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let source_obj = as_object(value, "manifest.source")?;
            Some(DeviceSource {
                entry: optional_str(source_obj, "entry", "manifest.source")?,
                source_sha256: optional_str(source_obj, "sourceSha256", "manifest.source")?,
                graph_derived_from_source_sha256: optional_str(
                    source_obj,
                    "graphDerivedFromSourceSha256",
                    "manifest.source",
                )?,
            })
        }
    };

    let extensions = match object.get("extensions") {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(value) if value.is_object() => value.clone(),
        Some(_) => {
            return Err(DeviceStateError::invalid(
                "manifest `extensions` must be an object",
            ));
        }
    };

    Ok(DeviceManifest {
        format,
        schema_version,
        device_id,
        device_version: optional_str(object, "deviceVersion", "manifest.json")?.unwrap_or_default(),
        kind,
        name: optional_str(object, "name", "manifest.json")?.unwrap_or_default(),
        vendor: optional_str(object, "vendor", "manifest.json")?.unwrap_or_default(),
        io,
        required_packs,
        graph_sha256,
        source,
        extensions,
    })
}

fn compute_source_sha256(entries: &BTreeMap<String, Vec<u8>>) -> String {
    let mut source: Vec<(&str, &[u8])> = entries
        .iter()
        .filter(|(name, _)| name.starts_with("source/"))
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    source.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
    let mut hasher = Sha256::new();
    for (path, data) in source {
        hasher.update(path.as_bytes());
        hasher.update([0u8]);
        hasher.update((data.len() as u64).to_le_bytes());
        hasher.update(data);
    }
    let digest: [u8; 32] = hasher.finalize().into();
    hex_encode(&digest)
}

impl DeviceContainer {
    /// Parse and validate a `.mfdevice` Store-only ZIP container.
    pub fn from_zip_bytes(
        bytes: &[u8],
        expected_kind: Option<DeviceKind>,
    ) -> Result<Self, DeviceStateError> {
        let entries = decode_store_zip(bytes)?;
        let manifest_bytes = entries
            .get("manifest.json")
            .ok_or_else(|| DeviceStateError::invalid("device container missing `manifest.json`"))?;
        if manifest_bytes.len() > MAX_MANIFEST_BYTES {
            return Err(DeviceStateError::limit(format!(
                "manifest.json is {} bytes, limit is {MAX_MANIFEST_BYTES}",
                manifest_bytes.len()
            )));
        }
        let graph_bytes = entries
            .get("graph.json")
            .ok_or_else(|| DeviceStateError::invalid("device container missing `graph.json`"))?;
        if graph_bytes.len() > MAX_GRAPH_BYTES {
            return Err(DeviceStateError::limit(format!(
                "graph.json is {} bytes, limit is {MAX_GRAPH_BYTES}",
                graph_bytes.len()
            )));
        }

        let manifest = parse_device_manifest(manifest_bytes)?;
        if let Some(expected) = expected_kind
            && manifest.kind != expected
        {
            return Err(DeviceStateError::new(
                DeviceStateErrorCode::KindMismatch,
                format!("device kind is {}, expected {expected}", manifest.kind),
            ));
        }

        let _graph_json: Value = serde_json::from_slice(graph_bytes)
            .map_err(|error| DeviceStateError::invalid(format!("invalid graph.json: {error}")))?;
        let graph_digest = sha256_hex(graph_bytes);
        if graph_digest != manifest.graph_sha256 {
            return Err(DeviceStateError::new(
                DeviceStateErrorCode::DigestMismatch,
                format!(
                    "graph.json sha256 {graph_digest} does not match manifest {}",
                    manifest.graph_sha256
                ),
            ));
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
                    DeviceStateError::new(
                        DeviceStateErrorCode::InvalidEntryPath,
                        format!(
                            "asset entry {name:?} must match assets/sha256-<64-lower-hex>.mfr1"
                        ),
                    )
                })?;
            let actual = sha256_hex(asset_bytes);
            if actual != digest {
                return Err(DeviceStateError::new(
                    DeviceStateErrorCode::DigestMismatch,
                    format!("asset {name:?} digest {actual} does not match filename"),
                ));
            }
            decode_mfr1(asset_bytes)?;
        }

        Ok(Self { manifest, entries })
    }

    /// Whether `source/**` still hashes to the manifest's declared provenance.
    pub fn source_in_sync(&self) -> bool {
        let has_source_entries = self.entries.keys().any(|name| name.starts_with("source/"));
        let Some(source) = &self.manifest.source else {
            return !has_source_entries;
        };
        let (Some(declared), Some(derived)) = (
            source.source_sha256.as_deref(),
            source.graph_derived_from_source_sha256.as_deref(),
        ) else {
            return false;
        };
        let computed = compute_source_sha256(&self.entries);
        computed == declared && computed == derived
    }

    /// Embedded `MFR1` asset bytes by lowercase SHA-256 digest.
    pub fn embedded_asset(&self, digest: &str) -> Option<&[u8]> {
        let path = format!("assets/sha256-{digest}.mfr1");
        self.entries.get(&path).map(Vec::as_slice)
    }

    /// All entries of this device container (sorted by path).
    pub fn entries(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.entries
    }

    /// Re-encode as a canonical Store-only ZIP.
    pub fn to_zip_bytes(&self) -> Result<Vec<u8>, DeviceStateError> {
        encode_store_zip(&self.entries)
    }
}

impl super::AssetResolver for DeviceContainer {
    fn resolve(&self, digest: &str) -> Option<std::sync::Arc<[u8]>> {
        self.embedded_asset(digest).map(std::sync::Arc::from)
    }
}
