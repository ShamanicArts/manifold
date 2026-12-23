//! Safe execution and resource limits proof (`#46`).
//!
//! Exercises:
//! 1. Exact `ResourceCharge` measurement on real pilot devices and generated
//!    voice/graph/PDC/PCM-asset inputs, plus pre-activation refusal across every
//!    `ResourceCategory` and checked arithmetic overflow.
//! 2. Combined old + new graph budgets during live replacement (`stage_replacement`,
//!    cross-instance retirement reservation, `commit_swap`, `RetirementBackpressure`,
//!    and off-audio `reclaim_retired`).
//! 3. Confinement of hung (`ScriptError::Timeout`) and OOM (`ScriptError::MemoryLimit`)
//!    controllers — both at load time (refusal before activation) and mid-run —
//!    without blocking, poisoning, or executing JS on the audio thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::packs::register_official_packs;
use manifold_native::project::{NativeProject, replace_sample_asset};
use manifold_native::resource_budget::{
    ResourceBudgetError, ResourceCategory, ResourceCharge, ResourceLedger, ResourceLimits,
};
use manifold_project_js::ScriptError;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::native_host::{NativeHostError, NativeScriptAudio};
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::{Value, json};

const KOTO_FIXTURE: &[u8] = include_bytes!("fixtures/koto-harp.manifold.json");
const VELVET_FIXTURE: &[u8] = include_bytes!("fixtures/velvet-chamber.manifold.json");
const HUNG_ON_LOAD_FIXTURE: &[u8] =
    include_bytes!("fixtures/resource-limit-hung-on-load.manifold.json");
const RUNAWAY_CONTROLLER_FIXTURE: &[u8] =
    include_bytes!("fixtures/resource-limit-runaway-controller.manifold.json");

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

/// Build a deterministic generated parallel fan-out of `branches` stereo gain
/// nodes summed into a `mixer`, scaling live `graph_buffer_bytes` predictably.
fn generated_gain_chain_project(branches: usize) -> Vec<u8> {
    assert!((2..=16).contains(&branches));
    let mut nodes = vec![
        json!({ "id": 1, "type": "input.raw" }),
        json!({ "id": 3, "type": "output" }),
    ];
    let mut connections = Vec::new();
    let mut initial_parameters = Vec::new();
    let mixer_id = 4u32;
    nodes.push(json!({ "id": mixer_id, "type": "mixer", "a": branches as f64, "b": 1.0 }));
    for spec in manifold_core::parameter_catalog::configured_mixer_parameters(branches) {
        initial_parameters.push(json!({
            "nodeId": mixer_id,
            "id": spec.id,
            "value": spec.default,
        }));
    }
    connections.push(json!({
        "from": mixer_id,
        "outputPort": 0,
        "to": 3,
        "inputPort": 0,
    }));
    for i in 0..branches {
        let id = 5 + i as u32;
        nodes.push(json!({ "id": id, "type": "gain", "a": 0.7 }));
        connections.push(json!({
            "from": 1,
            "outputPort": 0,
            "to": id,
            "inputPort": 0,
        }));
        connections.push(json!({
            "from": id,
            "outputPort": 0,
            "to": mixer_id,
            "inputPort": i,
        }));
        initial_parameters.push(json!({ "nodeId": id, "id": 0, "value": 0.98 }));
    }
    serde_json::to_vec(&json!({
        "format": "manifold.project",
        "schemaVersion": 1,
        "projectId": "manifold.graph-workspace",
        "signal": {
            "inputs": 2,
            "outputs": 2,
            "inputSource": "none",
            "nodes": nodes,
            "connections": connections,
            "initialParameters": initial_parameters,
        }
    }))
    .expect("serialize generated parallel fan-out")
}

/// Build a deterministic generated sampler project with `stereo_frames` frames
/// of synthetic sine PCM embedded via `replace_sample_asset`.
fn generated_pcm_sampler_project(registry: &Arc<NodeRegistry>, stereo_frames: usize) -> Vec<u8> {
    let sample_params: Vec<Value> = registry
        .get("manifold/sample-region")
        .expect("sample-region registered")
        .spec()
        .parameters
        .iter()
        .map(|spec| json!({ "nodeId": 5, "id": spec.id, "value": spec.default }))
        .collect();
    let mut doc = json!({
        "format": "manifold.project",
        "schemaVersion": 1,
        "projectId": "manifold.graph-workspace",
        "signal": {
            "inputs": 2,
            "outputs": 2,
            "inputSource": "none",
            "nodes": [
                { "id": 1, "type": "input.raw" },
                { "id": 3, "type": "output" },
                { "id": 4, "type": "midi-input" },
                { "id": 5, "type": "sample-region" },
            ],
            "connections": [
                { "from": 4, "outputPort": 0, "to": 5, "inputPort": 0 },
                { "from": 5, "outputPort": 0, "to": 3, "inputPort": 0 },
            ],
            "initialParameters": sample_params,
        },
        "assets": [],
    });
    if stereo_frames > 0 {
        let mut stereo = Vec::with_capacity(stereo_frames * 2);
        for frame in 0..stereo_frames {
            let phase = std::f32::consts::TAU * 220.0 * (frame as f32 / SAMPLE_RATE);
            let s = 0.25 * phase.sin();
            stereo.push(s);
            stereo.push(-s);
        }
        replace_sample_asset(
            &mut doc,
            5,
            &stereo,
            SAMPLE_RATE as u32,
            "Generated Sine Asset",
            None,
        )
        .expect("embed generated PCM asset");
    }
    serde_json::to_vec(&doc).expect("serialize generated sampler")
}

#[test]
fn measure_voice_graph_pdc_and_asset_ceilings_with_generated_inputs() {
    let registry = full_registry();

    // 1. Measure real pilot charges (Koto Harp 4-voice instrument & Velvet Chamber 2x OS effect).
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_FIXTURE, &registry).expect("koto");
    let velvet_pkg =
        ProjectPackage::parse_with_registry(VELVET_FIXTURE, &registry).expect("velvet");
    let (_koto_ctrl, koto_audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare koto");
    let (_velvet_ctrl, velvet_audio) = velvet_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare velvet");

    let koto_charge = koto_audio.resource_charge(4, 4 * 32 * 1024, 512 * 1024);
    let velvet_charge = velvet_audio.resource_charge(0, 0, 512 * 1024);
    assert!(
        koto_charge.graph_buffer_bytes > 0,
        "koto must account real compiled graph buffers"
    );
    assert!(
        velvet_charge.pdc_aligner_bytes > 0,
        "velvet chamber must account non-zero PDC aligner ring bytes"
    );

    // 2. Measure generated graph scaling (2 parallel branches vs 16 parallel branches -> larger graph_buffer_bytes).
    let small_chain =
        NativeProject::parse_with_registry(&generated_gain_chain_project(2), &registry)
            .expect("parse small fan-out")
            .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
            .expect("prepare small fan-out");
    let large_chain =
        NativeProject::parse_with_registry(&generated_gain_chain_project(16), &registry)
            .expect("parse large fan-out")
            .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
            .expect("prepare large fan-out");
    let small_chain_charge = small_chain.resource_charge(0, 0, 0);
    let large_chain_charge = large_chain.resource_charge(0, 0, 0);
    assert!(
        large_chain_charge.graph_buffer_bytes > small_chain_charge.graph_buffer_bytes,
        "16-branch fan-out ({}) must charge more graph_buffer_bytes than 2-branch fan-out ({})",
        large_chain_charge.graph_buffer_bytes,
        small_chain_charge.graph_buffer_bytes
    );

    // 3. Measure generated embedded PCM asset scaling (0 frames, 8192 frames = 64 KiB, 65536 frames = 512 KiB).
    let pcm_empty =
        NativeProject::parse_with_registry(&generated_pcm_sampler_project(&registry, 0), &registry)
            .expect("parse empty sampler")
            .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
            .expect("prepare empty sampler");
    let pcm_64k = NativeProject::parse_with_registry(
        &generated_pcm_sampler_project(&registry, 8_192),
        &registry,
    )
    .expect("parse 64 KiB sampler")
    .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
    .expect("prepare 64 KiB sampler");
    let pcm_512k = NativeProject::parse_with_registry(
        &generated_pcm_sampler_project(&registry, 65_536),
        &registry,
    )
    .expect("parse 512 KiB sampler")
    .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
    .expect("prepare 512 KiB sampler");

    assert_eq!(pcm_empty.decoded_asset_bytes(), 0);
    assert_eq!(
        pcm_64k.decoded_asset_bytes(),
        8_192 * 2 * std::mem::size_of::<f32>(),
        "64 KiB stereo f32 PCM must be accounted to the exact byte"
    );
    assert_eq!(
        pcm_512k.decoded_asset_bytes(),
        65_536 * 2 * std::mem::size_of::<f32>(),
        "512 KiB stereo f32 PCM must be accounted to the exact byte"
    );

    // 4. Refuse over-budget loads BEFORE activation on every category without
    //    mutating an already-admitted active ledger.
    let per_instance = ResourceLimits::with_total_bytes(2 * 1024 * 1024)
        .max_voices(12)
        .max_voice_state_bytes(256 * 1024)
        .max_graph_buffer_bytes(
            small_chain_charge.graph_buffer_bytes
                + koto_charge.graph_buffer_bytes
                + velvet_charge.graph_buffer_bytes,
        )
        .max_pdc_aligner_bytes(velvet_charge.pdc_aligner_bytes)
        .max_decoded_resources_bytes(128 * 1024)
        .max_script_heap_bytes(1024 * 1024);
    let aggregate = ResourceLimits::with_total_bytes(4 * 1024 * 1024)
        .max_voices(16)
        .max_decoded_resources_bytes(256 * 1024);
    let mut ledger = ResourceLedger::new(per_instance, aggregate);

    ledger.admit(1, koto_charge).expect("admit koto");
    ledger.admit(2, velvet_charge).expect("admit velvet");
    ledger
        .admit(3, pcm_64k.resource_charge(1, 4096, 64 * 1024))
        .expect("admit 64 KiB sampler");
    let baseline_agg = ledger.current_aggregate().unwrap();

    // (a) Voice ceiling refusal (16 voices > 12 per-instance limit).
    let over_voices = koto_audio.resource_charge(16, 16 * 8 * 1024, 64 * 1024);
    assert!(matches!(
        ledger.admit(10, over_voices),
        Err(ResourceBudgetError::PerInstanceLimitExceeded {
            instance_id: 10,
            category: ResourceCategory::Voices,
            requested: 16,
            limit: 12,
        })
    ));

    // (b) Voice state byte ceiling refusal.
    let over_voice_mem = koto_audio.resource_charge(8, 512 * 1024, 64 * 1024);
    assert!(matches!(
        ledger.admit(11, over_voice_mem),
        Err(ResourceBudgetError::PerInstanceLimitExceeded {
            instance_id: 11,
            category: ResourceCategory::VoiceStateBytes,
            ..
        })
    ));

    // (c) Graph buffer ceiling refusal (using a tight graph-only ledger).
    let mut graph_ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(8 * 1024 * 1024)
            .max_graph_buffer_bytes(small_chain_charge.graph_buffer_bytes),
        ResourceLimits::with_total_bytes(16 * 1024 * 1024),
    );
    assert!(matches!(
        graph_ledger.admit(1, large_chain_charge),
        Err(ResourceBudgetError::PerInstanceLimitExceeded {
            instance_id: 1,
            category: ResourceCategory::GraphBufferBytes,
            ..
        })
    ));

    // (d) PDC aligner ceiling refusal.
    let mut pdc_ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(8 * 1024 * 1024)
            .max_pdc_aligner_bytes(velvet_charge.pdc_aligner_bytes - 1),
        ResourceLimits::with_total_bytes(16 * 1024 * 1024),
    );
    assert!(matches!(
        pdc_ledger.admit(1, velvet_charge),
        Err(ResourceBudgetError::PerInstanceLimitExceeded {
            instance_id: 1,
            category: ResourceCategory::PdcAlignerBytes,
            ..
        })
    ));

    // (e) Decoded PCM asset ceiling refusal (512 KiB > 128 KiB per-instance limit).
    assert!(matches!(
        ledger.admit(12, pcm_512k.resource_charge(1, 4096, 64 * 1024)),
        Err(ResourceBudgetError::PerInstanceLimitExceeded {
            instance_id: 12,
            category: ResourceCategory::DecodedResourcesBytes,
            requested: 524_288,
            limit: 131_072,
        })
    ));

    // (f) Script heap ceiling refusal (1.5 MiB > 1 MiB script heap limit, while total < 2 MiB).
    assert!(matches!(
        ledger.admit(13, koto_audio.resource_charge(2, 16 * 1024, 1536 * 1024)),
        Err(ResourceBudgetError::PerInstanceLimitExceeded {
            instance_id: 13,
            category: ResourceCategory::ScriptHeapBytes,
            requested: 1_572_864,
            limit: 1_048_576,
        })
    ));

    // (g) Event-and-scratch byte ceiling refusal.
    assert!(
        koto_charge.event_and_scratch_bytes > 0,
        "koto must account real event and scratch buffer bytes"
    );
    let mut scratch_ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(8 * 1024 * 1024)
            .max_event_and_scratch_bytes(koto_charge.event_and_scratch_bytes - 1),
        ResourceLimits::with_total_bytes(16 * 1024 * 1024),
    );
    assert!(matches!(
        scratch_ledger.admit(1, koto_charge),
        Err(ResourceBudgetError::PerInstanceLimitExceeded {
            instance_id: 1,
            category: ResourceCategory::EventAndScratchBytes,
            ..
        })
    ));

    // (h) Total-bytes ceiling refusal (every individual sub-category fits, sum exceeds 768 KiB).
    let mut total_ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(768 * 1024)
            .max_script_heap_bytes(512 * 1024)
            .max_voice_state_bytes(512 * 1024),
        ResourceLimits::with_total_bytes(4 * 1024 * 1024),
    );
    assert!(matches!(
        total_ledger.admit(14, koto_audio.resource_charge(4, 512 * 1024, 512 * 1024)),
        Err(ResourceBudgetError::PerInstanceLimitExceeded {
            instance_id: 14,
            category: ResourceCategory::TotalBytes,
            ..
        })
    ));

    // (i) Checked arithmetic overflow refusal.
    let overflow_charge = ResourceCharge {
        decoded_resources_bytes: usize::MAX,
        graph_buffer_bytes: 1,
        ..ResourceCharge::default()
    };
    assert_eq!(
        ledger.admit(15, overflow_charge),
        Err(ResourceBudgetError::ArithmeticOverflow)
    );

    // None of the refused candidates mutated the active ledger.
    assert_eq!(ledger.active_instance_count(), 3);
    assert_eq!(ledger.current_aggregate().unwrap(), baseline_agg);

    println!(
        "[#46] measurements: koto_graph={}B velvet_pdc={}B fanout2={}B fanout16={}B pcm64k={}B pcm512k={}B",
        koto_charge.graph_buffer_bytes,
        velvet_charge.pdc_aligner_bytes,
        small_chain_charge.graph_buffer_bytes,
        large_chain_charge.graph_buffer_bytes,
        pcm_64k.decoded_asset_bytes(),
        pcm_512k.decoded_asset_bytes(),
    );
}

#[test]
fn combined_old_and_new_graph_replacement_budgets_and_backpressure() {
    let registry = full_registry();
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_FIXTURE, &registry).expect("koto");
    let velvet_pkg =
        ProjectPackage::parse_with_registry(VELVET_FIXTURE, &registry).expect("velvet");
    let (_koto_ctrl, koto_audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare koto");
    let (_velvet_ctrl, velvet_audio) = velvet_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare velvet");

    let koto_charge = koto_audio.resource_charge(4, 4 * 32 * 1024, 256 * 1024);
    let velvet_charge = velvet_audio.resource_charge(0, 0, 256 * 1024);
    let koto_bytes = koto_charge.checked_total_bytes().unwrap();
    let velvet_bytes = velvet_charge.checked_total_bytes().unwrap();

    // 1. Tight aggregate ceiling fits active Koto + Velvet, but NOT active + new replacement
    //    simultaneously (old + new combined peak must be refused before activation).
    let tight_aggregate_bytes = koto_bytes + velvet_bytes + (velvet_bytes / 2);
    let mut tight_ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(tight_aggregate_bytes),
        ResourceLimits::with_total_bytes(tight_aggregate_bytes).max_retained_generations(1),
    );
    tight_ledger.admit(1, koto_charge).expect("admit koto");
    tight_ledger.admit(2, velvet_charge).expect("admit velvet");
    let err = tight_ledger.stage_replacement(2, velvet_charge).expect_err(
        "combined old+new peak must refuse replacement even though candidate fits alone",
    );
    assert!(matches!(
        err,
        ResourceBudgetError::AggregateLimitExceeded {
            instance_id: 2,
            category: ResourceCategory::TotalBytes,
            ..
        }
    ));

    // 1b. Isolate `RetainedGenerationsBytes`: ample total bytes and generation count,
    //     but retired-generation byte ceiling strictly below Velvet's active footprint.
    let ample_bytes = (koto_bytes + velvet_bytes) * 3;
    let mut retained_bytes_ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(ample_bytes)
            .max_retained_generations(2)
            .max_retained_generations_bytes(velvet_bytes - 1),
        ResourceLimits::with_total_bytes(ample_bytes)
            .max_retained_generations(2)
            .max_retained_generations_bytes(velvet_bytes - 1),
    );
    retained_bytes_ledger
        .admit(2, velvet_charge)
        .expect("admit velvet into retained-bytes ledger");
    assert!(matches!(
        retained_bytes_ledger.stage_replacement(2, velvet_charge),
        Err(ResourceBudgetError::PerInstanceLimitExceeded {
            instance_id: 2,
            category: ResourceCategory::RetainedGenerationsBytes,
            requested,
            limit,
        }) if requested == velvet_bytes && limit == velvet_bytes - 1
    ));

    // 2. Budget with ample byte headroom so we isolate `max_retained_generations = 1`
    //    specifically (preventing two concurrent staged replacements from racing
    //    into overcommit when both commit).
    let mut ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(ample_bytes).max_retained_generations(1),
        ResourceLimits::with_total_bytes(ample_bytes).max_retained_generations(1),
    );
    ledger.admit(1, koto_charge).expect("admit koto");
    ledger.admit(2, velvet_charge).expect("admit velvet");

    // Stage Velvet replacement -> reserves the single retirement slot across the host.
    let staged_agg = ledger
        .stage_replacement(2, velvet_charge)
        .expect("stage velvet replacement");
    assert_eq!(
        staged_agg.checked_total_bytes().unwrap(),
        koto_bytes + velvet_bytes * 2,
        "pre-swap live aggregate must charge old + new Velvet graphs together"
    );

    // A concurrent replacement on Koto Harp MUST be refused because the single
    // aggregate retirement generation slot is already reserved by Velvet Chamber.
    let race_err = ledger.stage_replacement(1, koto_charge).expect_err(
        "concurrent second staged replacement must not overcommit retained_generations",
    );
    assert!(matches!(
        race_err,
        ResourceBudgetError::AggregateLimitExceeded {
            instance_id: 1,
            category: ResourceCategory::RetainedGenerations,
            requested: 2,
            limit: 1,
        }
    ));

    // Commit Velvet swap -> old Velvet moves into retired_generation; backpressure
    // blocks both a new replacement and premature instance release.
    let post_swap = ledger.commit_swap(2).expect("commit velvet swap");
    assert_eq!(post_swap.retained_generations, 1);
    assert_eq!(post_swap.retained_generations_bytes, velvet_bytes);
    assert_eq!(
        ledger.stage_replacement(2, velvet_charge),
        Err(ResourceBudgetError::RetirementBackpressure(2))
    );
    assert_eq!(
        ledger.release(2),
        Err(ResourceBudgetError::RetirementBackpressure(2))
    );

    // Reclaim off-audio -> combined peak drops back to active-only, unblocking Koto's replacement.
    let after_reclaim = ledger.reclaim_retired(2).expect("reclaim retired velvet");
    assert_eq!(after_reclaim.retained_generations, 0);
    assert_eq!(
        after_reclaim.checked_total_bytes().unwrap(),
        koto_bytes + velvet_bytes
    );

    ledger
        .stage_replacement(1, koto_charge)
        .expect("koto replacement succeeds once velvet retirement is reclaimed");
    ledger
        .abort_replacement(1)
        .expect("aborting staged replacement releases reservation cleanly");
    assert_eq!(
        ledger
            .current_reserved_post_swap_aggregate()
            .unwrap()
            .retained_generations,
        0
    );
}

#[test]
fn contain_hung_and_oom_controllers_without_audio_thread_work() {
    let registry = full_registry();

    // 1. Load-time hung controller: parse succeeds with ZERO JS execution,
    //    then prepare_native refuses BEFORE activation via ThreadCpu budget.
    let hung_pkg = ProjectPackage::parse_with_registry(HUNG_ON_LOAD_FIXTURE, &registry)
        .expect("parse must validate v1 envelope & SHA-256 without executing JS");
    let load_err = match hung_pkg.prepare_native(SAMPLE_RATE, BLOCK_FRAMES) {
        Ok(_) => panic!("hung-on-load controller must be refused before activation"),
        Err(err) => err,
    };
    assert!(
        matches!(
            load_err,
            PackageError::Host(NativeHostError::Script(ScriptError::Timeout))
        ),
        "expected ScriptError::Timeout on hung-on-load controller, got {load_err:?}"
    );

    // 2. Runtime OOM containment while BOTH the device's own audio handle AND a
    //    sibling Koto Harp audio thread stream uninterrupted.
    let runaway_pkg = ProjectPackage::parse_with_registry(RUNAWAY_CONTROLLER_FIXTURE, &registry)
        .expect("parse runaway fixture");
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_FIXTURE, &registry).expect("koto");

    let (mut oom_ctrl, mut oom_audio) = runaway_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare runaway instance for oom test");
    let (_koto_ctrl, mut koto_audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare sibling koto");

    let running = Arc::new(AtomicBool::new(true));
    let oom_audio_blocks = Arc::new(AtomicUsize::new(0));
    let sibling_blocks = Arc::new(AtomicUsize::new(0));
    struct Stop(Arc<AtomicBool>);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let _stop = Stop(Arc::clone(&running));

    let r1 = Arc::clone(&running);
    let c1 = Arc::clone(&oom_audio_blocks);
    let oom_audio_thread = thread::spawn(move || {
        let in_l = [0.25f32; BLOCK_FRAMES];
        let in_r = [-0.25f32; BLOCK_FRAMES];
        let mut out_l = [0.0f32; BLOCK_FRAMES];
        let mut out_r = [0.0f32; BLOCK_FRAMES];
        while r1.load(Ordering::Acquire) {
            oom_audio
                .process(manifold_native::AudioBlock {
                    main: Some([&in_l, &in_r]),
                    sidechain: None,
                    output: [&mut out_l, &mut out_r],
                    events: &[],
                })
                .expect("audio thread never sees controller faults");
            assert!((out_l[0] - 0.125).abs() < 1e-4);
            assert!((out_r[0] + 0.125).abs() < 1e-4);
            c1.fetch_add(1, Ordering::Release);
            thread::sleep(Duration::from_micros(250));
        }
        oom_audio
    });

    let r2 = Arc::clone(&running);
    let c2 = Arc::clone(&sibling_blocks);
    let koto_thread = thread::spawn(move || {
        let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
        while r2.load(Ordering::Acquire) {
            koto_audio
                .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &[])
                .expect("sibling koto audio unaffected");
            assert!(out_planar.iter().all(|s| s.is_finite()));
            c2.fetch_add(1, Ordering::Release);
            thread::sleep(Duration::from_micros(250));
        }
        koto_audio
    });

    // Trigger OOM on control thread -> contained by MAX_HEAP_BYTES and poisoned.
    let oom_err = oom_ctrl
        .begin_call("oom", &[])
        .expect_err("heap bomb must fail closed with MemoryLimit");
    assert!(
        matches!(
            oom_err,
            NativeHostError::Script(ScriptError::MemoryLimit(_))
        ),
        "expected ScriptError::MemoryLimit, got {oom_err:?}"
    );
    let follow_err = oom_ctrl
        .begin_call("noop", &[])
        .expect_err("poisoned controller must refuse subsequent calls");
    assert!(
        matches!(follow_err, NativeHostError::Script(ScriptError::Poisoned)),
        "expected ScriptError::Poisoned after OOM, got {follow_err:?}"
    );

    // 3. Runtime infinite-loop (`hang`) containment on a fresh instance while
    //    the audio threads keep advancing continuously during the 2000ms ThreadCpu cap.
    let (mut hang_ctrl, mut hang_audio) = runaway_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare runaway instance for hang test");
    let before_oom_blocks = oom_audio_blocks.load(Ordering::Acquire);
    let before_sibling_blocks = sibling_blocks.load(Ordering::Acquire);

    let hang_err = hang_ctrl
        .begin_call("hang", &[])
        .expect_err("infinite loop must fail closed with Timeout");
    assert!(
        matches!(hang_err, NativeHostError::Script(ScriptError::Timeout)),
        "expected ScriptError::Timeout on hung controller, got {hang_err:?}"
    );
    let hang_poison = hang_ctrl
        .begin_call("noop", &[])
        .expect_err("timed-out controller must be poisoned");
    assert!(
        matches!(hang_poison, NativeHostError::Script(ScriptError::Poisoned)),
        "expected ScriptError::Poisoned after timeout, got {hang_poison:?}"
    );

    // Confirm BOTH live audio threads kept streaming hundreds of uninterrupted blocks
    // while the hung controller burned its 2s ThreadCpu budget on the control thread.
    let after_oom_blocks = oom_audio_blocks.load(Ordering::Acquire);
    let after_sibling_blocks = sibling_blocks.load(Ordering::Acquire);
    assert!(
        after_oom_blocks > before_oom_blocks + 50,
        "device audio thread must keep streaming during sibling/control hang (delta={})",
        after_oom_blocks - before_oom_blocks
    );
    assert!(
        after_sibling_blocks > before_sibling_blocks + 50,
        "sibling koto audio thread must keep streaming during control hang (delta={})",
        after_sibling_blocks - before_sibling_blocks
    );

    // Even the hung instance's own already-prepared audio handle still processes cleanly
    // with zero JS execution on the audio thread.
    let in_l = [0.4f32; BLOCK_FRAMES];
    let in_r = [0.4f32; BLOCK_FRAMES];
    let mut out_l = [0.0f32; BLOCK_FRAMES];
    let mut out_r = [0.0f32; BLOCK_FRAMES];
    hang_audio
        .process(manifold_native::AudioBlock {
            main: Some([&in_l, &in_r]),
            sidechain: None,
            output: [&mut out_l, &mut out_r],
            events: &[],
        })
        .expect("audio handle stays RT-safe after controller timeout");
    assert!((out_l[0] - 0.2).abs() < 1e-4);

    // Clean shutdown of all audio threads and handles.
    running.store(false, Ordering::Release);
    let mut oom_audio: NativeScriptAudio = oom_audio_thread.join().expect("join oom audio thread");
    let mut koto_audio: NativeScriptAudio = koto_thread.join().expect("join koto thread");
    let _ = oom_audio.stop_and_snapshot().expect("stop oom audio");
    let _ = koto_audio.stop_and_snapshot().expect("stop koto audio");
    let _ = hang_audio.stop_and_snapshot().expect("stop hang audio");

    println!(
        "[#46] PASS: hung & OOM controllers contained off-audio | oom_audio_blocks_during_hang={} | sibling_blocks_during_hang={}",
        after_oom_blocks - before_oom_blocks,
        after_sibling_blocks - before_sibling_blocks,
    );
}

#[test]
fn saturated_resource_refusal_leaves_unrelated_sounding_device_pcm_identical() {
    let registry = full_registry();
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_FIXTURE, &registry).expect("koto");
    let velvet_pkg =
        ProjectPackage::parse_with_registry(VELVET_FIXTURE, &registry).expect("velvet");

    let midi_node_id = |project_bytes: &[u8]| -> u64 {
        let doc: Value = serde_json::from_slice(project_bytes).expect("valid project json");
        doc["signal"]["nodes"]
            .as_array()
            .expect("nodes array")
            .iter()
            .find(|n| n["type"] == "midi-input")
            .and_then(|n| n["id"].as_u64())
            .expect("midi-input node")
    };

    let phrase = [
        (
            0usize,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 112,
            },
        ),
        (
            1_024,
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 104,
            },
        ),
        (
            2_048,
            EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 108,
            },
        ),
        (
            6_144,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (
            6_144,
            EventKind::NoteOff {
                channel: 0,
                note: 64,
            },
        ),
        (
            6_144,
            EventKind::NoteOff {
                channel: 0,
                note: 67,
            },
        ),
    ];
    let total_frames = 12_288usize;
    let blocks = total_frames / BLOCK_FRAMES;

    let render_block =
        |audio: &mut NativeScriptAudio, midi_node: u64, block_idx: usize, out: &mut Vec<f32>| {
            let base_frame = block_idx * BLOCK_FRAMES;
            let mut events = Vec::new();
            for &(ev_frame, kind) in &phrase {
                if ev_frame >= base_frame && ev_frame < base_frame + BLOCK_FRAMES {
                    events.push(TimedEvent {
                        offset: ev_frame - base_frame,
                        node: midi_node,
                        kind,
                    });
                }
            }
            let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
            audio
                .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &events)
                .expect("process_io_planar");
            for i in 0..BLOCK_FRAMES {
                out.push(out_planar[i]);
                out.push(out_planar[BLOCK_FRAMES + i]);
            }
        };

    // 1. Solo baseline render of Koto Harp with zero contention.
    let (solo_ctrl, mut solo_audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare solo koto");
    let solo_midi = midi_node_id(solo_ctrl.current_project());
    let mut solo_pcm = Vec::with_capacity(total_frames * 2);
    for b in 0..blocks {
        render_block(&mut solo_audio, solo_midi, b, &mut solo_pcm);
    }
    let solo_rms = (solo_pcm
        .iter()
        .map(|&s| f64::from(s) * f64::from(s))
        .sum::<f64>()
        / solo_pcm.len() as f64)
        .sqrt();
    assert!(
        solo_rms > 1e-2,
        "solo baseline must be audible, got {solo_rms}"
    );
    let pcm_hash = |samples: &[f32]| -> String {
        let mut bytes = Vec::with_capacity(samples.len() * 4);
        for &s in samples {
            assert!(s.is_finite());
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        sha256_hex(&bytes)
    };
    let solo_sha = pcm_hash(&solo_pcm);

    // 2. Prepare live Koto Harp + candidate Velvet Chamber, then saturate a shared
    //    ResourceLedger so Koto fits cleanly but EVERY new admission / replacement hits
    //    aggregate saturation or per-instance ceilings mid-stream.
    let (live_ctrl, mut live_audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare live koto");
    let live_midi = midi_node_id(live_ctrl.current_project());
    let (_velvet_ctrl, velvet_audio) = velvet_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare candidate velvet");

    let koto_charge = live_audio.resource_charge(4, 4 * 32 * 1024, 256 * 1024);
    let velvet_charge = velvet_audio.resource_charge(0, 0, 256 * 1024);
    let koto_total = koto_charge.checked_total_bytes().unwrap();

    // Roomy per-instance ceiling; aggregate ceiling is saturated right above Koto.
    let per_instance = ResourceLimits::with_total_bytes(koto_total * 2)
        .max_voices(8)
        .max_decoded_resources_bytes(128 * 1024);
    let aggregate = ResourceLimits::with_total_bytes(koto_total + 128)
        .max_voices(4)
        .max_decoded_resources_bytes(128 * 1024);
    let mut ledger = ResourceLedger::new(per_instance, aggregate);
    ledger.admit(1, koto_charge).expect("admit live koto");
    let expected_agg = ledger.current_aggregate().unwrap();

    // Interleave sounding Koto blocks with repeated saturated refusals on unrelated candidates.
    let mut live_pcm = Vec::with_capacity(total_frames * 2);
    let mut refusal_count = 0usize;
    for b in 0..blocks {
        if b == 8 || b == 32 || b == 64 {
            // Unrelated Velvet Chamber refused on aggregate TotalBytes saturation.
            let candidate_id = 100 + b as u64;
            assert!(matches!(
                ledger.admit(candidate_id, velvet_charge),
                Err(ResourceBudgetError::AggregateLimitExceeded {
                    instance_id,
                    category: ResourceCategory::TotalBytes,
                    ..
                }) if instance_id == candidate_id
            ));
            refusal_count += 1;
        }
        if b == 16 || b == 48 {
            // Unrelated instrument refused on aggregate Voices saturation.
            let voice_only = ResourceCharge {
                voices: 1,
                ..ResourceCharge::default()
            };
            let candidate_id = 200 + b as u64;
            assert!(matches!(
                ledger.admit(candidate_id, voice_only),
                Err(ResourceBudgetError::AggregateLimitExceeded {
                    instance_id,
                    category: ResourceCategory::Voices,
                    requested: 5,
                    limit: 4,
                }) if instance_id == candidate_id
            ));
            refusal_count += 1;
        }
        if b == 24 || b == 72 {
            // Unrelated oversized PCM asset refused on per-instance DecodedResourcesBytes.
            let huge_pcm = ResourceCharge {
                decoded_resources_bytes: 256 * 1024,
                ..ResourceCharge::default()
            };
            let candidate_id = 300 + b as u64;
            assert!(matches!(
                ledger.admit(candidate_id, huge_pcm),
                Err(ResourceBudgetError::PerInstanceLimitExceeded {
                    instance_id,
                    category: ResourceCategory::DecodedResourcesBytes,
                    requested: 262_144,
                    limit: 131_072,
                }) if instance_id == candidate_id
            ));
            refusal_count += 1;
        }
        if b == 40 {
            // Live replacement of Koto itself refused on combined aggregate TotalBytes.
            assert!(matches!(
                ledger.stage_replacement(1, koto_charge),
                Err(ResourceBudgetError::AggregateLimitExceeded {
                    instance_id: 1,
                    category: ResourceCategory::TotalBytes,
                    ..
                })
            ));
            refusal_count += 1;
        }

        // Ledger stays completely unperturbed by every refusal.
        assert_eq!(ledger.active_instance_count(), 1);
        assert_eq!(ledger.current_aggregate().unwrap(), expected_agg);

        render_block(&mut live_audio, live_midi, b, &mut live_pcm);
    }

    let max_diff = solo_pcm
        .iter()
        .zip(&live_pcm)
        .fold(0.0f32, |acc, (&a, &b)| acc.max((a - b).abs()));
    let live_sha = pcm_hash(&live_pcm);
    assert_eq!(
        max_diff, 0.0,
        "saturated resource refusals must leave unrelated sounding device sample-for-sample identical"
    );
    assert_eq!(
        solo_sha, live_sha,
        "saturated resource refusals must leave unrelated sounding device PCM SHA-256 bit-identical"
    );

    // Clean teardown leaves zero residual ledger balance.
    let _ = live_audio.stop_and_snapshot().expect("stop live koto");
    ledger.release(1).expect("release koto");
    assert_eq!(ledger.active_instance_count(), 0);
    assert_eq!(
        ledger.current_aggregate().unwrap().checked_total_bytes(),
        Ok(0)
    );

    println!(
        "[#46-ISOLATION] PASS: refusals={refusal_count} | koto_total={koto_total}B (cap={}B) | solo_rms={solo_rms:.4} | max_diff={max_diff:.6} | pcm_sha256={live_sha}",
        koto_total + 128
    );
}
