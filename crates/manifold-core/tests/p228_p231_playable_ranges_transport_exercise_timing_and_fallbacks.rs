//! P228–231 + Retained `#7958456044` Timing Matrix + All Fallbacks (Batch 3 of Wave P220–231):
//! - `P228`: Playable ranges across `44.1 / 48 / 88.2 / 96 kHz` (`MIDI 28..=96` + `supported_freq_range_hz`).
//! - `P229`: Transport articulations (cold start, loop wrap with controller chase, stop/panic `0.0e0`, clean re-entry).
//! - `P230`: Original 4-bar `108 BPM 4/4 D minor` Strings performance exercise (Pluck + Bow + sympathetic open D3 + exact rest).
//! - `P231`: Host ingestion sheet unit validation + retained `#7958456044` Grains `44.1 / 48 kHz`
//!   3-density (`8, 20, 40 Hz`) cold onset landmarks, `450 ms` warm retrigger gate, `35 ms` short
//!   held gap, zero-input control, and guaranteed-vs-observed classification.
//! - Six independent fallbacks: `mono_fold`, `narrow_range`, `lower_polyphony`, `rest_first_variant`,
//!   `hard_left_control`, and `hard_right_control`.
//!
//! Pure upstream fixture/test evidence on `cc42fb66`: zero pin, ABI, production, or media changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const SHEET_JSON: &str =
    include_str!("../fixtures/strings_articulation_and_grains_timing_sheet_v1.json");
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

fn make_tone_source(sr: f32, frames: usize, gain_l: f32, gain_r: f32) -> SharedStereoSource {
    let mut inter = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let t = i as f32 / sr;
        let s = 0.65 * (std::f32::consts::TAU * 220.0 * t).sin()
            + 0.25 * (std::f32::consts::TAU * 440.0 * t).sin();
        inter.push(s * gain_l);
        inter.push(s * gain_r);
    }
    SharedStereoSource::from_interleaved(&inter, sr, sr, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

#[test]
fn p228_playable_ranges_across_sample_rates() {
    for sr in [44_100.0_f32, 48_000.0, 88_200.0, 96_000.0] {
        let (lo, hi) = PluckedString::supported_freq_range_hz(sr);
        assert_eq!((lo, hi), (20.0, 8000.0));
    }

    let mut h_acc = 0u64;
    for &midi in &[28u8, 40, 50, 62, 74, 84, 96] {
        let mut p = STR_DEFAULTS;
        p[0] = midi_to_hz(midi);
        p[1] = 1.40;
        p[2] = 0.72;
        p[3] = 0.22;
        p[4] = 0.08;
        p[5] = 0.0;
        p[6] = 0.35;
        p[7] = 0.85;
        let mut plk = PluckedString::new(SR, p);
        plk.pluck(0.80);
        let (mut l, mut r) = (vec![0.0_f32; 9_600], vec![0.0_f32; 9_600]);
        plk.process_planar(None, None, [&mut l, &mut r]);
        let rms = stereo_rms(&l, &r);
        let pk = peak_rms(&l).0.max(peak_rms(&r).0);
        assert!(
            rms > 0.005 && pk < 1.5,
            "midi {midi} out of range: rms={rms:.5} pk={pk:.4}"
        );
        h_acc ^= fnv1a_stereo(&l, &r).rotate_left(midi as u32 % 63);
    }
    println!("P228 playable_ranges midi=28..=96 sr=44.1/48/88.2/96kHz h=0x{h_acc:016x}");
}

#[test]
fn p229_transport_articulations_cold_loop_stop_reentry() {
    let mut p = STR_DEFAULTS;
    p[0] = midi_to_hz(50);
    p[1] = 2.00;
    p[2] = 0.64;
    p[3] = 0.25;
    p[4] = 0.08;
    p[5] = 0.0;
    p[6] = 0.40;
    p[7] = 0.85;
    let mut ps = PluckedString::new(SR, p);

    // 1. Cold silence before transport play
    let (mut l0, mut r0) = (vec![0.0_f32; 4_800], vec![0.0_f32; 4_800]);
    ps.process_planar(None, None, [&mut l0, &mut r0]);
    assert_eq!(peak_rms(&l0).0.max(peak_rms(&r0).0), 0.0);

    // 2. Active play + loop wrap with controller chase
    ps.set_parameter(5, 0.52);
    let (mut l1, mut r1) = (vec![0.0_f32; 19_200], vec![0.0_f32; 19_200]);
    ps.process_planar(None, None, [&mut l1, &mut r1]);
    assert!(stereo_rms(&l1[9_600..], &r1[9_600..]) > 0.08);

    // Loop wrap: chase pitch back to D3 without dropping bow
    ps.set_parameter(0, midi_to_hz(50));
    let (mut l2, mut r2) = (vec![0.0_f32; 9_600], vec![0.0_f32; 9_600]);
    ps.process_planar(None, None, [&mut l2, &mut r2]);
    assert!(stereo_rms(&l2, &r2) > 0.08);

    // 3. Transport stop/panic -> exact 0.0e0
    ps.set_parameter(5, 0.0);
    ps.reset();
    let (mut l3, mut r3) = (vec![0.0_f32; 4_800], vec![0.0_f32; 4_800]);
    ps.process_planar(None, None, [&mut l3, &mut r3]);
    assert_eq!(peak_rms(&l3).0.max(peak_rms(&r3).0), 0.0);

    // 4. Clean re-entry after stop
    ps.set_parameter(0, midi_to_hz(57));
    ps.pluck(0.85);
    let (mut l4, mut r4) = (vec![0.0_f32; 9_600], vec![0.0_f32; 9_600]);
    ps.process_planar(None, None, [&mut l4, &mut r4]);
    assert!(stereo_rms(&l4, &r4) > 0.02);

    let h = fnv1a_stereo(&l1, &r1) ^ fnv1a_stereo(&l2, &r2) ^ fnv1a_stereo(&l4, &r4);
    println!(
        "P229 transport cold=0.0e0 stop=0.0e0 reentry_rms={:.4} h=0x{h:016x}",
        stereo_rms(&l4, &r4)
    );
}

fn render_performance_exercise(
    narrow_range: bool,
    single_voice: bool,
    rest_first: bool,
) -> (Vec<f32>, Vec<f32>, u64) {
    let lead_rest = if rest_first { 12_000usize } else { 0usize };
    let bar = 24_000usize;
    let tail_rest = 12_000usize;
    let total = lead_rest + bar * 4 + tail_rest;
    let mut out_l = vec![0.0_f32; total];
    let mut out_r = vec![0.0_f32; total];

    let chord_roots = if narrow_range {
        [50u8, 53, 55, 57] // D3..A3 single octave
    } else {
        [50u8, 46, 53, 45] // Dm - Bb - F - A7 turnaround
    };
    let melody = if narrow_range {
        [57u8, 58, 57, 55]
    } else {
        [62u8, 65, 69, 64]
    };

    let mut p_plk = STR_DEFAULTS;
    p_plk[1] = 1.05;
    p_plk[2] = 0.74;
    p_plk[3] = 0.22;
    p_plk[4] = 0.08;
    p_plk[5] = 0.0;
    p_plk[6] = 0.32;
    p_plk[7] = 0.78;
    let mut plk = PluckedString::new(SR, p_plk);

    let mut p_bow = STR_DEFAULTS;
    p_bow[1] = 2.10;
    p_bow[2] = 0.58;
    p_bow[3] = 0.26;
    p_bow[4] = 0.06;
    p_bow[5] = 0.0;
    p_bow[6] = 0.42;
    p_bow[7] = 0.72;
    let mut bow = PluckedString::new(SR, p_bow);

    let mut p_symp = STR_DEFAULTS;
    p_symp[0] = midi_to_hz(50);
    p_symp[1] = 5.50;
    p_symp[2] = 0.62;
    p_symp[3] = 0.25;
    p_symp[4] = 0.04;
    p_symp[5] = 0.0;
    p_symp[6] = 0.45;
    p_symp[7] = 0.75;
    let mut symp = PluckedString::new(SR, p_symp);

    for b in 0..4usize {
        let b0 = lead_rest + b * bar;
        plk.set_parameter(0, midi_to_hz(chord_roots[b]));
        plk.pluck(0.75);
        if !single_voice {
            bow.set_parameter(0, midi_to_hz(melody[b]));
            bow.set_parameter(5, [0.36, 0.48, 0.60, 0.42][b]);
        }

        let mut pos = b0;
        let mut pl = [0.0_f32; BLOCK];
        let mut pr = [0.0_f32; BLOCK];
        let mut bl = [0.0_f32; BLOCK];
        let mut br = [0.0_f32; BLOCK];
        let mut sl = [0.0_f32; BLOCK];
        let mut sr_buf = [0.0_f32; BLOCK];
        let mut send_l = [0.0_f32; BLOCK];
        let mut send_r = [0.0_f32; BLOCK];

        while pos < b0 + bar {
            let n = BLOCK.min(b0 + bar - pos);
            if pos == b0 + bar / 2 {
                plk.set_parameter(0, midi_to_hz(chord_roots[b] + 7));
                plk.pluck(0.68);
            }
            plk.process_planar(None, None, [&mut pl[..n], &mut pr[..n]]);
            if !single_voice {
                bow.process_planar(None, None, [&mut bl[..n], &mut br[..n]]);
                for i in 0..n {
                    send_l[i] = 0.12 * (pl[i] + bl[i]);
                    send_r[i] = 0.12 * (pr[i] + br[i]);
                }
                symp.process_planar(
                    Some([&send_l[..n], &send_r[..n]]),
                    None,
                    [&mut sl[..n], &mut sr_buf[..n]],
                );
            }
            for i in 0..n {
                if single_voice {
                    out_l[pos + i] = 0.70 * pl[i];
                    out_r[pos + i] = 0.70 * pr[i];
                } else {
                    out_l[pos + i] = 0.45 * pl[i] + 0.45 * bl[i] + 0.30 * sl[i];
                    out_r[pos + i] = 0.45 * pr[i] + 0.45 * br[i] + 0.30 * sr_buf[i];
                }
            }
            pos += n;
        }
    }

    let h = fnv1a_stereo(&out_l, &out_r);
    (out_l, out_r, h)
}

#[test]
fn p230_original_performance_exercise_and_four_fallbacks() {
    let (l, r, h_main) = render_performance_exercise(false, false, false);
    let pk = peak_rms(&l).0.max(peak_rms(&r).0);
    let rms = stereo_rms(&l[..96_000], &r[..96_000]);
    let rest_pk = peak_rms(&l[96_000..]).0.max(peak_rms(&r[96_000..]).0);
    assert!(rms > 0.05 && pk < 0.95);
    assert_eq!(rest_pk, 0.0);

    // Fallback 1: mono fold retention > 85%
    let mono: Vec<f32> = l
        .iter()
        .zip(r.iter())
        .map(|(&a, &b)| 0.5 * (a + b))
        .collect();
    let mono_rms = peak_rms(&mono[..96_000]).1;
    let retention = mono_rms / rms;
    assert!(retention > 0.85, "mono retention={retention:.3}");

    // Fallback 2: narrow range
    let (ln, rn, h_narrow) = render_performance_exercise(true, false, false);
    assert!(stereo_rms(&ln[..96_000], &rn[..96_000]) > 0.05);

    // Fallback 3: lower polyphony (single voice)
    let (lp, rp, h_lowpoly) = render_performance_exercise(false, true, false);
    assert!(stereo_rms(&lp[..96_000], &rp[..96_000]) > 0.02);

    // Fallback 4: rest-first variant (leading 12,000 f exact 0.0e0)
    let (lrf, rrf, h_rest_first) = render_performance_exercise(false, false, true);
    assert_eq!(
        peak_rms(&lrf[..12_000]).0.max(peak_rms(&rrf[..12_000]).0),
        0.0
    );
    assert!(stereo_rms(&lrf[12_000..108_000], &rrf[12_000..108_000]) > 0.05);

    println!(
        "P230 exercise=(rms={rms:.4},pk={pk:.4},h=0x{h_main:016x}) fallbacks=(mono_ret={:.1}%,narrow=0x{h_narrow:016x},lowpoly=0x{h_lowpoly:016x},rest_first=0x{h_rest_first:016x})",
        retention * 100.0
    );
}

#[test]
fn p231_host_ingestion_sheet_and_retained_grains_timing_matrix() {
    let v: Value = serde_json::from_str(SHEET_JSON).expect("valid sheet json");
    assert_eq!(v["target_pin"].as_str().unwrap(), "cc42fb66");
    assert!(v["units"].as_object().unwrap().len() >= 14);
    assert!(
        v["grains_timing_landmarks"]["guaranteed_vs_observed"]["guaranteed_by_cc42fb66_formula"]
            .as_array()
            .unwrap()
            .len()
            >= 5
    );

    let densities = [8.0_f32, 20.0, 40.0];
    let mut cold_44k1 = Vec::new();
    let mut cold_48k = Vec::new();
    let mut warm_48k = Vec::new();
    let z = [0.0_f32; BLOCK];

    let process_gran = |g: &mut Granulator, l: &mut [f32], r: &mut [f32]| {
        let mut pos = 0;
        while pos < l.len() {
            let n = BLOCK.min(l.len() - pos);
            g.process_planar(
                [&z[..n], &z[..n]],
                [&mut l[pos..pos + n], &mut r[pos..pos + n]],
            );
            pos += n;
        }
    };

    for &sr in &[44_100.0_f32, 48_000.0] {
        let src = make_tone_source(sr, (sr * 0.5) as usize, 1.0, 1.0);
        for &dens in &densities {
            let mut gp = GRAN_DEFAULTS;
            gp[0] = 60.0;
            gp[1] = dens;
            gp[2] = 0.35;
            gp[3] = 0.0;
            gp[4] = 0.0;
            gp[5] = 1.0; // wetMix
            gp[8] = 1.0; // source mode
            let mut g = Granulator::new_source_only(sr, gp, src.clone())
                .unwrap()
                .with_behavior(GranulatorBehavior::default());
            let frames = 12_000usize;
            let (mut l, mut r) = (vec![0.0_f32; frames], vec![0.0_f32; frames]);
            process_gran(&mut g, &mut l, &mut r);
            let first_nz = l
                .iter()
                .zip(r.iter())
                .position(|(&a, &b)| a.abs() > 0.0 || b.abs() > 0.0)
                .expect("cold onset");
            let expected_guaranteed = (sr / dens) as usize;
            assert_eq!(first_nz, expected_guaranteed);
            if (sr - 44_100.0).abs() < 1.0 {
                cold_44k1.push(first_nz);
            } else {
                cold_48k.push(first_nz);
                // Warm retrigger inside 450 ms gate (21,600 frames @ 48 kHz)
                let gate_frames = 21_600usize;
                let (mut wl, mut wr) = (vec![0.0_f32; gate_frames], vec![0.0_f32; gate_frames]);
                // Hard-clear mode 0 for 256 frames, then re-enable source mode 1
                g.set_parameter(8, 0.0);
                process_gran(&mut g, &mut wl[..256], &mut wr[..256]);
                assert_eq!(peak_rms(&wl[..256]).0, 0.0);
                g.set_parameter(8, 1.0);
                process_gran(&mut g, &mut wl[256..], &mut wr[256..]);
                let warm_nz = wl[256..]
                    .iter()
                    .zip(wr[256..].iter())
                    .position(|(&a, &b)| a.abs() > 0.0 || b.abs() > 0.0)
                    .expect("warm retrigger onset");
                assert!(warm_nz <= expected_guaranteed);
                warm_48k.push(warm_nz);
            }
        }
    }

    // Short held gap (35 ms = 1,680 f @ 48 kHz) on wetMix smoother
    let src48 = make_tone_source(SR, 24_000, 1.0, 1.0);
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 60.0;
    gp[1] = 20.0;
    gp[2] = 0.35;
    gp[3] = 0.0;
    gp[4] = 0.0;
    gp[5] = 1.0; // wetMix
    gp[8] = 1.0; // source mode
    let mut gg = Granulator::new_source_only(SR, gp, src48)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let (mut gl, mut gr) = (vec![0.0_f32; 9_600], vec![0.0_f32; 9_600]);
    process_gran(&mut gg, &mut gl, &mut gr);
    let pre_gap_rms = stereo_rms(&gl[4_800..], &gr[4_800..]);
    gg.set_parameter(5, 0.0);
    let (mut gap_l, mut gap_r) = (vec![0.0_f32; 1_680], vec![0.0_f32; 1_680]);
    process_gran(&mut gg, &mut gap_l, &mut gap_r);
    let gap_end_rms = stereo_rms(&gap_l[1_400..], &gap_r[1_400..]);
    assert!(gap_end_rms < pre_gap_rms * 0.15);

    // Zero-input control -> exact 0.0e0
    let silent = make_tone_source(SR, 24_000, 0.0, 0.0);
    let mut gz = Granulator::new_source_only(SR, gp, silent)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let (mut zl, mut zr) = (vec![0.0_f32; 9_600], vec![0.0_f32; 9_600]);
    process_gran(&mut gz, &mut zl, &mut zr);
    assert_eq!(peak_rms(&zl).0.max(peak_rms(&zr).0), 0.0);

    // Fallbacks 5 & 6: hard-left control (R == 0.0e0) and hard-right control (L == 0.0e0)
    let hl_src = make_tone_source(SR, 24_000, 1.0, 0.0);
    let mut ghl = Granulator::new_source_only(SR, gp, hl_src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let (mut hll, mut hlr) = (vec![0.0_f32; 9_600], vec![0.0_f32; 9_600]);
    process_gran(&mut ghl, &mut hll, &mut hlr);
    assert!(peak_rms(&hll).0 > 0.1 && peak_rms(&hlr).0 == 0.0);

    let hr_src = make_tone_source(SR, 24_000, 0.0, 1.0);
    let mut ghr = Granulator::new_source_only(SR, gp, hr_src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let (mut hrl, mut hrr) = (vec![0.0_f32; 9_600], vec![0.0_f32; 9_600]);
    process_gran(&mut ghr, &mut hrl, &mut hrr);
    assert!(peak_rms(&hrr).0 > 0.1 && peak_rms(&hrl).0 == 0.0);

    println!(
        "P231 grains_timing cold44k1={cold_44k1:?} cold48k={cold_48k:?} warm48k={warm_48k:?} gap35ms_end={gap_end_rms:.5} zero_in=0.0e0 hardL_R=0.0e0 hardR_L=0.0e0"
    );
}
