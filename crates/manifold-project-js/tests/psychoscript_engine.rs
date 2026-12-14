//! What the PsychoScript engine guarantees a DAW host: confinement under
//! hostile controllers, and the capabilities QuickJS cannot offer.
#![cfg(feature = "engine-psychoscript")]

use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use manifold_core::custom_node::NodeRegistry;
use manifold_native::AudioBlock;
use manifold_project_js::native_host::prepare_native_script;
use manifold_project_js::{HostCommand, HostCommandKind, ProjectJsRuntime, ScriptError};
use serde_json::{Value, json};

#[path = "support/bundles.rs"]
mod bundles;

fn registry() -> Arc<NodeRegistry> {
    Arc::new(NodeRegistry::new())
}

fn load(bundle: &str, saved: Option<&[u8]>) -> Result<ProjectJsRuntime, ScriptError> {
    ProjectJsRuntime::load_psychoscript_with_project_and_registry(bundle, saved, registry())
}

/// A controller that does `body` while constructing its project.
fn hostile(body: &str) -> String {
    let project = String::from_utf8(bundles::synth_project()).unwrap();
    format!(
        "var ManifoldProject = {{ createProject(host) {{ {body}; \
         const doc = {project}; return {{ toProject() {{ return doc; }}, \
         presentation() {{ return {{}}; }} }}; }} }};"
    )
}

/// Run one authored call to completion, accepting every host command, and
/// return the commands it issued with the final project.
fn drive(script: &ProjectJsRuntime, method: &str, args: &[Value]) -> (Vec<HostCommand>, Value) {
    let mut commands = Vec::new();
    let mut result = script.begin_call(method, args).unwrap();
    while result.is_none() {
        let command = script.take_command().expect("call waits on a host command");
        let id = command.id;
        commands.push(command);
        result = script.acknowledge(id, true).unwrap();
    }
    (commands, serde_json::from_slice(&result.unwrap()).unwrap())
}

#[test]
fn an_infinite_loop_is_stopped_by_the_cpu_budget() {
    let error = load(&hostile("while (true) {}"), None).err().unwrap();
    assert!(matches!(error, ScriptError::Timeout), "{error:?}");
}

#[test]
fn an_infinite_loop_in_a_live_call_poisons_only_that_controller() {
    let project = bundles::synth_project();
    let bundle = r#"var ManifoldProject = { restoreProject(host, doc) { return {
        toProject() { return doc; }, presentation() { return {}; },
        spin() { for (;;) {} } }; } };"#;
    let script = load(bundle, Some(&project)).unwrap();
    let error = script.begin_call("spin", &[]).unwrap_err();
    assert!(matches!(error, ScriptError::Timeout), "{error:?}");
    assert!(matches!(
        script.begin_call("spin", &[]),
        Err(ScriptError::Poisoned)
    ));
    // A sibling instance of the same bundle is unaffected.
    assert!(load(bundle, Some(&project)).is_ok());
}

#[test]
fn a_memory_bomb_hits_the_heap_cap_not_the_host() {
    let bomb = "const a = []; while (true) a.push(new Array(100000).fill(1))";
    let error = load(&hostile(bomb), None).err().unwrap();
    assert!(matches!(error, ScriptError::MemoryLimit(_)), "{error:?}");
    let strings = "let s = 'x'; const keep = []; while (true) { s = s + s; keep.push(s); }";
    let error = load(&hostile(strings), None).err().unwrap();
    assert!(
        matches!(
            error,
            ScriptError::MemoryLimit(_) | ScriptError::JavaScript(_)
        ),
        "{error:?}"
    );
}

#[test]
fn a_controller_reaches_no_ambient_capability() {
    // Every escape hatch either does not exist or refuses to run code.
    for probe in [
        "eval('1 + 1')",
        "new Function('return globalThis')()",
        "(function () {}).constructor('return this')()",
        "new Proxy({}, {})",
        "process.exit(1)",
        "fetch('https://example.com')",
        "require('fs')",
        "new XMLHttpRequest()",
        "new WebSocket('ws://localhost')",
        "setTimeout(() => {}, 0)",
    ] {
        match load(&hostile(probe), None) {
            Err(ScriptError::JavaScript(message)) => assert!(!message.is_empty(), "{probe}"),
            other => panic!("{probe} was not refused: {:?}", other.err()),
        }
    }
    // Dynamic import is a promise that rejects: no module is reachable.
    let project = bundles::synth_project();
    let bundle = r#"var ManifoldProject = { restoreProject(host, doc) { return {
        toProject() { return doc; }, presentation() { return {}; },
        async probe() {
          try { await import('fs'); } catch { return doc; }
          throw new Error('a module loaded');
        } }; } };"#;
    let script = load(bundle, Some(&project)).unwrap();
    assert!(script.begin_call("probe", &[]).unwrap().is_some());

    // The only host surface a controller sees is the frozen command API.
    let bundle = hostile(
        "const seen = Object.keys(host).sort().join(','); \
         if (seen !== 'encodePcmBase64,replaceGraph,sendEvent,setParameter,setParameterBatch,setRoute,updateMetadata') \
           throw new Error(seen); \
         if (!Object.isFrozen(host)) throw new Error('host is mutable')",
    );
    assert!(load(&bundle, None).is_ok());
}

#[test]
fn an_erasable_typescript_bundle_runs_and_makes_sound_with_no_transpiler() {
    let project = bundles::synth_project();
    let bundle = bundles::typescript_bundle(&project);
    // The script runtime alone: authored set -> host command -> new document.
    let script = load(&bundle, None).unwrap();
    let (commands, edited) = drive(&script, "set", &[json!("/synth/level"), json!(1.5)]);
    assert!(matches!(
        commands[..],
        [HostCommand { kind: HostCommandKind::Parameter { node: 6, id: 0, value }, .. }] if value == 1.5
    ));
    let level = edited["signal"]["initialParameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["nodeId"] == 6 && p["id"] == 0)
        .unwrap();
    assert_eq!(level["value"], 1.5);

    // The same TypeScript bundle drives the real native host and renders audio.
    let (mut control, mut audio) = prepare_native_script(&bundle, None, 48_000.0, 128).unwrap();
    let mut render = || {
        let mut left = [0.0f32; 128];
        let mut right = [0.0f32; 128];
        audio
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        left.iter().map(|s| s.abs()).sum::<f32>()
    };
    let mut quiet = 0.0;
    for _ in 0..8 {
        quiet = render();
    }
    assert!(quiet > 0.0, "the oscillator sounds before the edit");
    control.begin_set_path("/synth/level", 2.0).unwrap();
    let mut loud = 0.0;
    for _ in 0..8 {
        loud = render();
        control.poll().unwrap();
    }
    assert!(loud > quiet * 1.5, "level 0.5 -> 2.0: {quiet} -> {loud}");
}

#[test]
fn one_compiled_bundle_starts_many_independent_instances() {
    let project = bundles::complex_project();
    let compiled =
        ProjectJsRuntime::precompile_bundle(bundles::PORTABLE_CONTROLLER_BUNDLE).unwrap();
    let from_source = load(bundles::PORTABLE_CONTROLLER_BUNDLE, Some(&project)).unwrap();
    let instances: Vec<_> = (0..3)
        .map(|_| ProjectJsRuntime::load_compiled(&compiled, Some(&project), registry()).unwrap())
        .collect();
    for instance in &instances {
        assert_eq!(instance.initial_project(), from_source.initial_project());
    }
    // Each instance owns its state: an edit on one never shows on another.
    let (_, edited) = drive(&instances[0], "set", &[json!("/voice2/level"), json!(1.75)]);
    let (_, untouched) = drive(&instances[1], "adoptPublishedParameters", &[json!([])]);
    let level = |doc: &Value| {
        doc["signal"]["initialParameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["nodeId"] == 33 && p["id"] == 0)
            .map(|p| p["value"].as_f64().unwrap())
    };
    assert_eq!(level(&edited), Some(1.75));
    assert_eq!(level(&untouched), Some(0.5));
    // A compiled bundle is shareable across threads (one per plug-in instance).
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..2)
            .map(|_| {
                scope.spawn(|| {
                    ProjectJsRuntime::load_compiled(&compiled, Some(&project), registry())
                        .unwrap()
                        .initial_project()
                        .to_vec()
                })
            })
            .collect();
        for handle in handles {
            assert_eq!(handle.join().unwrap(), from_source.initial_project());
        }
    });
}

#[test]
fn float32_pcm_crosses_to_rust_without_a_number_array() {
    let project = bundles::asset_project(64 * 1024);
    let script = load(bundles::WAVETABLE_BUNDLE, Some(&project)).unwrap();
    let expected = bundles::expected_wavetable();
    for mode in ["typed", "array"] {
        let (_, baked) = drive(&script, "bake", &[json!(mode)]);
        let asset = &baked["assets"][0];
        assert_eq!(asset["frames"], 24_000);
        let bytes = STANDARD
            .decode(asset["pcmF32Base64"].as_str().unwrap())
            .unwrap();
        let samples: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        assert_eq!(samples, expected, "{mode}");
    }
    // Non-PCM input is a catchable TypeError inside the controller.
    let bundle = hostile(
        "for (const bad of ['text', [1, 'x'], new Float32Array([NaN])]) { \
           try { host.encodePcmBase64(bad); throw new Error('accepted'); } \
           catch (e) { if (e.message === 'accepted') throw e; } }",
    );
    assert!(load(&bundle, None).is_ok());
}

#[test]
fn a_generative_controller_resumes_its_exact_sequence_from_saved_bytes() {
    let project = bundles::synth_project();
    let bundle = bundles::GENERATIVE_BUNDLE;
    let original = load(bundle, Some(&project)).unwrap();
    for _ in 0..7 {
        drive(&original, "tick", &[]);
    }
    let saved = original
        .save_session_state()
        .unwrap()
        .expect("PsychoScript saves sessions");

    let continued: Vec<_> = (0..12)
        .flat_map(|_| drive(&original, "tick", &[]).0)
        .collect();

    let restored = ProjectJsRuntime::load_with_session_state(bundle, &saved, registry()).unwrap();
    assert_eq!(restored.presentation().unwrap()["step"], 7);
    let resumed: Vec<_> = (0..12)
        .flat_map(|_| drive(&restored, "tick", &[]).0)
        .collect();
    assert_eq!(resumed, continued, "same ids, notes, velocities and gains");
    assert_eq!(resumed.len(), 24);

    // A fresh controller from the saved project alone starts over instead.
    let fresh = load(bundle, Some(&project)).unwrap();
    let restarted: Vec<_> = (0..12).flat_map(|_| drive(&fresh, "tick", &[]).0).collect();
    assert_ne!(restarted, continued);
}

#[test]
fn saved_sessions_are_refused_mid_call_or_for_another_bundle() {
    let project = bundles::synth_project();
    let script = load(bundles::GENERATIVE_BUNDLE, Some(&project)).unwrap();
    assert!(script.begin_call("tick", &[]).unwrap().is_none());
    assert!(matches!(
        script.save_session_state(),
        Err(ScriptError::Pending)
    ));
    let command = script.take_command().unwrap();
    assert!(script.acknowledge(command.id, true).unwrap().is_none());
    let command = script.take_command().unwrap();
    assert!(script.acknowledge(command.id, true).unwrap().is_some());
    let saved = script.save_session_state().unwrap().unwrap();

    let other = bundles::minimal_bundle(&project);
    assert!(matches!(
        ProjectJsRuntime::load_with_session_state(&other, &saved, registry()),
        Err(ScriptError::InvalidSession(_))
    ));
    let mut corrupt = saved.clone();
    let middle = corrupt.len() / 2;
    corrupt[middle] ^= 0x5a;
    assert!(matches!(
        ProjectJsRuntime::load_with_session_state(bundles::GENERATIVE_BUNDLE, &corrupt, registry()),
        Err(ScriptError::InvalidSession(_))
    ));
}
