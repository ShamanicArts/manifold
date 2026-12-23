//! Companion editable-source preservation sidecar proposal (`#55`).
//!
//! Strictly additive beside canonical `manifold.package` v1 (leaves the strict
//! v1 reader untouched). Preserves an authored, editable original separately
//! from its generated runnable package with distinct identities, lossless UTF-8
//! byte preservation (comments, Unicode, unbuildable drafts), explicit dialect /
//! revision / build-relationship metadata, and strictly zero execution on open.

use serde_json::{Value, json};

use crate::deterministic_replay::sha256_hex;
use crate::package::ProjectPackage;

/// Maximum editable-source sidecar size accepted by default (`16 MiB`, matching
/// `psychoscript`'s `MAX_SOURCE_BYTES` limit).
pub const MAX_SOURCE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceDialect {
    ManifoldJsEsm,
    ManifoldTsEsm,
    ManifoldBlood,
}

impl SourceDialect {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "manifold-js-esm" => Some(Self::ManifoldJsEsm),
            "manifold-ts-esm" => Some(Self::ManifoldTsEsm),
            "manifold-blood" => Some(Self::ManifoldBlood),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ManifoldJsEsm => "manifold-js-esm",
            Self::ManifoldTsEsm => "manifold-ts-esm",
            Self::ManifoldBlood => "manifold-blood",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildStatus {
    Built,
    UnbuildableDraft,
}

impl BuildStatus {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "built" => Some(Self::Built),
            "unbuildable-draft" => Some(Self::UnbuildableDraft),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Built => "built",
            Self::UnbuildableDraft => "unbuildable-draft",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildRelationship {
    pub generated_package_id: String,
    pub generated_package_version: String,
    pub generated_package_sha256: String,
    pub generated_bundle_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditableSourceEnvelope {
    pub source_id: String,
    pub source_revision: String,
    pub dialect: SourceDialect,
    pub encoding: String,
    pub build_status: BuildStatus,
    pub source_text: String,
    pub source_sha256: String,
    pub build_relationship: BuildRelationship,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditableSourceError {
    Json(String),
    Invalid(&'static str),
    SourceTooLarge {
        bytes: usize,
        limit: usize,
    },
    UnsupportedSchemaVersion(u64),
    SourceIdentityCollidesWithPackage(String),
    DigestMismatch {
        expected: String,
        actual: String,
    },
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
    BundleDigestMismatch {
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

fn valid_label(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':'))
        })
        .map(str::to_owned)
}

impl EditableSourceEnvelope {
    /// Parse and cryptographically verify an editable-source sidecar WITHOUT
    /// executing, transpiling, or parsing `sourceText` as code, bounded by
    /// [`MAX_SOURCE_BYTES`].
    pub fn parse(bytes: &[u8]) -> Result<Self, EditableSourceError> {
        Self::parse_with_max_bytes(bytes, MAX_SOURCE_BYTES)
    }

    /// Parse and cryptographically verify an editable-source sidecar with an
    /// explicit byte ceiling enforced BEFORE JSON decoding or hashing.
    pub fn parse_with_max_bytes(
        bytes: &[u8],
        max_bytes: usize,
    ) -> Result<Self, EditableSourceError> {
        if bytes.len() > max_bytes {
            return Err(EditableSourceError::SourceTooLarge {
                bytes: bytes.len(),
                limit: max_bytes,
            });
        }
        let doc: Value =
            serde_json::from_slice(bytes).map_err(|e| EditableSourceError::Json(e.to_string()))?;
        if let Some(v) = doc.get("schemaVersion").and_then(Value::as_u64)
            && v != 1
        {
            return Err(EditableSourceError::UnsupportedSchemaVersion(v));
        }
        if !exact_keys(
            &doc,
            &[
                "format",
                "schemaVersion",
                "sourceId",
                "sourceRevision",
                "dialect",
                "encoding",
                "buildStatus",
                "sourceText",
                "sourceSha256",
                "buildRelationship",
            ],
        ) || doc["format"] != "manifold.editable-source"
            || doc["schemaVersion"] != 1
        {
            return Err(EditableSourceError::Invalid("envelope format"));
        }
        let source_id =
            valid_label(&doc["sourceId"]).ok_or(EditableSourceError::Invalid("sourceId"))?;
        let source_revision = valid_label(&doc["sourceRevision"])
            .ok_or(EditableSourceError::Invalid("sourceRevision"))?;
        let dialect = doc["dialect"]
            .as_str()
            .and_then(SourceDialect::parse)
            .ok_or(EditableSourceError::Invalid("dialect"))?;
        let encoding = doc["encoding"]
            .as_str()
            .filter(|e| *e == "utf-8")
            .ok_or(EditableSourceError::Invalid("encoding"))?
            .to_owned();
        let build_status = doc["buildStatus"]
            .as_str()
            .and_then(BuildStatus::parse)
            .ok_or(EditableSourceError::Invalid("buildStatus"))?;
        let source_text = doc["sourceText"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(EditableSourceError::Invalid("sourceText"))?
            .to_owned();
        if source_text.len() > max_bytes {
            return Err(EditableSourceError::SourceTooLarge {
                bytes: source_text.len(),
                limit: max_bytes,
            });
        }
        let expected_sha = doc["sourceSha256"]
            .as_str()
            .filter(|s| is_sha256_hex(s))
            .map(str::to_ascii_lowercase)
            .ok_or(EditableSourceError::Invalid("sourceSha256"))?;
        let actual_sha = sha256_hex(source_text.as_bytes());
        if actual_sha != expected_sha {
            return Err(EditableSourceError::DigestMismatch {
                expected: expected_sha,
                actual: actual_sha,
            });
        }

        let rel = &doc["buildRelationship"];
        if !exact_keys(
            rel,
            &[
                "generatedPackageId",
                "generatedPackageVersion",
                "generatedPackageSha256",
                "generatedBundleSha256",
            ],
        ) {
            return Err(EditableSourceError::Invalid("buildRelationship keys"));
        }
        let generated_package_id = valid_label(&rel["generatedPackageId"])
            .ok_or(EditableSourceError::Invalid("generatedPackageId"))?;
        let generated_package_version = valid_label(&rel["generatedPackageVersion"])
            .ok_or(EditableSourceError::Invalid("generatedPackageVersion"))?;
        let generated_package_sha256 = rel["generatedPackageSha256"]
            .as_str()
            .filter(|s| is_sha256_hex(s))
            .map(str::to_ascii_lowercase)
            .ok_or(EditableSourceError::Invalid("generatedPackageSha256"))?;
        let generated_bundle_sha256 = rel["generatedBundleSha256"]
            .as_str()
            .filter(|s| is_sha256_hex(s))
            .map(str::to_ascii_lowercase)
            .ok_or(EditableSourceError::Invalid("generatedBundleSha256"))?;

        // Editable original and generated output MUST keep separate identities.
        if source_id == generated_package_id {
            return Err(EditableSourceError::SourceIdentityCollidesWithPackage(
                source_id,
            ));
        }

        Ok(Self {
            source_id,
            source_revision,
            dialect,
            encoding,
            build_status,
            source_text,
            source_sha256: actual_sha,
            build_relationship: BuildRelationship {
                generated_package_id,
                generated_package_version,
                generated_package_sha256,
                generated_bundle_sha256,
            },
        })
    }

    pub fn to_canonical_json(&self) -> Value {
        json!({
            "format": "manifold.editable-source",
            "schemaVersion": 1,
            "sourceId": self.source_id,
            "sourceRevision": self.source_revision,
            "dialect": self.dialect.as_str(),
            "encoding": self.encoding,
            "buildStatus": self.build_status.as_str(),
            "sourceText": self.source_text,
            "sourceSha256": self.source_sha256,
            "buildRelationship": {
                "generatedPackageId": self.build_relationship.generated_package_id,
                "generatedPackageVersion": self.build_relationship.generated_package_version,
                "generatedPackageSha256": self.build_relationship.generated_package_sha256,
                "generatedBundleSha256": self.build_relationship.generated_bundle_sha256,
            }
        })
    }

    /// Verify that this editable source sidecar's build relationship matches
    /// the paired generated `manifold.package` v1 artifact without executing
    /// `sourceText`.
    pub fn verify_relationship(
        &self,
        package_bytes: &[u8],
        package: &ProjectPackage,
    ) -> Result<(), EditableSourceError> {
        if self.build_relationship.generated_package_id != package.id
            || self.build_relationship.generated_package_version != package.version
        {
            return Err(EditableSourceError::PackageIdentityMismatch {
                expected_id: self.build_relationship.generated_package_id.clone(),
                actual_id: package.id.clone(),
                expected_version: self.build_relationship.generated_package_version.clone(),
                actual_version: package.version.clone(),
            });
        }
        let actual_pkg_sha = sha256_hex(package_bytes);
        if actual_pkg_sha != self.build_relationship.generated_package_sha256 {
            return Err(EditableSourceError::PackageDigestMismatch {
                expected: self.build_relationship.generated_package_sha256.clone(),
                actual: actual_pkg_sha,
            });
        }
        if package.bundle_sha256 != self.build_relationship.generated_bundle_sha256 {
            return Err(EditableSourceError::BundleDigestMismatch {
                expected: self.build_relationship.generated_bundle_sha256.clone(),
                actual: package.bundle_sha256.clone(),
            });
        }
        Ok(())
    }
}
