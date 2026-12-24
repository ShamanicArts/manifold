//! MIT-clean opt-in hosted plug-in seam for Manifold.
//!
//! [`HostedPluginBackend`] is the port trait; [`HostedPluginNode`] adapts any
//! backend onto the public `manifold-node-v1` [`manifold_node::CustomNode`]
//! contract. [`ClapHostBackend`] is the first adapter, loading CLAP plug-ins
//! through their C ABI without reaching around Manifold's graph boundaries.

pub mod backend;
pub mod clap_host;
pub mod node;

pub use backend::{
    HostedAudioConfig, HostedMainThreadRequests, HostedParamInfo, HostedPluginBackend,
    HostedPluginError, HostedPluginInfo,
};
pub use clap_host::{ClapHostBackend, ClapLibrary};
pub use node::{CMD_FLUSH_MAIN_THREAD, CMD_SNAPSHOT_STATE, HostedPluginFactory, HostedPluginNode};
