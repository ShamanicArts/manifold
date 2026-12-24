#![cfg(feature = "hardware")]

use std::thread;
use std::time::Duration;

use manifold_io::{
    AudioIoBackend, AudioStreamConfig, CpalAudioBackend, MidiIoBackend, MidiIoError,
    MidirMidiBackend,
};

#[test]
fn cpal_backend_enumerates_and_streams_real_callbacks_on_host() {
    let mut backend = CpalAudioBackend::default_host();
    let devices = backend.enumerate_devices().expect("enumerate_devices");
    println!("cpal devices ({}):", devices.len());
    for d in &devices {
        println!(
            "  {} [id={}] {:?} in={} out={} default={}",
            d.name, d.id, d.direction, d.input_channels, d.output_channels, d.is_default
        );
    }

    // If the host has an output device, open a brief silent stream and verify callbacks fire.
    if devices.iter().any(|d| d.output_channels >= 2) {
        let mut handle = backend
            .open_duplex(
                AudioStreamConfig {
                    device_id: "default".into(),
                    sample_rate: 48_000,
                    buffer_frames: 256,
                    input_channels: 0,
                    output_channels: 2,
                },
                Box::new(|_ins, outs, frames| {
                    for ch in outs.iter_mut() {
                        ch[..frames].fill(0.0);
                    }
                }),
            )
            .expect("open default output stream");
        handle.start().expect("start output stream");
        thread::sleep(Duration::from_millis(80));
        let tel = handle.telemetry();
        handle.stop().expect("stop output stream");
        assert!(
            tel.callbacks > 0 && tel.frames_processed > 0,
            "expected real hardware audio callbacks, got {tel:?}"
        );
        println!(
            "cpal live stream verified: callbacks={} frames={} xruns={}/{}",
            tel.callbacks, tel.frames_processed, tel.input_xruns, tel.output_xruns
        );
    }
}

#[test]
fn midir_backend_enumerates_and_rejects_unknown_port() {
    let mut backend = MidirMidiBackend::new("manifold-io-test");
    let ports = backend.enumerate_ports().expect("enumerate_ports");
    println!("midir input ports ({}):", ports.len());
    for p in &ports {
        println!("  {} [id={}]", p.name, p.id);
    }
    let mut hotplug = Vec::new();
    let _ = backend.drain_hotplug_events(&mut hotplug);
    assert!(matches!(
        backend.connect_port("__nonexistent_manifold_midi_port__"),
        Err(MidiIoError::PortNotFound(_))
    ));
}
