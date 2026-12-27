//! Store-only (`compression_method = 0`) canonical ZIP reader/writer.

use std::collections::{BTreeMap, HashSet};

use super::{DeviceStateError, DeviceStateErrorCode};

const LOCAL_FILE_HEADER_SIG: u32 = 0x0403_4b50;
const CENTRAL_DIRECTORY_SIG: u32 = 0x0201_4b50;
const END_OF_CENTRAL_DIR_SIG: u32 = 0x0605_4b50;
const LOCAL_FILE_HEADER_LEN: usize = 30;
const CENTRAL_DIRECTORY_HEADER_LEN: usize = 46;
const END_OF_CENTRAL_DIR_LEN: usize = 22;
const MAX_ZIP_COMMENT_LEN: usize = 65_535;
const UTF8_FLAG: u16 = 0x0800;
const ENCRYPTED_FLAG: u16 = 0x0001;
const FIXED_MOD_TIME: u16 = 0;
const FIXED_MOD_DATE: u16 = 0x0021;
const VERSION_MADE_BY: u16 = 20;
const VERSION_NEEDED: u16 = 20;

/// Maximum number of entries in a canonical container.
pub const MAX_ENTRIES: usize = 4096;
/// Maximum UTF-8 byte length of an entry path.
pub const MAX_ENTRY_PATH_BYTES: usize = 256;
/// Maximum manifest size (1 MiB).
pub const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
/// Maximum lowered graph size (8 MiB).
pub const MAX_GRAPH_BYTES: usize = 8 * 1024 * 1024;
/// Maximum single asset entry size (256 MiB).
pub const MAX_ASSET_BYTES: usize = 256 * 1024 * 1024;
/// Maximum total container size (512 MiB).
pub const MAX_CONTAINER_BYTES: usize = 512 * 1024 * 1024;

const CRC_TABLE: [u32; 256] = build_crc_table();

const fn build_crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut index = 0;
    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if (value & 1) != 0 {
                0xedb8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

/// Standard IEEE 802.3 CRC-32 used by ZIP.
pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        let slot = ((crc ^ u32::from(byte)) & 0xff) as usize;
        crc = CRC_TABLE[slot] ^ (crc >> 8);
    }
    !crc
}

/// Anything that can supply named byte entries to [`encode_store_zip`].
pub trait ZipEntrySource {
    fn collect_zip_entries(&self) -> Vec<(String, Vec<u8>)>;
}

impl<K: AsRef<str>, V: AsRef<[u8]>> ZipEntrySource for BTreeMap<K, V> {
    fn collect_zip_entries(&self) -> Vec<(String, Vec<u8>)> {
        self.iter()
            .map(|(name, data)| (name.as_ref().to_owned(), data.as_ref().to_vec()))
            .collect()
    }
}

impl<K: AsRef<str>, V: AsRef<[u8]>> ZipEntrySource for Vec<(K, V)> {
    fn collect_zip_entries(&self) -> Vec<(String, Vec<u8>)> {
        self.iter()
            .map(|(name, data)| (name.as_ref().to_owned(), data.as_ref().to_vec()))
            .collect()
    }
}

impl<K: AsRef<str>, V: AsRef<[u8]>> ZipEntrySource for [(K, V)] {
    fn collect_zip_entries(&self) -> Vec<(String, Vec<u8>)> {
        self.iter()
            .map(|(name, data)| (name.as_ref().to_owned(), data.as_ref().to_vec()))
            .collect()
    }
}

impl<K: AsRef<str>, V: AsRef<[u8]>, const N: usize> ZipEntrySource for [(K, V); N] {
    fn collect_zip_entries(&self) -> Vec<(String, Vec<u8>)> {
        self.iter()
            .map(|(name, data)| (name.as_ref().to_owned(), data.as_ref().to_vec()))
            .collect()
    }
}

/// Validate canonical container path hygiene (identical rules in Rust and JS).
pub fn validate_entry_path(path: &str) -> Result<(), DeviceStateError> {
    let invalid = |reason: &str| {
        DeviceStateError::new(
            DeviceStateErrorCode::InvalidEntryPath,
            format!("invalid entry path {path:?}: {reason}"),
        )
    };
    if path.is_empty() {
        return Err(invalid("empty path"));
    }
    if path.len() > MAX_ENTRY_PATH_BYTES {
        return Err(invalid("path exceeds 256 bytes"));
    }
    if path.as_bytes().contains(&0) {
        return Err(invalid("contains NUL byte"));
    }
    if path.contains('\\') {
        return Err(invalid("contains backslash"));
    }
    if path.starts_with('/') {
        return Err(invalid("leading slash"));
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(invalid("Windows drive prefix"));
    }
    if path
        .split('/')
        .any(|segment| segment.is_empty() || segment == "." || segment == "..")
    {
        return Err(invalid("contains empty, `.`, or `..` path segment"));
    }
    Ok(())
}

/// Encode a canonical Store-only ZIP (`method 0`).
///
/// Entries are sorted by UTF-8 path bytes, duplicate paths are refused, and
/// every timestamp is fixed (`time = 0`, `date = 0x0021`).
pub fn encode_store_zip(entries: &dyn ZipEntrySource) -> Result<Vec<u8>, DeviceStateError> {
    let mut normalized = entries.collect_zip_entries();
    for (name, _) in &normalized {
        validate_entry_path(name)?;
    }
    if normalized.len() > MAX_ENTRIES {
        return Err(DeviceStateError::limit(format!(
            "ZIP has {} entries, limit is {MAX_ENTRIES}",
            normalized.len()
        )));
    }
    normalized.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
    for pair in normalized.windows(2) {
        if pair[0].0 == pair[1].0 {
            return Err(DeviceStateError::new(
                DeviceStateErrorCode::DuplicateEntry,
                format!("duplicate ZIP entry {:?}", pair[0].0),
            ));
        }
    }

    let mut total_size = 0usize;
    for (name, data) in &normalized {
        u16::try_from(name.len()).map_err(|_| {
            DeviceStateError::new(
                DeviceStateErrorCode::InvalidEntryPath,
                format!("entry path {name:?} is too long for ZIP"),
            )
        })?;
        if data.len() > MAX_ASSET_BYTES {
            return Err(DeviceStateError::limit(format!(
                "ZIP entry {name:?} exceeds {MAX_ASSET_BYTES} bytes"
            )));
        }
        if data.len() > u32::MAX as usize {
            return Err(DeviceStateError::limit(format!(
                "ZIP entry {name:?} exceeds 32-bit size field"
            )));
        }
        let entry_size = LOCAL_FILE_HEADER_LEN
            .checked_add(name.len())
            .and_then(|size| size.checked_add(data.len()))
            .and_then(|size| size.checked_add(CENTRAL_DIRECTORY_HEADER_LEN))
            .and_then(|size| size.checked_add(name.len()))
            .ok_or_else(|| DeviceStateError::limit("ZIP size overflow"))?;
        total_size = total_size
            .checked_add(entry_size)
            .ok_or_else(|| DeviceStateError::limit("ZIP size overflow"))?;
    }
    total_size = total_size
        .checked_add(END_OF_CENTRAL_DIR_LEN)
        .ok_or_else(|| DeviceStateError::limit("ZIP size overflow"))?;
    if total_size > MAX_CONTAINER_BYTES {
        return Err(DeviceStateError::limit(format!(
            "ZIP container would be {total_size} bytes, limit is {MAX_CONTAINER_BYTES}"
        )));
    }

    let mut out = Vec::with_capacity(total_size);
    let mut offsets = Vec::with_capacity(normalized.len());
    for (name, data) in &normalized {
        let offset = u32::try_from(out.len())
            .map_err(|_| DeviceStateError::limit("ZIP local header offset overflow"))?;
        offsets.push(offset);
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let size = u32::try_from(data.len())
            .map_err(|_| DeviceStateError::limit("ZIP entry size overflow"))?;
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| DeviceStateError::invalid("path too long"))?;

        out.extend_from_slice(&LOCAL_FILE_HEADER_SIG.to_le_bytes());
        out.extend_from_slice(&VERSION_NEEDED.to_le_bytes());
        out.extend_from_slice(&UTF8_FLAG.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&FIXED_MOD_TIME.to_le_bytes());
        out.extend_from_slice(&FIXED_MOD_DATE.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);
    }

    let central_offset = u32::try_from(out.len())
        .map_err(|_| DeviceStateError::limit("ZIP central offset overflow"))?;
    for ((name, data), offset) in normalized.iter().zip(offsets.iter().copied()) {
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let size = u32::try_from(data.len())
            .map_err(|_| DeviceStateError::limit("ZIP entry size overflow"))?;
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| DeviceStateError::invalid("path too long"))?;

        out.extend_from_slice(&CENTRAL_DIRECTORY_SIG.to_le_bytes());
        out.extend_from_slice(&VERSION_MADE_BY.to_le_bytes());
        out.extend_from_slice(&VERSION_NEEDED.to_le_bytes());
        out.extend_from_slice(&UTF8_FLAG.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&FIXED_MOD_TIME.to_le_bytes());
        out.extend_from_slice(&FIXED_MOD_DATE.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(name_bytes);
    }
    let central_size = out
        .len()
        .checked_sub(central_offset as usize)
        .ok_or_else(|| DeviceStateError::invalid("invalid central directory offset"))?;
    let central_size = u32::try_from(central_size)
        .map_err(|_| DeviceStateError::limit("ZIP central size overflow"))?;
    let entry_count = u16::try_from(normalized.len())
        .map_err(|_| DeviceStateError::limit("ZIP entry count overflow"))?;

    out.extend_from_slice(&END_OF_CENTRAL_DIR_SIG.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    if out.len() > MAX_CONTAINER_BYTES {
        return Err(DeviceStateError::limit("ZIP container exceeds size limit"));
    }
    Ok(out)
}

struct CentralEntry {
    name: String,
    crc: u32,
    comp_size: usize,
    local_offset: usize,
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, DeviceStateError> {
    let end = offset
        .checked_add(2)
        .ok_or_else(|| DeviceStateError::invalid("ZIP offset overflow"))?;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| DeviceStateError::invalid("truncated ZIP field"))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, DeviceStateError> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| DeviceStateError::invalid("ZIP offset overflow"))?;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| DeviceStateError::invalid("truncated ZIP field"))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Decode a Store-only canonical ZIP into sorted entries.
///
/// Enforces strict contiguous non-overlapping local entries from offset `0`
/// through `central_offset`, so total decoded payload bytes can never exceed
/// the input archive size (zero zip-bomb / overlapping-entry amplification).
pub fn decode_store_zip(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, DeviceStateError> {
    if bytes.len() > MAX_CONTAINER_BYTES {
        return Err(DeviceStateError::limit(format!(
            "ZIP container is {} bytes, limit is {MAX_CONTAINER_BYTES}",
            bytes.len()
        )));
    }
    if bytes.len() < END_OF_CENTRAL_DIR_LEN {
        return Err(DeviceStateError::invalid("archive too short for EOCD"));
    }

    let search_start = bytes
        .len()
        .saturating_sub(END_OF_CENTRAL_DIR_LEN + MAX_ZIP_COMMENT_LEN);
    let mut eocd_pos = None;
    let last_pos = bytes.len() - END_OF_CENTRAL_DIR_LEN;
    for pos in (search_start..=last_pos).rev() {
        if read_u32(bytes, pos)? == END_OF_CENTRAL_DIR_SIG {
            let comment_len = usize::from(read_u16(bytes, pos + 20)?);
            if pos + END_OF_CENTRAL_DIR_LEN + comment_len == bytes.len() {
                eocd_pos = Some(pos);
                break;
            }
        }
    }
    let eocd_pos = eocd_pos.ok_or_else(|| DeviceStateError::invalid("missing ZIP EOCD"))?;

    let disk_number = read_u16(bytes, eocd_pos + 4)?;
    let central_disk = read_u16(bytes, eocd_pos + 6)?;
    let entries_on_disk = usize::from(read_u16(bytes, eocd_pos + 8)?);
    let total_entries = usize::from(read_u16(bytes, eocd_pos + 10)?);
    let central_size = read_u32(bytes, eocd_pos + 12)? as usize;
    let central_offset = read_u32(bytes, eocd_pos + 16)? as usize;
    if disk_number != 0 || central_disk != 0 || entries_on_disk != total_entries {
        return Err(DeviceStateError::invalid(
            "multi-disk ZIP archives are not supported",
        ));
    }
    if total_entries > MAX_ENTRIES {
        return Err(DeviceStateError::limit(format!(
            "ZIP has {total_entries} entries, limit is {MAX_ENTRIES}"
        )));
    }
    let central_end = central_offset
        .checked_add(central_size)
        .ok_or_else(|| DeviceStateError::invalid("ZIP central directory overflow"))?;
    if central_offset > eocd_pos || central_end != eocd_pos {
        return Err(DeviceStateError::invalid(
            "ZIP central directory does not end at EOCD",
        ));
    }

    let mut central = Vec::with_capacity(total_entries);
    let mut seen_names = HashSet::with_capacity(total_entries);
    let mut cursor = central_offset;
    for _ in 0..total_entries {
        let header_end = cursor
            .checked_add(CENTRAL_DIRECTORY_HEADER_LEN)
            .ok_or_else(|| DeviceStateError::invalid("ZIP central header overflow"))?;
        if header_end > central_end {
            return Err(DeviceStateError::invalid("truncated ZIP central directory"));
        }
        if read_u32(bytes, cursor)? != CENTRAL_DIRECTORY_SIG {
            return Err(DeviceStateError::invalid(
                "bad ZIP central directory signature",
            ));
        }
        let flags = read_u16(bytes, cursor + 8)?;
        let method = read_u16(bytes, cursor + 10)?;
        let crc = read_u32(bytes, cursor + 16)?;
        let comp_size = read_u32(bytes, cursor + 20)? as usize;
        let uncomp_size = read_u32(bytes, cursor + 24)? as usize;
        let name_len = usize::from(read_u16(bytes, cursor + 28)?);
        let extra_len = usize::from(read_u16(bytes, cursor + 30)?);
        let comment_len = usize::from(read_u16(bytes, cursor + 32)?);
        let local_offset = read_u32(bytes, cursor + 42)? as usize;

        let name_start = header_end;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or_else(|| DeviceStateError::invalid("ZIP name offset overflow"))?;
        let next_cursor = name_end
            .checked_add(extra_len)
            .and_then(|value| value.checked_add(comment_len))
            .ok_or_else(|| DeviceStateError::invalid("ZIP central entry overflow"))?;
        if next_cursor > central_end {
            return Err(DeviceStateError::invalid("truncated ZIP central entry"));
        }
        let name_bytes = &bytes[name_start..name_end];
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| {
                DeviceStateError::new(
                    DeviceStateErrorCode::InvalidEntryPath,
                    "ZIP entry path is not valid UTF-8",
                )
            })?
            .to_owned();
        if method != 0 {
            return Err(DeviceStateError::new(
                DeviceStateErrorCode::UnsupportedCompression,
                format!("entry {name:?} uses compression method {method}"),
            ));
        }
        if (flags & ENCRYPTED_FLAG) != 0 {
            return Err(DeviceStateError::invalid(format!(
                "encrypted ZIP entry {name:?} is not supported"
            )));
        }
        validate_entry_path(&name)?;
        if !seen_names.insert(name.clone()) {
            return Err(DeviceStateError::new(
                DeviceStateErrorCode::DuplicateEntry,
                format!("duplicate ZIP entry {name:?}"),
            ));
        }
        if comp_size != uncomp_size {
            return Err(DeviceStateError::invalid(format!(
                "store-only entry {name:?} has mismatched compressed and uncompressed sizes"
            )));
        }
        if comp_size > MAX_ASSET_BYTES {
            return Err(DeviceStateError::limit(format!(
                "ZIP entry {name:?} exceeds {MAX_ASSET_BYTES} bytes"
            )));
        }
        central.push(CentralEntry {
            name,
            crc,
            comp_size,
            local_offset,
        });
        cursor = next_cursor;
    }
    if cursor != central_end {
        return Err(DeviceStateError::invalid(
            "ZIP central directory has trailing bytes",
        ));
    }
    for pair in central.windows(2) {
        if pair[0].name.as_bytes() > pair[1].name.as_bytes() {
            return Err(DeviceStateError::invalid(
                "ZIP central directory is not lexicographically sorted",
            ));
        }
    }

    let mut entries = BTreeMap::new();
    let mut expected_offset = 0usize;
    for entry in central {
        if entry.local_offset != expected_offset {
            return Err(DeviceStateError::invalid(format!(
                "ZIP entry {:?} local offset {} is non-contiguous/overlapping (expected {expected_offset})",
                entry.name, entry.local_offset
            )));
        }
        let header_end = entry
            .local_offset
            .checked_add(LOCAL_FILE_HEADER_LEN)
            .ok_or_else(|| DeviceStateError::invalid("ZIP local header offset overflow"))?;
        if header_end > central_offset {
            return Err(DeviceStateError::invalid("ZIP local header out of bounds"));
        }
        if read_u32(bytes, entry.local_offset)? != LOCAL_FILE_HEADER_SIG {
            return Err(DeviceStateError::invalid(
                "bad ZIP local file header signature",
            ));
        }
        let local_flags = read_u16(bytes, entry.local_offset + 6)?;
        let local_method = read_u16(bytes, entry.local_offset + 8)?;
        if local_method != 0 {
            return Err(DeviceStateError::new(
                DeviceStateErrorCode::UnsupportedCompression,
                format!(
                    "entry {:?} uses local compression method {local_method}",
                    entry.name
                ),
            ));
        }
        if (local_flags & ENCRYPTED_FLAG) != 0 {
            return Err(DeviceStateError::invalid(format!(
                "encrypted ZIP entry {:?} is not supported",
                entry.name
            )));
        }
        let local_crc = read_u32(bytes, entry.local_offset + 14)?;
        let local_comp_size = read_u32(bytes, entry.local_offset + 18)? as usize;
        let local_uncomp_size = read_u32(bytes, entry.local_offset + 22)? as usize;
        let local_name_len = usize::from(read_u16(bytes, entry.local_offset + 26)?);
        let local_extra_len = usize::from(read_u16(bytes, entry.local_offset + 28)?);
        if local_comp_size != entry.comp_size
            || local_uncomp_size != entry.comp_size
            || local_crc != entry.crc
        {
            return Err(DeviceStateError::invalid(format!(
                "local header mismatch for entry {:?}",
                entry.name
            )));
        }
        let local_name_start = header_end;
        let local_name_end = local_name_start
            .checked_add(local_name_len)
            .ok_or_else(|| DeviceStateError::invalid("ZIP local name overflow"))?;
        let data_start = local_name_end
            .checked_add(local_extra_len)
            .ok_or_else(|| DeviceStateError::invalid("ZIP local extra overflow"))?;
        let data_end = data_start
            .checked_add(entry.comp_size)
            .ok_or_else(|| DeviceStateError::invalid("ZIP local data overflow"))?;
        if data_end > central_offset || data_end > bytes.len() {
            return Err(DeviceStateError::invalid(format!(
                "local data for entry {:?} is out of bounds",
                entry.name
            )));
        }
        let local_name = bytes
            .get(local_name_start..local_name_end)
            .ok_or_else(|| DeviceStateError::invalid("truncated local entry name"))?;
        if local_name != entry.name.as_bytes() {
            return Err(DeviceStateError::invalid(format!(
                "local entry name does not match central directory for {:?}",
                entry.name
            )));
        }
        let data = &bytes[data_start..data_end];
        if crc32(data) != entry.crc {
            return Err(DeviceStateError::new(
                DeviceStateErrorCode::DigestMismatch,
                format!("CRC-32 mismatch for ZIP entry {:?}", entry.name),
            ));
        }
        expected_offset = data_end;
        entries.insert(entry.name, data.to_vec());
    }
    if expected_offset != central_offset {
        return Err(DeviceStateError::invalid(format!(
            "ZIP local entries end at {expected_offset}, expected central directory at {central_offset}"
        )));
    }
    Ok(entries)
}
