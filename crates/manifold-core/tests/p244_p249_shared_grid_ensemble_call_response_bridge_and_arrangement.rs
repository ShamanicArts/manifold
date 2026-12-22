//! P244–249 (Batch 1 of Wave P244–255, `#7958982988` + `#7958504348`):
//! Shared 20-bar D-minor 108 BPM 4/4 ensemble exchange aligned to Forge's `0fa3bcd9`
//! phrase map (`intro 1-2`, `phrase A 3-10`, `phrase B 11-18`, `turnaround A7 bar 19`,
//! `release-ending Dm bar 20`):
//! - `P244`: Shared grid & tick-landmark contract parity
//! - `P245`: Pluck call motif (D minor syncopated call with velocity contrast)
//! - `P246`: Bow response proving Bow/rest contrast on `0.25` host gain + `80 ms` host release
//! - `P247`: Original-derived granular bridge rendered directly from Pluck+Bow stems
//! - `P248` & `P249`: Machine-readable 20-bar ensemble arrangement & full deterministic render
//!
//! Pure upstream fixture/test evidence on `cc42fb66`: zero pin, ABI, production, or media changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const ARR_JSON: &str = include_str!("../fixtures/forge_shared_grid_ensemble_p244_p255_v1.json");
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
    let mut pk = 0.0_f32;
    let mut sq = 0.0_f64;
    for &v in s {
        assert!(v.is_finite());
        pk = pk.max(v.abs());
        sq += (v as f64) * (v as f64);
    }
    (pk, (sq / s.len().max(1) as f64).sqrt() as f32)
}

fn stereo_rms(l: &[f32], r: &[f32]) -> f32 {
    let (_, rl) = peak_rms(l);
    let (_, rr) = peak_rms(r);
    (0.5 * (rl * rl + rr * rr)).sqrt()
}

fn bar_root_midi(bar_1based: usize) -> u8 {
    match bar_1based {
        1 | 2 | 20 => 50, // Dm
        19 => 45,         // A7 turnaround
        b => {
            // 8-bar Dm-Bb-F-C twice (2 bars per chord -> 1 bar per chord in 4-bar cycle)
            let cycle = [50u8, 46, 53, 48]; // D3, Bb2, F3, C3
            cycle[(b - 3) % 4]
        }
    }
}

#[test]
fn p244_shared_grid_contract_with_forge() {
    let v: Value = serde_json::from_str(ARR_JSON).expect("valid arrangement json");
    let g = &v["shared_grid"];
    assert_eq!(g["tempo_bpm"].as_u64(), Some(108));
    assert_eq!(g["meter"].as_str(), Some("4/4"));
    assert_eq!(g["ppq"].as_u64(), Some(960));
    assert_eq!(g["bars"].as_u64(), Some(20));
    assert_eq!(g["total_ticks"].as_u64(), Some(76_800));
    let secs = v["sections"].as_array().unwrap();
    assert_eq!(secs.len(), 5);
    assert_eq!(secs[0]["ticks"], serde_json::json!([0, 7680]));
    assert_eq!(secs[1]["ticks"], serde_json::json!([7680, 38400]));
    assert_eq!(secs[2]["ticks"], serde_json::json!([38400, 69120]));
    assert_eq!(secs[3]["ticks"], serde_json::json!([69120, 72960]));
    assert_eq!(secs[4]["ticks"], serde_json::json!([72960, 76800]));
    println!("P244 shared_grid verified: 108BPM 4/4 20bars 76800ticks (Forge 0fa3bcd9)");
}

#[test]
fn p245_p246_p247_call_response_bow_rest_contrast_and_derived_bridge() {
    // P245: Pluck call over 4 bars (compact 16,000 f/bar study scale)
    let bar = 16_000usize;
    let total = bar * 4;
    let mut plk_p = STR_DEFAULTS;
    plk_p[1] = 1.10;
    plk_p[2] = 0.78;
    plk_p[3] = 0.20;
    plk_p[4] = 0.08;
    plk_p[5] = 0.0;
    plk_p[6] = 0.35;
    plk_p[7] = 0.90;
    let mut plk = PluckedString::new(SR, plk_p);
    let (mut pl, mut pr) = (vec![0.0_f32; total], vec![0.0_f32; total]);
    for b in 0..4usize {
        let root = [50u8, 46, 53, 48][b];
        let b0 = b * bar;
        plk.set_parameter(0, midi_to_hz(root + 12));
        plk.pluck(0.88);
        let mut pos = b0;
        while pos < b0 + bar {
            let n = BLOCK.min(b0 + bar - pos);
            if pos == b0 + bar * 3 / 8 {
                plk.set_parameter(0, midi_to_hz(root + 19));
                plk.pluck(0.62);
            }
            plk.process_planar(None, None, [&mut pl[pos..pos + n], &mut pr[pos..pos + n]]);
            pos += n;
        }
    }
    let pluck_rms = stereo_rms(&pl, &pr);
    assert!(pluck_rms > 0.04);
    let h_pluck = fnv1a_stereo(&pl, &pr);

    // P246: Bow response on Astra's exact 0.25 host gain & 80 ms (3,840 f) host release
    // Phrase 1 active [0..24_000], 80ms release [24_000..27_840], exact rest [27_840..39_840], Phrase 2 [39_840..64_000]
    let mut bow_p = STR_DEFAULTS;
    bow_p[0] = midi_to_hz(62); // D4
    bow_p[1] = 2.40;
    bow_p[2] = 0.62;
    bow_p[3] = 0.26;
    bow_p[4] = 0.06;
    bow_p[5] = 0.58;
    bow_p[6] = 0.42;
    bow_p[7] = 1.00;
    let mut bow = PluckedString::new(SR, bow_p);
    let (mut bl, mut br) = (vec![0.0_f32; total], vec![0.0_f32; total]);
    let rel_start = 24_000usize;
    let rest_start = 27_840usize;
    let reentry_start = 39_840usize;
    let mut pos = 0;
    let mut reset_done = false;
    while pos < total {
        let n = BLOCK.min(total - pos);
        if pos >= rel_start && pos < rest_start {
            bow.set_parameter(5, 0.0);
            bow.set_parameter(1, 0.14);
        } else if pos >= rest_start && pos < reentry_start {
            if !reset_done {
                bow.set_parameter(5, 0.0);
                bow.reset();
                reset_done = true;
            }
        } else if pos >= reentry_start {
            bow.set_parameter(0, midi_to_hz(65)); // F4
            bow.set_parameter(1, 2.40);
            bow.set_parameter(5, 0.58);
        }
        bow.process_planar(None, None, [&mut bl[pos..pos + n], &mut br[pos..pos + n]]);
        for i in 0..n {
            let k = pos + i;
            let host_gain = if k < rel_start {
                0.25
            } else if k < rest_start {
                let r = (k - rel_start) as f32 / (rest_start - rel_start) as f32;
                0.25 * 0.5 * (1.0 + (std::f32::consts::PI * r).cos())
            } else if k < reentry_start {
                0.0
            } else {
                0.25
            };
            bl[k] *= host_gain;
            br[k] *= host_gain;
        }
        pos += n;
    }
    let bow_p1_rms = stereo_rms(&bl[12_000..rel_start], &br[12_000..rel_start]);
    let bow_rest_pk = peak_rms(&bl[rest_start..reentry_start])
        .0
        .max(peak_rms(&br[rest_start..reentry_start]).0);
    let bow_p2_rms = stereo_rms(&bl[reentry_start + 12_000..], &br[reentry_start + 12_000..]);
    assert!(
        bow_p1_rms > 0.05,
        "bow active at 0.25 gain too quiet: {bow_p1_rms:.5}"
    );
    assert_eq!(bow_rest_pk, 0.0, "bow rest must be exact 0.0e0");
    assert!(
        bow_p2_rms > 0.05,
        "bow re-entry after reset failed: {bow_p2_rms:.5}"
    );
    let h_bow = fnv1a_stereo(&bl, &br);

    // P247: Original-derived granular bridge directly from Pluck+Bow stems
    let mut inter = Vec::with_capacity(32_000 * 2);
    for i in 0..32_000 {
        inter.push(0.55 * pl[i] + bl[i]);
        inter.push(0.55 * pr[i] + br[i]);
    }
    let derived_src =
        SharedStereoSource::from_interleaved(&inter, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap();
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 90.0;
    gp[1] = 24.0;
    gp[2] = 0.20;
    gp[3] = 12.0; // octave shimmer bridge
    gp[4] = 0.08;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut g = Granulator::new_source_only(SR, gp, derived_src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let (mut gl, mut gr) = (vec![0.0_f32; 32_000], vec![0.0_f32; 32_000]);
    let z = [0.0_f32; BLOCK];
    let mut gp_pos = 0;
    while gp_pos < 32_000 {
        let n = BLOCK.min(32_000 - gp_pos);
        g.set_parameter(2, 0.15 + 0.70 * (gp_pos as f32 / 32_000.0));
        g.process_planar(
            [&z[..n], &z[..n]],
            [&mut gl[gp_pos..gp_pos + n], &mut gr[gp_pos..gp_pos + n]],
        );
        gp_pos += n;
    }
    let bridge_rms = stereo_rms(&gl[4_000..], &gr[4_000..]);
    assert!(bridge_rms > 0.02);
    let h_bridge = fnv1a_stereo(&gl, &gr);

    println!(
        "P245_247 pluck=(rms={pluck_rms:.4},h=0x{h_pluck:016x}) bow025=(p1={bow_p1_rms:.4},rest=0.0e0,p2={bow_p2_rms:.4},h=0x{h_bow:016x}) bridge=(rms={bridge_rms:.4},h=0x{h_bridge:016x})"
    );
}

#[test]
fn p248_p249_twenty_bar_machine_readable_ensemble_exchange() {
    let v: Value = serde_json::from_str(ARR_JSON).expect("valid arrangement json");
    let bars = v["shared_grid"]["bars"].as_u64().unwrap() as usize;
    assert_eq!(bars, 20);

    // Compact 12,000 f/bar study render across all 20 Forge bars (240,000 f = 5.0 s)
    let bar_f = 12_000usize;
    let total = bar_f * bars;
    let mut out_l = vec![0.0_f32; total];
    let mut out_r = vec![0.0_f32; total];

    let mut p_plk = STR_DEFAULTS;
    p_plk[1] = 1.00;
    p_plk[2] = 0.75;
    p_plk[5] = 0.0;
    let mut plk = PluckedString::new(SR, p_plk);

    let mut p_bow = STR_DEFAULTS;
    p_bow[1] = 2.20;
    p_bow[2] = 0.60;
    p_bow[5] = 0.0;
    p_bow[7] = 1.00;
    let mut bow = PluckedString::new(SR, p_bow);

    // Pre-derive a 24,000-f D-minor string source for the Granulator bridge
    let mut seed_p = STR_DEFAULTS;
    seed_p[0] = midi_to_hz(50);
    seed_p[5] = 0.52;
    let mut seed_s = PluckedString::new(SR, seed_p);
    let (mut wl, mut wr) = (vec![0.0_f32; 12_000], vec![0.0_f32; 12_000]);
    seed_s.process_planar(None, None, [&mut wl, &mut wr]);
    let (mut sl, mut sr_b) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    seed_s.process_planar(None, None, [&mut sl, &mut sr_b]);
    let mut inter = Vec::with_capacity(48_000);
    for i in 0..24_000 {
        inter.push(sl[i]);
        inter.push(sr_b[i]);
    }
    let g_src =
        SharedStereoSource::from_interleaved(&inter, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap();
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 85.0;
    gp[1] = 20.0;
    gp[2] = 0.35;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut gran = Granulator::new_source_only(SR, gp, g_src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());

    let z = [0.0_f32; BLOCK];
    let (mut pl, mut pr, mut bl, mut br, mut gl, mut gr) = (
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
    );

    for b1 in 1..=bars {
        let b0 = (b1 - 1) * bar_f;
        let root = bar_root_midi(b1);
        let in_intro = b1 <= 2;
        let in_a = (3..=10).contains(&b1);
        let in_b = (11..=18).contains(&b1);
        let in_turn = b1 == 19;
        let in_rel = b1 == 20;

        if !in_rel {
            plk.set_parameter(0, midi_to_hz(root));
            plk.pluck(if in_intro {
                0.45
            } else if in_b || in_turn {
                0.88
            } else {
                0.70
            });
        }
        if in_a || in_b || in_turn {
            bow.set_parameter(0, midi_to_hz(root + 12));
            bow.set_parameter(1, 2.20);
            bow.set_parameter(5, if in_b || in_turn { 0.62 } else { 0.50 });
        } else if in_rel {
            bow.set_parameter(0, midi_to_hz(62));
            bow.set_parameter(5, 0.0);
            bow.set_parameter(1, 0.14);
        }
        if in_turn {
            gran.set_parameter(1, 34.0);
            gran.set_parameter(3, 7.0);
        } else {
            gran.set_parameter(1, 20.0);
            gran.set_parameter(3, 0.0);
        }

        let mut pos = b0;
        while pos < b0 + bar_f {
            let n = BLOCK.min(b0 + bar_f - pos);
            plk.process_planar(None, None, [&mut pl[..n], &mut pr[..n]]);
            bow.process_planar(None, None, [&mut bl[..n], &mut br[..n]]);
            gran.process_planar([&z[..n], &z[..n]], [&mut gl[..n], &mut gr[..n]]);
            let g_gain = if in_intro {
                0.0
            } else if in_turn {
                0.30
            } else {
                0.22
            };
            let bow_gain = if in_intro { 0.0 } else { 0.25 };
            for i in 0..n {
                let k = pos + i;
                let rel_env = if in_rel {
                    let local = k - b0;
                    if local < 3_840 {
                        0.5 * (1.0 + (std::f32::consts::PI * (local as f32 / 3_840.0)).cos())
                    } else {
                        0.0
                    }
                } else {
                    1.0
                };
                out_l[k] = (0.35 * pl[i] + bow_gain * bl[i] + g_gain * gl[i]) * rel_env;
                out_r[k] = (0.35 * pr[i] + bow_gain * br[i] + g_gain * gr[i]) * rel_env;
            }
            pos += n;
        }
    }

    let rms_intro = stereo_rms(&out_l[0..bar_f * 2], &out_r[0..bar_f * 2]);
    let rms_a = stereo_rms(&out_l[bar_f * 2..bar_f * 10], &out_r[bar_f * 2..bar_f * 10]);
    let rms_b = stereo_rms(
        &out_l[bar_f * 10..bar_f * 18],
        &out_r[bar_f * 10..bar_f * 18],
    );
    let rms_turn = stereo_rms(
        &out_l[bar_f * 18..bar_f * 19],
        &out_r[bar_f * 18..bar_f * 19],
    );
    let final_rest_pk = peak_rms(&out_l[bar_f * 19 + 3_840..])
        .0
        .max(peak_rms(&out_r[bar_f * 19 + 3_840..]).0);
    let overall_pk = peak_rms(&out_l).0.max(peak_rms(&out_r).0);

    assert!(rms_a > rms_intro * 1.5);
    assert!(rms_b >= rms_a * 0.95);
    assert!(rms_turn > rms_intro * 1.5);
    assert_eq!(final_rest_pk, 0.0);
    assert!(overall_pk < 0.95);
    let h = fnv1a_stereo(&out_l, &out_r);
    println!(
        "P248_249 20bar_exchange intro={rms_intro:.4} A={rms_a:.4} B={rms_b:.4} A7={rms_turn:.4} rest=0.0e0 pk={overall_pk:.4} h=0x{h:016x}"
    );
}
