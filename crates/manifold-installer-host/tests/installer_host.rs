use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use manifold_installer_core::{
    DefaultInstallerEngine, GenericVendorAdapter, InstallPaths, InstallerPort,
};
use manifold_installer_host::headless::parse_cli_args;
use manifold_installer_host::{
    InstallerRpcBridge, NativeHostRunner, NativeInstallerApp, NativeWindowConfig,
    StockInstallerApp, egui, validate_rpc_http_request,
};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let p = std::env::temp_dir().join(format!(
        "manifold-installer-host-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&p).unwrap();
    p
}

struct CustomConsumerApp {
    frames: usize,
}

impl NativeInstallerApp for CustomConsumerApp {
    fn window_config(&self) -> NativeWindowConfig {
        NativeWindowConfig::new("Custom Studio Installer", 480, 320, false)
    }

    fn update(&mut self, ui: &mut egui::Ui, engine: &Arc<dyn InstallerPort>) {
        self.frames += 1;
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Custom Consumer UI");
            ui.label(format!(
                "VST3 dir: {}",
                engine.install_paths().vst3_dir.display()
            ));
        });
    }
}

#[test]
fn native_host_runner_drives_both_custom_consumer_app_and_stock_ui() {
    let root = temp_dir("native-host");
    let paths = InstallPaths {
        vst3_dir: root.join("vst3"),
        clap_dir: root.join("clap"),
        state_dir: root.join("state"),
    };
    fs::create_dir_all(&paths.vst3_dir).unwrap();
    fs::create_dir_all(&paths.clap_dir).unwrap();

    let port: Arc<dyn InstallerPort> = Arc::new(DefaultInstallerEngine::new(paths));

    // 1. Custom consumer NativeInstallerApp
    let mut custom_runner =
        NativeHostRunner::new(CustomConsumerApp { frames: 0 }, Arc::clone(&port));
    custom_runner.step_frame(Vec::new(), 0.1);
    custom_runner.step_frame(Vec::new(), 0.2);
    assert_eq!(custom_runner.app().frames, 2);
    assert_eq!((custom_runner.width(), custom_runner.height()), (480, 320));
    // Non-resizable config ignores resize requests
    custom_runner.resize(900, 700);
    assert_eq!((custom_runner.width(), custom_runner.height()), (480, 320));
    // HiDPI scale update scales physical raster while preserving logical fixed size
    custom_runner.set_scale_and_logical_size(900, 700, 2.0);
    assert_eq!((custom_runner.width(), custom_runner.height()), (960, 640));
    custom_runner.step_frame(Vec::new(), 0.3);
    assert!(custom_runner.rgba().any(|px| px != [24, 26, 30, 255]));

    // 2. Stock utilitarian Manifold UI
    let vendor = Arc::new(GenericVendorAdapter);
    let stock = StockInstallerApp::new(vendor, Arc::clone(&port), None, None);
    let mut stock_runner = NativeHostRunner::new(stock, port);
    stock_runner.step_frame(Vec::new(), 0.1);
    assert_eq!((stock_runner.width(), stock_runner.height()), (640, 420));
    assert!(stock_runner.rgba().any(|px| px != [24, 26, 30, 255]));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rpc_bridge_and_headless_cli_drive_same_installer_port() {
    let root = temp_dir("rpc-headless");
    let paths = InstallPaths {
        vst3_dir: root.join("vst3"),
        clap_dir: root.join("clap"),
        state_dir: root.join("state"),
    };
    fs::create_dir_all(&paths.vst3_dir).unwrap();
    fs::create_dir_all(&paths.clap_dir).unwrap();
    fs::create_dir_all(paths.vst3_dir.join("Manifold Graph.vst3")).unwrap();

    let port: Arc<dyn InstallerPort> = Arc::new(DefaultInstallerEngine::new(paths));
    let bridge = InstallerRpcBridge::new(Arc::clone(&port));

    let scan = bridge.handle_json(r#"{"id":1,"method":"preflightScan","params":{}}"#);
    assert_eq!(scan["ok"], true);
    assert_eq!(scan["result"]["staleShells"].as_array().unwrap().len(), 1);

    // Caller-supplied manifest in installPayloads MUST be rejected.
    let spoofed = bridge.handle_json(
        r#"{"id":2,"method":"installPayloads","params":{"manifest":{"plugins":[]},"slugs":["x"]}}"#,
    );
    assert_eq!(spoofed["ok"], false);

    // Invalid OS and invalid format in RPC MUST be rejected instead of silently defaulting.
    let bad_os = bridge.handle_json(
        r#"{"id":3,"method":"fetchManifest","params":{"hubOrigin":"https://example.org","os":"windwos"}}"#,
    );
    assert_eq!(bad_os["ok"], false);

    let diag =
        bridge.handle_json(r#"{"id":4,"method":"setDiagKillSwitch","params":{"enabled":false}}"#);
    assert_eq!(diag["ok"], true);
    assert_eq!(diag["result"]["enabled"], false);

    let unknown = bridge.handle_json(r#"{"id":5,"method":"bogus","params":{}}"#);
    assert_eq!(unknown["ok"], false);

    // HTTP capability & Origin/Host/Method gate checks
    assert!(
        validate_rpc_http_request(
            "POST",
            Some("127.0.0.1:43210"),
            Some("http://127.0.0.1:43210"),
            Some("application/json; charset=utf-8"),
            Some("deadbeef"),
            43210,
            "deadbeef"
        )
        .is_ok()
    );
    assert_eq!(
        validate_rpc_http_request(
            "POST",
            Some("127.0.0.1:43210"),
            Some("https://evil.example"),
            Some("application/json"),
            Some("deadbeef"),
            43210,
            "deadbeef"
        )
        .unwrap_err()
        .0,
        403
    );
    assert_eq!(
        validate_rpc_http_request(
            "POST",
            Some("127.0.0.1:43210"),
            Some("http://127.0.0.1:43210"),
            Some("text/plain"),
            Some("deadbeef"),
            43210,
            "deadbeef"
        )
        .unwrap_err()
        .0,
        415
    );
    assert_eq!(
        validate_rpc_http_request(
            "POST",
            Some("127.0.0.1:43210"),
            Some("http://127.0.0.1:43210"),
            Some("application/json"),
            None,
            43210,
            "deadbeef"
        )
        .unwrap_err()
        .0,
        401
    );

    let vendor = Arc::new(GenericVendorAdapter);
    manifold_installer_host::headless::run_headless(
        Arc::clone(&port),
        vendor,
        &["purge".to_owned(), "--json".to_owned()],
    )
    .expect("headless purge");
    assert!(port.preflight_scan().stale_shells.is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_parser_consumes_option_values_and_never_leaks_tokens_or_misdispatches() {
    let args: Vec<String> = [
        "--token",
        "SUPER_SECRET_TOKEN",
        "--headless",
        "manifest",
        "--hub",
        "https://hub.example.org",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let parsed = parse_cli_args(&args).expect("valid flag ordering");
    assert_eq!(parsed.command.as_deref(), Some("manifest"));
    assert_eq!(parsed.token.as_deref(), Some("SUPER_SECRET_TOKEN"));

    // `--state-dir purge --headless preflight` MUST select `preflight`, never `purge`.
    let state_args: Vec<String> = ["--state-dir", "purge", "--headless", "preflight"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let parsed2 = parse_cli_args(&state_args).expect("valid state-dir value");
    assert_eq!(parsed2.command.as_deref(), Some("preflight"));
    assert_eq!(parsed2.state_dir, Some(PathBuf::from("purge")));

    // Invalid OS and invalid formats MUST fail instead of silently falling back.
    assert!(parse_cli_args(&["--os".to_owned(), "windwos".to_owned()]).is_err());
    assert!(parse_cli_args(&["--formats".to_owned(), "vst3,typo".to_owned()]).is_err());
}
