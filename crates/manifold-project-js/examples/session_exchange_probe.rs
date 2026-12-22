//! Reproducible two-build saved-session exchange probe for `manifold-project-js`.
//!
//! Compile two separate builds (for example Build A with
//! `--no-default-features --features scripting` and Build B with
//! `--features all-packs,scripting`, or two separate VCS revisions / source
//! archives), then exercise:
//! - `fingerprint` -> prints build identity and 64-char hex session fingerprint
//! - `save <path>` -> advances a live controller and writes saved session bytes
//! - `load <path>` -> attempts to resume saved session bytes on the running build

use std::env;
use std::fs;
use std::process::ExitCode;
use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::author::GraphWorkspace;
use manifold_project_js::{ProjectJsRuntime, session_build_fingerprint, session_build_identity};
use serde_json::json;

const PROBE_BUNDLE: &str = r#"var ManifoldProject = (() => {
  function make(host, doc, count) {
    let steps = count;
    return {
      toProject() { return doc; },
      presentation() { return { steps }; },
      async bump(delta) {
        steps += delta;
        const ok = await host.setParameter({ nodeId: 6, id: 0, value: 0.25 + steps * 0.1 });
        if (!ok) throw new Error('rejected');
        return doc;
      },
    };
  }
  return {
    createProject() { throw new Error('saved required'); },
    restoreProject(host, saved) { return make(host, structuredClone(saved), 0); },
  };
})();"#;

fn probe_project() -> Vec<u8> {
    let mut graph = GraphWorkspace::new();
    graph.add(4, "voice-synth").unwrap();
    graph.add(6, "gain").unwrap();
    graph.connect(4, "out", 6, "audio").unwrap();
    graph.connect(6, "out", 3, "in").unwrap();
    graph
        .register_parameter("/synth/level", 6, 0, 0.0, 2.0, 0.5)
        .unwrap();
    graph.to_project_json().unwrap()
}

fn hex_fingerprint(bytes: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn derive_host_id(tag: &str) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    Sha256::digest(tag.as_bytes()).into()
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let Some(cmd) = args.get(1).map(String::as_str) else {
        eprintln!("usage: session_exchange_probe <fingerprint|save <path>|load <path>>");
        return ExitCode::from(2);
    };

    let id = session_build_identity();
    let fp = hex_fingerprint(session_build_fingerprint());

    match cmd {
        "fingerprint" => {
            println!(
                "fingerprint={fp} features={} vcs={} source={} vm={} vm_verified={}",
                id.features,
                id.vcs_rev,
                id.source_sha256,
                id.psychoscript_identity,
                id.vm_identity_verified
            );
            ExitCode::SUCCESS
        }
        "save" | "save-host" => {
            let (host_id, path) = if cmd == "save-host" {
                let Some(tag) = args.get(2) else {
                    eprintln!("missing host identity tag");
                    return ExitCode::from(2);
                };
                let Some(path) = args.get(3) else {
                    eprintln!("missing output path");
                    return ExitCode::from(2);
                };
                (Some(derive_host_id(tag)), path)
            } else {
                let Some(path) = args.get(2) else {
                    eprintln!("missing output path");
                    return ExitCode::from(2);
                };
                (None, path)
            };
            let project = probe_project();
            let reg = Arc::new(NodeRegistry::new());
            let runtime = match ProjectJsRuntime::load_with_project_and_registry(
                PROBE_BUNDLE,
                Some(&project),
                reg,
            ) {
                Ok(rt) => rt,
                Err(err) => {
                    eprintln!("load_project_failed: {err:?}");
                    return ExitCode::from(1);
                }
            };
            let mut reply = runtime.begin_call("bump", &[json!(2)]).unwrap();
            while reply.is_none() {
                let host_cmd = runtime.take_command().unwrap();
                reply = runtime.acknowledge(host_cmd.id, true).unwrap();
            }
            let saved = match host_id {
                Some(hid) => runtime.save_session_state_with_host_identity(hid),
                None => runtime.save_session_state(),
            };
            let bytes = match saved {
                Ok(Some(b)) => b,
                Ok(None) => {
                    eprintln!("REFUSED path={path} error=session_saving_unsupported");
                    return ExitCode::from(3);
                }
                Err(err) => {
                    eprintln!("REFUSED path={path} fingerprint={fp} error={err:?}");
                    return ExitCode::from(3);
                }
            };
            fs::write(path, &bytes).unwrap();
            println!("SAVED path={path} bytes={} fingerprint={fp}", bytes.len());
            ExitCode::SUCCESS
        }
        "load" | "load-host" => {
            let (host_id, path) = if cmd == "load-host" {
                let Some(tag) = args.get(2) else {
                    eprintln!("missing host identity tag");
                    return ExitCode::from(2);
                };
                let Some(path) = args.get(3) else {
                    eprintln!("missing input path");
                    return ExitCode::from(2);
                };
                (Some(derive_host_id(tag)), path)
            } else {
                let Some(path) = args.get(2) else {
                    eprintln!("missing input path");
                    return ExitCode::from(2);
                };
                (None, path)
            };
            let bytes = match fs::read(path) {
                Ok(b) => b,
                Err(err) => {
                    eprintln!("read_failed: {err}");
                    return ExitCode::from(2);
                }
            };
            let reg = Arc::new(NodeRegistry::new());
            let loaded = match host_id {
                Some(hid) => ProjectJsRuntime::load_with_session_state_with_host_identity(
                    PROBE_BUNDLE,
                    &bytes,
                    hid,
                    reg,
                ),
                None => ProjectJsRuntime::load_with_session_state(PROBE_BUNDLE, &bytes, reg),
            };
            match loaded {
                Ok(runtime) => {
                    let pres = runtime.presentation().unwrap();
                    println!("LOADED path={path} fingerprint={fp} presentation={pres}");
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("REFUSED path={path} fingerprint={fp} error={err:?}");
                    ExitCode::from(3)
                }
            }
        }
        other => {
            eprintln!("unknown subcommand: {other}");
            ExitCode::from(2)
        }
    }
}
