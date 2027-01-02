//! Official DSP packs on the native side of the `manifold-node-v1` port.
//!
//! `manifold-core` links no pack: fx, spectral, sampler, looper, main and tape
//! nodes are `NodeKind::Custom` nodes named `manifold/<id>`, exactly as the
//! browser loads them from `runtime/packs/*.wasm`. Native hosts link the same
//! pack crates statically and resolve them here, on the control thread, only
//! for graphs that reference a `manifold/*` type the caller did not register.

use std::borrow::Cow;
use std::sync::OnceLock;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::graph::{ExecutionPlan, GraphDescription, GraphError, NodeKind};
use manifold_core::io::IoLayout;

/// Every official pack registered once. Control-thread only.
pub fn official_registry() -> &'static NodeRegistry {
    static OFFICIAL: OnceLock<NodeRegistry> = OnceLock::new();
    OFFICIAL.get_or_init(|| {
        let mut registry = NodeRegistry::new();
        register_official_packs(&mut registry).expect("official packs register cleanly");
        registry
    })
}

/// Register every official pack this build includes (idempotent: matching
/// factories are kept). See the `pack-*` features: a graph naming a pack that
/// was left out fails to compile with an unknown-node error, never silently.
pub fn register_official_packs(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    #[cfg(feature = "pack-fx")]
    manifold_pack_fx::pack::register_all(registry)?;
    #[cfg(feature = "pack-synth")]
    manifold_pack_synth::pack::register_all(registry)?;
    #[cfg(feature = "pack-spatial")]
    manifold_pack_spatial::pack::register_all(registry)?;
    #[cfg(feature = "pack-daw")]
    manifold_pack_daw::pack::register_all(registry)?;
    #[cfg(feature = "pack-compose")]
    manifold_pack_compose::pack::register_all(registry)?;
    #[cfg(feature = "pack-spectral")]
    manifold_pack_spectral::pack::register_all(registry)?;
    #[cfg(feature = "pack-sampler")]
    manifold_pack_sampler::pack::register_all(registry)?;
    #[cfg(feature = "pack-looper")]
    manifold_pack_looper::pack::register_all(registry)?;
    #[cfg(feature = "pack-main")]
    manifold_pack_main::register_all(registry)?;
    #[cfg(feature = "pack-tape")]
    manifold_pack_tape::register_all(registry)?;
    // Register opt-in Drumform backend before pack-neural so `manifold/neural-sampler`
    // binds to the live NativeDrumformBackend rather than the model-free fallback.
    #[cfg(feature = "pack-drumform")]
    manifold_drumform::register_official_from_env(registry)?;
    #[cfg(feature = "pack-neural")]
    manifold_pack_neural::pack::register_all(registry)?;
    #[cfg(feature = "pack-ydsp")]
    manifold_ydsp::register_official(registry)?;
    let _ = &registry;
    Ok(())
}

/// `registry` itself when it already resolves every `manifold/*` node in
/// `graph` (always the case for core-only graphs: no clone, no allocation),
/// otherwise a copy with the missing official factories added.
pub fn resolve<'a>(
    graph: &GraphDescription,
    registry: &'a NodeRegistry,
) -> Result<Cow<'a, NodeRegistry>, GraphError> {
    let missing = |type_id: &str| type_id.starts_with("manifold/") && !registry.contains(type_id);
    let needs_packs = graph
        .nodes
        .iter()
        .any(|node| matches!(&node.kind, NodeKind::Custom { spec, .. } if missing(&spec.type_id)));
    if !needs_packs {
        return Ok(Cow::Borrowed(registry));
    }
    let mut combined = registry.clone();
    for node in &graph.nodes {
        let NodeKind::Custom { spec, .. } = &node.kind else {
            continue;
        };
        if combined.contains(&spec.type_id) {
            continue;
        }
        if let Some(factory) = official_registry().get(&spec.type_id) {
            combined.register_arc(factory.clone())?;
        }
    }
    Ok(Cow::Owned(combined))
}

/// Compile `graph` with `registry`, resolving official packs on demand.
pub fn compile(
    graph: &GraphDescription,
    sample_rate: f32,
    max_frames: usize,
    patchable: bool,
    io: Option<&IoLayout>,
    registry: &NodeRegistry,
) -> Result<ExecutionPlan, GraphError> {
    compile_with_modulation(
        graph,
        sample_rate,
        max_frames,
        patchable,
        io,
        None,
        registry,
    )
}

/// Compile `graph` with `registry` and an optional [`manifold_core::graph::ModulationConfig`].
pub fn compile_with_modulation(
    graph: &GraphDescription,
    sample_rate: f32,
    max_frames: usize,
    patchable: bool,
    io: Option<&IoLayout>,
    modulation: Option<&manifold_core::graph::ModulationConfig>,
    registry: &NodeRegistry,
) -> Result<ExecutionPlan, GraphError> {
    let registry = resolve(graph, registry)?;
    if let Some(modulation) = modulation.filter(|m| m.is_non_empty()) {
        graph.compile_with_modulation(
            sample_rate,
            max_frames,
            patchable,
            io,
            &registry,
            modulation,
        )
    } else {
        graph.compile_with_registry(sample_rate, max_frames, patchable, io, &registry)
    }
}
