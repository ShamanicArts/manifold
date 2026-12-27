//! Canonical `MFR1` binary resource framing and content digest.

use super::{DeviceStateError, DeviceStateErrorCode, sha256_hex};

pub const MFR1_MAGIC: &[u8; 4] = b"MFR1";
pub const MFR1_VERSION: u16 = 1;
pub const MFR1_HEADER_LEN: usize = 24;
/// Maximum number of `f32` metadata entries in an `MFR1` frame.
pub const MAX_META_FLOATS: usize = 256;
/// Maximum combined `meta + data` float count (10 min 48 kHz stereo + 1024 metadata).
pub const MAX_RESOURCE_STAGING_FLOATS: usize = 57_601_024;

/// Decoded logical contents of an `MFR1` resource.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mfr1Resource {
    pub kind: u32,
    pub meta: Vec<f32>,
    pub data: Vec<f32>,
}

/// Canonical encoded `MFR1` bytes plus their lowercase SHA-256 digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedMfr1 {
    pub bytes: Vec<u8>,
    pub digest: String,
}

impl EncodedMfr1 {
    /// Lowercase 64-character hex SHA-256 over the exact `MFR1` bytes.
    pub fn sha256_hex(&self) -> &str {
        &self.digest
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

fn canonicalize_f32(value: f32) -> Result<f32, DeviceStateError> {
    if !value.is_finite() {
        return Err(DeviceStateError::new(
            DeviceStateErrorCode::NonFiniteData,
            "MFR1 resource contains a non-finite float",
        ));
    }
    if value == 0.0 {
        // Canonicalize -0.0 to +0.0.
        Ok(0.0)
    } else {
        Ok(value)
    }
}

/// Encode `resource` into the canonical `MFR1` frame.
pub fn encode_mfr1(resource: &Mfr1Resource) -> Result<EncodedMfr1, DeviceStateError> {
    if resource.meta.len() > MAX_META_FLOATS {
        return Err(DeviceStateError::limit(format!(
            "MFR1 meta has {} floats, limit is {MAX_META_FLOATS}",
            resource.meta.len()
        )));
    }
    let total_floats = resource
        .meta
        .len()
        .checked_add(resource.data.len())
        .ok_or_else(|| DeviceStateError::limit("MFR1 float count overflow"))?;
    if total_floats > MAX_RESOURCE_STAGING_FLOATS {
        return Err(DeviceStateError::limit(format!(
            "MFR1 has {total_floats} floats, limit is {MAX_RESOURCE_STAGING_FLOATS}"
        )));
    }
    let meta_len = u32::try_from(resource.meta.len())
        .map_err(|_| DeviceStateError::limit("MFR1 meta length overflow"))?;
    let data_len = u32::try_from(resource.data.len())
        .map_err(|_| DeviceStateError::limit("MFR1 data length overflow"))?;
    let byte_len = MFR1_HEADER_LEN
        .checked_add(
            total_floats
                .checked_mul(4)
                .ok_or_else(|| DeviceStateError::limit("MFR1 byte length overflow"))?,
        )
        .ok_or_else(|| DeviceStateError::limit("MFR1 byte length overflow"))?;

    let mut bytes = Vec::with_capacity(byte_len);
    bytes.extend_from_slice(MFR1_MAGIC);
    bytes.extend_from_slice(&MFR1_VERSION.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&resource.kind.to_le_bytes());
    bytes.extend_from_slice(&meta_len.to_le_bytes());
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    for value in resource.meta.iter().chain(resource.data.iter()) {
        let canonical = canonicalize_f32(*value)?;
        bytes.extend_from_slice(&canonical.to_le_bytes());
    }
    let digest = sha256_hex(&bytes);
    Ok(EncodedMfr1 { bytes, digest })
}

/// Decode and validate a canonical `MFR1` frame.
pub fn decode_mfr1(bytes: &[u8]) -> Result<Mfr1Resource, DeviceStateError> {
    if bytes.len() < MFR1_HEADER_LEN {
        return Err(DeviceStateError::invalid(
            "MFR1 frame is shorter than header",
        ));
    }
    if &bytes[0..4] != MFR1_MAGIC {
        return Err(DeviceStateError::invalid("invalid MFR1 magic"));
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != MFR1_VERSION {
        return Err(DeviceStateError::invalid(format!(
            "unsupported MFR1 version {version}"
        )));
    }
    let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
    if flags != 0 {
        return Err(DeviceStateError::invalid(format!(
            "unsupported MFR1 flags {flags}"
        )));
    }
    let kind = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let meta_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let data_len = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) as usize;
    let reserved = u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if reserved != 0 {
        return Err(DeviceStateError::invalid("non-zero MFR1 reserved field"));
    }
    if meta_len > MAX_META_FLOATS {
        return Err(DeviceStateError::limit(format!(
            "MFR1 meta has {meta_len} floats, limit is {MAX_META_FLOATS}"
        )));
    }
    let total_floats = meta_len
        .checked_add(data_len)
        .ok_or_else(|| DeviceStateError::limit("MFR1 float count overflow"))?;
    if total_floats > MAX_RESOURCE_STAGING_FLOATS {
        return Err(DeviceStateError::limit(format!(
            "MFR1 has {total_floats} floats, limit is {MAX_RESOURCE_STAGING_FLOATS}"
        )));
    }
    let expected_len = MFR1_HEADER_LEN
        .checked_add(
            total_floats
                .checked_mul(4)
                .ok_or_else(|| DeviceStateError::limit("MFR1 byte length overflow"))?,
        )
        .ok_or_else(|| DeviceStateError::limit("MFR1 byte length overflow"))?;
    if bytes.len() != expected_len {
        return Err(DeviceStateError::invalid(format!(
            "MFR1 frame is {} bytes, expected {expected_len}",
            bytes.len()
        )));
    }

    let mut values = Vec::with_capacity(total_floats);
    for chunk in bytes[MFR1_HEADER_LEN..].as_chunks::<4>().0 {
        let value = f32::from_le_bytes(*chunk);
        values.push(canonicalize_f32(value)?);
    }
    let data = values.split_off(meta_len);
    Ok(Mfr1Resource {
        kind,
        meta: values,
        data,
    })
}
