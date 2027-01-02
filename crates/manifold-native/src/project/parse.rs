//! JSON/schema parsing and validation of graph projects and FX modules.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use manifold_core::custom_node::{
    CustomNodeConfig, CustomNodeSpec, NodeCapabilities, NodeRegistry,
};

use crate::capabilities::node_capabilities;
use manifold_core::graph::{
    Connection, GraphDescription, MAX_MOD_ROUTES, MAX_MOD_SOURCE_LANES, MAX_MOD_SOURCES,
    ModReduction, ModRouteSpec, ModScale, ModSourceSpec, ModulationConfig, NodeKind, NodeSpec,
};
use manifold_core::io::IoLayout;
use manifold_core::node_catalog::workspace_type;
use manifold_core::parameter_catalog::workspace_parameter;
use manifold_node::protocol::partials::{MAX_TEMPORAL_FRAMES, Partial, PartialSet};
use serde_json::Value;

use crate::parameters::{HOST_SLOT_BASE, HostBinding, HostParameter};

use super::*;

fn object<'a>(
    value: &'a Value,
    keys: &[&str],
    optional: &[&str],
) -> Result<&'a serde_json::Map<String, Value>, ProjectError> {
    let map = value.as_object().ok_or(ProjectError::Invalid("object"))?;
    if map
        .keys()
        .any(|key| !keys.contains(&key.as_str()) && !optional.contains(&key.as_str()))
        || keys.iter().any(|key| !map.contains_key(*key))
    {
        return Err(ProjectError::Invalid("keys"));
    }
    Ok(map)
}

fn uint(value: &Value, maximum: u64) -> Result<u32, ProjectError> {
    let value = value.as_u64().ok_or(ProjectError::Invalid("integer"))?;
    if value > maximum {
        return Err(ProjectError::Invalid("integer range"));
    }
    Ok(value as u32)
}

fn float(value: &Value, min: f32, max: f32) -> Result<f32, ProjectError> {
    let value = value.as_f64().ok_or(ProjectError::Invalid("number"))?;
    if !value.is_finite() || value.abs() > f32::MAX as f64 {
        return Err(ProjectError::Invalid("number range"));
    }
    let narrowed = value as f32;
    if !narrowed.is_finite() || narrowed < min || narrowed > max {
        return Err(ProjectError::Invalid("number range"));
    }
    Ok(narrowed)
}

fn required<'a>(map: &'a serde_json::Map<String, Value>, key: &str) -> &'a Value {
    // Callers first checked required keys with `object`.
    &map[key]
}

fn parameter_range(kind: &str, id: u32) -> Option<(f32, f32, bool)> {
    workspace_parameter(kind, id).map(|spec| (spec.min as f32, spec.max as f32, spec.discrete))
}

/// Custom nodes (official `manifold/*` packs and third-party nodes alike) own
/// their parameter contract through `CustomNodeSpec`; only core kinds consult
/// `manifold-core::parameter_catalog`.
fn configured_parameter_range(kind: &str, node: &NodeKind, id: u32) -> Option<(f32, f32, bool)> {
    if let NodeKind::Custom { spec, .. } = node {
        return spec
            .parameter_by_id(id)
            .map(|param| (param.min, param.max, param.discrete));
    }
    if kind == "mixer" {
        let NodeKind::Mixer { inputs, .. } = node else {
            return None;
        };
        return manifold_core::parameter_catalog::mixer_parameter(*inputs, id)
            .map(|spec| (spec.min as f32, spec.max as f32, spec.discrete));
    }
    parameter_range(kind, id)
}

struct ParameterBounds {
    min: f64,
    max: f64,
    discrete: bool,
}

fn endpoint_parameter(
    kind: &str,
    graph: &GraphDescription,
    node: u32,
    id: u32,
) -> Option<ParameterBounds> {
    let constructed = graph
        .nodes
        .iter()
        .find(|entry| entry.id == u64::from(node))?;
    if let NodeKind::Custom { spec, .. } = &constructed.kind {
        return spec.parameter_by_id(id).map(|param| ParameterBounds {
            min: manifold_core::custom_node::decimal_f64(param.min),
            max: manifold_core::custom_node::decimal_f64(param.max),
            discrete: param.discrete,
        });
    }
    workspace_parameter(kind, id).map(|spec| ParameterBounds {
        min: spec.min,
        max: spec.max,
        discrete: spec.discrete,
    })
}

/// Resolve a non-catalog node `type` through the registry:
/// `{ "id", "type", "config"?, "customSpec"? }`.
fn custom_node_kind(
    node: &Value,
    kind: &str,
    registry: &NodeRegistry,
) -> Result<NodeKind, ProjectError> {
    let factory = registry
        .get(kind)
        .ok_or_else(|| ProjectError::UnsupportedNode(kind.to_owned()))?;
    let entry = object(node, &["id", "type"], &["config", "customSpec"])?;
    let spec = factory.spec();
    if let Some(embedded) = entry.get("customSpec") {
        let embedded = CustomNodeSpec::from_json(embedded)
            .map_err(|_| ProjectError::Invalid("custom node spec"))?;
        if !spec.ports_match(&embedded) {
            return Err(ProjectError::Invalid("custom node spec"));
        }
    }
    let config = entry
        .get("config")
        .map(CustomNodeConfig::from_json)
        .transpose()
        .map_err(|_| ProjectError::Invalid("custom node config"))?
        .unwrap_or_default();
    Ok(NodeKind::Custom {
        spec: Arc::new(spec.clone()),
        config,
    })
}

impl NativeProject {
    /// Parse a project whose nodes are all built-in catalog types.
    pub fn parse(json: &[u8]) -> Result<Self, ProjectError> {
        Self::parse_with_registry(json, super::empty_registry())
    }

    /// Parse a project that may contain custom nodes. A node `type` outside
    /// the built-in catalog resolves through `registry`; its optional numeric
    /// `config` object is passed to the factory and an optional embedded
    /// `customSpec` must match the registered ports. The registry stays with
    /// the project, its prepared form and every control-thread re-parse.
    pub fn parse_with_registry(
        json: &[u8],
        registry: &Arc<NodeRegistry>,
    ) -> Result<Self, ProjectError> {
        let mut root: Value =
            serde_json::from_slice(json).map_err(|_| ProjectError::Invalid("JSON"))?;
        let doc = object(
            &root,
            &["format", "schemaVersion", "projectId", "signal"],
            &[
                "assets",
                "sampleBindings",
                "targets",
                "temporal",
                "hostBindings",
                "hostAssignments",
                "endpoints",
                "controls",
                "instances",
                "presets",
                "liveAuthoring",
                "stateVersion",
                "nodeResources",
                "resourcePool",
                "resource_pool",
                "modulation",
                "morphSites",
                "morphEditorMeta",
            ],
        )?;
        let morph_sites = match doc.get("morphSites") {
            Some(raw_sites) => parse_morph_sites(raw_sites)?,
            None => Vec::new(),
        };
        if let Some(sv) = doc.get("stateVersion") {
            let version = sv.as_u64().ok_or(ProjectError::Invalid("stateVersion"))?;
            if version == 0 || version > 1 {
                return Err(ProjectError::Invalid("unsupported newer stateVersion"));
            }
        }
        if doc.contains_key("resourcePool") && doc.contains_key("resource_pool") {
            return Err(ProjectError::Invalid("duplicate resourcePool"));
        }
        let resource_pool = match doc.get("resourcePool").or_else(|| doc.get("resource_pool")) {
            Some(raw_pool) => super::ResourcePool::from_json(raw_pool)?,
            None => super::ResourcePool::new(),
        };
        let mut parsed_presets = Vec::new();
        let mut preset_mod_routes = BTreeMap::new();
        if let Some(raw_presets) = doc.get("presets") {
            let presets = raw_presets
                .as_array()
                .ok_or(ProjectError::Invalid("presets"))?;
            let mut names = BTreeSet::new();
            for entry in presets {
                let entry = object(
                    entry,
                    &["name", "values"],
                    &[
                        "modRoutes",
                        "schemaVersion",
                        "schema_version",
                        "switches",
                        "resources",
                        "morphSites",
                        "sites",
                    ],
                )?;
                let name = required(entry, "name")
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or(ProjectError::Invalid("preset name"))?;
                if !names.insert(name.to_owned()) {
                    return Err(ProjectError::Invalid("duplicate preset"));
                }
                let values = required(entry, "values")
                    .as_object()
                    .ok_or(ProjectError::Invalid("preset values"))?;
                let mut map = BTreeMap::new();
                for (path, value) in values {
                    let Some(num) = value.as_f64().filter(|v| v.is_finite()) else {
                        return Err(ProjectError::Invalid("preset value"));
                    };
                    if !path.starts_with('/') {
                        return Err(ProjectError::Invalid("preset value"));
                    }
                    map.insert(path.clone(), num);
                }
                if entry.contains_key("schemaVersion") && entry.contains_key("schema_version") {
                    return Err(ProjectError::Invalid("preset schemaVersion"));
                }
                let explicit_version = match entry
                    .get("schemaVersion")
                    .or_else(|| entry.get("schema_version"))
                {
                    Some(v) => {
                        let ver = uint(v, 2)?;
                        if ver == 0 {
                            return Err(ProjectError::Invalid("preset schemaVersion"));
                        }
                        Some(ver)
                    }
                    None => None,
                };
                let mut switches = BTreeMap::new();
                if let Some(raw_switches) = entry.get("switches") {
                    let switch_map = raw_switches
                        .as_object()
                        .ok_or(ProjectError::Invalid("preset switches"))?;
                    for (path, value) in switch_map {
                        if !path.starts_with('/') {
                            return Err(ProjectError::Invalid("preset switch path"));
                        }
                        let num = float(value, -f32::MAX, f32::MAX)?;
                        switches.insert(path.clone(), num);
                    }
                }
                let mut resources = BTreeMap::new();
                if let Some(raw_resources) = entry.get("resources") {
                    let res_map = raw_resources
                        .as_object()
                        .ok_or(ProjectError::Invalid("preset resources"))?;
                    for (binding_key, digest_val) in res_map {
                        if super::resource_pool::parse_resource_binding_key(binding_key, 0)
                            .is_none()
                        {
                            return Err(ProjectError::Invalid("preset resource key"));
                        }
                        let digest = digest_val
                            .as_str()
                            .filter(|s| !s.trim().is_empty())
                            .ok_or(ProjectError::Invalid("preset resource digest"))?;
                        if !resource_pool.contains(digest) {
                            return Err(ProjectError::Invalid("preset resource digest"));
                        }
                        resources.insert(binding_key.clone(), digest.to_owned());
                    }
                }
                let has_mod_routes = if let Some(raw_routes) = entry.get("modRoutes") {
                    let routes = raw_routes
                        .as_array()
                        .ok_or(ProjectError::Invalid("preset modRoutes"))?;
                    preset_mod_routes.insert(name.to_owned(), routes.clone());
                    true
                } else {
                    false
                };
                if entry.contains_key("morphSites") && entry.contains_key("sites") {
                    return Err(ProjectError::Invalid("preset morphSites"));
                }
                let preset_morph_sites =
                    match entry.get("morphSites").or_else(|| entry.get("sites")) {
                        Some(raw_sites) => parse_morph_sites(raw_sites)?,
                        None => Vec::new(),
                    };
                let has_v2_fields = has_mod_routes
                    || !switches.is_empty()
                    || !resources.is_empty()
                    || !preset_morph_sites.is_empty();
                let schema_version = explicit_version.unwrap_or(if has_v2_fields {
                    super::PRESET_SCHEMA_VERSION_V2
                } else {
                    super::PRESET_SCHEMA_VERSION_V1
                });
                parsed_presets.push(super::ProjectPreset {
                    name: name.to_owned(),
                    values: map,
                    schema_version,
                    mod_routes: Vec::new(),
                    switches,
                    resources,
                    morph_sites: preset_morph_sites,
                });
            }
        }
        if let Some(metadata) = doc.get("liveAuthoring") {
            let authoring = object(
                metadata,
                &["format", "version", "source", "view"],
                &[
                    "eventState",
                    "eventStateSchema",
                    "network",
                    "files",
                    "composition",
                ],
            )?;
            // Opaque authoring metadata to the DSP host. The shared authoring
            // runtime validates definitions, module closure and typed links;
            // native audio validates the versioned container without authoring quotas.
            if let Some(composition) = authoring.get("composition") {
                let fields = object(
                    composition,
                    &["version", "definitions", "nodes", "connections"],
                    &["groups"],
                )?;
                if let Some(groups) = fields.get("groups")
                    && !groups.is_array()
                {
                    return Err(ProjectError::Invalid("composition groups"));
                }
                if !matches!(required(fields, "version").as_u64(), Some(1..=4)) {
                    return Err(ProjectError::Invalid("composition version"));
                }
                for key in ["definitions", "nodes", "connections"] {
                    if !required(fields, key).is_array() {
                        return Err(ProjectError::Invalid("composition arrays"));
                    }
                }
            }
            if let Some(files) = authoring.get("files") {
                let entries = files
                    .as_array()
                    .ok_or(ProjectError::Invalid("project files"))?;
                let mut paths = std::collections::HashSet::new();
                for file in entries {
                    let file = object(file, &["path", "mediaType", "encoding", "content"], &[])?;
                    let path = required(file, "path")
                        .as_str()
                        .ok_or(ProjectError::Invalid("project file path"))?;
                    let segments: Vec<_> =
                        path.strip_prefix('/').unwrap_or("").split('/').collect();
                    if matches!(
                        path,
                        "/project.mjs" | "/presentation.mjs" | "/composition.json"
                    ) || !paths.insert(path)
                        || segments.iter().any(|segment| {
                            segment.is_empty()
                                || segment == &"."
                                || segment == &".."
                                || segment.starts_with('.')
                                || segment.ends_with('.')
                                || !segment.bytes().all(|b| {
                                    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
                                })
                        })
                    {
                        return Err(ProjectError::Invalid("project file path"));
                    }
                    let extension = path.rsplit('.').next().unwrap_or("");
                    let (mime, binary) = match extension {
                        "mjs" | "js" => ("text/javascript", false),
                        "ts" => ("text/typescript", false),
                        "json" => ("application/json", false),
                        "css" => ("text/css", false),
                        "txt" => ("text/plain", false),
                        "svg" => ("image/svg+xml", false),
                        "png" => ("image/png", true),
                        "jpg" | "jpeg" => ("image/jpeg", true),
                        "webp" => ("image/webp", true),
                        "gif" => ("image/gif", true),
                        _ => return Err(ProjectError::Invalid("project file type")),
                    };
                    if required(file, "mediaType") != mime
                        || required(file, "encoding") != if binary { "base64" } else { "utf8" }
                    {
                        return Err(ProjectError::Invalid("project file encoding"));
                    }
                    let content = required(file, "content")
                        .as_str()
                        .ok_or(ProjectError::Invalid("project file content"))?;
                    if binary {
                        STANDARD
                            .decode(content)
                            .map_err(|_| ProjectError::Invalid("project file encoding"))?;
                    }
                }
            }
            if let Some(network) = authoring.get("network") {
                let settings = object(network, &[], &["tcp", "udp", "osc", "oscQuery", "link"])?;
                for key in ["tcp", "udp", "osc", "oscQuery"] {
                    if settings
                        .get(key)
                        .is_some_and(|v| !v.as_str().is_some_and(|s| s.len() <= 128))
                    {
                        return Err(ProjectError::Invalid("network address"));
                    }
                }
                if let Some(link) = settings.get("link") {
                    let link = object(
                        link,
                        &[],
                        &[
                            "enabled",
                            "tempoSync",
                            "startStopSync",
                            "playing",
                            "tempo",
                            "quantum",
                        ],
                    )?;
                    for key in ["enabled", "tempoSync", "startStopSync", "playing"] {
                        if link.get(key).is_some_and(|v| !v.is_boolean()) {
                            return Err(ProjectError::Invalid("Link setting"));
                        }
                    }
                    for (key, min, max) in [("tempo", 20.0, 300.0), ("quantum", 0.25, 64.0)] {
                        if link.get(key).is_some_and(|v| {
                            !v.as_f64()
                                .is_some_and(|v| v.is_finite() && v >= min && v <= max)
                        }) {
                            return Err(ProjectError::Invalid("Link setting"));
                        }
                    }
                }
            }
            if required(authoring, "format") != "manifold.live-project"
                || required(authoring, "version") != 1
                || required(authoring, "source").as_str().is_none()
                || required(authoring, "view").as_array().is_none()
            {
                return Err(ProjectError::Invalid("live authoring metadata"));
            }
            if authoring
                .get("eventStateSchema")
                .is_some_and(|v| !v.is_null() && v.as_str().is_none_or(|s| s.is_empty()))
            {
                return Err(ProjectError::Invalid("live event metadata"));
            }
        }
        if required(doc, "format") != "manifold.project"
            || required(doc, "schemaVersion") != 1
            || required(doc, "projectId") != "manifold.graph-workspace"
        {
            return Err(ProjectError::Invalid("project version"));
        }
        let signal = object(
            required(doc, "signal"),
            &[
                "inputs",
                "outputs",
                "nodes",
                "connections",
                "initialParameters",
            ],
            &[
                "inputSource",
                "sidechainSource",
                "io",
                "selectedCaptureNodeId",
                "captureSources",
                "defaultCaptureSourceId",
                "selectedCaptureSourceId",
                "captureWindowSeconds",
                "captureWindowMode",
                "captureWindowBars",
                "captureTempoBpm",
                "captureTimeSignatureNumerator",
                "captureTimeSignatureDenominator",
                "idleSleep",
            ],
        )?;
        if !signal.contains_key("io")
            && (required(signal, "inputs") != 2 || required(signal, "outputs") != 2)
        {
            return Err(ProjectError::Invalid("bus count"));
        }
        if signal
            .get("inputSource")
            .is_some_and(|v| v != "external" && v != "none")
            || signal
                .get("sidechainSource")
                .is_some_and(|v| v != "none" && v != "oscillator" && v != "microphone")
        {
            return Err(ProjectError::Invalid("source recipe"));
        }
        if let Some(seconds) = signal.get("captureWindowSeconds")
            && !seconds.as_f64().is_some_and(|v| v.is_finite() && v > 0.0)
        {
            return Err(ProjectError::Invalid("capture window seconds"));
        }
        if signal
            .get("captureWindowMode")
            .is_some_and(|mode| mode != "seconds" && mode != "bars" && mode != "free")
        {
            return Err(ProjectError::Invalid("capture window mode"));
        }
        if let Some(bars) = signal.get("captureWindowBars")
            && !bars.as_f64().is_some_and(|v| v.is_finite() && v > 0.0)
        {
            return Err(ProjectError::Invalid("capture window bars"));
        }
        if let Some(tempo) = signal.get("captureTempoBpm") {
            float(tempo, 20.0, 300.0)?;
        }
        for key in [
            "captureTimeSignatureNumerator",
            "captureTimeSignatureDenominator",
        ] {
            if let Some(value) = signal.get(key) {
                let number = value
                    .as_u64()
                    .ok_or(ProjectError::Invalid("capture meter"))?;
                if !(1..=128).contains(&number) {
                    return Err(ProjectError::Invalid("capture meter"));
                }
            }
        }
        if signal.get("captureTimeSignatureNumerator").is_some()
            != signal.get("captureTimeSignatureDenominator").is_some()
        {
            return Err(ProjectError::Invalid("capture meter"));
        }
        if signal
            .get("captureWindowMode")
            .is_some_and(|mode| mode == "bars")
            && (signal.get("captureWindowBars").is_none()
                || signal.get("captureTempoBpm").is_none())
        {
            return Err(ProjectError::Invalid("capture bar timing"));
        }
        let nodes = required(signal, "nodes")
            .as_array()
            .ok_or(ProjectError::Invalid("nodes"))?;
        if nodes.len() < 2 {
            return Err(ProjectError::Invalid("node count"));
        }
        let mut graph = GraphDescription {
            nodes: Vec::with_capacity(nodes.len()),
            connections: Vec::new(),
        };
        let mut kinds = BTreeMap::new();
        for node in nodes {
            let entry = object(node, &["id", "type"], &["a", "b", "config", "customSpec"])?;
            let id = uint(required(entry, "id"), u64::from(u32::MAX))?;
            if id == 0 || kinds.contains_key(&id) {
                return Err(ProjectError::Invalid("node id"));
            }
            let kind = required(entry, "type")
                .as_str()
                .ok_or(ProjectError::Invalid("node type"))?;
            let Some(spec) = workspace_type(kind) else {
                let constructed = custom_node_kind(node, kind, registry)?;
                if id == 1 || id == 3 {
                    return Err(ProjectError::Invalid("fixed node id"));
                }
                kinds.insert(id, kind.to_owned());
                graph.nodes.push(NodeSpec {
                    id: id.into(),
                    kind: constructed,
                });
                continue;
            };
            let legacy_optional_args = (kind == "granulator" && entry.len() == 2)
                || (matches!(kind, "reverse-delay" | "stutter") && entry.len() == 2)
                || (kind == "micro-looper" && entry.len() == 3 && entry.contains_key("a"));
            if !legacy_optional_args
                && (entry.len() != 2 + usize::from(spec.arg_count)
                    || spec.arg_count >= 1 && !entry.contains_key("a")
                    || spec.arg_count >= 2 && !entry.contains_key("b"))
            {
                return Err(ProjectError::Invalid("node arguments"));
            }
            let argument = |name, default| -> Result<f64, ProjectError> {
                entry.get(name).map_or(Ok(default), |value| {
                    value
                        .as_f64()
                        .ok_or(ProjectError::Invalid("node arguments"))
                })
            };
            let arguments = [argument("a", spec.a)?, argument("b", spec.b)?];
            if !spec.valid_arguments(arguments) {
                return Err(ProjectError::Invalid("node arguments"));
            }
            let constructed =
                crate::workspace_node_kind(spec, arguments[0] as f32, arguments[1] as f32)
                    .filter(|node| spec.matches_kind(node))
                    .ok_or(ProjectError::Invalid("node arguments"))?;
            if (id == 1 && kind != "input.raw")
                || (id == 3) != (kind == "output")
                || !signal.contains_key("io") && (id == 1) != (kind == "input.raw")
            {
                return Err(ProjectError::Invalid("fixed node id"));
            }
            kinds.insert(id, kind.to_owned());
            graph.nodes.push(NodeSpec {
                id: id.into(),
                kind: constructed,
            });
        }
        if kinds.get(&1).map(String::as_str) != Some("input.raw")
            || kinds.get(&3).map(String::as_str) != Some("output")
        {
            return Err(ProjectError::Invalid("required nodes"));
        }
        // What each node type opts into, declared by its factory or pack.
        let capabilities = |node: &u32| {
            kinds.get(node).map_or(NodeCapabilities::NONE, |kind| {
                node_capabilities(kind, registry)
            })
        };
        if let Some(selected) = signal.get("selectedCaptureNodeId") {
            let id = uint(selected, u64::from(u32::MAX))?;
            if !capabilities(&id).capture_ring {
                return Err(ProjectError::Invalid("selected capture source"));
            }
        }
        if signal.get("captureSources").is_some()
            || signal.get("defaultCaptureSourceId").is_some()
            || signal.get("selectedCaptureSourceId").is_some()
        {
            let sources = signal
                .get("captureSources")
                .and_then(Value::as_array)
                .ok_or(ProjectError::Invalid("capture sources"))?;
            if sources.is_empty() {
                return Err(ProjectError::Invalid("capture sources"));
            }
            let mut ids = BTreeSet::new();
            let mut node_ids = BTreeSet::new();
            let mut selected_node = None;
            let default_id = uint(
                signal
                    .get("defaultCaptureSourceId")
                    .ok_or(ProjectError::Invalid("default capture source"))?,
                255,
            )?;
            let selected_id = uint(
                signal
                    .get("selectedCaptureSourceId")
                    .ok_or(ProjectError::Invalid("selected capture source"))?,
                255,
            )?;
            for source in sources {
                let entry = object(source, &["id", "nodeId", "name", "kind"], &[])?;
                let id = uint(required(entry, "id"), 255)?;
                let node_id = uint(required(entry, "nodeId"), u64::from(u32::MAX))?;
                let name = required(entry, "name")
                    .as_str()
                    .ok_or(ProjectError::Invalid("capture source name"))?;
                let kind = required(entry, "kind")
                    .as_str()
                    .ok_or(ProjectError::Invalid("capture source kind"))?;
                if !ids.insert(id)
                    || !node_ids.insert(node_id)
                    || !capabilities(&node_id).capture_ring
                    || name.is_empty()
                    || name.trim() != name
                    || name.len() > 80
                    || !matches!(kind, "input" | "sidechain" | "layer" | "custom")
                {
                    return Err(ProjectError::Invalid("capture source"));
                }
                if id == selected_id {
                    selected_node = Some(node_id);
                }
            }
            if !ids.contains(&default_id)
                || selected_node
                    != signal
                        .get("selectedCaptureNodeId")
                        .and_then(Value::as_u64)
                        .map(|id| id as u32)
            {
                return Err(ProjectError::Invalid("selected capture source"));
            }
        }
        let edges = required(signal, "connections")
            .as_array()
            .ok_or(ProjectError::Invalid("connections"))?;
        for edge in edges {
            let edge = object(edge, &["from", "to", "inputPort"], &["outputPort"])?;
            graph.connections.push(Connection {
                from: uint(required(edge, "from"), u64::from(u32::MAX))?.into(),
                to: uint(required(edge, "to"), u64::from(u32::MAX))?.into(),
                input_port: uint(required(edge, "inputPort"), u64::from(u32::MAX))? as usize,
                output_port: edge
                    .get("outputPort")
                    .map(|value| uint(value, u64::from(u32::MAX)))
                    .transpose()?
                    .unwrap_or(0) as usize,
            });
        }
        let parameters = required(signal, "initialParameters")
            .as_array()
            .ok_or(ProjectError::Invalid("parameters"))?;
        let mut parsed_parameters = Vec::with_capacity(parameters.len());
        let mut host_parameters = Vec::with_capacity(parameters.len());
        let mut seen = BTreeSet::new();
        let mut defaulted_parameters = Vec::new();
        for parameter in parameters {
            let entry = object(parameter, &["nodeId", "id", "value"], &[])?;
            let node = uint(required(entry, "nodeId"), u64::from(u32::MAX))?;
            let id = uint(required(entry, "id"), u64::from(u32::MAX))?;
            let kind = kinds
                .get(&node)
                .ok_or(ProjectError::Invalid("parameter node"))?;
            let constructed = &graph
                .nodes
                .iter()
                .find(|entry| entry.id == u64::from(node))
                .ok_or(ProjectError::Invalid("parameter node"))?
                .kind;
            let (min, max, discrete) = configured_parameter_range(kind, constructed, id)
                .ok_or(ProjectError::Invalid("parameter id"))?;
            let value = float(required(entry, "value"), min, max)?;
            if discrete && value.fract() != 0.0 || !seen.insert((node, id)) {
                return Err(ProjectError::Invalid("parameter value"));
            }
            parsed_parameters.push(Parameter { node, id, value });
            host_parameters.push(HostParameter::new(node, id, min, max, discrete, value));
            if kind == "phase-vocoder" && id == 4 {
                // The FFT order sizes the vocoder at preparation: it reaches the
                // pack factory as `fftOrder` config, like the browser's pack loader.
                let Some(NodeSpec {
                    kind: NodeKind::Custom { config, .. },
                    ..
                }) = graph
                    .nodes
                    .iter_mut()
                    .find(|entry| entry.id == u64::from(node))
                else {
                    return Err(ProjectError::Invalid("vocoder node"));
                };
                config.values.retain(|(name, _)| name != "fftOrder");
                config.values.push(("fftOrder".into(), f64::from(value)));
            }
        }
        // A custom node's omitted parameters start at the `config` value of
        // the same name, else their declared default. Write them into the
        // document so saved state and automation slots name every control.
        for graph_node in &graph.nodes {
            let NodeKind::Custom { spec, config } = &graph_node.kind else {
                continue;
            };
            let node = graph_node.id as u32;
            // Catalog-typed pack nodes author every catalog parameter (checked below).
            if kinds
                .get(&node)
                .is_some_and(|kind| workspace_type(kind).is_some())
            {
                continue;
            }
            for param in &spec.parameters {
                if !seen.insert((node, param.id)) {
                    continue;
                }
                let value = config.get(&param.name).unwrap_or(f64::from(param.default));
                let value = float(&serde_json::json!(value), param.min, param.max)
                    .map_err(|_| ProjectError::Invalid("custom node config"))?;
                if param.discrete && value.fract() != 0.0 {
                    return Err(ProjectError::Invalid("custom node config"));
                }
                parsed_parameters.push(Parameter {
                    node,
                    id: param.id,
                    value,
                });
                host_parameters.push(HostParameter::new(
                    node,
                    param.id,
                    param.min,
                    param.max,
                    param.discrete,
                    value,
                ));
                defaulted_parameters.push(serde_json::json!({
                    "nodeId": node,
                    "id": param.id,
                    "value": value,
                }));
            }
        }
        for (&node, kind) in &kinds {
            let constructed = &graph
                .nodes
                .iter()
                .find(|entry| entry.id == u64::from(node))
                .unwrap()
                .kind;
            if matches!(constructed, NodeKind::Custom { .. }) && workspace_type(kind).is_none() {
                continue;
            }
            if (0..=64).any(|id| {
                configured_parameter_range(kind, constructed, id).is_some()
                    && !seen.contains(&(node, id))
                    && !(kind == "sample-region" && (9..=12).contains(&id))
                    && !(kind == "wavetable-osc" && (11..=15).contains(&id))
                    && !(kind == "eq8" && (42..=57).contains(&id))
                    && !(kind == "gain-computer" && id == 7)
                    && !(kind == "midi-clip" && (8..=9).contains(&id))
                    && !(kind == "svf" && id == 3)
                    && !(kind == "modulated-svf" && id == 4)
                    && !(kind == "lfo" && (2..=6).contains(&id))
                    && !(kind == "compressor" && id == 11)
                    && !(kind == "euclidean-seq" && (12..=13).contains(&id))
                    && !(kind == "step-sequencer" && id == 8)
                    && !(kind == "step-sequencer-v2" && id == 8)
                    && !(kind == "turing-machine" && (10..=12).contains(&id))
                    && !(kind == "markov-melody" && (10..=11).contains(&id))
                    && !(kind == "chord-engine" && (7..=9).contains(&id))
                    && !(kind == "midi-scale-quantizer" && (3..=4).contains(&id))
                    && !(kind == "cv-quantizer" && (3..=4).contains(&id))
                    && !(kind == "granulator" && id == 11)
                    && !(kind == "stutter" && (8..=14).contains(&id))
                    && !(kind == "reverse-delay" && (4..=7).contains(&id))
                    && !(kind == "reverb" && id == 5)
                    && !(kind == "shimmer" && id == 6)
                    && !(kind == "formant-filter" && id == 5)
                    && !(kind == "chorus" && (7..=8).contains(&id))
                    && !(kind == "phaser" && (5..=7).contains(&id))
                    && !(kind == "harmonic-fm-shifter" && id == 4)
                    && !(kind == "phase-vocoder" && id == 5)
                    && !(kind == "sample-instrument" && id == 14)
                    && !(kind == "slew-control" && id == 2)
                    && !(kind == "slew-audio" && id == 2)
                    && !(kind == "attenuverter-bias" && id == 2)
                    && !(kind == "cv-mix" && id == 5)
                    && !(kind == "voice-allocator" && id == 4)
                    && !(kind == "noise" && id == 2)
                    && !(kind == "membrane-drum" && (10..=11).contains(&id))
            }) {
                return Err(ProjectError::Invalid("missing parameter"));
            }
        }
        let mut instances = Vec::new();
        if let Some(raw) = doc.get("instances") {
            let entries = raw.as_array().ok_or(ProjectError::Invalid("instances"))?;
            let mut paths = BTreeSet::new();
            let mut nodes = BTreeSet::new();
            for entry in entries {
                let entry = object(entry, &["path", "nodeId"], &[])?;
                let path = required(entry, "path")
                    .as_str()
                    .ok_or(ProjectError::Invalid("instance path"))?;
                let valid_path = path.starts_with('/')
                    && path[1..].split('/').all(|segment| {
                        !segment.is_empty()
                            && segment.bytes().all(|byte| {
                                byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
                            })
                    });
                let node = uint(required(entry, "nodeId"), u64::from(u32::MAX))?;
                if !valid_path
                    || !kinds.contains_key(&node)
                    || !paths.insert(path.to_owned())
                    || !nodes.insert(node)
                {
                    return Err(ProjectError::Invalid("instance binding"));
                }
                instances.push(NamedInstance {
                    path: path.to_owned(),
                    node,
                });
            }
            instances.sort_by(|a, b| a.path.cmp(&b.path));
        }
        let mut endpoints = Vec::new();
        if let Some(raw) = doc.get("endpoints") {
            let entries = raw.as_array().ok_or(ProjectError::Invalid("endpoints"))?;
            let mut paths = BTreeSet::new();
            let mut targets = BTreeSet::new();
            for entry in entries {
                let entry = object(
                    entry,
                    &["path", "kind", "nodeId", "id", "min", "max", "default"],
                    &[],
                )?;
                let path = required(entry, "path")
                    .as_str()
                    .ok_or(ProjectError::Invalid("endpoint path"))?;
                let valid_path = path.starts_with('/')
                    && path[1..].split('/').all(|segment| {
                        !segment.is_empty()
                            && segment.bytes().all(|byte| {
                                byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
                            })
                    });
                if !valid_path
                    || required(entry, "kind") != "parameter"
                    || !paths.insert(path.to_owned())
                {
                    return Err(ProjectError::Invalid("endpoint path"));
                }
                let node = uint(required(entry, "nodeId"), u64::from(u32::MAX))?;
                let id = uint(required(entry, "id"), u64::from(u32::MAX))?;
                let kind = kinds
                    .get(&node)
                    .ok_or(ProjectError::Invalid("endpoint node"))?;
                let spec = endpoint_parameter(kind, &graph, node, id)
                    .ok_or(ProjectError::Invalid("endpoint parameter"))?;
                let min = required(entry, "min")
                    .as_f64()
                    .ok_or(ProjectError::Invalid("endpoint range"))?;
                let max = required(entry, "max")
                    .as_f64()
                    .ok_or(ProjectError::Invalid("endpoint range"))?;
                let default = required(entry, "default")
                    .as_f64()
                    .ok_or(ProjectError::Invalid("endpoint range"))?;
                if !seen.contains(&(node, id))
                    || !targets.insert((node, id))
                    || !min.is_finite()
                    || !max.is_finite()
                    || !default.is_finite()
                    || min < spec.min
                    || max > spec.max
                    || (min as f32) >= (max as f32)
                    || default < min
                    || default > max
                    || spec.discrete && [min, max, default].iter().any(|value| value.fract() != 0.0)
                    || parsed_parameters.iter().any(|parameter| {
                        parameter.node == node
                            && parameter.id == id
                            && (parameter.value < min as f32 || parameter.value > max as f32)
                    })
                {
                    return Err(ProjectError::Invalid("endpoint range"));
                }
                endpoints.push(ParameterEndpoint {
                    path: path.to_owned(),
                    node,
                    id,
                    min,
                    max,
                    default,
                });
                if let Some(host) = host_parameters
                    .iter_mut()
                    .find(|parameter| parameter.node == u64::from(node) && parameter.local_id == id)
                {
                    host.min = min as f32;
                    host.max = max as f32;
                }
            }
            endpoints.sort_by(|a, b| a.path.cmp(&b.path));
        }
        let mut controls = Vec::new();
        if let Some(raw) = doc.get("controls") {
            let entries = raw.as_array().ok_or(ProjectError::Invalid("controls"))?;
            let mut paths: BTreeSet<_> = endpoints
                .iter()
                .map(|endpoint| endpoint.path.clone())
                .collect();
            for entry in entries {
                let entry = object(
                    entry,
                    &["path", "min", "max", "default", "value", "discrete"],
                    &[],
                )?;
                let path = required(entry, "path")
                    .as_str()
                    .ok_or(ProjectError::Invalid("control path"))?;
                let valid_path = path.starts_with('/')
                    && path[1..].split('/').all(|segment| {
                        !segment.is_empty()
                            && segment.bytes().all(|byte| {
                                byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
                            })
                    });
                if !valid_path || !paths.insert(path.to_owned()) {
                    return Err(ProjectError::Invalid("control path"));
                }
                let number = |key| {
                    required(entry, key)
                        .as_f64()
                        .ok_or(ProjectError::Invalid("control value"))
                };
                let min = number("min")?;
                let max = number("max")?;
                let default = number("default")?;
                let value = number("value")?;
                let discrete = required(entry, "discrete")
                    .as_bool()
                    .ok_or(ProjectError::Invalid("control type"))?;
                if ![min, max, default, value]
                    .iter()
                    .all(|number| number.is_finite() && number.abs() <= f32::MAX as f64)
                    || (min as f32) >= (max as f32)
                    || default < min
                    || default > max
                    || value < min
                    || value > max
                    || discrete
                        && [min, max, default, value]
                            .iter()
                            .any(|number| number.fract() != 0.0)
                {
                    return Err(ProjectError::Invalid("control range"));
                }
                controls.push(ProjectControl {
                    path: path.to_owned(),
                    min,
                    max,
                    default,
                    value,
                    discrete,
                });
            }
            controls.sort_by(|a, b| a.path.cmp(&b.path));
        }
        // Initial gain is authored into the graph so its first sample does not ramp from 0.7.
        for parameter in &parsed_parameters {
            if kinds.get(&parameter.node).map(String::as_str) == Some("gain")
                && let Some(NodeSpec {
                    kind: NodeKind::Gain { gain },
                    ..
                }) = graph
                    .nodes
                    .iter_mut()
                    .find(|n| n.id == u64::from(parameter.node))
            {
                *gain = parameter.value;
            }
        }
        if let Some(assignments) = doc.get("hostAssignments") {
            let assignments = assignments
                .as_array()
                .ok_or(ProjectError::Invalid("host assignments"))?;
            let mut slots = BTreeSet::new();
            let mut paths = BTreeSet::new();
            for assignment in assignments {
                let entry = object(assignment, &["slot"], &["path"])?;
                let slot = uint(
                    required(entry, "slot"),
                    u64::from(u32::MAX - HOST_SLOT_BASE),
                )?;
                if !slots.insert(slot) {
                    return Err(ProjectError::Invalid("host assignment slot"));
                }
                let Some(path) = entry.get("path") else {
                    continue;
                };
                let path = path
                    .as_str()
                    .ok_or(ProjectError::Invalid("host assignment path"))?;
                if !path.starts_with('/')
                    || path[1..].split('/').any(|p| {
                        p.is_empty()
                            || !p
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                    })
                    || !paths.insert(path)
                {
                    return Err(ProjectError::Invalid("host assignment identity"));
                }
            }
        }
        let mut host_bindings = Vec::new();
        if let Some(raw) = doc.get("hostBindings") {
            let entries = raw
                .as_array()
                .ok_or(ProjectError::Invalid("host bindings"))?;
            let mut slots = BTreeSet::new();
            let mut targets = BTreeSet::new();
            for entry in entries {
                let entry = object(entry, &["slot", "nodeId", "id"], &[])?;
                let slot = uint(
                    required(entry, "slot"),
                    u64::from(u32::MAX - HOST_SLOT_BASE),
                )?;
                let node = uint(required(entry, "nodeId"), u64::from(u32::MAX))?;
                let id = uint(required(entry, "id"), u64::from(u32::MAX))?;
                let graph_parameter = crate::parameters::graph_parameter_id(node, id);
                if !slots.insert(slot)
                    || !targets.insert(graph_parameter)
                    || !host_parameters
                        .iter()
                        .any(|parameter| parameter.id == graph_parameter)
                {
                    return Err(ProjectError::Invalid("host binding target"));
                }
                host_bindings.push(HostBinding {
                    slot,
                    graph_parameter,
                });
            }
        }
        if let Some(assignments) = doc.get("hostAssignments").and_then(Value::as_array) {
            for assignment in assignments {
                if assignment.get("path").is_none() {
                    continue;
                }
                let slot = assignment["slot"].as_u64().unwrap() as u32;
                if let Some(binding) = host_bindings.iter().find(|b| b.slot == slot) {
                    let endpoint = endpoints.iter().find(|e| assignment["path"] == e.path);
                    if !endpoint.is_some_and(|e| {
                        crate::parameters::graph_parameter_id(e.node, e.id)
                            == binding.graph_parameter
                    }) {
                        return Err(ProjectError::Invalid("reserved host slot"));
                    }
                }
            }
        }
        let mut ordered: Vec<_> = host_parameters
            .iter()
            .map(|parameter| parameter.id)
            .collect();
        ordered.sort_unstable();
        for graph_parameter in ordered
            .into_iter()
            .filter(|_| !doc.contains_key("hostBindings") && !doc.contains_key("hostAssignments"))
        {
            if host_bindings
                .iter()
                .any(|binding| binding.graph_parameter == graph_parameter)
            {
                continue;
            }
            let slot = (0..=u32::MAX - HOST_SLOT_BASE)
                .find(|slot| !host_bindings.iter().any(|binding| binding.slot == *slot))
                .expect("free slot below capacity");
            host_bindings.push(HostBinding {
                slot,
                graph_parameter,
            });
        }
        let raw_targets: &[Value] = match doc.get("targets") {
            None => &[],
            Some(Value::Array(values)) => values,
            Some(_) => return Err(ProjectError::Invalid("partial targets")),
        };
        let mut targets = Vec::with_capacity(raw_targets.len());
        let mut target_keys = BTreeSet::new();
        for target in raw_targets {
            let entry = object(target, &["nodeId", "target", "fundamental", "values"], &[])?;
            let node = uint(required(entry, "nodeId"), u64::from(u32::MAX))?;
            let index = uint(required(entry, "target"), (MAX_TEMPORAL_FRAMES - 1) as u64)?;
            // Each node type declares its partial-set target slots: Main has its
            // wave and source sets, a sine bank and a partial-set source hold one
            // set, a temporal table holds one frame per target index.
            let allowed = index < u32::from(capabilities(&node).partial_target_slots);
            if !allowed || !target_keys.insert((node, index)) {
                return Err(ProjectError::Invalid("partial target node"));
            }
            let fundamental = float(required(entry, "fundamental"), 0., 24_000.)?;
            if fundamental <= 0. {
                return Err(ProjectError::Invalid("partial fundamental"));
            }
            let values = required(entry, "values")
                .as_array()
                .ok_or(ProjectError::Invalid("partial values"))?;
            if values.len() < 4 || values.len() > 128 || values.len() % 4 != 0 {
                return Err(ProjectError::Invalid("partial count"));
            }
            let mut partials = PartialSet {
                fundamental,
                count: values.len() / 4,
                ..PartialSet::default()
            };
            for (part, chunk) in values.as_chunks::<4>().0.iter().enumerate() {
                partials.partials[part] = Partial {
                    frequency: float(&chunk[0], 0., 24_000.)?,
                    amplitude: float(&chunk[1], 0., f32::MAX)?,
                    phase: float(&chunk[2], -f32::MAX, f32::MAX)?,
                    decay_rate: float(&chunk[3], 0., f32::MAX)?,
                };
            }
            if !partials.validate() {
                return Err(ProjectError::Invalid("partial values"));
            }
            targets.push(Target {
                node,
                index,
                partials,
            });
        }
        for (&node, kind) in &kinds {
            if kind == "main-voice-bank"
                && (!target_keys.contains(&(node, 0)) || !target_keys.contains(&(node, 1)))
            {
                return Err(ProjectError::Invalid("missing Main targets"));
            }
        }
        let encoded_assets: &[Value] = match doc.get("assets") {
            None => &[],
            Some(Value::Array(values)) => values,
            Some(_) => return Err(ProjectError::Invalid("assets")),
        };
        let mut assets = Vec::with_capacity(encoded_assets.len());
        let mut asset_nodes = BTreeSet::new();
        for asset in encoded_assets {
            let entry = object(
                asset,
                &["nodeId", "sourceRate", "frames", "label", "pcmF32Base64"],
                &[],
            )?;
            let node = uint(required(entry, "nodeId"), u64::from(u32::MAX))?;
            if !capabilities(&node).accepts_pcm_asset || !asset_nodes.insert(node) {
                return Err(ProjectError::Invalid("asset node"));
            }
            let rate = uint(required(entry, "sourceRate"), 384_000)?;
            let frames = usize::try_from(uint(required(entry, "frames"), u64::MAX)?)
                .map_err(|_| ProjectError::Invalid("asset frame count"))?;
            required(entry, "label")
                .as_str()
                .ok_or(ProjectError::Invalid("asset label"))?;
            if rate < 8_000 || frames == 0 {
                return Err(ProjectError::Invalid("asset bounds"));
            }
            let pcm = required(entry, "pcmF32Base64")
                .as_str()
                .ok_or(ProjectError::Invalid("PCM encoding"))?;
            let byte_count = frames
                .checked_mul(8)
                .ok_or(ProjectError::Invalid("PCM size"))?;
            let encoded_count = byte_count
                .div_ceil(3)
                .checked_mul(4)
                .ok_or(ProjectError::Invalid("PCM size"))?;
            if pcm.len() != encoded_count {
                return Err(ProjectError::Invalid("PCM size"));
            }
            let bytes = STANDARD
                .decode(pcm)
                .map_err(|_| ProjectError::Invalid("PCM encoding"))?;
            if bytes.len() != byte_count {
                return Err(ProjectError::Invalid("PCM size"));
            }
            let mut stereo = Vec::new();
            stereo
                .try_reserve_exact(frames * 2)
                .map_err(|_| ProjectError::Invalid("PCM allocation"))?;
            for chunk in bytes.as_chunks::<4>().0.iter() {
                let sample = f32::from_le_bytes(*chunk);
                if !sample.is_finite() {
                    return Err(ProjectError::Invalid("PCM sample"));
                }
                stereo.push(sample);
            }
            assets.push(Asset {
                node,
                rate: rate as f32,
                stereo,
            });
        }
        let encoded_bindings: &[Value] = match doc.get("sampleBindings") {
            None => &[],
            Some(Value::Array(values)) => values,
            _ => return Err(ProjectError::Invalid("sample bindings")),
        };
        let mut sample_bindings = Vec::with_capacity(encoded_bindings.len());
        let mut bound_targets = BTreeSet::new();
        for binding in encoded_bindings {
            let entry = object(binding, &["sourceNodeId", "nodeId"], &[])?;
            let source = uint(required(entry, "sourceNodeId"), u64::from(u32::MAX))?;
            let target = uint(required(entry, "nodeId"), u64::from(u32::MAX))?;
            if source == target
                || !asset_nodes.contains(&source)
                || asset_nodes.contains(&target)
                || !bound_targets.insert(target)
                || !capabilities(&source).supports_sample_sharing
                || !capabilities(&target).supports_sample_sharing
            {
                return Err(ProjectError::Invalid("sample binding"));
            }
            sample_bindings.push((source, target));
        }
        let raw_temporal: &[Value] = match doc.get("temporal") {
            None => &[],
            Some(Value::Array(values)) => values,
            Some(_) => return Err(ProjectError::Invalid("temporal recipes")),
        };
        let mut temporal = Vec::with_capacity(raw_temporal.len());
        let mut temporal_nodes = BTreeSet::new();
        for entry in raw_temporal {
            let entry = object(
                entry,
                &["nodeId", "mode", "speed", "smooth", "contrast", "recipe"],
                &[],
            )?;
            let node = uint(required(entry, "nodeId"), u64::from(u32::MAX))?;
            let mode = uint(required(entry, "mode"), 2)?;
            if mode < 1
                || kinds.get(&node).map(String::as_str) != Some("main-voice-bank")
                || !asset_nodes.contains(&node)
                || !temporal_nodes.insert(node)
            {
                return Err(ProjectError::Invalid("temporal node"));
            }
            let speed = float(required(entry, "speed"), 0., 4.)?;
            let smooth = float(required(entry, "smooth"), 0., 1.)?;
            let contrast = float(required(entry, "contrast"), 0., 2.)?;
            let fields = required(entry, "recipe")
                .as_array()
                .ok_or(ProjectError::Invalid("temporal recipe"))?;
            if fields.len() != 11 {
                return Err(ProjectError::Invalid("temporal recipe length"));
            }
            let mut recipe = [0.0; 11];
            for (index, field) in fields.iter().enumerate() {
                recipe[index] = float(field, -f32::MAX, f32::MAX)?;
            }
            if recipe[0].fract() != 0.
                || !(0.0..=7.0).contains(&recipe[0])
                || recipe[1] != 8.
                || recipe[2] != 0.
                || recipe[3] != 0.
                || !(0.01..=0.99).contains(&recipe[4])
                || (recipe[5] != 0.0 && recipe[5] != 1.0)
                || !(0.0..=1.0).contains(&recipe[6])
                || !(0.0..=1.0).contains(&recipe[7])
                || recipe[8].fract() != 0.
                || !(0.0..=2.0).contains(&recipe[8])
                || !(0.0..=1.0).contains(&recipe[9])
                || recipe[10].fract() != 0.
                || !(0.0..=2.0).contains(&recipe[10])
            {
                return Err(ProjectError::Invalid("temporal recipe values"));
            }
            temporal.push(TemporalRecipe {
                node,
                speed,
                smooth,
                contrast,
                recipe,
            });
        }
        let mut node_resources = Vec::new();
        if let Some(raw_resources) = doc.get("nodeResources") {
            let entries = raw_resources
                .as_array()
                .ok_or(ProjectError::Invalid("nodeResources"))?;
            for entry in entries {
                let entry = object(entry, &["nodeId", "kind", "data"], &["slot", "meta"])?;
                let node = uint(required(entry, "nodeId"), u64::from(u32::MAX))?;
                let slot = match entry.get("slot") {
                    Some(v) => uint(v, u64::from(u32::MAX))?,
                    None => 0,
                };
                let kind = uint(required(entry, "kind"), u64::from(u32::MAX))?;
                let graph_morph =
                    node == 0 && slot == 0 && kind == manifold_node::resource::MORPH_BANK;
                if !graph_morph && !kinds.contains_key(&node) {
                    return Err(ProjectError::Invalid("nodeResource nodeId"));
                }
                let meta = match entry.get("meta") {
                    Some(v) => {
                        let arr = v
                            .as_array()
                            .ok_or(ProjectError::Invalid("nodeResource meta"))?;
                        let mut out = Vec::with_capacity(arr.len());
                        for item in arr {
                            out.push(float(item, -f32::MAX, f32::MAX)?);
                        }
                        out
                    }
                    None => Vec::new(),
                };
                let data_arr = required(entry, "data")
                    .as_array()
                    .ok_or(ProjectError::Invalid("nodeResource data"))?;
                let mut data = Vec::with_capacity(data_arr.len());
                for item in data_arr {
                    data.push(float(item, -f32::MAX, f32::MAX)?);
                }
                node_resources.push(GenericNodeResource {
                    node,
                    slot,
                    kind,
                    meta,
                    data,
                });
            }
        }
        let modulation = if let Some(raw_mod) = doc.get("modulation") {
            let mod_obj = object(raw_mod, &[], &["sources", "routes", "telemetryActive"])?;
            let mut cfg = ModulationConfig::default();
            if let Some(val) = mod_obj.get("telemetryActive") {
                cfg.telemetry_active = val
                    .as_bool()
                    .ok_or(ProjectError::Invalid("modulation telemetryActive"))?;
            }
            if let Some(raw_sources) = mod_obj.get("sources") {
                let sources = raw_sources
                    .as_array()
                    .ok_or(ProjectError::Invalid("modulation sources"))?;
                for (idx, entry) in sources.iter().enumerate() {
                    let obj = object(
                        entry,
                        &[],
                        &[
                            "slot",
                            "key",
                            "label",
                            "colour",
                            "color",
                            "bipolar",
                            "reduction",
                            "nodeId",
                            "outputPort",
                            "lanes",
                            "voiceScope",
                        ],
                    )?;
                    let slot = match obj.get("slot") {
                        Some(v) => uint(v, (MAX_MOD_SOURCES - 1) as u64)? as usize,
                        None => {
                            if idx >= MAX_MOD_SOURCES {
                                return Err(ProjectError::Invalid("modulation source slot"));
                            }
                            idx
                        }
                    };
                    let bipolar = obj
                        .get("bipolar")
                        .map(|v| {
                            v.as_bool()
                                .ok_or(ProjectError::Invalid("modulation source bipolar"))
                        })
                        .transpose()?
                        .unwrap_or(false);
                    let reduction = match obj.get("reduction") {
                        None => ModReduction::First,
                        Some(Value::String(s)) => match s.as_str() {
                            "first" => ModReduction::First,
                            "last" => ModReduction::Last,
                            "newest" => ModReduction::Newest,
                            "maxAbs" | "max-abs" => ModReduction::MaxAbs,
                            "average" | "avg" => ModReduction::Average,
                            "max" => ModReduction::Max,
                            "min" => ModReduction::Min,
                            _ => return Err(ProjectError::Invalid("modulation reduction")),
                        },
                        Some(v) => ModReduction::from_u32(uint(v, 6)?),
                    };
                    let mut lanes = Vec::new();
                    if let Some(raw_lanes) = obj.get("lanes") {
                        let arr = raw_lanes
                            .as_array()
                            .ok_or(ProjectError::Invalid("modulation source lanes"))?;
                        if arr.is_empty() || arr.len() > MAX_MOD_SOURCE_LANES {
                            return Err(ProjectError::Invalid("modulation source lanes"));
                        }
                        for lane in arr {
                            let lane_obj = object(lane, &["nodeId"], &["outputPort"])?;
                            let node_id = uint(required(lane_obj, "nodeId"), u64::from(u32::MAX))?;
                            if !kinds.contains_key(&node_id) {
                                return Err(ProjectError::Invalid("modulation source nodeId"));
                            }
                            let port = match lane_obj.get("outputPort") {
                                Some(v) => uint(v, 63)? as usize,
                                None => 0,
                            };
                            lanes.push((u64::from(node_id), port));
                        }
                    } else if let Some(node_val) = obj.get("nodeId") {
                        let node_id = uint(node_val, u64::from(u32::MAX))?;
                        if !kinds.contains_key(&node_id) {
                            return Err(ProjectError::Invalid("modulation source nodeId"));
                        }
                        let port = match obj.get("outputPort") {
                            Some(v) => uint(v, 63)? as usize,
                            None => 0,
                        };
                        lanes.push((u64::from(node_id), port));
                    } else {
                        return Err(ProjectError::Invalid("modulation source lanes"));
                    }
                    cfg.sources.push(ModSourceSpec {
                        slot,
                        reduction,
                        bipolar,
                        lanes,
                    });
                }
            }
            if let Some(raw_routes) = mod_obj.get("routes") {
                let routes = raw_routes
                    .as_array()
                    .ok_or(ProjectError::Invalid("modulation routes"))?;
                for (idx, entry) in routes.iter().enumerate() {
                    cfg.routes
                        .push(parse_mod_route_spec(entry, idx, &kinds, &graph)?);
                }
            }
            cfg.is_non_empty().then_some(cfg)
        } else {
            None
        };
        let mut preset_mod_route_specs = Vec::with_capacity(parsed_presets.len());
        for preset in &mut parsed_presets {
            if let Some(raw_routes) = preset_mod_routes.get(&preset.name) {
                let mut specs = Vec::with_capacity(raw_routes.len());
                for (idx, entry) in raw_routes.iter().enumerate() {
                    specs.push(parse_mod_route_spec(entry, idx, &kinds, &graph)?);
                }
                preset.mod_routes = specs.clone();
                preset_mod_route_specs.push(Some(specs));
            } else {
                preset_mod_route_specs.push(None);
            }
        }
        let io = signal
            .get("io")
            .map(|value| {
                IoLayout::from_json(value, &graph).map_err(|_| ProjectError::Invalid("I/O layout"))
            })
            .transpose()?;
        if let Some(layout) = &io
            && (required(signal, "inputs")
                != layout.inputs.iter().map(|b| b.channels).sum::<usize>()
                || required(signal, "outputs")
                    != layout.outputs.iter().map(|b| b.channels).sum::<usize>())
        {
            return Err(ProjectError::Invalid("I/O channel totals"));
        }
        if !defaulted_parameters.is_empty() {
            root["signal"]["initialParameters"]
                .as_array_mut()
                .expect("validated parameters")
                .extend(defaulted_parameters);
        }
        Ok(Self {
            document: root,
            registry: Arc::clone(registry),
            graph,
            io,
            parameters: parsed_parameters,
            endpoints,
            controls,
            instances,
            presets: parsed_presets,
            host_parameters,
            host_bindings,
            assets,
            sample_bindings,
            targets,
            temporal,
            node_resources,
            modulation,
            preset_mod_routes,
            preset_mod_route_specs,
            resource_pool,
            morph_sites,
        })
    }
}

pub(super) fn parse_morph_sites(raw: &Value) -> Result<Vec<super::MorphSiteLayout>, ProjectError> {
    let entries = raw.as_array().ok_or(ProjectError::Invalid("morphSites"))?;
    if entries.len() > crate::voronoi::MAX_VORONOI_SITES {
        return Err(ProjectError::Invalid("morphSites count"));
    }
    let mut sites = Vec::with_capacity(entries.len());
    for item in entries {
        let map = object(item, &["id", "x", "y", "presetName"], &[])?;
        let id = required(map, "id")
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(ProjectError::Invalid("morphSite id"))?;
        let x = float(required(map, "x"), 0.0, 1.0)?;
        let y = float(required(map, "y"), 0.0, 1.0)?;
        let preset_name = required(map, "presetName")
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(ProjectError::Invalid("morphSite presetName"))?;
        sites.push(super::MorphSiteLayout {
            id: id.to_owned(),
            x,
            y,
            preset_name: preset_name.to_owned(),
        });
    }
    super::validate_morph_site_layouts(&sites)?;
    Ok(sites)
}

fn parse_mod_route_spec(
    entry: &Value,
    idx: usize,
    kinds: &BTreeMap<u32, String>,
    graph: &GraphDescription,
) -> Result<ModRouteSpec, ProjectError> {
    let obj = object(
        entry,
        &["srcSlot", "dstNodeId", "dstParamId", "amount"],
        &[
            "slot",
            "id",
            "active",
            "bypass",
            "bipolar",
            "stereo",
            "power",
            "scale",
            "min",
            "max",
            "auxSrcSlot",
            "auxAmount",
            "srcKey",
            "dstPath",
        ],
    )?;
    let slot = match obj.get("slot") {
        Some(v) => uint(v, (MAX_MOD_ROUTES - 1) as u64)? as usize,
        None => {
            if idx >= MAX_MOD_ROUTES {
                return Err(ProjectError::Invalid("modulation route slot"));
            }
            idx
        }
    };
    let src_slot = uint(required(obj, "srcSlot"), (MAX_MOD_SOURCES - 1) as u64)? as usize;
    let dst_node = uint(required(obj, "dstNodeId"), u64::from(u32::MAX))?;
    let Some(dst_kind) = kinds.get(&dst_node) else {
        return Err(ProjectError::Invalid("modulation route dstNodeId"));
    };
    let dst_param = uint(required(obj, "dstParamId"), u64::from(u32::MAX))?;
    let dst_node_spec = graph
        .nodes
        .iter()
        .find(|n| n.id == u64::from(dst_node))
        .ok_or(ProjectError::Invalid("modulation route dstNodeId"))?;
    let (default_min, default_max, _) =
        configured_parameter_range(dst_kind, &dst_node_spec.kind, dst_param)
            .unwrap_or((0.0, 1.0, false));
    let amount = float(required(obj, "amount"), -4.0, 4.0)?;
    let active = obj
        .get("active")
        .map(|v| {
            v.as_bool()
                .ok_or(ProjectError::Invalid("modulation route active"))
        })
        .transpose()?
        .unwrap_or(true);
    let bypass = obj
        .get("bypass")
        .map(|v| {
            v.as_bool()
                .ok_or(ProjectError::Invalid("modulation route bypass"))
        })
        .transpose()?
        .unwrap_or(false);
    let bipolar = obj
        .get("bipolar")
        .map(|v| {
            v.as_bool()
                .ok_or(ProjectError::Invalid("modulation route bipolar"))
        })
        .transpose()?
        .unwrap_or(false);
    let stereo = obj
        .get("stereo")
        .map(|v| {
            v.as_bool()
                .ok_or(ProjectError::Invalid("modulation route stereo"))
        })
        .transpose()?
        .unwrap_or(false);
    let power = obj
        .get("power")
        .map(|v| float(v, -4.0, 4.0))
        .transpose()?
        .unwrap_or(0.0);
    let scale = match obj.get("scale") {
        None => ModScale::Linear,
        Some(Value::String(s)) => match s.as_str() {
            "linear" => ModScale::Linear,
            "log" => ModScale::Log,
            _ => return Err(ProjectError::Invalid("modulation route scale")),
        },
        Some(v) => ModScale::from_u32(uint(v, 1)?),
    };
    let min = obj
        .get("min")
        .map(|v| float(v, -f32::MAX, f32::MAX))
        .transpose()?
        .unwrap_or(default_min);
    let max = obj
        .get("max")
        .map(|v| float(v, -f32::MAX, f32::MAX))
        .transpose()?
        .unwrap_or(default_max);
    let aux_src_slot = obj
        .get("auxSrcSlot")
        .filter(|v| !v.is_null())
        .map(|v| uint(v, (MAX_MOD_SOURCES - 1) as u64).map(|u| u as usize))
        .transpose()?;
    let aux_amount = obj
        .get("auxAmount")
        .map(|v| float(v, -4.0, 4.0))
        .transpose()?
        .unwrap_or(1.0);
    Ok(ModRouteSpec {
        slot,
        active,
        bypass,
        bipolar,
        stereo,
        src_slot,
        dst_node: u64::from(dst_node),
        dst_param,
        amount,
        power,
        scale,
        min,
        max,
        aux_src_slot,
        aux_amount,
    })
}
