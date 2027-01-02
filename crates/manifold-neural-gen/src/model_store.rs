//! Resumable SHA-256 verified local model asset cache.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Immutable descriptor for a downloadable, hash-verified neural model weight file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSpec {
    pub filename: String,
    pub url: String,
    pub expected_bytes: u64,
    pub expected_sha256: String,
}

impl ModelSpec {
    /// Validate that `filename` is a plain single path component and `expected_sha256`
    /// is a valid 64-character lowercase hexadecimal SHA-256 digest.
    pub fn validate(&self) -> Result<(), StoreError> {
        if self.filename.is_empty()
            || self.filename == "."
            || self.filename == ".."
            || self.filename.contains('/')
            || self.filename.contains('\\')
            || self.filename.contains('\0')
        {
            return Err(StoreError::InvalidSpec(format!(
                "unsafe model filename `{}`",
                self.filename
            )));
        }
        if self.expected_sha256.len() != 64
            || !self
                .expected_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(StoreError::InvalidSpec(format!(
                "expected_sha256 must be 64 lowercase hex characters, got `{}`",
                self.expected_sha256
            )));
        }
        Ok(())
    }
}

/// Errors produced by [`ModelAssetStore`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    InvalidSpec(String),
    Io(String),
    SizeMismatch { expected: u64, actual: u64 },
    Sha256Mismatch { expected: String, actual: String },
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSpec(msg) => write!(f, "invalid model spec: {msg}"),
            Self::Io(msg) => write!(f, "model store I/O error: {msg}"),
            Self::SizeMismatch { expected, actual } => {
                write!(
                    f,
                    "model byte size mismatch: expected {expected}, got {actual}"
                )
            }
            Self::Sha256Mismatch { expected, actual } => {
                write!(
                    f,
                    "model SHA-256 mismatch: expected {expected}, got {actual}"
                )
            }
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(err: io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

/// Streaming lowercase 64-hex SHA-256 + exact byte length over `path`.
pub fn sha256_file(path: &Path) -> Result<(u64, String), StoreError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total = total
            .checked_add(n as u64)
            .ok_or_else(|| StoreError::Io("file length overflow".into()))?;
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok((total, hex_lower(&digest)))
}

fn hex_lower(digest: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(digest.len() * 2);
    for &byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

fn verify_path_against_spec(path: &Path, spec: &ModelSpec) -> Result<(), StoreError> {
    let meta = fs::metadata(path)?;
    if meta.len() != spec.expected_bytes {
        return Err(StoreError::SizeMismatch {
            expected: spec.expected_bytes,
            actual: meta.len(),
        });
    }
    let (streamed_bytes, actual_sha256) = sha256_file(path)?;
    if streamed_bytes != spec.expected_bytes {
        return Err(StoreError::SizeMismatch {
            expected: spec.expected_bytes,
            actual: streamed_bytes,
        });
    }
    if actual_sha256 != spec.expected_sha256 {
        return Err(StoreError::Sha256Mismatch {
            expected: spec.expected_sha256.clone(),
            actual: actual_sha256,
        });
    }
    Ok(())
}

/// Directory-backed local model cache verifying byte length and streaming SHA-256.
#[derive(Clone, Debug)]
pub struct ModelAssetStore {
    base_dir: PathBuf,
}

impl ModelAssetStore {
    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        Self {
            base_dir: base_dir.into(),
        }
    }

    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    /// Resolve the canonical cache path for `spec` after rejecting unsafe filenames.
    pub fn path_for(&self, spec: &ModelSpec) -> Result<PathBuf, StoreError> {
        spec.validate()?;
        Ok(self.base_dir.join(&spec.filename))
    }

    /// Verify a cached model file if present.
    ///
    /// - Returns `Ok(None)` if the file does not exist yet.
    /// - Returns `Ok(Some(path))` if exact byte length AND streaming SHA-256 match `spec`.
    /// - Returns `Err(SizeMismatch | Sha256Mismatch)` if a corrupt file exists at the cache path.
    pub fn verify_cached(&self, spec: &ModelSpec) -> Result<Option<PathBuf>, StoreError> {
        let target = self.path_for(spec)?;
        match fs::metadata(&target) {
            Ok(_) => {
                verify_path_against_spec(&target, spec)?;
                Ok(Some(target))
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(StoreError::from(err)),
        }
    }

    /// Verify a downloaded file at `temp_path` (exact byte length AND streaming SHA-256)
    /// and atomically rename it into the cache directory.
    ///
    /// If verification fails, `temp_path` is removed before returning the error.
    pub fn commit_verified_file(
        &self,
        spec: &ModelSpec,
        temp_path: &Path,
    ) -> Result<PathBuf, StoreError> {
        let target = self.path_for(spec)?;
        if let Err(err) = verify_path_against_spec(temp_path, spec) {
            let _ = fs::remove_file(temp_path);
            return Err(err);
        }

        fs::create_dir_all(&self.base_dir)?;
        match fs::rename(temp_path, &target) {
            Ok(()) => Ok(target),
            Err(_) => {
                // Cross-device fallback: copy to a sibling staging file inside `base_dir`,
                // rename atomically onto `target`, and remove `temp_path`.
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                let staging = self.base_dir.join(format!(
                    ".{}.stage-{}-{nanos}",
                    spec.filename,
                    std::process::id()
                ));
                if let Err(copy_err) = fs::copy(temp_path, &staging) {
                    let _ = fs::remove_file(&staging);
                    return Err(StoreError::from(copy_err));
                }
                if let Err(ver_err) = verify_path_against_spec(&staging, spec) {
                    let _ = fs::remove_file(&staging);
                    let _ = fs::remove_file(temp_path);
                    return Err(ver_err);
                }
                if let Err(ren_err) = fs::rename(&staging, &target) {
                    let _ = fs::remove_file(&staging);
                    return Err(StoreError::from(ren_err));
                }
                let _ = fs::remove_file(temp_path);
                Ok(target)
            }
        }
    }
}
