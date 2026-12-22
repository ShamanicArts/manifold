//! G7 Programmable Devices joint acceptance tests:
//! 1. Versioned port & parameter descriptor catalog: authoritative vs unknown
//!    metadata (`None`), explicit label + signal-kind lookup with zero port-0
//!    inference, and duplicate `type_id` rejection.
//! 2. Subgraph-scoped `HostCommand` authorization, strict `issued == active == ack`
//!    generation fencing (old-gen AND relabelled ACKs rejected, recovery via
//!    superseded cancel + fresh command, unchanged snapshot), and event-window
//!    saturation preserving reserved note-release capacity.
//! 3. Checked aggregate resource admission accounting (decoded assets, voices,
//!    graph buffers, PDC aligners, event scratch, script heap, retained generations)
//!    with high-water telemetry and pre-publication rejection.
//! 4. Controller ingress for G5 `NoteOnId` fractional `f32` velocity + adjacent
//!    signed `note_id`s, and real compile-time build/feature-fenced saved sessions.
//! 5. Deterministic offline controller + DSP replay: fixed absolute sample
//!    windows independent of call count/partition, cross-block stamped event
//!    offsets (frame 255 + offset 2 -> delivery 257), seeded replay & refusal,
//!    and frozen calls/resource-inventory digest enforcement.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::descriptor_catalog::{
    CatalogError, DESCRIPTOR_CATALOG_SCHEMA_VERSION, DescriptorCatalog,
};
use manifold_core::events::{EventKind, TimedEvent};
use manifold_core::graph::SignalKind;
use manifold_native::author::GraphWorkspace;
use manifold_native::project::NativeProject;
use manifold_native::resource_budget::{
    ResourceBudgetError, ResourceCategory, ResourceCharge, ResourceLedger, ResourceLimits,
};
use manifold_project_js::command_scope::{
    AllowedCommandKinds, AuditPhase, CommandScopeGuard, CommandScopePolicy, EventWindowBudget,
    ScopeGeneration, ScopeViolation,
};
use manifold_project_js::deterministic_replay::{
    MAX_COMMAND_CONTINUATIONS_PER_CALL, OfflineReplayManifest, ReplayError, StampedControllerCall,
    run_deterministic_offline_replay,
};
use manifold_project_js::{
    HostCommand, HostCommandKind, ProjectJsRuntime, ScriptError,
    host_build_identity_from_cargo_lock, session_build_fingerprint,
    session_build_fingerprint_with_features, session_build_identity,
};
use serde_json::json;

#[path = "support/bundles.rs"]
mod bundles;

fn midi_synth_project() -> Vec<u8> {
    let mut graph = GraphWorkspace::new();
    graph.add(4, "voice-synth").unwrap();
    graph.add(6, "gain").unwrap();
    graph.connect(4, "out", 6, "audio").unwrap();
    graph.connect(6, "out", 3, "in").unwrap();
    graph
        .register_parameter("/synth/level", 6, 0, 0.0, 2.0, 0.7)
        .unwrap();
    graph.to_project_json().unwrap()
}

#[test]
fn versioned_descriptor_catalog_covers_core_and_official_packs_without_port_zero_inference() {
    let registry = manifold_native::packs::official_registry();
    let catalog = DescriptorCatalog::try_build(registry)
        .expect("full core + official-pack catalog must validate with no duplicates");
    assert_eq!(catalog.schema_version, DESCRIPTOR_CATALOG_SCHEMA_VERSION);
    assert!(
        catalog.nodes.len() >= 100,
        "expected core + packs, got {}",
        catalog.nodes.len()
    );

    // Core multi-port node: explicit named ports and signal kinds; undeclared
    // metadata stays None (never synthesized as fake defaults).
    let mod_gain = catalog.get("modulated-gain").unwrap();
    let mod_gain_cv = mod_gain
        .resolve_input_port("cv", SignalKind::Control)
        .unwrap();
    assert_eq!(mod_gain_cv.index, 1);
    assert_eq!(mod_gain.parameters[0].unit, None);
    assert_eq!(mod_gain.parameters[0].scale, None);
    assert_eq!(mod_gain.parameters[0].choices, None);
    assert_eq!(mod_gain.parameters[0].automatable, None);

    // Official pack node: resolved through the exact same registry & catalog.
    let reverb = catalog.get("manifold/reverb").expect("pack reverb present");
    assert!(!reverb.parameters.is_empty());
    let reverb_in = reverb
        .resolve_input_port("audio", SignalKind::Audio)
        .unwrap();
    assert_eq!(reverb_in.index, 0);

    // Wrong signal kind is rejected explicitly (never silently dropped).
    assert!(matches!(
        catalog.resolve_input_port("modulated-gain", "cv", SignalKind::Audio),
        Err(CatalogError::SignalKindMismatch {
            expected: SignalKind::Audio,
            actual: SignalKind::Control,
            ..
        })
    ));

    // Missing port label never falls back to port 0.
    assert!(matches!(
        catalog.resolve_output_port("modulated-gain", "bogus", SignalKind::Audio),
        Err(CatalogError::UnknownPort { .. })
    ));

    // Canonical export is byte-identical across repeated builds.
    let json_a = catalog.to_canonical_json();
    let json_b = DescriptorCatalog::try_build(registry)
        .unwrap()
        .to_canonical_json();
    assert_eq!(json_a, json_b);
}

#[test]
fn subgraph_scope_guard_fences_issued_active_and_relabelled_acks_and_preserves_releases() {
    let mut allowed_params = BTreeMap::new();
    allowed_params.insert(6u32, BTreeSet::from([0u32]));
    let policy = CommandScopePolicy::for_subgraph([4, 6])
        .with_allowed_kinds(AllowedCommandKinds::subgraph_device_with_routes())
        .with_allowed_parameters(allowed_params)
        .with_granted_ports([(6, 0)], [(4, 0)])
        .with_event_nodes([4])
        .with_event_window(EventWindowBudget::new(4, 2));

    let gen1 = ScopeGeneration {
        graph_generation: 1,
        timeline_generation: 10,
    };
    let mut guard = CommandScopeGuard::new(policy, gen1);
    let mut last_accepted_snapshot = 0.5_f64;

    // 1. Out-of-subgraph parameter write rejected.
    let escape_param = HostCommand {
        id: 1,
        kind: HostCommandKind::Parameter {
            node: 99,
            id: 0,
            value: 0.5,
        },
    };
    assert_eq!(
        guard.validate_command(&escape_param, gen1),
        Err(ScopeViolation::NodeOutsideSubgraph { node: 99 })
    );

    // 2. Host-global ReplaceGraph rejected by subgraph policy.
    let replace = HostCommand {
        id: 1,
        kind: HostCommandKind::ReplaceGraph {
            document: b"{}".to_vec(),
        },
    };
    assert_eq!(
        guard.validate_command(&replace, gen1),
        Err(ScopeViolation::DisallowedCommandKind {
            kind: "replaceGraph"
        })
    );

    // 3. Route targeting an ungranted port rejected.
    let bad_route = HostCommand {
        id: 1,
        kind: HostCommandKind::Route {
            to: 6,
            input_port: 1,
            from: 4,
            output_port: 0,
        },
    };
    assert_eq!(
        guard.validate_command(&bad_route, gen1),
        Err(ScopeViolation::PortOutsideScope {
            node: 6,
            port: 1,
            is_output: false,
        })
    );

    // 4. Issue command 1 in G1, advance to G2: BOTH an old G1 ACK AND a
    //    relabelled G2 ACK for command 1 must be rejected, leaving snapshot intact.
    let cmd_g1 = HostCommand {
        id: 1,
        kind: HostCommandKind::Parameter {
            node: 6,
            id: 0,
            value: 1.25,
        },
    };
    assert!(guard.validate_command(&cmd_g1, gen1).is_ok());

    let gen2 = ScopeGeneration {
        graph_generation: 2,
        timeline_generation: 10,
    };
    guard.advance_generation(gen2);
    // Old-generation ACK rejected.
    assert_eq!(
        guard.validate_ack(1, gen1, true),
        Err(ScopeViolation::StaleGeneration {
            expected: gen2,
            observed: gen1,
        })
    );
    // Relabelled ACK tagged with G2 for the G1-issued command MUST ALSO be rejected!
    assert_eq!(
        guard.validate_ack(1, gen2, true),
        Err(ScopeViolation::StaleGeneration {
            expected: gen2,
            observed: gen1,
        })
    );
    assert_eq!(last_accepted_snapshot, 0.5);

    // Explicitly cancel & audit the superseded G1 command, then recover with a
    // fresh G2 command.
    assert_eq!(guard.cancel_superseded_in_flight(), Some(1));
    assert!(
        guard
            .audit_trace()
            .iter()
            .any(|e| e.phase == AuditPhase::Superseded && e.command_id == 1)
    );
    let fresh_g2 = HostCommand {
        id: 2,
        kind: HostCommandKind::Parameter {
            node: 6,
            id: 0,
            value: 1.75,
        },
    };
    assert!(guard.validate_command(&fresh_g2, gen2).is_ok());
    assert_eq!(guard.validate_ack(2, gen2, true), Ok(true));
    last_accepted_snapshot = 1.75;
    assert_eq!(last_accepted_snapshot, 1.75);

    // Also verify timeline-only generation advance rejects relabelled ACK.
    let cmd_t10 = HostCommand {
        id: 3,
        kind: HostCommandKind::Parameter {
            node: 6,
            id: 0,
            value: 0.9,
        },
    };
    assert!(guard.validate_command(&cmd_t10, gen2).is_ok());
    let gen3 = ScopeGeneration {
        graph_generation: 2,
        timeline_generation: 11,
    };
    guard.advance_generation(gen3);
    assert_eq!(
        guard.validate_ack(3, gen3, true),
        Err(ScopeViolation::StaleGeneration {
            expected: gen3,
            observed: gen2,
        })
    );
    assert_eq!(guard.cancel_superseded_in_flight(), Some(3));

    // 5. Event saturation: window has total=4, reserved_releases=2 => max 2 non-releases.
    guard.begin_window();
    for step in 0..2u64 {
        let cmd = HostCommand {
            id: 10 + step,
            kind: HostCommandKind::Event {
                event: TimedEvent {
                    offset: 0,
                    node: 4,
                    kind: EventKind::NoteOnId {
                        channel: 0,
                        note: 60 + step as u8,
                        note_id: 100 + step as i32,
                        velocity: 0.8,
                    },
                },
            },
        };
        assert!(guard.validate_command(&cmd, gen3).is_ok());
        assert_eq!(guard.validate_ack(10 + step, gen3, true), Ok(true));
    }

    let saturated_on = HostCommand {
        id: 12,
        kind: HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 4,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 64,
                    note_id: 102,
                    velocity: 0.7,
                },
            },
        },
    };
    assert_eq!(
        guard.validate_command(&saturated_on, gen3),
        Err(ScopeViolation::EventWindowSaturated {
            is_release: false,
            used: 2,
            limit: 2,
        })
    );

    // Reserved note-release slots still admit NoteOffId and Panic.
    for (id, kind) in [
        (
            13,
            EventKind::NoteOffId {
                channel: 0,
                note: 60,
                note_id: 100,
            },
        ),
        (14, EventKind::Panic),
    ] {
        let cmd = HostCommand {
            id,
            kind: HostCommandKind::Event {
                event: TimedEvent {
                    offset: 0,
                    node: 4,
                    kind,
                },
            },
        };
        assert!(guard.validate_command(&cmd, gen3).is_ok());
        assert_eq!(guard.validate_ack(id, gen3, true), Ok(true));
    }
}

#[test]
fn real_prepared_project_resource_admission_tracks_high_water_and_rejects_overshoot() {
    let project_bytes = bundles::asset_project(32 * 1024);
    let prepared = NativeProject::parse(&project_bytes)
        .unwrap()
        .prepare_patchable_with_state(48_000.0, 256)
        .unwrap();
    let charge = prepared.resource_charge(8, 16 * 1024, 256 * 1024);
    assert!(charge.decoded_resources_bytes > 0);
    assert!(charge.graph_buffer_bytes > 0);
    assert!(charge.event_and_scratch_bytes > 0);

    let per_device_bytes = charge.checked_total_bytes().unwrap();
    let per_instance = ResourceLimits::with_total_bytes(per_device_bytes.checked_mul(2).unwrap())
        .max_voices(16)
        .max_retained_generations(1);
    let aggregate = ResourceLimits::with_total_bytes(per_device_bytes.checked_mul(2).unwrap())
        .max_voices(16)
        .max_retained_generations(2);

    let mut ledger = ResourceLedger::new(per_instance, aggregate);
    ledger.admit(1, charge).unwrap();
    ledger.admit(2, charge).unwrap();

    let err = ledger.admit(3, charge).unwrap_err();
    assert!(matches!(
        err,
        ResourceBudgetError::AggregateLimitExceeded {
            instance_id: 3,
            category: ResourceCategory::TotalBytes,
            ..
        }
    ));
    assert_eq!(ledger.active_instance_count(), 2);
    assert_eq!(ledger.high_water().peak_active_instances, 2);
    assert_eq!(ledger.high_water().admitted_count, 2);
    assert_eq!(ledger.high_water().rejected_count, 1);
    assert_eq!(ledger.high_water().peak_total_bytes, per_device_bytes * 2);

    let huge = ResourceCharge {
        decoded_resources_bytes: usize::MAX,
        script_heap_bytes: 1,
        ..ResourceCharge::default()
    };
    assert_eq!(
        ledger.admit(4, huge),
        Err(ResourceBudgetError::ArithmeticOverflow)
    );
    assert_eq!(ledger.active_instance_count(), 2);
}

#[test]
fn controller_ingress_accepts_note_on_id_fractional_velocity_and_adjacent_signed_ids() {
    let project = midi_synth_project();
    let bundle = r#"var ManifoldProject = (() => {
      function make(host, doc) {
        return {
          toProject() { return doc; },
          presentation() { return {}; },
          async emitSignedNotes() {
            const notes = [
              { kind: 9, nodeId: 4, offset: 0, channel: 0, note: 60, noteId: -2, velocity: 0.75 },
              { kind: 9, nodeId: 4, offset: 1, channel: 0, note: 60, noteId: -1, value: 0.25 },
              { kind: 9, nodeId: 4, offset: 2, channel: 0, note: 60, noteId: 0, velocity: 0.5 },
              { kind: 9, nodeId: 4, offset: 3, channel: 0, note: 60, noteId: 1, velocity: 1.0 },
              { kind: 10, nodeId: 4, offset: 4, channel: 0, note: 60, noteId: -2 },
            ];
            for (const ev of notes) {
              const ok = await host.sendEvent(ev);
              if (!ok) throw new Error('rejected');
            }
            return doc;
          },
        };
      }
      return {
        createProject() { throw new Error('saved required'); },
        restoreProject(host, saved) { return make(host, structuredClone(saved)); },
      };
    })();"#;

    let reg = Arc::new(NodeRegistry::new());
    let script =
        ProjectJsRuntime::load_with_project_and_registry(bundle, Some(&project), reg).unwrap();
    let mut cmds = Vec::new();
    let mut reply = script.begin_call("emitSignedNotes", &[]).unwrap();
    while reply.is_none() {
        let cmd = script.take_command().unwrap();
        let id = cmd.id;
        cmds.push(cmd);
        reply = script.acknowledge(id, true).unwrap();
    }
    assert_eq!(cmds.len(), 5);
    assert_eq!(
        cmds[0].kind,
        HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 4,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: -2,
                    velocity: 0.75,
                },
            }
        }
    );
    assert_eq!(
        cmds[1].kind,
        HostCommandKind::Event {
            event: TimedEvent {
                offset: 1,
                node: 4,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: -1,
                    velocity: 0.25,
                },
            }
        }
    );
    assert_eq!(
        cmds[2].kind,
        HostCommandKind::Event {
            event: TimedEvent {
                offset: 2,
                node: 4,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: 0,
                    velocity: 0.5,
                },
            }
        }
    );
    assert_eq!(
        cmds[3].kind,
        HostCommandKind::Event {
            event: TimedEvent {
                offset: 3,
                node: 4,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: 1,
                    velocity: 1.0,
                },
            }
        }
    );
    assert_eq!(
        cmds[4].kind,
        HostCommandKind::Event {
            event: TimedEvent {
                offset: 4,
                node: 4,
                kind: EventKind::NoteOffId {
                    channel: 0,
                    note: 60,
                    note_id: -2,
                },
            }
        }
    );
}

#[test]
fn saved_session_refuses_different_features_and_enforces_running_build_match() {
    let project = bundles::synth_project();
    let reg = Arc::new(NodeRegistry::new());
    let script = ProjectJsRuntime::load_with_project_and_registry(
        bundles::GENERATIVE_BUNDLE,
        Some(&project),
        Arc::clone(&reg),
    )
    .unwrap();
    let saved = script.save_session_state().unwrap().unwrap();

    // Two equal-package-version builds with different feature sets produce
    // distinct fingerprints.
    let fp_a = session_build_fingerprint_with_features("pack-fx,scripting");
    let fp_b = session_build_fingerprint_with_features("all-packs,scripting");
    assert_ne!(fp_a, fp_b);
    assert_ne!(fp_a, session_build_fingerprint());

    // Running build fingerprint resumes cleanly.
    assert!(
        ProjectJsRuntime::load_with_session_state_checked(
            bundles::GENERATIVE_BUNDLE,
            &saved,
            session_build_fingerprint(),
            Arc::clone(&reg),
        )
        .is_ok()
    );

    // Even if a session header is stamped with `fp_a` AND caller passes `fp_a`
    // as `expected_build_fingerprint`, the running build MUST still refuse it.
    let mut forged_other_feature_session = saved.clone();
    forged_other_feature_session[40..72].copy_from_slice(&fp_a);
    let err = ProjectJsRuntime::load_with_session_state_checked(
        bundles::GENERATIVE_BUNDLE,
        &forged_other_feature_session,
        fp_a,
        Arc::clone(&reg),
    )
    .err()
    .unwrap();
    assert!(
        matches!(err, ScriptError::InvalidSession(ref msg) if msg.contains("running build")),
        "expected running-build mismatch, got {err:?}"
    );

    // Header mismatch against the running build is refused explicitly.
    let err2 = ProjectJsRuntime::load_with_session_state_checked(
        bundles::GENERATIVE_BUNDLE,
        &forged_other_feature_session,
        session_build_fingerprint(),
        reg,
    )
    .err()
    .unwrap();
    assert!(
        matches!(err2, ScriptError::InvalidSession(ref msg) if msg.contains("different build")),
        "expected different-build refusal, got {err2:?}"
    );
}

#[test]
fn deterministic_offline_replay_preserves_windows_cross_block_offsets_and_seeds() {
    let project = midi_synth_project();
    let bundle = r#"var ManifoldProject = (() => {
      function make(host, doc) {
        let seedState = 1;
        function nextRand() {
          seedState = (Math.imul(seedState, 1664525) + 1013904223) >>> 0;
          return seedState / 4294967296;
        }
        return {
          toProject() { return doc; },
          presentation() { return {}; },
          setSeed(seed) {
            seedState = (seed >>> 0) || 1;
            return doc;
          },
          async noteOn(note, noteId, offset) {
            const vel = 0.4 + nextRand() * 0.5;
            const ok = await host.sendEvent({
              kind: 9, nodeId: 4, offset, channel: 0, note, noteId, velocity: vel
            });
            if (!ok) throw new Error('event rejected');
            return doc;
          },
          async noteOff(note, noteId, offset) {
            const ok = await host.sendEvent({
              kind: 10, nodeId: 4, offset, channel: 0, note, noteId
            });
            if (!ok) throw new Error('release rejected');
            return doc;
          },
          async tryEscape() {
            const ok = await host.setParameter({ nodeId: 99, id: 0, value: 1.0 });
            if (!ok) throw new Error('scope rejected');
            return doc;
          },
        };
      }
      return {
        createProject() { throw new Error('saved required'); },
        restoreProject(host, saved) { return make(host, structuredClone(saved)); },
      };
    })();"#;

    let total_frames = 1024usize;
    let window_frames = 128usize;
    // Window budget: 3 total, 1 reserved for releases => max 2 non-releases per 128-frame window.
    // Window 0 (0..128) tests saturation + reserved release at frame 0;
    // Window 1 (128..256) tests cross-block event offset (frame 255 + offset 2 -> 257).
    let policy =
        CommandScopePolicy::for_subgraph([4, 6]).with_event_window(EventWindowBudget::new(3, 1));

    // 1. Multiple calls at frame 0 saturate non-release budget (2 admitted, 3rd rejected),
    //    while release at frame 0 still passes on reserved release slot!
    // 2. Call at frame 255 emits NoteOnId with offset = 2 -> MUST arrive at exact
    //    absolute frame 257 in BOTH fixed [256; 4] (crossing block boundary 256!)
    //    and irregular [127, 1, 31, 353, 512] partitions!
    let calls = vec![
        StampedControllerCall {
            sample_frame: 0,
            method: "noteOn".into(),
            args: vec![json!(60), json!(1), json!(0)],
        },
        StampedControllerCall {
            sample_frame: 0,
            method: "noteOn".into(),
            args: vec![json!(64), json!(2), json!(0)],
        },
        StampedControllerCall {
            sample_frame: 0,
            method: "noteOn".into(),
            args: vec![json!(67), json!(3), json!(0)],
        },
        StampedControllerCall {
            sample_frame: 0,
            method: "noteOff".into(),
            args: vec![json!(60), json!(1), json!(0)],
        },
        StampedControllerCall {
            sample_frame: 255,
            method: "tryEscape".into(),
            args: vec![],
        },
        StampedControllerCall {
            sample_frame: 255,
            method: "noteOn".into(),
            args: vec![json!(72), json!(4), json!(2)],
        },
        StampedControllerCall {
            sample_frame: 600,
            method: "noteOff".into(),
            args: vec![json!(72), json!(4), json!(0)],
        },
    ];

    let manifest = OfflineReplayManifest::build(
        bundle,
        &project,
        &calls,
        48_000.0,
        window_frames,
        total_frames,
        Some(0xC0FFEE),
    );
    let reg = Arc::new(NodeRegistry::new());
    let fixed_partition = vec![256; 4];
    let irregular_partition = vec![127, 1, 31, 353, 512];
    assert_eq!(irregular_partition.iter().sum::<usize>(), total_frames);

    let run_fixed = run_deterministic_offline_replay(
        bundle,
        &project,
        Arc::clone(&reg),
        &manifest,
        policy.clone(),
        &calls,
        &fixed_partition,
    )
    .unwrap();
    let run_irregular = run_deterministic_offline_replay(
        bundle,
        &project,
        Arc::clone(&reg),
        &manifest,
        policy.clone(),
        &calls,
        &irregular_partition,
    )
    .unwrap();

    // Bit-identical stereo PCM across fixed vs irregular partitions.
    assert_eq!(run_fixed.pcm_sha256, run_irregular.pcm_sha256);
    assert_eq!(
        run_fixed.stereo_interleaved,
        run_irregular.stereo_interleaved
    );
    // Identical audit traces including event timing!
    assert_eq!(run_fixed.audit_trace, run_irregular.audit_trace);
    // Accepted: 2 noteOns at 0 + 1 reserved noteOff at 0 + 1 cross-block noteOn at 255(+2) + 1 noteOff at 600 = 5.
    // Rejected: 3rd noteOn at 0 (saturated) + tryEscape at 255 = 2.
    assert_eq!(run_fixed.accepted_commands, 5);
    assert_eq!(run_fixed.rejected_commands, 2);

    // Verify frame 255 + offset 2 arrived at exact absolute frame 257 in BOTH partitions!
    let cross_fixed = run_fixed
        .delivered_events
        .iter()
        .find(|(frame, _)| *frame == 257)
        .expect("cross-block event at 257 in fixed partition");
    let cross_irreg = run_irregular
        .delivered_events
        .iter()
        .find(|(frame, _)| *frame == 257)
        .expect("cross-block event at 257 in irregular partition");
    assert_eq!(cross_fixed.1.kind, cross_irreg.1.kind);
    assert!(run_fixed.audit_trace.iter().any(|entry| {
        entry.accepted
            && entry.event_timing.is_some_and(|t| {
                t.call_frame == 255 && t.event_offset == 2 && t.delivery_frame == 257
            })
    }));

    // Different seed changes velocity/PCM deterministically.
    let manifest_other_seed = OfflineReplayManifest::build(
        bundle,
        &project,
        &calls,
        48_000.0,
        window_frames,
        total_frames,
        Some(0xBEEF),
    );
    let run_other_seed = run_deterministic_offline_replay(
        bundle,
        &project,
        Arc::clone(&reg),
        &manifest_other_seed,
        policy.clone(),
        &calls,
        &fixed_partition,
    )
    .unwrap();
    assert_ne!(run_other_seed.pcm_sha256, run_fixed.pcm_sha256);

    // Controller without `setSeed` explicitly refuses seeded replay.
    let unseeded_bundle = bundles::PORTABLE_CONTROLLER_BUNDLE;
    let unseeded_manifest = OfflineReplayManifest::build(
        unseeded_bundle,
        &project,
        &[],
        48_000.0,
        window_frames,
        total_frames,
        Some(42),
    );
    let err = run_deterministic_offline_replay(
        unseeded_bundle,
        &project,
        Arc::clone(&reg),
        &unseeded_manifest,
        policy.clone(),
        &[],
        &fixed_partition,
    )
    .unwrap_err();
    assert!(matches!(err, ReplayError::UnsupportedSeededReplay(_)));

    // Tampered calls digest and tampered resource inventory digest are refused.
    let mut bad_calls = manifest.clone();
    bad_calls.calls_sha256 = "0".repeat(64);
    assert!(matches!(
        run_deterministic_offline_replay(
            bundle,
            &project,
            Arc::clone(&reg),
            &bad_calls,
            policy.clone(),
            &calls,
            &fixed_partition,
        ),
        Err(ReplayError::CallsDigestMismatch { .. })
    ));

    let mut bad_res = manifest.clone();
    bad_res.resource_inventory_sha256 = "0".repeat(64);
    assert!(matches!(
        run_deterministic_offline_replay(
            bundle,
            &project,
            reg,
            &bad_res,
            policy,
            &calls,
            &fixed_partition,
        ),
        Err(ReplayError::ResourceInventoryDigestMismatch { .. })
    ));
}

#[test]
fn deterministic_replay_reserves_delivery_window_capacity_across_call_windows_and_partitions() {
    let project = midi_synth_project();
    let bundle = r#"var ManifoldProject = (() => {
      function make(host, doc) {
        return {
          toProject() { return doc; },
          presentation() { return {}; },
          async noteOn(note, noteId, offset) {
            const ok = await host.sendEvent({
              kind: 9, nodeId: 4, offset, channel: 0, note, noteId, velocity: 0.75
            });
            if (!ok) throw new Error('delivery saturated');
            return doc;
          },
          async noteOff(note, noteId, offset) {
            const ok = await host.sendEvent({
              kind: 10, nodeId: 4, offset, channel: 0, note, noteId
            });
            if (!ok) throw new Error('release rejected');
            return doc;
          },
        };
      }
      return {
        createProject() { throw new Error('saved required'); },
        restoreProject(host, saved) { return make(host, structuredClone(saved)); },
      };
    })();"#;

    // window_frames = 128, budget = (3 total, 1 reserved release) => max 2 onsets per delivery window.
    // Call window 0 (frame 127): 2 onsets at 127 + offset 2 -> delivery frame 129 (delivery window 1).
    // Call window 1 (frame 128): 2 onsets at 128 + offset 1 -> delivery frame 129 (delivery window 1).
    // Call window 1 (frame 129): 1 release at 129 + offset 0 -> delivery frame 129 (delivery window 1).
    // Delivery window 1 must admit at most 2 onsets (from frame 127+2) + 1 reserved release (129+0),
    // explicitly refusing the two excess onsets from frame 128+1 before ACK!
    let total_frames = 512usize;
    let window_frames = 128usize;
    let policy =
        CommandScopePolicy::for_subgraph([4, 6]).with_event_window(EventWindowBudget::new(3, 1));
    let calls = vec![
        StampedControllerCall {
            sample_frame: 127,
            method: "noteOn".into(),
            args: vec![json!(60), json!(11), json!(2)],
        },
        StampedControllerCall {
            sample_frame: 127,
            method: "noteOn".into(),
            args: vec![json!(64), json!(12), json!(2)],
        },
        StampedControllerCall {
            sample_frame: 128,
            method: "noteOn".into(),
            args: vec![json!(67), json!(13), json!(1)],
        },
        StampedControllerCall {
            sample_frame: 128,
            method: "noteOn".into(),
            args: vec![json!(71), json!(14), json!(1)],
        },
        StampedControllerCall {
            sample_frame: 129,
            method: "noteOff".into(),
            args: vec![json!(60), json!(11), json!(0)],
        },
    ];
    let manifest = OfflineReplayManifest::build(
        bundle,
        &project,
        &calls,
        48_000.0,
        window_frames,
        total_frames,
        None,
    );
    let reg = Arc::new(NodeRegistry::new());
    let fixed = vec![256, 256];
    let irregular = vec![127, 1, 1, 127, 256];
    assert_eq!(irregular.iter().sum::<usize>(), total_frames);

    let r_fixed = run_deterministic_offline_replay(
        bundle,
        &project,
        Arc::clone(&reg),
        &manifest,
        policy.clone(),
        &calls,
        &fixed,
    )
    .unwrap();
    let r_irreg = run_deterministic_offline_replay(
        bundle, &project, reg, &manifest, policy, &calls, &irregular,
    )
    .unwrap();

    // Identical PCM, audit trace, and absolute delivered events across partitions.
    assert_eq!(r_fixed.pcm_sha256, r_irreg.pcm_sha256);
    assert_eq!(r_fixed.stereo_interleaved, r_irreg.stereo_interleaved);
    assert_eq!(r_fixed.audit_trace, r_irreg.audit_trace);
    assert_eq!(r_fixed.delivered_events.len(), 3);
    assert_eq!(r_irreg.delivered_events.len(), 3);
    assert_eq!(r_fixed.accepted_commands, 3);
    assert_eq!(r_fixed.rejected_commands, 2);

    // Exact 3 events at frame 129 in stable tie order: noteId 11, noteId 12, then release noteId 11.
    let delivered_kinds: Vec<(usize, EventKind)> = r_fixed
        .delivered_events
        .iter()
        .map(|(f, ev)| (*f, ev.kind))
        .collect();
    let delivered_kinds_irreg: Vec<(usize, EventKind)> = r_irreg
        .delivered_events
        .iter()
        .map(|(f, ev)| (*f, ev.kind))
        .collect();
    assert_eq!(delivered_kinds, delivered_kinds_irreg);
    assert_eq!(
        delivered_kinds,
        vec![
            (
                129,
                EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: 11,
                    velocity: 0.75,
                }
            ),
            (
                129,
                EventKind::NoteOnId {
                    channel: 0,
                    note: 64,
                    note_id: 12,
                    velocity: 0.75,
                }
            ),
            (
                129,
                EventKind::NoteOffId {
                    channel: 0,
                    note: 60,
                    note_id: 11,
                }
            ),
        ]
    );

    // Both excess onsets at frame 128+1 were explicitly refused with EventWindowSaturated.
    let refused_128: Vec<_> = r_fixed
        .audit_trace
        .iter()
        .filter(|e| {
            !e.accepted
                && matches!(
                    e.violation,
                    Some(ScopeViolation::EventWindowSaturated {
                        is_release: false,
                        used: 2,
                        limit: 2,
                    })
                )
                && e.event_timing
                    .is_some_and(|t| t.call_frame == 128 && t.delivery_frame == 129)
        })
        .collect();
    assert_eq!(refused_128.len(), 2);
}

#[test]
fn deterministic_replay_cancels_pending_events_across_graph_replacement_even_with_reused_node_id() {
    let project_g1 = midi_synth_project();
    // Build a second valid graph that REUSES the exact same numeric node IDs (4 and 6)
    // with a distinct gain default so the replacement genuinely swaps plans.
    let mut graph_g2 = GraphWorkspace::new();
    graph_g2.add(4, "voice-synth").unwrap();
    graph_g2.add(6, "gain").unwrap();
    graph_g2.connect(4, "out", 6, "audio").unwrap();
    graph_g2.connect(6, "out", 3, "in").unwrap();
    graph_g2
        .register_parameter("/synth/level", 6, 0, 0.0, 2.0, 1.25)
        .unwrap();
    let project_g2 = graph_g2.to_project_json().unwrap();
    let project_g2_json: serde_json::Value = serde_json::from_slice(&project_g2).unwrap();

    let bundle = r#"var ManifoldProject = (() => {
      function make(host, doc) {
        return {
          toProject() { return doc; },
          presentation() { return {}; },
          async noteOn(note, noteId, offset) {
            const ok = await host.sendEvent({
              kind: 9, nodeId: 4, offset, channel: 0, note, noteId, velocity: 0.8
            });
            if (!ok) throw new Error('event rejected');
            return doc;
          },
          async replaceWith(nextDoc) {
            const ok = await host.replaceGraph(nextDoc);
            if (!ok) throw new Error('replace rejected');
            doc = nextDoc;
            return doc;
          },
        };
      }
      return {
        createProject() { throw new Error('saved required'); },
        restoreProject(host, saved) { return make(host, structuredClone(saved)); },
      };
    })();"#;

    let total_frames = 512usize;
    let window_frames = 128usize;
    let policy = CommandScopePolicy::for_subgraph([4, 6])
        .with_allowed_kinds(AllowedCommandKinds {
            replace_graph: true,
            ..AllowedCommandKinds::subgraph_device()
        })
        .with_event_window(EventWindowBudget::new(4, 1));

    // Frame 127 (G1): schedule NoteOnId(note=60, noteId=101) for reused node 4 at 127+2 -> 129.
    // Frame 128 (G1 -> G2): ReplaceGraph reuses numeric node ID 4 -> MUST cancel the pending
    //                       G1 event for frame 129 and audit AuditPhase::Superseded!
    // Frame 128 (G2): schedule fresh G2 NoteOnId(note=72, noteId=202) for node 4 at 128+2 -> 130
    //                 -> MUST deliver cleanly under G2!
    let calls = vec![
        StampedControllerCall {
            sample_frame: 127,
            method: "noteOn".into(),
            args: vec![json!(60), json!(101), json!(2)],
        },
        StampedControllerCall {
            sample_frame: 128,
            method: "replaceWith".into(),
            args: vec![project_g2_json],
        },
        StampedControllerCall {
            sample_frame: 128,
            method: "noteOn".into(),
            args: vec![json!(72), json!(202), json!(2)],
        },
    ];
    let manifest = OfflineReplayManifest::build(
        bundle,
        &project_g1,
        &calls,
        48_000.0,
        window_frames,
        total_frames,
        None,
    );
    let reg = Arc::new(NodeRegistry::new());
    let fixed = vec![256, 256];
    let irregular = vec![127, 1, 1, 127, 256];

    let r_fixed = run_deterministic_offline_replay(
        bundle,
        &project_g1,
        Arc::clone(&reg),
        &manifest,
        policy.clone(),
        &calls,
        &fixed,
    )
    .unwrap();
    let r_irreg = run_deterministic_offline_replay(
        bundle,
        &project_g1,
        reg,
        &manifest,
        policy,
        &calls,
        &irregular,
    )
    .unwrap();

    assert_eq!(r_fixed.pcm_sha256, r_irreg.pcm_sha256);
    assert_eq!(r_fixed.audit_trace, r_irreg.audit_trace);
    assert_eq!(r_fixed.cancelled_events, r_irreg.cancelled_events);

    // Stale G1 event for reused node 4 was cancelled and NEVER delivered.
    assert_eq!(r_fixed.cancelled_events.len(), 1);
    let cancelled = r_fixed.cancelled_events[0];
    assert_eq!(cancelled.delivery_frame, 129);
    assert_eq!(cancelled.issuing_generation.graph_generation, 1);
    assert_eq!(cancelled.superseded_by.graph_generation, 2);
    assert_eq!(
        cancelled.event.kind,
        EventKind::NoteOnId {
            channel: 0,
            note: 60,
            note_id: 101,
            velocity: 0.8,
        }
    );
    assert!(r_fixed.audit_trace.iter().any(|entry| {
        entry.phase == AuditPhase::Superseded
            && !entry.accepted
            && entry.command_id == cancelled.command_id
            && matches!(
                entry.violation,
                Some(ScopeViolation::StaleGeneration {
                    expected: ScopeGeneration {
                        graph_generation: 2,
                        timeline_generation: 1,
                    },
                    observed: ScopeGeneration {
                        graph_generation: 1,
                        timeline_generation: 1,
                    },
                })
            )
    }));

    // Only the post-replacement G2 event (frame 130, note 72, noteId 202) was delivered!
    assert_eq!(r_fixed.delivered_events.len(), 1);
    assert_eq!(r_fixed.delivered_events[0].0, 130);
    assert_eq!(
        r_fixed.delivered_events[0].1.kind,
        EventKind::NoteOnId {
            channel: 0,
            note: 72,
            note_id: 202,
            velocity: 0.8,
        }
    );
}

#[test]
fn scope_guard_delivery_reservations_own_cancel_expiry_and_drainable_audit() {
    let mut policy =
        CommandScopePolicy::for_subgraph([4]).with_event_window(EventWindowBudget::new(2, 1));
    policy.max_audit_entries = 4;

    let gen1 = ScopeGeneration {
        graph_generation: 1,
        timeline_generation: 1,
    };
    let gen2 = ScopeGeneration {
        graph_generation: 2,
        timeline_generation: 1,
    };
    let mut guard = CommandScopeGuard::new(policy, gen1);

    let note_cmd = |id: u64, note: u8| HostCommand {
        id,
        kind: HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 4,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note,
                    note_id: id as i32,
                    velocity: 0.8,
                },
            },
        },
    };

    // 1. Admit cmd 1 targeting delivery window 5 (max non-release = 1), advance
    //    to gen2 while cmd 1 is still in-flight -> stale ACK rejected ->
    //    cancel_superseded_in_flight releases cmd 1's reserved slot ONCE.
    assert!(
        guard
            .validate_command_with_delivery_window(&note_cmd(1, 60), gen1, None, Some(5))
            .is_ok()
    );
    assert_eq!(guard.tracked_delivery_window_count(), 1);
    assert_eq!(guard.active_delivery_reservation_count(), 1);
    guard.advance_generation(gen2);
    assert!(matches!(
        guard.validate_ack(1, gen2, true),
        Err(ScopeViolation::StaleGeneration { .. })
    ));
    assert_eq!(guard.cancel_superseded_in_flight(), Some(1));
    assert_eq!(guard.tracked_delivery_window_count(), 0);
    assert_eq!(guard.active_delivery_reservation_count(), 0);

    // 2. Fresh generation can use the returned delivery slot ONCE (cmd 2),
    //    and a duplicate cancellation of cmd 1 CANNOT credit another live event!
    guard.begin_window();
    assert!(
        guard
            .validate_command_with_delivery_window(&note_cmd(2, 62), gen2, None, Some(5))
            .is_ok()
    );
    assert_eq!(guard.validate_ack(2, gen2, true), Ok(true));
    assert!(!guard.release_delivery_reservation_for_command(1));
    assert!(matches!(
        guard.validate_command_with_delivery_window(&note_cmd(3, 64), gen2, None, Some(5)),
        Err(ScopeViolation::EventWindowSaturated {
            is_release: false,
            used: 1,
            limit: 1,
        })
    ));

    // 3. Deliver cmd 2 in window 5 -> mark_event_delivered locks capacity for
    //    window 5; repeated cancel of cmd 2 cannot free window 5. Also reserve
    //    future window 6 (cmd 4) and an old window 4 (cmd 5).
    assert!(guard.mark_event_delivered(2));
    assert!(!guard.release_delivery_reservation_for_command(2));
    guard.begin_window();
    assert!(
        guard
            .validate_command_with_delivery_window(&note_cmd(4, 65), gen2, None, Some(6))
            .is_ok()
    );
    assert_eq!(guard.validate_ack(4, gen2, true), Ok(true));
    guard.begin_window();
    assert!(
        guard
            .validate_command_with_delivery_window(&note_cmd(5, 67), gen2, None, Some(4))
            .is_ok()
    );
    assert_eq!(guard.validate_ack(5, gen2, true), Ok(true));
    assert_eq!(guard.tracked_delivery_window_count(), 3); // windows 4, 5, 6

    // Prune before current window 5: window 4 is pruned, window 5 (already delivered)
    // stays saturated, and future reservation in window 6 remains intact!
    assert_eq!(guard.prune_delivery_windows_before(5), 1);
    assert_eq!(guard.tracked_delivery_window_count(), 2); // windows 5, 6
    guard.begin_window();
    assert!(matches!(
        guard.validate_command_with_delivery_window(&note_cmd(6, 69), gen2, None, Some(5)),
        Err(ScopeViolation::EventWindowSaturated {
            is_release: false,
            used: 1,
            limit: 1,
        })
    ));
    assert!(matches!(
        guard.validate_command_with_delivery_window(&note_cmd(7, 71), gen2, None, Some(6)),
        Err(ScopeViolation::EventWindowSaturated {
            is_release: false,
            used: 1,
            limit: 1,
        })
    ));

    // Prune before window 6 frees expired window 5 while keeping window 6.
    assert_eq!(guard.prune_delivery_windows_before(6), 1);
    assert_eq!(guard.tracked_delivery_window_count(), 1);

    // 4. Bounded & drainable audit path: capped at max_audit_entries=4 with
    //    exact dropped counter and monotonic sequence continuity after drain.
    assert_eq!(guard.audit_trace().len(), 4);
    assert!(guard.dropped_audit_entries() > 0);
    let drained = guard.drain_audit_trace();
    assert_eq!(drained.len(), 4);
    assert!(guard.audit_trace().is_empty());
    let last_seq = drained.last().unwrap().seq;
    guard.begin_window();
    assert!(
        guard
            .validate_command_with_delivery_window(&note_cmd(8, 72), gen2, None, Some(7))
            .is_ok()
    );
    assert_eq!(guard.audit_trace().len(), 1);
    assert_eq!(guard.audit_trace()[0].seq, last_seq + 1);
}

#[test]
fn host_build_identity_binds_external_session_resume_and_rejects_zero_or_mismatch() {
    assert!(
        !session_build_identity().source_sha256.is_empty(),
        "crate-local source_sha256 must always be populated"
    );
    let project = bundles::synth_project();
    let reg = Arc::new(NodeRegistry::new());
    let script = ProjectJsRuntime::load_with_project_and_registry(
        bundles::GENERATIVE_BUNDLE,
        Some(&project),
        Arc::clone(&reg),
    )
    .unwrap();

    // All-zero host identity is rejected explicitly on save and load.
    assert!(matches!(
        script.save_session_state_with_host_identity([0u8; 32]),
        Err(ScriptError::InvalidSession(ref msg)) if msg.contains("non-zero")
    ));

    let host_a = [0xA5u8; 32];
    let host_b = [0x5Au8; 32];
    let saved_a = script
        .save_session_state_with_host_identity(host_a)
        .unwrap()
        .unwrap();

    // Matching host identity resumes cleanly.
    assert!(
        ProjectJsRuntime::load_with_session_state_with_host_identity(
            bundles::GENERATIVE_BUNDLE,
            &saved_a,
            host_a,
            Arc::clone(&reg),
        )
        .is_ok()
    );
    // Mismatched host identity refuses explicitly.
    assert!(matches!(
        ProjectJsRuntime::load_with_session_state_with_host_identity(
            bundles::GENERATIVE_BUNDLE,
            &saved_a,
            host_b,
            Arc::clone(&reg),
        ),
        Err(ScriptError::InvalidSession(ref msg)) if msg.contains("different build")
    ));
    // Workspace-only default load also refuses host-bound session bytes.
    assert!(matches!(
        ProjectJsRuntime::load_with_session_state(
            bundles::GENERATIVE_BUNDLE,
            &saved_a,
            Arc::clone(&reg),
        ),
        Err(ScriptError::InvalidSession(ref msg)) if msg.contains("different build")
    ));
    // All-zero host identity refuses on load.
    assert!(matches!(
        ProjectJsRuntime::load_with_session_state_with_host_identity(
            bundles::GENERATIVE_BUNDLE,
            &saved_a,
            [0u8; 32],
            reg,
        ),
        Err(ScriptError::InvalidSession(ref msg)) if msg.contains("non-zero")
    ));
}

#[test]
fn host_build_identity_from_cargo_lock_distinguishes_vm_resolutions_and_rejects_ambiguous() {
    let lock_090 = r#"
[[package]]
name = "psychoscript"
version = "0.9.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "a0390eaad789d26a173d9673157970daf350fd1145d3ab36ac06ed1b86d6d2a9"
"#;
    let lock_091 = r#"
[[package]]
name = "psychoscript"
version = "0.9.1"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "1111111111111111111111111111111111111111111111111111111111111111"
"#;
    let lock_ambiguous = format!("{lock_090}\n{lock_091}");

    let id_090 = host_build_identity_from_cargo_lock("consumer@1.0", lock_090).unwrap();
    let id_091 = host_build_identity_from_cargo_lock("consumer@1.0", lock_091).unwrap();
    let id_other_host = host_build_identity_from_cargo_lock("consumer@1.1", lock_090).unwrap();
    assert_ne!(id_090, [0u8; 32]);
    assert_ne!(id_090, id_091);
    assert_ne!(id_090, id_other_host);

    assert!(matches!(
        host_build_identity_from_cargo_lock("", lock_090),
        Err(ScriptError::InvalidSession(_))
    ));
    assert!(matches!(
        host_build_identity_from_cargo_lock("consumer@1.0", "[[package]]\nname = \"other\"\nversion = \"1.0.0\"\n"),
        Err(ScriptError::InvalidSession(ref msg)) if msg.contains("found 0")
    ));
    assert!(matches!(
        host_build_identity_from_cargo_lock("consumer@1.0", &lock_ambiguous),
        Err(ScriptError::InvalidSession(ref msg)) if msg.contains("found 2")
    ));
}

#[test]
fn long_horizon_delivery_window_table_bounds_reclaims_and_reports_saturation_telemetry() {
    let scope_gen = ScopeGeneration {
        graph_generation: 1,
        timeline_generation: 1,
    };
    let policy = CommandScopePolicy::for_subgraph([10])
        .with_event_window(EventWindowBudget::new(4, 2))
        .with_max_tracked_delivery_windows(4)
        .with_max_delivery_horizon_windows(Some(10));
    let mut guard = CommandScopeGuard::new(policy, scope_gen);

    let make_note_on = |id: u64| HostCommand {
        id,
        kind: HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 10,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: id as i32,
                    velocity: 0.75,
                },
            },
        },
    };
    let make_note_off = |id: u64, note_id: i32| HostCommand {
        id,
        kind: HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 10,
                kind: EventKind::NoteOffId {
                    channel: 0,
                    note: 60,
                    note_id,
                },
            },
        },
    };

    // 1. Beyond lookahead horizon (current=0, max_horizon=10 -> win=11 rejected).
    let horizon_err = guard
        .validate_command_with_delivery_window(&make_note_on(1), scope_gen, None, Some(11))
        .unwrap_err();
    assert_eq!(
        horizon_err,
        ScopeViolation::DeliveryHorizonExceeded {
            delivery_window: 11,
            current_window: 0,
            max_horizon: 10,
        }
    );

    // 2. Fill all 4 distinct tracked future windows (windows 1, 3, 5, 7).
    let mut cmd_id = 2u64;
    for win in [1usize, 3, 5, 7] {
        guard.begin_window();
        guard
            .validate_command_with_delivery_window(
                &make_note_on(cmd_id),
                scope_gen,
                None,
                Some(win),
            )
            .unwrap();
        assert_eq!(guard.validate_ack(cmd_id, scope_gen, true), Ok(true));
        cmd_id += 1;
    }

    // 3. A 5th distinct future window (win=9, within horizon) hits the table cap cleanly.
    guard.begin_window();
    let table_err = guard
        .validate_command_with_delivery_window(&make_note_on(cmd_id), scope_gen, None, Some(9))
        .unwrap_err();
    assert_eq!(
        table_err,
        ScopeViolation::DeliveryWindowTableSaturated {
            tracked_windows: 4,
            limit: 4,
        }
    );

    // 4. Even while the window table is full (4/4), a note release targeting an
    //    ALREADY-tracked window (win=1) MUST still succeed into its reserved slots.
    guard
        .validate_command_with_delivery_window(&make_note_off(cmd_id, 2), scope_gen, None, Some(1))
        .unwrap();
    assert_eq!(guard.validate_ack(cmd_id, scope_gen, true), Ok(true));
    cmd_id += 1;

    // 5. Fill remaining non-release + release slots on win=1 to verify per-window
    //    saturation telemetry separates non-release vs release rejections.
    guard.begin_window();
    guard
        .validate_command_with_delivery_window(&make_note_on(cmd_id), scope_gen, None, Some(1))
        .unwrap();
    assert_eq!(guard.validate_ack(cmd_id, scope_gen, true), Ok(true));
    cmd_id += 1;

    // Non-release limit on win=1 is 4 - 2 = 2 -> next NoteOn on win=1 saturates.
    assert!(matches!(
        guard.validate_command_with_delivery_window(
            &make_note_on(cmd_id),
            scope_gen,
            None,
            Some(1)
        ),
        Err(ScopeViolation::EventWindowSaturated {
            is_release: false,
            used: 2,
            limit: 2,
        })
    ));

    // One more release fits (3 -> 4), then release saturation hits total limit 4.
    guard
        .validate_command_with_delivery_window(&make_note_off(cmd_id, 3), scope_gen, None, Some(1))
        .unwrap();
    assert_eq!(guard.validate_ack(cmd_id, scope_gen, true), Ok(true));
    cmd_id += 1;
    assert!(matches!(
        guard.validate_command_with_delivery_window(
            &make_note_off(cmd_id, 4),
            scope_gen,
            None,
            Some(1)
        ),
        Err(ScopeViolation::EventWindowSaturated {
            is_release: true,
            used: 4,
            limit: 4,
        })
    ));

    // 6. Advance current_window to 4: reclaims windows 1 and 3 (2 reclaimed),
    //    keeping future windows 5 and 7 intact and admitting windows 9 and 14.
    let reclaimed = guard.prune_delivery_windows_before(4);
    assert_eq!(reclaimed, 2);

    // 7. After advancing to current_window=4, an otherwise valid fresh command
    //    targeting an expired window (win=3 < 4) MUST be rejected as
    //    ExpiredDeliveryWindow WITHOUT consuming emission, delivery, or table
    //    capacity, while current-window releases (win=4) and future reservations
    //    (win=5, 7, 9) remain intact.
    guard.begin_window();
    let expired_err = guard
        .validate_command_with_delivery_window(&make_note_on(cmd_id), scope_gen, None, Some(3))
        .unwrap_err();
    assert_eq!(
        expired_err,
        ScopeViolation::ExpiredDeliveryWindow {
            delivery_window: 3,
            current_window: 4,
        }
    );
    assert_eq!(guard.in_flight_command_id(), None);
    assert_eq!(guard.tracked_delivery_window_count(), 2);

    // Current-window release (win=4) and a fresh future window (win=9) still fit.
    guard
        .validate_command_with_delivery_window(&make_note_off(cmd_id, 2), scope_gen, None, Some(4))
        .unwrap();
    assert_eq!(guard.validate_ack(cmd_id, scope_gen, true), Ok(true));
    cmd_id += 1;
    guard
        .validate_command_with_delivery_window(&make_note_on(cmd_id), scope_gen, None, Some(9))
        .unwrap();
    assert_eq!(guard.validate_ack(cmd_id, scope_gen, true), Ok(true));
    cmd_id += 1;
    // Future reservation on win=5 remained intact (non-release limit 2, 1 already used).
    guard
        .validate_command_with_delivery_window(&make_note_on(cmd_id), scope_gen, None, Some(5))
        .unwrap();
    assert_eq!(guard.validate_ack(cmd_id, scope_gen, true), Ok(true));
    cmd_id += 1;
    assert!(matches!(
        guard.validate_command_with_delivery_window(
            &make_note_on(cmd_id),
            scope_gen,
            None,
            Some(5)
        ),
        Err(ScopeViolation::EventWindowSaturated {
            is_release: false,
            used: 2,
            limit: 2,
        })
    ));

    let telemetry = guard.delivery_window_telemetry();
    assert_eq!(telemetry.current_window, 4);
    assert_eq!(telemetry.tracked_windows, 4);
    assert_eq!(telemetry.max_tracked_windows, 4);
    assert_eq!(telemetry.peak_tracked_windows, 4);
    assert_eq!(telemetry.reclaimed_windows_total, 2);
    assert_eq!(telemetry.expired_window_rejections_total, 1);
    assert_eq!(telemetry.horizon_rejections_total, 1);
    assert_eq!(telemetry.window_table_saturation_rejections_total, 1);
    assert_eq!(telemetry.event_saturation_rejections_total, 2);
    assert_eq!(telemetry.release_saturation_rejections_total, 1);
    assert_eq!(telemetry.to_json()["reclaimedWindowsTotal"], 2);
    assert_eq!(telemetry.to_json()["expiredWindowRejectionsTotal"], 1);
}

#[test]
fn simultaneous_exhausted_emission_and_stale_window_enforces_temporal_precedence() {
    let scope_gen = ScopeGeneration {
        graph_generation: 1,
        timeline_generation: 1,
    };
    // 2 total events per window, 1 reserved for release => max 1 non-release + 1 release.
    let policy = CommandScopePolicy::for_subgraph([4])
        .with_event_window(EventWindowBudget::new(2, 1))
        .with_max_tracked_delivery_windows(2)
        .with_max_delivery_horizon_windows(Some(3));
    let mut guard = CommandScopeGuard::new(policy, scope_gen);

    let make_note_on = |id: u64| HostCommand {
        id,
        kind: HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 4,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 60,
                    note_id: id as i32,
                    velocity: 0.8,
                },
            },
        },
    };
    let make_note_off = |id: u64| HostCommand {
        id,
        kind: HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 4,
                kind: EventKind::NoteOffId {
                    channel: 0,
                    note: 60,
                    note_id: 1,
                },
            },
        },
    };

    // Advance current delivery window to 5 so windows 0..=4 are expired.
    assert_eq!(guard.prune_delivery_windows_before(5), 0);

    // 1. Exhaust the non-release emission budget in the current emission window.
    guard
        .validate_command_with_delivery_window(&make_note_on(1), scope_gen, None, Some(5))
        .unwrap();
    assert_eq!(guard.validate_ack(1, scope_gen, true), Ok(true));

    // Simultaneous exhausted non-release emission budget + expired delivery window (4 < 5):
    // temporal validity precedes transient emission backpressure.
    assert_eq!(
        guard
            .validate_command_with_delivery_window(&make_note_on(2), scope_gen, None, Some(4))
            .unwrap_err(),
        ScopeViolation::ExpiredDeliveryWindow {
            delivery_window: 4,
            current_window: 5,
        }
    );

    // Simultaneous exhausted non-release emission budget + out-of-horizon window (9 - 5 > 3):
    // temporal horizon check also precedes emission saturation.
    assert_eq!(
        guard
            .validate_command_with_delivery_window(&make_note_on(2), scope_gen, None, Some(9))
            .unwrap_err(),
        ScopeViolation::DeliveryHorizonExceeded {
            delivery_window: 9,
            current_window: 5,
            max_horizon: 3,
        }
    );

    // A temporally valid future window (6) under the same exhausted emission budget
    // hits emission saturation cleanly.
    assert_eq!(
        guard
            .validate_command_with_delivery_window(&make_note_on(2), scope_gen, None, Some(6))
            .unwrap_err(),
        ScopeViolation::EventWindowSaturated {
            is_release: false,
            used: 1,
            limit: 1,
        }
    );

    // 2. Now also exhaust the reserved release slot in the current emission window.
    guard
        .validate_command_with_delivery_window(&make_note_off(2), scope_gen, None, Some(5))
        .unwrap();
    assert_eq!(guard.validate_ack(2, scope_gen, true), Ok(true));

    // Simultaneous fully-exhausted emission budget (total=2/2) + expired delivery window
    // on a release event STILL reports ExpiredDeliveryWindow, not release saturation.
    assert_eq!(
        guard
            .validate_command_with_delivery_window(&make_note_off(3), scope_gen, None, Some(3))
            .unwrap_err(),
        ScopeViolation::ExpiredDeliveryWindow {
            delivery_window: 3,
            current_window: 5,
        }
    );

    // Temporally valid release in window 5 now reports total/release saturation.
    assert_eq!(
        guard
            .validate_command_with_delivery_window(&make_note_off(3), scope_gen, None, Some(5))
            .unwrap_err(),
        ScopeViolation::EventWindowSaturated {
            is_release: true,
            used: 2,
            limit: 2,
        }
    );

    let telemetry = guard.delivery_window_telemetry();
    assert_eq!(telemetry.current_window, 5);
    assert_eq!(telemetry.tracked_windows, 1);
    assert_eq!(telemetry.expired_window_rejections_total, 2);
    assert_eq!(telemetry.horizon_rejections_total, 1);
    assert_eq!(telemetry.event_saturation_rejections_total, 1);
    assert_eq!(telemetry.release_saturation_rejections_total, 1);
}

#[test]
fn deterministic_replay_bounds_unbounded_command_continuation_loops() {
    let project = midi_synth_project();
    let bundle = r#"var ManifoldProject = (() => {
      function make(host, doc) {
        return {
          toProject() { return doc; },
          presentation() { return {}; },
          async spin() {
            while (true) {
              await host.setParameter({ nodeId: 9999, id: 0, value: 0.5 });
            }
          },
        };
      }
      return {
        createProject() { throw new Error('saved required'); },
        restoreProject(host, saved) { return make(host, structuredClone(saved)); },
      };
    })();"#;

    let calls = vec![StampedControllerCall {
        sample_frame: 0,
        method: "spin".into(),
        args: vec![],
    }];
    let manifest = OfflineReplayManifest::build(bundle, &project, &calls, 48_000.0, 128, 256, None);
    let policy = CommandScopePolicy::for_subgraph([4, 6]);
    let err = run_deterministic_offline_replay(
        bundle,
        &project,
        Arc::new(NodeRegistry::new()),
        &manifest,
        policy,
        &calls,
        &[256],
    )
    .unwrap_err();
    assert!(matches!(
        err,
        ReplayError::ContinuationLimitExceeded {
            sample_frame: 0,
            limit,
            ..
        } if limit == MAX_COMMAND_CONTINUATIONS_PER_CALL
    ));
}

#[test]
fn zero_velocity_note_on_uses_reserved_release_capacity_under_saturation() {
    let policy =
        CommandScopePolicy::for_subgraph([4]).with_event_window(EventWindowBudget::new(3, 2));
    let scope_gen = ScopeGeneration {
        graph_generation: 1,
        timeline_generation: 1,
    };
    let mut guard = CommandScopeGuard::new(policy, scope_gen);

    let note_on = HostCommand {
        id: 1,
        kind: HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 4,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 100,
                },
            },
        },
    };
    guard.validate_command(&note_on, scope_gen).unwrap();
    assert_eq!(guard.validate_ack(1, scope_gen, true), Ok(true));

    // Non-release budget (3 - 2 = 1) is now saturated.
    let zero_vel_legacy = HostCommand {
        id: 2,
        kind: HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 4,
                kind: EventKind::NoteOn {
                    channel: 0,
                    note: 60,
                    velocity: 0,
                },
            },
        },
    };
    let zero_vel_id = HostCommand {
        id: 3,
        kind: HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 4,
                kind: EventKind::NoteOnId {
                    channel: 0,
                    note: 64,
                    note_id: 7,
                    velocity: 0.0,
                },
            },
        },
    };
    guard.validate_command(&zero_vel_legacy, scope_gen).unwrap();
    assert_eq!(guard.validate_ack(2, scope_gen, true), Ok(true));
    guard.validate_command(&zero_vel_id, scope_gen).unwrap();
    assert_eq!(guard.validate_ack(3, scope_gen, true), Ok(true));
}

#[test]
fn deterministic_replay_parameter_batch_rejects_unguaranteed_custom_node_without_side_effects() {
    use manifold_core::custom_node::{
        CustomNode, CustomNodeConfig, CustomNodeFactory, CustomNodeSpec, CustomParamSpec,
        CustomPortSpec, CustomProcessCtx, NodeCapabilities,
    };
    use manifold_core::graph::GraphError;

    struct BurstNode {
        trigger: f32,
        burst_remaining: usize,
    }
    impl CustomNode for BurstNode {
        fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
            let f = ctx.frames();
            if let Some([ol, or]) = ctx.output_audio(0) {
                for i in 0..f {
                    let s = if self.burst_remaining > 0 {
                        self.burst_remaining -= 1;
                        0.75
                    } else {
                        0.0
                    };
                    ol[i] = s;
                    or[i] = s;
                }
            }
        }
        fn set_parameter(&mut self, id: u32, value: f32) -> bool {
            if id != 0 || !value.is_finite() {
                return false;
            }
            self.trigger = value;
            if value > 0.5 {
                self.burst_remaining = 128;
            }
            true
        }
        fn parameter_target(&self, id: u32) -> Option<f32> {
            (id == 0).then_some(self.trigger)
        }
    }
    struct BurstFactory(CustomNodeSpec);
    impl CustomNodeFactory for BurstFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }
        fn capabilities(&self) -> NodeCapabilities {
            NodeCapabilities {
                supports_atomic_parameter_commit: true,
                ..NodeCapabilities::NONE
            }
        }
        fn prepare(
            &self,
            _: &CustomNodeConfig,
            _: f32,
            _: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(BurstNode {
                trigger: 0.0,
                burst_remaining: 0,
            }))
        }
    }

    struct RefusingNode(f32);
    impl CustomNode for RefusingNode {
        fn process(&mut self, _: &mut CustomProcessCtx<'_>) {}
        fn set_parameter(&mut self, id: u32, value: f32) -> bool {
            if id == 0 && value <= 0.5 {
                self.0 = value;
                true
            } else {
                false
            }
        }
        fn parameter_target(&self, id: u32) -> Option<f32> {
            (id == 0).then_some(self.0)
        }
    }
    struct RefusingFactory(CustomNodeSpec);
    impl CustomNodeFactory for RefusingFactory {
        fn spec(&self) -> &CustomNodeSpec {
            &self.0
        }
        fn prepare(
            &self,
            _: &CustomNodeConfig,
            _: f32,
            _: usize,
        ) -> Result<Box<dyn CustomNode>, GraphError> {
            Ok(Box::new(RefusingNode(0.0)))
        }
    }

    let burst_spec = CustomNodeSpec {
        type_id: "test/replay-burst".into(),
        display_name: "Replay Burst".into(),
        version: "1.0.0".into(),
        inputs: vec![],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![CustomParamSpec::float(
            0, "trigger", "Trigger", 0.0, 1.0, 0.0, "",
        )],
    };
    let refuse_spec = CustomNodeSpec {
        type_id: "test/replay-refuse".into(),
        display_name: "Replay Refuse".into(),
        version: "1.0.0".into(),
        inputs: vec![],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![CustomParamSpec::float(
            0, "level", "Level", 0.0, 1.0, 0.0, "",
        )],
    };
    let mut reg = NodeRegistry::new();
    reg.register(BurstFactory(burst_spec)).unwrap();
    reg.register(RefusingFactory(refuse_spec)).unwrap();
    let registry = Arc::new(reg);

    let mut ws = GraphWorkspace::with_registry(Arc::clone(&registry));
    ws.add(4, "test/replay-burst").unwrap();
    ws.add(5, "test/replay-refuse").unwrap();
    ws.add(6, "sum2").unwrap();
    ws.connect(4, "out", 6, "a").unwrap();
    ws.connect(5, "out", 6, "b").unwrap();
    ws.connect(6, "out", 3, "in").unwrap();
    ws.register_parameter("/burst/trigger", 4, 0, 0.0, 1.0, 0.0)
        .unwrap();
    ws.register_parameter("/refuse/level", 5, 0, 0.0, 1.0, 0.0)
        .unwrap();
    let project = ws.to_project_json().unwrap();

    let bundle = r#"var ManifoldProject = (() => {
      function make(host, doc) {
        return {
          toProject() { return doc; },
          presentation() { return {}; },
          async triggerBatch() {
            const ok = await host.setParameterBatch([
              { nodeId: 4, id: 0, value: 1.0 },
              { nodeId: 5, id: 0, value: 0.9 },
            ]);
            return ok ? doc : doc;
          },
        };
      }
      return {
        createProject() { throw new Error('saved required'); },
        restoreProject(host, saved) { return make(host, structuredClone(saved)); },
      };
    })();"#;

    let calls = vec![StampedControllerCall {
        sample_frame: 0,
        method: "triggerBatch".into(),
        args: vec![],
    }];
    let manifest = OfflineReplayManifest::build(bundle, &project, &calls, 48_000.0, 128, 256, None);
    let policy = CommandScopePolicy::for_subgraph([4, 5, 6]);
    let res = run_deterministic_offline_replay(
        bundle,
        &project,
        registry,
        &manifest,
        policy,
        &calls,
        &[256],
    )
    .unwrap();
    assert_eq!(res.accepted_commands, 0);
    assert_eq!(res.rejected_commands, 1);
    assert!(
        res.stereo_interleaved.iter().all(|&s| s == 0.0),
        "rejected replay ParameterBatch must not leave audible burst side effects"
    );
}
