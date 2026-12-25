//! A deliberately bounded native reader for the browser graph project bundle.
//! JSON and PCM decoding happen before the processor reaches an audio callback.
//!
//! `mod.rs` owns the project types and read accessors; parsing, preparation,
//! live edits, loop-state, asset embedding, state handoff, replacement and
//! save each live in their own submodule.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use manifold_core::custom_node::NodeRegistry;
use manifold_core::graph::{GraphDescription, ModRouteSpec, ModulationConfig};
use manifold_core::io::IoLayout;
use manifold_node::protocol::partials::PartialSet;
use serde_json::Value;

use crate::parameters::{HostBinding, HostParameter};
use crate::{NativeError, NativeProcessor};

mod assets;
mod handoff;
mod live_edit;
mod loop_state;
mod parse;
mod prepare;
mod replacement;
mod save;

pub use assets::replace_sample_asset;
pub use replacement::TemporalReplacement;

#[derive(Debug, PartialEq, Eq)]
pub enum ProjectError {
    Invalid(&'static str),
    UnsupportedNode(String),
    Prepare(NativeError),
}

#[derive(Debug)]
struct Parameter {
    node: u32,
    id: u32,
    value: f32,
}

/// Stable project path bound to one numeric graph parameter. Metadata lives in
/// the portable document; audio hosts resolve it on their control thread.
#[derive(Clone, Debug, PartialEq)]
pub struct ParameterEndpoint {
    pub path: String,
    pub node: u32,
    pub id: u32,
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectControl {
    pub path: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub value: f64,
    pub discrete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedInstance {
    pub path: String,
    pub node: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectPreset {
    pub name: String,
    pub values: BTreeMap<String, f64>,
}

#[derive(Debug)]
struct Asset {
    node: u32,
    rate: f32,
    stereo: Vec<f32>,
}

struct Target {
    node: u32,
    index: u32,
    partials: PartialSet,
}

#[cfg_attr(not(feature = "pack-spectral"), allow(dead_code))]
struct TemporalRecipe {
    node: u32,
    speed: f32,
    smooth: f32,
    contrast: f32,
    recipe: [f32; 11],
}

#[derive(Clone, Debug)]
struct GenericNodeResource {
    node: u32,
    slot: u32,
    kind: u32,
    meta: Vec<f32>,
    data: Vec<f32>,
}

/// A parsed v1 graph project; unsupported nodes fail explicitly.
pub struct NativeProject {
    document: Value,
    registry: Arc<NodeRegistry>,
    graph: GraphDescription,
    io: Option<IoLayout>,
    parameters: Vec<Parameter>,
    endpoints: Vec<ParameterEndpoint>,
    controls: Vec<ProjectControl>,
    instances: Vec<NamedInstance>,
    presets: Vec<ProjectPreset>,
    host_parameters: Vec<HostParameter>,
    host_bindings: Vec<HostBinding>,
    assets: Vec<Asset>,
    sample_bindings: Vec<(u32, u32)>,
    targets: Vec<Target>,
    temporal: Vec<TemporalRecipe>,
    node_resources: Vec<GenericNodeResource>,
    modulation: Option<ModulationConfig>,
    preset_mod_routes: BTreeMap<String, Vec<Value>>,
    preset_mod_route_specs: Vec<Option<Vec<ModRouteSpec>>>,
}

/// Keep the portable project beside its prepared processor for host state saves.
/// Saving is a control-thread operation after the host has synchronized processing.
pub struct PreparedNativeProject {
    pub processor: NativeProcessor,
    document: Value,
    registry: Arc<NodeRegistry>,
    node_identities: Vec<PreparedNodeIdentity>,
    inherited_parameters: Vec<InheritedParameter>,
    loop_history: Vec<LoopHistory>,
    resource_history: Vec<(u64, u64)>,
    authored_history: bool,
    sample_rate: f32,
    loop_specs: Vec<(u32, usize)>,
    capture_capacity: usize,
    decoded_asset_bytes: usize,
}

struct InheritedParameter {
    source_index: usize,
    source_node: u64,
    id: u32,
    target_node: u64,
}

struct LoopHistory {
    target_node: u64,
    source_node: u64,
    parameters: [f32; 7],
    inherit: [bool; 7],
    transferred: bool,
}

struct PreparedNodeIdentity {
    id: u64,
    kind: String,
    path: Option<String>,
}

/// A route validated against the prepared graph topology, with a
/// portable project document to commit after the audio block accepts it.
pub struct StagedRoute {
    pub document: Vec<u8>,
    pub to: u32,
    pub input_port: usize,
    pub source: Option<(u32, usize)>,
}

/// Shared registry for projects that use only built-in nodes.
pub(crate) fn empty_registry() -> &'static Arc<NodeRegistry> {
    static EMPTY: OnceLock<Arc<NodeRegistry>> = OnceLock::new();
    EMPTY.get_or_init(|| Arc::new(NodeRegistry::new()))
}

impl NativeProject {
    /// Custom node factories this project was parsed with.
    pub fn registry(&self) -> &Arc<NodeRegistry> {
        &self.registry
    }

    pub fn io_layout(&self) -> Option<&IoLayout> {
        self.io.as_ref()
    }

    pub fn modulation(&self) -> Option<&ModulationConfig> {
        self.modulation.as_ref()
    }

    pub fn preset_mod_routes(&self, name: &str) -> Option<&[Value]> {
        self.preset_mod_routes.get(name).map(Vec::as_slice)
    }

    pub fn preset_mod_routes_by_index(&self, index: usize) -> Option<&[Value]> {
        let preset = self.presets.get(index)?;
        self.preset_mod_routes.get(&preset.name).map(Vec::as_slice)
    }

    pub fn preset_mod_route_specs(&self, index: usize) -> Option<&[ModRouteSpec]> {
        self.preset_mod_route_specs
            .get(index)
            .and_then(|entry| entry.as_deref())
    }

    pub(crate) fn static_voice_owners(&self) -> std::collections::HashMap<u64, (u64, usize)> {
        crate::poly_params::compute_static_voice_owners(&self.graph, &self.registry)
    }

    /// Whether `parameter` targets `poly()` per-voice lane node(s) in this project.
    pub fn host_parameter_is_poly(&self, parameter: HostParameter) -> bool {
        let voice_owners = self.static_voice_owners();
        crate::poly_params::is_poly_host_parameter(&self.graph, &voice_owners, parameter)
    }

    pub(crate) fn host_parameter_display_with_owners(
        &self,
        slot: usize,
        parameter: Option<HostParameter>,
        voice_owners: &std::collections::HashMap<u64, (u64, usize)>,
    ) -> crate::parameters::HostParameterDisplay {
        let endpoint = parameter.and_then(|p| {
            self.endpoints
                .iter()
                .find(|endpoint| u64::from(endpoint.node) == p.node && endpoint.id == p.local_id)
        });
        let view = endpoint.and_then(|endpoint| {
            self.document["liveAuthoring"]["view"]
                .as_array()
                .and_then(|view| view.iter().find(|item| item["path"] == endpoint.path))
        });
        let reserved = self.document["hostAssignments"]
            .as_array()
            .and_then(|assignments| {
                assignments
                    .iter()
                    .find(|entry| entry["slot"].as_u64() == Some(slot as u64))
            })
            .and_then(|entry| entry["path"].as_str());
        let path = endpoint
            .map(|e| e.path.as_str())
            .or(reserved)
            .unwrap_or("")
            .trim_start_matches('/');
        let (module, leaf) = path.rsplit_once('/').unwrap_or(("", path));
        let name = view
            .and_then(|v| v["label"].as_str())
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if leaf.is_empty() {
                    format!("Automation {}", slot + 1)
                } else {
                    leaf.replace(['-', '_'], " ")
                }
            });
        let unit = view
            .and_then(|v| v["unit"].as_str())
            .unwrap_or("")
            .to_owned();
        let choices = view
            .and_then(|v| v["choices"].as_array())
            .map(|choices| {
                choices
                    .iter()
                    .enumerate()
                    .filter_map(|(index, choice)| {
                        Some((
                            view.and_then(|v| v["choiceValues"][index].as_f64())
                                .unwrap_or(index as f64),
                            choice.as_str()?.to_owned(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let default_value = endpoint
            .map(|e| e.default as f32)
            .or_else(|| parameter.map(|p| p.initial))
            .unwrap_or(0.);
        let poly = parameter.is_some_and(|p| {
            crate::poly_params::is_poly_host_parameter(&self.graph, voice_owners, p)
        });
        crate::parameters::HostParameterDisplay {
            name,
            module: module.to_owned(),
            unit,
            parameter,
            default_value,
            choices,
            poly,
        }
    }

    pub fn host_parameters(&self) -> &[HostParameter] {
        &self.host_parameters
    }

    pub fn parameter_endpoints(&self) -> &[ParameterEndpoint] {
        &self.endpoints
    }

    pub fn endpoint(&self, path: &str) -> Option<&ParameterEndpoint> {
        self.endpoints.iter().find(|endpoint| endpoint.path == path)
    }

    pub fn controls(&self) -> &[ProjectControl] {
        &self.controls
    }

    pub fn instances(&self) -> &[NamedInstance] {
        &self.instances
    }

    pub fn presets(&self) -> &[ProjectPreset] {
        &self.presets
    }

    /// Resolve a factory preset's endpoint path values to `(host_slot, normalized)`
    /// pairs for CLAP/VST3 preset loading.
    pub fn preset_host_values(
        &self,
        index: usize,
        surface: crate::parameters::HostSurface,
    ) -> Option<Vec<(usize, f64)>> {
        let preset = self.presets.get(index)?;
        let slots = crate::parameters::host_slots(self, surface);
        let mut edits = Vec::with_capacity(preset.values.len());
        for (path, &physical) in &preset.values {
            let Some(ep) = self.endpoints.iter().find(|e| e.path == *path) else {
                continue;
            };
            for (&slot, maybe_desc) in &slots {
                if let Some(desc) = maybe_desc
                    && desc.node == u64::from(ep.node)
                    && desc.local_id == ep.id
                    && let Some(norm) = desc.to_normalized(physical as f32)
                {
                    edits.push((slot, f64::from(norm)));
                    break;
                }
            }
        }
        Some(edits)
    }

    pub fn instance(&self, path: &str) -> Option<&NamedInstance> {
        self.instances.iter().find(|instance| instance.path == path)
    }

    pub fn control(&self, path: &str) -> Option<&ProjectControl> {
        self.controls.iter().find(|control| control.path == path)
    }

    pub fn endpoint_host_slot(&self, path: &str) -> Option<u32> {
        let endpoint = self.endpoint(path)?;
        let target = crate::parameters::graph_parameter_id(endpoint.node, endpoint.id);
        self.host_bindings
            .iter()
            .find(|binding| binding.graph_parameter == target)
            .map(|binding| binding.slot)
    }

    pub fn host_bindings(&self) -> &[HostBinding] {
        &self.host_bindings
    }
}

#[cfg(test)]
mod tests;
