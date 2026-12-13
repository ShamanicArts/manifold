
    use manifold_native::parameters::HostParameter;
    use super::*;
    include!("graph_scale_tests.rs");
    mod host_scale { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../manifold-native/tests/support/host_scale.rs")); }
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

    mod sample_suite {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../manifold-native/tests/support/scripted_samples.rs"
        ));
    }
    struct ScriptSampleHost(GraphProcessor);
    impl sample_suite::SampleHost for ScriptSampleHost {
        fn open(bytes: &[u8]) -> Self {
            let component = GraphProcessor::new();
            assert_eq!(component.restore_bytes(bytes.to_vec()), kResultOk);
            let mut setup = ProcessSetup {
                processMode: 0,
                symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
                maxSamplesPerBlock: 128,
                sampleRate: 48000.,
            };
            assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
            assert_eq!(unsafe { component.setActive(1) }, kResultOk);
            assert_eq!(unsafe { component.setProcessing(1) }, kResultOk);
            Self(component)
        }
        fn call(&self, method: &str, args: Vec<serde_json::Value>) -> u64 {
            self.0.scripted_call(method, args).unwrap()
        }
        fn status(&self, generation: u64) -> u32 {
            self.0.scripted_status(generation).into()
        }
        fn render(&self) -> [[f32; 128]; 2] {
            callback_heap::measure(|| render_owned_loop_block(&self.0, 0))
        }
        fn save(&self) -> Vec<u8> {
            self.0.host_state_bytes().unwrap()
        }
        fn pause(&self) {
            assert_eq!(unsafe { self.0.setProcessing(0) }, kResultOk);
        }
        fn resume(&self) {
            assert_eq!(unsafe { self.0.setProcessing(1) }, kResultOk);
        }
        fn retire(&self) {
            self.0.retire_old();
        }
        fn heap_guarded() -> bool {
            true
        }
    }
    impl Drop for ScriptSampleHost {
        fn drop(&mut self) {
            self.0.deactivate();
        }
    }
    #[test]
    fn vst3_scripted_sample_package_matches_native() {
        sample_suite::rack::<ScriptSampleHost>(
            "vst3",
            include_bytes!("../../../web/public/packages/rack-sample-author.manifold.json"),
        );
        sample_suite::instrument::<ScriptSampleHost>(
            "vst3",
            include_bytes!("../../../web/public/packages/sample-instrument-author.manifold.json"),
        );
    }

    #[test]
    fn vst3_script_parameter_rejection_after_deactivation_can_retry() {
        let host = <ScriptSampleHost as sample_suite::SampleHost>::open(include_bytes!(
            "../../../web/public/packages/rack-sample-author.manifold.json"
        ));
        host.0.deactivate();
        let before = host.0.host_state_bytes().unwrap();
        let args = vec![
            serde_json::json!("/midi/synth/rack/sample/1/unison"),
            serde_json::json!(2.),
        ];
        assert!(host.0.scripted_call("set", args.clone()).is_err());
        assert_eq!(host.0.host_state_bytes().unwrap(), before);
        assert_eq!(unsafe { host.0.setActive(1) }, kResultOk);
        assert_eq!(unsafe { host.0.setProcessing(1) }, kResultOk);
        let generation = host.0.scripted_call("set", args).unwrap();
        callback_heap::measure(|| render_owned_loop_block(&host.0, 0));
        assert_eq!(host.0.scripted_status(generation), 1);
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
                        false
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
                        false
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
            let actual =
                callback_heap::measure(|| render_owned_loop_block(&component, index * 128));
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
                false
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
            let actual =
                callback_heap::measure(|| render_owned_loop_block(&component, index * 128));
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

    fn saved_package(component: &GraphProcessor) -> ProjectPackage {
        let (stream, data) = test_stream(Vec::new());
        assert_eq!(unsafe { component.getState(stream.as_ptr()) }, kResultOk);
        ProjectPackage::parse(&data.lock().unwrap().bytes).unwrap()
    }

    fn vst3_script_call(
        component: &GraphProcessor,
        method: &str,
        args: Vec<serde_json::Value>,
    ) -> Result<u64, tresult> {
        let message = capture_message("manifold.graph.script.call.v1");
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }.unwrap();
        let bytes =
            serde_json::to_vec(&serde_json::json!({"method": method, "args": args})).unwrap();
        assert_eq!(
            unsafe {
                attributes.setBinary(c"call".as_ptr(), bytes.as_ptr().cast(), bytes.len() as u32)
            },
            kResultOk
        );
        let result = unsafe { component.notify(message.as_ptr()) };
        if result != kResultOk {
            return Err(result);
        }
        let mut data: *const c_void = std::ptr::null();
        let mut size = 0;
        assert_eq!(
            unsafe { attributes.getBinary(c"generation".as_ptr(), &mut data, &mut size) },
            kResultOk
        );
        assert_eq!(size, 8);
        Ok(u64::from_le_bytes(
            unsafe { std::slice::from_raw_parts(data.cast::<u8>(), 8) }
                .try_into()
                .unwrap(),
        ))
    }

    fn vst3_script_status(component: &GraphProcessor, generation: u64) -> u8 {
        let message = capture_message("manifold.graph.script.status.v1");
        let attributes = unsafe { ComRef::from_raw(message.getAttributes()) }.unwrap();
        assert_eq!(
            unsafe {
                attributes.setBinary(
                    c"generation".as_ptr(),
                    generation.to_le_bytes().as_ptr().cast(),
                    8,
                )
            },
            kResultOk
        );
        assert_eq!(unsafe { component.notify(message.as_ptr()) }, kResultOk);
        let mut data: *const c_void = std::ptr::null();
        let mut size = 0;
        assert_eq!(
            unsafe { attributes.getBinary(c"status".as_ptr(), &mut data, &mut size) },
            kResultOk
        );
        assert_eq!(size, 1);
        let status = unsafe { *data.cast::<u8>() };
        if status == 1 {
            assert_eq!(
                unsafe { attributes.getBinary(c"project".as_ptr(), &mut data, &mut size) },
                kResultOk
            );
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) };
            ProjectPackage::parse(bytes).unwrap();
        }
        status
    }

    #[test]
    fn vst3_host_automation_survives_script_composition_and_stop_during_preparation() {
        for stop_before_publication in [false, true] {
            let component = GraphProcessor::new();
            assert_eq!(
                component.restore_bytes(
                    include_bytes!("../../../web/public/packages/fx-slot-swap.manifold.json")
                        .to_vec()
                ),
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
            let descriptor = component.descriptors.lock().unwrap()[&0].unwrap();
            let queue =
                automation_probe::changes(0, 64, descriptor.to_normalized(0.375).unwrap().into());
            render_package_block_automated(&component, Some(&queue));
            let generation = vst3_script_call(
                &component,
                "set",
                vec!["/test/fxslot/slotA/select".into(), 1.0.into()],
            )
            .unwrap();
            // Model the last callback finishing while the replacement is being
            // prepared: its final target is newer than the authoring baseline.
            let old = unsafe { &mut *component.current.load(Ordering::Acquire) };
            assert!(old.prepared.processor.set_parameter(4_u32.into(), 0, 0.625));
            component.publish_snapshot(old);
            if stop_before_publication {
                assert_eq!(unsafe { component.setActive(0) }, kResultOk);
            } else {
                render_package_block(&component);
            }
            assert_eq!(vst3_script_status(&component, generation), 1);
            let saved = component.host_state_bytes().unwrap();
            let package = ProjectPackage::parse(&saved).unwrap();
            let graph: serde_json::Value = serde_json::from_slice(package.state()).unwrap();
            assert_eq!(graph["signal"]["nodes"].as_array().unwrap().len(), 12);
            assert_eq!(
                graph["signal"]["initialParameters"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|p| p["nodeId"] == 4 && p["id"] == 0)
                    .unwrap()["value"],
                0.625
            );
            let reopened = GraphProcessor::new();
            assert_eq!(reopened.restore_bytes(saved), kResultOk);
            let second = vst3_script_call(
                &reopened,
                "set",
                vec!["/test/fxslot/slotB/select".into(), 1.0.into()],
            )
            .unwrap();
            assert_eq!(vst3_script_status(&reopened, second), 1);
        }
    }

    #[test]
    fn packaged_js_fx_controller_publishes_and_reopens_through_vst3_state() {
        let package = include_bytes!("../../../web/public/packages/fx-slot-swap.manifold.json");
        let component = GraphProcessor::new();
        let (stream, _) = test_stream(package.to_vec());
        assert_eq!(unsafe { component.setState(stream.as_ptr()) }, kResultOk);
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: 128,
            sampleRate: 48_000.,
        };
        assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
        assert_eq!(unsafe { component.setActive(1) }, kResultOk);
        for _ in 0..12 {
            render_package_block(&component);
        }
        let before = render_package_block(&component);
        let generation = vst3_script_call(
            &component,
            "set",
            vec!["/test/fxslot/slotA/select".into(), 1.0.into()],
        )
        .unwrap();
        assert_eq!(vst3_script_status(&component, generation), 0);
        let before_save = saved_package(&component);
        let before_state: serde_json::Value = serde_json::from_slice(before_save.state()).unwrap();
        assert_eq!(
            before_state["signal"]["nodes"].as_array().unwrap().len(),
            10
        );
        let mut after = [0_f32; 128];
        for _ in 0..12 {
            after = render_package_block(&component);
        }
        assert_eq!(vst3_script_status(&component, generation), 1);
        assert!(after.iter().zip(before).any(|(a, b)| (a - b).abs() > 0.03));
        let saved = saved_package(&component);
        let state: serde_json::Value = serde_json::from_slice(saved.state()).unwrap();
        assert_eq!(state["signal"]["nodes"].as_array().unwrap().len(), 12);
        let reopened = GraphProcessor::new();
        let bytes = component.host_state_bytes().unwrap();
        let (stream, _) = test_stream(bytes);
        assert_eq!(unsafe { reopened.setState(stream.as_ptr()) }, kResultOk);
        assert_eq!(unsafe { reopened.setupProcessing(&mut setup) }, kResultOk);
        assert_eq!(unsafe { reopened.setActive(1) }, kResultOk);
        let second = vst3_script_call(
            &reopened,
            "set",
            vec!["/test/fxslot/slotB/select".into(), 1.0.into()],
        )
        .unwrap();
        for _ in 0..12 {
            render_package_block(&reopened);
        }
        assert_eq!(vst3_script_status(&reopened, second), 1);
        let state: serde_json::Value =
            serde_json::from_slice(saved_package(&reopened).state()).unwrap();
        assert_eq!(state["signal"]["nodes"].as_array().unwrap().len(), 14);
    }

    #[test]
    fn packaged_js_parameter_and_route_survive_vst3_save_and_reopen() {
        let package =
            include_bytes!("../../../web/public/packages/dsp-live-scripting.manifold.json");
        let component = GraphProcessor::new();
        let (stream, _) = test_stream(package.to_vec());
        assert_eq!(unsafe { component.setState(stream.as_ptr()) }, kResultOk);
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: 128,
            sampleRate: 48_000.,
        };
        assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
        assert_eq!(unsafe { component.setActive(1) }, kResultOk);
        for _ in 0..12 {
            render_package_block(&component);
        }
        let before = render_package_block(&component);
        let gain = vst3_script_call(
            &component,
            "set",
            vec!["/dsp/live/input_gain".into(), 0.4.into()],
        )
        .unwrap();
        for _ in 0..12 {
            render_package_block(&component);
        }
        assert_eq!(vst3_script_status(&component, gain), 1);
        let lowered = render_package_block(&component);
        assert!(
            lowered
                .iter()
                .zip(before)
                .any(|(a, b)| (a - b).abs() > 0.001)
        );
        let route = vst3_script_call(
            &component,
            "routeOutput",
            vec!["/dsp/live/nodes/input_trim".into()],
        )
        .unwrap();
        for _ in 0..12 {
            render_package_block(&component);
        }
        assert_eq!(vst3_script_status(&component, route), 1);
        let saved = component.host_state_bytes().unwrap();
        let package = ProjectPackage::parse(&saved).unwrap();
        let state: serde_json::Value = serde_json::from_slice(package.state()).unwrap();
        assert!(
            state["signal"]["connections"]
                .as_array()
                .unwrap()
                .iter()
                .any(|edge| edge["from"] == 4 && edge["to"] == 3)
        );
        let gain = state["signal"]["initialParameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["nodeId"] == 4 && entry["id"] == 0)
            .unwrap()["value"]
            .as_f64()
            .unwrap();
        assert!((gain - 0.4).abs() < 1e-6, "saved gain {gain}");
        let reopened = GraphProcessor::new();
        let (stream, _) = test_stream(saved);
        assert_eq!(unsafe { reopened.setState(stream.as_ptr()) }, kResultOk);
        assert_eq!(unsafe { reopened.setupProcessing(&mut setup) }, kResultOk);
        assert_eq!(unsafe { reopened.setActive(1) }, kResultOk);
        for _ in 0..12 {
            render_package_block(&reopened);
        }
        assert!(
            vst3_script_call(
                &reopened,
                "set",
                vec!["/dsp/live/input_gain".into(), 0.7.into()]
            )
            .is_ok()
        );
    }

    #[test]
    fn vst3_package_identity_changes_with_the_published_graph_and_controller_accepts_it() {
        let dsp = include_bytes!("../../../web/public/packages/dsp-live-scripting.manifold.json");
        let fx = include_bytes!("../../../web/public/packages/fx-slot-swap.manifold.json");
        let component = GraphProcessor::new();
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: 128,
            sampleRate: 48_000.,
        };
        assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
        assert_eq!(unsafe { component.setActive(1) }, kResultOk);
        let original = component.host_state_bytes().unwrap();
        let (stream, _) = test_stream(dsp.to_vec());
        assert_eq!(unsafe { component.setState(stream.as_ptr()) }, kResultOk);
        assert_eq!(component.host_state_bytes().unwrap(), original);
        assert!(
            vst3_script_call(
                &component,
                "set",
                vec!["/dsp/live/input_gain".into(), 0.4.into()]
            )
            .is_err()
        );
        render_package_block(&component);
        let published_dsp = component.host_state_bytes().unwrap();
        assert_eq!(
            ProjectPackage::parse(&published_dsp).unwrap().id,
            "manifold.dsp-live-scripting"
        );
        let controller = GraphController::new();
        let (stream, _) = test_stream(published_dsp.clone());
        assert_eq!(
            unsafe { controller.setComponentState(stream.as_ptr()) },
            kResultOk
        );
        let (stream, _) = test_stream(fx.to_vec());
        assert_eq!(unsafe { component.setState(stream.as_ptr()) }, kResultOk);
        assert_eq!(component.host_state_bytes().unwrap(), published_dsp);
        render_package_block(&component);
        let published_fx = component.host_state_bytes().unwrap();
        assert_eq!(
            ProjectPackage::parse(&published_fx).unwrap().id,
            "manifold.fx-slot-swap"
        );
        let (stream, _) = test_stream(published_fx.clone());
        assert_eq!(
            unsafe { controller.setComponentState(stream.as_ptr()) },
            kResultOk
        );
        let mut damaged: serde_json::Value = serde_json::from_slice(fx).unwrap();
        damaged["control"]["bundle"] = "tampered".into();
        let (stream, _) = test_stream(serde_json::to_vec(&damaged).unwrap());
        assert_eq!(unsafe { component.setState(stream.as_ptr()) }, kResultFalse);
        assert_eq!(component.host_state_bytes().unwrap(), published_fx);
        let (stream, _) = test_stream(DEFAULT_PROJECT.to_vec());
        assert_eq!(unsafe { component.setState(stream.as_ptr()) }, kResultOk);
        assert_eq!(component.host_state_bytes().unwrap(), published_fx);
        render_package_block(&component);
        let raw = component.host_state_bytes().unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&raw).unwrap()["format"],
            "manifold.project"
        );
        assert!(
            vst3_script_call(
                &component,
                "set",
                vec!["/test/fxslot/slotA/select".into(), 1.0.into()]
            )
            .is_err()
        );
    }

    #[test]
    fn pending_script_parameter_becomes_reopen_state_when_vst3_host_stops() {
        let package =
            include_bytes!("../../../web/public/packages/dsp-live-scripting.manifold.json");
        let component = GraphProcessor::new();
        assert_eq!(component.restore_bytes(package.to_vec()), kResultOk);
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: 128,
            sampleRate: 48_000.,
        };
        assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
        assert_eq!(unsafe { component.setActive(1) }, kResultOk);
        let generation = vst3_script_call(
            &component,
            "set",
            vec!["/dsp/live/input_gain".into(), 0.4.into()],
        )
        .unwrap();
        assert_eq!(unsafe { component.setActive(0) }, kResultOk);
        assert_eq!(vst3_script_status(&component, generation), 1);
        let saved = component.host_state_bytes().unwrap();
        let package = ProjectPackage::parse(&saved).unwrap();
        let state: serde_json::Value = serde_json::from_slice(package.state()).unwrap();
        let gain = state["signal"]["initialParameters"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["nodeId"] == 4 && entry["id"] == 0)
            .unwrap()["value"]
            .as_f64()
            .unwrap();
        assert!((gain - 0.4).abs() < 1e-6, "saved gain {gain}");
        let reopened = GraphProcessor::new();
        assert_eq!(reopened.restore_bytes(saved), kResultOk);
        assert_eq!(unsafe { reopened.setupProcessing(&mut setup) }, kResultOk);
        assert_eq!(unsafe { reopened.setActive(1) }, kResultOk);
        let routed = vst3_script_call(
            &reopened,
            "routeOutput",
            vec!["/dsp/live/nodes/input_trim".into()],
        )
        .unwrap();
        assert_eq!(unsafe { reopened.setActive(0) }, kResultOk);
        assert_eq!(vst3_script_status(&reopened, routed), 1);
    }

    type AttrID = *const std::ffi::c_char;

    #[test]
    fn pending_vst3_loop_route_keeps_newer_take_on_host_stop() {
        let fixture =
            include_bytes!("../../../projects/graph-workspace/authored-live-loop-route.json");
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
                .chunks_exact(2)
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
                .chunks_exact(2)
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
        unsafe fn getBinary(
            &self,
            id: AttrID,
            data: *mut *const c_void,
            size: *mut u32,
        ) -> tresult {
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
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for index in 0..20_000 {
                    let mut values = initial.clone();
                    values.insert(first_slot, if index & 1 == 0 { 0.2 } else { 0.8 });
                    values.insert(second_slot, if index & 1 == 0 { 0.8 } else { 0.2 });
                    bank.write_slots(values);
                }
            });
            for _ in 0..128 {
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
            for index in 0..40 {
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
    fn host_save_waits_for_published_graph_generation() {
        let component = GraphProcessor::new();
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: 128,
            sampleRate: 48_000.,
        };
        assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
        assert_eq!(unsafe { component.setActive(1) }, kResultOk);
        let saved = component.capture_published_state().unwrap();
        let tone = include_bytes!("../../../projects/graph-workspace/tone-texture.json");
        assert_eq!(component.restore_bytes(tone.to_vec()), kResultOk);
        assert_eq!(component.capture_published_state().unwrap(), saved);
        assert_eq!(component.restore_bytes(DEFAULT_PROJECT.to_vec()), kResultOk);
        assert_eq!(component.restore_bytes(tone.to_vec()), kResultOk);
        assert_eq!(component.capture_published_state().unwrap(), saved);
        assert_eq!(component.restore_bytes(b"{broken".to_vec()), kResultFalse);
        assert_eq!(component.capture_published_state().unwrap(), saved);
        component.publish_pending();
        let published = component.capture_published_state().unwrap();
        let document: serde_json::Value = serde_json::from_slice(&published).unwrap();
        assert!(
            document["signal"]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|node| node["type"] == "oscillator")
        );
        assert_eq!(component.capture_published_state().unwrap(), published);
        assert_eq!(component.restore_bytes(DEFAULT_PROJECT.to_vec()), kResultOk);
        assert_eq!(component.capture_published_state().unwrap(), published);
        assert_eq!(unsafe { component.setActive(0) }, kResultOk);
        assert_eq!(component.capture_published_state().unwrap(), saved);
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
        let authored =
            include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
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
        let authored =
            include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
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
        let mut input_right: [f32; 128] =
            std::array::from_fn(|i| (((i * 3) % 16) as f32 - 8.) / 8.);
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
        assert_eq!(component.capture_published_state().unwrap(), published);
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
        let gain_slots =
            include_bytes!("../../../projects/graph-workspace/authored-fx-slot-swap.json");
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
        assert_eq!(component.capture_published_state().unwrap(), gain_published);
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
        let rack_filter =
            include_bytes!("../../../projects/graph-workspace/authored-rack-filter.json");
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
        let rack_blend =
            include_bytes!("../../../projects/graph-workspace/authored-rack-blend.json");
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
                include_bytes!("../../../projects/graph-workspace/authored-rack-noise.json")
                    .as_slice(),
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
                include_bytes!("../../../projects/graph-workspace/authored-rack-pulse.json")
                    .as_slice(),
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
        let rack_voice = include_bytes!(
            "../../../projects/graph-workspace/authored-rack-module-host-voice.json"
        );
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
        let rack_sample = include_bytes!(
            "../../../projects/graph-workspace/authored-rack-sample-eight-voice.json"
        );
        assert_eq!(send_import(rack_sample), kResultOk);
        assert_eq!(unsafe { component.process(&mut data) }, kResultOk);
        let sample_saved: serde_json::Value =
            serde_json::from_slice(&component.capture_published_state().unwrap()).unwrap();
        assert_eq!(sample_saved["assets"].as_array().unwrap().len(), 1);
        assert_eq!(sample_saved["sampleBindings"].as_array().unwrap().len(), 7);
        let rack_sample_host = include_bytes!(
            "../../../projects/graph-workspace/authored-rack-module-host-sample.json"
        );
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
        let authored =
            include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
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
                false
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
            pcm.chunks_exact(4)
                .all(|sample| f32::from_le_bytes(sample.try_into().unwrap()) == -2.0),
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

    fn browser_capture_reopens_and_plays_in_vst3(
        bytes: &[u8],
        expected_mode: &str,
        expected_frames: u64,
    ) {
        let component = GraphProcessor::new();
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: 128,
            sampleRate: 48_000.,
        };
        assert_eq!(unsafe { component.setupProcessing(&mut setup) }, kResultOk);
        assert_eq!(unsafe { component.setActive(1) }, kResultOk);
        assert_eq!(component.restore_bytes(bytes.to_vec()), kResultOk);

        let mut note: Event = unsafe { std::mem::zeroed() };
        note.busIndex = 0;
        note.sampleOffset = 0;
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
        let mut native = NativeProject::parse(bytes)
            .unwrap()
            .prepare(48_000., 128)
            .unwrap();
        let mut buffers = HostBuffers::prepare(128);
        let mut expected_left = [0_f32; 128];
        let mut expected_right = [0_f32; 128];
        unsafe {
            buffers
                .render(
                    &mut native,
                    RawHostBlock {
                        frames: 128,
                        main: [std::ptr::null(); 2],
                        sidechain: [std::ptr::null(); 2],
                        output: [expected_left.as_mut_ptr(), expected_right.as_mut_ptr()],
                        events: &[TimedEvent {
                            offset: 0,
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
                .unwrap();
        }
        assert_eq!(left, expected_left);
        assert_eq!(right, expected_right);
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
        let saved = component.capture_state().unwrap();
        let document: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        let original: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(document["signal"]["selectedCaptureNodeId"], 10);
        if !original["signal"]["selectedCaptureSourceId"].is_null() {
            assert_eq!(document["signal"]["selectedCaptureSourceId"], 1);
        }
        assert_eq!(document["signal"]["captureWindowMode"], expected_mode);
        if expected_mode == "bars" {
            assert_eq!(document["signal"]["captureWindowBars"], 0.1);
            assert_eq!(document["signal"]["captureTempoBpm"], 120);
        }
        assert_eq!(document["assets"][0]["frames"], expected_frames);
        assert_eq!(
            document["assets"][0]["pcmF32Base64"],
            original["assets"][0]["pcmF32Base64"]
        );
        assert_eq!(unsafe { component.setActive(0) }, kResultOk);
    }

    #[test]
    fn browser_two_source_capture_reopens_and_plays_in_vst3() {
        browser_capture_reopens_and_plays_in_vst3(
            include_bytes!("../../../artifacts/fixtures/two-source-browser-capture.json"),
            "bars",
            9_600,
        );
    }

    #[test]
    fn standalone_sample_browser_take_reopens_and_plays_in_vst3() {
        browser_capture_reopens_and_plays_in_vst3(
            include_bytes!("../../../web/public/standalone-sample-browser-project.json"),
            "seconds",
            24_000,
        );
    }
