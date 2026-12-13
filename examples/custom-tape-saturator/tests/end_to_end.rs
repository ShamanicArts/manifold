//! The saturator through the real native host: project JSON, preparation,
//! automation, metering, and saved-state round trips.

use std::sync::Arc;

use custom_tape_saturator::{
    BIAS, DRIVE, METER_PEAK, METER_SATURATION, MIX, TYPE_ID, TapeSaturatorFactory, WARMTH,
};
use manifold_core::custom_node::{CustomNodeFactory, CustomNodeSpec, NodeRegistry};
use manifold_core::parameter_catalog::workspace_parameters;
use manifold_native::author::{GraphWorkspace, InputSource};
use manifold_native::parameters::{TimedAutomation, graph_parameter_id};
use manifold_native::project::{NativeProject, ProjectError};
use manifold_native::{AudioBlock, NativeProcessor};
use serde_json::{Value, json};

const RATE: f32 = 48_000.0;
const BLOCK: usize = 256;
const SATURATOR: u32 = 2;

fn registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    custom_tape_saturator::register(&mut registry).unwrap();
    Arc::new(registry)
}

/// Input → tape saturator → stereo delay → output, as a portable document.
/// The saturator lists only `mix`; `config` and its spec supply the rest.
/// The built-in delay lists its full catalog, as every authoring tool does.
fn delay_project() -> Value {
    let mut parameters = vec![json!({"nodeId": SATURATOR, "id": MIX, "value": 0.8})];
    parameters.extend(
        workspace_parameters("stereo-delay")
            .iter()
            .map(|p| json!({"nodeId": 4, "id": p.id, "value": p.default})),
    );
    json!({
        "format": "manifold.project",
        "schemaVersion": 1,
        "projectId": "manifold.graph-workspace",
        "signal": {
            "inputs": 2,
            "outputs": 2,
            "inputSource": "external",
            "nodes": [
                {"id": 1, "type": "input.raw"},
                {"id": 2, "type": TYPE_ID, "config": {"drive": 2.8, "warmth": 0.65}},
                {"id": 3, "type": "output"},
                {"id": 4, "type": "stereo-delay", "a": 250, "b": 375}
            ],
            "connections": [
                {"from": 1, "to": 2, "inputPort": 0},
                {"from": 2, "to": 4, "inputPort": 0},
                {"from": 4, "to": 3, "inputPort": 0}
            ],
            "initialParameters": parameters
        }
    })
}

fn bytes(document: &Value) -> Vec<u8> {
    serde_json::to_vec(document).unwrap()
}

fn sine(frequency: f32, amplitude: f32, start: usize, frames: usize) -> Vec<f32> {
    (start..start + frames)
        .map(|n| amplitude * (std::f32::consts::TAU * frequency * n as f32 / RATE).sin())
        .collect()
}

/// Render `blocks` of a stereo sine through `processor`, returning the left output.
fn render(processor: &mut NativeProcessor, frequency: f32, amplitude: f32, blocks: usize) -> Vec<f32> {
    let mut rendered = Vec::with_capacity(blocks * BLOCK);
    for block in 0..blocks {
        let input = sine(frequency, amplitude, block * BLOCK, BLOCK);
        let (mut left, mut right) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
        processor
            .process(AudioBlock {
                main: Some([&input, &input]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        rendered.extend_from_slice(&left);
    }
    rendered
}

/// Goertzel magnitude of one frequency over whole cycles of `signal`.
fn magnitude(signal: &[f32], frequency: f32) -> f32 {
    let omega = std::f32::consts::TAU * frequency / RATE;
    let coefficient = 2.0 * omega.cos();
    let (mut previous, mut before) = (0.0f32, 0.0f32);
    for &sample in signal {
        let current = sample + coefficient * previous - before;
        before = previous;
        previous = current;
    }
    (previous * previous + before * before - coefficient * previous * before).sqrt()
        / signal.len() as f32
}

/// Harmonic distortion of a 750 Hz tone (64 samples/cycle, so 4800 frames hold whole cycles).
struct Harmonics {
    fundamental: f32,
    even: f32,
    total: f32,
}

fn harmonics(signal: &[f32]) -> Harmonics {
    let tail = &signal[signal.len() - 4_800..];
    let fundamental = magnitude(tail, 750.0);
    let level = |k: u32| magnitude(tail, 750.0 * k as f32);
    let even = (level(2).powi(2) + level(4).powi(2)).sqrt() / fundamental;
    let total = (2..=7).map(|k| level(k).powi(2)).sum::<f32>().sqrt() / fundamental;
    Harmonics { fundamental, even, total }
}

/// Input → saturator → output with the given parameter values, prepared natively.
fn saturator_only(parameters: &[(u32, f64)]) -> NativeProcessor {
    let mut graph = GraphWorkspace::with_registry(registry());
    graph.set_input_source(InputSource::External);
    graph.add(SATURATOR, TYPE_ID).unwrap();
    graph.connect(1, "out", SATURATOR, "in").unwrap();
    graph.connect(SATURATOR, "out", 3, "in").unwrap();
    for &(id, value) in parameters {
        graph.set_parameter(SATURATOR, id, value).unwrap();
    }
    NativeProject::parse_with_registry(&graph.to_project_json().unwrap(), graph.registry())
        .unwrap()
        .prepare(RATE, BLOCK)
        .unwrap()
}

#[test]
fn checked_in_spec_matches_the_factory() {
    let file: Value = serde_json::from_str(include_str!("../spec.json")).unwrap();
    let spec = CustomNodeSpec::from_json(&file).unwrap();
    let factory = TapeSaturatorFactory::new();
    assert_eq!(&spec, factory.spec());
    assert_eq!(spec.to_json(), factory.spec().to_json());
}

#[test]
fn project_with_saturator_and_stereo_delay_parses_prepares_and_exposes_host_parameters() {
    let registry = registry();
    let project = NativeProject::parse_with_registry(&bytes(&delay_project()), &registry).unwrap();
    // Every declared control is a host parameter; config seeds the unlisted ones.
    let mut saturator: Vec<_> = project
        .host_parameters()
        .iter()
        .filter(|p| p.node == u64::from(SATURATOR))
        .map(|p| (p.local_id, p.min, p.max, p.initial))
        .collect();
    saturator.sort_by_key(|entry| entry.0);
    assert_eq!(
        saturator,
        vec![
            (DRIVE, 0.5, 12.0, 2.8),
            (BIAS, -0.5, 0.5, 0.0),
            (WARMTH, 0.0, 1.0, 0.65),
            (MIX, 0.0, 1.0, 0.8),
        ]
    );
    for parameter in project.host_parameters() {
        assert!(project.host_bindings().iter().any(|b| b.graph_parameter == parameter.id));
    }
    let mut prepared = project.prepare_with_state(RATE, BLOCK).unwrap();
    let output = render(&mut prepared.processor, 750.0, 0.5, 120);
    // The 250 ms delay passes the saturated tone through.
    assert!(output[12_000..].iter().any(|s| s.abs() > 0.1));
}

#[test]
fn projects_reject_unregistered_types_and_mismatched_embedded_specs() {
    assert_eq!(
        NativeProject::parse(&bytes(&delay_project())).err(),
        Some(ProjectError::UnsupportedNode(TYPE_ID.into()))
    );
    let mut embedded = delay_project();
    embedded["signal"]["nodes"][1]["customSpec"] = TapeSaturatorFactory::new().spec().to_json();
    assert!(NativeProject::parse_with_registry(&bytes(&embedded), &registry()).is_ok());
    embedded["signal"]["nodes"][1]["customSpec"]["inputs"][0]["name"] = json!("sidechain");
    assert!(NativeProject::parse_with_registry(&bytes(&embedded), &registry()).is_err());
    // The factory owns its config vocabulary and refuses unknown keys at prepare.
    let mut unknown = delay_project();
    unknown["signal"]["nodes"][1]["config"] = json!({"flux": 1.0});
    let parsed = NativeProject::parse_with_registry(&bytes(&unknown), &registry()).unwrap();
    assert!(parsed.prepare(RATE, BLOCK).is_err());
    let mut parameter = delay_project();
    parameter["signal"]["initialParameters"] = json!([{"nodeId": 2, "id": DRIVE, "value": 40.0}]);
    assert!(NativeProject::parse_with_registry(&bytes(&parameter), &registry()).is_err());
}

#[test]
fn saturation_adds_harmonics_that_track_drive_bias_and_mix() {
    let clean_input = sine(750.0, 0.5, 0, 48 * BLOCK);
    let dry_reference = harmonics(&clean_input);
    let gentle = harmonics(&render(&mut saturator_only(&[(DRIVE, 1.0), (WARMTH, 0.0)]), 750.0, 0.5, 48));
    let hot = harmonics(&render(&mut saturator_only(&[(DRIVE, 10.0), (WARMTH, 0.0)]), 750.0, 0.5, 48));
    let biased = harmonics(&render(
        &mut saturator_only(&[(DRIVE, 10.0), (BIAS, 0.4), (WARMTH, 0.0)]),
        750.0,
        0.5,
        48,
    ));
    let half = harmonics(&render(
        &mut saturator_only(&[(DRIVE, 10.0), (WARMTH, 0.0), (MIX, 0.5)]),
        750.0,
        0.5,
        48,
    ));
    assert!(dry_reference.total < 1.0e-3);
    assert!(gentle.total > 0.005, "gentle drive {}", gentle.total);
    assert!(hot.total > 0.15, "hot drive {}", hot.total);
    assert!(hot.total > 5.0 * gentle.total);
    // Symmetric curve: odd harmonics only. Bias adds the even ones.
    assert!(hot.even < 0.01, "symmetric even {}", hot.even);
    assert!(biased.even > 0.05, "biased even {}", biased.even);
    assert!(half.total > gentle.total && half.total < hot.total);
    assert!(hot.fundamental > 0.1);

    // Mix 0 is the untouched dry signal.
    let mut dry = saturator_only(&[(DRIVE, 12.0), (MIX, 0.0)]);
    let output = render(&mut dry, 750.0, 0.5, 8);
    let input = sine(750.0, 0.5, 0, 8 * BLOCK);
    let error = output.iter().zip(&input).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(error < 1.0e-6, "dry error {error}");
}

#[test]
fn warmth_rolls_off_the_upper_harmonics() {
    let open = render(&mut saturator_only(&[(DRIVE, 10.0), (WARMTH, 0.0)]), 750.0, 0.5, 48);
    let warm = render(&mut saturator_only(&[(DRIVE, 10.0), (WARMTH, 1.0)]), 750.0, 0.5, 48);
    let ratio = |signal: &[f32]| {
        let tail = &signal[signal.len() - 4_800..];
        magnitude(tail, 750.0 * 7.0) / magnitude(tail, 750.0)
    };
    assert!(ratio(&warm) < 0.25 * ratio(&open));
}

#[test]
fn host_automation_drives_the_node_and_meters_report_it() {
    let project = NativeProject::parse_with_registry(&bytes(&delay_project()), &registry()).unwrap();
    let mut prepared = project.prepare_with_state(RATE, BLOCK).unwrap();
    let processor = &mut prepared.processor;
    render(processor, 750.0, 0.5, 4);
    let mild = processor.node_meter(SATURATOR.into(), METER_SATURATION).unwrap();
    assert!(processor.node_meter(SATURATOR.into(), METER_PEAK).unwrap() > 0.1);

    // Full-scale drive automation at an exact block offset.
    let input = sine(750.0, 0.5, 0, BLOCK);
    let (mut left, mut right) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
    processor
        .process_automated(
            AudioBlock {
                main: Some([&input, &input]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            },
            &[TimedAutomation { offset: 64, id: graph_parameter_id(SATURATOR, DRIVE), normalized: 1.0 }],
        )
        .unwrap();
    let drive = processor
        .host_parameters()
        .iter()
        .position(|p| p.id == graph_parameter_id(SATURATOR, DRIVE))
        .unwrap();
    assert_eq!(processor.current_parameter_values()[drive], 12.0);
    render(processor, 750.0, 0.5, 4);
    let hot = processor.node_meter(SATURATOR.into(), METER_SATURATION).unwrap();
    assert!(hot > mild + 0.3, "saturation meter {mild} -> {hot}");

    assert!(processor.set_parameter(SATURATOR.into(), BIAS, 0.25));
    assert!(!processor.set_parameter(SATURATOR.into(), BIAS, 0.75));
}

#[test]
fn saved_state_round_trips_custom_parameters_and_config() {
    let registry = registry();
    let project = NativeProject::parse_with_registry(&bytes(&delay_project()), &registry).unwrap();
    let mut prepared = project.prepare_with_state(RATE, BLOCK).unwrap();
    assert!(prepared.processor.set_parameter(SATURATOR.into(), DRIVE, 9.5));
    assert!(prepared.processor.set_parameter(SATURATOR.into(), BIAS, -0.2));
    render(&mut prepared.processor, 750.0, 0.5, 2);
    let saved = prepared.save_state().unwrap();

    let document: Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(document["signal"]["nodes"][1]["config"], json!({"drive": 2.8, "warmth": 0.65}));
    let reopened = NativeProject::parse_with_registry(&saved, &registry).unwrap();
    let value = |id| {
        reopened
            .host_parameters()
            .iter()
            .find(|p| p.node == u64::from(SATURATOR) && p.local_id == id)
            .unwrap()
            .initial
    };
    assert_eq!((value(DRIVE), value(BIAS), value(WARMTH), value(MIX)), (9.5, -0.2, 0.65, 0.8));

    // Saving the reopened project changes nothing, and the Rust author reads it back.
    let mut again = reopened.prepare_with_state(RATE, BLOCK).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&again.save_state().unwrap()).unwrap(), document);
    let authored = GraphWorkspace::from_project_json_with_registry(&saved, registry).unwrap();
    assert_eq!(authored.find(SATURATOR), Some(TYPE_ID));
}

#[test]
fn rust_authoring_configures_custom_nodes_by_type_and_port_name() {
    let mut graph = GraphWorkspace::with_registry(registry());
    graph.set_input_source(InputSource::External);
    graph.add_with_config(SATURATOR, TYPE_ID, &[("drive", 6.0)]).unwrap();
    graph.add(4, "stereo-delay").unwrap();
    graph.connect(1, "out", SATURATOR, "in").unwrap();
    graph.connect(SATURATOR, "out", 4, "audio").unwrap();
    graph.connect(4, "out", 3, "in").unwrap();
    graph.set_parameter(SATURATOR, WARMTH, 0.9).unwrap();
    assert!(graph.set_parameter(SATURATOR, WARMTH, 1.5).is_err());
    assert!(graph.connect(SATURATOR, "missing", 4, "audio").is_err());

    let document: Value = serde_json::from_slice(&graph.to_project_json().unwrap()).unwrap();
    assert_eq!(document["signal"]["nodes"][1], json!({"id": 2, "type": TYPE_ID, "config": {"drive": 6.0}}));
    let parameters = document["signal"]["initialParameters"].as_array().unwrap();
    let value = |id: u32| {
        parameters
            .iter()
            .find(|p| p["nodeId"] == SATURATOR && p["id"] == id)
            .unwrap()["value"]
            .as_f64()
            .unwrap()
    };
    assert_eq!((value(DRIVE), value(WARMTH)), (6.0, 0.9));
    assert!(GraphWorkspace::with_registry(Arc::new(NodeRegistry::new())).add(SATURATOR, TYPE_ID).is_err());
}
