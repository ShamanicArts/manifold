//! Optional WebView Host Adapter (`--features webview-ui`) exposing a
//! capability-gated JSON-RPC bridge ([`InstallerRpcBridge`]) over [`InstallerPort`].
//!
//! Note on Linux dynamic linking: builds compiled with `--features webview-ui`
//! link against GTK/WebKitGTK, so runtime fallback covers display/WebView
//! initialization failures when the libraries are installed. Builds without
//! `webview-ui` (the default) have zero GTK/WebKitGTK/WebView2 dependencies.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use manifold_installer_core::{
    InstallRequest, InstallerManifest, InstallerPort, PluginFormat, TargetOs,
};
use serde_json::{Value, json};

use crate::host::NativeWindowConfig;

/// Maximum JSON-RPC request body accepted by the loopback server (128 KiB).
pub const MAX_RPC_BODY_BYTES: usize = 128 * 1024;

/// Stateful JSON-RPC dispatcher wrapping any [`InstallerPort`].
///
/// Installation requests (`installPayloads`) are strictly bound to the last
/// host-fetched trusted manifest from `fetchManifest` — caller-supplied
/// arbitrary manifests and download URLs are never accepted over RPC.
pub struct InstallerRpcBridge {
    port: Arc<dyn InstallerPort>,
    trusted_session: Mutex<Option<(InstallerManifest, String)>>,
}

impl InstallerRpcBridge {
    pub fn new(port: Arc<dyn InstallerPort>) -> Self {
        Self {
            port,
            trusted_session: Mutex::new(None),
        }
    }

    pub fn handle_json(&self, raw: &str) -> Value {
        let parsed: Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(err) => {
                return json!({
                    "id": Value::Null,
                    "ok": false,
                    "error": format!("invalid JSON-RPC payload: {err}"),
                });
            }
        };
        let id = parsed.get("id").cloned().unwrap_or(Value::Null);
        let method = parsed
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let params = parsed.get("params").cloned().unwrap_or_else(|| json!({}));

        match self.dispatch(method, &params) {
            Ok(result) => json!({ "id": id, "ok": true, "result": result }),
            Err(err) => json!({ "id": id, "ok": false, "error": err }),
        }
    }

    fn dispatch(&self, method: &str, params: &Value) -> Result<Value, String> {
        match method {
            "preflightScan" => {
                let report = self.port.preflight_scan();
                serde_json::to_value(report).map_err(|e| e.to_string())
            }
            "purgeStale" => {
                let paths: Vec<PathBuf> = params
                    .get("paths")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(PathBuf::from)
                            .collect()
                    })
                    .unwrap_or_default();
                let report = self.port.purge_stale(&paths).map_err(|e| e.to_string())?;
                serde_json::to_value(report).map_err(|e| e.to_string())
            }
            "fetchManifest" => {
                let hub_origin = params
                    .get("hubOrigin")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let bearer_token = params
                    .get("bearerToken")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let os = parse_optional_os(params.get("os"))?;
                let manifest = self
                    .port
                    .fetch_manifest(hub_origin, bearer_token, os)
                    .map_err(|e| e.to_string())?;
                if let Ok(mut guard) = self.trusted_session.lock() {
                    *guard = Some((manifest.clone(), bearer_token.to_owned()));
                }
                serde_json::to_value(manifest).map_err(|e| e.to_string())
            }
            "installPayloads" => {
                if params.get("manifest").is_some() {
                    return Err(
                        "installPayloads does not accept caller-supplied manifests; call fetchManifest first"
                            .to_owned(),
                    );
                }
                let (manifest, bearer_token) = self
                    .trusted_session
                    .lock()
                    .map_err(|_| "RPC session lock poisoned".to_owned())?
                    .clone()
                    .ok_or_else(|| {
                        "no host-fetched manifest cached; call fetchManifest first".to_owned()
                    })?;
                let os = parse_optional_os(params.get("os"))?;
                let slugs: Vec<String> = params
                    .get("slugs")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "missing `slugs` array".to_owned())?
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| "every entry in `slugs` must be a string".to_owned())
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let formats = parse_optional_formats(params.get("formats"))?;

                let report = self
                    .port
                    .install_payloads(
                        &InstallRequest {
                            manifest,
                            bearer_token,
                            os,
                            slugs,
                            formats,
                        },
                        &mut |_| {},
                    )
                    .map_err(|e| e.to_string())?;
                serde_json::to_value(report).map_err(|e| e.to_string())
            }
            "readInboxFixes" => {
                serde_json::to_value(self.port.read_inbox_fixes()).map_err(|e| e.to_string())
            }
            "setDiagKillSwitch" => {
                let enabled = params
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "missing boolean `enabled` param".to_owned())?;
                let status = self
                    .port
                    .set_diag_kill_switch(enabled)
                    .map_err(|e| e.to_string())?;
                serde_json::to_value(status).map_err(|e| e.to_string())
            }
            "diagKillSwitchStatus" => {
                serde_json::to_value(self.port.diag_kill_switch_status()).map_err(|e| e.to_string())
            }
            other => Err(format!("unknown InstallerRpcBridge method `{other}`")),
        }
    }
}

fn parse_optional_os(val: Option<&Value>) -> Result<TargetOs, String> {
    match val {
        None | Some(Value::Null) => Ok(TargetOs::current()),
        Some(Value::String(s)) => TargetOs::parse(s)
            .ok_or_else(|| format!("invalid target OS `{s}` (expected windows, linux, or macos)")),
        Some(_) => Err("`os` parameter must be a string".to_owned()),
    }
}

fn parse_optional_formats(val: Option<&Value>) -> Result<Vec<PluginFormat>, String> {
    let Some(v) = val.filter(|v| !v.is_null()) else {
        return Ok(vec![PluginFormat::Vst3, PluginFormat::Clap]);
    };
    let arr = v
        .as_array()
        .ok_or_else(|| "`formats` parameter must be an array of strings".to_owned())?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let s = item
            .as_str()
            .ok_or_else(|| "every entry in `formats` must be a string".to_owned())?;
        let parsed = PluginFormat::parse(s)
            .ok_or_else(|| format!("invalid plug-in format `{s}` (expected vst3 or clap)"))?;
        if !out.contains(&parsed) {
            out.push(parsed);
        }
    }
    if out.is_empty() {
        return Err("`formats` must include at least one format".to_owned());
    }
    Ok(out)
}

/// Validate an incoming loopback HTTP RPC request before reading its body.
pub fn validate_rpc_http_request(
    method: &str,
    host: Option<&str>,
    origin: Option<&str>,
    content_type: Option<&str>,
    rpc_token_header: Option<&str>,
    expected_port: u16,
    expected_token: &str,
) -> Result<(), (u16, &'static str)> {
    if !method.eq_ignore_ascii_case("POST") {
        return Err((405, "Method Not Allowed"));
    }
    let expected_host = format!("127.0.0.1:{expected_port}");
    if host.map(str::trim) != Some(expected_host.as_str()) {
        return Err((403, "Forbidden Host"));
    }
    let expected_origin = format!("http://127.0.0.1:{expected_port}");
    if origin.map(str::trim) != Some(expected_origin.as_str()) {
        return Err((403, "Forbidden Origin"));
    }
    let is_json = content_type
        .map(str::trim)
        .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("application/json"));
    if !is_json {
        return Err((415, "Unsupported Media Type"));
    }
    let Some(provided) = rpc_token_header.map(str::trim) else {
        return Err((401, "Missing Capability Token"));
    };
    if !constant_time_eq(provided.as_bytes(), expected_token.as_bytes()) {
        return Err((401, "Invalid Capability Token"));
    }
    Ok(())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(all(feature = "webview-ui", target_os = "linux"))]
fn generate_capability_token() -> String {
    use std::fs::File;
    use std::io::Read;

    let mut bytes = [0u8; 16];
    let ok = File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_ok();
    if !ok {
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        for chunk in bytes.chunks_mut(8) {
            let mut h = RandomState::new().build_hasher();
            h.write_u32(std::process::id());
            let v = h.finish().to_le_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
    }
    let mut out = String::with_capacity(32);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

#[cfg(all(feature = "webview-ui", target_os = "linux"))]
struct RpcServerGuard {
    server: Arc<tiny_http::Server>,
    shutdown: Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

#[cfg(all(feature = "webview-ui", target_os = "linux"))]
impl Drop for RpcServerGuard {
    fn drop(&mut self) {
        self.shutdown
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.server.unblock();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Launch the opt-in WebView host (`--features webview-ui`) serving consumer
/// HTML over a loopback `tiny_http` + capability-gated `/rpc` server.
/// Returns `Err` if WebView initialization fails so callers can fall back to
/// the zero-WebView Native host without leaving any background listener behind.
#[cfg(all(feature = "webview-ui", target_os = "linux"))]
pub fn try_run_webview(
    port: Arc<dyn InstallerPort>,
    config: &NativeWindowConfig,
    html: &str,
) -> Result<(), String> {
    use std::io::Read;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    use gtk::prelude::*;
    use wry::WebViewBuilderExtUnix;

    // Initialize GTK BEFORE binding any loopback listener so init failure leaves
    // zero sockets or worker threads behind.
    gtk::init().map_err(|e| format!("GTK init failed (falling back to native): {e}"))?;

    let server = Arc::new(
        tiny_http::Server::http("127.0.0.1:0")
            .map_err(|e| format!("failed to start loopback RPC server: {e}"))?,
    );
    let addr = server
        .server_addr()
        .to_ip()
        .ok_or_else(|| "loopback server has no IP address".to_owned())?;
    let listen_port = addr.port();
    let url = format!("http://127.0.0.1:{listen_port}/");
    let token = generate_capability_token();
    let bridge = Arc::new(InstallerRpcBridge::new(port));
    let html_owned = html.to_owned();
    let shutdown = Arc::new(AtomicBool::new(false));

    let srv_bg = Arc::clone(&server);
    let shutdown_bg = Arc::clone(&shutdown);
    let token_bg = token.clone();
    let handle = thread::Builder::new()
        .name("installer-rpc".to_owned())
        .spawn(move || {
            for mut req in srv_bg.incoming_requests() {
                if shutdown_bg.load(Ordering::SeqCst) {
                    break;
                }
                if req.url() == "/rpc" {
                    let find_hdr = |name: &str| -> Option<String> {
                        req.headers()
                            .iter()
                            .find(|h| h.field.equiv(name))
                            .map(|h| h.value.as_str().to_owned())
                    };
                    let host = find_hdr("Host");
                    let origin = find_hdr("Origin");
                    let ct = find_hdr("Content-Type");
                    let tok = find_hdr("X-Manifold-Rpc-Token");
                    if let Err((code, msg)) = validate_rpc_http_request(
                        req.method().as_str(),
                        host.as_deref(),
                        origin.as_deref(),
                        ct.as_deref(),
                        tok.as_deref(),
                        listen_port,
                        &token_bg,
                    ) {
                        let resp = tiny_http::Response::from_string(
                            json!({ "ok": false, "error": msg }).to_string(),
                        )
                        .with_status_code(code)
                        .with_header(
                            tiny_http::Header::from_bytes("Content-Type", "application/json")
                                .unwrap(),
                        );
                        let _ = req.respond(resp);
                        continue;
                    }

                    let mut limited = Vec::new();
                    let read_res = req
                        .as_reader()
                        .take((MAX_RPC_BODY_BYTES + 1) as u64)
                        .read_to_end(&mut limited);
                    if read_res.is_err() || limited.len() > MAX_RPC_BODY_BYTES {
                        let code = if limited.len() > MAX_RPC_BODY_BYTES {
                            413
                        } else {
                            400
                        };
                        let resp = tiny_http::Response::from_string(
                            json!({ "ok": false, "error": "RPC payload rejected" }).to_string(),
                        )
                        .with_status_code(code)
                        .with_header(
                            tiny_http::Header::from_bytes("Content-Type", "application/json")
                                .unwrap(),
                        );
                        let _ = req.respond(resp);
                        continue;
                    }
                    let Ok(body) = String::from_utf8(limited) else {
                        let resp = tiny_http::Response::from_string(
                            json!({ "ok": false, "error": "RPC payload must be UTF-8" })
                                .to_string(),
                        )
                        .with_status_code(400);
                        let _ = req.respond(resp);
                        continue;
                    };
                    let resp_json = bridge.handle_json(&body).to_string();
                    let resp = tiny_http::Response::from_string(resp_json).with_header(
                        tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap(),
                    );
                    let _ = req.respond(resp);
                } else if req.url() == "/" && req.method().as_str().eq_ignore_ascii_case("GET") {
                    let resp = tiny_http::Response::from_string(html_owned.clone()).with_header(
                        tiny_http::Header::from_bytes("Content-Type", "text/html; charset=utf-8")
                            .unwrap(),
                    );
                    let _ = req.respond(resp);
                } else {
                    let resp = tiny_http::Response::from_string("Not Found").with_status_code(404);
                    let _ = req.respond(resp);
                }
            }
        })
        .map_err(|e| format!("failed to spawn RPC server thread: {e}"))?;

    let _server_guard = RpcServerGuard {
        server,
        shutdown,
        handle: Some(handle),
    };

    // Deliver the capability token ONLY privately into the WebView JS context
    // via initialization script, never in the served HTTP HTML response.
    let init_script = format!(
        "Object.defineProperty(window, '__MANIFOLD_INSTALLER_RPC_TOKEN__', {{ value: '{token}', configurable: false, writable: false }});"
    );

    let window = gtk::Window::new(gtk::WindowType::Toplevel);
    window.set_title(&config.title);
    window.set_default_size(config.width as i32, config.height as i32);
    window.set_resizable(config.resizable);
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
    window.add(&vbox);
    let _webview = wry::WebViewBuilder::new()
        .with_initialization_script(&init_script)
        .with_url(&url)
        .build_gtk(&vbox)
        .map_err(|e| format!("WebKitGTK init failed (falling back to native): {e}"))?;
    window.connect_delete_event(|_, _| {
        gtk::main_quit();
        gtk::glib::Propagation::Proceed
    });
    window.show_all();
    gtk::main();
    Ok(())
}

#[cfg(not(all(feature = "webview-ui", target_os = "linux")))]
pub fn try_run_webview(
    _port: Arc<dyn InstallerPort>,
    _config: &NativeWindowConfig,
    _html: &str,
) -> Result<(), String> {
    Err("webview-ui window host unavailable on this build/OS — falling back to zero-WebView native host".into())
}
