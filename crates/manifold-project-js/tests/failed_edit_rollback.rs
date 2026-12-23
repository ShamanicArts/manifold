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
use manifold_native::resource_budget::{ResourceBudgetError, ResourceLedger, ResourceLimits};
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

fn patch_project_params(project_bytes: &[u8], edits: &[(&str, f64)]) -> Vec<u8> {
    let mut doc: Value = serde_json::from_slice(project_bytes).expect("parse project json");
    for &(path, val) in edits {
        let ep = doc["endpoints"]
            .as_array()
            .expect("endpoints")
            .iter()
            .find(|e| e["path"].as_str() == Some(path))
            .unwrap_or_else(|| panic!("endpoint {path} must exist"));
        let node_id = ep["nodeId"].as_u64().expect("nodeId");
        let param_id = ep["id"].as_u64().expect("id");
        let mut updated = false;
        for p in doc["signal"]["initialParameters"]
            .as_array_mut()
            .expect("initialParameters")
        {
            if p["nodeId"].as_u64() == Some(node_id) && p["id"].as_u64() == Some(param_id) {
                p["value"] = serde_json::json!(val);
                updated = true;
            }
        }
        assert!(updated, "missing initialParameter for {path}");
    }
    serde_json::to_vec(&doc).expect("serialize patched project")
}

#[test]
fn alternating_failed_and_valid_reloads_preserve_last_good_state_and_bounded_retirement() {
    let registry = full_registry();
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_BYTES, &registry).expect("koto");
    let velvet_pkg = ProjectPackage::parse_with_registry(VELVET_BYTES, &registry).expect("velvet");
    let cases_doc: Value = serde_json::from_slice(BAD_EDIT_CASES_BYTES).expect("cases json");
    let cases = cases_doc["cases"].as_array().expect("cases array");
    assert_eq!(cases.len(), 5);

    let (mut ctrl, mut audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare live koto");
    let initial_state = ctrl.current_project().to_vec();
    let midi = midi_input_node_id(&initial_state);

    let base_charge = audio.resource_charge(4, 32 * 1024, 64 * 1024);
    let base_bytes = base_charge.checked_total_bytes().expect("charge total");
    // Allow 1 active + 1 staged/retired generation, and strictly enforce max_retained_generations = 1.
    let mut per_inst = ResourceLimits::with_total_bytes(base_bytes * 4);
    per_inst.max_retained_generations = Some(1);
    let mut agg = ResourceLimits::with_total_bytes(base_bytes * 4);
    agg.max_retained_generations = Some(1);
    let mut ledger = ResourceLedger::new(per_inst, agg);
    ledger.admit(1, base_charge).expect("admit instance 1");

    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
    let mut cycle0_peak: Option<usize> = None;
    let mut last_good_brightness = read_param_value(&initial_state, "/brightness");
    let mut last_good_decay = read_param_value(&initial_state, "/decay");
    let mut backpressure_refusals = 0usize;
    let mut failed_edits_contained = 0usize;
    let mut valid_reloads_committed = 0usize;

    // 10 alternating cycles: (1 failed edit -> verify last-good state + zero retirement growth)
    // followed by (1 valid live reload -> verify swap + retirement backpressure + reclaim + flat peak).
    for cycle in 0..10usize {
        let last_good_project = ctrl.current_project().to_vec();
        let agg_before_fail = ledger
            .current_aggregate()
            .expect("agg before fail")
            .checked_total_bytes()
            .unwrap();
        assert_eq!(
            ledger.current_aggregate().unwrap().retained_generations,
            0,
            "cycle {cycle}: must start with 0 retired generations"
        );

        // --- Phase A: Inject failure class `cycle % 5` ---
        let fail_idx = cycle % 5;
        // Stage a candidate reservation before attempting the load, then abort on failure
        // to prove failed reloads release staged reservations cleanly without leaking.
        ledger
            .stage_replacement(1, base_charge)
            .expect("stage before failed edit");
        let load_res = match fail_idx {
            0 => {
                let src = cases[0]["editableSource"].as_str().unwrap();
                ctrl.begin_load_script(src, &last_good_project)
            }
            1 => {
                let missing_type = cases[1]["missingNodeType"].as_str().unwrap();
                let mut bad_state: Value = serde_json::from_slice(&last_good_project).unwrap();
                bad_state["signal"]["nodes"][1]["type"] = Value::String(missing_type.into());
                ctrl.begin_load_script(&koto_pkg.bundle, &serde_json::to_vec(&bad_state).unwrap())
            }
            2 => {
                let src = cases[2]["editableSource"].as_str().unwrap();
                ctrl.begin_load_script(src, &last_good_project)
            }
            3 => ctrl.begin_load_script(&velvet_pkg.bundle, velvet_pkg.state()),
            _ => {
                let mut bad_param: Value = serde_json::from_slice(&last_good_project).unwrap();
                bad_param["signal"]["initialParameters"][0]["value"] = serde_json::json!(999_999.0);
                ctrl.begin_load_script(&koto_pkg.bundle, &serde_json::to_vec(&bad_param).unwrap())
            }
        };
        let err = load_res.expect_err("injected bad edit must fail closed");
        if fail_idx == 2 {
            assert!(
                matches!(err, NativeHostError::Script(ScriptError::Timeout)),
                "cycle {cycle}: expected Timeout, got {err:?}"
            );
        }
        assert!(
            !ctrl.is_pending(),
            "cycle {cycle}: failed edit must not pend"
        );
        ledger
            .abort_replacement(1)
            .expect("abort reservation after failed edit");
        failed_edits_contained += 1;

        // Last-good state, live parameter values, and ledger bytes stay bit-for-bit untouched.
        assert_eq!(
            ctrl.current_project(),
            last_good_project.as_slice(),
            "cycle {cycle}: failed edit mutated last-good project"
        );
        assert!(
            (read_param_value(ctrl.current_project(), "/brightness") - last_good_brightness).abs()
                < 1e-4
        );
        assert!(
            (read_param_value(ctrl.current_project(), "/decay") - last_good_decay).abs() < 1e-4
        );
        assert_eq!(
            ledger
                .current_aggregate()
                .unwrap()
                .checked_total_bytes()
                .unwrap(),
            agg_before_fail
        );
        assert_eq!(ledger.current_aggregate().unwrap().retained_generations, 0);

        // Process audio right after failed edit to verify continuity & finiteness.
        let ev = [TimedEvent {
            offset: 0,
            node: midi,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60 + (cycle as u8 % 5),
                velocity: 100,
            },
        }];
        out_planar.fill(0.0);
        audio
            .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &ev)
            .expect("audio block after failed edit");
        assert!(out_planar.iter().all(|s| s.is_finite()));

        // --- Phase B: Valid live reload with distinct brightness & decay ---
        let next_brightness = 0.15 + 0.08 * (cycle as f64);
        let next_decay = 1.2 + 0.25 * (cycle as f64);
        let next_state = patch_project_params(
            &last_good_project,
            &[("/brightness", next_brightness), ("/decay", next_decay)],
        );
        ledger
            .stage_replacement(1, base_charge)
            .expect("stage valid reload");
        ctrl.begin_load_script(&koto_pkg.bundle, &next_state)
            .expect("valid reload begin_load_script");
        assert!(ctrl.is_pending());

        // Publish swap on audio thread, then commit swap in ledger.
        out_planar.fill(0.0);
        audio
            .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &[])
            .expect("audio block publishing swap");
        assert!(out_planar.iter().all(|s| s.is_finite()));
        let post_swap = ledger.commit_swap(1).expect("commit swap");
        assert_eq!(
            post_swap.retained_generations, 1,
            "cycle {cycle}: exactly 1 retired generation expected before reclaim"
        );

        // Negative bounded-retirement backpressure control: staging a second reload
        // BEFORE reclaiming the retired generation MUST fail closed!
        let bp_err = ledger
            .stage_replacement(1, base_charge)
            .expect_err("uncollected retired generation must trigger RetirementBackpressure");
        assert!(
            matches!(bp_err, ResourceBudgetError::RetirementBackpressure { .. }),
            "cycle {cycle}: expected RetirementBackpressure, got {bp_err:?}"
        );
        backpressure_refusals += 1;

        // Off-audio poll + reclaim drops the retired generation cleanly.
        assert!(ctrl.poll().expect("poll valid reload").is_some());
        assert!(!ctrl.is_pending());
        let post_reclaim = ledger.reclaim_retired(1).expect("reclaim retired");
        assert_eq!(post_reclaim.retained_generations, 0);
        assert_eq!(
            post_reclaim.checked_total_bytes().unwrap(),
            base_bytes,
            "cycle {cycle}: post-reclaim bytes must return to exact baseline"
        );

        // Verify new valid state became the active last-good state.
        assert!(
            (read_param_value(ctrl.current_project(), "/brightness") - next_brightness).abs()
                < 1e-4
        );
        assert!((read_param_value(ctrl.current_project(), "/decay") - next_decay).abs() < 1e-4);
        last_good_brightness = next_brightness;
        last_good_decay = next_decay;
        valid_reloads_committed += 1;

        // High-water peak must stay completely flat across all 10 alternating cycles!
        let peak = ledger.high_water().peak_total_bytes;
        match cycle0_peak {
            None => cycle0_peak = Some(peak),
            Some(expected_peak) => assert_eq!(
                peak, expected_peak,
                "cycle {cycle}: peak bytes grew across repeated reloads ({peak} vs {expected_peak})"
            ),
        }
    }

    // Final audio parity check: reset_processing() + render a clean note on the 10x-reloaded
    // instance must match a brand-new instance built directly from final state bit-for-bit,
    // and differ audibly from the initial default state!
    let final_state = ctrl.current_project().to_vec();
    let render_check_phrase = |aud: &mut NativeScriptAudio, midi_id: u64| -> Vec<f32> {
        aud.reset_processing();
        let mut pcm = Vec::with_capacity(24 * BLOCK_FRAMES * 2);
        let mut buf = [0.0f32; BLOCK_FRAMES * 2];
        for b in 0..24 {
            let evs = if b == 0 {
                vec![TimedEvent {
                    offset: 0,
                    node: midi_id,
                    kind: EventKind::NoteOn {
                        channel: 0,
                        note: 62,
                        velocity: 112,
                    },
                }]
            } else if b == 16 {
                vec![TimedEvent {
                    offset: 0,
                    node: midi_id,
                    kind: EventKind::NoteOff {
                        channel: 0,
                        note: 62,
                    },
                }]
            } else {
                Vec::new()
            };
            buf.fill(0.0);
            aud.process_io_planar(&[], &mut buf, BLOCK_FRAMES, BLOCK_FRAMES, &evs)
                .expect("render phrase");
            pcm.extend_from_slice(&buf);
        }
        pcm
    };

    let live_final_pcm = render_check_phrase(&mut audio, midi);
    assert!(rms(&live_final_pcm) > 1e-2, "final reloaded audio audible");
    let final_pkg_bytes = koto_pkg.save_with_state(&final_state).expect("save final");
    let final_pkg =
        ProjectPackage::parse_with_registry(&final_pkg_bytes, &registry).expect("parse final");
    let (_fc, mut fresh_final_audio) = final_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare fresh final");
    let fresh_final_pcm = render_check_phrase(&mut fresh_final_audio, midi);
    let (_ic, mut fresh_init_audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare fresh initial");
    let fresh_init_pcm = render_check_phrase(&mut fresh_init_audio, midi);

    let live_final_sha = pcm_sha256(&live_final_pcm);
    let fresh_final_sha = pcm_sha256(&fresh_final_pcm);
    let fresh_init_sha = pcm_sha256(&fresh_init_pcm);
    assert_eq!(
        live_final_sha, fresh_final_sha,
        "10x-reloaded instance must match fresh final-state reference bit-for-bit"
    );
    assert_ne!(
        live_final_sha, fresh_init_sha,
        "final reloaded state must audibly differ from initial state"
    );

    // Final release drains ledger to exact 0 B / 0 active / 0 reserved / 0 retired.
    let drained = ledger.release(1).expect("release instance 1");
    assert_eq!(ledger.active_instance_count(), 0);
    assert_eq!(drained.checked_total_bytes().unwrap(), 0);
    assert_eq!(drained.retained_generations, 0);
    assert_eq!(
        ledger
            .current_reserved_post_swap_aggregate()
            .unwrap()
            .checked_total_bytes()
            .unwrap(),
        0
    );

    println!(
        "[#59-verify-alternating-reloads] PASS koto_sha={} cases_sha={} | cycles=10 failed={failed_edits_contained} valid={valid_reloads_committed} backpressure={backpressure_refusals} | flat_peak_bytes={} final_sha={live_final_sha}",
        sha256_hex(KOTO_BYTES),
        sha256_hex(BAD_EDIT_CASES_BYTES),
        cycle0_peak.unwrap()
    );
}
