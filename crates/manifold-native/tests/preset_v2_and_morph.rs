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
