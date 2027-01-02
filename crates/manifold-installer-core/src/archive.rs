//! Pure-Rust archive utilities (ZIP extraction/creation, USTAR `.tar.gz`
//! emission, and SHA-256 verification) using only `flate2` and `sha2`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};

use flate2::read::DeflateDecoder;
use flate2::write::{DeflateEncoder, GzEncoder};
use flate2::{Compression, Crc};
use sha2::{Digest, Sha256};

use crate::model::InstallerError;

const ZIP_LOCAL_HEADER_SIG: u32 = 0x0403_4b50;
const ZIP_CENTRAL_HEADER_SIG: u32 = 0x0201_4b50;
const ZIP_EOCD_SIG: u32 = 0x0605_4b50;

/// Maximum compressed ZIP archive size accepted by [`extract_zip_file`] (512 MiB).
pub const MAX_ZIP_FILE_BYTES: u64 = 512 * 1024 * 1024;
/// Maximum uncompressed size for a single ZIP entry (256 MiB).
pub const MAX_ENTRY_UNCOMPRESSED_BYTES: usize = 256 * 1024 * 1024;
/// Maximum cumulative uncompressed bytes across all entries in one ZIP (1 GiB).
pub const MAX_TOTAL_UNCOMPRESSED_BYTES: usize = 1024 * 1024 * 1024;

/// Compute lowercase hex SHA-256 of an in-memory byte slice.
pub fn sha256_bytes_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex_lower(&digest)
}

/// Compute lowercase hex SHA-256 of a file on disk using streaming reads.
pub fn sha256_file_hex(path: &Path) -> Result<String, InstallerError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex_lower(&hasher.finalize()))
}

/// Return `true` iff `raw` is a valid 64-character hexadecimal SHA-256 digest.
pub fn is_valid_sha256_hex(raw: &str) -> bool {
    let s = raw.trim();
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    const LUT: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(LUT[(b >> 4) as usize] as char);
        out.push(LUT[(b & 0x0f) as usize] as char);
    }
    out
}

/// Single entry unpacked from a ZIP archive.
#[derive(Clone, Debug)]
pub struct ZipEntry {
    pub name: String,
    pub is_dir: bool,
    pub unix_mode: Option<u32>,
    pub data: Vec<u8>,
}

/// Sanitize an archive member path to prevent Zip-slip traversal attacks,
/// including absolute paths, `..`, UNC paths, and Windows drive prefixes on
/// every host OS.
pub fn sanitize_archive_rel_path(raw: &str) -> Result<Option<PathBuf>, InstallerError> {
    if raw.contains('\0') {
        return Err(InstallerError::Archive(format!(
            "rejected NUL byte in archive path `{raw}`"
        )));
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(InstallerError::Archive(format!(
            "rejected absolute archive path `{raw}`"
        )));
    }
    let mut trimmed = normalized.as_str();
    while let Some(rest) = trimmed.strip_prefix("./") {
        trimmed = rest;
    }
    if trimmed.is_empty() || trimmed == "." {
        return Ok(None);
    }
    let mut out = PathBuf::new();
    for (idx, comp) in Path::new(trimmed).components().enumerate() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                if idx == 0
                    && s.len() >= 2
                    && s.as_bytes()[0].is_ascii_alphabetic()
                    && s.as_bytes()[1] == b':'
                {
                    return Err(InstallerError::Archive(format!(
                        "rejected Windows drive-prefixed archive path `{raw}`"
                    )));
                }
                out.push(part);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(InstallerError::Archive(format!(
                    "rejected unsafe archive path `{raw}`"
                )));
            }
        }
    }
    if out.as_os_str().is_empty() {
        Ok(None)
    } else {
        Ok(Some(out))
    }
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, InstallerError> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| InstallerError::Archive("truncated ZIP header (u16)".into()))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, InstallerError> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| InstallerError::Archive("truncated ZIP header (u32)".into()))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

struct ZipRecord<'a> {
    name: String,
    is_dir: bool,
    unix_mode: Option<u32>,
    method: u16,
    expected_crc: u32,
    uncomp_size: usize,
    compressed: &'a [u8],
}

fn parse_zip_directory(bytes: &[u8]) -> Result<Vec<ZipRecord<'_>>, InstallerError> {
    if bytes.len() < 22 {
        return Err(InstallerError::Archive("ZIP archive too small".into()));
    }
    if bytes.len() as u64 > MAX_ZIP_FILE_BYTES {
        return Err(InstallerError::Archive(format!(
            "ZIP archive exceeds maximum allowed size of {MAX_ZIP_FILE_BYTES} bytes"
        )));
    }
    let search_start = bytes.len().saturating_sub(65_557);
    let mut eocd_pos = None;
    for pos in (search_start..=bytes.len() - 22).rev() {
        if read_u32_le(bytes, pos)? == ZIP_EOCD_SIG {
            eocd_pos = Some(pos);
            break;
        }
    }
    let eocd = eocd_pos
        .ok_or_else(|| InstallerError::Archive("missing ZIP End of Central Directory".into()))?;
    let total_entries = read_u16_le(bytes, eocd + 10)? as usize;
    let cd_size = read_u32_le(bytes, eocd + 12)? as usize;
    let cd_offset = read_u32_le(bytes, eocd + 16)? as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or_else(|| InstallerError::Archive("ZIP central directory overflow".into()))?;
    if cd_end > bytes.len() {
        return Err(InstallerError::Archive(
            "ZIP central directory extends past EOF".into(),
        ));
    }

    let mut cursor = cd_offset;
    let mut records = Vec::with_capacity(total_entries);
    let mut total_declared_uncomp: usize = 0;

    for _ in 0..total_entries {
        if cursor + 46 > cd_end {
            return Err(InstallerError::Archive(
                "truncated ZIP central directory record".into(),
            ));
        }
        if read_u32_le(bytes, cursor)? != ZIP_CENTRAL_HEADER_SIG {
            return Err(InstallerError::Archive(
                "invalid ZIP central directory signature".into(),
            ));
        }
        let version_made_by = read_u16_le(bytes, cursor + 4)?;
        let method = read_u16_le(bytes, cursor + 10)?;
        let expected_crc = read_u32_le(bytes, cursor + 16)?;
        let comp_size = read_u32_le(bytes, cursor + 20)? as usize;
        let uncomp_size = read_u32_le(bytes, cursor + 24)? as usize;
        let name_len = read_u16_le(bytes, cursor + 28)? as usize;
        let extra_len = read_u16_le(bytes, cursor + 30)? as usize;
        let comment_len = read_u16_le(bytes, cursor + 32)? as usize;
        let external_attr = read_u32_le(bytes, cursor + 38)?;
        let local_offset = read_u32_le(bytes, cursor + 42)? as usize;

        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        if name_end > cd_end {
            return Err(InstallerError::Archive("truncated ZIP entry name".into()));
        }
        let name = String::from_utf8_lossy(&bytes[name_start..name_end]).into_owned();
        cursor = name_end + extra_len + comment_len;

        let is_dir = name.ends_with('/') || name.ends_with('\\');
        let host_os = version_made_by >> 8;
        let raw_unix_mode = (external_attr >> 16) & 0xffff;

        if host_os == 3 && (raw_unix_mode & 0o170000) == 0o120000 {
            return Err(InstallerError::Archive(format!(
                "refusing symlink entry `{name}` in ZIP archive"
            )));
        }

        // Mask strictly to standard rwx bits (0o777); never apply setuid/setgid/sticky bits.
        let unix_mode = if host_os == 3 && (raw_unix_mode & 0o777) != 0 {
            Some(raw_unix_mode & 0o777)
        } else {
            None
        };

        if !is_dir {
            if uncomp_size > MAX_ENTRY_UNCOMPRESSED_BYTES {
                return Err(InstallerError::Archive(format!(
                    "ZIP entry `{name}` exceeds per-entry size limit ({uncomp_size} > {MAX_ENTRY_UNCOMPRESSED_BYTES})"
                )));
            }
            total_declared_uncomp = total_declared_uncomp
                .checked_add(uncomp_size)
                .ok_or_else(|| InstallerError::Archive("ZIP uncompressed size overflow".into()))?;
            if total_declared_uncomp > MAX_TOTAL_UNCOMPRESSED_BYTES {
                return Err(InstallerError::Archive(format!(
                    "ZIP archive exceeds total uncompressed limit ({MAX_TOTAL_UNCOMPRESSED_BYTES} bytes)"
                )));
            }
        }

        if local_offset + 30 > bytes.len()
            || read_u32_le(bytes, local_offset)? != ZIP_LOCAL_HEADER_SIG
        {
            return Err(InstallerError::Archive(format!(
                "invalid local header for `{name}`"
            )));
        }
        let local_name_len = read_u16_le(bytes, local_offset + 26)? as usize;
        let local_extra_len = read_u16_le(bytes, local_offset + 28)? as usize;
        let data_start = local_offset + 30 + local_name_len + local_extra_len;
        let data_end = data_start
            .checked_add(comp_size)
            .ok_or_else(|| InstallerError::Archive("ZIP entry size overflow".into()))?;
        if data_end > bytes.len() {
            return Err(InstallerError::Archive(format!(
                "truncated ZIP payload for `{name}`"
            )));
        }
        records.push(ZipRecord {
            name,
            is_dir,
            unix_mode,
            method,
            expected_crc,
            uncomp_size,
            compressed: &bytes[data_start..data_end],
        });
    }

    Ok(records)
}

fn decode_zip_record_into<W: Write>(
    rec: &ZipRecord<'_>,
    mut writer: W,
    remaining_budget: &mut usize,
) -> Result<usize, InstallerError> {
    if rec.is_dir {
        return Ok(0);
    }
    let entry_cap = rec
        .uncomp_size
        .min(MAX_ENTRY_UNCOMPRESSED_BYTES)
        .min(*remaining_budget);

    let mut crc = Crc::new();
    let mut written = 0usize;

    match rec.method {
        0 => {
            if rec.compressed.len() != rec.uncomp_size {
                return Err(InstallerError::Archive(format!(
                    "stored ZIP entry `{}` size mismatch (actual {}, declared {})",
                    rec.name,
                    rec.compressed.len(),
                    rec.uncomp_size
                )));
            }
            if rec.compressed.len() > entry_cap {
                return Err(InstallerError::Archive(format!(
                    "ZIP entry `{}` exceeds extraction budget",
                    rec.name
                )));
            }
            writer.write_all(rec.compressed)?;
            crc.update(rec.compressed);
            written = rec.compressed.len();
        }
        8 => {
            let max_read = (entry_cap as u64).saturating_add(1);
            let mut decoder = DeflateDecoder::new(rec.compressed).take(max_read);
            let mut buf = [0u8; 32 * 1024];
            loop {
                let n = decoder.read(&mut buf).map_err(|e| {
                    InstallerError::Archive(format!("deflate error for `{}`: {e}", rec.name))
                })?;
                if n == 0 {
                    break;
                }
                written = written.saturating_add(n);
                if written > entry_cap {
                    return Err(InstallerError::Archive(format!(
                        "ZIP entry `{}` expanded beyond declared/budget limit ({entry_cap} bytes)",
                        rec.name
                    )));
                }
                writer.write_all(&buf[..n])?;
                crc.update(&buf[..n]);
            }
            if written != rec.uncomp_size {
                return Err(InstallerError::Archive(format!(
                    "deflated ZIP entry `{}` size mismatch (actual {written}, declared {})",
                    rec.name, rec.uncomp_size
                )));
            }
        }
        other => {
            return Err(InstallerError::Archive(format!(
                "unsupported ZIP compression method {other} for `{}`",
                rec.name
            )));
        }
    }

    if crc.sum() != rec.expected_crc {
        return Err(InstallerError::Archive(format!(
            "CRC-32 mismatch for `{}`",
            rec.name
        )));
    }
    *remaining_budget = remaining_budget.saturating_sub(written);
    Ok(written)
}

/// Parse all entries from a ZIP buffer (Store=0 and Deflate=8, bounded size,
/// CRC-32 verified, symlinks rejected, Unix permission bits masked to `0o777`).
pub fn read_zip_bytes(bytes: &[u8]) -> Result<Vec<ZipEntry>, InstallerError> {
    let records = parse_zip_directory(bytes)?;
    let mut entries = Vec::with_capacity(records.len());
    let mut budget = MAX_TOTAL_UNCOMPRESSED_BYTES;

    for rec in records {
        let mut data = Vec::with_capacity(rec.uncomp_size.min(1024 * 1024));
        decode_zip_record_into(&rec, &mut data, &mut budget)?;
        entries.push(ZipEntry {
            name: rec.name,
            is_dir: rec.is_dir,
            unix_mode: rec.unix_mode,
            data,
        });
    }

    Ok(entries)
}

fn ensure_dir_no_symlinks(root: &Path, rel_dir: &Path) -> Result<(), InstallerError> {
    let mut cur = root.to_path_buf();
    for comp in rel_dir.components() {
        let Component::Normal(part) = comp else {
            return Err(InstallerError::Archive(format!(
                "unsafe directory component in `{}`",
                rel_dir.display()
            )));
        };
        cur.push(part);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(InstallerError::Archive(format!(
                        "refusing to traverse symlink during extraction: {}",
                        cur.display()
                    )));
                }
                if !meta.is_dir() {
                    return Err(InstallerError::Archive(format!(
                        "expected directory but found file at {}",
                        cur.display()
                    )));
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&cur)?;
            }
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

/// Extract a ZIP file safely into a fresh private `dest_dir`, rejecting path
/// traversal, symlinks, zip bombs, and overwriting pre-existing targets, while
/// preserving safe `0o777` permission bits on Unix.
pub fn extract_zip_file(zip_path: &Path, dest_dir: &Path) -> Result<Vec<PathBuf>, InstallerError> {
    let zip_meta = fs::metadata(zip_path)?;
    if zip_meta.len() > MAX_ZIP_FILE_BYTES {
        return Err(InstallerError::Archive(format!(
            "ZIP file exceeds maximum allowed size of {MAX_ZIP_FILE_BYTES} bytes"
        )));
    }
    let bytes = fs::read(zip_path)?;
    let records = parse_zip_directory(&bytes)?;

    if let Ok(meta) = fs::symlink_metadata(dest_dir) {
        if meta.file_type().is_symlink() {
            return Err(InstallerError::Archive(format!(
                "refusing to extract into symlink destination {}",
                dest_dir.display()
            )));
        }
        if meta.is_dir() && fs::read_dir(dest_dir)?.next().is_some() {
            return Err(InstallerError::Archive(format!(
                "extraction destination must be empty: {}",
                dest_dir.display()
            )));
        }
    } else {
        fs::create_dir_all(dest_dir)?;
    }

    let mut written = Vec::new();
    let mut budget = MAX_TOTAL_UNCOMPRESSED_BYTES;

    for rec in records {
        let Some(rel) = sanitize_archive_rel_path(&rec.name)? else {
            continue;
        };
        if rec.is_dir {
            ensure_dir_no_symlinks(dest_dir, &rel)?;
            continue;
        }
        if let Some(parent_rel) = rel.parent()
            && !parent_rel.as_os_str().is_empty()
        {
            ensure_dir_no_symlinks(dest_dir, parent_rel)?;
        }
        let target = dest_dir.join(&rel);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| {
                InstallerError::Archive(format!(
                    "failed to create extracted file `{}` exclusively: {e}",
                    target.display()
                ))
            })?;
        decode_zip_record_into(&rec, &mut file, &mut budget)?;
        file.flush()?;
        drop(file);

        #[cfg(unix)]
        if let Some(mode) = rec.unix_mode {
            use std::os::unix::fs::PermissionsExt;
            let safe_mode = mode & 0o777;
            fs::set_permissions(&target, fs::Permissions::from_mode(safe_mode))?;
        }
        written.push(target);
    }

    Ok(written)
}

/// Minimal pure-Rust Deflate ZIP builder for packaging and tests.
#[derive(Default)]
pub struct ZipBuilder {
    entries: Vec<(String, u32, Vec<u8>)>,
}

impl ZipBuilder {
    pub fn add_file(&mut self, name: impl Into<String>, mode: u32, data: Vec<u8>) {
        self.entries.push((name.into(), mode & 0o777, data));
    }

    pub fn finish(&self) -> Result<Vec<u8>, InstallerError> {
        let entry_count = u16::try_from(self.entries.len()).map_err(|_| {
            InstallerError::Archive("ZIP entry count exceeds classic ZIP 65,535 limit".into())
        })?;
        let mut out = Vec::new();
        let mut central = Vec::new();

        for (name, mode, data) in &self.entries {
            let local_offset = u32::try_from(out.len()).map_err(|_| {
                InstallerError::Archive("ZIP offset exceeds classic 4 GiB limit".into())
            })?;
            let mut crc = Crc::new();
            crc.update(data);
            let crc_val = crc.sum();

            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(data)?;
            let compressed = encoder.finish()?;

            let name_bytes = name.as_bytes();
            let name_len = u16::try_from(name_bytes.len()).map_err(|_| {
                InstallerError::Archive(format!("ZIP entry name too long: `{name}`"))
            })?;
            let comp_len = u32::try_from(compressed.len()).map_err(|_| {
                InstallerError::Archive(format!("ZIP entry `{name}` compressed size > 4 GiB"))
            })?;
            let uncomp_len = u32::try_from(data.len()).map_err(|_| {
                InstallerError::Archive(format!("ZIP entry `{name}` uncompressed size > 4 GiB"))
            })?;

            out.extend_from_slice(&ZIP_LOCAL_HEADER_SIG.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&8u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc_val.to_le_bytes());
            out.extend_from_slice(&comp_len.to_le_bytes());
            out.extend_from_slice(&uncomp_len.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&compressed);

            let ext_attr = (0o100000u32 | (*mode & 0o777)) << 16;
            central.extend_from_slice(&ZIP_CENTRAL_HEADER_SIG.to_le_bytes());
            central.extend_from_slice(&((3u16 << 8) | 20u16).to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&8u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc_val.to_le_bytes());
            central.extend_from_slice(&comp_len.to_le_bytes());
            central.extend_from_slice(&uncomp_len.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&ext_attr.to_le_bytes());
            central.extend_from_slice(&local_offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }

        let cd_offset = u32::try_from(out.len()).map_err(|_| {
            InstallerError::Archive(
                "ZIP central directory offset exceeds classic 4 GiB limit".into(),
            )
        })?;
        let cd_size = u32::try_from(central.len()).map_err(|_| {
            InstallerError::Archive("ZIP central directory size exceeds classic 4 GiB limit".into())
        })?;
        out.extend_from_slice(&central);

        out.extend_from_slice(&ZIP_EOCD_SIG.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&entry_count.to_le_bytes());
        out.extend_from_slice(&entry_count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());

        Ok(out)
    }
}

/// Pure-Rust USTAR `.tar.gz` writer (zero external `tar` dependency).
pub struct TarGzBuilder<W: Write> {
    gz: GzEncoder<W>,
}

impl<W: Write> TarGzBuilder<W> {
    pub fn new(writer: W) -> Self {
        Self {
            gz: GzEncoder::new(writer, Compression::default()),
        }
    }

    pub fn append_file(&mut self, path: &str, mode: u32, data: &[u8]) -> io::Result<()> {
        let mut header = [0u8; 512];
        let clean = path.trim_start_matches('/');
        let (prefix, name) = split_ustar_path(clean)?;
        header[..name.len()].copy_from_slice(name.as_bytes());
        write_octal(&mut header[100..108], (mode & 0o777) as u64);
        write_octal(&mut header[108..116], 0);
        write_octal(&mut header[116..124], 0);
        write_octal(&mut header[124..136], data.len() as u64);
        write_octal(&mut header[136..148], 0);
        header[148..156].fill(b' ');
        header[156] = b'0';
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        if !prefix.is_empty() {
            header[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
        }
        let checksum: u32 = header.iter().map(|&b| b as u32).sum();
        let chk_str = format!("{checksum:06o}\0 ");
        header[148..156].copy_from_slice(chk_str.as_bytes());

        self.gz.write_all(&header)?;
        self.gz.write_all(data)?;
        let rem = data.len() % 512;
        if rem != 0 {
            let pad = [0u8; 512];
            self.gz.write_all(&pad[..512 - rem])?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<W> {
        let end_blocks = [0u8; 1024];
        self.gz.write_all(&end_blocks)?;
        self.gz.finish()
    }
}

fn split_ustar_path(path: &str) -> io::Result<(&str, &str)> {
    if path.len() <= 100 {
        return Ok(("", path));
    }
    if let Some(split) = path.rfind('/') {
        let (prefix, rest) = path.split_at(split);
        let name = &rest[1..];
        if prefix.len() <= 155 && name.len() <= 100 {
            return Ok((prefix, name));
        }
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("path too long for USTAR header: `{path}`"),
    ))
}

fn write_octal(slot: &mut [u8], value: u64) {
    let width = slot.len().saturating_sub(1);
    let formatted = format!("{value:0width$o}");
    let bytes = formatted.as_bytes();
    let start = bytes.len().saturating_sub(width);
    let slice = &bytes[start..];
    slot[..slice.len()].copy_from_slice(slice);
    slot[width] = 0;
}
