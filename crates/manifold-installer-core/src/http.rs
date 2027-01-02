//! Zero-CMake HTTP/HTTPS transport matching `manifold-plugin-host/src/diagnostics.rs`.
//!
//! - `http://` -> pure-Rust `TcpStream` HTTP/1.1 client (supports `Content-Length`,
//!   strict `Transfer-Encoding: chunked`, and streaming file downloads with live SHA-256).
//! - `https://` on Windows -> streaming `WinHttp` via `windows-sys`.
//! - `https://` on Linux/macOS -> `curl` (`-q --globoff --proto =https --proto-redir =https`)
//!   probing standard + NixOS paths with a mode-`0600` temporary config file so bearer
//!   tokens never appear in `ps`.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::archive::hex_lower;
use crate::model::InstallerError;

/// Default HTTP request timeout for JSON endpoints.
pub const DEFAULT_JSON_TIMEOUT: Duration = Duration::from_secs(15);
/// Default HTTP timeout for binary plug-in archive downloads.
pub const DEFAULT_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);

/// Canonical `(scheme, host, port)` tuple used to enforce same-origin bearer
/// credential boundaries and reject HTTPS-to-HTTP downgrades.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginKey {
    pub scheme: String,
    pub host: String,
    pub port: u16,
}

impl OriginKey {
    /// Parse an absolute `http://` or `https://` URL into its canonical origin.
    pub fn parse(url: &str) -> Result<Self, InstallerError> {
        let trimmed = url.trim();
        let (scheme, default_port, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
            ("https", 443u16, r)
        } else if let Some(r) = trimmed.strip_prefix("http://") {
            ("http", 80u16, r)
        } else {
            return Err(InstallerError::InvalidInput(format!(
                "unsupported URL scheme: {url}"
            )));
        };
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') {
            return Err(InstallerError::InvalidInput(format!(
                "invalid URL authority: {url}"
            )));
        }
        let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
            let Some(end) = bracketed.find(']') else {
                return Err(InstallerError::InvalidInput(format!(
                    "unterminated IPv6 host in URL: {url}"
                )));
            };
            let ip = &bracketed[..end];
            let after = &bracketed[end + 1..];
            let port = if after.is_empty() {
                default_port
            } else if let Some(p) = after.strip_prefix(':') {
                p.parse::<u16>().map_err(|_| {
                    InstallerError::InvalidInput(format!("invalid port in URL: {url}"))
                })?
            } else {
                return Err(InstallerError::InvalidInput(format!(
                    "invalid host suffix in URL: {url}"
                )));
            };
            (ip.to_ascii_lowercase(), port)
        } else if let Some((h, p)) = authority.rsplit_once(':') {
            let port = p
                .parse::<u16>()
                .map_err(|_| InstallerError::InvalidInput(format!("invalid port in URL: {url}")))?;
            (h.to_ascii_lowercase(), port)
        } else {
            (authority.to_ascii_lowercase(), default_port)
        };
        if host.is_empty() {
            return Err(InstallerError::InvalidInput(format!(
                "empty host in URL: {url}"
            )));
        }
        Ok(Self {
            scheme: scheme.to_owned(),
            host,
            port,
        })
    }

    /// True if the host is strictly loopback (`127.0.0.1`, `::1`, `localhost`).
    pub fn is_loopback(&self) -> bool {
        if self.host == "localhost" {
            return true;
        }
        self.host
            .parse::<IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
    }

    /// True if bearer credentials may be transmitted to this origin (HTTPS or
    /// explicit loopback HTTP for local testing).
    pub fn allows_credentials(&self) -> bool {
        self.scheme == "https" || (self.scheme == "http" && self.is_loopback())
    }

    pub fn base_url(&self) -> String {
        let host_fmt = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let is_default = (self.scheme == "https" && self.port == 443)
            || (self.scheme == "http" && self.port == 80);
        if is_default {
            format!("{}://{host_fmt}", self.scheme)
        } else {
            format!("{}://{host_fmt}:{}", self.scheme, self.port)
        }
    }
}

/// Validate a request URL and determine whether `bearer_token` may be sent to
/// it given the caller's pinned authenticated origin. Rejects non-loopback
/// plain HTTP when credentials would be required or when downgrading from HTTPS.
pub fn scoped_bearer_for_url<'a>(
    pinned_origin: &OriginKey,
    target_url: &str,
    bearer_token: &'a str,
) -> Result<Option<&'a str>, InstallerError> {
    let target = OriginKey::parse(target_url)?;
    if pinned_origin.scheme == "https" && target.scheme != "https" {
        return Err(InstallerError::Http(format!(
            "refusing insecure scheme downgrade from https to {} for {target_url}",
            target.scheme
        )));
    }
    if target == *pinned_origin {
        if !target.allows_credentials() {
            return Err(InstallerError::Http(format!(
                "refusing to send bearer token over non-loopback plain HTTP ({target_url})"
            )));
        }
        let tok = bearer_token.trim();
        if tok.is_empty() {
            Ok(None)
        } else {
            Ok(Some(tok))
        }
    } else {
        // Different host/port/scheme (e.g. signed CDN URL): strip hub bearer token.
        Ok(None)
    }
}

/// In-memory HTTP response returned by [`HttpTransport::get_bytes`].
#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

/// Metadata returned by [`HttpTransport::download_to_file`].
#[derive(Clone, Debug)]
pub struct DownloadResult {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub bytes_written: u64,
    pub sha256_hex: String,
}

impl DownloadResult {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

/// Pluggable HTTP transport port for installer requests.
pub trait HttpTransport: Send + Sync {
    fn get_bytes(
        &self,
        url: &str,
        bearer_token: Option<&str>,
        timeout: Duration,
    ) -> Result<HttpResponse, InstallerError>;

    fn download_to_file(
        &self,
        url: &str,
        bearer_token: Option<&str>,
        dest_path: &Path,
        timeout: Duration,
    ) -> Result<DownloadResult, InstallerError>;
}

/// Default zero-CMake system HTTP transport.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemHttpTransport;

impl HttpTransport for SystemHttpTransport {
    fn get_bytes(
        &self,
        url: &str,
        bearer_token: Option<&str>,
        timeout: Duration,
    ) -> Result<HttpResponse, InstallerError> {
        let origin = OriginKey::parse(url)?;
        if bearer_token.is_some_and(|t| !t.trim().is_empty()) && !origin.allows_credentials() {
            return Err(InstallerError::Http(format!(
                "refusing to transmit bearer token over non-loopback HTTP: {url}"
            )));
        }
        if origin.scheme == "http" {
            return plain_http_get_bytes(url, bearer_token, timeout);
        }
        if origin.scheme == "https" {
            #[cfg(target_os = "windows")]
            {
                return winhttp_get_bytes(url, bearer_token, timeout);
            }
            #[cfg(unix)]
            {
                return curl_get_bytes(url, bearer_token, timeout);
            }
            #[cfg(not(any(unix, target_os = "windows")))]
            {
                let _ = (bearer_token, timeout);
                return Err(InstallerError::Unsupported(
                    "HTTPS transport unavailable on this target".into(),
                ));
            }
        }
        Err(InstallerError::InvalidInput(format!(
            "unsupported URL scheme: {url}"
        )))
    }

    fn download_to_file(
        &self,
        url: &str,
        bearer_token: Option<&str>,
        dest_path: &Path,
        timeout: Duration,
    ) -> Result<DownloadResult, InstallerError> {
        let origin = OriginKey::parse(url)?;
        if bearer_token.is_some_and(|t| !t.trim().is_empty()) && !origin.allows_credentials() {
            return Err(InstallerError::Http(format!(
                "refusing to transmit bearer token over non-loopback HTTP: {url}"
            )));
        }
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)?;
        }
        if origin.scheme == "http" {
            return plain_http_download(url, bearer_token, dest_path, timeout);
        }
        if origin.scheme == "https" {
            #[cfg(target_os = "windows")]
            {
                return winhttp_download_to_file(url, bearer_token, dest_path, timeout);
            }
            #[cfg(unix)]
            {
                return curl_download_to_file(url, bearer_token, dest_path, timeout);
            }
            #[cfg(not(any(unix, target_os = "windows")))]
            {
                let _ = (bearer_token, dest_path, timeout);
                return Err(InstallerError::Unsupported(
                    "HTTPS download unavailable on this target".into(),
                ));
            }
        }
        Err(InstallerError::InvalidInput(format!(
            "unsupported URL scheme: {url}"
        )))
    }
}

fn parse_http_url(url: &str) -> Result<(String, String, String), InstallerError> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| InstallerError::InvalidInput(format!("expected http:// URL: {url}")))?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let addr = if host_port.contains(':') && !host_port.ends_with(']') {
        host_port.to_owned()
    } else {
        format!("{host_port}:80")
    };
    Ok((host_port.to_owned(), addr, path.to_owned()))
}

type PlainHttpHead = (u16, BTreeMap<String, String>, BufReader<TcpStream>);

fn open_plain_http(
    url: &str,
    bearer_token: Option<&str>,
    timeout: Duration,
) -> Result<PlainHttpHead, InstallerError> {
    let (host_header, addr_str, path) = parse_http_url(url)?;
    if host_header.contains(['\r', '\n']) || path.contains(['\r', '\n']) {
        return Err(InstallerError::InvalidInput(
            "HTTP URL contains CR/LF control characters".into(),
        ));
    }
    let addr = addr_str
        .to_socket_addrs()
        .map_err(|e| InstallerError::Http(format!("DNS resolve failed for {addr_str}: {e}")))?
        .next()
        .ok_or_else(|| InstallerError::Http(format!("no socket address for {addr_str}")))?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| InstallerError::Http(format!("connect failed for {addr_str}: {e}")))?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let mut req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host_header}\r\nUser-Agent: manifold-installer-core/{}\r\nAccept: */*\r\nConnection: close\r\n",
        env!("CARGO_PKG_VERSION")
    );
    if let Some(tok) = bearer_token.filter(|t| !t.trim().is_empty()) {
        let trimmed = tok.trim();
        if trimmed.contains(['\r', '\n']) {
            return Err(InstallerError::InvalidInput(
                "bearer token contains invalid newline characters".into(),
            ));
        }
        req.push_str(&format!("Authorization: Bearer {trimmed}\r\n"));
    }
    req.push_str("\r\n");

    stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.flush())
        .map_err(|e| InstallerError::Http(format!("write failed: {e}")))?;

    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader
        .read_line(&mut status_line)
        .map_err(|e| InstallerError::Http(format!("read status failed: {e}")))?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| {
            InstallerError::Http(format!("invalid HTTP status line: {}", status_line.trim()))
        })?;

    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| InstallerError::Http(format!("read headers failed: {e}")))?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }

    Ok((status, headers, reader))
}

fn stream_http_body<R: BufRead, W: Write>(
    headers: &BTreeMap<String, String>,
    mut reader: R,
    mut writer: W,
) -> Result<(u64, String), InstallerError> {
    let mut hasher = Sha256::new();
    let mut total = 0u64;

    let is_chunked = headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));

    if is_chunked {
        loop {
            let mut size_line = String::new();
            let n = reader
                .read_line(&mut size_line)
                .map_err(|e| InstallerError::Http(format!("chunk header read failed: {e}")))?;
            if n == 0 || !size_line.ends_with("\r\n") {
                return Err(InstallerError::Http(
                    "malformed chunked transfer encoding: missing CRLF after chunk size".into(),
                ));
            }
            let size_hex = size_line.split(';').next().unwrap_or("").trim();
            let chunk_size = usize::from_str_radix(size_hex, 16)
                .map_err(|_| InstallerError::Http(format!("invalid chunk size `{size_hex}`")))?;
            if chunk_size == 0 {
                // Consume bounded trailer headers until terminating CRLF.
                let mut trailer_lines = 0usize;
                loop {
                    let mut trailer = String::new();
                    let tn = reader.read_line(&mut trailer).map_err(|e| {
                        InstallerError::Http(format!("chunk trailer read failed: {e}"))
                    })?;
                    if tn == 0 {
                        return Err(InstallerError::Http(
                            "truncated chunked transfer encoding: missing final CRLF".into(),
                        ));
                    }
                    if trailer == "\r\n" {
                        break;
                    }
                    trailer_lines += 1;
                    if trailer_lines > 64 || !trailer.ends_with("\r\n") {
                        return Err(InstallerError::Http(
                            "malformed or excessive chunked trailer headers".into(),
                        ));
                    }
                }
                break;
            }
            let mut remaining = chunk_size;
            let mut buf = [0u8; 32 * 1024];
            while remaining > 0 {
                let to_read = remaining.min(buf.len());
                reader
                    .read_exact(&mut buf[..to_read])
                    .map_err(|e| InstallerError::Http(format!("chunk body read failed: {e}")))?;
                writer.write_all(&buf[..to_read])?;
                hasher.update(&buf[..to_read]);
                total += to_read as u64;
                remaining -= to_read;
            }
            let mut delim = [0u8; 2];
            reader
                .read_exact(&mut delim)
                .map_err(|e| InstallerError::Http(format!("chunk CRLF read failed: {e}")))?;
            if &delim != b"\r\n" {
                return Err(InstallerError::Http(
                    "malformed chunked transfer encoding: expected CRLF after chunk payload".into(),
                ));
            }
        }
    } else if let Some(len) = headers
        .get("content-length")
        .and_then(|v| v.parse::<u64>().ok())
    {
        let mut remaining = len;
        let mut buf = [0u8; 64 * 1024];
        while remaining > 0 {
            let to_read = (remaining as usize).min(buf.len());
            let n = reader
                .read(&mut buf[..to_read])
                .map_err(|e| InstallerError::Http(format!("body read failed: {e}")))?;
            if n == 0 {
                return Err(InstallerError::Http(format!(
                    "unexpected EOF after {total} of {len} bytes"
                )));
            }
            writer.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            total += n as u64;
            remaining -= n as u64;
        }
    } else {
        let mut buf = [0u8; 64 * 1024];
        loop {
            let n = reader
                .read(&mut buf)
                .map_err(|e| InstallerError::Http(format!("body read failed: {e}")))?;
            if n == 0 {
                break;
            }
            writer.write_all(&buf[..n])?;
            hasher.update(&buf[..n]);
            total += n as u64;
        }
    }
    writer.flush()?;
    Ok((total, hex_lower(&hasher.finalize())))
}

fn plain_http_get_bytes(
    url: &str,
    bearer_token: Option<&str>,
    timeout: Duration,
) -> Result<HttpResponse, InstallerError> {
    let (status, headers, reader) = open_plain_http(url, bearer_token, timeout)?;
    let mut body = Vec::new();
    let _ = stream_http_body(&headers, reader, &mut body)?;
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

fn plain_http_download(
    url: &str,
    bearer_token: Option<&str>,
    dest_path: &Path,
    timeout: Duration,
) -> Result<DownloadResult, InstallerError> {
    let (status, headers, reader) = open_plain_http(url, bearer_token, timeout)?;
    let file = File::create(dest_path)?;
    let (bytes_written, sha256_hex) = stream_http_body(&headers, reader, file)?;
    Ok(DownloadResult {
        status,
        headers,
        bytes_written,
        sha256_hex,
    })
}

#[cfg(unix)]
fn find_curl_binary() -> Option<std::path::PathBuf> {
    let candidates = [
        "/usr/bin/curl",
        "/bin/curl",
        "/run/current-system/sw/bin/curl",
        "/nix/var/nix/profiles/default/bin/curl",
        "/opt/homebrew/bin/curl",
        "/usr/local/bin/curl",
    ];
    for c in candidates {
        let p = Path::new(c);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    if let Ok(path_env) = std::env::var("PATH") {
        for dir in path_env.split(':') {
            let p = Path::new(dir).join("curl");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(unix)]
fn parse_header_dump(raw: &str) -> (u16, BTreeMap<String, String>) {
    let mut status = 0u16;
    let mut headers = BTreeMap::new();
    for block in raw.split("\r\n\r\n") {
        let trimmed = block.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut lines = trimmed.lines();
        if let Some(first) = lines.next()
            && first.starts_with("HTTP/")
            && let Some(code) = first.split_whitespace().nth(1).and_then(|s| s.parse().ok())
        {
            status = code;
            headers.clear();
            for line in lines {
                if let Some((k, v)) = line.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                }
            }
        }
    }
    (status, headers)
}

#[cfg(unix)]
struct TempFileGuard(std::path::PathBuf);

#[cfg(unix)]
impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(unix)]
fn run_curl_to_file(
    url: &str,
    bearer_token: Option<&str>,
    dest_path: &Path,
    timeout: Duration,
) -> Result<(u16, BTreeMap<String, String>), InstallerError> {
    use std::fs::OpenOptions;
    use std::os::unix::fs::OpenOptionsExt;
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    let curl_bin =
        find_curl_binary().ok_or_else(|| InstallerError::Http("curl binary not found".into()))?;
    let secs = timeout.as_secs().max(1).to_string();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();

    let hdr_path = dest_path.with_extension(format!("hdr.{pid}.{ts}"));
    let _hdr_guard = TempFileGuard(hdr_path.clone());

    let mut cmd = Command::new(&curl_bin);
    // `-q` MUST be the very first argument so user ~/.curlrc cannot alter flags or leak auth.
    cmd.args([
        "-q",
        "--globoff",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--silent",
        "--show-error",
        "--location",
        "--max-time",
        &secs,
        "--connect-timeout",
        "15",
        "--dump-header",
    ])
    .arg(&hdr_path)
    .arg("--output")
    .arg(dest_path);

    let mut _cfg_guard = None;
    if let Some(tok) = bearer_token.filter(|t| !t.trim().is_empty()) {
        let trimmed = tok.trim();
        if trimmed.contains(['\r', '\n']) {
            return Err(InstallerError::InvalidInput(
                "bearer token contains invalid newline characters".into(),
            ));
        }
        let escaped = trimmed.replace('\\', "\\\\").replace('"', "\\\"");
        let cfg_path = dest_path.with_extension(format!("cfg.{pid}.{ts}"));
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&cfg_path)?;
        // Install cleanup guard immediately after exclusive open before any write.
        _cfg_guard = Some(TempFileGuard(cfg_path.clone()));
        writeln!(f, "header = \"Authorization: Bearer {escaped}\"")?;
        f.flush()?;
        drop(f);
        cmd.arg("--config").arg(&cfg_path);
    }

    cmd.arg("--").arg(url);
    let output = cmd
        .output()
        .map_err(|e| InstallerError::Http(format!("failed to spawn curl: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(InstallerError::Http(format!(
            "curl failed ({}): {}",
            output.status,
            stderr.trim()
        )));
    }
    let raw_headers = fs::read_to_string(&hdr_path).unwrap_or_default();
    Ok(parse_header_dump(&raw_headers))
}

#[cfg(unix)]
fn curl_download_to_file(
    url: &str,
    bearer_token: Option<&str>,
    dest_path: &Path,
    timeout: Duration,
) -> Result<DownloadResult, InstallerError> {
    let (status, headers) = run_curl_to_file(url, bearer_token, dest_path, timeout)?;
    let bytes_written = fs::metadata(dest_path)?.len();
    let sha256_hex = crate::archive::sha256_file_hex(dest_path)?;
    Ok(DownloadResult {
        status,
        headers,
        bytes_written,
        sha256_hex,
    })
}

#[cfg(unix)]
fn curl_get_bytes(
    url: &str,
    bearer_token: Option<&str>,
    timeout: Duration,
) -> Result<HttpResponse, InstallerError> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let body_path =
        std::env::temp_dir().join(format!("manifold-inst-get-{}-{ts}.tmp", std::process::id()));
    let _guard = TempFileGuard(body_path.clone());
    let (status, headers) = run_curl_to_file(url, bearer_token, &body_path, timeout)?;
    let body = fs::read(&body_path)?;
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

#[cfg(target_os = "windows")]
struct WinHttpHandleGuard(*mut std::ffi::c_void);

#[cfg(target_os = "windows")]
impl Drop for WinHttpHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Networking::WinHttp::WinHttpCloseHandle(self.0);
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn winhttp_stream_into<W: Write>(
    url: &str,
    bearer_token: Option<&str>,
    timeout: Duration,
    mut writer: W,
) -> Result<(u16, BTreeMap<String, String>, u64, String), InstallerError> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_RAW_HEADERS_CRLF,
        WINHTTP_QUERY_STATUS_CODE, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetTimeouts,
    };

    let origin = OriginKey::parse(url)?;
    if origin.scheme != "https" {
        return Err(InstallerError::InvalidInput("expected https:// URL".into()));
    }
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| InstallerError::InvalidInput("expected https:// URL".into()))?;
    let path = match rest.find('/') {
        Some(idx) => &rest[idx..],
        None => "/",
    };

    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let agent = wide("ManifoldInstaller/1.0");
    let host_w = wide(&origin.host);
    let verb_w = wide("GET");
    let path_w = wide(path);
    let headers_str = match bearer_token.filter(|t| !t.trim().is_empty()) {
        Some(tok) => {
            let trimmed = tok.trim();
            if trimmed.contains(['\r', '\n']) {
                return Err(InstallerError::InvalidInput(
                    "bearer token contains invalid newline characters".into(),
                ));
            }
            format!("Authorization: Bearer {trimmed}\r\n")
        }
        None => String::new(),
    };
    let headers_w = wide(&headers_str);
    let ms = timeout.as_millis().clamp(1000, i32::MAX as u128) as i32;

    unsafe {
        let session = WinHttpHandleGuard(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ));
        if session.0.is_null() {
            return Err(InstallerError::Http("WinHttpOpen failed".into()));
        }
        let _ = WinHttpSetTimeouts(session.0, ms, ms, ms, ms);

        let connect =
            WinHttpHandleGuard(WinHttpConnect(session.0, host_w.as_ptr(), origin.port, 0));
        if connect.0.is_null() {
            return Err(InstallerError::Http("WinHttpConnect failed".into()));
        }

        let request = WinHttpHandleGuard(WinHttpOpenRequest(
            connect.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ));
        if request.0.is_null() {
            return Err(InstallerError::Http("WinHttpOpenRequest failed".into()));
        }

        let ok_send = WinHttpSendRequest(
            request.0,
            if headers_str.is_empty() {
                null()
            } else {
                headers_w.as_ptr()
            },
            if headers_str.is_empty() {
                0
            } else {
                headers_str.encode_utf16().count() as u32
            },
            null_mut(),
            0,
            0,
            0,
        );
        if ok_send == 0 || WinHttpReceiveResponse(request.0, null_mut()) == 0 {
            return Err(InstallerError::Http("WinHttp request failed".into()));
        }

        let mut status_buf = [0u16; 16];
        let mut status_len = (status_buf.len() * 2) as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE,
            null(),
            status_buf.as_mut_ptr().cast(),
            &mut status_len,
            null_mut(),
        ) == 0
        {
            return Err(InstallerError::Http(
                "WinHttpQueryHeaders status query failed".into(),
            ));
        }
        let status_str = String::from_utf16_lossy(&status_buf[..(status_len as usize / 2)]);
        let status = status_str
            .trim_matches('\0')
            .trim()
            .parse::<u16>()
            .unwrap_or(0);

        let mut hdr_len: u32 = 0;
        let _ = WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_RAW_HEADERS_CRLF,
            null(),
            null_mut(),
            &mut hdr_len,
            null_mut(),
        );
        let mut headers = BTreeMap::new();
        if hdr_len > 0 {
            let mut hdr_buf = vec![0u16; (hdr_len as usize / 2) + 1];
            if WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                null(),
                hdr_buf.as_mut_ptr().cast(),
                &mut hdr_len,
                null_mut(),
            ) != 0
            {
                let raw = String::from_utf16_lossy(&hdr_buf[..(hdr_len as usize / 2)]);
                for line in raw.lines().skip(1) {
                    if let Some((k, v)) = line.split_once(':') {
                        headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                    }
                }
            }
        }

        let mut hasher = Sha256::new();
        let mut total = 0u64;
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(request.0, &mut avail) == 0 {
                return Err(InstallerError::Http(
                    "WinHttpQueryDataAvailable failed mid-stream".into(),
                ));
            }
            if avail == 0 {
                break;
            }
            let mut chunk = vec![0u8; avail as usize];
            let mut read: u32 = 0;
            if WinHttpReadData(request.0, chunk.as_mut_ptr().cast(), avail, &mut read) == 0 {
                return Err(InstallerError::Http(
                    "WinHttpReadData failed mid-stream".into(),
                ));
            }
            if read == 0 {
                break;
            }
            let slice = &chunk[..read as usize];
            writer.write_all(slice)?;
            hasher.update(slice);
            total += read as u64;
        }
        writer.flush()?;

        Ok((status, headers, total, hex_lower(&hasher.finalize())))
    }
}

#[cfg(target_os = "windows")]
fn winhttp_get_bytes(
    url: &str,
    bearer_token: Option<&str>,
    timeout: Duration,
) -> Result<HttpResponse, InstallerError> {
    let mut body = Vec::new();
    let (status, headers, _, _) = winhttp_stream_into(url, bearer_token, timeout, &mut body)?;
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

#[cfg(target_os = "windows")]
fn winhttp_download_to_file(
    url: &str,
    bearer_token: Option<&str>,
    dest_path: &Path,
    timeout: Duration,
) -> Result<DownloadResult, InstallerError> {
    let file = File::create(dest_path)?;
    let (status, headers, bytes_written, sha256_hex) =
        winhttp_stream_into(url, bearer_token, timeout, file)?;
    Ok(DownloadResult {
        status,
        headers,
        bytes_written,
        sha256_hex,
    })
}
