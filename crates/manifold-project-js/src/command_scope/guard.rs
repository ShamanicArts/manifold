use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::{HostCommand, HostCommandKind};

use super::policy::{
    AuditPhase, CommandAuditEntry, CommandScopePolicy, EventTimingAudit, ScopeGeneration,
    ScopeViolation, command_kind_label, is_note_release_event,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct WindowEventCounts {
    non_release: usize,
    release: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DeliveryReservation {
    window: usize,
    is_release: bool,
}

/// Inspectable bounded scheduling, reclaim, and saturation telemetry for
/// long-horizon event delivery windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeliveryWindowTelemetry {
    pub current_window: usize,
    pub tracked_windows: usize,
    pub max_tracked_windows: usize,
    pub peak_tracked_windows: usize,
    pub active_reservations: usize,
    pub reclaimed_windows_total: u64,
    pub expired_window_rejections_total: u64,
    pub horizon_rejections_total: u64,
    pub window_table_saturation_rejections_total: u64,
    pub event_saturation_rejections_total: u64,
    pub release_saturation_rejections_total: u64,
}

impl DeliveryWindowTelemetry {
    pub fn to_json(&self) -> Value {
        json!({
            "currentWindow": self.current_window,
            "trackedWindows": self.tracked_windows,
            "maxTrackedWindows": self.max_tracked_windows,
            "peakTrackedWindows": self.peak_tracked_windows,
            "activeReservations": self.active_reservations,
            "reclaimedWindowsTotal": self.reclaimed_windows_total,
            "expiredWindowRejectionsTotal": self.expired_window_rejections_total,
            "horizonRejectionsTotal": self.horizon_rejections_total,
            "windowTableSaturationRejectionsTotal": self.window_table_saturation_rejections_total,
            "eventSaturationRejectionsTotal": self.event_saturation_rejections_total,
            "releaseSaturationRejectionsTotal": self.release_saturation_rejections_total,
        })
    }
}

/// Stateful off-audio validator enforcing [`CommandScopePolicy`], active
/// graph/timeline generation fencing, monotonic command IDs, event-window
/// budgets with reserved note-release capacity (both emission and command-owned
/// delivery windows), and bounded/drainable structured audit logging.
#[derive(Clone, Debug)]
pub struct CommandScopeGuard {
    policy: CommandScopePolicy,
    active_generation: ScopeGeneration,
    last_command_id: u64,
    in_flight: Option<(u64, &'static str, ScopeGeneration)>,
    non_release_events_in_window: usize,
    release_events_in_window: usize,
    current_delivery_window: usize,
    delivery_windows: BTreeMap<usize, WindowEventCounts>,
    active_delivery_reservations: BTreeMap<u64, DeliveryReservation>,
    peak_tracked_windows: usize,
    reclaimed_windows_total: u64,
    expired_window_rejections_total: u64,
    horizon_rejections_total: u64,
    window_table_saturation_rejections_total: u64,
    event_saturation_rejections_total: u64,
    release_saturation_rejections_total: u64,
    next_audit_seq: u64,
    dropped_audit_entries: u64,
    audit_trace: Vec<CommandAuditEntry>,
}

impl CommandScopeGuard {
    pub fn new(policy: CommandScopePolicy, initial_generation: ScopeGeneration) -> Self {
        Self {
            policy,
            active_generation: initial_generation,
            last_command_id: 0,
            in_flight: None,
            non_release_events_in_window: 0,
            release_events_in_window: 0,
            current_delivery_window: 0,
            delivery_windows: BTreeMap::new(),
            active_delivery_reservations: BTreeMap::new(),
            peak_tracked_windows: 0,
            reclaimed_windows_total: 0,
            expired_window_rejections_total: 0,
            horizon_rejections_total: 0,
            window_table_saturation_rejections_total: 0,
            event_saturation_rejections_total: 0,
            release_saturation_rejections_total: 0,
            next_audit_seq: 1,
            dropped_audit_entries: 0,
            audit_trace: Vec::new(),
        }
    }

    pub fn policy(&self) -> &CommandScopePolicy {
        &self.policy
    }

    pub fn active_generation(&self) -> ScopeGeneration {
        self.active_generation
    }

    pub fn in_flight_command_id(&self) -> Option<u64> {
        self.in_flight.map(|(id, _, _)| id)
    }

    /// Start a fresh scheduling window (resets per-window event counters).
    pub fn begin_window(&mut self) {
        self.non_release_events_in_window = 0;
        self.release_events_in_window = 0;
    }

    /// Advance the active graph or timeline generation.
    ///
    /// Any in-flight command issued under the prior generation stays marked
    /// with its original `issued_gen` so BOTH old-generation ACKs AND
    /// relabelled ACKs carrying `next` are rejected as
    /// [`ScopeViolation::StaleGeneration`] until explicitly cleared via
    /// [`Self::cancel_superseded_in_flight`].
    pub fn advance_generation(&mut self, next: ScopeGeneration) {
        self.active_generation = next;
    }

    /// Explicitly cancel and audit an in-flight command whose issuing
    /// generation was superseded by [`Self::advance_generation`], releasing
    /// any command-owned delivery-window reservation at most once and allowing
    /// a fresh command on the new active generation.
    pub fn cancel_superseded_in_flight(&mut self) -> Option<u64> {
        let (id, kind_label, issued_gen) = self.in_flight?;
        if issued_gen == self.active_generation {
            return None;
        }
        self.in_flight = None;
        let _ = self.release_delivery_reservation_for_command(id);
        self.record_audit(
            AuditPhase::Superseded,
            id,
            kind_label,
            self.active_generation,
            false,
            Some(ScopeViolation::StaleGeneration {
                expected: self.active_generation,
                observed: issued_gen,
            }),
            None,
        );
        Some(id)
    }

    /// Number of delivery windows currently tracked in memory.
    pub fn tracked_delivery_window_count(&self) -> usize {
        self.delivery_windows.len()
    }

    /// Number of active pending command-owned delivery reservations.
    pub fn active_delivery_reservation_count(&self) -> usize {
        self.active_delivery_reservations.len()
    }

    /// Snapshot bounded delivery-window occupancy, reclaim, and saturation telemetry.
    pub fn delivery_window_telemetry(&self) -> DeliveryWindowTelemetry {
        DeliveryWindowTelemetry {
            current_window: self.current_delivery_window,
            tracked_windows: self.delivery_windows.len(),
            max_tracked_windows: self.policy.max_tracked_delivery_windows,
            peak_tracked_windows: self.peak_tracked_windows,
            active_reservations: self.active_delivery_reservations.len(),
            reclaimed_windows_total: self.reclaimed_windows_total,
            expired_window_rejections_total: self.expired_window_rejections_total,
            horizon_rejections_total: self.horizon_rejections_total,
            window_table_saturation_rejections_total: self.window_table_saturation_rejections_total,
            event_saturation_rejections_total: self.event_saturation_rejections_total,
            release_saturation_rejections_total: self.release_saturation_rejections_total,
        }
    }

    /// Prune expired delivery windows strictly older than `current_window`.
    ///
    /// Preserves all future reservations (`window > current_window`) AND never
    /// frees already-delivered or active capacity in `current_window`.
    pub fn prune_delivery_windows_before(&mut self, current_window: usize) -> usize {
        self.current_delivery_window = self.current_delivery_window.max(current_window);
        let before = self.delivery_windows.len();
        self.delivery_windows
            .retain(|&win, _| win >= current_window);
        self.active_delivery_reservations
            .retain(|_, res| res.window >= current_window);
        let reclaimed = before - self.delivery_windows.len();
        self.reclaimed_windows_total = self
            .reclaimed_windows_total
            .saturating_add(reclaimed as u64);
        reclaimed
    }

    pub fn audit_trace(&self) -> &[CommandAuditEntry] {
        &self.audit_trace
    }

    /// Drain retained audit entries for continuous host streaming while keeping
    /// monotonic sequence numbers intact.
    pub fn drain_audit_trace(&mut self) -> Vec<CommandAuditEntry> {
        std::mem::take(&mut self.audit_trace)
    }

    /// Total number of audit entries evicted or dropped because
    /// `policy.max_audit_entries` was reached without draining.
    pub fn dropped_audit_entries(&self) -> u64 {
        self.dropped_audit_entries
    }

    pub fn audit_trace_json(&self) -> Value {
        Value::Array(
            self.audit_trace
                .iter()
                .map(CommandAuditEntry::to_json)
                .collect(),
        )
    }

    /// Validate a controller-emitted [`HostCommand`] before staging or
    /// publishing it to audio. Records the decision in [`Self::audit_trace`].
    pub fn validate_command(
        &mut self,
        command: &HostCommand,
        observed_generation: ScopeGeneration,
    ) -> Result<(), ScopeViolation> {
        self.validate_command_with_timing(command, observed_generation, None)
    }

    /// Validate a controller-emitted [`HostCommand`] and record optional
    /// sample-accurate event timing metadata in [`Self::audit_trace`].
    pub fn validate_command_with_timing(
        &mut self,
        command: &HostCommand,
        observed_generation: ScopeGeneration,
        event_timing: Option<EventTimingAudit>,
    ) -> Result<(), ScopeViolation> {
        self.validate_command_with_delivery_window(command, observed_generation, event_timing, None)
    }

    /// Validate a controller-emitted [`HostCommand`], atomically checking and
    /// reserving BOTH the current emission window AND (when `delivery_window`
    /// is `Some(win)`) the target delivery window capacity before ACK.
    ///
    /// Rejection precedence for `HostCommandKind::Event` is deterministic:
    /// 1. Generation & ordering: `StaleGeneration` -> `CommandAlreadyInFlight`
    ///    -> `NonMonotonicCommandId` -> `DisallowedCommandKind`.
    /// 2. Structural & scope validity: `InvalidEvent` -> `NodeOutsideSubgraph`.
    /// 3. Target delivery-window temporal validity (when `Some(win)`):
    ///    `ExpiredDeliveryWindow` (`win < current_delivery_window`) ->
    ///    `DeliveryHorizonExceeded` (`win - current_delivery_window > max_horizon`).
    /// 4. Window capacity / rate limits: emission-window budget
    ///    (`EventWindowSaturated`) -> delivery-window table cap
    ///    (`DeliveryWindowTableSaturated`) -> delivery-window budget
    ///    (`EventWindowSaturated`).
    ///
    /// Checking temporal validity before transient emission-window capacity
    /// ensures a permanently expired or out-of-horizon delivery window is
    /// never masked as transient emission backpressure.
    pub fn validate_command_with_delivery_window(
        &mut self,
        command: &HostCommand,
        observed_generation: ScopeGeneration,
        event_timing: Option<EventTimingAudit>,
        delivery_window: Option<usize>,
    ) -> Result<(), ScopeViolation> {
        let kind_label = command_kind_label(&command.kind);
        let result = self.check_command_inner(command, observed_generation, delivery_window);
        match result {
            Ok(event_slot) => {
                self.last_command_id = command.id;
                self.in_flight = Some((command.id, kind_label, observed_generation));
                if let Some(is_release) = event_slot {
                    if is_release {
                        self.release_events_in_window += 1;
                    } else {
                        self.non_release_events_in_window += 1;
                    }
                    if let Some(win) = delivery_window {
                        let counts = self.delivery_windows.entry(win).or_default();
                        if is_release {
                            counts.release += 1;
                        } else {
                            counts.non_release += 1;
                        }
                        self.active_delivery_reservations.insert(
                            command.id,
                            DeliveryReservation {
                                window: win,
                                is_release,
                            },
                        );
                        self.peak_tracked_windows =
                            self.peak_tracked_windows.max(self.delivery_windows.len());
                    }
                }
                self.record_audit(
                    AuditPhase::Command,
                    command.id,
                    kind_label,
                    observed_generation,
                    true,
                    None,
                    event_timing,
                );
                Ok(())
            }
            Err(violation) => {
                match violation {
                    ScopeViolation::ExpiredDeliveryWindow { .. } => {
                        self.expired_window_rejections_total =
                            self.expired_window_rejections_total.saturating_add(1);
                    }
                    ScopeViolation::DeliveryHorizonExceeded { .. } => {
                        self.horizon_rejections_total =
                            self.horizon_rejections_total.saturating_add(1);
                    }
                    ScopeViolation::DeliveryWindowTableSaturated { .. } => {
                        self.window_table_saturation_rejections_total = self
                            .window_table_saturation_rejections_total
                            .saturating_add(1);
                    }
                    ScopeViolation::EventWindowSaturated { is_release, .. } => {
                        if is_release {
                            self.release_saturation_rejections_total =
                                self.release_saturation_rejections_total.saturating_add(1);
                        } else {
                            self.event_saturation_rejections_total =
                                self.event_saturation_rejections_total.saturating_add(1);
                        }
                    }
                    _ => {}
                }
                self.record_audit(
                    AuditPhase::Command,
                    command.id,
                    kind_label,
                    observed_generation,
                    false,
                    Some(violation.clone()),
                    event_timing,
                );
                Err(violation)
            }
        }
    }

    /// Release the command-owned delivery-window reservation for `command_id`
    /// at most once (when rejected by the host or explicitly cancelled before
    /// delivery). Repeated calls or calls for already-delivered commands are
    /// no-ops returning `false` and can never credit another live event.
    pub fn release_delivery_reservation_for_command(&mut self, command_id: u64) -> bool {
        let Some(res) = self.active_delivery_reservations.remove(&command_id) else {
            return false;
        };
        if let Some(counts) = self.delivery_windows.get_mut(&res.window) {
            if res.is_release {
                counts.release = counts.release.saturating_sub(1);
            } else {
                counts.non_release = counts.non_release.saturating_sub(1);
            }
            if counts.non_release == 0 && counts.release == 0 {
                self.delivery_windows.remove(&res.window);
            }
        }
        true
    }

    /// Mark a pending event command as delivered so its reserved delivery
    /// capacity remains consumed for its window until expired via
    /// [`Self::prune_delivery_windows_before`], and subsequent cancellation
    /// calls for `command_id` cannot credit its slot.
    pub fn mark_event_delivered(&mut self, command_id: u64) -> bool {
        self.active_delivery_reservations
            .remove(&command_id)
            .is_some()
    }

    /// Record explicit cancellation of a previously scheduled pending event
    /// whose issuing generation was superseded before delivery.
    pub fn record_superseded_event(
        &mut self,
        command_id: u64,
        issuing_generation: ScopeGeneration,
        event_timing: Option<EventTimingAudit>,
    ) {
        self.record_audit(
            AuditPhase::Superseded,
            command_id,
            "event",
            self.active_generation,
            false,
            Some(ScopeViolation::StaleGeneration {
                expected: self.active_generation,
                observed: issuing_generation,
            }),
            event_timing,
        );
    }

    /// Validate an incoming host acknowledgement against the in-flight command
    /// ID AND require `issued_generation == active_generation == ack_generation`
    /// for both graph and timeline generations. Both old-generation ACKs and
    /// relabelled ACKs for a superseded command are rejected explicitly.
    pub fn validate_ack(
        &mut self,
        command_id: u64,
        ack_generation: ScopeGeneration,
        host_accepted: bool,
    ) -> Result<bool, ScopeViolation> {
        let Some((expected_id, kind_label, issued_gen)) = self.in_flight else {
            let violation = ScopeViolation::UnexpectedAcknowledgement {
                expected_id: None,
                observed_id: command_id,
            };
            self.record_audit(
                AuditPhase::Acknowledgement,
                command_id,
                "unknown",
                ack_generation,
                false,
                Some(violation.clone()),
                None,
            );
            return Err(violation);
        };
        if expected_id != command_id {
            let violation = ScopeViolation::UnexpectedAcknowledgement {
                expected_id: Some(expected_id),
                observed_id: command_id,
            };
            self.record_audit(
                AuditPhase::Acknowledgement,
                command_id,
                kind_label,
                ack_generation,
                false,
                Some(violation.clone()),
                None,
            );
            return Err(violation);
        }
        if ack_generation != self.active_generation || issued_gen != self.active_generation {
            let observed = if ack_generation != self.active_generation {
                ack_generation
            } else {
                issued_gen
            };
            let violation = ScopeViolation::StaleGeneration {
                expected: self.active_generation,
                observed,
            };
            self.record_audit(
                AuditPhase::Acknowledgement,
                command_id,
                kind_label,
                ack_generation,
                false,
                Some(violation.clone()),
                None,
            );
            return Err(violation);
        }
        self.in_flight = None;
        if !host_accepted {
            let _ = self.release_delivery_reservation_for_command(command_id);
        }
        self.record_audit(
            AuditPhase::Acknowledgement,
            command_id,
            kind_label,
            ack_generation,
            host_accepted,
            None,
            None,
        );
        Ok(host_accepted)
    }

    /// Record an explicit host-side rejection (such as out-of-range event
    /// delivery frame) into [`Self::audit_trace`] without mutating accepted state.
    pub fn record_rejected_command(
        &mut self,
        command: &HostCommand,
        observed_generation: ScopeGeneration,
        violation: ScopeViolation,
        event_timing: Option<EventTimingAudit>,
    ) {
        self.record_audit(
            AuditPhase::Command,
            command.id,
            command_kind_label(&command.kind),
            observed_generation,
            false,
            Some(violation),
            event_timing,
        );
    }

    /// Clear a stale in-flight slot after the host has explicitly cancelled or
    /// rejected the superseded command on a generation boundary.
    pub fn clear_in_flight(&mut self) {
        self.in_flight = None;
    }

    fn check_window_budget(
        &self,
        counts: WindowEventCounts,
        is_release: bool,
    ) -> Result<(), ScopeViolation> {
        let total_used = counts.non_release + counts.release;
        if total_used >= self.policy.event_window.max_total_events {
            return Err(ScopeViolation::EventWindowSaturated {
                is_release,
                used: total_used,
                limit: self.policy.event_window.max_total_events,
            });
        }
        if !is_release && counts.non_release >= self.policy.event_window.non_release_limit() {
            return Err(ScopeViolation::EventWindowSaturated {
                is_release: false,
                used: counts.non_release,
                limit: self.policy.event_window.non_release_limit(),
            });
        }
        Ok(())
    }

    fn check_command_inner(
        &self,
        command: &HostCommand,
        observed_generation: ScopeGeneration,
        delivery_window: Option<usize>,
    ) -> Result<Option<bool>, ScopeViolation> {
        if observed_generation != self.active_generation {
            return Err(ScopeViolation::StaleGeneration {
                expected: self.active_generation,
                observed: observed_generation,
            });
        }
        if let Some((in_flight_id, _, _)) = self.in_flight {
            return Err(ScopeViolation::CommandAlreadyInFlight {
                in_flight_id,
                observed_id: command.id,
            });
        }
        if command.id <= self.last_command_id {
            return Err(ScopeViolation::NonMonotonicCommandId {
                last_id: self.last_command_id,
                observed_id: command.id,
            });
        }
        if !self.policy.allowed_kinds.allows_kind(&command.kind) {
            return Err(ScopeViolation::DisallowedCommandKind {
                kind: command_kind_label(&command.kind),
            });
        }
        match &command.kind {
            HostCommandKind::Parameter { node, id, value } => {
                self.check_param_edit(*node, *id, *value)?;
                Ok(None)
            }
            HostCommandKind::ParameterBatch { edits } => {
                if edits.is_empty() {
                    return Err(ScopeViolation::EmptyParameterBatch);
                }
                for &(node, id, value) in edits {
                    self.check_param_edit(node, id, value)?;
                }
                Ok(None)
            }
            HostCommandKind::Event { event } => {
                if !event.kind.is_valid() {
                    return Err(ScopeViolation::InvalidEvent);
                }
                let Ok(node) = u32::try_from(event.node) else {
                    return Err(ScopeViolation::NodeOutsideSubgraph { node: u32::MAX });
                };
                if !self.policy.owned_nodes.contains(&node) {
                    return Err(ScopeViolation::NodeOutsideSubgraph { node });
                }
                if let Some(event_nodes) = &self.policy.event_nodes
                    && !event_nodes.contains(&node)
                {
                    return Err(ScopeViolation::NodeOutsideSubgraph { node });
                }
                let is_release = is_note_release_event(event.kind);
                if let Some(win) = delivery_window {
                    if win < self.current_delivery_window {
                        return Err(ScopeViolation::ExpiredDeliveryWindow {
                            delivery_window: win,
                            current_window: self.current_delivery_window,
                        });
                    }
                    if let Some(max_horizon) = self.policy.max_delivery_horizon_windows
                        && win - self.current_delivery_window > max_horizon
                    {
                        return Err(ScopeViolation::DeliveryHorizonExceeded {
                            delivery_window: win,
                            current_window: self.current_delivery_window,
                            max_horizon,
                        });
                    }
                }
                let emission_counts = WindowEventCounts {
                    non_release: self.non_release_events_in_window,
                    release: self.release_events_in_window,
                };
                self.check_window_budget(emission_counts, is_release)?;
                if let Some(win) = delivery_window {
                    if !self.delivery_windows.contains_key(&win)
                        && self.delivery_windows.len() >= self.policy.max_tracked_delivery_windows
                    {
                        return Err(ScopeViolation::DeliveryWindowTableSaturated {
                            tracked_windows: self.delivery_windows.len(),
                            limit: self.policy.max_tracked_delivery_windows,
                        });
                    }
                    let delivery_counts =
                        self.delivery_windows.get(&win).copied().unwrap_or_default();
                    self.check_window_budget(delivery_counts, is_release)?;
                }
                Ok(Some(is_release))
            }
            HostCommandKind::Route {
                to,
                input_port,
                from,
                output_port,
            } => {
                if !self.policy.owned_nodes.contains(to) {
                    return Err(ScopeViolation::NodeOutsideSubgraph { node: *to });
                }
                if let Some(inputs) = &self.policy.granted_input_ports
                    && !inputs.contains(&(*to, *input_port))
                {
                    return Err(ScopeViolation::PortOutsideScope {
                        node: *to,
                        port: *input_port,
                        is_output: false,
                    });
                }
                if *from != 0 {
                    if !self.policy.owned_nodes.contains(from) {
                        return Err(ScopeViolation::NodeOutsideSubgraph { node: *from });
                    }
                    if let Some(outputs) = &self.policy.granted_output_ports
                        && !outputs.contains(&(*from, *output_port))
                    {
                        return Err(ScopeViolation::PortOutsideScope {
                            node: *from,
                            port: *output_port,
                            is_output: true,
                        });
                    }
                }
                Ok(None)
            }
            HostCommandKind::ReplaceGraph { .. } | HostCommandKind::Metadata { .. } => Ok(None),
        }
    }

    fn check_param_edit(&self, node: u32, id: u32, value: f64) -> Result<(), ScopeViolation> {
        if !value.is_finite() {
            return Err(ScopeViolation::NonFiniteValue {
                node,
                parameter_id: id,
            });
        }
        if !self.policy.owned_nodes.contains(&node) {
            return Err(ScopeViolation::NodeOutsideSubgraph { node });
        }
        if let Some(allowed) = &self.policy.allowed_parameters
            && !allowed.get(&node).is_some_and(|ids| ids.contains(&id))
        {
            return Err(ScopeViolation::ParameterNotGranted {
                node,
                parameter_id: id,
            });
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn record_audit(
        &mut self,
        phase: AuditPhase,
        command_id: u64,
        command_kind: &'static str,
        generation: ScopeGeneration,
        accepted: bool,
        violation: Option<ScopeViolation>,
        event_timing: Option<EventTimingAudit>,
    ) {
        let seq = self.next_audit_seq;
        self.next_audit_seq = self.next_audit_seq.saturating_add(1);
        if self.policy.max_audit_entries == 0 {
            self.dropped_audit_entries = self.dropped_audit_entries.saturating_add(1);
            return;
        }
        if self.audit_trace.len() >= self.policy.max_audit_entries {
            self.audit_trace.remove(0);
            self.dropped_audit_entries = self.dropped_audit_entries.saturating_add(1);
        }
        self.audit_trace.push(CommandAuditEntry {
            seq,
            phase,
            command_id,
            command_kind,
            generation,
            accepted,
            violation,
            event_timing,
        });
    }
}
