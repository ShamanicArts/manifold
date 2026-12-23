//! Physical-modelled instrument pilot (`#63`): Glass Viola (`arts.shamanic.manifold.glass-viola`).
//!
//! Exercises the second original physical-model instrument (`manifold/bowed-string`
//! Helmholtz stick-slip waveguide + `manifold/modal-bank` sympathetic chamber +
//! `manifold/analog-filter` safe tone staging) across:
//! - Automated DSP validation (`validate_device_package`: silence floor, finite
//!   samples, bounded energy, extreme min/max limits, preset contrast, reset
//!   determinism, resource admission)
//! - Extreme-note stability & post-release energy decay (C0/C1 low extreme through
//!   C7/G8 high extreme)
//! - Excitation (`bowVelocity`) and damping (`chamberDamping`) response
//! - Emergency `EventKind::Panic` silencing & clean post-panic recovery
//! - Cold save/reopen & transport-seek bit-exact PCM SHA-256 recall parity
//! - Explicit failure cases (out-of-range refusal fixture & non-finite/unknown controls)

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::packs::register_official_packs;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::native_host::{NativeScriptAudio, NativeScriptControl};
use manifold_project_js::package::{PackageError, ProjectPackage};
use manifold_project_js::validation::{DspValidationConfig, validate_device_package};
use serde_json::Value;

const GLASS_VIOLA_BYTES: &[u8] = include_bytes!("fixtures/glass-viola.manifold.json");
const UNSAFE_REFUSAL_BYTES: &[u8] =
    include_bytes!("fixtures/glass-viola-unsafe-refusal.manifold.json");

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn midi_input_node_id(project_bytes: &[u8]) -> u64 {
    let doc: Value = serde_json::from_slice(project_bytes).expect("valid project json");
    doc["signal"]["nodes"]
        .as_array()
        .expect("nodes array")
        .iter()
        .find(|n| n["type"] == "midi-input")
        .and_then(|n| n["id"].as_u64())
        .expect("instrument must have midi-input node")
}

fn pcm_sha256(samples: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(samples.len() * 4);
    for &sample in samples {
        assert!(sample.is_finite(), "non-finite sample observed");
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    sha256_hex(&bytes)
}

fn rms(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    (sum_sq / samples.len() as f64).sqrt()
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |acc, &s| acc.max(s.abs()))
}

fn apply_control(
    control: &mut NativeScriptControl,
    audio: &mut NativeScriptAudio,
    path: &str,
    value: f64,
) {
    control
        .begin_set_path(path, value)
        .unwrap_or_else(|e| panic!("begin_set_path({path}, {value}) failed: {e:?}"));
    let mut out = [0.0f32; BLOCK_FRAMES * 2];
    audio
        .process_io_planar(&[], &mut out, BLOCK_FRAMES, BLOCK_FRAMES, &[])
        .expect("publish control block");
    let _ = control.poll().expect("poll control publication");
    assert!(!control.is_pending());
}

fn apply_preset(
    control: &mut NativeScriptControl,
    audio: &mut NativeScriptAudio,
    project_bytes: &[u8],
    name: &str,
) {
    let doc: Value = serde_json::from_slice(project_bytes).expect("valid json");
    let preset = doc["presets"]
        .as_array()
        .expect("presets")
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("missing preset {name}"));
    let mut entries: Vec<(String, f64)> = preset["values"]
        .as_object()
        .expect("preset values")
        .iter()
        .map(|(k, v)| (k.clone(), v.as_f64().expect("finite value")))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, value) in entries {
        apply_control(control, audio, &path, value);
    }
    audio.reset_processing();
}

fn render_midi_sequence(
    audio: &mut NativeScriptAudio,
    midi_node: u64,
    events: &[(usize, EventKind)],
    total_frames: usize,
) -> Vec<f32> {
    let mut out = Vec::with_capacity(total_frames * 2);
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
    let mut block_events = Vec::new();
    let mut frame = 0usize;
    while frame < total_frames {
        let chunk = BLOCK_FRAMES.min(total_frames - frame);
        block_events.clear();
        for &(ev_frame, kind) in events {
            if ev_frame >= frame && ev_frame < frame + chunk {
                block_events.push(TimedEvent {
                    offset: ev_frame - frame,
                    node: midi_node,
                    kind,
                });
            }
        }
        out_planar.fill(0.0);
        audio
            .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, chunk, &block_events)
            .expect("process_io_planar");
        for i in 0..chunk {
            out.push(out_planar[i]);
            out.push(out_planar[BLOCK_FRAMES + i]);
        }
        frame += chunk;
    }
    out
}

#[test]
fn glass_viola_passes_automated_dsp_validation_and_preset_contract() {
    let registry = full_registry();
    let report = validate_device_package(
        GLASS_VIOLA_BYTES,
        &registry,
        &DspValidationConfig::default(),
    )
    .expect("Glass Viola must pass full #69 automated DSP validation suite");
    assert_eq!(report.native_pcm_sha256, report.repeat_pcm_sha256);
    assert_eq!(report.native_pcm_sha256, report.offline_pcm_sha256);
    assert!(
        report
            .preset_peaks
            .iter()
            .any(|(n, p)| n == "Concert Glass Viola" && *p > 1e-3)
            && report
                .preset_peaks
                .iter()
                .any(|(n, p)| n == "Sul Ponticello Cello" && *p > 1e-3),
        "expected both audible musical presets, got {:?}",
        report.preset_peaks
    );
    println!(
        "[#63] automated DSP validation PASS | controls={} | presets={:?} | pcm={}",
        report.control_count, report.preset_peaks, report.native_pcm_sha256
    );
}

#[test]
fn glass_viola_extreme_notes_energy_decay_excitation_and_damping() {
    let registry = full_registry();
    let pkg = ProjectPackage::parse_with_registry(GLASS_VIOLA_BYTES, &registry).expect("parse");

    // 1. Extreme-note stability & clean post-release energy decay across C0..G8.
    for &(label, note) in &[
        ("C0_clamped", 12u8),
        ("C1_low", 24u8),
        ("A4_mid", 69u8),
        ("C7_high", 96u8),
        ("G8_clamped", 115u8),
    ] {
        let (ctrl, mut audio) = pkg
            .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
            .expect("prepare");
        let midi = midi_input_node_id(ctrl.current_project());
        // Hold note for 0.35s (16800 frames), release, then observe 1.8s decay tail.
        let hold_frames = 16_800usize;
        let total_frames = 104_000usize;
        let pcm = render_midi_sequence(
            &mut audio,
            midi,
            &[
                (
                    0,
                    EventKind::NoteOn {
                        channel: 0,
                        note,
                        velocity: 112,
                    },
                ),
                (hold_frames, EventKind::NoteOff { channel: 0, note }),
            ],
            total_frames,
        );
        let p = peak(&pcm);
        let sustain_rms = rms(&pcm[8_000 * 2..hold_frames * 2]);
        let late_tail_rms = rms(&pcm[(total_frames - 4_096) * 2..]);
        assert!(
            p.is_finite() && p <= 2.5,
            "{label} (note {note}) peak must stay finite & bounded, got {p}"
        );
        assert!(
            sustain_rms > 1e-3,
            "{label} (note {note}) must sustain audible bowed energy, got rms={sustain_rms}"
        );
        assert!(
            late_tail_rms < sustain_rms * 0.05 && late_tail_rms < 2e-3,
            "{label} (note {note}) must decay cleanly after NoteOff (sustain={sustain_rms}, tail={late_tail_rms})"
        );
    }

    // 2. Excitation (`bowVelocity`) & damping (`chamberDamping`) response checks.
    let measure_with = |velocity: f64, chamber_damping: f64| -> (f64, f64) {
        let (mut ctrl, mut audio) = pkg
            .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
            .expect("prepare");
        let midi = midi_input_node_id(ctrl.current_project());
        apply_control(&mut ctrl, &mut audio, "/bowVelocity", velocity);
        apply_control(&mut ctrl, &mut audio, "/chamberDamping", chamber_damping);
        apply_control(&mut ctrl, &mut audio, "/chamberMix", 0.55);
        audio.reset_processing();
        let pcm = render_midi_sequence(
            &mut audio,
            midi,
            &[
                (
                    0,
                    EventKind::NoteOn {
                        channel: 0,
                        note: 62,
                        velocity: 108,
                    },
                ),
                (
                    12_000,
                    EventKind::NoteOff {
                        channel: 0,
                        note: 62,
                    },
                ),
            ],
            54_000,
        );
        let sustain = rms(&pcm[4_000 * 2..12_000 * 2]);
        let tail = rms(&pcm[26_000 * 2..42_000 * 2]);
        (sustain, tail)
    };

    let (soft_sustain, _) = measure_with(0.15, 0.8);
    let (hard_sustain, _) = measure_with(0.90, 0.8);
    assert!(
        hard_sustain > soft_sustain * 1.15,
        "higher bowVelocity must increase sustained energy (soft={soft_sustain}, hard={hard_sustain})"
    );

    let (_, short_tail) = measure_with(0.65, 0.2);
    let (_, long_tail) = measure_with(0.65, 3.0);
    assert!(
        long_tail > short_tail * 1.5,
        "longer chamberDamping must sustain longer post-release tail (short={short_tail}, long={long_tail})"
    );
}

#[test]
fn glass_viola_panic_recalled_audio_and_failure_refusal() {
    let registry = full_registry();
    let pkg = ProjectPackage::parse_with_registry(GLASS_VIOLA_BYTES, &registry).expect("parse");
    let (mut ctrl, mut audio) = pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare");
    let midi = midi_input_node_id(ctrl.current_project());

    // Confirm manifold/bowed-string advertises `supports_panic: true` for MIDI route negotiation.
    assert!(
        registry
            .get("manifold/bowed-string")
            .expect("bowed-string registered")
            .capabilities()
            .supports_panic,
        "manifold/bowed-string must advertise NodeCapabilities::supports_panic"
    );

    // 1. Emergency Panic check: hold loud note, fire EventKind::Panic -> immediate silence,
    //    then confirm a fresh NoteOn afterwards sounds cleanly again.
    let active_pcm = render_midi_sequence(
        &mut audio,
        midi,
        &[(
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 120,
            },
        )],
        12_000,
    );
    assert!(rms(&active_pcm[6_000 * 2..]) > 1e-2);

    // Fire Panic at frame 0; the bowed string stops immediately while the modal chamber
    // tail decays rapidly with zero ongoing excitation.
    let active_rms = rms(&active_pcm[6_000 * 2..]);
    let panic_pcm = render_midi_sequence(&mut audio, midi, &[(0, EventKind::Panic)], 48_000);
    let immediate_post_panic = rms(&panic_pcm[1024 * 2..4096 * 2]);
    assert!(
        immediate_post_panic < active_rms * 0.5,
        "Panic must drop sustained bow energy immediately (active={active_rms}, immediate={immediate_post_panic})"
    );
    let post_panic_tail = rms(&panic_pcm[40_000 * 2..]);
    assert!(
        post_panic_tail < 1e-4,
        "Panic must terminate bow excitation and settle to silence, got rms={post_panic_tail}"
    );

    // Fresh note after Panic plays cleanly again.
    let recovery_pcm = render_midi_sequence(
        &mut audio,
        midi,
        &[(
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 105,
            },
        )],
        12_000,
    );
    assert!(
        rms(&recovery_pcm[6_000 * 2..]) > 1e-2,
        "device must recover cleanly on fresh NoteOn after Panic"
    );

    // 2. Cold save/reopen + transport-seek bit-exact PCM SHA-256 recall parity.
    let project_snapshot = ctrl.current_project().to_vec();
    apply_preset(
        &mut ctrl,
        &mut audio,
        &project_snapshot,
        "Sul Ponticello Cello",
    );
    let phrase = [
        (
            0,
            EventKind::NoteOn {
                channel: 0,
                note: 55,
                velocity: 104,
            },
        ),
        (
            8_000,
            EventKind::NoteOff {
                channel: 0,
                note: 55,
            },
        ),
        (
            9_600,
            EventKind::NoteOn {
                channel: 0,
                note: 62,
                velocity: 112,
            },
        ),
        (
            18_000,
            EventKind::NoteOff {
                channel: 0,
                note: 62,
            },
        ),
    ];
    let first_pcm = render_midi_sequence(&mut audio, midi, &phrase, 24_000);
    audio.reset_processing();
    let reset_pcm = render_midi_sequence(&mut audio, midi, &phrase, 24_000);
    let saved_state = audio.stop_and_snapshot().expect("stop_and_snapshot");
    let saved_pkg_bytes = pkg.save_with_state(&saved_state).expect("save_with_state");

    let reopened_pkg = ProjectPackage::parse_with_registry(&saved_pkg_bytes, &registry)
        .expect("reopen saved glass viola");
    let (reopened_ctrl, mut reopened_audio) = reopened_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("re-prepare glass viola");
    let reopened_midi = midi_input_node_id(reopened_ctrl.current_project());
    let reopened_pcm = render_midi_sequence(&mut reopened_audio, reopened_midi, &phrase, 24_000);

    let h_first = pcm_sha256(&first_pcm);
    let h_reset = pcm_sha256(&reset_pcm);
    let h_reopen = pcm_sha256(&reopened_pcm);
    assert_eq!(
        h_first, h_reset,
        "reset_processing recall must be bit-exact"
    );
    assert_eq!(
        h_first, h_reopen,
        "cold save/reopen recall must be bit-exact"
    );

    // 3. Failure cases: versioned out-of-range refusal fixture & non-finite/unknown control writes.
    let bad_err = ProjectPackage::parse_with_registry(UNSAFE_REFUSAL_BYTES, &registry)
        .expect_err("out-of-range bowForce=999.0 refusal fixture must fail closed");
    assert!(
        matches!(bad_err, PackageError::Project(_)),
        "expected PackageError::Project on out-of-range fixture, got {bad_err:?}"
    );
    assert!(ctrl.begin_set_path("/bowForce", f64::NAN).is_err());
    assert!(ctrl.begin_set_path("/nonExistentControl", 0.5).is_err());

    println!(
        "[#63] PASS: Glass Viola extreme notes, excitation/damping, Panic, bit-exact recall sha256={h_first}, and unsafe refusal verified"
    );
}
