//! One-line entry point to the **Manifold** MIT-licensed audio engine.
//!
//! `manifold-audio` re-exports [`manifold_node`] (the real-time-safe `CustomNode`
//! contract), [`manifold_core`] (the dynamic, preallocated audio graph compiler and
//! core DSP/MIDI/CV kernels), and whichever official DSP packs or host crates you
//! enable via Cargo feature flags.
//!
//! # Feature flags
//!
//! - Default (`all-packs`): enables all 10 official DSP packs (`fx`, `synth`,
//!   `spatial`, `daw`, `compose`, `spectral`, `main`, `sampler`, `looper`, `tape`).
//! - Lean core only: `default-features = false` (links zero pack crates).
//! - Pick individual packs: `default-features = false, features = ["fx", "spatial"]`.
//! - Optional host / DAW substrate crates: `faust`, `native`, `stream`, `io`,
//!   `host-clap`, `daw-substrate`, `services`, `project-js`, `plugin-host`,
//!   `ui`, `ui-app`, `native-gui`, `editor`, `clap`, `vst3`, `auv3`, or `full`.
//!
//! # Quick start
//!
//! ```rust
//! use manifold_audio::{Connection, GraphDescription, NodeKind, NodeSpec};
//!
//! let registry = manifold_audio::registry().expect("register enabled packs");
//! let graph = GraphDescription {
//!     nodes: vec![
//!         NodeSpec {
//!             id: 1,
//!             kind: NodeKind::Oscillator {
//!                 waveform: 0,
//!                 frequency: 220.0,
//!                 amplitude: 0.25,
//!             },
//!         },
//!         NodeSpec {
//!             id: 2,
//!             kind: NodeKind::Output,
//!         },
//!     ],
//!     connections: vec![Connection {
//!         from: 1,
//!         output_port: 0,
//!         to: 2,
//!         input_port: 0,
//!     }],
//! };
//!
//! let mut plan = graph
//!     .compile_with_registry(48_000.0, 128, false, None, &registry)
//!     .expect("compile graph");
//! let silence = [0.0f32; 128];
//! let mut left = [0.0f32; 128];
//! let mut right = [0.0f32; 128];
//! plan.process([&silence, &silence], [&mut left, &mut right]);
//! ```

pub use manifold_core as core;
pub use manifold_node as node;

pub use manifold_core::events::{EventError, EventKind, TimedEvent};
pub use manifold_core::graph::{
    AudioWorkerPool, Connection, DagRunScratch, ExecutionPlan, GraphDescription, NodeKind, NodeSpec,
};
pub use manifold_node::custom_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomProcessCtx,
    NodeCapabilities, NodeRegistry,
};
pub use manifold_node::{
    BarBeatPosition, GraphError, MeterPoint, NodeId, SignalKind, TempoCurve, TempoMap,
    TempoMapError, TempoPoint, TransportSpan, TransportState, timeline,
};

/// Official Manifold DSP packs enabled through Cargo features.
pub mod packs {
    #[cfg(feature = "fx")]
    pub use manifold_pack_fx as fx;

    #[cfg(feature = "synth")]
    pub use manifold_pack_synth as synth;

    #[cfg(feature = "spatial")]
    pub use manifold_pack_spatial as spatial;

    #[cfg(feature = "daw")]
    pub use manifold_pack_daw as daw;

    #[cfg(feature = "compose")]
    pub use manifold_pack_compose as compose;

    #[cfg(feature = "spectral")]
    pub use manifold_pack_spectral as spectral;

    #[cfg(feature = "main")]
    pub use manifold_pack_main as main;

    #[cfg(feature = "sampler")]
    pub use manifold_pack_sampler as sampler;

    #[cfg(feature = "looper")]
    pub use manifold_pack_looper as looper;

    #[cfg(feature = "tape")]
    pub use manifold_pack_tape as tape;

    #[cfg(feature = "neural")]
    pub use manifold_pack_neural as neural;
}

#[cfg(feature = "neural-rt")]
pub use manifold_neural_rt as neural_rt;

#[cfg(feature = "neural-gen")]
pub use manifold_neural_gen as neural_gen;

#[cfg(feature = "drumform")]
pub use manifold_drumform as drumform;

#[cfg(feature = "faust")]
pub use manifold_faust as faust;

#[cfg(feature = "ydsp")]
pub use manifold_ydsp as ydsp;

#[cfg(feature = "native")]
pub use manifold_native as native;

#[cfg(feature = "stream")]
pub use manifold_stream as stream;

#[cfg(feature = "io")]
pub use manifold_io as io;

#[cfg(feature = "host-clap")]
pub use manifold_host_clap as host_clap;

#[cfg(feature = "services")]
pub use manifold_services as services;

#[cfg(feature = "project-js")]
pub use manifold_project_js as project_js;

#[cfg(feature = "plugin-host")]
pub use manifold_plugin_host as plugin_host;

#[cfg(feature = "ui")]
pub use manifold_ui as ui;

#[cfg(feature = "native-gui")]
pub use manifold_native_gui as native_gui;

#[cfg(feature = "editor")]
pub use manifold_editor as editor;

#[cfg(feature = "clap")]
pub use manifold_clap as clap;

#[cfg(feature = "vst3")]
pub use manifold_vst3 as vst3;

#[cfg(feature = "auv3")]
pub use manifold_auv3 as auv3;

/// Register every official DSP pack enabled by this crate's Cargo features into `registry`.
#[allow(unused_variables)]
pub fn register_enabled_packs(registry: &mut NodeRegistry) -> Result<(), GraphError> {
    #[cfg(feature = "fx")]
    manifold_pack_fx::pack::register_all(registry)?;
    #[cfg(feature = "synth")]
    manifold_pack_synth::pack::register_all(registry)?;
    #[cfg(feature = "spatial")]
    manifold_pack_spatial::pack::register_all(registry)?;
    #[cfg(feature = "daw")]
    manifold_pack_daw::pack::register_all(registry)?;
    #[cfg(feature = "compose")]
    manifold_pack_compose::pack::register_all(registry)?;
    #[cfg(feature = "spectral")]
    manifold_pack_spectral::pack::register_all(registry)?;
    #[cfg(feature = "sampler")]
    manifold_pack_sampler::pack::register_all(registry)?;
    #[cfg(feature = "looper")]
    manifold_pack_looper::pack::register_all(registry)?;
    #[cfg(feature = "main")]
    manifold_pack_main::register_all(registry)?;
    #[cfg(feature = "tape")]
    manifold_pack_tape::register_all(registry)?;
    #[cfg(feature = "neural")]
    manifold_pack_neural::pack::register_all(registry)?;
    #[cfg(feature = "ydsp-jit")]
    manifold_ydsp::register_official(registry)?;
    Ok(())
}

/// Build a fresh [`NodeRegistry`] populated with every official DSP pack enabled by Cargo features.
pub fn registry() -> Result<NodeRegistry, GraphError> {
    let mut registry = NodeRegistry::new();
    register_enabled_packs(&mut registry)?;
    Ok(registry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_populates_enabled_packs_and_compiles_graph() {
        let registry = registry().expect("register enabled packs");
        let graph = GraphDescription {
            nodes: vec![
                NodeSpec {
                    id: 1,
                    kind: NodeKind::Oscillator {
                        waveform: 0,
                        frequency: 220.0,
                        amplitude: 0.25,
                    },
                },
                NodeSpec {
                    id: 2,
                    kind: NodeKind::Output,
                },
            ],
            connections: vec![Connection {
                from: 1,
                output_port: 0,
                to: 2,
                input_port: 0,
            }],
        };

        let mut plan = graph
            .compile_with_registry(48_000.0, 128, false, None, &registry)
            .expect("compile graph");
        let silence = [0.0f32; 128];
        let mut left = [0.0f32; 128];
        let mut right = [0.0f32; 128];
        plan.process([&silence, &silence], [&mut left, &mut right]);

        let peak = left.iter().fold(0.0f32, |acc, s| acc.max(s.abs()));
        assert!(
            peak > 0.05,
            "expected non-silent oscillator output, got {peak}"
        );

        #[cfg(feature = "fx")]
        assert!(registry.contains("manifold/chorus"));
        #[cfg(feature = "spatial")]
        assert!(registry.contains("manifold/foa-encoder"));
        #[cfg(feature = "daw")]
        assert!(registry.contains("manifold/channel-strip"));
    }
}
