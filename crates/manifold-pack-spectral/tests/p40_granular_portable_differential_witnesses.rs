//! P40a-c: Portable Studio differential witnesses for loaded `Granulator` using the
//! common API subset shared with Studio pin `cc42fb663b94811eea403b369a63cc8c53659d03`.
//!
//! Covers (`fixtures/granular_portable_witness_v1.json`):
//! - P40a: Strictly uses `Granulator::new(sr, max_frames, params)`, `load_stereo(pcm, src_sr)`,
//!   and `process_planar` with default onset (`immediate_first_grain = false`), fresh instance,
//!   deterministic synthetic stereo source, `position (param 2) = 0.25`, `spray (param 4) = 0.35`,
//!   full `[0.0, 1.0]` crop — exporting a compact L/R witness slice directly comparable on `cc42fb66`.
//! - P40b: Stepped `60 / 64 / rest / 67` musical sequence driven through explicit note-boundary
//!   parameters (`pitch` = `0 / +4 / rest (active=0) / +7 st`) at `84 BPM` (`1/16` step =
//!   `60 / (84 * 4) s = 8571.428571...` frames -> exact rounded boundaries `[0, 8571, 17143, 25714, 34286]`),
//!   separating the ordered control trace from any host amplitude envelope.
//! - P40c: Mismatched `44.1 -> 48 kHz` stereo crop with nonzero source offset (`[100, 164)` inside
//!   `256` frames) and asymmetric L/R boundary impulses (`+0.90` L at first in-region frame `100`,
//!   `-0.90` R at last in-region frame `163`, `±999.0` outside canaries), pinning exact first and
//!   last in-region converted frame positions for pre-cropped `load_stereo`.
//!
//! Pure upstream test/fixture evidence: zero DSP/ABI/production changes.

use manifold_pack_spectral::granulator::{DEFAULTS, Granulator};
use serde_json::{Value, json};

fn round6(v: f32) -> f64 {
    ((v as f64) * 1_000_000.0).round() / 1_000_000.0
}

fn make_deterministic_stereo_source(sr: f32, frames: usize) -> Vec<f32> {
    let mut pcm = vec![0.0_f32; frames * 2];
    for i in 0..frames {
        let t = i as f32 / sr;
        pcm[i * 2] = 0.35 * (std::f32::consts::TAU * 220.0 * t).sin()
            + 0.10 * (std::f32::consts::TAU * 660.0 * t).sin();
        pcm[i * 2 + 1] = 0.30 * (std::f32::consts::TAU * 330.0 * t).cos()
            - 0.10 * (std::f32::consts::TAU * 550.0 * t).sin();
    }
    pcm
}

fn build_p40a_portable_witness() -> Value {
    const SR: f32 = 48_000.0;
    const SRC_FRAMES: usize = 4096;
    const BLOCK: usize = 256;

    // Strictly common API subset present at `cc42fb663b94811eea403b369a63cc8c53659d03`:
    // `Granulator::new`, `load_stereo`, `process_planar`, default onset, `[0.0, 1.0]` crop.
    let mut params = DEFAULTS;
    params[0] = 60.0; // grainSizeMs
    params[1] = 20.0; // density = 20 Hz -> first default spawn at frame 2400 (0-based 2399)!
    params[2] = 0.25; // position (param 2)
    params[3] = 0.0; // pitch
    params[4] = 0.35; // spray (param 4)
    params[5] = 1.0; // wetMix
    params[6] = 0.0; // freeze
    params[7] = 0.0; // Hann
    params[8] = 1.0; // active
    params[9] = 0.0; // regionStart
    params[10] = 1.0; // regionEnd

    let mut g = Granulator::new(SR, BLOCK, params);
    let pcm = make_deterministic_stereo_source(SR, SRC_FRAMES);
    assert!(g.load_stereo(pcm, SR));

    const TOTAL: usize = 4096;
    let zero = [0.0_f32; BLOCK];
    let mut all_l = vec![0.0_f32; TOTAL];
    let mut all_r = vec![0.0_f32; TOTAL];
    for blk in 0..(TOTAL / BLOCK) {
        let s = blk * BLOCK;
        g.process_planar(
            [&zero, &zero],
            [&mut all_l[s..s + BLOCK], &mut all_r[s..s + BLOCK]],
        );
    }

    // Default onset with density=20 Hz at 48 kHz: interval = 2400 frames;
    // frames 0..2399 are silent, frame 2399 spawns grain 0 (Hann(0) == 0.0),
    // first nonzero sample emerges at frame 2400!
    let first_nonzero_frame = all_l
        .iter()
        .zip(&all_r)
        .position(|(&l, &r)| l != 0.0 || r != 0.0)
        .expect("default-onset grain must become nonzero within 4096 frames");

    // Export a compact 12-sample L/R window starting at frame 2800 (mid-grain) for differential check.
    let witness_start = 2800usize;
    let witness_l: Vec<f64> = all_l[witness_start..witness_start + 12]
        .iter()
        .map(|&v| round6(v))
        .collect();
    let witness_r: Vec<f64> = all_r[witness_start..witness_start + 12]
        .iter()
        .map(|&v| round6(v))
        .collect();

    json!({
        "common_api_pin": "cc42fb663b94811eea403b369a63cc8c53659d03",
        "sample_rate_hz": SR,
        "source_frames": SRC_FRAMES,
        "block_size": BLOCK,
        "params": params.iter().map(|&v| round6(v)).collect::<Vec<_>>(),
        "default_onset_first_nonzero_frame": first_nonzero_frame,
        "witness_start_frame": witness_start,
        "witness_l": witness_l,
        "witness_r": witness_r,
    })
}

fn build_p40b_stepped_84bpm_witness() -> Value {
    // Stepped 60 / 64 / rest / 67 at 84 BPM (16th-note grid = 0.25 beat = 60/(84*4) s).
    // Exact rounded step boundaries at 48 kHz:
    //   step k frame = round(k * 48000.0 * 60.0 / (84.0 * 4.0))
    //   k=0: 0, k=1: 8571, k=2: 17143, k=3: 25714, k=4: 34286.
    const SR: f32 = 48_000.0;
    const BPM: f64 = 84.0;
    let step_frame =
        |k: usize| -> usize { ((k as f64) * (SR as f64) * 60.0 / (BPM * 4.0)).round() as usize };
    let boundaries = [
        step_frame(0),
        step_frame(1),
        step_frame(2),
        step_frame(3),
        step_frame(4),
    ];
    let total = boundaries[4];

    // Ordered control trace (explicitly separated from any host amplitude envelope):
    let steps = [
        ("note_60", boundaries[0], Some(60u8), 0.0_f32, 1.0_f32),
        ("note_64", boundaries[1], Some(64u8), 4.0_f32, 1.0_f32),
        ("rest", boundaries[2], None, 4.0_f32, 0.0_f32),
        ("note_67", boundaries[3], Some(67u8), 7.0_f32, 1.0_f32),
    ];

    let mut params = DEFAULTS;
    params[0] = 50.0; // grainSizeMs
    params[1] = 25.0; // density = 25 Hz (interval = 1920 frames; fits well inside 8571-frame step!)
    params[2] = 0.25;
    params[3] = 0.0;
    params[4] = 0.10;
    params[5] = 1.0;
    params[7] = 0.0;
    params[8] = 1.0;

    let mut g = Granulator::new(SR, 256, params);
    assert!(g.load_stereo(make_deterministic_stereo_source(SR, 4096), SR));

    let zero = vec![0.0_f32; total];
    let mut ol = vec![0.0_f32; total];
    let mut or = vec![0.0_f32; total];
    let mut control_trace = Vec::new();
    let mut step_peaks = Vec::new();

    for (idx, &(label, start, midi_note, pitch_st, active)) in steps.iter().enumerate() {
        let end = boundaries[idx + 1];
        assert!(g.set_parameter(3, pitch_st));
        assert!(g.set_parameter(8, active));
        control_trace.push(json!({
            "step": label,
            "start_frame": start,
            "end_frame_exclusive": end,
            "duration_frames": end - start,
            "midi_note": midi_note,
            "pitch_semitones": pitch_st,
            "active_param_8": active,
        }));
        g.process_planar(
            [&zero[start..end], &zero[start..end]],
            [&mut ol[start..end], &mut or[start..end]],
        );
        let peak = ol[start..end]
            .iter()
            .chain(&or[start..end])
            .fold(0.0_f32, |a, &s| a.max(s.abs()));
        step_peaks.push(round6(peak));
    }

    // Verify split-block parity at 64-frame blocks aligned to the exact 84 BPM step boundaries!
    let mut g_live = Granulator::new(SR, 64, params);
    assert!(g_live.load_stereo(make_deterministic_stereo_source(SR, 4096), SR));
    let mut ll = vec![0.0_f32; total];
    let mut lr = vec![0.0_f32; total];
    for (idx, &(_, start, _, pitch_st, active)) in steps.iter().enumerate() {
        let end = boundaries[idx + 1];
        assert!(g_live.set_parameter(3, pitch_st));
        assert!(g_live.set_parameter(8, active));
        let mut cursor = start;
        while cursor < end {
            let n = 64usize.min(end - cursor);
            g_live.process_planar(
                [&zero[cursor..cursor + n], &zero[cursor..cursor + n]],
                [&mut ll[cursor..cursor + n], &mut lr[cursor..cursor + n]],
            );
            cursor += n;
        }
    }
    assert_eq!(
        ol, ll,
        "P40b 84 BPM stepped sequence must be bit-exact across 64-frame live blocks (L)"
    );
    assert_eq!(
        or, lr,
        "P40b 84 BPM stepped sequence must be bit-exact across 64-frame live blocks (R)"
    );

    json!({
        "sample_rate_hz": SR,
        "bpm": BPM,
        "subdivision": "1/16",
        "step_boundaries_frames": boundaries,
        "host_envelope_separated": true,
        "control_trace": control_trace,
        "step_output_peaks": step_peaks,
    })
}

fn build_p40c_mismatched_nonzero_offset_crop() -> Value {
    // Source at 44.1 kHz, 256 frames total; nonzero native crop [100, 164) (64 source frames):
    // - Frame 100 (first in-region): L = +0.90, R = +0.05 (asymmetric start impulse)
    // - Frames 101..163 (interior):  L = +0.05, R = -0.05
    // - Frame 163 (last in-region):  L = +0.05, R = -0.90 (asymmetric end impulse)
    // - Outside [100, 164):          L = +999.0, R = -999.0 (guard canaries)
    const SRC_SR: f32 = 44_100.0;
    const DST_SR: f32 = 48_000.0;
    const SRC_TOTAL: usize = 256;
    const SRC_START: usize = 100;
    const SRC_END: usize = 164;
    const SRC_CROP_LEN: usize = SRC_END - SRC_START; // 64

    let mut full = vec![0.0_f32; SRC_TOTAL * 2];
    for i in 0..SRC_TOTAL {
        if i == SRC_START {
            full[i * 2] = 0.90;
            full[i * 2 + 1] = 0.05;
        } else if i + 1 == SRC_END {
            full[i * 2] = 0.05;
            full[i * 2 + 1] = -0.90;
        } else if (SRC_START..SRC_END).contains(&i) {
            full[i * 2] = 0.05;
            full[i * 2 + 1] = -0.05;
        } else {
            full[i * 2] = 999.0;
            full[i * 2 + 1] = -999.0;
        }
    }

    // Pre-cropped slice `[SRC_START..SRC_END)` loaded via portable `load_stereo(..., 44_100.0)`
    // into a 48 kHz `Granulator`:
    //   expected target frames = round(64 * 48000 / 44100) = round(69.65986) = 70 frames!
    //   first in-region target frame = 0 (maps to source pos 0.0 -> exact L = +0.90!)
    //   last in-region target frame = 69 (maps to source pos 69 * 44100/48000 = 63.39375 ->
    //     clamped first=63, second=63 -> exact R = -0.90!)
    let cropped = full[SRC_START * 2..SRC_END * 2].to_vec();
    let expected_target_frames =
        ((SRC_CROP_LEN as f64 * DST_SR as f64 / SRC_SR as f64).round() as usize).max(2);
    assert_eq!(expected_target_frames, 70);

    let mut params = DEFAULTS;
    params[0] = 20.0;
    params[1] = 20.0;
    params[2] = 0.0; // anchor at start of region (frame 0)
    params[3] = 0.0;
    params[4] = 0.0;
    params[5] = 1.0;
    params[7] = 3.0; // Tukey
    params[8] = 1.0;
    params[9] = 0.0;
    params[10] = 1.0;

    let mut g_pre = Granulator::new(DST_SR, 256, params);
    assert!(g_pre.load_stereo(cropped, SRC_SR));
    assert_eq!(
        g_pre.source_region_bounds(),
        Some((0, expected_target_frames))
    );

    let src_buf = g_pre.shared_source().unwrap().as_interleaved();
    let first_l = src_buf[0];
    let first_r = src_buf[1];
    let last_idx = expected_target_frames - 1;
    let last_l = src_buf[last_idx * 2];
    let last_r = src_buf[last_idx * 2 + 1];
    let pre_crop_max = src_buf.iter().fold(0.0_f32, |a, &s| a.max(s.abs()));

    // Render 3000 samples (passes default onset at 2400) to confirm clean bounded playback.
    let z = [0.0_f32; 3000];
    let mut ol = [0.0_f32; 3000];
    let mut or = [0.0_f32; 3000];
    g_pre.process_planar([&z, &z], [&mut ol, &mut or]);
    let pre_render_peak = ol.iter().chain(&or).fold(0.0_f32, |a, &s| a.max(s.abs()));

    // Full-buffer comparison (mapping nonzero offset [100, 164) onto 256-frame resampled buffer):
    //   output_frames = round(256 * 48000 / 44100) = 279;
    //   rounded r0 = round(100/256 * 279) = 109, r1 = round(164/256 * 279) = 179!
    let mut g_full = Granulator::new(DST_SR, 256, params);
    assert!(g_full.set_parameter(9, SRC_START as f32 / SRC_TOTAL as f32));
    assert!(g_full.set_parameter(10, SRC_END as f32 / SRC_TOTAL as f32));
    assert!(g_full.load_stereo(full, SRC_SR));
    let (full_start, full_end) = g_full.source_region_bounds().unwrap();
    let full_buf = g_full.shared_source().unwrap().as_interleaved();
    let mut full_in_region_peak = 0.0_f32;
    for f in full_start..full_end {
        full_in_region_peak = full_in_region_peak
            .max(full_buf[f * 2].abs())
            .max(full_buf[f * 2 + 1].abs());
    }

    json!({
        "source_rate_hz": SRC_SR,
        "target_rate_hz": DST_SR,
        "source_total_frames": SRC_TOTAL,
        "source_crop_start": SRC_START,
        "source_crop_end_exclusive": SRC_END,
        "pre_cropped_target_frames": expected_target_frames,
        "pre_cropped_first_frame_index": 0,
        "pre_cropped_last_frame_index": last_idx,
        "pre_cropped_first_lr": [round6(first_l), round6(first_r)],
        "pre_cropped_last_lr": [round6(last_l), round6(last_r)],
        "pre_cropped_buffer_max_abs": round6(pre_crop_max),
        "pre_cropped_render_peak": round6(pre_render_peak),
        "full_buffer_rounded_bounds": [full_start, full_end],
        "full_buffer_in_region_bleed_peak": round6(full_in_region_peak),
    })
}

fn build_fixture() -> Value {
    json!({
        "schema": "manifold.granular_portable_witness.v1",
        "p40a_portable_loaded_witness": build_p40a_portable_witness(),
        "p40b_stepped_84bpm_sequence": build_p40b_stepped_84bpm_witness(),
        "p40c_mismatched_nonzero_offset_crop": build_p40c_mismatched_nonzero_offset_crop(),
    })
}

#[test]
fn p40_portable_differential_witness_fixture_and_invariants() {
    let generated = build_fixture();
    let fixture_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/granular_portable_witness_v1.json"
    );
    let committed: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_path).expect("read granular_portable_witness_v1.json"),
    )
    .expect("parse granular_portable_witness_v1.json");
    assert_eq!(
        generated, committed,
        "live P40 portable witness drifted from committed granular_portable_witness_v1.json"
    );

    // Direct invariants on parsed JSON:
    let a = &committed["p40a_portable_loaded_witness"];
    assert_eq!(a["default_onset_first_nonzero_frame"].as_u64(), Some(2400));
    assert_eq!(a["witness_l"].as_array().unwrap().len(), 12);
    assert_eq!(a["witness_r"].as_array().unwrap().len(), 12);

    let b = &committed["p40b_stepped_84bpm_sequence"];
    let peaks = b["step_output_peaks"].as_array().unwrap();
    assert!(peaks[0].as_f64().unwrap() > 0.05); // note 60
    assert!(peaks[1].as_f64().unwrap() > 0.05); // note 64
    assert_eq!(peaks[2].as_f64(), Some(0.0)); // rest (active=0) -> exact silence
    assert!(peaks[3].as_f64().unwrap() > 0.05); // note 67

    let c = &committed["p40c_mismatched_nonzero_offset_crop"];
    assert_eq!(c["pre_cropped_target_frames"].as_u64(), Some(70));
    assert_eq!(c["pre_cropped_first_frame_index"].as_u64(), Some(0));
    assert_eq!(c["pre_cropped_last_frame_index"].as_u64(), Some(69));
    assert_eq!(c["pre_cropped_first_lr"][0].as_f64(), Some(0.9));
    assert_eq!(c["pre_cropped_last_lr"][1].as_f64(), Some(-0.9));
    assert!(c["pre_cropped_buffer_max_abs"].as_f64().unwrap() <= 0.901);
    assert!(c["full_buffer_in_region_bleed_peak"].as_f64().unwrap() > 10.0);
}
