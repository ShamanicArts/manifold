use std::borrow::Cow;
use std::cell::RefCell;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use raw_window_handle::{HasWindowHandle, RawWindowHandle, WindowHandle, XlibWindowHandle};
use wry::WebViewBuilder;

struct Parent(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Surface {
    Graph,
    Creator,
}

#[derive(Debug, PartialEq, Eq)]
struct LaunchArgs {
    parent: u64,
    root_arg: String,
    surface: Surface,
    width: u32,
    height: u32,
}

fn parse_launch_args<I>(args: I) -> Result<LaunchArgs, Box<dyn std::error::Error>>
where
    I: IntoIterator<Item = String>,
{
    let mut args = args.into_iter();
    let parent = args.next().ok_or("missing X11 parent")?.parse::<u64>()?;
    if parent == 0 {
        return Err("invalid X11 parent".into());
    }
    let root_arg = args.next().ok_or("missing assets path")?;
    let mut surface = Surface::Graph;
    let mut width: u32 = 800;
    let mut height: u32 = 600;
    let mut saw_surface = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--width" => {
                let raw = args.next().ok_or("missing value for --width")?;
                let parsed = raw.parse::<u32>()?;
                if parsed == 0 {
                    return Err("invalid --width".into());
                }
                width = parsed.clamp(1, 4096);
            }
            "--height" => {
                let raw = args.next().ok_or("missing value for --height")?;
                let parsed = raw.parse::<u32>()?;
                if parsed == 0 {
                    return Err("invalid --height".into());
                }
                height = parsed.clamp(1, 4096);
            }
            "graph" if !saw_surface => {
                surface = Surface::Graph;
                saw_surface = true;
            }
            "creator" if !saw_surface => {
                surface = Surface::Creator;
                saw_surface = true;
            }
            _ if !saw_surface && !arg.starts_with("--") => {
                return Err("unsupported editor surface".into());
            }
            _ => return Err("extra editor arguments".into()),
        }
    }
    Ok(LaunchArgs {
        parent,
        root_arg,
        surface,
        width,
        height,
    })
}

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, raw_window_handle::HandleError> {
        let handle = RawWindowHandle::Xlib(XlibWindowHandle::new(self.0 as _));
        // SAFETY: host supplied this live X11 parent for the editor lifetime.
        Ok(unsafe { WindowHandle::borrow_raw(handle) })
    }
}

fn mime(path: &Path) -> &'static str {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    }
}

fn asset(root: Option<&Path>, path: &str) -> Option<(Vec<u8>, &'static str)> {
    let relative = path.trim_start_matches('/');
    if let Some(root) = root
        && let Ok(full) = fs::canonicalize(root.join(relative))
        && full.starts_with(root)
        && full.is_file()
        && let Ok(bytes) = fs::read(&full)
    {
        return Some((bytes, mime(&full)));
    }
    crate::assets::embedded_asset(relative).map(|(bytes, ct)| (bytes.to_vec(), ct))
}

fn write_message(message: &str) {
    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{message}");
    let _ = stdout.flush();
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let launch = parse_launch_args(std::env::args().skip(1))?;
    let parent = launch.parent;
    let root = if launch.root_arg == "--embedded" {
        if !crate::assets::has_embedded_assets() {
            return Err("embedded Manifold editor assets are not present in this build".into());
        }
        None
    } else {
        Some(fs::canonicalize(PathBuf::from(launch.root_arg))?)
    };
    let surface = launch.surface;
    let initial_width = launch.width;
    let initial_height = launch.height;
    gtk::init()?;
    let parent = Parent(parent);
    let (sender, receiver) = mpsc::sync_channel::<String>(32);
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            match line {
                Ok(line) => {
                    if sender.send(line).is_err() {
                        return;
                    }
                }
                _ => break,
            }
        }
        let _ = sender.send(String::from("{\"kind\":\"quit\"}"));
    });

    let agent = if surface == Surface::Creator {
        Some(crate::agent::AgentBridge::start()?)
    } else {
        None
    };
    if let Some(agent) = agent.as_ref() {
        eprintln!("Manifold creator agent endpoint: {}", agent.address);
    }
    let agent_pending = agent.as_ref().map(|agent| agent.pending.clone());
    let creator_ready = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let client_ready = creator_ready.clone();
    let drag_bridge: Rc<RefCell<Option<crate::file_drag::linux::LinuxFileDragBridge>>> =
        Rc::new(RefCell::new(None));
    let drag_bridge_ipc = Rc::clone(&drag_bridge);
    let webview = WebViewBuilder::new()
        .with_background_color((14, 16, 21, 255))
        .with_initialization_script("window.addEventListener('error', e => { const m = { kind:'editor-error', source:'window.error', message:e.message||String(e.error||'error'), filename:e.filename||'', lineno:e.lineno||0, colno:e.colno||0, stack:e.error&&e.error.stack?String(e.error.stack):'' }; window.__manifoldLastEditorError = m; window.ipc.postMessage(JSON.stringify(m)); }); window.addEventListener('unhandledrejection', e => { const r = e.reason; const m = { kind:'editor-error', source:'unhandledrejection', message:r&&r.message?String(r.message):String(r), stack:r&&r.stack?String(r.stack):'' }; window.__manifoldLastEditorError = m; window.ipc.postMessage(JSON.stringify(m)); });")
        .with_url("manifold://editor/index.html?editor=1")
        .with_custom_protocol("manifold".into(), move |_, request| {
            let (status, body, content_type) = match asset(root.as_deref(), request.uri().path()) {
                Some((body, content_type)) => (200, body, content_type),
                None => (404, b"Asset not found".to_vec(), "text/plain"),
            };
            wry::http::Response::builder()
                .status(status)
                .header("Content-Type", content_type)
                .body(Cow::Owned(body))
                .expect("static response headers")
        })
        .with_ipc_handler(move |request| {
            if request.body().len() > crate::file_drag::MAX_DRAG_IPC_BODY_BYTES {
                return;
            }
            if let Ok(message) = serde_json::from_str::<serde_json::Value>(request.body()) {
                if crate::file_drag::is_start_file_drag_message(&message) {
                    if let Some(bridge) = drag_bridge_ipc.borrow().as_ref() {
                        match crate::file_drag::parse_start_file_drag_message(&message) {
                            Ok(req) => {
                                match crate::file_drag::DragStageDir::default_dir()
                                    .stage_bytes(&req.filename, &req.bytes)
                                {
                                    Ok(staged) => {
                                        bridge.start_drag_deferred(staged, req.request_id);
                                    }
                                    Err(err) => {
                                        bridge
                                            .emit_error_deferred(req.request_id, err.to_string());
                                    }
                                }
                            }
                            Err(err) => {
                                bridge.emit_error_deferred(None, err.to_string());
                            }
                        }
                    }
                    return;
                }
                if message["kind"] == "editor-ready" {
                    eprintln!("Manifold editor page ready");
                }
                if message["kind"] == "editor-error" {
                    let loc = message["filename"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(|f| {
                            format!(
                                " ({f}:{}:{})",
                                message["lineno"].as_u64().unwrap_or(0),
                                message["colno"].as_u64().unwrap_or(0)
                            )
                        })
                        .unwrap_or_default();
                    eprintln!("Manifold editor script{loc}: {}", message["message"]);
                    return;
                }
                if message["kind"] == "creator-client-ready" {
                    eprintln!("Manifold creator client ready");
                    client_ready.store(true, std::sync::atomic::Ordering::Release);
                    return;
                }
            }
            if let Some(pending) = agent_pending.as_ref()
                && let Ok(message) = serde_json::from_str::<serde_json::Value>(request.body())
                && message["kind"] == "agent-result"
            {
                crate::agent::AgentBridge::reply(pending, &message);
                return;
            }
            write_message(request.body());
        })
        .with_bounds(wry::Rect {
            position: wry::dpi::PhysicalPosition::new(0, 0).into(),
            size: wry::dpi::PhysicalSize::new(initial_width, initial_height).into(),
        })
        .build_as_child(&parent)?;
    let webview = Rc::new(webview);
    *drag_bridge.borrow_mut() = Some(crate::file_drag::linux::LinuxFileDragBridge::attach(
        &webview,
    ));
    write_message("{\"kind\":\"ready\"}");

    // Opt-in isolated host probe: exercise the actual file input/IPC path
    // without steering a desktop file chooser from a test process.
    let mut probe_import = if surface == Surface::Graph {
        std::env::var("MANIFOLD_GRAPH_IMPORT_PROBE").ok()
    } else {
        None
    };
    let creator_probe = if surface == Surface::Creator {
        std::env::var("MANIFOLD_CREATOR_UI_PROBE").ok()
    } else {
        None
    };
    let probe_capture = if surface == Surface::Graph {
        std::env::var("MANIFOLD_GRAPH_CAPTURE_PROBE").ok()
    } else {
        None
    };

    gtk::glib::timeout_add_local(Duration::from_millis(16), move || {
        let _keep_drag_bridge = &drag_bridge;
        if let Some(agent) = agent
            .as_ref()
            .filter(|_| creator_ready.load(std::sync::atomic::Ordering::Acquire))
        {
            while let Ok((id, command)) = agent.incoming.try_recv() {
                let _ = webview.evaluate_script(&format!(
                    "window.manifoldNativeAgentRequest?.({id},{command});"
                ));
            }
        }
        if let Some(path) = creator_probe.as_deref()
            && let Ok(text) = fs::read_to_string(path)
        {
            let _ = fs::remove_file(path);
            if text.len() <= 4096
                && let Ok(command) = serde_json::from_str::<serde_json::Value>(&text)
            {
                let _ = webview.evaluate_script(&format!(
                    "(()=>{{const command={command};if(command.scroll){{document.querySelector(command.scroll)?.scrollIntoView({{block:'center'}});return;}}if(command.view){{document.getElementById(command.view==='egui'?'egui-tab':'retained-tab').click();return;}}const element=[...document.querySelectorAll('[data-parameter-path]')].find(e=>e.dataset.parameterPath===command.path);element?.focus();element?.dispatchEvent(new KeyboardEvent('keydown',{{key:command.key,bubbles:true}}));}})();"
                ));
            }
        }
        if let Some(path) = probe_capture.as_deref()
            && Path::new(path).exists()
        {
            let request = fs::read_to_string(path).unwrap_or_default();
            let _ = fs::remove_file(path);
            if request.trim() == "free:arm" {
                let _ = webview.evaluate_script(
                    "const mode=document.getElementById('graph-capture-mode'); mode.value='free'; mode.dispatchEvent(new Event('change')); document.getElementById('graph-capture-go').click();"
                );
            } else if request.trim() == "free:stop" {
                let _ = webview
                    .evaluate_script("document.getElementById('graph-capture-go')?.click();");
            } else if let Some(bars) = request
                .trim()
                .strip_prefix("bars:")
                .and_then(|value| value.parse::<f64>().ok())
                .filter(|value| value.is_finite() && (0.0625..=16.0).contains(value))
            {
                let _ = webview.evaluate_script(&format!(
                    "document.getElementById('graph-capture-mode').value='bars'; document.getElementById('graph-capture-seconds').value='{bars}'; document.getElementById('graph-capture-go').click();"
                ));
            } else {
                let _ = webview
                    .evaluate_script("document.getElementById('graph-capture-go')?.click();");
            }
        }
        for _ in 0..16 {
            let Ok(line) = receiver.try_recv() else { break };
            let Ok(command) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            match command["kind"].as_str() {
                Some("creator-result") => {
                    let _ = webview
                        .evaluate_script(&format!("window.manifoldCreatorResult?.({command});"));
                }
                Some("state") => {
                    let Some(mut document) = command.get("document").cloned() else {
                        continue;
                    };
                    if let Some(agent) = agent.as_ref() {
                        document["agentAddress"] = agent.address.clone().into();
                    }
                    let script = format!(
                        "window.manifoldEditorReceive ? window.manifoldEditorReceive({document}) : (window.__manifoldPendingState = {document});"
                    );
                    let _ = webview.evaluate_script(&script);
                    if let Some(path) = probe_import.take()
                        && let Ok(contents) = fs::read_to_string(&path)
                    {
                        let text = serde_json::to_string(&contents).unwrap_or_default();
                        let name = Path::new(&path)
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("project.json");
                        let name = serde_json::to_string(name).unwrap_or_default();
                        let _ = webview.evaluate_script(&format!(
                            "{{ const input = document.getElementById('graph-file'); \
                              const transfer = new DataTransfer(); \
                              transfer.items.add(new File([{text}], {name}, {{type:'application/json'}})); \
                              input.files = transfer.files; \
                              input.dispatchEvent(new Event('change', {{bubbles:true}})); }}"
                        ));
                    }
                }
                Some("status") => {
                    if let Some(message) = command["message"].as_str() {
                        if let Some(path) = probe_capture.as_deref() {
                            let _ = fs::write(format!("{path}.status"), message);
                        }
                        let encoded = serde_json::to_string(message).unwrap_or_default();
                        let _ = webview
                            .evaluate_script(&format!("window.manifoldEditorStatus?.({encoded});"));
                    }
                }
                Some("capture-result") => {
                    if let Some(message) = command["message"].as_str() {
                        if let Some(path) = probe_capture.as_deref() {
                            let _ = fs::write(format!("{path}.result"), message);
                        }
                        let encoded = serde_json::to_string(message).unwrap_or_default();
                        let ok = command["ok"].as_bool().unwrap_or(false);
                        let _ = webview.evaluate_script(&format!(
                            "window.manifoldCaptureResult?.({ok}, {encoded});"
                        ));
                    }
                }
                Some("resource-result") => {
                    let _ = webview
                        .evaluate_script(&format!("window.manifoldResourceResult?.({command});"));
                }
                Some("network-status") => {
                    let status = &command["network"];
                    let _ = webview
                        .evaluate_script(&format!("window.manifoldNetworkStatus?.({status});"));
                }
                Some("quality-status") => {
                    let quality = &command["quality"];
                    let _ = webview
                        .evaluate_script(&format!("window.manifoldQualityStatus?.({quality});"));
                }
                Some("parameters-delta") => {
                    let changes = &command["changes"];
                    let _ = webview
                        .evaluate_script(&format!("window.manifoldParameterDeltas?.({changes});"));
                }
                Some("show") => {
                    let _ = webview.set_visible(true);
                }
                Some("hide") => {
                    let _ = webview.set_visible(false);
                }
                Some("resize") => {
                    let width = command["width"].as_u64().unwrap_or(0).clamp(1, 4096) as u32;
                    let height = command["height"].as_u64().unwrap_or(0).clamp(1, 4096) as u32;
                    let _ = webview.set_bounds(wry::Rect {
                        position: wry::dpi::PhysicalPosition::new(0, 0).into(),
                        size: wry::dpi::PhysicalSize::new(width, height).into(),
                    });
                }
                Some("quit") => {
                    gtk::main_quit();
                    return gtk::glib::ControlFlow::Break;
                }
                _ => {}
            }
        }
        gtk::glib::ControlFlow::Continue
    });
    gtk::main();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_args_parse_defaults_and_explicit_dimensions() {
        let legacy = parse_launch_args(["42", "--embedded", "graph"].map(String::from)).unwrap();
        assert_eq!(
            legacy,
            LaunchArgs {
                parent: 42,
                root_arg: "--embedded".into(),
                surface: Surface::Graph,
                width: 800,
                height: 600,
            }
        );

        let sized = parse_launch_args(
            [
                "42",
                "--embedded",
                "graph",
                "--width",
                "1440",
                "--height",
                "900",
            ]
            .map(String::from),
        )
        .unwrap();
        assert_eq!(sized.width, 1440);
        assert_eq!(sized.height, 900);
        assert_eq!(sized.surface, Surface::Graph);

        assert!(
            parse_launch_args(["42", "--embedded", "graph", "--width", "0"].map(String::from))
                .is_err()
        );
        assert!(
            parse_launch_args(["42", "--embedded", "graph", "--unknown"].map(String::from))
                .is_err()
        );
    }

    #[test]
    fn asset_path_stays_within_bundle() {
        let root = fs::canonicalize("../../web/dist").unwrap();
        assert!(asset(Some(&root), "/index.html").is_some());
        assert!(asset(Some(&root), "/manifold.wasm").is_some());
        assert!(asset(Some(&root), "/../../Cargo.toml").is_none());
        assert!(asset(None, "/index.html").is_some());
    }
}
