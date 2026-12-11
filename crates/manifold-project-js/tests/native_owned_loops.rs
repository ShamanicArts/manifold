use manifold_native::{OutputBus, project::NativeProject};
use manifold_project_js::{native_host::{NativeHostError, NativeScriptAudio, NativeScriptControl}, package::ProjectPackage};

use serde_json::{Value, json};
mod callback_heap {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../manifold-native/tests/support/callback_heap.rs"
    ));
}
#[allow(dead_code)]
mod evidence {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../manifold-native/tests/support/loop_publication.rs"
    ));
}

// The library's Loop capture Device: a chopped tone into one loop-capture node.
const PACKAGE: &[u8] = include_bytes!("../../../web/public/packages/primitives/loop-capture.manifold.json");

fn render(audio: &mut NativeScriptAudio) -> [[f32; 128]; 2] {
    let mut output = [[0.; 128]; 2];
    let [left, right] = &mut output;
    let mut channels = [left.as_mut_slice(), right.as_mut_slice()];
    audio.process_io(&[], &mut [OutputBus { channels: &mut channels }], 128, &[]).unwrap();
    output
}
fn reference(runtime: &mut manifold_native::project::PreparedNativeProject) -> [[f32; 128]; 2] {
    let mut output = [[0.; 128]; 2];
    let [left, right] = &mut output;
    let mut channels = [left.as_mut_slice(), right.as_mut_slice()];
    runtime.processor.process_io(&[], &mut [OutputBus { channels: &mut channels }], 128, &[]).unwrap();
    output
}
fn set(control: &mut NativeScriptControl, path: &str, value: f64) {
    control.begin_call("request", &[json!({"operation":"parameter.set","path":path,"value":value})]).unwrap();
}
/// A transparent insert after the loop: distortion with no wet signal at unity
/// output. Adding or removing it is a structural edit of the Device source.
fn with_insert(source: &str, enabled: bool) -> String {
    let plain = source
        .replace("loopCapture, distortion } from 'manifold';", "loopCapture } from 'manifold';")
        .replace(INSERTED, "device.connect(loop.outputs.out, device.outputs.audio);");
    if !enabled { return plain; }
    plain
        .replace("loopCapture } from 'manifold';", "loopCapture, distortion } from 'manifold';")
        .replace("device.connect(loop.outputs.out, device.outputs.audio);", INSERTED)
}
const INSERTED: &str = "const insert = device.add('insert', distortion);
insert.configure({ wetMix: 0, output: 1 });
device.connect(loop.outputs.out, insert.inputs.audio);
device.connect(insert.outputs.out, device.outputs.audio);";
fn apply(control: &mut NativeScriptControl, enabled: bool) {
    let source = control.presentation().unwrap()["source"].as_str().unwrap().to_owned();
    control.begin_call("request", &[json!({"operation":"source.apply","source":with_insert(&source, enabled)})]).unwrap();
}
fn loop_node(project: &[u8]) -> u64 {
    let project: Value = serde_json::from_slice(project).unwrap();
    project["instances"].as_array().unwrap().iter()
        .find(|i| i["path"].as_str().is_some_and(|p| p.ends_with("/processors/loop")))
        .unwrap()["nodeId"].as_u64().unwrap()
}

#[test]
fn a_device_looper_runs_native_edits_and_reopens_its_owned_take_without_callback_heap_work() {
    let package = ProjectPackage::parse(PACKAGE).unwrap();
    let (mut control, mut audio) = package.prepare_native(48_000., 128).unwrap();
    let id = loop_node(control.current_project());
    let mut expected = NativeProject::parse(control.current_project())
        .unwrap()
        .prepare_patchable_with_state(48_000., 128)
        .unwrap();
    let mut tape = Vec::new();
    let mut expected_tape = Vec::new();
    for index in 0..384 {
        match index {
            0 => { set(&mut control, "/record", 1.); assert!(expected.processor.set_parameter(id, 0, 1.)); }
            12 => apply(&mut control, true),
            48 => { set(&mut control, "/record", 0.); assert!(expected.processor.set_parameter(id, 0, 0.)); }
            49 => { set(&mut control, "/play", 1.); assert!(expected.processor.set_parameter(id, 1, 1.)); }
            96 => { set(&mut control, "/overdub", 1.); assert!(expected.processor.set_parameter(id, 2, 1.)); }
            120 => { set(&mut control, "/speed", 1.33); assert!(expected.processor.set_parameter(id, 3, 1.33)); }
            128 => apply(&mut control, false),
            180 => { set(&mut control, "/reverse", 1.); assert!(expected.processor.set_parameter(id, 4, 1.)); }
            240 => { set(&mut control, "/overdub", 0.); assert!(expected.processor.set_parameter(id, 2, 0.)); }
            _ => {}
        }
        let actual = callback_heap::measure(|| render(&mut audio));
        let reference = reference(&mut expected);
        assert_eq!(actual, reference, "block {index}");
        control.poll().unwrap();
        evidence::append(&mut tape, &actual);
        evidence::append(&mut expected_tape, &reference);
    }
    assert!(tape.iter().any(|v| v.abs() > 0.01), "the looper is audible");
    assert!(
        matches!(control.save_project(), Err(NativeHostError::LoopSnapshotRequired)),
        "parameter-only save must not pretend to include live takes"
    );
    // Studio's save: every stopped take is copied from the running audio side
    // and folded into the Device project as PCM, while audio keeps playing.
    let running = std::sync::atomic::AtomicBool::new(true);
    let saved = std::thread::scope(|scope| {
        let audio = &mut audio;
        let player = scope.spawn(|| while running.load(std::sync::atomic::Ordering::Acquire) { render(audio); });
        let saved = control.save_project_with_loops(std::time::Duration::from_secs(5));
        running.store(false, std::sync::atomic::Ordering::Release);
        player.join().unwrap();
        saved
    }).unwrap();
    let expected_saved = expected.save_state().unwrap();
    evidence::assert_take(&saved, &expected_saved);
    let reopened = ProjectPackage::parse(&package.save_with_state(&saved).unwrap()).unwrap();
    let (mut reopened_control, mut reopened) = reopened.prepare_native(48_000., 128).unwrap();
    let mut expected = NativeProject::parse(&expected_saved)
        .unwrap()
        .prepare_patchable_with_state(48_000., 128)
        .unwrap();
    for _ in 384..448 {
        let actual = callback_heap::measure(|| render(&mut reopened));
        let reference = reference(&mut expected);
        assert_eq!(actual, reference);
        evidence::append(&mut tape, &actual);
        evidence::append(&mut expected_tape, &reference);
    }
    // A fresh controller retains the embedded take through another edit.
    apply(&mut reopened_control, false);
    let actual = callback_heap::measure(|| render(&mut reopened));
    let reference = reference(&mut expected);
    assert_eq!(actual, reference);
    reopened_control.poll().unwrap();
    evidence::append(&mut tape, &actual);
    evidence::append(&mut expected_tape, &reference);
    evidence::export("native-js", &tape, &expected_tape, &saved);
}
