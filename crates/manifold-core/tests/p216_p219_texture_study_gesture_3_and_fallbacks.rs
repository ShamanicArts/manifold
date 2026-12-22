//! P216–219 + Fallbacks (Batch 2 of Wave P208–219):
//! Completes the *"Three Grains Studies"* playable texture study
//! (`crates/manifold-core/fixtures/playable_grains_texture_study_v1.json`, `cc42fb66` current-pin):
//! - `P216–219`: **Gesture 3 (Asymmetric Stereo Drift)** on `s3` asymmetric phrase crop (half 1
//!   L-biased Pluck, half 2 R-biased Bow) sweeping `position` `0.12 -> 0.86` purely inside
//!   `Granulator` (zero host panner!): Entry (`first_nz @ 1,714` at `28 Hz`), Hold (verified
//!   early L-biased -> late R-biased drift), Release (`80 ms` cosine fade `48,000..51,840`),
//!   Rest (`51,840..60,000` exact `0.0e0` on both L and R), plus full 3-gesture study sequence!
//! - Fallbacks:
//!   1. **Two-finger reduction:** Gestures 1 & 2 concatenated on 2 playable pads (`84,000` f).
//!   2. **Sparse single-source variant:** Single shared `s2` long crop driving all 3 gestures
//!      via 5-control parameter changes only (`density 16/24/12 Hz`, `pitch 0/+12/-12 st`, zero
//!      source swapping, 100% single-source `cc42fb66`!).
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

fn build_all_sources() -> (SharedStereoSource, SharedStereoSource, SharedStereoSource) {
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

    // Asymmetric s3: first half L-biased (s2 bowed with L=1.0, R=0.25), second half R-biased (L=0.25, R=1.0)
    // so sweeping `position` 0.12 -> 0.86 drifts cleanly Left -> Right with balanced energy!
    let mut s3_l = vec![0.0_f32; 48_000];
    let mut s3_r = vec![0.0_f32; 48_000];
    for i in 0..24_000 {
        s3_l[i] = l2[12_000 + i] * 1.0;
        s3_r[i] = r2[12_000 + i] * 0.25;
        s3_l[24_000 + i] = l2[12_000 + i] * 0.25;
        s3_r[24_000 + i] = r2[12_000 + i] * 1.0;
    }
    (
        make(&l1, &r1, 0, 7_200),
        make(&l2, &r2, 12_000, 48_000),
        make(&s3_l, &s3_r, 4_800, 43_200),
    )
}

struct GestureCfg {
    grain_ms: f32,
    density: f32,
    pos0: f32,
    pos1: f32,
    pitch: f32,
    spray: f32,
    gain: f32,
    rel_start: usize,
    rest_start: usize,
    end: usize,
}

fn render_gesture(src: SharedStereoSource, cfg: &GestureCfg) -> (Vec<f32>, Vec<f32>, usize) {
    let mut gp = GRAN_DEFAULTS;
    gp[0] = cfg.grain_ms;
    gp[1] = cfg.density;
    gp[2] = cfg.pos0;
    gp[3] = cfg.pitch;
    gp[4] = cfg.spray;
    gp[5] = 1.0;
    gp[8] = 1.0;

    let mut gran = Granulator::new_source_only(SR, gp, src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let z = [0.0_f32; BLOCK];
    let (mut ol, mut or) = (vec![0.0_f32; cfg.end], vec![0.0_f32; cfg.end]);
    let mut pos = 0;
    while pos < cfg.end {
        let s = BLOCK.min(cfg.end - pos);
        let t = (pos as f32 / cfg.rel_start.max(1) as f32).clamp(0.0, 1.0);
        assert!(gran.set_parameter(2, cfg.pos0 + (cfg.pos1 - cfg.pos0) * t));
        gran.process_planar(
            [&z[..s], &z[..s]],
            [&mut ol[pos..pos + s], &mut or[pos..pos + s]],
        );
        for i in 0..s {
            let k = pos + i;
            let env = if k < cfg.rel_start {
                1.0
            } else if k < cfg.rest_start {
                let r = (k - cfg.rel_start) as f32 / (cfg.rest_start - cfg.rel_start) as f32;
                0.5 * (1.0 + (std::f32::consts::PI * r).cos())
            } else {
                0.0
            };
            ol[k] *= env * cfg.gain;
            or[k] *= env * cfg.gain;
        }
        pos += s;
    }
    let first_nz = (0..cfg.end)
        .find(|&i| ol[i] != 0.0 || or[i] != 0.0)
        .unwrap();
    (ol, or, first_nz)
}

#[test]
fn p216_p219_gesture_3_stereo_drift_full_study_and_fallbacks() {
    let study: Value = serde_json::from_str(STUDY_JSON).expect("parse study");
    let gestures = study["gestures"].as_array().unwrap();
    let (s1, s2, s3) = build_all_sources();

    let run_spec = |spec: &Value, src: SharedStereoSource| {
        render_gesture(
            src,
            &GestureCfg {
                grain_ms: spec["grain_size_ms"].as_f64().unwrap() as f32,
                density: spec["density_hz"].as_f64().unwrap() as f32,
                pos0: spec["position_start"].as_f64().unwrap() as f32,
                pos1: spec["position_end"].as_f64().unwrap() as f32,
                pitch: spec["pitch_semitones"].as_f64().unwrap() as f32,
                spray: spec["spray"].as_f64().unwrap() as f32,
                gain: spec["mix_gain"].as_f64().unwrap() as f32,
                rel_start: spec["release_start_frame"].as_u64().unwrap() as usize,
                rest_start: spec["rest_start_frame"].as_u64().unwrap() as usize,
                end: spec["end_frame"].as_u64().unwrap() as usize,
            },
        )
    };

    let (g1_l, g1_r, _) = run_spec(&gestures[0], s1);
    let (g2_l, g2_r, _) = run_spec(&gestures[1], s2.clone());
    let (g3_l, g3_r, g3_nz) = run_spec(&gestures[2], s3);

    // P216–219: Gesture 3 Entry (`48,000 / 28 = 1,714`), Hold (early L-biased -> late R-biased),
    // Release (`48k..51.84k`), Rest (`51.84k..60k` exact 0.0e0)!
    assert_eq!(g3_nz, (48_000.0_f32 / 28.0) as usize); // 1,714
    let g3_early_lr = peak_rms(&g3_l[4_000..18_000]).1 / peak_rms(&g3_r[4_000..18_000]).1;
    let g3_late_rl = peak_rms(&g3_r[32_000..46_000]).1 / peak_rms(&g3_l[32_000..46_000]).1;
    let g3_rest_pk = peak_rms(&g3_l[51_840..]).0.max(peak_rms(&g3_r[51_840..]).0);
    assert!(
        g3_early_lr > 2.5 && g3_late_rl > 2.0,
        "G3 must drift Left ({g3_early_lr:.2}x) -> Right ({g3_late_rl:.2}x)"
    );
    assert_eq!(g3_rest_pk, 0.0);

    // Full 3-gesture study sequence (`36k + 48k + 60k = 144,000` frames = 3.0 s).
    let mut full_l = Vec::with_capacity(144_000);
    let mut full_r = Vec::with_capacity(144_000);
    for (l, r) in [(&g1_l, &g1_r), (&g2_l, &g2_r), (&g3_l, &g3_r)] {
        full_l.extend_from_slice(l);
        full_r.extend_from_slice(r);
    }
    assert_eq!(full_l.len(), 144_000);
    assert!(peak_rms(&full_l).0 < 0.75 && peak_rms(&full_r).0 < 0.75);

    // Fallback 1: Two-finger reduction (Gestures 1 + 2 = `84,000` frames).
    let mut tf_l = Vec::with_capacity(84_000);
    let mut tf_r = Vec::with_capacity(84_000);
    tf_l.extend_from_slice(&g1_l);
    tf_l.extend_from_slice(&g2_l);
    tf_r.extend_from_slice(&g1_r);
    tf_r.extend_from_slice(&g2_r);
    assert_eq!(tf_l.len(), 84_000);

    // Fallback 2: Sparse single-source variant (shared `s2` driving all 3 gestures via 5-control changes only).
    let sparse_ctrls = study["fallbacks"]["sparse_single_source_variant"]["gesture_controls"]
        .as_array()
        .unwrap();
    let mut sp_l = Vec::with_capacity(108_000);
    let mut sp_r = Vec::with_capacity(108_000);
    for ctrl in sparse_ctrls {
        let (l, r, _) = render_gesture(
            s2.clone(),
            &GestureCfg {
                grain_ms: ctrl["grain_size_ms"].as_f64().unwrap() as f32,
                density: ctrl["density_hz"].as_f64().unwrap() as f32,
                pos0: 0.25,
                pos1: 0.55,
                pitch: ctrl["pitch_semitones"].as_f64().unwrap() as f32,
                spray: ctrl["spray"].as_f64().unwrap() as f32,
                gain: 0.48,
                rel_start: 24_000,
                rest_start: 27_840,
                end: 36_000,
            },
        );
        assert_eq!(peak_rms(&l[27_840..]).0, 0.0);
        sp_l.extend_from_slice(&l);
        sp_r.extend_from_slice(&r);
    }
    assert!(peak_rms(&sp_l).0 < 0.75 && peak_rms(&sp_r).0 < 0.75);

    println!(
        "P216_P219 g3_drift=(entry_nz={g3_nz}, early_LR={g3_early_lr:.2}x, late_RL={g3_late_rl:.2}x, rest_max=0.0e0, h={:#018x}) full_study=(frames={}, pk=({:.4},{:.4}), h={:#018x})",
        fnv1a_stereo(&g3_l, &g3_r),
        full_l.len(),
        peak_rms(&full_l).0,
        peak_rms(&full_r).0,
        fnv1a_stereo(&full_l, &full_r)
    );
    println!(
        "FALLBACKS two_finger=(frames={}, pk=({:.4},{:.4}), h={:#018x}) sparse_single_src=(frames={}, pk=({:.4},{:.4}), h={:#018x})",
        tf_l.len(),
        peak_rms(&tf_l).0,
        peak_rms(&tf_r).0,
        fnv1a_stereo(&tf_l, &tf_r),
        sp_l.len(),
        peak_rms(&sp_l).0,
        peak_rms(&sp_r).0,
        fnv1a_stereo(&sp_l, &sp_r)
    );
}
