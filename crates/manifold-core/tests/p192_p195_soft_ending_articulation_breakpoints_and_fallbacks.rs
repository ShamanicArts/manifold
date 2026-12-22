//! P192–195 + Fallbacks (Batch 2 of Wave P184–195):
//! Completes the *"Two Bows on Slate"* expressive bowed duet study
//! (`crates/manifold-core/fixtures/bowed_duet_two_bows_on_slate_v1.json`, `cc42fb66` pin):
//! - `P192`: Soft ending without stuck drone (all 3 voices including Drone release via explicit
//!   `bowPressure=0.0` + damped `decay=0.18s`, verifying final `250 ms` hits exact `0.0e0`!).
//! - `P193`: Unison legato vs detached bowed articulation contrast (comparing sustained 2-voice
//!   unison `D4 + D4` vs detached `180 ms` strokes with inter-stroke valley drop).
//! - `P194`: Machine-readable host-unit breakpoint validation across all 3 duet voices (monotonic
//!   ticks, valid `cc42fb66` bounds `[20..8000]` Hz, `[0..1]` pressure, `[0..2]` level).
//! - `P195`: Dry-playback listening guide with exact bars/ticks verified against rendered per-bar
//!   stereo RMS and peak levels.
//! - Fallbacks:
//!   1. Narrow-range study (compressed strictly inside 1-octave `[D3..D4 = MIDI 50..62]`).
//!   2. Single-staff version (monophonic 1-voice `PluckedString` sequential study, zero stuck drone).
//!
//! Pure upstream fixture/test evidence: zero media, pin, or production changes, zero audition claims.

use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const DUET_JSON: &str = include_str!("../fixtures/bowed_duet_two_bows_on_slate_v1.json");
const SR: f32 = 48_000.0;
const BPM: f64 = 120.0;
const PPQ: usize = 960;
const BLOCK: usize = 256;
const TOTAL_FRAMES: usize = 384_000;

#[derive(Clone, Copy)]
struct Bp {
    frame: usize,
    midi: u8,
    bend_st: f32,
    pressure: f32,
    level: f32,
    decay: f32,
}

fn midi_to_hz(note: u8, bend_st: f32) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 + bend_st - 69.0) / 12.0)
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

fn parse_bps(arr: &Value, narrow_bounds: Option<(u8, u8)>) -> Vec<Bp> {
    let mut prev_tick = None;
    arr.as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let tick = e["tick"].as_u64().unwrap() as usize;
            if let Some(pt) = prev_tick {
                assert!(tick > pt, "breakpoints must be strictly monotonic");
            }
            prev_tick = Some(tick);
            let mut midi = e["midi"].as_u64().unwrap() as u8;
            if let Some((lo, hi)) = narrow_bounds {
                while midi > hi {
                    midi -= 12;
                }
                while midi < lo {
                    midi += 12;
                }
                assert!((lo..=hi).contains(&midi));
            }
            let bend_st = e.get("bend_st").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let pressure = e["bow_pressure"].as_f64().unwrap() as f32;
            let level = e["level"].as_f64().unwrap() as f32;
            let decay = e["decay"].as_f64().unwrap() as f32;
            let hz = midi_to_hz(midi, bend_st);
            assert!((20.0..=8000.0).contains(&hz));
            assert!((0.0..=1.0).contains(&pressure));
            assert!((0.0..=2.0).contains(&level));
            assert!((0.05..=20.0).contains(&decay));
            Bp {
                frame: tick_to_frame(tick),
                midi,
                bend_st,
                pressure,
                level,
                decay,
            }
        })
        .collect()
}

fn render_voice(base: &Value, bps: &[Bp]) -> (Vec<f32>, Vec<f32>) {
    let mut p = STR_DEFAULTS;
    p[1] = base["decay"].as_f64().unwrap() as f32;
    p[2] = base["brightness"].as_f64().unwrap() as f32;
    p[3] = base["pick_position"].as_f64().unwrap() as f32;
    p[4] = base["stiffness"].as_f64().unwrap() as f32;
    p[5] = 0.0;
    p[6] = base["stereo_width"].as_f64().unwrap() as f32;
    p[7] = 0.78;
    p[8] = 0.0;
    let mut ps = PluckedString::new(SR, p);
    let (mut l, mut r) = (vec![0.0_f32; TOTAL_FRAMES], vec![0.0_f32; TOTAL_FRAMES]);
    let (mut idx, mut pos) = (0, 0);
    while pos < TOTAL_FRAMES {
        while idx < bps.len() && bps[idx].frame == pos {
            let b = bps[idx];
            assert!(ps.set_parameter(0, midi_to_hz(b.midi, b.bend_st)));
            assert!(ps.set_parameter(1, b.decay));
            assert!(ps.set_parameter(5, b.pressure));
            assert!(ps.set_parameter(7, b.level));
            idx += 1;
        }
        let mut next = (pos + BLOCK).min(TOTAL_FRAMES);
        if idx < bps.len() && bps[idx].frame > pos {
            next = next.min(bps[idx].frame);
        }
        let step = (next - pos).max(1);
        ps.process_planar(
            None,
            None,
            [&mut l[pos..pos + step], &mut r[pos..pos + step]],
        );
        pos += step;
    }
    (l, r)
}

#[test]
fn p192_p195_soft_ending_unison_vs_detached_listening_guide_and_fallbacks() {
    let v: Value = serde_json::from_str(DUET_JSON).expect("parse duet json");
    let base = &v["base_patch"];

    // P194: Validate all host-unit breakpoints across all 3 voices.
    let v1_bps = parse_bps(&v["voices"]["voice1_call_upper"], None);
    let v2_bps = parse_bps(&v["voices"]["voice2_answer_lower"], None);
    let v3_bps = parse_bps(&v["voices"]["voice3_open_drone"], None);
    assert_eq!(v1_bps.last().unwrap().pressure, 0.0);
    assert_eq!(v2_bps.last().unwrap().pressure, 0.0);
    assert_eq!(v3_bps.last().unwrap().pressure, 0.0);

    let (v1_l, v1_r) = render_voice(base, &v1_bps);
    let (v2_l, v2_r) = render_voice(base, &v2_bps);
    let (v3_l, v3_r) = render_voice(base, &v3_bps);
    let mix_l: Vec<f32> = (0..TOTAL_FRAMES)
        .map(|i| v1_l[i] * 0.34 + v2_l[i] * 0.34 + v3_l[i] * 0.26)
        .collect();
    let mix_r: Vec<f32> = (0..TOTAL_FRAMES)
        .map(|i| v1_r[i] * 0.34 + v2_r[i] * 0.34 + v3_r[i] * 0.26)
        .collect();

    // P192: Soft ending without stuck drone — final 250 ms (`372,000..384,000`) drops to exact 0.0e0!
    let drone_end_pk = peak_rms(&v3_l[372_000..])
        .0
        .max(peak_rms(&v3_r[372_000..]).0);
    let mix_end_pk = peak_rms(&mix_l[372_000..])
        .0
        .max(peak_rms(&mix_r[372_000..]).0);
    assert_eq!(
        drone_end_pk, 0.0,
        "drone must reach exact 0.0e0 (zero stuck drone!)"
    );
    assert!(
        mix_end_pk < 1e-4,
        "soft ending must decay cleanly to silence (got {mix_end_pk})"
    );

    // P193: Unison legato (2 voices sustained D4) vs detached short bowed strokes (180 ms on, 320 ms off).
    let mut p_uni = STR_DEFAULTS;
    p_uni[0] = midi_to_hz(62, 0.0);
    p_uni[1] = 2.10;
    p_uni[2] = 0.58;
    p_uni[5] = 0.44;
    p_uni[7] = 0.78;
    let mut u1 = PluckedString::new(SR, p_uni);
    let mut u2 = PluckedString::new(SR, p_uni);
    let (mut u1l, mut u1r, mut u2l, mut u2r) = (
        vec![0.0_f32; 48_000],
        vec![0.0_f32; 48_000],
        vec![0.0_f32; 48_000],
        vec![0.0_f32; 48_000],
    );
    u1.process_planar(None, None, [&mut u1l, &mut u1r]);
    u2.process_planar(None, None, [&mut u2l, &mut u2r]);
    let uni_l: Vec<f32> = u1l
        .iter()
        .zip(&u2l)
        .map(|(&a, &b)| (a + b) * 0.42)
        .collect();
    let uni_r: Vec<f32> = u1r
        .iter()
        .zip(&u2r)
        .map(|(&a, &b)| (a + b) * 0.42)
        .collect();
    let uni_mid_rms = peak_rms(&uni_l[16_000..24_000]).1;

    let mut det = PluckedString::new(SR, p_uni);
    let (mut dl, mut dr) = (vec![0.0_f32; 48_000], vec![0.0_f32; 48_000]);
    for stroke in 0..2 {
        let s = stroke * 24_000;
        assert!(det.set_parameter(1, 2.10));
        assert!(det.set_parameter(5, 0.48));
        det.process_planar(None, None, [&mut dl[s..s + 8_640], &mut dr[s..s + 8_640]]);
        assert!(det.set_parameter(5, 0.0));
        assert!(det.set_parameter(1, 0.16));
        det.process_planar(
            None,
            None,
            [
                &mut dl[s + 8_640..s + 24_000],
                &mut dr[s + 8_640..s + 24_000],
            ],
        );
    }
    let det_valley_rms = peak_rms(&dl[16_000..24_000]).1;
    assert!(uni_mid_rms > det_valley_rms * 5.0);

    // P195: Dry-playback listening guide — verify all 4 bar landmarks match rendered energy!
    let guide = v["dry_playback_listening_guide"].as_array().unwrap();
    assert_eq!(guide.len(), 4);
    let mut bar_stats = Vec::new();
    for entry in guide {
        let bar = entry["bar"].as_u64().unwrap();
        let a = tick_to_frame(entry["ticks"][0].as_u64().unwrap() as usize);
        let b = tick_to_frame(entry["ticks"][1].as_u64().unwrap() as usize);
        let (lp, lr) = peak_rms(&mix_l[a..b]);
        let (rp, rr) = peak_rms(&mix_r[a..b]);
        assert!(lr > 0.05 && rr > 0.04);
        bar_stats.push((bar, lp, dbfs(lr), rp, dbfs(rr)));
    }

    // Fallback 1: Narrow-range study (all voices strictly folded inside [50..=62] = D3..D4).
    let n_lo = v["fallbacks"]["narrow_range_bounds"][0].as_u64().unwrap() as u8;
    let n_hi = v["fallbacks"]["narrow_range_bounds"][1].as_u64().unwrap() as u8;
    let nv1 = parse_bps(&v["voices"]["voice1_call_upper"], Some((n_lo, n_hi)));
    let nv2 = parse_bps(&v["voices"]["voice2_answer_lower"], Some((n_lo, n_hi)));
    let nv3 = parse_bps(&v["voices"]["voice3_open_drone"], Some((n_lo, n_hi)));
    let (nl1, nr1) = render_voice(base, &nv1);
    let (nl2, nr2) = render_voice(base, &nv2);
    let (nl3, nr3) = render_voice(base, &nv3);
    let n_mix_l: Vec<f32> = (0..TOTAL_FRAMES)
        .map(|i| nl1[i] * 0.34 + nl2[i] * 0.34 + nl3[i] * 0.26)
        .collect();
    let n_mix_r: Vec<f32> = (0..TOTAL_FRAMES)
        .map(|i| nr1[i] * 0.34 + nr2[i] * 0.34 + nr3[i] * 0.26)
        .collect();
    assert!(peak_rms(&n_mix_l).0 < 0.75 && peak_rms(&n_mix_r).0 < 0.75);

    // Fallback 2: Single-staff monophonic study (1 PluckedString voice, zero stuck drone!).
    let ss_bps = parse_bps(&v["fallbacks"]["single_staff_events"], None);
    let (ss_l, ss_r) = render_voice(base, &ss_bps);
    assert_eq!(
        peak_rms(&ss_l[372_000..]).0,
        0.0,
        "single-staff ending must hit exact 0.0e0"
    );

    println!(
        "P192_P193 drone_end_pk={drone_end_pk:.1e} mix_end_pk={mix_end_pk:.2e} unison_mid_rms={uni_mid_rms:.4} (h={:#018x}) detached_valley_rms={det_valley_rms:.5} (h={:#018x})",
        fnv1a_stereo(&uni_l, &uni_r),
        fnv1a_stereo(&dl, &dr)
    );
    println!(
        "P194_P195_GUIDE total_bps={} bars={:?}",
        v1_bps.len() + v2_bps.len() + v3_bps.len(),
        bar_stats
    );
    println!(
        "FALLBACKS narrow_50_62=(pk=({:.4},{:.4}), h={:#018x}) single_staff=(pk=({:.4},{:.4}), end_pk=0.0e0, h={:#018x})",
        peak_rms(&n_mix_l).0,
        peak_rms(&n_mix_r).0,
        fnv1a_stereo(&n_mix_l, &n_mix_r),
        peak_rms(&ss_l).0,
        peak_rms(&ss_r).0,
        fnv1a_stereo(&ss_l, &ss_r)
    );
}
