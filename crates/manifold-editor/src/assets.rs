//! Embedded standard Manifold web editor renderer and lightweight local HTTP server.
//!
//! Published crates.io releases of `manifold-editor` embed the standard web face
//! bundle (`index.html`, `editor.js`, `editor.css`, `modules.json`) so Rust
//! applications and plug-ins can host or serve Manifold's web UI without a
//! monorepo checkout.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/embedded_assets.rs"));
}

/// Returns `true` when this build includes the embedded standard Manifold web UI bundle.
pub fn has_embedded_assets() -> bool {
    generated::HAS_EMBEDDED_ASSETS
}

/// Look up one file from the embedded standard Manifold web UI bundle.
pub fn embedded_asset(path: &str) -> Option<(&'static [u8], &'static str)> {
    if !generated::HAS_EMBEDDED_ASSETS {
        return None;
    }
    let clean = path
        .split('?')
        .next()
        .unwrap_or(path)
        .trim_start_matches('/');
    let clean = if clean.is_empty() {
        "index.html"
    } else {
        clean
    };
    match clean {
        "index.html" => Some((generated::INDEX_HTML, "text/html; charset=utf-8")),
        "editor.js" => Some((generated::EDITOR_JS, "text/javascript; charset=utf-8")),
        "editor.css" => Some((generated::EDITOR_CSS, "text/css; charset=utf-8")),
        "modules.json" => Some((generated::MODULES_JSON, "application/json")),
        _ => None,
    }
}

/// Write the embedded standard web UI bundle (`index.html`, `editor.js`,
/// `editor.css`, `modules.json`) into `dir`. Returns `Ok(false)` if this build
/// does not contain embedded assets.
pub fn write_embedded_assets(dir: &Path) -> io::Result<bool> {
    if !generated::HAS_EMBEDDED_ASSETS {
        return Ok(false);
    }
    fs::create_dir_all(dir)?;
    fs::write(dir.join("index.html"), generated::INDEX_HTML)?;
    fs::write(dir.join("editor.js"), generated::EDITOR_JS)?;
    fs::write(dir.join("editor.css"), generated::EDITOR_CSS)?;
    fs::write(dir.join("modules.json"), generated::MODULES_JSON)?;
    Ok(true)
}

fn is_loopback_host(host: &str) -> bool {
    let bare = host
        .strip_prefix('[')
        .and_then(|rest| rest.split(']').next())
        .unwrap_or_else(|| host.split(':').next().unwrap_or(""));
    matches!(bare, "127.0.0.1" | "localhost" | "::1")
}

fn mime_for_path(path: &Path) -> &'static str {
    match path.extension().and_then(|s| s.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    }
}

/// Background loopback HTTP server serving an optional disk directory with
/// fallback to the embedded standard Manifold web UI bundle.
pub struct WebAssetServer {
    address: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl WebAssetServer {
    /// Start serving on an ephemeral `127.0.0.1:0` port.
    ///
    /// If `custom_root` is provided, files present under `custom_root` take
    /// precedence over embedded assets.
    pub fn start(custom_root: Option<PathBuf>) -> io::Result<Self> {
        let root = match custom_root {
            Some(dir) => Some(fs::canonicalize(dir)?),
            None => None,
        };
        if root.is_none() && !has_embedded_assets() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no custom web asset directory provided and embedded Manifold web UI assets are not present in this build",
            ));
        }
        let server = tiny_http::Server::http("127.0.0.1:0")
            .map_err(|err| io::Error::other(err.to_string()))?;
        let address = format!("http://{}", server.server_addr());
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            while !flag.load(Ordering::Acquire) {
                match server.recv_timeout(Duration::from_millis(25)) {
                    Ok(Some(request)) => {
                        let host_ok = request
                            .headers()
                            .iter()
                            .find(|h| h.field.equiv("Host"))
                            .is_some_and(|h| is_loopback_host(h.value.as_str()));
                        if !host_ok {
                            let _ = request.respond(
                                tiny_http::Response::from_string(
                                    "Forbidden: loopback Host required",
                                )
                                .with_status_code(403),
                            );
                            continue;
                        }
                        let url_path = request.url().split('?').next().unwrap_or("/");
                        let rel = url_path.trim_start_matches('/');
                        let rel = if rel.is_empty() { "index.html" } else { rel };
                        let disk = root.as_ref().and_then(|dir| {
                            let full = fs::canonicalize(dir.join(rel)).ok()?;
                            if full.starts_with(dir) && full.is_file() {
                                let bytes = fs::read(&full).ok()?;
                                Some((bytes, mime_for_path(&full)))
                            } else {
                                None
                            }
                        });
                        let response = if let Some((bytes, ct)) = disk {
                            let mut resp = tiny_http::Response::from_data(bytes);
                            if let Ok(h) = tiny_http::Header::from_bytes("Content-Type", ct) {
                                resp.add_header(h);
                            }
                            resp
                        } else if let Some((bytes, ct)) = embedded_asset(rel) {
                            let mut resp = tiny_http::Response::from_data(bytes.to_vec());
                            if let Ok(h) = tiny_http::Header::from_bytes("Content-Type", ct) {
                                resp.add_header(h);
                            }
                            resp
                        } else {
                            tiny_http::Response::from_string("Asset not found")
                                .with_status_code(404)
                        };
                        let _ = request.respond(response);
                    }
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            address,
            stop,
            thread: Some(thread),
        })
    }

    /// Base URL (`http://127.0.0.1:<port>`).
    pub fn url(&self) -> &str {
        &self.address
    }
}

impl Drop for WebAssetServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    #[test]
    fn embedded_server_serves_standard_assets_when_present() {
        if !has_embedded_assets() {
            return;
        }
        let server = WebAssetServer::start(None).expect("start embedded web asset server");
        let addr = server.url().trim_start_matches("http://");
        let mut stream = TcpStream::connect(addr).expect("connect to WebAssetServer");
        stream
            .write_all(b"GET /index.html HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with("HTTP/1.1 200"));
        assert!(resp.contains("editor.js"));

        let mut evil = TcpStream::connect(addr).expect("connect to WebAssetServer");
        evil.write_all(
            b"GET /index.html HTTP/1.1\r\nHost: evil.example\r\nConnection: close\r\n\r\n",
        )
        .unwrap();
        let mut evil_resp = String::new();
        evil.read_to_string(&mut evil_resp).unwrap();
        assert!(evil_resp.starts_with("HTTP/1.1 403"), "got: {evil_resp}");
    }

    #[test]
    fn loopback_host_rejects_dns_rebinding() {
        assert!(is_loopback_host("127.0.0.1:4180"));
        assert!(is_loopback_host("localhost:5173"));
        assert!(is_loopback_host("[::1]:4180"));
        assert!(!is_loopback_host("evil.example:4180"));
        assert!(!is_loopback_host("127.0.0.1.evil.example"));
    }
}
