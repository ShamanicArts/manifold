//! Three-tier content-addressed `AssetResolver` port and in-memory pool.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::{DeviceStateError, decode_mfr1, sha256_hex, state::ResourceTarget};

/// Deterministic asset lookup port searched by hosts in tier order.
pub trait AssetResolver {
    fn resolve(&self, digest: &str) -> Option<Arc<[u8]>>;
}

/// Missing-resource policy when resolving state snapshot assets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpenPolicy {
    Strict,
    Recoverable,
}

/// In-memory content-addressed asset pool (Tier 1 session or Tier 2 embedded).
#[derive(Clone, Debug, Default)]
pub struct MemoryAssetResolver {
    assets: BTreeMap<String, Arc<[u8]>>,
}

impl MemoryAssetResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.assets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.assets.is_empty()
    }

    pub fn get(&self, digest: &str) -> Option<&[u8]> {
        self.assets.get(digest).map(Arc::as_ref)
    }

    /// Validate and insert canonical `MFR1` bytes, returning their SHA-256 digest.
    pub fn insert_mfr1_bytes(
        &mut self,
        bytes: impl AsRef<[u8]>,
    ) -> Result<String, DeviceStateError> {
        let bytes = bytes.as_ref();
        decode_mfr1(bytes)?;
        let digest = sha256_hex(bytes);
        self.assets.insert(digest.clone(), Arc::from(bytes));
        Ok(digest)
    }

    /// Insert arbitrary raw bytes under a digest (useful for testing corrupted-tier fallback).
    pub fn insert_raw(&mut self, digest: impl Into<String>, bytes: impl AsRef<[u8]>) {
        self.assets.insert(digest.into(), Arc::from(bytes.as_ref()));
    }

    /// Insert already-verified bytes under their canonical digest.
    pub(crate) fn insert_verified(&mut self, digest: String, bytes: Vec<u8>) {
        self.assets.insert(digest, Arc::from(bytes));
    }
}

impl AssetResolver for MemoryAssetResolver {
    fn resolve(&self, digest: &str) -> Option<Arc<[u8]>> {
        self.assets.get(digest).map(Arc::clone)
    }
}

/// One asset successfully resolved for a resource or retained asset reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedAsset {
    pub digest: String,
    pub bytes: Arc<[u8]>,
    pub target: Option<ResourceTarget>,
}

/// Structured report emitted when an `AssetRef` is missing in every tier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingAssetReport {
    pub target: Option<ResourceTarget>,
    pub digest: String,
    pub hint: Option<String>,
}

/// Result of resolving every liveness-root reference in a snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolutionReport {
    pub resolved: Vec<ResolvedAsset>,
    pub missing: Vec<MissingAssetReport>,
}
