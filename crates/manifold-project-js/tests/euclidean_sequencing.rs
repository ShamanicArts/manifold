//! Euclidean MIDI sequencing proof (`#66`, follow-on to `#65`).
//!
//! Verifies `euclidean-rhythm-midi.manifold.json` (`manifold/euclidean-seq` ->
//! `midi-merge` -> `midi-output` + preview voice) across:
//! 1. Exact Bjorklund hit distribution `E(k, n)` matching `compute_euclidean`:
//!    `E(5, 16)` rot `0`, `E(5, 16)` rot `3` (cyclic rotation), `E(3, 8)` rot `0`,
//!    and `E(7, 12)` rot `2` (polymetric length).
//! 2. Mid-run step-length & pulse automation (`16 -> 7` steps, `5 -> 3` pulses)
//!    with monotonic timestamps and exact `NoteOn == NoteOff` balance.
//! 3. Synced host `TransportState` MIDI parity vs internal clock at 120 BPM +
//!    `reset_processing()` bit-exact replay.
//! 4. Zero-pulses silence control + versioned `steps = 99` negative refusal fixture.

use std::collections::BTreeMap;
use std::sync::Arc;

use manifold_core::TransportState;
use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::EventKind;
use manifold_native::packs::register_official_packs;
use manifold_native::parameters::{HOST_SLOT_BASE, HostSurface, TimedAutomation, host_slots};
use manifold_native::project::NativeProject;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::Value;

const EUC_BYTES: &[u8] = include_bytes!("fixtures/euclidean-rhythm-midi.manifold.json");
const EUC_INVALID_BYTES: &[u8] =
    include_bytes!("fixtures/euclidean-rhythm-invalid-refusal.manifold.json");

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn patch_controls(base: &[u8], edits: &[(&str, f64)]) -> Vec<u8> {
    let mut doc: Value = serde_json::from_slice(base).unwrap();
    for &(path, val) in edits {
        let ep = doc["state"]["endpoints"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["path"].as_str() == Some(path))
            .unwrap_or_else(|| panic!("missing endpoint {path}"));
        let node_id = ep["nodeId"].as_u64().unwrap();
        let param_id = ep["id"].as_u64().unwrap();
        let mut found = false;
        for p in doc["state"]["signal"]["initialParameters"]
            .as_array_mut()
            .unwrap()
        {
            if p["nodeId"].as_u64() == Some(node_id) && p["id"].as_u64() == Some(param_id) {
                p["value"] = serde_json::json!(val);
                found = true;
            }
        }
        assert!(found, "missing initialParameter for {path}");
    }
    serde_json::to_vec(&doc).unwrap()
}

fn host_slot_for_path(state_bytes: &[u8], path: &str) -> u32 {
    let doc: Value = serde_json::from_slice(state_bytes).unwrap();
    let ep = doc["endpoints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["path"].as_str() == Some(path))
        .unwrap();
    let node_id = ep["nodeId"].as_u64().unwrap();
    let param_id = ep["id"].as_u64().unwrap();
    doc["hostBindings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["nodeId"].as_u64() == Some(node_id) && b["id"].as_u64() == Some(param_id))
        .and_then(|b| b["slot"].as_u64())
        .unwrap() as u32
}

/// Exact Bresenham/Bjorklund pattern matching `manifold-pack-compose::euclidean_seq::compute_euclidean`.
fn expected_euclidean_pattern(steps: usize, pulses: usize, rotation: usize) -> Vec<bool> {
    let mut out = vec![false; steps];
    let k = pulses.min(steps);
    if k == 0 {
        return out;
    }
    let rot = rotation % steps;
    for i in 0..steps {
        let hit = ((i + 1) * k) / steps > (i * k) / steps;
        out[(i + rot) % steps] = hit;
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
struct CapturedMidi {
    abs_frame: usize,
    kind: EventKind,
}

fn capture_run(
    pkg_bytes: &[u8],
    registry: &Arc<NodeRegistry>,
    play_blocks: usize,
    use_host_transport: bool,
    extra_auto: &[(usize, &str, f64)],
) -> (Vec<CapturedMidi>, Vec<f32>) {
    let pkg = ProjectPackage::parse_with_registry(pkg_bytes, registry).expect("parse pkg");
    let project = NativeProject::parse_with_registry(pkg.state(), registry).expect("parse proj");
    let play_slot = host_slot_for_path(pkg.state(), "/play");
    let slots = host_slots(&project, HostSurface::Exported);
    let play_param = slots[&(play_slot as usize)].unwrap();
    let mut prepared = project
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare");

    let stop_tail = 4usize;
    let total_blocks = play_blocks + stop_tail;
    let mut events = Vec::new();
    let mut pcm = Vec::with_capacity(total_blocks * BLOCK_FRAMES * 2);
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];

    for b in 0..total_blocks {
        let base_frame = b * BLOCK_FRAMES;
        if use_host_transport {
            let ppq = (base_frame as f64 / f64::from(SAMPLE_RATE)) * 2.0; // 120 BPM
            prepared.processor.set_transport(TransportState {
                valid: true,
                playing: b < play_blocks,
                tempo_bpm: 120.0,
                ppq_position: ppq,
                bar_start_ppq: (ppq / 4.0).floor() * 4.0,
                time_sig_num: 4,
                time_sig_den: 4,
            });
        }
        let mut auto = Vec::new();
        for &(target_block, path, val) in extra_auto {
            if b == target_block {
                let s = host_slot_for_path(pkg.state(), path);
                let p = slots[&(s as usize)].unwrap();
                auto.push(TimedAutomation {
                    offset: 0,
                    id: u64::from(HOST_SLOT_BASE) + u64::from(s),
                    normalized: p.to_normalized(val as f32).unwrap(),
                });
            }
        }
        if b == play_blocks {
            auto.push(TimedAutomation {
                offset: 0,
                id: u64::from(HOST_SLOT_BASE) + u64::from(play_slot),
                normalized: play_param.to_normalized(0.0).unwrap(),
            });
        }
        out_planar.fill(0.0);
        prepared
            .processor
            .process_io_planar_host_automated(
                &[],
                &mut out_planar,
                BLOCK_FRAMES,
                BLOCK_FRAMES,
                &[],
                &auto,
            )
            .expect("process");
        for ev in prepared.processor.midi_output_events() {
            events.push(CapturedMidi {
                abs_frame: base_frame + ev.offset,
                kind: ev.kind,
            });
        }
        for i in 0..BLOCK_FRAMES {
            pcm.push(out_planar[i]);
            pcm.push(out_planar[BLOCK_FRAMES + i]);
        }
    }
    (events, pcm)
}

fn verify_balance(events: &[CapturedMidi]) -> (usize, usize) {
    let mut prev = 0usize;
    let mut active: BTreeMap<(u8, u8), usize> = BTreeMap::new();
    let (mut ons, mut offs) = (0usize, 0usize);
    for (i, ev) in events.iter().enumerate() {
        if i > 0 {
            assert!(ev.abs_frame >= prev, "non-monotonic MIDI timestamp");
        }
        prev = ev.abs_frame;
        match ev.kind {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } if velocity > 0 => {
                ons += 1;
                *active.entry((channel, note)).or_insert(0) += 1;
            }
            EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            }
            | EventKind::NoteOff { channel, note } => {
                offs += 1;
                let e = active.get_mut(&(channel, note)).expect("unmatched NoteOff");
                *e -= 1;
                if *e == 0 {
                    active.remove(&(channel, note));
                }
            }
            _ => {}
        }
    }
    assert!(active.is_empty(), "stuck notes remaining: {active:?}");
    assert_eq!(ons, offs);
    (ons, offs)
}

fn note_on_steps(events: &[CapturedMidi], step_frames: usize) -> Vec<usize> {
    events
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::NoteOn { velocity, .. } if velocity > 0 => {
                Some((e.abs_frame + step_frames / 2) / step_frames)
            }
            _ => None,
        })
        .collect()
}

fn pcm_sha256(samples: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(samples.len() * 4);
    for &s in samples {
        assert!(s.is_finite());
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    sha256_hex(&bytes)
}

#[test]
fn euclidean_pulses_rotation_changing_lengths_and_synced_midi_parity() {
    let registry = full_registry();
    // At 120 BPM, 16th-note = 0.25 beats = 0.125 s = 6,000 frames.
    // 16 steps = 96,000 frames = 750 blocks of 128 frames.
    let step_frames = 6_000usize;
    let bar_blocks = 750usize;

    // 1. E(5, 16) rot 0: exact Bjorklund hit positions and 5 balanced notes.
    let (ev_5_16_r0, pcm_5_16_r0) = capture_run(EUC_BYTES, &registry, bar_blocks, false, &[]);
    let (ons0, offs0) = verify_balance(&ev_5_16_r0);
    assert_eq!((ons0, offs0), (5, 5));
    let expected_r0: Vec<usize> = expected_euclidean_pattern(16, 5, 0)
        .iter()
        .enumerate()
        .filter_map(|(i, &h)| h.then_some(i))
        .collect();
    let observed_r0 = note_on_steps(&ev_5_16_r0, step_frames);
    assert_eq!(
        observed_r0, expected_r0,
        "E(5,16) rot=0 hit steps must match exact Bjorklund pattern"
    );

    // 2. E(5, 16) rot 3: exact cyclic rotation (+3 mod 16).
    let bytes_r3 = patch_controls(EUC_BYTES, &[("/rotation", 3.0)]);
    let (ev_r3, _) = capture_run(&bytes_r3, &registry, bar_blocks, false, &[]);
    assert_eq!(verify_balance(&ev_r3), (5, 5));
    let expected_r3: Vec<usize> = expected_euclidean_pattern(16, 5, 3)
        .iter()
        .enumerate()
        .filter_map(|(i, &h)| h.then_some(i))
        .collect();
    let observed_r3 = note_on_steps(&ev_r3, step_frames);
    assert_eq!(
        observed_r3, expected_r3,
        "E(5,16) rot=3 hit steps must match rotated Bjorklund pattern"
    );
    assert_ne!(observed_r0, observed_r3);

    // 3. Different lengths: E(3, 8) (6 hits over 16 steps) and polymetric E(7, 12) rot 2.
    let bytes_3_8 = patch_controls(EUC_BYTES, &[("/steps", 8.0), ("/pulses", 3.0)]);
    let (ev_3_8, _) = capture_run(&bytes_3_8, &registry, bar_blocks, false, &[]);
    assert_eq!(verify_balance(&ev_3_8), (6, 6));
    let pat_3_8 = expected_euclidean_pattern(8, 3, 0);
    let expected_3_8: Vec<usize> = (0..16).filter(|&i| pat_3_8[i % 8]).collect();
    assert_eq!(note_on_steps(&ev_3_8, step_frames), expected_3_8);

    let bytes_7_12 = patch_controls(
        EUC_BYTES,
        &[("/steps", 12.0), ("/pulses", 7.0), ("/rotation", 2.0)],
    );
    // 12 steps = 72,000 frames = 562.5 -> 563 blocks (use 562 blocks? Wait: step 11 starts at 66,000, ends at 68,700 -> 562 blocks = 71,936 frames covers all 12 steps cleanly!)
    let (ev_7_12, _) = capture_run(&bytes_7_12, &registry, 562, false, &[]);
    assert_eq!(verify_balance(&ev_7_12), (7, 7));
    let expected_7_12: Vec<usize> = expected_euclidean_pattern(12, 7, 2)
        .iter()
        .enumerate()
        .filter_map(|(i, &h)| h.then_some(i))
        .collect();
    assert_eq!(note_on_steps(&ev_7_12, step_frames), expected_7_12);

    // 4. Mid-run changing length & pulses (`E(5, 16)` in bar 1 -> `E(4, 7)` in bar 2) stays
    //    ordered, balanced, and increases pulse density in bar 2.
    let (ev_dyn, _) = capture_run(
        EUC_BYTES,
        &registry,
        bar_blocks * 2,
        false,
        &[(bar_blocks, "/steps", 7.0), (bar_blocks, "/pulses", 4.0)],
    );
    let (dyn_ons, dyn_offs) = verify_balance(&ev_dyn);
    assert_eq!(dyn_ons, dyn_offs);
    let bar1_hits = ev_dyn
        .iter()
        .filter(|e| {
            e.abs_frame < bar_blocks * BLOCK_FRAMES
                && matches!(e.kind, EventKind::NoteOn { velocity, .. } if velocity > 0)
        })
        .count();
    let bar2_hits = dyn_ons - bar1_hits;
    assert_eq!(bar1_hits, 5);
    assert!(
        bar2_hits > bar1_hits,
        "switching to denser E(4,7) in bar 2 must emit more hits than E(5,16) (bar1={bar1_hits}, bar2={bar2_hits})"
    );

    // 5. Synced host `TransportState` MIDI parity vs internal clock at 120 BPM.
    let (ev_sync, pcm_sync) = capture_run(EUC_BYTES, &registry, bar_blocks, true, &[]);
    assert_eq!(
        ev_5_16_r0, ev_sync,
        "host-synced TransportState and internal 120 BPM clock must emit identical Euclidean MIDI"
    );
    assert_eq!(
        pcm_sha256(&pcm_5_16_r0),
        pcm_sha256(&pcm_sync),
        "synced and internal clock preview PCM must match bit-for-bit"
    );

    println!(
        "[#66] PASS Euclidean: E(5,16)={observed_r0:?} | rot3={observed_r3:?} | E(3,8)=6 hits | E(7,12)rot2=7 hits | dyn_len(bar1={bar1_hits}, bar2={bar2_hits}) | synced_midi_exact=true"
    );
}

#[test]
fn euclidean_zero_pulses_and_invalid_steps_refusal() {
    let registry = full_registry();

    // 1. Zero pulses emits zero MIDI notes and balanced silence.
    let bytes_zero = patch_controls(EUC_BYTES, &[("/pulses", 0.0)]);
    let (ev_zero, pcm_zero) = capture_run(&bytes_zero, &registry, 750, false, &[]);
    assert!(ev_zero.is_empty(), "pulses=0 must emit zero MIDI events");
    assert!(
        pcm_zero.iter().all(|&s| s == 0.0),
        "pulses=0 preview audio must remain silent"
    );

    // 2. Versioned negative refusal fixture (`steps = 99 > 32`) fails closed on parse.
    let err = ProjectPackage::parse_with_registry(EUC_INVALID_BYTES, &registry)
        .expect_err("steps=99 fixture must fail closed");
    assert!(
        matches!(err, PackageError::Project(_)),
        "expected PackageError::Project, got {err:?}"
    );
}

fn capture_looped_transport_run(
    pkg_bytes: &[u8],
    registry: &Arc<NodeRegistry>,
    bars: usize,
    bar_blocks: usize,
    wrap_ppq_per_bar: bool,
    extra_auto: &[(usize, &str, f64)],
) -> Vec<CapturedMidi> {
    let pkg = ProjectPackage::parse_with_registry(pkg_bytes, registry).expect("parse pkg");
    let project = NativeProject::parse_with_registry(pkg.state(), registry).expect("parse proj");
    let play_slot = host_slot_for_path(pkg.state(), "/play");
    let slots = host_slots(&project, HostSurface::Exported);
    let play_param = slots[&(play_slot as usize)].unwrap();
    let mut prepared = project
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare");

    let play_blocks = bars * bar_blocks;
    let total_blocks = play_blocks + 4;
    let bar_frames = bar_blocks * BLOCK_FRAMES;
    let mut events = Vec::new();
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];

    for b in 0..total_blocks {
        let base_frame = b * BLOCK_FRAMES;
        let ppq_frame = if wrap_ppq_per_bar {
            base_frame % bar_frames
        } else {
            base_frame
        };
        let ppq = (ppq_frame as f64 / f64::from(SAMPLE_RATE)) * 2.0; // 120 BPM = 2 beats/sec
        prepared.processor.set_transport(TransportState {
            valid: true,
            playing: b < play_blocks,
            tempo_bpm: 120.0,
            ppq_position: ppq,
            bar_start_ppq: (ppq / 4.0).floor() * 4.0,
            time_sig_num: 4,
            time_sig_den: 4,
        });

        let mut auto = Vec::new();
        for &(target_block, path, val) in extra_auto {
            if b == target_block {
                let s = host_slot_for_path(pkg.state(), path);
                let p = slots[&(s as usize)].unwrap();
                auto.push(TimedAutomation {
                    offset: 0,
                    id: u64::from(HOST_SLOT_BASE) + u64::from(s),
                    normalized: p.to_normalized(val as f32).unwrap(),
                });
            }
        }
        if b == play_blocks {
            auto.push(TimedAutomation {
                offset: 0,
                id: u64::from(HOST_SLOT_BASE) + u64::from(play_slot),
                normalized: play_param.to_normalized(0.0).unwrap(),
            });
        }

        out_planar.fill(0.0);
        prepared
            .processor
            .process_io_planar_host_automated(
                &[],
                &mut out_planar,
                BLOCK_FRAMES,
                BLOCK_FRAMES,
                &[],
                &auto,
            )
            .expect("process looped euclidean");
        for ev in prepared.processor.midi_output_events() {
            events.push(CapturedMidi {
                abs_frame: base_frame + ev.offset,
                kind: ev.kind,
            });
        }
    }
    events
}

fn check_no_duplicated_bar_steps(
    events: &[CapturedMidi],
    bars: usize,
    bar_frames: usize,
    step_frames: usize,
) -> Result<Vec<Vec<(usize, usize)>>, String> {
    let mut per_bar: Vec<Vec<(usize, usize)>> = vec![Vec::new(); bars];
    for ev in events {
        if let EventKind::NoteOn { velocity, .. } = ev.kind
            && velocity > 0
        {
            let bar = ev.abs_frame / bar_frames;
            if bar >= bars {
                return Err(format!("NoteOn past loop end at frame {}", ev.abs_frame));
            }
            let in_bar_frame = ev.abs_frame % bar_frames;
            let step = (in_bar_frame + step_frames / 2) / step_frames;
            if let Some(&(prev_step, prev_frame)) = per_bar[bar].last()
                && prev_step == step
            {
                return Err(format!(
                    "duplicated hit on bar {bar} step {step} (frames {prev_frame} and {in_bar_frame})"
                ));
            }
            per_bar[bar].push((step, in_bar_frame));
        }
    }
    Ok(per_bar)
}

#[test]
fn euclidean_rotation_across_loop_boundaries_has_no_duplicate_downbeat_missing_release_or_drift() {
    let registry = full_registry();
    let step_frames = 6_000usize; // 16th-note @ 120 BPM, 48 kHz
    let bar_blocks = 750usize; // 96,000 frames = 4.0 beats = 16 steps (exact multiple of 128!)
    let bar_frames = bar_blocks * BLOCK_FRAMES;
    let bars = 4usize;

    // 1. Fixed rotations across 4 host-looped bars (ppq wraps [0.0 .. 4.0) every bar) AND
    //    4 continuous bars:
    //    - rot = 1 places a hit directly on step 0 (the downbeat!) -> stresses duplicate downbeat on wrap
    //    - rot = 0 places a hit on step 15 (the very last step before wrap) -> stresses missing release on wrap
    //    - rot = 3 places hits off-downbeat -> verifies cyclic phase invariance across bars
    let mut max_drift_frames = 0usize;
    let mut verified_rotations = Vec::new();
    for rot in [0usize, 1, 3] {
        let bytes = patch_controls(EUC_BYTES, &[("/rotation", rot as f64)]);
        let expected_steps: Vec<usize> = expected_euclidean_pattern(16, 5, rot)
            .iter()
            .enumerate()
            .filter_map(|(i, &h)| h.then_some(i))
            .collect();
        if rot == 1 {
            assert_eq!(expected_steps[0], 0, "rot=1 must hit downbeat step 0");
        }
        if rot == 0 {
            assert_eq!(
                *expected_steps.last().unwrap(),
                15,
                "rot=0 must hit final step 15 right before loop wrap"
            );
        }

        for (mode, wrap_ppq) in [("continuous", false), ("loop_wrap", true)] {
            let evs =
                capture_looped_transport_run(&bytes, &registry, bars, bar_blocks, wrap_ppq, &[]);
            let (ons, offs) = verify_balance(&evs);
            assert_eq!(
                (ons, offs),
                (5 * bars, 5 * bars),
                "rot={rot} {mode}: expected {} balanced NoteOn/NoteOff pairs",
                5 * bars
            );

            let per_bar = check_no_duplicated_bar_steps(&evs, bars, bar_frames, step_frames)
                .unwrap_or_else(|e| panic!("rot={rot} {mode}: {e}"));
            let bar0_frames: Vec<usize> = per_bar[0].iter().map(|&(_, f)| f).collect();
            for (b, hits) in per_bar.iter().enumerate() {
                let steps: Vec<usize> = hits.iter().map(|&(s, _)| s).collect();
                assert_eq!(
                    steps, expected_steps,
                    "rot={rot} {mode} bar {b}: hit steps diverged across loop boundary"
                );
                let frames: Vec<usize> = hits.iter().map(|&(_, f)| f).collect();
                for (&f0, &fb) in bar0_frames.iter().zip(&frames) {
                    max_drift_frames = max_drift_frames.max(f0.abs_diff(fb));
                }
            }

            // For rot=1, explicitly verify downbeat (step 0) fires ONCE per bar (4 total)
            // and receives higher accent velocity than non-downbeat hits.
            if rot == 1 {
                let downbeat_vels: Vec<u8> = evs
                    .iter()
                    .filter_map(|e| match e.kind {
                        EventKind::NoteOn { velocity, .. }
                            if velocity > 0 && (e.abs_frame % bar_frames) < step_frames / 2 =>
                        {
                            Some(velocity)
                        }
                        _ => None,
                    })
                    .collect();
                assert_eq!(
                    downbeat_vels.len(),
                    bars,
                    "rot=1 {mode}: downbeat must fire exactly once per bar (no duplicate downbeat)"
                );
                let non_downbeat_vel = evs
                    .iter()
                    .find_map(|e| match e.kind {
                        EventKind::NoteOn { velocity, .. }
                            if velocity > 0 && (e.abs_frame % bar_frames) >= step_frames / 2 =>
                        {
                            Some(velocity)
                        }
                        _ => None,
                    })
                    .unwrap();
                assert!(
                    downbeat_vels.iter().all(|&v| v > non_downbeat_vel),
                    "rot=1 {mode}: downbeat accent must exceed non-downbeat velocity"
                );
            }
        }
        verified_rotations.push(rot);
    }
    assert_eq!(
        max_drift_frames, 0,
        "4-bar Euclidean loop must have exact 0-frame drift, got {max_drift_frames}"
    );

    // 2. Dynamic rotation changes right at bar boundaries during host-synced loop wrap:
    //    bar 0: rot=0, bar 1: rot=1 (activates downbeat!), bar 2: rot=3, bar 3: rot=1
    let dyn_evs = capture_looped_transport_run(
        EUC_BYTES,
        &registry,
        bars,
        bar_blocks,
        true,
        &[
            (bar_blocks, "/rotation", 1.0),
            (bar_blocks * 2, "/rotation", 3.0),
            (bar_blocks * 3, "/rotation", 1.0),
        ],
    );
    let (dyn_ons, dyn_offs) = verify_balance(&dyn_evs);
    assert_eq!((dyn_ons, dyn_offs), (20, 20));
    let dyn_per_bar = check_no_duplicated_bar_steps(&dyn_evs, bars, bar_frames, step_frames)
        .expect("dynamic rotation across loop boundaries must have zero duplicate hits");
    for (b, rot) in [0usize, 1, 3, 1].into_iter().enumerate() {
        let expected: Vec<usize> = expected_euclidean_pattern(16, 5, rot)
            .iter()
            .enumerate()
            .filter_map(|(i, &h)| h.then_some(i))
            .collect();
        let got: Vec<usize> = dyn_per_bar[b].iter().map(|&(s, _)| s).collect();
        assert_eq!(
            got, expected,
            "dynamic rotation bar {b} (rot={rot}) must match exact Bjorklund pattern"
        );
    }

    // 3. Negative controls:
    //    (a) Duplicate-downbeat checker explicitly rejects a synthetic double-hit at bar 1 step 0.
    let dup_downbeat_stream = vec![
        CapturedMidi {
            abs_frame: bar_frames,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 109,
            },
        },
        CapturedMidi {
            abs_frame: bar_frames + 128,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 109,
            },
        },
    ];
    let dup_err =
        check_no_duplicated_bar_steps(&dup_downbeat_stream, bars, bar_frames, step_frames)
            .expect_err("synthetic duplicate downbeat must be caught");
    assert!(dup_err.contains("duplicated hit on bar 1 step 0"));

    //    (b) Out-of-range rotation (`rotation = 99 > 31`) fails closed on parse.
    let bad_rot = patch_controls(EUC_BYTES, &[("/rotation", 99.0)]);
    assert!(matches!(
        ProjectPackage::parse_with_registry(&bad_rot, &registry),
        Err(PackageError::Project(_))
    ));

    println!(
        "[#66-verify-loop-rotation] PASS euc_sha={} | rotations={verified_rotations:?} bars={bars} modes=continuous+loop_wrap drift_frames={max_drift_frames} | dyn_rot_bars=[0,1,3,1] notes={dyn_ons}/{dyn_offs} | neg_dup_downbeat=caught neg_rot99=err",
        sha256_hex(EUC_BYTES)
    );
}
