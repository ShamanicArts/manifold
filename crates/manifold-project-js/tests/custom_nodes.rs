use std::sync::Arc;

use manifold_core::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, NodeRegistry,
};
use manifold_core::graph::GraphError;
use manifold_native::AudioBlock;
use manifold_native::author::GraphWorkspace;
use manifold_project_js::package::ProjectPackage;
use manifold_project_js::worker::{ProjectScriptWorker, WorkerResult};
use serde_json::json;
use sha2::{Digest, Sha256};

struct GainNode {
    gain: f32,
}

impl CustomNode for GainNode {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some([in_l, in_r]) = ctx.input_audio(0) else {
            return;
        };
        let gain = self.gain;
        let frames = ctx.frames();
        let mut scratch_l = [0.0f32; 256];
        let mut scratch_r = [0.0f32; 256];
        for i in 0..frames {
            scratch_l[i] = in_l[i] * gain;
            scratch_r[i] = in_r[i] * gain;
        }
        if let Some([out_l, out_r]) = ctx.output_audio(0) {
            out_l[..frames].copy_from_slice(&scratch_l[..frames]);
            out_r[..frames].copy_from_slice(&scratch_r[..frames]);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == 0 && value.is_finite() {
            self.gain = value.clamp(0.0, 2.0);
            true
        } else {
            false
        }
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == 0).then_some(self.gain)
    }
}

struct GainFactory(CustomNodeSpec);

impl GainFactory {
    fn new() -> Self {
        Self(CustomNodeSpec {
            type_id: "test/custom-gain".into(),
            display_name: "Custom Gain".into(),
            version: "1.0.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(
                0, "gain", "Gain", 0.0, 2.0, 0.5, "",
            )],
        })
    }
}

impl CustomNodeFactory for GainFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        let gain = config.get_f32("gain").unwrap_or(0.5).clamp(0.0, 2.0);
        Ok(Box::new(GainNode { gain }))
    }
}

fn registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    registry.register(GainFactory::new()).unwrap();
    Arc::new(registry)
}

const CONTROLLER_BUNDLE: &str = r#"
var ManifoldProject = (() => {
  function makeController(host, initial) {
    let doc = structuredClone(initial);
    return {
      toProject() { return doc; },
      presentation() { return { graph: doc, parameters: [] }; },
      async set(path, value) {
        if (path !== '/custom/gain') throw new Error('unknown path');
        const entry = doc.signal.initialParameters.find(p => p.nodeId === 10 && p.id === 0);
        const accepted = await host.setParameter({ nodeId: 10, id: 0, value });
        if (!accepted) throw new Error('rejected');
        if (entry) entry.value = value;
        else doc.signal.initialParameters.push({ nodeId: 10, id: 0, value });
        return doc;
      },
      adoptPublishedParameters(edits) {
        for (const edit of edits) {
          const entry = doc.signal.initialParameters.find(
            p => p.nodeId === edit.nodeId && p.id === edit.id
          );
          if (entry) entry.value = edit.value;
          else doc.signal.initialParameters.push(edit);
        }
        return doc;
      },
    };
  }
  return {
    createProject(host) { throw new Error('saved state required'); },
    restoreProject(host, saved) { return makeController(host, saved); },
  };
})();
"#;

fn make_package_bytes(registry: &Arc<NodeRegistry>) -> Vec<u8> {
    let mut ws = GraphWorkspace::with_registry(Arc::clone(registry));
    ws.add(10, "test/custom-gain").unwrap();
    ws.connect(1, "out", 10, "in").unwrap();
    ws.connect(10, "out", 3, "in").unwrap();
    let state: serde_json::Value =
        serde_json::from_slice(&ws.to_project_json().unwrap()).unwrap();
    let sha = format!("{:x}", Sha256::digest(CONTROLLER_BUNDLE.as_bytes()));
    serde_json::to_vec(&json!({
        "format": "manifold.package",
        "schemaVersion": 1,
        "packageId": "test.custom-gain",
        "packageVersion": "1.0.0",
        "control": {
            "language": "javascript",
            "format": "iife",
            "bundle": CONTROLLER_BUNDLE,
            "sha256": sha,
        },
        "state": state,
    }))
    .unwrap()
}

#[test]
fn packaged_js_project_with_custom_node_validates_runs_saves_and_reopens() {
    let reg = registry();
    let bytes = make_package_bytes(&reg);

    // Default empty registry rejects unknown custom node in package state.
    assert!(ProjectPackage::parse(&bytes).is_err());

    // Registry-aware parse accepts and retains the registry for save & native audio.
    let package = ProjectPackage::parse_with_registry(&bytes, &reg).unwrap();

    // Dedicated script worker validates restore, parameter command, and snapshot with the registry.
    let worker = ProjectScriptWorker::start_with_registry(
        package.bundle.clone(),
        package.state().to_vec(),
        Arc::clone(&reg),
    )
    .unwrap();
    let WorkerResult::Command(cmd) = worker.set_path("/custom/gain", 1.25).unwrap() else {
        panic!("expected HostCommand for parameter edit");
    };
    let WorkerResult::Project(edited) = worker.acknowledge(cmd.id, true).unwrap() else {
        panic!("expected updated project after acknowledgement");
    };

    // Save edited graph back into a portable package and reopen it through the registry.
    let resaved = package.save_with_state(&edited).unwrap();
    assert!(ProjectPackage::parse(&resaved).is_err());
    let reopened = ProjectPackage::parse_with_registry(&resaved, &reg).unwrap();

    // Prepare real native JS control + audio handles and verify custom DSP responds to JS edits.
    let (mut control, mut audio) = reopened.prepare_native(48_000.0, 64).unwrap();
    let input = [0.25f32; 64];
    let mut out_l = [0.0f32; 64];
    let mut out_r = [0.0f32; 64];
    audio
        .process(AudioBlock {
            main: Some([&input, &input]),
            sidechain: None,
            output: [&mut out_l, &mut out_r],
            events: &[],
        })
        .unwrap();
    assert!((out_l[63] - 0.25 * 1.25).abs() < 1e-4, "got {}", out_l[63]);

    control.begin_set_path("/custom/gain", 0.2).unwrap();
    audio
        .process(AudioBlock {
            main: Some([&input, &input]),
            sidechain: None,
            output: [&mut out_l, &mut out_r],
            events: &[],
        })
        .unwrap();
    let after_edit = control.poll().unwrap().unwrap().to_vec();
    assert!((out_l[63] - 0.25 * 0.2).abs() < 1e-4, "got {}", out_l[63]);

    let final_saved = reopened.save_with_state(&after_edit).unwrap();
    assert!(ProjectPackage::parse_with_registry(&final_saved, &reg).is_ok());
}
