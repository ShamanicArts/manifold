use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use manifold_native::author::{GraphWorkspace, InputSource};
use manifold_native::host_values::ValueBank;
use manifold_native::parameters::{HostSurface, host_slots, normalized_host_values};
use manifold_plugin_host::{
    GraphHost, NetworkConfig, NetworkHostEvent, ProductMeta, QualityMode, QualityTier,
};
use manifold_services::remote_ui::ws as tungstenite;
use manifold_services::{decode_osc, encode_osc};
use serde_json::{Value, json};

fn filter_project_bytes() -> Vec<u8> {
    let mut ws = GraphWorkspace::new();
    ws.set_input_source(InputSource::External);
    ws.add(4, "svf").unwrap();
    ws.add(5, "gain").unwrap();
    ws.connect(1, "out", 4, "audio").unwrap();
    ws.connect(4, "out", 5, "audio").unwrap();
    ws.connect(5, "out", 3, "in").unwrap();
    ws.set_parameter(4, 1, 800.0).unwrap();
    ws.set_parameter(5, 0, 0.75).unwrap();
    ws.register_parameter("/filterCutoff", 4, 1, 20.0, 20_000.0, 800.0)
        .unwrap();
    ws.register_parameter("/outputGain", 5, 0, 0.0, 2.0, 0.75)
        .unwrap();
    let mut doc: Value = serde_json::from_slice(&ws.to_project_json().unwrap()).unwrap();
    doc["liveAuthoring"] = json!({
        "format": "manifold.live-project",
        "version": 1,
        "source": "",
        "view": [
            { "path": "/filterCutoff", "label": "Filter Cutoff", "unit": "Hz" },
            { "path": "/outputGain", "label": "Output Gain", "unit": "x" }
        ]
    });
    serde_json::to_vec(&doc).unwrap()
}

fn alternate_project_bytes() -> Vec<u8> {
    let mut ws = GraphWorkspace::new();
    ws.set_input_source(InputSource::External);
    ws.add(4, "svf").unwrap();
    ws.connect(1, "out", 4, "audio").unwrap();
    ws.connect(4, "out", 3, "in").unwrap();
    ws.set_parameter(4, 2, 0.3).unwrap();
    ws.register_parameter("/filterResonance", 4, 2, 0.1, 1.0, 0.3)
        .unwrap();
    ws.to_project_json().unwrap()
}

fn http_get(url: &str, path: &str) -> (u16, String, String) {
    let without_scheme = url.strip_prefix("http://").expect("http:// URL");
    let (authority, base_tail) = without_scheme
        .split_once('/')
        .unwrap_or((without_scheme, ""));
    let query = base_tail
        .split_once('?')
        .map(|(_, q)| q)
        .filter(|q| !q.is_empty());
    let req_path = if let Some(q) = query
        && !path.contains('?')
    {
        format!("{path}?{q}")
    } else {
        path.to_owned()
    };
    let mut stream = TcpStream::connect(authority).expect("connect to HTTP server");
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let req = format!("GET {req_path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (head, body) = response
        .split_once("\r\n\r\n")
        .expect("HTTP header/body separator");
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    (status, head.to_owned(), body.to_owned())
}

fn http_get_json(url: &str, path: &str) -> (u16, Value) {
    let (status, _, body) = http_get(url, path);
    let parsed = serde_json::from_str(&body).unwrap_or(Value::Null);
    (status, parsed)
}

fn test_product() -> ProductMeta {
    ProductMeta {
        name: "NetworkTestSynth",
        id: "test.network.synth",
        exported: true,
    }
}

#[test]
fn default_host_has_network_disabled_and_binds_zero_sockets() {
    let bytes = filter_project_bytes();
    let (host, _, _, _) = GraphHost::<()>::new(&bytes, test_product(), 2);

    let status = host.network_status();
    assert!(!status.active);
    assert_eq!(status.osc_port, 0);
    assert_eq!(status.osc_query_url, None);
    assert_eq!(status.link_peers, 0);
    assert_eq!(status.link_tempo, None);
    assert_eq!(status.param_count, 0);
    assert!(!status.remote_ui_enabled);
    assert_eq!(status.remote_ui_url, None);
    assert_eq!(status.remote_ws_url, None);
    assert_eq!(status.remote_clients, 0);
    assert_eq!(status.error, None);
    assert_eq!(host.link_transport_state(), None);
    assert_eq!(
        host.network_status_json(),
        json!({
            "active": false,
            "oscPort": 0,
            "oscQueryUrl": null,
            "linkPeers": 0,
            "linkTempo": null,
            "paramCount": 0,
            "remoteUiEnabled": false,
            "remoteUiUrl": null,
            "remoteWsUrl": null,
            "reachableUrls": [],
            "hasFullUi": false,
            "remoteClients": 0,
            "mcpEnabled": false,
            "mcpUrl": null,
            "mcpToken": null,
            "mcpInstanceId": null,
            "sessionInstanceId": null,
            "error": null
        })
    );
}

#[test]
fn opt_in_osc_and_oscquery_discover_update_resync_and_teardown_cleanly() {
    let bytes = filter_project_bytes();
    let (host, project, _, bank) = GraphHost::<()>::new(&bytes, test_product(), 4);
    let cutoff_slot = project
        .endpoint_host_slot("/filterCutoff")
        .expect("cutoff host slot") as usize;

    // 1. Enable OSC + OSCQuery on ephemeral ports (0).
    let status = host.set_network_config(NetworkConfig {
        osc_enabled: true,
        osc_port: 0,
        osc_query_enabled: true,
        osc_query_port: 0,
        ..Default::default()
    });
    assert!(status.active, "expected active network bridge: {status:?}");
    assert!(status.osc_port > 0, "expected ephemeral UDP OSC port");
    let query_url = status
        .osc_query_url
        .clone()
        .expect("expected OSCQuery HTTP URL");
    assert!(
        status.param_count >= 2,
        "expected at least 2 mapped parameters"
    );
    assert_eq!(status.error, None);

    // 2. Verify HTTP OSCQuery HOST_INFO and parameter discovery JSON.
    let (code, info) = http_get_json(&query_url, "/?HOST_INFO");
    assert_eq!(code, 200);
    assert_eq!(info["NAME"], "NetworkTestSynth");
    assert_eq!(info["OSC_PORT"], status.osc_port);
    assert_eq!(info["EXTENSIONS"]["UNIT"], true);

    let (code, root) = http_get_json(&query_url, "/");
    assert_eq!(code, 200);
    assert!(root["CONTENTS"]["filterCutoff"].is_object());
    assert!(root["CONTENTS"]["outputGain"].is_object());

    let (code, cutoff_node) = http_get_json(&query_url, "/filterCutoff");
    assert_eq!(code, 200);
    assert_eq!(cutoff_node["FULL_PATH"], "/filterCutoff");
    assert_eq!(cutoff_node["DESCRIPTION"], "Filter Cutoff");
    assert_eq!(cutoff_node["UNIT"], json!(["Hz"]));
    assert_eq!(cutoff_node["RANGE"][0]["MIN"], json!(20.0));
    assert_eq!(cutoff_node["RANGE"][0]["MAX"], json!(20_000.0));

    // 3. Send real UDP OSC physical value (/filterCutoff 1200.0) while active on an audio runtime.
    let mut runtime = host
        .prepare_runtime(&bytes, 48_000.0, 128, Arc::clone(&bank), (), |_| true)
        .expect("prepare active runtime");
    host.record_published_runtime_meta_control(&runtime);

    let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
    let osc_addr = format!("127.0.0.1:{}", status.osc_port);
    sender
        .send_to(
            &encode_osc("/filterCutoff", &json!([1200.0])).unwrap(),
            &osc_addr,
        )
        .unwrap();

    let start = Instant::now();
    let mut applied = false;
    while start.elapsed() < Duration::from_secs(2) {
        let (_, param_changed) = host.apply_live_control(&mut runtime, |_| {});
        if param_changed {
            applied = true;
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(applied, "expected audio thread to apply inbound OSC edit");
    let target = runtime
        .prepared
        .processor
        .node_parameter_target(4, 1)
        .expect("filter cutoff target");
    assert!(
        (target - 1200.0).abs() < 1e-2,
        "expected processor cutoff ~1200 Hz, got {target}"
    );
    let expected_norm = ((1200.0_f64 - 20.0) / (20_000.0 - 20.0)) as f32;
    assert!(
        (bank.read_slot(cutoff_slot) - expected_norm).abs() < 1e-4,
        "expected ValueBank slot to mirror 1200 Hz"
    );

    // Confirm OSCQuery HTTP VALUE reflects the updated 1200 Hz value.
    let start = Instant::now();
    let mut saw_updated_query = false;
    while start.elapsed() < Duration::from_secs(2) {
        let (code, node) = http_get_json(&query_url, "/filterCutoff");
        if code == 200
            && node["VALUE"][0]
                .as_f64()
                .is_some_and(|v| (v - 1200.0).abs() < 1.0)
        {
            saw_updated_query = true;
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        saw_updated_query,
        "expected OSCQuery VALUE to update to 1200 Hz"
    );

    // 4. Send normalized float (/filterCutoff 0.5) -> maps to 10010.0 Hz.
    sender
        .send_to(
            &encode_osc("/filterCutoff", &json!([0.5])).unwrap(),
            &osc_addr,
        )
        .unwrap();
    let start = Instant::now();
    let mut saw_norm = false;
    while start.elapsed() < Duration::from_secs(2) {
        let (_, param_changed) = host.apply_live_control(&mut runtime, |_| {});
        if param_changed {
            let val = runtime
                .prepared
                .processor
                .node_parameter_target(4, 1)
                .unwrap();
            if (val - 10_010.0).abs() < 1.0 {
                saw_norm = true;
                break;
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(saw_norm, "expected normalized OSC 0.5 to map to 10010 Hz");

    // 5. Live graph swap automatically re-syncs OSCQuery & OSC parameter map.
    let alt_bytes = alternate_project_bytes();
    let alt_project = host.parse_project(&alt_bytes).unwrap();
    let alt_slots = host_slots(&alt_project, HostSurface::Exported);
    let alt_bank = Arc::new(ValueBank::from_slots(normalized_host_values(&alt_slots)));
    let alt_runtime = host
        .prepare_runtime(&alt_bytes, 48_000.0, 128, Arc::clone(&alt_bank), (), |_| {
            true
        })
        .expect("prepare alternate runtime");
    host.pending
        .store(Box::into_raw(alt_runtime), Ordering::Release);
    host.publish_pending(false, |_| {}, || {});

    let start = Instant::now();
    let mut swapped = false;
    while start.elapsed() < Duration::from_secs(2) {
        let (old_code, _) = http_get_json(&query_url, "/filterCutoff");
        let (new_code, new_node) = http_get_json(&query_url, "/filterResonance");
        if old_code == 404 && new_code == 200 && new_node["FULL_PATH"] == "/filterResonance" {
            swapped = true;
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        swapped,
        "expected OSCQuery map to auto-resync after live graph swap"
    );

    // Clean up raw pointers installed in current/pending before dropping host.
    let _control = host.control.lock().unwrap();
    host.deactivate_locked(|_| {});
    drop(_control);

    // 6. Disable tears down sockets cleanly and immediately.
    let query_authority = query_url.strip_prefix("http://").unwrap().to_owned();
    let disabled = host.set_network_config(NetworkConfig::default());
    assert!(!disabled.active);
    assert_eq!(disabled.osc_port, 0);
    assert_eq!(disabled.osc_query_url, None);
    assert!(
        TcpStream::connect(&query_authority).is_err(),
        "expected OSCQuery TCP socket to be closed immediately after disable"
    );
}

#[test]
fn drop_graph_host_tears_down_sockets_and_worker_cleanly() {
    let bytes = filter_project_bytes();
    let (host, _, _, _) = GraphHost::<()>::new(&bytes, test_product(), 2);
    let status = host.set_network_config(NetworkConfig {
        osc_enabled: true,
        osc_port: 0,
        osc_query_enabled: true,
        osc_query_port: 0,
        ..Default::default()
    });
    assert!(status.active);
    let query_url = status.osc_query_url.expect("query URL");
    let authority = query_url.strip_prefix("http://").unwrap().to_owned();
    let (code, _) = http_get_json(&query_url, "/");
    assert_eq!(code, 200);

    drop(host);

    assert!(
        TcpStream::connect(&authority).is_err(),
        "expected OSCQuery socket to close cleanly on GraphHost drop"
    );
}

#[test]
fn osc_feedback_sends_throttled_updates_and_inactive_osc_updates_value_bank() {
    let bytes = filter_project_bytes();
    let (host, project, _, bank) = GraphHost::<()>::new(&bytes, test_product(), 2);
    let gain_slot = project.endpoint_host_slot("/outputGain").unwrap() as usize;

    let feedback_rx = UdpSocket::bind("127.0.0.1:0").unwrap();
    feedback_rx
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let feedback_addr = feedback_rx.local_addr().unwrap().to_string();

    let status = host.set_network_config(NetworkConfig {
        osc_enabled: true,
        osc_port: 0,
        osc_feedback_target: Some(feedback_addr),
        ..Default::default()
    });
    assert!(status.active);

    // 1. Host/DAW edit to ValueBank triggers outbound OSC feedback.
    bank.write_slot(gain_slot, 0.5); // 0.5 normalized in [0, 2] -> 1.0 physical
    let mut buf = [0u8; 512];
    let (n, _) = feedback_rx
        .recv_from(&mut buf)
        .expect("expected outbound OSC feedback packet");
    let (addr, args) = decode_osc(&buf[..n]).expect("decode outbound OSC feedback");
    assert_eq!(addr, "/outputGain");
    assert_eq!(args.len(), 1);
    assert!(
        args[0].as_f64().is_some_and(|v| (v - 1.0).abs() < 1e-4),
        "expected outbound OSC feedback 1.0, got {args:?}"
    );

    // 2. Inbound OSC while audio is inactive updates ValueBank directly.
    let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
    sender
        .send_to(
            &encode_osc("/outputGain", &json!([1.5])).unwrap(),
            format!("127.0.0.1:{}", status.osc_port),
        )
        .unwrap();
    let start = Instant::now();
    let mut updated = false;
    while start.elapsed() < Duration::from_secs(2) {
        if (bank.read_slot(gain_slot) - 0.75).abs() < 1e-4 {
            updated = true;
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(updated, "expected inactive inbound OSC to update ValueBank");
}

#[test]
fn link_tempo_sync_publishes_lock_free_transport_state_and_clears_on_disable() {
    let bytes = filter_project_bytes();
    let (host, _, _, _) = GraphHost::<()>::new(&bytes, test_product(), 2);
    assert_eq!(host.link_transport_state(), None);

    let status = host.set_network_config(NetworkConfig {
        link_enabled: true,
        link_tempo_sync: true,
        ..Default::default()
    });
    assert!(status.active);
    assert!(status.link_tempo.is_some_and(|bpm| bpm > 0.0));
    let transport = host
        .link_transport_state()
        .expect("expected lock-free Link TransportState");
    assert!(transport.valid);
    assert!(transport.tempo_bpm > 0.0);

    let disabled = host.set_network_config(NetworkConfig::default());
    assert!(!disabled.active);
    assert_eq!(host.link_transport_state(), None);
}

#[test]
fn quality_mode_and_offline_rendering_resolve_atomically() {
    let bytes = filter_project_bytes();
    let (host, _, _, _) = GraphHost::<()>::new(&bytes, test_product(), 2);

    assert_eq!(host.quality_mode(), QualityMode::Auto);
    assert!(!host.is_offline_rendering());
    assert_eq!(host.effective_quality_tier(), QualityTier::Studio);
    let q0 = host.quality_status_json();
    assert_eq!(q0["mode"], json!("auto"));
    assert_eq!(q0["effectiveTier"], json!("studio"));
    assert_eq!(q0["offline"], json!(false));
    assert_eq!(q0["avgCpuLoad"], json!(0.0));
    assert_eq!(q0["overloadLevel"], json!(0));
    assert_eq!(q0["overloadEvents"], json!(0));

    // Auto follows runtime hysteresis online and restores Studio offline.
    host.set_effective_quality_tier(QualityTier::Live);
    assert_eq!(host.effective_quality_tier(), QualityTier::Live);
    let q1 = host.quality_status_json();
    assert_eq!(q1["mode"], json!("auto"));
    assert_eq!(q1["effectiveTier"], json!("live"));
    assert_eq!(q1["offline"], json!(false));
    host.set_offline_rendering(true);
    assert!(host.is_offline_rendering());
    assert_eq!(host.effective_quality_tier(), QualityTier::Studio);
    let q2 = host.quality_status_json();
    assert_eq!(q2["mode"], json!("auto"));
    assert_eq!(q2["effectiveTier"], json!("studio"));
    assert_eq!(q2["offline"], json!(true));

    // Explicit modes pin effective tier directly.
    host.set_quality_mode(QualityMode::Eco);
    assert_eq!(host.quality_mode(), QualityMode::Eco);
    assert_eq!(host.effective_quality_tier(), QualityTier::Eco);
    let q3 = host.quality_status_json();
    assert_eq!(q3["mode"], json!("eco"));
    assert_eq!(q3["effectiveTier"], json!("eco"));
    assert_eq!(q3["offline"], json!(true));

    host.set_quality_mode(QualityMode::Live);
    assert_eq!(host.effective_quality_tier(), QualityTier::Live);

    host.set_quality_mode(QualityMode::Studio);
    assert_eq!(host.effective_quality_tier(), QualityTier::Studio);
}

#[test]
fn opt_in_remote_touch_surface_serves_html_ws_edits_gestures_quality_resync_and_teardown() {
    let bytes = filter_project_bytes();
    let (host, project, _, bank) = GraphHost::<()>::new(&bytes, test_product(), 4);
    let cutoff_slot = project
        .endpoint_host_slot("/filterCutoff")
        .expect("cutoff host slot") as usize;
    let gain_slot = project
        .endpoint_host_slot("/outputGain")
        .expect("gain host slot") as usize;

    // 1. Enable Remote Touch Surface on ephemeral port 0.
    let status = host.set_network_config(NetworkConfig {
        remote_ui_enabled: true,
        remote_ui_port: 0,
        ..Default::default()
    });
    assert!(status.active, "expected active remote UI: {status:?}");
    assert!(status.remote_ui_enabled);
    assert_eq!(status.remote_clients, 0);
    assert_eq!(status.error, None);
    let http_url = status.remote_ui_url.clone().expect("remoteUiUrl");
    let ws_url = status.remote_ws_url.clone().expect("remoteWsUrl");
    let http_authority = http_url
        .strip_prefix("http://")
        .unwrap()
        .trim_end_matches('/')
        .to_owned();
    let ws_authority = ws_url
        .strip_prefix("ws://")
        .unwrap()
        .trim_end_matches('/')
        .to_owned();

    // 2. GET / serves self-contained mobile Touch UI HTML with zero external CDNs.
    let (code, head, html) = http_get(&http_url, "/");
    assert_eq!(code, 200);
    assert!(head.to_ascii_lowercase().contains("text/html"));
    assert!(html.contains("NetworkTestSynth"));
    assert!(!html.contains("https://"));

    // 3. GET /api/state serves live parameter catalog metadata and connect URLs.
    let (code, api_state) = http_get_json(&http_url, "/api/state");
    assert_eq!(code, 200);
    assert_eq!(api_state["kind"], "snapshot");
    assert_eq!(api_state["name"], "NetworkTestSynth");
    let params = api_state["parameters"]
        .as_array()
        .expect("parameters array");
    assert!(
        params
            .iter()
            .any(|p| p["path"] == "/filterCutoff" && p["unit"] == "Hz")
    );
    assert!(
        params
            .iter()
            .any(|p| p["path"] == "/outputGain" && p["unit"] == "x")
    );
    assert_eq!(api_state["connect"]["httpUrl"], http_url);
    assert_eq!(api_state["connect"]["wsUrl"], ws_url);

    // 4. Connect a real tungstenite WebSocket client -> remote_clients increments to 1
    //    and initial snapshot arrives immediately.
    let (mut ws, _) = tungstenite::connect(&ws_url).expect("connect remote UI WebSocket");
    if let tungstenite::stream::MaybeTlsStream::Plain(stream) = ws.get_mut() {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
    }
    let first_msg: Value = serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap();
    assert_eq!(first_msg["kind"], "snapshot");
    assert_eq!(first_msg["name"], "NetworkTestSynth");
    assert!(
        first_msg["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["path"] == "/filterCutoff")
    );
    assert_eq!(host.network_status().remote_clients, 1);
    assert_eq!(host.network_status_json()["remoteClients"], 1);

    // 5. Prepare an active audio runtime and send gesture-begin + parameter + gesture-end
    //    over WebSocket -> applies lock-free into processor + ValueBank + ordered host events.
    let mut runtime = host
        .prepare_runtime(&bytes, 48_000.0, 128, Arc::clone(&bank), (), |_| true)
        .expect("prepare active runtime");
    host.record_published_runtime_meta_control(&runtime);

    for msg in [
        json!({"kind": "gesture-begin", "path": "/filterCutoff"}),
        json!({"kind": "parameter", "path": "/filterCutoff", "value": 1600.0}),
        json!({"kind": "gesture-end", "path": "/filterCutoff"}),
    ] {
        ws.send(tungstenite::Message::Text(msg.to_string().into()))
            .unwrap();
    }

    let start = Instant::now();
    let mut host_events = Vec::new();
    while host_events.len() < 3 && start.elapsed() < Duration::from_secs(2) {
        let _ = host.apply_live_control(&mut runtime, |_| {});
        while let Some(ev) = host.pop_network_host_event() {
            host_events.push(ev);
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        host_events.len(),
        3,
        "expected ordered begin/value/end: {host_events:?}"
    );
    assert_eq!(
        host_events[0],
        NetworkHostEvent::GestureBegin { slot: cutoff_slot }
    );
    match host_events[1] {
        NetworkHostEvent::Parameter { slot, normalized } => {
            assert_eq!(slot, cutoff_slot);
            let expected_norm = ((1600.0_f64 - 20.0) / (20_000.0 - 20.0)) as f32;
            assert!((normalized - expected_norm).abs() < 1e-4);
        }
        other => panic!("expected Parameter event, got {other:?}"),
    }
    assert_eq!(
        host_events[2],
        NetworkHostEvent::GestureEnd { slot: cutoff_slot }
    );
    let cutoff_target = runtime
        .prepared
        .processor
        .node_parameter_target(4, 1)
        .expect("cutoff target");
    assert!(
        (cutoff_target - 1600.0).abs() < 1e-2,
        "expected live processor cutoff ~1600 Hz, got {cutoff_target}"
    );

    // 6. Send XY + quality.setMode over WebSocket and confirm both take effect.
    ws.send(tungstenite::Message::Text(
        json!({
            "kind": "xy",
            "xPath": "/filterCutoff",
            "xValue": 2400.0,
            "yPath": "/outputGain",
            "yValue": 1.25
        })
        .to_string()
        .into(),
    ))
    .unwrap();
    ws.send(tungstenite::Message::Text(
        json!({"kind": "quality.setMode", "mode": "eco"})
            .to_string()
            .into(),
    ))
    .unwrap();

    let start = Instant::now();
    let mut xy_applied = false;
    while start.elapsed() < Duration::from_secs(2) {
        let _ = host.apply_live_control(&mut runtime, |_| {});
        while host.pop_network_host_event().is_some() {}
        let c = runtime
            .prepared
            .processor
            .node_parameter_target(4, 1)
            .unwrap();
        let g = runtime
            .prepared
            .processor
            .node_parameter_target(5, 0)
            .unwrap();
        if (c - 2400.0).abs() < 1.0
            && (g - 1.25).abs() < 1e-2
            && host.quality_mode() == QualityMode::Eco
        {
            xy_applied = true;
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        xy_applied,
        "expected XY edit and quality.setMode Eco to apply"
    );
    assert!((bank.read_slot(gain_slot) - 0.625).abs() < 1e-3);

    // 7. Live graph swap pushes a fresh snapshot to the connected WebSocket client.
    let alt_bytes = alternate_project_bytes();
    let alt_project = host.parse_project(&alt_bytes).unwrap();
    let alt_slots = host_slots(&alt_project, HostSurface::Exported);
    let alt_bank = Arc::new(ValueBank::from_slots(normalized_host_values(&alt_slots)));
    let alt_runtime = host
        .prepare_runtime(&alt_bytes, 48_000.0, 128, Arc::clone(&alt_bank), (), |_| {
            true
        })
        .expect("prepare alternate runtime");
    host.pending
        .store(Box::into_raw(alt_runtime), Ordering::Release);
    host.publish_pending(false, |_| {}, || {});

    let start = Instant::now();
    let mut saw_resync = false;
    while start.elapsed() < Duration::from_secs(2) {
        if let Ok(tungstenite::Message::Text(text)) = ws.read()
            && let Ok(msg) = serde_json::from_str::<Value>(&text)
            && msg["kind"] == "snapshot"
            && msg["parameters"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|p| p["path"] == "/filterResonance"))
        {
            saw_resync = true;
            break;
        }
    }
    assert!(saw_resync, "expected fresh WS snapshot on live graph swap");

    // Clean up raw pointers installed in current/pending before disable/drop.
    let _control = host.control.lock().unwrap();
    host.deactivate_locked(|_| {});
    drop(_control);

    // 8. Disable shuts down HTTP + WebSocket listeners and resets remote_clients to 0.
    let disabled = host.set_network_config(NetworkConfig::default());
    assert!(!disabled.active);
    assert!(!disabled.remote_ui_enabled);
    assert_eq!(disabled.remote_ui_url, None);
    assert_eq!(disabled.remote_ws_url, None);
    assert_eq!(disabled.remote_clients, 0);
    assert!(
        TcpStream::connect(&http_authority).is_err(),
        "expected remote UI HTTP socket closed immediately after disable"
    );
    assert!(
        TcpStream::connect(&ws_authority).is_err(),
        "expected remote UI WebSocket listener closed immediately after disable"
    );

    // 9. Re-enable and verify GraphHost Drop also closes both sockets cleanly.
    let reenabled = host.set_network_config(NetworkConfig {
        remote_ui_enabled: true,
        remote_ui_port: 0,
        ..Default::default()
    });
    assert!(reenabled.remote_ui_enabled);
    let drop_http = reenabled
        .remote_ui_url
        .unwrap()
        .strip_prefix("http://")
        .unwrap()
        .trim_end_matches('/')
        .to_owned();
    let drop_ws = reenabled
        .remote_ws_url
        .unwrap()
        .strip_prefix("ws://")
        .unwrap()
        .trim_end_matches('/')
        .to_owned();
    drop(host);
    assert!(
        TcpStream::connect(&drop_http).is_err(),
        "expected remote UI HTTP socket closed on GraphHost Drop"
    );
    assert!(
        TcpStream::connect(&drop_ws).is_err(),
        "expected remote UI WebSocket listener closed on GraphHost Drop"
    );
}

#[test]
fn remote_full_ui_serves_authored_bundle_and_bridges_editor_ipc() {
    let ui_dir = std::env::temp_dir().join(format!(
        "manifold-full-ui-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&ui_dir).expect("create temp full UI dir");
    std::fs::write(
        ui_dir.join("index.html"),
        "<!doctype html><html><head><title>CustomFace</title></head><body><div id=\"face\"></div></body></html>",
    )
    .expect("write index.html");
    std::fs::write(
        ui_dir.join("editor.js"),
        "window.__customFaceLoaded = true;",
    )
    .expect("write editor.js");

    let bytes = filter_project_bytes();
    let (host, _project, descriptors, bank) = GraphHost::<()>::new(&bytes, test_product(), 16);
    host.set_full_ui_dir(Some(ui_dir.clone()));
    host.set_editor_definition(
        br#"{"name":"NetFilter","endpoints":[{"path":"/outputGain","nodeId":5,"id":0}]}"#,
    );

    let gain_slot = descriptors
        .iter()
        .find_map(|(&slot, d)| d.filter(|d| d.node == 5 && d.local_id == 0).map(|_| slot))
        .expect("gain slot");
    let gain_param_id = manifold_native::parameters::HOST_SLOT_BASE + gain_slot as u32;

    let status = host.set_network_config(NetworkConfig {
        remote_ui_enabled: true,
        remote_ui_port: 0,
        ..Default::default()
    });
    assert!(status.active, "expected active remote UI: {status:?}");
    assert!(status.has_full_ui, "expected has_full_ui=true: {status:?}");
    let http_url = status.remote_ui_url.clone().expect("remote_ui_url");
    let ws_url = status.remote_ws_url.clone().expect("remote_ws_url");
    let token = http_url
        .split("token=")
        .nth(1)
        .expect("token query")
        .to_owned();
    let http_authority = http_url
        .strip_prefix("http://")
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .to_owned();

    // 1. Default root serves the real authored index.html with the injected window.ipc bridge.
    let (full_status, _, full_body) = http_get(&http_url, "/");
    assert_eq!(full_status, 200);
    assert!(full_body.contains("<div id=\"face\"></div>"));
    assert!(full_body.contains("window.ipc = {"));
    assert!(full_body.contains("window.__MANIFOLD_REMOTE_CLIENT__ = true"));

    // 2. Explicit ?mode=compact still serves the compact fallback sheet.
    let (compact_status, _, compact_body) =
        http_get(&http_url, &format!("/?mode=compact&token={token}"));
    assert_eq!(compact_status, 200);
    assert!(compact_body.contains("Manifold Remote"));

    // 3. /api/state exposes the live presentation document with device + normalized values
    // even when no DAW editor window has ever been opened.
    let (state_status, snap) = http_get_json(&http_url, "/api/state");
    assert_eq!(state_status, 200);
    assert_eq!(snap["connect"]["hasFullUi"], json!(true));
    assert_eq!(snap["network"]["hasFullUi"], json!(true));
    assert_eq!(snap["presentation"]["device"]["name"], json!("NetFilter"));

    // 4. WebSocket editor-ipc parameter + MIDI commands from the remote Full Plugin UI
    // flow straight into ValueBank / gui_midi with zero DAW editor open.
    let mut ws_req = tungstenite::client::IntoClientRequest::into_client_request(ws_url.as_str())
        .expect("ws request");
    ws_req.headers_mut().insert(
        "Origin",
        format!("http://{http_authority}").parse().unwrap(),
    );
    let (mut ws, _) = tungstenite::connect(ws_req).expect("ws connect");
    let _initial = ws.read().expect("initial snapshot");

    ws.send(tungstenite::Message::Text(
        json!({
            "kind": "editor-ipc",
            "message": { "kind": "parameter", "id": gain_param_id, "value": 0.625 }
        })
        .to_string()
        .into(),
    ))
    .expect("send editor-ipc parameter");
    ws.send(tungstenite::Message::Text(
        json!({
            "kind": "editor-ipc",
            "message": { "kind": "midi-note", "on": true, "note": 60, "velocity": 100 }
        })
        .to_string()
        .into(),
    ))
    .expect("send editor-ipc midi-note");

    let deadline = Instant::now() + Duration::from_secs(2);
    let mut saw_midi = false;
    while Instant::now() < deadline {
        if let Some(ev) = host.gui_midi.pop() {
            assert_eq!(
                ev,
                manifold_plugin_host::GuiMidiEvent::NoteOn {
                    note: 60,
                    velocity: 100
                }
            );
            saw_midi = true;
        }
        if (bank.read_slot(gain_slot) - 0.625).abs() < 1e-3 && saw_midi {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(
        (bank.read_slot(gain_slot) - 0.625).abs() < 1e-3,
        "expected editor-ipc parameter write to update ValueBank, got {}",
        bank.read_slot(gain_slot)
    );
    assert!(
        saw_midi,
        "expected editor-ipc midi-note in GraphHost::gui_midi"
    );

    let _ = ws.close(None);
    let _ = host.set_network_config(NetworkConfig::default());
    let _ = std::fs::remove_dir_all(&ui_dir);
}

#[test]
fn cpu_telemetry_tracks_block_load_and_overload_hysteresis() {
    let bytes = filter_project_bytes();
    let (host, _project, _descriptors, bank) = GraphHost::<()>::new(&bytes, test_product(), 16);
    let mut runtime = host
        .prepare_runtime(&bytes, 48_000.0, 256, bank, (), |_| true)
        .expect("prepare runtime");

    // 256 frames at 48 kHz => budget ≈ 5333.33 us.
    // Feed 10 blocks at ~1067 us (~20% load) with editor open and verify live CPU fields + 5 Hz tick.
    host.editor_open.store(true, Ordering::Release);
    let mut ui_ticks = 0u32;
    for _ in 0..40 {
        if host.record_audio_block_timing(&mut runtime, Duration::from_micros(1_067), 256) {
            ui_ticks += 1;
        }
    }
    assert!(
        ui_ticks >= 1,
        "expected ~5 Hz editor telemetry refresh ticks"
    );
    let q = host.quality_status_json();
    let avg_load = q["avgCpuLoad"].as_f64().expect("avgCpuLoad");
    assert!(
        (avg_load - 0.20).abs() < 0.01,
        "expected ~0.20 avgCpuLoad, got {avg_load} ({q})"
    );
    assert_eq!(q["overloadLevel"], json!(0));
    assert_eq!(q["overloadEvents"], json!(0));
    assert_eq!(q["effectiveTier"], json!("studio"));
    assert_eq!(host.analysis_json()["cpu"]["avgCpuLoad"], q["avgCpuLoad"]);

    // Sustained ~92% load (> 0.85) triggers overload tier 1 (Live).
    for _ in 0..48 {
        let _ = host.record_audio_block_timing(&mut runtime, Duration::from_micros(4_900), 256);
    }
    let q_live = host.quality_status_json();
    assert_eq!(q_live["overloadLevel"], json!(1), "{q_live}");
    assert_eq!(q_live["effectiveTier"], json!("live"), "{q_live}");
    assert!(
        q_live["overloadEvents"].as_u64().unwrap_or(0) >= 1,
        "{q_live}"
    );

    // Sustained ~105% load (> 0.98) triggers overload tier 2 (Eco) and counts overruns.
    for _ in 0..48 {
        let _ = host.record_audio_block_timing(&mut runtime, Duration::from_micros(5_600), 256);
    }
    let q_eco = host.quality_status_json();
    assert_eq!(q_eco["overloadLevel"], json!(2), "{q_eco}");
    assert_eq!(q_eco["effectiveTier"], json!("eco"), "{q_eco}");
    assert!(q_eco["overrunCount"].as_u64().unwrap_or(0) >= 1, "{q_eco}");
    assert!(
        q_eco["overloadEvents"].as_u64().unwrap_or(0) >= 2,
        "{q_eco}"
    );

    // Dropping load back to ~10% recovers cleanly back down to tier 0 (Studio).
    for _ in 0..400 {
        let _ = host.record_audio_block_timing(&mut runtime, Duration::from_micros(500), 256);
    }
    let q_recovered = host.quality_status_json();
    assert_eq!(q_recovered["overloadLevel"], json!(0), "{q_recovered}");
    assert_eq!(
        q_recovered["effectiveTier"],
        json!("studio"),
        "{q_recovered}"
    );
}
