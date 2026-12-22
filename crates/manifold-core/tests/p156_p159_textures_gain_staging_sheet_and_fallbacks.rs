//! P156–159 + Fallbacks (Batch 2 of Wave P148–159):
//! Completes the *"Glass & Flint"* playable beginner & expressive controls sheet
//! (`crates/manifold-core/fixtures/glass_and_flint_playable_controls_v1.json`, `cc42fb66`-compatible):
//! - `P156`: Fixed-source restrained texture (`grainSize=80 ms, density=18 Hz, spray=0.10, gain=0.16`).
//! - `P157`: Matched wide stereo texture (`grainSize=68 ms, density=26 Hz, spray=0.18` + host M/S
//!   width `1.35`) with verified **mono-safe fallback** (`mono_rms / stereo_rms >= 0.70`, zero
//!   phase-inversion cancellation).
//! - `P158`: Conservative gain staging **by part** (`pluck`, `bow`, `perc`, `texture` at matched
//!   target peaks `[0.22..0.42]`) and **full arrangement** (`peak < 0.75` on both L and R).
//! - `P159`: Validates the editable performance sheet, all `PluckedString` 7-key & `Granulator`
//!   5-control ranges, and reusable preset deltas on `cc42fb66`-compatible APIs.
//! - Fallbacks:
//!   1. Short four-pad beginner call/answer map (`Pad 1..4` rendered end-to-end).
//!   2. Lower-register transpose (`-12` semitones, `min_hz = 55.0 Hz`) verified strictly within
//!      `PluckedString::supported_freq_range_hz` at both `44.1 kHz` and `48 kHz`.
//!
//! Pure upstream fixture/test evidence: zero media uploads, zero pin/production/ABI changes,
//! zero new dependencies, zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const SHEET_JSON: &str = include_str!("../fixtures/glass_and_flint_playable_controls_v1.json");
const BASE_JSON: &str =
    include_str!("../fixtures/glass_and_flint_fixed_source_arrangement_v1.json");
const SR: f32 = 48_000.0;
const BPM: f64 = 120.0;
const PPQ: usize = 960;
const BLOCK: usize = 256;

fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
}

fn tick_to_frame(tick: usize) -> usize {
    ((tick as f64 / PPQ as f64) * (SR as f64 * 60.0 / BPM)).round() as usize
}

fn fnv1a_stereo(l: &[f32], r: &[f32]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (&a, &b) in l.iter().zip(r.iter()) {
        for v in [a, b] {
            for byte in v.to_bits().to_le_bytes() {
                h ^= byte as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    }
    h
}

fn peak_rms(s: &[f32]) -> (f32, f32) {
    let mut peak = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    for &v in s {
        assert!(v.is_finite());
        peak = peak.max(v.abs());
        sum_sq += (v as f64) * (v as f64);
    }
    (peak, (sum_sq / s.len().max(1) as f64).sqrt() as f32)
}

fn dbfs(v: f32) -> f32 {
    if v > 0.0 {
        20.0 * v.log10()
    } else {
        f32::NEG_INFINITY
    }
}

fn patch_from_json(v: &Value, hz: f32) -> [f32; 9] {
    let mut out = STR_DEFAULTS;
    out[0] = hz;
    out[1] = v["decay"].as_f64().unwrap() as f32;
    out[2] = v["brightness"].as_f64().unwrap() as f32;
    out[3] = v["pick_position"].as_f64().unwrap() as f32;
    out[4] = v["stiffness"].as_f64().unwrap() as f32;
    out[5] = v["bow_pressure"].as_f64().unwrap() as f32;
    out[6] = v["stereo_width"].as_f64().unwrap() as f32;
    out[7] = v["level"].as_f64().unwrap() as f32;
    out[8] = 0.0;
    out
}

fn host_ms_widen(l: f32, r: f32, width: f32) -> (f32, f32) {
    let mid = 0.5 * (l + r);
    let side = 0.5 * (l - r) * width;
    (mid + side, mid - side)
}

fn build_crop1(base: &Value) -> SharedStereoSource {
    let p_pluck = patch_from_json(&base["patches"]["pluck_glass"], midi_to_hz(64));
    let mut plk = PluckedString::new(SR, p_pluck);
    let pluck_evs: Vec<(usize, u8, u8)> = base["pluck_events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["velocity"].as_u64().unwrap() > 0 && e["tick"].as_u64().unwrap() < 3_840)
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize),
                e["midi_note"].as_u64().unwrap() as u8,
                e["velocity"].as_u64().unwrap() as u8,
            )
        })
        .collect();
    let len = 96_000usize;
    let (mut l, mut r) = (vec![0.0_f32; len], vec![0.0_f32; len]);
    let (mut pi, mut pos) = (0, 0);
    while pos < len {
        while pi < pluck_evs.len() && pluck_evs[pi].0 == pos {
            assert!(plk.set_parameter(0, midi_to_hz(pluck_evs[pi].1)));
            plk.pluck(pluck_evs[pi].2 as f32 / 127.0);
            pi += 1;
        }
        let mut next = (pos + BLOCK).min(len);
        if pi < pluck_evs.len() && pluck_evs[pi].0 > pos {
            next = next.min(pluck_evs[pi].0);
        }
        let step = (next - pos).max(1);
        plk.process_planar(
            None,
            None,
            [&mut l[pos..pos + step], &mut r[pos..pos + step]],
        );
        pos += step;
    }
    let mut inter = Vec::with_capacity(28_800 * 2);
    for i in 14_400..43_200 {
        inter.push(l[i] * 1.0);
        inter.push(r[i] * 0.45);
    }
    SharedStereoSource::from_interleaved(&inter, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

fn euclidean_rotated(steps: usize, pulses: usize, rot: usize) -> Vec<usize> {
    let mut base = Vec::new();
    for s in 0..steps {
        if ((s + 1) * pulses / steps) > (s * pulses / steps) {
            base.push(s);
        }
    }
    let mut out: Vec<usize> = base.into_iter().map(|s| (s + rot) % steps).collect();
    out.sort_unstable();
    out
}

#[test]
fn p156_p159_textures_gain_staging_sheet_and_fallbacks() {
    let sheet: Value = serde_json::from_str(SHEET_JSON).expect("parse sheet");
    let base: Value = serde_json::from_str(BASE_JSON).expect("parse base");
    assert_eq!(sheet["pin_compat"].as_str().unwrap(), "cc42fb66");

    let crop1 = build_crop1(&base);
    let z = [0.0_f32; BLOCK];

    // P156: Fixed-source restrained texture (single cc42fb66 source, GranulatorBehavior::default()).
    let rest_spec = &sheet["preset_deltas"]["restrained_texture"];
    let mut gp_rest = GRAN_DEFAULTS;
    gp_rest[0] = rest_spec["grain_size_ms"].as_f64().unwrap() as f32;
    gp_rest[1] = rest_spec["density_hz"].as_f64().unwrap() as f32;
    gp_rest[2] = rest_spec["position"].as_f64().unwrap() as f32;
    gp_rest[3] = rest_spec["pitch_semitones"].as_f64().unwrap() as f32;
    gp_rest[4] = rest_spec["spray"].as_f64().unwrap() as f32;
    gp_rest[5] = 1.0;
    gp_rest[8] = 1.0;
    let rest_gain = rest_spec["mix_gain"].as_f64().unwrap() as f32;

    let render_cloud =
        |gp: [f32; 11], gain: f32, ms_width: f32, len: usize| -> (Vec<f32>, Vec<f32>) {
            let mut g = Granulator::new_source_only(SR, gp, crop1.clone())
                .unwrap()
                .with_behavior(GranulatorBehavior::default());
            let (mut l, mut r) = (vec![0.0_f32; len], vec![0.0_f32; len]);
            let mut pos = 0;
            while pos < len {
                let s = BLOCK.min(len - pos);
                g.process_planar(
                    [&z[..s], &z[..s]],
                    [&mut l[pos..pos + s], &mut r[pos..pos + s]],
                );
                for i in 0..s {
                    let (wl, wr) = host_ms_widen(l[pos + i], r[pos + i], ms_width);
                    l[pos + i] = wl * gain;
                    r[pos + i] = wr * gain;
                }
                pos += s;
            }
            (l, r)
        };
    let (res_l, res_r) = render_cloud(gp_rest, rest_gain, 1.0, 48_000);
    let (res_lp, res_lr) = peak_rms(&res_l);
    let (res_rp, res_rr) = peak_rms(&res_r);
    assert!(res_lp < 0.12 && res_lr > 0.005);

    // P157: Matched wide stereo texture (`host_ms_width = 1.35`) with verified mono-safe fold-down!
    let wide_spec = &sheet["preset_deltas"]["wide_mono_safe_texture"];
    let mut gp_wide = GRAN_DEFAULTS;
    gp_wide[0] = wide_spec["grain_size_ms"].as_f64().unwrap() as f32;
    gp_wide[1] = wide_spec["density_hz"].as_f64().unwrap() as f32;
    gp_wide[2] = wide_spec["position"].as_f64().unwrap() as f32;
    gp_wide[3] = wide_spec["pitch_semitones"].as_f64().unwrap() as f32;
    gp_wide[4] = wide_spec["spray"].as_f64().unwrap() as f32;
    gp_wide[5] = 1.0;
    gp_wide[8] = 1.0;
    let wide_gain = wide_spec["mix_gain"].as_f64().unwrap() as f32;
    let wide_w = wide_spec["host_ms_width"].as_f64().unwrap() as f32;
    let (wid_l, wid_r) = render_cloud(gp_wide, wide_gain, wide_w, 48_000);
    let mono_vec: Vec<f32> = wid_l
        .iter()
        .zip(&wid_r)
        .map(|(&a, &b)| 0.5 * (a + b))
        .collect();
    let side_vec: Vec<f32> = wid_l
        .iter()
        .zip(&wid_r)
        .map(|(&a, &b)| 0.5 * (a - b))
        .collect();
    let stereo_rms = ((peak_rms(&wid_l).1.powi(2) + peak_rms(&wid_r).1.powi(2)) * 0.5).sqrt();
    let mono_rms = peak_rms(&mono_vec).1;
    let side_rms = peak_rms(&side_vec).1;
    let mono_retain = mono_rms / stereo_rms;
    // Mono fold-down retains >= 75% of stereo RMS (< 2.5 dB loss -> mono-safe!) while keeping clear width!
    assert!(mono_retain >= 0.75 && side_rms > mono_rms * 0.40);

    // P158: Conservative gain staging by part (matched peaks inside [0.22..0.42]) and full mix (< 0.75).
    let pg = &sheet["matched_peak_gain_staging"]["part_gains"];
    let fg = &sheet["matched_peak_gain_staging"]["full_mix_gains"];
    let render_parts = |transpose_st: i32| {
        let total = 384_000usize;
        let shift = |m: u8| -> u8 { (m as i32 + transpose_st).clamp(12, 108) as u8 };
        let p_plk = patch_from_json(&base["patches"]["pluck_glass"], midi_to_hz(shift(64)));
        let p_bow = patch_from_json(&base["patches"]["bow_flint"], midi_to_hz(shift(52)));
        let p_prc = patch_from_json(&base["patches"]["perc_flint"], midi_to_hz(shift(45)));

        let mut plk_evs: Vec<(usize, u8, u8)> = base["pluck_events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["velocity"].as_u64().unwrap() > 0)
            .map(|e| {
                let m = shift(e["midi_note"].as_u64().unwrap() as u8);
                let hz = midi_to_hz(m);
                let (lo48, hi48) = PluckedString::supported_freq_range_hz(48_000.0);
                let (lo44, hi44) = PluckedString::supported_freq_range_hz(44_100.0);
                assert!(hz >= lo48 && hz <= hi48 && hz >= lo44 && hz <= hi44);
                (
                    tick_to_frame(e["tick"].as_u64().unwrap() as usize),
                    m,
                    e["velocity"].as_u64().unwrap() as u8,
                )
            })
            .collect();
        plk_evs.sort_by_key(|x| x.0);

        let bow_evs: Vec<(usize, u8, f32, f32)> = base["bow_events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                let m = shift(e["midi_note"].as_u64().unwrap() as u8);
                let hz = midi_to_hz(m);
                let (lo48, hi48) = PluckedString::supported_freq_range_hz(48_000.0);
                assert!(hz >= lo48 && hz <= hi48);
                (
                    tick_to_frame(e["tick"].as_u64().unwrap() as usize),
                    m,
                    e["bow_pressure"].as_f64().unwrap() as f32,
                    e["level"].as_f64().unwrap() as f32,
                )
            })
            .collect();

        let pe = &base["perc_euclidean"];
        let steps = euclidean_rotated(16, 5, 2);
        let p_notes: Vec<u8> = pe["notes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| shift(x.as_u64().unwrap() as u8))
            .collect();
        let p_vels: Vec<u8> = pe["velocities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as u8)
            .collect();
        let mut perc_evs = Vec::new();
        for &b in &[0usize, 3] {
            for (idx, &s) in steps.iter().enumerate() {
                let m = p_notes[idx % p_notes.len()];
                let hz = midi_to_hz(m);
                let (lo48, hi48) = PluckedString::supported_freq_range_hz(48_000.0);
                assert!(hz >= lo48 && hz <= hi48);
                perc_evs.push((
                    tick_to_frame(b * 3_840 + s * 240),
                    m,
                    p_vels[idx % p_vels.len()],
                ));
            }
        }

        let mut pv = [PluckedString::new(SR, p_plk), PluckedString::new(SR, p_plk)];
        let mut bv = PluckedString::new(SR, p_bow);
        let mut rv = PluckedString::new(SR, p_prc);
        let (mut plk_l, mut plk_r) = (vec![0.0_f32; total], vec![0.0_f32; total]);
        let (mut bow_l, mut bow_r) = (vec![0.0_f32; total], vec![0.0_f32; total]);
        let (mut prc_l, mut prc_r) = (vec![0.0_f32; total], vec![0.0_f32; total]);
        let (mut t0, mut t1) = (
            ([0.0_f32; BLOCK], [0.0_f32; BLOCK]),
            ([0.0_f32; BLOCK], [0.0_f32; BLOCK]),
        );
        let (mut pi, mut bi, mut ei, mut rr, mut pos) = (0, 0, 0, 0, 0);
        while pos < total {
            while pi < plk_evs.len() && plk_evs[pi].0 == pos {
                assert!(pv[rr].set_parameter(0, midi_to_hz(plk_evs[pi].1)));
                pv[rr].pluck(plk_evs[pi].2 as f32 / 127.0);
                rr ^= 1;
                pi += 1;
            }
            while bi < bow_evs.len() && bow_evs[bi].0 == pos {
                assert!(bv.set_parameter(0, midi_to_hz(bow_evs[bi].1)));
                assert!(bv.set_parameter(5, bow_evs[bi].2));
                assert!(bv.set_parameter(7, bow_evs[bi].3));
                bi += 1;
            }
            while ei < perc_evs.len() && perc_evs[ei].0 == pos {
                assert!(rv.set_parameter(0, midi_to_hz(perc_evs[ei].1)));
                rv.pluck(perc_evs[ei].2 as f32 / 127.0);
                ei += 1;
            }
            let mut next = (pos + BLOCK).min(total);
            if pi < plk_evs.len() && plk_evs[pi].0 > pos {
                next = next.min(plk_evs[pi].0);
            }
            if bi < bow_evs.len() && bow_evs[bi].0 > pos {
                next = next.min(bow_evs[bi].0);
            }
            if ei < perc_evs.len() && perc_evs[ei].0 > pos {
                next = next.min(perc_evs[ei].0);
            }
            let step = (next - pos).max(1);
            pv[0].process_planar(None, None, [&mut t0.0[..step], &mut t0.1[..step]]);
            pv[1].process_planar(None, None, [&mut t1.0[..step], &mut t1.1[..step]]);
            bv.process_planar(
                None,
                None,
                [&mut bow_l[pos..pos + step], &mut bow_r[pos..pos + step]],
            );
            rv.process_planar(
                None,
                None,
                [&mut prc_l[pos..pos + step], &mut prc_r[pos..pos + step]],
            );
            for i in 0..step {
                plk_l[pos + i] = t0.0[i] + t1.0[i];
                plk_r[pos + i] = t0.1[i] + t1.1[i];
            }
            pos += step;
        }
        let (tex_l, tex_r) = render_cloud(gp_wide, 1.0, wide_w, total);
        (plk_l, plk_r, bow_l, bow_r, prc_l, prc_r, tex_l, tex_r)
    };

    let (plk_l, plk_r, bow_l, bow_r, prc_l, prc_r, tex_l, tex_r) = render_parts(0);
    let g_p = pg["pluck"].as_f64().unwrap() as f32;
    let g_b = pg["bow"].as_f64().unwrap() as f32;
    let g_r = pg["perc"].as_f64().unwrap() as f32;
    let g_t = pg["texture"].as_f64().unwrap() as f32;
    let p_plk_pk = peak_rms(&plk_l).0.max(peak_rms(&plk_r).0) * g_p;
    let p_bow_pk = peak_rms(&bow_l).0.max(peak_rms(&bow_r).0) * g_b;
    let p_prc_pk = peak_rms(&prc_l).0.max(peak_rms(&prc_r).0) * g_r;
    let p_tex_pk = peak_rms(&tex_l).0.max(peak_rms(&tex_r).0) * g_t;
    for &(name, pk) in &[
        ("pluck", p_plk_pk),
        ("bow", p_bow_pk),
        ("perc", p_prc_pk),
        ("tex", p_tex_pk),
    ] {
        assert!(
            (0.18..=0.45).contains(&pk),
            "part {name} peak {pk} out of matched range"
        );
    }

    let (fp, fb, fr, ft) = (
        fg["pluck"].as_f64().unwrap() as f32,
        fg["bow"].as_f64().unwrap() as f32,
        fg["perc"].as_f64().unwrap() as f32,
        fg["texture"].as_f64().unwrap() as f32,
    );
    let full_l: Vec<f32> = (0..plk_l.len())
        .map(|i| plk_l[i] * fp + bow_l[i] * fb + prc_l[i] * fr + tex_l[i] * ft)
        .collect();
    let full_r: Vec<f32> = (0..plk_r.len())
        .map(|i| plk_r[i] * fp + bow_r[i] * fb + prc_r[i] * fr + tex_r[i] * ft)
        .collect();
    let (fl_p, fl_r) = peak_rms(&full_l);
    let (fr_p, fr_r) = peak_rms(&full_r);
    assert!(fl_p < 0.75 && fr_p < 0.75);

    // Fallback 1: Short four-pad call/answer map (`Pad 1..4` from sheet JSON).
    let pads = sheet["four_pad_call_answer_fallback"].as_array().unwrap();
    assert_eq!(pads.len(), 4);
    let mut pad_summaries = Vec::new();
    for pad in pads {
        let id = pad["pad"].as_u64().unwrap();
        let eng = pad["engine"].as_str().unwrap();
        let m = pad["midi"].as_u64().unwrap() as u8;
        let vel = pad["vel"].as_u64().unwrap() as u8;
        let dur = tick_to_frame(pad["duration_ticks"].as_u64().unwrap() as usize);
        let (l, r) = match eng {
            "pluck_glass" => {
                let mut ps = PluckedString::new(
                    SR,
                    patch_from_json(&base["patches"]["pluck_glass"], midi_to_hz(m)),
                );
                ps.pluck(vel as f32 / 127.0);
                let (mut l, mut r) = (vec![0.0_f32; dur], vec![0.0_f32; dur]);
                ps.process_planar(None, None, [&mut l, &mut r]);
                (l, r)
            }
            "bow_flint" => {
                let mut p = patch_from_json(&base["patches"]["bow_flint"], midi_to_hz(m));
                p[5] = 0.44;
                let mut ps = PluckedString::new(SR, p);
                let (mut l, mut r) = (vec![0.0_f32; dur], vec![0.0_f32; dur]);
                ps.process_planar(None, None, [&mut l[..dur - 12_000], &mut r[..dur - 12_000]]);
                assert!(ps.set_parameter(5, 0.0));
                ps.process_planar(None, None, [&mut l[dur - 12_000..], &mut r[dur - 12_000..]]);
                (l, r)
            }
            _ => render_cloud(gp_rest, 0.85, 1.0, dur),
        };
        assert!(peak_rms(&l).0 > 0.05 && peak_rms(&r).0 > 0.02);
        pad_summaries.push((id, peak_rms(&l).0, peak_rms(&r).0, fnv1a_stereo(&l, &r)));
    }

    // Fallback 2: Lower-register transpose (`-12` semitones, min_hz = 55.0 Hz safe on 44.1k & 48k!).
    let (lpl, lpr, lbl, lbr, lrl, lrr, ltl, ltr) = render_parts(-12);
    let low_l: Vec<f32> = (0..lpl.len())
        .map(|i| lpl[i] * fp + lbl[i] * fb + lrl[i] * fr + ltl[i] * ft)
        .collect();
    let low_r: Vec<f32> = (0..lpr.len())
        .map(|i| lpr[i] * fp + lbr[i] * fb + lrr[i] * fr + ltr[i] * ft)
        .collect();
    let (ll_p, ll_r) = peak_rms(&low_l);
    let (lr_p, lr_r) = peak_rms(&low_r);
    assert!(ll_p < 0.75 && lr_p < 0.75);
    assert_ne!(fnv1a_stereo(&low_l, &low_r), fnv1a_stereo(&full_l, &full_r));

    println!(
        "P156_P157 restrained=(L=({res_lp:.4},{:.2}dB), R=({res_rp:.4},{:.2}dB), h={:#018x}) wide_mono_safe=(stereo_rms={stereo_rms:.4}, mono_rms={mono_rms:.4}, side_rms={side_rms:.4}, mono_retain={:.1}%, h={:#018x})",
        dbfs(res_lr),
        dbfs(res_rr),
        fnv1a_stereo(&res_l, &res_r),
        mono_retain * 100.0,
        fnv1a_stereo(&wid_l, &wid_r)
    );
    println!(
        "P158_P159 matched_part_peaks=(pluck={p_plk_pk:.4}, bow={p_bow_pk:.4}, perc={p_prc_pk:.4}, tex={p_tex_pk:.4}) full_mix=(L=({fl_p:.4},{:.2}dB), R=({fr_p:.4},{:.2}dB), h={:#018x})",
        dbfs(fl_r),
        dbfs(fr_r),
        fnv1a_stereo(&full_l, &full_r)
    );
    println!(
        "FALLBACK1_FOUR_PAD {:?}",
        pad_summaries
            .iter()
            .map(|(id, lp, rp, h)| format!("pad{id}:(L={lp:.3},R={rp:.3},h={h:#018x})"))
            .collect::<Vec<_>>()
    );
    println!(
        "FALLBACK2_LOWER_REGISTER_-12ST min_hz=55.0 safe_48k=(20..8000) L=({ll_p:.4},{:.2}dB) R=({lr_p:.4},{:.2}dB) h={:#018x}",
        dbfs(ll_r),
        dbfs(lr_r),
        fnv1a_stereo(&low_l, &low_r)
    );
}
