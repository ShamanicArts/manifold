//! Portable scripted granular device proof (`#62`, branched off PR `#19` / `#54`).
//!
//! Verifies:
//! 1. `#54` pre-parse provenance & bounded decode gate (`verify_package_bytes`)
//!    over the 100% synthetic embedded A3 harmonic source (`65,536 B`).
//! 2. Full `#69` automated DSP validation (`validate_device_package`), preset
//!    contrast (`Glass Cloud` vs `Octave Shimmer Spray`), and bounded voice/rate/
//!    density ranges.
//! 3. Expressive granular bounce: altering `pitch` (`0 -> +7 st`) & `density`
//!    audibly transforms output, and repeated live / reset / cold-reopen bounces
//!    match bit-for-bit (`max_diff == 0.0`).
//! 4. Negative controls: versioned missing-sample refusal fixture (`MissingAsset`
//!    before activation + silent output if run unverified), out-of-range density
//!    (`999 Hz`), and `#54` pre-parse decode budget refusal (`32 KiB < 65,536 B`).

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_core::events::{EventKind, TimedEvent};
use manifold_native::packs::register_official_packs;
use manifold_project_js::asset_provenance::{AssetProvenanceError, AssetProvenanceManifest};
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::native_host::{NativeScriptAudio, NativeScriptControl};
use manifold_project_js::package::{PackageError, ProjectPackage};
use manifold_project_js::validation::{DspValidationConfig, validate_device_package};
use serde_json::Value;

const GRANULAR_BYTES: &[u8] = include_bytes!("fixtures/granular-cloud.manifold.json");
const GRANULAR_PROV_BYTES: &[u8] = include_bytes!("fixtures/granular-cloud.asset-provenance.json");
const MISSING_SAMPLE_BYTES: &[u8] =
    include_bytes!("fixtures/granular-cloud-missing-sample-refusal.manifold.json");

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
        .expect("publish control");
    let _ = ctrl.poll().expect("poll control");
    assert!(!ctrl.is_pending());
}

fn render_granular_phrase(audio: &mut NativeScriptAudio, midi_node: u64) -> Vec<f32> {
    let total_frames = 16_384usize;
    let events = [
        (
            0usize,
            EventKind::NoteOn {
                channel: 0,
                note: 57,
                velocity: 112,
            },
        ),
        (
            2_048,
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 102,
            },
        ),
        (
            10_240,
            EventKind::NoteOff {
                channel: 0,
                note: 57,
            },
        ),
        (
            10_240,
            EventKind::NoteOff {
                channel: 0,
                note: 64,
            },
        ),
    ];
    let mut out = Vec::with_capacity(total_frames * 2);
    let mut out_planar = [0.0f32; BLOCK_FRAMES * 2];
    let mut block_events = Vec::new();
    let mut frame = 0usize;
    while frame < total_frames {
        let chunk = BLOCK_FRAMES.min(total_frames - frame);
        block_events.clear();
        for &(f, kind) in &events {
            if f >= frame && f < frame + chunk {
                block_events.push(TimedEvent {
                    offset: f - frame,
                    node: midi_node,
                    kind,
                });
            }
        }
        out_planar.fill(0.0);
        audio
            .process_io_planar(&[], &mut out_planar, BLOCK_FRAMES, chunk, &block_events)
            .expect("process");
        for i in 0..chunk {
            out.push(out_planar[i]);
            out.push(out_planar[BLOCK_FRAMES + i]);
        }
        frame += chunk;
    }
    out
}

#[test]
fn granular_cloud_provenance_validation_and_repeatable_expressive_bounce() {
    let registry = full_registry();

    // 1. Pre-parse `#54` provenance & bounded decode gate BEFORE `ProjectPackage::parse_with_registry`.
    let prov = AssetProvenanceManifest::parse(GRANULAR_PROV_BYTES).expect("parse provenance");
    let summary = prov
        .verify_package_bytes(GRANULAR_BYTES, 256 * 1024)
        .expect("pre-parse provenance verification must pass");
    assert_eq!(summary.verified_assets, 1);
    assert_eq!(summary.total_decoded_bytes, 65_536);

    // 2. Full `#69` automated DSP validation + preset contrast + bounded ranges.
    let report =
        validate_device_package(GRANULAR_BYTES, &registry, &DspValidationConfig::default())
            .expect("granular-cloud must pass #69 automated DSP validation");
    assert_eq!(report.device_kind, "instrument");
    assert_eq!(report.control_count, 11);
    assert_eq!(report.preset_peaks.len(), 2);
    assert_eq!(report.native_pcm_sha256, report.repeat_pcm_sha256);
    assert_eq!(report.native_pcm_sha256, report.offline_pcm_sha256);
    assert!(
        (report.preset_peaks[0].1 - report.preset_peaks[1].1).abs() > 1e-3,
        "granular presets must produce distinct audible peaks: {:?}",
        report.preset_peaks
    );

    // 3. Expressive granular bounce: verify parameter modulation (`pitch=+7 st`, `density=42 Hz`)
    //    visibly alters PCM, and matches bit-for-bit across live, reset, and cold save/reopen!
    let pkg = ProjectPackage::parse_with_registry(GRANULAR_BYTES, &registry).expect("parse pkg");
    let (mut ctrl, mut audio) = pkg
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare");
    let midi = midi_input_node_id(ctrl.current_project());

    let default_pcm = render_granular_phrase(&mut audio, midi);
    assert!(
        rms(&default_pcm) > 1e-2,
        "default granular cloud must be audible"
    );
    let default_sha = pcm_sha256(&default_pcm);

    apply_control(&mut ctrl, &mut audio, "/pitch", 7.0);
    apply_control(&mut ctrl, &mut audio, "/density", 42.0);
    apply_control(&mut ctrl, &mut audio, "/wetMix", 0.9);
    audio.reset_processing();

    let expr_live = render_granular_phrase(&mut audio, midi);
    assert!(
        rms(&expr_live) > 1e-2,
        "expressive granular bounce must be audible"
    );
    let expr_sha = pcm_sha256(&expr_live);
    assert_ne!(
        default_sha, expr_sha,
        "expressive pitch/density/mix controls must audibly change granular bounce"
    );

    audio.reset_processing();
    let expr_reset = render_granular_phrase(&mut audio, midi);
    assert_eq!(
        expr_sha,
        pcm_sha256(&expr_reset),
        "reset_processing() must replay expressive granular bounce bit-for-bit"
    );

    let snap = audio.stop_and_snapshot().expect("stop_and_snapshot");
    let saved_bytes = pkg.save_with_state(&snap).expect("save_with_state");
    let reopened = ProjectPackage::parse_with_registry(&saved_bytes, &registry).expect("reopen");
    let (re_ctrl, mut re_audio) = reopened
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("re-prepare");
    let re_midi = midi_input_node_id(re_ctrl.current_project());
    let expr_reopen = render_granular_phrase(&mut re_audio, re_midi);
    assert_eq!(
        expr_sha,
        pcm_sha256(&expr_reopen),
        "cold save/reopen must replay expressive granular bounce bit-for-bit"
    );

    // Also prove non-zero `spray = 0.35` is reproducible across two fresh cold opens
    // (fresh instance always initializes `random_seed = DEFAULT_RANDOM_SEED`).
    let mut spray_doc: Value = serde_json::from_slice(&saved_bytes).unwrap();
    let gran_id = spray_doc["state"]["signal"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["type"] == "granulator")
        .and_then(|n| n["id"].as_u64())
        .unwrap();
    for p in spray_doc["state"]["signal"]["initialParameters"]
        .as_array_mut()
        .unwrap()
    {
        if p["nodeId"].as_u64() == Some(gran_id) && p["id"].as_u64() == Some(4) {
            p["value"] = serde_json::json!(0.35);
        }
    }
    let spray_bytes = serde_json::to_vec(&spray_doc).unwrap();
    let spray_pkg_a = ProjectPackage::parse_with_registry(&spray_bytes, &registry).unwrap();
    let (sc_a, mut sa_a) = spray_pkg_a
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .unwrap();
    let spray_pcm_a = render_granular_phrase(&mut sa_a, midi_input_node_id(sc_a.current_project()));
    let spray_pkg_b = ProjectPackage::parse_with_registry(&spray_bytes, &registry).unwrap();
    let (sc_b, mut sa_b) = spray_pkg_b
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .unwrap();
    let spray_pcm_b = render_granular_phrase(&mut sa_b, midi_input_node_id(sc_b.current_project()));
    let spray_sha = pcm_sha256(&spray_pcm_a);
    assert_eq!(
        spray_sha,
        pcm_sha256(&spray_pcm_b),
        "spray=0.35 cold bounces must match bit-for-bit"
    );
    assert_ne!(
        spray_sha, expr_sha,
        "spray=0.35 must audibly scatter grains relative to spray=0.0"
    );

    println!(
        "[#62] PASS granular cloud: decoded_bytes={}B | presets={:?} | default_sha={default_sha} | expressive_sha={expr_sha} (live==reset==reopen) | spray035_cold_sha={spray_sha}",
        summary.total_decoded_bytes, report.preset_peaks
    );
}

#[test]
fn missing_sample_overbudget_and_out_of_range_rates_fail_closed() {
    let registry = full_registry();
    let prov = AssetProvenanceManifest::parse(GRANULAR_PROV_BYTES).expect("parse prov");

    // 1. Versioned missing-sample fixture fails closed in `#54` provenance gate (`MissingAsset`).
    let mut missing_prov = prov.clone();
    missing_prov.package_sha256 = sha256_hex(MISSING_SAMPLE_BYTES);
    assert!(matches!(
        missing_prov.verify_package_bytes(MISSING_SAMPLE_BYTES, 256 * 1024),
        Err(AssetProvenanceError::MissingAsset { .. })
    ));

    // 2. Pre-parse decode budget gate refuses `65,536 B` sample at `32 KiB` ceiling BEFORE parse.
    assert!(matches!(
        prov.verify_package_bytes(GRANULAR_BYTES, 32 * 1024),
        Err(AssetProvenanceError::DecodeBudgetExceeded {
            limit_bytes: 32_768,
            ..
        })
    ));

    // 3. Out-of-range grain density (`999.0 Hz` > `100.0` node ceiling) fails closed on parse.
    let mut bad_density: Value = serde_json::from_slice(GRANULAR_BYTES).unwrap();
    let gran_id = bad_density["state"]["signal"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["type"] == "granulator")
        .and_then(|n| n["id"].as_u64())
        .unwrap();
    for p in bad_density["state"]["signal"]["initialParameters"]
        .as_array_mut()
        .unwrap()
    {
        if p["nodeId"].as_u64() == Some(gran_id) && p["id"].as_u64() == Some(1) {
            p["value"] = serde_json::json!(999.0);
        }
    }
    assert!(matches!(
        ProjectPackage::parse_with_registry(&serde_json::to_vec(&bad_density).unwrap(), &registry),
        Err(PackageError::Project(_))
    ));
}

fn render_granular_partitioned(
    pkg_bytes: &[u8],
    registry: &Arc<NodeRegistry>,
    total_frames: usize,
    partition: &[usize],
) -> (Vec<f32>, usize) {
    let pkg = ProjectPackage::parse_with_registry(pkg_bytes, registry).expect("parse pkg");
    let max_block = partition.iter().copied().max().unwrap_or(BLOCK_FRAMES);
    let (ctrl, mut audio) = pkg
        .prepare_native(SAMPLE_RATE, max_block)
        .expect("prepare partitioned");
    let midi_node = midi_input_node_id(ctrl.current_project());

    let events = [
        (
            0usize,
            EventKind::NoteOn {
                channel: 0,
                note: 57,
                velocity: 112,
            },
        ),
        (
            2_048,
            EventKind::NoteOn {
                channel: 0,
                note: 64,
                velocity: 102,
            },
        ),
        (
            13_500,
            EventKind::NoteOff {
                channel: 0,
                note: 57,
            },
        ),
    ];

    let mut out = Vec::with_capacity(total_frames * 2);
    let mut out_planar = vec![0.0f32; max_block * 2];
    let mut block_events = Vec::new();
    let mut frame = 0usize;
    let mut step_idx = 0usize;
    let mut final_chunk = 0usize;

    while frame < total_frames {
        let scheduled = partition[step_idx % partition.len()];
        let chunk = scheduled.min(total_frames - frame);
        final_chunk = chunk;
        block_events.clear();
        for &(f, kind) in &events {
            if f >= frame && f < frame + chunk {
                block_events.push(TimedEvent {
                    offset: f - frame,
                    node: midi_node,
                    kind,
                });
            }
        }
        out_planar[..chunk * 2].fill(0.0);
        audio
            .process_io_planar(
                &[],
                &mut out_planar[..chunk * 2],
                chunk,
                chunk,
                &block_events,
            )
            .expect("process partitioned");
        for i in 0..chunk {
            let l = out_planar[i];
            let r = out_planar[chunk + i];
            assert!(
                l.is_finite() && r.is_finite(),
                "non-finite sample at frame {}",
                frame + i
            );
            assert!(
                l.abs() <= 4.0 && r.abs() <= 4.0,
                "unbounded sample at frame {}: ({l}, {r})",
                frame + i
            );
            out.push(l);
            out.push(r);
        }
        frame += chunk;
        step_idx += 1;
    }

    (out, final_chunk)
}

#[test]
fn repeated_renders_across_irregular_partitions_and_finite_final_partial_blocks() {
    let registry = full_registry();

    // Build an expressive spray=0.35 variant so stochastic grain scheduling is also
    // exercised across irregular partitions and partial final blocks.
    let mut expr_doc: Value = serde_json::from_slice(GRANULAR_BYTES).unwrap();
    let gran_id = expr_doc["state"]["signal"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["type"] == "granulator")
        .and_then(|n| n["id"].as_u64())
        .unwrap();
    for p in expr_doc["state"]["signal"]["initialParameters"]
        .as_array_mut()
        .unwrap()
    {
        if p["nodeId"].as_u64() == Some(gran_id) {
            match p["id"].as_u64() {
                Some(1) => p["value"] = serde_json::json!(42.0), // density
                Some(3) => p["value"] = serde_json::json!(7.0),  // pitch
                Some(4) => p["value"] = serde_json::json!(0.35), // spray
                _ => {}
            }
        }
    }
    let expr_bytes = serde_json::to_vec(&expr_doc).unwrap();

    // Prime total frame count (16,391): non-aligned with 128 (tail = 7 frames) and
    // non-aligned across all irregular partitions, ending on genuine partial final blocks
    // while note 64 is still actively sustaining!
    let total_frames = 16_391usize;
    let partitions: [(&str, &[usize]); 3] = [
        ("uniform_128", &[128]),
        ("irregular_a", &[19, 64, 113, 29, 128, 7]),
        ("irregular_b", &[31, 97, 53, 128]),
    ];

    for (variant_name, pkg_bytes) in [
        ("default", GRANULAR_BYTES),
        ("spray_035", expr_bytes.as_slice()),
    ] {
        let (ref_pcm_a, ref_tail) =
            render_granular_partitioned(pkg_bytes, &registry, total_frames, partitions[0].1);
        let (ref_pcm_b, _) =
            render_granular_partitioned(pkg_bytes, &registry, total_frames, partitions[0].1);
        assert_eq!(ref_pcm_a.len(), total_frames * 2);
        assert_eq!(ref_tail, total_frames % 128);
        assert!(ref_tail > 0 && ref_tail < 128, "must end on partial block");

        let ref_sha = pcm_sha256(&ref_pcm_a);
        assert_eq!(
            ref_sha,
            pcm_sha256(&ref_pcm_b),
            "{variant_name}: repeated uniform_128 renders must be bit-exact"
        );
        assert!(rms(&ref_pcm_a) > 1e-2, "{variant_name} must be audible");
        // Final partial block itself must contain real finite non-zero audio energy.
        let tail_slice = &ref_pcm_a[(total_frames - ref_tail) * 2..];
        assert!(
            tail_slice.iter().all(|s| s.is_finite()) && rms(tail_slice) > 1e-4,
            "{variant_name}: final partial block ({ref_tail} frames) must carry finite audible signal"
        );

        let mut part_notes = Vec::new();
        for &(label, part) in &partitions[1..] {
            let (run1, tail_frames) =
                render_granular_partitioned(pkg_bytes, &registry, total_frames, part);
            let (run2, _) = render_granular_partitioned(pkg_bytes, &registry, total_frames, part);
            assert_eq!(run1.len(), total_frames * 2);

            // Repeated renders within the same irregular partition must be bit-exact.
            let run1_sha = pcm_sha256(&run1);
            assert_eq!(
                run1_sha,
                pcm_sha256(&run2),
                "{variant_name}/{label}: repeated renders must be bit-exact"
            );

            // Compare irregular partition directly against uniform_128 reference.
            let max_diff = run1
                .iter()
                .zip(&ref_pcm_a)
                .fold(0.0f32, |acc, (&a, &b)| acc.max((a - b).abs()));
            assert_eq!(
                max_diff, 0.0,
                "{variant_name}/{label}: irregular partition must match uniform_128 bit-for-bit (diff={max_diff})"
            );
            assert_eq!(run1_sha, ref_sha);
            part_notes.push(format!("{label}(tail={tail_frames},diff={max_diff:.1})"));
        }

        println!(
            "[#62-verify-partitions] PASS variant={variant_name} total_frames={total_frames} ref_tail={ref_tail} sha={ref_sha} | {}",
            part_notes.join(", ")
        );
    }

    // Also test an explicit 3-frame partial tail (total_frames = 4,099 = 32*128 + 3) across
    // uniform_128 and irregular_a to stress tiny sub-SIMD partial final blocks.
    let (tiny_128, tiny_tail) =
        render_granular_partitioned(GRANULAR_BYTES, &registry, 4_099, &[128]);
    let (tiny_irr, _) =
        render_granular_partitioned(GRANULAR_BYTES, &registry, 4_099, &[19, 64, 113, 29, 128, 7]);
    assert_eq!(tiny_tail, 3);
    assert_eq!(pcm_sha256(&tiny_128), pcm_sha256(&tiny_irr));

    // Negative controls:
    // 1. Oversized block request (`frames > max_frames`) fails closed on `process_io_planar`.
    let pkg = ProjectPackage::parse_with_registry(GRANULAR_BYTES, &registry).unwrap();
    let (_c, mut aud) = pkg.prepare_native(SAMPLE_RATE, 64).unwrap();
    let mut big_out = vec![0.0f32; 128 * 2];
    assert!(
        aud.process_io_planar(&[], &mut big_out, 128, 128, &[])
            .is_err(),
        "requesting 128 frames on a 64-frame prepared processor must fail closed"
    );
    // 2. Missing-sample fixture produces strict silence (contrasting with real embedded cloud).
    let (missing_pcm, _) = render_granular_partitioned(
        MISSING_SAMPLE_BYTES,
        &registry,
        4_099,
        &[19, 64, 113, 29, 128, 7],
    );
    assert_eq!(
        rms(&missing_pcm),
        0.0,
        "missing-sample negative control must stay silent across irregular partitions"
    );

    println!(
        "[#62-verify-partitions] PASS fixture_sha={} | tiny_tail_3f_sha={} | neg_oversized_block=err neg_missing_rms=0.0",
        sha256_hex(GRANULAR_BYTES),
        pcm_sha256(&tiny_128)
    );
}
