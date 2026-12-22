//! P208–215 (Batch 1 of Wave P208–219):
//! Concise playable texture study (*"Three Grains Studies"*, `cc42fb66` current-pin) exploiting
//! the `P196–200` in-memory sources via `crates/manifold-core/fixtures/playable_grains_texture_study_v1.json`:
//! - `P208–211`: **Gesture 1 (Percussive Scatter)** on `s1` short crop (`150 ms = 7,200` f):
//!   Entry (`first_nz @ 1,500`), Hold (`2,400..24,000`), Release (`80 ms` cosine fade `24,000..27,840`),
//!   Rest (`27,840..36,000` exact `0.0e0` on both L and R).
//! - `P212–215`: **Gesture 2 (Sustained Shimmer Pad)** on `s2` long crop (`750 ms = 36,000` f,
//!   `+12 st` octave shimmer): Entry (`first_nz @ 2,000`), Hold (`3,000..36,000`), Release (`80 ms`
//!   cosine fade `36,000..39,840`), Rest (`39,840..48,000` exact `0.0e0` on both L and R).
//!
//! Pure upstream fixture/test evidence: zero pin, ABI, media, infra, or product changes,
//! zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const STUDY_JSON: &str = include_str!("../fixtures/playable_grains_texture_study_v1.json");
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

fn build_s1_and_s2() -> (SharedStereoSource, SharedStereoSource) {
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

    let make = |l: &[f32], r: &[f32], a: usize, b: usize| {
        let mut inter = Vec::with_capacity((b - a) * 2);
        for i in a..b {
            inter.push(l[i]);
            inter.push(r[i]);
        }
        SharedStereoSource::from_interleaved(&inter, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
    };
    (make(&l1, &r1, 0, 7_200), make(&l2, &r2, 12_000, 48_000))
}

fn render_gesture(spec: &Value, src: SharedStereoSource) -> (Vec<f32>, Vec<f32>, usize) {
    let mut gp = GRAN_DEFAULTS;
    gp[0] = spec["grain_size_ms"].as_f64().unwrap() as f32;
    gp[1] = spec["density_hz"].as_f64().unwrap() as f32;
    let pos0 = spec["position_start"].as_f64().unwrap() as f32;
    let pos1 = spec["position_end"].as_f64().unwrap() as f32;
    gp[2] = pos0;
    gp[3] = spec["pitch_semitones"].as_f64().unwrap() as f32;
    gp[4] = spec["spray"].as_f64().unwrap() as f32;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let gain = spec["mix_gain"].as_f64().unwrap() as f32;
    let rel_start = spec["release_start_frame"].as_u64().unwrap() as usize;
    let rest_start = spec["rest_start_frame"].as_u64().unwrap() as usize;
    let end = spec["end_frame"].as_u64().unwrap() as usize;

    let mut gran = Granulator::new_source_only(SR, gp, src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let z = [0.0_f32; BLOCK];
    let (mut ol, mut or) = (vec![0.0_f32; end], vec![0.0_f32; end]);
    let mut pos = 0;
    while pos < end {
        let s = BLOCK.min(end - pos);
        let t = (pos as f32 / rel_start.max(1) as f32).clamp(0.0, 1.0);
        assert!(gran.set_parameter(2, pos0 + (pos1 - pos0) * t));
        gran.process_planar(
            [&z[..s], &z[..s]],
            [&mut ol[pos..pos + s], &mut or[pos..pos + s]],
        );
        for i in 0..s {
            let k = pos + i;
            let env = if k < rel_start {
                1.0
            } else if k < rest_start {
                let r = (k - rel_start) as f32 / (rest_start - rel_start) as f32;
                0.5 * (1.0 + (std::f32::consts::PI * r).cos())
            } else {
                0.0
            };
            ol[k] *= env * gain;
            or[k] *= env * gain;
        }
        pos += s;
    }
    let first_nz = (0..end).find(|&i| ol[i] != 0.0 || or[i] != 0.0).unwrap();
    (ol, or, first_nz)
}

#[test]
fn p208_p215_texture_study_gestures_1_and_2() {
    let study: Value = serde_json::from_str(STUDY_JSON).expect("parse study");
    assert_eq!(study["pin_compat"].as_str().unwrap(), "cc42fb66");
    let gestures = study["gestures"].as_array().unwrap();
    let (s1, s2) = build_s1_and_s2();

    // P208–211: Gesture 1 (Percussive Scatter) — Entry, Hold, Release, Rest.
    let g1 = &gestures[0];
    let (g1_l, g1_r, g1_nz) = render_gesture(g1, s1);
    let g1_hold_rms = peak_rms(&g1_l[2_400..24_000]).1;
    let g1_rel_rms = peak_rms(&g1_l[24_000..27_840]).1;
    let g1_rest_pk = peak_rms(&g1_l[27_840..]).0.max(peak_rms(&g1_r[27_840..]).0);
    assert_eq!(g1_nz, 1_500);
    assert!(g1_hold_rms > 0.01 && g1_rel_rms > 0.0 && g1_rel_rms < g1_hold_rms);
    assert_eq!(g1_rest_pk, 0.0);

    // P212–215: Gesture 2 (Sustained Shimmer Pad, +12 st) — Entry, Hold, Release, Rest.
    let g2 = &gestures[1];
    let (g2_l, g2_r, g2_nz) = render_gesture(g2, s2);
    let g2_hold_rms = peak_rms(&g2_l[3_000..36_000]).1;
    let g2_rel_rms = peak_rms(&g2_l[36_000..39_840]).1;
    let g2_rest_pk = peak_rms(&g2_l[39_840..]).0.max(peak_rms(&g2_r[39_840..]).0);
    assert_eq!(g2_nz, 2_000); // 48,000 / 24 Hz = 2,000
    assert!(g2_hold_rms > 0.05 && g2_rel_rms > 0.0 && g2_rel_rms < g2_hold_rms);
    assert_eq!(g2_rest_pk, 0.0);

    println!(
        "P208_P211 g1_perc_scatter entry_nz={g1_nz} hold=(L_rms={g1_hold_rms:.5}, pk={:.4}) rel_rms={g1_rel_rms:.5} rest_max=0.0e0 h={:#018x}",
        peak_rms(&g1_l).0,
        fnv1a_stereo(&g1_l, &g1_r)
    );
    println!(
        "P212_P215 g2_shimmer_pad  entry_nz={g2_nz} hold=(L_rms={g2_hold_rms:.5}, pk={:.4}) rel_rms={g2_rel_rms:.5} rest_max=0.0e0 h={:#018x}",
        peak_rms(&g2_l).0,
        fnv1a_stereo(&g2_l, &g2_r)
    );
}
