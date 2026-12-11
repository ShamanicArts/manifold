use manifold_native::{AudioBlock, InputBus, OutputBus};
use manifold_project_js::native_host::{NativeScriptAudio, prepare_native_script};
use manifold_project_js::package::ProjectPackage;
use serde_json::json;

const SCRIPT: &str = include_str!("../../../projects/standalone-filter/live-controller.bundle.js");
// The filter is a Device effect: its audio arrives on its declared input bus.
fn block(audio: &mut NativeScriptAudio) -> f32 {
    let input = [0.25; 128];
    let mut left = [0.; 128];
    let mut right = [0.; 128];
    if audio.io_layout().is_some() {
        let inputs = [input.as_slice(), input.as_slice()];
        let mut outputs = [left.as_mut_slice(), right.as_mut_slice()];
        audio
            .process_io(&[InputBus { channels: &inputs }], &mut [OutputBus { channels: &mut outputs }], 128, &[])
            .unwrap();
    } else {
        audio
            .process(AudioBlock {
                main: Some([&input, &input]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
    }
    assert!(left.iter().all(|sample| sample.is_finite()));
    left[127]
}
fn render(audio: &mut NativeScriptAudio) {
    block(audio);
}
const PROCESSORS: &str = "/device/standalone-filter/processors/";
fn node_id(control: &mut manifold_project_js::native_host::NativeScriptControl, key: &str) -> serde_json::Value {
    let state = control.presentation().unwrap();
    state["graph"]["instances"].as_array().unwrap().iter()
        .find(|node| node["path"] == format!("{PROCESSORS}{key}")).unwrap()["nodeId"].clone()
}
fn graph_edit(control: &mut manifold_project_js::native_host::NativeScriptControl,
    audio: &mut NativeScriptAudio, mut command: serde_json::Value) {
    let revision = control.presentation().unwrap()["revision"].as_u64().unwrap();
    command["expectedRevision"] = revision.into();
    control.begin_call("request", &[command]).unwrap();
    render(audio);
    control.poll().unwrap().unwrap();
}

#[test]
fn native_package_load_publishes_into_existing_audio_host_and_retains_controller() {
    let (mut control, mut audio) = prepare_native_script(SCRIPT, None, 48000., 128).unwrap();
    render(&mut audio);
    let package = ProjectPackage::parse(include_bytes!(
        "../../../web/public/packages/primitives/svf.manifold.json"
    ))
    .unwrap();
    let before = control.current_project().to_vec();
    control
        .begin_load_script(&package.bundle, package.state())
        .unwrap();
    assert_eq!(control.current_project(), before);
    assert!(
        control
            .begin_load_script(&package.bundle, package.state())
            .is_err()
    );
    render(&mut audio);
    control.poll().unwrap().unwrap();
    let opened = control.presentation().unwrap();
    assert!(
        opened["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["path"] == "/cutoff")
    );
    control.begin_call("request", &[json!({"operation":"parameter.batch","edits":[{"path":"/cutoff","value":750},{"path":"/resonance","value":0.4}],"expectedRevision":opened["revision"]})]).unwrap();
    render(&mut audio);
    control.poll().unwrap().unwrap();
    let saved = package
        .save_with_state(control.save_project().unwrap())
        .unwrap();
    let reopened = ProjectPackage::parse(&saved).unwrap();
    assert_eq!(reopened.bundle_sha256, package.bundle_sha256);
    let (mut recalled, mut recalled_audio) = reopened.prepare_native(48000., 128).unwrap();
    render(&mut recalled_audio);
    let state = recalled.presentation().unwrap();
    assert_eq!(state["source"], opened["source"]);
    assert_eq!(
        state["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["path"] == "/cutoff")
            .unwrap()["value"],
        750
    );
    let accepted = control.current_project().to_vec();
    assert!(
        control
            .begin_load_script("return ???", package.state())
            .is_err()
    );
    assert_eq!(control.current_project(), accepted);
    render(&mut audio);
}

#[test]
fn native_creator_publishes_source_and_recalls_ui_from_same_project() {
    let (mut control, mut audio) = prepare_native_script(SCRIPT, None, 48000., 128).unwrap();
    render(&mut audio);
    let state = control.presentation().unwrap();
    control
        .begin_set_path("/resonance", 0.4)
        .unwrap();
    render(&mut audio);
    control.poll().unwrap().unwrap();
    let source = state["source"].as_str().unwrap().replace("3200", "1200");
    control.begin_call("request", &[json!({"operation":"source.apply","source":source,"expectedRevision":0,"origin":"agent"})]).unwrap();
    render(&mut audio);
    control.poll().unwrap().unwrap();
    // Moving resonance was performance; the source edit is the first revision.
    assert_eq!(control.presentation().unwrap()["revision"], 1);
    let saved = control.save_project().unwrap().to_vec();
    let (mut reopened, mut audio) =
        prepare_native_script(SCRIPT, Some(&saved), 48000., 128).unwrap();
    render(&mut audio);
    let state = reopened.presentation().unwrap();
    assert_eq!(state["source"], source);
    let value = |path: &str| state["parameters"].as_array().unwrap().iter()
        .find(|p| p["path"] == path).unwrap()["value"].as_f64().unwrap();
    assert_eq!(value("/cutoff"), 1200.);
    assert!((value("/resonance") - 0.4).abs() < 1e-6);
    assert!(
        reopened
            .begin_call(
                "request",
                &[json!({"operation":"source.apply","source":"return ???"})]
            )
            .is_err()
    );
    render(&mut audio);
    assert_eq!(reopened.presentation().unwrap()["source"], source);
}

#[test]
fn native_creator_edits_the_same_studio_graph_and_changes_real_audio() {
    let (mut control, mut audio) = prepare_native_script(SCRIPT, None, 48000., 128).unwrap();
    let level = |audio: &mut NativeScriptAudio| (0..48).map(|_| block(audio)).last().unwrap();
    let base = level(&mut audio);
    let boost = format!("{PROCESSORS}boost");
    graph_edit(&mut control,&mut audio,json!({"operation":"graph.add","type":"fixed-gain","path":boost}));
    graph_edit(&mut control,&mut audio,json!({"operation":"graph.connect","from":format!("{PROCESSORS}filter"),"output":"out",
        "to":boost,"input":"audio"}));
    graph_edit(&mut control,&mut audio,json!({"operation":"graph.connect","from":boost,"output":"out",
        "to":"/@outputs/audio","input":"audio"}));
    let loud = level(&mut audio);
    assert!(loud.abs() > base.abs() * 2.5, "inserted Rust gain must change native audio: {base} -> {loud}");
    let id = node_id(&mut control, "boost");
    graph_edit(&mut control,&mut audio,json!({"operation":"graph.remove","id":id}));
    // Removing a processor removes its wires: nothing feeds the output until it is rewired.
    assert_eq!(level(&mut audio), 0.);
    graph_edit(&mut control,&mut audio,json!({"operation":"graph.connect","from":format!("{PROCESSORS}filter"),"output":"out",
        "to":"/@outputs/audio","input":"audio"}));
    let restored = level(&mut audio);
    assert!((restored-base).abs() < 0.08, "rewiring the filter restores the original sound: {base} -> {restored}");
    let state = control.presentation().unwrap();
    assert!(!state["source"].as_str().unwrap().contains("boost"));
    let saved = control.save_project().unwrap();
    let (mut reopened, mut reopened_audio) = prepare_native_script(SCRIPT, Some(&saved), 48000., 128).unwrap();
    assert!(!reopened.presentation().unwrap()["graph"]["signal"]["nodes"].as_array().unwrap().iter().any(|n| n["type"] == "fixed-gain"));
    assert!((level(&mut reopened_audio)-base).abs() < 0.08);
}

#[test]
fn native_creator_exposes_a_new_node_in_the_shared_inspector() {
    let (mut control, mut audio) = prepare_native_script(SCRIPT, None, 48000., 128).unwrap();
    graph_edit(&mut control,&mut audio,json!({"operation":"graph.add","type":"gain","path":format!("{PROCESSORS}added")}));
    graph_edit(&mut control,&mut audio,json!({"operation":"parameter.expose","definition":{
        "instance":format!("{PROCESSORS}added"),"parameter":"level","path":"/added-gain",
        "label":"Added gain","min":0,"max":2,"default":0.7}}));
    let presentation = control.presentation().unwrap();
    assert!(presentation["components"].as_array().unwrap().iter()
        .any(|item| item["path"] == "/added-gain"));
    assert!(presentation["parameters"].as_array().unwrap().iter()
        .any(|item| item["path"] == "/added-gain"));
}
