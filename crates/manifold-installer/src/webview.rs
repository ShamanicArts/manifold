//! Opt-in WebView Frontend Adapter (`--features webview-ui`) speaking a clean
//! JSON-RPC bridge over the exact same [`InstallerPort`].
//!
//! When WebView initialization fails (e.g., missing `libwebkit2gtk-4.1.so.0`
//! on Linux or missing WebView2 on Windows), callers automatically fall back
//! to the zero-WebView Native `egui` frontend.

use std::path::PathBuf;
use std::sync::Arc;

use manifold_installer_core::{InscribeRequest, InstallerPort, PluginFormat, TargetOs};
use serde_json::{Value, json};

/// Stateless JSON-RPC dispatcher wrapping any [`InstallerPort`].
///
/// Exposed unconditionally (even without `--features webview-ui`) so tests and
/// custom hosts can verify or drive the exact same RPC contract.
pub struct InstallerRpcBridge {
    port: Arc<dyn InstallerPort>,
}

impl InstallerRpcBridge {
    pub fn new(port: Arc<dyn InstallerPort>) -> Self {
        Self { port }
    }

    /// Handle one JSON-RPC request line `{ "id", "method", "params" }` and
    /// return a JSON-RPC response object `{ "id", "ok", "result" | "error" }`.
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
                let os = params
                    .get("os")
                    .and_then(Value::as_str)
                    .and_then(TargetOs::parse)
                    .unwrap_or_else(TargetOs::current);
                let manifest = self
                    .port
                    .fetch_manifest(hub_origin, bearer_token, os)
                    .map_err(|e| e.to_string())?;
                serde_json::to_value(manifest).map_err(|e| e.to_string())
            }
            "inscribePayloads" => {
                let manifest =
                    serde_json::from_value(params.get("manifest").cloned().unwrap_or(Value::Null))
                        .map_err(|e| format!("invalid manifest param: {e}"))?;
                let bearer_token = params
                    .get("bearerToken")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let os = params
                    .get("os")
                    .and_then(Value::as_str)
                    .and_then(TargetOs::parse)
                    .unwrap_or_else(TargetOs::current);
                let slugs: Vec<String> = params
                    .get("slugs")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let formats: Vec<PluginFormat> = params
                    .get("formats")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .filter_map(PluginFormat::parse)
                            .collect()
                    })
                    .unwrap_or_else(|| vec![PluginFormat::Vst3, PluginFormat::Clap]);

                let report = self
                    .port
                    .inscribe_payloads(
                        &InscribeRequest {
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

/// Launch the opt-in WebView frontend (`--features webview-ui`) serving custom
/// consumer HTML over a loopback `tiny_http` + JSON-RPC server. Returns `Err`
/// if WebView initialization fails so the caller can fall back to the Native
/// zero-WebView `egui` frontend.
#[cfg(feature = "webview-ui")]
pub fn try_run_webview(
    port: Arc<dyn InstallerPort>,
    title: &str,
    html: &str,
) -> Result<(), String> {
    use std::thread;

    let server = tiny_http::Server::http("127.0.0.1:0")
        .map_err(|e| format!("failed to start loopback RPC server: {e}"))?;
    let addr = server
        .server_addr()
        .to_ip()
        .ok_or_else(|| "loopback server has no IP address".to_owned())?;
    let url = format!("http://127.0.0.1:{}/", addr.port());
    let bridge = Arc::new(InstallerRpcBridge::new(port));
    let html_owned = html.to_owned();

    thread::spawn(move || {
        for mut req in server.incoming_requests() {
            if req.url() == "/rpc" {
                let mut body = String::new();
                let _ = req.as_reader().read_to_string(&mut body);
                let resp_json = bridge.handle_json(&body).to_string();
                let resp = tiny_http::Response::from_string(resp_json).with_header(
                    tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap(),
                );
                let _ = req.respond(resp);
            } else {
                let resp = tiny_http::Response::from_string(html_owned.clone()).with_header(
                    tiny_http::Header::from_bytes("Content-Type", "text/html; charset=utf-8")
                        .unwrap(),
                );
                let _ = req.respond(resp);
            }
        }
    });

    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::*;
        use wry::WebViewBuilderExtUnix;

        gtk::init().map_err(|e| format!("GTK init failed (falling back to native): {e}"))?;
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title(title);
        window.set_default_size(820, 520);
        window.set_resizable(false);
        let vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
        window.add(&vbox);
        let _webview = wry::WebViewBuilder::new()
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

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (title, url);
        Err("webview-ui window host on this OS delegates to native fallback".into())
    }
}

#[cfg(not(feature = "webview-ui"))]
pub fn try_run_webview(
    _port: Arc<dyn InstallerPort>,
    _title: &str,
    _html: &str,
) -> Result<(), String> {
    Err("built without `webview-ui` feature — falling back to zero-WebView native frontend".into())
}
