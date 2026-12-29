//! Opt-in off-audio-thread Per-Plugin MCP Server (`POST /mcp`, Streamable HTTP JSON-RPC 2.0).
//!
//! # Architecture (Ports & Adapters)
//! - Graph-agnostic: implements the MCP Streamable HTTP transport (`initialize`,
//!   `notifications/initialized`, `ping`, `tools/list`, `tools/call`) on top of `tiny_http`
//!   and delegates every plugin inspection/control action through the [`McpBackend`] trait.
//! - Strictly **OFF by default**: zero sockets or threads until [`McpHttpServer::start`] is called.
//! - Security:
//!   - Loopback (`127.0.0.1` / `::1`): auth-free by default for frictionless local agent attach,
//!     while still enforcing strict loopback `Host` and `Origin` checks against DNS rebinding.
//!   - Non-loopback (`0.0.0.0` / LAN / Tailscale): requires `Authorization: Bearer <token>` or
//!     `X-Manifold-Token: <token>` checked in constant time.
//! - Registers/deregisters atomically in [`crate::mcp_registry`] so `manifold mcp list` and
//!   `manifold mcp proxy` discover running plugin instances automatically.

use std::io::Read;
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::mcp_registry::{
    McpInstanceRecord, deregister_instance, now_epoch_ms, register_instance,
};
use crate::remote_ui::format_advertise_host;

const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
const HTTP_POLL_INTERVAL: Duration = Duration::from_millis(25);
const MAX_BODY_BYTES: usize = 512 * 1024;

/// Tool descriptor returned by `tools/list`.
#[derive(Clone, Debug)]
pub struct McpToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
}

impl McpToolSpec {
    pub fn to_json(&self) -> Value {
        json!({
            "name": self.name,
            "description": self.description,
            "inputSchema": self.input_schema,
        })
    }
}

/// Port trait implemented by a plug-in host (e.g. `manifold-plugin-host`) to handle MCP tool calls
/// strictly off the audio thread.
pub trait McpBackend: Send + Sync + 'static {
    fn server_name(&self) -> String;
    fn server_version(&self) -> String;
    fn product_id(&self) -> String {
        String::new()
    }
    fn tools(&self) -> Vec<McpToolSpec>;
    fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, String>;
}

/// Optional settings for [`McpHttpServer::start`].
#[derive(Clone, Debug, Default)]
pub struct McpServerOptions {
    /// Force bearer-token authentication even on loopback binds.
    pub require_token_on_loopback: bool,
    /// Optional pre-existing bearer token (e.g. sticky across toggles).
    pub bearer_token: Option<String>,
    /// Skip writing to the global live-instance registry file (useful for isolated unit tests).
    pub skip_registry: bool,
}

/// Off-audio-thread Streamable HTTP JSON-RPC 2.0 MCP server.
pub struct McpHttpServer {
    addr: SocketAddr,
    url: String,
    instance_id: String,
    bearer_token: Option<String>,
    skip_registry: bool,
    active: Arc<AtomicBool>,
    server: Option<Arc<tiny_http::Server>>,
    thread: Option<JoinHandle<()>>,
}

impl McpHttpServer {
    pub fn start(
        bind_ip: IpAddr,
        port: u16,
        backend: Arc<dyn McpBackend>,
        options: McpServerOptions,
    ) -> Result<Self, String> {
        let bind_addr = SocketAddr::new(bind_ip, port);
        let server = tiny_http::Server::http(bind_addr)
            .map_err(|err| format!("MCP HTTP bind failed on {bind_addr}: {err}"))?;
        let addr = server
            .server_addr()
            .to_ip()
            .ok_or_else(|| "MCP HTTP server did not resolve an IP socket".to_owned())?;

        let is_loopback = bind_ip.is_loopback();
        let require_token = !is_loopback || options.require_token_on_loopback;
        let bearer_token = if require_token {
            Some(
                options
                    .bearer_token
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(generate_hex_token),
            )
        } else {
            None
        };

        let advertise_host = format_advertise_host(bind_ip);
        let url = format!("http://{advertise_host}:{}/mcp", addr.port());
        let instance_id = generate_instance_id(&backend.server_name());
        let session_id = generate_hex_token();
        let allowed_hosts = build_allowed_hosts(bind_ip, &advertise_host);

        let active = Arc::new(AtomicBool::new(true));
        let server = Arc::new(server);

        if !options.skip_registry {
            register_instance(McpInstanceRecord {
                instance_id: instance_id.clone(),
                pid: std::process::id(),
                kind: "native".to_owned(),
                plugin_name: backend.server_name(),
                product_id: backend.product_id(),
                url: url.clone(),
                bind_addr: bind_ip.to_string(),
                token_required: require_token,
                updated_at_ms: now_epoch_ms(),
            });
        }

        let thread = {
            let server = Arc::clone(&server);
            let active = Arc::clone(&active);
            let backend = Arc::clone(&backend);
            let token_opt = bearer_token.clone();
            let instance_id_c = instance_id.clone();
            let url_c = url.clone();
            let session_id_c = session_id;
            std::thread::Builder::new()
                .name("manifold-mcp-http".into())
                .spawn(move || {
                    run_mcp_loop(
                        server,
                        active,
                        backend,
                        token_opt,
                        allowed_hosts,
                        instance_id_c,
                        url_c,
                        session_id_c,
                    );
                })
                .map_err(|err| format!("Failed to spawn MCP HTTP thread: {err}"))?
        };

        Ok(Self {
            addr,
            url,
            instance_id,
            bearer_token,
            skip_registry: options.skip_registry,
            active,
            server: Some(server),
            thread: Some(thread),
        })
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn instance_id(&self) -> &str {
        &self.instance_id
    }

    pub fn bearer_token(&self) -> Option<&str> {
        self.bearer_token.as_deref()
    }

    pub fn stop(&mut self) {
        self.active.store(false, Ordering::Release);
        if let Some(server) = self.server.as_ref() {
            server.unblock();
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        self.server = None;
        let close_deadline = Instant::now() + Duration::from_millis(250);
        while Instant::now() < close_deadline {
            if TcpStream::connect_timeout(&self.addr, Duration::from_millis(10)).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        if !self.skip_registry {
            deregister_instance(&self.instance_id);
        }
    }
}

impl Drop for McpHttpServer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_mcp_loop(
    server: Arc<tiny_http::Server>,
    active: Arc<AtomicBool>,
    backend: Arc<dyn McpBackend>,
    bearer_token: Option<String>,
    allowed_hosts: Vec<String>,
    instance_id: String,
    url: String,
    session_id: String,
) {
    while active.load(Ordering::Acquire) {
        let mut request = match server.recv_timeout(HTTP_POLL_INTERVAL) {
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
            respond_text(request, 403, "Forbidden host");
            continue;
        }
        if let Some(origin) = request
            .headers()
            .iter()
            .find(|h| h.field.equiv("Origin"))
            .map(|h| h.value.as_str())
            && !is_allowed_origin(origin, &allowed_hosts)
        {
            respond_text(request, 403, "Forbidden origin");
            continue;
        }

        let path = request.url().split('?').next().unwrap_or("/");
        if request.method() == &tiny_http::Method::Options {
            let response = tiny_http::Response::empty(204)
                .with_header(header(
                    "Access-Control-Allow-Methods",
                    "GET, POST, DELETE, OPTIONS",
                ))
                .with_header(header(
                    "Access-Control-Allow-Headers",
                    "Content-Type, Authorization, X-Manifold-Token, Mcp-Session-Id",
                ))
                .with_header(header("Cache-Control", "no-store"));
            let _ = request.respond(response);
            continue;
        }

        if let Some(ref expected) = bearer_token {
            let provided = extract_bearer_token(&request);
            if provided.is_none_or(|t| !constant_time_eq(t.as_bytes(), expected.as_bytes())) {
                respond_json(
                    request,
                    401,
                    &json!({"error": "Unauthorized: missing or invalid Bearer token"}),
                    None,
                );
                continue;
            }
        }

        match (request.method(), path) {
            (&tiny_http::Method::Get, "/health") => {
                respond_json(
                    request,
                    200,
                    &json!({
                        "ok": true,
                        "instanceId": instance_id,
                        "name": backend.server_name(),
                        "version": backend.server_version(),
                        "url": url,
                    }),
                    None,
                );
            }
            (&tiny_http::Method::Delete, "/mcp") => {
                let response = tiny_http::Response::empty(204)
                    .with_header(header("Cache-Control", "no-store"));
                let _ = request.respond(response);
            }
            (&tiny_http::Method::Get, "/mcp") => {
                respond_json(
                    request,
                    200,
                    &json!({
                        "transport": "streamable-http",
                        "protocolVersion": MCP_PROTOCOL_VERSION,
                        "serverInfo": {
                            "name": backend.server_name(),
                            "version": backend.server_version(),
                        },
                        "instanceId": instance_id,
                        "endpoint": "/mcp",
                    }),
                    Some(&session_id),
                );
            }
            (&tiny_http::Method::Post, "/mcp") => {
                let mut body = Vec::new();
                let mut limited = request.as_reader().take((MAX_BODY_BYTES + 1) as u64);
                if limited.read_to_end(&mut body).is_err() {
                    respond_json(
                        request,
                        400,
                        &jsonrpc_error(Value::Null, -32700, "Failed to read request body"),
                        None,
                    );
                    continue;
                }
                if body.len() > MAX_BODY_BYTES {
                    respond_json(
                        request,
                        413,
                        &jsonrpc_error(Value::Null, -32600, "Request body exceeds 512 KiB limit"),
                        None,
                    );
                    continue;
                }
                let Ok(payload) = serde_json::from_slice::<Value>(&body) else {
                    respond_json(
                        request,
                        400,
                        &jsonrpc_error(Value::Null, -32700, "Invalid JSON-RPC payload"),
                        None,
                    );
                    continue;
                };
                match handle_jsonrpc_message(&payload, backend.as_ref()) {
                    JsonRpcReply::Response(resp) => {
                        respond_json(request, 200, &resp, Some(&session_id));
                    }
                    JsonRpcReply::Accepted => {
                        let response = tiny_http::Response::empty(202)
                            .with_header(header("Mcp-Session-Id", &session_id))
                            .with_header(header("Cache-Control", "no-store"));
                        let _ = request.respond(response);
                    }
                }
            }
            _ => {
                respond_text(request, 404, "Not Found");
            }
        }
    }
}

enum JsonRpcReply {
    Response(Value),
    Accepted,
}

fn handle_jsonrpc_message(msg: &Value, backend: &dyn McpBackend) -> JsonRpcReply {
    let Some(obj) = msg.as_object() else {
        return JsonRpcReply::Response(jsonrpc_error(
            Value::Null,
            -32600,
            "JSON-RPC request must be an object",
        ));
    };
    let id = obj.get("id").cloned();
    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return JsonRpcReply::Response(jsonrpc_error(
            id.unwrap_or(Value::Null),
            -32600,
            "Missing JSON-RPC method",
        ));
    };
    let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

    // Notifications (no `id`) receive HTTP 202 Accepted per MCP Streamable HTTP spec.
    let Some(req_id) = id else {
        return JsonRpcReply::Accepted;
    };

    match method {
        "initialize" => JsonRpcReply::Response(jsonrpc_result(
            req_id,
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {
                    "tools": { "listChanged": false },
                },
                "serverInfo": {
                    "name": backend.server_name(),
                    "version": backend.server_version(),
                },
            }),
        )),
        "ping" => JsonRpcReply::Response(jsonrpc_result(req_id, json!({}))),
        "tools/list" => {
            let tools: Vec<Value> = backend.tools().iter().map(McpToolSpec::to_json).collect();
            JsonRpcReply::Response(jsonrpc_result(req_id, json!({ "tools": tools })))
        }
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return JsonRpcReply::Response(jsonrpc_error(
                    req_id,
                    -32602,
                    "tools/call requires string params.name",
                ));
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match backend.call_tool(name, arguments) {
                Ok(structured) => {
                    let text = serde_json::to_string_pretty(&structured)
                        .unwrap_or_else(|_| structured.to_string());
                    JsonRpcReply::Response(jsonrpc_result(
                        req_id,
                        json!({
                            "content": [{ "type": "text", "text": text }],
                            "structuredContent": structured,
                            "isError": false,
                        }),
                    ))
                }
                Err(err) => JsonRpcReply::Response(jsonrpc_result(
                    req_id,
                    json!({
                        "content": [{ "type": "text", "text": err }],
                        "isError": true,
                    }),
                )),
            }
        }
        "resources/list" => {
            JsonRpcReply::Response(jsonrpc_result(req_id, json!({ "resources": [] })))
        }
        "prompts/list" => JsonRpcReply::Response(jsonrpc_result(req_id, json!({ "prompts": [] }))),
        _ => JsonRpcReply::Response(jsonrpc_error(
            req_id,
            -32601,
            &format!("Method not found: {method}"),
        )),
    }
}

fn jsonrpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn jsonrpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        },
    })
}

fn header(name: &str, value: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid ASCII header")
}

fn respond_text(request: tiny_http::Request, status: u16, body: &str) {
    let response = tiny_http::Response::from_string(body)
        .with_status_code(status)
        .with_header(header("Content-Type", "text/plain; charset=utf-8"))
        .with_header(header("Cache-Control", "no-store"));
    let _ = request.respond(response);
}

fn respond_json(request: tiny_http::Request, status: u16, body: &Value, session_id: Option<&str>) {
    let mut response = tiny_http::Response::from_string(body.to_string())
        .with_status_code(status)
        .with_header(header("Content-Type", "application/json; charset=utf-8"))
        .with_header(header("Cache-Control", "no-store"));
    if let Some(sid) = session_id {
        response = response.with_header(header("Mcp-Session-Id", sid));
    }
    let _ = request.respond(response);
}

fn extract_bearer_token(request: &tiny_http::Request) -> Option<&str> {
    for h in request.headers() {
        if h.field.equiv("Authorization")
            && let Some(bearer) = h.value.as_str().trim().strip_prefix("Bearer ")
        {
            return Some(bearer.trim());
        }
        if h.field.equiv("X-Manifold-Token") {
            return Some(h.value.as_str().trim());
        }
    }
    None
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

fn strip_host_port(host_header: &str) -> &str {
    let trimmed = host_header.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        rest.split(']').next().unwrap_or(trimmed)
    } else if let Some((host, _port)) = trimmed.rsplit_once(':') {
        if !host.contains(':') { host } else { trimmed }
    } else {
        trimmed
    }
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
    let explicit = bind_ip.to_string().to_ascii_lowercase();
    if !bind_ip.is_unspecified() && !hosts.contains(&explicit) {
        hosts.push(explicit);
    }
    hosts
}

fn is_allowed_host(host_header: &str, allowed_hosts: &[String]) -> bool {
    let host = strip_host_port(host_header).to_ascii_lowercase();
    if allowed_hosts.iter().any(|allowed| allowed == &host) {
        return true;
    }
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

fn generate_hex_token() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let mut raw = [0u8; 16];
    let mut filled = false;
    #[cfg(unix)]
    {
        if let Ok(mut f) = std::fs::File::open("/dev/urandom")
            && f.read_exact(&mut raw).is_ok()
        {
            filled = true;
        }
    }
    if !filled {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = u64::from(std::process::id());
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        raw[..8]
            .copy_from_slice(&(now as u64 ^ pid.wrapping_mul(0x9E37_79B9_7F4A_7C15)).to_le_bytes());
        raw[8..].copy_from_slice(
            &(seq.wrapping_mul(0xBF58_476D_1CE4_E5B9) ^ (now >> 64) as u64).to_le_bytes(),
        );
    }
    let mut hex = String::with_capacity(32);
    for b in raw {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn generate_instance_id(name: &str) -> String {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_owned();
    let base = if slug.is_empty() { "manifold" } else { &slug };
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{base}-{}-{seq}", std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::Ipv4Addr;

    struct DummyBackend;
    impl McpBackend for DummyBackend {
        fn server_name(&self) -> String {
            "TestSynth".into()
        }
        fn server_version(&self) -> String {
            "0.2.69".into()
        }
        fn tools(&self) -> Vec<McpToolSpec> {
            vec![McpToolSpec {
                name: "echo",
                description: "Echo input",
                input_schema: json!({"type": "object"}),
            }]
        }
        fn call_tool(&self, name: &str, arguments: Value) -> Result<Value, String> {
            if name == "echo" {
                Ok(json!({ "echoed": arguments }))
            } else {
                Err(format!("unknown tool: {name}"))
            }
        }
    }

    fn http_post(addr: SocketAddr, body: &str, extra_headers: &str) -> String {
        let mut stream = TcpStream::connect(addr).unwrap();
        let req = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n{body}",
            addr.port(),
            body.len()
        );
        stream.write_all(req.as_bytes()).unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn mcp_streamable_http_handles_initialize_list_call_and_bearer_auth() {
        let mut srv = McpHttpServer::start(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            0,
            Arc::new(DummyBackend),
            McpServerOptions {
                require_token_on_loopback: true,
                bearer_token: Some("secret-token".into()),
                skip_registry: true,
            },
        )
        .expect("start MCP server");

        // Reject missing token
        let unauth = http_post(
            srv.addr(),
            r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            "",
        );
        assert!(unauth.contains("401 Unauthorized"), "{unauth}");

        // Initialize + tools/list + tools/call with valid token
        let auth = "Authorization: Bearer secret-token\r\n";
        let init = http_post(
            srv.addr(),
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            auth,
        );
        assert!(init.contains("200 OK"), "{init}");
        assert!(init.contains("TestSynth"));
        assert!(init.contains("Mcp-Session-Id:"));

        let list = http_post(
            srv.addr(),
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            auth,
        );
        assert!(list.contains("\"echo\""), "{list}");

        let call = http_post(
            srv.addr(),
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"echo","arguments":{"cutoff":880}}}"#,
            auth,
        );
        assert!(call.contains("\"cutoff\":880"), "{call}");
        assert!(call.contains("\"isError\":false"), "{call}");

        srv.stop();
    }
}
