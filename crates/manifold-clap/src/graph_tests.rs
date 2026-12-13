
    use manifold_native::parameters::HostParameter;
    use super::*;
    use manifold_native::host_buffers::HostBuffers;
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
    struct ScriptSampleHost(Box<Instance>);
    impl sample_suite::SampleHost for ScriptSampleHost {
        fn open(bytes: &[u8]) -> Self {
            let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
            assert!(instance.restore_package(bytes));
            assert!(unsafe { activate(&instance.plugin, 48000., 1, 128) });
            assert!(unsafe { start(&instance.plugin) });
            Self(instance)
        }
        fn call(&self, method: &str, args: Vec<serde_json::Value>) -> u64 {
            self.0.scripted_call(method, args).unwrap()
        }
        fn status(&self, generation: u64) -> u32 {
            self.0.scripted_status(generation)
        }
        fn render(&self) -> [[f32; 128]; 2] {
            callback_heap::measure(|| render_owned_loop_block(&self.0, 0))
        }
        fn save(&self) -> Vec<u8> {
            self.0.host_state_bytes().unwrap()
        }
        fn pause(&self) {
            unsafe { stop(&self.0.plugin) };
        }
        fn resume(&self) {
            assert!(unsafe { start(&self.0.plugin) });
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
    fn clap_scripted_sample_package_matches_native() {
        sample_suite::rack::<ScriptSampleHost>(
            "clap",
            include_bytes!("../../../web/public/packages/rack-sample-author.manifold.json"),
        );
        sample_suite::instrument::<ScriptSampleHost>(
            "clap",
            include_bytes!("../../../web/public/packages/sample-instrument-author.manifold.json"),
        );
    }

    #[test]
    fn clap_script_parameter_rejection_after_deactivation_can_retry() {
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
        assert!(unsafe { activate(&host.0.plugin, 48000., 1, 128) });
        assert!(unsafe { start(&host.0.plugin) });
        let generation = host.0.scripted_call("set", args).unwrap();
        callback_heap::measure(|| render_owned_loop_block(&host.0, 0));
        assert_eq!(host.0.scripted_status(generation), 1);
    }

    fn render_owned_loop_block(instance: &Instance, frame: usize) -> [[f32; 128]; 2] {
        let mut input = owned_loops::input(frame);
        let mut input_channels = [input[0].as_mut_ptr(), input[1].as_mut_ptr()];
        let input_bus = clap_audio_buffer {
            data32: input_channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut output = [[0.; 128]; 2];
        let mut output_channels = [output[0].as_mut_ptr(), output[1].as_mut_ptr()];
        let mut output_bus = clap_audio_buffer {
            data32: output_channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let block = clap_process {
            steady_time: frame as i64,
            frames_count: 128,
            transport: null(),
            audio_inputs: &input_bus,
            audio_outputs: &mut output_bus,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: null(),
            out_events: null(),
        };
        assert_eq!(
            unsafe { process(&instance.plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        output
    }

    #[test]
    fn clap_owned_loop_publication_matches_native_through_staging_races_stop_and_reopen() {
        let source = owned_loops::document(2, false, 1.);
        let first = owned_loops::document(12, true, 1.);
        let second = owned_loops::document(22, true, 0.7);
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        assert!(instance.restore(source.clone()));
        assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
        let mut reference = owned_loops::prepare(&source);
        let set = |id, value| {
            let runtime = unsafe { &mut *instance.current.load(Ordering::Acquire) };
            let node = runtime.prepared.processor.host_parameters()[0].node;
            assert!(runtime.prepared.processor.set_parameter(node, id, value));
        };
        set(0, 1.);
        assert!(reference.processor.set_parameter(2, 0, 1.));
        let mut tape = Vec::new();
        let mut expected_tape = Vec::new();
        for index in 0..384 {
            if index == 12 {
                assert!(instance.restore_locked_with_parameter_baseline(
                    first.clone(),
                    false,
                    true,
                    PackageUpdate::Preserve,
                    Some(&source)
                ));
                let runtime = unsafe { &mut *instance.current.load(Ordering::Acquire) };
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
                let runtime = unsafe { &mut *instance.current.load(Ordering::Acquire) };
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
                assert!(instance.restore_locked_with_parameter_baseline(
                    second.clone(),
                    false,
                    true,
                    PackageUpdate::Preserve,
                    Some(&first)
                ));
                set(4, 1.);
                assert!(reference.processor.set_parameter(2, 4, 1.));
                assert!(reference.processor.set_parameter(2, 5, 0.7));
            }
            if index == 240 {
                set(2, 0.);
                assert!(reference.processor.set_parameter(2, 2, 0.));
            }
            let actual = callback_heap::measure(|| render_owned_loop_block(&instance, index * 128));
            let expected = owned_loops::render(&mut reference, index * 128);
            assert_eq!(actual, expected, "block {index}");
            if index == 12 || index == 13 {
                assert!(!instance.pending.load(Ordering::Acquire).is_null());
            }
            owned_loops::append(&mut tape, &actual);
            owned_loops::append(&mut expected_tape, &expected);
        }
        let saved = instance.published_state_bytes().unwrap();
        let expected = reference.save_state().unwrap();
        owned_loops::assert_take(&saved, &expected);
        let third = owned_loops::document(32, true, 0.7);
        assert!(instance.restore_locked_with_parameter_baseline(third, false, true, PackageUpdate::Preserve, Some(&second)));
        instance.deactivate();
        let stopped = instance.published_state_bytes().unwrap();
        assert!(reference.finish_recording_loops_for_host_stop());
        let expected = reference.save_state().unwrap();
        owned_loops::assert_take(&stopped, &expected);
        assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
        let mut reference = owned_loops::prepare(&expected);
        for index in 384..448 {
            let actual = callback_heap::measure(|| render_owned_loop_block(&instance, index * 128));
            let expected = owned_loops::render(&mut reference, index * 128);
            assert_eq!(actual, expected);
            owned_loops::append(&mut tape, &actual);
            owned_loops::append(&mut expected_tape, &expected);
        }
        owned_loops::export("clap", &tape, &expected_tape, &stopped);
        instance.deactivate();
    }
    use clap_sys::events::clap_input_events;
    use clap_sys::version::CLAP_VERSION;
    use manifold_native::AudioBlock;

    #[test]
    fn pending_clap_loop_route_keeps_newer_take_on_host_stop() {
        let fixture =
            include_bytes!("../../../projects/graph-workspace/authored-live-loop-route.json");
        NativeProject::parse(fixture).unwrap();
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        assert!(instance.restore(fixture.to_vec()));
        assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
        let runtime = unsafe { &mut *instance.current.load(Ordering::Acquire) };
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
                    instance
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
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
        assert_eq!(
            active_state["signal"]["initialParameters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["nodeId"] == 2 && entry["id"] == 1)
                .unwrap()["value"],
            1.0
        );
        instance.deactivate();
        let mut saved = Vec::new();
        let stream = clap_ostream {
            ctx: (&mut saved as *mut Vec<u8>).cast(),
            write: Some(write),
        };
        assert!(unsafe { save(&instance.plugin, &stream) });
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
        assert!(
            left.iter().all(|value| (*value + 0.6).abs() < 1e-5),
            "{}",
            left[0]
        );
        assert!(right.iter().all(|value| (*value + 0.6).abs() < 1e-5));
    }

    #[test]
    fn active_clap_state_save_reopens_authored_loop_pcm() {
        let fixture =
            include_bytes!("../../../projects/graph-workspace/authored-rack-four-layer-loops.json");
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        assert!(instance.restore(fixture.to_vec()));
        assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
        let runtime = unsafe { &mut *instance.current.load(Ordering::Acquire) };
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
        assert!(instance.published_state_bytes().is_none());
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
        let mut saved = Vec::new();
        let stream = clap_ostream {
            ctx: (&mut saved as *mut Vec<u8>).cast(),
            write: Some(write),
        };
        assert!(unsafe { save(&instance.plugin, &stream) });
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
        let restored = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        assert!(restored.restore(saved));
        assert!(unsafe { activate(&restored.plugin, 48_000., 1, 128) });
        unsafe { reset(&restored.plugin) };
        let playback = unsafe { &mut *restored.current.load(Ordering::Acquire) };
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
        restored.deactivate();
        instance.deactivate();
    }

    #[test]
    fn deactivated_clap_graph_saves_recorded_loop_pcm() {
        let fixture =
            include_bytes!("../../../projects/graph-workspace/authored-rack-four-layer-loops.json");
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        assert!(instance.restore(fixture.to_vec()));
        *instance.configuration.lock().unwrap() = Some((48_000., 128));
        instance.current.store(
            Box::into_raw(instance.prepare(fixture, 48_000., 128, Arc::clone(&instance.values.lock().unwrap())).unwrap()),
            Ordering::Release,
        );
        instance.active.store(true, Ordering::Release);
        let runtime = unsafe { &mut *instance.current.load(Ordering::Acquire) };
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
        instance.deactivate();
        let mut host_saved = Vec::new();
        let stream = clap_ostream {
            ctx: (&mut host_saved as *mut Vec<u8>).cast(),
            write: Some(write),
        };
        assert!(unsafe { save(&instance.plugin, &stream) });
        let project: serde_json::Value = serde_json::from_slice(&host_saved).unwrap();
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
        NativeProject::parse(&host_saved).unwrap();
        assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
        let restored = unsafe { &mut *instance.current.load(Ordering::Acquire) };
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
        instance.deactivate();
        host_saved.clear();
        assert!(unsafe { save(&instance.plugin, &stream) });
        let stopped: serde_json::Value = serde_json::from_slice(&host_saved).unwrap();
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

    #[test]
    fn fixed_value_bank_never_exposes_a_mixed_audio_snapshot() {
        let bank = ValueBank::new([0.25; manifold_native::parameters::STUDIO_HOST_SLOT_COUNT]);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for index in 0..20_000 {
                    bank.write_all([if index & 1 == 0 { 0.75 } else { 0.25 }; manifold_native::parameters::STUDIO_HOST_SLOT_COUNT]);
                }
            });
            for _ in 0..20_000 {
                let values = bank.read_all();
                assert!(values.values().all(|value| *value == values[&0]));
            }
        });
    }

    #[test]
    fn live_state_saves_keep_automated_controls_from_one_block() {
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        let descriptors = instance.descriptors.lock().unwrap().clone();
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
        let bank = Arc::clone(&instance.values.lock().unwrap());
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
                let saved = instance.state_bytes().unwrap();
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
                        .unwrap()
                };
                let normalized_first = first.to_normalized(physical(first) as f32).unwrap();
                let normalized_second = second.to_normalized(physical(second) as f32).unwrap();
                // The initial pair may be read before the first publication.
                if (normalized_first - initial[&first_slot]).abs() > 1e-5
                    || (normalized_second - initial[&second_slot]).abs() > 1e-5
                {
                    assert!(
                        (normalized_first + normalized_second - 1.0).abs() < 1e-5,
                        "saved pair={normalized_first},{normalized_second}; initial pair={},{}",
                        initial[&first_slot],
                        initial[&second_slot]
                    );
                }
                NativeProject::parse(&saved).unwrap();
            }
        });
    }

    #[test]
    fn host_save_waits_for_published_graph_generation() {
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        *instance.configuration.lock().unwrap() = Some((48_000., 128));
        instance.active.store(true, Ordering::Release);
        instance.current.store(
            Box::into_raw(instance.prepare(DEFAULT, 48_000., 128, Arc::clone(&instance.values.lock().unwrap())).unwrap()),
            Ordering::Release,
        );
        let saved = instance.published_state_bytes().unwrap();
        let tone = include_bytes!("../../../projects/graph-workspace/tone-texture.json");
        assert!(instance.restore(tone.to_vec()));
        assert_eq!(instance.published_state_bytes().unwrap(), saved);
        let mut host_saved = Vec::new();
        let stream = clap_ostream {
            ctx: (&mut host_saved as *mut Vec<u8>).cast(),
            write: Some(write),
        };
        assert!(unsafe { save(&instance.plugin, &stream) });
        assert_eq!(host_saved, saved);
        assert!(!instance.restore(b"{broken".to_vec()));
        assert_eq!(instance.published_state_bytes().unwrap(), saved);
        instance.publish();
        let published = instance.published_state_bytes().unwrap();
        host_saved.clear();
        assert!(unsafe { save(&instance.plugin, &stream) });
        assert_eq!(host_saved, published);
        let document: serde_json::Value = serde_json::from_slice(&published).unwrap();
        assert!(
            document["signal"]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|node| node["type"] == "oscillator")
        );
        assert_eq!(instance.published_state_bytes().unwrap(), published);
        assert!(instance.restore(DEFAULT.to_vec()));
        assert_eq!(instance.published_state_bytes().unwrap(), published);
        instance.deactivate();
        assert_eq!(instance.published_state_bytes().unwrap(), saved);
    }

    #[test]
    fn project_import_save_ignores_snapshots_from_the_retired_generation() {
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        *instance.configuration.lock().unwrap() = Some((48_000., 128));
        instance.active.store(true, Ordering::Release);
        let old_runtime = instance.prepare(DEFAULT, 48_000., 128, Arc::clone(&instance.values.lock().unwrap())).unwrap();
        let running = AtomicBool::new(true);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while running.load(Ordering::Acquire) {
                    instance.snapshot(&old_runtime);
                }
            });
            let tone = include_bytes!("../../../projects/graph-workspace/tone-texture.json");
            assert!(instance.restore(tone.to_vec()));
            assert!(!instance.pending.load(Ordering::Acquire).is_null());
            for _ in 0..32 {
                let saved = instance.state_bytes().unwrap();
                let document: serde_json::Value = serde_json::from_slice(&saved).unwrap();
                assert!(
                    document["signal"]["nodes"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|node| node["type"] == "oscillator")
                );
                let reopened = NativeProject::parse(&saved).unwrap();
                assert_eq!(reopened.host_bindings().len(), 12);
            }
            running.store(false, Ordering::Release);
        });
        instance.deactivate();
    }

    unsafe extern "C" fn event_count(events: *const clap_input_events) -> u32 {
        unsafe { (*((*events).ctx as *const Vec<*const clap_event_header>)).len() as u32 }
    }
    unsafe extern "C" fn event_get(
        events: *const clap_input_events,
        index: u32,
    ) -> *const clap_event_header {
        unsafe { (&*((*events).ctx as *const Vec<*const clap_event_header>))[index as usize] }
    }
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    unsafe extern "C" fn output_push(
        output: *const clap_output_events,
        event: *const clap_event_header,
    ) -> bool {
        let collected = unsafe { &mut *((*output).ctx as *mut Vec<(u16, u32, f64)>) };
        let header = unsafe { &*event };
        let (id, value) = if header.type_ == CLAP_EVENT_PARAM_VALUE {
            let event = unsafe { &*(event as *const clap_event_param_value) };
            (event.param_id, event.value)
        } else {
            let event = unsafe { &*(event as *const clap_event_param_gesture) };
            (event.param_id, 0.)
        };
        collected.push((header.type_, id, value));
        true
    }
    unsafe extern "C" fn write(stream: *const clap_ostream, data: *const c_void, size: u64) -> i64 {
        let out = unsafe { &mut *((*stream).ctx as *mut Vec<u8>) };
        out.extend_from_slice(unsafe {
            std::slice::from_raw_parts(data as *const u8, size as usize)
        });
        size as i64
    }
    struct Reader<'a> {
        bytes: &'a [u8],
        offset: usize,
    }
    unsafe extern "C" fn read(stream: *const clap_istream, out: *mut c_void, size: u64) -> i64 {
        let reader = unsafe { &mut *((*stream).ctx as *mut Reader<'_>) };
        let count = (size as usize).min(reader.bytes.len() - reader.offset);
        unsafe {
            ptr::copy_nonoverlapping(
                reader.bytes.as_ptr().add(reader.offset),
                out as *mut u8,
                count,
            )
        };
        reader.offset += count;
        count as i64
    }

    #[test]
    fn inactive_graph_automation_survives_activation_and_state_save() {
        let host = clap_host {
            clap_version: CLAP_VERSION,
            host_data: null_mut(),
            name: c"Test host".as_ptr(),
            vendor: c"Manifold".as_ptr(),
            url: c"https://example.test".as_ptr(),
            version: c"1".as_ptr(),
            get_extension: None,
            request_restart: None,
            request_process: None,
            request_callback: None,
        };
        let plugin =
            unsafe { crate::factory_create(&crate::FACTORY.0, &host, crate::GRAPH_ID.as_ptr()) };
        assert!(unsafe { (*plugin).init.unwrap()(plugin) });
        let binding = NativeProject::parse(DEFAULT).unwrap().host_bindings()[0];
        let event = clap_event_param_value {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_param_value>() as u32,
                time: 0,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_PARAM_VALUE,
                flags: 0,
            },
            param_id: HOST_SLOT_BASE + binding.slot,
            cookie: null_mut(),
            note_id: -1,
            port_index: -1,
            channel: -1,
            key: -1,
            value: 0.42,
        };
        let pointers = vec![&event.header as *const _];
        let events = clap_input_events {
            ctx: &pointers as *const _ as *mut c_void,
            size: Some(event_count),
            get: Some(event_get),
        };
        unsafe { PARAMS.flush.unwrap()(plugin, &events, null()) };
        let mut value = -1.;
        assert!(unsafe { PARAMS.get_value.unwrap()(plugin, event.param_id, &mut value) });
        assert!((value - 0.42).abs() < 1e-6);
        assert!(unsafe { (*plugin).activate.unwrap()(plugin, 48_000., 1, 128) });
        assert!(unsafe { PARAMS.get_value.unwrap()(plugin, event.param_id, &mut value) });
        assert!((value - 0.42).abs() < 0.01);
        let mut saved = Vec::new();
        let stream = clap_ostream {
            ctx: &mut saved as *mut _ as *mut c_void,
            write: Some(write),
        };
        assert!(unsafe { STATE.save.unwrap()(plugin, &stream) });
        assert!(NativeProject::parse(&saved).is_ok());
        unsafe {
            (*plugin).deactivate.unwrap()(plugin);
            (*plugin).destroy.unwrap()(plugin)
        };
    }

    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    #[test]
    fn original_graph_widget_gestures_reach_clap_and_saved_state() {
        let host = clap_host {
            clap_version: CLAP_VERSION,
            host_data: null_mut(),
            name: c"Test host".as_ptr(),
            vendor: c"Manifold".as_ptr(),
            url: c"https://example.test".as_ptr(),
            version: c"1".as_ptr(),
            get_extension: None,
            request_restart: None,
            request_process: None,
            request_callback: None,
        };
        let plugin =
            unsafe { crate::factory_create(&crate::FACTORY.0, &host, crate::GRAPH_ID.as_ptr()) };
        assert!(unsafe { (*plugin).init.unwrap()(plugin) });
        let id = HOST_SLOT_BASE + 1;
        let instance = unsafe { get(plugin) }.unwrap();
        for (kind, value) in [
            (GuiMessageKind::Begin, 0.),
            (GuiMessageKind::Value, 0.71),
            (GuiMessageKind::End, 0.),
        ] {
            assert!(
                instance
                    .gui
                    .enqueue(instance.host, GuiMessage { kind, id, value })
            );
        }
        let mut collected: Vec<(u16, u32, f64)> = Vec::new();
        let output = clap_output_events {
            ctx: &mut collected as *mut _ as *mut c_void,
            try_push: Some(output_push),
        };
        unsafe { PARAMS.flush.unwrap()(plugin, null(), &output) };
        assert_eq!(
            collected,
            vec![
                (CLAP_EVENT_PARAM_GESTURE_BEGIN, id, 0.),
                (CLAP_EVENT_PARAM_VALUE, id, 0.71_f32 as f64),
                (CLAP_EVENT_PARAM_GESTURE_END, id, 0.),
            ]
        );
        let mut public = -1.;
        assert!(unsafe { PARAMS.get_value.unwrap()(plugin, id, &mut public) });
        assert!((public - 0.71).abs() < 1e-6);
        let mut saved = Vec::new();
        let stream = clap_ostream {
            ctx: &mut saved as *mut _ as *mut c_void,
            write: Some(write),
        };
        assert!(unsafe { STATE.save.unwrap()(plugin, &stream) });
        assert!(NativeProject::parse(&saved).is_ok());
        unsafe { (*plugin).destroy.unwrap()(plugin) };
    }

    #[test]
    fn dense_automation_and_wildcard_release_stay_inside_prepared_buffers() {
        let bank = Arc::new(ValueBank::from_slots(normalized_host_values(&slots(&NativeProject::parse(DEFAULT).unwrap()))));
        let mut runtime =
            *manifold_plugin_host::prepare_runtime(DEFAULT, 48_000., 128, bank, (), |_| true).unwrap();
        let id = HOST_SLOT_BASE + 1;
        let points: Vec<_> = (0..1536)
            .map(|index| clap_event_param_value {
                header: clap_event_header {
                    size: std::mem::size_of::<clap_event_param_value>() as u32,
                    time: index / 16,
                    space_id: CLAP_CORE_EVENT_SPACE_ID,
                    type_: CLAP_EVENT_PARAM_VALUE,
                    flags: 0,
                },
                param_id: id,
                cookie: null_mut(),
                note_id: -1,
                port_index: -1,
                channel: -1,
                key: -1,
                value: (index % 101) as f64 / 100.,
            })
            .collect();
        let release = clap_event_note {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_note>() as u32,
                time: 96,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_NOTE_OFF,
                flags: 0,
            },
            note_id: -1,
            port_index: -1,
            channel: -1,
            key: -1,
            velocity: f64::NAN,
        };
        let mut pointers: Vec<_> = points
            .iter()
            .map(|point| &point.header as *const _)
            .collect();
        pointers.push(&release.header);
        let events = clap_input_events {
            ctx: &pointers as *const _ as *mut c_void,
            size: Some(event_count),
            get: Some(event_get),
        };
        assert!(unsafe { collect(&events, 128, &mut runtime) });
        assert_eq!(runtime.automation.len(), 1536);
        assert_eq!(runtime.events[0].kind, EventKind::AllNotesOff);
        let mut left = [0_f32; 128];
        let mut right = [0_f32; 128];
        assert!(
            unsafe {
                runtime.buffers.render(
                    &mut runtime.prepared.processor,
                    RawHostBlock {
                        frames: 128,
                        main: [null(); 2],
                        sidechain: [null(); 2],
                        output: [left.as_mut_ptr(), right.as_mut_ptr()],
                        events: &runtime.events,
                        automation: &runtime.automation,
                    },
                )
            }
            .is_ok()
        );
    }

    #[test]
    fn graph_clap_note_and_automation_match_native_and_state_reopens() {
        let host = clap_host {
            clap_version: CLAP_VERSION,
            host_data: null_mut(),
            name: c"Test host".as_ptr(),
            vendor: c"Manifold".as_ptr(),
            url: c"https://example.test".as_ptr(),
            version: c"1".as_ptr(),
            get_extension: None,
            request_restart: None,
            request_process: None,
            request_callback: None,
        };
        let plugin =
            unsafe { crate::factory_create(&crate::FACTORY.0, &host, crate::GRAPH_ID.as_ptr()) };
        assert!(unsafe { (*plugin).init.unwrap()(plugin) });
        assert_eq!(unsafe { crate::factory_count(&crate::FACTORY.0) }, 2);
        assert_eq!(unsafe { NOTE_PORTS.count.unwrap()(plugin, true) }, 1);
        assert_eq!(
            unsafe { PARAMS.count.unwrap()(plugin) },
            manifold_native::parameters::STUDIO_HOST_SLOT_COUNT as u32
        );
        assert!(unsafe { (*plugin).activate.unwrap()(plugin, 48_000., 1, 128) });
        assert!(unsafe { (*plugin).start_processing.unwrap()(plugin) });

        let project = NativeProject::parse(DEFAULT).unwrap();
        let slot = project
            .host_bindings()
            .iter()
            .find(|binding| {
                project
                    .host_parameters()
                    .iter()
                    .any(|parameter| parameter.id == binding.graph_parameter && !parameter.discrete)
            })
            .unwrap()
            .slot;
        let midi = 4_u64;
        let note = clap_event_note {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_note>() as u32,
                time: 0,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_NOTE_ON,
                flags: 0,
            },
            note_id: -1,
            port_index: 0,
            channel: 0,
            key: 60,
            velocity: 0.8,
        };
        let automation = clap_event_param_value {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_param_value>() as u32,
                time: 32,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_PARAM_VALUE,
                flags: 0,
            },
            param_id: HOST_SLOT_BASE + slot,
            cookie: null_mut(),
            note_id: -1,
            port_index: -1,
            channel: -1,
            key: -1,
            value: 0.73,
        };
        let pointers = vec![&note.header as *const _, &automation.header as *const _];
        let input_events = clap_input_events {
            ctx: &pointers as *const _ as *mut c_void,
            size: Some(event_count),
            get: Some(event_get),
        };
        let mut left = [0_f32; 128];
        let mut right = [0_f32; 128];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = clap_audio_buffer {
            data32: channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: null(),
            audio_outputs: &mut output,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: &input_events,
            out_events: null(),
        };
        assert_eq!(
            unsafe { (*plugin).process.unwrap()(plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        assert!(left.iter().any(|sample| sample.abs() > 0.00001));

        let mut native = project.prepare(48_000., 128).unwrap();
        let mut buffers = HostBuffers::prepare(128);
        let mut expected_left = [0_f32; 128];
        let mut expected_right = [0_f32; 128];
        unsafe {
            buffers
                .render(
                    &mut native,
                    RawHostBlock {
                        frames: 128,
                        main: [null(); 2],
                        sidechain: [null(); 2],
                        output: [expected_left.as_mut_ptr(), expected_right.as_mut_ptr()],
                        events: &[TimedEvent {
                            offset: 0,
                            node: midi,
                            kind: EventKind::NoteOn {
                                channel: 0,
                                note: 60,
                                velocity: 102,
                            },
                        }],
                        automation: &[TimedAutomation {
                            offset: 32,
                            id: u64::from(HOST_SLOT_BASE + slot),
                            normalized: 0.73,
                        }],
                    },
                )
                .unwrap()
        };
        assert_eq!(left, expected_left);
        assert_eq!(right, expected_right);

        unsafe {
            (*plugin).stop_processing.unwrap()(plugin);
            (*plugin).reset.unwrap()(plugin);
            (*plugin).reset.unwrap()(plugin);
            assert!((*plugin).start_processing.unwrap()(plugin));
        }
        let empty_pointers: Vec<*const clap_event_header> = Vec::new();
        let empty_events = clap_input_events {
            ctx: &empty_pointers as *const _ as *mut c_void,
            size: Some(event_count),
            get: Some(event_get),
        };
        block.in_events = &empty_events;
        assert_eq!(
            unsafe { (*plugin).process.unwrap()(plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        assert_eq!(left, [0.0; 128]);
        assert_eq!(right, [0.0; 128]);
        let mut retained = -1.0;
        assert!(unsafe { PARAMS.get_value.unwrap()(plugin, HOST_SLOT_BASE + slot, &mut retained) });
        assert!((retained - 0.73).abs() < 0.001);

        let note_pointers = vec![&note.header as *const _];
        let note_events = clap_input_events {
            ctx: &note_pointers as *const _ as *mut c_void,
            size: Some(event_count),
            get: Some(event_get),
        };
        block.in_events = &note_events;
        assert_eq!(
            unsafe { (*plugin).process.unwrap()(plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        native.reset_processing();
        unsafe {
            buffers
                .render(
                    &mut native,
                    RawHostBlock {
                        frames: 128,
                        main: [null(); 2],
                        sidechain: [null(); 2],
                        output: [expected_left.as_mut_ptr(), expected_right.as_mut_ptr()],
                        events: &[TimedEvent {
                            offset: 0,
                            node: midi,
                            kind: EventKind::NoteOn {
                                channel: 0,
                                note: 60,
                                velocity: 102,
                            },
                        }],
                        automation: &[],
                    },
                )
                .unwrap();
        }
        assert_eq!(left, expected_left);
        assert_eq!(right, expected_right);

        let mut saved = Vec::new();
        let stream = clap_ostream {
            ctx: &mut saved as *mut _ as *mut c_void,
            write: Some(write),
        };
        assert!(unsafe { STATE.save.unwrap()(plugin, &stream) });
        let restored = NativeProject::parse(&saved).unwrap();
        assert_eq!(
            restored.host_bindings(),
            NativeProject::parse(DEFAULT).unwrap().host_bindings()
        );
        unsafe {
            (*plugin).stop_processing.unwrap()(plugin);
            (*plugin).deactivate.unwrap()(plugin);
            (*plugin).destroy.unwrap()(plugin)
        };
        let reopened =
            unsafe { crate::factory_create(&crate::FACTORY.0, &host, crate::GRAPH_ID.as_ptr()) };
        assert!(unsafe { (*reopened).init.unwrap()(reopened) });
        let mut reader = Reader {
            bytes: &saved,
            offset: 0,
        };
        let input = clap_istream {
            ctx: &mut reader as *mut _ as *mut c_void,
            read: Some(read),
        };
        assert!(unsafe { STATE.load.unwrap()(reopened, &input) });
        assert!(unsafe { (*reopened).activate.unwrap()(reopened, 48_000., 1, 128) });
        let mut value = -1.;
        assert!(unsafe { PARAMS.get_value.unwrap()(reopened, HOST_SLOT_BASE + slot, &mut value) });
        assert!((value - 0.73).abs() < 0.001);
        unsafe {
            (*reopened).deactivate.unwrap()(reopened);
            (*reopened).destroy.unwrap()(reopened)
        };
    }

    #[test]
    fn live_named_route_changes_clap_callback_and_published_host_save() {
        let authored =
            include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
        let changed = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        let reference = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        for instance in [&changed, &reference] {
            assert!(instance.restore(authored.to_vec()));
            assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
        }
        let render = |instance: &Instance| {
            let mut left = [0_f32; 128];
            let mut right = [0_f32; 128];
            let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
            let mut output = clap_audio_buffer {
                data32: channels.as_mut_ptr(),
                data64: null_mut(),
                channel_count: 2,
                latency: 0,
                constant_mask: 0,
            };
            let block = clap_process {
                steady_time: 0,
                frames_count: 128,
                transport: null(),
                audio_inputs: null(),
                audio_outputs: &mut output,
                audio_inputs_count: 0,
                audio_outputs_count: 1,
                in_events: null(),
                out_events: null(),
            };
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
            assert_eq!(left, right);
            left
        };
        assert_eq!(render(&changed), render(&reference));
        let before = changed.published_state_bytes().unwrap();
        let generation = changed
            .request_live_route(6, "cv", Some((5, "uni")))
            .unwrap();
        assert_eq!(changed.published_state_bytes().unwrap(), before);
        let after_audio = render(&changed);
        let old_audio = render(&reference);
        assert!(
            after_audio
                .iter()
                .zip(old_audio)
                .any(|(a, b)| (a - b).abs() > 0.001)
        );
        assert_eq!(changed.live_route_status(generation), Some(true));
        let saved = changed.published_state_bytes().unwrap();
        let document: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(
            document["signal"]["connections"]
                .as_array()
                .unwrap()
                .iter()
                .find(|edge| edge["from"] == 5)
                .unwrap()["outputPort"],
            2
        );
        assert!(
            changed
                .request_live_route(6, "audio", Some((5, "uni")))
                .is_none()
        );
        assert_eq!(changed.published_state_bytes().unwrap(), saved);
        changed.deactivate();
        reference.deactivate();
    }

    #[test]
    fn queued_route_survives_clap_deactivation_as_next_activation_state() {
        let authored =
            include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        assert!(instance.restore(authored.to_vec()));
        assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
        assert!(
            instance
                .request_live_route(6, "cv", Some((5, "uni")))
                .is_some()
        );
        instance.deactivate();
        let saved = instance.published_state_bytes().unwrap();
        let document: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        assert!(
            document["signal"]["connections"]
                .as_array()
                .unwrap()
                .iter()
                .any(|edge| edge["from"] == 5 && edge["to"] == 6 && edge["outputPort"] == 2)
        );
        assert!(!instance.live_routes.pending());
        assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
        assert_eq!(instance.published_state_bytes().unwrap(), saved);
        instance.deactivate();
    }

    #[test]
    fn javascript_authored_graph_matches_native_in_clap_callback() {
        let authored =
            include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        let plugin = &instance.plugin as *const clap_plugin;
        assert!(instance.restore(authored.to_vec()));
        assert!(unsafe { activate(plugin, 48_000., 1, 128) });
        let mut left = [0_f32; 128];
        let mut right = [0_f32; 128];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = clap_audio_buffer {
            data32: channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: null(),
            audio_outputs: &mut output,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: null(),
            out_events: null(),
        };
        assert_eq!(unsafe { process(plugin, &block) }, CLAP_PROCESS_CONTINUE);
        let project = NativeProject::parse(authored).unwrap();
        let mut reference = project.prepare_with_state(48_000., 128).unwrap();
        let mut buffers = HostBuffers::prepare(128);
        let mut expected_left = [0_f32; 128];
        let mut expected_right = [0_f32; 128];
        unsafe {
            buffers.render(
                &mut reference.processor,
                RawHostBlock {
                    frames: 128,
                    main: [null(), null()],
                    sidechain: [null(), null()],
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
                .all(|(actual, expected)| (actual - expected).abs() < 1e-7)
        );
        assert!(
            right
                .iter()
                .zip(expected_right)
                .all(|(actual, expected)| (actual - expected).abs() < 1e-7)
        );
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
        let saved = instance.state_bytes().unwrap();
        NativeProject::parse(&saved).unwrap();
        let saved_json: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(saved_json["signal"]["connections"][2]["outputPort"], 1);
        instance.deactivate();
    }

    #[test]
    fn authored_cv_chains_match_native_in_clap_callback() {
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
            let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
            assert!(instance.restore(authored.to_vec()));
            assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
            let mut left = [0_f32; 128];
            let mut right = [0_f32; 128];
            let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
            let mut output = clap_audio_buffer {
                data32: channels.as_mut_ptr(),
                data64: null_mut(),
                channel_count: 2,
                latency: 0,
                constant_mask: 0,
            };
            let block = clap_process {
                steady_time: 0,
                frames_count: 128,
                transport: null(),
                audio_inputs: null(),
                audio_outputs: &mut output,
                audio_inputs_count: 0,
                audio_outputs_count: 1,
                in_events: null(),
                out_events: null(),
            };
            let project = NativeProject::parse(authored).unwrap();
            let mut reference = project.prepare_with_state(48_000., 128).unwrap();
            let mut buffers = HostBuffers::prepare(128);
            let mut expected_left = [0_f32; 128];
            let mut expected_right = [0_f32; 128];
            for _ in 0..4 {
                assert_eq!(
                    unsafe { process(&instance.plugin, &block) },
                    CLAP_PROCESS_CONTINUE
                );
                unsafe {
                    buffers.render(
                        &mut reference.processor,
                        RawHostBlock {
                            frames: 128,
                            main: [null(), null()],
                            sidechain: [null(), null()],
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
            let saved = instance.published_state_bytes().unwrap();
            NativeProject::parse(&saved).unwrap();
            let saved_json: serde_json::Value = serde_json::from_slice(&saved).unwrap();
            assert_eq!(
                saved_json["signal"]["nodes"].as_array().unwrap().len(),
                expected_nodes
            );
            instance.deactivate();
        }
    }

    #[test]
    fn legacy_authored_graph_and_fx_swap_publish_while_clap_audio_runs() {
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

        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        assert!(instance.restore(authored.to_vec()));
        assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
        let mut input_left: [f32; 128] = std::array::from_fn(|i| ((i % 16) as f32 - 8.) / 8.);
        let mut input_right: [f32; 128] =
            std::array::from_fn(|i| (((i * 3) % 16) as f32 - 8.) / 8.);
        let mut input_channels = [input_left.as_mut_ptr(), input_right.as_mut_ptr()];
        let input = clap_audio_buffer {
            data32: input_channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut left = [0_f32; 128];
        let mut right = [0_f32; 128];
        let mut output_channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = clap_audio_buffer {
            data32: output_channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: &input,
            audio_outputs: &mut output,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: null(),
            out_events: null(),
        };
        assert_eq!(
            unsafe { process(&instance.plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        assert!(left.iter().any(|sample| sample.abs() > 0.01));
        let mut reference = NativeProject::parse(authored)
            .unwrap()
            .prepare_with_state(48_000., 128)
            .unwrap();
        let mut reference_block = || {
            let mut reference_left = [0_f32; 128];
            let mut reference_right = [0_f32; 128];
            reference
                .processor
                .process(manifold_native::AudioBlock {
                    main: Some([&input_left, &input_right]),
                    sidechain: None,
                    output: [&mut reference_left, &mut reference_right],
                    events: &[],
                })
                .unwrap();
            (reference_left, reference_right)
        };
        let (expected_left, expected_right) = reference_block();
        assert_eq!(left, expected_left);
        assert_eq!(right, expected_right);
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
        assert!(instance.restore(serde_json::to_vec(&renumbered).unwrap()));
        let (expected_left, expected_right) = reference_block();
        assert_eq!(
            unsafe { process(&instance.plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        assert_eq!(left, expected_left);
        assert_eq!(right, expected_right);
        let wet = left;
        let published = instance.published_state_bytes().unwrap();
        let published_document: serde_json::Value = serde_json::from_slice(&published).unwrap();
        assert_eq!(published_document["instances"].as_array().unwrap().len(), 2);
        assert_eq!(
            published_document["signal"]["nodes"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        assert!(instance.restore(bypass));
        assert_eq!(instance.published_state_bytes().unwrap(), published);
        assert_eq!(
            unsafe { process(&instance.plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        assert!(left.iter().zip(wet).any(|(a, b)| (a - b).abs() > 0.05));
        let saved: serde_json::Value =
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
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
        assert!(instance.restore(gain_slots.to_vec()));
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        let gain_audio = left;
        let gain_published = instance.published_state_bytes().unwrap();
        let gain_state: serde_json::Value = serde_json::from_slice(&gain_published).unwrap();
        assert_eq!(gain_state["signal"]["nodes"].as_array().unwrap().len(), 10);
        assert_eq!(gain_state["controls"].as_array().unwrap().len(), 6);
        assert!(instance.restore(width_slot.to_vec()));
        assert_eq!(instance.published_state_bytes().unwrap(), gain_published);
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        assert!(
            left.iter()
                .zip(gain_audio)
                .any(|(a, b)| (a - b).abs() > 0.03)
        );
        let width_state: serde_json::Value =
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
        assert_eq!(width_state["signal"]["nodes"].as_array().unwrap().len(), 12);
        assert_eq!(width_state["controls"].as_array().unwrap()[1]["value"], 1);
        let rack_filter =
            include_bytes!("../../../projects/graph-workspace/authored-rack-filter.json");
        let rack_fx = include_bytes!("../../../projects/graph-workspace/authored-rack-fx.json");
        let rack_eq = include_bytes!("../../../projects/graph-workspace/authored-rack-eq.json");
        assert!(instance.restore(rack_filter.to_vec()));
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        let filter_audio = left;
        assert!(instance.restore(rack_fx.to_vec()));
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        assert!(
            left.iter()
                .zip(filter_audio)
                .any(|(a, b)| (a - b).abs() > 0.01)
        );
        let fx_saved: serde_json::Value =
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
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
        assert!(instance.restore(rack_eq.to_vec()));
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        assert!(
            left.iter()
                .zip(filter_audio)
                .any(|(a, b)| (a - b).abs() > 0.01)
        );
        let rack_saved: serde_json::Value =
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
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
        assert!(instance.restore(rack_blend.to_vec()));
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        let blend_saved: serde_json::Value =
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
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
        assert!(instance.restore(rack_ring.to_vec()));
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        let ring_saved: serde_json::Value =
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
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
            assert!(instance.restore(bytes.to_vec()));
            for _ in 0..12 {
                assert_eq!(
                    unsafe { process(&instance.plugin, &block) },
                    CLAP_PROCESS_CONTINUE
                );
            }
            let saved: serde_json::Value =
                serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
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
            assert!(instance.restore(bytes.to_vec()));
            for _ in 0..12 {
                assert_eq!(
                    unsafe { process(&instance.plugin, &block) },
                    CLAP_PROCESS_CONTINUE
                );
            }
            let saved: serde_json::Value =
                serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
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
        assert!(instance.restore(rack_oscillator.to_vec()));
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
        let oscillator_saved: serde_json::Value =
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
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
        assert!(instance.restore(rack_voice.to_vec()));
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
        let voice_saved: serde_json::Value =
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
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
        assert!(instance.restore(vocoder.to_vec()));
        for _ in 0..64 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        assert!(left.iter().any(|sample| sample.abs() > 0.01));
        let vocoder_saved: serde_json::Value =
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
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
        assert!(instance.restore(rack_sample.to_vec()));
        assert_eq!(
            unsafe { process(&instance.plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        let sample_saved: serde_json::Value =
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
        assert_eq!(sample_saved["assets"].as_array().unwrap().len(), 1);
        assert_eq!(sample_saved["sampleBindings"].as_array().unwrap().len(), 7);
        let rack_sample_host = include_bytes!(
            "../../../projects/graph-workspace/authored-rack-module-host-sample.json"
        );
        assert!(instance.restore(rack_sample_host.to_vec()));
        assert_eq!(
            unsafe { process(&instance.plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        let rack_sample_saved: serde_json::Value =
            serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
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
        instance.deactivate();
    }

    #[test]
    fn clap_audio_callback_captures_sidechain_and_publishes_portable_sample() {
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        let plugin = &instance.plugin as *const clap_plugin;
        let authored =
            include_bytes!("../../../projects/graph-workspace/retrospective-multisource.json");
        assert!(instance.restore(authored.to_vec()));
        assert!(unsafe { activate(plugin, 48_000., 1, 128) });
        let mut main_left = [0.25_f32; 128];
        let mut main_right = [0.25_f32; 128];
        let mut side_left = [-0.5_f32; 128];
        let mut side_right = [-0.5_f32; 128];
        let mut main_channels = [main_left.as_mut_ptr(), main_right.as_mut_ptr()];
        let mut side_channels = [side_left.as_mut_ptr(), side_right.as_mut_ptr()];
        let inputs = [
            clap_audio_buffer {
                data32: main_channels.as_mut_ptr(),
                data64: null_mut(),
                channel_count: 2,
                latency: 0,
                constant_mask: 0,
            },
            clap_audio_buffer {
                data32: side_channels.as_mut_ptr(),
                data64: null_mut(),
                channel_count: 2,
                latency: 0,
                constant_mask: 0,
            },
        ];
        let mut left = [0_f32; 128];
        let mut right = [0_f32; 128];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = clap_audio_buffer {
            data32: channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: inputs.as_ptr(),
            audio_outputs: &mut output,
            audio_inputs_count: 2,
            audio_outputs_count: 1,
            in_events: null(),
            out_events: null(),
        };
        for _ in 0..75 {
            assert_eq!(
                callback_heap::measure(|| unsafe { process(plugin, &block) }),
                CLAP_PROCESS_CONTINUE
            );
        }
        assert!(!instance.request_capture(10, 1_440_001));
        assert!(instance.request_capture(10, 9_600));
        let mut published = false;
        for _ in 0..100 {
            assert_eq!(
                callback_heap::measure(|| unsafe { process(plugin, &block) }),
                CLAP_PROCESS_CONTINUE
            );
            if let Some(result) = instance.finish_capture(5, "CLAP sidechain take") {
                assert!(result);
                published = true;
                break;
            }
        }
        assert!(published);
        let saved = instance.state_bytes().unwrap();
        let document: serde_json::Value = serde_json::from_slice(&saved).unwrap();
        assert_eq!(document["signal"]["selectedCaptureNodeId"], 10);
        assert_eq!(document["assets"][0]["frames"], 9_600);
        let note = clap_event_note {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_note>() as u32,
                time: 0,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_NOTE_ON,
                flags: 0,
            },
            note_id: -1,
            port_index: 0,
            channel: 0,
            key: 60,
            velocity: 1.0,
        };
        let pointers = vec![&note.header as *const _];
        let events = clap_input_events {
            ctx: &pointers as *const _ as *mut c_void,
            size: Some(event_count),
            get: Some(event_get),
        };
        block.in_events = &events;
        assert_eq!(
            callback_heap::measure(|| unsafe { process(plugin, &block) }),
            CLAP_PROCESS_CONTINUE
        );
        assert!(left.iter().any(|sample| *sample < -0.01));
        block.in_events = null();
        let mailbox = instance.capture_mailbox().unwrap();
        assert!(mailbox.request(10, 9_600));
        let mut second = None;
        for _ in 0..100 {
            assert_eq!(
                callback_heap::measure(|| unsafe { process(plugin, &block) }),
                CLAP_PROCESS_CONTINUE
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
        assert!(instance.request_capture_free_arm(10));
        assert_eq!(
            callback_heap::measure(|| unsafe { process(plugin, &block) }),
            CLAP_PROCESS_CONTINUE
        );
        let old_runtime = instance.current.load(Ordering::Acquire);
        let old_mailbox = instance.capture_mailbox().unwrap();
        let mut edited: serde_json::Value =
            serde_json::from_slice(&instance.state_bytes().unwrap()).unwrap();
        for node in edited["signal"]["nodes"].as_array_mut().unwrap() {
            if node["type"] == "retrospective-capture" {
                node["a"] = serde_json::json!(31);
            }
            if node["id"] == 9 {
                node["a"] = serde_json::json!(2);
            }
        }
        assert!(instance.restore_locked(serde_json::to_vec(&edited).unwrap(), true, false, PackageUpdate::Preserve));
        assert!(!instance.pending.load(Ordering::Acquire).is_null());
        assert!(Arc::ptr_eq(
            &old_mailbox,
            &instance.capture_mailbox().unwrap()
        ));
        for _ in 0..2 {
            assert_eq!(
                callback_heap::measure(|| unsafe { process(plugin, &block) }),
                CLAP_PROCESS_CONTINUE
            );
            assert_eq!(
                instance.current.load(Ordering::Acquire),
                old_runtime,
                "armed take keeps its audio owner"
            );
        }
        assert!(instance.request_capture_free_stop(10));
        let mut free_published = false;
        for _ in 0..100 {
            assert_eq!(
                callback_heap::measure(|| unsafe { process(plugin, &block) }),
                CLAP_PROCESS_CONTINUE
            );
            if let Some(result) = instance.finish_capture(5, "CLAP free take") {
                assert!(result);
                free_published = true;
                break;
            }
        }
        assert!(free_published);
        let free_state: serde_json::Value =
            serde_json::from_slice(&instance.state_bytes().unwrap()).unwrap();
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
            callback_heap::measure(|| unsafe { process(plugin, &block) }),
            CLAP_PROCESS_CONTINUE
        );
        let adopted_mailbox = instance.capture_mailbox().unwrap();
        assert_eq!(adopted_mailbox.max_frames(), 31 * 48_000);
        assert!(!Arc::ptr_eq(&old_mailbox, &adopted_mailbox));
        instance.deactivate();
    }

    fn browser_capture_reopens_and_plays_in_clap(
        bytes: &[u8],
        expected_mode: &str,
        expected_frames: u64,
    ) {
        let host = clap_host {
            clap_version: CLAP_VERSION,
            host_data: null_mut(),
            name: c"Test host".as_ptr(),
            vendor: c"Manifold".as_ptr(),
            url: c"https://example.test".as_ptr(),
            version: c"1".as_ptr(),
            get_extension: None,
            request_restart: None,
            request_process: None,
            request_callback: None,
        };
        let plugin =
            unsafe { crate::factory_create(&crate::FACTORY.0, &host, crate::GRAPH_ID.as_ptr()) };
        assert!(unsafe { (*plugin).init.unwrap()(plugin) });
        let mut reader = Reader { bytes, offset: 0 };
        let input = clap_istream {
            ctx: &mut reader as *mut _ as *mut c_void,
            read: Some(read),
        };
        assert!(unsafe { STATE.load.unwrap()(plugin, &input) });
        assert!(unsafe { (*plugin).activate.unwrap()(plugin, 48_000., 1, 128) });
        assert!(unsafe { (*plugin).start_processing.unwrap()(plugin) });
        let note = clap_event_note {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_note>() as u32,
                time: 0,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_NOTE_ON,
                flags: 0,
            },
            note_id: -1,
            port_index: 0,
            channel: 0,
            key: 60,
            velocity: 1.0,
        };
        let pointers = vec![&note.header as *const _];
        let events = clap_input_events {
            ctx: &pointers as *const _ as *mut c_void,
            size: Some(event_count),
            get: Some(event_get),
        };
        let mut left = [0_f32; 128];
        let mut right = [0_f32; 128];
        let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = clap_audio_buffer {
            data32: channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: null(),
            audio_outputs: &mut output,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: &events,
            out_events: null(),
        };
        assert_eq!(
            unsafe { (*plugin).process.unwrap()(plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );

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
                        main: [null(); 2],
                        sidechain: [null(); 2],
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
        let mut saved = Vec::new();
        let stream = clap_ostream {
            ctx: &mut saved as *mut _ as *mut c_void,
            write: Some(write),
        };
        assert!(unsafe { STATE.save.unwrap()(plugin, &stream) });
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
        unsafe {
            (*plugin).stop_processing.unwrap()(plugin);
            (*plugin).deactivate.unwrap()(plugin);
            (*plugin).destroy.unwrap()(plugin);
        }
    }

    #[test]
    fn browser_two_source_capture_reopens_and_plays_in_clap() {
        browser_capture_reopens_and_plays_in_clap(
            include_bytes!("../../../artifacts/fixtures/two-source-browser-capture.json"),
            "bars",
            9_600,
        );
    }

    #[test]
    fn standalone_sample_browser_take_reopens_and_plays_in_clap() {
        browser_capture_reopens_and_plays_in_clap(
            include_bytes!("../../../web/public/standalone-sample-browser-project.json"),
            "seconds",
            24_000,
        );
    }

    #[test]
    fn clap_host_automation_survives_script_composition_and_stop_during_preparation() {
        for stop_before_publication in [false, true] {
            let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
            assert!(instance.restore_package(include_bytes!(
                "../../../web/public/packages/fx-slot-swap.manifold.json"
            )));
            assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
            let descriptor = instance.descriptors.lock().unwrap()[&0].unwrap();
            let event = clap_event_param_value {
                header: clap_event_header {
                    size: std::mem::size_of::<clap_event_param_value>() as u32,
                    time: 0,
                    space_id: CLAP_CORE_EVENT_SPACE_ID,
                    type_: CLAP_EVENT_PARAM_VALUE,
                    flags: 0,
                },
                param_id: HOST_SLOT_BASE,
                cookie: null_mut(),
                note_id: -1,
                port_index: -1,
                channel: -1,
                key: -1,
                value: descriptor.to_normalized(0.375).unwrap().into(),
            };
            let pointers = vec![&event.header as *const _];
            let events = clap_input_events {
                ctx: &pointers as *const _ as *mut c_void,
                size: Some(event_count),
                get: Some(event_get),
            };
            unsafe {
                flush(&instance.plugin, &events, null());
            }
            let generation = instance
                .scripted_set_path("/test/fxslot/slotA/select", 1.)
                .unwrap();
            let old = unsafe { &mut *instance.current.load(Ordering::Acquire) };
            assert!(old.prepared.processor.set_parameter(4_u32.into(), 0, 0.625));
            instance.snapshot(old);
            if stop_before_publication {
                instance.deactivate();
            } else {
                unsafe {
                    flush(&instance.plugin, null(), null());
                }
            }
            assert_eq!(instance.scripted_status(generation), 1);
            let saved = instance.host_state_bytes().unwrap();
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
            let reopened = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
            assert!(reopened.restore_package(&saved));
            let second = reopened
                .scripted_set_path("/test/fxslot/slotB/select", 1.)
                .unwrap();
            assert_eq!(reopened.scripted_status(second), 1);
        }
    }

    #[test]
    fn packaged_js_fx_controller_survives_closed_editor_clap_save_and_reopen() {
        let package = include_bytes!("../../../web/public/packages/fx-slot-swap.manifold.json");
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        assert!(unsafe {
            STATE.load.unwrap()(
                &instance.plugin,
                &clap_istream {
                    ctx: &mut Reader {
                        bytes: package,
                        offset: 0,
                    } as *mut _ as *mut c_void,
                    read: Some(read),
                },
            )
        });
        assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
        let mut input_left: [f32; 128] = std::array::from_fn(|i| ((i % 16) as f32 - 8.) / 8.);
        let mut input_right: [f32; 128] =
            std::array::from_fn(|i| (((i * 3) % 16) as f32 - 8.) / 8.);
        let mut input_channels = [input_left.as_mut_ptr(), input_right.as_mut_ptr()];
        let input = clap_audio_buffer {
            data32: input_channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut left = [0_f32; 128];
        let mut right = [0_f32; 128];
        let mut output_channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = clap_audio_buffer {
            data32: output_channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: &input,
            audio_outputs: &mut output,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: null(),
            out_events: null(),
        };
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        let before = left;
        let script_extension =
            unsafe { extension(&instance.plugin, c"manifold.project.script.v1".as_ptr()) }
                as *const ClapProjectScript;
        assert!(!script_extension.is_null());
        let mut generation = 0;
        assert!(unsafe {
            (*script_extension).set_path.unwrap()(
                &instance.plugin,
                c"/test/fxslot/slotA/select".as_ptr(),
                1.0,
                &mut generation,
            )
        });
        assert_eq!(
            unsafe { (*script_extension).status.unwrap()(&instance.plugin, generation) },
            0
        );
        let mut before_save = Vec::new();
        assert!(unsafe {
            STATE.save.unwrap()(
                &instance.plugin,
                &clap_ostream {
                    ctx: &mut before_save as *mut _ as *mut c_void,
                    write: Some(write),
                },
            )
        });
        let before_package = ProjectPackage::parse(&before_save).unwrap();
        let before_state: serde_json::Value =
            serde_json::from_slice(before_package.state()).unwrap();
        assert_eq!(
            before_state["signal"]["nodes"].as_array().unwrap().len(),
            10
        );
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        assert_eq!(
            unsafe { (*script_extension).status.unwrap()(&instance.plugin, generation) },
            1
        );
        assert!(left.iter().zip(before).any(|(a, b)| (a - b).abs() > 0.03));
        let mut after_save = Vec::new();
        assert!(unsafe {
            STATE.save.unwrap()(
                &instance.plugin,
                &clap_ostream {
                    ctx: &mut after_save as *mut _ as *mut c_void,
                    write: Some(write),
                },
            )
        });
        let after_package = ProjectPackage::parse(&after_save).unwrap();
        let after_state: serde_json::Value = serde_json::from_slice(after_package.state()).unwrap();
        assert_eq!(after_state["signal"]["nodes"].as_array().unwrap().len(), 12);
        assert_eq!(after_state["controls"].as_array().unwrap()[1]["value"], 1);
        let reopened = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        assert!(unsafe {
            STATE.load.unwrap()(
                &reopened.plugin,
                &clap_istream {
                    ctx: &mut Reader {
                        bytes: &after_save,
                        offset: 0,
                    } as *mut _ as *mut c_void,
                    read: Some(read),
                },
            )
        });
        assert!(unsafe { activate(&reopened.plugin, 48_000., 1, 128) });
        let extension =
            unsafe { extension(&reopened.plugin, c"manifold.project.script.v1".as_ptr()) }
                as *const ClapProjectScript;
        let mut second_generation = 0;
        assert!(unsafe {
            (*extension).set_path.unwrap()(
                &reopened.plugin,
                c"/test/fxslot/slotB/select".as_ptr(),
                1.0,
                &mut second_generation,
            )
        });
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&reopened.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        assert_eq!(
            unsafe { (*extension).status.unwrap()(&reopened.plugin, second_generation) },
            1
        );
        let saved = ProjectPackage::parse(&reopened.host_state_bytes().unwrap()).unwrap();
        let state: serde_json::Value = serde_json::from_slice(saved.state()).unwrap();
        assert_eq!(state["signal"]["nodes"].as_array().unwrap().len(), 14);
    }

    #[test]
    fn packaged_js_parameter_and_route_publish_in_clap_and_survive_host_reopen() {
        let package =
            include_bytes!("../../../web/public/packages/dsp-live-scripting.manifold.json");
        let instance = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        assert!(unsafe {
            STATE.load.unwrap()(
                &instance.plugin,
                &clap_istream {
                    ctx: &mut Reader {
                        bytes: package,
                        offset: 0,
                    } as *mut _ as *mut c_void,
                    read: Some(read),
                },
            )
        });
        assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
        let mut input_left: [f32; 128] = std::array::from_fn(|i| (i as f32 * 0.17).sin() * 0.25);
        let mut input_right: [f32; 128] = std::array::from_fn(|i| (i as f32 * 0.11).sin() * -0.25);
        let mut input_channels = [input_left.as_mut_ptr(), input_right.as_mut_ptr()];
        let input = clap_audio_buffer {
            data32: input_channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut left = [0_f32; 128];
        let mut right = [0_f32; 128];
        let mut output_channels = [left.as_mut_ptr(), right.as_mut_ptr()];
        let mut output = clap_audio_buffer {
            data32: output_channels.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: &input,
            audio_outputs: &mut output,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: null(),
            out_events: null(),
        };
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        let before = left;
        let extension =
            unsafe { extension(&instance.plugin, c"manifold.project.script.v1".as_ptr()) }
                as *const ClapProjectScript;
        assert!(!extension.is_null());
        let mut gain_generation = 0;
        assert!(unsafe {
            (*extension).set_path.unwrap()(
                &instance.plugin,
                c"/dsp/live/input_gain".as_ptr(),
                0.4,
                &mut gain_generation,
            )
        });
        assert_eq!(
            unsafe { (*extension).status.unwrap()(&instance.plugin, gain_generation) },
            0
        );
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        assert_eq!(
            unsafe { (*extension).status.unwrap()(&instance.plugin, gain_generation) },
            1
        );
        assert!(left.iter().zip(before).any(|(a, b)| (a - b).abs() > 0.001));
        let gain_output = left;
        let args = br#"["/dsp/live/nodes/input_trim"]"#;
        let mut generation = 0;
        assert!(unsafe {
            (*extension).call_json.unwrap()(
                &instance.plugin,
                c"routeOutput".as_ptr(),
                args.as_ptr(),
                args.len(),
                &mut generation,
            )
        });
        assert_eq!(
            unsafe { (*extension).status.unwrap()(&instance.plugin, generation) },
            0
        );
        for _ in 0..12 {
            assert_eq!(
                unsafe { process(&instance.plugin, &block) },
                CLAP_PROCESS_CONTINUE
            );
        }
        assert_eq!(
            unsafe { (*extension).status.unwrap()(&instance.plugin, generation) },
            1
        );
        assert!(
            left.iter()
                .zip(gain_output)
                .any(|(a, b)| (a - b).abs() > 0.001)
        );
        let mut saved = Vec::new();
        assert!(unsafe {
            STATE.save.unwrap()(
                &instance.plugin,
                &clap_ostream {
                    ctx: &mut saved as *mut _ as *mut c_void,
                    write: Some(write),
                },
            )
        });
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
        let reopened = Instance::new(null(), &crate::GRAPH_DESCRIPTOR);
        assert!(unsafe {
            STATE.load.unwrap()(
                &reopened.plugin,
                &clap_istream {
                    ctx: &mut Reader {
                        bytes: &saved,
                        offset: 0,
                    } as *mut _ as *mut c_void,
                    read: Some(read),
                },
            )
        });
        assert!(unsafe { activate(&reopened.plugin, 48_000., 1, 128) });
        let reopened_state = ProjectPackage::parse(&reopened.host_state_bytes().unwrap()).unwrap();
        let document: serde_json::Value = serde_json::from_slice(reopened_state.state()).unwrap();
        assert!(
            document["signal"]["connections"]
                .as_array()
                .unwrap()
                .iter()
                .any(|edge| edge["from"] == 4 && edge["to"] == 3)
        );
    }
