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

fn render_midi_partitioned(
    audio: &mut NativeScriptAudio,
    midi_node: u64,
    events: &[(usize, EventKind)],
    total_frames: usize,
    partition: &[usize],
) -> Vec<f32> {
    let max_chunk = partition.iter().copied().max().unwrap_or(BLOCK_FRAMES);
    let mut out = Vec::with_capacity(total_frames * 2);
    let mut out_planar = vec![0.0f32; max_chunk * 2];
    let mut block_events = Vec::new();
    let mut frame = 0usize;
    let mut p_idx = 0usize;
    while frame < total_frames {
        let chunk = partition[p_idx % partition.len()].min(total_frames - frame);
        p_idx += 1;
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
            .process_io_planar(&[], &mut out_planar, max_chunk, chunk, &block_events)
            .expect("process_io_planar");
        for i in 0..chunk {
            out.push(out_planar[i]);
            out.push(out_planar[max_chunk + i]);
        }
        frame += chunk;
    }
    out
}

#[test]
fn glass_viola_sustain_across_irregular_partitions_and_note_off_tail() {
    let registry = full_registry();
    let pkg = ProjectPackage::parse_with_registry(GLASS_VIOLA_BYTES, &registry).expect("parse");

    let onset_frame = 37usize;
    let release_frame = 24_037usize;
    let total_frames = 96_037usize; // 500 ms held sustain + 1.5 s release tail at 48 kHz
    let phrase = [
        (
            onset_frame,
            EventKind::NoteOn {
                channel: 0,
                note: 62,
                velocity: 112,
            },
        ),
        (
            release_frame,
            EventKind::NoteOff {
                channel: 0,
                note: 62,
            },
        ),
    ];

    let render_part = |partition: &[usize]| -> Vec<f32> {
        let (ctrl, mut audio) = pkg
            .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
            .expect("prepare");
        let midi = midi_input_node_id(ctrl.current_project());
        render_midi_partitioned(&mut audio, midi, &phrase, total_frames, partition)
    };

    let fixed_128 = render_part(&[128]);
    let irreg_a = render_part(&[19, 64, 113, 29, 128, 7]);
    let irreg_b = render_part(&[31, 97, 53, 128]);

    // 1. Zero pre-ringing before the mid-block NoteOn across every partition.
    for (name, buf) in [
        ("fixed_128", &fixed_128),
        ("irreg_a", &irreg_a),
        ("irreg_b", &irreg_b),
    ] {
        assert_eq!(
            peak(&buf[..onset_frame * 2]),
            0.0,
            "{name}: zero pre-ringing required before onset frame {onset_frame}"
        );
    }

    // 2. Held sustain stability and bounded amplitude.
    let sustain_early = rms(&fixed_128[4_000 * 2..12_000 * 2]);
    let sustain_late = rms(&fixed_128[16_000 * 2..24_000 * 2]);
    let overall_peak = peak(&fixed_128);
    assert!(
        sustain_early > 1e-2 && sustain_late > 1e-2,
        "held bow must sustain audibly (early={sustain_early:.6}, late={sustain_late:.6})"
    );
    assert!(
        overall_peak.is_finite() && overall_peak < 2.0,
        "sustained waveguide output must remain bounded, got peak={overall_peak}"
    );

    // 3. Monotonic note-off tail decay to silence (zero hanging bow excitation).
    let tail_early = rms(&fixed_128[26_000 * 2..36_000 * 2]);
    let tail_mid = rms(&fixed_128[48_000 * 2..60_000 * 2]);
    let tail_end = rms(&fixed_128[80_000 * 2..total_frames * 2]);
    assert!(
        tail_early > tail_mid && tail_mid > tail_end,
        "note-off tail must decay monotonically (early={tail_early:.6}, mid={tail_mid:.6}, end={tail_end:.6})"
    );
    assert!(
        tail_end < 1e-3,
        "note-off tail must settle cleanly after 1.5 s release, got tail_end={tail_end:.6}"
    );

    // 4. Exact partition invariance across [128], [19,64,113,29,128,7], and [31,97,53,128].
    let max_diff = |a: &[f32], b: &[f32]| -> f32 {
        a.iter()
            .zip(b)
            .fold(0.0f32, |acc, (&x, &y)| acc.max((x - y).abs()))
    };
    let diff_a = max_diff(&fixed_128, &irreg_a);
    let diff_b = max_diff(&fixed_128, &irreg_b);
    let h_128 = pcm_sha256(&fixed_128);
    let h_a = pcm_sha256(&irreg_a);
    let h_b = pcm_sha256(&irreg_b);

    println!(
        "[#63-SUSTAIN] sustain_early={sustain_early:.4} sustain_late={sustain_late:.4} peak={overall_peak:.4} | tail_early={tail_early:.5} tail_mid={tail_mid:.6} tail_end={tail_end:.7} | diff_a={diff_a:.6} diff_b={diff_b:.6} | sha_128={h_128} sha_a_match={} sha_b_match={}",
        h_128 == h_a,
        h_128 == h_b
    );

    assert_eq!(
        h_128, h_a,
        "Glass Viola sustain + note-off tail must be bit-exact across [19,64,113,29,128,7] (max_diff={diff_a})"
    );
    assert_eq!(
        h_128, h_b,
        "Glass Viola sustain + note-off tail must be bit-exact across [31,97,53,128] (max_diff={diff_b})"
    );
}
