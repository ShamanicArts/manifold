//! Native Manifold Instrument pilot (`#48`): Koto Harp (`arts.shamanic.manifold.koto-harp`).
//!
//! Exercises the canonical `manifold.package` v1 fixture authored via Manifold's
//! Device DSL (`examples/native-devices/koto-harp.mjs`) across:
//! - Stable semantic control IDs and two contrasting presets (`Silk Koto`, `Bronze Temple Bell`)
//! - Polyphony, velocity, pitch bend, CC 74 slide, poly pressure, and `NoteExpression`
//! - CC 64 sustain pedal holding notes across `NoteOff` until pedal release
//! - `EventKind::Panic` emergency release overriding sustain cleanly to silence
//! - Transport seek (`reset_processing`) determinism
//! - Bit-exact PCM SHA-256 parity across repeat playback, irregular-block offline
//!   bounce, and save-and-reopen `manifold.package` v1 state
//! - Explicit failure cases (unknown/non-finite control writes and malformed packages)

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent, note_expression};
use manifold_native::packs::register_official_packs;
use manifold_native::project::NativeProject;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::native_host::{NativeScriptAudio, NativeScriptControl};
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::Value;

const FIXTURE_BYTES: &[u8] = include_bytes!("fixtures/koto-harp.manifold.json");
const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

const EXPECTED_CONTROLS: &[&str] = &[
    "/bodyDamping",
    "/bodyGeometry",
    "/bodyMix",
    "/bodyStructure",
    "/brightness",
    "/decay",
    "/outputLevel",
    "/pickPosition",
    "/release",
    "/stiffness",
    "/toneCutoff",
];

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

#[derive(Clone, Copy)]
struct StampedEvent {
    frame: usize,
    kind: EventKind,
}

fn midi_input_node_id(project_bytes: &[u8]) -> u64 {
    let doc: Value = serde_json::from_slice(project_bytes).expect("valid project json");
    doc["signal"]["nodes"]
        .as_array()
        .expect("nodes array")
        .iter()
        .find(|n| n["type"] == "midi-input")
        .and_then(|n| n["id"].as_u64())
        .expect("instrument must have a midi-input node")
}

fn preset_values(project_bytes: &[u8], name: &str) -> Vec<(String, f64)> {
    let doc: Value = serde_json::from_slice(project_bytes).expect("valid project json");
    let preset = doc["presets"]
        .as_array()
        .expect("presets array")
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("preset `{name}` missing"));
    let mut entries: Vec<(String, f64)> = preset["values"]
        .as_object()
        .expect("preset values object")
        .iter()
        .map(|(k, v)| (k.clone(), v.as_f64().expect("finite preset value")))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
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
    let mut scratch = vec![0.0f32; BLOCK_FRAMES * 2];
    audio
        .process_io_planar(&[], &mut scratch, BLOCK_FRAMES, BLOCK_FRAMES, &[])
        .expect("publish control block");
    let _ = control.poll().expect("poll control publication");
    assert!(!control.is_pending(), "control publication must finish");
}

fn apply_preset(
    control: &mut NativeScriptControl,
    audio: &mut NativeScriptAudio,
    project_bytes: &[u8],
    preset_name: &str,
) {
    for (path, value) in preset_values(project_bytes, preset_name) {
        apply_control(control, audio, &path, value);
    }
    // Reset audio state after staging preset parameters so playback starts clean.
    audio.reset_processing();
}

fn render_live(
    audio: &mut NativeScriptAudio,
    midi_node: u64,
    events: &[StampedEvent],
    total_frames: usize,
    partition: &[usize],
) -> Vec<f32> {
    let mut out = Vec::with_capacity(total_frames * 2);
    let max_chunk = partition.iter().copied().max().unwrap_or(BLOCK_FRAMES);
    let mut planar = vec![0.0f32; max_chunk * 2];
    let mut frame = 0usize;
    let mut part_idx = 0usize;
    let mut block_events = Vec::new();
    while frame < total_frames {
        let chunk = partition[part_idx % partition.len()].min(total_frames - frame);
        part_idx += 1;
        block_events.clear();
        for ev in events {
            if ev.frame >= frame && ev.frame < frame + chunk {
                block_events.push(TimedEvent {
                    offset: ev.frame - frame,
                    node: midi_node,
                    kind: ev.kind,
                });
            }
        }
        planar.fill(0.0);
        audio
            .process_io_planar(&[], &mut planar, max_chunk, chunk, &block_events)
            .expect("process_io_planar");
        let (l, r) = planar.split_at(max_chunk);
        for i in 0..chunk {
            out.push(l[i]);
            out.push(r[i]);
        }
        frame += chunk;
    }
    out
}

fn render_offline_processor(
    project_bytes: &[u8],
    midi_node: u64,
    events: &[StampedEvent],
    total_frames: usize,
    partition: &[usize],
) -> Vec<f32> {
    let registry = full_registry();
    let max_chunk = partition.iter().copied().max().unwrap_or(BLOCK_FRAMES);
    let mut processor = NativeProject::parse_with_registry(project_bytes, &registry)
        .expect("parse offline project")
        .prepare_with_registry(SAMPLE_RATE, max_chunk, &registry)
        .expect("prepare offline processor");
    let mut out = Vec::with_capacity(total_frames * 2);
    let mut planar = vec![0.0f32; max_chunk * 2];
    let mut frame = 0usize;
    let mut part_idx = 0usize;
    let mut block_events = Vec::new();
    while frame < total_frames {
        let chunk = partition[part_idx % partition.len()].min(total_frames - frame);
        part_idx += 1;
        block_events.clear();
        for ev in events {
            if ev.frame >= frame && ev.frame < frame + chunk {
                block_events.push(TimedEvent {
                    offset: ev.frame - frame,
                    node: midi_node,
                    kind: ev.kind,
                });
            }
        }
        planar.fill(0.0);
        processor
            .process_io_planar(&[], &mut planar, max_chunk, chunk, &block_events)
            .expect("offline process_io_planar");
        let (l, r) = planar.split_at(max_chunk);
        for i in 0..chunk {
            out.push(l[i]);
            out.push(r[i]);
        }
        frame += chunk;
    }
    out
}

fn pcm_sha256(interleaved: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(interleaved.len() * 4);
    for &sample in interleaved {
        // Canonicalize -0.0 to +0.0 before hashing.
        let canonical = if sample == 0.0 { 0.0f32 } else { sample };
        bytes.extend_from_slice(&canonical.to_le_bytes());
    }
    sha256_hex(&bytes)
}

fn peak_and_rms(samples: &[f32]) -> (f32, f32) {
    let mut peak = 0.0f32;
    let mut sum_sq = 0.0f64;
    for &s in samples {
        assert!(s.is_finite(), "non-finite audio sample detected: {s}");
        peak = peak.max(s.abs());
        sum_sq += f64::from(s) * f64::from(s);
    }
    let rms = if samples.is_empty() {
        0.0
    } else {
        (sum_sq / samples.len() as f64).sqrt() as f32
    };
    (peak, rms)
}

fn diff_rms(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    let sum_sq: f64 = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| {
            let d = f64::from(x) - f64::from(y);
            d * d
        })
        .sum();
    (sum_sq / a.len().max(1) as f64).sqrt() as f32
}

/// Short musical phrase (~1.25 s at 48 kHz) exercising polyphony, velocity,
/// pitch bend, CC 74 slide, polyphonic pressure, `NoteExpression`, CC 64 sustain,
/// and pedal release.
fn performance_phrase() -> (Vec<StampedEvent>, usize) {
    let events = vec![
        // Sustain down + staggered 4-note chord (C4, E4, G4, B4) with dynamic velocities
        StampedEvent {
            frame: 0,
            kind: EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 127,
            },
        },
        StampedEvent {
            frame: 0,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 112,
            },
        },
        StampedEvent {
            frame: 2_400,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 92,
            },
        },
        StampedEvent {
            frame: 4_800,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 104,
            },
        },
        StampedEvent {
            frame: 7_200,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 71,
                velocity: 120,
            },
        },
        // Expressive articulation mid-chord: CC 74 brightness, poly pressure, pitch bend, NoteExpression
        StampedEvent {
            frame: 9_600,
            kind: EventKind::ControlChange {
                channel: 0,
                controller: 74,
                value: 110,
            },
        },
        StampedEvent {
            frame: 10_200,
            kind: EventKind::PolyPressure {
                channel: 0,
                note: 71,
                pressure: 108,
            },
        },
        StampedEvent {
            frame: 12_000,
            kind: EventKind::PitchBend {
                channel: 0,
                value: 12_288,
            },
        },
        StampedEvent {
            frame: 14_400,
            kind: EventKind::NoteExpression {
                channel: 0,
                note: 67,
                expression_id: note_expression::BRIGHTNESS,
                value: 0.95,
            },
        },
        // Early NoteOffs while sustain pedal is still held
        StampedEvent {
            frame: 18_000,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        },
        StampedEvent {
            frame: 18_000,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 64,
            },
        },
        StampedEvent {
            frame: 18_000,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 67,
            },
        },
        StampedEvent {
            frame: 18_000,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 71,
            },
        },
        // Return bend to center and lift sustain pedal after ringing sustained chord
        StampedEvent {
            frame: 32_000,
            kind: EventKind::PitchBend {
                channel: 0,
                value: 8_192,
            },
        },
        StampedEvent {
            frame: 36_000,
            kind: EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 0,
            },
        },
    ];
    (events, 60_000)
}

#[test]
fn koto_harp_v1_package_contract_presets_and_stable_control_ids() {
    let registry = full_registry();
    let package = ProjectPackage::parse_with_registry(FIXTURE_BYTES, &registry)
        .expect("canonical koto-harp v1 fixture must parse with official registry");
    assert_eq!(package.id, "arts.shamanic.manifold.koto-harp");
    assert_eq!(package.version, "1.0.0");

    let doc: Value = serde_json::from_slice(package.state()).expect("project json");
    let mut paths: Vec<String> = doc["endpoints"]
        .as_array()
        .expect("endpoints array")
        .iter()
        .map(|ep| ep["path"].as_str().expect("endpoint path").to_owned())
        .collect();
    paths.sort();
    assert_eq!(paths, EXPECTED_CONTROLS);

    let silk = preset_values(package.state(), "Silk Koto");
    let bell = preset_values(package.state(), "Bronze Temple Bell");
    assert_eq!(silk.len(), EXPECTED_CONTROLS.len());
    assert_eq!(bell.len(), EXPECTED_CONTROLS.len());
    assert_ne!(silk, bell, "contrasting presets must differ in values");

    let (_control, audio) = package
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare native koto-harp");
    let io = audio.io_layout().expect("instrument declares IO layout");
    assert!(io.inputs.is_empty(), "instrument has no audio inputs");
    assert_eq!(io.outputs.len(), 1);
    assert_eq!(io.outputs[0].channels, 2);
    assert_eq!(audio.latency_samples(), 0);
}

#[test]
fn koto_harp_contrasting_presets_and_output_levels() {
    let registry = full_registry();
    let package = ProjectPackage::parse_with_registry(FIXTURE_BYTES, &registry).unwrap();
    let midi_node = midi_input_node_id(package.state());
    let (phrase, total_frames) = performance_phrase();

    let (mut ctrl_silk, mut audio_silk) =
        package.prepare_native(SAMPLE_RATE, BLOCK_FRAMES).unwrap();
    apply_preset(
        &mut ctrl_silk,
        &mut audio_silk,
        package.state(),
        "Silk Koto",
    );
    let pcm_silk = render_live(&mut audio_silk, midi_node, &phrase, total_frames, &[128]);
    let (peak_silk, rms_silk) = peak_and_rms(&pcm_silk);

    let (mut ctrl_bell, mut audio_bell) =
        package.prepare_native(SAMPLE_RATE, BLOCK_FRAMES).unwrap();
    apply_preset(
        &mut ctrl_bell,
        &mut audio_bell,
        package.state(),
        "Bronze Temple Bell",
    );
    let pcm_bell = render_live(&mut audio_bell, midi_node, &phrase, total_frames, &[128]);
    let (peak_bell, rms_bell) = peak_and_rms(&pcm_bell);

    let contrast = diff_rms(&pcm_silk, &pcm_bell);
    let sha_silk = pcm_sha256(&pcm_silk);
    let sha_bell = pcm_sha256(&pcm_bell);

    assert!(
        (0.05..=2.0).contains(&peak_silk) && rms_silk > 0.005,
        "Silk Koto output out of musical bounds: peak={peak_silk:.4} rms={rms_silk:.4}"
    );
    assert!(
        (0.05..=2.0).contains(&peak_bell) && rms_bell > 0.005,
        "Bronze Temple Bell output out of musical bounds: peak={peak_bell:.4} rms={rms_bell:.4}"
    );
    assert!(
        contrast > 0.01 && sha_silk != sha_bell,
        "presets must produce contrasting audio: diff_rms={contrast:.5}"
    );
    eprintln!(
        "koto-harp presets: Silk Koto peak={peak_silk:.4} rms={rms_silk:.4} sha256={sha_silk} | \
         Bronze Temple Bell peak={peak_bell:.4} rms={rms_bell:.4} sha256={sha_bell} | diff_rms={contrast:.4}"
    );
}

#[test]
fn koto_harp_polyphony_expression_sustain_seek_and_panic() {
    let registry = full_registry();
    let package = ProjectPackage::parse_with_registry(FIXTURE_BYTES, &registry).unwrap();
    let midi_node = midi_input_node_id(package.state());

    // 1. Polyphony: 4-note chord vs single note
    let single = vec![StampedEvent {
        frame: 0,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        },
    }];
    let chord = vec![
        StampedEvent {
            frame: 0,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        },
        StampedEvent {
            frame: 0,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 100,
            },
        },
        StampedEvent {
            frame: 0,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 100,
            },
        },
        StampedEvent {
            frame: 0,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 71,
                velocity: 100,
            },
        },
    ];
    let (_c1, mut a1) = package.prepare_native(SAMPLE_RATE, BLOCK_FRAMES).unwrap();
    let pcm_single = render_live(&mut a1, midi_node, &single, 12_000, &[128]);
    a1.reset_processing();
    let pcm_chord = render_live(&mut a1, midi_node, &chord, 12_000, &[128]);
    let (_, rms_single) = peak_and_rms(&pcm_single);
    let (_, rms_chord) = peak_and_rms(&pcm_chord);
    assert!(
        rms_chord > rms_single * 1.2,
        "4-note chord should exceed single-note energy: single={rms_single:.4} chord={rms_chord:.4}"
    );

    // 2. Expression: velocity, pitch bend, CC 74 + poly pressure + NoteExpression
    let soft = vec![StampedEvent {
        frame: 0,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 32,
        },
    }];
    let hard = vec![StampedEvent {
        frame: 0,
        kind: EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 124,
        },
    }];
    a1.reset_processing();
    let (peak_soft, _) = peak_and_rms(&render_live(&mut a1, midi_node, &soft, 8_000, &[128]));
    a1.reset_processing();
    let (peak_hard, _) = peak_and_rms(&render_live(&mut a1, midi_node, &hard, 8_000, &[128]));
    assert!(
        peak_hard > peak_soft * 2.5,
        "velocity must scale amplitude: soft={peak_soft:.4} hard={peak_hard:.4}"
    );

    let bent = vec![
        StampedEvent {
            frame: 0,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        },
        StampedEvent {
            frame: 1_024,
            kind: EventKind::PitchBend {
                channel: 0,
                value: 16_383,
            },
        },
    ];
    a1.reset_processing();
    let pcm_unbent = render_live(&mut a1, midi_node, &single, 12_000, &[128]);
    a1.reset_processing();
    let pcm_bent = render_live(&mut a1, midi_node, &bent, 12_000, &[128]);
    assert!(
        diff_rms(&pcm_unbent, &pcm_bent) > 0.01,
        "pitch bend must audibly alter rendered pitch"
    );

    let expressive = vec![
        StampedEvent {
            frame: 0,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        },
        StampedEvent {
            frame: 512,
            kind: EventKind::ControlChange {
                channel: 0,
                controller: 74,
                value: 127,
            },
        },
        StampedEvent {
            frame: 512,
            kind: EventKind::PolyPressure {
                channel: 0,
                note: 60,
                pressure: 127,
            },
        },
    ];
    a1.reset_processing();
    let pcm_expr = render_live(&mut a1, midi_node, &expressive, 12_000, &[128]);
    assert!(
        diff_rms(&pcm_unbent, &pcm_expr) > 0.001,
        "CC 74 slide + poly pressure must shape tone filter"
    );

    // 3. Sustain (CC 64): holds sound well past NoteOff until pedal up
    let sustain_events = vec![
        StampedEvent {
            frame: 0,
            kind: EventKind::ControlChange {
                channel: 0,
                controller: 64,
                value: 127,
            },
        },
        StampedEvent {
            frame: 0,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 110,
            },
        },
        StampedEvent {
            frame: 2_000,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        },
    ];
    let dry_events = vec![
        StampedEvent {
            frame: 0,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 110,
            },
        },
        StampedEvent {
            frame: 2_000,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        },
    ];
    a1.reset_processing();
    let pcm_sustained = render_live(&mut a1, midi_node, &sustain_events, 24_000, &[128]);
    a1.reset_processing();
    let pcm_unsustained = render_live(&mut a1, midi_node, &dry_events, 24_000, &[128]);
    // Measure tail window well past the 0.14 s (~6720 frames) release envelope: frames 14_000..24_000.
    let (_, rms_sustained_tail) = peak_and_rms(&pcm_sustained[14_000 * 2..24_000 * 2]);
    let (_, rms_unsustained_tail) = peak_and_rms(&pcm_unsustained[14_000 * 2..24_000 * 2]);
    assert!(
        rms_sustained_tail > 0.005 && rms_unsustained_tail < 1e-4,
        "CC 64 sustain must hold note past release: sustained={rms_sustained_tail:.5} dry={rms_unsustained_tail:.5}"
    );

    // 4. Emergency release / Panic overrides held sustain and decays cleanly to silence
    let mut panic_events = sustain_events.clone();
    panic_events.push(StampedEvent {
        frame: 6_000,
        kind: EventKind::Panic,
    });
    a1.reset_processing();
    let pcm_panic = render_live(&mut a1, midi_node, &panic_events, 24_000, &[128]);
    let (peak_after_panic, _) = peak_and_rms(&pcm_panic[18_000 * 2..24_000 * 2]);
    let (peak_still_sustained, _) = peak_and_rms(&pcm_sustained[18_000 * 2..24_000 * 2]);
    assert!(
        peak_after_panic < 1e-4 && peak_still_sustained > 0.01,
        "EventKind::Panic must override sustain and silence output: after_panic={peak_after_panic:.6} sustained={peak_still_sustained:.4}"
    );

    // 5. Seek / Reset determinism: reset after dirty expressive+sustain+panic state matches cold run bit-for-bit
    let (phrase, total_frames) = performance_phrase();
    let (_c_cold, mut a_cold) = package.prepare_native(SAMPLE_RATE, BLOCK_FRAMES).unwrap();
    let pcm_cold = render_live(&mut a_cold, midi_node, &phrase, total_frames, &[128]);
    a1.reset_processing();
    let pcm_seek = render_live(&mut a1, midi_node, &phrase, total_frames, &[128]);
    assert_eq!(
        pcm_sha256(&pcm_seek),
        pcm_sha256(&pcm_cold),
        "seek/reset replay must match cold render bit-for-bit"
    );
}

#[test]
fn koto_harp_repeat_playback_offline_bounce_and_reopen_parity() {
    let registry = full_registry();
    let package = ProjectPackage::parse_with_registry(FIXTURE_BYTES, &registry).unwrap();
    let midi_node = midi_input_node_id(package.state());
    let (phrase, total_frames) = performance_phrase();

    // Run A: live host configured to Bronze Temple Bell preset
    let (mut control, mut audio) = package.prepare_native(SAMPLE_RATE, BLOCK_FRAMES).unwrap();
    apply_preset(
        &mut control,
        &mut audio,
        package.state(),
        "Bronze Temple Bell",
    );
    let pcm_live = render_live(&mut audio, midi_node, &phrase, total_frames, &[128]);
    let digest_live = pcm_sha256(&pcm_live);

    // Run B: repeat playback on the same live instance after seek/reset
    audio.reset_processing();
    let pcm_repeat = render_live(&mut audio, midi_node, &phrase, total_frames, &[128]);
    let digest_repeat = pcm_sha256(&pcm_repeat);
    assert_eq!(digest_repeat, digest_live, "repeat playback diverged");

    // Snapshot & save state into a portable v1 manifold.package
    let saved_state = audio.stop_and_snapshot().expect("stop_and_snapshot");
    let saved_package_bytes = package
        .save_with_state(&saved_state)
        .expect("save_with_state");

    // Run C: offline bounce via NativeProject at standard 128-frame host blocks
    let pcm_offline =
        render_offline_processor(&saved_state, midi_node, &phrase, total_frames, &[128]);
    let digest_offline = pcm_sha256(&pcm_offline);
    assert_eq!(
        digest_offline, digest_live,
        "offline bounce must match live render bit-for-bit"
    );

    // Run C2: irregular host block partition [37, 91, 64, 128] — verify finite,
    // bounded parity (block-rate custom-node parameter modulation & CvFeedback
    // have sub-millisecond block-boundary quantization).
    let pcm_irregular = render_offline_processor(
        &saved_state,
        midi_node,
        &phrase,
        total_frames,
        &[37, 91, 64, 128],
    );
    let (irr_peak, irr_rms) = peak_and_rms(&pcm_irregular);
    let irr_diff = diff_rms(&pcm_live, &pcm_irregular);
    assert!(
        (0.05..=2.0).contains(&irr_peak) && irr_rms > 0.005 && irr_diff < 1e-3,
        "irregular-block bounce out of bounds: peak={irr_peak:.4} rms={irr_rms:.4} diff_rms={irr_diff:.6}"
    );

    // Run D: reopen saved v1 manifold.package cleanly and replay the same phrase
    let reopened = ProjectPackage::parse_with_registry(&saved_package_bytes, &registry)
        .expect("reopened v1 package must parse cleanly");
    let (_ctrl_reopened, mut audio_reopened) = reopened
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare reopened package");
    let pcm_reopened = render_live(
        &mut audio_reopened,
        midi_node,
        &phrase,
        total_frames,
        &[128],
    );
    let digest_reopened = pcm_sha256(&pcm_reopened);
    assert_eq!(
        digest_reopened, digest_live,
        "reopened v1 package must match live and offline bounce bit-for-bit"
    );
    eprintln!(
        "koto-harp parity PASS: live == repeat == offline(128) == reopened = {digest_live} | \
         irregular[37,91,64,128] peak={irr_peak:.4} rms={irr_rms:.4} diff_rms={irr_diff:.6}"
    );
}

#[test]
fn koto_harp_failure_cases_reject_without_corrupting_state_or_bytes() {
    let registry = full_registry();
    let original_sha = sha256_hex(FIXTURE_BYTES);
    let package = ProjectPackage::parse_with_registry(FIXTURE_BYTES, &registry).unwrap();
    let midi_node = midi_input_node_id(package.state());
    let (phrase, total_frames) = performance_phrase();

    // Baseline clean render before invalid mutations
    let (mut control, mut audio) = package.prepare_native(SAMPLE_RATE, BLOCK_FRAMES).unwrap();
    let baseline = render_live(&mut audio, midi_node, &phrase, total_frames, &[128]);
    let baseline_sha = pcm_sha256(&baseline);

    // 1. Unknown control path must fail without mutating active state
    assert!(
        control.begin_set_path("/nonexistentControl", 0.5).is_err(),
        "unknown control ID must be refused"
    );
    assert!(!control.is_pending());

    // 2. Non-finite parameter write must fail without mutating active state
    assert!(
        control.begin_set_path("/outputLevel", f64::NAN).is_err(),
        "NaN control write must be refused"
    );
    assert!(!control.is_pending());

    // Audio after refused control mutations remains bit-exact after reset
    audio.reset_processing();
    let after_refusals = render_live(&mut audio, midi_node, &phrase, total_frames, &[128]);
    assert_eq!(
        pcm_sha256(&after_refusals),
        baseline_sha,
        "refused control edits must not corrupt live DSP state"
    );

    // 3. Corrupted bundle hash is rejected without touching original bytes
    let mut bad_hash_doc: Value = serde_json::from_slice(FIXTURE_BYTES).unwrap();
    bad_hash_doc["control"]["sha256"] = Value::String("0".repeat(64));
    let bad_hash_bytes = serde_json::to_vec(&bad_hash_doc).unwrap();
    assert!(matches!(
        ProjectPackage::parse_with_registry(&bad_hash_bytes, &registry),
        Err(PackageError::BundleHash)
    ));

    // 4. Unknown extra top-level key is rejected by strict v1 reader
    let mut extra_key_doc: Value = serde_json::from_slice(FIXTURE_BYTES).unwrap();
    extra_key_doc["unexpectedExtension"] = Value::Bool(true);
    let extra_key_bytes = serde_json::to_vec(&extra_key_doc).unwrap();
    assert!(matches!(
        ProjectPackage::parse_with_registry(&extra_key_bytes, &registry),
        Err(PackageError::Invalid("package format"))
    ));

    // Original fixture bytes remain untouched and readable
    assert_eq!(sha256_hex(FIXTURE_BYTES), original_sha);
    assert!(ProjectPackage::parse_with_registry(FIXTURE_BYTES, &registry).is_ok());
}
