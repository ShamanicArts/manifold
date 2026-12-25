//! Shared programmable device host lifecycle proof (`#45`).
//!
//! Demonstrates independent preparation, `ResourceLedger` admission, activation,
//! live control, refusal isolation, live replacement, stop/snapshot, removal,
//! and independent retirement across BOTH pilot devices simultaneously:
//! - Instance 1: Koto Harp (`arts.shamanic.manifold.koto-harp`, 0-in / 2-out MIDI instrument)
//! - Instance 2: Velvet Chamber (`arts.shamanic.manifold.velvet-chamber`, 2-in / 2-out stereo insert)

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::packs::register_official_packs;
use manifold_native::resource_budget::{
    ResourceBudgetError, ResourceCategory, ResourceCharge, ResourceLedger, ResourceLimits,
};
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::native_host::{NativeHostError, NativeScriptAudio, NativeScriptControl};
use manifold_project_js::package::{PackageError, ProjectPackage};

const KOTO_FIXTURE: &[u8] = include_bytes!("fixtures/koto-harp.manifold.json");
const VELVET_FIXTURE: &[u8] = include_bytes!("fixtures/velvet-chamber.manifold.json");
const REFUSAL_MISSING_NODE_FIXTURE: &[u8] =
    include_bytes!("fixtures/lifecycle-refusal-missing-node.manifold.json");

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn midi_input_node_id(project_bytes: &[u8]) -> u64 {
    let doc: serde_json::Value = serde_json::from_slice(project_bytes).expect("valid project json");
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
        assert!(sample.is_finite(), "non-finite audio sample observed");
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

fn deterministic_stereo_input(total_frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut in_l = vec![0.0f32; total_frames];
    let mut in_r = vec![0.0f32; total_frames];
    for frame in 0..total_frames {
        let t = frame as f32 / SAMPLE_RATE;
        if frame < 2400 {
            let env = (1.0 - frame as f32 / 2400.0).powi(2);
            let freq_l = 220.0 + 440.0 * (frame as f32 / 2400.0);
            let freq_r = 277.18 + 330.0 * (frame as f32 / 2400.0);
            in_l[frame] = 0.45 * env * (std::f32::consts::TAU * freq_l * t).sin();
            in_r[frame] = 0.45 * env * (std::f32::consts::TAU * freq_r * t).sin();
        }
        if frame == 64 || frame == 640 {
            in_l[frame] += 0.35;
            in_r[frame] -= 0.25;
        }
    }
    (in_l, in_r)
}

fn koto_events_for_block(midi_node: u64, block_idx: usize) -> Vec<TimedEvent> {
    match block_idx {
        0 => vec![TimedEvent {
            offset: 0,
            node: midi_node,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 62,
                velocity: 108,
            },
        }],
        4 => vec![TimedEvent {
            offset: 16,
            node: midi_node,
            kind: EventKind::NoteOn {
                channel: 0,
                note: 69,
                velocity: 100,
            },
        }],
        10 => vec![TimedEvent {
            offset: 0,
            node: midi_node,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 62,
            },
        }],
        14 => vec![TimedEvent {
            offset: 32,
            node: midi_node,
            kind: EventKind::NoteOff {
                channel: 0,
                note: 69,
            },
        }],
        _ => Vec::new(),
    }
}

fn step_koto_block(
    audio: &mut NativeScriptAudio,
    midi_node: u64,
    block_idx: usize,
    out_interleaved: &mut Vec<f32>,
) {
    let events = koto_events_for_block(midi_node, block_idx);
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
    audio
        .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &events)
        .expect("koto process_io_planar");
    for i in 0..BLOCK_FRAMES {
        out_interleaved.push(out_planar[i]);
        out_interleaved.push(out_planar[BLOCK_FRAMES + i]);
    }
}

fn step_velvet_block(
    audio: &mut NativeScriptAudio,
    in_l: &[f32],
    in_r: &[f32],
    block_idx: usize,
    out_interleaved: &mut Vec<f32>,
) {
    let start = block_idx * BLOCK_FRAMES;
    let mut in_planar = [0.0f32; BLOCK_FRAMES * 2];
    in_planar[..BLOCK_FRAMES].copy_from_slice(&in_l[start..start + BLOCK_FRAMES]);
    in_planar[BLOCK_FRAMES..].copy_from_slice(&in_r[start..start + BLOCK_FRAMES]);
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
    audio
        .process_io_planar(&in_planar, &mut out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &[])
        .expect("velvet process_io_planar");
    for i in 0..BLOCK_FRAMES {
        out_interleaved.push(out_planar[i]);
        out_interleaved.push(out_planar[BLOCK_FRAMES + i]);
    }
}

fn render_solo_koto_phase1(
    registry: &Arc<NodeRegistry>,
    phase1_blocks: usize,
) -> (Vec<f32>, Vec<u8>) {
    let pkg = ProjectPackage::parse_with_registry(KOTO_FIXTURE, registry).expect("parse koto");
    let (mut ctrl, mut audio) = pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare koto");
    let midi_node = midi_input_node_id(ctrl.current_project());
    let mut pcm = Vec::with_capacity(phase1_blocks * BLOCK_FRAMES * 2);
    for b in 0..phase1_blocks {
        if b == 8 {
            ctrl.begin_set_path("/brightness", 0.72)
                .expect("solo koto brightness edit");
        }
        step_koto_block(&mut audio, midi_node, b, &mut pcm);
        if b == 8 {
            let _ = ctrl.poll().expect("solo koto poll");
            assert!(!ctrl.is_pending());
        }
    }
    let saved = audio
        .stop_and_snapshot()
        .expect("solo koto stop_and_snapshot");
    (pcm, saved)
}

fn render_solo_velvet_phases(
    registry: &Arc<NodeRegistry>,
    in_l: &[f32],
    in_r: &[f32],
    phase1_blocks: usize,
    phase2_blocks: usize,
) -> (Vec<f32>, Vec<f32>) {
    let pkg = ProjectPackage::parse_with_registry(VELVET_FIXTURE, registry).expect("parse velvet");
    let (mut ctrl, mut audio) = pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare velvet");
    let mut phase1_pcm = Vec::with_capacity(phase1_blocks * BLOCK_FRAMES * 2);
    let mut phase2_pcm = Vec::with_capacity(phase2_blocks * BLOCK_FRAMES * 2);
    for b in 0..(phase1_blocks + phase2_blocks) {
        if b == 12 {
            ctrl.begin_set_path("/wetMix", 0.65)
                .expect("solo velvet wetMix edit");
        }
        if b < phase1_blocks {
            step_velvet_block(&mut audio, in_l, in_r, b, &mut phase1_pcm);
        } else {
            step_velvet_block(&mut audio, in_l, in_r, b, &mut phase2_pcm);
        }
        if b == 12 {
            let _ = ctrl.poll().expect("solo velvet poll");
            assert!(!ctrl.is_pending());
        }
    }
    (phase1_pcm, phase2_pcm)
}

fn set_control_and_drain(
    ctrl: &mut NativeScriptControl,
    audio: &mut NativeScriptAudio,
    path: &str,
    value: f64,
    in_chans: usize,
) {
    ctrl.begin_set_path(path, value)
        .unwrap_or_else(|e| panic!("begin_set_path({path}, {value}) failed: {e:?}"));
    let zeros_in = vec![0.0f32; BLOCK_FRAMES * in_chans];
    let mut out = vec![0.0f32; BLOCK_FRAMES * 2];
    audio
        .process_io_planar(&zeros_in, &mut out, BLOCK_FRAMES, BLOCK_FRAMES, &[])
        .expect("drain control block");
    let _ = ctrl.poll().expect("poll control publication");
    assert!(!ctrl.is_pending());
}

#[test]
fn independent_dual_device_prepare_activate_process_stop_remove_and_retire() {
    let registry = full_registry();
    let phase1_blocks = 24usize;
    let phase2_blocks = 20usize;
    let total_velvet_frames = (phase1_blocks + phase2_blocks) * BLOCK_FRAMES;
    let (in_l, in_r) = deterministic_stereo_input(total_velvet_frames);

    // 0. Compute uninterrupted solo baselines for bit-exact isolation proof.
    let (solo_koto_pcm, _solo_koto_saved) = render_solo_koto_phase1(&registry, phase1_blocks);
    let (solo_velvet_p1, solo_velvet_p2) =
        render_solo_velvet_phases(&registry, &in_l, &in_r, phase1_blocks, phase2_blocks);
    let solo_koto_hash = pcm_sha256(&solo_koto_pcm);
    let solo_velvet_p1_hash = pcm_sha256(&solo_velvet_p1);
    let solo_velvet_p2_hash = pcm_sha256(&solo_velvet_p2);
    assert!(rms(&solo_koto_pcm) > 1e-3, "solo koto must be audible");
    assert!(
        rms(&solo_velvet_p1) > 1e-3,
        "solo velvet p1 must be audible"
    );
    assert!(
        rms(&solo_velvet_p2) > 1e-4,
        "solo velvet p2 tail must be audible"
    );

    // 1. Parse and independently prepare BOTH pilot devices off the audio thread.
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_FIXTURE, &registry).expect("koto pkg");
    let velvet_pkg =
        ProjectPackage::parse_with_registry(VELVET_FIXTURE, &registry).expect("velvet pkg");

    let (mut koto_ctrl, mut koto_audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare koto");
    let (mut velvet_ctrl, mut velvet_audio) = velvet_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare velvet");

    // Verify independent topology metadata before activation.
    let koto_layout = koto_audio.io_layout().expect("koto io_layout");
    assert!(koto_layout.inputs.is_empty(), "koto is 0-in instrument");
    assert_eq!(koto_layout.outputs.len(), 1);
    assert_eq!(koto_layout.outputs[0].channels, 2);

    let velvet_layout = velvet_audio.io_layout().expect("velvet io_layout");
    assert_eq!(velvet_layout.inputs.len(), 1);
    assert_eq!(velvet_layout.inputs[0].channels, 2);
    assert_eq!(velvet_layout.outputs.len(), 1);
    assert_eq!(velvet_layout.outputs[0].channels, 2);
    assert!(
        velvet_audio.latency_samples() > 0,
        "velvet chamber must report oversampling PDC latency"
    );

    // 2. Admit BOTH devices independently into a shared ResourceLedger.
    let koto_charge = koto_audio.resource_charge(4, 4 * 32 * 1024, 512 * 1024);
    let velvet_charge = velvet_audio.resource_charge(0, 0, 512 * 1024);
    let combined_bytes = koto_charge
        .checked_total_bytes()
        .unwrap()
        .checked_add(velvet_charge.checked_total_bytes().unwrap())
        .unwrap();
    // Allow both devices + one replacement of Velvet Chamber, while rejecting a
    // third oversized replacement later.
    let per_instance = ResourceLimits::with_total_bytes(combined_bytes * 2).max_voices(16);
    let aggregate = ResourceLimits::with_total_bytes(
        combined_bytes + velvet_charge.checked_total_bytes().unwrap() + 1024,
    )
    .max_voices(16)
    .max_retained_generations(1);
    let mut ledger = ResourceLedger::new(per_instance, aggregate);

    const KOTO_ID: u64 = 1;
    const VELVET_ID: u64 = 2;
    ledger.admit(KOTO_ID, koto_charge).expect("admit koto");
    ledger
        .admit(VELVET_ID, velvet_charge)
        .expect("admit velvet");
    assert_eq!(ledger.active_instance_count(), 2);

    // 3. Activate BOTH concurrently (interleaved deterministic blocks) and
    //    inject four distinct refusals mid-stream without disturbing either device.
    let koto_midi = midi_input_node_id(koto_ctrl.current_project());
    let mut dual_koto_pcm = Vec::with_capacity(phase1_blocks * BLOCK_FRAMES * 2);
    let mut dual_velvet_p1 = Vec::with_capacity(phase1_blocks * BLOCK_FRAMES * 2);

    for b in 0..phase1_blocks {
        if b == 8 {
            koto_ctrl
                .begin_set_path("/brightness", 0.72)
                .expect("dual koto brightness edit");
        }
        if b == 12 {
            velvet_ctrl
                .begin_set_path("/wetMix", 0.65)
                .expect("dual velvet wetMix edit");
        }

        // Mid-stream refusals on block 10 while both devices are actively sounding.
        if b == 10 {
            // (a) Versioned refusal fixture: valid SHA-256 envelope, unregistered custom node.
            let err = ProjectPackage::parse_with_registry(REFUSAL_MISSING_NODE_FIXTURE, &registry)
                .expect_err("missing-node refusal fixture must fail closed before activation");
            assert!(
                matches!(err, PackageError::Project(_)),
                "expected PackageError::Project for unregistered node, got {err:?}"
            );

            // (b) Cross-device live replacement refusal: loading 0-in Koto onto 2-in Velvet host.
            let bus_err = velvet_ctrl
                .begin_load_script(&koto_pkg.bundle, koto_pkg.state())
                .expect_err("bus-layout mismatch replacement must fail closed");
            assert!(
                matches!(bus_err, NativeHostError::Project(ref msg) if msg.contains("bus")),
                "expected bus-shape refusal, got {bus_err:?}"
            );
            assert!(
                !velvet_ctrl.is_pending(),
                "refused replacement must leave Velvet control idle"
            );

            // (c) Invalid & non-finite control writes on Velvet must be refused cleanly.
            assert!(velvet_ctrl.begin_set_path("/doesNotExist", 0.5).is_err());
            assert!(velvet_ctrl.begin_set_path("/wetMix", f64::NAN).is_err());
            assert!(!velvet_ctrl.is_pending());

            // (d) Aggregate over-budget replacement refusal on Velvet (strictly below
            //     per_instance limit, above remaining aggregate headroom) leaves ledger intact.
            let before_agg = ledger.current_aggregate().unwrap();
            let oversized = ResourceCharge {
                decoded_resources_bytes: 4096,
                ..velvet_charge
            };
            let budget_err = ledger
                .stage_replacement(VELVET_ID, oversized)
                .expect_err("aggregate over-budget replacement must be refused before activation");
            assert!(
                matches!(
                    budget_err,
                    ResourceBudgetError::AggregateLimitExceeded {
                        instance_id: VELVET_ID,
                        category: ResourceCategory::TotalBytes,
                        ..
                    }
                ),
                "expected AggregateLimitExceeded(TotalBytes), got {budget_err:?}"
            );
            assert_eq!(
                ledger.current_aggregate().unwrap(),
                before_agg,
                "refused budget check must not mutate active ledger"
            );

            // Also prove a staged replacement that is aborted cleanly releases its
            // combined charge and retirement reservation without disturbing either device.
            ledger
                .stage_replacement(VELVET_ID, velvet_charge)
                .expect("stage valid candidate for abort proof");
            let after_abort = ledger
                .abort_replacement(VELVET_ID)
                .expect("abort staged replacement");
            assert_eq!(after_abort, before_agg);
        }

        step_koto_block(&mut koto_audio, koto_midi, b, &mut dual_koto_pcm);
        step_velvet_block(&mut velvet_audio, &in_l, &in_r, b, &mut dual_velvet_p1);

        if b == 8 {
            let _ = koto_ctrl.poll().expect("dual koto poll");
            assert!(!koto_ctrl.is_pending());
        }
        if b == 12 {
            let _ = velvet_ctrl.poll().expect("dual velvet poll");
            assert!(!velvet_ctrl.is_pending());
        }
    }

    assert_eq!(
        pcm_sha256(&dual_koto_pcm),
        solo_koto_hash,
        "Koto Harp PCM must stay bit-for-bit identical during dual execution and sibling refusals"
    );
    assert_eq!(
        pcm_sha256(&dual_velvet_p1),
        solo_velvet_p1_hash,
        "Velvet Chamber PCM must stay bit-for-bit identical across all four refused operations"
    );

    // 4. Independent stop, snapshot, removal, and retirement of Instance 1 (Koto Harp)
    //    while Instance 2 (Velvet Chamber) stays live and undisturbed.
    let koto_stopped_state = koto_audio
        .stop_and_snapshot()
        .expect("koto stop_and_snapshot");
    let koto_saved_pkg_bytes = koto_pkg
        .save_with_state(&koto_stopped_state)
        .expect("koto save_with_state");
    drop(koto_audio);
    drop(koto_ctrl);
    let post_koto_retire = ledger.release(KOTO_ID).expect("release retired koto");
    assert_eq!(ledger.active_instance_count(), 1);
    assert_eq!(post_koto_retire, velvet_charge);

    // 5. Continue rendering Instance 2 (Velvet Chamber) after Koto Harp's retirement ->
    //    must match uninterrupted solo Phase 2 bit-for-bit.
    let mut dual_velvet_p2 = Vec::with_capacity(phase2_blocks * BLOCK_FRAMES * 2);
    for b in phase1_blocks..(phase1_blocks + phase2_blocks) {
        step_velvet_block(&mut velvet_audio, &in_l, &in_r, b, &mut dual_velvet_p2);
    }
    assert_eq!(
        pcm_sha256(&dual_velvet_p2),
        solo_velvet_p2_hash,
        "Velvet Chamber Phase 2 must stay bit-for-bit identical after Koto Harp retirement"
    );

    // 6. Prove Koto Harp's stop-snapshot reopens independently while Velvet Chamber is still live.
    let reopened_koto_pkg = ProjectPackage::parse_with_registry(&koto_saved_pkg_bytes, &registry)
        .expect("reopen stopped koto package");
    let (reopened_ctrl, mut reopened_audio) = reopened_koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("re-prepare koto");
    let reopened_midi = midi_input_node_id(reopened_ctrl.current_project());
    let mut reopened_pcm = Vec::new();
    for b in 0..8 {
        step_koto_block(&mut reopened_audio, reopened_midi, b, &mut reopened_pcm);
    }
    assert!(
        rms(&reopened_pcm) > 1e-3,
        "reopened koto must produce audio"
    );
    drop(reopened_audio);
    drop(reopened_ctrl);

    // 7. Demonstrate valid live replacement + off-audio retirement on Velvet Chamber.
    //    Prepare a dry-bypass snapshot (`wetMix = 0.0`) from a separate temporary instance,
    //    stage its replacement in ResourceLedger, swap atomically on the audio block,
    //    then poll() + reclaim_retired() off the audio thread.
    let (mut tmp_ctrl, mut tmp_audio) = velvet_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare replacement state");
    set_control_and_drain(&mut tmp_ctrl, &mut tmp_audio, "/wetMix", 0.0, 2);
    let dry_state = tmp_audio
        .stop_and_snapshot()
        .expect("snapshot dry replacement");
    let next_charge = tmp_audio.resource_charge(0, 0, 512 * 1024);
    drop(tmp_audio);
    drop(tmp_ctrl);

    ledger
        .stage_replacement(VELVET_ID, next_charge)
        .expect("stage valid velvet replacement");
    velvet_ctrl
        .begin_load_script(&velvet_pkg.bundle, &dry_state)
        .expect("begin_load_script dry velvet");
    assert!(velvet_ctrl.is_pending());

    // One audio block atomically swaps the replacement; retirement happens on poll().
    let mut swap_out = Vec::new();
    step_velvet_block(&mut velvet_audio, &in_l, &in_r, 0, &mut swap_out);
    ledger
        .commit_swap(VELVET_ID)
        .expect("commit velvet swap in ledger");
    // Releasing before reclaiming the retired generation must fail closed.
    assert_eq!(
        ledger.release(VELVET_ID),
        Err(ResourceBudgetError::RetirementBackpressure(VELVET_ID))
    );
    let swapped_project = velvet_ctrl
        .poll()
        .expect("poll replacement retirement")
        .expect("replacement returns updated project bytes");
    assert!(!swapped_project.is_empty());
    assert!(!velvet_ctrl.is_pending());
    let after_reclaim = ledger
        .reclaim_retired(VELVET_ID)
        .expect("reclaim retired velvet generation");
    assert_eq!(after_reclaim, next_charge);

    // Confirm the swapped graph is actually running the dry-bypass state (impulse
    // arrives cleanly at exact PDC latency with zero stereo decorrelation tail).
    velvet_audio.reset_processing();
    let latency = velvet_audio.latency_samples();
    let probe_frames = BLOCK_FRAMES * 4;
    let mut imp_l = vec![0.0f32; probe_frames];
    let imp_r = vec![0.0f32; probe_frames];
    imp_l[0] = 0.5;
    let mut imp_out = Vec::new();
    for b in 0..4 {
        step_velvet_block(&mut velvet_audio, &imp_l, &imp_r, b, &mut imp_out);
    }
    let out_l_at_pdc = imp_out[latency * 2];
    let out_r_at_pdc = imp_out[latency * 2 + 1];
    assert!(
        (out_l_at_pdc - 0.5).abs() < 1e-4,
        "swapped dry velvet must pass left impulse at exact PDC latency={latency}, got {out_l_at_pdc}"
    );
    assert!(
        out_r_at_pdc.abs() < 1e-5,
        "swapped dry velvet must keep right channel silent on left-only impulse, got {out_r_at_pdc}"
    );
    let post_pdc_tail_rms = rms(&imp_out[(latency + 1) * 2..]);
    assert!(
        post_pdc_tail_rms < 1e-5,
        "swapped dry velvet must have silent post-PDC reverb tail, got rms={post_pdc_tail_rms}"
    );

    // 8. Independent stop, snapshot, removal, and final retirement of Instance 2.
    let _velvet_saved = velvet_audio
        .stop_and_snapshot()
        .expect("velvet stop_and_snapshot");
    drop(velvet_audio);
    drop(velvet_ctrl);
    let final_agg = ledger.release(VELVET_ID).expect("release retired velvet");
    assert_eq!(ledger.active_instance_count(), 0);
    assert_eq!(final_agg, ResourceCharge::default());

    println!(
        "[#45] PASS: dual-device lifecycle verified | koto_p1={solo_koto_hash} | velvet_p1={solo_velvet_p1_hash} | velvet_p2={solo_velvet_p2_hash} | peak_bytes={} | admitted={} | rejected={}",
        ledger.high_water().peak_total_bytes,
        ledger.high_water().admitted_count,
        ledger.high_water().rejected_count,
    );
}

#[test]
fn abrupt_audio_drop_cancels_in_flight_control_without_disturbing_sibling() {
    let registry = full_registry();
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_FIXTURE, &registry).expect("koto pkg");
    let velvet_pkg =
        ProjectPackage::parse_with_registry(VELVET_FIXTURE, &registry).expect("velvet pkg");

    let (mut koto_ctrl, koto_audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare koto");
    let (mut velvet_ctrl, mut velvet_audio) = velvet_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare velvet");

    // Stage an in-flight edit on Koto Harp, then abruptly retire/drop its audio handle
    // BEFORE the audio thread services the handoff.
    koto_ctrl
        .begin_set_path("/decay", 0.9)
        .expect("stage in-flight koto edit");
    assert!(koto_ctrl.is_pending());
    drop(koto_audio);

    // Control poll must resolve immediately with Rejected (no hang, no leak).
    let poll_err = koto_ctrl
        .poll()
        .expect_err("abrupt audio drop must reject pending control edit");
    assert!(
        matches!(poll_err, NativeHostError::Rejected),
        "expected NativeHostError::Rejected, got {poll_err:?}"
    );
    assert!(!koto_ctrl.is_pending());
    drop(koto_ctrl);

    // Sibling Velvet Chamber continues accepting edits and processing audio cleanly.
    set_control_and_drain(&mut velvet_ctrl, &mut velvet_audio, "/wetMix", 0.55, 2);
    let (in_l, in_r) = deterministic_stereo_input(BLOCK_FRAMES * 8);
    let mut out = Vec::new();
    for b in 0..8 {
        step_velvet_block(&mut velvet_audio, &in_l, &in_r, b, &mut out);
    }
    assert!(
        rms(&out) > 1e-3,
        "sibling velvet must stay audible after koto abrupt drop"
    );
}

#[test]
fn concurrent_two_thread_dual_device_lifecycle_isolation() {
    let registry = full_registry();
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_FIXTURE, &registry).expect("koto pkg");
    let velvet_pkg =
        ProjectPackage::parse_with_registry(VELVET_FIXTURE, &registry).expect("velvet pkg");

    let (mut koto_ctrl, mut koto_audio) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare koto");
    let (mut velvet_ctrl, mut velvet_audio) = velvet_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare velvet");

    let koto_midi = midi_input_node_id(koto_ctrl.current_project());
    let koto_running = Arc::new(AtomicBool::new(true));
    let velvet_running = Arc::new(AtomicBool::new(true));
    struct StopFlag(Arc<AtomicBool>);
    impl Drop for StopFlag {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }
    let _stop_koto = StopFlag(Arc::clone(&koto_running));
    let _stop_velvet = StopFlag(Arc::clone(&velvet_running));
    let koto_blocks = Arc::new(AtomicUsize::new(0));
    let velvet_blocks = Arc::new(AtomicUsize::new(0));

    let kr = Arc::clone(&koto_running);
    let kb = Arc::clone(&koto_blocks);
    let koto_thread = thread::spawn(move || {
        let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
        let mut idx = 0usize;
        while kr.load(Ordering::Acquire) {
            let events = koto_events_for_block(koto_midi, idx % 16);
            koto_audio
                .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &events)
                .expect("threaded koto process");
            assert!(out_planar.iter().all(|s| s.is_finite()));
            idx += 1;
            kb.fetch_add(1, Ordering::Release);
            thread::sleep(Duration::from_micros(200));
        }
        koto_audio
    });

    let vr = Arc::clone(&velvet_running);
    let vb = Arc::clone(&velvet_blocks);
    let (in_l, in_r) = deterministic_stereo_input(BLOCK_FRAMES * 16);
    let velvet_thread = thread::spawn(move || {
        let mut in_planar = [0.0f32; BLOCK_FRAMES * 2];
        let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
        let mut idx = 0usize;
        while vr.load(Ordering::Acquire) {
            let start = (idx % 16) * BLOCK_FRAMES;
            in_planar[..BLOCK_FRAMES].copy_from_slice(&in_l[start..start + BLOCK_FRAMES]);
            in_planar[BLOCK_FRAMES..].copy_from_slice(&in_r[start..start + BLOCK_FRAMES]);
            velvet_audio
                .process_io_planar(&in_planar, &mut out_planar, BLOCK_FRAMES, BLOCK_FRAMES, &[])
                .expect("threaded velvet process");
            assert!(out_planar.iter().all(|s| s.is_finite()));
            idx += 1;
            vb.fetch_add(1, Ordering::Release);
            thread::sleep(Duration::from_micros(200));
        }
        velvet_audio
    });

    // Wait for both audio threads to process at least a couple of blocks.
    let wait_until = |counter: &AtomicUsize, target: usize| {
        for _ in 0..2_000 {
            if counter.load(Ordering::Acquire) >= target {
                return;
            }
            thread::sleep(Duration::from_millis(1));
        }
        panic!("audio thread did not advance to {target} blocks");
    };
    wait_until(&koto_blocks, 3);
    wait_until(&velvet_blocks, 3);

    // Drive live control edits concurrently across both instances + inject refusal on Velvet.
    koto_ctrl
        .begin_set_path("/brightness", 0.8)
        .expect("threaded koto edit");
    velvet_ctrl
        .begin_set_path("/wetMix", 0.5)
        .expect("threaded velvet edit");

    let poll_until_done = |ctrl: &mut NativeScriptControl| {
        for _ in 0..2_000 {
            match ctrl.poll() {
                Ok(Some(_)) => return,
                Ok(None) => thread::sleep(Duration::from_millis(1)),
                Err(err) => panic!("unexpected control poll failure: {err:?}"),
            }
        }
        panic!("control edit did not settle");
    };
    poll_until_done(&mut koto_ctrl);
    poll_until_done(&mut velvet_ctrl);

    // Refused bus-mismatch replacement on Velvet while both threads stream.
    assert!(
        velvet_ctrl
            .begin_load_script(&koto_pkg.bundle, koto_pkg.state())
            .is_err()
    );

    // Stop and retire Koto Harp independently while Velvet Chamber keeps streaming.
    koto_running.store(false, Ordering::Release);
    let mut retired_koto_audio = koto_thread.join().expect("join koto thread");
    let _ = retired_koto_audio
        .stop_and_snapshot()
        .expect("stop retired koto");
    drop(retired_koto_audio);
    drop(koto_ctrl);

    // Confirm Velvet Chamber advances cleanly after Koto Harp is completely retired.
    let velvet_before = velvet_blocks.load(Ordering::Acquire);
    wait_until(&velvet_blocks, velvet_before + 5);
    velvet_ctrl
        .begin_set_path("/decaySec", 1.8)
        .expect("velvet edit after koto retirement");
    poll_until_done(&mut velvet_ctrl);

    // Stop and retire Velvet Chamber cleanly.
    velvet_running.store(false, Ordering::Release);
    let mut retired_velvet_audio = velvet_thread.join().expect("join velvet thread");
    let _ = retired_velvet_audio
        .stop_and_snapshot()
        .expect("stop retired velvet");
    drop(retired_velvet_audio);
    drop(velvet_ctrl);
}

#[test]
fn repeated_activate_swap_backpressure_and_retire_leaves_zero_residual_ledger() {
    let registry = full_registry();
    let koto_pkg = ProjectPackage::parse_with_registry(KOTO_FIXTURE, &registry).expect("koto pkg");
    let velvet_pkg =
        ProjectPackage::parse_with_registry(VELVET_FIXTURE, &registry).expect("velvet pkg");

    // Measure single-device charges up front so the aggregate ledger fits one active +
    // one staged replacement generation cleanly without ever growing across cycles.
    let (_, probe_koto) = koto_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("probe koto");
    let (_, probe_velvet) = velvet_pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("probe velvet");
    let koto_charge = probe_koto.resource_charge(4, 4 * 32 * 1024, 256 * 1024);
    let velvet_charge = probe_velvet.resource_charge(0, 0, 256 * 1024);
    let max_single_total = koto_charge
        .checked_total_bytes()
        .unwrap()
        .max(velvet_charge.checked_total_bytes().unwrap());
    drop(probe_koto);
    drop(probe_velvet);

    let per_instance = ResourceLimits::with_total_bytes(max_single_total * 2)
        .max_voices(8)
        .max_retained_generations_bytes(max_single_total * 2);
    let aggregate = ResourceLimits::with_total_bytes(max_single_total * 3)
        .max_voices(12)
        .max_retained_generations_bytes(max_single_total * 2);
    let mut ledger = ResourceLedger::new(per_instance, aggregate);

    let cycles = 16usize;
    let mut backpressure_stage_refusals = 0usize;
    let mut backpressure_release_refusals = 0usize;
    let mut first_cycle_peak = 0usize;
    let (in_l, in_r) = deterministic_stereo_input(BLOCK_FRAMES * 5);

    for cycle in 0..cycles {
        let id = (cycle + 1) as u64;
        let is_koto = cycle.is_multiple_of(2);
        let (pkg, charge) = if is_koto {
            (&koto_pkg, koto_charge)
        } else {
            (&velvet_pkg, velvet_charge)
        };

        // 1. Activate and admit into the ledger, then render an audible block.
        let (mut ctrl, mut audio) = pkg
            .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
            .expect("prepare cycle device");
        ledger.admit(id, charge).expect("admit cycle device");
        let midi = if is_koto {
            Some(midi_input_node_id(ctrl.current_project()))
        } else {
            None
        };
        let mut pre_pcm = Vec::new();
        for b in 0..4 {
            if let Some(m) = midi {
                step_koto_block(&mut audio, m, b, &mut pre_pcm);
            } else {
                step_velvet_block(&mut audio, &in_l, &in_r, b, &mut pre_pcm);
            }
        }
        assert!(
            rms(&pre_pcm) > 1e-3,
            "cycle {cycle}: active device must render audible PCM before swap"
        );

        // 2. Stage a real live swap, execute audio block to commit swap, then lock in retirement.
        ledger
            .stage_replacement(id, charge)
            .expect("stage cycle replacement");
        ctrl.begin_load_script(&pkg.bundle, pkg.state())
            .expect("begin live swap");
        let mut swap_pcm = Vec::new();
        if let Some(m) = midi {
            step_koto_block(&mut audio, m, 4, &mut swap_pcm);
        } else {
            step_velvet_block(&mut audio, &in_l, &in_r, 4, &mut swap_pcm);
        }
        let after_commit = ledger.commit_swap(id).expect("commit swap");
        assert!(
            after_commit.retained_generations_bytes > 0,
            "cycle {cycle}: committed swap must hold retired generation bytes until reclaimed"
        );

        // 3. Under active retirement backpressure: both a second staged swap AND premature
        //    release must fail closed with `RetirementBackpressure(id)`.
        assert_eq!(
            ledger.stage_replacement(id, charge),
            Err(ResourceBudgetError::RetirementBackpressure(id)),
            "cycle {cycle}: second replacement before reclaim must hit RetirementBackpressure"
        );
        backpressure_stage_refusals += 1;
        assert_eq!(
            ledger.release(id),
            Err(ResourceBudgetError::RetirementBackpressure(id)),
            "cycle {cycle}: premature release before reclaim must hit RetirementBackpressure"
        );
        backpressure_release_refusals += 1;

        // 4. Off-audio poll + reclaim clears retired generation cleanly; device continues sounding.
        let swapped = ctrl
            .poll()
            .expect("poll swap completion")
            .expect("swap must return updated project bytes");
        assert!(!swapped.is_empty());
        assert!(!ctrl.is_pending());
        let after_reclaim = ledger.reclaim_retired(id).expect("reclaim retired");
        assert_eq!(after_reclaim, charge);
        assert_eq!(after_reclaim.retained_generations_bytes, 0);

        let mut post_pcm = Vec::new();
        for b in 0..4 {
            if let Some(m) = midi {
                step_koto_block(&mut audio, m, b, &mut post_pcm);
            } else {
                step_velvet_block(&mut audio, &in_l, &in_r, b, &mut post_pcm);
            }
        }
        assert!(
            rms(&post_pcm) > 1e-3,
            "cycle {cycle}: post-reclaim swapped device must remain audible"
        );

        // 5. Stop, snapshot, drop handles, and release from ledger -> exact ZERO residual balance.
        let _snap = audio.stop_and_snapshot().expect("stop_and_snapshot");
        drop(audio);
        drop(ctrl);
        let after_release = ledger.release(id).expect("release after reclaim");
        assert_eq!(
            ledger.active_instance_count(),
            0,
            "cycle {cycle}: active count must return to 0"
        );
        assert_eq!(
            after_release,
            ResourceCharge::default(),
            "cycle {cycle}: aggregate ResourceCharge must return to exact zero"
        );
        assert_eq!(
            ledger.current_aggregate().unwrap().checked_total_bytes(),
            Ok(0),
            "cycle {cycle}: aggregate total bytes must return to 0"
        );
        assert_eq!(
            ledger.current_reserved_post_swap_aggregate().unwrap(),
            ResourceCharge::default(),
            "cycle {cycle}: post-swap reserved aggregate must return to exact zero"
        );

        if cycle == 0 {
            first_cycle_peak = ledger.high_water().peak_total_bytes;
        }
    }

    // Peak bytes must stay flat (bounded by single active + retired pair, never leaking with cycles).
    assert_eq!(
        ledger.high_water().peak_total_bytes,
        first_cycle_peak,
        "peak_total_bytes must not drift upward across {cycles} activate/retire cycles"
    );
    // Each cycle performs 1 initial admit + 1 staged replacement = 2 admissions.
    assert_eq!(ledger.high_water().admitted_count, (cycles * 2) as u64);
    assert_eq!(backpressure_stage_refusals, cycles);
    assert_eq!(backpressure_release_refusals, cycles);
    assert!(
        ledger.high_water().rejected_count >= cycles as u64,
        "ledger high_water must record every backpressure stage refusal (got {})",
        ledger.high_water().rejected_count
    );

    println!(
        "[#45-BACKPRESSURE] PASS: cycles={cycles} | admitted={} | rejected={} | stage_refusals={backpressure_stage_refusals} | release_refusals={backpressure_release_refusals} | flat_peak_bytes={first_cycle_peak}B | residual_active={} | residual_bytes=0",
        ledger.high_water().admitted_count,
        ledger.high_water().rejected_count,
        ledger.active_instance_count()
    );
}
