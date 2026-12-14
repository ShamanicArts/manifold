//! One place that answers "what does this node type opt into?" for project
//! parsing, saving, loop state, live edits and hand-off planning.
//!
//! Registry factories are authoritative: third-party nodes and official packs
//! alike declare `CustomNodeFactory::capabilities`. Official `manifold/*` packs
//! are always available to native hosts (registered on demand at preparation),
//! so their declarations resolve even with an empty caller registry. No caller
//! keeps its own list of node type strings.

use manifold_core::custom_node::{NodeCapabilities, NodeRegistry};
use manifold_core::graph::NodeKind;

use crate::packs::official_registry;

/// Capabilities of `type_id` as written in a project document (`"sample-region"`,
/// `"acme/custom-sampler"`, ...). Looks up `type_id`, then `manifold/{type_id}`,
/// in `registry`, then in the official packs. Control-thread only.
pub fn node_capabilities(type_id: &str, registry: &NodeRegistry) -> NodeCapabilities {
    let official = (!type_id.contains('/')).then(|| format!("manifold/{type_id}"));
    [registry, official_registry()]
        .into_iter()
        .find_map(|registry| {
            registry
                .get(type_id)
                .or_else(|| official.as_deref().and_then(|id| registry.get(id)))
        })
        .map_or(NodeCapabilities::NONE, |factory| factory.capabilities())
}

/// Capabilities of a constructed graph node (core kinds declare none).
pub fn kind_capabilities(kind: &NodeKind, registry: &NodeRegistry) -> NodeCapabilities {
    match kind {
        NodeKind::Custom { spec, .. } => node_capabilities(&spec.type_id, registry),
        _ => NodeCapabilities::NONE,
    }
}

/// A capture ring whose take is saved back as the node's PCM asset (a looper's
/// record node), as opposed to an always-on retrospective ring.
pub(crate) fn records_takes(caps: NodeCapabilities) -> bool {
    caps.capture_ring && caps.accepts_pcm_asset
}

/// Ring content (a recorded take or loop layer) that a save writes back into
/// the document as the node's asset.
pub(crate) fn saves_ring_as_asset(caps: NodeCapabilities) -> bool {
    caps.accepts_pcm_asset && (caps.capture_ring || caps.loop_layer)
}

/// Owned runtime state carried across an authored hot-swap by resource
/// identity. Capture rings and loop layers have their own loop-history path.
pub(crate) fn transfers_owned_resource(caps: NodeCapabilities) -> bool {
    caps.transfers_state && !caps.capture_ring && !caps.loop_layer
}
