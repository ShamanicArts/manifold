//! A third-party Rust node that declares `accepts_pcm_asset` gets an embedded
//! project PCM asset exactly like the official sampler: the project parses,
//! the PCM arrives through `receive_resource(0, STEREO_PCM, ...)`, and it
//! plays. No Manifold-side list of node type ids is involved.

use std::sync::{Arc, Mutex};

use manifold_core::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomPortSpec,
    CustomProcessCtx, NodeCapabilities, NodeRegistry,
};
use manifold_core::graph::GraphError;
use manifold_native::AudioBlock;
use manifold_native::author::GraphWorkspace;
use manifold_native::project::{NativeProject, ProjectError};

const SAMPLER: &str = "acme/custom-sampler";
const PLAIN: &str = "acme/plain";

/// What the host delivered: `(slot, kind, meta)`.
type Deliveries = Arc<Mutex<Vec<(u32, u32, Vec<f32>)>>>;

struct CustomSampler {
    /// Interleaved stereo, as delivered.
    pcm: Vec<f32>,
    frame: usize,
    deliveries: Deliveries,
}

impl CustomNode for CustomSampler {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let frames = self.pcm.len() / 2;
        let Some([left, right]) = ctx.output_audio(0) else {
            return;
        };
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            if self.frame < frames {
                *l = self.pcm[self.frame * 2];
                *r = self.pcm[self.frame * 2 + 1];
                self.frame += 1;
            } else {
                *l = 0.0;
                *r = 0.0;
            }
        }
    }

    fn set_parameter(&mut self, _id: u32, _value: f32) -> bool {
        false
    }

    fn parameter_target(&self, _id: u32) -> Option<f32> {
        None
    }

    fn receive_resource(&mut self, slot: u32, kind: u32, meta: &[f32], data: &[f32]) -> bool {
        self.deliveries
            .lock()
            .unwrap()
            .push((slot, kind, meta.to_vec()));
        if slot != 0 || kind != manifold_node::resource::STEREO_PCM || !data.len().is_multiple_of(2)
        {
            return false;
        }
        self.pcm = data.to_vec();
        self.frame = 0;
        true
    }
}

struct Factory {
    spec: CustomNodeSpec,
    capabilities: NodeCapabilities,
    deliveries: Deliveries,
}

impl CustomNodeFactory for Factory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.spec
    }

    fn capabilities(&self) -> NodeCapabilities {
        self.capabilities
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(CustomSampler {
            pcm: Vec::new(),
            frame: 0,
            deliveries: Arc::clone(&self.deliveries),
        }))
    }
}

fn spec(type_id: &str) -> CustomNodeSpec {
    CustomNodeSpec {
        type_id: type_id.into(),
        display_name: type_id.into(),
        version: "0.1.0".into(),
        inputs: vec![],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![],
    }
}

#[test]
fn third_party_node_declaring_accepts_pcm_asset_parses_receives_and_plays_embedded_pcm() {
    let deliveries = Deliveries::default();
    let mut registry = NodeRegistry::new();
    registry
        .register(Factory {
            spec: spec(SAMPLER),
            capabilities: NodeCapabilities {
                accepts_pcm_asset: true,
                ..NodeCapabilities::NONE
            },
            deliveries: Arc::clone(&deliveries),
        })
        .unwrap();
    registry
        .register(Factory {
            spec: spec(PLAIN),
            capabilities: NodeCapabilities::NONE,
            deliveries: Arc::clone(&deliveries),
        })
        .unwrap();
    let registry = Arc::new(registry);

    // Distinct channels so a planar/interleaved mix-up cannot pass.
    let frames = 96;
    let pcm: Vec<f32> = (0..frames)
        .flat_map(|frame| {
            let phase = frame as f32 / frames as f32 * std::f32::consts::TAU;
            [0.6 * phase.sin(), -0.3 + 0.002 * frame as f32]
        })
        .collect();

    let mut graph = GraphWorkspace::with_registry(Arc::clone(&registry));
    graph.add(4, SAMPLER).unwrap();
    graph.add(5, PLAIN).unwrap();
    graph.connect(4, "out", 3, "in").unwrap();
    // Authoring asks the factory, not a list of built-in type ids.
    assert!(graph.set_sample_asset(5, &pcm, 44_100, "nope").is_err());
    graph
        .set_sample_asset(4, &pcm, 44_100, "Acme take")
        .unwrap();
    let bytes = graph.to_project_json().unwrap();

    // The capability travels with the registry manifest too.
    let manifest = registry.manifest_json();
    let sampler = manifest["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["typeId"] == SAMPLER)
        .unwrap();
    assert_eq!(sampler["capabilities"]["acceptsPcmAsset"], true);

    // A node that does not declare the capability still cannot own an asset.
    let mut stolen: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    stolen["assets"][0]["nodeId"] = 5.into();
    assert_eq!(
        NativeProject::parse_with_registry(&serde_json::to_vec(&stolen).unwrap(), &registry).err(),
        Some(ProjectError::Invalid("asset node"))
    );

    let project = NativeProject::parse_with_registry(&bytes, &registry).unwrap();
    let mut prepared = project.prepare_with_state(48_000., 128).unwrap();
    assert_eq!(
        *deliveries.lock().unwrap(),
        vec![(0, manifold_node::resource::STEREO_PCM, vec![44_100.0])]
    );

    let mut left = [0.0; 128];
    let mut right = [0.0; 128];
    prepared
        .processor
        .process(AudioBlock {
            main: None,
            sidechain: None,
            output: [&mut left, &mut right],
            events: &[],
        })
        .unwrap();
    let energy: f32 = left.iter().chain(&right).map(|s| s * s).sum();
    assert!(energy > 1.0, "custom sampler rendered silence ({energy})");
    // Output is the asset, frame for frame, up to the output stage's gain.
    let gain = right[0] / pcm[1];
    assert!(gain > 0.0);
    for frame in 0..frames {
        assert!(
            (left[frame] - gain * pcm[frame * 2]).abs() < 1e-5,
            "left frame {frame}"
        );
        assert!(
            (right[frame] - gain * pcm[frame * 2 + 1]).abs() < 1e-5,
            "right frame {frame}"
        );
    }
    assert!(
        left[frames..]
            .iter()
            .chain(&right[frames..])
            .all(|s| *s == 0.0)
    );
}
