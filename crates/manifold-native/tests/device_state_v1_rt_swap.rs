//! Real-time allocation-counting verification for Layer 1 (`device-and-state-v1`)
//! live swap, Tier 2/3 relink, atomic refusal, and deferred off-audio retirement.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeMap;

use manifold_core::custom_node::{CustomNodeConfig, NodeRegistry};
use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
use manifold_native::device_state_v1::{
    AssetRef, AssetResolver, DeviceStateErrorCode, MemoryAssetResolver, Mfr1Resource, OpenPolicy,
    ResourceBinding, ResourceTarget, StateSnapshot, encode_mfr1, live_device_pair,
    prepare_staged_processor,
};
use manifold_native::{AudioBlock, NativeProcessor, packs};
use manifold_node::resource;
use serde_json::{Map, Value};

thread_local! {
    static THREAD_ALLOCS: Cell<usize> = const { Cell::new(0) };
    static THREAD_DEALLOCS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        THREAD_ALLOCS.with(|c| c.set(c.get() + 1));
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        THREAD_DEALLOCS.with(|c| c.set(c.get() + 1));
        unsafe { System.dealloc(ptr, layout) };
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

fn rt_counts() -> (usize, usize) {
    (
        THREAD_ALLOCS.with(|c| c.get()),
        THREAD_DEALLOCS.with(|c| c.get()),
    )
}

fn wavetable_test_graph(registry: &NodeRegistry) -> GraphDescription {
    let spec = registry
        .get("manifold/wavetable-osc")
        .expect("official wavetable-osc factory")
        .spec()
        .clone();
    GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::Custom {
                    spec: spec.into(),
                    config: CustomNodeConfig::default(),
                },
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Gain { gain: 0.5 },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 1,
                to: 2,
                input_port: 0,
                output_port: 0,
            },
            Connection {
                from: 2,
                to: 3,
                input_port: 0,
                output_port: 0,
            },
        ],
    }
}

fn make_wavetable_mfr1(amplitude: f32) -> (Vec<u8>, String, u64) {
    let table_len = 256usize;
    let mut data = Vec::with_capacity(table_len);
    for i in 0..table_len {
        let phase = (i as f32) / (table_len as f32);
        data.push(amplitude * (std::f32::consts::TAU * phase).sin());
    }
    let encoded = encode_mfr1(&Mfr1Resource {
        kind: resource::WAVETABLE,
        meta: vec![table_len as f32],
        data,
    })
    .expect("encode MFR1 wavetable");
    let byte_len = encoded.bytes.len() as u64;
    (encoded.bytes, encoded.digest, byte_len)
}

fn make_snapshot(device_id: &str, gain: f64, digest: &str, byte_len: u64) -> StateSnapshot {
    let mut parameters = BTreeMap::new();
    parameters.insert("/master/gain".to_owned(), gain);
    StateSnapshot {
        format: "manifold.state".to_owned(),
        schema_version: 1,
        device_id: device_id.to_owned(),
        device_version: Some("1.0.0".to_owned()),
        name: Some("RT Swap Patch".to_owned()),
        parameters,
        switches: BTreeMap::new(),
        mod_routes: Vec::new(),
        resources: vec![ResourceBinding {
            target: ResourceTarget::NodeKey {
                node_key: "osc1".to_owned(),
                slot: 0,
            },
            target_unknown_fields: BTreeMap::new(),
            asset: AssetRef {
                scheme: "sha256".to_owned(),
                digest: digest.to_owned(),
                kind: resource::WAVETABLE,
                byte_length: byte_len,
                hint: Some("library/wavetables/sine.mfr1".to_owned()),
                unknown_fields: BTreeMap::new(),
            },
            unknown_fields: BTreeMap::new(),
        }],
        retained_assets: Vec::new(),
        inline_assets: BTreeMap::new(),
        extensions: Value::Object(Map::new()),
        unknown_fields: BTreeMap::new(),
        warnings: Vec::new(),
    }
}

fn map_param(key: &str) -> Option<(u64, u32)> {
    match key {
        "/master/gain" => Some((2, 0)),
        _ => None,
    }
}

fn map_node_key(key: &str) -> Option<u64> {
    match key {
        "osc1" => Some(1),
        _ => None,
    }
}

#[test]
fn device_state_v1_live_swap_relink_and_retirement_zero_audio_allocs() {
    let sr = 48_000.0_f32;
    let frames = 128usize;
    let device_id = "arts.shamanic.test.wt-synth";
    let registry = packs::official_registry();
    let graph = wavetable_test_graph(registry);

    let (wt_a_bytes, wt_a_digest, wt_a_len) = make_wavetable_mfr1(0.4);
    let (wt_b_bytes, wt_b_digest, wt_b_len) = make_wavetable_mfr1(0.95);
    assert_ne!(wt_a_digest, wt_b_digest);

    let mut tier2_embedded = MemoryAssetResolver::new();
    tier2_embedded
        .insert_mfr1_bytes(&wt_a_bytes)
        .expect("insert wt A into Tier 2");
    let mut tier3_library = MemoryAssetResolver::new();

    // 1. Stage initial state (Tier 2 embedded asset A, gain = 0.5) off-audio.
    let state_a = make_snapshot(device_id, 0.5, &wt_a_digest, wt_a_len);
    let resolvers_initial: [&dyn AssetResolver; 2] = [&tier2_embedded, &tier3_library];
    let (initial_proc, report_a) = prepare_staged_processor(
        &graph,
        sr,
        frames,
        registry,
        &state_a,
        Some(device_id),
        OpenPolicy::Strict,
        &resolvers_initial,
        map_param,
        map_node_key,
    )
    .expect("stage initial state A");
    assert_eq!(report_a.applied_parameters, 1);
    assert_eq!(report_a.applied_resources, 1);
    assert!(report_a.resolution.missing.is_empty());

    let (control, mut audio) = live_device_pair(initial_proc, 8);
    let mut out_l = vec![0.0_f32; frames];
    let mut out_r = vec![0.0_f32; frames];

    // Warm up one block and measure steady audio-thread allocation/deallocation count: must be 0/0.
    let (a0, d0) = rt_counts();
    let swapped = audio
        .process(AudioBlock {
            main: None,
            sidechain: None,
            output: [&mut out_l, &mut out_r],
            events: &[],
        })
        .expect("steady audio block");
    let (a1, d1) = rt_counts();
    assert!(!swapped);
    assert_eq!(
        (a1 - a0, d1 - d0),
        (0, 0),
        "steady block must do 0 alloc/dealloc"
    );
    let rms_a: f32 = (out_l.iter().map(|v| v * v).sum::<f32>() / frames as f32).sqrt();
    assert!(
        rms_a > 0.01,
        "initial wavetable synth should emit audio, rms={rms_a}"
    );

    // 2. Atomic refusal check: wrong deviceId or missing strict Tier 3 asset must fail off-audio
    //    and leave the running audio processor untouched.
    let bad_device_state = make_snapshot("arts.shamanic.other", 0.9, &wt_a_digest, wt_a_len);
    let err = prepare_staged_processor(
        &graph,
        sr,
        frames,
        registry,
        &bad_device_state,
        Some(device_id),
        OpenPolicy::Strict,
        &resolvers_initial,
        map_param,
        map_node_key,
    )
    .err()
    .expect("wrong deviceId must fail");
    assert_eq!(err.code(), DeviceStateErrorCode::DeviceIdMismatch);

    let state_b = make_snapshot(device_id, 0.9, &wt_b_digest, wt_b_len);
    let strict_miss = prepare_staged_processor(
        &graph,
        sr,
        frames,
        registry,
        &state_b,
        Some(device_id),
        OpenPolicy::Strict,
        &resolvers_initial,
        map_param,
        map_node_key,
    )
    .err()
    .expect("missing Tier 3 asset must fail in Strict mode");
    assert_eq!(strict_miss.code(), DeviceStateErrorCode::MissingAsset);
    assert_eq!(strict_miss.missing_assets().len(), 1);
    assert_eq!(strict_miss.missing_assets()[0].digest, wt_b_digest);

    // 3. Recoverable open while Tier 3 asset B is still missing -> swap cleanly with 0 RT allocs.
    let (proc_missing, report_missing) = prepare_staged_processor(
        &graph,
        sr,
        frames,
        registry,
        &state_b,
        Some(device_id),
        OpenPolicy::Recoverable,
        &resolvers_initial,
        map_param,
        map_node_key,
    )
    .expect("Recoverable mode should stage despite missing Tier 3 asset");
    assert_eq!(report_missing.resolution.missing.len(), 1);
    assert_eq!(report_missing.applied_resources, 0);
    control.publish(proc_missing);

    let (a2, d2) = rt_counts();
    let swapped_recoverable = audio
        .process(AudioBlock {
            main: None,
            sidechain: None,
            output: [&mut out_l, &mut out_r],
            events: &[],
        })
        .expect("audio swap into recoverable state");
    let (a3, d3) = rt_counts();
    assert!(
        swapped_recoverable,
        "audio thread must adopt staged processor"
    );
    assert_eq!(
        (a3 - a2, d3 - d2),
        (0, 0),
        "live swap on audio thread must do 0 heap allocs and 0 deallocs"
    );
    assert_eq!(
        control.pending_retirement_count(),
        1,
        "previous processor must be queued in wait-free retirement ring, not dropped on RT"
    );

    // 4. Relink Tier 3 library with asset B -> re-stage strictly -> atomic swap with 0 RT allocs!
    tier3_library
        .insert_mfr1_bytes(&wt_b_bytes)
        .expect("insert wt B into Tier 3 library");
    let resolvers_relinked: [&dyn AssetResolver; 2] = [&tier2_embedded, &tier3_library];
    let (proc_b, report_b) = prepare_staged_processor(
        &graph,
        sr,
        frames,
        registry,
        &state_b,
        Some(device_id),
        OpenPolicy::Strict,
        &resolvers_relinked,
        map_param,
        map_node_key,
    )
    .expect("strict relinked stage must succeed");
    assert!(report_b.resolution.missing.is_empty());
    assert_eq!(report_b.applied_resources, 1);
    assert_eq!(report_b.applied_parameters, 1);
    control.publish(proc_b);

    let (a4, d4) = rt_counts();
    let swapped_relinked = audio
        .process(AudioBlock {
            main: None,
            sidechain: None,
            output: [&mut out_l, &mut out_r],
            events: &[],
        })
        .expect("audio swap into relinked state B");
    let (a5, d5) = rt_counts();
    assert!(swapped_relinked);
    assert_eq!(
        (a5 - a4, d5 - d4),
        (0, 0),
        "relinked swap on audio thread must do 0 heap allocs and 0 deallocs"
    );
    assert_eq!(control.pending_retirement_count(), 2);

    // Run a few more blocks (0 alloc/dealloc) and verify louder relinked audio output.
    let (a6, d6) = rt_counts();
    for _ in 0..8 {
        let s = audio
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut out_l, &mut out_r],
                events: &[],
            })
            .expect("steady relinked audio");
        assert!(!s);
    }
    let (a7, d7) = rt_counts();
    assert_eq!((a7 - a6, d7 - d6), (0, 0));
    let rms_b: f32 = (out_l.iter().map(|v| v * v).sum::<f32>() / frames as f32).sqrt();
    assert!(
        rms_b > rms_a * 1.6,
        "relinked wavetable + 0.9 gain should raise output RMS vs 0.5 gain (rms_a={rms_a:.4}, rms_b={rms_b:.4})"
    );

    // 5. Reclaim both retired processors strictly on the control thread.
    let reclaimed = control.reclaim_retired();
    assert_eq!(reclaimed, 2);
    assert_eq!(control.pending_retirement_count(), 0);
    // Keep NativeProcessor import used explicitly to document the concrete RT type.
    let _: fn(NativeProcessor, usize) -> _ = live_device_pair;
}
