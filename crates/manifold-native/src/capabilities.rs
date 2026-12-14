//! One place that answers "what does this node type opt into?" for project
//! parsing, saving, loop state, live edits and hand-off planning.
//!
//! Registry factories are authoritative (third-party nodes and dynamically
//! registered packs declare `CustomNodeFactory::capabilities`). Built-in
//! statically linked kinds fall back to their owning pack's declaration, so no
//! caller has to keep its own list of node type strings.

use manifold_core::custom_node::{NodeCapabilities, NodeRegistry};

/// Capabilities of `type_id` as written in a project document (`"sample-region"`,
/// `"acme/custom-sampler"`, ...). Looks up `type_id`, then `manifold/{type_id}`,
/// in `registry`, then the built-in catalog. Control-thread only.
pub fn node_capabilities(type_id: &str, registry: &NodeRegistry) -> NodeCapabilities {
    if let Some(factory) = registry.get(type_id) {
        return factory.capabilities();
    }
    if !type_id.contains('/') {
        if let Some(factory) = registry.get(&format!("manifold/{type_id}")) {
            return factory.capabilities();
        }
    }
    match type_id {
        // Main is always available to native hosts (registered on demand at
        // preparation), so its declaration is known even with an empty registry.
        "main-voice-bank" | "manifold/main-voice-bank" => {
            manifold_pack_main::MAIN_VOICE_BANK_CAPABILITIES
        }
        _ => manifold_core::node_catalog::builtin_capabilities(type_id),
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
