//! Spectral resynthesis device pilot (`#64`): Spectral Chime Resynth
//! (`arts.shamanic.manifold.spectral-resynth`).
//!
//! Exercises Manifold's off-audio temporal spectral analysis + additive
//! resynthesis pipeline (`main-voice-bank` in Additive Self-Resynthesis mode)
//! built from a 100% original generated 220 Hz harmonic-chime stereo source:
//! 1. Off-audio labeled preparation stages, wall-clock preparation cost, exact
//!    `ResourceLedger` accounting (`decoded_resources_bytes = 131,072 B`), and
//!    pre-activation budget refusal.
//! 2. Pitched resynthesis tuning accuracy (`A3 220 Hz`, `A4 440 Hz`, `E5 659.25 Hz`
//!    verified by DFT peak within `< 20 cents`), crisp transient onset with zero
//!    pre-ringing, `latency_samples() == 0`, automated `#69` DSP validation, and
//!    bit-exact PCM SHA-256 parity across live 128-frame, fresh offline 128-frame,
//!    reset, and cold save/reopen (plus measured irregular-block temporal delta).
//! 3. Fail-closed refusal of missing-source and non-finite PCM spectral packages
//!    before activation.

use std::sync::Arc;
use std::time::Instant;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::packs::register_official_packs;
use manifold_native::resource_budget::{
    ResourceBudgetError, ResourceCategory, ResourceLedger, ResourceLimits,
};
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::native_host::NativeScriptAudio;
use manifold_project_js::package::{PackageError, ProjectPackage};
use manifold_project_js::validation::{DspValidationConfig, validate_device_package};
use serde_json::Value;

const SPECTRAL_BYTES: &[u8] = include_bytes!("fixtures/spectral-resynth.manifold.json");
const MISSING_SOURCE_BYTES: &[u8] =
    include_bytes!("fixtures/spectral-resynth-missing-source-refusal.manifold.json");

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;
const EXPECTED_SOURCE_BYTES: usize = 16_384 * 2 * std::mem::size_of::<f32>();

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

fn render_partitioned(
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

/// High-resolution DFT magnitude scan around `expected_hz` on a Hann-windowed mono slice.
fn estimate_fundamental_hz(mono: &[f32], sample_rate: f64, min_hz: f64, max_hz: f64) -> f64 {
    let n = mono.len();
    let mut best_hz = min_hz;
    let mut best_mag = -1.0f64;
    let mut hz = min_hz;
    // Coarse 1 Hz sweep
    while hz <= max_hz {
        let w = std::f64::consts::TAU * hz / sample_rate;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &s) in mono.iter().enumerate() {
            let win = 0.5 * (1.0 - (std::f64::consts::TAU * i as f64 / n as f64).cos());
            let v = s as f64 * win;
            re += v * (w * i as f64).cos();
            im -= v * (w * i as f64).sin();
        }
        let mag = re * re + im * im;
        if mag > best_mag {
            best_mag = mag;
            best_hz = hz;
        }
        hz += 1.0;
    }
    // Fine 0.05 Hz refinement around coarse peak
    let fine_start = (best_hz - 1.5).max(min_hz);
    let fine_end = (best_hz + 1.5).min(max_hz);
    let mut f = fine_start;
    while f <= fine_end {
        let w = std::f64::consts::TAU * f / sample_rate;
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &s) in mono.iter().enumerate() {
            let win = 0.5 * (1.0 - (std::f64::consts::TAU * i as f64 / n as f64).cos());
            let v = s as f64 * win;
            re += v * (w * i as f64).cos();
            im -= v * (w * i as f64).sin();
        }
        let mag = re * re + im * im;
        if mag > best_mag {
            best_mag = mag;
            best_hz = f;
        }
        f += 0.05;
    }
    best_hz
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrepStage {
    ParseAndVerifyEnvelope,
    AnalyzeTemporalPartialsAndCompile,
    AdmitResourceBudget,
    ReadyForAudio,
}

#[test]
fn off_thread_analysis_progress_budget_and_preparation_cost() {
    let registry = full_registry();
    let mut progress_log: Vec<(PrepStage, f64)> = Vec::new();

    // Stage 1: Parse & verify envelope + embedded generated PCM (zero JS / zero RT work).
    let t0 = Instant::now();
    let pkg = ProjectPackage::parse_with_registry(SPECTRAL_BYTES, &registry)
        .expect("parse spectral resynth package");
    progress_log.push((
        PrepStage::ParseAndVerifyEnvelope,
        t0.elapsed().as_secs_f64() * 1000.0,
    ));

    // Stage 2: Off-audio temporal spectral analysis (`analyze_temporal_stereo` 128 frames)
    //          + graph compilation + resource upload.
    let t1 = Instant::now();
    let (_ctrl, audio) = pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare spectral resynth off-audio");
    let analysis_and_compile_ms = t1.elapsed().as_secs_f64() * 1000.0;
    progress_log.push((
        PrepStage::AnalyzeTemporalPartialsAndCompile,
        analysis_and_compile_ms,
    ));

    // Stage 3: Account real decoded PCM + graph + voice bank budget in ResourceLedger.
    let t2 = Instant::now();
    let charge = audio.resource_charge(8, 8 * 64 * 1024, 512 * 1024);
    assert_eq!(
        charge.decoded_resources_bytes, EXPECTED_SOURCE_BYTES,
        "decoded generated stereo source must be accounted to the exact byte"
    );

    // Tight decoded-asset ceiling refuses BEFORE activation.
    let mut tight_ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(8 * 1024 * 1024)
            .max_decoded_resources_bytes(EXPECTED_SOURCE_BYTES - 1),
        ResourceLimits::with_total_bytes(16 * 1024 * 1024),
    );
    assert!(matches!(
        tight_ledger.admit(1, charge),
        Err(ResourceBudgetError::PerInstanceLimitExceeded {
            instance_id: 1,
            category: ResourceCategory::DecodedResourcesBytes,
            requested,
            limit,
        }) if requested == EXPECTED_SOURCE_BYTES && limit == EXPECTED_SOURCE_BYTES - 1
    ));

    // Adequate host budget admits cleanly.
    let mut ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(4 * 1024 * 1024)
            .max_decoded_resources_bytes(256 * 1024)
            .max_voices(16),
        ResourceLimits::with_total_bytes(16 * 1024 * 1024),
    );
    ledger.admit(1, charge).expect("admit spectral resynth");
    progress_log.push((
        PrepStage::AdmitResourceBudget,
        t2.elapsed().as_secs_f64() * 1000.0,
    ));
    progress_log.push((
        PrepStage::ReadyForAudio,
        t0.elapsed().as_secs_f64() * 1000.0,
    ));

    assert_eq!(
        progress_log.iter().map(|(s, _)| *s).collect::<Vec<_>>(),
        vec![
            PrepStage::ParseAndVerifyEnvelope,
            PrepStage::AnalyzeTemporalPartialsAndCompile,
            PrepStage::AdmitResourceBudget,
            PrepStage::ReadyForAudio,
        ]
    );
    assert_eq!(
        audio.latency_samples(),
        0,
        "additive temporal resynthesis introduces zero STFT framing latency"
    );

    println!(
        "[#64] off-thread prep PASS | decoded_bytes={}B | total_charge={}B | analyze+compile={analysis_and_compile_ms:.2}ms | latency=0",
        charge.decoded_resources_bytes,
        charge.checked_total_bytes().unwrap(),
    );
}

#[test]
fn tuning_transients_latency_validation_and_offline_parity() {
    let registry = full_registry();

    // 1. Automated #69 DSP validation (silence floor, finite, extreme min/max,
    //    presets, reset determinism, offline parity, resource admission).
    let report =
        validate_device_package(SPECTRAL_BYTES, &registry, &DspValidationConfig::default())
            .expect("Spectral Chime Resynth must pass #69 automated DSP validation");
    assert_eq!(report.latency_samples, 0);
    assert_eq!(report.native_pcm_sha256, report.repeat_pcm_sha256);
    assert_eq!(report.native_pcm_sha256, report.offline_pcm_sha256);

    let pkg = ProjectPackage::parse_with_registry(SPECTRAL_BYTES, &registry).expect("parse");

    // 2. Tuning accuracy across 3 pitched MIDI notes (A3 220 Hz, A4 440 Hz, E5 659.255 Hz).
    let mut tuning_summary = Vec::new();
    for &(label, note, expected_hz) in &[
        ("A3", 57u8, 220.0f64),
        ("A4", 69u8, 440.0f64),
        ("E5", 76u8, 659.255_113_8f64),
    ] {
        let (ctrl, mut audio) = pkg
            .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
            .expect("prepare");
        let midi = midi_input_node_id(ctrl.current_project());
        let pcm = render_partitioned(
            &mut audio,
            midi,
            &[(
                0,
                EventKind::NoteOn {
                    channel: 0,
                    note,
                    velocity: 110,
                },
            )],
            12_288,
            &[BLOCK_FRAMES],
        );
        // Analyze steady 8192-sample window starting at 40 ms (frame 2048).
        let mono: Vec<f32> = pcm[2048 * 2..10_240 * 2]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|lr| 0.5 * (lr[0] + lr[1]))
            .collect();
        let measured_hz = estimate_fundamental_hz(
            &mono,
            f64::from(SAMPLE_RATE),
            expected_hz * 0.85,
            expected_hz * 1.15,
        );
        let cents_err = (1200.0 * (measured_hz / expected_hz).log2()).abs();
        assert!(
            cents_err < 20.0,
            "{label} tuning error too large: expected {expected_hz:.2} Hz, got {measured_hz:.2} Hz ({cents_err:.2} cents)"
        );
        tuning_summary.push(format!("{label}={measured_hz:.2}Hz({cents_err:.1}c)"));
    }

    // 3. Transient response: note triggered at offset 64 must have exact zero pre-ringing
    //    on frames 0..64 and reach strong onset energy within 15 ms (720 frames).
    let (ctrl, mut audio) = pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare transient");
    let midi = midi_input_node_id(ctrl.current_project());
    let onset_frame = 64usize;
    let phrase = [
        (
            onset_frame,
            EventKind::NoteOn {
                channel: 0,
                note: 69,
                velocity: 118,
            },
        ),
        (
            9_600,
            EventKind::NoteOff {
                channel: 0,
                note: 69,
            },
        ),
    ];
    let live_pcm = render_partitioned(&mut audio, midi, &phrase, 16_384, &[BLOCK_FRAMES]);
    assert!(
        peak(&live_pcm[..onset_frame * 2]) == 0.0,
        "zero pre-ringing allowed before NoteOn offset"
    );
    let attack_15ms_rms = rms(&live_pcm[onset_frame * 2..(onset_frame + 720) * 2]);
    let sustain_rms = rms(&live_pcm[4_800 * 2..8_800 * 2]);
    assert!(
        attack_15ms_rms > 0.02,
        "crisp attack onset required within 15 ms, got rms={attack_15ms_rms}"
    );
    assert!(
        sustain_rms > 0.01,
        "sustained resynthesis body must remain audible, got rms={sustain_rms}"
    );

    // 4. Reproducibility & offline parity:
    //    - Bit-exact PCM SHA-256 across live 128-frame render, reset_processing(),
    //      fresh offline 128-frame bounce, and cold save_with_state() + reopen.
    //    - Quantified irregular-block ([17, 64, 113, 29, 128]) temporal interpolation
    //      fidelity (MainVoiceBank updates temporal frame targets at block boundaries,
    //      so irregular partitions stay closely matched without claiming bit-exact
    //      partition invariance).
    audio.reset_processing();
    let reset_pcm = render_partitioned(&mut audio, midi, &phrase, 16_384, &[BLOCK_FRAMES]);

    let (_ctrl_off128, mut audio_off128) = pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare fixed-block offline");
    let offline_128_pcm =
        render_partitioned(&mut audio_off128, midi, &phrase, 16_384, &[BLOCK_FRAMES]);

    let (_ctrl_off_irreg, mut audio_off_irreg) = pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare irregular-block offline");
    let offline_irreg_pcm = render_partitioned(
        &mut audio_off_irreg,
        midi,
        &phrase,
        16_384,
        &[17, 64, 113, 29, 128],
    );

    let saved_state = audio.stop_and_snapshot().expect("stop_and_snapshot");
    let saved_pkg_bytes = pkg.save_with_state(&saved_state).expect("save_with_state");
    let reopened_pkg = ProjectPackage::parse_with_registry(&saved_pkg_bytes, &registry)
        .expect("reopen saved spectral package");
    let (_ctrl_re, mut audio_re) = reopened_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("re-prepare spectral");
    let reopened_pcm = render_partitioned(&mut audio_re, midi, &phrase, 16_384, &[BLOCK_FRAMES]);

    let h_live = pcm_sha256(&live_pcm);
    let h_reset = pcm_sha256(&reset_pcm);
    let h_off128 = pcm_sha256(&offline_128_pcm);
    let h_reopen = pcm_sha256(&reopened_pcm);
    assert_eq!(
        h_live, h_reset,
        "reset_processing must match live bit-for-bit"
    );
    assert_eq!(
        h_live, h_off128,
        "fresh 128-frame offline bounce must match live bit-for-bit"
    );
    assert_eq!(
        h_live, h_reopen,
        "cold save/reopen must match live bit-for-bit"
    );

    let irreg_rms_diff = (rms(&live_pcm) - rms(&offline_irreg_pcm)).abs();
    let irreg_max_diff = live_pcm
        .iter()
        .zip(&offline_irreg_pcm)
        .fold(0.0f32, |acc, (&a, &b)| acc.max((a - b).abs()));
    assert!(
        irreg_rms_diff < 5e-3 && irreg_max_diff < 0.05,
        "irregular-block bounce must stay tightly aligned (rms_diff={irreg_rms_diff:.6}, max_diff={irreg_max_diff:.6})"
    );

    println!(
        "[#64] PASS: tuning=[{}] | attack15ms_rms={attack_15ms_rms:.4} | sustain_rms={sustain_rms:.4} | parity_sha256={h_live} | irreg_rms_diff={irreg_rms_diff:.6} | irreg_max_diff={irreg_max_diff:.6}",
        tuning_summary.join(", ")
    );
}

#[test]
fn refuse_missing_or_corrupt_spectral_source_before_activation() {
    let registry = full_registry();

    // 1. Versioned failure fixture: temporal entry with missing source asset fails closed.
    let err = ProjectPackage::parse_with_registry(MISSING_SOURCE_BYTES, &registry)
        .expect_err("temporal recipe without source asset must be refused before activation");
    assert!(
        matches!(err, PackageError::Project(ref msg) if msg.contains("temporal node")),
        "expected temporal node refusal, got {err:?}"
    );

    // 2. Corrupt non-finite (NaN) sample inside embedded PCM source fails closed on parse.
    let mut doc: Value = serde_json::from_slice(SPECTRAL_BYTES).expect("valid fixture json");
    let mut bad_samples = vec![0.0f32; 16_384 * 2];
    bad_samples[128] = f32::NAN;
    let bad_bytes: Vec<u8> = bad_samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    doc["state"]["assets"][0]["pcmF32Base64"] = Value::String(STANDARD.encode(bad_bytes));
    let raw = serde_json::to_vec(&doc).expect("serialize");
    let nan_err = ProjectPackage::parse_with_registry(&raw, &registry)
        .expect_err("non-finite PCM sample in spectral source must fail closed");
    assert!(
        matches!(nan_err, PackageError::Project(_)),
        "expected PackageError::Project on NaN PCM, got {nan_err:?}"
    );
}

fn diff_stats(a: &[f32], b: &[f32]) -> (f32, usize, &'static str, f64) {
    assert_eq!(a.len(), b.len());
    let mut max_diff = 0.0f32;
    let mut peak_idx = 0usize;
    let mut sq_sum = 0.0f64;
    for (idx, (&x, &y)) in a.iter().zip(b).enumerate() {
        let d = (x - y).abs();
        sq_sum += f64::from(d) * f64::from(d);
        if d > max_diff {
            max_diff = d;
            peak_idx = idx;
        }
    }
    let rms_err = (sq_sum / a.len().max(1) as f64).sqrt();
    let frame = peak_idx / 2;
    let ch = if peak_idx.is_multiple_of(2) { "L" } else { "R" };
    (max_diff, frame, ch, rms_err)
}

#[test]
fn diagnose_irregular_partition_peak_delta_against_musical_offsets() {
    let registry = full_registry();
    let pkg = ProjectPackage::parse_with_registry(SPECTRAL_BYTES, &registry).expect("parse");

    let render_with_phrase = |phrase: &[(usize, EventKind)], partition: &[usize]| -> Vec<f32> {
        let (ctrl, mut audio) = pkg
            .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
            .expect("prepare");
        let midi = midi_input_node_id(ctrl.current_project());
        render_partitioned(&mut audio, midi, phrase, 16_384, partition)
    };

    // 1. Reproduce canonical phrase (`NoteOn @ 64`, `NoteOff @ 9600`) across [128],
    //    irregular [17, 64, 113, 29, 128], [64], [32], and sample-accurate [1].
    let canonical_phrase = [
        (
            64usize,
            EventKind::NoteOn {
                channel: 0,
                note: 69,
                velocity: 118,
            },
        ),
        (
            9_600usize,
            EventKind::NoteOff {
                channel: 0,
                note: 69,
            },
        ),
    ];
    let p_128 = render_with_phrase(&canonical_phrase, &[128]);
    let p_irreg = render_with_phrase(&canonical_phrase, &[17, 64, 113, 29, 128]);
    let p_64 = render_with_phrase(&canonical_phrase, &[64]);
    let p_32 = render_with_phrase(&canonical_phrase, &[32]);
    let p_1 = render_with_phrase(&canonical_phrase, &[1]);

    // Verify sample-accurate onset boundary under ALL partitions: exact zero before frame 64,
    // first non-zero sample at the exact same onset frame across [128], [17,64,113,29,128], and [1].
    let first_nonzero_frame = |buf: &[f32]| -> usize {
        buf.as_chunks::<2>()
            .0
            .iter()
            .position(|lr| lr[0] != 0.0 || lr[1] != 0.0)
            .expect("must produce non-zero audio")
    };
    let onset_128 = first_nonzero_frame(&p_128);
    let onset_irreg = first_nonzero_frame(&p_irreg);
    let onset_1 = first_nonzero_frame(&p_1);
    assert!(
        onset_128 >= 64 && onset_irreg == onset_128 && onset_1 == onset_128,
        "event onset frame must be sample-accurate across all partitions (128={onset_128}, irreg={onset_irreg}, 1={onset_1})"
    );

    let (max_128_irreg, frame_128_irreg, ch_128_irreg, rms_128_irreg) =
        diff_stats(&p_128, &p_irreg);
    let (max_128_1, frame_128_1, ch_128_1, rms_128_1) = diff_stats(&p_128, &p_1);
    let (max_64_1, frame_64_1, ch_64_1, rms_64_1) = diff_stats(&p_64, &p_1);
    let (max_32_1, frame_32_1, ch_32_1, rms_32_1) = diff_stats(&p_32, &p_1);
    let (max_irreg_1, frame_irreg_1, ch_irreg_1, rms_irreg_1) = diff_stats(&p_irreg, &p_1);

    // 2. Compare fixed musical offsets: block-aligned (0, 128, 256) vs mid-block (64, 91).
    let mut offset_lines = Vec::new();
    for &(label, onset, note_off) in &[
        ("aligned_0", 0usize, 9_600usize),
        ("aligned_128", 128, 9_600),
        ("aligned_256", 256, 9_600),
        ("mid_64", 64, 9_600),
        ("odd_91", 91, 9_643),
    ] {
        let ph = [
            (
                onset,
                EventKind::NoteOn {
                    channel: 0,
                    note: 69,
                    velocity: 118,
                },
            ),
            (
                note_off,
                EventKind::NoteOff {
                    channel: 0,
                    note: 69,
                },
            ),
        ];
        let a128 = render_with_phrase(&ph, &[128]);
        let airreg = render_with_phrase(&ph, &[17, 64, 113, 29, 128]);
        assert_eq!(
            first_nonzero_frame(&a128),
            first_nonzero_frame(&airreg),
            "{label}: onset sample must match between [128] and irregular partition"
        );
        let (mx, fr, ch, re) = diff_stats(&a128, &airreg);
        assert!(
            mx < 0.03 && re < 0.005,
            "{label}: unexpected partition drift (max={mx:.6}@f{fr}({ch}), rms={re:.6})"
        );
        offset_lines.push(format!("{label}:max={mx:.6}@f{fr}({ch}),rms={re:.6}"));
    }

    // Monotonic convergence toward sample-accurate `[1]` as block size shrinks.
    assert!(
        rms_32_1 < rms_64_1 && rms_64_1 < rms_128_1 && max_32_1 < max_128_1,
        "temporal block-boundary error must shrink monotonically toward [1] (rms: 32={rms_32_1:.6}, 64={rms_64_1:.6}, 128={rms_128_1:.6})"
    );

    // 3. Root-cause isolation: freeze `state.temporal[0].speed = 0.0` (eliminating per-block
    //    `load_partials(target)` frame scanning) and re-compare [128] vs [17,64,113,29,128].
    let mut frozen_doc: Value = serde_json::from_slice(SPECTRAL_BYTES).expect("valid fixture json");
    let temporal = frozen_doc["state"]["temporal"]
        .as_array_mut()
        .expect("temporal array");
    assert!(!temporal.is_empty(), "fixture must carry temporal entry");
    temporal[0]["speed"] = serde_json::json!(0.0);
    let frozen_bytes = serde_json::to_vec(&frozen_doc).unwrap();
    let frozen_pkg =
        ProjectPackage::parse_with_registry(&frozen_bytes, &registry).expect("parse frozen");
    let render_frozen = |partition: &[usize]| -> Vec<f32> {
        let (ctrl, mut audio) = frozen_pkg
            .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
            .expect("prepare frozen");
        let midi = midi_input_node_id(ctrl.current_project());
        render_partitioned(&mut audio, midi, &canonical_phrase, 16_384, partition)
    };
    let frozen_128 = render_frozen(&[128]);
    let frozen_irreg = render_frozen(&[17, 64, 113, 29, 128]);
    assert!(
        rms(&frozen_128) > 0.01,
        "frozen temporalSpeed=0 control must render audible PCM, got rms={}",
        rms(&frozen_128)
    );
    let (frozen_max, frozen_fr, frozen_ch, frozen_rms) = diff_stats(&frozen_128, &frozen_irreg);
    let frozen_sha_match = pcm_sha256(&frozen_128) == pcm_sha256(&frozen_irreg);
    assert_eq!(
        frozen_max, 0.0,
        "with temporalSpeed=0, [128] and irregular partitions must be bit-exact (got max={frozen_max})"
    );
    assert!(
        frozen_sha_match,
        "with temporalSpeed=0, PCM SHA-256 must be partition-invariant"
    );

    println!(
        "[#64-DIAG] onset_frame={onset_128} (exact across 128/irreg/1) | 128_vs_irreg: max={max_128_irreg:.6}@f{frame_128_irreg}({ch_128_irreg}, {:.2}ms), rms={rms_128_irreg:.6}",
        frame_128_irreg as f64 * 1000.0 / f64::from(SAMPLE_RATE),
    );
    println!(
        "[#64-DIAG] vs [1] ref: [128]={max_128_1:.6}@f{frame_128_1}({ch_128_1}) rms={rms_128_1:.6} | [64]={max_64_1:.6}@f{frame_64_1}({ch_64_1}) rms={rms_64_1:.6} | [32]={max_32_1:.6}@f{frame_32_1}({ch_32_1}) rms={rms_32_1:.6} | [irreg]={max_irreg_1:.6}@f{frame_irreg_1}({ch_irreg_1}) rms={rms_irreg_1:.6}"
    );
    println!("[#64-DIAG] musical offsets: {}", offset_lines.join(" | "));
    println!(
        "[#64-DIAG] frozen temporalSpeed=0 control (128_vs_irreg): max={frozen_max:.6}@f{frozen_fr}({frozen_ch}), rms={frozen_rms:.6}, sha_match={frozen_sha_match}, audible_rms={:.4}",
        rms(&frozen_128)
    );
}
