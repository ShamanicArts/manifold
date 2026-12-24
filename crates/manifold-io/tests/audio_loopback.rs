use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use manifold_io::{
    AudioCallback, AudioDeviceDirection, AudioIoBackend, AudioIoError, AudioStreamConfig,
    LoopbackAudioBackend, XrunInjection,
};

fn duplex_config(buffer_frames: usize) -> AudioStreamConfig {
    AudioStreamConfig {
        device_id: "loopback-duplex".to_string(),
        sample_rate: 48_000,
        buffer_frames,
        input_channels: 2,
        output_channels: 2,
    }
}

fn silent_callback() -> AudioCallback {
    Box::new(|_, _, _| {})
}

#[test]
fn enumerates_loopback_devices_and_rejects_invalid_duplex_configs() {
    let backend = LoopbackAudioBackend::new(0);
    let devices = backend.enumerate_devices().unwrap();
    assert_eq!(devices.len(), 3);
    let duplex = devices
        .iter()
        .find(|device| device.id == "loopback-duplex")
        .unwrap();
    assert_eq!(duplex.direction, AudioDeviceDirection::Duplex);
    assert_eq!(duplex.input_channels, 2);
    assert_eq!(duplex.output_channels, 2);
    assert!(duplex.supported_sample_rates.contains(&48_000));
    assert!(duplex.supported_sample_rates.contains(&96_000));
    assert_eq!(duplex.min_buffer_frames, 16);
    assert_eq!(duplex.max_buffer_frames, 4096);
    assert!(duplex.is_default);

    let mut backend = LoopbackAudioBackend::new(0);
    let unknown = AudioStreamConfig {
        device_id: "does-not-exist".to_string(),
        ..duplex_config(128)
    };
    assert_eq!(
        backend
            .open_duplex(unknown, silent_callback())
            .err()
            .unwrap(),
        AudioIoError::DeviceNotFound("does-not-exist".to_string())
    );

    let input_only = AudioStreamConfig {
        device_id: "loopback-input".to_string(),
        ..duplex_config(128)
    };
    assert!(matches!(
        backend
            .open_duplex(input_only, silent_callback())
            .err()
            .unwrap(),
        AudioIoError::InvalidConfig(_)
    ));

    let bad_rate = AudioStreamConfig {
        sample_rate: 12_345,
        ..duplex_config(128)
    };
    assert_eq!(
        backend
            .open_duplex(bad_rate, silent_callback())
            .err()
            .unwrap(),
        AudioIoError::UnsupportedSampleRate(12_345)
    );

    let bad_buffer_low = duplex_config(8);
    assert_eq!(
        backend
            .open_duplex(bad_buffer_low, silent_callback())
            .err()
            .unwrap(),
        AudioIoError::UnsupportedBufferSize(8)
    );
    let bad_buffer_high = duplex_config(8192);
    assert_eq!(
        backend
            .open_duplex(bad_buffer_high, silent_callback())
            .err()
            .unwrap(),
        AudioIoError::UnsupportedBufferSize(8192)
    );

    let bad_channels = AudioStreamConfig {
        input_channels: 3,
        ..duplex_config(128)
    };
    assert_eq!(
        backend
            .open_duplex(bad_channels, silent_callback())
            .err()
            .unwrap(),
        AudioIoError::UnsupportedChannelCount
    );
    let zero_channels = AudioStreamConfig {
        output_channels: 0,
        ..duplex_config(128)
    };
    assert_eq!(
        backend
            .open_duplex(zero_channels, silent_callback())
            .err()
            .unwrap(),
        AudioIoError::UnsupportedChannelCount
    );
}

#[test]
fn pumps_duplex_blocks_updates_telemetry_and_enforces_lifecycle() {
    let callbacks = Arc::new(AtomicU64::new(0));
    let frames_seen = Arc::new(AtomicU64::new(0));
    let callback_calls = callbacks.clone();
    let callback_frames = frames_seen.clone();
    let callback: AudioCallback = Box::new(move |inputs, outputs, frames| {
        assert_eq!(inputs.len(), 2);
        assert_eq!(outputs.len(), 2);
        assert_eq!(frames, 128);
        assert_eq!(inputs[0].len(), 128);
        assert_eq!(outputs[1].len(), 128);
        outputs[0].fill(0.25);
        outputs[1].fill(-0.125);
        callback_calls.fetch_add(1, Ordering::Relaxed);
        callback_frames.fetch_add(frames as u64, Ordering::Relaxed);
    });

    let mut backend = LoopbackAudioBackend::new(0);
    backend.set_reported_latency_frames(32, 48);
    let mut handle = backend.open_duplex(duplex_config(128), callback).unwrap();
    assert_eq!(handle.config().device_id, "loopback-duplex");
    assert_eq!(handle.config().buffer_frames, 128);
    assert!(!handle.is_running());
    assert_eq!(backend.pump_block().unwrap_err(), AudioIoError::NotRunning);

    handle.start().unwrap();
    assert!(handle.is_running());
    assert_eq!(handle.start().unwrap_err(), AudioIoError::AlreadyRunning);

    backend.pump_block().unwrap();
    let snapshot = handle.telemetry();
    assert_eq!(snapshot.callbacks, 1);
    assert_eq!(snapshot.frames_processed, 128);
    assert_eq!(snapshot.input_xruns, 0);
    assert_eq!(snapshot.output_xruns, 0);
    assert_eq!(snapshot.reported_input_latency_frames, 32);
    assert_eq!(snapshot.reported_output_latency_frames, 48);
    assert_eq!(callbacks.load(Ordering::Relaxed), 1);

    backend.pump_blocks(3).unwrap();
    let snapshot = handle.telemetry();
    assert_eq!(snapshot.callbacks, 4);
    assert_eq!(snapshot.frames_processed, 512);
    assert_eq!(frames_seen.load(Ordering::Relaxed), 512);

    handle.stop().unwrap();
    assert!(!handle.is_running());
    assert_eq!(handle.stop().unwrap_err(), AudioIoError::NotRunning);
    assert_eq!(backend.pump_block().unwrap_err(), AudioIoError::NotRunning);
}

#[test]
fn accounts_for_injected_xruns_from_hook_and_pending_counts() {
    let mut backend = LoopbackAudioBackend::new(0);
    backend.set_xrun_hook(|block_index| {
        if block_index == 2 {
            XrunInjection {
                input_xruns: 1,
                output_xruns: 2,
            }
        } else {
            XrunInjection::default()
        }
    });
    let mut handle = backend
        .open_duplex(duplex_config(128), silent_callback())
        .unwrap();
    handle.start().unwrap();
    backend.inject_xrun(1, 1);

    backend.pump_blocks(4).unwrap();
    let snapshot = handle.telemetry();
    assert_eq!(snapshot.callbacks, 4);
    assert_eq!(snapshot.frames_processed, 512);
    assert_eq!(snapshot.input_xruns, 2);
    assert_eq!(snapshot.output_xruns, 3);

    backend.pump_block().unwrap();
    let snapshot = handle.telemetry();
    assert_eq!(snapshot.callbacks, 5);
    assert_eq!(snapshot.input_xruns, 2);
    assert_eq!(snapshot.output_xruns, 3);
}

#[test]
fn lost_stream_blocks_pumping_until_recovered() {
    let mut backend = LoopbackAudioBackend::new(0);
    let mut handle = backend
        .open_duplex(duplex_config(128), silent_callback())
        .unwrap();
    handle.start().unwrap();
    backend.simulate_stream_loss("usb unplugged").unwrap();
    assert!(!handle.is_running());

    assert_eq!(
        backend.pump_block().unwrap_err(),
        AudioIoError::StreamLost("usb unplugged".to_string())
    );
    assert!(handle.recover_if_lost().unwrap());
    assert!(!handle.recover_if_lost().unwrap());
    assert!(handle.is_running());
    backend.pump_block().unwrap();
    assert_eq!(handle.telemetry().callbacks, 1);
    assert_eq!(handle.telemetry().frames_processed, 128);
}

#[test]
fn output_xruns_zero_dropped_history_slots() {
    let block = Arc::new(AtomicU64::new(0));
    let captured = Arc::new(Mutex::new(Vec::<f32>::new()));
    let block_callback = block.clone();
    let captured_callback = captured.clone();
    let callback: AudioCallback = Box::new(move |inputs, outputs, frames| {
        let block_index = block_callback.fetch_add(1, Ordering::Relaxed);
        outputs[0].fill(0.0);
        if block_index == 0 {
            outputs[0].fill(1.0);
        } else if block_index == 1 {
            outputs[0].fill(5.0);
        } else {
            captured_callback
                .lock()
                .unwrap()
                .extend_from_slice(&inputs[0][..frames]);
        }
    });
    let config = AudioStreamConfig {
        device_id: "loopback-duplex".to_string(),
        sample_rate: 48_000,
        buffer_frames: 128,
        input_channels: 1,
        output_channels: 1,
    };
    let mut backend = LoopbackAudioBackend::new(0);
    let mut handle = backend.open_duplex(config, callback).unwrap();
    handle.start().unwrap();
    backend.pump_block().unwrap();
    backend.inject_xrun(0, 1);
    backend.pump_block().unwrap();
    backend.pump_block().unwrap();

    let captured = captured.lock().unwrap();
    assert_eq!(captured.len(), 128);
    assert!(
        captured.iter().all(|&sample| sample == 0.0),
        "dropped output xrun must not replay stale audio"
    );
    assert_eq!(handle.telemetry().output_xruns, 1);
}
