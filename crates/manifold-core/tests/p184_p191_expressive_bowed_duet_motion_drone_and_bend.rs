//! P184–191 (Batch 1 of Wave P184–195):
//! Expressive short bowed duet (*"Two Bows on Slate"*, 4 bars D Aeolian, `cc42fb66` current-pin)
//! loaded from `crates/manifold-core/fixtures/bowed_duet_two_bows_on_slate_v1.json`:
//! - `P184`: Bowed Call line (Voice 1, `A3 -> C4 -> D4 -> E4` across Bar 1).
//! - `P185`: Independent Bowed Answer (Voice 2 entering Bar 2 `tick 3840`, silent `0.0e0` Bar 1).
//! - `P186`: Contrary motion (`ticks [3840, 4800, 5760, 6240]`: Voice 1 climbs `D4->E4->F4->A4`
//!   while Voice 2 descends `A3->G3->F3->D3`).
//! - `P187`: Overlapping open-string `D3` drone (Voice 3 active continuously under Bars 1–2).
//! - `P188`: Staggered releases (`voice1 @ 6720`, `voice2 @ 7200`, `drone @ 7440`).
//! - `P189`: Controlled 4-step pressure rise (`0.16 -> 0.28 -> 0.42 -> 0.56` across Bar 3, strictly
//!   monotonic per-beat RMS).
//! - `P190`: Explicit pressure zero (`tick 11040`, damped `decay=0.18s`) into fresh Bar 4 phrase.
//! - `P191`: Expressive `-1.5 st` pitch variation at `tick 11520` resolving to exact `D5/D4` octave
//!   (`freq_ratio = 2.000000x` at `tick 12480`).
//!
//! Pure upstream fixture/test evidence: zero media, pin, or production changes, zero audition claims.

use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const DUET_JSON: &str = include_str!("../fixtures/bowed_duet_two_bows_on_slate_v1.json");
const SR: f32 = 48_000.0;
const BPM: f64 = 120.0;
const PPQ: usize = 960;
const BLOCK: usize = 256;
const TOTAL_FRAMES: usize = 384_000; // 4 bars = 8.0 s @ 120 BPM, 48 kHz

#[derive(Clone, Copy)]
struct Breakpoint {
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

fn parse_bps(arr: &Value) -> Vec<Breakpoint> {
    arr.as_array()
        .unwrap()
        .iter()
        .map(|e| Breakpoint {
            frame: tick_to_frame(e["tick"].as_u64().unwrap() as usize),
            midi: e["midi"].as_u64().unwrap() as u8,
            bend_st: e["bend_st"].as_f64().unwrap() as f32,
            pressure: e["bow_pressure"].as_f64().unwrap() as f32,
            level: e["level"].as_f64().unwrap() as f32,
            decay: e["decay"].as_f64().unwrap() as f32,
        })
        .collect()
}

fn render_voice(base: &Value, bps: &[Breakpoint]) -> (Vec<f32>, Vec<f32>) {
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
fn p184_p191_bowed_duet_call_answer_contrary_drone_staggered_swell_and_octave() {
    let v: Value = serde_json::from_str(DUET_JSON).expect("parse duet json");
    assert_eq!(
        v["schema"].as_str().unwrap(),
        "manifold.bowed_duet_study.v1"
    );
    let base = &v["base_patch"];
    let v1_bps = parse_bps(&v["voices"]["voice1_call_upper"]);
    let v2_bps = parse_bps(&v["voices"]["voice2_answer_lower"]);
    let v3_bps = parse_bps(&v["voices"]["voice3_open_drone"]);

    // P186: Verify contrary motion across ticks [3840, 4800, 5760, 6240]:
    // Voice 1 rises strictly while Voice 2 descends strictly!
    let cm_frames: Vec<usize> = v["contrary_motion_ticks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| tick_to_frame(t.as_u64().unwrap() as usize))
        .collect();
    let v1_cm: Vec<u8> = cm_frames
        .iter()
        .map(|&f| v1_bps.iter().find(|b| b.frame == f).unwrap().midi)
        .collect();
    let v2_cm: Vec<u8> = cm_frames
        .iter()
        .map(|&f| v2_bps.iter().find(|b| b.frame == f).unwrap().midi)
        .collect();
    for i in 1..cm_frames.len() {
        assert!(v1_cm[i] > v1_cm[i - 1], "V1 must ascend in contrary motion");
        assert!(
            v2_cm[i] < v2_cm[i - 1],
            "V2 must descend in contrary motion"
        );
    }

    let (v1_l, v1_r) = render_voice(base, &v1_bps);
    let (v2_l, v2_r) = render_voice(base, &v2_bps);
    let (v3_l, v3_r) = render_voice(base, &v3_bps);

    // P184–185: Independent Call (Bar 1 V1 active, V2 exact 0.0e0) & Answer (Bar 2 V2 active).
    assert!(peak_rms(&v1_l[..96_000]).1 > 0.15);
    assert_eq!(peak_rms(&v2_l[..96_000]).0, 0.0);
    assert_eq!(peak_rms(&v2_r[..96_000]).0, 0.0);
    assert!(peak_rms(&v2_l[96_000..192_000]).1 > 0.15);

    // P187: Open D3 drone overlaps Bars 1 & 2 continuously.
    let drone_bar1_rms = peak_rms(&v3_l[24_000..96_000]).1;
    let drone_bar2_rms = peak_rms(&v3_l[96_000..180_000]).1;
    assert!(drone_bar1_rms > 0.05 && drone_bar2_rms > 0.05);

    // P188: Staggered releases (`V1 @ 6720=168k`, `V2 @ 7200=180k`, `Drone @ 7440=186k`).
    // Immediately after V1 releases (`172k..178k`), V1 has dropped while V2 & Drone still sustain!
    let v1_after_rel = peak_rms(&v1_l[174_000..180_000]).1;
    let v2_still_on = peak_rms(&v2_l[174_000..180_000]).1;
    let v3_still_on = peak_rms(&v3_l[174_000..180_000]).1;
    assert!(v1_after_rel < 0.02 && v2_still_on > 0.20 && v3_still_on > 0.05);

    // P189: Controlled 4-step pressure rise on Bar 3 (`ticks 7680, 8640, 9600, 10560` -> frames 192k..276k).
    let swell_rms: Vec<f32> = [192_000usize, 216_000, 240_000, 264_000]
        .iter()
        .map(|&s| peak_rms(&v1_l[s + 2_000..s + 12_000]).1)
        .collect();
    for w in swell_rms.windows(2) {
        assert!(
            w[1] > w[0],
            "pressure rise must produce strictly rising RMS: {swell_rms:?}"
        );
    }

    // P190: Pressure zero at `tick 11040` (`frame 276,000`, damped `0.18s`) drops before fresh Bar 4 (`288,000`).
    let pre_fresh_rms = peak_rms(&v1_l[286_000..288_000]).1;
    let fresh_phrase_rms = peak_rms(&v1_l[294_000..312_000]).1;
    assert!(pre_fresh_rms < 0.02 && fresh_phrase_rms > 0.15);

    // P191: `-1.5 st` expressive bend at `tick 11520` resolving to exact `D5/D4` octave (`2.000x`) at `12480`!
    let v1_res = v1_bps
        .iter()
        .find(|b| b.frame == tick_to_frame(12_480))
        .unwrap();
    let v2_res = v2_bps
        .iter()
        .find(|b| b.frame == tick_to_frame(11_520))
        .unwrap();
    let oct_ratio =
        midi_to_hz(v1_res.midi, v1_res.bend_st) / midi_to_hz(v2_res.midi, v2_res.bend_st);
    assert!((oct_ratio - 2.0).abs() < 1e-5);

    // Combined conservative mix (`0.34, 0.34, 0.26`).
    let mix_l: Vec<f32> = (0..TOTAL_FRAMES)
        .map(|i| v1_l[i] * 0.34 + v2_l[i] * 0.34 + v3_l[i] * 0.26)
        .collect();
    let mix_r: Vec<f32> = (0..TOTAL_FRAMES)
        .map(|i| v1_r[i] * 0.34 + v2_r[i] * 0.34 + v3_r[i] * 0.26)
        .collect();
    assert!(peak_rms(&mix_l).0 < 0.75 && peak_rms(&mix_r).0 < 0.75);

    println!(
        "P184_P187 v1_h={:#018x} v2_h={:#018x} v3_drone_h={:#018x} contrary=(v1:{v1_cm:?}, v2:{v2_cm:?}) drone_rms=(b1={drone_bar1_rms:.4}, b2={drone_bar2_rms:.4})",
        fnv1a_stereo(&v1_l, &v1_r),
        fnv1a_stereo(&v2_l, &v2_r),
        fnv1a_stereo(&v3_l, &v3_r)
    );
    println!(
        "P188_P191 staggered=(v1_rel={v1_after_rel:.4}, v2_on={v2_still_on:.4}, drone_on={v3_still_on:.4}) swell_rms=[{:.4},{:.4},{:.4},{:.4}] pre_fresh={pre_fresh_rms:.5} fresh={fresh_phrase_rms:.4} octave_ratio={oct_ratio:.6}x mix_pk=({:.4},{:.4}) mix_h={:#018x}",
        swell_rms[0],
        swell_rms[1],
        swell_rms[2],
        swell_rms[3],
        peak_rms(&mix_l).0,
        peak_rms(&mix_r).0,
        fnv1a_stereo(&mix_l, &mix_r)
    );
}
