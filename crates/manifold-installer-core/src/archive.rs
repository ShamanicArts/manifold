//! Pure-Rust archive utilities (ZIP extraction/creation, USTAR `.tar.gz`
//! emission, and SHA-256 verification) using only `flate2` and `sha2`.

use std::fs::{self, File};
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

/// Sanitize an archive member path to prevent Zip-slip traversal attacks.
pub fn sanitize_archive_rel_path(raw: &str) -> Result<Option<PathBuf>, InstallerError> {
    let normalized = raw.replace('\\', "/");
    let trimmed = normalized.trim_start_matches("./");
    if trimmed.is_empty() || trimmed == "." {
        return Ok(None);
    }
    let mut out = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        match comp {
            Component::Normal(part) => out.push(part),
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

/// Parse all entries from a ZIP buffer (supports Store=0 and Deflate=8,
/// verifies CRC-32, and preserves Unix permission bits).
pub fn read_zip_bytes(bytes: &[u8]) -> Result<Vec<ZipEntry>, InstallerError> {
    if bytes.len() < 22 {
        return Err(InstallerError::Archive("ZIP archive too small".into()));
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
    let mut entries = Vec::with_capacity(total_entries);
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
        let unix_mode = if host_os == 3 && raw_unix_mode != 0 {
            Some(raw_unix_mode & 0o7777)
        } else {
            None
        };

        // Reject symbolic links encoded in Unix external attributes (S_IFLNK = 0o120000).
        if host_os == 3 && ((external_attr >> 16) & 0o170000) == 0o120000 {
            return Err(InstallerError::Archive(format!(
                "refusing symlink entry `{name}` in ZIP archive"
            )));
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
        let compressed = &bytes[data_start..data_end];
        let data = if is_dir {
            Vec::new()
        } else {
            match method {
                0 => compressed.to_vec(),
                8 => {
                    let mut decoder = DeflateDecoder::new(compressed);
                    let mut out = Vec::with_capacity(uncomp_size.min(64 * 1024 * 1024));
                    decoder.read_to_end(&mut out).map_err(|e| {
                        InstallerError::Archive(format!("deflate error for `{name}`: {e}"))
                    })?;
                    out
                }
                other => {
                    return Err(InstallerError::Archive(format!(
                        "unsupported ZIP compression method {other} for `{name}`"
                    )));
                }
            }
        };

        if !is_dir {
            let mut crc = Crc::new();
            crc.update(&data);
            if crc.sum() != expected_crc {
                return Err(InstallerError::Archive(format!(
                    "CRC-32 mismatch for `{name}`"
                )));
            }
        }

        entries.push(ZipEntry {
            name,
            is_dir,
            unix_mode,
            data,
        });
    }

    Ok(entries)
}

/// Extract a ZIP file safely into `dest_dir`, rejecting path traversal and
/// preserving executable permission bits on Unix.
pub fn extract_zip_file(zip_path: &Path, dest_dir: &Path) -> Result<Vec<PathBuf>, InstallerError> {
    let bytes = fs::read(zip_path)?;
    let entries = read_zip_bytes(&bytes)?;
    fs::create_dir_all(dest_dir)?;
    let mut written = Vec::new();

    for entry in entries {
        let Some(rel) = sanitize_archive_rel_path(&entry.name)? else {
            continue;
        };
        let target = dest_dir.join(&rel);
        if entry.is_dir {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&target, &entry.data)?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode {
            use std::os::unix::fs::PermissionsExt;
            let perm = fs::Permissions::from_mode(mode);
            let _ = fs::set_permissions(&target, perm);
        }
        written.push(target);
    }

    Ok(written)
}

/// Minimal pure-Rust ZIP builder (Deflate) for packaging & integration tests.
#[derive(Default)]
pub struct ZipBuilder {
    entries: Vec<(String, u32, Vec<u8>)>,
}

impl ZipBuilder {
    pub fn add_file(&mut self, name: impl Into<String>, mode: u32, data: Vec<u8>) {
        self.entries.push((name.into(), mode, data));
    }

    pub fn finish(&self) -> Result<Vec<u8>, InstallerError> {
        let mut out = Vec::new();
        let mut central = Vec::new();

        for (name, mode, data) in &self.entries {
            let local_offset = out.len() as u32;
            let mut crc = Crc::new();
            crc.update(data);
            let crc_val = crc.sum();

            let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(data)?;
            let compressed = encoder.finish()?;

            let name_bytes = name.as_bytes();
            let comp_len = compressed.len() as u32;
            let uncomp_len = data.len() as u32;

            // Local file header
            out.extend_from_slice(&ZIP_LOCAL_HEADER_SIG.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes()); // version needed
            out.extend_from_slice(&0u16.to_le_bytes()); // flags
            out.extend_from_slice(&8u16.to_le_bytes()); // deflate
            out.extend_from_slice(&0u16.to_le_bytes()); // mod time
            out.extend_from_slice(&0u16.to_le_bytes()); // mod date
            out.extend_from_slice(&crc_val.to_le_bytes());
            out.extend_from_slice(&comp_len.to_le_bytes());
            out.extend_from_slice(&uncomp_len.to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra len
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&compressed);

            // Central directory header (Unix host OS = 3)
            let ext_attr = (0o100000u32 | (*mode & 0o7777)) << 16;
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
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&ext_attr.to_le_bytes());
            central.extend_from_slice(&local_offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }

        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        out.extend_from_slice(&central);

        // End of central directory
        out.extend_from_slice(&ZIP_EOCD_SIG.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());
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

    /// Append a regular file with explicit POSIX permission bits.
    pub fn append_file(&mut self, path: &str, mode: u32, data: &[u8]) -> io::Result<()> {
        let mut header = [0u8; 512];
        let clean = path.trim_start_matches('/');
        let (prefix, name) = split_ustar_path(clean)?;
        header[..name.len()].copy_from_slice(name.as_bytes());
        write_octal(&mut header[100..108], mode as u64);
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

    /// Finish writing the archive (two 512-byte zero blocks + gzip trailer).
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
