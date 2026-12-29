use manifold_services::{ServiceHost, encode_osc};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{TcpStream, UdpSocket},
    thread,
    time::{Duration, Instant},
};
fn call(host: &ServiceHost, operation: &str, options: Value) -> Value {
    let mut c = options;
    c["operation"] = operation.into();
    host.request(c).unwrap()
}
fn until(host: &ServiceHost, kind: &str) -> Value {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        let batch = call(host, "events.poll", json!({}));
        if let Some(e) = batch["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["type"] == kind)
        {
            return e.clone();
        }
        thread::sleep(Duration::from_millis(5));
    }
    panic!("No {kind} event");
}
#[test]
fn tcp_accept_chunks_response_and_close() {
    let host = ServiceHost::new();
    let server = call(&host, "tcp.listen", json!({"address":"127.0.0.1:0"}));
    let mut peer = TcpStream::connect(server["address"].as_str().unwrap()).unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let accepted = until(&host, "accepted");
    peer.write_all(b"part").unwrap();
    let e = until(&host, "tcp");
    assert_eq!(e["data"], json!([112, 97, 114, 116]));
    call(
        &host,
        "tcp.write",
        json!({"id":accepted["id"],"data":[111,107]}),
    );
    let mut response = [0; 2];
    peer.read_exact(&mut response).unwrap();
    assert_eq!(&response, b"ok");
    drop(peer);
    assert_eq!(until(&host, "closed")["id"], accepted["id"]);
    call(&host, "socket.close", json!({"id":server["id"]}));
    assert!(TcpStream::connect(server["address"].as_str().unwrap()).is_err());
}
#[test]
fn tcp_connect_writes_to_external_listener() {
    let external = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = ServiceHost::new();
    let socket = call(
        &host,
        "tcp.connect",
        json!({"address":external.local_addr().unwrap().to_string()}),
    );
    let (mut peer, _) = external.accept().unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    call(&host, "tcp.write", json!({"id":socket["id"],"data":[42]}));
    let mut b = [0];
    peer.read_exact(&mut b).unwrap();
    assert_eq!(b, [42]);
}
#[test]
fn udp_boundaries_sender_and_response() {
    let host = ServiceHost::new();
    let server = call(&host, "udp.bind", json!({"address":"127.0.0.1:0"}));
    let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
    peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    peer.send_to(&[1, 2, 3], server["address"].as_str().unwrap())
        .unwrap();
    let event = until(&host, "udp");
    assert_eq!(event["data"], json!([1, 2, 3]));
    assert_eq!(event["peer"], peer.local_addr().unwrap().to_string());
    call(
        &host,
        "udp.send",
        json!({"id":server["id"],"address":event["peer"],"data":[9,8]}),
    );
    let mut b = [0; 8];
    let (n, _) = peer.recv_from(&mut b).unwrap();
    assert_eq!(&b[..n], &[9, 8]);
    assert!(host.request(json!({"operation":"udp.send","id":server["id"],"address":event["peer"],"data":vec![0;16_385]})).is_err());
}
#[test]
fn real_osc_and_query_http_websocket_use_accepted_snapshot() {
    let host = ServiceHost::new();
    let server = call(&host, "osc.bind", json!({"address":"127.0.0.1:0"}));
    let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
    peer.send_to(
        &encode_osc("/tone", &json!([440])).unwrap(),
        server["address"].as_str().unwrap(),
    )
    .unwrap();
    let event = until(&host, "osc");
    assert_eq!(event["path"], "/tone");
    assert_eq!(event["args"], json!([440.0]));
    let endpoint =
        json!({"path":"/tone","label":"Osc Tone","unit":"Hz","min":40,"max":2000,"value":220});
    call(&host, "endpoints.publish", json!({"endpoints":[endpoint]}));
    let query = call(
        &host,
        "oscQuery.start",
        json!({"address":"127.0.0.1:0","oscPort":8000}),
    );
    let address = query["address"].as_str().unwrap();
    let mut http = TcpStream::connect(address).unwrap();
    http.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    http.write_all(b"GET /tone HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    http.read_to_string(&mut response).unwrap();
    assert!(response.contains("\"VALUE\":[220]"));
    assert!(response.contains("\"DESCRIPTION\":\"Osc Tone\""));
    assert!(response.contains("\"UNIT\":[\"Hz\"]"));
    let (mut ws, _) = tungstenite::connect(format!("ws://{address}/")).unwrap();
    if let tungstenite::stream::MaybeTlsStream::Plain(stream) = ws.get_mut() {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
    }
    ws.send(tungstenite::Message::Text(
        json!({"COMMAND":"LISTEN","DATA":"/tone"})
            .to_string()
            .into(),
    ))
    .unwrap();
    assert!(matches!(
        ws.read().unwrap(),
        tungstenite::Message::Binary(_)
    ));
    call(
        &host,
        "endpoints.publish",
        json!({"endpoints":[{"path":"/tone","min":40,"max":2000,"value":880}]}),
    );
    let packet = ws.read().unwrap();
    let tungstenite::Message::Binary(bytes) = packet else {
        panic!("Expected OSC binary notification")
    };
    let (_, packet) = rosc::decoder::decode_udp(&bytes).unwrap();
    let rosc::OscPacket::Message(m) = packet else {
        panic!()
    };
    assert_eq!(m.args[0], rosc::OscType::Float(880.));
    ws.close(None).unwrap();
    call(&host, "oscQuery.stop", json!({}));
    assert!(TcpStream::connect(address).is_err());
}
#[test]
fn link_finds_peer_and_imports_remote_tempo_and_play_state() {
    let host = ServiceHost::new();
    let peer = ablink::Link::new(120.);
    peer.set_enabled(true);
    call(
        &host,
        "link.configure",
        json!({"enabled":true,"startStopSync":true}),
    );
    let start = Instant::now();
    while peer.num_peers() == 0 && start.elapsed() < Duration::from_secs(8) {
        thread::sleep(Duration::from_millis(50));
    }
    assert!(
        peer.num_peers() > 0,
        "Link peers did not discover one another"
    );
    let now = peer.now();
    let mut state = peer.capture_session_state();
    state.set_tempo(173., now);
    state.set_is_playing(true, now);
    peer.commit_session_state(state);
    let start = Instant::now();
    let mut received = Value::Null;
    while start.elapsed() < Duration::from_secs(5) {
        received = call(&host, "link.inspect", json!({}));
        if (received["tempo"].as_f64().unwrap() - 173.).abs() < 0.01 && received["playing"] == true
        {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!((received["tempo"].as_f64().unwrap() - 173.).abs() < 0.01);
    assert_eq!(received["playing"], true);
    assert!(received["peers"].as_u64().unwrap() > 0);
    call(&host, "link.configure", json!({"enabled":false}));
    peer.set_enabled(false);
}

#[test]
fn remote_ui_server_serves_touch_html_state_websocket_and_tears_down_cleanly() {
    use manifold_services::{
        RemoteUiCommand, RemoteUiMeters, RemoteUiParam, RemoteUiServer, RemoteUiSnapshot,
    };
    use std::net::{IpAddr, Ipv4Addr};

    let initial = RemoteUiSnapshot {
        name: "StageSynth".into(),
        parameters: vec![
            RemoteUiParam {
                path: "/filter/cutoff".into(),
                label: "Cutoff".into(),
                unit: "Hz".into(),
                min: 20.0,
                max: 20_000.0,
                value: 800.0,
                discrete: false,
                group: "Filter".into(),
            },
            RemoteUiParam {
                path: "/output/gain".into(),
                label: "Gain".into(),
                unit: "x".into(),
                min: 0.0,
                max: 2.0,
                value: 0.75,
                discrete: false,
                group: "Output".into(),
            },
        ],
        presentation: Some(json!({ "layout": "stage" })),
        meters: Some(RemoteUiMeters {
            rms: 0.1,
            peak: 0.25,
            node_meters: None,
        }),
        quality: Some(json!({ "mode": "auto", "effectiveTier": "studio", "offline": false })),
        network: Some(json!({ "active": true, "remoteUiEnabled": true })),
        app_state: None,
    };

    let server = RemoteUiServer::start(IpAddr::V4(Ipv4Addr::LOCALHOST), 0, initial)
        .expect("start RemoteUiServer");
    let http_addr = server.http_addr();
    let ws_addr = server.ws_addr();
    let token = server.session_token().to_owned();
    assert_eq!(token.len(), 32);
    assert_eq!(server.client_count(), 0);
    assert!(server.http_url().starts_with("http://127.0.0.1:"));
    assert!(server.http_url().contains(&format!("?token={token}")));
    assert!(server.ws_url().starts_with("ws://127.0.0.1:"));
    assert!(server.ws_url().contains(&format!("?token={token}")));

    // 0. Security checks: missing/wrong token -> 401, DNS-rebinding Host -> 403,
    //    unauthenticated or cross-origin WebSocket -> rejected.
    {
        let mut unauth = TcpStream::connect(http_addr).unwrap();
        unauth
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        unauth
            .write_all(b"GET /api/state HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut resp = String::new();
        unauth.read_to_string(&mut resp).unwrap();
        assert!(resp.starts_with("HTTP/1.1 401"), "expected 401, got {resp}");

        let mut rebind = TcpStream::connect(http_addr).unwrap();
        rebind
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        rebind
            .write_all(
                format!(
                    "GET /api/state?token={token} HTTP/1.1\r\nHost: attacker.example\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )
            .unwrap();
        let mut rebind_resp = String::new();
        rebind.read_to_string(&mut rebind_resp).unwrap();
        assert!(
            rebind_resp.starts_with("HTTP/1.1 403"),
            "expected 403 on DNS rebind Host, got {rebind_resp}"
        );

        // Unauthenticated WS upgrade is rejected.
        let unauth_ws_url = format!("ws://{ws_addr}/");
        assert!(
            tungstenite::connect(&unauth_ws_url).is_err(),
            "WS without session token must be rejected"
        );

        // Cross-origin WS upgrade (even with valid token) is rejected.
        let bad_origin_req = tungstenite::http::Request::builder()
            .uri(server.ws_url())
            .header("Host", format!("127.0.0.1:{}", ws_addr.port()))
            .header("Origin", "https://evil.example")
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
            .body(())
            .unwrap();
        assert!(
            tungstenite::connect(bad_origin_req).is_err(),
            "WS with cross-site Origin must be rejected"
        );
    }

    // 1. GET /?token=... serves self-contained Touch UI HTML.
    let mut http = TcpStream::connect(http_addr).unwrap();
    http.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    http.write_all(
        format!("GET /?token={token} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .as_bytes(),
    )
    .unwrap();
    let mut html_resp = String::new();
    http.read_to_string(&mut html_resp).unwrap();
    assert!(html_resp.starts_with("HTTP/1.1 200"));
    assert!(html_resp.contains("text/html"));
    assert!(html_resp.contains("StageSynth"));
    assert!(html_resp.contains(&format!("const WS_PORT = {};", ws_addr.port())));

    // 2. GET /api/state?token=... serves live snapshot + QR-ready connect metadata.
    let mut http_state = TcpStream::connect(http_addr).unwrap();
    http_state
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    http_state
        .write_all(
            format!(
                "GET /api/state?token={token} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
            )
            .as_bytes(),
        )
        .unwrap();
    let mut state_resp = String::new();
    http_state.read_to_string(&mut state_resp).unwrap();
    let (_, body) = state_resp.split_once("\r\n\r\n").unwrap();
    let state_json: Value = serde_json::from_str(body).unwrap();
    assert_eq!(state_json["kind"], "snapshot");
    assert_eq!(state_json["name"], "StageSynth");
    assert_eq!(state_json["parameters"].as_array().unwrap().len(), 2);
    assert_eq!(state_json["connect"]["httpUrl"], server.http_url());
    assert_eq!(state_json["connect"]["wsUrl"], server.ws_url());

    // 3. Connect two simultaneous WebSocket clients and verify initial snapshot + client count.
    let (mut ws1, _) = tungstenite::connect(server.ws_url()).expect("connect WS client 1");
    if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws1.get_mut() {
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    }
    let snap1: Value = serde_json::from_str(ws1.read().unwrap().to_text().unwrap()).unwrap();
    assert_eq!(snap1["kind"], "snapshot");
    assert_eq!(snap1["parameters"][0]["path"], "/filter/cutoff");
    assert_eq!(server.client_count(), 1);

    let (mut ws2, _) = tungstenite::connect(server.ws_url()).expect("connect WS client 2");
    if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws2.get_mut() {
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    }
    let _snap2 = ws2.read().unwrap();
    assert_eq!(server.client_count(), 2);

    // 4. Outbound parameter & meter broadcasts arrive on connected clients.
    server.broadcast_parameter("/filter/cutoff", 1500.0);
    server.broadcast_meters(RemoteUiMeters {
        rms: 0.42,
        peak: 0.85,
        node_meters: Some(json!({"4": [-12.0]})),
    });
    let mut saw_param = false;
    let mut saw_meters = false;
    for _ in 0..4 {
        let msg: Value = serde_json::from_str(ws1.read().unwrap().to_text().unwrap()).unwrap();
        if msg["kind"] == "parameter" && msg["path"] == "/filter/cutoff" {
            assert!((msg["value"].as_f64().unwrap() - 1500.0).abs() < 1e-6);
            saw_param = true;
        } else if msg["kind"] == "meters" {
            assert!((msg["rms"].as_f64().unwrap() - 0.42).abs() < 1e-4);
            assert!((msg["peak"].as_f64().unwrap() - 0.85).abs() < 1e-4);
            assert_eq!(msg["nodeMeters"]["4"][0], json!(-12.0));
            saw_meters = true;
        }
        if saw_param && saw_meters {
            break;
        }
    }
    assert!(saw_param && saw_meters);

    // 5. Inbound gesture, parameter, XY, and quality.setMode commands decode in order.
    for payload in [
        json!({"kind": "gesture-begin", "path": "/filter/cutoff"}),
        json!({"kind": "parameter", "path": "/filter/cutoff", "value": 2400.0}),
        json!({"kind": "gesture-end", "path": "/filter/cutoff"}),
        json!({"kind": "xy", "xPath": "/filter/cutoff", "xValue": 1000.0, "yPath": "/output/gain", "yValue": 1.25}),
        json!({"kind": "quality.setMode", "mode": "eco"}),
    ] {
        ws1.send(tungstenite::Message::Text(payload.to_string().into()))
            .unwrap();
    }
    let start = Instant::now();
    let mut received = Vec::new();
    while received.len() < 5 && start.elapsed() < Duration::from_secs(2) {
        server.poll_commands(&mut received);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        received,
        vec![
            RemoteUiCommand::GestureBegin {
                path: "/filter/cutoff".into(),
            },
            RemoteUiCommand::Parameter {
                path: "/filter/cutoff".into(),
                value: 2400.0,
            },
            RemoteUiCommand::GestureEnd {
                path: "/filter/cutoff".into(),
            },
            RemoteUiCommand::Xy {
                x_path: "/filter/cutoff".into(),
                x_value: 1000.0,
                y_path: "/output/gain".into(),
                y_value: 1.25,
            },
            RemoteUiCommand::QualitySetMode { mode: "eco".into() },
        ]
    );

    // 6. Disconnecting one client decrements count; dropping server closes all sockets immediately.
    let _ = ws2.close(None);
    drop(ws2);
    let start = Instant::now();
    while server.client_count() != 1 && start.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(server.client_count(), 1);

    drop(server);
    assert!(
        TcpStream::connect(http_addr).is_err(),
        "HTTP socket must be closed immediately on Drop"
    );
    assert!(
        TcpStream::connect(ws_addr).is_err(),
        "WebSocket listener must be closed immediately on Drop"
    );
}
