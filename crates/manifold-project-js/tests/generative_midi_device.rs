//! Deterministic generative MIDI device proof (`#65`, built on `#46`).
//!
//! Exercises `pulse-seq-midi.manifold.json` (`manifold/step-sequencer` ->
//! `midi-merge` -> `midi-output` + `manifold/bowed-string` preview) across:
//! 1. Deterministic MIDI capture via `NativeProcessor::midi_output_events()`,
//!    monotonic sample-offset ordering, and two-run MIDI + PCM SHA-256 parity.
//! 2. Balanced `NoteOn` / `NoteOff` accounting (zero stuck notes, zero orphan
//!    note-offs) after stopping playback cleanly (`play = 0`).
//! 3. `EventKind::Panic` propagation through `midi-output` and immediate
//!    preview-voice silencing.
//! 4. Loop/seek reset (`reset_processing()` + host-synced `TransportState`
//!    bar loop) reproducing identical MIDI event streams and preview PCM.
//! 5. Versioned negative refusal fixture (`tempo = 999 BPM`) and resource cap.

use std::collections::BTreeMap;
use std::sync::Arc;

use manifold_core::TransportState;
use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::packs::register_official_packs;
use manifold_native::parameters::{HOST_SLOT_BASE, HostSurface, TimedAutomation, host_slots};
use manifold_native::project::NativeProject;
use manifold_native::resource_budget::{
    ResourceBudgetError, ResourceCategory, ResourceLedger, ResourceLimits,
};
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::Value;

const PULSE_SEQ_BYTES: &[u8] = include_bytes!("fixtures/pulse-seq-midi.manifold.json");
const INVALID_SEQ_BYTES: &[u8] =
    include_bytes!("fixtures/pulse-seq-midi-invalid-refusal.manifold.json");

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn midi_input_node_id(project_bytes: &[u8]) -> u64 {
    let doc: Value = serde_json::from_slice(project_bytes).expect("project json");
    doc["signal"]["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .find(|n| n["type"] == "midi-input")
        .and_then(|n| n["id"].as_u64())
        .expect("midi-input node")
}

fn host_slot_for_path(project_bytes: &[u8], path: &str) -> u32 {
    let doc: Value = serde_json::from_slice(project_bytes).expect("project json");
    let ep = doc["endpoints"]
        .as_array()
        .expect("endpoints")
        .iter()
        .find(|e| e["path"].as_str() == Some(path))
        .unwrap_or_else(|| panic!("missing endpoint {path}"));
    let node_id = ep["nodeId"].as_u64().unwrap();
    let param_id = ep["id"].as_u64().unwrap();
    doc["hostBindings"]
        .as_array()
        .expect("hostBindings")
        .iter()
        .find(|b| b["nodeId"].as_u64() == Some(node_id) && b["id"].as_u64() == Some(param_id))
        .and_then(|b| b["slot"].as_u64())
        .expect("host slot") as u32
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

#[derive(Debug, Clone, PartialEq)]
struct CapturedMidi {
    abs_frame: usize,
    kind: EventKind,
}

fn capture_midi_and_pcm(
    pkg: &ProjectPackage,
    play_blocks: usize,
    stop_tail_blocks: usize,
    use_host_transport: bool,
) -> (Vec<CapturedMidi>, Vec<f32>) {
    let project =
        NativeProject::parse_with_registry(pkg.state(), pkg.registry()).expect("parse project");
    let play_slot = host_slot_for_path(pkg.state(), "/play");
    let slots = host_slots(&project, HostSurface::Exported);
    let play_param = slots[&(play_slot as usize)].expect("play slot bound");
    let mut prepared = project
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare");

    let total_blocks = play_blocks + stop_tail_blocks;
    let mut captured = Vec::new();
    let mut pcm = Vec::with_capacity(total_blocks * BLOCK_FRAMES * 2);
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];

    for b in 0..total_blocks {
        let base_frame = b * BLOCK_FRAMES;
        if use_host_transport {
            let ppq = (base_frame as f64 / f64::from(SAMPLE_RATE)) * 2.0; // 120 BPM = 2 beats/sec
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
        let auto = if b == play_blocks {
            vec![TimedAutomation {
                offset: 0,
                id: u64::from(HOST_SLOT_BASE) + u64::from(play_slot),
                normalized: play_param.to_normalized(0.0).unwrap(),
            }]
        } else {
            Vec::new()
        };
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

        let mut prev_block_offset = 0usize;
        for (idx, ev) in prepared.processor.midi_output_events().iter().enumerate() {
            assert!(
                ev.offset < BLOCK_FRAMES,
                "MIDI event offset {} out of block bounds {BLOCK_FRAMES}",
                ev.offset
            );
            if idx > 0 {
                assert!(
                    ev.offset >= prev_block_offset,
                    "MIDI offsets must be monotonically non-decreasing within block"
                );
            }
            prev_block_offset = ev.offset;
            captured.push(CapturedMidi {
                abs_frame: base_frame + ev.offset,
                kind: ev.kind,
            });
        }

        for i in 0..BLOCK_FRAMES {
            pcm.push(out_planar[i]);
            pcm.push(out_planar[BLOCK_FRAMES + i]);
        }
    }

    (captured, pcm)
}

fn verify_balanced_and_ordered(events: &[CapturedMidi]) -> (usize, usize) {
    let mut prev_frame = 0usize;
    let mut active: BTreeMap<(u8, u8), usize> = BTreeMap::new();
    let mut note_ons = 0usize;
    let mut note_offs = 0usize;
    for (idx, ev) in events.iter().enumerate() {
        if idx > 0 {
            assert!(
                ev.abs_frame >= prev_frame,
                "global MIDI timestamp must be monotonically non-decreasing ({} < {})",
                ev.abs_frame,
                prev_frame
            );
        }
        prev_frame = ev.abs_frame;
        match ev.kind {
            EventKind::NoteOn {
                channel,
                note,
                velocity,
            } if velocity > 0 => {
                note_ons += 1;
                *active.entry((channel, note)).or_insert(0) += 1;
            }
            EventKind::NoteOn {
                channel,
                note,
                velocity: 0,
            }
            | EventKind::NoteOff { channel, note } => {
                note_offs += 1;
                let entry = active.get_mut(&(channel, note)).unwrap_or_else(|| {
                    panic!(
                        "unmatched NoteOff for ch={channel} note={note} at frame {}",
                        ev.abs_frame
                    )
                });
                *entry -= 1;
                if *entry == 0 {
                    active.remove(&(channel, note));
                }
            }
            _ => {}
        }
    }
    assert!(
        active.is_empty(),
        "stuck notes remained active at end of capture: {active:?}"
    );
    assert_eq!(note_ons, note_offs, "NoteOn/NoteOff counts must match");
    (note_ons, note_offs)
}

#[test]
fn deterministic_midi_capture_ordering_balance_and_loop_seek_reset() {
    let registry = full_registry();
    let pkg = ProjectPackage::parse_with_registry(PULSE_SEQ_BYTES, &registry)
        .expect("parse pulse-seq-midi");

    // 1. Two independent runs over 1 bar (750 blocks = 96,000 frames = 2.0 s @ 120 BPM)
    //    plus 4 stop-tail blocks must produce IDENTICAL MIDI events and bit-exact PCM.
    let (ev_a, pcm_a) = capture_midi_and_pcm(&pkg, 750, 4, false);
    let (ev_b, pcm_b) = capture_midi_and_pcm(&pkg, 750, 4, false);
    assert_eq!(
        ev_a, ev_b,
        "two fresh runs must emit identical deterministic MIDI event streams"
    );
    let (note_ons, note_offs) = verify_balanced_and_ordered(&ev_a);
    assert!(
        note_ons >= 12,
        "1 bar of 16th-note step sequencer must emit >= 12 notes, got {note_ons}"
    );
    assert!(
        rms(&pcm_a) > 1e-3,
        "preview voice must render audible output"
    );
    let sha_a = pcm_sha256(&pcm_a);
    assert_eq!(sha_a, pcm_sha256(&pcm_b));

    // 2. Host-synced transport mode (`TransportState`) also produces deterministic,
    //    balanced MIDI output.
    let (sync_a, sync_pcm_a) = capture_midi_and_pcm(&pkg, 750, 4, true);
    let (sync_b, sync_pcm_b) = capture_midi_and_pcm(&pkg, 750, 4, true);
    assert_eq!(sync_a, sync_b);
    let (sync_ons, sync_offs) = verify_balanced_and_ordered(&sync_a);
    assert!(sync_ons >= 12 && sync_ons == sync_offs);
    assert_eq!(pcm_sha256(&sync_pcm_a), pcm_sha256(&sync_pcm_b));

    // 3. Loop/seek reset (`reset_processing()`) on a single live processor instance:
    //    run 1 bar -> stop cleanly -> reset_processing() -> re-enable play -> run 1 bar
    //    must reproduce the EXACT same MIDI event stream and bit-exact preview PCM!
    let project = NativeProject::parse_with_registry(pkg.state(), &registry).unwrap();
    let play_slot = host_slot_for_path(pkg.state(), "/play");
    let slots = host_slots(&project, HostSurface::Exported);
    let play_param = slots[&(play_slot as usize)].expect("play slot");
    let mut prepared = project
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .unwrap();
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];

    let run_loop_pass = |proc: &mut manifold_native::NativeProcessor,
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
            .expect("process loop pass");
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

    let (loop1_ev, loop1_pcm) = run_loop_pass(&mut prepared.processor, &mut out_planar);
    prepared.processor.reset_processing();
    let (loop2_ev, loop2_pcm) = run_loop_pass(&mut prepared.processor, &mut out_planar);
    assert_eq!(loop1_ev, loop2_ev, "loop/seek reset must replay exact MIDI");
    assert_eq!(
        pcm_sha256(&loop1_pcm),
        pcm_sha256(&loop2_pcm),
        "loop/seek reset must replay bit-exact preview PCM"
    );

    println!(
        "[#65] PASS generative MIDI: fixture_sha={} | note_ons={note_ons} note_offs={note_offs} | synced_notes={sync_ons} | loop_reset_exact=true | preview_pcm_sha={sha_a}",
        sha256_hex(PULSE_SEQ_BYTES)
    );
}

#[test]
fn panic_clears_active_sound_and_negative_refusals_fail_closed() {
    let registry = full_registry();
    let pkg = ProjectPackage::parse_with_registry(PULSE_SEQ_BYTES, &registry)
        .expect("parse pulse-seq-midi");
    let project = NativeProject::parse_with_registry(pkg.state(), &registry).unwrap();
    let midi_in = midi_input_node_id(pkg.state());
    let play_slot = host_slot_for_path(pkg.state(), "/play");
    let slots = host_slots(&project, HostSurface::Exported);
    let play_param = slots[&(play_slot as usize)].expect("play slot");
    let mut prepared = project
        .prepare_patchable_with_state(SAMPLE_RATE, BLOCK_FRAMES)
        .unwrap();
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];

    // 1. Run 40 blocks so notes are actively generating and preview voice is sounding.
    let mut active_pcm = Vec::new();
    for _ in 0..40 {
        out_planar.fill(0.0);
        prepared
            .processor
            .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &[])
            .unwrap();
        for i in 0..BLOCK_FRAMES {
            active_pcm.push(out_planar[i]);
            active_pcm.push(out_planar[BLOCK_FRAMES + i]);
        }
    }
    assert!(
        rms(&active_pcm) > 1e-3,
        "preview voice must be sounding before Panic"
    );

    // 2. Fire EventKind::Panic + stop play: Panic must propagate through midi-output
    //    AND silence the preview voice immediately.
    let panic_ev = [TimedEvent {
        offset: 0,
        node: midi_in,
        kind: EventKind::Panic,
    }];
    let stop_auto = [TimedAutomation {
        offset: 0,
        id: u64::from(HOST_SLOT_BASE) + u64::from(play_slot),
        normalized: play_param.to_normalized(0.0).unwrap(),
    }];
    out_planar.fill(0.0);
    prepared
        .processor
        .process_io_planar_host_automated(
            &[],
            &mut out_planar,
            BLOCK_FRAMES,
            BLOCK_FRAMES,
            &panic_ev,
            &stop_auto,
        )
        .expect("process panic block");
    let saw_panic = prepared
        .processor
        .midi_output_events()
        .iter()
        .any(|e| matches!(e.kind, EventKind::Panic));
    assert!(
        saw_panic,
        "EventKind::Panic must be forwarded through midi-output"
    );

    let mut post_panic = Vec::new();
    for _ in 0..8 {
        out_planar.fill(0.0);
        prepared
            .processor
            .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &[])
            .unwrap();
        for i in 0..BLOCK_FRAMES {
            post_panic.push(out_planar[i]);
            post_panic.push(out_planar[BLOCK_FRAMES + i]);
        }
    }
    assert!(
        rms(&post_panic) < 1e-4,
        "Panic must silence active preview voice immediately, got rms={}",
        rms(&post_panic)
    );

    // 3. Versioned negative refusal fixture (`tempo = 999 BPM`) fails closed on parse.
    let err = ProjectPackage::parse_with_registry(INVALID_SEQ_BYTES, &registry)
        .expect_err("out-of-range tempo=999 fixture must fail closed");
    assert!(
        matches!(err, PackageError::Project(_)),
        "expected PackageError::Project, got {err:?}"
    );

    // 4. Resource budget refusal before activation (`#46` integration).
    let (_, audio) = pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare");
    let charge = audio.resource_charge(1, 32 * 1024, 128 * 1024);
    let mut tight = ResourceLedger::new(
        ResourceLimits::with_total_bytes(1024),
        ResourceLimits::with_total_bytes(2048),
    );
    assert!(matches!(
        tight.admit(1, charge),
        Err(ResourceBudgetError::PerInstanceLimitExceeded {
            category: ResourceCategory::TotalBytes,
            ..
        })
    ));
}
