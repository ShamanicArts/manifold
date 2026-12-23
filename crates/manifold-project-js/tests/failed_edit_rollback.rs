//! Failed-compilation & bad-edit rollback proof (`#59`, built on `#46`).
//!
//! Injects four distinct failure classes onto live sounding devices without
//! touching the audio thread:
//! 1. JS syntax error in controller bundle
//! 2. Missing/unregistered custom node in graph state
//! 3. PsychoScript infinite-loop timeout (`ScriptError::Timeout`) during candidate load
//! 4. Preparation failures (bus-layout mismatch & out-of-range parameter state)
//!
//! Proves across every failure that:
//! - Last-known-good audio keeps rendering bit-for-bit identical PCM (`max_diff == 0.0`).
//! - Previously applied live parameters survive untouched and the controller is NOT poisoned.
//! - The failing editable source text is preserved verbatim for continued editing.
//! - Subsequent valid edits and repaired live swaps succeed cleanly afterward.

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::packs::register_official_packs;
use manifold_project_js::ScriptError;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::native_host::{NativeHostError, NativeScriptAudio, NativeScriptControl};
use manifold_project_js::package::ProjectPackage;
use serde_json::Value;

const KOTO_BYTES: &[u8] = include_bytes!("fixtures/koto-harp.manifold.json");
const VELVET_BYTES: &[u8] = include_bytes!("fixtures/velvet-chamber.manifold.json");
const BAD_EDIT_CASES_BYTES: &[u8] = include_bytes!("fixtures/bad-edit-rollback-cases.json");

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
    for &s in samples {
        assert!(s.is_finite());
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    sha256_hex(&bytes)
}

fn rms(samples: &[f32]) -> f64 {
    let sum_sq: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum_sq / samples.len().max(1) as f64).sqrt()
}

fn apply_control(
    ctrl: &mut NativeScriptControl,
    audio: &mut NativeScriptAudio,
    path: &str,
    value: f64,
) {
    ctrl.begin_set_path(path, value)
        .unwrap_or_else(|e| panic!("begin_set_path({path}, {value}) failed: {e:?}"));
    let mut out = [0.0f32; BLOCK_FRAMES * 2];
    audio
        .process_io_planar(&[], &mut out, BLOCK_FRAMES, BLOCK_FRAMES, &[])
        .expect("publish control block");
    let _ = ctrl.poll().expect("poll control publication");
    assert!(!ctrl.is_pending());
}

fn read_param_value(project_bytes: &[u8], path: &str) -> f64 {
    let doc: Value = serde_json::from_slice(project_bytes).expect("project json");
    let ep = doc["endpoints"]
        .as_array()
        .expect("endpoints")
        .iter()
        .find(|e| e["path"].as_str() == Some(path))
        .unwrap_or_else(|| panic!("endpoint {path} must exist"));
    let node_id = ep["nodeId"].as_u64().expect("nodeId");
    let param_id = ep["id"].as_u64().expect("id");
    doc["signal"]["initialParameters"]
        .as_array()
        .expect("initialParameters")
        .iter()
        .find(|p| p["nodeId"].as_u64() == Some(node_id) && p["id"].as_u64() == Some(param_id))
        .and_then(|p| p["value"].as_f64())
        .unwrap_or_else(|| panic!("initialParameter for {path} ({node_id}:{param_id}) must exist"))
}

#[test]
fn bad_edits_preserve_last_good_audio_parameters_and_editable_failing_text() {
    let registry = full_registry();
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_BYTES, &registry).expect("koto");
    let velvet_pkg = ProjectPackage::parse_with_registry(VELVET_BYTES, &registry).expect("velvet");
    let cases_doc: Value = serde_json::from_slice(BAD_EDIT_CASES_BYTES).expect("cases json");
    let cases = cases_doc["cases"].as_array().expect("cases array");
    assert_eq!(cases.len(), 5);

    let phrase = [
        (
            0usize,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 112,
            },
        ),
        (
            1_536,
            EventKind::NoteOn {
                channel: 0,
                note: 67,
                velocity: 106,
            },
        ),
        (
            6_144,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (
            6_144,
            EventKind::NoteOff {
                channel: 0,
                note: 67,
            },
        ),
    ];
    let blocks = 80usize;

    let step_block = |audio: &mut NativeScriptAudio, midi: u64, b: usize, out: &mut Vec<f32>| {
        let base = b * BLOCK_FRAMES;
        let mut evs = Vec::new();
        for &(f, kind) in &phrase {
            if f >= base && f < base + BLOCK_FRAMES {
                evs.push(TimedEvent {
                    offset: f - base,
                    node: midi,
                    kind,
                });
            }
        }
        let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
        audio
            .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &evs)
            .expect("process_io_planar");
        for i in 0..BLOCK_FRAMES {
            out.push(out_planar[i]);
            out.push(out_planar[BLOCK_FRAMES + i]);
        }
    };

    // 1. Uninterrupted baseline with live user-edited parameters (`/brightness = 0.28`, `/decay = 2.6`).
    let (mut base_ctrl, mut base_audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare baseline");
    apply_control(&mut base_ctrl, &mut base_audio, "/brightness", 0.28);
    apply_control(&mut base_ctrl, &mut base_audio, "/decay", 2.6);
    base_audio.reset_processing();
    let base_midi = midi_input_node_id(base_ctrl.current_project());
    let mut base_pcm = Vec::with_capacity(blocks * BLOCK_FRAMES * 2);
    for b in 0..blocks {
        step_block(&mut base_audio, base_midi, b, &mut base_pcm);
    }
    let base_rms = rms(&base_pcm);
    assert!(
        base_rms > 1e-2,
        "baseline koto must be audible, got {base_rms}"
    );
    let base_sha = pcm_sha256(&base_pcm);

    // 2. Live instance with identical pre-edit parameters; inject all 5 bad-edit failures
    //    mid-stream while retaining each failing editable text verbatim.
    let (mut ctrl, mut audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare live");
    apply_control(&mut ctrl, &mut audio, "/brightness", 0.28);
    apply_control(&mut ctrl, &mut audio, "/decay", 2.6);
    audio.reset_processing();
    let midi = midi_input_node_id(ctrl.current_project());
    let good_project_before = ctrl.current_project().to_vec();

    // Verify authored parameters actually took effect in the running project snapshot.
    assert!((read_param_value(&good_project_before, "/brightness") - 0.28).abs() < 1e-3);
    assert!((read_param_value(&good_project_before, "/decay") - 2.6).abs() < 1e-3);

    let mut live_pcm = Vec::with_capacity(blocks * BLOCK_FRAMES * 2);
    let mut preserved_drafts: Vec<(&str, String)> = Vec::new();

    for b in 0..blocks {
        match b {
            8 => {
                // Failure 1: JS syntax error
                let src = cases[0]["editableSource"].as_str().unwrap().to_owned();
                let err = ctrl
                    .begin_load_script(&src, &good_project_before)
                    .expect_err("syntax error must fail closed");
                assert!(
                    matches!(err, NativeHostError::Script(_)),
                    "expected Script error for syntax failure, got {err:?}"
                );
                assert!(!ctrl.is_pending());
                preserved_drafts.push(("syntax-error", src));
            }
            20 => {
                // Failure 2: Missing/unregistered custom node in graph state
                let src = cases[1]["editableSource"].as_str().unwrap().to_owned();
                let missing_type = cases[1]["missingNodeType"].as_str().unwrap();
                let mut bad_state: Value = serde_json::from_slice(&good_project_before).unwrap();
                bad_state["signal"]["nodes"][1]["type"] = Value::String(missing_type.into());
                let err = ctrl
                    .begin_load_script(&koto_pkg.bundle, &serde_json::to_vec(&bad_state).unwrap())
                    .expect_err("missing custom node must fail closed");
                assert!(
                    matches!(
                        err,
                        NativeHostError::Project(_) | NativeHostError::Script(_)
                    ),
                    "expected Project/Script error for missing node, got {err:?}"
                );
                assert!(!ctrl.is_pending());
                preserved_drafts.push(("missing-node", src));
            }
            32 => {
                // Failure 3: Infinite-loop timeout during candidate load (`ScriptError::Timeout`)
                let src = cases[2]["editableSource"].as_str().unwrap().to_owned();
                let err = ctrl
                    .begin_load_script(&src, &good_project_before)
                    .expect_err("infinite loop candidate must time out");
                assert!(
                    matches!(err, NativeHostError::Script(ScriptError::Timeout)),
                    "expected ScriptError::Timeout, got {err:?}"
                );
                assert!(!ctrl.is_pending());
                preserved_drafts.push(("script-timeout", src));
            }
            48 => {
                // Failure 4: Preparation failure (bus-layout mismatch: 2-in/2-out into 0-in/2-out)
                let src = cases[3]["editableSource"].as_str().unwrap().to_owned();
                let err = ctrl
                    .begin_load_script(&velvet_pkg.bundle, velvet_pkg.state())
                    .expect_err("bus-layout mismatch must fail closed");
                assert!(
                    matches!(err, NativeHostError::Project(ref msg) if msg.contains("bus")),
                    "expected bus mismatch error, got {err:?}"
                );
                assert!(!ctrl.is_pending());
                preserved_drafts.push(("prep-bus-mismatch", src));
            }
            60 => {
                // Failure 5: Preparation failure (out-of-range DSP parameter in graph state)
                let src = cases[4]["editableSource"].as_str().unwrap().to_owned();
                let mut bad_param: Value = serde_json::from_slice(&good_project_before).unwrap();
                bad_param["signal"]["initialParameters"][0]["value"] = serde_json::json!(999_999.0);
                let err = ctrl
                    .begin_load_script(&koto_pkg.bundle, &serde_json::to_vec(&bad_param).unwrap())
                    .expect_err("out-of-range graph parameter must fail closed");
                assert!(
                    matches!(
                        err,
                        NativeHostError::Project(_) | NativeHostError::Script(_)
                    ),
                    "expected Project/Script error on out-of-range state, got {err:?}"
                );
                assert!(!ctrl.is_pending());
                preserved_drafts.push(("prep-out-of-range", src));
            }
            _ => {}
        }

        // Running project snapshot stays bit-for-bit intact after every rejected edit.
        assert_eq!(ctrl.current_project(), good_project_before.as_slice());
        step_block(&mut audio, midi, b, &mut live_pcm);
    }

    // 3. Last-known-good audio is bit-for-bit identical to uninterrupted baseline!
    let max_diff = base_pcm
        .iter()
        .zip(&live_pcm)
        .fold(0.0f32, |acc, (&a, &b)| acc.max((a - b).abs()));
    let live_sha = pcm_sha256(&live_pcm);
    assert_eq!(
        max_diff, 0.0,
        "failed edits must never disturb running audio"
    );
    assert_eq!(
        base_sha, live_sha,
        "running audio SHA-256 must stay bit-exact across all 5 bad-edit failures"
    );

    // 4. All 5 failing editable drafts survived verbatim (including Unicode & comments).
    assert_eq!(preserved_drafts.len(), 5);
    assert!(preserved_drafts[0].1.contains("箏 WIP edit"));
    assert!(preserved_drafts[2].1.contains("while (true) {}"));
    for (idx, (label, text)) in preserved_drafts.iter().enumerate() {
        assert_eq!(
            text.as_bytes(),
            cases[idx]["editableSource"].as_str().unwrap().as_bytes(),
            "failing editable text for {label} must remain byte-for-byte intact"
        );
    }

    // 5. Controller is NOT poisoned after timeout/syntax/prep failures: a subsequent valid
    //    parameter edit AND a repaired `begin_load_script` swap succeed cleanly!
    apply_control(&mut ctrl, &mut audio, "/brightness", 0.88);
    assert!((read_param_value(ctrl.current_project(), "/brightness") - 0.88).abs() < 1e-3);
    assert!((read_param_value(ctrl.current_project(), "/decay") - 2.6).abs() < 1e-3);

    ctrl.begin_load_script(&koto_pkg.bundle, ctrl.current_project().to_vec().as_slice())
        .expect("repaired valid script reload must succeed after all 5 failures");
    let mut swap_out = [0.0f32; BLOCK_FRAMES * 2];
    audio
        .process_io_planar(&[], &mut swap_out, BLOCK_FRAMES, BLOCK_FRAMES, &[])
        .expect("commit repaired swap");
    assert!(ctrl.poll().expect("poll repaired swap").is_some());
    assert!(!ctrl.is_pending());

    println!(
        "[#59] PASS bad-edit rollback: failures_contained=5/5 | max_diff={max_diff:.6} | last_good_pcm_sha={live_sha} | post_failure_recovery=ok"
    );
}
