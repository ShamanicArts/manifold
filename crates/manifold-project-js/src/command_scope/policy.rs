//! Subgraph-scoped `HostCommand` authorization, generation fencing, event-window
//! budgeting with reserved note-release capacity, and machine-readable audit traces.
//!
//! Runs strictly on the control/worker thread before any command is prepared or
//! published to the audio host. Any rejected command leaves the host's last
//! accepted graph snapshot untouched and records a structured [`CommandAuditEntry`].

use std::collections::{BTreeMap, BTreeSet};

use manifold_core::events::EventKind;
use serde_json::{Value, json};

use crate::HostCommandKind;

/// Which [`HostCommandKind`] variants a controller instance is permitted to emit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllowedCommandKinds {
    pub parameter: bool,
    pub parameter_batch: bool,
    pub event: bool,
    pub route: bool,
    pub replace_graph: bool,
    pub metadata: bool,
}

impl AllowedCommandKinds {
    /// Default confined scope for a programmable device hosted inside a DAW:
    /// parameter edits, batches, and typed events within its owned subgraph;
    /// host-global graph replacement, routing, and metadata writes denied.
    pub const fn subgraph_device() -> Self {
        Self {
            parameter: true,
            parameter_batch: true,
            event: true,
            route: false,
            replace_graph: false,
            metadata: false,
        }
    }

    /// Confined subgraph device that may also rewire granted ports inside its
    /// own subgraph.
    pub const fn subgraph_device_with_routes() -> Self {
        Self {
            route: true,
            ..Self::subgraph_device()
        }
    }

    /// Unrestricted standalone project controller.
    pub const fn all() -> Self {
        Self {
            parameter: true,
            parameter_batch: true,
            event: true,
            route: true,
            replace_graph: true,
            metadata: true,
        }
    }

    pub const fn allows_kind(&self, kind: &HostCommandKind) -> bool {
        match kind {
            HostCommandKind::Parameter { .. } => self.parameter,
            HostCommandKind::ParameterBatch { .. } => self.parameter_batch,
            HostCommandKind::Event { .. } => self.event,
            HostCommandKind::Route { .. } => self.route,
            HostCommandKind::ReplaceGraph { .. } => self.replace_graph,
            HostCommandKind::Metadata { .. } => self.metadata,
        }
    }
}

/// Active graph and timeline generations against which commands and
/// acknowledgements must match.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScopeGeneration {
    pub graph_generation: u64,
    pub timeline_generation: u64,
}

/// Per-window event emission ceiling with guaranteed reserved note-release slots.
///
/// Non-release events (note-on, expression, CC, pitch bend, control) may consume
/// at most `max_total_events.saturating_sub(reserved_release_events)` slots per
/// window. Note releases (`NoteOff`, `NoteOffId`, `AllNotesOff`, `Panic`, and
/// sustain pedal-up `CC64 < 64`) may always draw from the remaining
/// `reserved_release_events` slots so releases are never dropped behind a
/// non-release flood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventWindowBudget {
    pub max_total_events: usize,
    pub reserved_release_events: usize,
}

impl EventWindowBudget {
    pub const fn new(max_total_events: usize, reserved_release_events: usize) -> Self {
        Self {
            max_total_events,
            reserved_release_events,
        }
    }

    pub const fn non_release_limit(&self) -> usize {
        self.max_total_events
            .saturating_sub(self.reserved_release_events)
    }
}

/// Returns `true` when `kind` releases held/sustained voices and is therefore
/// eligible for reserved note-release capacity under event-window saturation
/// (including zero-velocity `NoteOn` / `NoteOnId` releases).
pub const fn is_note_release_event(kind: EventKind) -> bool {
    match kind {
        EventKind::NoteOff { .. }
        | EventKind::NoteOffId { .. }
        | EventKind::NoteOn { velocity: 0, .. }
        | EventKind::AllNotesOff
        | EventKind::Panic
        | EventKind::ControlChange {
            controller: 64,
            value: 0..=63,
            ..
        } => true,
        EventKind::NoteOnId { velocity, .. } => !velocity.is_finite() || velocity <= 0.0,
        _ => false,
    }
}

/// Declarative authorization policy for one confined programmable device
/// controller instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandScopePolicy {
    pub allowed_kinds: AllowedCommandKinds,
    /// Graph node IDs owned by this device subgraph. Commands targeting nodes
    /// outside this set are rejected.
    pub owned_nodes: BTreeSet<u32>,
    /// Optional per-node parameter ID allowlist. When `None`, any finite
    /// parameter edit on an owned node is permitted by scope (subject to host
    /// parameter range checks).
    pub allowed_parameters: Option<BTreeMap<u32, BTreeSet<u32>>>,
    /// Optional granted `(node_id, input_port)` allowlist for `Route` commands.
    pub granted_input_ports: Option<BTreeSet<(u32, u32)>>,
    /// Optional granted `(node_id, output_port)` allowlist for `Route` commands.
    pub granted_output_ports: Option<BTreeSet<(u32, u32)>>,
    /// Optional explicit event-target node allowlist (subset of `owned_nodes`).
    pub event_nodes: Option<BTreeSet<u32>>,
    /// Per-window event cap with reserved note-release capacity.
    pub event_window: EventWindowBudget,
    /// Hard cap on distinct future delivery windows tracked simultaneously in
    /// memory (bounds long-horizon scheduling state).
    pub max_tracked_delivery_windows: usize,
    /// Optional maximum lookahead distance in windows (`delivery_window -
    /// current_window <= max_horizon`). `None` leaves horizon unbounded while
    /// still enforcing `max_tracked_delivery_windows`.
    pub max_delivery_horizon_windows: Option<usize>,
    /// Maximum number of audit trace entries retained in memory.
    pub max_audit_entries: usize,
}

impl CommandScopePolicy {
    pub fn for_subgraph(owned_nodes: impl IntoIterator<Item = u32>) -> Self {
        Self {
            allowed_kinds: AllowedCommandKinds::subgraph_device(),
            owned_nodes: owned_nodes.into_iter().collect(),
            allowed_parameters: None,
            granted_input_ports: None,
            granted_output_ports: None,
            event_nodes: None,
            event_window: EventWindowBudget::new(64, 16),
            max_tracked_delivery_windows: 256,
            max_delivery_horizon_windows: None,
            max_audit_entries: 1024,
        }
    }

    pub fn with_allowed_kinds(mut self, allowed_kinds: AllowedCommandKinds) -> Self {
        self.allowed_kinds = allowed_kinds;
        self
    }

    pub fn with_allowed_parameters(
        mut self,
        allowed_parameters: BTreeMap<u32, BTreeSet<u32>>,
    ) -> Self {
        self.allowed_parameters = Some(allowed_parameters);
        self
    }

    pub fn with_granted_ports(
        mut self,
        inputs: impl IntoIterator<Item = (u32, u32)>,
        outputs: impl IntoIterator<Item = (u32, u32)>,
    ) -> Self {
        self.granted_input_ports = Some(inputs.into_iter().collect());
        self.granted_output_ports = Some(outputs.into_iter().collect());
        self
    }

    pub fn with_event_nodes(mut self, nodes: impl IntoIterator<Item = u32>) -> Self {
        self.event_nodes = Some(nodes.into_iter().collect());
        self
    }

    pub fn with_event_window(mut self, budget: EventWindowBudget) -> Self {
        self.event_window = budget;
        self
    }

    pub fn with_max_tracked_delivery_windows(mut self, limit: usize) -> Self {
        self.max_tracked_delivery_windows = limit;
        self
    }

    pub fn with_max_delivery_horizon_windows(mut self, horizon: Option<usize>) -> Self {
        self.max_delivery_horizon_windows = horizon;
        self
    }
}

/// Specific reason a controller command or acknowledgement was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScopeViolation {
    DisallowedCommandKind {
        kind: &'static str,
    },
    NodeOutsideSubgraph {
        node: u32,
    },
    ParameterNotGranted {
        node: u32,
        parameter_id: u32,
    },
    PortOutsideScope {
        node: u32,
        port: u32,
        is_output: bool,
    },
    NonFiniteValue {
        node: u32,
        parameter_id: u32,
    },
    EmptyParameterBatch,
    InvalidEvent,
    EventWindowSaturated {
        is_release: bool,
        used: usize,
        limit: usize,
    },
    DeliveryWindowTableSaturated {
        tracked_windows: usize,
        limit: usize,
    },
    DeliveryHorizonExceeded {
        delivery_window: usize,
        current_window: usize,
        max_horizon: usize,
    },
    ExpiredDeliveryWindow {
        delivery_window: usize,
        current_window: usize,
    },
    StaleGeneration {
        expected: ScopeGeneration,
        observed: ScopeGeneration,
    },
    NonMonotonicCommandId {
        last_id: u64,
        observed_id: u64,
    },
    CommandAlreadyInFlight {
        in_flight_id: u64,
        observed_id: u64,
    },
    UnexpectedAcknowledgement {
        expected_id: Option<u64>,
        observed_id: u64,
    },
}

impl ScopeViolation {
    pub fn code(&self) -> &'static str {
        match self {
            Self::DisallowedCommandKind { .. } => "disallowed_command_kind",
            Self::NodeOutsideSubgraph { .. } => "node_outside_subgraph",
            Self::ParameterNotGranted { .. } => "parameter_not_granted",
            Self::PortOutsideScope { .. } => "port_outside_scope",
            Self::NonFiniteValue { .. } => "non_finite_value",
            Self::EmptyParameterBatch => "empty_parameter_batch",
            Self::InvalidEvent => "invalid_event",
            Self::EventWindowSaturated { .. } => "event_window_saturated",
            Self::DeliveryWindowTableSaturated { .. } => "delivery_window_table_saturated",
            Self::DeliveryHorizonExceeded { .. } => "delivery_horizon_exceeded",
            Self::ExpiredDeliveryWindow { .. } => "expired_delivery_window",
            Self::StaleGeneration { .. } => "stale_generation",
            Self::NonMonotonicCommandId { .. } => "non_monotonic_command_id",
            Self::CommandAlreadyInFlight { .. } => "command_already_in_flight",
            Self::UnexpectedAcknowledgement { .. } => "unexpected_acknowledgement",
        }
    }

    pub fn to_json(&self) -> Value {
        match self {
            Self::DisallowedCommandKind { kind } => {
                json!({ "code": self.code(), "kind": kind })
            }
            Self::NodeOutsideSubgraph { node } => {
                json!({ "code": self.code(), "node": node })
            }
            Self::ParameterNotGranted { node, parameter_id } => {
                json!({ "code": self.code(), "node": node, "parameterId": parameter_id })
            }
            Self::PortOutsideScope {
                node,
                port,
                is_output,
            } => {
                json!({ "code": self.code(), "node": node, "port": port, "isOutput": is_output })
            }
            Self::NonFiniteValue { node, parameter_id } => {
                json!({ "code": self.code(), "node": node, "parameterId": parameter_id })
            }
            Self::EmptyParameterBatch | Self::InvalidEvent => json!({ "code": self.code() }),
            Self::EventWindowSaturated {
                is_release,
                used,
                limit,
            } => json!({
                "code": self.code(),
                "isRelease": is_release,
                "used": used,
                "limit": limit,
            }),
            Self::DeliveryWindowTableSaturated {
                tracked_windows,
                limit,
            } => json!({
                "code": self.code(),
                "trackedWindows": tracked_windows,
                "limit": limit,
            }),
            Self::DeliveryHorizonExceeded {
                delivery_window,
                current_window,
                max_horizon,
            } => json!({
                "code": self.code(),
                "deliveryWindow": delivery_window,
                "currentWindow": current_window,
                "maxHorizon": max_horizon,
            }),
            Self::ExpiredDeliveryWindow {
                delivery_window,
                current_window,
            } => json!({
                "code": self.code(),
                "deliveryWindow": delivery_window,
                "currentWindow": current_window,
            }),
            Self::StaleGeneration { expected, observed } => json!({
                "code": self.code(),
                "expectedGraph": expected.graph_generation,
                "expectedTimeline": expected.timeline_generation,
                "observedGraph": observed.graph_generation,
                "observedTimeline": observed.timeline_generation,
            }),
            Self::NonMonotonicCommandId {
                last_id,
                observed_id,
            } => json!({
                "code": self.code(),
                "lastId": last_id,
                "observedId": observed_id,
            }),
            Self::CommandAlreadyInFlight {
                in_flight_id,
                observed_id,
            } => json!({
                "code": self.code(),
                "inFlightId": in_flight_id,
                "observedId": observed_id,
            }),
            Self::UnexpectedAcknowledgement {
                expected_id,
                observed_id,
            } => json!({
                "code": self.code(),
                "expectedId": expected_id,
                "observedId": observed_id,
            }),
        }
    }
}

/// Action recorded in a [`CommandAuditEntry`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuditPhase {
    Command,
    Acknowledgement,
    Superseded,
}

impl AuditPhase {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Acknowledgement => "acknowledgement",
            Self::Superseded => "superseded",
        }
    }
}

/// Optional sample-accurate event timing metadata recorded alongside event
/// commands in [`CommandAuditEntry`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventTimingAudit {
    pub call_frame: usize,
    pub event_offset: usize,
    pub delivery_frame: usize,
}

impl EventTimingAudit {
    pub fn to_json(&self) -> Value {
        json!({
            "callFrame": self.call_frame,
            "eventOffset": self.event_offset,
            "deliveryFrame": self.delivery_frame,
        })
    }
}

/// Structured audit record for every validated or rejected command / ACK.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandAuditEntry {
    pub seq: u64,
    pub phase: AuditPhase,
    pub command_id: u64,
    pub command_kind: &'static str,
    pub generation: ScopeGeneration,
    pub accepted: bool,
    pub violation: Option<ScopeViolation>,
    pub event_timing: Option<EventTimingAudit>,
}

impl CommandAuditEntry {
    pub fn to_json(&self) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("seq".into(), Value::from(self.seq));
        map.insert("phase".into(), Value::from(self.phase.as_str()));
        map.insert("commandId".into(), Value::from(self.command_id));
        map.insert("commandKind".into(), Value::from(self.command_kind));
        map.insert(
            "graphGeneration".into(),
            Value::from(self.generation.graph_generation),
        );
        map.insert(
            "timelineGeneration".into(),
            Value::from(self.generation.timeline_generation),
        );
        map.insert("accepted".into(), Value::from(self.accepted));
        map.insert(
            "violation".into(),
            self.violation
                .as_ref()
                .map_or(Value::Null, ScopeViolation::to_json),
        );
        if let Some(timing) = self.event_timing {
            map.insert("eventTiming".into(), timing.to_json());
        }
        Value::Object(map)
    }
}

pub const fn command_kind_label(kind: &HostCommandKind) -> &'static str {
    match kind {
        HostCommandKind::Parameter { .. } => "parameter",
        HostCommandKind::ParameterBatch { .. } => "parameterBatch",
        HostCommandKind::Event { .. } => "event",
        HostCommandKind::Route { .. } => "route",
        HostCommandKind::ReplaceGraph { .. } => "replaceGraph",
        HostCommandKind::Metadata { .. } => "metadata",
    }
}
