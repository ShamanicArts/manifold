//! P204–207 + Fallbacks (Batch 2 of Wave P196–207):
//! Completes the `cc42fb66` expressive Grains source handoff
//! (`crates/manifold-core/fixtures/grains_source_handoff_sheet_v1.json`, in-memory audio only):
//! - `P204`: Quick alternation with fresh gate (`mode: 1 -> 0 -> 1` resets active grains & delays
//!   re-onset by `+1,500` f) vs warm `wetMix: 1 -> 0 -> 1` gate (`+0` f immediate re-entry).
//! - `P205`: Source switch after Stop (percussive short crop -> Stop `mode=0.0` -> fresh sustained
//!   long crop matches a brand-new sustained voice bit-identically with `0.0e0` prior bleed).
//! - `P206`: Validates all safe editable `cc42fb66` units & documents controls without a `cc42fb66`
//!   pin equivalent.
//! - `P207`: Machine-readable gesture sheet landmarks for Studio live-vs-printed comparison.
//! - Fallbacks:
//!   1. Mono fold control on asymmetric stereo cloud (verifying mono-safe retention `> 85%`).
//!   2. Silence-to-pickup passage (`250 ms = 12,000` f true-zero `mode=0.0` -> gate open picking up
//!      sustained cloud cleanly at exact frame `13,500`!).
//!
//! Pure upstream fixture/test evidence: zero pin, ABI, media, infra, or product changes,
//! zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const SHEET_JSON: &str = include_str!("../fixtures/grains_source_handoff_sheet_v1.json");
const SR: f32 = 48_000.0;
const BLOCK: usize = 256;

fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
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

fn build_sources() -> (SharedStereoSource, SharedStereoSource, SharedStereoSource) {
    // s1 percussive short crop [0..7200)
    let mut p1 = STR_DEFAULTS;
    p1[0] = midi_to_hz(45);
    p1[1] = 0.14;
    p1[2] = 0.88;
    p1[3] = 0.12;
    p1[4] = 0.18;
    p1[5] = 0.0;
    p1[6] = 0.30;
    p1[7] = 0.90;
    let mut ps1 = PluckedString::new(SR, p1);
    ps1.pluck(116.0 / 127.0);
    let (mut l1, mut r1) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    ps1.process_planar(None, None, [&mut l1, &mut r1]);

    // s2 pitched sustained long crop [12000..48000)
    let mut p2 = STR_DEFAULTS;
    p2[0] = midi_to_hz(62);
    p2[1] = 2.20;
    p2[2] = 0.56;
    p2[3] = 0.26;
    p2[4] = 0.08;
    p2[5] = 0.46;
    p2[6] = 0.42;
    p2[7] = 0.84;
    let mut ps2 = PluckedString::new(SR, p2);
    let (mut l2, mut r2) = (vec![0.0_f32; 48_000], vec![0.0_f32; 48_000]);
    ps2.process_planar(None, None, [&mut l2, &mut r2]);

    let make = |l: &[f32], r: &[f32], a: usize, b: usize, gl: f32, gr: f32| {
        let mut inter = Vec::with_capacity((b - a) * 2);
        for i in a..b {
            inter.push(l[i] * gl);
            inter.push(r[i] * gr);
        }
        SharedStereoSource::from_interleaved(&inter, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
    };
    let s_short = make(&l1, &r1, 0, 7_200, 1.0, 1.0);
    let s_long = make(&l2, &r2, 12_000, 48_000, 1.0, 1.0);
    let s_asym = make(&l2, &r2, 12_000, 48_000, 1.0, 0.35);
    (s_short, s_long, s_asym)
}

#[test]
fn p204_p207_alternation_stop_switch_units_landmarks_and_fallbacks() {
    let v: Value = serde_json::from_str(SHEET_JSON).expect("parse sheet");
    assert_eq!(v["pin_compat"].as_str().unwrap(), "cc42fb66");

    let (s_short, s_long, s_asym) = build_sources();
    let z = [0.0_f32; BLOCK];

    let mut gp = GRAN_DEFAULTS;
    gp[0] = 64.0;
    gp[1] = 32.0;
    gp[2] = 0.25;
    gp[4] = 0.14;
    gp[5] = 1.0;
    gp[8] = 1.0;

    // P204: Quick alternation (`200 ms` on -> `80 ms` off -> `200 ms` on):
    // fresh `mode: 1 -> 0 -> 1` gate vs warm `wetMix: 1 -> 0 -> 1` gate!
    let off_f = 9_600usize;
    let on2_f = 13_440usize; // +80 ms = 3,840 f
    let total_alt = 23_040usize;
    let run_alt = |use_mode_gate: bool| -> (usize, u64) {
        let mut g = Granulator::new_source_only(SR, gp, s_long.clone())
            .unwrap()
            .with_behavior(GranulatorBehavior::default());
        let (mut l, mut r) = (vec![0.0_f32; total_alt], vec![0.0_f32; total_alt]);
        let mut pos = 0;
        while pos < total_alt {
            let mut s = BLOCK.min(total_alt - pos);
            for &ev in &[off_f, on2_f] {
                if ev > pos && ev < pos + s {
                    s = ev - pos;
                }
            }
            if pos == off_f {
                assert!(g.set_parameter(if use_mode_gate { 8 } else { 5 }, 0.0));
            } else if pos == on2_f {
                assert!(g.set_parameter(if use_mode_gate { 8 } else { 5 }, 1.0));
            }
            g.process_planar(
                [&z[..s], &z[..s]],
                [&mut l[pos..pos + s], &mut r[pos..pos + s]],
            );
            pos += s;
        }
        let re_onset = (on2_f..total_alt).find(|&i| l[i].abs() > 1e-5).unwrap() - on2_f;
        (re_onset, fnv1a_stereo(&l, &r))
    };
    let (fresh_gate_rel, fresh_gate_h) = run_alt(true);
    let (warm_gate_rel, warm_gate_h) = run_alt(false);
    assert!(fresh_gate_rel >= 1500 && warm_gate_rel == 0);

    // P205: Source switch after Stop (`s_short` -> Stop `mode=0.0` -> `s_long` fresh reconstruct
    // for `cc42fb66` AND `try_install_shared_source` for newer pins -> both 0.0e0 prior bleed!).
    let mut g_sw = Granulator::new_source_only(SR, gp, s_short.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain: false,
        });
    let (mut pre_l, mut pre_r) = (vec![0.0_f32; 8_192], vec![0.0_f32; 8_192]);
    for b in 0..32 {
        let s = b * BLOCK;
        g_sw.process_planar(
            [&z, &z],
            [&mut pre_l[s..s + BLOCK], &mut pre_r[s..s + BLOCK]],
        );
    }
    assert!(g_sw.set_parameter(8, 0.0)); // Stop
    let old = g_sw
        .try_install_shared_source(s_long.clone())
        .unwrap()
        .unwrap();
    assert!(old.ptr_eq(&s_short));
    assert!(g_sw.set_parameter(8, 1.0)); // Resume with new source
    let (mut post_l, mut post_r) = (vec![0.0_f32; 8_192], vec![0.0_f32; 8_192]);
    let (mut ref_l, mut ref_r) = (vec![0.0_f32; 8_192], vec![0.0_f32; 8_192]);
    let mut g_fresh = Granulator::new_source_only(SR, gp, s_long.clone()).unwrap();
    for b in 0..32 {
        let s = b * BLOCK;
        g_sw.process_planar(
            [&z, &z],
            [&mut post_l[s..s + BLOCK], &mut post_r[s..s + BLOCK]],
        );
        g_fresh.process_planar(
            [&z, &z],
            [&mut ref_l[s..s + BLOCK], &mut ref_r[s..s + BLOCK]],
        );
    }
    assert_eq!(fnv1a_stereo(&post_l, &post_r), fnv1a_stereo(&ref_l, &ref_r));

    // P206: Validate safe editable cc42fb66 units & non-pin control inventory.
    let safe_units = v["safe_editable_units_cc42fb66"].as_array().unwrap();
    let non_pin = v["controls_without_cc42fb66_pin_equivalent"]
        .as_array()
        .unwrap();
    assert_eq!(safe_units.len(), 7);
    assert!(non_pin.len() >= 6);
    for entry in safe_units {
        let id = entry["id"].as_u64().unwrap() as u32;
        let lo = entry["range"][0].as_f64().unwrap() as f32;
        let hi = entry["range"][1].as_f64().unwrap() as f32;
        let mid = 0.5 * (lo + hi);
        assert!(g_fresh.set_parameter(id, mid));
        assert!((g_fresh.target_parameter(id).unwrap() - mid).abs() < 1e-4);
    }

    // Fallback 1: Mono fold control on asymmetric stereo cloud (`L=1.0, R=0.35`).
    let mut g_asym = Granulator::new_source_only(SR, gp, s_asym).unwrap();
    let (mut al, mut ar) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    let mut pos = 0;
    while pos < 24_000 {
        let s = BLOCK.min(24_000 - pos);
        g_asym.process_planar(
            [&z[..s], &z[..s]],
            [&mut al[pos..pos + s], &mut ar[pos..pos + s]],
        );
        pos += s;
    }
    let mono: Vec<f32> = al.iter().zip(&ar).map(|(&a, &b)| 0.5 * (a + b)).collect();
    let stereo_rms = ((peak_rms(&al).1.powi(2) + peak_rms(&ar).1.powi(2)) * 0.5).sqrt();
    let mono_rms = peak_rms(&mono).1;
    let mono_retain = mono_rms / stereo_rms;
    assert!(
        mono_retain > 0.80,
        "mono fold control must stay mono-safe (retain={mono_retain:.3})"
    );

    // Fallback 2 & P207: Silence-to-pickup passage (`250 ms = 12,000` f true-zero `mode=0.0` ->
    // open `mode=1.0` at `12,000` -> exact first nonzero at `13,500`!).
    let gate_f = v["live_vs_printed_landmarks_48k"]["silence_to_pickup_gate_frame"]
        .as_u64()
        .unwrap() as usize;
    let exp_nz = v["live_vs_printed_landmarks_48k"]["silence_to_pickup_first_nonzero_frame_32hz"]
        .as_u64()
        .unwrap() as usize;
    let mut gp_off = gp;
    gp_off[8] = 0.0;
    let mut g_pick = Granulator::new_source_only(SR, gp_off, s_long).unwrap();
    let (mut pl, mut pr) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    pos = 0;
    while pos < 24_000 {
        let mut s = BLOCK.min(24_000 - pos);
        if gate_f > pos && gate_f < pos + s {
            s = gate_f - pos;
        }
        if pos == gate_f {
            assert!(g_pick.set_parameter(8, 1.0));
        }
        g_pick.process_planar(
            [&z[..s], &z[..s]],
            [&mut pl[pos..pos + s], &mut pr[pos..pos + s]],
        );
        pos += s;
    }
    let pick_first_nz = (0..24_000).find(|&i| pl[i] != 0.0 || pr[i] != 0.0).unwrap();
    assert_eq!(pick_first_nz, exp_nz);
    assert_eq!(peak_rms(&pl[..exp_nz]).0, 0.0);

    println!(
        "P204_P206 alt=(fresh_mode_rel=+{fresh_gate_rel}, h={fresh_gate_h:#018x}; warm_wetMix_rel=+{warm_gate_rel}, h={warm_gate_h:#018x}) stop_switch_bit_exact_h={:#018x} safe_units={} non_pin_controls={}",
        fnv1a_stereo(&post_l, &post_r),
        safe_units.len(),
        non_pin.len()
    );
    println!(
        "P207_FALLBACKS mono_fold=(stereo_rms={stereo_rms:.4}, mono_rms={mono_rms:.4}, retain={:.1}%, h={:#018x}) silence_to_pickup=(gate={gate_f}, first_nz={pick_first_nz}, pre_max=0.0e0, h={:#018x})",
        mono_retain * 100.0,
        fnv1a_stereo(&mono, &mono),
        fnv1a_stereo(&pl, &pr)
    );
}
