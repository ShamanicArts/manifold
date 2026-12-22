//! P232–237 (Batch 1 of Wave P232–243, `#7958778325` + `#7958504348` + `#7958456044`):
//! Four playable Pluck/Bow/Grains transitions coordinated to Forge's `0fa3bcd9`
//! phrase map (`intro 1-2 -> A 3-10 -> B 11-18 -> A7 bar 19 -> Dm release 20`,
//! 108 BPM, 4/4, D natural minor):
//! - `P232`: Evolving stereo (T1 `intro -> A`, tick `7680`)
//! - `P233`: Source position sweep (T2 `A -> B`, tick `38400`)
//! - `P234`: Density & grain duration ramp (T3 `B -> A7`, tick `69120`)
//! - `P235`: Pitch harmony cadence (T4 `A7 -> Dm release`, tick `72960`)
//! - `P236`: Rhythm lock on 108 BPM 4/4 grid at `44.1 kHz` & `48 kHz`
//! - `P237`: Transient preservation (dry pluck crest vs granular cloud vs parallel blend)
//!
//! Pure upstream fixture/test evidence on `cc42fb66`: zero pin, ABI, production, or media changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const RECIPE_JSON: &str = include_str!("../fixtures/grains_forge_transitions_recipe_v1.json");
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

fn zero_crossing_rate(s: &[f32]) -> f32 {
    let mut zc = 0usize;
    for w in s.windows(2) {
        if (w[0] >= 0.0 && w[1] < 0.0) || (w[0] < 0.0 && w[1] >= 0.0) {
            zc += 1;
        }
    }
    zc as f32 / s.len().max(1) as f32
}

fn make_bow_source_bright(
    sr: f32,
    midi: u8,
    brightness: f32,
    frames: usize,
) -> (Vec<f32>, Vec<f32>) {
    let mut p = STR_DEFAULTS;
    p[0] = midi_to_hz(midi);
    p[1] = 2.40;
    p[2] = brightness;
    p[3] = 0.26;
    p[4] = 0.06;
    p[5] = 0.52;
    p[6] = 0.35;
    p[7] = 0.85;
    let mut ps = PluckedString::new(sr, p);
    let (mut wl, mut wr) = (vec![0.0_f32; 12_000], vec![0.0_f32; 12_000]);
    ps.process_planar(None, None, [&mut wl, &mut wr]);
    let (mut l, mut r) = (vec![0.0_f32; frames], vec![0.0_f32; frames]);
    ps.process_planar(None, None, [&mut l, &mut r]);
    (l, r)
}

fn make_bow_source(sr: f32, midi: u8, frames: usize) -> (Vec<f32>, Vec<f32>) {
    make_bow_source_bright(sr, midi, 0.56, frames)
}

fn pack_source(sr: f32, l: &[f32], r: &[f32]) -> SharedStereoSource {
    let mut inter = Vec::with_capacity(l.len() * 2);
    for (&a, &b) in l.iter().zip(r.iter()) {
        inter.push(a);
        inter.push(b);
    }
    SharedStereoSource::from_interleaved(&inter, sr, sr, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

#[test]
fn p232_t1_evolving_stereo_intro_to_phrase_a() {
    let v: Value = serde_json::from_str(RECIPE_JSON).expect("valid recipe json");
    assert_eq!(
        v["four_transitions"][0]["boundary_tick"].as_u64(),
        Some(7680)
    );

    let (bl, br) = make_bow_source(SR, 50, 36_000); // D3 pedal
    let mut sl = vec![0.0_f32; 36_000];
    let mut sr_buf = vec![0.0_f32; 36_000];
    for i in 0..18_000 {
        sl[i] = bl[i];
        sr_buf[i] = br[i] * 0.22;
        sl[18_000 + i] = bl[18_000 + i] * 0.22;
        sr_buf[18_000 + i] = br[18_000 + i];
    }
    let src = pack_source(SR, &sl, &sr_buf);

    let mut gp = GRAN_DEFAULTS;
    gp[0] = 85.0;
    gp[1] = 24.0;
    gp[2] = 0.12;
    gp[3] = 0.0;
    gp[4] = 0.04;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut g = Granulator::new_source_only(SR, gp, src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());

    let rel_start = 48_000usize;
    let rest_start = 51_840usize; // 80 ms cosine fade
    let total = 57_600usize;
    let z = [0.0_f32; BLOCK];
    let (mut ol, mut or) = (vec![0.0_f32; total], vec![0.0_f32; total]);
    let mut pos = 0;
    while pos < total {
        let n = BLOCK.min(total - pos);
        let t = (pos as f32 / rel_start as f32).clamp(0.0, 1.0);
        g.set_parameter(2, 0.12 + 0.74 * t);
        g.process_planar(
            [&z[..n], &z[..n]],
            [&mut ol[pos..pos + n], &mut or[pos..pos + n]],
        );
        for i in 0..n {
            let k = pos + i;
            let env = if k < rel_start {
                1.0
            } else if k < rest_start {
                let r = (k - rel_start) as f32 / (rest_start - rel_start) as f32;
                0.5 * (1.0 + (std::f32::consts::PI * r).cos())
            } else {
                0.0
            };
            ol[k] *= env * 0.65;
            or[k] *= env * 0.65;
        }
        pos += n;
    }

    let first_nz = (0..total).find(|&i| ol[i] != 0.0 || or[i] != 0.0).unwrap();
    assert_eq!(first_nz, (SR / 24.0) as usize);
    let early_lr = peak_rms(&ol[4_800..16_800]).1 / peak_rms(&or[4_800..16_800]).1.max(1e-9);
    let late_rl = peak_rms(&or[33_600..45_600]).1 / peak_rms(&ol[33_600..45_600]).1.max(1e-9);
    let rest_pk = peak_rms(&ol[rest_start..])
        .0
        .max(peak_rms(&or[rest_start..]).0);
    assert!(early_lr > 2.5, "early_lr={early_lr:.2}");
    assert!(late_rl > 2.0, "late_rl={late_rl:.2}");
    assert_eq!(rest_pk, 0.0);
    let h = fnv1a_stereo(&ol, &or);
    println!(
        "P232 T1_stereo onset={first_nz} early_LR={early_lr:.2}x late_RL={late_rl:.2}x rest=0.0e0 h=0x{h:016x}"
    );
}

#[test]
fn p233_t2_source_position_phrase_a_to_b() {
    let (low_l, low_r) = make_bow_source_bright(SR, 50, 0.22, 24_000); // warm dark D3 (146.8 Hz)
    let (hi_l, hi_r) = make_bow_source_bright(SR, 81, 0.88, 24_000); // bright A5 (880.0 Hz)
    let mut sl = Vec::with_capacity(48_000);
    let mut sr_buf = Vec::with_capacity(48_000);
    sl.extend_from_slice(&low_l);
    sl.extend_from_slice(&hi_l);
    sr_buf.extend_from_slice(&low_r);
    sr_buf.extend_from_slice(&hi_r);
    let src = pack_source(SR, &sl, &sr_buf);

    let mut gp = GRAN_DEFAULTS;
    gp[0] = 75.0;
    gp[1] = 22.0;
    gp[2] = 0.15;
    gp[3] = 0.0;
    gp[4] = 0.04;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut g = Granulator::new_source_only(SR, gp, src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());

    let total = 48_000usize;
    let z = [0.0_f32; BLOCK];
    let (mut ol, mut or) = (vec![0.0_f32; total], vec![0.0_f32; total]);
    let mut pos = 0;
    while pos < total {
        let n = BLOCK.min(total - pos);
        let p = if pos < 16_000 {
            0.15
        } else if pos < 32_000 {
            0.15 + 0.70 * ((pos - 16_000) as f32 / 16_000.0)
        } else {
            0.85
        };
        g.set_parameter(2, p);
        g.process_planar(
            [&z[..n], &z[..n]],
            [&mut ol[pos..pos + n], &mut or[pos..pos + n]],
        );
        pos += n;
    }

    let zcr_a = zero_crossing_rate(&ol[4_800..15_000]);
    let zcr_b = zero_crossing_rate(&ol[36_000..47_000]);
    assert!(
        zcr_b > zcr_a * 2.0,
        "Phrase B pos=0.85 ZCR ({zcr_b:.4}) must clearly exceed Phrase A pos=0.15 ({zcr_a:.4})"
    );
    let h = fnv1a_stereo(&ol, &or);
    println!(
        "P233 T2_pos zcr_A={zcr_a:.4} zcr_B={zcr_b:.4} ratio={:.2}x h=0x{h:016x}",
        zcr_b / zcr_a
    );
}

#[test]
fn p234_t3_density_duration_ramp_turnaround_a7() {
    let (bl, br) = make_bow_source(SR, 57, 36_000); // A3 dominant pedal
    let src = pack_source(SR, &bl, &br);

    let mut gp = GRAN_DEFAULTS;
    gp[0] = 140.0;
    gp[1] = 10.0;
    gp[2] = 0.45;
    gp[3] = 0.0;
    gp[4] = 0.08;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut g = Granulator::new_source_only(SR, gp, src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());

    let total = 48_000usize;
    let z = [0.0_f32; BLOCK];
    let (mut ol, mut or) = (vec![0.0_f32; total], vec![0.0_f32; total]);
    let mut pos = 0;
    while pos < total {
        let n = BLOCK.min(total - pos);
        let t = pos as f32 / total as f32;
        let dens = 10.0 + 32.0 * t; // 10 -> 42 Hz
        let gms = 140.0 - 105.0 * t; // 140 -> 35 ms
        g.set_parameter(0, gms);
        g.set_parameter(1, dens);
        g.process_planar(
            [&z[..n], &z[..n]],
            [&mut ol[pos..pos + n], &mut or[pos..pos + n]],
        );
        let trim = 0.55 / (dens / 16.0).sqrt().max(1.0);
        for i in 0..n {
            ol[pos + i] *= trim;
            or[pos + i] *= trim;
        }
        pos += n;
    }

    let pk = peak_rms(&ol).0.max(peak_rms(&or).0);
    let rms_early = stereo_rms(&ol[6_000..18_000], &or[6_000..18_000]);
    let rms_late = stereo_rms(&ol[34_000..46_000], &or[34_000..46_000]);
    assert!(rms_early > 0.02 && rms_late > 0.02);
    assert!(pk < 0.95, "headroom exceeded: pk={pk:.4}");
    let h = fnv1a_stereo(&ol, &or);
    println!(
        "P234 T3_ramp early_rms={rms_early:.4} late_rms={rms_late:.4} pk={pk:.4} h=0x{h:016x}"
    );
}

#[test]
fn p235_t4_pitch_harmony_cadence_a7_to_dm() {
    let (bl, br) = make_bow_source(SR, 50, 36_000); // D3 root
    let src = pack_source(SR, &bl, &br);

    let make_voice = |pitch_st: f32| {
        let mut gp = GRAN_DEFAULTS;
        gp[0] = 110.0;
        gp[1] = 16.0;
        gp[2] = 0.40;
        gp[3] = pitch_st;
        gp[4] = 0.06;
        gp[5] = 1.0;
        gp[8] = 1.0;
        Granulator::new_source_only(SR, gp, src.clone())
            .unwrap()
            .with_behavior(GranulatorBehavior::default())
    };

    let mut v_root = make_voice(0.0);
    let mut v_upper = make_voice(7.0); // A (5th) -> lifts to +11 (C#) on A7 -> resolves +12 (D)

    let total = 54_000usize;
    let rel_start = 42_000usize;
    let rest_start = 45_840usize;
    let z = [0.0_f32; BLOCK];
    let (mut ol, mut or) = (vec![0.0_f32; total], vec![0.0_f32; total]);
    let (mut l1, mut r1, mut l2, mut r2) = (
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
    );
    let mut pos = 0;
    while pos < total {
        let n = BLOCK.min(total - pos);
        if pos < 20_000 {
            v_root.set_parameter(3, 7.0); // A7 dominant tension
            v_upper.set_parameter(3, 11.0); // leading tone C#
        } else {
            v_root.set_parameter(3, 0.0); // Dm resolution
            v_upper.set_parameter(3, 12.0); // D octave
        }
        v_root.process_planar([&z[..n], &z[..n]], [&mut l1[..n], &mut r1[..n]]);
        v_upper.process_planar([&z[..n], &z[..n]], [&mut l2[..n], &mut r2[..n]]);
        for i in 0..n {
            let k = pos + i;
            let env = if k < rel_start {
                1.0
            } else if k < rest_start {
                let r = (k - rel_start) as f32 / (rest_start - rel_start) as f32;
                0.5 * (1.0 + (std::f32::consts::PI * r).cos())
            } else {
                0.0
            };
            ol[k] = 0.42 * (l1[i] + l2[i]) * env;
            or[k] = 0.42 * (r1[i] + r2[i]) * env;
        }
        pos += n;
    }

    let tension_rms = stereo_rms(&ol[6_000..19_000], &or[6_000..19_000]);
    let resolve_rms = stereo_rms(&ol[24_000..40_000], &or[24_000..40_000]);
    let rest_pk = peak_rms(&ol[rest_start..])
        .0
        .max(peak_rms(&or[rest_start..]).0);
    assert!(tension_rms > 0.04 && resolve_rms > 0.04);
    assert_eq!(rest_pk, 0.0);
    let h = fnv1a_stereo(&ol, &or);
    println!(
        "P235 T4_harmony A7_rms={tension_rms:.4} Dm_rms={resolve_rms:.4} rest=0.0e0 h=0x{h:016x}"
    );
}

#[test]
fn p236_rhythm_108bpm_grid_lock_44k1_and_48k() {
    // Verify pre-compensated beat-1 onset lock at both 44.1 kHz and 48 kHz for 108 BPM (beat = 60/108 s)
    let mut hashes = Vec::new();
    for &sr in &[44_100.0_f32, 48_000.0] {
        let (bl, br) = make_bow_source(sr, 50, (sr * 0.5) as usize);
        let src = pack_source(sr, &bl, &br);
        let dens = 24.0_f32;
        let pre_roll = (sr / dens) as usize;
        let beat_frames = ((sr as f64 * 60.0 / 108.0).round()) as usize;

        let mut gp = GRAN_DEFAULTS;
        gp[0] = 55.0;
        gp[1] = dens;
        gp[2] = 0.35;
        gp[5] = 1.0;
        gp[8] = 1.0;
        let mut g = Granulator::new_source_only(sr, gp, src)
            .unwrap()
            .with_behavior(GranulatorBehavior::default());

        // Trigger at `beat_frames - pre_roll` so first nonzero lands EXACTLY at `beat_frames`!
        let total = beat_frames * 2;
        let (mut ol, mut or) = (vec![0.0_f32; total], vec![0.0_f32; total]);
        let start = beat_frames - pre_roll;
        let z = [0.0_f32; BLOCK];
        let mut pos = start;
        while pos < total {
            let n = BLOCK.min(total - pos);
            g.process_planar(
                [&z[..n], &z[..n]],
                [&mut ol[pos..pos + n], &mut or[pos..pos + n]],
            );
            pos += n;
        }
        let first_nz = (0..total).find(|&i| ol[i] != 0.0 || or[i] != 0.0).unwrap();
        assert_eq!(
            first_nz, beat_frames,
            "sr={sr} pre-compensated beat lock missed: got {first_nz} expected {beat_frames}"
        );
        hashes.push((sr as u32, beat_frames, fnv1a_stereo(&ol, &or)));
    }
    println!(
        "P236 rhythm_108bpm lock44k1=(beat={},h=0x{:016x}) lock48k=(beat={},h=0x{:016x})",
        hashes[0].1, hashes[0].2, hashes[1].1, hashes[1].2
    );
}

#[test]
fn p237_transient_preservation_dry_vs_cloud_vs_blend() {
    let mut p = STR_DEFAULTS;
    p[0] = midi_to_hz(50);
    p[1] = 1.20;
    p[2] = 0.88;
    p[3] = 0.16;
    p[4] = 0.10;
    p[5] = 0.0;
    p[6] = 0.30;
    p[7] = 0.90;
    let mut ps = PluckedString::new(SR, p);
    ps.pluck(0.95);
    let total = 24_000usize;
    let (mut dl, mut dr) = (vec![0.0_f32; total], vec![0.0_f32; total]);
    ps.process_planar(None, None, [&mut dl, &mut dr]);
    let (dry_pk, dry_rms) = (peak_rms(&dl).0, peak_rms(&dl).1);
    let dry_crest = dry_pk / dry_rms.max(1e-9);

    let src = pack_source(SR, &dl[..9_600], &dr[..9_600]);
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 80.0;
    gp[1] = 28.0;
    gp[2] = 0.20;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut g = Granulator::new_source_only(SR, gp, src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let (mut cl, mut cr) = (vec![0.0_f32; total], vec![0.0_f32; total]);
    let z = [0.0_f32; BLOCK];
    let mut pos = 0;
    while pos < total {
        let n = BLOCK.min(total - pos);
        g.process_planar(
            [&z[..n], &z[..n]],
            [&mut cl[pos..pos + n], &mut cr[pos..pos + n]],
        );
        pos += n;
    }
    let (cloud_pk, cloud_rms) = (peak_rms(&cl[3_000..]).0, peak_rms(&cl[3_000..]).1);
    let cloud_crest = cloud_pk / cloud_rms.max(1e-9);

    // Parallel blend: 0.75 dry pluck + 0.45 wet cloud preserves onset peak AND boosts late sustain
    let bl: Vec<f32> = dl
        .iter()
        .zip(cl.iter())
        .map(|(&a, &b)| 0.75 * a + 0.45 * b)
        .collect();
    let br: Vec<f32> = dr
        .iter()
        .zip(cr.iter())
        .map(|(&a, &b)| 0.75 * a + 0.45 * b)
        .collect();
    let attack_pk_dry = peak_rms(&dl[..1_200]).0;
    let attack_pk_blend = peak_rms(&bl[..1_200]).0;
    let tail_rms_dry = stereo_rms(&dl[14_000..], &dr[14_000..]);
    let tail_rms_blend = stereo_rms(&bl[14_000..], &br[14_000..]);
    assert!(dry_crest > 3.5 && dry_crest > cloud_crest);
    assert!((attack_pk_blend / (0.75 * attack_pk_dry) - 1.0).abs() < 0.05);
    assert!(tail_rms_blend > tail_rms_dry * 1.15);

    let h = fnv1a_stereo(&bl, &br);
    println!(
        "P237 transients dry_crest={dry_crest:.2} cloud_crest={cloud_crest:.2} tail_boost={:.2}x h=0x{h:016x}",
        tail_rms_blend / tail_rms_dry
    );
}
