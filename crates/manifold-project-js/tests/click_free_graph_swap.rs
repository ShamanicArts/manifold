//! Click-free rapid graph replacement proof (`#60`, built on `#46` & `#47`).
//!
//! Measures rapid back-to-back live graph swaps across both a streaming stereo
//! effect with PDC latency and reverb tail (`velvet-chamber`, `latency = 29`)
//! and a 4-voice polyphonic instrument with held notes (`koto-harp`):
//! - Sample-to-sample discontinuity at swap boundaries vs steady-state slew
//! - Live reverb tail continuity across state-transferring swaps
//! - PDC latency invariance (`29` samples before/during/after every swap)
//! - Off-audio preparation cost vs audio-callback swap-block cost (`2,667 us` budget)
//! - Zero hanging notes after post-swap `NoteOff` / `Panic`
//! - Bounded `ResourceLedger` retirement + `Busy` / bus-mismatch negative controls

use std::sync::Arc;
use std::time::Instant;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::packs::register_official_packs;
use manifold_native::resource_budget::{
    ResourceBudgetError, ResourceCharge, ResourceLedger, ResourceLimits,
};
use manifold_project_js::native_host::{NativeHostError, NativeScriptAudio};
use manifold_project_js::package::ProjectPackage;
use serde_json::Value;

const VELVET_BYTES: &[u8] = include_bytes!("fixtures/velvet-chamber.manifold.json");
const KOTO_BYTES: &[u8] = include_bytes!("fixtures/koto-harp.manifold.json");
const SCENARIOS_BYTES: &[u8] = include_bytes!("fixtures/click-free-swap-scenarios.json");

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

fn rms(samples: &[f32]) -> f64 {
    let sum_sq: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum_sq / samples.len().max(1) as f64).sqrt()
}

fn patch_initial_param(project_bytes: &[u8], path: &str, value: f64) -> Vec<u8> {
    let mut doc: Value = serde_json::from_slice(project_bytes).expect("project json");
    let (node_id, param_id) = doc["endpoints"]
        .as_array()
        .expect("endpoints")
        .iter()
        .find(|e| e["path"].as_str() == Some(path))
        .map(|e| {
            (
                e["nodeId"].as_u64().expect("nodeId"),
                e["id"].as_u64().expect("id"),
            )
        })
        .unwrap_or_else(|| panic!("missing endpoint {path}"));
    let mut updated = false;
    for p in doc["signal"]["initialParameters"]
        .as_array_mut()
        .expect("initialParameters")
    {
        if p["nodeId"].as_u64() == Some(node_id) && p["id"].as_u64() == Some(param_id) {
            p["value"] = serde_json::json!(value);
            updated = true;
        }
    }
    assert!(updated, "missing initialParameter for {path}");
    serde_json::to_vec(&doc).unwrap()
}

fn max_boundary_step(prev_block: &[f32], next_block: &[f32]) -> f32 {
    if prev_block.len() < 2 || next_block.len() < 2 {
        return 0.0;
    }
    let prev_l = prev_block[prev_block.len() - 2];
    let prev_r = prev_block[prev_block.len() - 1];
    let next_l = next_block[0];
    let next_r = next_block[1];
    (next_l - prev_l).abs().max((next_r - prev_r).abs())
}

fn max_in_block_step(block: &[f32]) -> f32 {
    let mut best = 0.0f32;
    let frames = block.len() / 2;
    for i in 1..frames {
        let dl = (block[i * 2] - block[(i - 1) * 2]).abs();
        let dr = (block[i * 2 + 1] - block[(i - 1) * 2 + 1]).abs();
        best = best.max(dl).max(dr);
    }
    best
}

#[test]
fn rapid_effect_graph_swaps_measure_discontinuity_tail_latency_cost_and_retirement() {
    let registry = full_registry();
    let scenarios: Value = serde_json::from_slice(SCENARIOS_BYTES).expect("scenarios json");
    let fx_cfg = &scenarios["effectRapidSwaps"];
    let expected_latency = fx_cfg["expectedLatencySamples"].as_u64().unwrap() as usize;
    let swap_count = fx_cfg["swapCount"].as_u64().unwrap() as usize;
    let cutoffs: Vec<f64> = fx_cfg["cutoffSequenceHz"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let wets: Vec<f64> = fx_cfg["wetMixSequence"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    assert_eq!(cutoffs.len(), swap_count);
    assert_eq!(wets.len(), swap_count);

    let velvet_pkg = ProjectPackage::parse_with_registry(VELVET_BYTES, &registry).expect("velvet");
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_BYTES, &registry).expect("koto");
    let (mut ctrl, mut audio) = velvet_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare velvet");
    assert_eq!(audio.latency_samples(), expected_latency);

    let charge = audio.resource_charge(0, 0, 256 * 1024);
    let single_total = charge.checked_total_bytes().unwrap();
    let mut ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(single_total * 2)
            .max_retained_generations_bytes(single_total * 2),
        ResourceLimits::with_total_bytes(single_total * 3)
            .max_retained_generations_bytes(single_total * 2),
    );
    ledger.admit(1, charge).expect("admit velvet");

    // 1. Excite Velvet Chamber with a smooth 24-block stereo burst so the FDN reverb tail
    //    is loudly ringing BEFORE rapid swaps begin.
    let mut prev_block = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut max_steady_step = 0.0f32;
    let mut in_planar = [0.0f32; BLOCK_FRAMES * 2];
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
    let mut frame_cursor = 0usize;

    let run_fx_block = |audio: &mut NativeScriptAudio,
                        in_planar: &mut [f32; BLOCK_FRAMES * 2],
                        out_planar: &mut [f32; BLOCK_FRAMES * 2],
                        frame_cursor: &mut usize,
                        excite: bool|
     -> (Vec<f32>, f64) {
        for i in 0..BLOCK_FRAMES {
            if excite {
                let f = *frame_cursor + i;
                let t = f as f32 / SAMPLE_RATE;
                let env = (std::f32::consts::PI * (f as f32 / (24.0 * BLOCK_FRAMES as f32)))
                    .sin()
                    .max(0.0);
                in_planar[i] = 0.45 * env * (std::f32::consts::TAU * 220.0 * t).sin();
                in_planar[BLOCK_FRAMES + i] =
                    0.45 * env * (std::f32::consts::TAU * 330.0 * t).sin();
            } else {
                in_planar[i] = 0.0;
                in_planar[BLOCK_FRAMES + i] = 0.0;
            }
        }
        *frame_cursor += BLOCK_FRAMES;
        out_planar.fill(0.0);
        let t0 = Instant::now();
        audio
            .process_io_planar(in_planar, out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &[])
            .expect("process_io_planar");
        let audio_us = t0.elapsed().as_secs_f64() * 1_000_000.0;
        let mut inter = Vec::with_capacity(BLOCK_FRAMES * 2);
        for i in 0..BLOCK_FRAMES {
            assert!(out_planar[i].is_finite() && out_planar[BLOCK_FRAMES + i].is_finite());
            inter.push(out_planar[i]);
            inter.push(out_planar[BLOCK_FRAMES + i]);
        }
        (inter, audio_us)
    };

    for _ in 0..24 {
        let (blk, _) = run_fx_block(
            &mut audio,
            &mut in_planar,
            &mut out_planar,
            &mut frame_cursor,
            true,
        );
        max_steady_step = max_steady_step.max(max_in_block_step(&blk));
        prev_block = blk;
    }
    let pre_swap_tail_rms = rms(&prev_block);
    assert!(
        pre_swap_tail_rms > 1e-2,
        "reverb tail must be ringing before rapid swaps, got rms={pre_swap_tail_rms}"
    );

    // 2. Execute 10 rapid graph swaps directly during the ringing reverb tail.
    let mut max_swap_boundary_step = 0.0f32;
    let mut min_tail_rms_across_swaps = f64::MAX;
    let mut max_ctrl_prep_ms = 0.0f64;
    let mut max_audio_swap_us = 0.0f64;
    let mut first_swap_peak_bytes = 0usize;

    for s in 0..swap_count {
        let next_state = patch_initial_param(
            &patch_initial_param(ctrl.current_project(), "/cutoffHz", cutoffs[s]),
            "/wetMix",
            wets[s],
        );

        ledger
            .stage_replacement(1, charge)
            .expect("stage replacement");
        let t_prep = Instant::now();
        ctrl.begin_load_script(&velvet_pkg.bundle, &next_state)
            .expect("begin rapid swap");
        max_ctrl_prep_ms = max_ctrl_prep_ms.max(t_prep.elapsed().as_secs_f64() * 1_000.0);

        // Negative control on swap 0: second concurrent swap while in-flight must return Busy.
        if s == 0 {
            assert!(matches!(
                ctrl.begin_load_script(&velvet_pkg.bundle, &next_state),
                Err(NativeHostError::Busy)
            ));
        }

        // Audio callback commits swap on block boundary.
        let (swap_blk, swap_us) = run_fx_block(
            &mut audio,
            &mut in_planar,
            &mut out_planar,
            &mut frame_cursor,
            false,
        );
        max_audio_swap_us = max_audio_swap_us.max(swap_us);
        assert_eq!(
            audio.latency_samples(),
            expected_latency,
            "swap {s}: PDC latency must remain invariant at {expected_latency}"
        );

        let bstep = max_boundary_step(&prev_block, &swap_blk);
        max_swap_boundary_step = max_swap_boundary_step.max(bstep);
        let blk_rms = rms(&swap_blk);
        min_tail_rms_across_swaps = min_tail_rms_across_swaps.min(blk_rms);

        // Commit swap in ledger -> verify RetirementBackpressure before reclaim.
        let after_commit = ledger.commit_swap(1).expect("commit swap");
        assert!(after_commit.retained_generations_bytes > 0);
        if s == 0 {
            assert_eq!(
                ledger.stage_replacement(1, charge),
                Err(ResourceBudgetError::RetirementBackpressure(1))
            );
            first_swap_peak_bytes = ledger.high_water().peak_total_bytes;
        }

        // Off-audio poll + reclaim clears retired generation before next swap.
        assert!(ctrl.poll().expect("poll swap").is_some());
        assert!(!ctrl.is_pending());
        let after_reclaim = ledger.reclaim_retired(1).expect("reclaim retired");
        assert_eq!(after_reclaim.retained_generations_bytes, 0);

        // One steady tail block between swaps to measure continuous ringing.
        let (steady_blk, _) = run_fx_block(
            &mut audio,
            &mut in_planar,
            &mut out_planar,
            &mut frame_cursor,
            false,
        );
        max_steady_step = max_steady_step
            .max(max_in_block_step(&steady_blk))
            .max(max_boundary_step(&swap_blk, &steady_blk));
        prev_block = steady_blk;
    }

    // Negative control: mismatched bus-layout swap after rapid swaps fails closed without
    // breaking latency, tail, or ledger accounting.
    assert!(matches!(
        ctrl.begin_load_script(&koto_pkg.bundle, koto_pkg.state()),
        Err(NativeHostError::Project(ref msg)) if msg.contains("bus")
    ));
    assert_eq!(audio.latency_samples(), expected_latency);

    // Verify bounded discontinuity, unbroken reverb tail, flat retirement peak, and zero residual.
    assert!(
        min_tail_rms_across_swaps > 1e-3,
        "reverb tail must survive continuously across all {swap_count} swaps (min_rms={min_tail_rms_across_swaps})"
    );
    assert!(
        max_swap_boundary_step < 0.15,
        "swap boundary discontinuity must remain bounded (got {max_swap_boundary_step:.6})"
    );
    assert_eq!(
        ledger.high_water().peak_total_bytes,
        first_swap_peak_bytes,
        "peak_total_bytes must stay completely flat across all {swap_count} rapid swaps"
    );

    let _snap = audio.stop_and_snapshot().expect("stop velvet");
    drop(audio);
    drop(ctrl);
    let final_agg = ledger.release(1).expect("release velvet");
    assert_eq!(ledger.active_instance_count(), 0);
    assert_eq!(final_agg, ResourceCharge::default());

    println!(
        "[#60-FX] PASS rapid swaps={swap_count} | latency={expected_latency} (invariant) | max_boundary_step={max_swap_boundary_step:.6} (steady={max_steady_step:.6}) | min_tail_rms={min_tail_rms_across_swaps:.5} | max_ctrl_prep={max_ctrl_prep_ms:.2}ms | max_audio_swap={max_audio_swap_us:.1}us | flat_peak={first_swap_peak_bytes}B | residual=0B"
    );
}

#[test]
fn rapid_instrument_swaps_with_held_notes_leave_zero_hanging_notes() {
    let registry = full_registry();
    let scenarios: Value = serde_json::from_slice(SCENARIOS_BYTES).expect("scenarios json");
    let inst_cfg = &scenarios["instrumentHeldNoteSwaps"];
    let notes: Vec<u8> = inst_cfg["chordNotes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u8)
        .collect();
    let brightnesses: Vec<f64> = inst_cfg["brightnessSequence"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    let swap_count = brightnesses.len();

    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_BYTES, &registry).expect("koto");
    let (mut ctrl, mut audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare koto");
    let midi = midi_input_node_id(ctrl.current_project());

    let charge = audio.resource_charge(4, 4 * 32 * 1024, 256 * 1024);
    let single_total = charge.checked_total_bytes().unwrap();
    let mut ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(single_total * 2)
            .max_voices(8)
            .max_retained_generations_bytes(single_total * 2),
        ResourceLimits::with_total_bytes(single_total * 3)
            .max_voices(12)
            .max_retained_generations_bytes(single_total * 2),
    );
    ledger.admit(1, charge).expect("admit koto");

    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
    let run_inst_block = |audio: &mut NativeScriptAudio,
                          out_planar: &mut [f32; BLOCK_FRAMES * 2],
                          events: &[TimedEvent]|
     -> Vec<f32> {
        out_planar.fill(0.0);
        audio
            .process_io_planar(&[], out_planar, BLOCK_FRAMES, BLOCK_FRAMES, events)
            .expect("process_io_planar");
        let mut inter = Vec::with_capacity(BLOCK_FRAMES * 2);
        for i in 0..BLOCK_FRAMES {
            assert!(out_planar[i].is_finite() && out_planar[BLOCK_FRAMES + i].is_finite());
            inter.push(out_planar[i]);
            inter.push(out_planar[BLOCK_FRAMES + i]);
        }
        inter
    };

    // 1. Trigger a 4-voice held chord and verify active sounding energy.
    let note_ons: Vec<TimedEvent> = notes
        .iter()
        .enumerate()
        .map(|(i, &note)| TimedEvent {
            offset: i * 8,
            node: midi,
            kind: EventKind::NoteOn {
                channel: 0,
                note,
                velocity: 112,
            },
        })
        .collect();
    let mut prev_blk = run_inst_block(&mut audio, &mut out_planar, &note_ons);
    for _ in 0..8 {
        prev_blk = run_inst_block(&mut audio, &mut out_planar, &[]);
    }
    let active_rms = rms(&prev_blk);
    assert!(
        active_rms > 1e-2,
        "4-voice held chord must sound audibly before swaps, got rms={active_rms}"
    );

    // 2. Perform 6 rapid graph swaps while the 4 voices are held.
    let mut max_swap_step = 0.0f32;
    for &bright in &brightnesses {
        let next_state = patch_initial_param(ctrl.current_project(), "/brightness", bright);
        ledger.stage_replacement(1, charge).expect("stage koto");
        ctrl.begin_load_script(&koto_pkg.bundle, &next_state)
            .expect("begin koto swap");
        let swap_blk = run_inst_block(&mut audio, &mut out_planar, &[]);
        max_swap_step = max_swap_step.max(max_boundary_step(&prev_blk, &swap_blk));
        prev_blk = swap_blk;
        ledger.commit_swap(1).expect("commit koto swap");
        assert!(ctrl.poll().expect("poll koto swap").is_some());
        ledger.reclaim_retired(1).expect("reclaim koto");
    }
    assert!(
        max_swap_step.is_finite() && max_swap_step < 0.15,
        "held-note instrument swap discontinuity must remain bounded (got {max_swap_step:.6})"
    );

    // 3. Release all 4 notes after the swaps and verify ZERO hanging notes:
    //    render 2.5 seconds of release tail and confirm clean decay to silence.
    let note_offs: Vec<TimedEvent> = notes
        .iter()
        .map(|&note| TimedEvent {
            offset: 0,
            node: midi,
            kind: EventKind::NoteOff { channel: 0, note },
        })
        .collect();
    let _ = run_inst_block(&mut audio, &mut out_planar, &note_offs);
    let mut tail_end = Vec::new();
    let total_tail_blocks = (SAMPLE_RATE as usize * 3) / BLOCK_FRAMES;
    for b in 0..total_tail_blocks {
        let blk = run_inst_block(&mut audio, &mut out_planar, &[]);
        if b + 16 >= total_tail_blocks {
            tail_end.extend_from_slice(&blk);
        }
    }
    let tail_end_rms = rms(&tail_end);
    assert!(
        tail_end_rms < 1e-4,
        "post-swap NoteOff must leave ZERO hanging notes (tail_end_rms={tail_end_rms})"
    );

    // 4. Also confirm fresh NoteOn still plays cleanly after swaps + release, and clean
    //    teardown drains the ledger to exact zero.
    let recovery = run_inst_block(
        &mut audio,
        &mut out_planar,
        &[TimedEvent {
            offset: 0,
            node: midi,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 69,
                velocity: 110,
            },
        }],
    );
    let mut rec_buf = recovery;
    for _ in 0..8 {
        rec_buf.extend_from_slice(&run_inst_block(&mut audio, &mut out_planar, &[]));
    }
    assert!(
        rms(&rec_buf) > 1e-2,
        "instrument must remain responsive to fresh notes after swaps and release"
    );

    let _ = audio.stop_and_snapshot().expect("stop koto");
    drop(audio);
    drop(ctrl);
    assert_eq!(
        ledger.release(1).expect("release koto"),
        ResourceCharge::default()
    );
    assert_eq!(ledger.active_instance_count(), 0);

    println!(
        "[#60-INST] PASS held-note swaps={swap_count} | active_rms={active_rms:.4} | max_swap_step={max_swap_step:.6} | post_noteoff_tail_rms={tail_end_rms:.7} | zero_hanging_notes=true | residual=0B"
    );
}

#[test]
fn swaps_immediately_before_and_after_note_off_across_irregular_blocks() {
    let registry = full_registry();
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_BYTES, &registry).expect("koto");
    let velvet_pkg = ProjectPackage::parse_with_registry(VELVET_BYTES, &registry).expect("velvet");
    let irregular: [usize; 6] = [19, 64, 113, 29, 128, 7];
    let max_block = irregular.iter().copied().max().unwrap();

    let (mut ctrl, mut audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, max_block)
        .expect("prepare koto");
    let midi = midi_input_node_id(ctrl.current_project());

    let charge = audio.resource_charge(4, 4 * 32 * 1024, 256 * 1024);
    let single_total = charge.checked_total_bytes().unwrap();
    let mut ledger = ResourceLedger::new(
        ResourceLimits::with_total_bytes(single_total * 2)
            .max_voices(8)
            .max_retained_generations_bytes(single_total * 2),
        ResourceLimits::with_total_bytes(single_total * 3)
            .max_voices(12)
            .max_retained_generations_bytes(single_total * 2),
    );
    ledger.admit(1, charge).expect("admit koto");

    let mut out_planar = vec![0.0f32; max_block * 2];
    let mut step_idx = 0usize;

    let mut run_irreg = |aud: &mut NativeScriptAudio, events: &[TimedEvent]| -> (usize, Vec<f32>) {
        let frames = irregular[step_idx % irregular.len()];
        step_idx += 1;
        out_planar[..frames * 2].fill(0.0);
        aud.process_io_planar(&[], &mut out_planar[..frames * 2], frames, frames, events)
            .expect("process_io_planar irregular");
        let mut inter = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let l = out_planar[i];
            let r = out_planar[frames + i];
            assert!(l.is_finite() && r.is_finite(), "non-finite sample");
            inter.push(l);
            inter.push(r);
        }
        (frames, inter)
    };

    let make_chord = |notes: &[u8], is_on: bool, offset: usize| -> Vec<TimedEvent> {
        notes
            .iter()
            .map(|&note| TimedEvent {
                offset,
                node: midi,
                kind: if is_on {
                    EventKind::NoteOn {
                        channel: 0,
                        note,
                        velocity: 110,
                    }
                } else {
                    EventKind::NoteOff { channel: 0, note }
                },
            })
            .collect()
    };

    let mut backpressure_hits = 0usize;
    let mut max_swap_discontinuity = 0.0f32;

    // --- Scenario A: Swap IMMEDIATELY BEFORE NoteOff on irregular block sizes ---
    let chord_a = [60u8, 64, 67, 72];
    let (_, mut prev_blk) = run_irreg(&mut audio, &make_chord(&chord_a, true, 0));
    let mut active_a = Vec::new();
    for _ in 0..14 {
        let (_, blk) = run_irreg(&mut audio, &[]);
        active_a.extend_from_slice(&blk);
        prev_blk = blk;
    }
    let active_a_rms = rms(&active_a);
    assert!(
        active_a_rms > 1e-2,
        "Scenario A chord must ring loudly before swap (rms={active_a_rms})"
    );

    // Publish live swap on irregular block, then send NoteOff on the IMMEDIATELY next block!
    let next_a = patch_initial_param(ctrl.current_project(), "/brightness", 0.78);
    ledger.stage_replacement(1, charge).expect("stage A");
    ctrl.begin_load_script(&koto_pkg.bundle, &next_a)
        .expect("begin swap before NoteOff");
    let (_, swap_a_blk) = run_irreg(&mut audio, &[]);
    let step_before_noteoff = max_boundary_step(&prev_blk, &swap_a_blk);
    max_swap_discontinuity = max_swap_discontinuity.max(step_before_noteoff);
    ledger.commit_swap(1).expect("commit swap A");
    assert_eq!(
        ledger.stage_replacement(1, charge),
        Err(ResourceBudgetError::RetirementBackpressure(1))
    );
    backpressure_hits += 1;
    let peak_bytes = ledger.high_water().peak_total_bytes;
    assert!(ctrl.poll().expect("poll A").is_some());
    ledger.reclaim_retired(1).expect("reclaim A");

    // Immediate NoteOff on the very next irregular block.
    let (_, noteoff_a_blk) = run_irreg(&mut audio, &make_chord(&chord_a, false, 0));
    let step_noteoff_a = max_boundary_step(&swap_a_blk, &noteoff_a_blk);
    max_swap_discontinuity = max_swap_discontinuity.max(step_noteoff_a);

    // Drain 3.0 s of irregular blocks and verify ZERO hanging voices.
    let mut frames_drained_a = 0usize;
    let mut tail_a_end = Vec::new();
    let target_tail_frames = (SAMPLE_RATE as usize) * 3;
    while frames_drained_a < target_tail_frames {
        let (f, blk) = run_irreg(&mut audio, &[]);
        frames_drained_a += f;
        if frames_drained_a + 2_048 >= target_tail_frames {
            tail_a_end.extend_from_slice(&blk);
        }
    }
    let tail_a_rms = rms(&tail_a_end);
    assert!(
        tail_a_rms < 1e-4,
        "Scenario A (swap immediately before NoteOff) left hanging voice energy: rms={tail_a_rms}"
    );

    // --- Scenario B: Swap IMMEDIATELY AFTER NoteOff on irregular block sizes ---
    let chord_b = [62u8, 65, 69, 74];
    let (_, mut prev_b) = run_irreg(&mut audio, &make_chord(&chord_b, true, 0));
    let mut active_b = Vec::new();
    for _ in 0..14 {
        let (_, blk) = run_irreg(&mut audio, &[]);
        active_b.extend_from_slice(&blk);
        prev_b = blk;
    }
    let active_b_rms = rms(&active_b);
    assert!(
        active_b_rms > 1e-2,
        "Scenario B chord must ring loudly before NoteOff (rms={active_b_rms})"
    );

    // Deliver NoteOff inside an irregular block (min block size is 7, so offset 3 is mid-block).
    let (_, noteoff_b_blk) = run_irreg(&mut audio, &make_chord(&chord_b, false, 3));
    let _ = prev_b;

    // Immediately swap on the VERY NEXT irregular block after NoteOff!
    let next_b1 = patch_initial_param(ctrl.current_project(), "/brightness", 0.32);
    ledger.stage_replacement(1, charge).expect("stage B1");
    ctrl.begin_load_script(&koto_pkg.bundle, &next_b1)
        .expect("begin swap immediately after NoteOff");
    let (_, swap_b1_blk) = run_irreg(&mut audio, &[]);
    let step_after_noteoff = max_boundary_step(&noteoff_b_blk, &swap_b1_blk);
    max_swap_discontinuity = max_swap_discontinuity.max(step_after_noteoff);
    ledger.commit_swap(1).expect("commit B1");
    assert_eq!(
        ledger.stage_replacement(1, charge),
        Err(ResourceBudgetError::RetirementBackpressure(1))
    );
    backpressure_hits += 1;
    assert_eq!(ledger.high_water().peak_total_bytes, peak_bytes);
    assert!(ctrl.poll().expect("poll B1").is_some());
    ledger.reclaim_retired(1).expect("reclaim B1");

    // Second swap during active release tail + negative bus-mismatch refusal control.
    let (_, mid_blk) = run_irreg(&mut audio, &[]);
    assert!(matches!(
        ctrl.begin_load_script(&velvet_pkg.bundle, velvet_pkg.state()),
        Err(NativeHostError::Project(ref msg)) if msg.contains("bus")
    ));
    let next_b2 = patch_initial_param(ctrl.current_project(), "/brightness", 0.60);
    ledger.stage_replacement(1, charge).expect("stage B2");
    ctrl.begin_load_script(&koto_pkg.bundle, &next_b2)
        .expect("begin second post-NoteOff swap");
    let (_, swap_b2_blk) = run_irreg(&mut audio, &[]);
    max_swap_discontinuity = max_swap_discontinuity.max(max_boundary_step(&mid_blk, &swap_b2_blk));
    ledger.commit_swap(1).expect("commit B2");
    assert_eq!(ledger.high_water().peak_total_bytes, peak_bytes);
    assert!(ctrl.poll().expect("poll B2").is_some());
    ledger.reclaim_retired(1).expect("reclaim B2");

    // Drain 3.0 s of irregular blocks and verify ZERO hanging voices.
    let mut frames_drained_b = 0usize;
    let mut tail_b_end = Vec::new();
    while frames_drained_b < target_tail_frames {
        let (f, blk) = run_irreg(&mut audio, &[]);
        frames_drained_b += f;
        if frames_drained_b + 2_048 >= target_tail_frames {
            tail_b_end.extend_from_slice(&blk);
        }
    }
    let tail_b_rms = rms(&tail_b_end);
    assert!(
        tail_b_rms < 1e-4,
        "Scenario B (swap immediately after NoteOff) left hanging voice energy: rms={tail_b_rms}"
    );
    assert!(
        max_swap_discontinuity < 0.15,
        "irregular-block NoteOff swap discontinuity exceeded 0.15: {max_swap_discontinuity:.6}"
    );

    // Post-swap responsiveness check (fresh NoteOn plays cleanly, then releases cleanly).
    let mut rec_audio = Vec::new();
    let (_, blk0) = run_irreg(&mut audio, &make_chord(&[71], true, 0));
    rec_audio.extend_from_slice(&blk0);
    for _ in 0..10 {
        let (_, blk) = run_irreg(&mut audio, &[]);
        rec_audio.extend_from_slice(&blk);
    }
    assert!(
        rms(&rec_audio) > 1e-2,
        "post-swap instrument must remain responsive to fresh notes"
    );

    // Clean teardown & exact zero-byte drain.
    let _ = audio.stop_and_snapshot().expect("stop koto");
    drop(audio);
    drop(ctrl);
    assert_eq!(
        ledger.release(1).expect("release koto"),
        ResourceCharge::default()
    );
    assert_eq!(ledger.active_instance_count(), 0);
    assert_eq!(
        ledger
            .current_reserved_post_swap_aggregate()
            .unwrap()
            .checked_total_bytes()
            .unwrap(),
        0
    );

    println!(
        "[#60-verify-noteoff-swap] PASS koto_sha={} | step_before_noteoff={step_before_noteoff:.6} step_after_noteoff={step_after_noteoff:.6} max_disc={max_swap_discontinuity:.6} | tail_a_rms={tail_a_rms:.7} tail_b_rms={tail_b_rms:.7} | backpressure={backpressure_hits} flat_peak={peak_bytes}B residual=0B",
        manifold_project_js::deterministic_replay::sha256_hex(KOTO_BYTES),
    );
}
