//! Deterministic offline controller + DSP replay runner.
//!
//! Freezes bundle SHA-256, initial graph SHA-256, engine version, sample rate,
//! total frames, seed, and absolute sample-stamped controller inputs, with zero
//! wall-clock, network, or live UI sources. Splits audio rendering at exact
//! sample-stamped command boundaries and validates every emitted [`HostCommand`]
//! through [`CommandScopeGuard`] so arbitrary block partitions (for example
//! fixed `[256; N]` vs irregular `[127, 1, 31, 353, ...]`) produce bit-for-bit
//! identical stereo PCM and identical command/rejection audit traces.

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::TimedEvent;
use manifold_native::project::NativeProject;
use manifold_native::{AudioBlock, NativeError};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::command_scope::{
    CommandAuditEntry, CommandScopeGuard, CommandScopePolicy, ScopeGeneration, ScopeViolation,
};
use crate::{HostCommandKind, ProjectJsRuntime, ScriptError};

/// Frozen replay contract verified before offline execution starts.
#[derive(Clone, Debug, PartialEq)]
pub struct OfflineReplayManifest {
    pub bundle_sha256: String,
    pub graph_sha256: String,
    pub engine_version: String,
    pub sample_rate: f32,
    pub total_frames: usize,
    pub seed: u64,
}

impl OfflineReplayManifest {
    pub fn build(
        bundle: &str,
        initial_project: &[u8],
        sample_rate: f32,
        total_frames: usize,
        seed: u64,
    ) -> Self {
        Self {
            bundle_sha256: sha256_hex(bundle.as_bytes()),
            graph_sha256: sha256_hex(initial_project),
            engine_version: env!("CARGO_PKG_VERSION").to_owned(),
            sample_rate,
            total_frames,
            seed,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "bundleSha256": self.bundle_sha256,
            "graphSha256": self.graph_sha256,
            "engineVersion": self.engine_version,
            "sampleRate": self.sample_rate,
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

/// Deterministic offline replay output: PCM, digest, accepted/rejected counts,
/// structured audit trace, and last accepted project snapshot.
#[derive(Clone, Debug)]
pub struct OfflineReplayResult {
    pub stereo_interleaved: Vec<f32>,
    pub pcm_sha256: String,
    pub accepted_commands: usize,
    pub rejected_commands: usize,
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
    EngineVersionMismatch {
        expected: String,
        actual: String,
    },
    IncompleteWindow(&'static str),
    UnsortedControllerCalls,
    CallOutOfRange {
        sample_frame: usize,
        total_frames: usize,
    },
    Script(ScriptError),
    Project(String),
    Audio(NativeError),
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn pcm_f32le_sha256(samples: &[f32]) -> String {
    let mut hasher = Sha256::new();
    for sample in samples {
        hasher.update(sample.to_le_bytes());
    }
    format!("{:x}", hasher.finalize())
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
    let actual_engine = env!("CARGO_PKG_VERSION");
    if actual_engine != manifest.engine_version {
        return Err(ReplayError::EngineVersionMismatch {
            expected: manifest.engine_version.clone(),
            actual: actual_engine.to_owned(),
        });
    }
    if manifest.total_frames == 0 || block_partition.is_empty() {
        return Err(ReplayError::IncompleteWindow(
            "empty block partition or zero total frames",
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
    let mut accepted_commands = 0usize;
    let mut rejected_commands = 0usize;

    let mut stereo_interleaved = Vec::with_capacity(manifest.total_frames * 2);
    let mut left_buf = vec![0.0f32; max_block_frames];
    let mut right_buf = vec![0.0f32; max_block_frames];
    let mut pending_events: Vec<TimedEvent> = Vec::new();

    let mut cursor = 0usize;
    let mut call_idx = 0usize;

    for &block_frames in block_partition {
        let block_end = cursor + block_frames;
        let mut sub_start = cursor;
        while sub_start < block_end {
            while call_idx < calls.len() && calls[call_idx].sample_frame == sub_start {
                guard.begin_window();
                let call = &calls[call_idx];
                call_idx += 1;
                let mut reply = match script.begin_call(&call.method, &call.args) {
                    Ok(r) => r,
                    Err(ScriptError::Rejected(_)) => continue,
                    Err(err) => return Err(ReplayError::Script(err)),
                };
                while reply.is_none() {
                    let Some(command) = script.take_command() else {
                        return Err(ReplayError::IncompleteWindow(
                            "controller paused without issuing a command",
                        ));
                    };
                    let cmd_id = command.id;
                    let scope_ok = guard.validate_command(&command, generation);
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
                                    let mut stamped = *event;
                                    stamped.offset = 0;
                                    if prepared.processor.validate_events(&[stamped], 1).is_ok() {
                                        pending_events.push(stamped);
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
                            }
                            if applied {
                                accepted_commands += 1;
                            } else {
                                rejected_commands += 1;
                            }
                            applied
                        }
                        Err(ScopeViolation::StaleGeneration { .. })
                        | Err(ScopeViolation::DisallowedCommandKind { .. })
                        | Err(ScopeViolation::NodeOutsideSubgraph { .. })
                        | Err(ScopeViolation::ParameterNotGranted { .. })
                        | Err(ScopeViolation::PortOutsideScope { .. })
                        | Err(ScopeViolation::NonFiniteValue { .. })
                        | Err(ScopeViolation::EmptyParameterBatch)
                        | Err(ScopeViolation::InvalidEvent)
                        | Err(ScopeViolation::EventWindowSaturated { .. })
                        | Err(ScopeViolation::NonMonotonicCommandId { .. })
                        | Err(ScopeViolation::CommandAlreadyInFlight { .. })
                        | Err(ScopeViolation::UnexpectedAcknowledgement { .. }) => {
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
            let sub_frames = next_call_frame - sub_start;
            if sub_frames > 0 {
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
                        events: &pending_events,
                    })
                    .map_err(ReplayError::Audio)?;
                pending_events.clear();
                for i in 0..sub_frames {
                    stereo_interleaved.push(left[i]);
                    stereo_interleaved.push(right[i]);
                }
                sub_start += sub_frames;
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
        audit_trace: guard.audit_trace().to_vec(),
        final_project: last_accepted_project,
    })
}
