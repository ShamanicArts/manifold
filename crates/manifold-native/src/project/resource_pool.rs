//! **EXPERIMENTAL / UNSTABLE:** Internal prototype for deduplicated preset
//! resources (`resourcePool` / `PresetV2`).
//!
//! This module is **not** a supported or production-ready cross-runtime preset
//! contract and must not be adopted by downstream hosts or storage formats.
//! Manifold's real preset architecture is still being designed; this wire shape,
//! hashing, and target-resolution syntax are subject to complete replacement.

use std::collections::BTreeMap;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{NamedInstance, ProjectError};

const RESOURCE_HASH_DOMAIN: &[u8] = b"manifold.resource.v1\0";

/// A single content-addressed custom node resource stored in [`ResourcePool`].
#[derive(Clone, Debug, PartialEq)]
pub struct PooledResource {
    /// Resource kind matching `manifold_node::resource::*` (e.g. `STEREO_PCM`,
    /// `WAVETABLE`, `MODAL_TABLE`, `MSEG_POINTS`, `TAP_TABLE`, `OPAQUE_STATE`).
    pub kind: u32,
    /// Default target slot on the receiving `CustomNode` (defaults to `0`).
    pub slot: u32,
    /// Resource header metadata floats (e.g. `[frame_count, frame_size]`).
    pub meta: Vec<f32>,
    /// Resource payload floats.
    pub data: Vec<f32>,
}

impl PooledResource {
    pub fn new(kind: u32, slot: u32, meta: Vec<f32>, data: Vec<f32>) -> Self {
        Self {
            kind,
            slot,
            meta,
            data,
        }
    }

    /// Compute the deterministic lowercase SHA-256 hex digest of this resource.
    /// Signed zero (`-0.0`) is canonicalized to `+0.0` so semantically equal
    /// float tables always deduplicate to the same digest.
    pub fn content_digest(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(RESOURCE_HASH_DOMAIN);
        hasher.update(self.kind.to_le_bytes());
        hasher.update(self.slot.to_le_bytes());
        hasher.update((self.meta.len() as u64).to_le_bytes());
        for &value in &self.meta {
            hasher.update(canonical_f32_bits(value).to_le_bytes());
        }
        hasher.update((self.data.len() as u64).to_le_bytes());
        for &value in &self.data {
            hasher.update(canonical_f32_bits(value).to_le_bytes());
        }
        hex_lower(&hasher.finalize())
    }

    /// Encode a float slice as standard base64 of little-endian IEEE-754 `f32` bytes.
    pub fn encode_f32_base64(values: &[f32]) -> String {
        let mut bytes = Vec::with_capacity(values.len().saturating_mul(4));
        for &value in values {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        STANDARD.encode(bytes)
    }

    /// Decode standard base64 of little-endian IEEE-754 `f32` bytes, rejecting
    /// malformed payloads or non-finite floats.
    pub fn decode_f32_base64(encoded: &str) -> Result<Vec<f32>, ProjectError> {
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|_| ProjectError::Invalid("resourcePool base64"))?;
        if !bytes.len().is_multiple_of(4) {
            return Err(ProjectError::Invalid("resourcePool base64 length"));
        }
        let count = bytes.len() / 4;
        let mut out = Vec::new();
        out.try_reserve_exact(count)
            .map_err(|_| ProjectError::Invalid("resourcePool allocation"))?;
        for chunk in bytes.as_chunks::<4>().0 {
            let sample = f32::from_le_bytes(*chunk);
            if !sample.is_finite() {
                return Err(ProjectError::Invalid("resourcePool float"));
            }
            out.push(sample);
        }
        Ok(out)
    }

    /// Serialize this resource to JSON with a plain `data` float array.
    pub fn to_json(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("kind".to_owned(), Value::from(self.kind));
        if self.slot != 0 {
            obj.insert("slot".to_owned(), Value::from(self.slot));
        }
        if !self.meta.is_empty() {
            obj.insert("meta".to_owned(), json!(self.meta));
        }
        obj.insert("data".to_owned(), json!(self.data));
        Value::Object(obj)
    }

    /// Serialize this resource to compact JSON using base64-encoded little-endian `f32`s.
    pub fn to_json_compact(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("kind".to_owned(), Value::from(self.kind));
        if self.slot != 0 {
            obj.insert("slot".to_owned(), Value::from(self.slot));
        }
        if !self.meta.is_empty() {
            obj.insert("meta".to_owned(), json!(self.meta));
        }
        obj.insert(
            "dataF32Base64".to_owned(),
            Value::String(Self::encode_f32_base64(&self.data)),
        );
        Value::Object(obj)
    }

    /// Parse and validate a [`PooledResource`] from JSON. Accepts either:
    /// - `"data": [f32, ...]` (plain JSON float array),
    /// - `"data": "<base64>"` (base64 little-endian `f32` string), or
    /// - `"dataF32Base64": "<base64>"` / `"dataBase64": "<base64>"`.
    pub fn from_json(value: &Value) -> Result<Self, ProjectError> {
        let map = value
            .as_object()
            .ok_or(ProjectError::Invalid("resourcePool entry"))?;
        let allowed = [
            "kind",
            "slot",
            "meta",
            "data",
            "dataF32Base64",
            "dataBase64",
        ];
        if map.keys().any(|key| !allowed.contains(&key.as_str())) {
            return Err(ProjectError::Invalid("resourcePool keys"));
        }
        let kind_u64 = map
            .get("kind")
            .and_then(Value::as_u64)
            .ok_or(ProjectError::Invalid("resourcePool kind"))?;
        let kind =
            u32::try_from(kind_u64).map_err(|_| ProjectError::Invalid("resourcePool kind"))?;
        let slot = match map.get("slot") {
            None => 0,
            Some(v) => {
                let raw = v
                    .as_u64()
                    .ok_or(ProjectError::Invalid("resourcePool slot"))?;
                u32::try_from(raw).map_err(|_| ProjectError::Invalid("resourcePool slot"))?
            }
        };
        let meta = match map.get("meta") {
            None => Vec::new(),
            Some(v) => parse_finite_f32_array(v, "resourcePool meta")?,
        };

        let payload_fields = ["data", "dataF32Base64", "dataBase64"]
            .into_iter()
            .filter(|key| map.contains_key(*key))
            .count();
        if payload_fields != 1 {
            return Err(ProjectError::Invalid("resourcePool data"));
        }

        let data = if let Some(raw_data) = map.get("data") {
            match raw_data {
                Value::Array(_) => parse_finite_f32_array(raw_data, "resourcePool data")?,
                Value::String(encoded) => Self::decode_f32_base64(encoded)?,
                _ => return Err(ProjectError::Invalid("resourcePool data")),
            }
        } else if let Some(encoded) = map
            .get("dataF32Base64")
            .or_else(|| map.get("dataBase64"))
            .and_then(Value::as_str)
        {
            Self::decode_f32_base64(encoded)?
        } else {
            return Err(ProjectError::Invalid("resourcePool data"));
        };

        Ok(Self {
            kind,
            slot,
            meta,
            data,
        })
    }
}

/// Content-addressed deduplicated resource pool stored at the project root.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResourcePool {
    entries: BTreeMap<String, PooledResource>,
}

impl ResourcePool {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &BTreeMap<String, PooledResource> {
        &self.entries
    }

    pub fn into_entries(self) -> BTreeMap<String, PooledResource> {
        self.entries
    }

    pub fn get(&self, digest: &str) -> Option<&PooledResource> {
        self.entries.get(digest)
    }

    pub fn contains(&self, digest: &str) -> bool {
        self.entries.contains_key(digest)
    }

    /// Insert `resource` under its deterministic content digest, deduplicating
    /// identical resources. Returns the digest key.
    pub fn insert(&mut self, resource: PooledResource) -> String {
        let digest = resource.content_digest();
        self.entries.entry(digest.clone()).or_insert(resource);
        digest
    }

    /// Insert a resource under an explicit digest key (used when loading
    /// serialized pools so externally computed digests round-trip verbatim).
    pub fn insert_with_key(&mut self, key: String, resource: PooledResource) {
        self.entries.insert(key, resource);
    }

    pub fn remove(&mut self, digest: &str) -> Option<PooledResource> {
        self.entries.remove(digest)
    }

    /// Serialize the pool to a JSON object with plain `data` arrays.
    pub fn to_json(&self) -> Value {
        let mut obj = Map::with_capacity(self.entries.len());
        for (digest, resource) in &self.entries {
            obj.insert(digest.clone(), resource.to_json());
        }
        Value::Object(obj)
    }

    /// Serialize the pool to a compact JSON object using `dataF32Base64` payloads.
    pub fn to_json_compact(&self) -> Value {
        let mut obj = Map::with_capacity(self.entries.len());
        for (digest, resource) in &self.entries {
            obj.insert(digest.clone(), resource.to_json_compact());
        }
        Value::Object(obj)
    }

    /// Parse and validate a [`ResourcePool`] from a JSON object.
    pub fn from_json(value: &Value) -> Result<Self, ProjectError> {
        let map = value
            .as_object()
            .ok_or(ProjectError::Invalid("resourcePool"))?;
        let mut pool = Self::new();
        for (digest, entry) in map {
            if digest.trim().is_empty() {
                return Err(ProjectError::Invalid("resourcePool digest"));
            }
            let resource = PooledResource::from_json(entry)?;
            pool.insert_with_key(digest.clone(), resource);
        }
        Ok(pool)
    }
}

/// A pooled preset resource resolved to a concrete graph `(node_id, slot)`.
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedPresetResource {
    pub processor_key: String,
    pub node_id: u32,
    pub slot: u32,
    pub digest: String,
    pub resource: PooledResource,
}

/// Split `"processorKey"` or `"processorKey#slot"` into `(processor_key, slot)`.
pub(crate) fn parse_resource_binding_key(
    binding_key: &str,
    default_slot: u32,
) -> Option<(&str, u32)> {
    let (raw_key, slot) = match binding_key.rsplit_once('#') {
        Some((key, slot_str)) => {
            if key.is_empty() || key.contains('#') {
                return None;
            }
            let parsed = slot_str.parse::<u32>().ok()?;
            (key, parsed)
        }
        None => (binding_key, default_slot),
    };
    if raw_key.trim().is_empty() {
        return None;
    }
    Some((raw_key, slot))
}

/// Resolve a `processorKey` against named instances or numeric graph node IDs.
pub(crate) fn resolve_processor_node_ids(
    processor_key: &str,
    instances: &[NamedInstance],
    node_ids: &[u32],
) -> Vec<u32> {
    let trimmed = processor_key.trim_start_matches('/');
    // 1. Exact named instance match (with or without leading '/').
    if let Some(inst) = instances
        .iter()
        .find(|inst| inst.path == processor_key || inst.path.trim_start_matches('/') == trimmed)
    {
        return vec![inst.node];
    }
    // 2. Direct numeric node ID (`"6"` or `"node:6"`).
    let numeric = processor_key.strip_prefix("node:").unwrap_or(processor_key);
    if let Ok(id) = numeric.parse::<u32>()
        && node_ids.contains(&id)
    {
        return vec![id];
    }
    // 3. Polyphonic / nested instance leaf match (e.g. `"/v0/osc1"`, `"/v1/osc1"` for `"osc1"`).
    let suffix = format!("/{trimmed}");
    let mut matched: Vec<u32> = instances
        .iter()
        .filter(|inst| inst.path.ends_with(&suffix))
        .map(|inst| inst.node)
        .collect();
    matched.sort_unstable();
    matched.dedup();
    matched
}

fn parse_finite_f32_array(value: &Value, err: &'static str) -> Result<Vec<f32>, ProjectError> {
    let arr = value.as_array().ok_or(ProjectError::Invalid(err))?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let num = item.as_f64().ok_or(ProjectError::Invalid(err))?;
        if !num.is_finite() || num.abs() > f32::MAX as f64 {
            return Err(ProjectError::Invalid(err));
        }
        let narrowed = num as f32;
        if !narrowed.is_finite() {
            return Err(ProjectError::Invalid(err));
        }
        out.push(narrowed);
    }
    Ok(out)
}

#[inline]
fn canonical_f32_bits(value: f32) -> u32 {
    if value == 0.0 {
        0.0f32.to_bits()
    } else {
        value.to_bits()
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
