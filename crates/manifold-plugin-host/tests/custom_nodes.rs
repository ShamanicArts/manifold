//! A plug-in host built on this crate loads, prepares, automates and saves a
//! project whose DSP comes from an external custom node factory.

use std::sync::Arc;

use manifold_core::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
    CustomPortSpec, CustomProcessCtx, NodeRegistry,
};
use manifold_core::graph::GraphError;
use manifold_native::author::{GraphWorkspace, InputSource};
use manifold_native::parameters::{HostSurface, host_slots, normalized_host_values};
use manifold_plugin_host::{GraphHost, ProductMeta};

const TYPE_ID: &str = "test/trim";

struct Trim {
    gain: f32,
}

impl CustomNode for Trim {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let gain = self.gain;
        if let Some([left, right]) = ctx.output_audio(0) {
            left.fill(gain);
            right.fill(gain);
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        (id == 0 && (0.0..=2.0).contains(&value))
            .then(|| self.gain = value)
            .is_some()
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        (id == 0).then_some(self.gain)
    }
}

struct TrimFactory(CustomNodeSpec);

impl CustomNodeFactory for TrimFactory {
    fn spec(&self) -> &CustomNodeSpec {
        &self.0
    }

    fn prepare(
        &self,
        _config: &CustomNodeConfig,
        _sample_rate: f32,
        _max_frames: usize,
    ) -> Result<Box<dyn CustomNode>, GraphError> {
        Ok(Box::new(Trim { gain: 1.0 }))
    }
}

fn registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    registry
        .register(TrimFactory(CustomNodeSpec {
            type_id: TYPE_ID.into(),
            display_name: "Trim".into(),
            version: "0.1.0".into(),
            inputs: vec![CustomPortSpec::audio("in")],
            outputs: vec![CustomPortSpec::audio("out")],
            parameters: vec![CustomParamSpec::float(0, "gain", "Gain", 0.0, 2.0, 1.0, "")],
        }))
        .unwrap();
    Arc::new(registry)
}

fn project(registry: &Arc<NodeRegistry>) -> Vec<u8> {
    let mut graph = GraphWorkspace::with_registry(Arc::clone(registry));
    graph.set_input_source(InputSource::External);
    graph.add(2, TYPE_ID).unwrap();
    graph.connect(1, "out", 2, "in").unwrap();
    graph.connect(2, "out", 3, "in").unwrap();
    graph.set_parameter(2, 0, 0.5).unwrap();
    graph.to_project_json().unwrap()
}

const PRODUCT: ProductMeta = ProductMeta {
    name: "Custom",
    id: "test.custom",
    exported: true,
};

#[test]
fn host_with_registry_prepares_automates_and_saves_custom_node_projects() {
    let registry = registry();
    let bytes = project(&registry);
    let (host, parsed, descriptors, bank) =
        GraphHost::<()>::new_with_registry(&bytes, PRODUCT, 1, Arc::clone(&registry));
    let (&slot, gain) = descriptors
        .iter()
        .find(|(_, parameter)| parameter.is_some_and(|p| p.node == 2 && p.local_id == 0))
        .expect("custom parameter has a host automation slot");
    assert_eq!(gain.unwrap().initial, 0.5);
    assert_eq!(descriptors, host_slots(&parsed, HostSurface::Exported));

    let mut runtime = host
        .prepare_runtime(&bytes, 48_000.0, 64, Arc::clone(&bank), (), |_| true)
        .expect("custom node project prepares in the plug-in runtime");
    let mut left = [0.0; 64];
    let mut right = [0.0; 64];
    let silence = [0.0; 64];
    runtime
        .prepared
        .processor
        .process(manifold_native::AudioBlock {
            main: Some([&silence, &silence]),
            sidechain: None,
            output: [&mut left, &mut right],
            events: &[],
        })
        .unwrap();
    assert!(left.iter().all(|&sample| sample == 0.5));

    // A host automation value reaches saved state and reloads with the registry.
    bank.write_slot(slot, 0.75);
    let saved = GraphHost::<()>::encode_state(&bytes, &descriptors, &bank, None).unwrap();
    let reopened = host.parse_project(&saved).unwrap();
    let restored = reopened
        .host_parameters()
        .iter()
        .find(|p| p.node == 2)
        .unwrap();
    assert_eq!(restored.initial, 1.5);
    assert_eq!(
        normalized_host_values(&host_slots(&reopened, HostSurface::Exported))[&slot],
        0.75
    );
}

#[test]
fn installed_registry_reaches_hosts_built_with_the_default_constructor() {
    let registry = registry();
    let bytes = project(&registry);
    assert!(manifold_plugin_host::install_node_registry(registry));
    let (host, _, _, _) = GraphHost::<()>::new(&bytes, PRODUCT, 1);
    assert!(host.registry().contains(TYPE_ID));
    assert!(host.parse_project(&bytes).is_ok());
}
