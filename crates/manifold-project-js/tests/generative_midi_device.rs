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

/// Checks that for every identical `(abs_frame, channel, note)` where both a
/// note-off and a note-on occur, the note-off strictly precedes the note-on.
/// Returns the count of verified same-tick same-note retriggers.
fn verify_same_tick_retrigger_order(events: &[CapturedMidi]) -> Result<usize, String> {
    let mut retriggers = 0usize;
    let mut i = 0usize;
    while i < events.len() {
        let frame = events[i].abs_frame;
        let mut j = i + 1;
        while j < events.len() && events[j].abs_frame == frame {
            j += 1;
        }
        // Group same-frame events by (channel, note) preserving relative order.
        let mut by_key: BTreeMap<(u8, u8), Vec<bool>> = BTreeMap::new();
        for ev in &events[i..j] {
            match ev.kind {
                EventKind::NoteOn {
                    channel,
                    note,
                    velocity,
                } if velocity > 0 => {
                    by_key.entry((channel, note)).or_default().push(true);
                }
                EventKind::NoteOn {
                    channel,
                    note,
                    velocity: 0,
                }
                | EventKind::NoteOff { channel, note } => {
                    by_key.entry((channel, note)).or_default().push(false);
                }
                _ => {}
            }
        }
        for ((ch, note), kinds) in by_key {
            if kinds.len() >= 2 {
                let has_off = kinds.contains(&false);
                let has_on = kinds.contains(&true);
                if has_off && has_on {
                    // Every NoteOff for this pitch at this tick must precede every NoteOn.
                    let mut saw_on = false;
                    for is_on in kinds {
                        if is_on {
                            saw_on = true;
                        } else if saw_on {
                            return Err(format!(
                                "same-tick retrigger violation at frame {frame} ch={ch} note={note}: NoteOn preceded NoteOff"
                            ));
                        }
                    }
                    retriggers += 1;
                }
            }
        }
        i = j;
    }
    Ok(retriggers)
}

fn render_external_midi_partitioned(
    pkg: &ProjectPackage,
    schedule: &[(usize, EventKind)],
    total_frames: usize,
    partition: &[usize],
) -> (Vec<CapturedMidi>, Vec<f32>) {
    let project =
        NativeProject::parse_with_registry(pkg.state(), pkg.registry()).expect("parse project");
    let midi_in = midi_input_node_id(pkg.state());
    let play_slot = host_slot_for_path(pkg.state(), "/play");
    let slots = host_slots(&project, HostSurface::Exported);
    let play_param = slots[&(play_slot as usize)].expect("play slot bound");
    let max_block = partition.iter().copied().max().unwrap_or(BLOCK_FRAMES);
    let mut prepared = project
        .prepare_patchable_with_state(SAMPLE_RATE, max_block)
        .expect("prepare");

    let mut captured = Vec::new();
    let mut pcm = Vec::with_capacity(total_frames * 2);
    let mut out_planar = vec![0.0f32; max_block * 2];

    let mut pos = 0usize;
    let mut step_idx = 0usize;
    while pos < total_frames {
        let frames = partition[step_idx % partition.len()].min(total_frames - pos);
        let block_end = pos + frames;
        let auto = if pos == 0 {
            vec![TimedAutomation {
                offset: 0,
                id: u64::from(HOST_SLOT_BASE) + u64::from(play_slot),
                normalized: play_param.to_normalized(0.0).unwrap(),
            }]
        } else {
            Vec::new()
        };
        let mut block_events = Vec::new();
        for &(abs_frame, kind) in schedule {
            if abs_frame >= pos && abs_frame < block_end {
                block_events.push(TimedEvent {
                    offset: abs_frame - pos,
                    node: midi_in,
                    kind,
                });
            }
        }
        out_planar[..frames * 2].fill(0.0);
        prepared
            .processor
            .process_io_planar_host_automated(
                &[],
                &mut out_planar[..frames * 2],
                frames,
                frames,
                &block_events,
                &auto,
            )
            .expect("process partitioned");

        let mut prev_off = 0usize;
        for (idx, ev) in prepared.processor.midi_output_events().iter().enumerate() {
            assert!(
                ev.offset < frames,
                "MIDI event offset {} out of block bounds {frames}",
                ev.offset
            );
            if idx > 0 {
                assert!(
                    ev.offset >= prev_off,
                    "MIDI offsets must be monotonically non-decreasing within block"
                );
            }
            prev_off = ev.offset;
            captured.push(CapturedMidi {
                abs_frame: pos + ev.offset,
                kind: ev.kind,
            });
        }
        for i in 0..frames {
            pcm.push(out_planar[i]);
            pcm.push(out_planar[frames + i]);
        }
        pos = block_end;
        step_idx += 1;
    }

    (captured, pcm)
}

fn render_sequencer_retrigger_partitioned(
    pkg: &ProjectPackage,
    total_frames: usize,
    partition: &[usize],
    force_step_overlap: bool,
) -> Vec<CapturedMidi> {
    let project =
        NativeProject::parse_with_registry(pkg.state(), pkg.registry()).expect("parse project");
    let play_slot = host_slot_for_path(pkg.state(), "/play");
    let length_slot = host_slot_for_path(pkg.state(), "/length");
    let slots = host_slots(&project, HostSurface::Exported);
    let play_param = slots[&(play_slot as usize)].expect("play slot bound");
    let length_param = slots[&(length_slot as usize)].expect("length slot bound");
    let max_block = partition.iter().copied().max().unwrap_or(BLOCK_FRAMES);
    let mut prepared = project
        .prepare_patchable_with_state(SAMPLE_RATE, max_block)
        .expect("prepare");

    let stop_tail = 512usize;
    let run_frames = total_frames + stop_tail;
    let mut captured = Vec::new();
    let mut out_planar = vec![0.0f32; max_block * 2];

    let mut pos = 0usize;
    let mut block_idx = 0usize;
    let mut stopped = false;
    while pos < run_frames {
        let frames = partition[block_idx % partition.len()].min(run_frames - pos);
        let playing = pos < total_frames;
        let mut auto = Vec::new();
        if pos == 0 && force_step_overlap {
            // Length=1 repeats pitch 48 on every step so overlapping step advances force
            // same-tick NoteOff(48) + NoteOn(48) inside StepSequencer::process_block.
            auto.push(TimedAutomation {
                offset: 0,
                id: u64::from(HOST_SLOT_BASE) + u64::from(length_slot),
                normalized: length_param.to_normalized(1.0).unwrap(),
            });
        }
        if !playing && !stopped {
            stopped = true;
            auto.push(TimedAutomation {
                offset: 0,
                id: u64::from(HOST_SLOT_BASE) + u64::from(play_slot),
                normalized: play_param.to_normalized(0.0).unwrap(),
            });
        }
        if force_step_overlap {
            // Advance PPQ by 0.25 beats (one 16th-note step) every 2 blocks while gate_rem > 0
            // so StepSequencer emits NoteOff(48) strictly before NoteOn(48) in the same block.
            let step_num = (block_idx / 2) as f64;
            let ppq = step_num * 0.25;
            prepared.processor.set_transport(TransportState {
                valid: true,
                playing,
                tempo_bpm: 120.0,
                ppq_position: ppq,
                bar_start_ppq: (ppq / 4.0).floor() * 4.0,
                time_sig_num: 4,
                time_sig_den: 4,
            });
        }

        out_planar[..frames * 2].fill(0.0);
        prepared
            .processor
            .process_io_planar_host_automated(
                &[],
                &mut out_planar[..frames * 2],
                frames,
                frames,
                &[],
                &auto,
            )
            .expect("process sequencer partitioned");

        let mut prev_off = 0usize;
        for (idx, ev) in prepared.processor.midi_output_events().iter().enumerate() {
            assert!(ev.offset < frames);
            if idx > 0 {
                assert!(ev.offset >= prev_off);
            }
            prev_off = ev.offset;
            captured.push(CapturedMidi {
                abs_frame: pos + ev.offset,
                kind: ev.kind,
            });
        }
        pos += frames;
        block_idx += 1;
    }

    captured
}

#[test]
fn same_tick_note_off_retrigger_ordering_across_irregular_block_splits() {
    let registry = full_registry();
    let pkg = ProjectPackage::parse_with_registry(PULSE_SEQ_BYTES, &registry)
        .expect("parse pulse-seq-midi");

    let partitions: [(&str, &[usize]); 3] = [
        ("uniform_128", &[128]),
        ("irregular_a", &[19, 64, 113, 29, 128, 7]),
        ("irregular_b", &[31, 97, 53, 128]),
    ];

    // 1. Sample-accurate same-tick NoteOff(n) + NoteOn(n) retriggers routed through
    //    midi-input -> midi-merge -> midi-output + bowed-string preview across both
    //    block-boundary (384, 2048) and prime intra-block (1111, 3333) frames.
    let schedule = vec![
        (
            0usize,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        ),
        (
            384,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (
            384,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 112,
            },
        ),
        (
            1111,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (
            1111,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 96,
            },
        ),
        (
            2048,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (
            2048,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 120,
            },
        ),
        (
            2048,
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 90,
            },
        ),
        (
            3333,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (
            3333,
            EventKind::NoteOff {
                channel: 0,
                note: 64,
            },
        ),
        (
            3333,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 108,
            },
        ),
        (
            4800,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
    ];
    let total_frames = 5_120usize;

    let (ref_ev, ref_pcm) =
        render_external_midi_partitioned(&pkg, &schedule, total_frames, partitions[0].1);
    let ref_retriggers =
        verify_same_tick_retrigger_order(&ref_ev).expect("reference retrigger order");
    assert_eq!(
        ref_retriggers, 4,
        "expected 4 same-tick same-note retriggers (384, 1111, 2048, 3333)"
    );
    let (ref_ons, ref_offs) = verify_balanced_and_ordered(&ref_ev);
    assert_eq!((ref_ons, ref_offs), (6, 6));
    let ref_rms = rms(&ref_pcm);
    assert!(ref_rms > 1e-3, "preview voice must be audible");
    let ref_sha = pcm_sha256(&ref_pcm);

    for &(label, part) in &partitions[1..] {
        let (ev, pcm) = render_external_midi_partitioned(&pkg, &schedule, total_frames, part);
        assert_eq!(
            ev, ref_ev,
            "partition {label} must preserve exact MIDI timestamps and NoteOff-before-NoteOn order"
        );
        let retriggers = verify_same_tick_retrigger_order(&ev)
            .unwrap_or_else(|e| panic!("partition {label}: {e}"));
        assert_eq!(retriggers, 4);
        let (ons, offs) = verify_balanced_and_ordered(&ev);
        assert_eq!((ons, offs), (6, 6));
        let max_diff = pcm
            .iter()
            .zip(&ref_pcm)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert_eq!(
            max_diff, 0.0,
            "partition {label} preview PCM must be bit-exact against uniform 128"
        );
        assert_eq!(pcm_sha256(&pcm), ref_sha);
    }

    // 2. Internal StepSequencer overlapping same-pitch retrigger (length=1, note 48):
    //    must emit NoteOff(48) strictly BEFORE NoteOn(48) on every overlapping tick
    //    across all 3 irregular block partitions, with zero stuck notes.
    let mut internal_retrigger_counts = Vec::new();
    for &(label, part) in &partitions {
        let ev = render_sequencer_retrigger_partitioned(&pkg, 2_560, part, true);
        let retriggers = verify_same_tick_retrigger_order(&ev)
            .unwrap_or_else(|e| panic!("internal sequencer {label}: {e}"));
        assert!(
            retriggers >= 8,
            "internal sequencer {label} expected >= 8 same-tick retriggers, got {retriggers}"
        );
        let (ons, offs) = verify_balanced_and_ordered(&ev);
        assert_eq!(ons, offs, "internal sequencer {label} balanced");
        internal_retrigger_counts.push((label, retriggers, ons));
    }

    // 3. Normal 1-bar internal-clock playback across irregular partitions:
    //    note pitch sequence must match identically with zero stuck notes and
    //    block-boundary timing delta bounded by max(block_size) = 128 frames.
    let seq_ref = render_sequencer_retrigger_partitioned(&pkg, 48_000, partitions[0].1, false);
    let (seq_ref_ons, seq_ref_offs) = verify_balanced_and_ordered(&seq_ref);
    assert!(seq_ref_ons >= 8 && seq_ref_ons == seq_ref_offs);
    let ref_pitches: Vec<u8> = seq_ref
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::NoteOn { note, velocity, .. } if velocity > 0 => Some(note),
            _ => None,
        })
        .collect();
    let ref_on_frames: Vec<usize> = seq_ref
        .iter()
        .filter_map(|e| match e.kind {
            EventKind::NoteOn { velocity, .. } if velocity > 0 => Some(e.abs_frame),
            _ => None,
        })
        .collect();
    let mut max_seq_frame_delta = 0usize;
    for &(label, part) in &partitions[1..] {
        let ev = render_sequencer_retrigger_partitioned(&pkg, 48_000, part, false);
        verify_same_tick_retrigger_order(&ev)
            .unwrap_or_else(|e| panic!("1-bar sequencer {label}: {e}"));
        let (ons, offs) = verify_balanced_and_ordered(&ev);
        assert_eq!(ons, offs);
        let pitches: Vec<u8> = ev
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::NoteOn { note, velocity, .. } if velocity > 0 => Some(note),
                _ => None,
            })
            .collect();
        assert_eq!(
            pitches, ref_pitches,
            "1-bar sequencer {label} must emit identical pitch sequence"
        );
        let on_frames: Vec<usize> = ev
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::NoteOn { velocity, .. } if velocity > 0 => Some(e.abs_frame),
                _ => None,
            })
            .collect();
        for (&a, &b) in ref_on_frames.iter().zip(&on_frames) {
            max_seq_frame_delta = max_seq_frame_delta.max(a.abs_diff(b));
        }
    }
    assert!(
        max_seq_frame_delta <= BLOCK_FRAMES,
        "block-boundary sequencer step jitter must stay <= {BLOCK_FRAMES} frames, got {max_seq_frame_delta}"
    );

    // 4. Negative controls: misordered same-tick NoteOn-before-NoteOff pairs:
    //    - On already-held note 60, MidiMerge suppresses the duplicate NoteOn and
    //      forwards only NoteOff(60), losing the retrigger and killing sustain.
    //    - On newly triggered note 62 at the same tick, MidiMerge emits NoteOn(62)
    //      followed by NoteOff(62) at frame 384, which verify_same_tick_retrigger_order
    //      explicitly rejects as an inverted same-tick ordering violation.
    let reversed_schedule = vec![
        (
            0usize,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 100,
            },
        ),
        (
            384,
            EventKind::NoteOn {
                channel: 0,
                note: 60,
                velocity: 112,
            },
        ),
        (
            384,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
        (
            384,
            EventKind::NoteOn {
                channel: 0,
                note: 62,
                velocity: 100,
            },
        ),
        (
            384,
            EventKind::NoteOff {
                channel: 0,
                note: 62,
            },
        ),
        (
            4800,
            EventKind::NoteOff {
                channel: 0,
                note: 60,
            },
        ),
    ];
    let (rev_ev, rev_pcm) =
        render_external_midi_partitioned(&pkg, &reversed_schedule, total_frames, partitions[1].1);
    let note60_ons = rev_ev
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::NoteOn {
                    note: 60,
                    velocity,
                    ..
                } if velocity > 0
            )
        })
        .count();
    assert_eq!(
        note60_ons, 1,
        "MidiMerge must suppress stacked NoteOn(60) when NoteOn precedes NoteOff"
    );
    let rev_err = verify_same_tick_retrigger_order(&rev_ev)
        .expect_err("same-tick NoteOn(62) before NoteOff(62) must fail ordering check");
    assert!(
        rev_err.contains("NoteOn preceded NoteOff") && rev_err.contains("note=62"),
        "unexpected error: {rev_err}"
    );
    // Compare sustained region (frames 1200..4500) where the reversed NoteOff killed note 60.
    let good_sustain_rms = rms(&ref_pcm[1200 * 2..4500 * 2]);
    let rev_sustain_rms = rms(&rev_pcm[1200 * 2..4500 * 2]);
    assert!(
        rev_sustain_rms < good_sustain_rms * 0.25,
        "reversed NoteOn-before-NoteOff should silence sustain (good={good_sustain_rms:.4}, rev={rev_sustain_rms:.4})"
    );

    println!(
        "[#65-verify-retrigger] PASS: fixture_sha={} | ext_retriggers={ref_retriggers} ext_sha={ref_sha} ext_rms={ref_rms:.4} | internal_retriggers={internal_retrigger_counts:?} | max_seq_frame_delta={max_seq_frame_delta} | neg_rev_rms={rev_sustain_rms:.5} vs good={good_sustain_rms:.4}",
        sha256_hex(PULSE_SEQ_BYTES)
    );
}
