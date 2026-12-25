//! Companion embedded-asset provenance, rights, and bounded-decode verification
//! proposal (`#54`).
//!
//! Lives strictly beside canonical `manifold.package` v1 (leaves the strict v1
//! reader untouched). Verifies embedded PCM format, channel count, sample rate,
//! exact frame/byte lengths, finite samples, SHA-256 digest, licensing/rights
//! metadata, and bounded decode ceilings before allocation.

use std::collections::{BTreeMap, BTreeSet};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::deterministic_replay::sha256_hex;
use crate::package::ProjectPackage;

const SUPPORTED_FORMAT: &str = "pcm_f32le";
const STEREO_CHANNELS: u32 = 2;
const BYTES_PER_STEREO_FRAME: usize = 8; // 2 channels * sizeof(f32)

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetOrigin {
    Generated,
    Recorded,
    Licensed,
}

impl AssetOrigin {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "generated" => Some(Self::Generated),
            "recorded" => Some(Self::Recorded),
            "licensed" => Some(Self::Licensed),
            _ => None,
        }
    }

    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Generated => "generated",
            Self::Recorded => "recorded",
            Self::Licensed => "licensed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetProvenanceEntry {
    pub node_id: u32,
    pub label: String,
    pub format: String,
    pub channels: u32,
    pub source_rate: u32,
    pub frames: usize,
    pub byte_length: usize,
    pub pcm_sha256: String,
    pub origin: AssetOrigin,
    pub license_spdx: String,
    pub rights_holder: String,
    pub attribution: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetProvenanceManifest {
    pub package_id: String,
    pub package_version: String,
    pub package_sha256: String,
    pub assets: Vec<AssetProvenanceEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetVerificationSummary {
    pub verified_assets: usize,
    pub total_decoded_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetProvenanceError {
    Json(String),
    Invalid(&'static str),
    UnsupportedSchemaVersion(u64),
    PackageIdentityMismatch {
        expected_id: String,
        actual_id: String,
        expected_version: String,
        actual_version: String,
    },
    PackageDigestMismatch {
        expected: String,
        actual: String,
    },
    MissingAsset {
        node_id: u32,
    },
    UndocumentedAsset {
        node_id: u32,
    },
    MetadataMismatch {
        node_id: u32,
        field: &'static str,
    },
    DecodeBudgetExceeded {
        node_id: u32,
        estimated_bytes: usize,
        limit_bytes: usize,
    },
    CorruptBase64 {
        node_id: u32,
    },
    LengthMismatch {
        node_id: u32,
        expected_bytes: usize,
        actual_bytes: usize,
    },
    NonFiniteSample {
        node_id: u32,
        sample_index: usize,
    },
    DigestMismatch {
        node_id: u32,
        expected: String,
        actual: String,
    },
}

fn exact_keys(value: &Value, keys: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|obj| obj.len() == keys.len() && keys.iter().all(|k| obj.contains_key(*k)))
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn non_empty_trimmed(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 512)
        .map(str::to_owned)
}

impl AssetProvenanceManifest {
    pub fn parse(bytes: &[u8]) -> Result<Self, AssetProvenanceError> {
        let doc: Value =
            serde_json::from_slice(bytes).map_err(|e| AssetProvenanceError::Json(e.to_string()))?;
        if let Some(v) = doc.get("schemaVersion").and_then(Value::as_u64)
            && v != 1
        {
            return Err(AssetProvenanceError::UnsupportedSchemaVersion(v));
        }
        if !exact_keys(
            &doc,
            &[
                "format",
                "schemaVersion",
                "packageId",
                "packageVersion",
                "packageSha256",
                "assets",
            ],
        ) || doc["format"] != "manifold.asset-provenance"
            || doc["schemaVersion"] != 1
        {
            return Err(AssetProvenanceError::Invalid("manifest envelope"));
        }
        let package_id = non_empty_trimmed(&doc["packageId"])
            .ok_or(AssetProvenanceError::Invalid("packageId"))?;
        let package_version = non_empty_trimmed(&doc["packageVersion"])
            .ok_or(AssetProvenanceError::Invalid("packageVersion"))?;
        let package_sha256 = doc["packageSha256"]
            .as_str()
            .filter(|s| is_sha256_hex(s))
            .map(str::to_ascii_lowercase)
            .ok_or(AssetProvenanceError::Invalid("packageSha256"))?;
        let raw_assets = doc["assets"]
            .as_array()
            .ok_or(AssetProvenanceError::Invalid("assets array"))?;
        let mut seen_nodes = BTreeSet::new();
        let mut assets = Vec::with_capacity(raw_assets.len());
        for raw in raw_assets {
            if !exact_keys(
                raw,
                &[
                    "nodeId",
                    "label",
                    "format",
                    "channels",
                    "sourceRate",
                    "frames",
                    "byteLength",
                    "pcmSha256",
                    "origin",
                    "licenseSpdx",
                    "rightsHolder",
                    "attribution",
                ],
            ) {
                return Err(AssetProvenanceError::Invalid("asset entry keys"));
            }
            let node_id = raw["nodeId"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or(AssetProvenanceError::Invalid("asset nodeId"))?;
            if !seen_nodes.insert(node_id) {
                return Err(AssetProvenanceError::Invalid("duplicate asset nodeId"));
            }
            let label =
                non_empty_trimmed(&raw["label"]).ok_or(AssetProvenanceError::Invalid("label"))?;
            let format = non_empty_trimmed(&raw["format"])
                .filter(|f| f == SUPPORTED_FORMAT)
                .ok_or(AssetProvenanceError::Invalid("unsupported PCM format"))?;
            let channels = raw["channels"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .filter(|&c| c == STEREO_CHANNELS)
                .ok_or(AssetProvenanceError::Invalid("channels must be 2 (stereo)"))?;
            let source_rate = raw["sourceRate"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .filter(|&r| (8_000..=384_000).contains(&r))
                .ok_or(AssetProvenanceError::Invalid("sourceRate out of bounds"))?;
            let frames = raw["frames"]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .filter(|&f| f > 0)
                .ok_or(AssetProvenanceError::Invalid("frames must be > 0"))?;
            let byte_length = raw["byteLength"]
                .as_u64()
                .and_then(|v| usize::try_from(v).ok())
                .ok_or(AssetProvenanceError::Invalid("byteLength"))?;
            let expected_bytes = frames
                .checked_mul(BYTES_PER_STEREO_FRAME)
                .ok_or(AssetProvenanceError::Invalid("byteLength overflow"))?;
            if byte_length != expected_bytes {
                return Err(AssetProvenanceError::Invalid("byteLength != frames * 8"));
            }
            let pcm_sha256 = raw["pcmSha256"]
                .as_str()
                .filter(|s| is_sha256_hex(s))
                .map(str::to_ascii_lowercase)
                .ok_or(AssetProvenanceError::Invalid("pcmSha256"))?;
            let origin = raw["origin"]
                .as_str()
                .and_then(AssetOrigin::parse)
                .ok_or(AssetProvenanceError::Invalid("origin"))?;
            let license_spdx = non_empty_trimmed(&raw["licenseSpdx"])
                .ok_or(AssetProvenanceError::Invalid("licenseSpdx"))?;
            let rights_holder = non_empty_trimmed(&raw["rightsHolder"])
                .ok_or(AssetProvenanceError::Invalid("rightsHolder"))?;
            let attribution = non_empty_trimmed(&raw["attribution"])
                .ok_or(AssetProvenanceError::Invalid("attribution"))?;
            assets.push(AssetProvenanceEntry {
                node_id,
                label,
                format,
                channels,
                source_rate,
                frames,
                byte_length,
                pcm_sha256,
                origin,
                license_spdx,
                rights_holder,
                attribution,
            });
        }
        Ok(Self {
            package_id,
            package_version,
            package_sha256,
            assets,
        })
    }

    pub fn to_canonical_json(&self) -> Value {
        let assets: Vec<Value> = self
            .assets
            .iter()
            .map(|a| {
                json!({
                    "nodeId": a.node_id,
                    "label": a.label,
                    "format": a.format,
                    "channels": a.channels,
                    "sourceRate": a.source_rate,
                    "frames": a.frames,
                    "byteLength": a.byte_length,
                    "pcmSha256": a.pcm_sha256,
                    "origin": a.origin.as_str(),
                    "licenseSpdx": a.license_spdx,
                    "rightsHolder": a.rights_holder,
                    "attribution": a.attribution,
                })
            })
            .collect();
        json!({
            "format": "manifold.asset-provenance",
            "schemaVersion": 1,
            "packageId": self.package_id,
            "packageVersion": self.package_version,
            "packageSha256": self.package_sha256,
            "assets": assets,
        })
    }

    /// Pre-parse verification of every embedded PCM asset in raw `package_bytes`
    /// against this provenance & rights manifest, enforcing
    /// `max_total_decode_bytes` **before** calling `base64::decode` or
    /// `ProjectPackage::parse_with_registry` (so oversized payloads are refused
    /// prior to PCM allocation, with zero split-brain between hashed bytes and
    /// inspected `state.assets`).
    pub fn verify_package_bytes(
        &self,
        package_bytes: &[u8],
        max_total_decode_bytes: usize,
    ) -> Result<AssetVerificationSummary, AssetProvenanceError> {
        let actual_pkg_sha = sha256_hex(package_bytes);
        if actual_pkg_sha != self.package_sha256 {
            return Err(AssetProvenanceError::PackageDigestMismatch {
                expected: self.package_sha256.clone(),
                actual: actual_pkg_sha,
            });
        }
        let pkg_doc: Value = serde_json::from_slice(package_bytes)
            .map_err(|e| AssetProvenanceError::Json(e.to_string()))?;
        if pkg_doc["format"] != "manifold.package" || pkg_doc["schemaVersion"] != 1 {
            return Err(AssetProvenanceError::Invalid("package format"));
        }
        let actual_id = pkg_doc["packageId"]
            .as_str()
            .ok_or(AssetProvenanceError::Invalid("packageId"))?;
        let actual_version = pkg_doc["packageVersion"]
            .as_str()
            .ok_or(AssetProvenanceError::Invalid("packageVersion"))?;
        if self.package_id != actual_id || self.package_version != actual_version {
            return Err(AssetProvenanceError::PackageIdentityMismatch {
                expected_id: self.package_id.clone(),
                actual_id: actual_id.to_owned(),
                expected_version: self.package_version.clone(),
                actual_version: actual_version.to_owned(),
            });
        }

        let state_doc = pkg_doc
            .get("state")
            .and_then(Value::as_object)
            .ok_or(AssetProvenanceError::Invalid("package state"))?;
        let mut embedded_by_node: BTreeMap<u32, &Value> = BTreeMap::new();
        match state_doc.get("assets") {
            None | Some(Value::Null) => {}
            Some(Value::Array(arr)) => {
                for item in arr {
                    let node_id = item["nodeId"]
                        .as_u64()
                        .and_then(|v| u32::try_from(v).ok())
                        .ok_or(AssetProvenanceError::Invalid("embedded asset nodeId"))?;
                    if embedded_by_node.insert(node_id, item).is_some() {
                        return Err(AssetProvenanceError::Invalid(
                            "duplicate embedded asset nodeId",
                        ));
                    }
                }
            }
            Some(_) => {
                return Err(AssetProvenanceError::Invalid("embedded assets array"));
            }
        }

        // Reject any embedded asset missing from the provenance manifest.
        let declared_nodes: BTreeSet<u32> = self.assets.iter().map(|a| a.node_id).collect();
        for &node_id in embedded_by_node.keys() {
            if !declared_nodes.contains(&node_id) {
                return Err(AssetProvenanceError::UndocumentedAsset { node_id });
            }
        }

        let mut total_decoded_bytes = 0usize;
        for entry in &self.assets {
            let Some(raw) = embedded_by_node.get(&entry.node_id) else {
                return Err(AssetProvenanceError::MissingAsset {
                    node_id: entry.node_id,
                });
            };
            if !matches_exact_u32(&raw["sourceRate"], entry.source_rate) {
                return Err(AssetProvenanceError::MetadataMismatch {
                    node_id: entry.node_id,
                    field: "sourceRate",
                });
            }
            if raw["frames"].as_u64() != Some(entry.frames as u64) {
                return Err(AssetProvenanceError::MetadataMismatch {
                    node_id: entry.node_id,
                    field: "frames",
                });
            }
            if raw["label"].as_str() != Some(entry.label.as_str()) {
                return Err(AssetProvenanceError::MetadataMismatch {
                    node_id: entry.node_id,
                    field: "label",
                });
            }
            let b64 = raw["pcmF32Base64"]
                .as_str()
                .ok_or(AssetProvenanceError::CorruptBase64 {
                    node_id: entry.node_id,
                })?;

            // Bounded decode gate BEFORE allocating the decoded PCM vector.
            let b64_upper = b64.len().div_ceil(4).saturating_mul(3);
            let estimated_bytes = entry.byte_length.max(b64_upper);
            let next_total = total_decoded_bytes.saturating_add(estimated_bytes);
            if next_total > max_total_decode_bytes {
                return Err(AssetProvenanceError::DecodeBudgetExceeded {
                    node_id: entry.node_id,
                    estimated_bytes: next_total,
                    limit_bytes: max_total_decode_bytes,
                });
            }

            let decoded =
                STANDARD
                    .decode(b64)
                    .map_err(|_| AssetProvenanceError::CorruptBase64 {
                        node_id: entry.node_id,
                    })?;
            if decoded.len() != entry.byte_length {
                return Err(AssetProvenanceError::LengthMismatch {
                    node_id: entry.node_id,
                    expected_bytes: entry.byte_length,
                    actual_bytes: decoded.len(),
                });
            }
            for (sample_index, chunk) in decoded.as_chunks::<4>().0.iter().enumerate() {
                if !f32::from_le_bytes(*chunk).is_finite() {
                    return Err(AssetProvenanceError::NonFiniteSample {
                        node_id: entry.node_id,
                        sample_index,
                    });
                }
            }
            let actual_sha = sha256_hex(&decoded);
            if actual_sha != entry.pcm_sha256 {
                return Err(AssetProvenanceError::DigestMismatch {
                    node_id: entry.node_id,
                    expected: entry.pcm_sha256.clone(),
                    actual: actual_sha,
                });
            }
            total_decoded_bytes = total_decoded_bytes.saturating_add(decoded.len());
        }

        Ok(AssetVerificationSummary {
            verified_assets: self.assets.len(),
            total_decoded_bytes,
        })
    }

    /// Convenience check for callers that already hold a parsed `ProjectPackage`,
    /// delegating directly to [`Self::verify_package_bytes`] after checking
    /// identity parity.
    pub fn verify_against_package(
        &self,
        package_bytes: &[u8],
        package: &ProjectPackage,
        max_total_decode_bytes: usize,
    ) -> Result<AssetVerificationSummary, AssetProvenanceError> {
        if self.package_id != package.id || self.package_version != package.version {
            return Err(AssetProvenanceError::PackageIdentityMismatch {
                expected_id: self.package_id.clone(),
                actual_id: package.id.clone(),
                expected_version: self.package_version.clone(),
                actual_version: package.version.clone(),
            });
        }
        self.verify_package_bytes(package_bytes, max_total_decode_bytes)
    }
}

fn matches_exact_u32(val: &Value, expected: u32) -> bool {
    val.as_u64() == Some(u64::from(expected))
        || val
            .as_f64()
            .is_some_and(|r| r.is_finite() && r.fract() == 0.0 && r == f64::from(expected))
}
