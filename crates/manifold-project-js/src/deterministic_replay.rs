//! Deterministic offline controller + DSP replay runner.
//!
//! Freezes bundle SHA-256, initial graph SHA-256, resource-inventory SHA-256,
//! ordered call-stream SHA-256, engine version, sample rate, absolute window
//! size, total frames, and optional seed, with zero wall-clock, network, or
//! live UI sources.
//!
//! Key partition-invariance properties:
//! - Event-window budgets reset strictly on fixed absolute sample window
//!   boundaries (`sample_frame / window_frames`), independent of both the
//!   number of calls at a frame and the host block partition.
//! - Controller-emitted timed events preserve their stamped `event.offset`
//!   across block boundaries (`delivery_frame = sample_frame + event.offset`),
//!   delivering at the exact same absolute frame in both fixed and irregular
//!   partitions, and recording exact timing in [`CommandAuditEntry::event_timing`].
//! - If `manifest.seed` is `Some(seed)`, the controller's `setSeed(seed)` hook
//!   is invoked before sample 0; controllers that do not support deterministic
//!   seeding are refused explicitly with [`ReplayError::UnsupportedSeededReplay`].

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::TimedEvent;
use manifold_native::project::NativeProject;
use manifold_native::{AudioBlock, NativeError};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::command_scope::{
    CommandAuditEntry, CommandScopeGuard, CommandScopePolicy, EventTimingAudit, ScopeGeneration,
    ScopeViolation,
};
use crate::{HostCommandKind, ProjectJsRuntime, ScriptError};

/// Hard cap on command/acknowledgement continuations per single controller call
/// during offline replay so a controller repeatedly awaiting host commands
/// (accepted or rejected) cannot spin past bounded replay execution.
pub const MAX_COMMAND_CONTINUATIONS_PER_CALL: usize = 256;

/// Frozen replay contract verified before offline execution starts.
#[derive(Clone, Debug, PartialEq)]
pub struct OfflineReplayManifest {
    pub bundle_sha256: String,
    pub graph_sha256: String,
    pub resource_inventory_sha256: String,
    pub calls_sha256: String,
    pub engine_version: String,
    pub sample_rate: f32,
    pub window_frames: usize,
    pub total_frames: usize,
    pub seed: Option<u64>,
}

impl OfflineReplayManifest {
    pub fn build(
        bundle: &str,
        initial_project: &[u8],
        calls: &[StampedControllerCall],
        sample_rate: f32,
        window_frames: usize,
        total_frames: usize,
        seed: Option<u64>,
    ) -> Self {
        Self {
            bundle_sha256: sha256_hex(bundle.as_bytes()),
            graph_sha256: sha256_hex(initial_project),
            resource_inventory_sha256: resource_inventory_digest(initial_project),
            calls_sha256: calls_digest(calls),
            engine_version: env!("CARGO_PKG_VERSION").to_owned(),
            sample_rate,
            window_frames,
            total_frames,
            seed,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "bundleSha256": self.bundle_sha256,
            "graphSha256": self.graph_sha256,
            "resourceInventorySha256": self.resource_inventory_sha256,
            "callsSha256": self.calls_sha256,
            "engineVersion": self.engine_version,
            "sampleRate": self.sample_rate,
            "windowFrames": self.window_frames,
            "totalFrames": self.total_frames,
            "seed": self.seed,
        })
    }
}

/// One sample-stamped external controller invocation scheduled for offline replay.
#[derive(Clone, Debug, PartialEq)]
pub struct StampedControllerCall {
    pub sample_frame: usize,
    pub method: String,
    pub args: Vec<Value>,
}

impl StampedControllerCall {
    pub fn to_json(&self) -> Value {
        json!({
            "sampleFrame": self.sample_frame,
            "method": self.method,
            "args": self.args,
        })
    }
}

/// A scheduled pending event explicitly cancelled before delivery because a
/// graph or timeline generation advance superseded its issuing generation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CancelledReplayEvent {
    pub command_id: u64,
    pub delivery_frame: usize,
    pub issuing_generation: ScopeGeneration,
    pub superseded_by: ScopeGeneration,
    pub event: TimedEvent,
}

/// Deterministic offline replay output: PCM, digest, accepted/rejected counts,
/// delivered & explicitly cancelled events, structured audit trace (with event
/// timing), and last accepted project snapshot.
#[derive(Clone, Debug)]
pub struct OfflineReplayResult {
    pub stereo_interleaved: Vec<f32>,
    pub pcm_sha256: String,
    pub accepted_commands: usize,
    pub rejected_commands: usize,
    pub delivered_events: Vec<(usize, TimedEvent)>,
    pub cancelled_events: Vec<CancelledReplayEvent>,
    pub audit_trace: Vec<CommandAuditEntry>,
    pub final_project: Vec<u8>,
}

/// Errors that refuse an offline replay rather than substituting partial or
/// timeout output.
#[derive(Debug)]
pub enum ReplayError {
    BundleDigestMismatch {
        expected: String,
        actual: String,
    },
    GraphDigestMismatch {
        expected: String,
        actual: String,
    },
    ResourceInventoryDigestMismatch {
        expected: String,
        actual: String,
    },
    CallsDigestMismatch {
        expected: String,
        actual: String,
    },
    EngineVersionMismatch {
        expected: String,
        actual: String,
    },
    UnsupportedSeededReplay(String),
    IncompleteWindow(&'static str),
    UnsortedControllerCalls,
    CallOutOfRange {
        sample_frame: usize,
        total_frames: usize,
    },
    ContinuationLimitExceeded {
        sample_frame: usize,
        method: String,
        limit: usize,
    },
    Script(ScriptError),
    Project(String),
    Audio(NativeError),
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Deterministic digest over a project's embedded assets/resources inventory.
pub fn resource_inventory_digest(project_bytes: &[u8]) -> String {
    let Ok(doc) = serde_json::from_slice::<Value>(project_bytes) else {
        return sha256_hex(b"invalid");
    };
    let inventory = json!({
        "assets": doc.get("assets").cloned().unwrap_or(Value::Array(Vec::new())),
        "sampleBindings": doc.get("sampleBindings").cloned().unwrap_or(Value::Array(Vec::new())),
        "partialTargets": doc.get("partialTargets").cloned().unwrap_or(Value::Array(Vec::new())),
        "nodeResources": doc.get("nodeResources").cloned().unwrap_or(Value::Array(Vec::new())),
    });
    sha256_hex(
        serde_json::to_string(&inventory)
            .unwrap_or_default()
            .as_bytes(),
    )
}

/// Deterministic digest over the ordered external controller call stream.
pub fn calls_digest(calls: &[StampedControllerCall]) -> String {
    let arr = Value::Array(calls.iter().map(StampedControllerCall::to_json).collect());
    sha256_hex(serde_json::to_string(&arr).unwrap_or_default().as_bytes())
}

fn pcm_f32le_sha256(samples: &[f32]) -> String {
    let mut hasher = Sha256::new();
    for sample in samples {
        hasher.update(sample.to_le_bytes());
    }
    format!("{:x}", hasher.finalize())
}

#[derive(Clone, Copy, Debug)]
struct ScheduledReplayEvent {
    command_id: u64,
    delivery_frame: usize,
    order: u64,
    issuing_generation: ScopeGeneration,
    event_timing: EventTimingAudit,
    event: TimedEvent,
}

/// Execute a deterministic offline replay of `bundle` + `initial_project` over
/// `block_partition` using `calls` and `scope_policy`.
///
/// Any command rejected by [`CommandScopeGuard`] or the native processor is
/// acknowledged with `accepted = false`, leaves `last_accepted_project` intact,
/// and is recorded in `audit_trace`.
#[allow(clippy::too_many_arguments)]
pub fn run_deterministic_offline_replay(
    bundle: &str,
    initial_project: &[u8],
    registry: Arc<NodeRegistry>,
    manifest: &OfflineReplayManifest,
    scope_policy: CommandScopePolicy,
    calls: &[StampedControllerCall],
    block_partition: &[usize],
) -> Result<OfflineReplayResult, ReplayError> {
    let actual_bundle = sha256_hex(bundle.as_bytes());
    if actual_bundle != manifest.bundle_sha256.to_ascii_lowercase() {
        return Err(ReplayError::BundleDigestMismatch {
            expected: manifest.bundle_sha256.clone(),
            actual: actual_bundle,
        });
    }
    let actual_graph = sha256_hex(initial_project);
    if actual_graph != manifest.graph_sha256.to_ascii_lowercase() {
        return Err(ReplayError::GraphDigestMismatch {
            expected: manifest.graph_sha256.clone(),
            actual: actual_graph,
        });
    }
    let actual_inventory = resource_inventory_digest(initial_project);
    if actual_inventory != manifest.resource_inventory_sha256.to_ascii_lowercase() {
        return Err(ReplayError::ResourceInventoryDigestMismatch {
            expected: manifest.resource_inventory_sha256.clone(),
            actual: actual_inventory,
        });
    }
    let actual_calls = calls_digest(calls);
    if actual_calls != manifest.calls_sha256.to_ascii_lowercase() {
        return Err(ReplayError::CallsDigestMismatch {
            expected: manifest.calls_sha256.clone(),
            actual: actual_calls,
        });
    }
    let actual_engine = env!("CARGO_PKG_VERSION");
    if actual_engine != manifest.engine_version {
        return Err(ReplayError::EngineVersionMismatch {
            expected: manifest.engine_version.clone(),
            actual: actual_engine.to_owned(),
        });
    }
    if manifest.window_frames == 0 || manifest.total_frames == 0 || block_partition.is_empty() {
        return Err(ReplayError::IncompleteWindow(
            "empty block partition, zero window_frames, or zero total_frames",
        ));
    }
    let mut partition_total = 0usize;
    let mut max_block_frames = 0usize;
    for &frames in block_partition {
        if frames == 0 {
            return Err(ReplayError::IncompleteWindow(
                "zero-length block in partition",
            ));
        }
        partition_total =
            partition_total
                .checked_add(frames)
                .ok_or(ReplayError::IncompleteWindow(
                    "partition frame sum overflow",
                ))?;
        max_block_frames = max_block_frames.max(frames);
    }
    if partition_total != manifest.total_frames {
        return Err(ReplayError::IncompleteWindow(
            "block partition does not cover manifest.total_frames",
        ));
    }
    let mut prev_frame = 0usize;
    for (idx, call) in calls.iter().enumerate() {
        if call.sample_frame >= manifest.total_frames {
            return Err(ReplayError::CallOutOfRange {
                sample_frame: call.sample_frame,
                total_frames: manifest.total_frames,
            });
        }
        if idx > 0 && call.sample_frame < prev_frame {
            return Err(ReplayError::UnsortedControllerCalls);
        }
        prev_frame = call.sample_frame;
    }

    let script = ProjectJsRuntime::load_with_project_and_registry(
        bundle,
        Some(initial_project),
        Arc::clone(&registry),
    )
    .map_err(ReplayError::Script)?;

    // Apply explicit seed deterministically, or refuse seeded replay if the
    // controller does not expose `setSeed(seed)`.
    if let Some(seed) = manifest.seed {
        match script.begin_call("setSeed", &[json!(seed)]) {
            Ok(Some(_)) => {}
            Ok(None) => {
                return Err(ReplayError::UnsupportedSeededReplay(
                    "setSeed attempted to emit a host command".into(),
                ));
            }
            Err(err) => {
                return Err(ReplayError::UnsupportedSeededReplay(format!("{err:?}")));
            }
        }
    }

    let mut last_accepted_project = script.initial_project().to_vec();
    let mut prepared = NativeProject::parse_with_registry(&last_accepted_project, &registry)
        .map_err(|e| ReplayError::Project(format!("{e:?}")))?
        .prepare_patchable_with_state(manifest.sample_rate, max_block_frames)
        .map_err(|e| ReplayError::Project(format!("{e:?}")))?;

    let mut generation = ScopeGeneration {
        graph_generation: 1,
        timeline_generation: 1,
    };
    let mut guard = CommandScopeGuard::new(scope_policy, generation);
    let mut current_window_index: Option<usize> = None;
    let mut accepted_commands = 0usize;
    let mut rejected_commands = 0usize;

    let mut stereo_interleaved = Vec::with_capacity(manifest.total_frames * 2);
    let mut left_buf = vec![0.0f32; max_block_frames];
    let mut right_buf = vec![0.0f32; max_block_frames];
    let mut scheduled_events: Vec<ScheduledReplayEvent> = Vec::new();
    let mut delivered_events: Vec<(usize, TimedEvent)> = Vec::new();
    let mut cancelled_events: Vec<CancelledReplayEvent> = Vec::new();
    let mut event_order_counter = 0u64;
    let mut sub_events: Vec<TimedEvent> = Vec::new();

    let mut cursor = 0usize;
    let mut call_idx = 0usize;

    for &block_frames in block_partition {
        let block_end = cursor + block_frames;
        let mut sub_start = cursor;
        while sub_start < block_end {
            // Advance fixed absolute sample window strictly on `sample_frame / window_frames`,
            // independent of call count at a frame or host block partition.
            while call_idx < calls.len() && calls[call_idx].sample_frame == sub_start {
                let win_idx = sub_start / manifest.window_frames;
                if current_window_index != Some(win_idx) {
                    guard.begin_window();
                    guard.prune_delivery_windows_before(win_idx);
                    current_window_index = Some(win_idx);
                }
                let call = &calls[call_idx];
                call_idx += 1;
                let mut reply = match script.begin_call(&call.method, &call.args) {
                    Ok(r) => r,
                    Err(ScriptError::Rejected(_)) => continue,
                    Err(err) => return Err(ReplayError::Script(err)),
                };
                let mut continuations = 0usize;
                while reply.is_none() {
                    if continuations >= MAX_COMMAND_CONTINUATIONS_PER_CALL {
                        return Err(ReplayError::ContinuationLimitExceeded {
                            sample_frame: sub_start,
                            method: call.method.clone(),
                            limit: MAX_COMMAND_CONTINUATIONS_PER_CALL,
                        });
                    }
                    continuations += 1;
                    let Some(command) = script.take_command() else {
                        return Err(ReplayError::IncompleteWindow(
                            "controller paused without issuing a command",
                        ));
                    };
                    let cmd_id = command.id;
                    let (event_timing, event_delivery_window, event_in_bounds) = match &command.kind
                    {
                        HostCommandKind::Event { event } => {
                            let delivery = sub_start.checked_add(event.offset);
                            let in_bounds = delivery.is_some_and(|d| d < manifest.total_frames);
                            let delivery_win = delivery.map(|d| d / manifest.window_frames);
                            let timing = EventTimingAudit {
                                call_frame: sub_start,
                                event_offset: event.offset,
                                delivery_frame: delivery.unwrap_or(usize::MAX),
                            };
                            (Some(timing), delivery_win, in_bounds)
                        }
                        _ => (None, None, true),
                    };

                    let scope_ok = if !event_in_bounds {
                        guard.record_rejected_command(
                            &command,
                            generation,
                            ScopeViolation::InvalidEvent,
                            event_timing,
                        );
                        Err(ScopeViolation::InvalidEvent)
                    } else {
                        guard.validate_command_with_delivery_window(
                            &command,
                            generation,
                            event_timing,
                            event_delivery_window,
                        )
                    };

                    let accepted = match scope_ok {
                        Ok(()) => {
                            let applied = match &command.kind {
                                HostCommandKind::Parameter { node, id, value } => prepared
                                    .processor
                                    .set_parameter((*node).into(), *id, *value as f32),
                                HostCommandKind::ParameterBatch { edits } => {
                                    prepared.processor.set_parameter_batch(edits)
                                }
                                HostCommandKind::Event { event } => {
                                    let delivery_frame = sub_start + event.offset;
                                    let mut probe = *event;
                                    probe.offset = 0;
                                    if prepared.processor.validate_events(&[probe], 1).is_ok() {
                                        event_order_counter += 1;
                                        scheduled_events.push(ScheduledReplayEvent {
                                            command_id: cmd_id,
                                            delivery_frame,
                                            order: event_order_counter,
                                            issuing_generation: generation,
                                            event_timing: event_timing.expect("event timing"),
                                            event: *event,
                                        });
                                        true
                                    } else {
                                        false
                                    }
                                }
                                HostCommandKind::Route {
                                    to,
                                    input_port,
                                    from,
                                    output_port,
                                } => prepared
                                    .processor
                                    .set_route_from(
                                        (*to).into(),
                                        *input_port as usize,
                                        (*from != 0)
                                            .then_some(((*from).into(), *output_port as usize)),
                                    )
                                    .is_ok(),
                                HostCommandKind::ReplaceGraph { document } => {
                                    match NativeProject::parse_with_registry(document, &registry)
                                        .and_then(|p| {
                                            p.prepare_patchable_with_state(
                                                manifest.sample_rate,
                                                max_block_frames,
                                            )
                                        }) {
                                        Ok(mut next) => {
                                            next.adopt_live_replacement_from(&mut prepared, false);
                                            let _retired = prepared.publish_replacement(next);
                                            generation.graph_generation += 1;
                                            true
                                        }
                                        Err(_) => false,
                                    }
                                }
                                HostCommandKind::Metadata { .. } => true,
                            };
                            let ack_gen = guard.active_generation();
                            let _ = guard.validate_ack(cmd_id, ack_gen, applied);
                            if generation != ack_gen {
                                guard.advance_generation(generation);
                                // Explicitly cancel and audit every pending event
                                // issued under a superseded generation so a
                                // replaced graph reusing the same numeric node ID
                                // never receives stale pre-replacement events.
                                scheduled_events.sort_by_key(|ev| (ev.delivery_frame, ev.order));
                                let mut kept = Vec::with_capacity(scheduled_events.len());
                                for ev in scheduled_events.drain(..) {
                                    if ev.issuing_generation != generation {
                                        let _ = guard.release_delivery_reservation_for_command(
                                            ev.command_id,
                                        );
                                        guard.record_superseded_event(
                                            ev.command_id,
                                            ev.issuing_generation,
                                            Some(ev.event_timing),
                                        );
                                        cancelled_events.push(CancelledReplayEvent {
                                            command_id: ev.command_id,
                                            delivery_frame: ev.delivery_frame,
                                            issuing_generation: ev.issuing_generation,
                                            superseded_by: generation,
                                            event: ev.event,
                                        });
                                    } else {
                                        kept.push(ev);
                                    }
                                }
                                scheduled_events = kept;
                            }
                            if applied {
                                accepted_commands += 1;
                            } else {
                                rejected_commands += 1;
                            }
                            applied
                        }
                        Err(_) => {
                            rejected_commands += 1;
                            false
                        }
                    };
                    reply = match script.acknowledge(cmd_id, accepted) {
                        Ok(r) => r,
                        Err(ScriptError::Rejected(_)) => break,
                        Err(err) => return Err(ReplayError::Script(err)),
                    };
                }
                if let Some(updated) = reply {
                    last_accepted_project = updated;
                }
            }

            let next_call_frame = calls
                .get(call_idx)
                .map_or(block_end, |c| c.sample_frame.min(block_end));
            let sub_end = next_call_frame;
            let sub_frames = sub_end - sub_start;
            if sub_frames > 0 {
                // Collect every scheduled event falling in `[sub_start, sub_end)`
                // at its exact relative sample offset, sorted deterministically by
                // `(delivery_frame, order)`.
                scheduled_events.sort_by_key(|ev| (ev.delivery_frame, ev.order));
                sub_events.clear();
                let mut remaining = Vec::with_capacity(scheduled_events.len());
                for ev in scheduled_events.drain(..) {
                    if ev.issuing_generation != generation {
                        let _ = guard.release_delivery_reservation_for_command(ev.command_id);
                        guard.record_superseded_event(
                            ev.command_id,
                            ev.issuing_generation,
                            Some(ev.event_timing),
                        );
                        cancelled_events.push(CancelledReplayEvent {
                            command_id: ev.command_id,
                            delivery_frame: ev.delivery_frame,
                            issuing_generation: ev.issuing_generation,
                            superseded_by: generation,
                            event: ev.event,
                        });
                    } else if ev.delivery_frame < sub_end {
                        let _ = guard.mark_event_delivered(ev.command_id);
                        let mut stamped = ev.event;
                        stamped.offset = ev.delivery_frame - sub_start;
                        sub_events.push(stamped);
                        delivered_events.push((ev.delivery_frame, stamped));
                    } else {
                        remaining.push(ev);
                    }
                }
                scheduled_events = remaining;

                let left = &mut left_buf[..sub_frames];
                let right = &mut right_buf[..sub_frames];
                left.fill(0.0);
                right.fill(0.0);
                prepared
                    .processor
                    .process(AudioBlock {
                        main: None,
                        sidechain: None,
                        output: [left, right],
                        events: &sub_events,
                    })
                    .map_err(ReplayError::Audio)?;
                for i in 0..sub_frames {
                    stereo_interleaved.push(left[i]);
                    stereo_interleaved.push(right[i]);
                }
                sub_start = sub_end;
            }
        }
        cursor = block_end;
    }

    let pcm_sha256 = pcm_f32le_sha256(&stereo_interleaved);
    Ok(OfflineReplayResult {
        stereo_interleaved,
        pcm_sha256,
        accepted_commands,
        rejected_commands,
        delivered_events,
        cancelled_events,
        audit_trace: guard.audit_trace().to_vec(),
        final_project: last_accepted_project,
    })
}
