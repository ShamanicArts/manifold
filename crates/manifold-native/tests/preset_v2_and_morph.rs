#[path = "support/callback_heap.rs"]
mod callback_heap;

use std::collections::BTreeMap;
use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::graph::{ModRouteSpec, ModScale};
use manifold_native::AudioBlock;
use manifold_native::project::{
    NativeProject, PRESET_SCHEMA_VERSION_V1, PRESET_SCHEMA_VERSION_V2, PooledResource,
    ProjectError, ProjectPreset, ResourcePool,
};
use manifold_node::resource;

fn official_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    manifold_native::packs::register_official_packs(&mut registry)
        .expect("register official packs");
    Arc::new(registry)
}

fn synth_project_json() -> serde_json::Value {
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "wavetable-osc").unwrap();
    ws.add(5, "mseg").unwrap();
    ws.add(6, "analog-filter").unwrap();
    ws.add(7, "lfo").unwrap();
    ws.add(8, "gain").unwrap();
    ws.connect(4, "out", 6, "audio").unwrap();
    ws.connect(6, "out", 8, "audio").unwrap();
    ws.connect(8, "out", 3, "in").unwrap();
    ws.set_parameter(4, 0, 0.0).unwrap();
    ws.set_parameter(4, 1, 220.0).unwrap();
    ws.set_parameter(6, 0, 0.0).unwrap();
    ws.set_parameter(6, 1, 1000.0).unwrap();
    ws.set_parameter(6, 2, 0.25).unwrap();
    ws.set_parameter(7, 1, 2.0).unwrap();
    ws.set_parameter(8, 0, 0.5).unwrap();
    ws.register_instance("/osc1", 4).unwrap();
    ws.register_instance("/env1", 5).unwrap();
    ws.register_instance("/filter", 6).unwrap();
    ws.register_instance("/out", 8).unwrap();
    ws.register_parameter("/osc1/bank", 4, 0, 0.0, 8.0, 0.0)
        .unwrap();
    ws.register_parameter("/osc1/freq", 4, 1, 20.0, 20000.0, 220.0)
        .unwrap();
    ws.register_parameter("/filter/mode", 6, 0, 0.0, 6.0, 0.0)
        .unwrap();
    ws.register_parameter("/filter/cutoff", 6, 1, 20.0, 20000.0, 1000.0)
        .unwrap();
    ws.register_parameter("/filter/resonance", 6, 2, 0.0, 1.0, 0.25)
        .unwrap();
    ws.register_parameter("/out/gain", 8, 0, 0.0, 2.0, 0.5)
        .unwrap();
    let mut doc = ws.to_project().expect("author synth workspace");
    doc["modulation"] = serde_json::json!({
        "sources": [
            {
                "slot": 0,
                "key": "lfo1",
                "bipolar": true,
                "reduction": "first",
                "lanes": [{ "nodeId": 7, "outputPort": 0 }]
            }
        ],
        "routes": []
    });
    doc
}

fn make_wavetable_frame(frame_size: usize, saw: bool) -> Vec<f32> {
    let mut out = Vec::with_capacity(frame_size);
    for i in 0..frame_size {
        let phase = i as f32 / frame_size as f32;
        if saw {
            out.push(2.0 * phase - 1.0);
        } else {
            out.push((phase * std::f32::consts::TAU).sin());
        }
    }
    out
}

#[test]
fn resource_pool_deduplicates_across_presets_and_round_trips_plain_and_base64_json() {
    let registry = official_registry();
    let bytes = serde_json::to_vec(&synth_project_json()).expect("serialize base doc");
    let mut project = NativeProject::parse_with_registry(&bytes, &registry).expect("parse base");
    assert!(project.resource_pool().is_empty());

    let wt_sine = PooledResource::new(
        resource::WAVETABLE,
        0,
        vec![1.0, 64.0],
        make_wavetable_frame(64, false),
    );
    let wt_saw = PooledResource::new(
        resource::WAVETABLE,
        0,
        vec![1.0, 64.0],
        make_wavetable_frame(64, true),
    );
    let mseg_curve = PooledResource::new(
        resource::MSEG_POINTS,
        0,
        vec![],
        vec![0.0, 0.2, 0.0, 0.5, 1.0, -0.25, 1.0, 0.0, 0.0],
    );

    // Insert the identical wavetable 10 times across presets: stored ONCE!
    let digest_sine = project.pool_insert(wt_sine.clone());
    for _ in 0..9 {
        let again = project.pool_insert(wt_sine.clone());
        assert_eq!(again, digest_sine);
    }
    let digest_saw = project.pool_insert_compact(wt_saw.clone());
    let digest_mseg = project.pool_insert_compact(mseg_curve.clone());
    assert_ne!(digest_sine, digest_saw);
    assert_eq!(project.resource_pool().len(), 3);

    // Verify signed zero canonicalization produces identical digests.
    let mut neg_zero = mseg_curve.clone();
    neg_zero.data[0] = -0.0;
    assert_eq!(neg_zero.content_digest(), digest_mseg);

    // Verify base64 compact JSON and plain array JSON both decode cleanly.
    let compact_pool_json = project.resource_pool().to_json_compact();
    let decoded_compact = ResourcePool::from_json(&compact_pool_json).expect("decode compact pool");
    assert_eq!(decoded_compact, *project.resource_pool());

    let plain_pool_json = project.resource_pool().to_json();
    let decoded_plain = ResourcePool::from_json(&plain_pool_json).expect("decode plain pool");
    assert_eq!(decoded_plain, *project.resource_pool());

    // Add 3 presets: two sharing wt_sine + mseg_curve, one using wt_saw + mseg_curve.
    let route = ModRouteSpec {
        slot: 0,
        active: true,
        bypass: false,
        bipolar: true,
        stereo: false,
        src_slot: 0,
        dst_node: 6,
        dst_param: 1,
        amount: 0.35,
        power: 0.0,
        scale: ModScale::Log,
        min: 20.0,
        max: 20000.0,
        aux_src_slot: None,
        aux_amount: 1.0,
    };

    for idx in 0..3 {
        let wt_digest = if idx < 2 {
            digest_sine.clone()
        } else {
            digest_saw.clone()
        };
        let preset = ProjectPreset::new_v2(
            format!("Patch {idx}"),
            BTreeMap::from([("/filter/cutoff".to_owned(), 600.0 + idx as f64 * 400.0)]),
            BTreeMap::from([
                ("/osc1/bank".to_owned(), 8.0),
                ("/filter/mode".to_owned(), idx as f32),
            ]),
            vec![route.clone()],
            BTreeMap::from([
                ("osc1#0".to_owned(), wt_digest),
                ("/env1".to_owned(), digest_mseg.clone()),
            ]),
        );
        project.add_preset(preset).expect("add preset v2");
    }

    // Round-trip entire project through JSON and re-parse.
    let saved_bytes = project.to_project_json().expect("serialize v2 project");
    let reloaded =
        NativeProject::parse_with_registry(&saved_bytes, &registry).expect("reparse v2 project");
    assert_eq!(reloaded.resource_pool().len(), 3);
    assert_eq!(reloaded.presets().len(), 3);
    for (idx, preset) in reloaded.presets().iter().enumerate() {
        assert_eq!(preset.schema_version, PRESET_SCHEMA_VERSION_V2);
        assert!(preset.is_v2());
        assert_eq!(preset.mod_routes.len(), 1);
        assert_eq!(preset.switches.get("/osc1/bank"), Some(&8.0));
        assert_eq!(preset.switches.get("/filter/mode"), Some(&(idx as f32)));
        let resolved = reloaded.resolve_preset_resources(idx);
        assert_eq!(resolved.len(), 2);
        let osc_res = resolved.iter().find(|r| r.node_id == 4).expect("osc1 res");
        assert_eq!(osc_res.slot, 0);
        assert_eq!(osc_res.resource.kind, resource::WAVETABLE);
        let env_res = resolved.iter().find(|r| r.node_id == 5).expect("env1 res");
        assert_eq!(env_res.resource.kind, resource::MSEG_POINTS);
    }

    // Backwards-compatible v1 preset JSON parses with schema_version = 1 and empty pool.
    let mut v1_doc = synth_project_json();
    v1_doc["presets"] = serde_json::json!([
        { "name": "Legacy V1", "values": { "/filter/cutoff": 1800.0 } }
    ]);
    let v1_bytes = serde_json::to_vec(&v1_doc).unwrap();
    let v1_project =
        NativeProject::parse_with_registry(&v1_bytes, &registry).expect("parse v1 project");
    assert!(v1_project.resource_pool().is_empty());
    assert_eq!(v1_project.presets().len(), 1);
    assert_eq!(
        v1_project.presets()[0].schema_version,
        PRESET_SCHEMA_VERSION_V1
    );
    assert!(!v1_project.presets()[0].is_v2());
    assert!(v1_project.presets()[0].mod_routes.is_empty());
    assert!(v1_project.presets()[0].switches.is_empty());
    assert!(v1_project.presets()[0].resources.is_empty());

    // Dangling resource digest in a preset is rejected cleanly.
    let mut bad_doc = synth_project_json();
    bad_doc["presets"] = serde_json::json!([
        {
            "name": "Broken Ref",
            "schemaVersion": 2,
            "values": {},
            "resources": { "osc1": "deadbeef" }
        }
    ]);
    assert_eq!(
        NativeProject::parse_with_registry(&serde_json::to_vec(&bad_doc).unwrap(), &registry).err(),
        Some(ProjectError::Invalid("preset resource digest"))
    );
}

#[test]
fn preset_v2_apply_restores_values_switches_mod_routes_and_embedded_node_resources() {
    let registry = official_registry();
    let bytes = serde_json::to_vec(&synth_project_json()).expect("serialize base");
    let mut project = NativeProject::parse_with_registry(&bytes, &registry).expect("parse base");

    // Two dramatically different custom single-cycle wavetables: DC-like high harmonic vs pure sine.
    let wt_soft = PooledResource::new(
        resource::WAVETABLE,
        0,
        vec![1.0, 64.0],
        make_wavetable_frame(64, false),
    );
    let wt_harsh = PooledResource::new(
        resource::WAVETABLE,
        0,
        vec![1.0, 64.0],
        make_wavetable_frame(64, true),
    );
    let mseg_a = PooledResource::new(
        resource::MSEG_POINTS,
        0,
        vec![],
        vec![0.0, 0.25, 0.0, 1.0, 0.25, 0.0],
    );
    let mseg_b = PooledResource::new(
        resource::MSEG_POINTS,
        0,
        vec![],
        vec![0.0, 0.9, 0.0, 1.0, 0.9, 0.0],
    );

    let d_soft = project.pool_insert_compact(wt_soft);
    let d_harsh = project.pool_insert_compact(wt_harsh);
    let d_mseg_a = project.pool_insert(mseg_a);
    let d_mseg_b = project.pool_insert(mseg_b);

    let route_a = ModRouteSpec {
        slot: 0,
        active: true,
        bypass: false,
        bipolar: false,
        stereo: false,
        src_slot: 0,
        dst_node: 6,
        dst_param: 1,
        amount: 0.2,
        power: 0.0,
        scale: ModScale::Linear,
        min: 20.0,
        max: 20000.0,
        aux_src_slot: None,
        aux_amount: 1.0,
    };
    let route_b = ModRouteSpec {
        amount: 0.8,
        ..route_a.clone()
    };

    project
        .add_preset(ProjectPreset::new_v2(
            "Soft Custom",
            BTreeMap::from([
                ("/filter/cutoff".to_owned(), 900.0),
                ("/out/gain".to_owned(), 0.75),
            ]),
            BTreeMap::from([
                ("/osc1/bank".to_owned(), 8.0),
                ("/filter/mode".to_owned(), 0.0),
            ]),
            vec![route_a],
            BTreeMap::from([("osc1".to_owned(), d_soft), ("env1#0".to_owned(), d_mseg_a)]),
        ))
        .unwrap();
    project
        .add_preset(ProjectPreset::new_v2(
            "Harsh Custom",
            BTreeMap::from([
                ("/filter/cutoff".to_owned(), 6000.0),
                ("/out/gain".to_owned(), 1.25),
            ]),
            BTreeMap::from([
                ("/osc1/bank".to_owned(), 8.0),
                ("/filter/mode".to_owned(), 2.0),
            ]),
            vec![route_b],
            BTreeMap::from([
                ("osc1#0".to_owned(), d_harsh),
                ("/env1".to_owned(), d_mseg_b),
            ]),
        ))
        .unwrap();

    let mut prepared = project
        .prepare_with_state_and_registry(48_000.0, 128, &registry)
        .expect("prepare project");

    // Apply Preset 0 ("Soft Custom") and render audio.
    assert!(prepared.apply_preset(0));
    assert_eq!(prepared.processor.node_parameter_target(4, 0), Some(8.0));
    assert_eq!(prepared.processor.node_parameter_target(6, 0), Some(0.0));
    assert_eq!(prepared.processor.node_parameter_target(6, 1), Some(900.0));
    assert_eq!(prepared.processor.node_parameter_target(8, 0), Some(0.75));
    assert_eq!(prepared.processor.mod_route_count(), 1);

    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    for _ in 0..8 {
        prepared
            .processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut out_l, &mut out_r],
                events: &[],
            })
            .unwrap();
    }
    let soft_block = out_l;
    let soft_rms = (soft_block.iter().map(|s| s * s).sum::<f32>() / 128.0).sqrt();
    assert!(
        soft_rms > 0.01,
        "expected audible custom wavetable audio, got {soft_rms}"
    );

    // Apply Preset 1 ("Harsh Custom") -> switches, cutoff, gain, mod route, and custom wavetable change!
    assert!(prepared.apply_preset(1));
    assert_eq!(prepared.processor.node_parameter_target(6, 0), Some(2.0));
    assert_eq!(prepared.processor.node_parameter_target(6, 1), Some(6000.0));
    assert_eq!(prepared.processor.node_parameter_target(8, 0), Some(1.25));
    for _ in 0..8 {
        prepared
            .processor
            .process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut out_l, &mut out_r],
                events: &[],
            })
            .unwrap();
    }
    let diff: f32 = soft_block
        .iter()
        .zip(out_l.iter())
        .map(|(a, b)| (a - b).abs())
        .sum();
    assert!(
        diff > 1.0,
        "expected PresetV2 swap to change rendered output, diff={diff}"
    );

    // save_state() preserves resourcePool, presets, and active nodeResources cleanly.
    let saved: serde_json::Value =
        serde_json::from_slice(&prepared.save_state().expect("save state")).unwrap();
    assert_eq!(saved["resourcePool"].as_object().unwrap().len(), 4);
    assert_eq!(saved["presets"].as_array().unwrap().len(), 2);
    assert_eq!(saved["nodeResources"].as_array().unwrap().len(), 2);
}

#[test]
fn tier1_morph_1d_interpolates_params_mod_routes_hysteresis_and_zero_rt_allocs() {
    let registry = official_registry();
    let bytes = serde_json::to_vec(&synth_project_json()).expect("serialize base");
    let mut project = NativeProject::parse_with_registry(&bytes, &registry).expect("parse base");

    let route_shared_a = ModRouteSpec {
        slot: 0,
        active: true,
        bypass: false,
        bipolar: true,
        stereo: false,
        src_slot: 0,
        dst_node: 6,
        dst_param: 1,
        amount: 0.1,
        power: 0.0,
        scale: ModScale::Linear,
        min: 20.0,
        max: 20000.0,
        aux_src_slot: None,
        aux_amount: 1.0,
    };
    let route_only_a = ModRouteSpec {
        slot: 1,
        dst_node: 8,
        dst_param: 0,
        amount: 0.6,
        min: 0.0,
        max: 2.0,
        ..route_shared_a.clone()
    };
    let route_shared_b = ModRouteSpec {
        amount: 0.9,
        ..route_shared_a.clone()
    };
    let route_only_b = ModRouteSpec {
        slot: 2,
        dst_node: 6,
        dst_param: 2,
        amount: 0.5,
        min: 0.0,
        max: 1.0,
        ..route_shared_a.clone()
    };

    project
        .add_preset(ProjectPreset::new_v2(
            "Corner A",
            BTreeMap::from([
                ("/filter/cutoff".to_owned(), 400.0),
                ("/out/gain".to_owned(), 0.2),
            ]),
            BTreeMap::from([("/filter/mode".to_owned(), 0.0)]),
            vec![route_shared_a, route_only_a],
            BTreeMap::new(),
        ))
        .unwrap();
    project
        .add_preset(ProjectPreset::new_v2(
            "Corner B",
            BTreeMap::from([
                ("/filter/cutoff".to_owned(), 4400.0),
                ("/out/gain".to_owned(), 1.0),
            ]),
            BTreeMap::from([("/filter/mode".to_owned(), 2.0)]),
            vec![route_shared_b, route_only_b],
            BTreeMap::new(),
        ))
        .unwrap();

    let with_presets_bytes = project.to_project_json().unwrap();
    let mut proc = project
        .prepare_with_registry(48_000.0, 128, &registry)
        .expect("prepare");
    let project = NativeProject::parse_with_registry(&with_presets_bytes, &registry).unwrap();

    assert!(proc.set_morph_presets_1d(&project, 0, 1));
    assert_eq!(proc.morph_bank().unwrap().mod_routes().len(), 3);

    // 1. Exponential smoothing ramps smoothly across blocks when smoothing_ms > 0.
    proc.set_morph_smoothing_ms(20.0);
    assert!(proc.apply_morph_1d(1.0));
    let after_one = proc.node_parameter_target(6, 1).unwrap();
    assert!(
        after_one > 400.0 && after_one < 1500.0,
        "expected smooth partial step after 1 block, got {after_one}"
    );
    let mut prev = after_one;
    for _ in 0..80 {
        assert!(proc.apply_morph_1d(1.0));
        let curr = proc.node_parameter_target(6, 1).unwrap();
        assert!(curr >= prev - 1e-4, "smoothing must ramp monotonically");
        prev = curr;
    }
    assert!(
        (prev - 4400.0).abs() < 2.0,
        "expected convergence near 4400 Hz, got {prev}"
    );

    // 2. Unsmoothed exact interpolation for continuous params + matched/unmatched mod routes.
    proc.set_morph_smoothing_ms(0.0);
    assert!(proc.apply_morph_1d(0.0));
    assert!((proc.node_parameter_target(6, 1).unwrap() - 400.0).abs() < 1e-3);
    assert!((proc.node_parameter_target(8, 0).unwrap() - 0.2).abs() < 1e-4);
    assert_eq!(proc.node_parameter_target(6, 0), Some(0.0));

    assert!(proc.apply_morph_1d(0.5));
    assert!((proc.node_parameter_target(6, 1).unwrap() - 2400.0).abs() < 1e-3);
    assert!((proc.node_parameter_target(8, 0).unwrap() - 0.6).abs() < 1e-4);
    let routes = proc.morph_bank().unwrap().mod_routes();
    assert!((routes[0].last_applied_depth - 0.5).abs() < 1e-4); // 0.1 -> 0.9
    assert!((routes[1].last_applied_depth - 0.3).abs() < 1e-4); // 0.6 -> 0.0 (unmatched fades to 0)
    assert!((routes[2].last_applied_depth - 0.25).abs() < 1e-4); // 0.0 -> 0.5 (unmatched fades in)

    // 3. Discrete switch hysteresis around 0.5 (>= 0.55 -> B, <= 0.45 -> A).
    assert!(proc.apply_morph_1d(0.0));
    assert_eq!(proc.node_parameter_target(6, 0), Some(0.0));
    assert!(proc.apply_morph_1d(0.50));
    assert_eq!(proc.node_parameter_target(6, 0), Some(0.0));
    assert!(proc.apply_morph_1d(0.54));
    assert_eq!(proc.node_parameter_target(6, 0), Some(0.0));
    assert!(proc.apply_morph_1d(0.55));
    assert_eq!(proc.node_parameter_target(6, 0), Some(2.0));
    // Scrub back through 0.50 and 0.46 -> must stay latched on B (2.0)!
    assert!(proc.apply_morph_1d(0.50));
    assert_eq!(proc.node_parameter_target(6, 0), Some(2.0));
    assert!(proc.apply_morph_1d(0.46));
    assert_eq!(proc.node_parameter_target(6, 0), Some(2.0));
    // Cross <= 0.45 -> flips cleanly back to A (0.0).
    assert!(proc.apply_morph_1d(0.45));
    assert_eq!(proc.node_parameter_target(6, 0), Some(0.0));

    // 4. Prove ZERO heap allocations and ZERO deallocations during RT morph + audio processing!
    proc.set_morph_smoothing_ms(12.0);
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    callback_heap::measure(|| {
        for step in 0..64 {
            let t = step as f32 / 63.0;
            assert!(proc.apply_morph_1d(t));
            proc.process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut out_l, &mut out_r],
                events: &[],
            })
            .unwrap();
        }
    });
}

#[test]
fn tier1_morph_2d_bilinear_xy_params_mod_routes_hysteresis_and_zero_rt_allocs() {
    let registry = official_registry();
    let bytes = serde_json::to_vec(&synth_project_json()).expect("serialize base");
    let mut project = NativeProject::parse_with_registry(&bytes, &registry).expect("parse base");

    let mk_route = |slot: usize, dst_node: u64, dst_param: u32, amount: f32| ModRouteSpec {
        slot,
        active: true,
        bypass: false,
        bipolar: true,
        stereo: false,
        src_slot: 0,
        dst_node,
        dst_param,
        amount,
        power: 0.0,
        scale: ModScale::Linear,
        min: 0.0,
        max: 20000.0,
        aux_src_slot: None,
        aux_amount: 1.0,
    };

    // Corners: A=(0,0): 200Hz/mode 0, B=(1,0): 1200Hz/mode 1, C=(0,1): 2200Hz/mode 2, D=(1,1): 4200Hz/mode 3.
    project
        .add_preset(ProjectPreset::new_v2(
            "A",
            BTreeMap::from([("/filter/cutoff".to_owned(), 200.0)]),
            BTreeMap::from([("/filter/mode".to_owned(), 0.0)]),
            vec![mk_route(0, 6, 1, 0.2)],
            BTreeMap::new(),
        ))
        .unwrap();
    project
        .add_preset(ProjectPreset::new_v2(
            "B",
            BTreeMap::from([("/filter/cutoff".to_owned(), 1200.0)]),
            BTreeMap::from([("/filter/mode".to_owned(), 1.0)]),
            vec![mk_route(0, 6, 1, 0.6)],
            BTreeMap::new(),
        ))
        .unwrap();
    project
        .add_preset(ProjectPreset::new_v2(
            "C",
            BTreeMap::from([("/filter/cutoff".to_owned(), 2200.0)]),
            BTreeMap::from([("/filter/mode".to_owned(), 2.0)]),
            vec![mk_route(0, 6, 1, 0.4)],
            BTreeMap::new(),
        ))
        .unwrap();
    project
        .add_preset(ProjectPreset::new_v2(
            "D",
            BTreeMap::from([("/filter/cutoff".to_owned(), 4200.0)]),
            BTreeMap::from([("/filter/mode".to_owned(), 3.0)]),
            vec![mk_route(0, 6, 1, 0.8)],
            BTreeMap::new(),
        ))
        .unwrap();

    let with_presets_bytes = project.to_project_json().unwrap();
    let mut proc = project
        .prepare_with_registry(48_000.0, 128, &registry)
        .expect("prepare");
    let project = NativeProject::parse_with_registry(&with_presets_bytes, &registry).unwrap();

    assert!(proc.set_morph_presets_2d(&project, 0, 1, 2, 3));
    proc.set_morph_smoothing_ms(0.0);

    // Bilinear check at (0.5, 0.5): lerp(lerp(200, 1200, 0.5), lerp(2200, 4200, 0.5), 0.5)
    // = lerp(700, 3200, 0.5) = 1950.0.
    assert!(proc.apply_morph_2d(0.5, 0.5));
    assert!((proc.node_parameter_target(6, 1).unwrap() - 1950.0).abs() < 1e-2);
    // Mod depth at (0.5, 0.5): lerp(lerp(0.2, 0.6, 0.5), lerp(0.4, 0.8, 0.5), 0.5) = 0.5.
    assert!((proc.morph_bank().unwrap().mod_routes()[0].last_applied_depth - 0.5).abs() < 1e-4);

    // Bilinear check at (0.25, 0.75):
    // top = 200 + 0.25*(1200-200) = 450; bottom = 2200 + 0.25*(4200-2200) = 2700;
    // val = 450 + 0.75*(2700-450) = 2137.5.
    assert!(proc.apply_morph_2d(0.25, 0.75));
    assert!((proc.node_parameter_target(6, 1).unwrap() - 2137.5).abs() < 1e-2);

    // 2D discrete hysteresis: start at A (0,0) -> mode 0, cross y >= 0.55 -> C (2),
    // cross x >= 0.55 -> D (3), return into deadband (0.5, 0.5) -> holds D (3)!
    assert!(proc.apply_morph_2d(0.0, 0.0));
    assert_eq!(proc.node_parameter_target(6, 0), Some(0.0));
    assert!(proc.apply_morph_2d(0.2, 0.6));
    assert_eq!(proc.node_parameter_target(6, 0), Some(2.0));
    assert!(proc.apply_morph_2d(0.6, 0.6));
    assert_eq!(proc.node_parameter_target(6, 0), Some(3.0));
    assert!(proc.apply_morph_2d(0.5, 0.5));
    assert_eq!(proc.node_parameter_target(6, 0), Some(3.0));

    // Prove ZERO heap allocations during RT 2D morph scrubbing + audio processing!
    proc.set_morph_smoothing_ms(10.0);
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    callback_heap::measure(|| {
        for step in 0..64 {
            let angle = step as f32 * 0.2;
            let x = 0.5 + 0.5 * angle.cos();
            let y = 0.5 + 0.5 * (angle * 1.5).sin();
            assert!(proc.apply_morph_2d(x, y));
            proc.process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut out_l, &mut out_r],
                events: &[],
            })
            .unwrap();
        }
    });
}

fn halton_sites(n: usize) -> Vec<(f32, f32)> {
    // Deterministic Halton(2, 3) layout in [0.05, 0.95]^2 (shared 1:1 with JS parity test).
    fn radical_inverse(mut idx: usize, base: usize) -> f64 {
        let mut f = 1.0;
        let mut r = 0.0;
        let b = base as f64;
        while idx > 0 {
            f /= b;
            r += f * (idx % base) as f64;
            idx /= base;
        }
        r
    }
    (1..=n)
        .map(|k| {
            let x = (0.05 + 0.90 * radical_inverse(k, 2)) as f32;
            let y = (0.05 + 0.90 * radical_inverse(k, 3)) as f32;
            (x, y)
        })
        .collect()
}

#[test]
fn pc065b_voronoi_sibson_exactness_sparsity_c1_smoothness_and_eco_pruning() {
    use manifold_native::{QualityTier, VoronoiField, solve_sibson_weights};

    // 1. N == 1 graceful fallback returns [1.0].
    let single = solve_sibson_weights(&[(0.3, 0.7)], 0.9, 0.1, QualityTier::Studio);
    assert_eq!(single.count, 1);
    assert_eq!(single.weights[0], 1.0);
    assert_eq!(single.active_mask, 1);
    assert_eq!(single.pruned_mask, 0);

    // 2. Across N = 2..=16: exact 1.0 at every site center, sum == 1.0 everywhere.
    for n in [2usize, 3, 5, 8, 12, 16] {
        let coords = halton_sites(n);
        let field = VoronoiField::from_coords(&coords);
        assert_eq!(field.count(), n);

        // Exact 1.0 at every site center.
        for (i, &(sx, sy)) in coords.iter().enumerate() {
            let w = field.evaluate(sx, sy, QualityTier::Studio);
            assert_eq!(w.count, n);
            assert_eq!(w.active_mask, 1u16 << i);
            assert_eq!(w.pruned_mask, 0);
            for (j, &val) in w.as_slice().iter().enumerate() {
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!(
                    (val - expected).abs() < 1e-6,
                    "N={n} center {i} weight[{j}]={val}, expected {expected}"
                );
            }
        }

        // Partition of unity across interior and boundary grid points.
        for gx in 0..=8 {
            for gy in 0..=8 {
                let qx = gx as f32 / 8.0;
                let qy = gy as f32 / 8.0;
                for tier in [QualityTier::Studio, QualityTier::Live, QualityTier::Eco] {
                    let w = field.evaluate(qx, qy, tier);
                    let sum: f32 = w.as_slice().iter().sum();
                    assert!(
                        (sum - 1.0).abs() < 1e-5,
                        "N={n} tier={tier:?} ({qx},{qy}) sum={sum}"
                    );
                    assert_eq!(w.active_mask & w.pruned_mask, 0);
                    if tier == QualityTier::Eco {
                        assert!(
                            w.active_count() <= 2,
                            "Eco must clamp active sites <= 2, got {}",
                            w.active_count()
                        );
                        for &val in w.as_slice() {
                            assert!(val == 0.0 || val >= 0.08 - 1e-6);
                        }
                    }
                }
            }
        }
    }

    // 3. Sparsity on a 4x4 regular grid (16 sites): query in bottom-left quad ONLY touches
    //    local Voronoi neighbors; far top-right sites must have strictly 0.0 weight.
    let mut grid = Vec::with_capacity(16);
    for row in 0..4 {
        for col in 0..4 {
            grid.push((0.125 + col as f32 * 0.25, 0.125 + row as f32 * 0.25));
        }
    }
    let grid_field = VoronoiField::from_coords(&grid);
    let corner_q = grid_field.evaluate(0.25, 0.25, QualityTier::Studio);
    // Immediate 4 neighbors around (0.25, 0.25) are (0,0)=0, (1,0)=1, (0,1)=4, (1,1)=5.
    for (idx, &w) in corner_q.as_slice().iter().enumerate() {
        if matches!(idx, 0 | 1 | 4 | 5) {
            assert!(
                (w - 0.25).abs() < 1e-5,
                "expected 0.25 at neighbor {idx}, got {w}"
            );
        } else {
            assert_eq!(w, 0.0, "non-neighbor site {idx} must be strictly 0.0");
        }
    }
    assert_eq!(
        corner_q.active_mask,
        (1 << 0) | (1 << 1) | (1 << 4) | (1 << 5)
    );

    // 4. C1 smoothness across a Voronoi cell edge (no jumps, continuous first derivative).
    //    Trajectory y = 0.37, x sweeps across bisector x = 0.50 between sites at (0.25,0.37) and (0.75,0.37)
    //    with two flanking sites at (0.5, 0.1) and (0.5, 0.9).
    let edge_field =
        VoronoiField::from_coords(&[(0.25, 0.37), (0.75, 0.37), (0.50, 0.10), (0.50, 0.90)]);
    let steps = 200usize;
    let dx = 0.30 / steps as f32;
    let mut w0_samples = Vec::with_capacity(steps + 1);
    for k in 0..=steps {
        let qx = 0.35 + k as f32 * dx;
        let w = edge_field.evaluate(qx, 0.37, QualityTier::Studio);
        w0_samples.push(w.weights[0]);
    }
    let mut max_first_diff = 0.0f32;
    let mut max_second_diff = 0.0f32;
    for k in 1..w0_samples.len() {
        max_first_diff = max_first_diff.max((w0_samples[k] - w0_samples[k - 1]).abs());
    }
    for k in 1..(w0_samples.len() - 1) {
        let d2 = (w0_samples[k + 1] - 2.0 * w0_samples[k] + w0_samples[k - 1]).abs();
        max_second_diff = max_second_diff.max(d2);
    }
    assert!(
        max_first_diff < 0.01,
        "expected no jump across Voronoi edge, max_first_diff={max_first_diff}"
    );
    assert!(
        max_second_diff < 1e-4,
        "expected C1 continuous derivative across Voronoi edge, max_second_diff={max_second_diff}"
    );

    // 5. Explicit Live (< 0.02) and Eco (top-2 & < 0.08) pruning checks.
    //    Place 5 sites so query has one small tail weight in (0.001, 0.02) and one medium in (0.02, 0.08).
    let prune_field = VoronoiField::from_coords(&[
        (0.20, 0.50), // dominant left
        (0.80, 0.50), // secondary right
        (0.50, 0.10), // medium bottom
        (0.50, 0.90), // medium top
        (0.95, 0.95), // tiny far corner neighbor
    ]);
    // Query near (0.48, 0.52): 4 inner sites active (~0.25..0.30 each) + check far-tail site.
    let q_studio = prune_field.evaluate(0.48, 0.52, QualityTier::Studio);
    let q_eco = prune_field.evaluate(0.48, 0.52, QualityTier::Eco);
    assert!(q_studio.active_count() >= 4);
    assert_eq!(q_eco.active_count(), 2);
    assert_eq!(
        q_eco.pruned_count(),
        q_studio.active_count() - q_eco.active_count()
    );
    let eco_sum: f32 = q_eco.as_slice().iter().sum();
    assert!((eco_sum - 1.0).abs() < 1e-5);

    // Query near (0.28, 0.50) where sites 2 & 3 have tiny tail weights < 0.02 -> Live prunes them!
    let mut found_live_prune = false;
    for step in 0..40 {
        let qx = 0.21 + step as f32 * 0.01;
        let s = prune_field.evaluate(qx, 0.50, QualityTier::Studio);
        let l = prune_field.evaluate(qx, 0.50, QualityTier::Live);
        if s.as_slice().iter().any(|&w| w > 0.0 && w < 0.02) {
            found_live_prune = true;
            assert!(l.pruned_mask != 0, "Live must record pruned_mask");
            for &w in l.as_slice() {
                assert!(w == 0.0 || w >= 0.02 - 1e-6);
            }
            let l_sum: f32 = l.as_slice().iter().sum();
            assert!((l_sum - 1.0).abs() < 1e-5);
            break;
        }
    }
    assert!(
        found_live_prune,
        "expected a query point with tail weight in (0, 0.02) for Live pruning"
    );

    // 6. Cross-language 1:1 parity fixture (exact values matched in web/tests/pc065b-voronoi-morph.test.js).
    let golden: &[(usize, QualityTier, u16, u16, &[f32])] = &[
        (2, QualityTier::Studio, 3, 0, &[0.3540151, 0.6459849]),
        (
            3,
            QualityTier::Studio,
            7,
            0,
            &[0.2327495, 0.6862399, 0.0810106],
        ),
        (3, QualityTier::Eco, 3, 4, &[0.2532668, 0.7467332, 0.0]),
        (
            5,
            QualityTier::Studio,
            27,
            0,
            &[0.2207105, 0.4805142, 0.0, 0.0122145, 0.2865608],
        ),
        (
            5,
            QualityTier::Live,
            19,
            8,
            &[0.2234397, 0.4864561, 0.0, 0.0, 0.2901043],
        ),
        (
            5,
            QualityTier::Eco,
            18,
            9,
            &[0.0, 0.626424, 0.0, 0.0, 0.373576],
        ),
        (
            8,
            QualityTier::Studio,
            91,
            0,
            &[
                0.2206617, 0.4805726, 0.0, 0.012216, 0.2864835, 0.0, 0.0000661, 0.0,
            ],
        ),
        (
            8,
            QualityTier::Live,
            19,
            72,
            &[0.2234056, 0.4865485, 0.0, 0.0, 0.2900459, 0.0, 0.0, 0.0],
        ),
        (
            8,
            QualityTier::Eco,
            18,
            73,
            &[0.0, 0.6265155, 0.0, 0.0, 0.3734845, 0.0, 0.0, 0.0],
        ),
        (
            12,
            QualityTier::Studio,
            595,
            0,
            &[
                0.1592306, 0.4451077, 0.0, 0.0, 0.3089103, 0.0, 0.0000713, 0.0, 0.0, 0.08668, 0.0,
                0.0,
            ],
        ),
        (
            12,
            QualityTier::Live,
            531,
            64,
            &[
                0.159242, 0.4451395, 0.0, 0.0, 0.3089323, 0.0, 0.0, 0.0, 0.0, 0.0866862, 0.0, 0.0,
            ],
        ),
        (
            12,
            QualityTier::Eco,
            18,
            577,
            &[
                0.0, 0.5903145, 0.0, 0.0, 0.4096855, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
            ],
        ),
        (
            16,
            QualityTier::Studio,
            12819,
            0,
            &[
                0.0928165, 0.3504044, 0.0, 0.0, 0.0928852, 0.0, 0.0, 0.0, 0.0, 0.1163312, 0.0, 0.0,
                0.1225452, 0.2250174, 0.0, 0.0,
            ],
        ),
        (
            16,
            QualityTier::Eco,
            8194,
            4625,
            &[
                0.0, 0.6089523, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3910477,
                0.0, 0.0,
            ],
        ),
    ];
    for &(n, tier, exp_active, exp_pruned, exp_weights) in golden {
        let sites = halton_sites(n);
        let got = solve_sibson_weights(&sites, 0.42, 0.61, tier);
        assert_eq!(got.count, n);
        assert_eq!(
            got.active_mask, exp_active,
            "N={n} tier={tier:?} active_mask mismatch"
        );
        assert_eq!(
            got.pruned_mask, exp_pruned,
            "N={n} tier={tier:?} pruned_mask mismatch"
        );
        for (i, (&actual, &expected)) in got.as_slice().iter().zip(exp_weights.iter()).enumerate() {
            assert!(
                (actual - expected).abs() < 1e-6,
                "N={n} tier={tier:?} w[{i}]={actual}, expected {expected}"
            );
        }
    }
}

#[test]
fn pc065b_native_processor_voronoi_morph_live_sites_eco_smoothing_hysteresis_and_zero_rt_allocs() {
    use manifold_native::project::MorphSiteLayout;
    use manifold_native::{MorphMode, MorphSnapshot, QualityMode, VoronoiSiteSnapshot};

    let registry = official_registry();
    let bytes = serde_json::to_vec(&synth_project_json()).expect("serialize base");
    let mut project = NativeProject::parse_with_registry(&bytes, &registry).expect("parse base");

    let mk_route = |slot: usize, amount: f32| ModRouteSpec {
        slot,
        active: true,
        bypass: false,
        bipolar: true,
        stereo: false,
        src_slot: 0,
        dst_node: 6,
        dst_param: 1,
        amount,
        power: 0.0,
        scale: ModScale::Linear,
        min: 20.0,
        max: 20000.0,
        aux_src_slot: None,
        aux_amount: 1.0,
    };

    let site_specs = [
        ("warm", 0.20f32, 0.20f32, 300.0, 0.20, 0.0, 0.10),
        ("bright", 0.80, 0.20, 3300.0, 0.40, 1.0, 0.50),
        ("glass", 0.20, 0.80, 1300.0, 0.70, 2.0, 0.30),
        ("acid", 0.80, 0.80, 5300.0, 0.90, 3.0, 0.90),
    ];

    let mut layout = Vec::new();
    for &(name, x, y, cutoff, gain, mode, mod_amt) in &site_specs {
        let preset = ProjectPreset::new_v2(
            name,
            BTreeMap::from([
                ("/filter/cutoff".to_owned(), cutoff),
                ("/out/gain".to_owned(), gain),
            ]),
            BTreeMap::from([("/filter/mode".to_owned(), mode)]),
            vec![mk_route(0, mod_amt)],
            BTreeMap::new(),
        );
        project.add_preset(preset).unwrap();
        layout.push(MorphSiteLayout::new(name, x, y, name));
    }

    // Persist document-level morphSites AND preset-level morphSites and verify JSON round-trip.
    project.set_morph_sites(layout.clone()).unwrap();
    let layout_preset = ProjectPreset::new_v2(
        "Voronoi Scene",
        BTreeMap::from([("/filter/cutoff".to_owned(), 1000.0)]),
        BTreeMap::new(),
        Vec::new(),
        BTreeMap::new(),
    )
    .with_morph_sites(layout.clone());
    project.add_preset(layout_preset).unwrap();

    let serialized = project
        .to_project_json()
        .expect("serialize morphSites project");
    let raw_json: serde_json::Value = serde_json::from_slice(&serialized).unwrap();
    assert_eq!(raw_json["morphSites"].as_array().unwrap().len(), 4);
    assert_eq!(raw_json["morphSites"][0]["presetName"], "warm");

    let reloaded =
        NativeProject::parse_with_registry(&serialized, &registry).expect("reparse morphSites");
    assert_eq!(reloaded.morph_sites(), layout.as_slice());
    assert_eq!(reloaded.presets()[4].morph_sites, layout);

    let mut prepared = reloaded
        .prepare_with_state_and_registry(48_000.0, 128, &registry)
        .expect("prepare");
    assert_eq!(prepared.morph_sites(), layout);

    let reloaded =
        NativeProject::parse_with_registry(&serialized, &registry).expect("reparse for morph");
    let proc = &mut prepared.processor;
    assert!(proc.set_morph_voronoi_from_project(&reloaded));
    assert_eq!(proc.morph_bank().unwrap().mode(), MorphMode::Voronoi);
    assert_eq!(proc.morph_bank().unwrap().site_count(), 4);

    // 1. Exact site centers and midpoint interpolation (Studio tier, unsmoothed).
    proc.set_quality_mode(QualityMode::Studio);
    proc.set_morph_smoothing_ms(0.0);
    assert!(proc.apply_morph_voronoi(0.20, 0.20));
    assert!((proc.node_parameter_target(6, 1).unwrap() - 300.0).abs() < 1e-2);
    assert_eq!(proc.node_parameter_target(6, 0), Some(0.0));
    assert_eq!(proc.morph_site_weights().active_mask, 1 << 0);

    // Center (0.5, 0.5) has equal 0.25 weights across all 4 symmetric sites.
    assert!(proc.apply_morph_voronoi(0.50, 0.50));
    let center_w = proc.morph_site_weights();
    assert_eq!(center_w.active_count(), 4);
    assert_eq!(center_w.pruned_mask, 0);
    let expected_cutoff = 0.25 * (300.0 + 3300.0 + 1300.0 + 5300.0); // 2550.0
    assert!((proc.node_parameter_target(6, 1).unwrap() - expected_cutoff).abs() < 1e-1);
    let expected_mod = 0.25 * (0.10 + 0.50 + 0.30 + 0.90); // 0.45
    assert!(
        (proc.morph_bank().unwrap().mod_routes()[0].last_applied_depth - expected_mod).abs() < 1e-4
    );

    // 2. Discrete hysteresis: latched at 0.0 from (0.2, 0.2); at (0.5, 0.5) max weight is 0.25 < 0.55 so stays 0.0!
    assert_eq!(proc.node_parameter_target(6, 0), Some(0.0));
    // Move to site "acid" (0.8, 0.8) -> weight 1.0 >= 0.55 -> switches to 3.0!
    assert!(proc.apply_morph_voronoi(0.80, 0.80));
    assert_eq!(proc.node_parameter_target(6, 0), Some(3.0));
    // Move back to center (0.5, 0.5) -> stays latched at 3.0!
    assert!(proc.apply_morph_voronoi(0.50, 0.50));
    assert_eq!(proc.node_parameter_target(6, 0), Some(3.0));

    // 3. Morph-Aware Eco pruning with smooth weight transition on Studio -> Eco switch!
    //    Start settled in Studio at (0.48, 0.49) where all 4 sites are active.
    assert!(proc.snap_morph_voronoi(0.48, 0.49));
    let studio_w = proc.morph_site_weights();
    assert_eq!(studio_w.active_count(), 4);

    proc.set_morph_smoothing_ms(20.0);
    proc.set_quality_mode(QualityMode::Eco);
    assert!(proc.apply_morph_voronoi(0.48, 0.49));
    let after_one_block = proc.morph_site_weights();
    // Pruned sites must ramp smoothly (NOT jump straight to 0 in 1 block)!
    assert!(
        after_one_block.active_count() > 2,
        "expected smooth weight ramp on Studio -> Eco switch, got active_count={}",
        after_one_block.active_count()
    );
    // Run enough blocks for exponential decay to converge cleanly to exact 0.0.
    for _ in 0..120 {
        assert!(proc.apply_morph_voronoi(0.48, 0.49));
    }
    let settled_eco = proc.morph_site_weights();
    assert_eq!(settled_eco.active_count(), 2);
    assert_eq!(settled_eco.pruned_count(), 2);
    let eco_sum: f32 = settled_eco.as_slice().iter().sum();
    assert!((eco_sum - 1.0).abs() < 1e-5);

    // 4. Live addSite, in-place moveSite, and removeSite.
    proc.set_quality_mode(QualityMode::Studio);
    proc.set_morph_smoothing_ms(0.0);
    let center_snap = MorphSnapshot::from_control_values(
        BTreeMap::from([("/filter/cutoff".to_owned(), 7777.0)]),
        vec![mk_route(0, 0.75)],
    );
    assert!(proc.add_morph_voronoi_site(
        VoronoiSiteSnapshot::new("center", 0.50, 0.50, center_snap),
        reloaded.parameter_endpoints(),
    ));
    assert_eq!(proc.morph_bank().unwrap().site_count(), 5);
    assert!(proc.apply_morph_voronoi(0.50, 0.50));
    assert!((proc.node_parameter_target(6, 1).unwrap() - 7777.0).abs() < 1e-1);

    // Move "center" in place to (0.35, 0.35) -> (0.35, 0.35) now snaps to 7777 Hz!
    assert!(proc.move_morph_voronoi_site("center", 0.35, 0.35));
    assert!(proc.apply_morph_voronoi(0.35, 0.35));
    assert!((proc.node_parameter_target(6, 1).unwrap() - 7777.0).abs() < 1e-1);

    // Remove "center" -> back to 4 sites and (0.5, 0.5) returns to 2550 Hz.
    assert!(proc.remove_morph_voronoi_site("center", reloaded.parameter_endpoints()));
    assert_eq!(proc.morph_bank().unwrap().site_count(), 4);
    assert!(proc.apply_morph_voronoi(0.50, 0.50));
    assert!((proc.node_parameter_target(6, 1).unwrap() - expected_cutoff).abs() < 1e-1);

    // 5. Prove ZERO heap allocations and ZERO deallocations during RT Voronoi morph,
    //    in-place site move, quality-tier switching, and audio processing!
    proc.set_morph_smoothing_ms(12.0);
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    callback_heap::measure(|| {
        for step in 0..96 {
            let mode = match step % 3 {
                0 => QualityMode::Studio,
                1 => QualityMode::Live,
                _ => QualityMode::Eco,
            };
            proc.set_quality_mode(mode);
            if step == 32 {
                assert!(proc.move_morph_voronoi_site("bright", 0.75, 0.25));
            }
            let angle = step as f32 * 0.17;
            let x = 0.5 + 0.45 * angle.cos();
            let y = 0.5 + 0.45 * (angle * 1.3).sin();
            assert!(proc.apply_morph_voronoi(x, y));
            let w = proc.morph_site_weights();
            assert_eq!(w.count, 4);
            proc.process(AudioBlock {
                main: None,
                sidechain: None,
                output: [&mut out_l, &mut out_r],
                events: &[],
            })
            .unwrap();
        }
    });
}
