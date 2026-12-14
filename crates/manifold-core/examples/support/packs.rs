//! Official packs for the render examples. `manifold-core` links no pack:
//! fx/spectral/sampler/looper nodes are `NodeKind::Custom` nodes compiled
//! through a `NodeRegistry`, exactly as native hosts and the browser run them.

#![allow(dead_code)]

use manifold_core::custom_node::NodeRegistry;
use manifold_core::graph::{ExecutionPlan, GraphDescription, GraphError, NodeId, NodeKind};
use manifold_core::node_catalog::workspace_type;

pub fn registry() -> NodeRegistry {
    let mut registry = NodeRegistry::new();
    manifold_pack_fx::pack::register_all(&mut registry).expect("fx pack");
    manifold_pack_spectral::pack::register_all(&mut registry).expect("spectral pack");
    manifold_pack_sampler::pack::register_all(&mut registry).expect("sampler pack");
    manifold_pack_looper::pack::register_all(&mut registry).expect("looper pack");
    manifold_pack_main::register_all(&mut registry).expect("main pack");
    registry
}

/// A catalog node with explicit constructor args (core or official pack).
pub fn node_with(id: &str, a: f32, b: f32) -> NodeKind {
    workspace_type(id)
        .and_then(|entry| entry.node_kind(a, b, &registry()))
        .unwrap_or_else(|| panic!("unknown catalog node {id}"))
}

/// A catalog node at its catalog constructor defaults.
pub fn node(id: &str) -> NodeKind {
    let entry = workspace_type(id).unwrap_or_else(|| panic!("unknown catalog node {id}"));
    node_with(id, entry.a as f32, entry.b as f32)
}

pub fn compile(
    graph: &GraphDescription,
    sample_rate: f32,
    max_frames: usize,
) -> Result<ExecutionPlan, GraphError> {
    graph.compile_with_registry(sample_rate, max_frames, false, None, &registry())
}

/// Initial parameter targets are the audible state at sample zero: apply them,
/// then settle smoothing before the first block.
pub fn settle(plan: &mut ExecutionPlan, node: NodeId, parameters: &[(u32, f32)]) {
    for &(id, value) in parameters {
        assert!(plan.set_parameter(node, id, value), "parameter {id}");
    }
    plan.reset_processing();
}
