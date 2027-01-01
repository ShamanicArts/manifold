use super::*;
use manifold_native::host_buffers::HostBuffers;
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
    let instance = Instance::new(null(), crate::graph_descriptor());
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
    assert!(instance.restore_locked_with_parameter_baseline(
        third,
        false,
        true,
        PackageUpdate::Preserve,
        Some(&second)
    ));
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
    let fixture = include_bytes!("../../../projects/graph-workspace/authored-live-loop-route.json");
    NativeProject::parse(fixture).unwrap();
    let instance = Instance::new(null(), crate::graph_descriptor());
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
    let instance = Instance::new(null(), crate::graph_descriptor());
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
    let restored = Instance::new(null(), crate::graph_descriptor());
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
            .as_chunks::<2>()
            .0
            .iter()
            .all(|pair| (pair[0] - 0.2).abs() < 1e-5 && (pair[1] + 0.3).abs() < 1e-5)
    );
    restored.deactivate();
    instance.deactivate();
}

#[test]
fn deactivated_clap_graph_saves_recorded_loop_pcm() {
    let fixture =
        include_bytes!("../../../projects/graph-workspace/authored-rack-four-layer-loops.json");
    let instance = Instance::new(null(), crate::graph_descriptor());
    assert!(instance.restore(fixture.to_vec()));
    *instance.configuration.lock().unwrap() = Some((48_000., 128));
    instance.current.store(
        Box::into_raw(
            instance
                .prepare(
                    fixture,
                    48_000.,
                    128,
                    Arc::clone(&instance.values.lock().unwrap()),
                )
                .unwrap(),
        ),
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
            for index in 0..2_000 {
                bank.write_all(
                    [if index & 1 == 0 { 0.75 } else { 0.25 };
                        manifold_native::parameters::STUDIO_HOST_SLOT_COUNT],
                );
            }
        });
        for _ in 0..2_000 {
            let values = bank.read_all();
            assert!(values.values().all(|value| *value == values[&0]));
        }
    });
}

#[test]
fn live_state_saves_keep_automated_controls_from_one_block() {
    let instance = Instance::new(null(), crate::graph_descriptor());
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
    let running = AtomicBool::new(true);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for index in 0..2_000 {
                if !running.load(Ordering::Relaxed) {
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
        running.store(false, Ordering::Relaxed);
    });
}

#[test]
fn host_save_preserves_staged_restore_before_first_process_block() {
    let instance = Instance::new(null(), crate::graph_descriptor());
    *instance.configuration.lock().unwrap() = Some((48_000., 128));
    instance.active.store(true, Ordering::Release);
    instance.current.store(
        Box::into_raw(
            instance
                .prepare(
                    default_graph(),
                    48_000.,
                    128,
                    Arc::clone(&instance.values.lock().unwrap()),
                )
                .unwrap(),
        ),
        Ordering::Release,
    );
    let initial = instance.published_state_bytes().unwrap();
    let tone = include_bytes!("../../../projects/graph-workspace/tone-texture.json");
    assert!(instance.restore(tone.to_vec()));

    // Host state->save() immediately after state->load() (before any process() call)
    // must preserve the loaded state rather than wiping back to factory defaults.
    let staged = instance.published_state_bytes().unwrap();
    assert_ne!(staged, initial);
    let mut host_saved = Vec::new();
    let stream = clap_ostream {
        ctx: (&mut host_saved as *mut Vec<u8>).cast(),
        write: Some(write),
    };
    assert!(unsafe { save(&instance.plugin, &stream) });
    assert_eq!(host_saved, staged);
    let document: serde_json::Value = serde_json::from_slice(&staged).unwrap();
    assert!(
        document["signal"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|node| node["type"] == "oscillator")
    );

    // Malformed restores never clobber the staged state.
    assert!(!instance.restore(b"{broken".to_vec()));
    assert_eq!(instance.published_state_bytes().unwrap(), staged);

    // Audio-thread publication adopts the same staged snapshot cleanly.
    instance.publish();
    let published = instance.published_state_bytes().unwrap();
    host_saved.clear();
    assert!(unsafe { save(&instance.plugin, &stream) });
    assert_eq!(host_saved, published);
    assert_eq!(published, staged);

    // A second restore before the next process() also supersedes and saves cleanly.
    assert!(instance.restore(default_graph().to_vec()));
    let restored_default = instance.published_state_bytes().unwrap();
    assert_eq!(restored_default, initial);
    instance.deactivate();
    assert_eq!(instance.published_state_bytes().unwrap(), initial);
}

#[test]
fn project_import_save_ignores_snapshots_from_the_retired_generation() {
    let instance = Instance::new(null(), crate::graph_descriptor());
    *instance.configuration.lock().unwrap() = Some((48_000., 128));
    instance.active.store(true, Ordering::Release);
    let old_runtime = instance
        .prepare(
            default_graph(),
            48_000.,
            128,
            Arc::clone(&instance.values.lock().unwrap()),
        )
        .unwrap();
    let running = AtomicBool::new(true);
    std::thread::scope(|scope| {
        let instance_ref = &instance;
        let running_ref = &running;
        scope.spawn(move || {
            let old_runtime = old_runtime;
            while running_ref.load(Ordering::Acquire) {
                instance_ref.snapshot(&old_runtime);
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
    out.extend_from_slice(unsafe { std::slice::from_raw_parts(data as *const u8, size as usize) });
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
        unsafe { crate::factory_create(&crate::FACTORY.0, &host, crate::graph_id().as_ptr()) };
    assert!(unsafe { (*plugin).init.unwrap()(plugin) });
    let binding = NativeProject::parse(default_graph())
        .unwrap()
        .host_bindings()[0];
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
        unsafe { crate::factory_create(&crate::FACTORY.0, &host, crate::graph_id().as_ptr()) };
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

/// The zero-WebView editor: the plug-in's real presentation document is drawn
/// by the native egui face, and a slider drag travels back through the same
/// `EditorInbox` validation and lock-free gesture queue the WebView uses,
/// reaching the host as one begin/value/end gesture and the saved state.
#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
#[test]
fn native_egui_face_drag_reaches_clap_as_one_gesture() {
    use manifold_native_gui::egui::{Event, Modifiers, PointerButton, Pos2};
    use manifold_plugin_host::editor::EditorInbox;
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
        unsafe { crate::factory_create(&crate::FACTORY.0, &host, crate::graph_id().as_ptr()) };
    assert!(unsafe { (*plugin).init.unwrap()(plugin) });
    let instance = unsafe { get(plugin) }.unwrap();
    instance
        .gui
        .created
        .store(true, std::sync::atomic::Ordering::Release);
    let mut document = instance.presentation().expect("presentation");
    let control = document["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|control| control["discrete"] == false)
        .expect("a continuous host control")
        .clone();
    let id = control["id"].as_u64().unwrap() as u32;
    // An exported device's face names the parameter by path; the host slot
    // stays a host identity the face resolves through `controls`.
    document["device"] = serde_json::json!({
        "name": "Native face",
        "presentation": {"view": [{"id": "level", "type": "parameter",
            "label": "Level", "path": "/voice/level"}]},
        "endpoints": [{"path": "/voice/level", "nodeId": control["nodeId"],
            "id": control["parameterId"], "min": control["min"], "max": control["max"]}],
    });
    let mut view = manifold_native_gui::PluginView::new(800, 600);
    view.receive_line(&serde_json::json!({"kind": "state", "document": document}).to_string());
    view.frame(0.0);
    let background = [11, 17, 27, 255];
    assert!(view.rgba().filter(|pixel| *pixel != background).count() > 1_000);
    let rect: Vec<f32> = serde_json::from_value(
        view.control_geometry()
            .iter()
            .find(|geometry| geometry["path"] == "/voice/level")
            .expect("slider drawn")["rect"]
            .clone(),
    )
    .unwrap();
    let y = rect[1] + rect[3] / 2.;
    let at = |fraction: f32| Pos2::new(rect[0] + rect[2] * fraction, y);
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    view.push_event(Event::PointerMoved(at(0.1)));
    view.push_event(button(at(0.1), true));
    view.frame(0.1);
    view.push_event(Event::PointerMoved(at(0.5)));
    view.frame(0.15);
    view.push_event(Event::PointerMoved(at(0.75)));
    view.push_event(button(at(0.75), false));
    view.frame(0.2);
    view.frame(0.25);

    let mut inbox = EditorInbox::new();
    for line in view.take_outbound() {
        if let Some(request) = inbox.decode(&line) {
            crate::graph_gui::handle(instance, request);
        }
    }
    let mut collected: Vec<(u16, u32, f64)> = Vec::new();
    let output = clap_output_events {
        ctx: &mut collected as *mut _ as *mut c_void,
        try_push: Some(output_push),
    };
    unsafe { PARAMS.flush.unwrap()(plugin, null(), &output) };
    let kinds: Vec<u16> = collected.iter().map(|(kind, _, _)| *kind).collect();
    assert_eq!(kinds.first(), Some(&CLAP_EVENT_PARAM_GESTURE_BEGIN));
    assert_eq!(kinds.last(), Some(&CLAP_EVENT_PARAM_GESTURE_END));
    assert!(collected.iter().all(|(_, param, _)| *param == id));
    let (_, _, dragged) = collected
        .iter()
        .rev()
        .find(|(kind, _, _)| *kind == CLAP_EVENT_PARAM_VALUE)
        .copied()
        .expect("a value");
    assert!((0.7..=0.8).contains(&dragged), "dragged to {dragged}");
    let mut public = -1.;
    assert!(unsafe { PARAMS.get_value.unwrap()(plugin, id, &mut public) });
    assert!((public - dragged).abs() < 1e-6);
    instance.gui.stop();
    unsafe { (*plugin).destroy.unwrap()(plugin) };
}

#[test]
fn dense_automation_and_wildcard_release_stay_inside_prepared_buffers() {
    let bank = Arc::new(ValueBank::from_slots(normalized_host_values(&slots(
        &NativeProject::parse(default_graph()).unwrap(),
    ))));
    let mut runtime = *manifold_plugin_host::prepare_runtime(
        default_graph(),
        48_000.,
        128,
        bank,
        ClapRuntimeExtra::new(),
        |_| true,
    )
    .unwrap();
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
fn release_headroom_preserves_note_off_and_panic_under_event_burst() {
    let bank = Arc::new(ValueBank::from_slots(normalized_host_values(&slots(
        &NativeProject::parse(default_graph()).unwrap(),
    ))));
    let mut runtime = *manifold_plugin_host::prepare_runtime(
        default_graph(),
        48_000.,
        128,
        bank,
        ClapRuntimeExtra::new(),
        |_| true,
    )
    .unwrap();
    let burst = MAX_NOTES * 2;
    let release_count = NOTE_RELEASE_RESERVE;
    let total = burst + release_count + 1;
    let time_for = |position: usize| (position * 127 / total.max(1)) as u32;
    let note_on_events: Vec<_> = (0..burst / 2)
        .map(|index| clap_event_note {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_note>() as u32,
                time: time_for(index * 2),
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_NOTE_ON,
                flags: 0,
            },
            note_id: -1,
            port_index: -1,
            channel: 0,
            key: 60,
            velocity: 0.5,
        })
        .collect();
    let expression_events: Vec<_> = (0..(burst - burst / 2))
        .map(|index| clap_event_note_expression {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_note_expression>() as u32,
                time: time_for(index * 2 + 1),
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_NOTE_EXPRESSION,
                flags: 0,
            },
            expression_id: 0,
            note_id: -1,
            port_index: 0,
            channel: 0,
            key: 60,
            value: 0.5,
        })
        .collect();
    let note_off_events: Vec<_> = (0..release_count)
        .map(|index| clap_event_note {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_note>() as u32,
                time: 127,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_: CLAP_EVENT_NOTE_OFF,
                flags: 0,
            },
            note_id: -1,
            port_index: -1,
            channel: 0,
            key: (index % 128) as i16,
            velocity: 0.0,
        })
        .collect();
    let panic_event = clap_event_midi {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_midi>() as u32,
            time: 127,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_MIDI,
            flags: 0,
        },
        port_index: 0,
        data: [0xB0, 120, 0],
    };
    let mut pointers = Vec::with_capacity(total);
    for index in 0..burst {
        if index % 2 == 0 {
            pointers.push(&note_on_events[index / 2].header as *const clap_event_header);
        } else {
            pointers.push(&expression_events[index / 2].header as *const clap_event_header);
        }
    }
    for event in &note_off_events {
        pointers.push(&event.header as *const clap_event_header);
    }
    pointers.push(&panic_event.header as *const clap_event_header);
    let events = clap_input_events {
        ctx: &pointers as *const _ as *mut c_void,
        size: Some(event_count),
        get: Some(event_get),
    };
    assert!(unsafe { collect(&events, 128, &mut runtime) });
    assert!(runtime.events.len() <= MAX_NOTES);
    assert!(
        runtime
            .events
            .iter()
            .any(|event| matches!(event.kind, EventKind::NoteOffId { .. })),
        "NoteOff events must survive an attack/expression burst"
    );
    assert!(
        runtime
            .events
            .iter()
            .any(|event| matches!(event.kind, EventKind::Panic)),
        "Panic must survive a full event buffer"
    );
    let collected_releases = runtime
        .events
        .iter()
        .filter(|event| is_release_or_panic(event.kind))
        .count();
    assert!(
        collected_releases > NOTE_RELEASE_RESERVE,
        "release reserve was consumed: {collected_releases}"
    );
    assert!(
        runtime
            .events
            .windows(2)
            .all(|pair| pair[0].offset <= pair[1].offset),
        "event offsets must stay ordered after shedding"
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
        unsafe { crate::factory_create(&crate::FACTORY.0, &host, crate::graph_id().as_ptr()) };
    assert!(unsafe { (*plugin).init.unwrap()(plugin) });
    assert_eq!(unsafe { crate::factory_count(&crate::FACTORY.0) }, 1);
    assert_eq!(unsafe { NOTE_PORTS.count.unwrap()(plugin, true) }, 1);
    assert_eq!(
        unsafe { PARAMS.count.unwrap()(plugin) },
        manifold_native::parameters::STUDIO_HOST_SLOT_COUNT as u32
    );
    assert!(unsafe { (*plugin).activate.unwrap()(plugin, 48_000., 1, 128) });
    assert!(unsafe { (*plugin).start_processing.unwrap()(plugin) });

    let project = NativeProject::parse(default_graph()).unwrap();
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
                        // Native CLAP velocity survives as a float even
                        // when the host did not supply an occurrence ID.
                        kind: EventKind::NoteOnId {
                            channel: 0,
                            note: 60,
                            note_id: -1,
                            velocity: note.velocity as f32,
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
                        // Native CLAP velocity survives as a float even
                        // when the host did not supply an occurrence ID.
                        kind: EventKind::NoteOnId {
                            channel: 0,
                            note: 60,
                            note_id: -1,
                            velocity: note.velocity as f32,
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
        NativeProject::parse(default_graph())
            .unwrap()
            .host_bindings()
    );
    unsafe {
        (*plugin).stop_processing.unwrap()(plugin);
        (*plugin).deactivate.unwrap()(plugin);
        (*plugin).destroy.unwrap()(plugin)
    };
    let reopened =
        unsafe { crate::factory_create(&crate::FACTORY.0, &host, crate::graph_id().as_ptr()) };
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
    let authored = include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
    let changed = Instance::new(null(), crate::graph_descriptor());
    let reference = Instance::new(null(), crate::graph_descriptor());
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
    let authored = include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
    let instance = Instance::new(null(), crate::graph_descriptor());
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
    let authored = include_bytes!("../../../projects/graph-workspace/authored-inverted-lfo.json");
    let instance = Instance::new(null(), crate::graph_descriptor());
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
        let instance = Instance::new(null(), crate::graph_descriptor());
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

    let instance = Instance::new(null(), crate::graph_descriptor());
    assert!(instance.restore(authored.to_vec()));
    assert!(unsafe { activate(&instance.plugin, 48_000., 1, 128) });
    let mut input_left: [f32; 128] = std::array::from_fn(|i| ((i % 16) as f32 - 8.) / 8.);
    let mut input_right: [f32; 128] = std::array::from_fn(|i| (((i * 3) % 16) as f32 - 8.) / 8.);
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
    let staged_bypass = instance.published_state_bytes().unwrap();
    assert_ne!(staged_bypass, published);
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
    let gain_slots = include_bytes!("../../../projects/graph-workspace/authored-fx-slot-swap.json");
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
    assert_ne!(instance.published_state_bytes().unwrap(), gain_published);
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
    let rack_filter = include_bytes!("../../../projects/graph-workspace/authored-rack-filter.json");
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
    let rack_blend = include_bytes!("../../../projects/graph-workspace/authored-rack-blend.json");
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
    let rack_voice =
        include_bytes!("../../../projects/graph-workspace/authored-rack-module-host-voice.json");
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
    let rack_sample =
        include_bytes!("../../../projects/graph-workspace/authored-rack-sample-eight-voice.json");
    assert!(instance.restore(rack_sample.to_vec()));
    assert_eq!(
        unsafe { process(&instance.plugin, &block) },
        CLAP_PROCESS_CONTINUE
    );
    let sample_saved: serde_json::Value =
        serde_json::from_slice(&instance.published_state_bytes().unwrap()).unwrap();
    assert_eq!(sample_saved["assets"].as_array().unwrap().len(), 1);
    assert_eq!(sample_saved["sampleBindings"].as_array().unwrap().len(), 7);
    let rack_sample_host =
        include_bytes!("../../../projects/graph-workspace/authored-rack-module-host-sample.json");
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
    let instance = Instance::new(null(), crate::graph_descriptor());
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
    assert!(instance.restore_locked(
        serde_json::to_vec(&edited).unwrap(),
        true,
        false,
        PackageUpdate::Preserve
    ));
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
        callback_heap::measure(|| unsafe { process(plugin, &block) }),
        CLAP_PROCESS_CONTINUE
    );
    let adopted_mailbox = instance.capture_mailbox().unwrap();
    assert_eq!(adopted_mailbox.max_frames(), 31 * 48_000);
    assert!(!Arc::ptr_eq(&old_mailbox, &adopted_mailbox));
    instance.deactivate();
}

#[test]
fn clap_reports_pdc_latency_decodes_midi_cc_and_pitch_bend_and_forwards_transport() {
    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    // Project containing phase-vocoder (2048-sample PDC), midi-input -> midi-bend & midi-cc,
    // and synced LFO driven by DAW host transport.
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(2, "phase-vocoder").unwrap();
    ws.add(4, "midi-input").unwrap();
    ws.add(5, "midi-bend").unwrap();
    ws.add(6, "midi-cc").unwrap();
    ws.add(7, "lfo").unwrap();
    ws.add(8, "attenuverter-bias").unwrap();
    ws.add(9, "attenuverter-bias").unwrap();
    ws.connect(1, "out", 2, "audio").unwrap();
    ws.connect(2, "out", 3, "in").unwrap();
    ws.connect(4, "out", 5, "midi").unwrap();
    ws.connect(4, "out", 6, "midi").unwrap();
    ws.connect(5, "out", 8, "cv").unwrap();
    ws.connect(6, "out", 9, "cv").unwrap();
    ws.connect(8, "out", 2, "parameter:0").unwrap();
    ws.connect(9, "out", 2, "parameter:1").unwrap();
    ws.connect(7, "out", 2, "parameter:2").unwrap();
    ws.set_parameter(2, 3, 1.0).unwrap();
    ws.set_parameter(6, 0, 1.0).unwrap();
    ws.set_parameter(7, 2, 1.0).unwrap();
    ws.set_parameter(7, 3, 4.0).unwrap();
    let bytes = ws.to_project_json().unwrap();
    NativeProject::parse(&bytes).unwrap();
    assert!(instance.restore(bytes));
    assert!(unsafe { activate(plugin, 48_000., 1, 256) });
    assert!(unsafe { start(plugin) });

    // 1. CLAP_EXT_LATENCY reports 2048 samples for phase-vocoder.
    let ext = unsafe { (*plugin).get_extension.unwrap()(plugin, CLAP_EXT_LATENCY.as_ptr()) };
    assert!(!ext.is_null(), "CLAP_EXT_LATENCY must be exposed");
    let latency_ext = unsafe { &*(ext as *const clap_plugin_latency) };
    let reported = unsafe { latency_ext.get.unwrap()(plugin) };
    assert_eq!(reported, 2048, "phase-vocoder PDC must report 2048 samples");

    // 2. CLAP_EVENT_MIDI pitch bend (max up = 16383) & CC1 mod wheel (127) + host transport 180 BPM.
    let bend = clap_event_midi {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_midi>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_MIDI,
            flags: 0,
        },
        port_index: 0,
        data: [0xE0, 0x7F, 0x7F],
    };
    let cc1 = clap_event_midi {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_midi>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_MIDI,
            flags: 0,
        },
        port_index: 0,
        data: [0xB0, 1, 127],
    };
    let ptrs = vec![
        &bend.header as *const clap_event_header,
        &cc1.header as *const clap_event_header,
    ];
    let in_events = clap_input_events {
        ctx: &ptrs as *const _ as *mut c_void,
        size: Some(event_count),
        get: Some(event_get),
    };
    let transport = clap_sys::events::clap_event_transport {
        header: clap_event_header {
            size: std::mem::size_of::<clap_sys::events::clap_event_transport>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: clap_sys::events::CLAP_EVENT_TRANSPORT,
            flags: 0,
        },
        flags: CLAP_TRANSPORT_IS_PLAYING
            | CLAP_TRANSPORT_HAS_TEMPO
            | CLAP_TRANSPORT_HAS_TIME_SIGNATURE
            | CLAP_TRANSPORT_HAS_BEATS_TIMELINE,
        song_pos_beats: 8 * CLAP_BEATTIME_FACTOR,
        song_pos_seconds: 0,
        tempo: 180.0,
        tempo_inc: 0.0,
        loop_start_beats: 0,
        loop_end_beats: 0,
        loop_start_seconds: 0,
        loop_end_seconds: 0,
        bar_start: 8 * CLAP_BEATTIME_FACTOR,
        bar_number: 2,
        tsig_num: 4,
        tsig_denom: 4,
    };
    let in_l = [0.0f32; 256];
    let in_r = [0.0f32; 256];
    let mut out_l = [0.0f32; 256];
    let mut out_r = [0.0f32; 256];
    let mut in_ptrs = [in_l.as_ptr() as *mut f32, in_r.as_ptr() as *mut f32];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let in_buf = clap_audio_buffer {
        data32: in_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let mut out_buf = clap_audio_buffer {
        data32: out_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let block = clap_process {
        steady_time: 0,
        frames_count: 256,
        transport: &transport,
        audio_inputs: &in_buf,
        audio_outputs: &mut out_buf,
        audio_inputs_count: 1,
        audio_outputs_count: 1,
        in_events: &in_events,
        out_events: null(),
    };
    assert_eq!(
        unsafe { (*plugin).process.unwrap()(plugin, &block) },
        CLAP_PROCESS_CONTINUE
    );
    let runtime = unsafe { &*instance.current.load(Ordering::Acquire) };
    // Verify synced LFO picked up 180 BPM from DAW transport.
    assert_eq!(
        runtime.prepared.processor.node_parameter_target(7, 4),
        Some(180.0),
        "synced LFO must lock to CLAP host transport tempo"
    );
    // Verify CLAP_EVENT_MIDI reached midi-bend & midi-cc (positive smoothed meter on nodes 8 & 9!).
    let bend_val = runtime.prepared.processor.node_meter(8, 0).unwrap();
    let cc_val = runtime.prepared.processor.node_meter(9, 0).unwrap();
    assert!(
        bend_val > 0.2,
        "CLAP_EVENT_MIDI PitchBend (16383) must drive midi-bend > 0.2, got {bend_val}"
    );
    assert!(
        cc_val > 0.2,
        "CLAP_EVENT_MIDI CC1 (127) must drive midi-cc > 0.2, got {cc_val}"
    );
    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

#[test]
fn clap_multi_midi_in_merge_note_split_and_midi_out() {
    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "midi-input").unwrap();
    ws.add(5, "midi-input").unwrap();
    ws.add(6, "midi-merge").unwrap();
    ws.add(7, "midi-note-split").unwrap();
    ws.add(8, "midi-output").unwrap();
    ws.add(9, "midi-output").unwrap();
    ws.connect(1, "out", 3, "in").unwrap();
    ws.connect(4, "out", 6, "in-1").unwrap();
    ws.connect(5, "out", 6, "in-2").unwrap();
    ws.connect(6, "out", 7, "midi").unwrap();
    ws.connect(7, "low", 8, "midi").unwrap();
    ws.connect(7, "high", 9, "midi").unwrap();
    let bytes = ws.to_project_json().unwrap();
    assert!(instance.restore(bytes));
    assert!(unsafe { activate(plugin, 48_000., 1, 128) });
    assert!(unsafe { start(plugin) });

    let ext = unsafe { (*plugin).get_extension.unwrap()(plugin, CLAP_EXT_NOTE_PORTS.as_ptr()) };
    let note_ports = unsafe { &*(ext as *const clap_plugin_note_ports) };
    assert_eq!(unsafe { note_ports.count.unwrap()(plugin, true) }, 2);
    assert_eq!(unsafe { note_ports.count.unwrap()(plugin, false) }, 2);

    // Send low note (48) on port 0 and high note (72) on port 1.
    let low = clap_event_note {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_note>() as u32,
            time: 4,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_NOTE_ON,
            flags: 0,
        },
        note_id: -1,
        port_index: 0,
        channel: 0,
        key: 48,
        velocity: 0.8,
    };
    let high = clap_event_note {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_note>() as u32,
            time: 8,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_NOTE_ON,
            flags: 0,
        },
        note_id: -1,
        port_index: 1,
        channel: 0,
        key: 72,
        velocity: 0.9,
    };
    let ptrs = vec![
        &low.header as *const clap_event_header,
        &high.header as *const clap_event_header,
    ];
    let in_events = clap_input_events {
        ctx: &ptrs as *const _ as *mut c_void,
        size: Some(event_count),
        get: Some(event_get),
    };
    let mut captured: Vec<(u32, i16, i16)> = Vec::new();
    unsafe extern "C" fn capture_note_out(
        list: *const clap_output_events,
        header: *const clap_event_header,
    ) -> bool {
        let out = unsafe { &mut *((*list).ctx as *mut Vec<(u32, i16, i16)>) };
        let h = unsafe { &*header };
        if h.type_ == CLAP_EVENT_NOTE_ON {
            let note = unsafe { &*(header as *const clap_event_note) };
            out.push((h.time, note.port_index, note.key));
        }
        true
    }
    let out_events = clap_output_events {
        ctx: &mut captured as *mut _ as *mut c_void,
        try_push: Some(capture_note_out),
    };
    let in_l = [0.0f32; 128];
    let in_r = [0.0f32; 128];
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    let mut in_ptrs = [in_l.as_ptr() as *mut f32, in_r.as_ptr() as *mut f32];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let in_buf = clap_audio_buffer {
        data32: in_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let mut out_buf = clap_audio_buffer {
        data32: out_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let block = clap_process {
        steady_time: 0,
        frames_count: 128,
        transport: null(),
        audio_inputs: &in_buf,
        audio_outputs: &mut out_buf,
        audio_inputs_count: 1,
        audio_outputs_count: 1,
        in_events: &in_events,
        out_events: &out_events,
    };
    assert_eq!(
        unsafe { (*plugin).process.unwrap()(plugin, &block) },
        CLAP_PROCESS_CONTINUE
    );
    assert_eq!(captured, vec![(4, 0, 48), (8, 1, 72)]);
    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

#[test]
fn clap_per_note_expression_and_mpe_dialect() {
    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "midi-input").unwrap();
    ws.add(5, "voice-synth").unwrap();
    ws.connect(4, "out", 5, "midi").unwrap();
    ws.connect(5, "out", 3, "in").unwrap();
    ws.set_parameter(5, 0, 0.0).unwrap(); // Sine
    ws.set_parameter(5, 1, 0.001).unwrap(); // Fast attack
    ws.set_parameter(5, 3, 1.0).unwrap(); // Sustain = 1
    ws.set_parameter(5, 5, 1.0).unwrap(); // Level = 1
    let bytes = ws.to_project_json().unwrap();
    assert!(instance.restore(bytes));
    assert!(unsafe { activate(plugin, 48_000., 1, 1024) });
    assert!(unsafe { start(plugin) });

    // Verify CLAP_NOTE_DIALECT_MIDI_MPE is advertised on note port 0.
    let ext = unsafe { (*plugin).get_extension.unwrap()(plugin, CLAP_EXT_NOTE_PORTS.as_ptr()) };
    let note_ports = unsafe { &*(ext as *const clap_plugin_note_ports) };
    let mut info: clap_note_port_info = unsafe { std::mem::zeroed() };
    assert!(unsafe { note_ports.get.unwrap()(plugin, 0, true, &mut info) });
    assert_ne!(
        info.supported_dialects & CLAP_NOTE_DIALECT_MIDI_MPE,
        0,
        "CLAP note port must advertise MPE dialect"
    );

    // Trigger C4 (60) + E4 (64), bend C4 +7st -> G4 (392 Hz), mute E4 via CLAP_EVENT_NOTE_EXPRESSION.
    let on_c4 = clap_event_note {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_note>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_NOTE_ON,
            flags: 0,
        },
        note_id: 1,
        port_index: 0,
        channel: 0,
        key: 60,
        velocity: 1.0,
    };
    let on_e4 = clap_event_note {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_note>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_NOTE_ON,
            flags: 0,
        },
        note_id: 2,
        port_index: 0,
        channel: 0,
        key: 64,
        velocity: 1.0,
    };
    let bend_c4 = clap_event_note_expression {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_note_expression>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_NOTE_EXPRESSION,
            flags: 0,
        },
        expression_id: 2, // CLAP_NOTE_EXPRESSION_TUNING
        note_id: 1,
        port_index: 0,
        channel: 0,
        key: 60,
        value: 7.0,
    };
    let mute_e4 = clap_event_note_expression {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_note_expression>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_NOTE_EXPRESSION,
            flags: 0,
        },
        expression_id: 0, // CLAP_NOTE_EXPRESSION_VOLUME
        note_id: 2,
        port_index: 0,
        channel: 0,
        key: 64,
        value: 0.0,
    };
    let ptrs = vec![
        &on_c4.header as *const clap_event_header,
        &on_e4.header as *const clap_event_header,
        &bend_c4.header as *const clap_event_header,
        &mute_e4.header as *const clap_event_header,
    ];
    let in_events = clap_input_events {
        ctx: &ptrs as *const _ as *mut c_void,
        size: Some(event_count),
        get: Some(event_get),
    };
    let empty_ptrs: Vec<*const clap_event_header> = Vec::new();
    let empty_events = clap_input_events {
        ctx: &empty_ptrs as *const _ as *mut c_void,
        size: Some(event_count),
        get: Some(event_get),
    };

    let in_l = [0.0f32; 1024];
    let in_r = [0.0f32; 1024];
    let mut out_l = [0.0f32; 1024];
    let mut out_r = [0.0f32; 1024];
    let mut in_ptrs = [in_l.as_ptr() as *mut f32, in_r.as_ptr() as *mut f32];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let in_buf = clap_audio_buffer {
        data32: in_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let mut out_buf = clap_audio_buffer {
        data32: out_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    // Block 0: trigger notes + expressions (past attack).
    let block0 = clap_process {
        steady_time: 0,
        frames_count: 1024,
        transport: null(),
        audio_inputs: &in_buf,
        audio_outputs: &mut out_buf,
        audio_inputs_count: 1,
        audio_outputs_count: 1,
        in_events: &in_events,
        out_events: null(),
    };
    assert_eq!(
        unsafe { (*plugin).process.unwrap()(plugin, &block0) },
        CLAP_PROCESS_CONTINUE
    );
    // Blocks 1..5: collect 4096 steady samples and check DFT peak at G4 (392 Hz).
    let mut captured_audio = Vec::with_capacity(4096);
    for _ in 0..4 {
        let block = clap_process {
            steady_time: 0,
            frames_count: 1024,
            transport: null(),
            audio_inputs: &in_buf,
            audio_outputs: &mut out_buf,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: &empty_events,
            out_events: null(),
        };
        assert_eq!(
            unsafe { (*plugin).process.unwrap()(plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        captured_audio.extend_from_slice(&out_l);
    }
    let dft = |freq: f64| -> f64 {
        let n = captured_audio.len();
        let (mut re, mut im) = (0.0, 0.0);
        for (k, &s) in captured_audio.iter().enumerate() {
            let w = 0.5 * (1.0 - (2.0 * std::f64::consts::PI * k as f64 / n as f64).cos());
            let a = 2.0 * std::f64::consts::PI * freq * k as f64 / 48_000.0;
            re += f64::from(s) * w * a.cos();
            im -= f64::from(s) * w * a.sin();
        }
        (re * re + im * im).sqrt()
    };
    let mag_c4 = dft(261.6256);
    let mag_e4 = dft(329.6276);
    let mag_g4 = dft(391.9954);
    assert!(
        mag_g4 > 300.0 && mag_g4 > mag_c4 * 50.0 && mag_g4 > mag_e4 * 50.0,
        "CLAP per-note expression must render pure G4 (392 Hz): C4={mag_c4:.1}, E4={mag_e4:.1}, G4={mag_g4:.1}"
    );
    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

#[test]
fn clap_param_mod_modulates_dsp_nondestructively_without_altering_host_value() {
    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "gain").unwrap();
    ws.connect(1, "out", 4, "audio").unwrap();
    ws.connect(4, "out", 3, "in").unwrap();
    ws.set_parameter(4, 0, 0.5).unwrap(); // base gain = 0.5 (normalized = 0.25 of 0..2)
    ws.bind_host_slot(0, 4, 0).unwrap();
    let bytes = ws.to_project_json().unwrap();
    assert!(instance.restore(bytes));
    assert!(unsafe { activate(plugin, 48_000., 1, 128) });
    assert!(unsafe { start(plugin) });

    let id = HOST_SLOT_BASE;
    let mut info: clap_param_info = unsafe { std::mem::zeroed() };
    assert!(unsafe { PARAMS.get_info.unwrap()(plugin, 0, &mut info) });
    assert_ne!(
        info.flags & CLAP_PARAM_IS_MODULATABLE,
        0,
        "CLAP parameter must advertise CLAP_PARAM_IS_MODULATABLE"
    );

    let mut before_val = -1.0;
    assert!(unsafe { PARAMS.get_value.unwrap()(plugin, id, &mut before_val) });

    // Send non-destructive +0.25 normalized modulation -> gain moves 0.5 -> 1.0 in DSP,
    // while PARAMS.get_value() stays untouched at `before_val`!
    let mod_ev = clap_event_param_mod {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_param_mod>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_PARAM_MOD,
            flags: 0,
        },
        param_id: id,
        cookie: null_mut(),
        note_id: -1,
        port_index: -1,
        channel: -1,
        key: -1,
        amount: 0.25,
    };
    let ptrs = vec![&mod_ev.header as *const clap_event_header];
    let in_events = clap_input_events {
        ctx: &ptrs as *const _ as *mut c_void,
        size: Some(event_count),
        get: Some(event_get),
    };
    let in_l = [1.0f32; 128];
    let in_r = [1.0f32; 128];
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    let mut in_ptrs = [in_l.as_ptr() as *mut f32, in_r.as_ptr() as *mut f32];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let in_buf = clap_audio_buffer {
        data32: in_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let mut out_buf = clap_audio_buffer {
        data32: out_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let block = clap_process {
        steady_time: 0,
        frames_count: 128,
        transport: null(),
        audio_inputs: &in_buf,
        audio_outputs: &mut out_buf,
        audio_inputs_count: 1,
        audio_outputs_count: 1,
        in_events: &in_events,
        out_events: null(),
    };
    assert_eq!(
        unsafe { (*plugin).process.unwrap()(plugin, &block) },
        CLAP_PROCESS_CONTINUE
    );

    let runtime = unsafe { &*instance.current.load(Ordering::Acquire) };
    // Gain param range is 0..=8.0: base 0.5 (norm 0.0625) + 0.25 mod = norm 0.3125 => 2.5!
    let dsp_target = runtime
        .prepared
        .processor
        .node_parameter_target(4, 0)
        .unwrap();
    assert!(
        (dsp_target - 2.5).abs() < 1e-4,
        "CLAP_EVENT_PARAM_MOD must shift live DSP gain from 0.5 to 2.5, got {dsp_target}"
    );
    let mut after_val = -1.0;
    assert!(unsafe { PARAMS.get_value.unwrap()(plugin, id, &mut after_val) });
    assert!(
        (after_val - before_val).abs() < 1e-6,
        "CLAP_EVENT_PARAM_MOD must be non-destructive to host value: before={before_val}, after={after_val}"
    );

    // Clearing modulation (amount = 0.0) restores live DSP cleanly to base 0.5!
    let clear_mod = clap_event_param_mod {
        amount: 0.0,
        ..mod_ev
    };
    let clear_ptrs = vec![&clear_mod.header as *const clap_event_header];
    let clear_events = clap_input_events {
        ctx: &clear_ptrs as *const _ as *mut c_void,
        size: Some(event_count),
        get: Some(event_get),
    };
    let clear_block = clap_process {
        in_events: &clear_events,
        ..block
    };
    assert_eq!(
        unsafe { (*plugin).process.unwrap()(plugin, &clear_block) },
        CLAP_PROCESS_CONTINUE
    );
    let restored = runtime
        .prepared
        .processor
        .node_parameter_target(4, 0)
        .unwrap();
    assert!(
        (restored - 0.5).abs() < 1e-4,
        "clearing CLAP_EVENT_PARAM_MOD must restore base gain 0.5, got {restored}"
    );

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

#[test]
fn clap_typed_note_on_preserves_zero_tiny_ordinary_velocities_and_note_ids_distinct_from_midi1() {
    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "midi-input").unwrap();
    ws.add(5, "midi-output").unwrap();
    ws.connect(1, "out", 3, "in").unwrap();
    ws.connect(4, "out", 5, "midi").unwrap();
    let bytes = ws.to_project_json().unwrap();
    assert!(instance.restore(bytes));
    assert!(unsafe { activate(plugin, 48_000., 1, 128) });
    assert!(unsafe { start(plugin) });

    let make_note =
        |type_: u16, time: u32, note_id: i32, key: i16, velocity: f64| clap_event_note {
            header: clap_event_header {
                size: std::mem::size_of::<clap_event_note>() as u32,
                time,
                space_id: CLAP_CORE_EVENT_SPACE_ID,
                type_,
                flags: 0,
            },
            note_id,
            port_index: 0,
            channel: 0,
            key,
            velocity,
        };

    // 1. Native CLAP NoteOn: ordinary (id 101), zero velocity attack (id 102),
    //    tiny positive (wildcard id -1), paired NoteOff for id 101 only,
    //    and raw MIDI 1.0 0x90 vel=0 (must still normalize to NoteOff).
    let on_ordinary = make_note(CLAP_EVENT_NOTE_ON, 0, 101, 60, 0.8);
    let on_zero = make_note(CLAP_EVENT_NOTE_ON, 16, 102, 60, 0.0);
    let on_tiny = make_note(CLAP_EVENT_NOTE_ON, 32, -1, 64, 0.001);
    let off_id101 = make_note(CLAP_EVENT_NOTE_OFF, 48, 101, 60, 0.0);
    let raw_midi_vel0 = clap_event_midi {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_midi>() as u32,
            time: 64,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_MIDI,
            flags: 0,
        },
        port_index: 0,
        data: [0x90, 64, 0],
    };
    // ID 102 is still held beside another attack on the same key.
    let pressure = clap_event_note_expression {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_note_expression>() as u32,
            time: 42,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_NOTE_EXPRESSION,
            flags: 0,
        },
        expression_id: 6,
        note_id: 102,
        port_index: 0,
        channel: 0,
        key: 60,
        value: 0.625,
    };
    let ptrs = vec![
        &on_ordinary.header as *const clap_event_header,
        &on_zero.header as *const clap_event_header,
        &on_tiny.header as *const clap_event_header,
        &pressure.header as *const clap_event_header,
        &off_id101.header as *const clap_event_header,
        &raw_midi_vel0.header as *const clap_event_header,
    ];
    let in_events = clap_input_events {
        ctx: &ptrs as *const _ as *mut c_void,
        size: Some(event_count),
        get: Some(event_get),
    };

    let mut captured: Vec<(u16, u32, i32, i16, f64)> = Vec::new();
    unsafe extern "C" fn capture_all_notes(
        list: *const clap_output_events,
        header: *const clap_event_header,
    ) -> bool {
        let out = unsafe { &mut *((*list).ctx as *mut Vec<(u16, u32, i32, i16, f64)>) };
        let h = unsafe { &*header };
        if h.type_ == CLAP_EVENT_NOTE_ON || h.type_ == CLAP_EVENT_NOTE_OFF {
            let note = unsafe { &*(header as *const clap_event_note) };
            out.push((h.type_, h.time, note.note_id, note.key, note.velocity));
        } else if h.type_ == CLAP_EVENT_NOTE_EXPRESSION {
            let expr = unsafe { &*(header as *const clap_event_note_expression) };
            out.push((h.type_, h.time, expr.note_id, expr.key, expr.value));
        }
        true
    }
    let out_events = clap_output_events {
        ctx: &mut captured as *mut _ as *mut c_void,
        try_push: Some(capture_all_notes),
    };
    let in_l = [0.0f32; 128];
    let in_r = [0.0f32; 128];
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    let mut in_ptrs = [in_l.as_ptr() as *mut f32, in_r.as_ptr() as *mut f32];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let in_buf = clap_audio_buffer {
        data32: in_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let mut out_buf = clap_audio_buffer {
        data32: out_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let block = clap_process {
        steady_time: 0,
        frames_count: 128,
        transport: null(),
        audio_inputs: &in_buf,
        audio_outputs: &mut out_buf,
        audio_inputs_count: 1,
        audio_outputs_count: 1,
        in_events: &in_events,
        out_events: &out_events,
    };
    assert_eq!(
        unsafe { (*plugin).process.unwrap()(plugin, &block) },
        CLAP_PROCESS_CONTINUE
    );

    assert_eq!(captured.len(), 6, "captured={captured:?}");
    assert_eq!(
        captured.remove(3),
        (CLAP_EVENT_NOTE_EXPRESSION, 42, 102, 60, 0.625)
    );
    // Ordinary NoteOn with note_id=101
    assert_eq!(captured[0].0, CLAP_EVENT_NOTE_ON);
    assert_eq!(captured[0].2, 101);
    assert_eq!(captured[0].3, 60);
    assert!((captured[0].4 - 0.8).abs() < 1e-5);
    // Native CLAP velocity-0 NoteOn stays CLAP_EVENT_NOTE_ON (attack) with note_id=102!
    assert_eq!(captured[1].0, CLAP_EVENT_NOTE_ON);
    assert_eq!(captured[1].2, 102);
    assert_eq!(captured[1].3, 60);
    assert_eq!(captured[1].4, 0.0);
    // Tiny positive velocity NoteOn with wildcard note_id=-1 stays CLAP_EVENT_NOTE_ON!
    assert_eq!(captured[2].0, CLAP_EVENT_NOTE_ON);
    assert_eq!(captured[2].2, -1);
    assert_eq!(captured[2].3, 64);
    assert!((captured[2].4 - 0.001).abs() < 1e-5);
    // Paired NoteOff preserves note_id=101
    assert_eq!(captured[3].0, CLAP_EVENT_NOTE_OFF);
    assert_eq!(captured[3].2, 101);
    assert_eq!(captured[3].3, 60);
    // Raw MIDI 1.0 0x90 vel=0 remains NoteOff (note_id=-1)
    assert_eq!(captured[4].0, CLAP_EVENT_NOTE_OFF);
    assert_eq!(captured[4].2, -1);
    assert_eq!(captured[4].3, 64);

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

unsafe extern "C" fn slice_event_count_1(_events: *const clap_input_events) -> u32 {
    1
}

unsafe extern "C" fn slice_event_get_1(
    events: *const clap_input_events,
    index: u32,
) -> *const clap_event_header {
    if index != 0 {
        return null();
    }
    unsafe { *((*events).ctx as *const *const clap_event_header) }
}

#[test]
fn clap_pruned_slot_param_events_update_value_while_active_and_reject_non_finite() {
    // Node 5 is an unwired gain node in a >16-node non-patchable graph (pruned
    // out of compiled ExecutionPlan), yet its `level` parameter is bound to host slot 1.
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "gain").unwrap();
    ws.add(5, "gain").unwrap();
    for extra_id in 6..21 {
        ws.add(extra_id, "gain").unwrap();
    }
    ws.connect(1, "out", 4, "audio").unwrap();
    ws.connect(4, "out", 3, "in").unwrap();
    ws.set_parameter(4, 0, 0.5).unwrap();
    ws.set_parameter(5, 0, 0.25).unwrap();
    ws.register_parameter("/mainGain", 4, 0, 0.0, 2.0, 0.5)
        .unwrap();
    ws.register_parameter("/prunedGain", 5, 0, 0.0, 2.0, 0.25)
        .unwrap();
    ws.bind_host_slot(0, 4, 0).unwrap();
    ws.bind_host_slot(1, 5, 0).unwrap();
    let bytes = ws.to_project_json().unwrap();
    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    assert!(instance.restore(bytes));
    assert!(unsafe { activate(plugin, 48_000.0, 1, 128) });
    assert!(unsafe { start(plugin) });

    // Confirm slot 1 is genuinely pruned out of compiled slot_indices.
    let rt_ptr = instance.current.load(Ordering::Acquire);
    assert!(!rt_ptr.is_null());
    let rt = unsafe { &*rt_ptr };
    assert_eq!(rt.slot_indices.get(&1).copied().flatten(), None);
    assert!(rt.slot_descriptors.get(&1).copied().flatten().is_some());

    let pruned_id = HOST_SLOT_BASE + 1;
    let ev = clap_event_param_value {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_param_value>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_PARAM_VALUE,
            flags: 0,
        },
        param_id: pruned_id,
        cookie: null_mut(),
        note_id: -1,
        port_index: -1,
        channel: -1,
        key: -1,
        value: 0.75,
    };
    let events = [&ev.header as *const clap_event_header];
    let in_events = clap_input_events {
        ctx: events.as_ptr() as *mut c_void,
        size: Some(slice_event_count_1),
        get: Some(slice_event_get_1),
    };
    let mut in_l = [0.0f32; 64];
    let mut in_r = [0.0f32; 64];
    let mut out_l = [0.0f32; 64];
    let mut out_r = [0.0f32; 64];
    let mut in_ptrs = [in_l.as_mut_ptr(), in_r.as_mut_ptr()];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let in_buf = clap_audio_buffer {
        data32: in_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let mut out_buf = clap_audio_buffer {
        data32: out_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let block = clap_process {
        steady_time: 0,
        frames_count: 64,
        transport: null(),
        audio_inputs: &in_buf,
        audio_outputs: &mut out_buf,
        audio_inputs_count: 1,
        audio_outputs_count: 1,
        in_events: &in_events,
        out_events: null(),
    };
    assert_eq!(
        unsafe { (*plugin).process.unwrap()(plugin, &block) },
        CLAP_PROCESS_CONTINUE
    );

    let mut readback = -1.0f64;
    assert!(unsafe { param_value(plugin, pruned_id, &mut readback) });
    assert!(
        (readback - 0.75).abs() < 1e-5,
        "pruned slot must reflect CLAP_EVENT_PARAM_VALUE after process(), got {readback}"
    );

    // Non-finite value on pruned slot must be rejected cleanly.
    let nan_ev = clap_event_param_value {
        value: f64::NAN,
        ..ev
    };
    let nan_events = [&nan_ev.header as *const clap_event_header];
    let nan_in_events = clap_input_events {
        ctx: nan_events.as_ptr() as *mut c_void,
        size: Some(slice_event_count_1),
        get: Some(slice_event_get_1),
    };
    let nan_block = clap_process {
        in_events: &nan_in_events,
        ..block
    };
    assert_eq!(
        unsafe { (*plugin).process.unwrap()(plugin, &nan_block) },
        CLAP_PROCESS_ERROR
    );

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

#[test]
fn clap_preset_from_location_switches_mod_routes_live_and_persists_in_state() {
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.add(4, "gain").unwrap();
    ws.add(5, "control-value").unwrap();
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
            { "slot": 0, "key": "cv1", "bipolar": false, "reduction": "first", "lanes": [{ "nodeId": 5, "outputPort": 0 }] }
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
    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    assert!(instance.restore(bytes));
    assert!(unsafe { activate(plugin, 48_000.0, 1, 128) });
    assert!(unsafe { start(plugin) });

    let render_block = |plugin: *const clap_plugin| -> f32 {
        let mut in_l = [0.5f32; 128];
        let mut in_r = [0.5f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];
        let mut in_ptrs = [in_l.as_mut_ptr(), in_r.as_mut_ptr()];
        let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
        let in_buf = clap_audio_buffer {
            data32: in_ptrs.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut out_buf = clap_audio_buffer {
            data32: out_ptrs.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: &in_buf,
            audio_outputs: &mut out_buf,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: null(),
            out_events: null(),
        };
        assert_eq!(
            unsafe { (*plugin).process.unwrap()(plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        out_l[127]
    };

    let mut dry_val = 0.0;
    for _ in 0..16 {
        dry_val = render_block(plugin);
    }
    assert!(
        (dry_val - 0.125).abs() < 0.02,
        "expected Dry output ~0.125, got {dry_val}"
    );

    assert!(unsafe { preset_from_location(plugin, 0, null(), c"Modulated".as_ptr()) });
    let mut mod_val = 0.0;
    for _ in 0..16 {
        mod_val = render_block(plugin);
    }
    assert!(
        (mod_val - 0.625).abs() < 0.02,
        "expected Modulated preset output ~0.625, got {mod_val}"
    );

    let saved = instance.host_state_bytes().unwrap();
    let saved_doc: serde_json::Value = serde_json::from_slice(&saved).unwrap();
    assert_eq!(
        saved_doc["modulation"]["routes"].as_array().unwrap().len(),
        1,
        "saved state must preserve Modulated preset's modulation.routes"
    );

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
    assert!(unsafe { activate(plugin, 48_000.0, 1, 128) });
    assert!(unsafe { start(plugin) });
    let mut reactivated_val = 0.0;
    for _ in 0..16 {
        reactivated_val = render_block(plugin);
    }
    assert!(
        (reactivated_val - 0.625).abs() < 0.02,
        "expected reactivated Modulated output ~0.625, got {reactivated_val}"
    );

    assert!(unsafe { preset_from_location(plugin, 0, null(), c"Dry".as_ptr()) });
    let mut cleared_val = 0.0;
    for _ in 0..16 {
        cleared_val = render_block(plugin);
    }
    assert!(
        (cleared_val - 0.125).abs() < 0.02,
        "expected cleared Dry output ~0.125, got {cleared_val}"
    );
    let cleared_saved = instance.host_state_bytes().unwrap();
    let cleared_doc: serde_json::Value = serde_json::from_slice(&cleared_saved).unwrap();
    assert_eq!(
        cleared_doc["modulation"]["routes"]
            .as_array()
            .unwrap()
            .len(),
        0,
        "saved state must reflect cleared Dry preset modRoutes"
    );

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

#[test]
fn clap_editor_ipc_parity_handles_mod_routes_presets_resources_commands_and_telemetry() {
    use manifold_plugin_host::editor::{EditorRequest, ModRouteEdit, NodeResourceUpload};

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
            "name": "Boosted",
            "values": { "/gain": 0.5 },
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
    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    assert!(instance.restore(bytes));
    assert!(unsafe { activate(plugin, 48_000.0, 1, 128) });
    assert!(unsafe { start(plugin) });

    let render_block = |plugin: *const clap_plugin| -> f32 {
        let mut in_l = [0.5f32; 128];
        let mut in_r = [0.5f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];
        let mut in_ptrs = [in_l.as_mut_ptr(), in_r.as_mut_ptr()];
        let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
        let in_buf = clap_audio_buffer {
            data32: in_ptrs.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut out_buf = clap_audio_buffer {
            data32: out_ptrs.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: &in_buf,
            audio_outputs: &mut out_buf,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: null(),
            out_events: null(),
        };
        assert_eq!(
            unsafe { (*plugin).process.unwrap()(plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
        out_l[127]
    };

    // 1. Live modulation route set via EditorRequest -> audio changes + telemetry + state persisted.
    crate::graph_gui::handle(&instance, EditorRequest::Ready);
    crate::graph_gui::handle(
        &instance,
        EditorRequest::ModRouteSet(Box::new(ModRouteEdit {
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
        })),
    );
    unsafe { main_thread(plugin) };
    let mut mod_out = 0.0;
    for _ in 0..16 {
        mod_out = render_block(plugin);
    }
    assert!(
        (mod_out - 0.625).abs() < 0.02,
        "expected live ModRouteSet output ~0.625, got {mod_out}"
    );
    let pres = instance.presentation().expect("presentation snapshot");
    assert_eq!(pres["modulation"]["routes"].as_array().unwrap().len(), 1);
    assert_eq!(pres["presets"].as_array().unwrap().len(), 2);
    assert_eq!(pres["modTelemetry"]["activeRoutes"], 1);
    assert!(
        !pres["modTelemetry"]["sourceValues"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Remove route -> audio returns to dry 0.125.
    crate::graph_gui::handle(&instance, EditorRequest::ModRouteRemove { slot: 0 });
    unsafe { main_thread(plugin) };
    let mut dry_out = 0.0;
    for _ in 0..16 {
        dry_out = render_block(plugin);
    }
    assert!(
        (dry_out - 0.125).abs() < 0.02,
        "expected ModRouteRemove dry output ~0.125, got {dry_out}"
    );

    // 2. PresetApply via EditorRequest applies both values & modRoutes.
    crate::graph_gui::handle(
        &instance,
        EditorRequest::PresetApply {
            index: None,
            name: Some("Boosted".into()),
        },
    );
    unsafe { main_thread(plugin) };
    let mut preset_out = 0.0;
    for _ in 0..16 {
        preset_out = render_block(plugin);
    }
    assert!(
        preset_out > 0.5,
        "expected Boosted preset modulated output > 0.5, got {preset_out}"
    );

    // Clear routes via EditorRequest.
    crate::graph_gui::handle(&instance, EditorRequest::ModRoutesClear);
    unsafe { main_thread(plugin) };
    let saved_after_clear: serde_json::Value =
        serde_json::from_slice(&instance.host_state_bytes().unwrap()).unwrap();
    assert_eq!(
        saved_after_clear["modulation"]["routes"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // 3. ResourceUpload into manifold/mseg (MSEG_POINTS = 9) persists and swaps cleanly.
    crate::graph_gui::handle(
        &instance,
        EditorRequest::ResourceUpload {
            request_id: None,
            result: Ok(NodeResourceUpload {
                node_ids: vec![6],
                slot: 0,
                kind: 9,
                meta: vec![],
                data: vec![0.0, 0.25, 0.0, 1.0, 0.75, 0.0],
                editor_meta: None,
            }),
        },
    );
    unsafe { main_thread(plugin) };
    let _ = render_block(plugin);
    let saved_with_res: serde_json::Value =
        serde_json::from_slice(&instance.host_state_bytes().unwrap()).unwrap();
    assert_eq!(saved_with_res["nodeResources"].as_array().unwrap().len(), 1);
    assert_eq!(saved_with_res["nodeResources"][0]["nodeId"], 6);
    assert_eq!(saved_with_res["nodeResources"][0]["kind"], 9);

    // 4. NodeCommand queues lock-free and drains on process() without error.
    crate::graph_gui::handle(
        &instance,
        EditorRequest::NodeCommand {
            node_ids: vec![6],
            op: 1,
            args: vec![0.0],
        },
    );
    let _ = render_block(plugin);

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

#[test]
fn clap_presentation_snapshot_includes_node_meters_for_metered_nodes() {
    use manifold_plugin_host::editor::EditorRequest;

    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.set_input_source(manifold_native::author::InputSource::External);
    ws.add(4, "loudness-meter").unwrap();
    ws.connect(1, "out", 4, "audio").unwrap();
    ws.connect(4, "audio", 3, "in").unwrap();
    let bytes = ws.to_project_json().unwrap();

    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    assert!(instance.restore(bytes));
    assert!(unsafe { activate(plugin, 48_000.0, 1, 128) });
    assert!(unsafe { start(plugin) });

    crate::graph_gui::handle(&instance, EditorRequest::Ready);
    unsafe { main_thread(plugin) };

    let mut in_l = [0.25f32; 128];
    let mut in_r = [0.25f32; 128];
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    let mut in_ptrs = [in_l.as_mut_ptr(), in_r.as_mut_ptr()];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let in_buf = clap_audio_buffer {
        data32: in_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let mut out_buf = clap_audio_buffer {
        data32: out_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    for _ in 0..8 {
        let block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: &in_buf,
            audio_outputs: &mut out_buf,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: null(),
            out_events: null(),
        };
        assert_eq!(
            unsafe { (*plugin).process.unwrap()(plugin, &block) },
            CLAP_PROCESS_CONTINUE
        );
    }

    let pres = instance.presentation().expect("presentation snapshot");
    let slots = pres["nodeMeters"]["4"]
        .as_array()
        .expect("CLAP presentation must include nodeMeters for node 4");
    assert_eq!(slots.len(), 8);
    assert!(slots.iter().all(|v| v.as_f64().is_some_and(f64::is_finite)));

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

fn poly_two_voice_project_bytes() -> Vec<u8> {
    let mut ws = manifold_native::author::GraphWorkspace::new();
    ws.set_input_source(manifold_native::author::InputSource::External);
    ws.add(10, "midi-input").unwrap();
    ws.add_with_config(11, "voice-allocator", &[("voices", 2.0)])
        .unwrap();
    ws.connect(10, "out", 11, "midi").unwrap();

    // Voice 0 (hard left): constant level driven by voice 0 velocity -> adsr -> gain -> panner
    ws.add(20, "constant").unwrap();
    ws.set_parameter(20, 0, 0.25).unwrap();
    ws.connect(11, "velocity-1", 20, "parameter:0").unwrap();
    ws.add(21, "adsr").unwrap();
    ws.set_parameter(21, 0, 0.001).unwrap();
    ws.set_parameter(21, 2, 1.0).unwrap();
    ws.add(22, "gain").unwrap();
    ws.set_parameter(22, 0, 1.0).unwrap();
    ws.add(23, "panner").unwrap();
    ws.set_parameter(23, 0, -1.0).unwrap();

    ws.connect(20, "out", 21, "audio").unwrap();
    ws.connect(11, "gate-1", 21, "parameter:4").unwrap();
    ws.connect(21, "out", 22, "audio").unwrap();
    ws.connect(22, "out", 23, "audio").unwrap();

    // Voice 1 (hard right): constant level driven by voice 1 velocity -> adsr -> gain -> panner
    ws.add(30, "constant").unwrap();
    ws.set_parameter(30, 0, 0.25).unwrap();
    ws.connect(11, "velocity-2", 30, "parameter:0").unwrap();
    ws.add(31, "adsr").unwrap();
    ws.set_parameter(31, 0, 0.001).unwrap();
    ws.set_parameter(31, 2, 1.0).unwrap();
    ws.add(32, "gain").unwrap();
    ws.set_parameter(32, 0, 1.0).unwrap();
    ws.add(33, "panner").unwrap();
    ws.set_parameter(33, 0, 1.0).unwrap();

    ws.connect(30, "out", 31, "audio").unwrap();
    ws.connect(11, "gate-2", 31, "parameter:4").unwrap();
    ws.connect(31, "out", 32, "audio").unwrap();
    ws.connect(32, "out", 33, "audio").unwrap();

    // Ganged poly() control-value fanning out to both voice gains (nodes 22 & 32).
    ws.add(40, "control-value").unwrap();
    ws.set_parameter(40, 0, 1.0).unwrap();
    ws.connect(40, "out", 22, "parameter:0").unwrap();
    ws.connect(40, "out", 32, "parameter:0").unwrap();

    // Mixer + global master gain -> output.
    ws.add_with_config(50, "mixer", &[("inputs", 2.0)]).unwrap();
    ws.connect(23, "out", 50, "in-1").unwrap();
    ws.connect(33, "out", 50, "in-2").unwrap();
    ws.add(51, "gain").unwrap();
    ws.set_parameter(51, 0, 1.0).unwrap();
    ws.connect(50, "out", 51, "audio").unwrap();
    ws.connect(51, "out", 3, "in").unwrap();

    ws.register_parameter("/voiceGain", 40, 0, 0.0, 2.0, 1.0)
        .unwrap();
    ws.register_parameter("/masterGain", 51, 0, 0.0, 2.0, 1.0)
        .unwrap();
    ws.bind_host_slot(0, 40, 0).unwrap();
    ws.bind_host_slot(1, 51, 0).unwrap();
    ws.to_project_json().unwrap()
}

#[test]
fn clap_poly_per_note_param_mod_flags_and_independent_dual_voices() {
    struct RawEventList {
        ptrs: Vec<*const clap_event_header>,
    }
    unsafe extern "C" fn list_size(list: *const clap_input_events) -> u32 {
        unsafe { (&*((*list).ctx as *const RawEventList)).ptrs.len() as u32 }
    }
    unsafe extern "C" fn list_get(
        list: *const clap_input_events,
        index: u32,
    ) -> *const clap_event_header {
        unsafe { (&*((*list).ctx as *const RawEventList)).ptrs[index as usize] }
    }

    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    assert!(instance.restore(poly_two_voice_project_bytes()));

    // Query CLAP_EXT_PARAMS BEFORE activate(): poly slot 0 MUST advertise
    // CLAP_PARAM_IS_MODULATABLE_PER_NOTE_ID, while global slot 1 MUST NOT.
    let params_ext =
        unsafe { &*(extension(plugin, CLAP_EXT_PARAMS.as_ptr()) as *const clap_plugin_params) };
    let mut info0: clap_param_info = unsafe { std::mem::zeroed() };
    let mut info1: clap_param_info = unsafe { std::mem::zeroed() };
    assert!(unsafe { params_ext.get_info.unwrap()(plugin, 0, &mut info0) });
    assert!(unsafe { params_ext.get_info.unwrap()(plugin, 1, &mut info1) });
    assert_eq!(info0.id, HOST_SLOT_BASE);
    assert_eq!(info1.id, HOST_SLOT_BASE + 1);
    assert_ne!(
        info0.flags & CLAP_PARAM_IS_MODULATABLE,
        0,
        "poly param must be modulatable"
    );
    assert_ne!(
        info0.flags & CLAP_PARAM_IS_MODULATABLE_PER_NOTE_ID,
        0,
        "poly param must advertise CLAP_PARAM_IS_MODULATABLE_PER_NOTE_ID"
    );
    assert_ne!(
        info1.flags & CLAP_PARAM_IS_MODULATABLE,
        0,
        "global param must be modulatable"
    );
    assert_eq!(
        info1.flags & CLAP_PARAM_IS_MODULATABLE_PER_NOTE_ID,
        0,
        "global param must NOT advertise CLAP_PARAM_IS_MODULATABLE_PER_NOTE_ID"
    );

    assert!(unsafe { activate(plugin, 48_000.0, 1, 128) });
    assert!(unsafe { start(plugin) });

    let render = |in_events: *const clap_input_events| -> (f32, f32) {
        let mut in_l = [0.0f32; 128];
        let mut in_r = [0.0f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];
        let mut in_ptrs = [in_l.as_mut_ptr(), in_r.as_mut_ptr()];
        let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
        let in_buf = clap_audio_buffer {
            data32: in_ptrs.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut out_buf = clap_audio_buffer {
            data32: out_ptrs.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: &in_buf,
            audio_outputs: &mut out_buf,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events,
            out_events: null(),
        };
        assert_eq!(unsafe { process(plugin, &block) }, CLAP_PROCESS_CONTINUE);
        (out_l[127], out_r[127])
    };

    // Trigger Note A (note_id = 101) and Note B (note_id = 102) simultaneously.
    let note_a = clap_event_note {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_note>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_NOTE_ON,
            flags: 0,
        },
        note_id: 101,
        port_index: 0,
        channel: 0,
        key: 60,
        velocity: 0.25,
    };
    let note_b = clap_event_note {
        header: note_a.header,
        note_id: 102,
        port_index: 0,
        channel: 0,
        key: 64,
        velocity: 0.25,
    };
    let note_list_data = RawEventList {
        ptrs: vec![&note_a.header, &note_b.header],
    };
    let note_list = clap_input_events {
        ctx: &note_list_data as *const RawEventList as *mut c_void,
        size: Some(list_size),
        get: Some(list_get),
    };
    let _ = render(&note_list);
    let mut base = (0.0f32, 0.0f32);
    for _ in 0..24 {
        base = render(null());
    }
    assert!(
        base.0 > 0.1,
        "expected audible Voice 0 baseline, got {:?}",
        base
    );
    assert!(
        (base.0 - base.1).abs() < 1e-3,
        "expected matched L/R voice baselines before per-note mod, got {:?}",
        base
    );

    // Apply independent per-note CLAP_EVENT_PARAM_MOD offsets on slot 0 (/voiceGain, range [0, 2]):
    // Note A (+0.25 normalized => +0.5 physical -> 1.5x), Note B (-0.15 normalized => -0.3 physical -> 0.7x).
    let mod_a = clap_event_param_mod {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_param_mod>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_PARAM_MOD,
            flags: 0,
        },
        param_id: HOST_SLOT_BASE,
        cookie: null_mut(),
        note_id: 101,
        port_index: 0,
        channel: 0,
        key: 60,
        amount: 0.25,
    };
    let mod_b = clap_event_param_mod {
        header: mod_a.header,
        param_id: HOST_SLOT_BASE,
        cookie: null_mut(),
        note_id: 102,
        port_index: 0,
        channel: 0,
        key: 64,
        amount: -0.15,
    };
    let mod_list_data = RawEventList {
        ptrs: vec![&mod_a.header, &mod_b.header],
    };
    let mod_list = clap_input_events {
        ctx: &mod_list_data as *const RawEventList as *mut c_void,
        size: Some(list_size),
        get: Some(list_get),
    };
    callback_heap::measure(|| {
        let _ = render(&mod_list);
    });
    let mut modulated = (0.0f32, 0.0f32);
    for _ in 0..48 {
        modulated = callback_heap::measure(|| render(null()));
    }

    // Verify independent per-voice offsets, untouched global param_mod & base value, and distinct L/R audio.
    let runtime = unsafe { &*instance.current.load(Ordering::Acquire) };
    assert!((runtime.prepared.processor.node_param_offset(22, 0) - 0.5).abs() < 1e-5);
    assert!((runtime.prepared.processor.node_param_offset(32, 0) - (-0.3)).abs() < 1e-5);
    let slot0_idx = runtime.slot_indices[&0].unwrap();
    assert_eq!(runtime.param_mod[slot0_idx], 0.0);
    let mut host_base = 0.0f64;
    assert!(unsafe { params_ext.get_value.unwrap()(plugin, HOST_SLOT_BASE, &mut host_base) });
    assert!(
        (host_base - 0.5).abs() < 1e-6,
        "base value must stay untouched"
    );
    assert!(
        (modulated.0 - base.0 * 1.5).abs() < 0.01,
        "Voice 0 (L) expected ~{}, got {}",
        base.0 * 1.5,
        modulated.0
    );
    assert!(
        (modulated.1 - base.1 * 0.7).abs() < 0.01,
        "Voice 1 (R) expected ~{}, got {}",
        base.1 * 0.7,
        modulated.1
    );

    // Choking Note A clears only Voice 0's offset, leaving Note B's offset intact.
    let choke_a = clap_event_note {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_note>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_NOTE_CHOKE,
            flags: 0,
        },
        note_id: 101,
        port_index: 0,
        channel: 0,
        key: 60,
        velocity: 0.0,
    };
    let choke_list_data = RawEventList {
        ptrs: vec![&choke_a.header],
    };
    let choke_list = clap_input_events {
        ctx: &choke_list_data as *const RawEventList as *mut c_void,
        size: Some(list_size),
        get: Some(list_get),
    };
    callback_heap::measure(|| {
        let _ = render(&choke_list);
    });
    let runtime = unsafe { &*instance.current.load(Ordering::Acquire) };
    assert_eq!(runtime.prepared.processor.node_param_offset(22, 0), 0.0);
    assert!((runtime.prepared.processor.node_param_offset(32, 0) - (-0.3)).abs() < 1e-5);

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

#[test]
fn clap_render_offline_forces_studio_and_editor_ipc_updates_network_and_quality() {
    use manifold_plugin_host::editor::EditorRequest;
    use manifold_plugin_host::{NetworkConfig, QualityMode, QualityTier};

    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    assert!(instance.restore(poly_two_voice_project_bytes()));

    // Default presentation snapshot exposes network (active: false, remoteUiEnabled: false) and quality (mode: "auto").
    let initial_pres = instance.presentation().expect("initial CLAP presentation");
    assert_eq!(initial_pres["network"]["active"], false);
    assert_eq!(initial_pres["network"]["remoteUiEnabled"], false);
    assert_eq!(
        initial_pres["network"]["remoteUiUrl"],
        serde_json::Value::Null
    );
    assert_eq!(
        initial_pres["network"]["remoteWsUrl"],
        serde_json::Value::Null
    );
    assert_eq!(initial_pres["network"]["remoteClients"], 0);
    assert_eq!(initial_pres["quality"]["mode"], "auto");
    assert_eq!(initial_pres["quality"]["offline"], false);

    // CLAP_EXT_RENDER reports non-hard-realtime and toggles offline mode cleanly.
    let render_ptr = unsafe { extension(plugin, CLAP_EXT_RENDER.as_ptr()) };
    assert!(!render_ptr.is_null(), "CLAP_EXT_RENDER must be exposed");
    let render_ext = unsafe { &*(render_ptr as *const clap_plugin_render) };
    assert!(!unsafe { render_ext.has_hard_realtime_requirement.unwrap()(plugin) });

    assert!(unsafe { activate(plugin, 48_000.0, 1, 128) });
    assert!(unsafe { start(plugin) });

    let render_one = || {
        let mut in_l = [0.0f32; 128];
        let mut in_r = [0.0f32; 128];
        let mut out_l = [0.0f32; 128];
        let mut out_r = [0.0f32; 128];
        let mut in_ptrs = [in_l.as_mut_ptr(), in_r.as_mut_ptr()];
        let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
        let in_buf = clap_audio_buffer {
            data32: in_ptrs.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let mut out_buf = clap_audio_buffer {
            data32: out_ptrs.as_mut_ptr(),
            data64: null_mut(),
            channel_count: 2,
            latency: 0,
            constant_mask: 0,
        };
        let block = clap_process {
            steady_time: 0,
            frames_count: 128,
            transport: null(),
            audio_inputs: &in_buf,
            audio_outputs: &mut out_buf,
            audio_inputs_count: 1,
            audio_outputs_count: 1,
            in_events: null(),
            out_events: null(),
        };
        assert_eq!(unsafe { process(plugin, &block) }, CLAP_PROCESS_CONTINUE);
    };

    // Simulate overload degradation (tier 2 => Eco in realtime Auto).
    {
        let runtime = unsafe { &mut *instance.current.load(Ordering::Acquire) };
        runtime.prepared.processor.plan_mut().set_overload_tier(2);
    }
    callback_heap::measure(render_one);
    assert_eq!(instance.effective_quality_tier(), QualityTier::Eco);

    // Switching CLAP_EXT_RENDER to CLAP_RENDER_OFFLINE forces Studio in Auto mode.
    assert!(unsafe { render_ext.set.unwrap()(plugin, CLAP_RENDER_OFFLINE) });
    callback_heap::measure(render_one);
    assert_eq!(instance.effective_quality_tier(), QualityTier::Studio);
    let runtime = unsafe { &*instance.current.load(Ordering::Acquire) };
    let report = runtime.prepared.processor.quality_report();
    assert!(report.offline);
    assert_eq!(report.effective_tier, QualityTier::Studio);
    let offline_pres = instance.presentation().expect("offline CLAP presentation");
    assert_eq!(offline_pres["quality"]["mode"], "auto");
    assert_eq!(offline_pres["quality"]["effectiveTier"], "studio");
    assert_eq!(offline_pres["quality"]["offline"], true);

    // Editor IPC QualitySetMode updates host & processor cleanly.
    assert!(unsafe { render_ext.set.unwrap()(plugin, CLAP_RENDER_REALTIME) });
    crate::graph_gui::handle(&instance, EditorRequest::QualitySetMode(QualityMode::Live));
    unsafe { main_thread(plugin) };
    callback_heap::measure(render_one);
    assert_eq!(instance.quality_mode(), QualityMode::Live);
    assert_eq!(instance.effective_quality_tier(), QualityTier::Live);
    let live_pres = instance.presentation().expect("live CLAP presentation");
    assert_eq!(live_pres["quality"]["mode"], "live");
    assert_eq!(live_pres["quality"]["effectiveTier"], "live");

    // Editor IPC NetworkConfigure enables OSC + Remote Touch Surface and cleanly disables them.
    crate::graph_gui::handle(
        &instance,
        EditorRequest::NetworkConfigure(NetworkConfig {
            osc_enabled: true,
            osc_port: 0,
            remote_ui_enabled: true,
            remote_ui_port: 0,
            ..Default::default()
        }),
    );
    unsafe { main_thread(plugin) };
    let net_on_pres = instance.presentation().expect("network-on presentation");
    assert_eq!(net_on_pres["network"]["active"], true);
    assert!(net_on_pres["network"]["oscPort"].as_u64().unwrap_or(0) > 0);
    assert_eq!(net_on_pres["network"]["remoteUiEnabled"], true);
    assert!(
        net_on_pres["network"]["remoteUiUrl"]
            .as_str()
            .is_some_and(|u| u.starts_with("http://127.0.0.1:"))
    );
    assert!(
        net_on_pres["network"]["remoteWsUrl"]
            .as_str()
            .is_some_and(|u| u.starts_with("ws://127.0.0.1:"))
    );
    assert_eq!(net_on_pres["network"]["remoteClients"], 0);
    // Audio callback remains strictly zero-allocation while Remote Touch Surface is active.
    callback_heap::measure(render_one);

    crate::graph_gui::handle(&instance, EditorRequest::NetworkStatus);
    crate::graph_gui::handle(
        &instance,
        EditorRequest::NetworkConfigure(NetworkConfig::default()),
    );
    unsafe { main_thread(plugin) };
    let net_off_pres = instance.presentation().expect("network-off presentation");
    assert_eq!(net_off_pres["network"]["active"], false);
    assert_eq!(net_off_pres["network"]["remoteUiEnabled"], false);
    assert_eq!(
        net_off_pres["network"]["remoteUiUrl"],
        serde_json::Value::Null
    );
    assert_eq!(
        net_off_pres["network"]["remoteWsUrl"],
        serde_json::Value::Null
    );
    assert_eq!(net_off_pres["network"]["remoteClients"], 0);

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

#[test]
fn clap_preset_v2_preserves_resource_pool_and_recalls_switches_mod_routes_and_pooled_resources() {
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
    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    assert!(instance.restore(bytes));
    assert!(unsafe { activate(plugin, 48_000.0, 1, 128) });
    assert!(unsafe { start(plugin) });

    // Load PresetV2 #1 ("Bright V2") via CLAP preset_load extension.
    let preset_ext = unsafe {
        &*(extension(plugin, CLAP_EXT_PRESET_LOAD.as_ptr()) as *const clap_plugin_preset_load)
    };
    let key = std::ffi::CString::new("Bright V2").unwrap();
    assert!(unsafe { preset_ext.from_location.unwrap()(plugin, 0, null(), key.as_ptr()) });

    // Render one block so the off-audio prepared runtime with pooled resources is adopted atomically.
    let mut in_l = [0.25f32; 128];
    let mut in_r = [0.25f32; 128];
    let mut out_l = [0.0f32; 128];
    let mut out_r = [0.0f32; 128];
    let mut in_ptrs = [in_l.as_mut_ptr(), in_r.as_mut_ptr()];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let in_buf = clap_audio_buffer {
        data32: in_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let mut out_buf = clap_audio_buffer {
        data32: out_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let block = clap_process {
        steady_time: 0,
        frames_count: 128,
        transport: null(),
        audio_inputs: &in_buf,
        audio_outputs: &mut out_buf,
        audio_inputs_count: 1,
        audio_outputs_count: 1,
        in_events: null(),
        out_events: null(),
    };
    assert_eq!(unsafe { process(plugin, &block) }, CLAP_PROCESS_CONTINUE);

    // Save CLAP state and verify resourcePool, PresetV2 fields, switch, modRoutes, and active nodeResources all survived.
    let saved_bytes = instance.host_state_bytes().expect("clap saved state");
    let saved: serde_json::Value = serde_json::from_slice(&saved_bytes).unwrap();
    assert_eq!(saved["resourcePool"].as_object().unwrap().len(), 2);
    assert_eq!(saved["presets"][1]["schemaVersion"], 2);
    assert_eq!(saved["presets"][1]["switches"]["/filter/mode"], 3.0);
    assert_eq!(saved["presets"][1]["resources"]["env1#0"], digest_b);
    assert_eq!(saved["modulation"]["routes"].as_array().unwrap().len(), 1);
    assert_eq!(saved["nodeResources"].as_array().unwrap().len(), 1);
    assert_eq!(saved["nodeResources"][0]["nodeId"], 6);
    assert_eq!(saved["nodeResources"][0]["kind"], resource::MSEG_POINTS);

    // Re-load saved CLAP state into a fresh instance to verify full state round-trip.
    let reloaded = Instance::new(null(), crate::graph_descriptor());
    assert!(reloaded.restore(saved_bytes));
    let round_tripped: serde_json::Value =
        serde_json::from_slice(&reloaded.host_state_bytes().unwrap()).unwrap();
    assert_eq!(round_tripped["resourcePool"].as_object().unwrap().len(), 2);
    assert_eq!(round_tripped["presets"][1]["resources"]["env1#0"], digest_b);

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

#[test]
fn clap_congestion_protects_sustain_pedal_up_note_on_and_cleans_evicted_note_ids() {
    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    assert!(unsafe { activate(plugin, 48_000.0, 1, 128) });
    assert!(unsafe { start(plugin) });

    let runtime = unsafe { &mut *instance.current.load(Ordering::Acquire) };
    runtime.events.clear();

    // Fill the main region (MAX_NOTES - NOTE_RELEASE_RESERVE) with continuous pitch bends.
    for i in 0..(MAX_NOTES - NOTE_RELEASE_RESERVE) {
        assert!(push_timed_event(
            runtime,
            TimedEvent {
                offset: i % 64,
                node: 1,
                kind: EventKind::PitchBend {
                    channel: 0,
                    value: (i as u16) * 4,
                },
            },
        ));
    }
    // A subsequent NoteOn must evict a continuous event and be admitted.
    let note_on = EventKind::NoteOnId {
        channel: 0,
        note: 60,
        note_id: 777,
        velocity: 0.9,
    };
    assert!(push_timed_event(
        runtime,
        TimedEvent {
            offset: 64,
            node: 1,
            kind: note_on,
        },
    ));
    // Sustain pedal-up (CC64=0), sostenuto pedal-up (CC66=0), and NoteOff must all be admitted.
    let sustain_up = EventKind::ControlChange {
        channel: 0,
        controller: 64,
        value: 0,
    };
    let sostenuto_up = EventKind::ControlChange {
        channel: 0,
        controller: 66,
        value: 0,
    };
    let note_off = EventKind::NoteOffId {
        channel: 0,
        note: 60,
        note_id: 777,
    };
    assert!(push_timed_event(
        runtime,
        TimedEvent {
            offset: 65,
            node: 1,
            kind: sustain_up,
        },
    ));
    assert!(push_timed_event(
        runtime,
        TimedEvent {
            offset: 66,
            node: 1,
            kind: sostenuto_up,
        },
    ));
    assert!(push_timed_event(
        runtime,
        TimedEvent {
            offset: 67,
            node: 1,
            kind: note_off,
        },
    ));
    assert!(runtime.events.iter().any(|ev| ev.kind == note_on));
    assert!(runtime.events.iter().any(|ev| ev.kind == sustain_up));
    assert!(runtime.events.iter().any(|ev| ev.kind == sostenuto_up));
    assert!(runtime.events.iter().any(|ev| ev.kind == note_off));

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}

#[test]
fn clap_conformance_defaults_unbound_slots_and_out_of_range_clamping() {
    let instance = Instance::new(null(), crate::graph_descriptor());
    let plugin = &instance.plugin as *const clap_plugin;
    let count = unsafe { param_count(plugin) };
    assert!(count > 0);

    // 1. Every parameter's initial param_value() must match param_info().default_value
    //    (CLAP `param-default-values`), and unbound Studio slots must be HIDDEN | READONLY.
    let mut unbound_id = None;
    let mut bound_id = None;
    for index in 0..count {
        let mut info: clap_param_info = unsafe { std::mem::zeroed() };
        assert!(unsafe { param_info(plugin, index, &mut info) });
        let mut value = f64::NAN;
        assert!(unsafe { param_value(plugin, info.id, &mut value) });
        assert!(
            (value - info.default_value).abs() < 1e-6,
            "slot index {index} (id={:#x}) initial value {value} != default_value {}",
            info.id,
            info.default_value
        );
        let is_readonly_hidden = (info.flags & (CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_READONLY))
            == (CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_READONLY);
        if is_readonly_hidden {
            if unbound_id.is_none() {
                unbound_id = Some(info.id);
            }
        } else if bound_id.is_none() {
            bound_id = Some(info.id);
        }
    }
    let bound_id = bound_id.expect("default graph must expose at least one bound parameter");

    assert!(unsafe { activate(plugin, 48_000.0, 1, 64) });
    assert!(unsafe { start(plugin) });

    unsafe extern "C" fn vec_events_count(list: *const clap_input_events) -> u32 {
        let slice = unsafe { &*((*list).ctx as *const Vec<*const clap_event_header>) };
        slice.len() as u32
    }
    unsafe extern "C" fn vec_events_get(
        list: *const clap_input_events,
        index: u32,
    ) -> *const clap_event_header {
        let slice = unsafe { &*((*list).ctx as *const Vec<*const clap_event_header>) };
        slice[index as usize]
    }

    // 2. Finite out-of-range CLAP_EVENT_PARAM_VALUE clamps cleanly instead of returning
    //    CLAP_PROCESS_ERROR (`param-fuzz-modulation`), and unbound slots ignore writes so
    //    state save/reload reproduces exact values (`state-reproducibility-*`).
    let clamp_ev = clap_event_param_value {
        header: clap_event_header {
            size: std::mem::size_of::<clap_event_param_value>() as u32,
            time: 0,
            space_id: CLAP_CORE_EVENT_SPACE_ID,
            type_: CLAP_EVENT_PARAM_VALUE,
            flags: 0,
        },
        param_id: bound_id,
        cookie: null_mut(),
        note_id: -1,
        port_index: -1,
        channel: -1,
        key: -1,
        value: -0.35,
    };
    let mut ptrs = vec![&clamp_ev.header as *const clap_event_header];
    let unbound_ev = unbound_id.map(|id| clap_event_param_value {
        param_id: id,
        value: 0.77,
        ..clamp_ev
    });
    if let Some(ref ev) = unbound_ev {
        ptrs.push(&ev.header as *const clap_event_header);
    }
    let in_events = clap_input_events {
        ctx: (&ptrs as *const Vec<*const clap_event_header>) as *mut c_void,
        size: Some(vec_events_count),
        get: Some(vec_events_get),
    };
    let mut out_l = [0.0f32; 64];
    let mut out_r = [0.0f32; 64];
    let mut out_ptrs = [out_l.as_mut_ptr(), out_r.as_mut_ptr()];
    let mut out_buf = clap_audio_buffer {
        data32: out_ptrs.as_mut_ptr(),
        data64: null_mut(),
        channel_count: 2,
        latency: 0,
        constant_mask: 0,
    };
    let block = clap_process {
        steady_time: 0,
        frames_count: 64,
        transport: null(),
        audio_inputs: null(),
        audio_outputs: &mut out_buf,
        audio_inputs_count: 0,
        audio_outputs_count: 1,
        in_events: &in_events,
        out_events: null(),
    };
    assert_eq!(
        unsafe { (*plugin).process.unwrap()(plugin, &block) },
        CLAP_PROCESS_CONTINUE
    );

    let mut read_bound = -1.0;
    assert!(unsafe { param_value(plugin, bound_id, &mut read_bound) });
    assert!(
        (read_bound - 0.0).abs() < 1e-6,
        "negative value must clamp to 0.0, got {read_bound}"
    );

    if let Some(id) = unbound_id {
        let mut read_unbound = -1.0;
        assert!(unsafe { param_value(plugin, id, &mut read_unbound) });
        assert!(
            read_unbound.abs() < 1e-6,
            "unbound readonly slot must remain at 0.0, got {read_unbound}"
        );
    }

    // 3. Non-finite values on both bound and unbound slots still fail cleanly.
    let nan_ev = clap_event_param_value {
        value: f64::NAN,
        ..clamp_ev
    };
    let nan_ptrs = vec![&nan_ev.header as *const clap_event_header];
    let nan_events = clap_input_events {
        ctx: (&nan_ptrs as *const Vec<*const clap_event_header>) as *mut c_void,
        size: Some(vec_events_count),
        get: Some(vec_events_get),
    };
    let nan_block = clap_process {
        in_events: &nan_events,
        ..block
    };
    assert_eq!(
        unsafe { (*plugin).process.unwrap()(plugin, &nan_block) },
        CLAP_PROCESS_ERROR
    );

    unsafe {
        stop(plugin);
        deactivate(plugin);
    }
}
