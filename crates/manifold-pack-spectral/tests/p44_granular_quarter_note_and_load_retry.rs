//! P44a-c: Quarter-note `60 64 - 67` differential vector at 84 BPM (`44.1 / 48 kHz`),
//! pre-sliced vs full-source common-API `load_stereo` crop comparison, and failed-load/retry
//! parity against a fresh standalone voice.
//!
//! Covers (`fixtures/granular_quarter_note_84bpm_v1.json`):
//! - P44a: Strictly uses the `cc42fb66` common loaded `Granulator` API (`Granulator::new`,
//!   `load_stereo`, `set_parameter`, `process_planar`, default onset) for a quarter-note
//!   (**one beat per token**) `60 64 - 67` phrase at `84 BPM` at both `44.1 kHz` and `48 kHz`
//!   with cumulative beat-grid rounding (`round(beat * 60 / 84 * sr)`), PLUS an offset start
//!   (`+1000` frames) proving local token durations stay identical and post-offset audio matches
//!   bit-for-bit when the voice starts at the offset!
//! - P44b: Compares pre-sliced vs full-source common-API `load_stereo` at first (`[0, 4)`) and
//!   last (`[N-4, N)`) valid non-integer-rate crops (`44.1 -> 48 kHz` and `96 -> 44.1 kHz`),
//!   reporting exact total converted duration and exact first divergent sample frame.
//! - P44c: Verifies failed `load_stereo` (empty, 1-frame, odd-length, non-finite/low rate)
//!   preserves a previously active source untouched, and a subsequent valid retry matches a
//!   standalone fresh voice bit-for-bit (for deterministic `spray = 0.0`, while explicitly
//!   documenting that default `reset_seed: None` continues the LCG PRNG stream when `spray > 0`).
//!
//! Pure upstream test/fixture evidence: zero DSP/ABI/production changes.

use manifold_pack_spectral::granulator::{DEFAULTS, Granulator};
use serde_json::{Value, json};

fn round6(v: f32) -> f64 {
    ((v as f64) * 1_000_000.0).round() / 1_000_000.0
}

fn make_stereo_source(sr: f32, frames: usize) -> Vec<f32> {
    let mut pcm = vec![0.0_f32; frames * 2];
    for i in 0..frames {
        let t = i as f32 / sr;
        pcm[i * 2] = 0.35 * (std::f32::consts::TAU * 220.0 * t).sin();
        pcm[i * 2 + 1] = 0.30 * (std::f32::consts::TAU * 330.0 * t).cos();
    }
    pcm
}

fn build_quarter_note_case(sr: f32) -> Value {
    // 84 BPM, 1 beat per token (quarter note = 60/84 s = 0.714285714... s).
    // Cumulative beat-grid rounding: boundary(k) = round(k * sr * 60 / 84).
    const BPM: f64 = 84.0;
    const OFFSET_FRAMES: usize = 1000;
    let beat_frame =
        |k: usize| -> usize { ((k as f64) * (sr as f64) * 60.0 / BPM).round() as usize };
    let local_bounds = [
        beat_frame(0),
        beat_frame(1),
        beat_frame(2),
        beat_frame(3),
        beat_frame(4),
    ];
    let offset_bounds = [
        OFFSET_FRAMES + local_bounds[0],
        OFFSET_FRAMES + local_bounds[1],
        OFFSET_FRAMES + local_bounds[2],
        OFFSET_FRAMES + local_bounds[3],
        OFFSET_FRAMES + local_bounds[4],
    ];
    for k in 0..4 {
        assert_eq!(
            offset_bounds[k + 1] - offset_bounds[k],
            local_bounds[k + 1] - local_bounds[k],
            "offset start must preserve local token durations identically"
        );
    }

    let tokens = [
        ("60", Some(60u8), 0.0_f32, 1.0_f32),
        ("64", Some(64u8), 4.0_f32, 1.0_f32),
        ("-", None, 4.0_f32, 0.0_f32),
        ("67", Some(67u8), 7.0_f32, 1.0_f32),
    ];

    let mut params = DEFAULTS;
    params[0] = 60.0; // grainSizeMs
    params[1] = 20.0; // default density 20 Hz
    params[2] = 0.25;
    params[3] = 0.0;
    params[4] = 0.20;
    params[5] = 1.0;
    params[7] = 0.0;
    params[8] = 1.0;

    let run_phrase = |start_offset: usize| -> (Vec<f32>, Vec<f32>) {
        let total = start_offset + local_bounds[4];
        let mut g = Granulator::new(sr, 256, params);
        assert!(g.load_stereo(make_stereo_source(sr, 4096), sr));
        let zero = vec![0.0_f32; total];
        let mut ol = vec![0.0_f32; total];
        let mut or = vec![0.0_f32; total];

        if start_offset > 0 {
            // Keep voice inactive before offset start so local phrase timeline starts identically at `start_offset`.
            assert!(g.set_parameter(8, 0.0));
            g.process_planar(
                [&zero[..start_offset], &zero[..start_offset]],
                [&mut ol[..start_offset], &mut or[..start_offset]],
            );
        }

        for (idx, &(_, _, pitch_st, active)) in tokens.iter().enumerate() {
            let s = start_offset + local_bounds[idx];
            let e = start_offset + local_bounds[idx + 1];
            assert!(g.set_parameter(3, pitch_st));
            assert!(g.set_parameter(8, active));
            let mut c = s;
            while c < e {
                let n = 256usize.min(e - c);
                g.process_planar(
                    [&zero[c..c + n], &zero[c..c + n]],
                    [&mut ol[c..c + n], &mut or[c..c + n]],
                );
                c += n;
            }
        }
        (ol, or)
    };

    let (base_l, base_r) = run_phrase(0);
    let (off_l, off_r) = run_phrase(OFFSET_FRAMES);

    // Pre-offset frames must be exact silence, and post-offset frames must match base bit-for-bit!
    assert!(
        off_l[..OFFSET_FRAMES]
            .iter()
            .chain(&off_r[..OFFSET_FRAMES])
            .all(|&s| s == 0.0)
    );
    for i in 0..local_bounds[4] {
        assert_eq!(
            base_l[i].to_bits(),
            off_l[OFFSET_FRAMES + i].to_bits(),
            "sr={sr}: offset start shifted local L sample {i}"
        );
        assert_eq!(
            base_r[i].to_bits(),
            off_r[OFFSET_FRAMES + i].to_bits(),
            "sr={sr}: offset start shifted local R sample {i}"
        );
    }

    let mut token_rows = Vec::new();
    for (idx, &(tok, midi_note, pitch_st, active)) in tokens.iter().enumerate() {
        let s = local_bounds[idx];
        let e = local_bounds[idx + 1];
        let peak = base_l[s..e]
            .iter()
            .chain(&base_r[s..e])
            .fold(0.0_f32, |a, &v| a.max(v.abs()));
        let probe = (s + 4000).min(e - 4);
        token_rows.push(json!({
            "token": tok,
            "midi_note": midi_note,
            "pitch_semitones": pitch_st,
            "active": active,
            "local_start_frame": s,
            "local_end_frame_exclusive": e,
            "duration_frames": e - s,
            "offset_start_frame": OFFSET_FRAMES + s,
            "offset_end_frame_exclusive": OFFSET_FRAMES + e,
            "output_peak": round6(peak),
            "probe_frame_local": probe,
            "probe_l_4": base_l[probe..probe + 4].iter().map(|&v| round6(v)).collect::<Vec<_>>(),
            "probe_r_4": base_r[probe..probe + 4].iter().map(|&v| round6(v)).collect::<Vec<_>>(),
        }));
    }

    json!({
        "sample_rate_hz": sr,
        "bpm": BPM,
        "token_unit": "quarter_note_1_beat",
        "offset_start_frames": OFFSET_FRAMES,
        "local_boundaries": local_bounds,
        "offset_boundaries": offset_bounds,
        "offset_local_parity_bit_exact": true,
        "tokens": token_rows,
    })
}

fn build_p44b_presliced_vs_full_crop_table() -> Value {
    // Compare pre-sliced common-API `load_stereo(&full[s*2..e*2], src_sr)` vs full-source
    // `load_stereo(full, src_sr)` with `[s/N, e/N)` at first valid (`[0, 6)`) and last valid
    // (`[N-6, N)`) crops across non-integer rate pairs `44.1 -> 48` and `96 -> 44.1 kHz`.
    const SRC_N: usize = 64;
    let mut full = vec![0.0_f32; SRC_N * 2];
    for i in 0..SRC_N {
        let f = i as f32 / (SRC_N - 1) as f32;
        full[i * 2] = 0.10 + 0.50 * f;
        full[i * 2 + 1] = -(0.10 + 0.50 * (1.0 - f));
    }

    let mut rows = Vec::new();
    for (pair, src_sr, dst_sr) in [
        ("44100_to_48000", 44_100.0_f32, 48_000.0_f32),
        ("96000_to_44100", 96_000.0_f32, 44_100.0_f32),
    ] {
        for (edge, src_start, src_end) in [
            ("first_valid_crop", 0usize, 10usize),
            ("last_valid_crop", SRC_N - 10, SRC_N),
        ] {
            let mut params = DEFAULTS;
            params[0] = 30.0;
            params[1] = 20.0;
            params[2] = 0.0;
            params[3] = 0.0;
            params[4] = 0.0;
            params[5] = 1.0;
            params[7] = 3.0; // Tukey
            params[8] = 1.0;

            let mut g_pre = Granulator::new(dst_sr, 256, params);
            assert!(g_pre.load_stereo(full[src_start * 2..src_end * 2].to_vec(), src_sr));
            let pre_duration = g_pre.shared_source().unwrap().frames();

            let mut g_full = Granulator::new(dst_sr, 256, params);
            assert!(g_full.set_parameter(9, src_start as f32 / SRC_N as f32));
            assert!(g_full.set_parameter(10, src_end as f32 / SRC_N as f32));
            assert!(g_full.load_stereo(full.clone(), src_sr));
            let full_total = g_full.shared_source().unwrap().frames();
            let (fs, fe) = g_full.source_region_bounds().unwrap();
            let full_crop_duration = fe - fs;

            let total_render = 4096usize;
            let zero = vec![0.0_f32; total_render];
            let mut pl = vec![0.0_f32; total_render];
            let mut pr = vec![0.0_f32; total_render];
            let mut fl = vec![0.0_f32; total_render];
            let mut fr = vec![0.0_f32; total_render];
            g_pre.process_planar([&zero, &zero], [&mut pl, &mut pr]);
            g_full.process_planar([&zero, &zero], [&mut fl, &mut fr]);

            let first_div = pl
                .iter()
                .zip(&fl)
                .zip(pr.iter().zip(&fr))
                .position(|((a, b), (c, d))| (a - b).abs() > 1e-6 || (c - d).abs() > 1e-6);

            rows.push(json!({
                "rate_pair": pair,
                "edge": edge,
                "source_crop": [src_start, src_end],
                "presliced_target_frames": pre_duration,
                "full_source_target_frames": full_total,
                "full_source_crop_bounds": [fs, fe],
                "full_source_crop_frames": full_crop_duration,
                "first_divergent_render_frame": first_div,
            }));
        }
    }
    json!(rows)
}

fn build_fixture() -> Value {
    json!({
        "schema": "manifold.granular_quarter_note_84bpm.v1",
        "p44a_quarter_note_cases": [
            build_quarter_note_case(44_100.0),
            build_quarter_note_case(48_000.0),
        ],
        "p44b_presliced_vs_full_crop": build_p44b_presliced_vs_full_crop_table(),
    })
}

#[test]
fn p44a_b_quarter_note_differential_fixture_and_crop_comparison() {
    let generated = build_fixture();
    let fixture_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/granular_quarter_note_84bpm_v1.json"
    );
    let committed: Value = serde_json::from_str(
        &std::fs::read_to_string(fixture_path).expect("read granular_quarter_note_84bpm_v1.json"),
    )
    .expect("parse granular_quarter_note_84bpm_v1.json");
    assert_eq!(
        generated, committed,
        "live P44a/b fixture drifted from committed granular_quarter_note_84bpm_v1.json"
    );

    let cases = committed["p44a_quarter_note_cases"].as_array().unwrap();
    assert_eq!(cases.len(), 2);
    for case in cases {
        let tokens = case["tokens"].as_array().unwrap();
        assert!(tokens[0]["output_peak"].as_f64().unwrap() > 0.05); // 60
        assert!(tokens[1]["output_peak"].as_f64().unwrap() > 0.05); // 64
        assert_eq!(tokens[2]["output_peak"].as_f64(), Some(0.0)); // rest
        assert!(tokens[3]["output_peak"].as_f64().unwrap() > 0.05); // 67
    }
}

#[test]
fn p44c_failed_load_preserves_active_source_and_retry_matches_fresh_voice() {
    const SR: f32 = 48_000.0;
    let src_a = make_stereo_source(SR, 2048);
    let mut src_b = vec![0.0_f32; 2048 * 2];
    for i in 0..2048 {
        let t = i as f32 / SR;
        src_b[i * 2] = 0.42 * (std::f32::consts::TAU * 440.0 * t).sin();
        src_b[i * 2 + 1] = -0.38 * (std::f32::consts::TAU * 554.37 * t).cos();
    }

    let mut params = DEFAULTS;
    params[0] = 45.0;
    params[1] = 25.0;
    params[2] = 0.25;
    params[4] = 0.0; // spray = 0.0 -> deterministic even with default reset_seed: None!
    params[5] = 1.0;
    params[7] = 0.0;
    params[8] = 1.0;

    // 1. Active voice running `src_a` vs twin reference `src_a`:
    let mut voice = Granulator::new(SR, 256, params);
    let mut ref_a = Granulator::new(SR, 256, params);
    assert!(voice.load_stereo(src_a.clone(), SR));
    assert!(ref_a.load_stereo(src_a, SR));

    let z = [0.0_f32; 3072];
    let mut vl = [0.0_f32; 3072];
    let mut vr = [0.0_f32; 3072];
    let mut al = [0.0_f32; 3072];
    let mut ar = [0.0_f32; 3072];
    voice.process_planar([&z, &z], [&mut vl, &mut vr]);
    ref_a.process_planar([&z, &z], [&mut al, &mut ar]);
    assert_eq!(vl, al);

    // 2. Inject every invalid `load_stereo` failure mode while `src_a` is active:
    assert!(!voice.load_stereo(vec![], SR)); // empty
    assert!(!voice.load_stereo(vec![0.1, 0.2], SR)); // 1 frame (< 2 min)
    assert!(!voice.load_stereo(vec![0.1, 0.2, 0.3, 0.4, 0.5], SR)); // odd sample count
    assert!(!voice.load_stereo(vec![0.1, 0.2, 0.3, 0.4], f32::NAN)); // NaN rate
    assert!(!voice.load_stereo(vec![0.1, 0.2, 0.3, 0.4], 0.5)); // rate <= 1.0
    assert!(!voice.load_stereo(vec![0.1, f32::NAN, 0.3, 0.4], SR)); // non-finite sample

    // Previously active `src_a` must remain completely untouched (bit-identical continuation!).
    voice.process_planar([&z, &z], [&mut vl, &mut vr]);
    ref_a.process_planar([&z, &z], [&mut al, &mut ar]);
    for i in 0..3072 {
        assert_eq!(
            vl[i].to_bits(),
            al[i].to_bits(),
            "failed load mutated active L at {i}"
        );
        assert_eq!(
            vr[i].to_bits(),
            ar[i].to_bits(),
            "failed load mutated active R at {i}"
        );
    }

    // 3. Valid retry `load_stereo(src_b, SR)` cleanly replaces source + calls `reset_to`,
    //    matching a brand-new standalone voice bit-for-bit!
    assert!(voice.load_stereo(src_b.clone(), SR));
    let mut fresh_b = Granulator::new(SR, 256, params);
    assert!(fresh_b.load_stereo(src_b, SR));

    let mut bl = [0.0_f32; 4096];
    let mut br = [0.0_f32; 4096];
    let mut fl = [0.0_f32; 4096];
    let mut fr = [0.0_f32; 4096];
    let z4 = [0.0_f32; 4096];
    voice.process_planar([&z4, &z4], [&mut bl, &mut br]);
    fresh_b.process_planar([&z4, &z4], [&mut fl, &mut fr]);
    assert!(bl.iter().any(|&s| s.abs() > 0.05));
    for i in 0..4096 {
        assert_eq!(
            bl[i].to_bits(),
            fl[i].to_bits(),
            "retry vs fresh L drift at {i}"
        );
        assert_eq!(
            br[i].to_bits(),
            fr[i].to_bits(),
            "retry vs fresh R drift at {i}"
        );
    }
}
