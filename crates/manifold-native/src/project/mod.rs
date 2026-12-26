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
mod resource_pool;
mod save;

pub use assets::replace_sample_asset;
pub use replacement::TemporalReplacement;
pub use resource_pool::{PooledResource, ResolvedPresetResource, ResourcePool};

/// Preset schema version for legacy v1 parameter-only presets.
pub const PRESET_SCHEMA_VERSION_V1: u32 = 1;
/// **EXPERIMENTAL / UNSTABLE:** Internal prototype schema version for v2 presets.
/// Not a supported cross-runtime preset format; subject to complete redesign.
pub const PRESET_SCHEMA_VERSION_V2: u32 = 2;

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

/// Persisted 2D Voronoi morph site layout entry (`{ id, x, y, presetName }`).
#[derive(Clone, Debug, PartialEq)]
pub struct MorphSiteLayout {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub preset_name: String,
}

impl MorphSiteLayout {
    pub fn new(id: impl Into<String>, x: f32, y: f32, preset_name: impl Into<String>) -> Self {
        let coord = crate::voronoi::VoronoiSiteCoord::new(x, y);
        Self {
            id: id.into(),
            x: coord.x,
            y: coord.y,
            preset_name: preset_name.into(),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("id".to_owned(), Value::String(self.id.clone()));
        obj.insert("x".to_owned(), Value::from(self.x));
        obj.insert("y".to_owned(), Value::from(self.y));
        obj.insert(
            "presetName".to_owned(),
            Value::String(self.preset_name.clone()),
        );
        Value::Object(obj)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectPreset {
    pub name: String,
    pub values: BTreeMap<String, f64>,
    /// Preset schema version (`1` for legacy v1 presets, `2` when V2 fields are present).
    pub schema_version: u32,
    /// Modulation routes owned by this preset.
    pub mod_routes: Vec<ModRouteSpec>,
    /// Explicit discrete switch overrides separated from continuous `values`.
    pub switches: BTreeMap<String, f32>,
    /// Maps `"processorKey"` or `"processorKey#slot"` to a content digest in `resource_pool`.
    pub resources: BTreeMap<String, String>,
    /// Optional 2D Voronoi morph site layout persisted alongside this preset.
    pub morph_sites: Vec<MorphSiteLayout>,
}

impl ProjectPreset {
    /// Create a legacy v1 preset with only continuous/endpoint parameter values.
    pub fn new_v1(name: impl Into<String>, values: BTreeMap<String, f64>) -> Self {
        Self {
            name: name.into(),
            values,
            schema_version: PRESET_SCHEMA_VERSION_V1,
            mod_routes: Vec::new(),
            switches: BTreeMap::new(),
            resources: BTreeMap::new(),
            morph_sites: Vec::new(),
        }
    }

    /// Create a self-contained v2 preset carrying values, discrete switches,
    /// modulation routes, and content-addressed resource pool references.
    pub fn new_v2(
        name: impl Into<String>,
        values: BTreeMap<String, f64>,
        switches: BTreeMap<String, f32>,
        mod_routes: Vec<ModRouteSpec>,
        resources: BTreeMap<String, String>,
    ) -> Self {
        Self {
            name: name.into(),
            values,
            schema_version: PRESET_SCHEMA_VERSION_V2,
            mod_routes,
            switches,
            resources,
            morph_sites: Vec::new(),
        }
    }

    /// Attach a persisted 2D Voronoi morph site layout to this preset (promoting to v2).
    pub fn with_morph_sites(mut self, morph_sites: Vec<MorphSiteLayout>) -> Self {
        if !morph_sites.is_empty() {
            self.schema_version = self.schema_version.max(PRESET_SCHEMA_VERSION_V2);
        }
        self.morph_sites = morph_sites;
        self
    }

    pub fn is_v2(&self) -> bool {
        self.schema_version >= PRESET_SCHEMA_VERSION_V2
    }

    /// Serialize this preset to portable project JSON. Legacy v1 presets omit
    /// empty V2 fields for clean backwards-compatible JSON output.
    pub fn to_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        obj.insert("name".to_owned(), Value::String(self.name.clone()));
        let values_map: serde_json::Map<String, Value> = self
            .values
            .iter()
            .map(|(k, &v)| (k.clone(), Value::from(v)))
            .collect();
        obj.insert("values".to_owned(), Value::Object(values_map));
        let has_v2 = self.schema_version >= PRESET_SCHEMA_VERSION_V2
            || !self.mod_routes.is_empty()
            || !self.switches.is_empty()
            || !self.resources.is_empty()
            || !self.morph_sites.is_empty();
        if has_v2 {
            obj.insert(
                "schemaVersion".to_owned(),
                Value::from(self.schema_version.max(PRESET_SCHEMA_VERSION_V2)),
            );
        }
        if !self.mod_routes.is_empty() {
            obj.insert(
                "modRoutes".to_owned(),
                Value::Array(self.mod_routes.iter().map(mod_route_spec_to_json).collect()),
            );
        }
        if !self.switches.is_empty() {
            let switches_map: serde_json::Map<String, Value> = self
                .switches
                .iter()
                .map(|(k, &v)| (k.clone(), Value::from(v)))
                .collect();
            obj.insert("switches".to_owned(), Value::Object(switches_map));
        }
        if !self.resources.is_empty() {
            let res_map: serde_json::Map<String, Value> = self
                .resources
                .iter()
                .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                .collect();
            obj.insert("resources".to_owned(), Value::Object(res_map));
        }
        if !self.morph_sites.is_empty() {
            obj.insert(
                "morphSites".to_owned(),
                Value::Array(
                    self.morph_sites
                        .iter()
                        .map(MorphSiteLayout::to_json)
                        .collect(),
                ),
            );
        }
        Value::Object(obj)
    }
}

pub(crate) fn mod_route_spec_to_json(spec: &ModRouteSpec) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("slot".to_owned(), Value::from(spec.slot as u64));
    obj.insert("active".to_owned(), Value::from(spec.active));
    obj.insert("bypass".to_owned(), Value::from(spec.bypass));
    obj.insert("bipolar".to_owned(), Value::from(spec.bipolar));
    obj.insert("stereo".to_owned(), Value::from(spec.stereo));
    obj.insert("srcSlot".to_owned(), Value::from(spec.src_slot as u64));
    obj.insert("dstNodeId".to_owned(), Value::from(spec.dst_node));
    obj.insert("dstParamId".to_owned(), Value::from(spec.dst_param));
    obj.insert("amount".to_owned(), Value::from(spec.amount));
    obj.insert("power".to_owned(), Value::from(spec.power));
    obj.insert(
        "scale".to_owned(),
        Value::from(match spec.scale {
            manifold_core::graph::ModScale::Linear => "linear",
            manifold_core::graph::ModScale::Log => "log",
        }),
    );
    obj.insert("min".to_owned(), Value::from(spec.min));
    obj.insert("max".to_owned(), Value::from(spec.max));
    if let Some(aux) = spec.aux_src_slot {
        obj.insert("auxSrcSlot".to_owned(), Value::from(aux as u64));
        obj.insert("auxAmount".to_owned(), Value::from(spec.aux_amount));
    }
    Value::Object(obj)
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
    resource_pool: ResourcePool,
    morph_sites: Vec<MorphSiteLayout>,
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
    endpoints: Vec<ParameterEndpoint>,
    instances: Vec<NamedInstance>,
    presets: Vec<ProjectPreset>,
    preset_mod_routes: BTreeMap<String, Vec<Value>>,
    preset_mod_route_specs: Vec<Option<Vec<ModRouteSpec>>>,
    resource_pool: ResourcePool,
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

    /// Optional document-level 2D Voronoi morph site layout (`"morphSites"`).
    pub fn morph_sites(&self) -> &[MorphSiteLayout] {
        &self.morph_sites
    }

    /// Set or clear the document-level 2D Voronoi morph site layout and sync `document["morphSites"]`.
    pub fn set_morph_sites(&mut self, sites: Vec<MorphSiteLayout>) -> Result<(), ProjectError> {
        validate_morph_site_layouts(&sites)?;
        if let Some(root) = self.document.as_object_mut() {
            if sites.is_empty() {
                root.remove("morphSites");
            } else {
                root.insert(
                    "morphSites".to_owned(),
                    Value::Array(sites.iter().map(MorphSiteLayout::to_json).collect()),
                );
            }
        }
        self.morph_sites = sites;
        Ok(())
    }

    /// Content-addressed deduplicated resource pool attached to this project.
    pub fn resource_pool(&self) -> &ResourcePool {
        &self.resource_pool
    }

    /// Insert a resource into this project's deduplicated [`ResourcePool`] and
    /// sync `document["resourcePool"]`. Identical resources return the same
    /// deterministic digest without duplicating storage.
    pub fn pool_insert(&mut self, resource: PooledResource) -> String {
        let digest = self.resource_pool.insert(resource);
        if let Some(root) = self.document.as_object_mut() {
            root.remove("resource_pool");
            root.insert("resourcePool".to_owned(), self.resource_pool.to_json());
        }
        digest
    }

    /// Insert a resource into the pool using compact base64 f32 encoding in
    /// `document["resourcePool"]`.
    pub fn pool_insert_compact(&mut self, resource: PooledResource) -> String {
        let digest = self.resource_pool.insert(resource);
        if let Some(root) = self.document.as_object_mut() {
            root.remove("resource_pool");
            root.insert(
                "resourcePool".to_owned(),
                self.resource_pool.to_json_compact(),
            );
        }
        digest
    }

    /// Append a validated v1 or v2 preset to this project and sync
    /// `document["presets"]`.
    pub fn add_preset(&mut self, preset: ProjectPreset) -> Result<usize, ProjectError> {
        if preset.name.trim().is_empty()
            || self
                .presets
                .iter()
                .any(|existing| existing.name == preset.name)
        {
            return Err(ProjectError::Invalid("duplicate preset"));
        }
        validate_morph_site_layouts(&preset.morph_sites)?;
        for (binding_key, digest) in &preset.resources {
            if resource_pool::parse_resource_binding_key(binding_key, 0).is_none() {
                return Err(ProjectError::Invalid("preset resource key"));
            }
            if !self.resource_pool.contains(digest) {
                return Err(ProjectError::Invalid("preset resource digest"));
            }
        }
        let preset_json = preset.to_json();
        let has_routes = !preset.mod_routes.is_empty();
        if has_routes {
            let route_vals: Vec<Value> = preset
                .mod_routes
                .iter()
                .map(mod_route_spec_to_json)
                .collect();
            self.preset_mod_routes
                .insert(preset.name.clone(), route_vals);
            self.preset_mod_route_specs
                .push(Some(preset.mod_routes.clone()));
        } else {
            self.preset_mod_route_specs.push(None);
        }
        if let Some(root) = self.document.as_object_mut() {
            let presets = root
                .entry("presets".to_owned())
                .or_insert_with(|| Value::Array(Vec::new()));
            if let Some(arr) = presets.as_array_mut() {
                arr.push(preset_json);
            }
        }
        let index = self.presets.len();
        self.presets.push(preset);
        Ok(index)
    }

    /// Serialize this project's portable JSON document (including `resourcePool`
    /// and any `PresetV2` entries).
    pub fn to_project_json(&self) -> Result<Vec<u8>, ProjectError> {
        serde_json::to_vec(&self.document).map_err(|_| ProjectError::Invalid("JSON"))
    }

    /// Resolve all pooled resources referenced by `presets[preset_index]` to
    /// concrete graph `(node_id, slot, resource)` targets.
    pub fn resolve_preset_resources(&self, preset_index: usize) -> Vec<ResolvedPresetResource> {
        let Some(preset) = self.presets.get(preset_index) else {
            return Vec::new();
        };
        let node_ids: Vec<u32> = self.graph.nodes.iter().map(|n| n.id as u32).collect();
        resolve_preset_resources_inner(preset, &self.resource_pool, &self.instances, &node_ids)
    }

    /// Apply a v1 or v2 preset off the audio thread: restores continuous values,
    /// discrete switches, modulation routes, and pushes any referenced pooled
    /// resources to their target `CustomNode`s via `receive_resource`.
    pub fn apply_preset(&self, preset_index: usize, processor: &mut NativeProcessor) -> bool {
        let Some(preset) = self.presets.get(preset_index) else {
            return false;
        };
        let node_ids: Vec<u32> = self.graph.nodes.iter().map(|n| n.id as u32).collect();
        apply_preset_to_processor(
            preset,
            self.preset_mod_route_specs(preset_index),
            &self.endpoints,
            &self.resource_pool,
            &self.instances,
            &node_ids,
            processor,
        )
    }

    /// Patch a portable project JSON document with `presets[preset_index]`'s
    /// values, switches, modulation routes, and resolved pooled resources into
    /// `nodeResources` while preserving `resourcePool` and `presets`.
    pub fn patch_document_with_preset(&self, document: &mut Value, preset_index: usize) -> bool {
        let Some(preset) = self.presets.get(preset_index) else {
            return false;
        };
        let node_ids: Vec<u32> = self.graph.nodes.iter().map(|n| n.id as u32).collect();
        patch_document_with_preset_inner(
            document,
            preset,
            self.preset_mod_routes_by_index(preset_index),
            &self.endpoints,
            &self.resource_pool,
            &self.instances,
            &node_ids,
        )
    }

    /// Resolve a factory preset's endpoint path values (and discrete V2 switches)
    /// to `(host_slot, normalized)` pairs for CLAP/VST3 preset loading.
    pub fn preset_host_values(
        &self,
        index: usize,
        surface: crate::parameters::HostSurface,
    ) -> Option<Vec<(usize, f64)>> {
        let preset = self.presets.get(index)?;
        let slots = crate::parameters::host_slots(self, surface);
        let mut by_slot: BTreeMap<usize, f64> = BTreeMap::new();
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
                    by_slot.insert(slot, f64::from(norm));
                    break;
                }
            }
        }
        for (path, &physical) in &preset.switches {
            let Some(ep) = self.endpoints.iter().find(|e| e.path == *path) else {
                continue;
            };
            for (&slot, maybe_desc) in &slots {
                if let Some(desc) = maybe_desc
                    && desc.node == u64::from(ep.node)
                    && desc.local_id == ep.id
                    && let Some(norm) = desc.to_normalized(physical)
                {
                    by_slot.insert(slot, f64::from(norm));
                    break;
                }
            }
        }
        Some(by_slot.into_iter().collect())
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

impl PreparedNativeProject {
    pub fn presets(&self) -> &[ProjectPreset] {
        &self.presets
    }

    pub fn resource_pool(&self) -> &ResourcePool {
        &self.resource_pool
    }

    /// Document-level 2D Voronoi morph site layout persisted in this prepared project.
    pub fn morph_sites(&self) -> Vec<MorphSiteLayout> {
        self.document
            .get("morphSites")
            .and_then(|raw| parse::parse_morph_sites(raw).ok())
            .unwrap_or_default()
    }

    pub fn resolve_preset_resources(&self, preset_index: usize) -> Vec<ResolvedPresetResource> {
        let Some(preset) = self.presets.get(preset_index) else {
            return Vec::new();
        };
        let node_ids: Vec<u32> = self.node_identities.iter().map(|n| n.id as u32).collect();
        resolve_preset_resources_inner(preset, &self.resource_pool, &self.instances, &node_ids)
    }

    /// Apply a v1 or v2 preset off the audio thread: updates parameters,
    /// switches, modulation routes, pushes pooled resources via
    /// `receive_resource`, and keeps the saved document synchronized.
    pub fn apply_preset(&mut self, preset_index: usize) -> bool {
        let Some(preset) = self.presets.get(preset_index) else {
            return false;
        };
        let node_ids: Vec<u32> = self.node_identities.iter().map(|n| n.id as u32).collect();
        let mod_specs = self
            .preset_mod_route_specs
            .get(preset_index)
            .and_then(|entry| entry.as_deref());
        if !apply_preset_to_processor(
            preset,
            mod_specs,
            &self.endpoints,
            &self.resource_pool,
            &self.instances,
            &node_ids,
            &mut self.processor,
        ) {
            return false;
        }
        let mod_json = self.preset_mod_routes.get(&preset.name).map(Vec::as_slice);
        patch_document_with_preset_inner(
            &mut self.document,
            preset,
            mod_json,
            &self.endpoints,
            &self.resource_pool,
            &self.instances,
            &node_ids,
        )
    }
}

fn resolve_preset_resources_inner(
    preset: &ProjectPreset,
    pool: &ResourcePool,
    instances: &[NamedInstance],
    node_ids: &[u32],
) -> Vec<ResolvedPresetResource> {
    let mut resolved = Vec::new();
    for (binding_key, digest) in &preset.resources {
        let Some(pooled) = pool.get(digest) else {
            continue;
        };
        let Some((processor_key, slot)) =
            resource_pool::parse_resource_binding_key(binding_key, pooled.slot)
        else {
            continue;
        };
        for node_id in resource_pool::resolve_processor_node_ids(processor_key, instances, node_ids)
        {
            resolved.push(ResolvedPresetResource {
                processor_key: processor_key.to_owned(),
                node_id,
                slot,
                digest: digest.clone(),
                resource: pooled.clone(),
            });
        }
    }
    resolved
}

fn apply_preset_to_processor(
    preset: &ProjectPreset,
    mod_specs: Option<&[ModRouteSpec]>,
    endpoints: &[ParameterEndpoint],
    pool: &ResourcePool,
    instances: &[NamedInstance],
    node_ids: &[u32],
    processor: &mut NativeProcessor,
) -> bool {
    for (path, &physical) in &preset.values {
        let Some(ep) = endpoints.iter().find(|e| e.path == *path) else {
            continue;
        };
        if !processor.has_prepared_node(ep.node.into()) {
            continue;
        }
        if !processor.set_parameter(ep.node.into(), ep.id, physical as f32) {
            return false;
        }
    }
    for (path, &physical) in &preset.switches {
        let Some(ep) = endpoints.iter().find(|e| e.path == *path) else {
            continue;
        };
        if !processor.has_prepared_node(ep.node.into()) {
            continue;
        }
        if !processor.set_parameter(ep.node.into(), ep.id, physical) {
            return false;
        }
    }
    let effective_routes = mod_specs
        .or_else(|| (!preset.mod_routes.is_empty()).then_some(preset.mod_routes.as_slice()));
    if let Some(specs) = effective_routes {
        let cmds: Vec<[f32; 12]> = specs.iter().map(ModRouteSpec::to_command_args).collect();
        processor.replace_modulation_routes(&cmds);
    }
    for res in resolve_preset_resources_inner(preset, pool, instances, node_ids) {
        if !processor.has_prepared_node(res.node_id.into()) {
            continue;
        }
        if !processor.receive_resource(
            res.node_id.into(),
            res.slot,
            res.resource.kind,
            &res.resource.meta,
            &res.resource.data,
        ) {
            return false;
        }
    }
    true
}

fn patch_document_with_preset_inner(
    document: &mut Value,
    preset: &ProjectPreset,
    mod_routes_json: Option<&[Value]>,
    endpoints: &[ParameterEndpoint],
    pool: &ResourcePool,
    instances: &[NamedInstance],
    node_ids: &[u32],
) -> bool {
    if let Some(entries) = document["signal"]["initialParameters"].as_array_mut() {
        let apply_val = |entries: &mut Vec<Value>, path: &str, physical: f64| {
            let Some(ep) = endpoints.iter().find(|e| e.path == path) else {
                return;
            };
            if let Some(entry) = entries
                .iter_mut()
                .find(|entry| entry["nodeId"] == ep.node && entry["id"] == ep.id)
            {
                entry["value"] = Value::from(physical);
            } else {
                entries.push(serde_json::json!({
                    "nodeId": ep.node,
                    "id": ep.id,
                    "value": physical,
                }));
            }
        };
        for (path, &physical) in &preset.values {
            apply_val(entries, path, physical);
        }
        for (path, &physical) in &preset.switches {
            apply_val(entries, path, f64::from(physical));
        }
    }
    if let Some(routes) = mod_routes_json {
        let routes_val = Value::Array(routes.to_vec());
        if let Some(mod_obj) = document
            .get_mut("modulation")
            .and_then(Value::as_object_mut)
        {
            mod_obj.insert("routes".to_owned(), routes_val);
        } else if let Some(root) = document.as_object_mut() {
            root.insert(
                "modulation".to_owned(),
                serde_json::json!({ "sources": [], "routes": routes_val }),
            );
        }
    }
    let resolved = resolve_preset_resources_inner(preset, pool, instances, node_ids);
    if !resolved.is_empty()
        && let Some(root) = document.as_object_mut()
    {
        let resources = root
            .entry("nodeResources".to_owned())
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Some(arr) = resources.as_array_mut() {
            for res in resolved {
                arr.retain(|entry| {
                    !(entry["nodeId"].as_u64() == Some(u64::from(res.node_id))
                        && entry["slot"].as_u64().unwrap_or(0) == u64::from(res.slot))
                });
                arr.push(serde_json::json!({
                    "nodeId": res.node_id,
                    "slot": res.slot,
                    "kind": res.resource.kind,
                    "meta": res.resource.meta,
                    "data": res.resource.data,
                }));
            }
        }
    }
    true
}

pub(crate) fn validate_morph_site_layouts(sites: &[MorphSiteLayout]) -> Result<(), ProjectError> {
    if sites.len() > crate::voronoi::MAX_VORONOI_SITES {
        return Err(ProjectError::Invalid("morphSites count"));
    }
    let mut ids = std::collections::BTreeSet::new();
    for site in sites {
        if site.id.trim().is_empty() || !ids.insert(site.id.as_str()) {
            return Err(ProjectError::Invalid("morphSite id"));
        }
        if !site.x.is_finite()
            || !site.y.is_finite()
            || !(0.0..=1.0).contains(&site.x)
            || !(0.0..=1.0).contains(&site.y)
        {
            return Err(ProjectError::Invalid("morphSite coord"));
        }
        if site.preset_name.trim().is_empty() {
            return Err(ProjectError::Invalid("morphSite presetName"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
