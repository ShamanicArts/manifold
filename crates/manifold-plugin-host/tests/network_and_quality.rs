use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use manifold_native::author::{GraphWorkspace, InputSource};
use manifold_native::host_values::ValueBank;
use manifold_native::parameters::{HostSurface, host_slots, normalized_host_values};
use manifold_plugin_host::{GraphHost, NetworkConfig, ProductMeta, QualityMode, QualityTier};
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

fn http_get_json(url: &str, path: &str) -> (u16, Value) {
    let authority = url.strip_prefix("http://").expect("http:// URL");
    let mut stream = TcpStream::connect(authority).expect("connect to OSCQuery HTTP");
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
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
    let parsed = serde_json::from_str(body).unwrap_or(Value::Null);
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
        osc_feedback_target: None,
        link_enabled: false,
        link_tempo_sync: false,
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
        osc_feedback_target: None,
        link_enabled: false,
        link_tempo_sync: false,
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
        osc_query_enabled: false,
        osc_query_port: 0,
        osc_feedback_target: Some(feedback_addr),
        link_enabled: false,
        link_tempo_sync: false,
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
        osc_enabled: false,
        osc_port: 0,
        osc_query_enabled: false,
        osc_query_port: 0,
        osc_feedback_target: None,
        link_enabled: true,
        link_tempo_sync: true,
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
    assert_eq!(
        host.quality_status_json(),
        json!({
            "mode": "auto",
            "effectiveTier": "studio",
            "offline": false
        })
    );

    // Auto follows runtime hysteresis online and restores Studio offline.
    host.set_effective_quality_tier(QualityTier::Live);
    assert_eq!(host.effective_quality_tier(), QualityTier::Live);
    assert_eq!(
        host.quality_status_json(),
        json!({
            "mode": "auto",
            "effectiveTier": "live",
            "offline": false
        })
    );
    host.set_offline_rendering(true);
    assert!(host.is_offline_rendering());
    assert_eq!(host.effective_quality_tier(), QualityTier::Studio);
    assert_eq!(
        host.quality_status_json(),
        json!({
            "mode": "auto",
            "effectiveTier": "studio",
            "offline": true
        })
    );

    // Explicit modes pin effective tier directly.
    host.set_quality_mode(QualityMode::Eco);
    assert_eq!(host.quality_mode(), QualityMode::Eco);
    assert_eq!(host.effective_quality_tier(), QualityTier::Eco);
    assert_eq!(
        host.quality_status_json(),
        json!({
            "mode": "eco",
            "effectiveTier": "eco",
            "offline": true
        })
    );

    host.set_quality_mode(QualityMode::Live);
    assert_eq!(host.effective_quality_tier(), QualityTier::Live);

    host.set_quality_mode(QualityMode::Studio);
    assert_eq!(host.effective_quality_tier(), QualityTier::Studio);
}
