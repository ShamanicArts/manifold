use super::*;
use manifold_native::parameters::HostParameter;
include!("graph_scale_tests.rs");
mod host_scale {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../manifold-native/tests/support/host_scale.rs"
    ));
}
mod owned_loops {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../manifold-native/tests/support/loop_publication.rs"
    ));
}
pub(super) mod callback_heap {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../manifold-native/tests/support/callback_heap.rs"
    ));
}

fn render_owned_loop_block(component: &GraphProcessor, frame: usize) -> [[f32; 128]; 2] {
    let mut input = owned_loops::input(frame);
    let mut input_channels = [input[0].as_mut_ptr(), input[1].as_mut_ptr()];
    let mut input_bus = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: input_channels.as_mut_ptr(),
        },
    };
    let mut output = [[0.; 128]; 2];
    let mut output_channels = [output[0].as_mut_ptr(), output[1].as_mut_ptr()];
    let mut output_bus = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: output_channels.as_mut_ptr(),
        },
    };
    let mut block = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        numSamples: 128,
        numInputs: 1,
        numOutputs: 1,
        inputs: &mut input_bus,
        outputs: &mut output_bus,
        inputParameterChanges: null_mut(),
        outputParameterChanges: null_mut(),
        inputEvents: null_mut(),
        outputEvents: null_mut(),
        processContext: null_mut(),
    };
    assert_eq!(unsafe { component.process(&mut block) }, kResultOk);
    output
}

#[test]
fn vst3_owned_loop_publication_matches_native_through_staging_races_stop_and_reopen() {
    let source = owned_loops::document(2, false, 1.);
    let first = owned_loops::document(12, true, 1.);
    let second = owned_loops::document(22, true, 0.7);
    let component = GraphProcessor::new();
    assert_eq!(component.restore_bytes(source.clone()), kResultOk);
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    let mut reference = owned_loops::prepare(&source);
    let set = |id, value| {
        let runtime = unsafe { &mut *component.current.load(Ordering::Acquire) };
        let node = runtime.prepared.processor.host_parameters()[0].node;
        assert!(runtime.prepared.processor.set_parameter(node, id, value));
    };
    set(0, 1.);
    assert!(reference.processor.set_parameter(2, 0, 1.));
    let mut tape = Vec::new();
    let mut expected_tape = Vec::new();
    for index in 0..384 {
        if index == 12 {
            assert_eq!(
                component.restore_graph_with_parameter_baseline(
                    first.clone(),
                    false,
                    PackageUpdate::Preserve,
                    Some(&source),
                    None
                ),
                kResultOk
            );
            let runtime = unsafe { &mut *component.current.load(Ordering::Acquire) };
            assert!(
                runtime
                    .prepared
                    .processor
                    .begin_prepared_capture_staging(2, 128)
            );
            set(3, 1.33);
            assert!(reference.processor.set_parameter(2, 3, 1.33));
        }
        if index == 14 {
            let runtime = unsafe { &mut *component.current.load(Ordering::Acquire) };
            assert!(runtime.prepared.processor.cancel_capture_staging(2));
        }
        if index == 48 {
            for (id, value) in [(0, 0.), (1, 1.)] {
                set(id, value);
                assert!(reference.processor.set_parameter(2, id, value));
            }
        }
        if index == 96 {
            set(2, 1.);
            assert!(reference.processor.set_parameter(2, 2, 1.));
        }
        if index == 128 {
            assert_eq!(
                component.restore_graph_with_parameter_baseline(
                    second.clone(),
                    false,
                    PackageUpdate::Preserve,
                    Some(&first),
                    None
                ),
                kResultOk
            );
            set(4, 1.);
            assert!(reference.processor.set_parameter(2, 4, 1.));
            assert!(reference.processor.set_parameter(2, 5, 0.7));
        }
        if index == 240 {
            set(2, 0.);
            assert!(reference.processor.set_parameter(2, 2, 0.));
        }
        let actual = callback_heap::measure(|| render_owned_loop_block(&component, index * 128));
        let expected = owned_loops::render(&mut reference, index * 128);
        assert_eq!(actual, expected, "block {index}");
        if index == 12 || index == 13 {
            assert!(!component.pending.load(Ordering::Acquire).is_null());
        }
        owned_loops::append(&mut tape, &actual);
        owned_loops::append(&mut expected_tape, &expected);
    }
    let saved = component.capture_published_state().unwrap();
    let expected = reference.save_state().unwrap();
    owned_loops::assert_take(&saved, &expected);
    let third = owned_loops::document(32, true, 0.7);
    assert_eq!(
        component.restore_graph_with_parameter_baseline(
            third,
            false,
            PackageUpdate::Preserve,
            Some(&second),
            None
        ),
        kResultOk
    );
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
    let stopped = component.capture_published_state().unwrap();
    assert!(reference.finish_recording_loops_for_host_stop());
    let expected = reference.save_state().unwrap();
    owned_loops::assert_take(&stopped, &expected);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    let mut reference = owned_loops::prepare(&expected);
    for index in 384..448 {
        let actual = callback_heap::measure(|| render_owned_loop_block(&component, index * 128));
        let expected = owned_loops::render(&mut reference, index * 128);
        assert_eq!(actual, expected);
        owned_loops::append(&mut tape, &actual);
        owned_loops::append(&mut expected_tape, &expected);
    }
    owned_loops::export("vst3", &tape, &expected_tape, &stopped);
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}
use manifold_native::AudioBlock;
use manifold_native::host_buffers::{HostBuffers, RawHostBlock};
use std::collections::BTreeMap;
use std::ffi::{CString, c_void};
use vst3::ComWrapper;

struct TestStreamData {
    bytes: Vec<u8>,
    position: usize,
}
struct TestStream(Arc<Mutex<TestStreamData>>);

impl Class for TestStream {
    type Interfaces = (IBStream,);
}
impl IBStreamTrait for TestStream {
    unsafe fn read(&self, buffer: *mut c_void, capacity: i32, count: *mut i32) -> tresult {
        if buffer.is_null() || capacity < 0 || count.is_null() {
            return kInvalidArgument;
        }
        let Ok(mut data) = self.0.lock() else {
            return kResultFalse;
        };
        let length = (data.bytes.len() - data.position).min(capacity as usize);
        unsafe {
            std::ptr::copy_nonoverlapping(
                data.bytes.as_ptr().add(data.position),
                buffer.cast(),
                length,
            );
            *count = length as i32;
        }
        data.position += length;
        kResultOk
    }
    unsafe fn write(&self, buffer: *mut c_void, size: i32, count: *mut i32) -> tresult {
        if buffer.is_null() || size < 0 || count.is_null() {
            return kInvalidArgument;
        }
        let Ok(mut data) = self.0.lock() else {
            return kResultFalse;
        };
        let end = data.position + size as usize;
        if end > data.bytes.len() {
            data.bytes.resize(end, 0);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(
                buffer.cast::<u8>(),
                data.bytes.as_mut_ptr().add(data.position),
                size as usize,
            );
            *count = size;
        }
        data.position = end;
        kResultOk
    }
    unsafe fn seek(&self, _position: i64, _mode: i32, _result: *mut i64) -> tresult {
        kNotImplemented
    }
    unsafe fn tell(&self, _position: *mut i64) -> tresult {
        kNotImplemented
    }
}

fn test_stream(bytes: Vec<u8>) -> (ComPtr<IBStream>, Arc<Mutex<TestStreamData>>) {
    let data = Arc::new(Mutex::new(TestStreamData { bytes, position: 0 }));
    let stream = ComWrapper::new(TestStream(Arc::clone(&data)))
        .to_com_ptr::<IBStream>()
        .unwrap();
    (stream, data)
}

mod automation_probe {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/support/automation.rs"
    ));
}

fn render_package_block(component: &GraphProcessor) -> [f32; 128] {
    render_package_block_automated(component, None)
}

fn render_package_block_automated(
    component: &GraphProcessor,
    automation: Option<&ComPtr<IParameterChanges>>,
) -> [f32; 128] {
    let mut input_left: [f32; 128] = std::array::from_fn(|i| (i as f32 * 0.17).sin() * 0.25);
    let mut input_right: [f32; 128] = std::array::from_fn(|i| (i as f32 * 0.11).sin() * -0.25);
    let mut input_channels = [input_left.as_mut_ptr(), input_right.as_mut_ptr()];
    let mut input = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: input_channels.as_mut_ptr(),
        },
    };
    let mut left = [0_f32; 128];
    let mut right = [0_f32; 128];
    let mut output_channels = [left.as_mut_ptr(), right.as_mut_ptr()];
    let mut output = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: output_channels.as_mut_ptr(),
        },
    };
    let mut block = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        numSamples: 128,
        numInputs: 1,
        numOutputs: 1,
        inputs: &mut input,
        outputs: &mut output,
        inputParameterChanges: automation.map_or(null_mut(), |value| value.as_ptr()),
        outputParameterChanges: null_mut(),
        inputEvents: null_mut(),
        outputEvents: null_mut(),
        processContext: null_mut(),
    };
    assert_eq!(unsafe { component.process(&mut block) }, kResultOk);
    left
}

type AttrID = *const std::ffi::c_char;

#[test]
fn pending_vst3_loop_route_keeps_newer_take_on_host_stop() {
    let fixture = include_bytes!("../../../projects/graph-workspace/authored-live-loop-route.json");
    let component = GraphProcessor::new();
    assert_eq!(component.restore_bytes(fixture.to_vec()), kResultOk);
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    let runtime = unsafe { &mut *component.current.load(Ordering::Acquire) };
    let mut left = [0.0; 128];
    let mut right = [0.0; 128];
    for sample in [0.2, -0.3] {
        assert!(
            runtime
                .prepared
                .processor
                .set_parameter(2_u32.into(), 0, 1.0)
        );
        runtime
            .prepared
            .processor
            .process(AudioBlock {
                main: Some([&[sample; 128], &[sample; 128]]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
        runtime
            .loop_worker
            .as_mut()
            .unwrap()
            .service(&runtime.prepared.processor);
        assert!(
            runtime
                .prepared
                .processor
                .set_parameter(2_u32.into(), 0, 0.0)
        );
        runtime
            .loop_worker
            .as_mut()
            .unwrap()
            .service(&runtime.prepared.processor);
        if sample > 0.0 {
            assert!(
                component
                    .request_live_route(4, "b", Some((2, "out")))
                    .is_some()
            );
        }
    }
    assert!(
        runtime
            .prepared
            .processor
            .set_parameter(2_u32.into(), 1, 1.0)
    );
    runtime
        .loop_worker
        .as_mut()
        .unwrap()
        .service(&runtime.prepared.processor);
    let active_state: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(
        active_state["signal"]["initialParameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["nodeId"] == 2 && entry["id"] == 1)
            .unwrap()["value"],
        1.0
    );
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
    let saved = component.capture_published_state().unwrap();
    let document: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert!(
        document["signal"]["connections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["from"] == 2 && edge["to"] == 4 && edge["inputPort"] == 1)
    );
    let mut reopened = NativeProject::parse(&saved)
        .unwrap()
        .prepare_with_state(48_000., 128)
        .unwrap();
    let zero = [0.0; 128];
    reopened
        .processor
        .process(AudioBlock {
            main: Some([&zero, &zero]),
            sidechain: None,
            output: [&mut left, &mut right],
            events: &[],
        })
        .unwrap();
    assert!(left.iter().all(|value| (*value + 0.6).abs() < 1e-5));
    assert!(right.iter().all(|value| (*value + 0.6).abs() < 1e-5));
}

#[test]
fn active_vst3_state_save_reopens_authored_loop_pcm() {
    let fixture =
        include_bytes!("../../../projects/graph-workspace/authored-rack-four-layer-loops.json");
    let component = GraphProcessor::new();
    assert_eq!(component.restore_bytes(fixture.to_vec()), kResultOk);
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    let runtime = unsafe { &mut *component.current.load(Ordering::Acquire) };
    let mut left = [0.0; 128];
    let mut right = [0.0; 128];
    assert!(
        runtime
            .prepared
            .processor
            .set_parameter(70_u32.into(), 0, 1.0)
    );
    runtime
        .prepared
        .processor
        .process(AudioBlock {
            main: Some([&[0.2; 128], &[-0.3; 128]]),
            sidechain: None,
            output: [&mut left, &mut right],
            events: &[],
        })
        .unwrap();
    runtime
        .loop_worker
        .as_mut()
        .unwrap()
        .service(&runtime.prepared.processor);
    assert!(component.capture_published_state().is_none());
    assert!(
        runtime
            .prepared
            .processor
            .set_parameter(70_u32.into(), 0, 0.0)
    );
    runtime
        .loop_worker
        .as_mut()
        .unwrap()
        .service(&runtime.prepared.processor);
    assert!(
        runtime
            .prepared
            .processor
            .set_parameter(70_u32.into(), 1, 1.0)
    );
    runtime
        .loop_worker
        .as_mut()
        .unwrap()
        .service(&runtime.prepared.processor);
    let (outgoing, saved_data) = test_stream(Vec::new());
    assert_eq!(unsafe { component.getState(outgoing.as_ptr()) }, kResultOk);
    let saved = saved_data.lock().unwrap().bytes.clone();
    let project: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    let take = project["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|asset| asset["nodeId"] == 70)
        .unwrap();
    assert_eq!(take["frames"], 128);
    assert_eq!(
        project["signal"]["initialParameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["nodeId"] == 70 && entry["id"] == 1)
            .unwrap()["value"],
        1.0
    );
    let reopened = GraphProcessor::new();
    let (incoming, _) = test_stream(saved);
    assert_eq!(unsafe { reopened.setState(incoming.as_ptr()) }, kResultOk);
    assert_eq!(unsafe { reopened.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { reopened.setActive(1) }, kResultOk);
    let playback = unsafe { &mut *reopened.current.load(Ordering::Acquire) };
    let zero = [0.0; 128];
    playback
        .prepared
        .processor
        .process(AudioBlock {
            main: Some([&zero, &zero]),
            sidechain: None,
            output: [&mut left, &mut right],
            events: &[],
        })
        .unwrap();
    assert!(
        playback
            .prepared
            .processor
            .begin_prepared_capture_staging(74_u32.into(), 128)
    );
    playback
        .prepared
        .processor
        .process(AudioBlock {
            main: Some([&zero, &zero]),
            sidechain: None,
            output: [&mut left, &mut right],
            events: &[],
        })
        .unwrap();
    let mut captured = [0.0; 256];
    assert_eq!(
        playback.prepared.processor.copy_capture_staged_interleaved(
            74_u32.into(),
            0,
            &mut captured
        ),
        128
    );
    assert!(
        captured
            .as_chunks::<2>()
            .0
            .iter()
            .all(|pair| (pair[0] - 0.2).abs() < 1e-5 && (pair[1] + 0.3).abs() < 1e-5)
    );
    assert_eq!(unsafe { reopened.setActive(0) }, kResultOk);
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn deactivated_vst3_graph_saves_recorded_loop_pcm() {
    let fixture =
        include_bytes!("../../../projects/graph-workspace/authored-rack-four-layer-loops.json");
    let component = GraphProcessor::new();
    assert_eq!(component.restore_bytes(fixture.to_vec()), kResultOk);
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    let runtime = unsafe { &mut *component.current.load(Ordering::Acquire) };
    let input_left = [0.2; 128];
    let input_right = [-0.3; 128];
    let mut left = [0.0; 128];
    let mut right = [0.0; 128];
    assert!(
        runtime
            .prepared
            .processor
            .set_parameter(70_u32.into(), 0, 1.0)
    );
    for _ in 0..4 {
        runtime
            .prepared
            .processor
            .process(AudioBlock {
                main: Some([&input_left, &input_right]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
    }
    assert!(
        runtime
            .prepared
            .processor
            .set_parameter(70_u32.into(), 0, 0.0)
    );
    assert!(
        runtime
            .prepared
            .processor
            .set_parameter(70_u32.into(), 1, 1.0)
    );
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
    let saved = component.capture_published_state().unwrap();
    let project: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(
        project["assets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|asset| asset["nodeId"] == 70)
            .unwrap()["frames"],
        512
    );
    assert_eq!(
        project["signal"]["initialParameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["nodeId"] == 70 && entry["id"] == 1)
            .unwrap()["value"]
            .as_f64(),
        Some(1.)
    );
    NativeProject::parse(&saved).unwrap();
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    let restored = unsafe { &mut *component.current.load(Ordering::Acquire) };
    let zero = [0.0; 128];
    restored
        .prepared
        .processor
        .process(AudioBlock {
            main: Some([&zero, &zero]),
            sidechain: None,
            output: [&mut left, &mut right],
            events: &[],
        })
        .unwrap();
    assert!(
        restored
            .prepared
            .processor
            .begin_prepared_capture_staging(74_u32.into(), 128)
    );
    restored
        .prepared
        .processor
        .process(AudioBlock {
            main: Some([&zero, &zero]),
            sidechain: None,
            output: [&mut left, &mut right],
            events: &[],
        })
        .unwrap();
    let mut captured = [0.0; 256];
    assert_eq!(
        restored.prepared.processor.copy_capture_staged_interleaved(
            74_u32.into(),
            0,
            &mut captured
        ),
        128
    );
    assert!(
        captured
            .as_chunks::<2>()
            .0
            .iter()
            .all(|frame| (frame[0] - 0.2).abs() < 1e-6 && (frame[1] + 0.3).abs() < 1e-6)
    );
    assert!(
        restored
            .prepared
            .processor
            .set_parameter(70_u32.into(), 0, 1.0)
    );
    for _ in 0..2 {
        restored
            .prepared
            .processor
            .process(AudioBlock {
                main: Some([&input_left, &input_right]),
                sidechain: None,
                output: [&mut left, &mut right],
                events: &[],
            })
            .unwrap();
    }
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
    let stopped: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(
        stopped["assets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|asset| asset["nodeId"] == 70)
            .unwrap()["frames"],
        256
    );
    assert_eq!(
        stopped["signal"]["initialParameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["nodeId"] == 70 && entry["id"] == 0)
            .unwrap()["value"]
            .as_f64(),
        Some(0.)
    );
}

struct CaptureAttributes(Mutex<BTreeMap<Vec<u8>, Vec<u8>>>);
impl Class for CaptureAttributes {
    type Interfaces = (IAttributeList,);
}
impl IAttributeListTrait for CaptureAttributes {
    unsafe fn setInt(&self, _: AttrID, _: i64) -> tresult {
        kNotImplemented
    }
    unsafe fn getInt(&self, _: AttrID, _: *mut i64) -> tresult {
        kNotImplemented
    }
    unsafe fn setFloat(&self, _: AttrID, _: f64) -> tresult {
        kNotImplemented
    }
    unsafe fn getFloat(&self, _: AttrID, _: *mut f64) -> tresult {
        kNotImplemented
    }
    unsafe fn setString(&self, _: AttrID, _: *const TChar) -> tresult {
        kNotImplemented
    }
    unsafe fn getString(&self, _: AttrID, _: *mut TChar, _: u32) -> tresult {
        kNotImplemented
    }
    unsafe fn setBinary(&self, id: AttrID, data: *const c_void, size: u32) -> tresult {
        if id.is_null() || data.is_null() {
            return kInvalidArgument;
        }
        let key = unsafe { CStr::from_ptr(id) }.to_bytes().to_vec();
        let bytes =
            unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) }.to_vec();
        self.0.lock().unwrap().insert(key, bytes);
        kResultOk
    }
    unsafe fn getBinary(&self, id: AttrID, data: *mut *const c_void, size: *mut u32) -> tresult {
        if id.is_null() || data.is_null() || size.is_null() {
            return kInvalidArgument;
        }
        let key = unsafe { CStr::from_ptr(id) }.to_bytes();
        let guard = self.0.lock().unwrap();
        let Some(bytes) = guard.get(key) else {
            return kResultFalse;
        };
        unsafe {
            *data = bytes.as_ptr().cast();
            *size = bytes.len() as u32;
        }
        kResultOk
    }
}
struct CaptureMessage {
    id: CString,
    attributes: ComPtr<IAttributeList>,
}
impl Class for CaptureMessage {
    type Interfaces = (IMessage,);
}
impl IMessageTrait for CaptureMessage {
    unsafe fn getMessageID(&self) -> FIDString {
        self.id.as_ptr()
    }
    unsafe fn setMessageID(&self, _: FIDString) {}
    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        self.attributes.as_ptr()
    }
}
fn capture_message(id: &str) -> ComPtr<IMessage> {
    let attributes = ComWrapper::new(CaptureAttributes(Mutex::new(BTreeMap::new())))
        .to_com_ptr::<IAttributeList>()
        .unwrap();
    ComWrapper::new(CaptureMessage {
        id: CString::new(id).unwrap(),
        attributes,
    })
    .to_com_ptr::<IMessage>()
    .unwrap()
}

#[test]
fn live_saves_keep_one_value_block_and_one_imported_generation() {
    let component = GraphProcessor::new();
    let descriptors = component.descriptors.lock().unwrap().clone();
    let continuous: Vec<_> = descriptors
        .iter()
        .filter_map(|(&slot, descriptor)| {
            descriptor
                .filter(|descriptor| !descriptor.discrete)
                .map(|descriptor| (slot, descriptor))
        })
        .collect();
    let (first_slot, first) = continuous[0];
    let (second_slot, second) = continuous[1];
    let bank = Arc::clone(&component.values.lock().unwrap());
    let initial = bank.read_all();
    let writer_running = AtomicBool::new(true);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for index in 0..2_000 {
                if !writer_running.load(Ordering::Relaxed) {
                    break;
                }
                let mut values = initial.clone();
                values.insert(first_slot, if index & 1 == 0 { 0.2 } else { 0.8 });
                values.insert(second_slot, if index & 1 == 0 { 0.8 } else { 0.2 });
                bank.write_slots(values);
                std::thread::yield_now();
            }
        });
        for _ in 0..32 {
            let saved = component.capture_state().unwrap();
            let document: serde_json::Value = serde_json::from_slice(&saved).unwrap();
            let entries = document["signal"]["initialParameters"].as_array().unwrap();
            let physical = |descriptor: HostParameter| {
                entries
                    .iter()
                    .find(|entry| {
                        entry["nodeId"] == descriptor.node && entry["id"] == descriptor.local_id
                    })
                    .unwrap()["value"]
                    .as_f64()
                    .unwrap() as f32
            };
            let pair = (
                first.to_normalized(physical(first)).unwrap(),
                second.to_normalized(physical(second)).unwrap(),
            );
            if (pair.0 - initial[&first_slot]).abs() > 1e-5
                || (pair.1 - initial[&second_slot]).abs() > 1e-5
            {
                assert!((pair.0 + pair.1 - 1.).abs() < 1e-5, "{pair:?}");
            }
            NativeProject::parse(&saved).unwrap();
        }
        writer_running.store(false, Ordering::Relaxed);
    });

    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    let running = AtomicBool::new(true);
    let old_runtime = component.current.load(Ordering::Acquire) as usize;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while running.load(Ordering::Acquire) {
                component.publish_snapshot(unsafe { &*(old_runtime as *const Runtime) });
            }
        });
        let tone = include_bytes!("../../../projects/graph-workspace/tone-texture.json");
        for index in 0..12 {
            let next = if index & 1 == 0 {
                tone.as_slice()
            } else {
                DEFAULT_PROJECT
            };
            assert_eq!(component.restore_bytes(next.to_vec()), kResultOk);
            for _ in 0..3 {
                let saved = component.capture_state().unwrap();
                let project = NativeProject::parse(&saved).unwrap();
                assert_eq!(
                    project.host_bindings().len(),
                    if index & 1 == 0 { 12 } else { 10 }
                );
            }
        }
        running.store(false, Ordering::Release);
    });
    component.publish_pending();
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

struct TestEvents(Vec<Event>);
impl Class for TestEvents {
    type Interfaces = (IEventList,);
}
impl IEventListTrait for TestEvents {
    unsafe fn getEventCount(&self) -> i32 {
        self.0.len() as i32
    }
    unsafe fn getEvent(&self, index: i32, event: *mut Event) -> tresult {
        let Some(value) = self.0.get(index as usize) else {
            return kInvalidArgument;
        };
        if event.is_null() {
            return kInvalidArgument;
        }
        unsafe { *event = *value };
        kResultOk
    }
    unsafe fn addEvent(&self, _event: *mut Event) -> tresult {
        kNotImplemented
    }
}

#[test]
fn host_save_preserves_staged_restore_before_first_process_block() {
    let component = GraphProcessor::new();
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    let initial = component.capture_published_state().unwrap();
    let tone = include_bytes!("../../../projects/graph-workspace/tone-texture.json");
    assert_eq!(component.restore_bytes(tone.to_vec()), kResultOk);
    let staged_tone = component.capture_published_state().unwrap();
    assert_ne!(staged_tone, initial);
    assert_eq!(component.restore_bytes(DEFAULT_PROJECT.to_vec()), kResultOk);
    assert_eq!(component.capture_published_state().unwrap(), initial);
    assert_eq!(component.restore_bytes(tone.to_vec()), kResultOk);
    assert_eq!(component.capture_published_state().unwrap(), staged_tone);
    assert_eq!(component.restore_bytes(b"{broken".to_vec()), kResultFalse);
    assert_eq!(component.capture_published_state().unwrap(), staged_tone);
    component.publish_pending();
    let published = component.capture_published_state().unwrap();
    assert_eq!(published, staged_tone);
    let document: serde_json::Value = serde_json::from_slice(&published).unwrap();
    assert!(
        document["signal"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["type"] == "oscillator")
    );
    assert_eq!(component.restore_bytes(DEFAULT_PROJECT.to_vec()), kResultOk);
    assert_eq!(component.capture_published_state().unwrap(), initial);
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
    assert_eq!(component.capture_published_state().unwrap(), initial);
}

#[test]
fn repeated_project_imports_before_a_process_block_keep_the_latest_graph() {
    let component = GraphProcessor::new();
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    let tone = include_bytes!("../../../projects/graph-workspace/tone-texture.json");
    assert_eq!(component.restore_bytes(tone.to_vec()), kResultOk);
    assert_eq!(component.restore_bytes(DEFAULT_PROJECT.to_vec()), kResultOk);
    assert_eq!(component.restore_bytes(b"{broken".to_vec()), kResultFalse);
    component.publish_pending();
    let saved = component.capture_state().unwrap();
    let project = NativeProject::parse(&saved).unwrap();
    assert_eq!(
        slot_descriptors(&project),
        slot_descriptors(&NativeProject::parse(DEFAULT_PROJECT).unwrap())
    );
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn javascript_authored_graph_matches_native_in_vst3_callback() {
    let authored = include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
    let component = GraphProcessor::new();
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    assert_eq!(component.restore_bytes(authored.to_vec()), kResultOk);
    let mut left = [0_f32; 128];
    let mut right = [0_f32; 128];
    let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
    let mut output = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: channels.as_mut_ptr(),
        },
    };
    let mut block = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        numSamples: 128,
        numInputs: 0,
        numOutputs: 1,
        inputs: null_mut(),
        outputs: &mut output,
        inputParameterChanges: null_mut(),
        outputParameterChanges: null_mut(),
        inputEvents: null_mut(),
        outputEvents: null_mut(),
        processContext: null_mut(),
    };
    assert_eq!(unsafe { component.process(&mut block) }, kResultOk);
    let project = NativeProject::parse(authored).unwrap();
    let mut reference = project.prepare_patchable_with_state(48_000., 128).unwrap();
    let mut buffers = HostBuffers::prepare(128);
    let mut expected_left = [0_f32; 128];
    let mut expected_right = [0_f32; 128];
    unsafe {
        buffers.render(
            &mut reference.processor,
            RawHostBlock {
                frames: 128,
                main: [std::ptr::null(), std::ptr::null()],
                sidechain: [std::ptr::null(), std::ptr::null()],
                output: [expected_left.as_mut_ptr(), expected_right.as_mut_ptr()],
                events: &[],
                automation: &[],
            },
        )
    }
    .unwrap();
    assert_eq!(left, expected_left);
    assert_eq!(right, expected_right);
    assert!(left.iter().any(|sample| sample.abs() > 0.001));
    let before_route = component.capture_published_state().unwrap();
    let generation = component
        .request_live_route(6, "cv", Some((5, "uni")))
        .unwrap();
    assert!(
        component
            .request_live_route(6, "audio", Some((5, "uni")))
            .is_none()
    );
    assert_eq!(component.capture_published_state().unwrap(), before_route);
    reference
        .processor
        .set_route_from(6_u32.into(), 1, Some((5_u32.into(), 2)))
        .unwrap();
    assert_eq!(unsafe { component.process(&mut block) }, kResultOk);
    unsafe {
        buffers.render(
            &mut reference.processor,
            RawHostBlock {
                frames: 128,
                main: [std::ptr::null(), std::ptr::null()],
                sidechain: [std::ptr::null(), std::ptr::null()],
                output: [expected_left.as_mut_ptr(), expected_right.as_mut_ptr()],
                events: &[],
                automation: &[],
            },
        )
    }
    .unwrap();
    assert_eq!(left, expected_left);
    assert_eq!(right, expected_right);
    assert_eq!(component.live_routes.accepted(), generation);
    assert_ne!(component.capture_published_state().unwrap(), before_route);
    let saved = component.capture_state().unwrap();
    NativeProject::parse(&saved).unwrap();
    let saved_json: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert!(
        saved_json["signal"]["connections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["from"] == 5
                && edge["to"] == 6
                && edge["inputPort"] == 1
                && edge["outputPort"] == 2)
    );
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn authored_cv_chains_match_native_in_vst3_callback() {
    let fixtures: [(&[u8], usize); 2] = [
        (
            include_bytes!("../../../projects/graph-workspace/authored-cv-utilities.json"),
            9,
        ),
        (
            include_bytes!("../../../projects/graph-workspace/authored-cv-decisions.json"),
            8,
        ),
    ];
    for (authored, expected_nodes) in fixtures {
        let component = GraphProcessor::new();
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: 128,
            sampleRate: 48_000.,
        };
        assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
        assert_eq!(unsafe { component.setActive(1) }, kResultOk);
        assert_eq!(component.restore_bytes(authored.to_vec()), kResultOk);
        let mut left = [0_f32; 128];
        let mut right = [0_f32; 128];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: channels.as_mut_ptr(),
            },
        };
        let mut block = ProcessData {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            numSamples: 128,
            numInputs: 0,
            numOutputs: 1,
            inputs: null_mut(),
            outputs: &mut output,
            inputParameterChanges: null_mut(),
            outputParameterChanges: null_mut(),
            inputEvents: null_mut(),
            outputEvents: null_mut(),
            processContext: null_mut(),
        };
        let project = NativeProject::parse(authored).unwrap();
        let mut reference = project.prepare_patchable_with_state(48_000., 128).unwrap();
        let mut buffers = HostBuffers::prepare(128);
        let mut expected_left = [0_f32; 128];
        let mut expected_right = [0_f32; 128];
        for _ in 0..4 {
            assert_eq!(unsafe { component.process(&mut block) }, kResultOk);
            unsafe {
                buffers.render(
                    &mut reference.processor,
                    RawHostBlock {
                        frames: 128,
                        main: [std::ptr::null(), std::ptr::null()],
                        sidechain: [std::ptr::null(), std::ptr::null()],
                        output: [expected_left.as_mut_ptr(), expected_right.as_mut_ptr()],
                        events: &[],
                        automation: &[],
                    },
                )
            }
            .unwrap();
            assert!(
                left.iter()
                    .zip(expected_left)
                    .all(|(a, b)| (a - b).abs() < 1e-6)
            );
            assert!(
                right
                    .iter()
                    .zip(expected_right)
                    .all(|(a, b)| (a - b).abs() < 1e-6)
            );
        }
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
        let saved = component.capture_state().unwrap();
        NativeProject::parse(&saved).unwrap();
        let saved_json: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(
            saved_json["signal"]["nodes"].as_array().unwrap().len(),
            expected_nodes
        );
        assert_eq!(unsafe { component.setActive(0) }, kResultOk);
    }
}

#[test]
fn queued_route_survives_vst3_deactivation_as_next_activation_state() {
    let authored = include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
    let component = GraphProcessor::new();
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    assert_eq!(component.restore_bytes(authored.to_vec()), kResultOk);
    component.publish_pending();
    assert!(
        component
            .request_live_route(6, "cv", Some((5, "uni")))
            .is_some()
    );
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
    let saved = component.capture_published_state().unwrap();
    let document: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert!(
        document["signal"]["connections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["from"] == 5 && edge["to"] == 6 && edge["outputPort"] == 2)
    );
    assert!(!component.live_routes.pending());
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    assert_eq!(component.capture_published_state().unwrap(), saved);
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn legacy_graph_bypass_and_fx_swap_publish_during_vst3_audio() {
    let authored =
        include_bytes!("../../../projects/graph-workspace/authored-dsp-live-scripting.json");
    let mut bypass: serde_json::Value = serde_json::from_slice(authored).unwrap();
    bypass["signal"]["nodes"]
        .as_array_mut()
        .unwrap()
        .retain(|node| node["id"] != 5);
    bypass["signal"]["connections"]
        .as_array_mut()
        .unwrap()
        .retain(|edge| edge["from"] != 5 && edge["to"] != 5);
    bypass["signal"]["connections"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "from": 4, "outputPort": 0, "to": 3, "inputPort": 0
        }));
    bypass["signal"]["initialParameters"]
        .as_array_mut()
        .unwrap()
        .retain(|value| value["nodeId"] != 5);
    bypass["endpoints"]
        .as_array_mut()
        .unwrap()
        .retain(|endpoint| endpoint["nodeId"] != 5);
    bypass["hostBindings"]
        .as_array_mut()
        .unwrap()
        .retain(|binding| binding["nodeId"] != 5);
    bypass["instances"]
        .as_array_mut()
        .unwrap()
        .retain(|instance| instance["nodeId"] != 5);
    let bypass = serde_json::to_vec(&bypass).unwrap();
    NativeProject::parse(&bypass).unwrap();

    let component = GraphProcessor::new();
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    let send_import = |bytes: &[u8]| {
        let message = capture_message("manifold.graph.import.v1");
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }.unwrap();
        assert_eq!(
            unsafe {
                attributes.setBinary(
                    c"project".as_ptr(),
                    bytes.as_ptr().cast(),
                    bytes.len() as u32,
                )
            },
            kResultOk
        );
        unsafe { component.notify(message.as_ptr()) }
    };
    assert_eq!(send_import(authored), kResultOk);
    let reference_component = GraphProcessor::new();
    assert_eq!(
        unsafe { reference_component.setupProcessing(&mut setup) },
        kResultOk
    );
    assert_eq!(unsafe { reference_component.setActive(1) }, kResultOk);
    assert_eq!(
        reference_component.restore_bytes(authored.to_vec()),
        kResultOk
    );
    let mut input_left: [f32; 128] = std::array::from_fn(|i| ((i % 16) as f32 - 8.) / 8.);
    let mut input_right: [f32; 128] = std::array::from_fn(|i| (((i * 3) % 16) as f32 - 8.) / 8.);
    let mut input_channels = [input_left.as_mut_ptr(), input_right.as_mut_ptr()];
    let mut input = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: input_channels.as_mut_ptr(),
        },
    };
    let mut left = [0_f32; 128];
    let mut right = [0_f32; 128];
    let mut output_channels = [left.as_mut_ptr(), right.as_mut_ptr()];
    let mut output = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: output_channels.as_mut_ptr(),
        },
    };
    let mut data = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        numSamples: 128,
        numInputs: 1,
        numOutputs: 1,
        inputs: &mut input,
        outputs: &mut output,
        inputParameterChanges: null_mut(),
        outputParameterChanges: null_mut(),
        inputEvents: null_mut(),
        outputEvents: null_mut(),
        processContext: null_mut(),
    };
    assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    assert!(left.iter().any(|sample| sample.abs() > 0.01));
    let mut reference_left = [0_f32; 128];
    let mut reference_right = [0_f32; 128];
    let mut reference_channels = [reference_left.as_mut_ptr(), reference_right.as_mut_ptr()];
    let mut reference_output = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: reference_channels.as_mut_ptr(),
        },
    };
    let mut reference_data = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        numSamples: 128,
        numInputs: 1,
        numOutputs: 1,
        inputs: &mut input,
        outputs: &mut reference_output,
        inputParameterChanges: null_mut(),
        outputParameterChanges: null_mut(),
        inputEvents: null_mut(),
        outputEvents: null_mut(),
        processContext: null_mut(),
    };
    assert_eq!(
        unsafe { reference_component.process(&mut reference_data) },
        kResultOk
    );
    assert_eq!(left, reference_left);
    assert_eq!(right, reference_right);
    for _ in 0..12 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
        assert_eq!(
            unsafe { reference_component.process(&mut reference_data) },
            kResultOk
        );
    }
    assert_eq!(left, reference_left);
    assert_eq!(right, reference_right);
    let mut renumbered: serde_json::Value = serde_json::from_slice(authored).unwrap();
    for node in renumbered["signal"]["nodes"].as_array_mut().unwrap() {
        if node["id"] == 5 {
            node["id"] = 15.into();
        }
    }
    for edge in renumbered["signal"]["connections"].as_array_mut().unwrap() {
        if edge["from"] == 5 {
            edge["from"] = 15.into();
        }
        if edge["to"] == 5 {
            edge["to"] = 15.into();
        }
    }
    for entry in renumbered["signal"]["initialParameters"]
        .as_array_mut()
        .unwrap()
    {
        if entry["nodeId"] == 5 {
            entry["nodeId"] = 15.into();
        }
    }
    for field in ["endpoints", "hostBindings", "instances"] {
        for entry in renumbered[field].as_array_mut().unwrap() {
            if entry["nodeId"] == 5 {
                entry["nodeId"] = 15.into();
            }
        }
    }
    assert_eq!(
        send_import(&serde_json::to_vec(&renumbered).unwrap()),
        kResultOk
    );
    assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    assert_eq!(
        unsafe { reference_component.process(&mut reference_data) },
        kResultOk
    );
    assert_eq!(left, reference_left);
    assert_eq!(right, reference_right);
    let wet = left;
    let published = component.capture_published_state().unwrap();
    let published_document: serde_json::Value = serde_json::from_slice(&published).unwrap();
    assert_eq!(published_document["instances"].as_array().unwrap().len(), 2);
    assert_eq!(
        published_document["signal"]["nodes"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(send_import(&bypass), kResultOk);
    let staged_bypass = component.capture_published_state().unwrap();
    assert_ne!(staged_bypass, published);
    assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    assert!(left.iter().zip(wet).any(|(a, b)| (a - b).abs() > 0.05));
    let saved: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(saved["signal"]["nodes"].as_array().unwrap().len(), 3);
    assert_eq!(saved["instances"].as_array().unwrap().len(), 1);
    assert!(
        saved["signal"]["connections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["from"] == 4 && edge["to"] == 3)
    );
    let gain_slots = include_bytes!("../../../projects/graph-workspace/authored-fx-slot-swap.json");
    let width_slot =
        include_bytes!("../../../projects/graph-workspace/authored-fx-slot-swap-width.json");
    assert_eq!(send_import(gain_slots), kResultOk);
    for _ in 0..12 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    let gain_audio = left;
    let gain_published = component.capture_published_state().unwrap();
    let gain_state: serde_json::Value = serde_json::from_slice(&gain_published).unwrap();
    assert_eq!(gain_state["signal"]["nodes"].as_array().unwrap().len(), 10);
    assert_eq!(gain_state["controls"].as_array().unwrap().len(), 6);
    assert_eq!(send_import(width_slot), kResultOk);
    assert_ne!(component.capture_published_state().unwrap(), gain_published);
    for _ in 0..12 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    assert!(
        left.iter()
            .zip(gain_audio)
            .any(|(a, b)| (a - b).abs() > 0.03)
    );
    let width_state: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(width_state["signal"]["nodes"].as_array().unwrap().len(), 12);
    assert_eq!(width_state["controls"].as_array().unwrap()[1]["value"], 1);
    let rack_filter = include_bytes!("../../../projects/graph-workspace/authored-rack-filter.json");
    let rack_fx = include_bytes!("../../../projects/graph-workspace/authored-rack-fx.json");
    let rack_eq = include_bytes!("../../../projects/graph-workspace/authored-rack-eq.json");
    assert_eq!(send_import(rack_filter), kResultOk);
    for _ in 0..12 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    let filter_audio = left;
    assert_eq!(send_import(rack_fx), kResultOk);
    for _ in 0..12 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    assert!(
        left.iter()
            .zip(filter_audio)
            .any(|(a, b)| (a - b).abs() > 0.01)
    );
    let fx_saved: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(
        fx_saved["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|control| control["path"] == "/rack_host/module/index")
            .unwrap()["value"],
        5
    );
    assert_eq!(
        fx_saved["signal"]["connections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|edge| edge["to"] == 3)
            .unwrap()["from"],
        7
    );
    assert_eq!(send_import(rack_eq), kResultOk);
    for _ in 0..12 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    assert!(
        left.iter()
            .zip(filter_audio)
            .any(|(a, b)| (a - b).abs() > 0.01)
    );
    let rack_saved: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(
        rack_saved["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|control| control["path"] == "/rack_host/module/index")
            .unwrap()["value"],
        6
    );
    assert_eq!(
        rack_saved["signal"]["connections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|edge| edge["to"] == 3)
            .unwrap()["from"],
        6
    );
    let rack_blend = include_bytes!("../../../projects/graph-workspace/authored-rack-blend.json");
    assert_eq!(send_import(rack_blend), kResultOk);
    for _ in 0..12 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    let blend_saved: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(
        blend_saved["signal"]["connections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|edge| edge["to"] == 3)
            .unwrap()["from"],
        18
    );
    assert_eq!(
        blend_saved["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["path"] == "/rack_host/module/index")
            .unwrap()["value"],
        3
    );
    let rack_ring =
        include_bytes!("../../../projects/graph-workspace/authored-rack-blend-ring.json");
    assert_eq!(send_import(rack_ring), kResultOk);
    for _ in 0..12 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    let ring_saved: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(
        ring_saved["signal"]["connections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|edge| edge["to"] == 18)
            .unwrap()["from"],
        21
    );
    for (bytes, branch) in [
        (
            include_bytes!("../../../projects/graph-workspace/authored-rack-blend-fm.json")
                .as_slice(),
            24,
        ),
        (
            include_bytes!("../../../projects/graph-workspace/authored-rack-blend-sync.json")
                .as_slice(),
            27,
        ),
    ] {
        assert_eq!(send_import(bytes), kResultOk);
        for _ in 0..12 {
            assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
        }
        let saved: serde_json::Value =
            serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
        assert_eq!(
            saved["signal"]["connections"]
                .as_array()
                .unwrap()
                .iter()
                .find(|edge| edge["to"] == 18)
                .unwrap()["from"],
            branch
        );
    }
    for (bytes, mode, source) in [
        (
            include_bytes!("../../../projects/graph-workspace/authored-rack-noise.json").as_slice(),
            7,
            9,
        ),
        (
            include_bytes!("../../../projects/graph-workspace/authored-rack-external.json")
                .as_slice(),
            1,
            10,
        ),
        (
            include_bytes!("../../../projects/graph-workspace/authored-rack-pulse.json").as_slice(),
            6,
            11,
        ),
    ] {
        assert_eq!(send_import(bytes), kResultOk);
        for _ in 0..12 {
            assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
        }
        let saved: serde_json::Value =
            serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
        assert_eq!(
            saved["controls"]
                .as_array()
                .unwrap()
                .iter()
                .find(|control| control["path"] == "/rack_host/input_a/mode")
                .unwrap()["value"],
            mode
        );
        assert_eq!(
            saved["signal"]["connections"]
                .as_array()
                .unwrap()
                .iter()
                .find(|edge| edge["to"] == 8)
                .unwrap()["from"],
            source
        );
    }
    let rack_oscillator = include_bytes!(
        "../../../projects/graph-workspace/authored-rack-module-host-oscillator.json"
    );
    assert_eq!(send_import(rack_oscillator), kResultOk);
    for _ in 0..12 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    assert!(left.iter().any(|sample| sample.abs() > 0.001));
    let oscillator_saved: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(
        oscillator_saved["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|control| control["path"] == "/rack_host/module/index")
            .unwrap()["value"],
        1
    );
    assert_eq!(
        oscillator_saved["signal"]["connections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|edge| edge["to"] == 3)
            .unwrap()["from"],
        38
    );
    let rack_voice =
        include_bytes!("../../../projects/graph-workspace/authored-rack-module-host-voice.json");
    assert_eq!(send_import(rack_voice), kResultOk);
    for _ in 0..12 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    assert!(left.iter().any(|sample| sample.abs() > 0.001));
    let voice_saved: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    let saved_pitch = voice_saved["signal"]["initialParameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["nodeId"] == 28 && entry["id"] == 1)
        .unwrap()["value"]
        .as_f64()
        .unwrap();
    assert!((saved_pitch - 622.2539674441618).abs() < 0.001);
    let vocoder =
        include_bytes!("../../../projects/graph-workspace/authored-phase-vocoder-chain.json");
    assert_eq!(send_import(vocoder), kResultOk);
    for _ in 0..64 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    assert!(left.iter().any(|sample| sample.abs() > 0.01));
    let vocoder_saved: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(
        vocoder_saved["signal"]["initialParameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["nodeId"] == 5 && entry["id"] == 4)
            .unwrap()["value"]
            .as_f64(),
        Some(9.0)
    );
    let rack_sample =
        include_bytes!("../../../projects/graph-workspace/authored-rack-sample-eight-voice.json");
    assert_eq!(send_import(rack_sample), kResultOk);
    assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    let sample_saved: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(sample_saved["assets"].as_array().unwrap().len(), 1);
    assert_eq!(sample_saved["sampleBindings"].as_array().unwrap().len(), 7);
    let rack_sample_host =
        include_bytes!("../../../projects/graph-workspace/authored-rack-module-host-sample.json");
    assert_eq!(send_import(rack_sample_host), kResultOk);
    assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    let rack_sample_saved: serde_json::Value =
        serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
    assert_eq!(
        rack_sample_saved["signal"]["nodes"]
            .as_array()
            .unwrap()
            .len(),
        68
    );
    assert_eq!(
        rack_sample_saved["sampleBindings"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    assert_eq!(
        rack_sample_saved["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["path"] == "/rack_host/module/index")
            .unwrap()["value"],
        2
    );
    assert_eq!(send_import(b"{invalid"), kResultFalse);
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
    assert_eq!(unsafe { reference_component.setActive(0) }, kResultOk);
}

#[test]
fn vst3_editor_route_message_returns_generation_and_published_status() {
    let authored = include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
    let component = GraphProcessor::new();
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    assert_eq!(component.restore_bytes(authored.to_vec()), kResultOk);
    component.publish_pending();
    let message = capture_message("manifold.graph.route.v1");
    let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }.unwrap();
    let request = br#"{"to":6,"input":"cv","from":5,"output":"uni"}"#;
    assert_eq!(
        unsafe {
            attributes.setBinary(
                c"route".as_ptr(),
                request.as_ptr().cast(),
                request.len() as u32,
            )
        },
        kResultOk
    );
    assert_eq!(unsafe { component.notify(message.as_ptr()) }, kResultOk);
    let mut data: *const c_void = std::ptr::null();
    let mut size = 0;
    assert_eq!(
        unsafe { attributes.getBinary(c"generation".as_ptr(), &mut data, &mut size) },
        kResultOk
    );
    assert_eq!(size, 8);
    let generation = u64::from_le_bytes(
        unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 8) }
            .try_into()
            .unwrap(),
    );
    let query = capture_message("manifold.graph.route.status.v1");
    let query_attrs = unsafe { ComRef::from_raw(query.getAttributes()) }.unwrap();
    assert_eq!(
        unsafe {
            query_attrs.setBinary(
                c"generation".as_ptr(),
                generation.to_le_bytes().as_ptr().cast(),
                8,
            )
        },
        kResultOk
    );
    assert_eq!(unsafe { component.notify(query.as_ptr()) }, kResultOk);
    assert_eq!(
        unsafe { query_attrs.getBinary(c"status".as_ptr(), &mut data, &mut size) },
        kResultOk
    );
    assert_eq!(unsafe { *data.cast::<u8>() }, 0);
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn vst3_note_event_matches_native_graph_output() {
    let component = GraphProcessor::new();
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);

    let mut note: Event = unsafe { std::mem::zeroed() };
    note.busIndex = 0;
    note.sampleOffset = 16;
    note.r#type = Event_::EventTypes_::kNoteOnEvent as u16;
    note.__field0.noteOn = NoteOnEvent {
        channel: 0,
        pitch: 60,
        tuning: 0.,
        velocity: 1.,
        length: 0,
        noteId: 1,
    };
    let list = ComWrapper::new(TestEvents(vec![note]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    let mut left = [0_f32; 128];
    let mut right = [0_f32; 128];
    let mut output_channels = [left.as_mut_ptr(), right.as_mut_ptr()];
    let mut output_bus = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: output_channels.as_mut_ptr(),
        },
    };
    let mut data = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        numSamples: 128,
        numInputs: 0,
        numOutputs: 1,
        inputs: null_mut(),
        outputs: &mut output_bus,
        inputParameterChanges: null_mut(),
        outputParameterChanges: null_mut(),
        inputEvents: list.as_ptr(),
        outputEvents: null_mut(),
        processContext: null_mut(),
    };
    assert_eq!(unsafe { component.process(&mut data) }, kResultOk);

    let project = NativeProject::parse(DEFAULT_PROJECT).unwrap();
    let mut reference = project.prepare_with_state(48_000., 128).unwrap();
    let mut reference_buffers = HostBuffers::prepare(128);
    let mut expected_left = [0_f32; 128];
    let mut expected_right = [0_f32; 128];
    unsafe {
        reference_buffers.render(
            &mut reference.processor,
            RawHostBlock {
                frames: 128,
                main: [std::ptr::null(), std::ptr::null()],
                sidechain: [std::ptr::null(), std::ptr::null()],
                output: [expected_left.as_mut_ptr(), expected_right.as_mut_ptr()],
                events: &[TimedEvent {
                    offset: 16,
                    node: 4,
                    kind: EventKind::NoteOn {
                        channel: 0,
                        note: 60,
                        velocity: 127,
                    },
                }],
                automation: &[],
            },
        )
    }
    .unwrap();
    assert_eq!(left, expected_left);
    assert_eq!(right, expected_right);
    assert!(left.iter().any(|sample| sample.abs() > 0.001));
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn vst3_audio_callback_captures_sidechain_and_publishes_portable_sample() {
    let component = GraphProcessor::new();
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    let authored =
        include_bytes!("../../../projects/graph-workspace/retrospective-multisource.json");
    assert_eq!(component.restore_bytes(authored.to_vec()), kResultOk);
    component.sidechain_active.store(true, Ordering::Release);
    let mut main_left = [0.25_f32; 128];
    let mut main_right = [0.25_f32; 128];
    let mut side_left = [-0.5_f32; 128];
    let mut side_right = [-0.5_f32; 128];
    let mut main_channels = [main_left.as_mut_ptr(), main_right.as_mut_ptr()];
    let mut side_channels = [side_left.as_mut_ptr(), side_right.as_mut_ptr()];
    let mut inputs = [
        AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: main_channels.as_mut_ptr(),
            },
        },
        AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: side_channels.as_mut_ptr(),
            },
        },
    ];
    let mut left = [0_f32; 128];
    let mut right = [0_f32; 128];
    let mut output_channels = [left.as_mut_ptr(), right.as_mut_ptr()];
    let mut output = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: output_channels.as_mut_ptr(),
        },
    };
    let mut data = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        numSamples: 128,
        numInputs: 2,
        numOutputs: 1,
        inputs: inputs.as_mut_ptr(),
        outputs: &mut output,
        inputParameterChanges: null_mut(),
        outputParameterChanges: null_mut(),
        inputEvents: null_mut(),
        outputEvents: null_mut(),
        processContext: null_mut(),
    };
    for _ in 0..75 {
        assert_eq!(
            callback_heap::measure(|| unsafe { component.process(&mut data) }),
            kResultOk
        );
    }
    assert!(!component.request_capture(10, 1_440_001));
    let start = capture_message("manifold.graph.capture.start.v1");
    let start_attributes = unsafe { ComRef::from_raw(start.getAttributes()) }.unwrap();
    let mut request = [0_u8; 12];
    request[..4].copy_from_slice(&10_u32.to_le_bytes());
    request[4..].copy_from_slice(&0.2_f64.to_le_bytes());
    assert_eq!(
        unsafe { start_attributes.setBinary(c"request".as_ptr(), request.as_ptr().cast(), 12) },
        kResultOk
    );
    assert_eq!(unsafe { component.notify(start.as_ptr()) }, kResultOk);
    assert!(!component.request_capture(6, 9_600));
    let mut published = false;
    for _ in 0..100 {
        assert_eq!(
            callback_heap::measure(|| unsafe { component.process(&mut data) }),
            kResultOk
        );
        let finish = capture_message("manifold.graph.capture.finish.v1");
        let attributes = unsafe { ComRef::from_raw(finish.getAttributes()) }.unwrap();
        let instrument = 5_u32.to_le_bytes();
        assert_eq!(
            unsafe { attributes.setBinary(c"instrument".as_ptr(), instrument.as_ptr().cast(), 4) },
            kResultOk
        );
        assert_eq!(unsafe { component.notify(finish.as_ptr()) }, kResultOk);
        let mut status_data: *const c_void = std::ptr::null();
        let mut status_size = 0;
        assert_eq!(
            unsafe { attributes.getBinary(c"status".as_ptr(), &mut status_data, &mut status_size) },
            kResultOk
        );
        assert_eq!(status_size, 1);
        let status = unsafe { *(status_data.cast::<u8>()) };
        assert_ne!(status, 2, "capture rejected");
        if status == 1 {
            let mut project_data: *const c_void = std::ptr::null();
            let mut project_size = 0;
            assert_eq!(
                unsafe {
                    attributes.getBinary(c"project".as_ptr(), &mut project_data, &mut project_size)
                },
                kResultOk
            );
            assert!(
                NativeProject::parse(unsafe {
                    std::slice::from_raw_parts(project_data.cast::<u8>(), project_size as usize)
                })
                .is_ok()
            );
            published = true;
            break;
        }
    }
    assert!(published);
    let saved = component.capture_state().unwrap();
    let document: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(document["signal"]["selectedCaptureNodeId"], 10);
    assert_eq!(document["assets"][0]["frames"], 9_600);
    let mut note: Event = unsafe { std::mem::zeroed() };
    note.busIndex = 0;
    note.r#type = Event_::EventTypes_::kNoteOnEvent as u16;
    note.__field0.noteOn = NoteOnEvent {
        channel: 0,
        pitch: 60,
        tuning: 0.,
        velocity: 1.,
        length: 0,
        noteId: 1,
    };
    let list = ComWrapper::new(TestEvents(vec![note]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    data.inputEvents = list.as_ptr();
    assert_eq!(
        callback_heap::measure(|| unsafe { component.process(&mut data) }),
        kResultOk
    );
    assert!(left.iter().any(|sample| *sample < -0.01));
    data.inputEvents = null_mut();
    let mailbox = component.capture_mailbox().unwrap();
    assert!(mailbox.request(10, 9_600));
    let mut second = None;
    for _ in 0..100 {
        assert_eq!(
            callback_heap::measure(|| unsafe { component.process(&mut data) }),
            kResultOk
        );
        if let Some(result) = mailbox.take() {
            second = Some(result.unwrap());
            break;
        }
    }
    let second = second.expect("second capture completed");
    assert_eq!(
        second.stereo()[0],
        -2.0,
        "the prior sidechain ring survived publication"
    );
    drop(second);
    let arm = capture_message("manifold.graph.capture.free.arm.v1");
    let arm_attributes = unsafe { ComRef::from_raw(arm.getAttributes()) }.unwrap();
    let node = 10_u32.to_le_bytes();
    assert_eq!(
        unsafe { arm_attributes.setBinary(c"node".as_ptr(), node.as_ptr().cast(), 4) },
        kResultOk
    );
    assert_eq!(unsafe { component.notify(arm.as_ptr()) }, kResultOk);
    assert_eq!(
        callback_heap::measure(|| unsafe { component.process(&mut data) }),
        kResultOk
    );
    let old_runtime = component.current.load(Ordering::Acquire);
    let old_mailbox = component.capture_mailbox().unwrap();
    let mut edited: serde_json::Value =
        serde_json::from_slice(&component.capture_state().unwrap()).unwrap();
    for node in edited["signal"]["nodes"].as_array_mut().unwrap() {
        if node["type"] == "retrospective-capture" {
            node["a"] = serde_json::json!(31);
        }
        if node["id"] == 9 {
            node["a"] = serde_json::json!(2);
        }
    }
    assert_eq!(
        component.restore_graph_with_parameter_baseline(
            serde_json::to_vec(&edited).unwrap(),
            true,
            PackageUpdate::Preserve,
            None,
            None
        ),
        kResultOk
    );
    assert!(!component.pending.load(Ordering::Acquire).is_null());
    assert!(Arc::ptr_eq(
        &old_mailbox,
        &component.capture_mailbox().unwrap()
    ));
    for _ in 0..2 {
        assert_eq!(
            callback_heap::measure(|| unsafe { component.process(&mut data) }),
            kResultOk
        );
        assert_eq!(
            component.current.load(Ordering::Acquire),
            old_runtime,
            "armed take keeps its audio owner"
        );
    }

    let stop = capture_message("manifold.graph.capture.free.stop.v1");
    let stop_attributes = unsafe { ComRef::from_raw(stop.getAttributes()) }.unwrap();
    assert_eq!(
        unsafe { stop_attributes.setBinary(c"node".as_ptr(), node.as_ptr().cast(), 4) },
        kResultOk
    );
    assert_eq!(unsafe { component.notify(stop.as_ptr()) }, kResultOk);
    let mut free_published = false;
    for _ in 0..100 {
        assert_eq!(
            callback_heap::measure(|| unsafe { component.process(&mut data) }),
            kResultOk
        );
        if let Some(result) = component.finish_capture(5, "VST3 free take") {
            assert!(result);
            free_published = true;
            break;
        }
    }
    assert!(free_published);
    let free_state: serde_json::Value =
        serde_json::from_slice(&component.capture_state().unwrap()).unwrap();
    assert_eq!(free_state["signal"]["captureWindowMode"], "free");
    assert_eq!(free_state["assets"][0]["frames"], 384);
    assert_eq!(
        free_state["signal"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == 9)
            .unwrap()["a"],
        2,
        "capture completion preserves the concurrent graph edit"
    );
    use base64::Engine as _;
    let pcm = base64::engine::general_purpose::STANDARD
        .decode(free_state["assets"][0]["pcmF32Base64"].as_str().unwrap())
        .unwrap();
    assert_eq!(pcm.len(), 384 * 2 * 4);
    assert!(
        pcm.as_chunks::<4>()
            .0
            .iter()
            .all(|sample| f32::from_le_bytes(*sample) == -2.0),
        "the whole take comes from the old running sidechain, not the staged gain"
    );
    assert!(
        !old_mailbox.request(10, 128),
        "retired mailbox rejects stale control handles"
    );
    assert_eq!(
        callback_heap::measure(|| unsafe { component.process(&mut data) }),
        kResultOk
    );
    let adopted_mailbox = component.capture_mailbox().unwrap();
    assert_eq!(adopted_mailbox.max_frames(), 31 * 48_000);
    assert!(!Arc::ptr_eq(&old_mailbox, &adopted_mailbox));
    assert_eq!(component.restore_bytes(authored.to_vec()), kResultOk);
    assert_eq!(
        callback_heap::measure(|| unsafe { component.process(&mut data) }),
        kResultOk
    );
    let fresh_mailbox = component.capture_mailbox().unwrap();
    assert!(fresh_mailbox.request(10, 9_600));
    let mut fresh = None;
    for _ in 0..100 {
        assert_eq!(
            callback_heap::measure(|| unsafe { component.process(&mut data) }),
            kResultOk
        );
        if let Some(result) = fresh_mailbox.take() {
            fresh = Some(result.unwrap());
            break;
        }
    }
    assert_eq!(
        fresh.expect("import capture completed").stereo()[0],
        0.0,
        "a separate project import starts fresh capture history"
    );
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn vst3_reports_pdc_latency_for_phase_vocoder_and_frequency_shift() {
    let make = |node_type: &str| {
        let mut ws = manifold_native::author::GraphWorkspace::new();
        ws.add(2, node_type).unwrap();
        ws.connect(1, "out", 2, "audio").unwrap();
        ws.connect(2, "out", 3, "in").unwrap();
        ws.to_project_json().unwrap()
    };
    let component = GraphProcessor::new();
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 256,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);

    assert_eq!(component.restore_bytes(make("phase-vocoder")), kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    assert_eq!(
        unsafe { component.getLatencySamples() },
        2048,
        "VST3 getLatencySamples must report 2048 for phase-vocoder"
    );
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);

    assert_eq!(component.restore_bytes(make("frequency-shift")), kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    assert_eq!(
        unsafe { component.getLatencySamples() },
        32,
        "VST3 getLatencySamples must report 32 for frequency-shift"
    );
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn vst3_imidi_mapping_routes_cc_pitch_bend_and_channel_pressure_to_graph() {
    // Query IMidiMapping on GraphController for CC1 (Mod Wheel), kAfterTouch (128),
    // and kPitchBend (129) on bus 0, channel 0.
    let controller = GraphController::new();
    let mut cc1_id: ParamID = 0;
    let mut bend_id: ParamID = 0;
    let mut pressure_id: ParamID = 0;
    assert_eq!(
        unsafe { controller.getMidiControllerAssignment(0, 0, 1, &mut cc1_id) },
        kResultOk
    );
    assert_eq!(
        unsafe {
            controller.getMidiControllerAssignment(
                0,
                0,
                crate::graph_contract::MIDI_CTRL_AFTERTOUCH,
                &mut pressure_id,
            )
        },
        kResultOk
    );
    assert_eq!(
        unsafe {
            controller.getMidiControllerAssignment(
                0,
                0,
                crate::graph_contract::MIDI_CTRL_PITCH_BEND,
                &mut bend_id,
            )
        },
        kResultOk
    );
    assert_ne!(cc1_id, bend_id);
    assert_ne!(bend_id, pressure_id);

    // Build a graph with midi-input -> midi-bend & midi-cc -> attenuverter-bias (metered).
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "midi-input").unwrap();
    ws.add(5, "midi-bend").unwrap();
    ws.add(6, "midi-cc").unwrap();
    ws.add(7, "attenuverter-bias").unwrap();
    ws.add(8, "attenuverter-bias").unwrap();
    ws.add(9, "gain").unwrap();
    ws.add(10, "gain").unwrap();
    ws.connect(1, "out", 9, "audio").unwrap();
    ws.connect(9, "out", 10, "audio").unwrap();
    ws.connect(10, "out", 3, "in").unwrap();
    ws.connect(4, "out", 5, "midi").unwrap();
    ws.connect(4, "out", 6, "midi").unwrap();
    ws.connect(5, "out", 7, "cv").unwrap();
    ws.connect(6, "out", 8, "cv").unwrap();
    ws.connect(7, "out", 9, "parameter:0").unwrap();
    ws.connect(8, "out", 10, "parameter:0").unwrap();
    ws.set_parameter(6, 0, 1.0).unwrap(); // CC1
    let bytes = ws.to_project_json().unwrap();

    let component = GraphProcessor::new();
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(component.restore_bytes(bytes), kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);

    // Build a raw IParameterChanges carrying the mapped CC1=1.0 and PitchBend=1.0 IDs.
    struct RawQueue {
        id: u32,
        value: f64,
    }
    impl Class for RawQueue {
        type Interfaces = (IParamValueQueue,);
    }
    impl IParamValueQueueTrait for RawQueue {
        unsafe fn getParameterId(&self) -> u32 {
            self.id
        }
        unsafe fn getPointCount(&self) -> i32 {
            1
        }
        unsafe fn getPoint(&self, index: i32, offset: *mut i32, value: *mut f64) -> tresult {
            if index != 0 || offset.is_null() || value.is_null() {
                return kInvalidArgument;
            }
            unsafe {
                *offset = 0;
                *value = self.value;
            }
            kResultOk
        }
        unsafe fn addPoint(&self, _: i32, _: f64, _: *mut i32) -> tresult {
            kNotImplemented
        }
    }
    struct MultiChanges {
        queues: Vec<ComPtr<IParamValueQueue>>,
    }
    impl Class for MultiChanges {
        type Interfaces = (IParameterChanges,);
    }
    impl IParameterChangesTrait for MultiChanges {
        unsafe fn getParameterCount(&self) -> i32 {
            self.queues.len() as i32
        }
        unsafe fn getParameterData(&self, index: i32) -> *mut IParamValueQueue {
            self.queues
                .get(index as usize)
                .map_or(null_mut(), |q| q.as_ptr())
        }
        unsafe fn addParameterData(&self, _: *const u32, _: *mut i32) -> *mut IParamValueQueue {
            null_mut()
        }
    }
    let changes = ComWrapper::new(MultiChanges {
        queues: vec![
            ComWrapper::new(RawQueue {
                id: bend_id,
                value: 1.0,
            })
            .to_com_ptr::<IParamValueQueue>()
            .unwrap(),
            ComWrapper::new(RawQueue {
                id: cc1_id,
                value: 1.0,
            })
            .to_com_ptr::<IParamValueQueue>()
            .unwrap(),
            ComWrapper::new(RawQueue {
                id: pressure_id,
                value: 0.75,
            })
            .to_com_ptr::<IParamValueQueue>()
            .unwrap(),
        ],
    })
    .to_com_ptr::<IParameterChanges>()
    .unwrap();

    render_package_block_automated(&component, Some(&changes));
    let runtime = unsafe { &*component.current.load(Ordering::Acquire) };
    let bend_val = runtime.prepared.processor.node_meter(7, 0).unwrap();
    let cc_val = runtime.prepared.processor.node_meter(8, 0).unwrap();
    assert!(
        bend_val > 0.2,
        "VST3 IMidiMapping PitchBend must drive midi-bend > 0.2, got {bend_val}"
    );
    assert!(
        cc_val > 0.2,
        "VST3 IMidiMapping CC1 must drive midi-cc > 0.2, got {cc_val}"
    );
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn vst3_bypass_parameter_passes_dry_audio_and_stateless_graph_has_zero_tail() {
    use vst3::ComWrapper;
    use vst3::Steinberg::Vst::{
        IParamValueQueue, IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait,
        ParameterInfo, ParameterInfo_,
    };

    // Simple stateless gain=0.0 graph: normal processing outputs silence,
    // bypass=1.0 must pass dry input through bit-identically, and tail == 0.
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "gain").unwrap();
    ws.connect(1, "out", 4, "audio").unwrap();
    ws.connect(4, "out", 3, "in").unwrap();
    ws.set_parameter(4, 0, 0.0).unwrap();
    let bytes = ws.to_project_json().unwrap();
    let controller = GraphController::new();
    let count = unsafe { controller.getParameterCount() };
    let mut info: ParameterInfo = unsafe { std::mem::zeroed() };
    let mut found_bypass = false;
    for idx in 0..count {
        assert_eq!(
            unsafe { controller.getParameterInfo(idx, &mut info) },
            kResultOk
        );
        if info.id == crate::graph_contract::BYPASS_PARAM_ID {
            found_bypass = true;
            break;
        }
    }
    assert!(found_bypass, "bypass parameter must be registered");
    assert_eq!(info.id, crate::graph_contract::BYPASS_PARAM_ID);
    assert_ne!(info.flags & ParameterInfo_::ParameterFlags_::kIsBypass, 0);

    let component = GraphProcessor::new();
    assert_eq!(component.restore_bytes(bytes), kResultOk);
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 64,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);

    // Stateless gain graph reports exact 0-sample tail.
    let rt = unsafe { &*component.current.load(Ordering::Acquire) };
    assert_eq!(rt.prepared.processor.tail_samples(), Some(0));

    struct BypassQueue(f64);
    impl vst3::Class for BypassQueue {
        type Interfaces = (IParamValueQueue,);
    }
    impl IParamValueQueueTrait for BypassQueue {
        unsafe fn getParameterId(&self) -> u32 {
            crate::graph_contract::BYPASS_PARAM_ID
        }
        unsafe fn getPointCount(&self) -> i32 {
            1
        }
        unsafe fn getPoint(&self, _: i32, offset: *mut i32, value: *mut f64) -> tresult {
            unsafe {
                *offset = 0;
                *value = self.0;
            }
            kResultOk
        }
        unsafe fn addPoint(&self, _: i32, _: f64, _: *mut i32) -> tresult {
            kResultFalse
        }
    }
    struct OneChange(ComPtr<IParamValueQueue>);
    impl vst3::Class for OneChange {
        type Interfaces = (IParameterChanges,);
    }
    impl IParameterChangesTrait for OneChange {
        unsafe fn getParameterCount(&self) -> i32 {
            1
        }
        unsafe fn getParameterData(&self, _: i32) -> *mut IParamValueQueue {
            self.0.as_ptr()
        }
        unsafe fn addParameterData(&self, _: *const u32, _: *mut i32) -> *mut IParamValueQueue {
            std::ptr::null_mut()
        }
    }

    let bypass_on = ComWrapper::new(OneChange(
        ComWrapper::new(BypassQueue(1.0))
            .to_com_ptr::<IParamValueQueue>()
            .unwrap(),
    ))
    .to_com_ptr::<IParameterChanges>()
    .unwrap();

    let (in_l, in_r) = ([0.42_f32; 64], [-0.25_f32; 64]);
    let (mut out_l, mut out_r) = ([0.0_f32; 64], [0.0_f32; 64]);
    let mut in_ptrs = [in_l.as_ptr() as *mut f32, in_r.as_ptr() as *mut f32];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let mut in_bus = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: in_ptrs.as_mut_ptr(),
        },
    };
    let mut out_bus = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: out_ptrs.as_mut_ptr(),
        },
    };
    let mut data = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        numSamples: 64,
        numInputs: 1,
        numOutputs: 1,
        inputs: &mut in_bus,
        outputs: &mut out_bus,
        inputParameterChanges: bypass_on.as_ptr(),
        outputParameterChanges: std::ptr::null_mut(),
        inputEvents: std::ptr::null_mut(),
        outputEvents: std::ptr::null_mut(),
        processContext: std::ptr::null_mut(),
    };
    // First 64-sample block ramps smoothly (5 ms clickless crossfade, zero hard click).
    assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    assert!(out_l[0] < 0.01 && out_l[63] > out_l[0]);
    for w in out_l.windows(2) {
        assert!((w[1] - w[0]).abs() < 0.01, "bypass ramp must be clickless");
    }
    // After 5 ms (240 samples at 48 kHz = 4 more 64-sample blocks), output is exact dry passthrough.
    data.inputParameterChanges = std::ptr::null_mut();
    for _ in 0..4 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    assert_eq!(out_l, in_l);
    assert_eq!(out_r, in_r);
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn vst3_bypass_parameter_passes_dry_audio_on_explicit_stereo_io_layout() {
    use vst3::ComWrapper;
    use vst3::Steinberg::Vst::{
        IParamValueQueue, IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait,
    };

    // Explicit IoLayout stereo gain=0.0 graph (modern Device authoring shape):
    // bypass=1.0 must crossfade clicklessly and pass dry [0.42, -0.25] through.
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "gain").unwrap();
    ws.connect(1, "out", 4, "audio").unwrap();
    ws.connect(4, "out", 3, "in").unwrap();
    ws.set_parameter(4, 0, 0.0).unwrap();
    ws.set_io_layout(manifold_core::io::IoLayout {
        version: 1,
        inputs: vec![manifold_core::io::AudioBus {
            id: "main".into(),
            name: "Main In".into(),
            channels: 2,
            optional: false,
        }],
        outputs: vec![manifold_core::io::AudioBus {
            id: "main".into(),
            name: "Main Out".into(),
            channels: 2,
            optional: false,
        }],
        input_bindings: vec![manifold_core::io::InputBinding {
            node: 1,
            channels: [
                Some(manifold_core::io::InputChannel { bus: 0, channel: 0 }),
                Some(manifold_core::io::InputChannel { bus: 0, channel: 1 }),
            ],
        }],
        output_bindings: vec![
            Some(manifold_core::io::OutputChannel {
                node: 4,
                port: 0,
                channel: 0,
            }),
            Some(manifold_core::io::OutputChannel {
                node: 4,
                port: 0,
                channel: 1,
            }),
        ],
    })
    .unwrap();
    let bytes = ws.to_project_json().unwrap();
    let component = GraphProcessor::new();
    assert_eq!(component.restore_bytes(bytes), kResultOk);
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 64,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);

    struct BypassQueue(f64);
    impl vst3::Class for BypassQueue {
        type Interfaces = (IParamValueQueue,);
    }
    impl IParamValueQueueTrait for BypassQueue {
        unsafe fn getParameterId(&self) -> u32 {
            crate::graph_contract::BYPASS_PARAM_ID
        }
        unsafe fn getPointCount(&self) -> i32 {
            1
        }
        unsafe fn getPoint(&self, _: i32, offset: *mut i32, value: *mut f64) -> tresult {
            unsafe {
                *offset = 0;
                *value = self.0;
            }
            kResultOk
        }
        unsafe fn addPoint(&self, _: i32, _: f64, _: *mut i32) -> tresult {
            kResultFalse
        }
    }
    struct OneChange(ComPtr<IParamValueQueue>);
    impl vst3::Class for OneChange {
        type Interfaces = (IParameterChanges,);
    }
    impl IParameterChangesTrait for OneChange {
        unsafe fn getParameterCount(&self) -> i32 {
            1
        }
        unsafe fn getParameterData(&self, _: i32) -> *mut IParamValueQueue {
            self.0.as_ptr()
        }
        unsafe fn addParameterData(&self, _: *const u32, _: *mut i32) -> *mut IParamValueQueue {
            std::ptr::null_mut()
        }
    }

    let bypass_on = ComWrapper::new(OneChange(
        ComWrapper::new(BypassQueue(1.0))
            .to_com_ptr::<IParamValueQueue>()
            .unwrap(),
    ))
    .to_com_ptr::<IParameterChanges>()
    .unwrap();

    let (in_l, in_r) = ([0.42_f32; 64], [-0.25_f32; 64]);
    let (mut out_l, mut out_r) = ([0.0_f32; 64], [0.0_f32; 64]);
    let mut in_ptrs = [in_l.as_ptr() as *mut f32, in_r.as_ptr() as *mut f32];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let mut in_bus = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: in_ptrs.as_mut_ptr(),
        },
    };
    let mut out_bus = AudioBusBuffers {
        numChannels: 2,
        silenceFlags: 0,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: out_ptrs.as_mut_ptr(),
        },
    };
    let mut data = ProcessData {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        numSamples: 64,
        numInputs: 1,
        numOutputs: 1,
        inputs: &mut in_bus,
        outputs: &mut out_bus,
        inputParameterChanges: bypass_on.as_ptr(),
        outputParameterChanges: std::ptr::null_mut(),
        inputEvents: std::ptr::null_mut(),
        outputEvents: std::ptr::null_mut(),
        processContext: std::ptr::null_mut(),
    };

    assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    assert!(out_l[0] < 0.01 && out_l[63] > out_l[0]);
    for w in out_l.windows(2) {
        assert!((w[1] - w[0]).abs() < 0.01, "bypass ramp must be clickless");
    }
    data.inputParameterChanges = std::ptr::null_mut();
    for _ in 0..4 {
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }
    assert_eq!(out_l, in_l);
    assert_eq!(out_r, in_r);
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn vst3_midi_output_emits_note_on_id_note_off_id_and_panic() {
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "midi-input").unwrap();
    ws.add(5, "midi-output").unwrap();
    ws.connect(1, "out", 3, "in").unwrap();
    ws.connect(4, "out", 5, "midi").unwrap();
    let bytes = ws.to_project_json().unwrap();

    let component = GraphProcessor::new();
    assert_eq!(component.restore_bytes(bytes), kResultOk);
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 64,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);

    struct RecordingEvents(std::sync::Mutex<Vec<Event>>);
    impl Class for RecordingEvents {
        type Interfaces = (IEventList,);
    }
    impl IEventListTrait for RecordingEvents {
        unsafe fn getEventCount(&self) -> i32 {
            self.0.lock().unwrap().len() as i32
        }
        unsafe fn getEvent(&self, index: i32, event: *mut Event) -> tresult {
            let guard = self.0.lock().unwrap();
            let Some(val) = guard.get(index as usize) else {
                return kInvalidArgument;
            };
            unsafe { *event = *val };
            kResultOk
        }
        unsafe fn addEvent(&self, event: *mut Event) -> tresult {
            if event.is_null() {
                return kInvalidArgument;
            }
            self.0.lock().unwrap().push(unsafe { *event });
            kResultOk
        }
    }

    let recorded = ComWrapper::new(RecordingEvents(std::sync::Mutex::new(Vec::new())));
    let out_ptr = recorded.to_com_ptr::<IEventList>().unwrap();

    // Prime the compiled runtime directly with extended MIDI output events and run emit_midi_output_events.
    let rt = unsafe { &mut *component.current.load(Ordering::Acquire) };
    let mut out_l = [0.0f32; 64];
    let mut out_r = [0.0f32; 64];
    let silence = [0.0f32; 64];
    let timed = [
        manifold_core::events::TimedEvent {
            offset: 2,
            node: 4,
            kind: EventKind::NoteOnId {
                channel: 1,
                note: 64,
                note_id: 4242,
                velocity: 0.75,
            },
        },
        manifold_core::events::TimedEvent {
            offset: 10,
            node: 4,
            kind: EventKind::NoteOffId {
                channel: 1,
                note: 64,
                note_id: 4242,
            },
        },
        manifold_core::events::TimedEvent {
            offset: 16,
            node: 4,
            kind: EventKind::Panic,
        },
        manifold_core::events::TimedEvent {
            offset: 20,
            node: 4,
            kind: EventKind::AllNotesOff,
        },
    ];
    rt.prepared
        .processor
        .process(manifold_native::AudioBlock {
            main: Some([&silence, &silence]),
            sidechain: None,
            output: [&mut out_l, &mut out_r],
            events: &timed,
        })
        .unwrap();
    unsafe { emit_vst3_midi_output_events(out_ptr.as_ptr(), rt) };

    let events = recorded.0.lock().unwrap();
    assert_eq!(events.len(), 4, "all 4 MIDI output events must be emitted");
    unsafe {
        assert_eq!(events[0].r#type, Event_::EventTypes_::kNoteOnEvent as u16);
        assert_eq!(events[0].sampleOffset, 2);
        assert_eq!(events[0].__field0.noteOn.channel, 1);
        assert_eq!(events[0].__field0.noteOn.pitch, 64);
        assert_eq!(events[0].__field0.noteOn.noteId, 4242);
        assert!((events[0].__field0.noteOn.velocity - 0.75).abs() < 1e-6);

        assert_eq!(events[1].r#type, Event_::EventTypes_::kNoteOffEvent as u16);
        assert_eq!(events[1].sampleOffset, 10);
        assert_eq!(events[1].__field0.noteOff.noteId, 4242);

        assert_eq!(
            events[2].r#type,
            Event_::EventTypes_::kLegacyMIDICCOutEvent as u16
        );
        assert_eq!(events[2].sampleOffset, 16);
        assert_eq!(events[2].__field0.midiCCOut.controlNumber, 120);

        assert_eq!(
            events[3].r#type,
            Event_::EventTypes_::kLegacyMIDICCOutEvent as u16
        );
        assert_eq!(events[3].sampleOffset, 20);
        assert_eq!(events[3].__field0.midiCCOut.controlNumber, 123);
    }
    drop(events);
    recorded.0.lock().unwrap().clear();
    // Exercise the VST3 input conversion too. A pair of overlapping IDs
    // must survive a note-scoped tuning change (0.55 = +12 semitones).
    let mut on: Event = unsafe { std::mem::zeroed() };
    on.r#type = Event_::EventTypes_::kNoteOnEvent as u16;
    on.__field0.noteOn = NoteOnEvent {
        channel: 1,
        pitch: 61,
        tuning: 0.0,
        velocity: 0.75,
        length: 0,
        noteId: 3001,
    };
    let mut second = on;
    second.sampleOffset = 3;
    second.__field0.noteOn.noteId = 3002;
    let mut gesture: Event = unsafe { std::mem::zeroed() };
    gesture.r#type = Event_::EventTypes_::kNoteExpressionValueEvent as u16;
    gesture.sampleOffset = 19;
    gesture.__field0.noteExpressionValue = NoteExpressionValueEvent {
        typeId: 2,
        noteId: 3002,
        value: 0.55,
    };
    let mut off: Event = unsafe { std::mem::zeroed() };
    off.sampleOffset = 41;
    off.r#type = Event_::EventTypes_::kNoteOffEvent as u16;
    off.__field0.noteOff = NoteOffEvent {
        channel: 1,
        pitch: 61,
        tuning: 0.0,
        velocity: 0.0,
        noteId: 3001,
    };
    let input = ComWrapper::new(TestEvents(vec![on, second, gesture, off]))
        .to_com_ptr::<IEventList>()
        .unwrap();
    rt.events.clear();
    assert!(unsafe { collect_events(input.as_ptr(), 64, rt) });
    assert!(matches!(rt.events[2].kind,EventKind::NoteExpressionId{
        expression_id:2, note_id:3002, value, .. } if (value-12.).abs()<1e-9));
    rt.prepared
        .processor
        .process(manifold_native::AudioBlock {
            main: Some([&silence, &silence]),
            sidechain: None,
            output: [&mut out_l, &mut out_r],
            events: &rt.events,
        })
        .unwrap();
    unsafe { emit_vst3_midi_output_events(out_ptr.as_ptr(), rt) };
    let events = recorded.0.lock().unwrap();
    assert_eq!(events.len(), 4);
    assert_eq!(
        events[2].r#type,
        Event_::EventTypes_::kNoteExpressionValueEvent as u16
    );
    assert_eq!(events[2].sampleOffset, 19);
    unsafe {
        assert_eq!(events[0].__field0.noteOn.noteId, 3001);
        assert_eq!(events[1].__field0.noteOn.noteId, 3002);
        assert_eq!(events[2].__field0.noteExpressionValue.noteId, 3002);
        assert!((events[2].__field0.noteExpressionValue.value - 0.55).abs() < 1e-10);
        assert_eq!(events[3].__field0.noteOff.noteId, 3001);
    }
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn vst3_ipc_parity_handles_mod_routes_presets_resources_commands_and_telemetry() {
    use manifold_plugin_host::editor::{ModRouteEdit, NodeResourceUpload};

    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "gain").unwrap();
    ws.add(5, "control-value").unwrap();
    ws.add(6, "mseg").unwrap();
    ws.connect(1, "out", 4, "audio").unwrap();
    ws.connect(4, "out", 3, "in").unwrap();
    ws.set_parameter(4, 0, 0.25).unwrap();
    ws.set_parameter(5, 0, 1.0).unwrap();
    ws.register_parameter("/gain", 4, 0, 0.0, 2.0, 0.25)
        .unwrap();
    ws.bind_host_slot(0, 4, 0).unwrap();
    let mut project_json: serde_json::Value =
        serde_json::from_slice(&ws.to_project_json().unwrap()).unwrap();
    project_json["modulation"] = serde_json::json!({
        "sources": [
            { "slot": 0, "key": "cv1", "bipolar": false, "reduction": "first", "lanes": [{ "nodeId": 5, "outputPort": 0 }] },
            { "slot": 1, "key": "mseg1", "bipolar": false, "reduction": "first", "lanes": [{ "nodeId": 6, "outputPort": 0 }] }
        ],
        "routes": []
    });
    project_json["presets"] = serde_json::json!([
        {
            "name": "Dry",
            "values": { "/gain": 0.25 },
            "modRoutes": []
        },
        {
            "name": "Modulated",
            "values": { "/gain": 0.25 },
            "modRoutes": [
                {
                    "slot": 0,
                    "srcSlot": 0,
                    "dstNodeId": 4,
                    "dstParamId": 0,
                    "amount": 0.5,
                    "bipolar": false,
                    "stereo": false,
                    "scale": "linear",
                    "min": 0.0,
                    "max": 2.0
                }
            ]
        }
    ]);
    let bytes = serde_json::to_vec(&project_json).unwrap();

    let component = GraphProcessor::new();
    assert_eq!(component.restore_bytes(bytes), kResultOk);
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);

    let render_block = || -> f32 {
        let (in_l, in_r) = ([0.5_f32; 128], [0.5_f32; 128]);
        let (mut out_l, mut out_r) = ([0.0_f32; 128], [0.0_f32; 128]);
        let mut in_ptrs = [in_l.as_ptr() as *mut f32, in_r.as_ptr() as *mut f32];
        let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
        let mut in_bus = AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: in_ptrs.as_mut_ptr(),
            },
        };
        let mut out_bus = AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: out_ptrs.as_mut_ptr(),
            },
        };
        let mut data = ProcessData {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            numSamples: 128,
            numInputs: 1,
            numOutputs: 1,
            inputs: &mut in_bus,
            outputs: &mut out_bus,
            inputParameterChanges: std::ptr::null_mut(),
            outputParameterChanges: std::ptr::null_mut(),
            inputEvents: std::ptr::null_mut(),
            outputEvents: std::ptr::null_mut(),
            processContext: std::ptr::null_mut(),
        };
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
        out_l[127]
    };

    // 1. Live ModRouteSet -> audio rises from 0.125 to 0.625 & modTelemetry publishes.
    let edit = ModRouteEdit {
        slot: 0,
        active: true,
        bypass: false,
        bipolar: false,
        stereo: false,
        src_slot: 0,
        dst_node: 4,
        dst_param: 0,
        amount: 0.5,
        power: 0.0,
        scale: 0,
        min: 0.0,
        max: 2.0,
        aux_src_slot: None,
        aux_amount: 1.0,
        id: Some("cv1->gain".into()),
        src_key: Some("cv1".into()),
        dst_path: Some("/gain".into()),
    };
    assert!(component.core.apply_mod_route_set(&edit));
    let mut mod_out = 0.0;
    for _ in 0..16 {
        mod_out = render_block();
    }
    assert!(
        (mod_out - 0.625).abs() < 0.02,
        "expected VST3 live ModRouteSet output ~0.625, got {mod_out}"
    );
    let mod_tel = component
        .core
        .mod_telemetry_json()
        .expect("mod telemetry after active mod route");
    assert_eq!(mod_tel["activeRoutes"], 1);

    // Clear routes -> dry 0.125.
    assert!(component.core.apply_mod_routes_clear());
    let mut dry_out = 0.0;
    for _ in 0..16 {
        dry_out = render_block();
    }
    assert!(
        (dry_out - 0.125).abs() < 0.02,
        "expected VST3 cleared output ~0.125, got {dry_out}"
    );

    // 2. Preset apply via processor path switches mod routes live.
    assert!(component.apply_preset_by_index(1));
    let mut preset_out = 0.0;
    for _ in 0..16 {
        preset_out = render_block();
    }
    assert!(
        (preset_out - 0.625).abs() < 0.02,
        "expected VST3 preset 1 modulated output ~0.625, got {preset_out}"
    );

    // 3. Custom node resource upload persists & swaps cleanly.
    let upload = NodeResourceUpload {
        node_ids: vec![6],
        slot: 0,
        kind: 9,
        meta: vec![],
        data: vec![0.0, 0.25, 0.0, 1.0, 0.75, 0.0],
        editor_meta: None,
    };
    assert!(component.apply_node_resource(&upload));
    let _ = render_block();
    let saved: serde_json::Value =
        serde_json::from_slice(&component.host_state_bytes().unwrap()).unwrap();
    assert_eq!(saved["vst3Program"], 1);
    assert_eq!(saved["nodeResources"].as_array().unwrap().len(), 1);
    assert_eq!(saved["nodeResources"][0]["nodeId"], 6);

    // 4. Lock-free node command queues and drains cleanly.
    assert!(component.core.push_live_node_command(
        manifold_plugin_host::LiveNodeCommand::apply(6, 1, &[0.0]).unwrap()
    ));
    let _ = render_block();

    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn vst3_midi_mapping_params_registered_and_packaged_bypass_syncs_controller() {
    let controller = GraphController::new();
    let count = unsafe { controller.getParameterCount() };
    let mut registered = std::collections::HashMap::new();
    for idx in 0..count {
        let mut info: ParameterInfo = unsafe { std::mem::zeroed() };
        assert_eq!(
            unsafe { controller.getParameterInfo(idx, &mut info) },
            kResultOk
        );
        assert!(
            registered.insert(info.id, info).is_none(),
            "duplicate ParamID {}",
            info.id
        );
    }

    // Every IMidiMapping ParamID across all 16 channels x 130 controllers must be registered as kIsHidden.
    for ch in 0..16i16 {
        for ctrl in 0..=crate::graph_contract::MIDI_CTRL_PITCH_BEND {
            let mut param_id: ParamID = 0;
            assert_eq!(
                unsafe { controller.getMidiControllerAssignment(0, ch, ctrl, &mut param_id) },
                kResultOk
            );
            let info = registered
                .get(&param_id)
                .unwrap_or_else(|| panic!("unregistered IMidiMapping ParamID {param_id}"));
            assert_ne!(
                info.flags & ParameterInfo_::ParameterFlags_::kIsHidden,
                0,
                "MIDI ParamID {param_id} must be kIsHidden"
            );
            assert_eq!(
                info.flags & ParameterInfo_::ParameterFlags_::kCanAutomate,
                0,
                "MIDI ParamID {param_id} must not pollute DAW automation lanes"
            );
        }
    }

    // Spot-check normalized value and string round-trip for CC1 and Pitch Bend.
    let cc1 = crate::graph_contract::encode_midi_param(0, 0, 1).unwrap();
    let pb =
        crate::graph_contract::encode_midi_param(0, 0, crate::graph_contract::MIDI_CTRL_PITCH_BEND)
            .unwrap();
    assert_eq!(unsafe { controller.getParamNormalized(cc1) }, 0.0);
    assert_eq!(unsafe { controller.getParamNormalized(pb) }, 0.5);
    assert_eq!(
        unsafe { controller.setParamNormalized(cc1, 0.75) },
        kResultOk
    );
    assert!((unsafe { controller.getParamNormalized(cc1) } - 0.75).abs() < 1e-9);
    let mut text: String128 = [0; 128];
    assert_eq!(
        unsafe { controller.getParamStringByValue(cc1, 0.75, &mut text) },
        kResultOk
    );
    let mut parsed = 0.0;
    assert_eq!(
        unsafe { controller.getParamValueByString(cc1, text.as_mut_ptr(), &mut parsed) },
        kResultOk
    );
    assert!((parsed - 0.75).abs() < 1e-3);

    // Packaged ("manifold.package") state with state.vst3Bypass=true must sync BYPASS_PARAM_ID in controller.
    use sha2::{Digest, Sha256};
    let bundle = "var ManifoldProject = { createProject(){}, restoreProject(){} };";
    let sha = format!("{:x}", Sha256::digest(bundle.as_bytes()));
    let mut bypassed_state: serde_json::Value =
        serde_json::from_slice(crate::graph_contract::DEFAULT_PROJECT).unwrap();
    bypassed_state["vst3Bypass"] = serde_json::Value::Bool(true);
    bypassed_state["presets"] = serde_json::json!([
        {"name":"A","values":{}}, {"name":"B","values":{}}
    ]);
    bypassed_state["vst3Program"] = 1.into();
    let package_bytes = serde_json::to_vec(&serde_json::json!({
        "format": "manifold.package",
        "schemaVersion": 1,
        "packageId": "test.bypass-sync",
        "packageVersion": "1.0.0",
        "control": {
            "language": "javascript",
            "format": "iife",
            "bundle": bundle,
            "sha256": sha,
        },
        "state": bypassed_state,
    }))
    .unwrap();
    // Pure DSP exports also load and save the package on the processor.
    // The stub controller bundle above intentionally has no runtime.
    #[cfg(not(feature = "scripting"))]
    {
        let processor = GraphProcessor::new();
        let (source, _) = test_stream(package_bytes.clone());
        assert_eq!(unsafe { processor.setState(source.as_ptr()) }, kResultOk);
        let (output, state) = test_stream(Vec::new());
        assert_eq!(unsafe { processor.getState(output.as_ptr()) }, kResultOk);
        let saved: serde_json::Value =
            serde_json::from_slice(&state.lock().unwrap().bytes).unwrap();
        assert_eq!(saved["state"]["vst3Program"], 1);
        assert_eq!(saved["state"]["vst3Bypass"], true);
    }
    let (stream, _) = test_stream(package_bytes);
    assert_eq!(
        unsafe { controller.setComponentState(stream.as_ptr()) },
        kResultOk
    );
    assert_eq!(
        unsafe { controller.getParamNormalized(crate::graph_contract::BYPASS_PARAM_ID) },
        1.0
    );

    assert_eq!(
        unsafe { controller.getParamNormalized(PROGRAM_CHANGE_PARAM_ID) },
        1.0
    );

    let unbypassed_state: serde_json::Value =
        serde_json::from_slice(crate::graph_contract::DEFAULT_PROJECT).unwrap();
    let unbypassed_bytes = serde_json::to_vec(&serde_json::json!({
        "format": "manifold.package",
        "schemaVersion": 1,
        "packageId": "test.bypass-sync",
        "packageVersion": "1.0.0",
        "control": {
            "language": "javascript",
            "format": "iife",
            "bundle": bundle,
            "sha256": sha,
        },
        "state": unbypassed_state,
    }))
    .unwrap();
    let (stream_off, _) = test_stream(unbypassed_bytes);
    assert_eq!(
        unsafe { controller.setComponentState(stream_off.as_ptr()) },
        kResultOk
    );
    assert_eq!(
        unsafe { controller.getParamNormalized(crate::graph_contract::BYPASS_PARAM_ID) },
        0.0
    );
}

#[test]
fn vst3_telemetry_and_analysis_message_include_node_meters() {
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.set_input_source(manifold_native::author::InputSource::External);
    ws.add(4, "loudness-meter").unwrap();
    ws.connect(1, "out", 4, "audio").unwrap();
    ws.connect(4, "audio", 3, "in").unwrap();
    let bytes = ws.to_project_json().unwrap();

    let component = GraphProcessor::new();
    assert_eq!(component.restore_bytes(bytes), kResultOk);
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    component
        .core
        .editor_open
        .store(true, std::sync::atomic::Ordering::Release);

    let (in_l, in_r) = ([0.25_f32; 128], [0.25_f32; 128]);
    let (mut out_l, mut out_r) = ([0.0_f32; 128], [0.0_f32; 128]);
    let mut in_ptrs = [in_l.as_ptr() as *mut f32, in_r.as_ptr() as *mut f32];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    for _ in 0..8 {
        let mut in_bus = AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: in_ptrs.as_mut_ptr(),
            },
        };
        let mut out_bus = AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: out_ptrs.as_mut_ptr(),
            },
        };
        let mut data = ProcessData {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            numSamples: 128,
            numInputs: 1,
            numOutputs: 1,
            inputs: &mut in_bus,
            outputs: &mut out_bus,
            inputParameterChanges: std::ptr::null_mut(),
            outputParameterChanges: std::ptr::null_mut(),
            inputEvents: std::ptr::null_mut(),
            outputEvents: std::ptr::null_mut(),
            processContext: std::ptr::null_mut(),
        };
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
    }

    let meters = component
        .core
        .node_meters_json()
        .expect("VST3 processor must publish nodeMeters");
    let slots = meters["4"].as_array().expect("node 4 meter array");
    assert_eq!(slots.len(), 8);
    assert!(slots.iter().all(|v| v.as_f64().is_some_and(f64::is_finite)));

    // Verify the VST3 IMessage (`manifold.graph.analysis.v1`) attaches `nodeMeters`.
    let message = capture_message("manifold.graph.analysis.v1");
    assert_eq!(unsafe { component.notify(message.as_ptr()) }, kResultOk);
    let attrs = unsafe { ComRef::from_raw(message.getAttributes()).unwrap() };
    let mut ptr: *const std::ffi::c_void = std::ptr::null();
    let mut size: u32 = 0;
    assert_eq!(
        unsafe { attrs.getBinary(c"nodeMeters".as_ptr(), &mut ptr, &mut size) },
        kResultOk
    );
    assert!(!ptr.is_null() && size > 0);
    let payload: serde_json::Value = serde_json::from_slice(unsafe {
        std::slice::from_raw_parts(ptr.cast::<u8>(), size as usize)
    })
    .expect("valid nodeMeters JSON payload");
    assert_eq!(payload["4"].as_array().unwrap().len(), 8);

    assert_eq!(unsafe { component.setActive(0) }, kResultOk);
}

#[test]
fn program_selector_survives_component_recall_without_reapplying_the_preset() {
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "gain").unwrap();
    ws.connect(1, "out", 4, "audio").unwrap();
    ws.connect(4, "out", 3, "in").unwrap();
    ws.register_parameter("/gain", 4, 0, 0., 2., 0.25).unwrap();
    ws.bind_host_slot(0, 4, 0).unwrap();
    let mut project = ws.to_project().unwrap();
    project["presets"] = serde_json::json!([
        {"name":"Quiet", "values":{"/gain":0.25}},
        {"name":"Unity", "values":{"/gain":1.0}},
        {"name":"Hot", "values":{"/gain":1.75}}
    ]);
    let component = GraphProcessor::new();
    assert_eq!(
        component.restore_bytes(serde_json::to_vec(&project).unwrap()),
        kResultOk
    );
    let mut setup = ProcessSetup {
        processMode: 0,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { component.setActive(1) }, kResultOk);
    // The probe constructs its ParamID by adding HOST_SLOT_BASE.
    let choose = automation_probe::changes(PROGRAM_CHANGE_PARAM_ID - HOST_SLOT_BASE, 13, 0.5);
    let edit = automation_probe::changes(0, 5, 0.75);
    for change in [&choose, &edit] {
        callback_heap::measure(|| render_package_block_automated(&component, Some(change)));
    }
    let save = |processor: &GraphProcessor| {
        let (stream, data) = test_stream(Vec::new());
        assert_eq!(unsafe { processor.getState(stream.as_ptr()) }, kResultOk);
        data.lock().unwrap().bytes.clone()
    };
    let saved = save(&component);
    assert_eq!(unsafe { component.setActive(0) }, kResultOk);

    let controller = GraphController::new();
    let check_values = |bytes: Vec<u8>, expected: f64, gain: f64| {
        let (stream, _) = test_stream(bytes);
        assert_eq!(
            unsafe { controller.setComponentState(stream.as_ptr()) },
            kResultOk
        );
        assert_eq!(
            unsafe { controller.getParamNormalized(PROGRAM_CHANGE_PARAM_ID) },
            expected
        );
        assert!((unsafe { controller.getParamNormalized(HOST_SLOT_BASE) } - gain).abs() < 1e-6);
    };
    let check = |bytes, expected| check_values(bytes, expected, 0.75);
    check(saved.clone(), 0.5);

    // Re-save a fresh component without delivering any new automation.
    let reopened = GraphProcessor::new();
    let load = |bytes: Vec<u8>| {
        let (stream, _) = test_stream(bytes);
        assert_eq!(unsafe { reopened.setState(stream.as_ptr()) }, kResultOk);
    };
    load(saved.clone());
    check(save(&reopened), 0.5);

    let (invalid, _) = test_stream(br#"{"vst3Program":0}"#.to_vec());
    assert_eq!(unsafe { reopened.setState(invalid.as_ptr()) }, kResultFalse);
    check(save(&reopened), 0.5);

    // A live restore is staged. The outgoing controls and selector must
    // remain paired until a block publishes the replacement.
    assert_eq!(unsafe { reopened.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { reopened.setActive(1) }, kResultOk);
    // A valid selector in a rejected block must never become the saved one.
    // The same queue in a genuine zero-frame flush must commit the choice.
    let hot = automation_probe::changes(PROGRAM_CHANGE_PARAM_ID - HOST_SLOT_BASE, 0, 1.);
    let mut block: ProcessData = unsafe { std::mem::zeroed() };
    block.symbolicSampleSize = SymbolicSampleSizes_::kSample32 as i32;
    block.inputParameterChanges = hot.as_ptr();
    block.numSamples = 1;
    block.numOutputs = 1; // Declared output bus with no corresponding audio buffers.
    assert_eq!(
        callback_heap::measure(|| unsafe { reopened.process(&mut block) }),
        kResultFalse
    );
    check(save(&reopened), 0.5);
    block.numSamples = 0;
    block.numOutputs = 0;
    assert_eq!(
        callback_heap::measure(|| unsafe { reopened.process(&mut block) }),
        kResultOk
    );
    check_values(save(&reopened), 1., 0.875);

    // Simulate the old callback finishing *after* setState admitted a new
    // bank. Host getState() immediately preserves the newly loaded state and
    // is immune to late writes from the retired audio bank.
    let outgoing = Arc::clone(&reopened.values.lock().unwrap());
    let mut next: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    next["vst3Program"] = 2.into();
    load(serde_json::to_vec(&next).unwrap());
    check(save(&reopened), 1.);
    callback_heap::measure(|| outgoing.write_slots_and_program([(0, 0.125)], Some(0)));
    check(save(&reopened), 1.);
    callback_heap::measure(|| render_package_block(&reopened));
    check(save(&reopened), 1.);
    load(saved.clone());
    check(save(&reopened), 0.5);
    assert_eq!(unsafe { reopened.setActive(0) }, kResultOk);
    check(save(&reopened), 0.5);

    let mut unrelated: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    unrelated.as_object_mut().unwrap().remove("vst3Program");
    unrelated["presets"][1]["name"] = "Another bank".into();
    assert_eq!(
        reopened.restore_bytes(serde_json::to_vec(&unrelated).unwrap()),
        kResultOk
    );
    check(save(&reopened), 0.);

    // Missing or corrupt selector metadata must not retain an earlier selection.
    for bad in [
        None,
        Some(serde_json::json!(3)),
        Some(serde_json::json!(-1)),
        Some(serde_json::json!(0.5)),
        Some(serde_json::json!(4294967297_u64)),
    ] {
        let mut state: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        if let Some(index) = bad {
            state["vst3Program"] = index;
        } else {
            state.as_object_mut().unwrap().remove("vst3Program");
        }
        let bytes = serde_json::to_vec(&state).unwrap();
        check(saved.clone(), 0.5);
        check(bytes.clone(), 0.);
        load(saved.clone());
        load(bytes);
        check(save(&reopened), 0.);
    }
}

#[test]
fn vst3_offline_setup_forces_studio_and_network_quality_ipc_snapshots() {
    use manifold_plugin_host::{NetworkConfig, QualityMode, QualityTier};

    struct MutableMessage {
        id: Mutex<CString>,
        attributes: ComPtr<IAttributeList>,
    }
    impl Class for MutableMessage {
        type Interfaces = (IMessage,);
    }
    impl IMessageTrait for MutableMessage {
        unsafe fn getMessageID(&self) -> FIDString {
            self.id.lock().unwrap().as_ptr()
        }
        unsafe fn setMessageID(&self, id: FIDString) {
            if !id.is_null() {
                let s = unsafe { CStr::from_ptr(id) }.to_owned();
                *self.id.lock().unwrap() = s;
            }
        }
        unsafe fn getAttributes(&self) -> *mut IAttributeList {
            self.attributes.as_ptr()
        }
    }

    struct TestHostApp;
    impl Class for TestHostApp {
        type Interfaces = (IHostApplication,);
    }
    impl IHostApplicationTrait for TestHostApp {
        unsafe fn getName(&self, _name: *mut String128) -> tresult {
            kResultOk
        }
        unsafe fn createInstance(
            &self,
            _cid: *mut TUID,
            _iid: *mut TUID,
            obj: *mut *mut std::ffi::c_void,
        ) -> tresult {
            if obj.is_null() {
                return kInvalidArgument;
            }
            let attributes = ComWrapper::new(CaptureAttributes(Mutex::new(BTreeMap::new())))
                .to_com_ptr::<IAttributeList>()
                .unwrap();
            let msg = ComWrapper::new(MutableMessage {
                id: Mutex::new(CString::new("").unwrap()),
                attributes,
            })
            .to_com_ptr::<IMessage>()
            .unwrap();
            unsafe { *obj = msg.into_raw() as *mut std::ffi::c_void };
            kResultOk
        }
    }

    let processor = ComWrapper::new(GraphProcessor::new());
    let controller = ComWrapper::new(GraphController::new());
    let host_app = ComWrapper::new(TestHostApp)
        .to_com_ptr::<IHostApplication>()
        .unwrap();
    let proc_cp = processor.to_com_ptr::<IConnectionPoint>().unwrap();
    let ctrl_cp = controller.to_com_ptr::<IConnectionPoint>().unwrap();
    assert_eq!(
        unsafe { controller.initialize(host_app.as_ptr().cast()) },
        kResultOk
    );
    assert_eq!(unsafe { controller.connect(proc_cp.as_ptr()) }, kResultOk);
    assert_eq!(unsafe { processor.connect(ctrl_cp.as_ptr()) }, kResultOk);

    // Default snapshot must include network (active: false, remoteUiEnabled: false) and quality (mode: "auto").
    let default_snap = controller.shared.snapshot().expect("VST3 default snapshot");
    assert_eq!(default_snap["network"]["active"], false);
    assert_eq!(default_snap["network"]["remoteUiEnabled"], false);
    assert_eq!(
        default_snap["network"]["remoteUiUrl"],
        serde_json::Value::Null
    );
    assert_eq!(
        default_snap["network"]["remoteWsUrl"],
        serde_json::Value::Null
    );
    assert_eq!(default_snap["network"]["remoteClients"], 0);
    assert_eq!(default_snap["quality"]["mode"], "auto");
    assert_eq!(default_snap["quality"]["offline"], false);

    // Realtime setupProcessing with overload tier 2 resolves Auto -> Eco.
    let mut rt_setup = ProcessSetup {
        processMode: ProcessModes_::kRealtime as i32,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(
        unsafe { processor.setupProcessing(&mut rt_setup) },
        kResultOk
    );
    assert_eq!(unsafe { processor.setActive(1) }, kResultOk);
    {
        let rt = unsafe { &mut *processor.current.load(Ordering::Acquire) };
        rt.prepared.processor.plan_mut().set_overload_tier(2);
    }
    callback_heap::measure(|| render_package_block(&processor));
    assert_eq!(processor.effective_quality_tier(), QualityTier::Eco);
    assert_eq!(unsafe { processor.setActive(0) }, kResultOk);

    // Offline setupProcessing (kOffline == 2) forces QualityTier::Studio in Auto mode!
    let mut offline_setup = ProcessSetup {
        processMode: ProcessModes_::kOffline as i32,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.,
    };
    assert_eq!(
        unsafe { processor.setupProcessing(&mut offline_setup) },
        kResultOk
    );
    assert!(processor.is_offline_rendering());
    assert_eq!(unsafe { processor.setActive(1) }, kResultOk);
    {
        let rt = unsafe { &mut *processor.current.load(Ordering::Acquire) };
        rt.prepared.processor.plan_mut().set_overload_tier(2);
    }
    callback_heap::measure(|| render_package_block(&processor));
    assert_eq!(processor.effective_quality_tier(), QualityTier::Studio);
    let rt = unsafe { &*processor.current.load(Ordering::Acquire) };
    let report = rt.prepared.processor.quality_report();
    assert!(report.offline);
    assert_eq!(report.effective_tier, QualityTier::Studio);

    let offline_snap = controller.shared.snapshot().expect("VST3 offline snapshot");
    assert_eq!(offline_snap["quality"]["mode"], "auto");
    assert_eq!(offline_snap["quality"]["effectiveTier"], "studio");
    assert_eq!(offline_snap["quality"]["offline"], true);

    // QualitySetMode over controller -> processor IConnectionPoint IPC.
    let qual = controller
        .shared
        .quality_set_mode(QualityMode::Eco)
        .expect("quality_set_mode Eco");
    assert_eq!(qual["mode"], "eco");
    callback_heap::measure(|| render_package_block(&processor));
    assert_eq!(processor.quality_mode(), QualityMode::Eco);
    assert_eq!(processor.effective_quality_tier(), QualityTier::Eco);

    // NetworkConfigure & NetworkStatus over controller -> processor IConnectionPoint IPC.
    let enabled = controller
        .shared
        .network_configure(&NetworkConfig {
            osc_enabled: true,
            osc_port: 0,
            remote_ui_enabled: true,
            remote_ui_port: 0,
            ..Default::default()
        })
        .expect("network_configure enable");
    assert!(enabled.active);
    assert!(enabled.osc_port > 0);
    assert!(enabled.remote_ui_enabled);
    assert!(
        enabled
            .remote_ui_url
            .as_deref()
            .is_some_and(|u| u.starts_with("http://127.0.0.1:"))
    );
    assert!(
        enabled
            .remote_ws_url
            .as_deref()
            .is_some_and(|u| u.starts_with("ws://127.0.0.1:"))
    );
    assert_eq!(enabled.remote_clients, 0);
    let polled = controller.shared.network_status().expect("network_status");
    assert!(polled.active);
    assert_eq!(polled.osc_port, enabled.osc_port);
    assert!(polled.remote_ui_enabled);
    assert_eq!(polled.remote_ui_url, enabled.remote_ui_url);
    assert_eq!(polled.remote_ws_url, enabled.remote_ws_url);
    assert_eq!(polled.remote_clients, 0);
    let net_snap = controller.shared.snapshot().expect("VST3 network snapshot");
    assert_eq!(net_snap["network"]["active"], true);
    assert_eq!(net_snap["network"]["remoteUiEnabled"], true);
    assert_eq!(
        net_snap["network"]["remoteUiUrl"].as_str(),
        enabled.remote_ui_url.as_deref()
    );
    assert_eq!(
        net_snap["network"]["remoteWsUrl"].as_str(),
        enabled.remote_ws_url.as_deref()
    );
    assert_eq!(net_snap["network"]["remoteClients"], 0);
    // Audio callback remains strictly zero-allocation while Remote Touch Surface is active.
    callback_heap::measure(|| render_package_block(&processor));

    let disabled = controller
        .shared
        .network_configure(&NetworkConfig::default())
        .expect("network_configure disable");
    assert!(!disabled.active);
    assert!(!disabled.remote_ui_enabled);
    assert_eq!(disabled.remote_ui_url, None);
    assert_eq!(disabled.remote_ws_url, None);
    assert_eq!(disabled.remote_clients, 0);
    let off_snap = controller
        .shared
        .snapshot()
        .expect("VST3 network-off snapshot");
    assert_eq!(off_snap["network"]["active"], false);
    assert_eq!(off_snap["network"]["remoteUiEnabled"], false);

    assert_eq!(unsafe { processor.setActive(0) }, kResultOk);
    assert_eq!(unsafe { controller.terminate() }, kResultOk);
    assert_eq!(unsafe { processor.terminate() }, kResultOk);
}

#[test]
fn vst3_preset_v2_preserves_resource_pool_and_recalls_switches_mod_routes_and_pooled_resources() {
    use manifold_core::resource;
    use manifold_native::project::PooledResource;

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
        vec![0.0, 0.85, 0.0, 1.0, 0.85, 0.0],
    );
    let digest_a = mseg_a.content_digest();
    let digest_b = mseg_b.content_digest();

    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "analog-filter").unwrap();
    ws.add(5, "lfo").unwrap();
    ws.add(6, "mseg").unwrap();
    ws.connect(1, "out", 4, "audio").unwrap();
    ws.connect(4, "out", 3, "in").unwrap();
    ws.set_parameter(4, 0, 0.0).unwrap();
    ws.set_parameter(4, 1, 1000.0).unwrap();
    ws.register_instance("/filter", 4).unwrap();
    ws.register_instance("/env1", 6).unwrap();
    ws.register_parameter("/filter/mode", 4, 0, 0.0, 6.0, 0.0)
        .unwrap();
    ws.register_parameter("/filter/cutoff", 4, 1, 20.0, 20000.0, 1000.0)
        .unwrap();
    ws.bind_host_slot(0, 4, 0).unwrap();
    ws.bind_host_slot(1, 4, 1).unwrap();
    let mut project = ws.to_project().unwrap();
    project["resourcePool"] = serde_json::json!({
        digest_a.clone(): mseg_a.to_json_compact(),
        digest_b.clone(): mseg_b.to_json_compact()
    });
    project["modulation"] = serde_json::json!({
        "sources": [
            {
                "slot": 0,
                "key": "lfo1",
                "bipolar": true,
                "reduction": "first",
                "lanes": [{ "nodeId": 5, "outputPort": 0 }]
            }
        ],
        "routes": []
    });
    project["presets"] = serde_json::json!([
        {
            "name": "Warm V2",
            "schemaVersion": 2,
            "values": { "/filter/cutoff": 600.0 },
            "switches": { "/filter/mode": 1.0 },
            "resources": { "env1": digest_a.clone() },
            "modRoutes": []
        },
        {
            "name": "Bright V2",
            "schemaVersion": 2,
            "values": { "/filter/cutoff": 4800.0 },
            "switches": { "/filter/mode": 3.0 },
            "resources": { "env1#0": digest_b.clone() },
            "modRoutes": [
                {
                    "slot": 0,
                    "srcSlot": 0,
                    "dstNodeId": 4,
                    "dstParamId": 1,
                    "amount": 0.4,
                    "bipolar": true,
                    "scale": "log"
                }
            ]
        }
    ]);

    let bytes = serde_json::to_vec(&project).unwrap();
    let processor = GraphProcessor::new();
    assert_eq!(processor.restore_bytes(bytes), kResultOk);
    let mut setup = ProcessSetup {
        processMode: ProcessModes_::kRealtime as i32,
        symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
        maxSamplesPerBlock: 128,
        sampleRate: 48_000.0,
    };
    assert_eq!(unsafe { processor.setupProcessing(&mut setup) }, kResultOk);
    assert_eq!(unsafe { processor.setActive(1) }, kResultOk);

    // Apply PresetV2 #1 ("Bright V2") and render one block to adopt the updated runtime.
    assert!(processor.apply_preset_by_index(1));
    render_package_block(&processor);

    // Verify getState / host_state_bytes preserves resourcePool, PresetV2 fields,
    // vst3Program, active modRoutes, and active nodeResources.
    let saved_bytes = processor.host_state_bytes().expect("vst3 saved state");
    let saved: serde_json::Value = serde_json::from_slice(&saved_bytes).unwrap();
    assert_eq!(saved["vst3Program"], 1);
    assert_eq!(saved["resourcePool"].as_object().unwrap().len(), 2);
    assert_eq!(saved["presets"][1]["schemaVersion"], 2);
    assert_eq!(saved["presets"][1]["switches"]["/filter/mode"], 3.0);
    assert_eq!(saved["presets"][1]["resources"]["env1#0"], digest_b);
    assert_eq!(saved["modulation"]["routes"].as_array().unwrap().len(), 1);
    assert_eq!(saved["nodeResources"].as_array().unwrap().len(), 1);
    assert_eq!(saved["nodeResources"][0]["nodeId"], 6);
    assert_eq!(saved["nodeResources"][0]["kind"], resource::MSEG_POINTS);

    // Round-trip saved bytes through a fresh GraphProcessor via setState-equivalent restore.
    let (_bypass, program, clean_bytes) = crate::graph_contract::strip_vst3_state(saved_bytes);
    assert_eq!(program, 1);
    let reloaded = GraphProcessor::new();
    assert_eq!(
        reloaded.restore_bytes_admission(clean_bytes, Some(program)),
        kResultOk
    );
    let round_tripped: serde_json::Value =
        serde_json::from_slice(&reloaded.host_state_bytes().unwrap()).unwrap();
    assert_eq!(round_tripped["vst3Program"], 1);
    assert_eq!(round_tripped["resourcePool"].as_object().unwrap().len(), 2);
    assert_eq!(round_tripped["presets"][1]["resources"]["env1#0"], digest_b);

    assert_eq!(unsafe { processor.setActive(0) }, kResultOk);
    assert_eq!(unsafe { processor.terminate() }, kResultOk);
}
