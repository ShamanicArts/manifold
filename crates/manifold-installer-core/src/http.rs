//! Zero-CMake HTTP/HTTPS transport port matching `manifold-plugin-host/src/diagnostics.rs`.
//!
//! - `http://` -> pure-Rust `TcpStream` HTTP/1.1 client (supports `Content-Length`,
//!   `Transfer-Encoding: chunked`, and streaming file downloads with live SHA-256).
//! - `https://` on Windows -> `WinHttp` via `windows-sys`.
//! - `https://` on Linux/macOS -> `curl` probing standard + NixOS paths with a
//!   mode-`0600` temporary config file so bearer tokens never appear in `ps`.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::archive::hex_lower;
use crate::model::InstallerError;

/// Default HTTP request timeout for JSON endpoints.
pub const DEFAULT_JSON_TIMEOUT: Duration = Duration::from_secs(15);
/// Default HTTP timeout for binary plug-in archive downloads.
pub const DEFAULT_DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(180);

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

/// Pluggable HTTP transport port for installer requests (allows deterministic
/// mock transports in unit tests or custom enterprise proxy adapters).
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
        if url.starts_with("http://") {
            return plain_http_get_bytes(url, bearer_token, timeout);
        }
        if url.starts_with("https://") {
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
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)?;
        }
        if url.starts_with("http://") {
            return plain_http_download(url, bearer_token, dest_path, timeout);
        }
        if url.starts_with("https://") {
            #[cfg(target_os = "windows")]
            {
                let resp = winhttp_get_bytes(url, bearer_token, timeout)?;
                let sha = crate::archive::sha256_bytes_hex(&resp.body);
                fs::write(dest_path, &resp.body)?;
                return Ok(DownloadResult {
                    status: resp.status,
                    headers: resp.headers,
                    bytes_written: resp.body.len() as u64,
                    sha256_hex: sha,
                });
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
    let addr = if host_port.contains(':') {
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
        req.push_str(&format!("Authorization: Bearer {}\r\n", tok.trim()));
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
            reader
                .read_line(&mut size_line)
                .map_err(|e| InstallerError::Http(format!("chunk header read failed: {e}")))?;
            let size_hex = size_line.split(';').next().unwrap_or("").trim();
            let chunk_size = usize::from_str_radix(size_hex, 16)
                .map_err(|_| InstallerError::Http(format!("invalid chunk size `{size_hex}`")))?;
            if chunk_size == 0 {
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
            let mut crlf = String::new();
            let _ = reader.read_line(&mut crlf);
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
    // If redirects occurred, keep the final header block.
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
    cmd.args([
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
        let escaped = tok.trim().replace('\\', "\\\\").replace('"', "\\\"");
        let cfg_path = dest_path.with_extension(format!("cfg.{pid}.{ts}"));
        let mut f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&cfg_path)?;
        writeln!(f, "header = \"Authorization: Bearer {escaped}\"")?;
        cmd.arg("--config").arg(&cfg_path);
        _cfg_guard = Some(TempFileGuard(cfg_path));
    }

    cmd.arg(url);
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
fn winhttp_get_bytes(
    url: &str,
    bearer_token: Option<&str>,
    timeout: Duration,
) -> Result<HttpResponse, InstallerError> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_RAW_HEADERS_CRLF,
        WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    };

    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| InstallerError::InvalidInput("expected https:// URL".into()))?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().unwrap_or(443)),
        None => (host_port, 443),
    };

    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let agent = wide("ManifoldInstaller/1.0");
    let host_w = wide(host);
    let verb_w = wide("GET");
    let path_w = wide(path);
    let headers_str = match bearer_token.filter(|t| !t.trim().is_empty()) {
        Some(tok) => format!("Authorization: Bearer {}\r\n", tok.trim()),
        None => String::new(),
    };
    let headers_w = wide(&headers_str);
    let ms = timeout.as_millis().clamp(1000, i32::MAX as u128) as i32;

    unsafe {
        let session = WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        );
        if session.is_null() {
            return Err(InstallerError::Http("WinHttpOpen failed".into()));
        }
        let _ = WinHttpSetTimeouts(session, ms, ms, ms, ms);

        let connect = WinHttpConnect(session, host_w.as_ptr(), port, 0);
        if connect.is_null() {
            WinHttpCloseHandle(session);
            return Err(InstallerError::Http("WinHttpConnect failed".into()));
        }

        let request = WinHttpOpenRequest(
            connect,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err(InstallerError::Http("WinHttpOpenRequest failed".into()));
        }

        let ok_send = WinHttpSendRequest(
            request,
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
        if ok_send == 0 || WinHttpReceiveResponse(request, null_mut()) == 0 {
            WinHttpCloseHandle(request);
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return Err(InstallerError::Http("WinHttp request failed".into()));
        }

        let mut status_buf = [0u16; 16];
        let mut status_len = (status_buf.len() * 2) as u32;
        let _ = WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE,
            null(),
            status_buf.as_mut_ptr().cast(),
            &mut status_len,
            null_mut(),
        );
        let status_str = String::from_utf16_lossy(&status_buf[..(status_len as usize / 2)]);
        let status = status_str
            .trim_matches('\0')
            .trim()
            .parse::<u16>()
            .unwrap_or(0);

        let mut hdr_len: u32 = 0;
        let _ = WinHttpQueryHeaders(
            request,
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
                request,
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

        let mut body = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if WinHttpQueryDataAvailable(request, &mut avail) == 0 || avail == 0 {
                break;
            }
            let mut chunk = vec![0u8; avail as usize];
            let mut read: u32 = 0;
            if WinHttpReadData(request, chunk.as_mut_ptr().cast(), avail, &mut read) == 0
                || read == 0
            {
                break;
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }

        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);

        Ok(HttpResponse {
            status,
            headers,
            body,
        })
    }
}
