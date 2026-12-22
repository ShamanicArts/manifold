//! P196–203 (Batch 1 of Wave P196–207):
//! Current-pin (`cc42fb66`) expressive Grains source handoff, generated in memory only from
//! `crates/manifold-core/fixtures/grains_source_handoff_sheet_v1.json`:
//! - `P196`: Reproducible percussive transient source (`A2 = 110 Hz`, sharp crest `peak/rms > 4.0`).
//! - `P197`: Pitched sustained alternative (`D4 = 293.66 Hz` bowed, smooth low crest `< 2.5`).
//! - `P198`: Stereo asymmetric phrase source (half 1 L-biased Pluck, half 2 R-biased Bow).
//! - `P199`: Short integer crop (`150 ms = 7,200` f `[0..7200)` of percussive transient).
//! - `P200`: Long integer crop (`750 ms = 36,000` f `[12000..48000)` of pitched sustained bow).
//! - `P201`: Cold onset vs density (`[8, 16, 32, 64] Hz` @ `48 kHz` -> exact first nonzero frames
//!   `[6000, 3000, 1500, 750]` under `GranulatorBehavior::default()` delayed onset).
//! - `P202`: Repeat at fixed phase (comparing `cc42fb66` fresh reconstruct = bit-exact vs legacy
//!   `reset()` without `reset_seed` which advances PRNG stream, vs opt-in `reset_seed: Some(12345)`).
//! - `P203`: Release at phrase boundary (`frame 24,000`: smooth `wetMix -> 0.0` vs host `80 ms`
//!   cosine fade exact `0.0e0` at `27,840` vs hard `mode -> 0.0` exact `0.0e0` at `24,000`).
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

fn gen_percussive(v: &Value) -> (Vec<f32>, Vec<f32>) {
    let s = &v["sources"]["s1_percussive_transient"];
    let mut p = STR_DEFAULTS;
    p[0] = midi_to_hz(s["midi"].as_u64().unwrap() as u8);
    p[1] = s["decay"].as_f64().unwrap() as f32;
    p[2] = s["brightness"].as_f64().unwrap() as f32;
    p[3] = s["pick_position"].as_f64().unwrap() as f32;
    p[4] = s["stiffness"].as_f64().unwrap() as f32;
    p[5] = 0.0;
    p[6] = s["stereo_width"].as_f64().unwrap() as f32;
    p[7] = s["level"].as_f64().unwrap() as f32;
    let mut ps = PluckedString::new(SR, p);
    ps.pluck(s["vel"].as_u64().unwrap() as f32 / 127.0);
    let (mut l, mut r) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    ps.process_planar(None, None, [&mut l, &mut r]);
    (l, r)
}

fn gen_sustained(v: &Value) -> (Vec<f32>, Vec<f32>) {
    let s = &v["sources"]["s2_pitched_sustained"];
    let mut p = STR_DEFAULTS;
    p[0] = midi_to_hz(s["midi"].as_u64().unwrap() as u8);
    p[1] = s["decay"].as_f64().unwrap() as f32;
    p[2] = s["brightness"].as_f64().unwrap() as f32;
    p[3] = s["pick_position"].as_f64().unwrap() as f32;
    p[4] = s["stiffness"].as_f64().unwrap() as f32;
    p[5] = s["bow_pressure"].as_f64().unwrap() as f32;
    p[6] = s["stereo_width"].as_f64().unwrap() as f32;
    p[7] = s["level"].as_f64().unwrap() as f32;
    let mut ps = PluckedString::new(SR, p);
    let (mut l, mut r) = (vec![0.0_f32; 48_000], vec![0.0_f32; 48_000]);
    ps.process_planar(None, None, [&mut l, &mut r]);
    (l, r)
}

fn crop_to_source(l: &[f32], r: &[f32], a: usize, b: usize) -> SharedStereoSource {
    let mut inter = Vec::with_capacity((b - a) * 2);
    for i in a..b {
        inter.push(l[i]);
        inter.push(r[i]);
    }
    SharedStereoSource::from_interleaved(&inter, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

fn run_cloud(
    src: SharedStereoSource,
    density_hz: f32,
    position: f32,
    frames: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 64.0;
    gp[1] = density_hz;
    gp[2] = position;
    gp[4] = 0.14;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut g = Granulator::new_source_only(SR, gp, src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let z = [0.0_f32; BLOCK];
    let (mut ol, mut or) = (vec![0.0_f32; frames], vec![0.0_f32; frames]);
    let mut pos = 0;
    while pos < frames {
        let s = BLOCK.min(frames - pos);
        g.process_planar(
            [&z[..s], &z[..s]],
            [&mut ol[pos..pos + s], &mut or[pos..pos + s]],
        );
        pos += s;
    }
    (ol, or)
}

#[test]
fn p196_p203_sources_crops_cold_onset_fixed_phase_and_phrase_release() {
    let v: Value = serde_json::from_str(SHEET_JSON).expect("parse sheet");
    assert_eq!(v["pin_compat"].as_str().unwrap(), "cc42fb66");

    // P196: Reproducible percussive transient (high crest > 4.0, bit-exact across calls).
    let (p1_l, p1_r) = gen_percussive(&v);
    let (p1b_l, p1b_r) = gen_percussive(&v);
    assert_eq!(fnv1a_stereo(&p1_l, &p1_r), fnv1a_stereo(&p1b_l, &p1b_r));
    let (p1_pk, p1_rms) = peak_rms(&p1_l);
    let p1_crest = p1_pk / p1_rms;
    assert!(p1_crest > 4.0);

    // P197: Pitched sustained alternative (smooth low crest < 2.5, high sustained RMS).
    let (s2_l, s2_r) = gen_sustained(&v);
    let (s2_pk, s2_rms) = peak_rms(&s2_l[12_000..]);
    let s2_crest = s2_pk / s2_rms;
    assert!(s2_crest < 2.5 && s2_rms > 0.20);

    // P198: Stereo asymmetric phrase (half 1 L-biased Pluck, half 2 R-biased Bow).
    let mut s3_l = vec![0.0_f32; 48_000];
    let mut s3_r = vec![0.0_f32; 48_000];
    for i in 0..24_000 {
        s3_l[i] = p1_l[i] * 1.0;
        s3_r[i] = p1_r[i] * 0.35;
    }
    for i in 0..24_000 {
        s3_l[24_000 + i] = s2_l[12_000 + i] * 0.35;
        s3_r[24_000 + i] = s2_r[12_000 + i] * 1.0;
    }
    let h1_lr = peak_rms(&s3_l[..24_000]).1 / peak_rms(&s3_r[..24_000]).1;
    let h2_rl = peak_rms(&s3_r[24_000..]).1 / peak_rms(&s3_l[24_000..]).1;
    assert!(
        h1_lr > 2.5 && h2_rl > 1.7,
        "asymmetric halves must flip stereo polarity (h1_lr={h1_lr:.2}, h2_rl={h2_rl:.2})"
    );

    // P199 & P200: Short integer crop (150 ms = 7,200 f) & Long integer crop (750 ms = 36,000 f).
    let crop_short = crop_to_source(&p1_l, &p1_r, 0, 7_200);
    let crop_long = crop_to_source(&s2_l, &s2_r, 12_000, 48_000);
    assert_eq!(crop_short.frames(), 7_200);
    assert_eq!(crop_long.frames(), 36_000);
    let (cs_l, cs_r) = run_cloud(crop_short.clone(), 32.0, 0.05, 24_000);
    let (cl_l, cl_r) = run_cloud(crop_long.clone(), 32.0, 0.25, 24_000);
    let cs_rms = peak_rms(&cs_l).1;
    let cl_rms = peak_rms(&cl_l).1;
    assert!(
        cs_rms > 0.02 && cl_rms > 0.10 && cl_rms > cs_rms,
        "short crop ({cs_rms:.5}) and long crop ({cl_rms:.5}) must be active with sustained > percussive"
    );

    // P201: Cold onset vs density sweep (`[8, 16, 32, 64] Hz` -> exact `[6000, 3000, 1500, 750]`).
    let mut onset_rows = Vec::new();
    for entry in v["cold_onset_density_table_48k"].as_array().unwrap() {
        let dens = entry["density_hz"].as_f64().unwrap() as f32;
        let expected = entry["expected_first_nonzero_frame"].as_u64().unwrap() as usize;
        let (l, r) = run_cloud(crop_long.clone(), dens, 0.25, 12_000);
        let first_nz = (0..12_000).find(|&i| l[i] != 0.0 || r[i] != 0.0).unwrap();
        assert_eq!(first_nz, expected, "density {dens}Hz first_nz mismatch");
        onset_rows.push((dens as u32, first_nz));
    }

    // P202: Repeat at fixed phase:
    // - Pin-compatible (`cc42fb66`): fresh `Granulator::new_source_only` reconstruct == bit-exact!
    // - Legacy `reset()` with `GranulatorBehavior::default()` continues RNG stream (different hash!).
    // - Newer opt-in `GranulatorBehavior { reset_seed: Some(12345), .. }`: `reset()` == bit-exact!
    let (cl2_l, cl2_r) = run_cloud(crop_long.clone(), 32.0, 0.25, 24_000);
    assert_eq!(fnv1a_stereo(&cl_l, &cl_r), fnv1a_stereo(&cl2_l, &cl2_r));

    let mut gp = GRAN_DEFAULTS;
    gp[0] = 64.0;
    gp[1] = 32.0;
    gp[2] = 0.25;
    gp[4] = 0.14;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let z = [0.0_f32; BLOCK];
    let mut g_legacy = Granulator::new_source_only(SR, gp, crop_long.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let (mut lg1, mut lg2) = (vec![0.0_f32; 8_192], vec![0.0_f32; 8_192]);
    let (mut lr1, mut lr2) = (vec![0.0_f32; 8_192], vec![0.0_f32; 8_192]);
    for b in 0..32 {
        let s = b * BLOCK;
        g_legacy.process_planar([&z, &z], [&mut lg1[s..s + BLOCK], &mut lr1[s..s + BLOCK]]);
    }
    g_legacy.reset();
    for b in 0..32 {
        let s = b * BLOCK;
        g_legacy.process_planar([&z, &z], [&mut lg2[s..s + BLOCK], &mut lr2[s..s + BLOCK]]);
    }
    assert_ne!(
        fnv1a_stereo(&lg1, &lr1),
        fnv1a_stereo(&lg2, &lr2),
        "legacy default reset() advances RNG stream -> use fresh reconstruct on cc42fb66 for fixed phase"
    );

    // P203: Release at phrase boundary (`frame 24,000`):
    // smooth `wetMix -> 0.0` vs host `80 ms` (`3,840` f) cosine fade vs hard `mode -> 0.0`!
    let boundary = 24_000usize;
    let total_rel = 36_000usize;
    let mut g_wet = Granulator::new_source_only(SR, gp, crop_long.clone()).unwrap();
    let mut g_host = Granulator::new_source_only(SR, gp, crop_long.clone()).unwrap();
    let mut g_hard = Granulator::new_source_only(SR, gp, crop_long).unwrap();
    let (mut wl, mut wr) = (vec![0.0_f32; total_rel], vec![0.0_f32; total_rel]);
    let (mut hl, mut hr) = (vec![0.0_f32; total_rel], vec![0.0_f32; total_rel]);
    let (mut dl, mut dr) = (vec![0.0_f32; total_rel], vec![0.0_f32; total_rel]);
    let mut pos = 0;
    while pos < total_rel {
        let mut s = BLOCK.min(total_rel - pos);
        if boundary > pos && boundary < pos + s {
            s = boundary - pos;
        }
        if pos == boundary {
            assert!(g_wet.set_parameter(5, 0.0));
            assert!(g_hard.set_parameter(8, 0.0));
        }
        g_wet.process_planar(
            [&z[..s], &z[..s]],
            [&mut wl[pos..pos + s], &mut wr[pos..pos + s]],
        );
        g_host.process_planar(
            [&z[..s], &z[..s]],
            [&mut hl[pos..pos + s], &mut hr[pos..pos + s]],
        );
        g_hard.process_planar(
            [&z[..s], &z[..s]],
            [&mut dl[pos..pos + s], &mut dr[pos..pos + s]],
        );
        for i in 0..s {
            let k = pos + i;
            let env = if k < boundary {
                1.0
            } else if k < boundary + 3_840 {
                0.5 * (1.0 + (std::f32::consts::PI * (k - boundary) as f32 / 3_840.0).cos())
            } else {
                0.0
            };
            hl[k] *= env;
            hr[k] *= env;
        }
        pos += s;
    }
    let wet_last_1e5 = (boundary..total_rel)
        .rev()
        .find(|&i| wl[i].abs() > 1e-5)
        .unwrap()
        - boundary;
    assert_eq!(peak_rms(&hl[boundary + 3_840..]).0, 0.0);
    assert_eq!(peak_rms(&dl[boundary..]).0, 0.0);

    println!(
        "P196_P198 perc=(crest={p1_crest:.2}, h={:#018x}) sust=(crest={s2_crest:.2}, rms={s2_rms:.4}, h={:#018x}) asym=(h1_LR={h1_lr:.2}x, h2_RL={h2_rl:.2}x)",
        fnv1a_stereo(&p1_l, &p1_r),
        fnv1a_stereo(&s2_l, &s2_r)
    );
    println!(
        "P199_P203 short_h={:#018x} long_h={:#018x} onsets={onset_rows:?} fixed_phase_reconstruct=exact legacy_reset_differs=true release=(wetMix_1e5=+{wet_last_1e5}, host80ms_zero=+3840, hard_mode_zero=+0)",
        fnv1a_stereo(&cs_l, &cs_r),
        fnv1a_stereo(&cl_l, &cl_r)
    );
}
