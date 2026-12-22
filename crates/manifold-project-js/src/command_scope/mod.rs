//! Subgraph-scoped `HostCommand` authorization, generation fencing, event-window
//! budgeting with reserved note-release capacity, and machine-readable audit traces.
//!
//! Runs strictly on the control/worker thread before any command is prepared or
//! published to the audio host.

mod guard;
mod policy;

pub use guard::{CommandScopeGuard, DeliveryWindowTelemetry};
pub use policy::{
    AllowedCommandKinds, AuditPhase, CommandAuditEntry, CommandScopePolicy, EventTimingAudit,
    EventWindowBudget, ScopeGeneration, ScopeViolation, command_kind_label, is_note_release_event,
};
