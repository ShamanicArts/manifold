//! Live route and parameter staging against a prepared graph topology.

use manifold_core::graph::NodeKind;

use crate::capabilities::{node_capabilities, records_takes};

use super::*;

const LIVE_ROUTE_TYPES: &[&str] = &[
    "input.raw",
    "input.sidechain",
    "output",
    "gain",
    "fixed-gain",
    "distortion",
    "svf",
    "modulated-svf",
    "eq8",
    "sum2",
    "oscillator",
    "noise",
    "lfo",
    "modulated-gain",
    "slew-control",
    "attenuverter-bias",
    "sample-hold",
    "cv-mix",
    "cv-compare",
    "cv-range",
    "stereo-widener",
    "midi-input",
    "midi-transpose",
    "midi-switch",
    "voice-synth",
    "loop-capture",
    "loop-layer",
    "playback-gate",
    "transport-state",
    "record-state",
    "record-mode-policy",
    "musical-quantizer",
    "tempo-inference",
    "forward-commit-scheduler",
    "control-value",
    "mid-side",
    "cv-math",
    "cv-curve",
    "cv-select",
    "audio-switch",
    "cv-convert",
    "clock",
    "ramp",
    "edge-detector",
    "signal-analysis",
    "comb",
    "allpass",
    "frequency-shift",
    "voice-allocator",
    "cv-feedback",
    "partial-set",
    "partial-shape",
    "partial-drive",
    "partial-morph",
    "temporal-resynth",
    "keytrack",
    "pitch-motion",
    "midi-cc",
    "midi-bend",
    "control-input",
    "link-clock",
];

impl NativeProject {
    pub fn supports_live_routes(&self) -> bool {
        self.graph.nodes.len() <= 16
            // Only loop recorders may carry assets: their takes stay with the
            // running ring while a cable moves.
            && self.assets.iter().all(|asset| {
                self.graph.nodes.iter().any(|node| {
                    let type_id = match &node.kind {
                        NodeKind::Custom { spec, .. } => Some(spec.type_id.as_str()),
                        kind => kind.workspace_type_id(),
                    };
                    node.id == u64::from(asset.node)
                        && type_id.is_some_and(|id| {
                            records_takes(node_capabilities(id, &self.registry))
                        })
                })
            })
            && self.targets.is_empty()
            && self.temporal.is_empty()
            && self.graph.nodes.iter().all(|node| {
                matches!(node.kind, NodeKind::Custom { .. })
                    || node
                        .kind
                        .workspace_type_id()
                        .is_some_and(|id| LIVE_ROUTE_TYPES.contains(&id))
            })
    }

    /// Validate a named route against the current compiled order, then export
    /// only its changed edge. Call on a control thread before submitting it.
    pub fn stage_live_route(
        bytes: &[u8],
        to: u32,
        input: &str,
        from: Option<(u32, &str)>,
        rate: f32,
        frames: usize,
    ) -> Result<StagedRoute, ProjectError> {
        Self::stage_live_route_with_registry(bytes, to, input, from, rate, frames, empty_registry())
    }

    pub fn stage_live_route_with_registry(
        bytes: &[u8],
        to: u32,
        input: &str,
        from: Option<(u32, &str)>,
        rate: f32,
        frames: usize,
        registry: &Arc<NodeRegistry>,
    ) -> Result<StagedRoute, ProjectError> {
        let current = Self::parse_with_registry(bytes, registry)?;
        if !current.supports_live_routes() {
            return Err(ProjectError::Invalid("live route graph"));
        }
        let target = current
            .graph
            .nodes
            .iter()
            .find(|node| node.id == u64::from(to))
            .ok_or(ProjectError::Invalid("route target"))?;
        let input_port = (0..target.kind.input_port_count())
            .find(|&port| target.kind.input_port_name(port).as_deref() == Some(input))
            .ok_or(ProjectError::Invalid("route input"))?;
        let source = if let Some((from, output)) = from {
            let node = current
                .graph
                .nodes
                .iter()
                .find(|node| node.id == u64::from(from))
                .ok_or(ProjectError::Invalid("route source"))?;
            let port = (0..node.kind.output_port_count())
                .find(|&port| node.kind.output_port_label(port).as_deref() == Some(output))
                .ok_or(ProjectError::Invalid("route output"))?;
            Some((from, port))
        } else {
            None
        };
        Self::stage_live_route_ports(current, to, input_port, source, rate, frames)
    }

    /// The numeric-port form used by language-neutral script host commands.
    /// Validate ports against the same node catalog as named host edits.
    pub fn stage_live_route_ports_from_document(
        bytes: &[u8],
        to: u32,
        input_port: usize,
        source: Option<(u32, usize)>,
        rate: f32,
        frames: usize,
    ) -> Result<StagedRoute, ProjectError> {
        Self::stage_live_route_ports_from_document_with_registry(
            bytes,
            to,
            input_port,
            source,
            rate,
            frames,
            empty_registry(),
        )
    }

    pub fn stage_live_route_ports_from_document_with_registry(
        bytes: &[u8],
        to: u32,
        input_port: usize,
        source: Option<(u32, usize)>,
        rate: f32,
        frames: usize,
        registry: &Arc<NodeRegistry>,
    ) -> Result<StagedRoute, ProjectError> {
        let current = Self::parse_with_registry(bytes, registry)?;
        if !current.supports_live_routes() {
            return Err(ProjectError::Invalid("live route graph"));
        }
        let target = current
            .graph
            .nodes
            .iter()
            .find(|node| node.id == u64::from(to))
            .ok_or(ProjectError::Invalid("route target"))?;
        if input_port >= target.kind.input_port_count() {
            return Err(ProjectError::Invalid("route input"));
        }
        if let Some((from, output_port)) = source {
            let node = current
                .graph
                .nodes
                .iter()
                .find(|node| node.id == u64::from(from))
                .ok_or(ProjectError::Invalid("route source"))?;
            if output_port >= node.kind.output_port_count() {
                return Err(ProjectError::Invalid("route output"));
            }
        }
        Self::stage_live_route_ports(current, to, input_port, source, rate, frames)
    }

    /// Stage one script parameter edit in the portable project before the
    /// audio thread applies its compact command. Validation uses the normal
    /// project parser and shared parameter catalog.
    pub fn stage_live_parameter(
        bytes: &[u8],
        node: u32,
        id: u32,
        value: f64,
    ) -> Result<Vec<u8>, ProjectError> {
        Self::stage_live_parameter_batch(bytes, &[(node, id, value)])
    }
    /// Validate/decode once for a whole control-side target transaction.
    pub fn stage_live_parameter_batch(
        bytes: &[u8],
        edits: &[(u32, u32, f64)],
    ) -> Result<Vec<u8>, ProjectError> {
        Self::stage_live_parameter_batch_with_registry(bytes, edits, empty_registry())
    }

    pub fn stage_live_parameter_batch_with_registry(
        bytes: &[u8],
        edits: &[(u32, u32, f64)],
        registry: &Arc<NodeRegistry>,
    ) -> Result<Vec<u8>, ProjectError> {
        if edits.is_empty() {
            return Err(ProjectError::Invalid("parameter batch size"));
        }
        let current = Self::parse_with_registry(bytes, registry)?;
        for &(node, id, value) in edits {
            let descriptor = current
                .host_parameters
                .iter()
                .find(|entry| entry.node == u64::from(node) && entry.local_id == id)
                .ok_or(ProjectError::Invalid("parameter target"))?;
            if !value.is_finite()
                || descriptor.to_normalized(value as f32).is_none()
                || (descriptor.discrete && value.fract() != 0.)
            {
                return Err(ProjectError::Invalid("parameter value"));
            }
        }
        let mut document = current.document;
        let parameters = document["signal"]["initialParameters"]
            .as_array_mut()
            .ok_or(ProjectError::Invalid("parameters"))?;
        for &(node, id, value) in edits {
            if let Some(entry) = parameters
                .iter_mut()
                .find(|entry| entry["nodeId"] == node && entry["id"] == id)
            {
                entry["value"] = value.into();
            } else {
                parameters.push(serde_json::json!({"nodeId":node,"id":id,"value":value}));
            }
        }
        let bytes = serde_json::to_vec(&document)
            .map_err(|_| ProjectError::Invalid("parameter document"))?;
        Self::parse_with_registry(&bytes, registry)?;
        Ok(bytes)
    }

    fn stage_live_route_ports(
        current: Self,
        to: u32,
        input_port: usize,
        source: Option<(u32, usize)>,
        rate: f32,
        frames: usize,
    ) -> Result<StagedRoute, ProjectError> {
        let registry = Arc::clone(&current.registry);
        let mut plan = current
            .graph
            .compile_with_registry(rate, frames, true, None, &registry)
            .map_err(|error| ProjectError::Prepare(error.into()))?;
        plan.set_route_from(
            u64::from(to),
            input_port,
            source.map(|(node, port)| (u64::from(node), port)),
        )
        .map_err(|error| ProjectError::Prepare(error.into()))?;
        let mut document = current.document;
        let edges = document["signal"]["connections"]
            .as_array_mut()
            .ok_or(ProjectError::Invalid("route edges"))?;
        edges.retain(|edge| edge["to"] != to || edge["inputPort"] != input_port);
        if let Some((node, port)) = source {
            edges.push(serde_json::json!({"from":node,"outputPort":port,
                "to":to,"inputPort":input_port}));
        }
        let document =
            serde_json::to_vec(&document).map_err(|_| ProjectError::Invalid("route document"))?;
        Self::parse_with_registry(&document, &registry)?;
        Ok(StagedRoute {
            document,
            to,
            input_port,
            source,
        })
    }
}
