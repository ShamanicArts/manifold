//! Rust project graph authoring on the control thread. Export is checked by
//! the same native project reader used by standalone, VST3, and CLAP hosts.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use manifold_core::custom_node::{CustomNodeConfig, NodeCapabilities, NodeRegistry};
use manifold_core::graph::{GraphDescription, GraphError, NodeKind, NodeSpec};
use manifold_core::io::IoLayout;
use manifold_core::node_catalog::{WorkspaceType, workspace_type};
use manifold_core::parameter_catalog::{workspace_parameter, workspace_parameters};
use serde_json::{Value, json};

use crate::project::{
    NativeProject, ParameterEndpoint, PreparedNativeProject, ProjectControl, ProjectError,
};
use crate::{NativeError, NativeProcessor};

#[derive(Debug, PartialEq, Eq)]
pub enum AuthorError {
    UnknownType,
    InvalidId,
    MissingNode,
    InvalidPort,
    SignalMismatch,
    OccupiedInput,
    Cycle,
    InvalidParameter,
    InvalidEndpoint,
    DuplicateEndpoint,
    InvalidInstance,
    InvalidHostSlot,
    InvalidControl,
    UnsupportedProject,
    UnconnectedOutput,
    Project(ProjectError),
    Host(NativeError),
    StaleTransaction,
    CaptureBusy,
    InvalidConfiguration,
    InvalidAsset,
    InvalidSampleBinding,
}

/// A catalog node (core kind or official `manifold/*` pack node) carries its
/// catalog entry and is authored by catalog arguments and parameters, even
/// when it runs as `NodeKind::Custom`. A registry-only custom node carries its
/// registered spec and config inside `NodeKind::Custom`.
#[derive(Clone)]
struct AuthoredNode {
    spec: Option<&'static WorkspaceType>,
    kind: NodeKind,
    arguments: [f64; 2],
    implicit_arguments: bool,
}

impl AuthoredNode {
    fn type_id(&self) -> &str {
        match (&self.spec, &self.kind) {
            (Some(spec), _) => spec.id,
            (None, NodeKind::Custom { spec, .. }) => &spec.type_id,
            (None, _) => unreachable!("authored nodes are catalogued or custom"),
        }
    }

    /// Physical bounds of one node-local parameter.
    fn parameter_bounds(&self, id: u32) -> Option<(f64, f64, bool)> {
        if let NodeKind::Custom { spec, .. } = &self.kind {
            return spec.parameter_by_id(id).map(|p| {
                (
                    manifold_core::custom_node::decimal_f64(p.min),
                    manifold_core::custom_node::decimal_f64(p.max),
                    p.discrete,
                )
            });
        }
        workspace_parameter(self.spec?.id, id).map(|p| (p.min, p.max, p.discrete))
    }
}

fn custom_config(config: &[(&str, f64)]) -> Result<CustomNodeConfig, AuthorError> {
    let config = config
        .iter()
        .fold(CustomNodeConfig::new(), |config, &(key, value)| {
            config.with(key, value)
        });
    if !config.valid() {
        return Err(AuthorError::InvalidConfiguration);
    }
    Ok(config)
}

#[derive(Clone, Copy)]
struct Edge {
    from: u32,
    output_port: usize,
    to: u32,
    input_port: usize,
}

fn json_number(value: f64) -> Value {
    if value.fract() == 0.0 && value >= i64::MIN as f64 && value < i64::MAX as f64 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

/// A portable graph-workspace document assembled in Rust before audio starts.
/// Every new node acquires the shared Rust parameter defaults. Export records
/// the complete initial set for portable host state.
#[derive(Clone)]
pub struct GraphWorkspace {
    nodes: BTreeMap<u32, AuthoredNode>,
    edges: BTreeMap<(u32, usize), Edge>,
    parameters: BTreeMap<(u32, u32), f64>,
    // Built-in defaults omitted by an older document stay editable without
    // changing its serialized parameter list until explicitly written.
    implicit_parameters: BTreeSet<(u32, u32)>,
    endpoints: BTreeMap<String, ParameterEndpoint>,
    host_bindings: BTreeMap<u32, (u32, u32)>,
    host_assignments: BTreeMap<u32, Option<String>>,
    explicit_host_bindings: bool,
    controls: BTreeMap<String, ProjectControl>,
    instances: BTreeMap<String, u32>,
    input_source: InputSource,
    io: Option<IoLayout>,
    assets: BTreeMap<u32, Arc<Value>>,
    sample_bindings: BTreeMap<u32, u32>,
    registry: Arc<NodeRegistry>,
}

/// One acknowledged route at a time on a processor prepared from this graph.
/// The caller must hold exclusive processor access between audio blocks.
pub struct LiveGraphSession {
    graph: GraphWorkspace,
    revision: u64,
}

/// A validated graph and its compiled native runtime, built away from audio processing.
/// Keep this object until the host reaches a block boundary.
pub struct PreparedGraphTransaction {
    graph: GraphWorkspace,
    runtime: PreparedNativeProject,
    state_links: Vec<(u64, u64)>,
    base_revision: u64,
}

impl PreparedGraphTransaction {
    /// Inspect the candidate on the control thread before publication.
    pub fn to_project(&self) -> Result<Value, AuthorError> {
        self.graph.to_project()
    }
}

/// The old runtime and authored graph must be retired outside the audio callback.
pub struct RetiredGraphTransaction {
    pub runtime: PreparedNativeProject,
    pub graph: GraphWorkspace,
    state_links: Vec<(u64, u64)>,
}

impl RetiredGraphTransaction {
    pub fn continuity_links(&self) -> &[(u64, u64)] {
        &self.state_links
    }
}

/// A stale compiled candidate stays owned by the caller for off-callback disposal.
pub struct RejectedGraphTransaction {
    pub reason: AuthorError,
    pub prepared: PreparedGraphTransaction,
}

impl std::fmt::Debug for RejectedGraphTransaction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RejectedGraphTransaction")
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

impl LiveGraphSession {
    pub fn new(graph: GraphWorkspace) -> Result<Self, AuthorError> {
        graph.to_project()?;
        Ok(Self { graph, revision: 0 })
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn to_project(&self) -> Result<Value, AuthorError> {
        self.graph.to_project()
    }

    /// Adopt already accepted DSP targets on the control thread. The caller
    /// synchronizes processor access; this never submits another audio edit.
    pub fn adopt_published_parameters(
        &mut self,
        processor: &NativeProcessor,
    ) -> Result<(), AuthorError> {
        let mut graph = self.graph.clone();
        for (parameter, value) in processor
            .host_parameters()
            .iter()
            .zip(processor.current_parameter_values())
        {
            graph.set_parameter(parameter.node as u32, parameter.local_id, f64::from(*value))?;
        }
        if graph.parameters != self.graph.parameters {
            self.graph = graph;
            self.revision += 1;
        }
        Ok(())
    }

    /// Stage arbitrary node, edge, and parameter edits and compile a replacement on
    /// the control thread. Failure leaves both the active runtime and document intact.
    pub fn prepare_transaction(
        &self,
        sample_rate: f32,
        max_frames: usize,
        edit: impl FnOnce(&mut GraphWorkspace) -> Result<(), AuthorError>,
    ) -> Result<PreparedGraphTransaction, AuthorError> {
        let mut graph = self.graph.clone();
        edit(&mut graph)?;
        let state_links = self.graph.state_links_to(&graph);
        let bytes = graph.to_project_json()?;
        let mut runtime = NativeProject::parse_with_registry(&bytes, &graph.registry)
            .map_err(AuthorError::Project)?
            .prepare_with_state(sample_rate, max_frames)
            .map_err(AuthorError::Project)?;
        runtime
            .plan_parameter_inheritance(&self.graph.to_project_json()?)
            .map_err(AuthorError::Project)?;
        Ok(PreparedGraphTransaction {
            graph,
            runtime,
            state_links,
            base_revision: self.revision,
        })
    }

    /// Publish at a block boundary. No graph compilation, allocation, or retirement
    /// happens here; the caller drops the returned old state on its control thread.
    // The rejection hands the prepared transaction back by value; boxing it would
    // allocate on the publish path, which must stay allocation-free.
    #[allow(clippy::result_large_err)]
    pub fn publish_transaction(
        &mut self,
        active: &mut PreparedNativeProject,
        next: PreparedGraphTransaction,
    ) -> Result<RetiredGraphTransaction, RejectedGraphTransaction> {
        if next.base_revision != self.revision {
            return Err(RejectedGraphTransaction {
                reason: AuthorError::StaleTransaction,
                prepared: next,
            });
        }
        if !next.runtime.live_history_ready_from(active) {
            return Err(RejectedGraphTransaction {
                reason: AuthorError::CaptureBusy,
                prepared: next,
            });
        }
        let mut next_runtime = next.runtime;
        next_runtime.adopt_live_replacement_from(active, false);
        let runtime = active.publish_replacement(next_runtime);
        let graph = std::mem::replace(&mut self.graph, next.graph);
        self.revision += 1;
        Ok(RetiredGraphTransaction {
            runtime,
            graph,
            state_links: next.state_links,
        })
    }

    pub fn route(
        &mut self,
        processor: &mut NativeProcessor,
        to: u32,
        input: &str,
        from: Option<(u32, &str)>,
    ) -> Result<Value, AuthorError> {
        self.route_with_control(processor, None, to, input, from)
    }

    /// Save a project control with the one route that the prepared host accepts.
    pub fn route_control(
        &mut self,
        processor: &mut NativeProcessor,
        control_path: &str,
        control_value: f64,
        to: u32,
        input: &str,
        from: Option<(u32, &str)>,
    ) -> Result<Value, AuthorError> {
        self.route_with_control(
            processor,
            Some((control_path, control_value)),
            to,
            input,
            from,
        )
    }

    fn route_with_control(
        &mut self,
        processor: &mut NativeProcessor,
        control: Option<(&str, f64)>,
        to: u32,
        input: &str,
        from: Option<(u32, &str)>,
    ) -> Result<Value, AuthorError> {
        let mut staged = self.graph.clone();
        if let Some((path, value)) = control {
            staged.set_control(path, value)?;
        }
        staged.disconnect(to, input)?;
        if let Some((source, output)) = from {
            staged.connect(source, output, to, input)?;
        }
        let project = staged.to_project()?;
        let target = staged.nodes.get(&to).ok_or(AuthorError::MissingNode)?;
        let input_port = (0..target.kind.input_port_count())
            .find(|&index| target.kind.input_port_name(index).as_deref() == Some(input))
            .ok_or(AuthorError::InvalidPort)?;
        let source = from.map(|(id, output)| {
            let node = staged.nodes.get(&id).expect("validated source");
            let output_port = (0..node.kind.output_port_count())
                .find(|&index| node.kind.output_port_name(index) == Some(output))
                .expect("validated output");
            (id.into(), output_port)
        });
        processor
            .set_route_from(to.into(), input_port, source)
            .map_err(AuthorError::Host)?;
        self.graph = staged;
        self.revision += 1;
        Ok(project)
    }

    /// Resolve a portable path and apply its numeric parameter between audio blocks.
    pub fn parameter_path(
        &mut self,
        processor: &mut NativeProcessor,
        path: &str,
        value: f64,
    ) -> Result<Value, AuthorError> {
        let mut staged = self.graph.clone();
        let endpoint = staged
            .find_parameter(path)
            .ok_or(AuthorError::InvalidEndpoint)?;
        let (node, id) = (endpoint.node, endpoint.id);
        staged.set_parameter_path(path, value)?;
        let project = staged.to_project()?;
        if !processor.set_parameter(node.into(), id, value as f32) {
            return Err(AuthorError::InvalidParameter);
        }
        self.graph = staged;
        self.revision += 1;
        Ok(project)
    }

    /// Save a project control with its derived DSP parameter after host acceptance.
    pub fn parameter_control(
        &mut self,
        processor: &mut NativeProcessor,
        control_path: &str,
        control_value: f64,
        node: u32,
        id: u32,
        parameter_value: f64,
    ) -> Result<Value, AuthorError> {
        let mut staged = self.graph.clone();
        staged.set_control(control_path, control_value)?;
        staged.set_parameter(node, id, parameter_value)?;
        let project = staged.to_project()?;
        if !processor.set_parameter(node.into(), id, parameter_value as f32) {
            return Err(AuthorError::InvalidParameter);
        }
        self.graph = staged;
        self.revision += 1;
        Ok(project)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputSource {
    #[default]
    None,
    External,
}

impl InputSource {
    fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::External => "external",
        }
    }
}

impl Default for GraphWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl GraphWorkspace {
    fn state_links_to(&self, next: &Self) -> Vec<(u64, u64)> {
        let old_named: BTreeSet<u32> = self.instances.values().copied().collect();
        next.nodes
            .iter()
            .filter_map(|(&new_id, node)| {
                let old_id =
                    if let Some((path, _)) = next.instances.iter().find(|(_, id)| **id == new_id) {
                        self.instances.get(path).copied()
                    } else if !old_named.contains(&new_id) {
                        Some(new_id)
                    } else {
                        None
                    }?;
                (self.nodes.get(&old_id)?.type_id() == node.type_id())
                    .then_some((u64::from(new_id), u64::from(old_id)))
            })
            .collect()
    }

    pub fn new() -> Self {
        Self::with_registry(Arc::new(NodeRegistry::new()))
    }

    /// An empty graph whose `add`, `connect`, `set_parameter` and export also
    /// accept the custom node types registered in `registry`.
    pub fn with_registry(registry: Arc<NodeRegistry>) -> Self {
        let mut graph = Self {
            nodes: BTreeMap::new(),
            edges: BTreeMap::new(),
            parameters: BTreeMap::new(),
            implicit_parameters: BTreeSet::new(),
            endpoints: BTreeMap::new(),
            host_bindings: BTreeMap::new(),
            host_assignments: BTreeMap::new(),
            explicit_host_bindings: false,
            controls: BTreeMap::new(),
            instances: BTreeMap::new(),
            input_source: InputSource::None,
            io: None,
            assets: BTreeMap::new(),
            sample_bindings: BTreeMap::new(),
            registry,
        };
        graph.insert(1, "input.raw").expect("core input type");
        graph.insert(3, "output").expect("core output type");
        graph
    }

    /// Rehydrate a portable authored graph and its immutable PCM resources.
    pub fn from_project_json(bytes: &[u8]) -> Result<Self, AuthorError> {
        Self::from_project_json_with_registry(bytes, Arc::new(NodeRegistry::new()))
    }

    pub fn from_project_json_with_registry(
        bytes: &[u8],
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, AuthorError> {
        let document: Value =
            serde_json::from_slice(bytes).map_err(|_| AuthorError::UnsupportedProject)?;
        Self::from_project_with_registry(&document, registry)
    }

    pub fn from_project(document: &Value) -> Result<Self, AuthorError> {
        Self::from_project_with_registry(document, Arc::new(NodeRegistry::new()))
    }

    pub fn from_project_with_registry(
        document: &Value,
        registry: Arc<NodeRegistry>,
    ) -> Result<Self, AuthorError> {
        let bytes = serde_json::to_vec(document).map_err(|_| AuthorError::UnsupportedProject)?;
        NativeProject::parse_with_registry(&bytes, &registry).map_err(AuthorError::Project)?;
        let root = document
            .as_object()
            .ok_or(AuthorError::UnsupportedProject)?;
        if root.keys().any(|key| {
            ![
                "format",
                "schemaVersion",
                "projectId",
                "signal",
                "endpoints",
                "hostBindings",
                "hostAssignments",
                "controls",
                "instances",
                "assets",
                "sampleBindings",
            ]
            .contains(&key.as_str())
        }) {
            return Err(AuthorError::UnsupportedProject);
        }
        let signal = root["signal"]
            .as_object()
            .ok_or(AuthorError::UnsupportedProject)?;
        if signal.keys().any(|key| {
            ![
                "inputs",
                "outputs",
                "inputSource",
                "nodes",
                "connections",
                "initialParameters",
                "io",
            ]
            .contains(&key.as_str())
        }) {
            return Err(AuthorError::UnsupportedProject);
        }
        let mut graph = Self::with_registry(registry);
        let source = signal
            .get("inputSource")
            .and_then(Value::as_str)
            .unwrap_or("none");
        graph.set_input_source(match source {
            "none" => InputSource::None,
            "external" => InputSource::External,
            _ => return Err(AuthorError::UnsupportedProject),
        });
        let entries = signal["nodes"]
            .as_array()
            .ok_or(AuthorError::UnsupportedProject)?;
        for entry in entries {
            let node = entry.as_object().ok_or(AuthorError::UnsupportedProject)?;
            let id = node["id"].as_u64().ok_or(AuthorError::UnsupportedProject)? as u32;
            let kind = node["type"]
                .as_str()
                .ok_or(AuthorError::UnsupportedProject)?;
            let Some(spec) = workspace_type(kind) else {
                // The reader checked the registered type, config and any
                // embedded spec; the authored graph keeps type and config.
                let config: Vec<(String, f64)> = node
                    .get("config")
                    .map(CustomNodeConfig::from_json)
                    .transpose()
                    .map_err(|_| AuthorError::InvalidConfiguration)?
                    .unwrap_or_default()
                    .values;
                let config: Vec<(&str, f64)> = config
                    .iter()
                    .map(|(key, value)| (key.as_str(), *value))
                    .collect();
                graph.add_with_config(id, kind, &config)?;
                continue;
            };
            let expected_keys = if kind == "granulator" && node.len() == 2 {
                2
            } else {
                2 + spec.arg_count as usize
            };
            let arguments = [
                node.get("a").and_then(Value::as_f64).unwrap_or(spec.a),
                node.get("b").and_then(Value::as_f64).unwrap_or(spec.b),
            ];
            if node.len() != expected_keys || !spec.valid_arguments(arguments) {
                return Err(AuthorError::UnsupportedProject);
            }
            if id == 1 || id == 3 {
                if kind != if id == 1 { "input.raw" } else { "output" } {
                    return Err(AuthorError::UnsupportedProject);
                }
            } else {
                graph.add(id, kind)?;
                graph.set_arguments(id, arguments)?;
                if expected_keys == 2 && spec.arg_count != 0 {
                    graph
                        .nodes
                        .get_mut(&id)
                        .ok_or(AuthorError::MissingNode)?
                        .implicit_arguments = true;
                }
            }
        }
        if entries.len() != graph.nodes.len() {
            return Err(AuthorError::UnsupportedProject);
        }
        for edge in signal["connections"]
            .as_array()
            .ok_or(AuthorError::UnsupportedProject)?
        {
            let from = edge["from"]
                .as_u64()
                .ok_or(AuthorError::UnsupportedProject)? as u32;
            let to = edge["to"].as_u64().ok_or(AuthorError::UnsupportedProject)? as u32;
            let output_port = edge.get("outputPort").and_then(Value::as_u64).unwrap_or(0) as usize;
            let input_port = edge["inputPort"]
                .as_u64()
                .ok_or(AuthorError::UnsupportedProject)? as usize;
            let source = graph.nodes.get(&from).ok_or(AuthorError::MissingNode)?;
            let target = graph.nodes.get(&to).ok_or(AuthorError::MissingNode)?;
            let output = source
                .kind
                .output_port_label(output_port)
                .ok_or(AuthorError::InvalidPort)?;
            let input = target
                .kind
                .input_port_name(input_port)
                .ok_or(AuthorError::InvalidPort)?;
            graph.connect(from, &output, to, &input)?;
        }
        // NativeProject validated the allowed omissions before import.
        graph.implicit_parameters = graph
            .parameters
            .keys()
            .copied()
            .filter(|(node, _)| graph.nodes[node].spec.is_some())
            .collect();
        for parameter in signal["initialParameters"]
            .as_array()
            .ok_or(AuthorError::UnsupportedProject)?
        {
            let node = parameter["nodeId"]
                .as_u64()
                .ok_or(AuthorError::UnsupportedProject)? as u32;
            let id = parameter["id"]
                .as_u64()
                .ok_or(AuthorError::UnsupportedProject)? as u32;
            let value = parameter["value"]
                .as_f64()
                .ok_or(AuthorError::UnsupportedProject)?;
            graph.set_parameter(node, id, value)?;
        }
        for endpoint in root
            .get("endpoints")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            graph.register_parameter(
                endpoint["path"]
                    .as_str()
                    .ok_or(AuthorError::UnsupportedProject)?,
                endpoint["nodeId"]
                    .as_u64()
                    .ok_or(AuthorError::UnsupportedProject)? as u32,
                endpoint["id"]
                    .as_u64()
                    .ok_or(AuthorError::UnsupportedProject)? as u32,
                endpoint["min"]
                    .as_f64()
                    .ok_or(AuthorError::UnsupportedProject)?,
                endpoint["max"]
                    .as_f64()
                    .ok_or(AuthorError::UnsupportedProject)?,
                endpoint["default"]
                    .as_f64()
                    .ok_or(AuthorError::UnsupportedProject)?,
            )?;
        }
        for binding in root
            .get("hostBindings")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            graph.bind_host_slot(
                binding["slot"]
                    .as_u64()
                    .ok_or(AuthorError::UnsupportedProject)? as u32,
                binding["nodeId"]
                    .as_u64()
                    .ok_or(AuthorError::UnsupportedProject)? as u32,
                binding["id"]
                    .as_u64()
                    .ok_or(AuthorError::UnsupportedProject)? as u32,
            )?;
        }
        for control in root
            .get("controls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let path = control["path"]
                .as_str()
                .ok_or(AuthorError::UnsupportedProject)?;
            graph.register_control(
                path,
                control["min"]
                    .as_f64()
                    .ok_or(AuthorError::UnsupportedProject)?,
                control["max"]
                    .as_f64()
                    .ok_or(AuthorError::UnsupportedProject)?,
                control["default"]
                    .as_f64()
                    .ok_or(AuthorError::UnsupportedProject)?,
                control["discrete"]
                    .as_bool()
                    .ok_or(AuthorError::UnsupportedProject)?,
            )?;
            graph.set_control(
                path,
                control["value"]
                    .as_f64()
                    .ok_or(AuthorError::UnsupportedProject)?,
            )?;
        }
        for instance in root
            .get("instances")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            graph.register_instance(
                instance["path"]
                    .as_str()
                    .ok_or(AuthorError::UnsupportedProject)?,
                instance["nodeId"]
                    .as_u64()
                    .ok_or(AuthorError::UnsupportedProject)? as u32,
            )?;
        }
        for asset in root
            .get("assets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let node_id = asset
                .get("nodeId")
                .and_then(Value::as_u64)
                .ok_or(AuthorError::UnsupportedProject)? as u32;
            graph.assets.insert(node_id, Arc::new(asset.clone()));
        }
        for binding in root
            .get("sampleBindings")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let node_id = binding
                .get("nodeId")
                .and_then(Value::as_u64)
                .ok_or(AuthorError::UnsupportedProject)? as u32;
            let source_node_id = binding
                .get("sourceNodeId")
                .and_then(Value::as_u64)
                .ok_or(AuthorError::UnsupportedProject)? as u32;
            graph.sample_bindings.insert(node_id, source_node_id);
        }
        if let Some(value) = signal.get("io") {
            let description = GraphDescription {
                nodes: graph
                    .nodes
                    .iter()
                    .map(|(&id, n)| NodeSpec {
                        id: id.into(),
                        kind: n.kind.clone(),
                    })
                    .collect(),
                connections: vec![],
            };
            graph.io = Some(
                IoLayout::from_json(value, &description)
                    .map_err(|_| AuthorError::UnsupportedProject)?,
            );
        }
        graph.to_project()?;
        graph.explicit_host_bindings =
            root.contains_key("hostBindings") || root.contains_key("hostAssignments");
        graph.host_assignments.clear();
        if let Some(assignments) = root.get("hostAssignments").and_then(Value::as_array) {
            graph.host_assignments = assignments
                .iter()
                .map(|a| {
                    let slot =
                        a.get("slot")
                            .and_then(Value::as_u64)
                            .ok_or(AuthorError::UnsupportedProject)? as u32;
                    Ok((
                        slot,
                        a.get("path").and_then(Value::as_str).map(str::to_owned),
                    ))
                })
                .collect::<Result<_, AuthorError>>()?;
        }
        Ok(graph)
    }

    pub fn set_input_source(&mut self, source: InputSource) {
        self.input_source = source;
    }

    /// Explicit host bus/channel routes, validated before replacing the layout.
    pub fn set_io_layout(&mut self, layout: IoLayout) -> Result<(), AuthorError> {
        let description = GraphDescription {
            nodes: self
                .nodes
                .iter()
                .map(|(&id, n)| NodeSpec {
                    id: id.into(),
                    kind: n.kind.clone(),
                })
                .collect(),
            connections: vec![],
        };
        layout
            .validate(&description)
            .map_err(|_| AuthorError::InvalidPort)?;
        self.io = Some(layout);
        Ok(())
    }

    pub fn io_layout(&self) -> Option<&IoLayout> {
        self.io.as_ref()
    }

    fn insert(&mut self, id: u32, type_id: &str) -> Result<(), AuthorError> {
        let Some(spec) = workspace_type(type_id) else {
            return self.insert_custom(id, type_id, CustomNodeConfig::new());
        };
        let kind = crate::workspace_node_kind(spec, spec.a as f32, spec.b as f32)
            .ok_or(AuthorError::UnknownType)?;
        if !spec.matches_kind(&kind) {
            return Err(AuthorError::UnknownType);
        }
        let custom_params: Option<Vec<(u32, f64)>> = match &kind {
            NodeKind::Custom { spec, .. } => Some(
                spec.parameters
                    .iter()
                    .map(|p| (p.id, manifold_core::custom_node::decimal_f64(p.default)))
                    .collect(),
            ),
            _ => None,
        };
        self.nodes.insert(
            id,
            AuthoredNode {
                spec: Some(spec),
                kind,
                arguments: [spec.a, spec.b],
                implicit_arguments: false,
            },
        );
        if let Some(params) = custom_params {
            for (param_id, default) in params {
                self.parameters.insert((id, param_id), default);
            }
        } else {
            for parameter in workspace_parameters(type_id) {
                self.parameters
                    .insert((id, parameter.id), parameter.default);
            }
        }
        Ok(())
    }

    fn insert_custom(
        &mut self,
        id: u32,
        type_id: &str,
        config: CustomNodeConfig,
    ) -> Result<(), AuthorError> {
        let factory = self.registry.get(type_id).ok_or(AuthorError::UnknownType)?;
        let spec = Arc::new(factory.spec().clone());
        for parameter in &spec.parameters {
            self.parameters
                .insert((id, parameter.id), f64::from(parameter.default));
        }
        self.nodes.insert(
            id,
            AuthoredNode {
                spec: None,
                kind: NodeKind::Custom { spec, config },
                arguments: [0.0; 2],
                implicit_arguments: false,
            },
        );
        Ok(())
    }

    /// Custom node factories this graph resolves non-catalog types through.
    pub fn registry(&self) -> &Arc<NodeRegistry> {
        &self.registry
    }
    pub fn add(&mut self, id: u32, type_id: &str) -> Result<(), AuthorError> {
        if id == 0 || self.nodes.contains_key(&id) || id == 1 || id == 3 || type_id == "output" {
            return Err(AuthorError::InvalidId);
        }
        self.insert(id, type_id)
    }

    pub fn find(&self, id: u32) -> Option<&str> {
        self.nodes.get(&id).map(AuthoredNode::type_id)
    }

    /// What node `id`'s type opts into (none for a missing node).
    pub fn capabilities(&self, id: u32) -> NodeCapabilities {
        self.find(id).map_or(NodeCapabilities::NONE, |type_id| {
            crate::capabilities::node_capabilities(type_id, &self.registry)
        })
    }

    pub fn add_with_config(
        &mut self,
        id: u32,
        type_id: &str,
        config: &[(&str, f64)],
    ) -> Result<(), AuthorError> {
        let Some(spec) = workspace_type(type_id) else {
            let config = custom_config(config)?;
            if !self.registry.contains(type_id) {
                return Err(AuthorError::UnknownType);
            }
            self.add(id, type_id)?;
            return self.configure_custom(id, config);
        };
        let arguments = spec
            .configure([spec.a, spec.b], config)
            .ok_or(AuthorError::InvalidConfiguration)?;
        self.add(id, type_id)?;
        self.set_arguments(id, arguments)
    }

    /// Built-in nodes map `config` onto their catalog arguments. A custom
    /// node merges it into the factory config passed to `prepare`.
    pub fn configure(&mut self, id: u32, config: &[(&str, f64)]) -> Result<(), AuthorError> {
        let node = self.nodes.get(&id).ok_or(AuthorError::MissingNode)?;
        let Some(spec) = node.spec else {
            let NodeKind::Custom {
                config: current, ..
            } = &node.kind
            else {
                return Err(AuthorError::InvalidConfiguration);
            };
            let merged = config
                .iter()
                .fold(current.clone(), |merged, &(key, value)| {
                    merged.with(key, value)
                });
            if !merged.valid() {
                return Err(AuthorError::InvalidConfiguration);
            }
            return self.configure_custom(id, merged);
        };
        let arguments = spec
            .configure(node.arguments, config)
            .ok_or(AuthorError::InvalidConfiguration)?;
        self.set_arguments(id, arguments)
    }

    /// Config values named after a parameter also set that parameter, the
    /// same starting value the project reader gives it.
    fn configure_custom(&mut self, id: u32, config: CustomNodeConfig) -> Result<(), AuthorError> {
        let node = self.nodes.get_mut(&id).ok_or(AuthorError::MissingNode)?;
        let NodeKind::Custom {
            spec,
            config: current,
        } = &mut node.kind
        else {
            return Err(AuthorError::InvalidConfiguration);
        };
        let mut values = Vec::new();
        for (key, value) in &config.values {
            let Some(param) = spec.parameter_by_name(key) else {
                continue;
            };
            if *value < f64::from(param.min)
                || *value > f64::from(param.max)
                || param.discrete && value.fract() != 0.0
            {
                return Err(AuthorError::InvalidConfiguration);
            }
            values.push((param.id, *value));
        }
        *current = config;
        for (parameter, value) in values {
            self.parameters.insert((id, parameter), value);
        }
        Ok(())
    }

    /// Stereo f32 bytes every capture ring and loop layer in this graph
    /// prepares at `sample_rate`, sized by the looper pack that owns them.
    pub fn capture_ring_bytes(&self, sample_rate: f32) -> Result<usize, GraphError> {
        if !sample_rate.is_finite() || sample_rate <= 1.0 {
            return Err(GraphError::InvalidPreparation);
        }
        self.nodes.iter().try_fold(0usize, |total, (&id, node)| {
            let NodeKind::Custom { spec, config } = &node.kind else {
                return Ok(total);
            };
            let Some((seconds, rings)) =
                manifold_node::protocol::looper::ring_storage(&spec.type_id, config)
            else {
                return Ok(total);
            };
            if !seconds.is_finite() || seconds <= 0.0 {
                return Err(GraphError::InvalidParameter(id.into()));
            }
            let frames = (sample_rate * seconds).round();
            if !frames.is_finite() || frames >= (usize::MAX / 24) as f32 {
                return Err(GraphError::ResourceSizeOverflow);
            }
            total
                .checked_add((frames as usize).max(1) * 8 * rings)
                .ok_or(GraphError::ResourceSizeOverflow)
        })
    }

    fn set_arguments(&mut self, id: u32, arguments: [f64; 2]) -> Result<(), AuthorError> {
        let node = self.nodes.get_mut(&id).ok_or(AuthorError::MissingNode)?;
        let spec = node.spec.ok_or(AuthorError::InvalidConfiguration)?;
        if !spec.valid_arguments(arguments) {
            return Err(AuthorError::InvalidConfiguration);
        }
        let kind = crate::workspace_node_kind(spec, arguments[0] as f32, arguments[1] as f32)
            .ok_or(AuthorError::InvalidConfiguration)?;
        if spec.id == "mixer" {
            let inputs = arguments[0] as u32;
            let valid = |parameter: u32| {
                manifold_core::parameter_catalog::mixer_parameter(inputs as usize, parameter)
                    .is_some()
            };
            if self
                .edges
                .values()
                .any(|edge| edge.to == id && edge.input_port >= inputs as usize)
                || self
                    .endpoints
                    .values()
                    .any(|endpoint| endpoint.node == id && !valid(endpoint.id))
                || self
                    .host_bindings
                    .values()
                    .any(|&(target, parameter)| target == id && !valid(parameter))
            {
                return Err(AuthorError::InvalidConfiguration);
            }
            self.parameters
                .retain(|(node_id, parameter), _| *node_id != id || valid(*parameter));
            for parameter in
                manifold_core::parameter_catalog::configured_mixer_parameters(inputs as usize)
            {
                self.parameters
                    .entry((id, parameter.id))
                    .or_insert(parameter.default);
            }
        }
        node.arguments = arguments;
        node.implicit_arguments = false;
        node.kind = kind;
        Ok(())
    }

    /// Copies caller PCM into a portable immutable asset on the control thread.
    pub fn set_sample_asset(
        &mut self,
        node: u32,
        stereo: &[f32],
        source_rate: u32,
        label: &str,
    ) -> Result<(), AuthorError> {
        if !self.capabilities(node).accepts_pcm_asset
            || self.sample_bindings.contains_key(&node)
            || !(8000..=384000).contains(&source_rate)
            || stereo.is_empty()
            || !stereo.len().is_multiple_of(2)
            || stereo.iter().any(|value| !value.is_finite())
        {
            return Err(AuthorError::InvalidAsset);
        }
        let bytes: Vec<u8> = stereo
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        self.assets.insert(
            node,
            Arc::new(
                json!({"nodeId":node,"sourceRate":source_rate,"frames":stereo.len()/2,
            "label":label,"pcmF32Base64":STANDARD.encode(bytes)}),
            ),
        );
        Ok(())
    }

    pub fn remove_sample_asset(&mut self, node: u32) -> bool {
        let removed = self.assets.remove(&node).is_some();
        if removed {
            self.sample_bindings.retain(|_, source| *source != node);
        }
        removed
    }

    pub fn bind_sample_asset(&mut self, source: u32, target: u32) -> Result<(), AuthorError> {
        if source == target
            || !self.capabilities(source).supports_sample_sharing
            || !self.capabilities(target).supports_sample_sharing
            || !self.assets.contains_key(&source)
            || self.assets.contains_key(&target)
        {
            return Err(AuthorError::InvalidSampleBinding);
        }
        self.sample_bindings.insert(target, source);
        Ok(())
    }

    pub fn unbind_sample_asset(&mut self, target: u32) -> bool {
        self.sample_bindings.remove(&target).is_some()
    }

    pub fn register_instance(&mut self, path: &str, node: u32) -> Result<(), AuthorError> {
        let valid_path = path.starts_with('/')
            && path[1..].split('/').all(|segment| {
                !segment.is_empty()
                    && segment
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
            });
        if !valid_path
            || !self.nodes.contains_key(&node)
            || self.instances.contains_key(path)
            || self.instances.values().any(|old| *old == node)
        {
            return Err(AuthorError::InvalidInstance);
        }
        self.instances.insert(path.to_owned(), node);
        Ok(())
    }

    pub fn find_instance(&self, path: &str) -> Option<u32> {
        self.instances.get(path).copied()
    }

    pub fn unregister_instance(&mut self, path: &str) -> bool {
        self.instances.remove(path).is_some()
    }

    pub fn remove(&mut self, id: u32) -> Result<(), AuthorError> {
        if self.io.as_ref().is_some_and(|io| {
            io.input_bindings.iter().any(|b| b.node == u64::from(id))
                || io
                    .output_bindings
                    .iter()
                    .flatten()
                    .any(|b| b.node == u64::from(id))
        }) {
            return Err(AuthorError::InvalidPort);
        }
        if id == 1 || id == 3 {
            return Err(AuthorError::InvalidId);
        }
        if self.nodes.remove(&id).is_none() {
            return Err(AuthorError::MissingNode);
        }
        self.edges
            .retain(|_, edge| edge.from != id && edge.to != id);
        self.parameters.retain(|&(node, _), _| node != id);
        self.implicit_parameters.retain(|&(node, _)| node != id);
        for (&slot, &(node, local)) in &self.host_bindings {
            if node == id {
                self.host_assignments.entry(slot).or_insert_with(|| {
                    self.endpoints
                        .values()
                        .find(|p| p.node == node && p.id == local)
                        .map(|p| p.path.clone())
                });
            }
        }
        self.endpoints.retain(|_, endpoint| endpoint.node != id);
        self.host_bindings.retain(|_, binding| binding.0 != id);
        self.instances.retain(|_, node| *node != id);
        self.remove_sample_asset(id);
        self.sample_bindings.remove(&id);
        Ok(())
    }

    pub fn connect(
        &mut self,
        from: u32,
        output: &str,
        to: u32,
        input: &str,
    ) -> Result<(), AuthorError> {
        let source = self.nodes.get(&from).ok_or(AuthorError::MissingNode)?;
        let target = self.nodes.get(&to).ok_or(AuthorError::MissingNode)?;
        let output_port = (0..source.kind.output_port_count())
            .find(|&index| source.kind.output_port_label(index).as_deref() == Some(output))
            .ok_or(AuthorError::InvalidPort)?;
        let input_port = (0..target.kind.input_port_count())
            .find(|&index| target.kind.input_port_name(index).as_deref() == Some(input))
            .ok_or(AuthorError::InvalidPort)?;
        if source.kind.output_port_signal(output_port) != target.kind.input_port_signal(input_port)
        {
            return Err(AuthorError::SignalMismatch);
        }
        if self.edges.contains_key(&(to, input_port)) {
            return Err(AuthorError::OccupiedInput);
        }
        let mut descendants = BTreeSet::from([to]);
        let mut queue = vec![to];
        while let Some(node) = queue.pop() {
            for edge in self.edges.values().filter(|edge| edge.from == node) {
                if descendants.insert(edge.to) {
                    queue.push(edge.to);
                }
            }
        }
        if descendants.contains(&from) {
            return Err(AuthorError::Cycle);
        }
        self.edges.insert(
            (to, input_port),
            Edge {
                from,
                output_port,
                to,
                input_port,
            },
        );
        Ok(())
    }

    pub fn disconnect(&mut self, to: u32, input: &str) -> Result<(), AuthorError> {
        let target = self.nodes.get(&to).ok_or(AuthorError::MissingNode)?;
        let input_port = (0..target.kind.input_port_count())
            .find(|&index| target.kind.input_port_name(index).as_deref() == Some(input))
            .ok_or(AuthorError::InvalidPort)?;
        self.edges.remove(&(to, input_port));
        Ok(())
    }

    pub fn set_parameter(&mut self, node: u32, id: u32, value: f64) -> Result<(), AuthorError> {
        let (min, max, discrete) = self
            .nodes
            .get(&node)
            .ok_or(AuthorError::MissingNode)?
            .parameter_bounds(id)
            .ok_or(AuthorError::InvalidParameter)?;
        if !self.parameters.contains_key(&(node, id))
            || !value.is_finite()
            || value < min
            || value > max
            || (discrete && value.fract() != 0.0)
            || self.endpoints.values().any(|endpoint| {
                endpoint.node == node
                    && endpoint.id == id
                    && (value < endpoint.min || value > endpoint.max)
            })
        {
            return Err(AuthorError::InvalidParameter);
        }
        self.parameters.insert((node, id), value);
        self.implicit_parameters.remove(&(node, id));
        Ok(())
    }

    pub fn register_parameter(
        &mut self,
        path: &str,
        node: u32,
        id: u32,
        min: f64,
        max: f64,
        default: f64,
    ) -> Result<(), AuthorError> {
        let valid_path = path.starts_with('/')
            && path[1..].split('/').all(|segment| {
                !segment.is_empty()
                    && segment
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
            });
        let bounds = self
            .nodes
            .get(&node)
            .and_then(|authored| authored.parameter_bounds(id));
        let valid_range = bounds.is_some_and(|(lowest, highest, discrete)| {
            min.is_finite()
                && max.is_finite()
                && default.is_finite()
                && min >= lowest
                && max <= highest
                && (min as f32) < (max as f32)
                && min <= default
                && default <= max
                && (!discrete || [min, max, default].iter().all(|value| value.fract() == 0.0))
        });
        if !valid_path
            || !valid_range
            || !self.parameters.contains_key(&(node, id))
            || self.controls.contains_key(path)
        {
            return Err(AuthorError::InvalidEndpoint);
        }
        if self.endpoints.contains_key(path)
            || self
                .endpoints
                .values()
                .any(|endpoint| endpoint.node == node && endpoint.id == id)
        {
            return Err(AuthorError::DuplicateEndpoint);
        }
        self.endpoints.insert(
            path.to_owned(),
            ParameterEndpoint {
                path: path.to_owned(),
                node,
                id,
                min,
                max,
                default,
            },
        );
        Ok(())
    }

    pub fn find_parameter(&self, path: &str) -> Option<&ParameterEndpoint> {
        self.endpoints.get(path)
    }

    pub fn unregister_parameter(&mut self, path: &str) -> bool {
        self.endpoints.remove(path).is_some()
    }

    pub fn set_parameter_path(&mut self, path: &str, value: f64) -> Result<(), AuthorError> {
        let endpoint = self
            .find_parameter(path)
            .ok_or(AuthorError::InvalidEndpoint)?;
        if !value.is_finite() || value < endpoint.min || value > endpoint.max {
            return Err(AuthorError::InvalidParameter);
        }
        self.set_parameter(endpoint.node, endpoint.id, value)
    }

    pub fn bind_host_slot(&mut self, slot: u32, node: u32, id: u32) -> Result<(), AuthorError> {
        if slot > u32::MAX - crate::parameters::HOST_SLOT_BASE
            || !self.parameters.contains_key(&(node, id))
            || self.host_bindings.contains_key(&slot)
            || self
                .host_bindings
                .values()
                .any(|target| *target == (node, id))
        {
            return Err(AuthorError::InvalidHostSlot);
        }
        if let Some(endpoint) = self
            .endpoints
            .values()
            .find(|p| p.node == node && p.id == id)
        {
            if self
                .host_assignments
                .get(&slot)
                .is_some_and(|path| path.as_deref() != Some(endpoint.path.as_str()))
                || self.host_assignments.iter().any(|(&other, path)| {
                    other != slot && path.as_deref() == Some(endpoint.path.as_str())
                })
            {
                return Err(AuthorError::InvalidHostSlot);
            }
            self.host_assignments
                .insert(slot, Some(endpoint.path.clone()));
        } else if self.host_assignments.contains_key(&slot) {
            return Err(AuthorError::InvalidHostSlot);
        }
        self.explicit_host_bindings = true;
        self.host_bindings.insert(slot, (node, id));
        Ok(())
    }

    pub fn host_slot_for_path(&self, path: &str) -> Option<u32> {
        let endpoint = self.find_parameter(path)?;
        if let Some(slot) = self
            .host_bindings
            .iter()
            .find(|(_, target)| **target == (endpoint.node, endpoint.id))
            .map(|(slot, _)| *slot)
        {
            return Some(slot);
        }
        if self.explicit_host_bindings {
            return None;
        }
        let mut occupied: BTreeSet<u32> = self.host_bindings.keys().copied().collect();
        for target in self.parameters.keys() {
            if self.host_bindings.values().any(|bound| bound == target) {
                continue;
            }
            let slot = (0..=u32::MAX - crate::parameters::HOST_SLOT_BASE)
                .find(|slot| !occupied.contains(slot))?;
            if *target == (endpoint.node, endpoint.id) {
                return Some(slot);
            }
            occupied.insert(slot);
        }
        None
    }

    pub fn unbind_host_slot(&mut self, slot: u32) -> bool {
        if let Some((node, id)) = self.host_bindings.remove(&slot) {
            self.host_assignments.entry(slot).or_insert_with(|| {
                self.endpoints
                    .values()
                    .find(|p| p.node == node && p.id == id)
                    .map(|p| p.path.clone())
            });
            true
        } else {
            false
        }
    }

    pub fn register_control(
        &mut self,
        path: &str,
        min: f64,
        max: f64,
        default: f64,
        discrete: bool,
    ) -> Result<(), AuthorError> {
        let valid_path = path.starts_with('/')
            && path[1..].split('/').all(|segment| {
                !segment.is_empty()
                    && segment
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
            });
        if !valid_path
            || self.controls.contains_key(path)
            || self.endpoints.contains_key(path)
            || ![min, max, default]
                .iter()
                .all(|number| number.is_finite() && number.abs() <= f32::MAX as f64)
            || (min as f32) >= (max as f32)
            || default < min
            || default > max
            || discrete
                && [min, max, default]
                    .iter()
                    .any(|number| number.fract() != 0.0)
        {
            return Err(AuthorError::InvalidControl);
        }
        self.controls.insert(
            path.to_owned(),
            ProjectControl {
                path: path.to_owned(),
                min,
                max,
                default,
                value: default,
                discrete,
            },
        );
        Ok(())
    }

    pub fn set_control(&mut self, path: &str, value: f64) -> Result<(), AuthorError> {
        let control = self
            .controls
            .get_mut(path)
            .ok_or(AuthorError::InvalidControl)?;
        if !value.is_finite()
            || value < control.min
            || value > control.max
            || control.discrete && value.fract() != 0.0
        {
            return Err(AuthorError::InvalidControl);
        }
        control.value = value;
        Ok(())
    }

    pub fn find_control(&self, path: &str) -> Option<&ProjectControl> {
        self.controls.get(path)
    }

    pub fn unregister_control(&mut self, path: &str) -> bool {
        self.controls.remove(path).is_some()
    }

    pub fn to_project(&self) -> Result<Value, AuthorError> {
        if self.io.is_none() && !self.edges.contains_key(&(3, 0)) {
            return Err(AuthorError::UnconnectedOutput);
        }
        let nodes: Vec<_> = self
            .nodes
            .iter()
            .map(|(&id, node)| {
                let mut value = json!({ "id": id, "type": node.type_id() });
                if let (None, NodeKind::Custom { config, .. }) = (&node.spec, &node.kind) {
                    if !config.values.is_empty() {
                        value["config"] = config.to_json();
                    }
                    return value;
                }
                if node.implicit_arguments {
                    return value;
                }
                let arg_count = node.spec.map_or(0, |spec| spec.arg_count);
                if arg_count >= 1 {
                    value["a"] = json_number(node.arguments[0]);
                }
                if arg_count >= 2 {
                    value["b"] = json_number(node.arguments[1]);
                }
                value
            })
            .collect();
        let connections: Vec<_> = self
            .edges
            .values()
            .map(|edge| {
                json!({
                    "from": edge.from, "outputPort": edge.output_port,
                    "to": edge.to, "inputPort": edge.input_port,
                })
            })
            .collect();
        let initial_parameters: Vec<_> = self
            .parameters
            .iter()
            .filter(|(key, _)| !self.implicit_parameters.contains(key))
            .map(|(&(node_id, id), &value)| json!({ "nodeId": node_id, "id": id, "value": json_number(value) }))
            .collect();
        let mut document = json!({
            "format": "manifold.project", "schemaVersion": 1,
            "projectId": "manifold.graph-workspace",
            "signal": { "inputs": 2, "outputs": 2, "inputSource": self.input_source.name(),
                "nodes": nodes, "connections": connections,
                "initialParameters": initial_parameters },
        });
        if let Some(io) = &self.io {
            document["signal"]
                .as_object_mut()
                .unwrap()
                .remove("inputSource");
            document["signal"]["io"] = io.to_json();
            document["signal"]["inputs"] =
                json!(io.inputs.iter().map(|b| b.channels).sum::<usize>());
            document["signal"]["outputs"] =
                json!(io.outputs.iter().map(|b| b.channels).sum::<usize>());
        }
        if !self.endpoints.is_empty() {
            document["endpoints"] = Value::Array(self.endpoints.values().map(|endpoint| json!({
                "path": endpoint.path, "kind": "parameter", "nodeId": endpoint.node,
                "id": endpoint.id, "min": json_number(endpoint.min),
                "max": json_number(endpoint.max), "default": json_number(endpoint.default),
            })).collect());
        }
        if self.explicit_host_bindings || !self.host_bindings.is_empty() {
            document["hostBindings"] = Value::Array(self.host_bindings.iter().map(|(&slot, &(node_id, id))|
                json!({ "slot": slot, "nodeId": node_id, "id": id })
            ).collect());
        }
        if !self.host_assignments.is_empty() {
            document["hostAssignments"] = Value::Array(
                self.host_assignments
                    .iter()
                    .map(|(&slot, path)| {
                        if let Some(path) = path {
                            json!({"slot":slot,"path":path})
                        } else {
                            json!({"slot":slot})
                        }
                    })
                    .collect(),
            );
        }
        if !self.controls.is_empty() {
            document["controls"] = Value::Array(self.controls.values().map(|control| json!({
                "path": control.path, "min": json_number(control.min),
                "max": json_number(control.max), "default": json_number(control.default),
                "value": json_number(control.value), "discrete": control.discrete,
            })).collect());
        }
        if !self.instances.is_empty() {
            document["instances"] = Value::Array(
                self.instances
                    .iter()
                    .map(|(path, node_id)| json!({ "path": path, "nodeId": node_id }))
                    .collect(),
            );
        }
        if !self.assets.is_empty() {
            document["assets"] = Value::Array(
                self.assets
                    .values()
                    .map(|asset| (**asset).clone())
                    .collect(),
            );
        }
        if !self.sample_bindings.is_empty() {
            document["sampleBindings"] = Value::Array(
                self.sample_bindings
                    .iter()
                    .map(|(&node, &source)| json!({"nodeId":node,"sourceNodeId":source}))
                    .collect(),
            );
        }
        let bytes = serde_json::to_vec(&document).map_err(|_| AuthorError::InvalidParameter)?;
        NativeProject::parse_with_registry(&bytes, &self.registry).map_err(AuthorError::Project)?;
        Ok(document)
    }

    pub fn to_project_json(&self) -> Result<Vec<u8>, AuthorError> {
        serde_json::to_vec(&self.to_project()?).map_err(|_| AuthorError::InvalidParameter)
    }
}

#[cfg(test)]
#[path = "author_tests.rs"]
mod tests;
