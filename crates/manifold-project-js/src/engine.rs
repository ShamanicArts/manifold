//! Script engine port for control-thread execution of bundled `manifold/graph`
//! projects. Adapters (`psychoscript_adapter`) implement this trait so the
//! audio host, worker, CLAP, and VST3 layers stay engine-agnostic.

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
    /// restore into a fresh instance between calls. `None` when an engine
    /// adapter cannot save a running controller.
    fn save_session_state(&self) -> Result<Option<Vec<u8>>, ScriptError> {
        Ok(None)
    }

    /// Save the live controller stamped with an explicit build fingerprint
    /// (for example combining the crate fingerprint with a verified external
    /// host build identity).
    fn save_session_state_with_fingerprint(
        &self,
        _build_fingerprint: [u8; 32],
    ) -> Result<Option<Vec<u8>>, ScriptError> {
        Ok(None)
    }
}
