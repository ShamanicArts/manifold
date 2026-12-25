//! Seeded Turing-style generative sequencing proof (`#67`, follow-on to `#65`).
//!
//! Verifies `turing-motif-midi.manifold.json` (`manifold/turing-machine` ->
//! `midi-merge` -> `midi-output` + preview voice) across:
//! 1. Seeded deterministic evolution (`lock = 0.5`): two cold runs produce
//!    100% identical evolving MIDI streams & preview PCM, while cycles 1..4
//!    genuinely mutate (cycle 1 != cycle 3).
//! 2. Probability/lock contrast: `lock = 1.0` repeats the exact 8-step motif
//!    identically across every cycle (`cycle 0 == cycle 1 == cycle 2 == cycle 3`);
//!    `lock = 0.0` mutates maximally while remaining deterministic from seed.
//! 3. Live mid-run lock capture: start evolving (`lock = 0.25`) during bar 1,
//!    engage `lock = 1.0` via `TimedAutomation` at bar 2, and prove the evolved
//!    8-step motif freezes cleanly and repeats identically across subsequent cycles!
//! 4. Loop/restart replay (`reset_processing()` on locked motif + cold reopen
//!    seed replay) + exact NoteOn/NoteOff balance + versioned `lock = 5.0` refusal.

use std::collections::BTreeMap;
use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::EventKind;
use manifold_native::packs::register_official_packs;
use manifold_native::parameters::{HOST_SLOT_BASE, HostSurface, TimedAutomation, host_slots};
use manifold_native::project::NativeProject;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::Value;

const TURING_BYTES: &[u8] = include_bytes!("fixtures/turing-motif-midi.manifold.json");
const TURING_INVALID_BYTES: &[u8] =
    include_bytes!("fixtures/turing-motif-invalid-refusal.manifold.json");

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

#[derive(Debug, Clone, PartialEq)]
struct CapturedMidi {
    abs_frame: usize,
    kind: EventKind,
}

fn capture_run(
    pkg_bytes: &[u8],
    registry: &Arc<NodeRegistry>,
    play_blocks: usize,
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

fn verify_balance_and_extract_notes(events: &[CapturedMidi]) -> Vec<(u8, u8)> {
    let mut prev = 0usize;
    let mut active: BTreeMap<(u8, u8), usize> = BTreeMap::new();
    let mut notes = Vec::new();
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
                notes.push((note, velocity));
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
    notes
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
fn turing_seeded_evolution_probability_lock_and_replay() {
    let registry = full_registry();
    // 2 bars of 16th-notes at 120 BPM = 32 steps = four 8-step cycles = 1,500 blocks.
    let two_bar_blocks = 1_500usize;

    // 1. Seeded deterministic evolution (`lock = 0.5`): two fresh runs produce 100%
    //    identical evolving MIDI streams & preview PCM, while cycles genuinely evolve.
    let (ev_evo_a, pcm_evo_a) = capture_run(TURING_BYTES, &registry, two_bar_blocks, &[]);
    let (ev_evo_b, pcm_evo_b) = capture_run(TURING_BYTES, &registry, two_bar_blocks, &[]);
    assert_eq!(
        ev_evo_a, ev_evo_b,
        "seeded Turing evolution must be 100% deterministic across cold runs"
    );
    assert_eq!(pcm_sha256(&pcm_evo_a), pcm_sha256(&pcm_evo_b));
    let evo_notes = verify_balance_and_extract_notes(&ev_evo_a);
    assert_eq!(evo_notes.len(), 32);
    assert_ne!(
        evo_notes[0..8],
        evo_notes[16..24],
        "evolving motif (lock=0.5) must mutate across 8-step cycles"
    );

    // 2. Full lock (`lock = 1.0`): exact 8-step motif repeats identically across all 4 cycles!
    let locked_bytes = patch_controls(TURING_BYTES, &[("/lock", 1.0)]);
    let (ev_locked, pcm_locked) = capture_run(&locked_bytes, &registry, two_bar_blocks, &[]);
    let locked_notes = verify_balance_and_extract_notes(&ev_locked);
    assert_eq!(locked_notes.len(), 32);
    for c in 1..4 {
        assert_eq!(
            locked_notes[0..8],
            locked_notes[c * 8..(c + 1) * 8],
            "lock=1.0 must repeat exact 8-step motif across cycle {c}"
        );
    }

    // 3. Full probability (`lock = 0.0`): diverges from both locked and lock=0.5 while staying
    //    deterministic across two fresh runs.
    let free_bytes = patch_controls(TURING_BYTES, &[("/lock", 0.0)]);
    let (ev_free_a, _) = capture_run(&free_bytes, &registry, two_bar_blocks, &[]);
    let (ev_free_b, _) = capture_run(&free_bytes, &registry, two_bar_blocks, &[]);
    assert_eq!(ev_free_a, ev_free_b);
    let free_notes = verify_balance_and_extract_notes(&ev_free_a);
    assert_eq!(free_notes.len(), 32);
    assert_ne!(free_notes, locked_notes);
    assert_ne!(free_notes, evo_notes);

    // 4. Mid-run lock engagement: evolve freely at `lock = 0.25` for bar 1 (steps 0..16),
    //    then engage `lock = 1.0` at block 750 (start of bar 2) and prove cycles 2 & 3
    //    (steps 16..24 vs 24..32) repeat the captured evolved motif identically!
    let low_lock_bytes = patch_controls(TURING_BYTES, &[("/lock", 0.25)]);
    let (ev_midlock, _) = capture_run(
        &low_lock_bytes,
        &registry,
        two_bar_blocks,
        &[(750, "/lock", 1.0)],
    );
    let midlock_notes = verify_balance_and_extract_notes(&ev_midlock);
    assert_eq!(midlock_notes.len(), 32);
    assert_ne!(
        midlock_notes[0..8],
        midlock_notes[16..24],
        "bar 1 must evolve away from factory motif before lock engages"
    );
    assert_eq!(
        midlock_notes[16..24],
        midlock_notes[24..32],
        "engaging lock=1.0 at bar 2 must freeze and repeat the evolved 8-step motif identically"
    );

    // 5. Loop/restart replay on a single live processor with `lock = 1.0` over a full
    //    2-cycle (16-step) loop: `reset_processing()` replays exact MIDI & preview PCM!
    let locked_pkg = ProjectPackage::parse_with_registry(&locked_bytes, &registry).unwrap();
    let project = NativeProject::parse_with_registry(locked_pkg.state(), &registry).unwrap();
    let play_slot = host_slot_for_path(locked_pkg.state(), "/play");
    let slots = host_slots(&project, HostSurface::Exported);
    let play_param = slots[&(play_slot as usize)].unwrap();
    let mut prepared = project
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .unwrap();
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];

    let run_bar = |proc: &mut manifold_native::NativeProcessor,
                   out_planar: &mut [f32; BLOCK_FRAMES * 2]|
     -> (Vec<CapturedMidi>, Vec<f32>) {
        let mut evs = Vec::new();
        let mut pcm = Vec::new();
        for b in 0..754 {
            let auto = if b == 0 {
                vec![TimedAutomation {
                    offset: 0,
                    id: u64::from(HOST_SLOT_BASE) + u64::from(play_slot),
                    normalized: play_param.to_normalized(1.0).unwrap(),
                }]
            } else if b == 750 {
                vec![TimedAutomation {
                    offset: 0,
                    id: u64::from(HOST_SLOT_BASE) + u64::from(play_slot),
                    normalized: play_param.to_normalized(0.0).unwrap(),
                }]
            } else {
                Vec::new()
            };
            out_planar.fill(0.0);
            proc.process_io_planar_host_automated(
                &[],
                out_planar,
                BLOCK_FRAMES,
                BLOCK_FRAMES,
                &[],
                &auto,
            )
            .unwrap();
            for ev in proc.midi_output_events() {
                evs.push(CapturedMidi {
                    abs_frame: b * BLOCK_FRAMES + ev.offset,
                    kind: ev.kind,
                });
            }
            for i in 0..BLOCK_FRAMES {
                pcm.push(out_planar[i]);
                pcm.push(out_planar[BLOCK_FRAMES + i]);
            }
        }
        (evs, pcm)
    };

    let (pass1_ev, pass1_pcm) = run_bar(&mut prepared.processor, &mut out_planar);
    prepared.processor.reset_processing();
    let (pass2_ev, pass2_pcm) = run_bar(&mut prepared.processor, &mut out_planar);
    assert_eq!(
        pass1_ev, pass2_ev,
        "locked motif loop reset must replay exact MIDI"
    );
    assert_eq!(
        pcm_sha256(&pass1_pcm),
        pcm_sha256(&pass2_pcm),
        "locked motif loop reset must replay bit-exact preview PCM"
    );

    println!(
        "[#67] PASS Turing: locked_8step={:?} | evo_c0_ne_c2=true | midrun_lock_froze=true | reset_replay_exact=true | locked_pcm_sha={}",
        &locked_notes[0..8],
        pcm_sha256(&pcm_locked)
    );
}

#[test]
fn turing_invalid_lock_fixture_refused() {
    let registry = full_registry();
    let err = ProjectPackage::parse_with_registry(TURING_INVALID_BYTES, &registry)
        .expect_err("out-of-range lock=5.0 fixture must fail closed");
    assert!(
        matches!(err, PackageError::Project(_)),
        "expected PackageError::Project, got {err:?}"
    );
}

fn capture_partitioned_turing(
    pkg_bytes: &[u8],
    registry: &Arc<NodeRegistry>,
    play_frames: usize,
    partition: &[usize],
    pre_roll_evolving_frames: usize,
) -> (Vec<CapturedMidi>, Vec<f32>) {
    let pkg = ProjectPackage::parse_with_registry(pkg_bytes, registry).expect("parse pkg");
    let project = NativeProject::parse_with_registry(pkg.state(), registry).expect("parse proj");
    let play_slot = host_slot_for_path(pkg.state(), "/play");
    let lock_slot = host_slot_for_path(pkg.state(), "/lock");
    let slots = host_slots(&project, HostSurface::Exported);
    let play_param = slots[&(play_slot as usize)].unwrap();
    let lock_param = slots[&(lock_slot as usize)].unwrap();
    let max_block = partition.iter().copied().max().unwrap_or(BLOCK_FRAMES);
    let mut prepared = project
        .prepare_patchable_with_state(SAMPLE_RATE, max_block)
        .expect("prepare partitioned turing");

    let mut out_planar = vec![0.0f32; max_block * 2];

    // Optional deterministic pre-roll at lock=0.0 to advance internal (rng, reg) seed state
    // away from factory (0xFACE_B00C, 0b1011_0100_1101_0010), followed by reset_processing()
    // which zeroes beat_phase/last_step while preserving the new (rng, reg) seed!
    if pre_roll_evolving_frames > 0 {
        let mut pre_pos = 0usize;
        let mut pre_idx = 0usize;
        while pre_pos < pre_roll_evolving_frames {
            let chunk = BLOCK_FRAMES.min(pre_roll_evolving_frames - pre_pos);
            let auto = if pre_idx == 0 {
                vec![TimedAutomation {
                    offset: 0,
                    id: u64::from(HOST_SLOT_BASE) + u64::from(lock_slot),
                    normalized: lock_param.to_normalized(0.0).unwrap(),
                }]
            } else {
                Vec::new()
            };
            out_planar[..chunk * 2].fill(0.0);
            prepared
                .processor
                .process_io_planar_host_automated(
                    &[],
                    &mut out_planar[..chunk * 2],
                    chunk,
                    chunk,
                    &[],
                    &auto,
                )
                .expect("pre-roll process");
            pre_pos += chunk;
            pre_idx += 1;
        }
        // Reset playback clock & preview voice while retaining evolved (rng, reg) seed,
        // then restore authored lock=0.5 for the captured pass.
        prepared.processor.reset_processing();
        let restore_auto = vec![TimedAutomation {
            offset: 0,
            id: u64::from(HOST_SLOT_BASE) + u64::from(lock_slot),
            normalized: lock_param.to_normalized(0.5).unwrap(),
        }];
        out_planar[..BLOCK_FRAMES * 2].fill(0.0);
        // Apply lock restoration via reset after setting lock on a 0-step-change setup:
        // process 1 frame with play=0 so beat_phase stays 0 and lock=0.5 takes effect cleanly.
        let mut init_auto = restore_auto;
        init_auto.push(TimedAutomation {
            offset: 0,
            id: u64::from(HOST_SLOT_BASE) + u64::from(play_slot),
            normalized: play_param.to_normalized(0.0).unwrap(),
        });
        prepared
            .processor
            .process_io_planar_host_automated(&[], &mut out_planar[..2], 1, 1, &[], &init_auto)
            .expect("restore lock");
        prepared.processor.reset_processing();
    }

    let stop_tail = 512usize;
    let total_frames = play_frames + stop_tail;
    let mut events = Vec::new();
    let mut pcm = Vec::with_capacity(total_frames * 2);
    let mut pos = 0usize;
    let mut step_idx = 0usize;
    let mut stopped = false;

    while pos < total_frames {
        let chunk = partition[step_idx % partition.len()].min(total_frames - pos);
        let mut auto = Vec::new();
        if pos == 0 && pre_roll_evolving_frames > 0 {
            auto.push(TimedAutomation {
                offset: 0,
                id: u64::from(HOST_SLOT_BASE) + u64::from(play_slot),
                normalized: play_param.to_normalized(1.0).unwrap(),
            });
        }
        if pos >= play_frames && !stopped {
            stopped = true;
            auto.push(TimedAutomation {
                offset: 0,
                id: u64::from(HOST_SLOT_BASE) + u64::from(play_slot),
                normalized: play_param.to_normalized(0.0).unwrap(),
            });
        }

        out_planar[..chunk * 2].fill(0.0);
        prepared
            .processor
            .process_io_planar_host_automated(
                &[],
                &mut out_planar[..chunk * 2],
                chunk,
                chunk,
                &[],
                &auto,
            )
            .expect("process partitioned turing");

        for ev in prepared.processor.midi_output_events() {
            assert!(ev.offset < chunk);
            events.push(CapturedMidi {
                abs_frame: pos + ev.offset,
                kind: ev.kind,
            });
        }
        for i in 0..chunk {
            pcm.push(out_planar[i]);
            pcm.push(out_planar[chunk + i]);
        }
        pos += chunk;
        step_idx += 1;
    }

    (events, pcm)
}

#[test]
fn turing_fixed_seed_replay_across_host_block_partitions_with_different_seed_negative_control() {
    let registry = full_registry();
    // 2 bars of 16th notes @ 120 BPM = 192,000 frames = 32 steps (4 x 8-step cycles).
    let play_frames = 192_000usize;
    let partitions: [(&str, &[usize]); 4] = [
        ("uniform_128", &[128]),
        ("uniform_64", &[64]),
        ("irregular_a", &[19, 64, 113, 29, 128, 7]),
        ("irregular_b", &[31, 97, 53, 128]),
    ];

    let locked_bytes = patch_controls(TURING_BYTES, &[("/lock", 1.0)]);

    // 1. Fixed factory seed replay across all 4 host block partitions for BOTH evolving
    //    (`lock = 0.5`) and locked (`lock = 1.0`) modes.
    let mut evo_ref_notes = Vec::new();
    let mut max_frame_delta = 0usize;
    for (mode_name, pkg_bytes) in [
        ("evolving_lock05", TURING_BYTES),
        ("locked_lock10", locked_bytes.as_slice()),
    ] {
        let (ref_ev_a, ref_pcm_a) =
            capture_partitioned_turing(pkg_bytes, &registry, play_frames, partitions[0].1, 0);
        let (ref_ev_b, ref_pcm_b) =
            capture_partitioned_turing(pkg_bytes, &registry, play_frames, partitions[0].1, 0);
        assert_eq!(ref_ev_a, ref_ev_b);
        assert_eq!(pcm_sha256(&ref_pcm_a), pcm_sha256(&ref_pcm_b));
        let ref_notes = verify_balance_and_extract_notes(&ref_ev_a);
        assert_eq!(ref_notes.len(), 32, "{mode_name}: expected 32 notes");
        let ref_frames: Vec<usize> = ref_ev_a
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::NoteOn { velocity, .. } if velocity > 0 => Some(e.abs_frame),
                _ => None,
            })
            .collect();

        if mode_name == "evolving_lock05" {
            evo_ref_notes = ref_notes.clone();
        }

        for &(label, part) in &partitions[1..] {
            let (ev1, pcm1) =
                capture_partitioned_turing(pkg_bytes, &registry, play_frames, part, 0);
            let (ev2, pcm2) =
                capture_partitioned_turing(pkg_bytes, &registry, play_frames, part, 0);
            // Within each partition, repeated fixed-seed runs are 100% bit-exact.
            assert_eq!(ev1, ev2, "{mode_name}/{label}: repeated MIDI must match");
            assert_eq!(
                pcm_sha256(&pcm1),
                pcm_sha256(&pcm2),
                "{mode_name}/{label}: repeated preview PCM must be bit-exact"
            );

            // Across partitions, exact (note, velocity) sequence MUST match 32/32!
            let notes = verify_balance_and_extract_notes(&ev1);
            assert_eq!(
                notes, ref_notes,
                "{mode_name}/{label}: fixed-seed note/velocity sequence must be invariant across host block partitions"
            );

            let on_frames: Vec<usize> = ev1
                .iter()
                .filter_map(|e| match e.kind {
                    EventKind::NoteOn { velocity, .. } if velocity > 0 => Some(e.abs_frame),
                    _ => None,
                })
                .collect();
            for (&a, &b) in ref_frames.iter().zip(&on_frames) {
                max_frame_delta = max_frame_delta.max(a.abs_diff(b));
            }
        }
    }
    assert!(
        max_frame_delta <= BLOCK_FRAMES,
        "block-boundary step quantization delta must stay <= {BLOCK_FRAMES} frames, got {max_frame_delta}"
    );

    // 2. Different-seed negative control:
    //    `manifold/turing-machine` initializes a fixed factory seed (`0xFACE_B00C` /
    //    `0b1011_0100_1101_0010`) with no public seed parameter; advancing internal `(rng, reg)`
    //    by 1 bar (96,000 frames) at `lock = 0.0` then calling `reset_processing()` establishes
    //    a genuinely different internal PRNG/register seed state!
    let (diff_ev_128, _) = capture_partitioned_turing(
        TURING_BYTES,
        &registry,
        play_frames,
        partitions[0].1,
        96_000,
    );
    let (diff_ev_irreg, _) = capture_partitioned_turing(
        TURING_BYTES,
        &registry,
        play_frames,
        partitions[2].1,
        96_000,
    );
    let diff_notes_128 = verify_balance_and_extract_notes(&diff_ev_128);
    let diff_notes_irreg = verify_balance_and_extract_notes(&diff_ev_irreg);
    assert_eq!(diff_notes_128.len(), 32);
    assert_eq!(
        diff_notes_128, diff_notes_irreg,
        "different-seed run must itself replay identically across host block partitions"
    );
    let differing_steps = evo_ref_notes
        .iter()
        .zip(&diff_notes_128)
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        differing_steps >= 12,
        "different internal seed must diverge strongly from factory seed ({differing_steps}/32 steps differed)"
    );

    // 3. Second negative control: altering register length (`length = 12` vs `8`) produces
    //    a distinct evolving sequence while also remaining partition-invariant.
    let len12_bytes = patch_controls(TURING_BYTES, &[("/length", 12.0)]);
    let (len12_128, _) =
        capture_partitioned_turing(&len12_bytes, &registry, play_frames, partitions[0].1, 0);
    let (len12_irreg, _) =
        capture_partitioned_turing(&len12_bytes, &registry, play_frames, partitions[2].1, 0);
    let len12_notes_128 = verify_balance_and_extract_notes(&len12_128);
    let len12_notes_irreg = verify_balance_and_extract_notes(&len12_irreg);
    assert_eq!(len12_notes_128, len12_notes_irreg);
    assert_ne!(len12_notes_128, evo_ref_notes);

    println!(
        "[#67-verify-seed-partitions] PASS turing_sha={} | partitions=4 (128,64,irreg_a,irreg_b) modes=lock05+lock10 notes=32/32_exact max_frame_delta={max_frame_delta} | neg_diff_seed_differing={differing_steps}/32 neg_diff_seed_partition_exact=true",
        sha256_hex(TURING_BYTES)
    );
}
