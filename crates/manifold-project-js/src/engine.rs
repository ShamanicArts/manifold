//! Script engine port for control-thread execution of bundled `manifold/graph`
//! projects. Adapters (`quickjs_adapter`, `psychoscript_adapter`) implement this
//! trait so the audio host, worker, CLAP, and VST3 layers stay engine-agnostic.

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use serde_json::Value;

use crate::{HostCommand, ScriptError};

pub trait ScriptEngine {
    fn initial_project(&self) -> &[u8];
    fn registry(&self) -> &Arc<NodeRegistry>;
    fn presentation(&self) -> Result<Value, ScriptError>;
    fn snapshot_project(&self) -> Result<Vec<u8>, ScriptError>;
    fn begin_call(&self, method: &str, arguments: &[Value])
    -> Result<Option<Vec<u8>>, ScriptError>;
    fn take_command(&self) -> Option<HostCommand>;
    fn acknowledge(&self, id: u64, accepted: bool) -> Result<Option<Vec<u8>>, ScriptError>;

    /// The live controller (its closures, counters, PRNG state) as bytes that
    /// restore into a fresh instance between calls. `None` when the engine
    /// cannot save a running controller (QuickJS).
    fn save_session_state(&self) -> Result<Option<Vec<u8>>, ScriptError> {
        Ok(None)
    }
}

/// Shared call-budget classification for interactive vs authoring requests.
#[cfg(feature = "engine-quickjs")]
pub(crate) fn is_authoring_request(method: &str, arguments: &[Value]) -> bool {
    method == "request"
        && arguments.first().is_some_and(|command| {
            let operation = command["operation"].as_str().unwrap_or("");
            operation.starts_with("graph.")
                || operation.starts_with("presentation.")
                || operation.starts_with("component.")
                || matches!(
                    operation,
                    "source.apply"
                        | "project.restore"
                        | "project.undo"
                        | "project.redo"
                        | "parameter.expose"
                        | "file.write"
                        | "file.remove"
                )
        })
}
