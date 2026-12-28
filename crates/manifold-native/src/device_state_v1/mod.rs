//! Layer 1 (`device-and-state-v1`) core contract: canonical Store-only ZIP
//! containers, content-addressed `MFR1` assets, `DeviceContainer`, and
//! `StateSnapshot` persistence with three-tier asset resolution.

pub mod container;
pub mod live;
pub mod mfr1;
pub mod placeholder;
pub mod resolver;
pub mod state;
pub mod zip;

pub use container::{
    DeviceContainer, DeviceIo, DeviceKind, DeviceManifest, DeviceSource, RequiredPack,
};
pub use live::{
    LiveDeviceAudio, LiveDeviceControl, StagedStateReport, live_device_pair,
    prepare_staged_processor,
};
pub use mfr1::{
    EncodedMfr1, MAX_META_FLOATS, MAX_RESOURCE_STAGING_FLOATS, MFR1_HEADER_LEN, MFR1_VERSION,
    Mfr1Resource, decode_mfr1, encode_mfr1,
};
pub use placeholder::PlaceholderNode;
pub use resolver::{
    AssetResolver, MemoryAssetResolver, MissingAssetReport, OpenPolicy, ResolutionReport,
    ResolvedAsset,
};
pub use state::{
    AssetRef, InlineAsset, ModRoute, ResourceBinding, ResourceTarget, StateSnapshot,
    collect_liveness_digests,
};
pub use zip::{
    MAX_ASSET_BYTES, MAX_CONTAINER_BYTES, MAX_ENTRIES, MAX_ENTRY_PATH_BYTES, MAX_GRAPH_BYTES,
    MAX_MANIFEST_BYTES, ZipEntrySource, decode_store_zip, encode_store_zip, validate_entry_path,
};

use serde_json::Value;
use sha2::{Digest, Sha256};

/// Canonical structured refusal codes for Layer 1 (`device-and-state-v1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeviceStateErrorCode {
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
}

impl DeviceStateErrorCode {
    /// Canonical uppercase wire string shared across JS and Rust.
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
        }
    }
}

impl std::fmt::Display for DeviceStateErrorCode {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.as_str())
    }
}

/// Structured Layer 1 error carrying the canonical code, detail message, and
/// optional full missing-asset list (populated on strict `MissingAsset`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceStateError {
    code: DeviceStateErrorCode,
    message: String,
    missing_assets: Vec<MissingAssetReport>,
}

impl DeviceStateError {
    pub fn new(code: DeviceStateErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            missing_assets: Vec::new(),
        }
    }

    pub fn missing_assets_error(
        message: impl Into<String>,
        missing_assets: Vec<MissingAssetReport>,
    ) -> Self {
        Self {
            code: DeviceStateErrorCode::MissingAsset,
            message: message.into(),
            missing_assets,
        }
    }

    pub fn code(&self) -> DeviceStateErrorCode {
        self.code
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn missing_assets(&self) -> &[MissingAssetReport] {
        &self.missing_assets
    }

    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::new(DeviceStateErrorCode::InvalidFormat, message)
    }

    pub(crate) fn limit(message: impl Into<String>) -> Self {
        Self::new(DeviceStateErrorCode::LimitExceeded, message)
    }
}

impl std::fmt::Display for DeviceStateError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for DeviceStateError {}

impl From<std::io::Error> for DeviceStateError {
    fn from(error: std::io::Error) -> Self {
        Self::new(DeviceStateErrorCode::Io, error.to_string())
    }
}

/// Lowercase hex encoding of arbitrary bytes.
pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Lowercase 64-character hex SHA-256 over `bytes`.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex_encode(&digest)
}

/// Whether `value` is a canonical lowercase 64-character SHA-256 hex string.
pub(crate) fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Parse a JSON integer or exact whole-number finite float in `0..=u32::MAX`.
pub(crate) fn json_as_u32(value: &Value) -> Option<u32> {
    if let Some(integer) = value.as_u64() {
        return u32::try_from(integer).ok();
    }
    let float = value.as_f64()?;
    if float.is_finite() && float >= 0.0 && float.fract() == 0.0 && float <= f64::from(u32::MAX) {
        Some(float as u32)
    } else {
        None
    }
}

/// Parse a JSON integer or exact whole-number finite float in `0..=2^53-1` (JS safe integer).
pub(crate) fn json_as_u64(value: &Value) -> Option<u64> {
    const MAX_SAFE_INT_U64: u64 = 9_007_199_254_740_991;
    const MAX_SAFE_INT_F64: f64 = 9_007_199_254_740_991.0;
    if let Some(integer) = value.as_u64() {
        return (integer <= MAX_SAFE_INT_U64).then_some(integer);
    }
    let float = value.as_f64()?;
    if float.is_finite() && float >= 0.0 && float.fract() == 0.0 && float <= MAX_SAFE_INT_F64 {
        Some(float as u64)
    } else {
        None
    }
}

/// Format a finite `f64` identically to ECMAScript `Number::toString` / `JSON.stringify`
/// (RFC 8785 JCS): `-0.0` becomes `0`, whole numbers in exact range omit `.0`, and
/// scientific notation uses `e+`/`e-` with JS exponent cutoffs (`< 1e-6` or `>= 1e21`).
pub(crate) fn format_canonical_f64(value: f64) -> Result<String, DeviceStateError> {
    if !value.is_finite() {
        return Err(DeviceStateError::new(
            DeviceStateErrorCode::NonFiniteData,
            "cannot serialize non-finite JSON number",
        ));
    }
    let value = if value == 0.0 { 0.0 } else { value };
    let abs = value.abs();
    if abs == 0.0 {
        return Ok("0".to_owned());
    }
    if abs < 1e-6 || abs >= 1e21 {
        let raw = format!("{value:e}");
        if let Some((mantissa, exponent)) = raw.split_once('e') {
            let exp: i32 = exponent.parse().unwrap_or(0);
            let sign = if exp >= 0 { "+" } else { "" };
            return Ok(format!("{mantissa}e{sign}{exp}"));
        }
        return Ok(raw);
    }
    // Rust's Display for f64 produces shortest round-trip decimal without trailing `.0`
    // for whole numbers in [1e-6, 1e21) (e.g. 1450.0 -> "1450", 0.5 -> "0.5").
    let text = format!("{value}");
    if !text.contains('e') && !text.contains('E') {
        return Ok(text);
    }
    // Expand any unexpected scientific form inside [1e-6, 1e21) to plain decimal.
    let (sign, rest) = if let Some(stripped) = text.strip_prefix('-') {
        ("-", stripped)
    } else {
        ("", text.as_str())
    };
    let (mantissa, exp_str) = rest
        .split_once('e')
        .or_else(|| rest.split_once('E'))
        .unwrap_or((rest, "0"));
    let exp: isize = exp_str.parse().unwrap_or(0);
    let (int_part, frac_part) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{int_part}{frac_part}");
    let decimal_pos = int_part.len() as isize + exp;
    let expanded = if decimal_pos <= 0 {
        let zeros = "0".repeat((-decimal_pos) as usize);
        format!("{sign}0.{zeros}{digits}")
    } else if (decimal_pos as usize) >= digits.len() {
        let zeros = "0".repeat(decimal_pos as usize - digits.len());
        format!("{sign}{digits}{zeros}")
    } else {
        let split = decimal_pos as usize;
        format!("{sign}{}.{}", &digits[..split], &digits[split..])
    };
    Ok(expanded)
}

/// Write a `serde_json::Value` as canonical pretty-printed JSON (2-space indent,
/// object keys sorted recursively by UTF-8 bytes, ECMAScript number formatting,
/// `-0.0` canonicalized to `0`).
pub(crate) fn write_canonical_json_pretty(
    value: &Value,
    indent: usize,
    out: &mut String,
) -> Result<(), DeviceStateError> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(num) => {
            if let Some(integer) = num.as_i64() {
                out.push_str(&integer.to_string());
            } else if let Some(unsigned) = num.as_u64() {
                out.push_str(&unsigned.to_string());
            } else if let Some(float) = num.as_f64() {
                out.push_str(&format_canonical_f64(float)?);
            } else {
                return Err(DeviceStateError::new(
                    DeviceStateErrorCode::NonFiniteData,
                    "unsupported non-finite JSON number",
                ));
            }
        }
        Value::String(text) => {
            let escaped = serde_json::to_string(text).map_err(|error| {
                DeviceStateError::invalid(format!("failed to serialize string: {error}"))
            })?;
            out.push_str(&escaped);
        }
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
            } else {
                out.push_str("[\n");
                let child_indent = indent + 2;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push_str(",\n");
                    }
                    for _ in 0..child_indent {
                        out.push(' ');
                    }
                    write_canonical_json_pretty(item, child_indent, out)?;
                }
                out.push('\n');
                for _ in 0..indent {
                    out.push(' ');
                }
                out.push(']');
            }
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
            } else {
                let mut entries: Vec<(&String, &Value)> = map.iter().collect();
                entries.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
                out.push_str("{\n");
                let child_indent = indent + 2;
                for (index, (key, child)) in entries.into_iter().enumerate() {
                    if index > 0 {
                        out.push_str(",\n");
                    }
                    for _ in 0..child_indent {
                        out.push(' ');
                    }
                    let escaped_key = serde_json::to_string(key).map_err(|error| {
                        DeviceStateError::invalid(format!("failed to serialize key: {error}"))
                    })?;
                    out.push_str(&escaped_key);
                    out.push_str(": ");
                    write_canonical_json_pretty(child, child_indent, out)?;
                }
                out.push('\n');
                for _ in 0..indent {
                    out.push(' ');
                }
                out.push('}');
            }
        }
    }
    Ok(())
}

/// Serialize a `serde_json::Value` to canonical pretty-printed JSON + trailing `\n`.
pub(crate) fn to_canonical_json_string(value: &Value) -> Result<String, DeviceStateError> {
    let mut out = String::new();
    write_canonical_json_pretty(value, 0, &mut out)?;
    out.push('\n');
    Ok(out)
}
