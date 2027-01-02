//! Cross-platform native Drag-to-DAW file staging and OS drag-and-drop bridge.
//!
//! Staged files live persistently in [`DragStageDir`] under deterministic names
//! `<slug>-<short_sha256>.<ext>` written atomically via `.tmp-<nanos>` -> `rename`.
//! Files are NEVER deleted on drag-end because DAWs frequently import dropped
//! audio asynchronously or reference staged paths in-place.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum decoded drag payload size accepted from IPC (32 MiB).
pub const MAX_DRAG_FILE_BYTES: usize = 32 * 1024 * 1024;

/// Maximum raw IPC JSON body size accepted for `startFileDrag` (44 MiB to fit 32 MiB base64).
pub const MAX_DRAG_IPC_BODY_BYTES: usize = 44 * 1024 * 1024;

/// Number of lowercase hex digest characters appended to staged filenames.
const SHORT_SHA256_LEN: usize = 12;

/// Maximum sanitized stem length (excluding `-<short_sha256>.<ext>`).
const MAX_STEM_LEN: usize = 64;

/// Errors returned during drag payload parsing, staging, or OS drag initiation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileDragError {
    InvalidRequest(String),
    InvalidBase64,
    PayloadTooLarge { len: usize, max: usize },
    Io(String),
    Platform(String),
    UnsupportedPlatform,
}

impl fmt::Display for FileDragError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRequest(msg) => write!(f, "invalid file drag request: {msg}"),
            Self::InvalidBase64 => f.write_str("invalid base64 payload in file drag request"),
            Self::PayloadTooLarge { len, max } => {
                write!(f, "file drag payload {len} bytes exceeds limit {max}")
            }
            Self::Io(msg) => write!(f, "file drag I/O error: {msg}"),
            Self::Platform(msg) => write!(f, "native drag session error: {msg}"),
            Self::UnsupportedPlatform => {
                f.write_str("native file drag is unsupported on this platform")
            }
        }
    }
}

impl std::error::Error for FileDragError {}

impl From<io::Error> for FileDragError {
    fn from(err: io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

/// Metadata describing an atomically staged, persistent file ready for OS drag-and-drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedDragFile {
    pub path: PathBuf,
    pub filename: String,
    pub sha256: String,
    pub bytes_len: usize,
    /// `true` when an identical digest file already existed and was reused without rewriting.
    pub reused: bool,
}

/// Parsed `startFileDrag` IPC payload from the WebView.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartFileDragRequest {
    pub filename: String,
    pub bytes: Vec<u8>,
    pub mime: String,
    pub request_id: Option<String>,
}

/// Result emitted back to JS via `hostDragEnded` when the native drag session concludes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragEndResult {
    pub ok: bool,
    pub path: Option<String>,
    pub filename: Option<String>,
    pub sha256: Option<String>,
    pub request_id: Option<String>,
    pub error: Option<String>,
}

impl DragEndResult {
    pub fn success(staged: &StagedDragFile, request_id: Option<String>) -> Self {
        Self {
            ok: true,
            path: Some(staged.path.to_string_lossy().into_owned()),
            filename: Some(staged.filename.clone()),
            sha256: Some(staged.sha256.clone()),
            request_id,
            error: None,
        }
    }

    pub fn failure(
        staged: Option<&StagedDragFile>,
        request_id: Option<String>,
        error: impl Into<String>,
    ) -> Self {
        Self {
            ok: false,
            path: staged.map(|s| s.path.to_string_lossy().into_owned()),
            filename: staged.map(|s| s.filename.clone()),
            sha256: staged.map(|s| s.sha256.clone()),
            request_id,
            error: Some(error.into()),
        }
    }
}

/// Check whether a parsed JSON IPC message is a `startFileDrag` request.
pub fn is_start_file_drag_message(message: &serde_json::Value) -> bool {
    matches!(
        message["kind"].as_str(),
        Some("startFileDrag" | "start-file-drag")
    )
}

/// Quick prefix/substring check for raw IPC bodies so `embedded.rs` can admit larger
/// `startFileDrag` audio payloads while preserving the 1 MiB cap for ordinary messages.
pub fn looks_like_start_file_drag_body(body: &str) -> bool {
    let prefix_len = body.len().min(256);
    let mut boundary = prefix_len;
    while boundary > 0 && !body.is_char_boundary(boundary) {
        boundary -= 1;
    }
    let head = &body[..boundary];
    head.contains("\"startFileDrag\"") || head.contains("\"start-file-drag\"")
}

/// Parse a `startFileDrag` JSON IPC message into a validated [`StartFileDragRequest`].
pub fn parse_start_file_drag_message(
    message: &serde_json::Value,
) -> Result<StartFileDragRequest, FileDragError> {
    if !is_start_file_drag_message(message) {
        return Err(FileDragError::InvalidRequest(
            "expected kind `startFileDrag`".into(),
        ));
    }
    let filename = message["filename"]
        .as_str()
        .or_else(|| message["name"].as_str())
        .unwrap_or("clip.wav")
        .to_string();
    let mime = message["mime"].as_str().unwrap_or("audio/wav").to_string();
    let request_id = message.get("requestId").and_then(|v| {
        v.as_str()
            .map(str::to_owned)
            .or_else(|| v.as_u64().map(|n| n.to_string()))
    });

    let data_b64 = message["dataBase64"]
        .as_str()
        .or_else(|| message["base64"].as_str())
        .ok_or_else(|| {
            FileDragError::InvalidRequest("startFileDrag requires `dataBase64` string".into())
        })?;
    let bytes = decode_base64_bounded(data_b64, MAX_DRAG_FILE_BYTES)?;
    if bytes.is_empty() {
        return Err(FileDragError::InvalidRequest(
            "startFileDrag payload is empty".into(),
        ));
    }
    Ok(StartFileDragRequest {
        filename,
        bytes,
        mime,
        request_id,
    })
}

/// Build the JavaScript snippet notifying the WebView face that a native file drag ended.
pub fn host_drag_ended_script(result: &DragEndResult) -> String {
    let mut obj = String::from("{");
    obj.push_str("\"ok\":");
    obj.push_str(if result.ok { "true" } else { "false" });
    if let Some(ref path) = result.path {
        obj.push_str(",\"path\":");
        push_json_string(&mut obj, path);
    }
    if let Some(ref filename) = result.filename {
        obj.push_str(",\"filename\":");
        push_json_string(&mut obj, filename);
    }
    if let Some(ref sha256) = result.sha256 {
        obj.push_str(",\"sha256\":");
        push_json_string(&mut obj, sha256);
    }
    if let Some(ref request_id) = result.request_id {
        obj.push_str(",\"requestId\":");
        push_json_string(&mut obj, request_id);
    }
    if let Some(ref error) = result.error {
        obj.push_str(",\"error\":");
        push_json_string(&mut obj, error);
    }
    obj.push('}');
    format!(
        "(()=>{{const detail={obj};window.manifoldHostDragEnded?.(detail);window.dispatchEvent(new CustomEvent('hostDragEnded',{{detail}}));}})();"
    )
}

fn push_json_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Persistent staging directory for native Drag-to-DAW file export.
///
/// Staged files are named `<slug>-<short_sha256>.<ext>`, written atomically via
/// `.tmp-<nanos>` -> `rename`, deduplicated by SHA-256 digest, and NEVER deleted
/// on drag-end so DAWs can import asynchronously or reference files in-place.
#[derive(Clone, Debug)]
pub struct DragStageDir {
    root: PathBuf,
}

impl DragStageDir {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn default_dir() -> Self {
        let root = std::env::var_os("MANIFOLD_DRAG_STAGE_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("manifold-drag-stage"));
        Self::new(root)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Sanitize an untrusted suggested filename against path traversal (`..`, `/`, `\`, NUL),
    /// returning `(slug, extension)`.
    pub fn sanitize_filename(raw: &str) -> (String, String) {
        // Strip NULs and take only the final path segment across both POSIX and Windows separators.
        let cleaned = raw.replace('\0', "");
        let basename = cleaned
            .rsplit(['/', '\\'])
            .find(|seg| !seg.is_empty() && *seg != "." && *seg != "..")
            .unwrap_or("");

        // Strip any Windows drive prefix such as `C:`.
        let basename = match basename.as_bytes() {
            [b, b':', ..] if b.is_ascii_alphabetic() => &basename[2..],
            _ => basename,
        };

        let (raw_stem, raw_ext) = match basename.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => (stem, ext),
            _ => (basename, "wav"),
        };

        let mut slug = String::with_capacity(raw_stem.len().min(MAX_STEM_LEN));
        let mut last_dash = false;
        for ch in raw_stem.chars() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                slug.push(ch.to_ascii_lowercase());
                last_dash = false;
            } else if (ch == '-' || ch == ' ' || ch == '.') && !slug.is_empty() && !last_dash {
                slug.push('-');
                last_dash = true;
            }
            if slug.len() >= MAX_STEM_LEN {
                break;
            }
        }
        while slug.ends_with('-') || slug.ends_with('_') {
            slug.pop();
        }
        if slug.is_empty() || is_windows_reserved_name(&slug) {
            slug = "clip".to_string();
        }

        let mut ext: String = raw_ext
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(8)
            .map(|c| c.to_ascii_lowercase())
            .collect();
        if ext.is_empty() {
            ext = "wav".to_string();
        }

        (slug, ext)
    }

    /// Atomically stage `bytes` under `<slug>-<short_sha256>.<ext>` inside `self.root`.
    ///
    /// Deduplicates identical content by full SHA-256 digest and leaves the staged file
    /// persistently on disk after drag-end.
    pub fn stage_bytes(
        &self,
        suggested_name: &str,
        bytes: &[u8],
    ) -> Result<StagedDragFile, FileDragError> {
        if bytes.is_empty() {
            return Err(FileDragError::InvalidRequest("empty drag payload".into()));
        }
        if bytes.len() > MAX_DRAG_FILE_BYTES {
            return Err(FileDragError::PayloadTooLarge {
                len: bytes.len(),
                max: MAX_DRAG_FILE_BYTES,
            });
        }

        let sha256 = sha256_hex(bytes);
        let short_sha = &sha256[..SHORT_SHA256_LEN];
        let (slug, ext) = Self::sanitize_filename(suggested_name);
        let filename = format!("{slug}-{short_sha}.{ext}");
        let target = self.root.join(&filename);

        fs::create_dir_all(&self.root)?;

        // Fast digest deduplication: reuse existing identical staged file without rewriting.
        if let Ok(meta) = fs::metadata(&target)
            && meta.is_file()
            && meta.len() == bytes.len() as u64
            && sha256_file_hex(&target).ok().as_deref() == Some(sha256.as_str())
        {
            return Ok(StagedDragFile {
                path: target,
                filename,
                sha256,
                bytes_len: bytes.len(),
                reused: true,
            });
        }

        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let tmp_name = format!(".{filename}.tmp-{}-{nanos}", std::process::id());
        let tmp_path = self.root.join(tmp_name);

        let write_result = (|| -> io::Result<()> {
            let mut file = File::create(&tmp_path)?;
            file.write_all(bytes)?;
            file.flush()?;
            let _ = file.sync_all();
            Ok(())
        })();
        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(FileDragError::from(err));
        }

        if let Err(rename_err) = fs::rename(&tmp_path, &target) {
            let _ = fs::remove_file(&tmp_path);
            // Concurrent writer with identical digest may have won the rename race on Windows.
            if let Ok(meta) = fs::metadata(&target)
                && meta.is_file()
                && meta.len() == bytes.len() as u64
                && sha256_file_hex(&target).ok().as_deref() == Some(sha256.as_str())
            {
                return Ok(StagedDragFile {
                    path: target,
                    filename,
                    sha256,
                    bytes_len: bytes.len(),
                    reused: true,
                });
            }
            return Err(FileDragError::from(rename_err));
        }

        Ok(StagedDragFile {
            path: target,
            filename,
            sha256,
            bytes_len: bytes.len(),
            reused: false,
        })
    }
}

fn is_windows_reserved_name(stem: &str) -> bool {
    matches!(
        stem,
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

/// Format an absolute path as a percent-encoded RFC 2483 / RFC 8089 `file:///...` URI.
pub fn file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut uri = String::with_capacity(raw.len() + 16);
    uri.push_str("file://");
    if !raw.starts_with('/') {
        uri.push('/');
    }
    for byte in raw.bytes() {
        let keep =
            byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~' | b':');
        if keep {
            uri.push(byte as char);
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            uri.push('%');
            uri.push(HEX[(byte >> 4) as usize] as char);
            uri.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    uri
}

/// Format one or more paths as an RFC 2483 `text/uri-list` payload (`\r\n`-terminated).
pub fn uri_list_payload(paths: &[&Path]) -> String {
    let mut out = String::new();
    for path in paths {
        out.push_str(&file_uri(path));
        out.push_str("\r\n");
    }
    out
}

/// Decode standard base64 (ignoring ASCII whitespace) with a strict decoded byte bound.
pub fn decode_base64_bounded(input: &str, max_bytes: usize) -> Result<Vec<u8>, FileDragError> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }

    let mut out = Vec::with_capacity((input.len() / 4).saturating_mul(3).min(max_bytes));
    let mut quad = [0u8; 4];
    let mut qlen = 0usize;
    let mut pad = 0usize;

    for byte in input.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            if qlen < 2 {
                return Err(FileDragError::InvalidBase64);
            }
            pad += 1;
            quad[qlen] = 0;
            qlen += 1;
        } else {
            if pad > 0 {
                return Err(FileDragError::InvalidBase64);
            }
            let Some(v) = val(byte) else {
                return Err(FileDragError::InvalidBase64);
            };
            quad[qlen] = v;
            qlen += 1;
        }

        if qlen == 4 {
            let emit = match pad {
                0 => 3,
                1 => 2,
                2 => 1,
                _ => return Err(FileDragError::InvalidBase64),
            };
            let next_len = out.len() + emit;
            if next_len > max_bytes {
                return Err(FileDragError::PayloadTooLarge {
                    len: next_len,
                    max: max_bytes,
                });
            }
            out.push((quad[0] << 2) | (quad[1] >> 4));
            if emit >= 2 {
                out.push((quad[1] << 4) | (quad[2] >> 2));
            }
            if emit == 3 {
                out.push((quad[2] << 6) | quad[3]);
            }
            qlen = 0;
            pad = 0;
        }
    }
    if qlen != 0 {
        return Err(FileDragError::InvalidBase64);
    }
    Ok(out)
}

// Pure-Rust FIPS 180-4 SHA-256 so `file_drag` carries zero extra crate dependencies.
const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

struct Sha256State {
    h: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Sha256State {
    fn new() -> Self {
        Self {
            h: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*chunk);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(b);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
        self.h[5] = self.h[5].wrapping_add(f);
        self.h[6] = self.h[6].wrapping_add(g);
        self.h[7] = self.h[7].wrapping_add(h);
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        let (chunks, rem) = data.as_chunks::<64>();
        for block in chunks {
            self.compress(block);
        }
        if !rem.is_empty() {
            self.buf[..rem.len()].copy_from_slice(rem);
            self.buf_len = rem.len();
        }
    }

    fn finalize_hex(mut self) -> String {
        let total_bits = self.total_bits;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for word in self.h {
            for byte in word.to_be_bytes() {
                out.push(HEX[(byte >> 4) as usize] as char);
                out.push(HEX[(byte & 0x0f) as usize] as char);
            }
        }
        out
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut state = Sha256State::new();
    state.update(data);
    state.finalize_hex()
}

fn sha256_file_hex(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut state = Sha256State::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        state.update(&buf[..n]);
    }
    Ok(state.finalize_hex())
}

// ============================================================================
// Linux GTK3 / XWayland native drag adapter (`GDK_BACKEND=x11`)
// ============================================================================
#[cfg(target_os = "linux")]
pub mod linux {
    use std::cell::RefCell;
    use std::ops::Deref;
    use std::rc::{Rc, Weak};

    use gtk::gdk;
    use gtk::glib;
    use gtk::prelude::*;
    use wry::{WebView, WebViewExtUnix};

    use super::{DragEndResult, StagedDragFile, file_uri, host_drag_ended_script};

    /// Attaches native GTK3 pointer-event timestamp caching and deferred X11/XWayland
    /// `text/uri-list` drag initiation to a `wry::WebView`.
    pub struct LinuxFileDragBridge {
        widget: gtk::Widget,
        webview: Weak<WebView>,
        last_event: Rc<RefCell<Option<gdk::Event>>>,
    }

    impl LinuxFileDragBridge {
        /// Attach button/motion event listeners to the underlying WebKit2GTK widget so the
        /// most recent native `GdkEvent` (and X11 server timestamp) is cached for
        /// `gtk_drag_begin_with_coordinates` under XWayland (`GDK_BACKEND=x11`).
        pub fn attach(webview: &Rc<WebView>) -> Self {
            let widget: gtk::Widget = webview.webview().upcast();
            let last_event: Rc<RefCell<Option<gdk::Event>>> = Rc::new(RefCell::new(None));

            let press_cache = Rc::clone(&last_event);
            widget.connect_button_press_event(move |_, ev| {
                *press_cache.borrow_mut() = Some(ev.deref().clone());
                glib::Propagation::Proceed
            });

            let motion_cache = Rc::clone(&last_event);
            widget.connect_motion_notify_event(move |_, ev| {
                *motion_cache.borrow_mut() = Some(ev.deref().clone());
                glib::Propagation::Proceed
            });

            Self {
                widget,
                webview: Rc::downgrade(webview),
                last_event,
            }
        }

        /// Defer native GTK3 file drag initiation off the WebView IPC callback via
        /// `glib::idle_add_local_once`.
        pub fn start_drag_deferred(&self, staged: StagedDragFile, request_id: Option<String>) {
            let widget = self.widget.clone();
            let webview = self.webview.clone();
            let cached_event = self.last_event.borrow().clone().or_else(gtk::current_event);

            glib::idle_add_local_once(move || {
                let uri = file_uri(&staged.path);
                let target_entry =
                    gtk::TargetEntry::new("text/uri-list", gtk::TargetFlags::empty(), 0);
                let targets = gtk::TargetList::new(&[target_entry]);

                let data_handler: Rc<RefCell<Option<glib::SignalHandlerId>>> =
                    Rc::new(RefCell::new(None));
                let end_handler: Rc<RefCell<Option<glib::SignalHandlerId>>> =
                    Rc::new(RefCell::new(None));

                let uri_for_data = uri.clone();
                let data_id = widget.connect_drag_data_get(move |_, _, selection_data, _, _| {
                    selection_data.set_uris(&[uri_for_data.as_str()]);
                });
                *data_handler.borrow_mut() = Some(data_id);

                let data_handler_end = Rc::clone(&data_handler);
                let end_handler_end = Rc::clone(&end_handler);
                let webview_end = webview.clone();
                let staged_end = staged.clone();
                let req_id_end = request_id.clone();

                let end_id = widget.connect_drag_end(move |w, _| {
                    if let Some(id) = data_handler_end.borrow_mut().take() {
                        w.disconnect(id);
                    }
                    if let Some(id) = end_handler_end.borrow_mut().take() {
                        w.disconnect(id);
                    }
                    if let Some(wv) = webview_end.upgrade() {
                        let res = DragEndResult::success(&staged_end, req_id_end.clone());
                        let _ = wv.evaluate_script(&host_drag_ended_script(&res));
                    }
                });
                *end_handler.borrow_mut() = Some(end_id);

                let (x, y) = cached_event
                    .as_ref()
                    .and_then(gdk::Event::coords)
                    .map_or((-1, -1), |(fx, fy)| (fx.round() as i32, fy.round() as i32));

                let context = widget.drag_begin_with_coordinates(
                    &targets,
                    gdk::DragAction::COPY,
                    1,
                    cached_event.as_ref(),
                    x,
                    y,
                );
                if context.is_none() {
                    if let Some(id) = data_handler.borrow_mut().take() {
                        widget.disconnect(id);
                    }
                    if let Some(id) = end_handler.borrow_mut().take() {
                        widget.disconnect(id);
                    }
                    if let Some(wv) = webview.upgrade() {
                        let res = DragEndResult::failure(
                            Some(&staged),
                            request_id,
                            "gtk_drag_begin_with_coordinates returned no DragContext",
                        );
                        let _ = wv.evaluate_script(&host_drag_ended_script(&res));
                    }
                }
            });
        }

        /// Emit a drag error back to JS on the next idle tick (off the IPC callback).
        pub fn emit_error_deferred(&self, request_id: Option<String>, error: String) {
            let webview = self.webview.clone();
            glib::idle_add_local_once(move || {
                if let Some(wv) = webview.upgrade() {
                    let res = DragEndResult::failure(None, request_id, error);
                    let _ = wv.evaluate_script(&host_drag_ended_script(&res));
                }
            });
        }
    }
}

// ============================================================================
// Windows Win32 / OLE Shell native drag adapter (`PostMessageW` + `SHDoDragDrop`)
// ============================================================================
#[cfg(target_os = "windows")]
pub mod windows {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};

    use windows_sys::Win32::Foundation::{
        DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, E_NOINTERFACE, HWND,
        LPARAM, LRESULT, S_OK, WPARAM,
    };
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Ole::{DROPEFFECT_COPY, OleInitialize, OleUninitialize};
    use windows_sys::Win32::System::SystemServices::MK_LBUTTON;
    use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows_sys::Win32::UI::Shell::{SHBindToParent, SHDoDragDrop, SHParseDisplayName};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_MESSAGE, PostMessageW, RegisterClassW,
        WM_APP, WNDCLASSW,
    };
    use windows_sys::core::{GUID, HRESULT};

    use super::{DragEndResult, FileDragError, StagedDragFile};

    const WM_START_FILE_DRAG: u32 = WM_APP + 0x4D44;

    const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
    const IID_IDROP_SOURCE: GUID = GUID::from_u128(0x00000121_0000_0000_c000_000000000046);
    const IID_IDATA_OBJECT: GUID = GUID::from_u128(0x0000010e_0000_0000_c000_000000000046);
    const IID_ISHELL_FOLDER: GUID = GUID::from_u128(0x000214e6_0000_0000_c000_000000000046);

    #[repr(C)]
    struct IUnknownVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
    }

    #[repr(C)]
    struct IShellFolderVtbl {
        base: IUnknownVtbl,
        _parse_display_name: *const c_void,
        _enum_objects: *const c_void,
        _bind_to_object: *const c_void,
        _bind_to_storage: *const c_void,
        _compare_ids: *const c_void,
        _create_view_object: *const c_void,
        _get_attributes_of: *const c_void,
        get_ui_object_of: unsafe extern "system" fn(
            this: *mut c_void,
            hwnd_owner: HWND,
            cidl: u32,
            apidl: *const *const ITEMIDLIST,
            riid: *const GUID,
            rgf_reserved: *mut u32,
            ppv: *mut *mut c_void,
        ) -> HRESULT,
    }

    #[repr(C)]
    struct IDropSourceVtbl {
        base: IUnknownVtbl,
        query_continue_drag: unsafe extern "system" fn(*mut c_void, i32, u32) -> HRESULT,
        give_feedback: unsafe extern "system" fn(*mut c_void, u32) -> HRESULT,
    }

    #[repr(C)]
    struct SimpleDropSource {
        vtbl: *const IDropSourceVtbl,
        refs: AtomicU32,
    }

    unsafe extern "system" fn ds_query_interface(
        this: *mut c_void,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> HRESULT {
        if riid.is_null() || ppv.is_null() {
            return E_NOINTERFACE;
        }
        let wanted = unsafe { *riid };
        if guid_eq(wanted, IID_IUNKNOWN) || guid_eq(wanted, IID_IDROP_SOURCE) {
            unsafe {
                *ppv = this;
                ds_add_ref(this);
            }
            S_OK
        } else {
            unsafe {
                *ppv = ptr::null_mut();
            }
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn ds_add_ref(this: *mut c_void) -> u32 {
        let obj = unsafe { &*(this as *const SimpleDropSource) };
        obj.refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn ds_release(this: *mut c_void) -> u32 {
        let obj = unsafe { &*(this as *const SimpleDropSource) };
        let prev = obj.refs.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            drop(unsafe { Box::from_raw(this as *mut SimpleDropSource) });
            0
        } else {
            prev - 1
        }
    }

    unsafe extern "system" fn ds_query_continue_drag(
        _this: *mut c_void,
        escape_pressed: i32,
        key_state: u32,
    ) -> HRESULT {
        if escape_pressed != 0 {
            DRAGDROP_S_CANCEL
        } else if (key_state & MK_LBUTTON) == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    unsafe extern "system" fn ds_give_feedback(_this: *mut c_void, _effect: u32) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }

    static DROP_SOURCE_VTBL: IDropSourceVtbl = IDropSourceVtbl {
        base: IUnknownVtbl {
            query_interface: ds_query_interface,
            add_ref: ds_add_ref,
            release: ds_release,
        },
        query_continue_drag: ds_query_continue_drag,
        give_feedback: ds_give_feedback,
    };

    fn guid_eq(a: GUID, b: GUID) -> bool {
        a.data1 == b.data1 && a.data2 == b.data2 && a.data3 == b.data3 && a.data4 == b.data4
    }

    unsafe fn com_release(ptr_raw: *mut c_void) {
        if !ptr_raw.is_null() {
            let vtbl = unsafe { *(ptr_raw as *const *const IUnknownVtbl) };
            unsafe { ((*vtbl).release)(ptr_raw) };
        }
    }

    struct DeferredDragJob {
        staged: StagedDragFile,
        request_id: Option<String>,
        on_end: Box<dyn FnOnce(DragEndResult)>,
    }

    unsafe extern "system" fn drag_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_START_FILE_DRAG && lparam != 0 {
            let job = unsafe { Box::from_raw(lparam as *mut DeferredDragJob) };
            let result = match run_shell_file_drag(&job.staged.path) {
                Ok(()) => DragEndResult::success(&job.staged, job.request_id),
                Err(err) => {
                    DragEndResult::failure(Some(&job.staged), job.request_id, err.to_string())
                }
            };
            (job.on_end)(result);
            return 0;
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn class_name_wide() -> &'static [u16] {
        static CLASS_NAME: OnceLock<Vec<u16>> = OnceLock::new();
        CLASS_NAME.get_or_init(|| "ManifoldFileDragMessageWindow\0".encode_utf16().collect())
    }

    /// Message-only HWND living on the UI thread that defers Win32 OLE drag-and-drop off
    /// the WebView2 IPC callback via `PostMessageW`.
    pub struct WindowsDragDispatcher {
        hwnd: HWND,
    }

    impl WindowsDragDispatcher {
        pub fn new() -> Result<Self, FileDragError> {
            let class_name = class_name_wide();
            let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(drag_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: ptr::null_mut(),
                hCursor: ptr::null_mut(),
                hbrBackground: ptr::null_mut(),
                lpszMenuName: ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            let _ = unsafe { RegisterClassW(&wc) };
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    ptr::null_mut(),
                    hinstance,
                    ptr::null(),
                )
            };
            if hwnd.is_null() {
                return Err(FileDragError::Platform(
                    "failed to create Win32 message-only window for file drag".into(),
                ));
            }
            Ok(Self { hwnd })
        }

        pub fn start_drag_deferred(
            &self,
            staged: StagedDragFile,
            request_id: Option<String>,
            on_end: impl FnOnce(DragEndResult) + 'static,
        ) {
            let job = Box::new(DeferredDragJob {
                staged,
                request_id,
                on_end: Box::new(on_end),
            });
            let raw = Box::into_raw(job);
            let posted = unsafe { PostMessageW(self.hwnd, WM_START_FILE_DRAG, 0, raw as LPARAM) };
            if posted == 0 {
                let job = unsafe { Box::from_raw(raw) };
                let res = DragEndResult::failure(
                    Some(&job.staged),
                    job.request_id,
                    "PostMessageW failed to schedule Win32 file drag",
                );
                (job.on_end)(res);
            }
        }
    }

    impl Drop for WindowsDragDispatcher {
        fn drop(&mut self) {
            if !self.hwnd.is_null() {
                unsafe {
                    DestroyWindow(self.hwnd);
                }
            }
        }
    }

    fn run_shell_file_drag(path: &Path) -> Result<(), FileDragError> {
        let wide_path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let ole_ok = unsafe { OleInitialize(ptr::null()) >= 0 };
        struct OleGuard(bool);
        impl Drop for OleGuard {
            fn drop(&mut self) {
                if self.0 {
                    unsafe { OleUninitialize() };
                }
            }
        }
        let _ole = OleGuard(ole_ok);

        let mut pidl: *mut ITEMIDLIST = ptr::null_mut();
        let hr = unsafe {
            SHParseDisplayName(
                wide_path.as_ptr(),
                ptr::null_mut(),
                &mut pidl,
                0,
                ptr::null_mut(),
            )
        };
        if hr < 0 || pidl.is_null() {
            return Err(FileDragError::Platform(format!(
                "SHParseDisplayName failed (HRESULT=0x{:08x})",
                hr as u32
            )));
        }

        let mut folder: *mut c_void = ptr::null_mut();
        let mut child_pidl: *mut ITEMIDLIST = ptr::null_mut();
        let hr = unsafe { SHBindToParent(pidl, &IID_ISHELL_FOLDER, &mut folder, &mut child_pidl) };
        if hr < 0 || folder.is_null() || child_pidl.is_null() {
            unsafe { CoTaskMemFree(pidl.cast()) };
            return Err(FileDragError::Platform(format!(
                "SHBindToParent failed (HRESULT=0x{:08x})",
                hr as u32
            )));
        }

        let mut data_obj: *mut c_void = ptr::null_mut();
        let child_const = child_pidl as *const ITEMIDLIST;
        let folder_vtbl = unsafe { *(folder as *const *const IShellFolderVtbl) };
        let hr = unsafe {
            ((*folder_vtbl).get_ui_object_of)(
                folder,
                ptr::null_mut(),
                1,
                &child_const,
                &IID_IDATA_OBJECT,
                ptr::null_mut(),
                &mut data_obj,
            )
        };
        unsafe {
            com_release(folder);
            CoTaskMemFree(pidl.cast());
        }
        if hr < 0 || data_obj.is_null() {
            return Err(FileDragError::Platform(format!(
                "IShellFolder::GetUIObjectOf(IID_IDataObject) failed (HRESULT=0x{:08x})",
                hr as u32
            )));
        }

        let drop_source = Box::into_raw(Box::new(SimpleDropSource {
            vtbl: &DROP_SOURCE_VTBL,
            refs: AtomicU32::new(1),
        })) as *mut c_void;

        let mut effect = 0u32;
        let hr = unsafe {
            SHDoDragDrop(
                ptr::null_mut(),
                data_obj,
                drop_source,
                DROPEFFECT_COPY,
                &mut effect,
            )
        };

        unsafe {
            com_release(drop_source);
            com_release(data_obj);
        }

        if hr < 0 {
            return Err(FileDragError::Platform(format!(
                "SHDoDragDrop failed (HRESULT=0x{:08x})",
                hr as u32
            )));
        }
        Ok(())
    }
}

// ============================================================================
// macOS AppKit native drag adapter (`NSDraggingItem` + `beginDraggingSessionWithItems`)
// ============================================================================
#[cfg(target_os = "macos")]
pub mod macos {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::ffi::{CString, c_char, c_void};
    use std::mem::transmute;
    use std::ptr;
    use std::sync::Once;

    use super::{DragEndResult, FileDragError, StagedDragFile};

    type Id = *mut c_void;
    type Class = *mut c_void;
    type Sel = *mut c_void;

    const NS_EVENT_TYPE_LEFT_MOUSE_DRAGGED: usize = 6;
    const NS_DRAG_OPERATION_COPY: usize = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSRect {
        origin: NSPoint,
        size: NSSize,
    }

    #[link(name = "AppKit", kind = "framework")]
    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Class;
        fn sel_registerName(name: *const c_char) -> Sel;
        fn objc_msgSend();
        fn objc_allocateClassPair(superclass: Class, name: *const c_char, extra: usize) -> Class;
        fn objc_registerClassPair(cls: Class);
        fn class_addMethod(cls: Class, name: Sel, imp: *const c_void, types: *const c_char) -> i8;
        fn dispatch_async_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: unsafe extern "C" fn(*mut c_void),
        );
        static _dispatch_main_q: c_void;
    }

    thread_local! {
        static DRAG_CALLBACKS: RefCell<HashMap<usize, (StagedDragFile, Option<String>, Box<dyn FnOnce(DragEndResult)>)>> =
            RefCell::new(HashMap::new());
    }

    unsafe fn sel(name: &str) -> Sel {
        let c = CString::new(name).unwrap();
        unsafe { sel_registerName(c.as_ptr()) }
    }

    unsafe fn cls(name: &str) -> Class {
        let c = CString::new(name).unwrap();
        unsafe { objc_getClass(c.as_ptr()) }
    }

    unsafe extern "C" fn source_operation_mask(
        _this: Id,
        _cmd: Sel,
        _session: Id,
        _context: isize,
    ) -> usize {
        NS_DRAG_OPERATION_COPY
    }

    unsafe extern "C" fn dragging_ended(
        this: Id,
        _cmd: Sel,
        _session: Id,
        _point: NSPoint,
        _operation: usize,
    ) {
        let entry = DRAG_CALLBACKS.with(|map| map.borrow_mut().remove(&(this as usize)));
        if let Some((staged, request_id, cb)) = entry {
            cb(DragEndResult::success(&staged, request_id));
        }
        unsafe {
            let release: unsafe extern "C" fn(Id, Sel) = transmute(objc_msgSend as *const ());
            release(this, sel("release"));
        }
    }

    fn drag_source_class() -> Class {
        static INIT: Once = Once::new();
        INIT.call_once(|| unsafe {
            let super_cls = cls("NSObject");
            let name = CString::new("ManifoldFileDragSource").unwrap();
            let pair = objc_allocateClassPair(super_cls, name.as_ptr(), 0);
            if !pair.is_null() {
                let mask_types = CString::new("Q@:@q").unwrap();
                let end_types = CString::new("v@:@{CGPoint=dd}Q").unwrap();
                class_addMethod(
                    pair,
                    sel("draggingSession:sourceOperationMaskForDraggingContext:"),
                    source_operation_mask as *const c_void,
                    mask_types.as_ptr(),
                );
                class_addMethod(
                    pair,
                    sel("draggingSession:endedAtPoint:operation:"),
                    dragging_ended as *const c_void,
                    end_types.as_ptr(),
                );
                objc_registerClassPair(pair);
            }
        });
        unsafe { cls("ManifoldFileDragSource") }
    }

    struct DeferredMacDrag {
        parent_nsview: usize,
        staged: StagedDragFile,
        request_id: Option<String>,
        on_end: Box<dyn FnOnce(DragEndResult)>,
    }

    unsafe extern "C" fn run_deferred_mac_drag(ctx: *mut c_void) {
        let job = unsafe { Box::from_raw(ctx as *mut DeferredMacDrag) };
        if let Err(err) = unsafe {
            begin_appkit_drag(
                job.parent_nsview as Id,
                job.staged.clone(),
                job.request_id.clone(),
                job.on_end,
            )
        } {
            let _ = err;
        }
    }

    /// Defer AppKit file drag initiation onto the main dispatch queue (off the WKWebView IPC callback).
    pub fn start_drag_deferred(
        parent_nsview: usize,
        staged: StagedDragFile,
        request_id: Option<String>,
        on_end: impl FnOnce(DragEndResult) + 'static,
    ) {
        let job = Box::new(DeferredMacDrag {
            parent_nsview,
            staged,
            request_id,
            on_end: Box::new(on_end),
        });
        unsafe {
            let main_q = (&raw const _dispatch_main_q).cast_mut();
            dispatch_async_f(main_q, Box::into_raw(job).cast(), run_deferred_mac_drag);
        }
    }

    unsafe fn begin_appkit_drag(
        view: Id,
        staged: StagedDragFile,
        request_id: Option<String>,
        on_end: Box<dyn FnOnce(DragEndResult)>,
    ) -> Result<(), FileDragError> {
        if view.is_null() {
            on_end(DragEndResult::failure(
                Some(&staged),
                request_id,
                "missing NSView for AppKit drag session",
            ));
            return Err(FileDragError::Platform("null NSView".into()));
        }

        let ns_event_cls = unsafe { cls("NSEvent") };
        let pressed_fn: unsafe extern "C" fn(Class, Sel) -> usize =
            unsafe { transmute(objc_msgSend as *const ()) };
        let pressed = unsafe { pressed_fn(ns_event_cls, sel("pressedMouseButtons")) };
        if (pressed & 1) == 0 {
            on_end(DragEndResult::failure(
                Some(&staged),
                request_id,
                "left mouse button is not pressed",
            ));
            return Err(FileDragError::Platform(
                "left mouse button not pressed".into(),
            ));
        }

        let Ok(path_c) = CString::new(staged.path.to_string_lossy().as_ref()) else {
            on_end(DragEndResult::failure(
                Some(&staged),
                request_id,
                "staged path contains NUL",
            ));
            return Err(FileDragError::InvalidRequest(
                "staged path contains NUL".into(),
            ));
        };
        let ns_string_cls = unsafe { cls("NSString") };
        let string_with_utf8: unsafe extern "C" fn(Class, Sel, *const c_char) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        let ns_path = unsafe {
            string_with_utf8(ns_string_cls, sel("stringWithUTF8String:"), path_c.as_ptr())
        };

        let ns_url_cls = unsafe { cls("NSURL") };
        let file_url_fn: unsafe extern "C" fn(Class, Sel, Id) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        let ns_url = unsafe { file_url_fn(ns_url_cls, sel("fileURLWithPath:"), ns_path) };

        let alloc_fn: unsafe extern "C" fn(Class, Sel) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        let init_writer_fn: unsafe extern "C" fn(Id, Sel, Id) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        let drag_item_cls = unsafe { cls("NSDraggingItem") };
        let item = unsafe {
            let raw = alloc_fn(drag_item_cls, sel("alloc"));
            init_writer_fn(raw, sel("initWithPasteboardWriter:"), ns_url)
        };

        let window_fn: unsafe extern "C" fn(Id, Sel) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        let window = unsafe { window_fn(view, sel("window")) };
        let win_num_fn: unsafe extern "C" fn(Id, Sel) -> isize =
            unsafe { transmute(objc_msgSend as *const ()) };
        let win_num = if window.is_null() {
            0
        } else {
            unsafe { win_num_fn(window, sel("windowNumber")) }
        };

        let mouse_loc_fn: unsafe extern "C" fn(Class, Sel) -> NSPoint =
            unsafe { transmute(objc_msgSend as *const ()) };
        let screen_pt = unsafe { mouse_loc_fn(ns_event_cls, sel("mouseLocation")) };
        let win_pt = if window.is_null() {
            screen_pt
        } else {
            let convert_fn: unsafe extern "C" fn(Id, Sel, NSPoint) -> NSPoint =
                unsafe { transmute(objc_msgSend as *const ()) };
            unsafe { convert_fn(window, sel("convertPointFromScreen:"), screen_pt) }
        };

        let set_frame_fn: unsafe extern "C" fn(Id, Sel, NSRect, Id) =
            unsafe { transmute(objc_msgSend as *const ()) };
        let drag_frame = NSRect {
            origin: NSPoint {
                x: win_pt.x - 16.0,
                y: win_pt.y - 16.0,
            },
            size: NSSize {
                width: 32.0,
                height: 32.0,
            },
        };
        unsafe {
            set_frame_fn(
                item,
                sel("setDraggingFrame:contents:"),
                drag_frame,
                ptr::null_mut(),
            )
        };

        let make_event_fn: unsafe extern "C" fn(
            Class,
            Sel,
            usize,
            NSPoint,
            usize,
            f64,
            isize,
            Id,
            isize,
            isize,
            f32,
        ) -> Id = unsafe { transmute(objc_msgSend as *const ()) };
        let drag_event = unsafe {
            make_event_fn(
                ns_event_cls,
                sel(
                    "mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:",
                ),
                NS_EVENT_TYPE_LEFT_MOUSE_DRAGGED,
                win_pt,
                0,
                0.0,
                win_num,
                ptr::null_mut(),
                0,
                1,
                1.0,
            )
        };

        let ns_array_cls = unsafe { cls("NSArray") };
        let array_with_obj: unsafe extern "C" fn(Class, Sel, Id) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        let items = unsafe { array_with_obj(ns_array_cls, sel("arrayWithObject:"), item) };

        let init_fn: unsafe extern "C" fn(Id, Sel) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        let src_cls = drag_source_class();
        let source = unsafe {
            let raw = alloc_fn(src_cls, sel("alloc"));
            init_fn(raw, sel("init"))
        };
        DRAG_CALLBACKS.with(|map| {
            map.borrow_mut().insert(
                source as usize,
                (staged.clone(), request_id.clone(), on_end),
            );
        });

        let begin_fn: unsafe extern "C" fn(Id, Sel, Id, Id, Id) -> Id =
            unsafe { transmute(objc_msgSend as *const ()) };
        let session = unsafe {
            begin_fn(
                view,
                sel("beginDraggingSessionWithItems:event:source:"),
                items,
                drag_event,
                source,
            )
        };

        let release: unsafe extern "C" fn(Id, Sel) =
            unsafe { transmute(objc_msgSend as *const ()) };
        unsafe { release(item, sel("release")) };

        if session.is_null() {
            let entry = DRAG_CALLBACKS.with(|map| map.borrow_mut().remove(&(source as usize)));
            unsafe { release(source, sel("release")) };
            if let Some((staged, req_id, cb)) = entry {
                cb(DragEndResult::failure(
                    Some(&staged),
                    req_id,
                    "beginDraggingSessionWithItems returned nil",
                ));
            }
            return Err(FileDragError::Platform(
                "beginDraggingSessionWithItems returned nil".into(),
            ));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_stage_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "manifold-file-drag-test-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn sanitize_filename_blocks_path_traversal_and_reserved_names() {
        let (slug, ext) = DragStageDir::sanitize_filename("../../etc/passwd");
        assert_eq!(slug, "passwd");
        assert_eq!(ext, "wav");
        assert!(!slug.contains(".."));
        assert!(!slug.contains('/'));
        assert!(!slug.contains('\\'));

        let (slug_win, ext_win) =
            DragStageDir::sanitize_filename(r"C:\Users\..\..\Evil Kick (Hard)!!.WAV");
        assert_eq!(slug_win, "evil-kick-hard");
        assert_eq!(ext_win, "wav");

        let (slug_nul, ext_nul) = DragStageDir::sanitize_filename("dir/\0../sub/snare\0.wav");
        assert_eq!(slug_nul, "snare");
        assert_eq!(ext_nul, "wav");

        let (slug_reserved, ext_reserved) = DragStageDir::sanitize_filename("CON.wav");
        assert_eq!(slug_reserved, "clip");
        assert_eq!(ext_reserved, "wav");

        let (slug_dots, ext_dots) = DragStageDir::sanitize_filename("../../../..");
        assert_eq!(slug_dots, "clip");
        assert_eq!(ext_dots, "wav");
    }

    #[test]
    fn stage_bytes_atomic_deduplicates_by_digest_and_persists() {
        let root = temp_stage_dir("stage");
        let dir = DragStageDir::new(&root);
        let wav_like = b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00data";

        let first = dir
            .stage_bytes("../../Heavy Kick 808.wav", wav_like)
            .unwrap();
        assert!(!first.reused);
        assert!(first.path.is_file());
        assert_eq!(first.path.parent(), Some(root.as_path()));
        assert!(first.filename.starts_with("heavy-kick-808-"));
        assert!(first.filename.ends_with(".wav"));
        assert_eq!(first.sha256.len(), 64);
        assert_eq!(fs::read(&first.path).unwrap(), wav_like);

        // No leftover `.tmp-*` files after atomic rename.
        for entry in fs::read_dir(&root).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            assert!(!name.contains(".tmp-"), "leftover temp file {name}");
        }

        // Identical content deduplicates cleanly without rewriting.
        let second = dir.stage_bytes("Heavy Kick 808.wav", wav_like).unwrap();
        assert!(second.reused);
        assert_eq!(second.path, first.path);
        assert_eq!(second.sha256, first.sha256);

        // Different content with the same suggested name produces a distinct digest filename.
        let mut altered = wav_like.to_vec();
        altered[0] ^= 0x01;
        let third = dir.stage_bytes("Heavy Kick 808.wav", &altered).unwrap();
        assert!(!third.reused);
        assert_ne!(third.path, first.path);
        assert!(third.path.is_file());

        // Persistent retention: dropping `DragStageDir` MUST NOT delete staged files!
        let retained_path = first.path.clone();
        drop(dir);
        assert!(
            retained_path.is_file(),
            "staged file must persist after DragStageDir drop for async DAW import"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sha256_and_uri_and_base64_helpers_match_standards() {
        // FIPS 180-4 standard SHA-256 test vectors.
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );

        let uri = file_uri(Path::new("/tmp/my clip #1.wav"));
        assert_eq!(uri, "file:///tmp/my%20clip%20%231.wav");
        assert_eq!(
            uri_list_payload(&[Path::new("/tmp/a.wav")]),
            "file:///tmp/a.wav\r\n"
        );

        assert_eq!(decode_base64_bounded("SGVsbG8=", 16).unwrap(), b"Hello");
        assert!(matches!(
            decode_base64_bounded("SGVsbG8=", 4),
            Err(FileDragError::PayloadTooLarge { .. })
        ));
        assert!(matches!(
            decode_base64_bounded("!!!", 16),
            Err(FileDragError::InvalidBase64)
        ));

        let script = host_drag_ended_script(&DragEndResult::failure(
            None,
            Some("req-1".into()),
            "cancelled",
        ));
        assert!(script.contains("hostDragEnded"));
        assert!(script.contains("manifoldHostDragEnded"));
        assert!(script.contains("\"ok\":false"));
    }

    #[test]
    fn start_file_drag_ipc_parser_validates_payload_and_kind() {
        let body = r#"{"kind":"startFileDrag","filename":"../kick 909.wav","dataBase64":"UklGRg==","requestId":"drag-7"}"#;
        assert!(looks_like_start_file_drag_body(body));
        let val: serde_json::Value = serde_json::from_str(body).unwrap();
        assert!(is_start_file_drag_message(&val));
        let req = parse_start_file_drag_message(&val).unwrap();
        assert_eq!(req.filename, "../kick 909.wav");
        assert_eq!(req.bytes, b"RIFF");
        assert_eq!(req.mime, "audio/wav");
        assert_eq!(req.request_id.as_deref(), Some("drag-7"));

        let other: serde_json::Value = serde_json::from_str(r#"{"kind":"editor-ready"}"#).unwrap();
        assert!(!is_start_file_drag_message(&other));
        assert!(!looks_like_start_file_drag_body(
            r#"{"kind":"editor-ready"}"#
        ));
        assert!(matches!(
            parse_start_file_drag_message(&other),
            Err(FileDragError::InvalidRequest(_))
        ));
    }
}
