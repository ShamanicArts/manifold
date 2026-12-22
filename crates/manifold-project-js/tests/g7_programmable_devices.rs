//! G7 Programmable Devices joint acceptance tests:
//! 1. Versioned port & parameter descriptor catalog (core + packs + custom nodes),
//!    explicit label + signal-kind lookup with zero port-0 inference.
//! 2. Subgraph-scoped `HostCommand` authorization, stale-generation ACK fencing,
//!    event-window saturation preserving reserved note-release capacity, and
//!    machine-readable rejection audit traces leaving last accepted state intact.
//! 3. Checked aggregate resource admission accounting (decoded assets, voices,
//!    graph buffers, PDC aligners, event scratch, script heap, retained generations)
//!    with high-water telemetry and pre-publication rejection.
//! 4. Stale compiled controller session refusal under changed build fingerprint.
//! 5. Deterministic offline controller + DSP replay producing bit-identical PCM
//!    and identical command/rejection traces across fixed vs irregular block
//!    partitions, plus incomplete-window and digest-mismatch refusal.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::descriptor_catalog::{
    CatalogError, DESCRIPTOR_CATALOG_SCHEMA_VERSION, DescriptorCatalog,
};
use manifold_core::events::{EventKind, TimedEvent};
use manifold_core::graph::SignalKind;
use manifold_native::project::NativeProject;
use manifold_native::resource_budget::{
    ResourceBudgetError, ResourceCategory, ResourceCharge, ResourceLedger, ResourceLimits,
};
use manifold_project_js::command_scope::{
    AllowedCommandKinds, CommandScopeGuard, CommandScopePolicy, EventWindowBudget, ScopeGeneration,
    ScopeViolation,
};
use manifold_project_js::deterministic_replay::{
    OfflineReplayManifest, ReplayError, StampedControllerCall, run_deterministic_offline_replay,
};
use manifold_project_js::{
    HostCommand, HostCommandKind, ProjectJsRuntime, ScriptError, session_build_fingerprint,
};
use serde_json::json;

#[path = "support/bundles.rs"]
mod bundles;

#[test]
fn versioned_descriptor_catalog_covers_core_and_official_packs_without_port_zero_inference() {
    let registry = manifold_native::packs::official_registry();
    let catalog = DescriptorCatalog::build(registry);
    catalog
        .validate()
        .expect("full core + official-pack catalog must validate");
    assert_eq!(catalog.schema_version, DESCRIPTOR_CATALOG_SCHEMA_VERSION);
    assert!(
        catalog.nodes.len() >= 100,
        "expected core + packs, got {}",
        catalog.nodes.len()
    );

    // Core multi-port node: explicit named ports and signal kinds.
    let mod_gain_cv = catalog
        .resolve_input_port("modulated-gain", "cv", SignalKind::Control)
        .unwrap();
    assert_eq!(mod_gain_cv.index, 1);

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
    let json_b = DescriptorCatalog::build(registry).to_canonical_json();
    assert_eq!(json_a, json_b);
}

#[test]
fn subgraph_scope_guard_rejects_escapes_stale_acks_and_preserves_note_releases() {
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

    // 4. Valid parameter edit accepted; stale-generation ACK rejected.
    let good_param = HostCommand {
        id: 1,
        kind: HostCommandKind::Parameter {
            node: 6,
            id: 0,
            value: 1.25,
        },
    };
    assert!(guard.validate_command(&good_param, gen1).is_ok());

    let gen2 = ScopeGeneration {
        graph_generation: 2,
        timeline_generation: 10,
    };
    guard.advance_generation(gen2);
    assert_eq!(
        guard.validate_ack(1, gen1, true),
        Err(ScopeViolation::StaleGeneration {
            expected: gen2,
            observed: gen1,
        })
    );
    guard.clear_in_flight();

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
        assert!(guard.validate_command(&cmd, gen2).is_ok());
        assert_eq!(guard.validate_ack(10 + step, gen2, true), Ok(true));
    }

    // Third non-release NoteOnId saturates non-release quota.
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
        guard.validate_command(&saturated_on, gen2),
        Err(ScopeViolation::EventWindowSaturated {
            is_release: false,
            used: 2,
            limit: 2,
        })
    );

    // Reserved note-release slots STILL admit NoteOffId and Panic!
    let release_off = HostCommand {
        id: 13,
        kind: HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 4,
                kind: EventKind::NoteOffId {
                    channel: 0,
                    note: 60,
                    note_id: 100,
                },
            },
        },
    };
    assert!(guard.validate_command(&release_off, gen2).is_ok());
    assert_eq!(guard.validate_ack(13, gen2, true), Ok(true));

    let release_panic = HostCommand {
        id: 14,
        kind: HostCommandKind::Event {
            event: TimedEvent {
                offset: 0,
                node: 4,
                kind: EventKind::Panic,
            },
        },
    };
    assert!(guard.validate_command(&release_panic, gen2).is_ok());
    assert_eq!(guard.validate_ack(14, gen2, true), Ok(true));

    // Audit trace recorded every accepted and rejected decision cleanly.
    let trace_json = guard.audit_trace_json();
    let entries = trace_json.as_array().unwrap();
    assert!(entries.len() >= 9);
    assert!(
        entries
            .iter()
            .any(|e| e["violation"]["code"] == "node_outside_subgraph")
    );
    assert!(
        entries
            .iter()
            .any(|e| e["violation"]["code"] == "disallowed_command_kind")
    );
    assert!(
        entries
            .iter()
            .any(|e| e["violation"]["code"] == "stale_generation")
    );
    assert!(
        entries
            .iter()
            .any(|e| e["violation"]["code"] == "event_window_saturated")
    );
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

    // Third instance exceeds aggregate ceiling before publication.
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

    // Overflowing candidate never mutates state.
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
fn saved_session_refuses_resume_under_changed_build_fingerprint() {
    let project = bundles::synth_project();
    let reg = Arc::new(NodeRegistry::new());
    let script = ProjectJsRuntime::load_with_project_and_registry(
        bundles::GENERATIVE_BUNDLE,
        Some(&project),
        Arc::clone(&reg),
    )
    .unwrap();
    let saved = script.save_session_state().unwrap().unwrap();

    // Same build fingerprint resumes cleanly.
    let resumed = ProjectJsRuntime::load_with_session_state_checked(
        bundles::GENERATIVE_BUNDLE,
        &saved,
        session_build_fingerprint(),
        Arc::clone(&reg),
    );
    assert!(resumed.is_ok());

    // Different build fingerprint is refused cleanly before deserializing VM state.
    let mut stale_build = session_build_fingerprint();
    stale_build[0] ^= 0xff;
    let err = ProjectJsRuntime::load_with_session_state_checked(
        bundles::GENERATIVE_BUNDLE,
        &saved,
        stale_build,
        reg,
    )
    .err()
    .unwrap();
    assert!(
        matches!(err, ScriptError::InvalidSession(ref msg) if msg.contains("different build")),
        "expected build mismatch error, got {err:?}"
    );
}

#[test]
fn deterministic_offline_replay_matches_bit_identically_across_two_block_partitions() {
    let project = bundles::synth_project();
    let bundle = r#"var ManifoldProject = (() => {
      function make(host, doc) {
        return {
          toProject() { return doc; },
          presentation() { return {}; },
          async setLevel(value) {
            const ok = await host.setParameter({ nodeId: 6, id: 0, value });
            if (!ok) throw new Error('rejected');
            const entry = doc.signal.initialParameters.find(p => p.nodeId === 6 && p.id === 0);
            if (entry) entry.value = value;
            return doc;
          },
          async tryEscape() {
            const ok = await host.setParameter({ nodeId: 99, id: 0, value: 1.0 });
            if (!ok) throw new Error('scope rejected');
            return doc;
          },
          async tryReplaceGlobal() {
            const ok = await host.replaceGraph(doc);
            if (!ok) throw new Error('global replace rejected');
            return doc;
          },
        };
      }
      return {
        createProject() { throw new Error('saved state required'); },
        restoreProject(host, saved) { return make(host, structuredClone(saved)); },
      };
    })();"#;

    let total_frames = 2048usize;
    let manifest = OfflineReplayManifest::build(bundle, &project, 48_000.0, total_frames, 0xC0FFEE);
    let policy = CommandScopePolicy::for_subgraph([4, 5, 6]);
    let calls = vec![
        StampedControllerCall {
            sample_frame: 0,
            method: "setLevel".into(),
            args: vec![json!(0.9)],
        },
        StampedControllerCall {
            sample_frame: 137,
            method: "tryEscape".into(),
            args: vec![],
        },
        StampedControllerCall {
            sample_frame: 500,
            method: "setLevel".into(),
            args: vec![json!(1.6)],
        },
        StampedControllerCall {
            sample_frame: 777,
            method: "tryReplaceGlobal".into(),
            args: vec![],
        },
        StampedControllerCall {
            sample_frame: 1331,
            method: "setLevel".into(),
            args: vec![json!(0.35)],
        },
    ];

    let reg = Arc::new(NodeRegistry::new());
    let fixed_partition = vec![256; 8];
    let irregular_partition = vec![127, 1, 31, 353, 64, 199, 512, 23, 738];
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

    // Bit-identical PCM across fixed vs irregular partitions.
    assert_eq!(run_fixed.pcm_sha256, run_irregular.pcm_sha256);
    assert_eq!(
        run_fixed.stereo_interleaved,
        run_irregular.stereo_interleaved
    );
    // Identical command acceptance, scope rejection, and audit traces.
    assert_eq!(run_fixed.accepted_commands, 3);
    assert_eq!(run_fixed.rejected_commands, 2);
    assert_eq!(run_fixed.audit_trace, run_irregular.audit_trace);
    // Final accepted snapshot reflects accepted edits only (rejected commands left snapshot intact).
    let final_doc: serde_json::Value = serde_json::from_slice(&run_fixed.final_project).unwrap();
    let final_level = final_doc["signal"]["initialParameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["nodeId"] == 6 && p["id"] == 0)
        .unwrap()["value"]
        .as_f64()
        .unwrap();
    assert!((final_level - 0.35).abs() < 1e-6);

    // Incomplete window is refused explicitly.
    let incomplete = run_deterministic_offline_replay(
        bundle,
        &project,
        Arc::clone(&reg),
        &manifest,
        policy.clone(),
        &calls,
        &[256, 256],
    );
    assert!(matches!(incomplete, Err(ReplayError::IncompleteWindow(_))));

    // Tampered bundle digest is refused explicitly.
    let mut bad_manifest = manifest.clone();
    bad_manifest.bundle_sha256 = "0".repeat(64);
    let tampered = run_deterministic_offline_replay(
        bundle,
        &project,
        reg,
        &bad_manifest,
        policy,
        &calls,
        &fixed_partition,
    );
    assert!(matches!(
        tampered,
        Err(ReplayError::BundleDigestMismatch { .. })
    ));
}
