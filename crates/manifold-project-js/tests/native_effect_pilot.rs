//! Native Manifold Effect pilot (`#49`): Velvet Chamber (`arts.shamanic.manifold.velvet-chamber`).
//!
//! Exercises the canonical `manifold.package` v1 stereo insert fixture authored via
//! Manifold's Device DSL (`examples/native-devices/velvet-chamber.mjs`) across:
//! - Stereo insert channel layout (2-in / 2-out), stable semantic control IDs, and starting preset
//! - Non-zero oversampling latency reporting and dry-branch PDC impulse alignment
//! - True PDC-aligned bypass (`wetMix = 0.0`), active wet stereo decorrelation, and finite decaying tail
//! - Two independent instances with distinct settings surviving cold save/reload bit-for-bit
//! - Live graph replacement and undo back to the prior snapshot with bit-exact PCM parity
//! - Explicit failure cases (buffer/layout mismatch, invalid controls, malformed package)

use std::sync::Arc;

use manifold_core::custom_node::NodeRegistry;
use manifold_native::packs::register_official_packs;
use manifold_project_js::deterministic_replay::sha256_hex;
use manifold_project_js::native_host::{NativeScriptAudio, NativeScriptControl};
use manifold_project_js::package::{PackageError, ProjectPackage};
use serde_json::Value;

const FIXTURE_BYTES: &[u8] = include_bytes!("fixtures/velvet-chamber.manifold.json");
const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 128;

const EXPECTED_CONTROLS: &[&str] = &[
    "/cutoffHz",
    "/decaySec",
    "/diffusion",
    "/driveDb",
    "/highDampHz",
    "/outputLevel",
    "/resonance",
    "/size",
    "/wetMix",
];

fn full_registry() -> Arc<NodeRegistry> {
    let mut registry = NodeRegistry::new();
    register_official_packs(&mut registry).expect("official packs register cleanly");
    Arc::new(registry)
}

fn preset_values(project_bytes: &[u8], name: &str) -> Vec<(String, f64)> {
    let doc: Value = serde_json::from_slice(project_bytes).expect("valid project json");
    let preset = doc["presets"]
        .as_array()
        .expect("presets array")
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("preset `{name}` missing"));
    let mut entries: Vec<(String, f64)> = preset["values"]
        .as_object()
        .expect("preset values object")
        .iter()
        .map(|(k, v)| (k.clone(), v.as_f64().expect("finite preset value")))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

fn apply_control(
    control: &mut NativeScriptControl,
    audio: &mut NativeScriptAudio,
    path: &str,
    value: f64,
) {
    control
        .begin_set_path(path, value)
        .unwrap_or_else(|e| panic!("begin_set_path({path}, {value}) failed: {e:?}"));
    let zeros = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut scratch = vec![0.0f32; BLOCK_FRAMES * 2];
    audio
        .process_io_planar(&zeros, &mut scratch, BLOCK_FRAMES, BLOCK_FRAMES, &[])
        .expect("publish control block");
    let _ = control.poll().expect("poll control publication");
    assert!(!control.is_pending());
}

fn apply_preset(
    control: &mut NativeScriptControl,
    audio: &mut NativeScriptAudio,
    project_bytes: &[u8],
    preset_name: &str,
) {
    for (path, value) in preset_values(project_bytes, preset_name) {
        apply_control(control, audio, &path, value);
    }
    audio.reset_processing();
}

fn publish_replacement(
    control: &mut NativeScriptControl,
    audio: &mut NativeScriptAudio,
    bundle: &str,
    saved_state: &[u8],
) {
    control
        .begin_load_script(bundle, saved_state)
        .expect("begin_load_script");
    let zeros = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut scratch = vec![0.0f32; BLOCK_FRAMES * 2];
    audio
        .process_io_planar(&zeros, &mut scratch, BLOCK_FRAMES, BLOCK_FRAMES, &[])
        .expect("publish replacement block");
    let _ = control.poll().expect("poll replacement");
    assert!(!control.is_pending());
    audio.reset_processing();
}

/// Process planar-stereo `(in_l, in_r)` through a live stereo insert and return
/// interleaved stereo `[L0, R0, L1, R1, ...]`.
fn render_stereo(audio: &mut NativeScriptAudio, in_l: &[f32], in_r: &[f32]) -> Vec<f32> {
    assert_eq!(in_l.len(), in_r.len());
    let total_frames = in_l.len();
    let mut out = Vec::with_capacity(total_frames * 2);
    let mut in_planar = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut out_planar = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut frame = 0usize;
    while frame < total_frames {
        let chunk = BLOCK_FRAMES.min(total_frames - frame);
        in_planar.fill(0.0);
        out_planar.fill(0.0);
        in_planar[..chunk].copy_from_slice(&in_l[frame..frame + chunk]);
        in_planar[BLOCK_FRAMES..BLOCK_FRAMES + chunk].copy_from_slice(&in_r[frame..frame + chunk]);
        audio
            .process_io_planar(&in_planar, &mut out_planar, BLOCK_FRAMES, chunk, &[])
            .expect("process_io_planar");
        let (ol, or) = out_planar.split_at(BLOCK_FRAMES);
        for i in 0..chunk {
            out.push(ol[i]);
            out.push(or[i]);
        }
        frame += chunk;
    }
    out
}

fn pcm_sha256(interleaved: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(interleaved.len() * 4);
    for &sample in interleaved {
        let canonical = if sample == 0.0 { 0.0f32 } else { sample };
        bytes.extend_from_slice(&canonical.to_le_bytes());
    }
    sha256_hex(&bytes)
}

fn peak_and_rms(samples: &[f32]) -> (f32, f32) {
    let mut peak = 0.0f32;
    let mut sum_sq = 0.0f64;
    for &s in samples {
        assert!(s.is_finite(), "non-finite sample: {s}");
        peak = peak.max(s.abs());
        sum_sq += f64::from(s) * f64::from(s);
    }
    let rms = if samples.is_empty() {
        0.0
    } else {
        (sum_sq / samples.len() as f64).sqrt() as f32
    };
    (peak, rms)
}

fn diff_rms(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    let sum_sq: f64 = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| {
            let d = f64::from(x) - f64::from(y);
            d * d
        })
        .sum();
    (sum_sq / a.len().max(1) as f64).sqrt() as f32
}

/// Deterministic short stereo musical burst (two-tone transient + silence tail).
fn test_burst(total_frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0f32; total_frames];
    let mut r = vec![0.0f32; total_frames];
    let burst_len = 4_800.min(total_frames);
    for i in 0..burst_len {
        let t = i as f32 / SAMPLE_RATE;
        let env = (1.0 - (i as f32 / burst_len as f32)).powi(2);
        l[i] = env
            * (0.45 * (std::f32::consts::TAU * 220.0 * t).sin()
                + 0.25 * (std::f32::consts::TAU * 660.0 * t).sin());
        r[i] = env
            * (0.45 * (std::f32::consts::TAU * 220.0 * t).sin()
                + 0.25 * (std::f32::consts::TAU * 554.37 * t).sin());
    }
    (l, r)
}

#[test]
fn velvet_chamber_v1_package_channel_layout_latency_and_controls() {
    let registry = full_registry();
    let package = ProjectPackage::parse_with_registry(FIXTURE_BYTES, &registry)
        .expect("canonical velvet-chamber v1 fixture must parse");
    assert_eq!(package.id, "arts.shamanic.manifold.velvet-chamber");
    assert_eq!(package.version, "1.0.0");

    let doc: Value = serde_json::from_slice(package.state()).expect("project json");
    let mut paths: Vec<String> = doc["endpoints"]
        .as_array()
        .expect("endpoints array")
        .iter()
        .map(|ep| ep["path"].as_str().expect("endpoint path").to_owned())
        .collect();
    paths.sort();
    assert_eq!(paths, EXPECTED_CONTROLS);

    let warm = preset_values(package.state(), "Warm Studio Chamber");
    let bright = preset_values(package.state(), "Bright Slap Hall");
    assert_eq!(warm.len(), EXPECTED_CONTROLS.len());
    assert_eq!(bright.len(), EXPECTED_CONTROLS.len());
    assert_ne!(warm, bright);

    let (_control, audio) = package
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare velvet-chamber");
    let io = audio.io_layout().expect("effect declares stereo IO layout");
    assert_eq!(io.inputs.len(), 1);
    assert_eq!(io.inputs[0].channels, 2);
    assert_eq!(io.outputs.len(), 1);
    assert_eq!(io.outputs[0].channels, 2);

    let latency = audio.latency_samples();
    let tail = audio.tail_samples();
    assert!(
        latency > 0,
        "2x-oversampled analogFilter must report non-zero PDC latency, got {latency}"
    );
    assert!(
        tail.is_some_and(|t| t >= SAMPLE_RATE as u32),
        "FDN chamber must declare finite non-zero tail length, got {tail:?}"
    );
    eprintln!("velvet-chamber layout: 2-in/2-out, latency={latency} samples, tail={tail:?}");
}

#[test]
fn velvet_chamber_impulse_bypass_latency_alignment_and_tail() {
    let registry = full_registry();
    let package = ProjectPackage::parse_with_registry(FIXTURE_BYTES, &registry).unwrap();
    let (mut control, mut audio) = package.prepare_native(SAMPLE_RATE, BLOCK_FRAMES).unwrap();
    let latency = audio.latency_samples();

    // Unit stereo impulse at sample 0 followed by 2 seconds of silence
    let total_frames = 96_000;
    let mut imp_l = vec![0.0f32; total_frames];
    let mut imp_r = vec![0.0f32; total_frames];
    imp_l[0] = 1.0;
    imp_r[0] = 1.0;

    // 1. Bypass (wetMix = 0.0): exact PDC-aligned unity impulse at frame == latency, zero before & after
    apply_control(&mut control, &mut audio, "/wetMix", 0.0);
    audio.reset_processing();
    let pcm_bypass = render_stereo(&mut audio, &imp_l[..2_048], &imp_r[..2_048]);
    let (bypass_peak, _) = peak_and_rms(&pcm_bypass);
    assert!(
        (bypass_peak - 1.0).abs() < 1e-6,
        "bypass impulse peak should be unity, got {bypass_peak}"
    );
    for frame in 0..2_048 {
        let l = pcm_bypass[frame * 2];
        let r = pcm_bypass[frame * 2 + 1];
        if frame == latency {
            assert!(
                (l - 1.0).abs() < 1e-6 && (r - 1.0).abs() < 1e-6,
                "bypass impulse must land at exact PDC latency={latency}, got ({l}, {r})"
            );
        } else {
            assert!(
                l.abs() < 1e-6 && r.abs() < 1e-6,
                "bypass must be silent at frame {frame} != {latency}, got ({l}, {r})"
            );
        }
    }

    // 2. Active wet preset (Warm Studio Chamber, wetMix = 0.38): aligned dry + stereo wet tail
    apply_preset(
        &mut control,
        &mut audio,
        package.state(),
        "Warm Studio Chamber",
    );
    let pcm_wet = render_stereo(&mut audio, &imp_l, &imp_r);
    let (wet_peak, wet_rms) = peak_and_rms(&pcm_wet);
    let dry_l_at_lat = pcm_wet[latency * 2];
    assert!(
        (dry_l_at_lat - 0.62).abs() < 0.05,
        "dry impulse component should land at latency={latency} (~0.62), got {dry_l_at_lat:.4}"
    );
    // Measure early reverb tail (frames 2_000..24_000) vs late tail (frames 72_000..96_000)
    let (_, early_tail_rms) = peak_and_rms(&pcm_wet[2_000 * 2..24_000 * 2]);
    let (_, late_tail_rms) = peak_and_rms(&pcm_wet[72_000 * 2..96_000 * 2]);
    assert!(
        early_tail_rms > 0.001 && late_tail_rms < early_tail_rms * 0.45,
        "chamber tail must ring and decay cleanly: early={early_tail_rms:.5} late={late_tail_rms:.5}"
    );
    // Stereo decorrelation across L and R in the wet tail
    let tail_l: Vec<f32> = pcm_wet[2_000 * 2..24_000 * 2]
        .iter()
        .step_by(2)
        .copied()
        .collect();
    let tail_r: Vec<f32> = pcm_wet[2_000 * 2 + 1..24_000 * 2]
        .iter()
        .step_by(2)
        .copied()
        .collect();
    let stereo_diff = diff_rms(&tail_l, &tail_r);
    assert!(
        stereo_diff > 0.001,
        "stereo reverb tail must decorrelate L/R channels, got diff_rms={stereo_diff:.6}"
    );

    // 3. Reset determinism: repeat impulse render matches bit-for-bit
    let wet_sha = pcm_sha256(&pcm_wet);
    audio.reset_processing();
    let pcm_wet_repeat = render_stereo(&mut audio, &imp_l, &imp_r);
    assert_eq!(
        pcm_sha256(&pcm_wet_repeat),
        wet_sha,
        "effect reset replay must match bit-for-bit"
    );
    eprintln!(
        "velvet-chamber impulse: latency={latency} bypass_peak={bypass_peak:.4} wet_peak={wet_peak:.4} \
         wet_rms={wet_rms:.5} early_tail={early_tail_rms:.5} late_tail={late_tail_rms:.5} \
         lr_diff={stereo_diff:.5} sha256={wet_sha}"
    );
}

#[test]
fn velvet_chamber_two_independent_instances_save_reload_replace_and_undo() {
    let registry = full_registry();
    let package = ProjectPackage::parse_with_registry(FIXTURE_BYTES, &registry).unwrap();
    let (in_l, in_r) = test_burst(32_000);

    // Prepare two completely independent insert instances side by side
    let (mut ctrl_a, mut audio_a) = package.prepare_native(SAMPLE_RATE, BLOCK_FRAMES).unwrap();
    let (mut ctrl_b, mut audio_b) = package.prepare_native(SAMPLE_RATE, BLOCK_FRAMES).unwrap();

    apply_preset(
        &mut ctrl_a,
        &mut audio_a,
        package.state(),
        "Warm Studio Chamber",
    );
    apply_preset(
        &mut ctrl_b,
        &mut audio_b,
        package.state(),
        "Bright Slap Hall",
    );

    // Process both instances interleaved block-by-block to prove strict isolation
    let mut pcm_a = Vec::with_capacity(in_l.len() * 2);
    let mut pcm_b = Vec::with_capacity(in_l.len() * 2);
    let mut in_planar = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut out_a = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut out_b = vec![0.0f32; BLOCK_FRAMES * 2];
    let mut frame = 0usize;
    while frame < in_l.len() {
        let chunk = BLOCK_FRAMES.min(in_l.len() - frame);
        in_planar.fill(0.0);
        in_planar[..chunk].copy_from_slice(&in_l[frame..frame + chunk]);
        in_planar[BLOCK_FRAMES..BLOCK_FRAMES + chunk].copy_from_slice(&in_r[frame..frame + chunk]);
        audio_a
            .process_io_planar(&in_planar, &mut out_a, BLOCK_FRAMES, chunk, &[])
            .unwrap();
        audio_b
            .process_io_planar(&in_planar, &mut out_b, BLOCK_FRAMES, chunk, &[])
            .unwrap();
        for i in 0..chunk {
            pcm_a.push(out_a[i]);
            pcm_a.push(out_a[BLOCK_FRAMES + i]);
            pcm_b.push(out_b[i]);
            pcm_b.push(out_b[BLOCK_FRAMES + i]);
        }
        frame += chunk;
    }

    let sha_a = pcm_sha256(&pcm_a);
    let sha_b = pcm_sha256(&pcm_b);
    let instance_diff = diff_rms(&pcm_a, &pcm_b);
    assert!(
        sha_a != sha_b && instance_diff > 0.01,
        "two instances with contrasting presets must remain distinct: diff_rms={instance_diff:.5}"
    );

    // Save both instances to separate portable manifold.package v1 blobs and cold-restore both
    let state_a = audio_a.stop_and_snapshot().expect("snapshot A");
    let state_b = audio_b.stop_and_snapshot().expect("snapshot B");
    let pkg_bytes_a = package.save_with_state(&state_a).expect("save A");
    let pkg_bytes_b = package.save_with_state(&state_b).expect("save B");

    let (_, mut restored_a) = ProjectPackage::parse_with_registry(&pkg_bytes_a, &registry)
        .expect("reopen A")
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare A");
    let (_, mut restored_b) = ProjectPackage::parse_with_registry(&pkg_bytes_b, &registry)
        .expect("reopen B")
        .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
        .expect("prepare B");

    let sha_restored_a = pcm_sha256(&render_stereo(&mut restored_a, &in_l, &in_r));
    let sha_restored_b = pcm_sha256(&render_stereo(&mut restored_b, &in_l, &in_r));
    assert_eq!(sha_restored_a, sha_a, "cold restore A diverged");
    assert_eq!(sha_restored_b, sha_b, "cold restore B diverged");

    // Live replacement (A -> B) and undo (B -> A) on one running host
    let (mut ctrl_live, mut audio_live) =
        ProjectPackage::parse_with_registry(&pkg_bytes_a, &registry)
            .unwrap()
            .prepare_native(SAMPLE_RATE, BLOCK_FRAMES)
            .unwrap();
    assert_eq!(
        pcm_sha256(&render_stereo(&mut audio_live, &in_l, &in_r)),
        sha_a
    );

    publish_replacement(&mut ctrl_live, &mut audio_live, &package.bundle, &state_b);
    assert_eq!(
        pcm_sha256(&render_stereo(&mut audio_live, &in_l, &in_r)),
        sha_b,
        "live replacement A -> B must match instance B bit-for-bit"
    );

    publish_replacement(&mut ctrl_live, &mut audio_live, &package.bundle, &state_a);
    assert_eq!(
        pcm_sha256(&render_stereo(&mut audio_live, &in_l, &in_r)),
        sha_a,
        "undo replacement B -> A must restore instance A bit-for-bit"
    );

    eprintln!(
        "velvet-chamber 2-instance + replace/undo PASS: A={sha_a} B={sha_b} diff_rms={instance_diff:.4}"
    );
}

#[test]
fn velvet_chamber_failure_cases_reject_without_corrupting_state_or_bytes() {
    let registry = full_registry();
    let original_sha = sha256_hex(FIXTURE_BYTES);
    let package = ProjectPackage::parse_with_registry(FIXTURE_BYTES, &registry).unwrap();
    let (in_l, in_r) = test_burst(16_000);

    let (mut control, mut audio) = package.prepare_native(SAMPLE_RATE, BLOCK_FRAMES).unwrap();
    let baseline_sha = pcm_sha256(&render_stereo(&mut audio, &in_l, &in_r));

    // 1. Buffer/layout mismatch (mono input passed to stereo insert) must error cleanly
    let mono_in = vec![0.0f32; BLOCK_FRAMES];
    let mut stereo_out = vec![0.0f32; BLOCK_FRAMES * 2];
    assert!(
        audio
            .process_io_planar(&mono_in, &mut stereo_out, BLOCK_FRAMES, BLOCK_FRAMES, &[])
            .is_err(),
        "undersized mono input buffer must be rejected on stereo insert"
    );

    // 2. Unknown control path & NaN parameter write refused without mutating live DSP state
    assert!(control.begin_set_path("/unknownKnob", 0.5).is_err());
    assert!(control.begin_set_path("/wetMix", f64::NAN).is_err());
    assert!(!control.is_pending());

    audio.reset_processing();
    let after_sha = pcm_sha256(&render_stereo(&mut audio, &in_l, &in_r));
    assert_eq!(
        after_sha, baseline_sha,
        "refused calls must not alter subsequent audio"
    );

    // 3. Malformed / corrupted v1 packages rejected without touching original bytes
    let mut bad_hash: Value = serde_json::from_slice(FIXTURE_BYTES).unwrap();
    bad_hash["control"]["sha256"] = Value::String("f".repeat(64));
    assert!(matches!(
        ProjectPackage::parse_with_registry(&serde_json::to_vec(&bad_hash).unwrap(), &registry),
        Err(PackageError::BundleHash)
    ));
    let mut extra_key: Value = serde_json::from_slice(FIXTURE_BYTES).unwrap();
    extra_key["extra"] = Value::from(1);
    assert!(matches!(
        ProjectPackage::parse_with_registry(&serde_json::to_vec(&extra_key).unwrap(), &registry),
        Err(PackageError::Invalid("package format"))
    ));
    assert_eq!(sha256_hex(FIXTURE_BYTES), original_sha);
}
