use manifold_native::{InputBus, OutputBus};
use manifold_project_js::{native_host::{NativeScriptAudio, NativeScriptControl}, package::ProjectPackage};
use serde_json::json;
mod callback_heap {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../manifold-native/tests/support/callback_heap.rs"
    ));
}
// The library's Arbitrary I/O Device: three channels and an optional mono
// input in, four independent channels and a mono send out.
const PACKAGE: &[u8] = include_bytes!("../../../web/public/packages/primitives/arbitrary-io.manifold.json");
const SOURCE: &str = include_str!("../../../packages/manifold/examples/arbitrary-io.js");
const PASS: &str = "device.connect(main.select(0, 1), stems.select(0, 1));";
/// The Device with its first two output channels swapped, or another bus shape.
fn swapped() -> String { SOURCE.replace(PASS, "device.connect(main.select(0, 1), stems.select(1, 0));") }
fn wider() -> String { SOURCE.replace("audio.channels(4)", "audio.channels(5)") }
fn required() -> String { SOURCE.replace("optional: true", "optional: false") }
fn apply(control: &mut NativeScriptControl, source: &str) -> Result<(), manifold_project_js::native_host::NativeHostError> {
    control.begin_call("request", &[json!({"operation":"source.apply","source":source})])
}
fn render(audio: &mut NativeScriptAudio) -> [[f32; 17]; 5] {
    let main = [[0.125; 17], [-0.25; 17], [0.375; 17]];
    let aux = [[-0.5; 17]];
    let input = [main[0].as_slice(), main[1].as_slice(), main[2].as_slice()];
    let auxiliary = [aux[0].as_slice()];
    let mut output = [[0.; 17]; 5];
    let [a, b, c, d, e] = &mut output;
    let mut stems = [a.as_mut_slice(), b.as_mut_slice(), c.as_mut_slice(), d.as_mut_slice()];
    let mut mono = [e.as_mut_slice()];
    callback_heap::measure(|| {
        audio.process_io(
            &[InputBus { channels: &input }, InputBus { channels: &auxiliary }],
            &mut [OutputBus { channels: &mut stems }, OutputBus { channels: &mut mono }],
            17,
            &[],
        )
    })
    .unwrap();
    output
}
/// Render until the pending edit is published, then once more.
fn settle(control: &mut NativeScriptControl, audio: &mut NativeScriptAudio) -> [[f32; 17]; 5] {
    for _ in 0..64 {
        render(audio);
        if control.poll().unwrap().is_some() && !control.is_pending() { return render(audio); }
    }
    panic!("the edit was not published");
}

#[test]
fn device_routes_publish_on_arbitrary_buses_and_a_new_bus_shape_keeps_sound() {
    let package = ProjectPackage::parse(PACKAGE).unwrap();
    let (mut control, mut audio) = package.prepare_native(48_000., 128).unwrap();
    assert_eq!(render(&mut audio).map(|c| c[0]), [0.125, -0.25, 0.375, -0.5, 0.0625]);
    for index in 0..6 {
        apply(&mut control, &if index % 2 == 0 { swapped() } else { SOURCE.to_owned() }).unwrap();
        // A block that does not match the declared buses publishes nothing.
        let mut invalid = [0.; 17];
        let mut channels = [invalid.as_mut_slice()];
        assert!(callback_heap::measure(|| audio.process_io(&[], &mut [OutputBus { channels: &mut channels }], 17, &[])).is_err());
        let expected = if index % 2 == 0 { [-0.25, 0.125, 0.375, -0.5, 0.0625] } else { [0.125, -0.25, 0.375, -0.5, 0.0625] };
        let output = settle(&mut control, &mut audio);
        for (c, v) in output.iter().zip(expected) { assert_eq!(*c, [v; 17]); }
    }
    // A host's buses are fixed while it runs: a wider bus or a required
    // optional input is refused and the running Device keeps sounding.
    let before = control.current_project().to_vec();
    for source in [wider(), required()] {
        let error = match apply(&mut control, &source) {
            Err(error) => error,
            Ok(()) => (0..64).find_map(|_| { render(&mut audio); control.poll().err() }).expect("a new bus shape must be refused"),
        };
        assert!(format!("{error:?}").contains("Host bus"), "{error:?}");
        assert_eq!(control.current_project(), before);
        assert!(!control.is_pending());
    }
    assert_eq!(render(&mut audio).map(|c| c[0]), [0.125, -0.25, 0.375, -0.5, 0.0625]);
    apply(&mut control, &swapped()).unwrap();
    settle(&mut control, &mut audio);
    let saved = control.current_project().to_vec();
    drop(audio);
    drop(control);
    let reopened = ProjectPackage::parse(&package.save_with_state(&saved).unwrap()).unwrap();
    let (_, mut reopened) = reopened.prepare_native(48_000., 128).unwrap();
    assert_eq!(render(&mut reopened).map(|c| c[0]), [-0.25, 0.125, 0.375, -0.5, 0.0625]);
}
