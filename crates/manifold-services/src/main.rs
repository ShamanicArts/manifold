//! Local host bridge. Preview servers proxy this route for browser projects.
use manifold_services::ServiceHost;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::Read,
    time::{Duration, Instant},
};
fn is_loopback_host(host: &str) -> bool {
    let bare = host
        .strip_prefix('[')
        .and_then(|rest| rest.split(']').next())
        .unwrap_or_else(|| host.split(':').next().unwrap_or(""));
    matches!(bare, "127.0.0.1" | "localhost" | "::1")
}

fn is_allowed_origin(origin: &str) -> bool {
    let Some(rest) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    is_loopback_host(authority)
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let address = std::env::args().nth(1).unwrap_or("127.0.0.1:4180".into());
    let server = tiny_http::Server::http(&address)?;
    println!(
        "Manifold service bridge http://{}/__manifold/services",
        server.server_addr()
    );
    let mut sessions = BTreeMap::<String, (ServiceHost, Instant)>::new();
    loop {
        // Expired browser sessions release sockets, query servers and Link peers.
        sessions.retain(|_, (_, seen)| seen.elapsed() < Duration::from_secs(15));
        let Some(mut request) = server.recv_timeout(Duration::from_millis(100))? else {
            continue;
        };
        if request.method() != &tiny_http::Method::Post || request.url() != "/__manifold/services" {
            let _ = request.respond(
                tiny_http::Response::from_string("POST a service command").with_status_code(404),
            );
            continue;
        }
        let host_ok = request
            .headers()
            .iter()
            .find(|h| h.field.equiv("Host"))
            .is_some_and(|h| is_loopback_host(h.value.as_str()));
        let content_type_ok = request
            .headers()
            .iter()
            .find(|h| h.field.equiv("Content-Type"))
            .is_some_and(|h| {
                h.value
                    .as_str()
                    .trim()
                    .to_ascii_lowercase()
                    .starts_with("application/json")
            });
        let origin_ok = request
            .headers()
            .iter()
            .filter(|h| h.field.equiv("Origin"))
            .all(|h| is_allowed_origin(h.value.as_str()));
        if !host_ok || !content_type_ok || !origin_ok {
            let _ = request.respond(
                tiny_http::Response::from_string(
                    "Forbidden: loopback application/json requests only",
                )
                .with_status_code(403),
            );
            continue;
        }
        let mut bytes = String::new();
        let read = request.as_reader().take(256_001).read_to_string(&mut bytes);
        let result = (|| -> Result<Value, String> {
            read.map_err(|e| e.to_string())?;
            if bytes.len() > 256_000 {
                return Err("Request exceeds 256 KB".into());
            }
            let body: Value = serde_json::from_str(&bytes).map_err(|e| e.to_string())?;
            let session = body["session"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 128)
                .ok_or("Missing session ID")?;
            if body["command"]["operation"] == "session.close" {
                sessions.remove(session);
                return Ok(json!({"closed":true}));
            }
            if !sessions.contains_key(session) && sessions.len() >= 16 {
                return Err("Session capacity reached".into());
            }
            let (host, seen) = sessions
                .entry(session.into())
                .or_insert_with(|| (ServiceHost::new(), Instant::now()));
            *seen = Instant::now();
            host.request(body["command"].clone())
        })();
        let (code, body) = match result {
            Ok(v) => (200, json!({"result":v})),
            Err(e) => (400, json!({"error":e})),
        };
        let response = tiny_http::Response::from_string(body.to_string())
            .with_status_code(code)
            .with_header(
                tiny_http::Header::from_bytes("Content-Type", "application/json").unwrap(),
            );
        let _ = request.respond(response);
    }
}

#[cfg(test)]
mod tests {
    use super::{is_allowed_origin, is_loopback_host};

    #[test]
    fn loopback_host_accepts_only_loopback_authorities() {
        assert!(is_loopback_host("127.0.0.1:4180"));
        assert!(is_loopback_host("localhost:5173"));
        assert!(is_loopback_host("[::1]:4180"));
        assert!(is_loopback_host("127.0.0.1"));
        assert!(!is_loopback_host("evil.example:4180"));
        assert!(!is_loopback_host("127.0.0.1.evil.example"));
        assert!(!is_loopback_host(""));
    }

    #[test]
    fn allowed_origin_rejects_cross_origin_and_non_http() {
        assert!(is_allowed_origin("http://127.0.0.1:4180"));
        assert!(is_allowed_origin("http://localhost:5173"));
        assert!(is_allowed_origin("https://[::1]:8443"));
        assert!(!is_allowed_origin("https://evil.example"));
        assert!(!is_allowed_origin("http://localhost.evil.example"));
        assert!(!is_allowed_origin("file:///tmp/x.html"));
        assert!(!is_allowed_origin("null"));
    }
}
