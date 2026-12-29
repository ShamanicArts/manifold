//! Opt-in off-audio-thread HTTP + WebSocket Remote Touch Surface server.
//!
//! Serves a self-contained Touch/Stage HTML controller over `tiny_http` (`GET /`),
//! live parameter & QR-friendly connection metadata (`GET /api/state`), and
//! bidirectional real-time WebSocket updates over `tungstenite`.
//!
//! Strictly opt-in: nothing binds a socket until [`RemoteUiServer::start`] is called,
//! and dropping or calling [`RemoteUiServer::stop`] closes every listener, closes all
//! active WebSocket connections, and joins all worker threads synchronously.

use std::collections::VecDeque;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tungstenite::handshake::MidHandshake;
use tungstenite::handshake::server::{Callback, ErrorResponse, Request, Response, ServerHandshake};
use tungstenite::http::StatusCode;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{HandshakeError, Message, WebSocket, accept_hdr_with_config};

/// Re-export of the crate's `tungstenite` dependency for downstream integration tests
/// and local WebSocket clients without adding extra workspace dependencies.
pub use tungstenite as ws;

use crate::remote_ui_page::{render_full_ui_bridge_script, render_touch_page_with_mode};

/// Preferred default sticky port for Remote Touch Surface HTTP servers when `http_port == 0`
/// and `RemoteUiOptions::prefer_sticky_port` is enabled (automatically falls back to OS ephemeral
/// on `EADDRINUSE` so concurrent instances never collide).
pub const DEFAULT_REMOTE_UI_PORT: u16 = 4780;

const MAX_WS_CLIENTS: usize = 16;
const MAX_PENDING_HANDSHAKES: usize = 16;
const MAX_WS_MESSAGE_BYTES: usize = 262_144;
const MAX_CLIENT_OUTBOX: usize = 128;
const MAX_INBOUND_COMMANDS: usize = 256;
const MAX_PATH_LEN: usize = 256;
const WS_POLL_INTERVAL: Duration = Duration::from_millis(4);
const HTTP_POLL_INTERVAL: Duration = Duration::from_millis(25);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(1);

/// Parameter entry exposed on the Remote Touch Surface.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteUiParam {
    pub path: String,
    pub label: String,
    pub unit: String,
    pub min: f64,
    pub max: f64,
    pub value: f64,
    pub discrete: bool,
    pub group: String,
}

impl RemoteUiParam {
    pub fn to_json(&self) -> Value {
        json!({
            "path": self.path,
            "label": self.label,
            "unit": self.unit,
            "min": self.min,
            "max": self.max,
            "value": self.value,
            "discrete": self.discrete,
            "group": self.group,
        })
    }
}

/// Live audio meter frame broadcast to connected Remote Touch Surface clients.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteUiMeters {
    pub rms: f32,
    pub peak: f32,
    pub node_meters: Option<Value>,
}

impl RemoteUiMeters {
    pub fn to_json(&self) -> Value {
        let rms = if self.rms.is_finite() {
            f64::from(self.rms)
        } else {
            0.0
        };
        let peak = if self.peak.is_finite() {
            f64::from(self.peak)
        } else {
            0.0
        };
        let mut obj = json!({
            "kind": "meters",
            "rms": rms,
            "peak": peak,
        });
        if let Some(node_meters) = &self.node_meters {
            obj["nodeMeters"] = node_meters.clone();
        }
        obj
    }

    pub fn to_snapshot_json(&self) -> Value {
        let rms = if self.rms.is_finite() {
            f64::from(self.rms)
        } else {
            0.0
        };
        let peak = if self.peak.is_finite() {
            f64::from(self.peak)
        } else {
            0.0
        };
        let mut obj = json!({
            "rms": rms,
            "peak": peak,
        });
        if let Some(node_meters) = &self.node_meters {
            obj["nodeMeters"] = node_meters.clone();
        }
        obj
    }
}

/// Full plugin state snapshot delivered on `GET /api/state` and on WebSocket connect / graph swap.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteUiSnapshot {
    pub name: String,
    pub parameters: Vec<RemoteUiParam>,
    pub presentation: Option<Value>,
    pub meters: Option<RemoteUiMeters>,
    pub quality: Option<Value>,
    pub network: Option<Value>,
    pub app_state: Option<Value>,
}

impl RemoteUiSnapshot {
    pub fn to_json(&self) -> Value {
        let params: Vec<Value> = self.parameters.iter().map(RemoteUiParam::to_json).collect();
        let mut obj = json!({
            "kind": "snapshot",
            "name": self.name,
            "parameters": params,
        });
        if let Some(presentation) = &self.presentation {
            obj["presentation"] = presentation.clone();
        }
        if let Some(meters) = &self.meters {
            obj["meters"] = meters.to_snapshot_json();
        }
        if let Some(quality) = &self.quality {
            obj["quality"] = quality.clone();
        }
        if let Some(network) = &self.network {
            obj["network"] = network.clone();
        }
        if let Some(app_state) = &self.app_state {
            obj["appState"] = app_state.clone();
        }
        obj
    }
}

/// Inbound WebSocket command decoded from a connected Touch/Stage client.
#[derive(Clone, Debug, PartialEq)]
pub enum RemoteUiCommand {
    GestureBegin {
        path: String,
    },
    Parameter {
        path: String,
        value: f64,
    },
    GestureEnd {
        path: String,
    },
    Xy {
        x_path: String,
        x_value: f64,
        y_path: String,
        y_value: f64,
    },
    QualitySetMode {
        mode: String,
    },
    /// Full Plugin UI remote client forwarding a native WebView IPC message.
    EditorIpc {
        message: Value,
    },
    /// Generic opaque plugin app-sync message (`{ kind: "app-message", payload }`).
    AppMessage {
        payload: Value,
    },
    /// Generic opaque cached plugin app-state update (`{ kind: "app-state", state }`).
    AppState {
        state: Value,
    },
}

/// Optional configuration for [`RemoteUiServer::start_with_options`].
#[derive(Clone, Debug, Default)]
pub struct RemoteUiOptions {
    /// Optional directory containing the plugin's authored web UI bundle (`index.html`,
    /// `editor.js`, `editor.css`, etc.) served in Full Plugin UI Remote Mode.
    pub full_ui_dir: Option<PathBuf>,
    /// Optional pre-existing session token to preserve URLs across disable/enable toggles.
    pub session_token: Option<String>,
    /// When `true` and the requested port is `0` (or occupied), try [`DEFAULT_REMOTE_UI_PORT`]
    /// first and fall back cleanly to OS ephemeral port `0` on `EADDRINUSE`.
    pub prefer_sticky_port: bool,
}

enum WsOutMsg {
    Snapshot(String),
    Text(String),
    Stop,
}

#[derive(Clone)]
struct WsAuthCallback {
    token: Arc<str>,
    allowed_hosts: Arc<[String]>,
}

impl Callback for WsAuthCallback {
    fn on_request(self, request: &Request, response: Response) -> Result<Response, ErrorResponse> {
        let host_header = request.headers().get("host").and_then(|v| v.to_str().ok());
        if let Some(host) = host_header
            && !is_allowed_host(host, &self.allowed_hosts)
        {
            return Err(ws_error_response(StatusCode::FORBIDDEN, "Forbidden host"));
        }
        if let Some(origin) = request
            .headers()
            .get("origin")
            .and_then(|v| v.to_str().ok())
            && !is_allowed_origin(origin, &self.allowed_hosts)
        {
            return Err(ws_error_response(StatusCode::FORBIDDEN, "Forbidden origin"));
        }
        let query_token = request.uri().query().and_then(extract_query_token);
        let header_token = request
            .headers()
            .get("x-manifold-token")
            .and_then(|v| v.to_str().ok())
            .or_else(|| {
                request
                    .headers()
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("Bearer "))
            });
        let provided = query_token.or(header_token);
        if provided.is_none_or(|t| !constant_time_eq(t.as_bytes(), self.token.as_bytes())) {
            return Err(ws_error_response(
                StatusCode::UNAUTHORIZED,
                "Unauthorized: missing or invalid session token",
            ));
        }
        Ok(response)
    }
}

type PendingWs = MidHandshake<ServerHandshake<TcpStream, WsAuthCallback>>;

struct WsClient {
    socket: WebSocket<TcpStream>,
    outbox: VecDeque<String>,
}

/// Off-audio HTTP (`tiny_http`) + WebSocket (`tungstenite`) Remote Touch Surface server.
pub struct RemoteUiServer {
    http_addr: SocketAddr,
    ws_addr: SocketAddr,
    http_url: String,
    ws_url: String,
    reachable_urls: Vec<String>,
    has_full_ui: bool,
    session_token: String,
    active: Arc<AtomicBool>,
    client_count: Arc<AtomicUsize>,
    snapshot: Arc<Mutex<RemoteUiSnapshot>>,
    http_server: Option<Arc<tiny_http::Server>>,
    http_thread: Option<JoinHandle<()>>,
    ws_tx: mpsc::Sender<WsOutMsg>,
    ws_thread: Option<JoinHandle<()>>,
    cmd_rx: mpsc::Receiver<RemoteUiCommand>,
}

impl RemoteUiServer {
    /// Bind the HTTP server on `(bind_ip, http_port)` (port `0` = OS ephemeral)
    /// and a paired WebSocket server on `(bind_ip, 0)` (ephemeral port).
    pub fn start(
        bind_ip: IpAddr,
        http_port: u16,
        initial_snapshot: RemoteUiSnapshot,
    ) -> Result<Self, String> {
        Self::start_with_options(
            bind_ip,
            http_port,
            initial_snapshot,
            Arc::new(AtomicUsize::new(0)),
            RemoteUiOptions::default(),
        )
    }

    /// Same as [`Self::start`], using a caller-owned `Arc<AtomicUsize>` for the live
    /// connected WebSocket client count (enables wait-free audio-thread telemetry gating).
    pub fn start_with_counter(
        bind_ip: IpAddr,
        http_port: u16,
        initial_snapshot: RemoteUiSnapshot,
        client_count: Arc<AtomicUsize>,
    ) -> Result<Self, String> {
        Self::start_with_options(
            bind_ip,
            http_port,
            initial_snapshot,
            client_count,
            RemoteUiOptions::default(),
        )
    }

    /// Full-featured constructor supporting Full Plugin UI serving, sticky port selection,
    /// and session token reuse across disable/enable toggles.
    pub fn start_with_options(
        bind_ip: IpAddr,
        http_port: u16,
        initial_snapshot: RemoteUiSnapshot,
        client_count: Arc<AtomicUsize>,
        options: RemoteUiOptions,
    ) -> Result<Self, String> {
        client_count.store(0, Ordering::Release);
        let http_server = if http_port > 0 {
            let requested = SocketAddr::new(bind_ip, http_port);
            match tiny_http::Server::http(requested) {
                Ok(srv) => srv,
                Err(err) if options.prefer_sticky_port => {
                    tiny_http::Server::http(SocketAddr::new(bind_ip, 0)).map_err(|fallback_err| {
                        format!("Remote UI HTTP bind failed on {requested} ({err}) and ephemeral fallback ({fallback_err})")
                    })?
                }
                Err(err) => {
                    return Err(format!("Remote UI HTTP bind failed on {requested}: {err}"));
                }
            }
        } else if options.prefer_sticky_port {
            tiny_http::Server::http(SocketAddr::new(bind_ip, DEFAULT_REMOTE_UI_PORT))
                .or_else(|_| tiny_http::Server::http(SocketAddr::new(bind_ip, 0)))
                .map_err(|err| format!("Remote UI HTTP bind failed on {bind_ip}: {err}"))?
        } else {
            let http_bind = SocketAddr::new(bind_ip, 0);
            tiny_http::Server::http(http_bind)
                .map_err(|err| format!("Remote UI HTTP bind failed on {http_bind}: {err}"))?
        };
        let http_addr = http_server
            .server_addr()
            .to_ip()
            .ok_or_else(|| "Remote UI HTTP server did not resolve an IP socket".to_owned())?;

        let ws_bind = SocketAddr::new(bind_ip, 0);
        let ws_listener = TcpListener::bind(ws_bind)
            .map_err(|err| format!("Remote UI WebSocket bind failed on {ws_bind}: {err}"))?;
        let ws_addr = ws_listener
            .local_addr()
            .map_err(|err| format!("Remote UI WebSocket local_addr failed: {err}"))?;
        ws_listener
            .set_nonblocking(true)
            .map_err(|err| format!("Remote UI WebSocket nonblocking failed: {err}"))?;

        let full_ui_dir = options
            .full_ui_dir
            .and_then(|dir| std::fs::canonicalize(dir).ok())
            .filter(|dir| dir.join("index.html").is_file());
        let has_full_ui = full_ui_dir.is_some();

        let advertise_host = format_advertise_host(bind_ip);
        let session_token = options
            .session_token
            .filter(|t| !t.is_empty())
            .unwrap_or_else(generate_session_token);
        let http_url = format!(
            "http://{advertise_host}:{}/?token={session_token}",
            http_addr.port()
        );
        let ws_url = format!(
            "ws://{advertise_host}:{}/?token={session_token}",
            ws_addr.port()
        );
        let reachable_urls: Vec<String> = collect_reachable_ipv4s(bind_ip)
            .into_iter()
            .map(|host| format!("http://{host}:{}/?token={session_token}", http_addr.port()))
            .collect();
        let allowed_hosts = build_allowed_hosts(bind_ip, &advertise_host);
        let token_arc: Arc<str> = Arc::from(session_token.as_str());
        let hosts_arc: Arc<[String]> = Arc::from(allowed_hosts);

        let active = Arc::new(AtomicBool::new(true));
        let snapshot = Arc::new(Mutex::new(initial_snapshot));
        let http_server = Arc::new(http_server);
        let (ws_tx, ws_rx) = mpsc::channel::<WsOutMsg>();
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<RemoteUiCommand>(MAX_INBOUND_COMMANDS);

        let http_thread = {
            let server = Arc::clone(&http_server);
            let active = Arc::clone(&active);
            let client_count = Arc::clone(&client_count);
            let snapshot = Arc::clone(&snapshot);
            let http_url_c = http_url.clone();
            let ws_url_c = ws_url.clone();
            let reachable_c = reachable_urls.clone();
            let bind_str = bind_ip.to_string();
            let http_port_bound = http_addr.port();
            let ws_port_bound = ws_addr.port();
            let http_token = Arc::clone(&token_arc);
            let http_hosts = Arc::clone(&hosts_arc);
            std::thread::Builder::new()
                .name("manifold-remote-http".into())
                .spawn(move || {
                    run_http_loop(
                        server,
                        active,
                        client_count,
                        snapshot,
                        http_url_c,
                        ws_url_c,
                        reachable_c,
                        bind_str,
                        http_port_bound,
                        ws_port_bound,
                        http_token,
                        http_hosts,
                        full_ui_dir,
                    );
                })
                .map_err(|err| format!("Failed to spawn remote UI HTTP thread: {err}"))?
        };

        let ws_thread = {
            let ws_active = Arc::clone(&active);
            let ws_clients = Arc::clone(&client_count);
            let ws_snapshot = Arc::clone(&snapshot);
            let ws_token = Arc::clone(&token_arc);
            let ws_hosts = Arc::clone(&hosts_arc);
            match std::thread::Builder::new()
                .name("manifold-remote-ws".into())
                .spawn(move || {
                    run_ws_loop(
                        ws_listener,
                        ws_active,
                        ws_clients,
                        ws_snapshot,
                        ws_rx,
                        cmd_tx,
                        ws_token,
                        ws_hosts,
                    );
                }) {
                Ok(handle) => handle,
                Err(err) => {
                    active.store(false, Ordering::Release);
                    http_server.unblock();
                    let _ = http_thread.join();
                    return Err(format!("Failed to spawn remote UI WebSocket thread: {err}"));
                }
            }
        };

        Ok(Self {
            http_addr,
            ws_addr,
            http_url,
            ws_url,
            reachable_urls,
            has_full_ui,
            session_token,
            active,
            client_count,
            snapshot,
            http_server: Some(http_server),
            http_thread: Some(http_thread),
            ws_tx,
            ws_thread: Some(ws_thread),
            cmd_rx,
        })
    }

    pub fn http_addr(&self) -> SocketAddr {
        self.http_addr
    }

    pub fn ws_addr(&self) -> SocketAddr {
        self.ws_addr
    }

    pub fn http_url(&self) -> &str {
        &self.http_url
    }

    pub fn ws_url(&self) -> &str {
        &self.ws_url
    }

    pub fn reachable_urls(&self) -> &[String] {
        &self.reachable_urls
    }

    pub fn has_full_ui(&self) -> bool {
        self.has_full_ui
    }

    pub fn session_token(&self) -> &str {
        &self.session_token
    }

    /// Push a full WebView presentation document to all connected Full Plugin UI clients.
    pub fn update_presentation(&self, document: Value) {
        if let Ok(mut guard) = self.snapshot.lock() {
            guard.presentation = Some(document.clone());
        }
        if self.client_count() > 0 {
            let msg = json!({ "kind": "presentation", "document": document }).to_string();
            let _ = self.ws_tx.send(WsOutMsg::Text(msg));
        }
    }

    /// Forward an off-audio `resource-result` ACK to connected Full Plugin UI clients.
    pub fn send_resource_result(&self, result: Value) {
        if self.client_count() > 0 {
            let msg = json!({ "kind": "resource-result", "result": result }).to_string();
            let _ = self.ws_tx.send(WsOutMsg::Text(msg));
        }
    }

    pub fn client_count(&self) -> usize {
        self.client_count.load(Ordering::Acquire)
    }

    pub fn client_count_handle(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.client_count)
    }

    /// Replace the live snapshot (e.g. after a live graph swap) and broadcast it
    /// to every connected WebSocket client.
    pub fn update_snapshot(&self, next: RemoteUiSnapshot) {
        let payload = next.to_json().to_string();
        if let Ok(mut guard) = self.snapshot.lock() {
            *guard = next;
        }
        let _ = self.ws_tx.send(WsOutMsg::Snapshot(payload));
    }

    /// Update the cached network status metadata and notify connected clients.
    pub fn update_network(&self, network: Value) {
        if let Ok(mut guard) = self.snapshot.lock() {
            guard.network = Some(network.clone());
        }
        if self.client_count() > 0 {
            let msg = json!({ "kind": "network", "network": network }).to_string();
            let _ = self.ws_tx.send(WsOutMsg::Text(msg));
        }
    }

    /// Update the cached opaque plugin app state and broadcast `{ kind: "app-state", state }`.
    pub fn update_app_state(&self, state: Value) {
        if let Ok(mut guard) = self.snapshot.lock() {
            guard.app_state = if state.is_null() {
                None
            } else {
                Some(state.clone())
            };
        }
        if self.client_count() > 0 {
            let msg = json!({ "kind": "app-state", "state": state }).to_string();
            let _ = self.ws_tx.send(WsOutMsg::Text(msg));
        }
    }

    /// Broadcast an opaque plugin app-sync message `{ kind: "app-message", payload }`.
    pub fn broadcast_app_message(&self, payload: Value) {
        if self.client_count() > 0 {
            let msg = json!({ "kind": "app-message", "payload": payload }).to_string();
            let _ = self.ws_tx.send(WsOutMsg::Text(msg));
        }
    }

    /// Update the cached quality status metadata and notify connected clients.
    pub fn update_quality(&self, quality: Value) {
        if let Ok(mut guard) = self.snapshot.lock() {
            guard.quality = Some(quality.clone());
        }
        if self.client_count() > 0 {
            let msg = json!({ "kind": "quality", "quality": quality }).to_string();
            let _ = self.ws_tx.send(WsOutMsg::Text(msg));
        }
    }

    /// Update one parameter's cached physical value and broadcast `{ kind: "parameter", path, value }`.
    pub fn broadcast_parameter(&self, path: &str, value: f64) {
        if !value.is_finite() {
            return;
        }
        if let Ok(mut guard) = self.snapshot.lock()
            && let Some(param) = guard.parameters.iter_mut().find(|p| p.path == path)
        {
            param.value = value;
        }
        if self.client_count() > 0 {
            let msg = json!({
                "kind": "parameter",
                "path": path,
                "value": value,
            })
            .to_string();
            let _ = self.ws_tx.send(WsOutMsg::Text(msg));
        }
    }

    /// Update cached live meters and broadcast `{ kind: "meters", rms, peak, nodeMeters? }`.
    pub fn broadcast_meters(&self, meters: RemoteUiMeters) {
        let msg = meters.to_json().to_string();
        if let Ok(mut guard) = self.snapshot.lock() {
            guard.meters = Some(meters);
        }
        if self.client_count() > 0 {
            let _ = self.ws_tx.send(WsOutMsg::Text(msg));
        }
    }

    /// Drain all queued inbound WebSocket commands without blocking.
    pub fn poll_commands(&self, out: &mut Vec<RemoteUiCommand>) {
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            out.push(cmd);
        }
    }

    /// Synchronously stop the HTTP and WebSocket servers, close all listening and
    /// active client sockets, and join both worker threads.
    pub fn stop(&mut self) {
        self.active.store(false, Ordering::Release);
        if let Some(server) = self.http_server.as_ref() {
            server.unblock();
        }
        let _ = self.ws_tx.send(WsOutMsg::Stop);
        if let Some(handle) = self.http_thread.take() {
            let _ = handle.join();
        }
        // Dropping our Arc after the HTTP worker exits releases tiny_http::Server.
        // tiny_http's internal acceptor thread closes its TcpListener asynchronously
        // without joining in Server::drop, so wait briefly until the listening port
        // is actually closed by the OS before returning from stop()/Drop.
        self.http_server = None;
        let close_deadline = Instant::now() + Duration::from_millis(250);
        while Instant::now() < close_deadline {
            if TcpStream::connect_timeout(&self.http_addr, Duration::from_millis(10)).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        if let Some(handle) = self.ws_thread.take() {
            let _ = handle.join();
        }
        self.client_count.store(0, Ordering::Release);
    }
}

impl Drop for RemoteUiServer {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn format_advertise_host(bind_ip: IpAddr) -> String {
    match bind_ip {
        IpAddr::V4(v4) if v4.is_unspecified() => detect_lan_ipv4()
            .or_else(detect_tailscale_ipv4)
            .unwrap_or(Ipv4Addr::LOCALHOST)
            .to_string(),
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) if v6.is_unspecified() => "[::1]".to_owned(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    }
}

pub fn detect_lan_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // Connect on UDP sets the routing table interface without sending packets.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 80)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

pub fn detect_tailscale_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // Tailscale MagicDNS CGNAT route probe (zero packets sent).
    socket
        .connect((Ipv4Addr::new(100, 100, 100, 100), 53))
        .ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if ip.octets()[0] == 100 && (ip.octets()[1] & 0xC0) == 64 => Some(ip),
        _ => None,
    }
}

/// Collect ordered reachable host strings (primary LAN IPv4 + Tailscale CGNAT IPv4 when bound
/// on an unspecified address, or the single explicit bind IP otherwise).
pub fn collect_reachable_ipv4s(bind_ip: IpAddr) -> Vec<String> {
    let mut hosts = Vec::new();
    match bind_ip {
        IpAddr::V4(v4) if v4.is_unspecified() => {
            if let Some(lan) = detect_lan_ipv4() {
                hosts.push(lan.to_string());
            }
            if let Some(ts) = detect_tailscale_ipv4() {
                let ts_str = ts.to_string();
                if !hosts.contains(&ts_str) {
                    hosts.push(ts_str);
                }
            }
            if hosts.is_empty() {
                hosts.push(Ipv4Addr::LOCALHOST.to_string());
            }
        }
        _ => hosts.push(format_advertise_host(bind_ip)),
    }
    hosts
}

fn generate_session_token() -> String {
    let mut raw = [0u8; 16];
    let mut filled = false;
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom")
            && f.read_exact(&mut raw).is_ok()
        {
            filled = true;
        }
    }
    if !filled {
        static COUNTER: AtomicU64 = AtomicU64::new(1);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = u64::from(std::process::id());
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut h1 = RandomState::new().build_hasher();
        h1.write_u128(now);
        h1.write_u64(pid);
        h1.write_u64(seq);
        let lo = h1.finish().to_le_bytes();
        let mut h2 = RandomState::new().build_hasher();
        h2.write_u64(seq.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        h2.write_u128(now ^ 0xA5A5_5A5A_F0F0_0F0F);
        let hi = h2.finish().to_le_bytes();
        raw[..8].copy_from_slice(&lo);
        raw[8..].copy_from_slice(&hi);
    }
    let mut hex = String::with_capacity(32);
    for b in raw {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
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

fn build_allowed_hosts(bind_ip: IpAddr, advertise_host: &str) -> Vec<String> {
    let mut hosts = vec![
        "localhost".to_owned(),
        "127.0.0.1".to_owned(),
        "::1".to_owned(),
    ];
    let adv = advertise_host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    if !adv.is_empty() && !hosts.contains(&adv) {
        hosts.push(adv);
    }
    if !bind_ip.is_unspecified() {
        let b = bind_ip.to_string().to_ascii_lowercase();
        if !hosts.contains(&b) {
            hosts.push(b);
        }
    }
    hosts
}

fn strip_host_port(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or(rest)
    } else if let Some((host, _port)) = trimmed.rsplit_once(':') {
        // Only treat ':' as port separator if there is no earlier ':' (not bare IPv6).
        if !host.contains(':') { host } else { trimmed }
    } else {
        trimmed
    }
}

fn is_allowed_host(host_header: &str, allowed_hosts: &[String]) -> bool {
    let host = strip_host_port(host_header).to_ascii_lowercase();
    if allowed_hosts.iter().any(|allowed| allowed == &host) {
        return true;
    }
    // Allow direct private/link-local/Tailscale numeric IP addresses (never arbitrary DNS names)
    // when bound on 0.0.0.0 / :: for LAN & Tailscale phone controllers.
    if let Ok(ip) = host.parse::<IpAddr>() {
        return match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || (v4.octets()[0] == 100 && (v4.octets()[1] & 0xC0) == 64)
            }
            IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xFE00) == 0xFC00,
        };
    }
    false
}

fn is_allowed_origin(origin: &str, allowed_hosts: &[String]) -> bool {
    let trimmed = origin.trim();
    let rest = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"));
    let Some(rest) = rest else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    is_allowed_host(authority, allowed_hosts)
}

fn extract_query_param<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    let prefix = format!("{name}=");
    for pair in query.split('&') {
        if let Some(val) = pair.strip_prefix(&prefix) {
            return Some(val);
        }
    }
    None
}

fn extract_query_token(query: &str) -> Option<&str> {
    for pair in query.split('&') {
        if let Some(val) = pair.strip_prefix("token=") {
            return Some(val);
        }
    }
    None
}

fn extract_cookie_token(header_val: &str) -> Option<&str> {
    for part in header_val.split(';') {
        if let Some(val) = part.trim().strip_prefix("manifold_remote_token=") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

fn extract_http_token(request: &tiny_http::Request) -> Option<&str> {
    if let Some((_, query)) = request.url().split_once('?')
        && let Some(token) = extract_query_token(query)
    {
        return Some(token);
    }
    for h in request.headers() {
        if h.field.equiv("X-Manifold-Token") {
            return Some(h.value.as_str().trim());
        }
        if h.field.equiv("Authorization")
            && let Some(bearer) = h.value.as_str().trim().strip_prefix("Bearer ")
        {
            return Some(bearer.trim());
        }
        if h.field.equiv("Cookie")
            && let Some(tok) = extract_cookie_token(h.value.as_str())
        {
            return Some(tok);
        }
    }
    None
}

fn mime_for_asset_path(path: &Path) -> &'static str {
    match path.extension().and_then(|s| s.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        _ => "application/octet-stream",
    }
}

fn inject_bridge_into_html(html: &str, bridge_script: &str) -> String {
    if let Some(pos) = html.find("</head>") {
        let mut out = String::with_capacity(html.len() + bridge_script.len() + 2);
        out.push_str(&html[..pos]);
        out.push_str(bridge_script);
        out.push_str(&html[pos..]);
        out
    } else if let Some(pos) = html.find("<body") {
        let mut out = String::with_capacity(html.len() + bridge_script.len() + 2);
        out.push_str(&html[..pos]);
        out.push_str(bridge_script);
        out.push_str(&html[pos..]);
        out
    } else {
        format!("{bridge_script}\n{html}")
    }
}

fn ws_error_response(status: StatusCode, msg: &str) -> ErrorResponse {
    tungstenite::http::Response::builder()
        .status(status)
        .body(Some(msg.to_owned()))
        .unwrap_or_else(|_| tungstenite::http::Response::new(None))
}

#[allow(clippy::too_many_arguments)]
fn run_http_loop(
    server: Arc<tiny_http::Server>,
    active: Arc<AtomicBool>,
    client_count: Arc<AtomicUsize>,
    snapshot: Arc<Mutex<RemoteUiSnapshot>>,
    http_url: String,
    ws_url: String,
    reachable_urls: Vec<String>,
    bind_addr: String,
    http_port: u16,
    ws_port: u16,
    session_token: Arc<str>,
    allowed_hosts: Arc<[String]>,
    full_ui_dir: Option<PathBuf>,
) {
    let has_full_ui = full_ui_dir.is_some();
    let cookie_val =
        format!("manifold_remote_token={session_token}; Path=/; SameSite=Strict; HttpOnly");
    while active.load(Ordering::Acquire) {
        let request = match server.recv_timeout(HTTP_POLL_INTERVAL) {
            Ok(Some(req)) => req,
            Ok(None) => continue,
            Err(_) => break,
        };
        if !active.load(Ordering::Acquire) {
            break;
        }
        let host_ok = request
            .headers()
            .iter()
            .find(|h| h.field.equiv("Host"))
            .is_some_and(|h| is_allowed_host(h.value.as_str(), &allowed_hosts));
        if !host_ok {
            let response = tiny_http::Response::from_string("Forbidden")
                .with_status_code(403)
                .with_header(header("Cache-Control", "no-store"));
            let _ = request.respond(response);
            continue;
        }
        if request.method() != &tiny_http::Method::Get {
            let response = tiny_http::Response::from_string("Method Not Allowed")
                .with_status_code(405)
                .with_header(header("Cache-Control", "no-store"));
            let _ = request.respond(response);
            continue;
        }
        let token_ok = extract_http_token(&request).is_some_and(|provided| {
            constant_time_eq(provided.as_bytes(), session_token.as_bytes())
        });
        if !token_ok {
            let response = tiny_http::Response::from_string(
                "Unauthorized: open the session URL with ?token=<session_token>",
            )
            .with_status_code(401)
            .with_header(header("Cache-Control", "no-store"));
            let _ = request.respond(response);
            continue;
        }
        let (path, query) = request.url().split_once('?').unwrap_or((request.url(), ""));
        let mode = extract_query_param(query, "mode");
        match path {
            "/" | "/index.html" => {
                let want_compact = mode == Some("compact");
                if !want_compact
                    && let Some(ref root) = full_ui_dir
                    && let Ok(raw_html) = std::fs::read_to_string(root.join("index.html"))
                {
                    let bridge = render_full_ui_bridge_script(ws_port, &session_token);
                    let html = inject_bridge_into_html(&raw_html, &bridge);
                    let response = tiny_http::Response::from_string(html)
                        .with_status_code(200)
                        .with_header(header("Content-Type", "text/html; charset=utf-8"))
                        .with_header(header("Set-Cookie", &cookie_val))
                        .with_header(header("Cache-Control", "no-store"));
                    let _ = request.respond(response);
                    continue;
                }
                let title = snapshot
                    .lock()
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|_| "Manifold".to_owned());
                let html =
                    render_touch_page_with_mode(&title, ws_port, &session_token, has_full_ui);
                let response = tiny_http::Response::from_string(html)
                    .with_status_code(200)
                    .with_header(header("Content-Type", "text/html; charset=utf-8"))
                    .with_header(header("Set-Cookie", &cookie_val))
                    .with_header(header("Cache-Control", "no-store"));
                let _ = request.respond(response);
            }
            "/api/state" => {
                let clients = client_count.load(Ordering::Acquire);
                let mut body = snapshot
                    .lock()
                    .map(|s| s.to_json())
                    .unwrap_or_else(|_| json!({ "kind": "snapshot", "parameters": [] }));
                if let Some(net) = body.get_mut("network").and_then(Value::as_object_mut) {
                    net.insert("remoteClients".to_owned(), json!(clients));
                }
                body["connect"] = json!({
                    "httpUrl": http_url,
                    "wsUrl": ws_url,
                    "reachableUrls": reachable_urls,
                    "hasFullUi": has_full_ui,
                    "httpPort": http_port,
                    "wsPort": ws_port,
                    "bindAddr": bind_addr,
                    "clients": clients,
                });
                let response = tiny_http::Response::from_string(body.to_string())
                    .with_status_code(200)
                    .with_header(header("Content-Type", "application/json; charset=utf-8"))
                    .with_header(header("Cache-Control", "no-store"));
                let _ = request.respond(response);
            }
            "/api/connect" => {
                let clients = client_count.load(Ordering::Acquire);
                let name = snapshot
                    .lock()
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|_| "Manifold".to_owned());
                let body = json!({
                    "name": name,
                    "httpUrl": http_url,
                    "wsUrl": ws_url,
                    "reachableUrls": reachable_urls,
                    "hasFullUi": has_full_ui,
                    "httpPort": http_port,
                    "wsPort": ws_port,
                    "bindAddr": bind_addr,
                    "clients": clients,
                });
                let response = tiny_http::Response::from_string(body.to_string())
                    .with_status_code(200)
                    .with_header(header("Content-Type", "application/json; charset=utf-8"))
                    .with_header(header("Cache-Control", "no-store"));
                let _ = request.respond(response);
            }
            other => {
                let rel = other.trim_start_matches('/');
                if let Some(ref root) = full_ui_dir
                    && !rel.is_empty()
                    && !rel.contains("..")
                    && let Ok(candidate) = std::fs::canonicalize(root.join(rel))
                    && candidate.starts_with(root)
                    && candidate.is_file()
                    && let Ok(bytes) = std::fs::read(&candidate)
                {
                    let response = tiny_http::Response::from_data(bytes)
                        .with_status_code(200)
                        .with_header(header("Content-Type", mime_for_asset_path(&candidate)))
                        .with_header(header("Cache-Control", "no-store"));
                    let _ = request.respond(response);
                    continue;
                }
                let response = tiny_http::Response::from_string("Not Found")
                    .with_status_code(404)
                    .with_header(header("Cache-Control", "no-store"));
                let _ = request.respond(response);
            }
        }
    }
}

fn header(name: &str, value: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid ASCII header")
}

#[allow(clippy::too_many_arguments)]
fn run_ws_loop(
    listener: TcpListener,
    active: Arc<AtomicBool>,
    client_count: Arc<AtomicUsize>,
    snapshot: Arc<Mutex<RemoteUiSnapshot>>,
    ws_rx: mpsc::Receiver<WsOutMsg>,
    cmd_tx: mpsc::SyncSender<RemoteUiCommand>,
    session_token: Arc<str>,
    allowed_hosts: Arc<[String]>,
) {
    let ws_config = WebSocketConfig::default()
        .max_message_size(Some(MAX_WS_MESSAGE_BYTES))
        .max_frame_size(Some(MAX_WS_MESSAGE_BYTES));
    let auth_cb = WsAuthCallback {
        token: session_token,
        allowed_hosts,
    };
    let mut pending: Vec<(PendingWs, Instant)> = Vec::new();
    let mut clients: Vec<WsClient> = Vec::new();

    'outer: while active.load(Ordering::Acquire) {
        // 1. Accept new TCP connections (non-blocking).
        while clients.len() + pending.len() < MAX_WS_CLIENTS + MAX_PENDING_HANDSHAKES {
            match listener.accept() {
                Ok((stream, _)) => {
                    if stream.set_nonblocking(true).is_err() {
                        continue;
                    }
                    let _ = stream.set_nodelay(true);
                    match accept_hdr_with_config(stream, auth_cb.clone(), Some(ws_config)) {
                        Ok(ws) => {
                            if clients.len() < MAX_WS_CLIENTS {
                                register_client(ws, &mut clients, &client_count, &snapshot);
                            }
                        }
                        Err(HandshakeError::Interrupted(mid)) => {
                            pending.push((mid, Instant::now()));
                        }
                        Err(HandshakeError::Failure(_)) => {}
                    }
                }
                Err(err) if err.kind() == ErrorKind::WouldBlock => break,
                Err(_) => break 'outer,
            }
        }

        // 2. Drive non-blocking WebSocket handshakes.
        let mut idx = 0;
        while idx < pending.len() {
            let (mid, started_at) = pending.swap_remove(idx);
            if started_at.elapsed() > HANDSHAKE_TIMEOUT {
                continue;
            }
            match mid.handshake() {
                Ok(ws) => {
                    if clients.len() < MAX_WS_CLIENTS {
                        register_client(ws, &mut clients, &client_count, &snapshot);
                    }
                }
                Err(HandshakeError::Interrupted(next_mid)) => {
                    pending.push((next_mid, started_at));
                    // Keep index advancing past the pushed tail on next pass.
                    let last = pending.len() - 1;
                    pending.swap(idx, last);
                    idx += 1;
                }
                Err(HandshakeError::Failure(_)) => {}
            }
        }

        // 3. Drain outbound messages from the host.
        while let Ok(msg) = ws_rx.try_recv() {
            match msg {
                WsOutMsg::Stop => break 'outer,
                WsOutMsg::Snapshot(text) => {
                    for client in &mut clients {
                        // A fresh full snapshot supersedes older queued deltas.
                        client.outbox.clear();
                        client.outbox.push_back(text.clone());
                    }
                }
                WsOutMsg::Text(text) => {
                    for client in &mut clients {
                        if client.outbox.len() >= MAX_CLIENT_OUTBOX {
                            let _ = client.outbox.pop_front();
                        }
                        client.outbox.push_back(text.clone());
                    }
                }
            }
        }

        // 4. Read inbound commands and flush outbound frames for every client.
        let mut c_idx = 0;
        while c_idx < clients.len() {
            let alive = service_ws_client(&mut clients[c_idx], &cmd_tx);
            if !alive {
                let mut dead = clients.swap_remove(c_idx);
                let _ = dead.socket.close(None);
                client_count.store(clients.len(), Ordering::Release);
            } else {
                c_idx += 1;
            }
        }

        // 5. Wait briefly or wake early on outbound messages / Stop.
        match ws_rx.recv_timeout(WS_POLL_INTERVAL) {
            Ok(WsOutMsg::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break 'outer,
            Ok(WsOutMsg::Snapshot(text)) => {
                for client in &mut clients {
                    client.outbox.clear();
                    client.outbox.push_back(text.clone());
                }
            }
            Ok(WsOutMsg::Text(text)) => {
                for client in &mut clients {
                    if client.outbox.len() >= MAX_CLIENT_OUTBOX {
                        let _ = client.outbox.pop_front();
                    }
                    client.outbox.push_back(text.clone());
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }

    // Clean teardown: close every active WebSocket client and drop listener.
    for mut client in clients {
        let _ = client.socket.close(None);
        let _ = client.socket.flush();
    }
    pending.clear();
    drop(listener);
    client_count.store(0, Ordering::Release);
}

fn register_client(
    socket: WebSocket<TcpStream>,
    clients: &mut Vec<WsClient>,
    client_count: &Arc<AtomicUsize>,
    snapshot: &Arc<Mutex<RemoteUiSnapshot>>,
) {
    let mut outbox = VecDeque::new();
    let count_after = clients.len() + 1;
    let initial = snapshot
        .lock()
        .map(|s| {
            let mut val = s.to_json();
            if let Some(net) = val.get_mut("network").and_then(Value::as_object_mut) {
                net.insert("remoteClients".to_owned(), json!(count_after));
            }
            val.to_string()
        })
        .unwrap_or_else(|_| json!({ "kind": "snapshot", "parameters": [] }).to_string());
    outbox.push_back(initial);
    clients.push(WsClient { socket, outbox });
    client_count.store(clients.len(), Ordering::Release);
}

fn service_ws_client(client: &mut WsClient, cmd_tx: &mpsc::SyncSender<RemoteUiCommand>) -> bool {
    // Drain inbound messages (bounded per tick so one client cannot starve others).
    for _ in 0..16 {
        match client.socket.read() {
            Ok(Message::Text(text)) => {
                if let Some(cmd) = parse_client_command(&text) {
                    let _ = cmd_tx.try_send(cmd);
                }
            }
            Ok(Message::Close(_)) => return false,
            Ok(_) => {}
            Err(tungstenite::Error::Io(ref err)) if err.kind() == ErrorKind::WouldBlock => break,
            Err(_) => return false,
        }
    }

    // Flush queued outbound frames.
    while let Some(text) = client.outbox.pop_front() {
        match client.socket.send(Message::Text(text.into())) {
            Ok(()) => {}
            Err(tungstenite::Error::Io(ref err)) if err.kind() == ErrorKind::WouldBlock => break,
            Err(_) => return false,
        }
    }
    match client.socket.flush() {
        Ok(()) => true,
        Err(tungstenite::Error::Io(ref err)) if err.kind() == ErrorKind::WouldBlock => true,
        Err(_) => false,
    }
}

fn valid_param_path(value: &Value) -> Option<String> {
    let path = value.as_str()?;
    if path.starts_with('/') && path.len() <= MAX_PATH_LEN {
        Some(path.to_owned())
    } else {
        None
    }
}

fn parse_numeric(value: &Value) -> Option<f64> {
    if let Some(v) = value.as_f64() {
        v.is_finite().then_some(v)
    } else {
        value.as_bool().map(|b| if b { 1.0 } else { 0.0 })
    }
}

fn parse_quality_mode_str(value: &Value) -> Option<String> {
    if let Some(s) = value.as_str() {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some("auto".to_owned()),
            "studio" => Some("studio".to_owned()),
            "live" => Some("live".to_owned()),
            "eco" => Some("eco".to_owned()),
            _ => None,
        }
    } else if let Some(n) = value.as_u64() {
        match n {
            0 => Some("auto".to_owned()),
            1 => Some("studio".to_owned()),
            2 => Some("live".to_owned()),
            3 => Some("eco".to_owned()),
            _ => None,
        }
    } else {
        None
    }
}

/// Parse an inbound client WebSocket JSON command.
pub fn parse_client_command(text: &str) -> Option<RemoteUiCommand> {
    let msg: Value = serde_json::from_str(text).ok()?;
    let kind = msg["kind"].as_str()?;
    match kind {
        "gesture-begin" => Some(RemoteUiCommand::GestureBegin {
            path: valid_param_path(&msg["path"])?,
        }),
        "parameter" => Some(RemoteUiCommand::Parameter {
            path: valid_param_path(&msg["path"])?,
            value: parse_numeric(&msg["value"])?,
        }),
        "gesture-end" => Some(RemoteUiCommand::GestureEnd {
            path: valid_param_path(&msg["path"])?,
        }),
        "xy" => Some(RemoteUiCommand::Xy {
            x_path: valid_param_path(&msg["xPath"])?,
            x_value: parse_numeric(&msg["xValue"])?,
            y_path: valid_param_path(&msg["yPath"])?,
            y_value: parse_numeric(&msg["yValue"])?,
        }),
        "quality.setMode" | "quality-set-mode" => Some(RemoteUiCommand::QualitySetMode {
            mode: parse_quality_mode_str(&msg["mode"])?,
        }),
        "editor-ipc" => {
            let message = msg.get("message")?.clone();
            if message.is_object() {
                Some(RemoteUiCommand::EditorIpc { message })
            } else {
                None
            }
        }
        "app-message" => {
            let payload = msg.get("payload")?.clone();
            Some(RemoteUiCommand::AppMessage { payload })
        }
        "app-state" => {
            let state = msg.get("state").cloned().unwrap_or(Value::Null);
            Some(RemoteUiCommand::AppState { state })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote_ui_page::render_touch_page;

    #[test]
    fn touch_page_is_self_contained_with_zero_external_cdns() {
        let html = render_touch_page("Test <Synth> \"</script>", 54322, "deadbeef01234567");
        assert!(html.contains("Test &lt;Synth&gt;"));
        assert!(html.contains("const WS_PORT = 54322;"));
        assert!(html.contains("const AUTH_TOKEN = \"deadbeef01234567\";"));
        assert!(!html.contains("\"</script>"));
        assert!(!html.contains("https://"));
        assert!(!html.contains("http://"));
    }

    #[test]
    fn full_ui_remote_mode_serves_injected_html_static_assets_and_compact_fallback() {
        let dir = std::env::temp_dir().join(format!(
            "manifold-remote-full-ui-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("index.html"),
            "<!doctype html><html><head><title>Morphulator</title></head><body><div id=\"app\"></div><script src=\"/editor.js\"></script></body></html>",
        )
        .unwrap();
        std::fs::write(dir.join("editor.js"), "window.__loaded = true;").unwrap();

        let snap = RemoteUiSnapshot {
            name: "Morphulator".into(),
            ..RemoteUiSnapshot::default()
        };
        let mut srv = RemoteUiServer::start_with_options(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            0,
            snap,
            Arc::new(AtomicUsize::new(0)),
            RemoteUiOptions {
                full_ui_dir: Some(dir.clone()),
                session_token: Some("sticky0123456789".into()),
                prefer_sticky_port: false,
            },
        )
        .expect("start remote UI server with full_ui_dir");

        assert!(srv.has_full_ui());
        assert_eq!(srv.session_token(), "sticky0123456789");

        let fetch = |req_line: &str, extra_hdr: &str| -> String {
            use std::io::{Read, Write};
            let mut stream = TcpStream::connect(srv.http_addr()).unwrap();
            let raw = format!(
                "{req_line} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{extra_hdr}Connection: close\r\n\r\n",
                srv.http_addr().port()
            );
            stream.write_all(raw.as_bytes()).unwrap();
            let mut out = String::new();
            stream.read_to_string(&mut out).unwrap();
            out
        };

        // Default GET / serves the real Full Plugin UI HTML with injected IPC bridge & Set-Cookie!
        let full = fetch("GET /?token=sticky0123456789", "");
        assert!(full.contains("200 OK"), "{full}");
        assert!(full.contains("Set-Cookie: manifold_remote_token=sticky0123456789"));
        assert!(full.contains("window.ipc = {"));
        assert!(full.contains("<div id=\"app\"></div>"));

        // Sub-resources authenticate via the cookie set on `/`!
        let js = fetch(
            "GET /editor.js",
            "Cookie: manifold_remote_token=sticky0123456789\r\n",
        );
        assert!(js.contains("200 OK"), "{js}");
        assert!(js.contains("window.__loaded = true;"));

        // Explicit ?mode=compact falls back to the compact touch controller with Full UI switcher!
        let compact = fetch("GET /?mode=compact&token=sticky0123456789", "");
        assert!(compact.contains("200 OK"), "{compact}");
        assert!(compact.contains("XY Performance Pad"));
        assert!(compact.contains("Full UI"));

        // Path traversal is rejected!
        let trav = fetch("GET /../etc/passwd?token=sticky0123456789", "");
        assert!(trav.contains("404 Not Found"), "{trav}");

        srv.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn client_command_parser_validates_all_supported_kinds() {
        assert_eq!(
            parse_client_command(r#"{"kind":"gesture-begin","path":"/cutoff"}"#),
            Some(RemoteUiCommand::GestureBegin {
                path: "/cutoff".into()
            })
        );
        assert_eq!(
            parse_client_command(r#"{"kind":"parameter","path":"/cutoff","value":1200.5}"#),
            Some(RemoteUiCommand::Parameter {
                path: "/cutoff".into(),
                value: 1200.5
            })
        );
        assert_eq!(
            parse_client_command(r#"{"kind":"gesture-end","path":"/cutoff"}"#),
            Some(RemoteUiCommand::GestureEnd {
                path: "/cutoff".into()
            })
        );
        assert_eq!(
            parse_client_command(
                r#"{"kind":"xy","xPath":"/cutoff","xValue":800,"yPath":"/res","yValue":0.4}"#
            ),
            Some(RemoteUiCommand::Xy {
                x_path: "/cutoff".into(),
                x_value: 800.0,
                y_path: "/res".into(),
                y_value: 0.4,
            })
        );
        assert_eq!(
            parse_client_command(r#"{"kind":"quality.setMode","mode":"ECO"}"#),
            Some(RemoteUiCommand::QualitySetMode { mode: "eco".into() })
        );
        assert_eq!(
            parse_client_command(r#"{"kind":"quality.setMode","mode":2}"#),
            Some(RemoteUiCommand::QualitySetMode {
                mode: "live".into()
            })
        );
        assert!(
            parse_client_command(r#"{"kind":"parameter","path":"no-slash","value":1}"#).is_none()
        );
        assert!(parse_client_command(r#"{"kind":"quality.setMode","mode":"bogus"}"#).is_none());
    }
}
