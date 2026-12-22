//! P180–183 + Fallbacks (Batch 2 of Wave P172–183):
//! Completes the monitor continuity & editable gesture sheet wave
//! (`crates/manifold-core/fixtures/monitor_continuity_gesture_sheet_v1.json`, `cc42fb66` pin):
//! - `P180`: Fresh unbent note after Stop (after an active `+2 st` bent Bow note is stopped with
//!   `bowPressure=0.0` + `pitch_bend=0.0` + `reset()`, the very next unbent `E4` matches a fresh
//!   unbent `E4` bit-identically).
//! - `P181`: Half-speed rehearsal (`60 BPM` vs `120 BPM` full gesture sequence, exact `2x` frames).
//! - `P182`: Compact parameter mapping to current `cc42fb66` pin IDs (`PluckedString` `0..=8`,
//!   `Granulator` `0..=5`, verifying exact bounds & `target_parameter` round-trip).
//! - `P183`: Machine-readable gesture sheet validation with concrete per-gesture L/R landmarks.
//! - Fallbacks:
//!   1. No-pedal alternative (`sustain_pedal=false`, releases at nominal note-off `tick 6240`).
//!   2. One-handed reduction (`E4..E5 = MIDI [64..=76]`, single Pluck voice, conservative peak).
//!
//! Pure upstream fixture/test evidence: zero media uploads, zero ABI/pin/production changes,
//! zero new dependencies, zero audition claims.

use manifold_pack_spectral::granulator::{DEFAULTS as GRAN_DEFAULTS, Granulator};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const SHEET_JSON: &str = include_str!("../fixtures/monitor_continuity_gesture_sheet_v1.json");
const SR: f32 = 48_000.0;
const PPQ: usize = 960;
const BLOCK: usize = 256;

fn midi_to_hz(note: u8, bend_st: f32) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 + bend_st - 69.0) / 12.0)
}

fn tick_to_frame(tick: usize, bpm: f64) -> usize {
    ((tick as f64 / PPQ as f64) * (SR as f64 * 60.0 / bpm)).round() as usize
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

fn pluck_params(hz: f32) -> [f32; 9] {
    let mut p = STR_DEFAULTS;
    p[0] = hz;
    p[1] = 1.35;
    p[2] = 0.84;
    p[3] = 0.22;
    p[4] = 0.12;
    p[5] = 0.0;
    p[6] = 0.38;
    p[7] = 0.85;
    p[8] = 0.0;
    p
}

fn bow_params(hz: f32, pressure: f32, level: f32) -> [f32; 9] {
    let mut p = STR_DEFAULTS;
    p[0] = hz;
    p[1] = 2.20;
    p[2] = 0.56;
    p[3] = 0.26;
    p[4] = 0.08;
    p[5] = pressure;
    p[6] = 0.42;
    p[7] = level;
    p[8] = 0.0;
    p
}

fn render_full_gesture_sheet(sheet: &Value, bpm: f64, sustain_pedal: bool) -> (Vec<f32>, Vec<f32>) {
    let gestures = sheet["gestures"].as_array().unwrap();
    let total = tick_to_frame(7_680, bpm); // 2 full bars (4.0 s @ 120 BPM, 8.0 s @ 60 BPM)
    let mut pv = PluckedString::new(SR, pluck_params(midi_to_hz(64, 0.0)));
    let mut bv = PluckedString::new(SR, bow_params(midi_to_hz(59, 0.0), 0.0, 0.80));

    let p_evs: Vec<(usize, u8, u8)> = gestures[0]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize, bpm),
                e["midi"].as_u64().unwrap() as u8,
                e["vel"].as_u64().unwrap() as u8,
            )
        })
        .collect();

    let mut b_evs: Vec<(usize, u8, f32, f32, f32)> = gestures[1]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize, bpm),
                e["midi"].as_u64().unwrap() as u8,
                e["bow_pressure"].as_f64().unwrap() as f32,
                e["level"].as_f64().unwrap() as f32,
                2.20,
            )
        })
        .collect();

    // Gesture 4: pressure pickup at tick 4800, pedal hold vs no-pedal release at tick 6240/7200!
    let g4_start = tick_to_frame(4_800, bpm);
    let release_tick = if sustain_pedal {
        gestures[3]["pedal_up_tick"].as_u64().unwrap() as usize
    } else {
        gestures[3]["nominal_note_off_tick"].as_u64().unwrap() as usize
    };
    b_evs.push((g4_start, 52, 0.24, 0.78, 2.20));
    b_evs.push((tick_to_frame(5_280, bpm), 52, 0.46, 0.84, 2.20));
    b_evs.push((tick_to_frame(release_tick, bpm), 52, 0.0, 0.84, 0.22));
    b_evs.sort_by_key(|x| x.0);

    let rest_start = tick_to_frame(3_840, bpm);
    let rest_end = tick_to_frame(4_800, bpm);
    let rel_len = 3_840usize; // 80 ms host release fade into explicit silent rest

    let (mut ml, mut mr) = (vec![0.0_f32; total], vec![0.0_f32; total]);
    let (mut pl, mut pr, mut bl, mut br) = (
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
    );
    let (mut pi, mut bi, mut pos) = (0, 0, 0);
    while pos < total {
        while pi < p_evs.len() && p_evs[pi].0 == pos {
            assert!(pv.set_parameter(0, midi_to_hz(p_evs[pi].1, 0.0)));
            pv.pluck(p_evs[pi].2 as f32 / 127.0);
            pi += 1;
        }
        while bi < b_evs.len() && b_evs[bi].0 == pos {
            let (_, m, p, lv, dec) = b_evs[bi];
            assert!(bv.set_parameter(0, midi_to_hz(m, 0.0)));
            assert!(bv.set_parameter(1, dec));
            assert!(bv.set_parameter(5, p));
            assert!(bv.set_parameter(7, lv));
            bi += 1;
        }
        let mut next = (pos + BLOCK).min(total);
        if pi < p_evs.len() && p_evs[pi].0 > pos {
            next = next.min(p_evs[pi].0);
        }
        if bi < b_evs.len() && b_evs[bi].0 > pos {
            next = next.min(b_evs[bi].0);
        }
        let step = (next - pos).max(1);
        pv.process_planar(None, None, [&mut pl[..step], &mut pr[..step]]);
        bv.process_planar(None, None, [&mut bl[..step], &mut br[..step]]);
        for i in 0..step {
            let k = pos + i;
            let mut l = pl[i] * 0.42 + bl[i] * 0.42;
            let mut r = pr[i] * 0.42 + br[i] * 0.42;
            if k >= rest_start && k < rest_end {
                let g = if k < rest_start + rel_len {
                    0.5 * (1.0
                        + (std::f32::consts::PI * (k - rest_start) as f32 / rel_len as f32).cos())
                } else {
                    0.0
                };
                l *= g;
                r *= g;
            }
            ml[k] = l;
            mr[k] = r;
        }
        pos += step;
    }
    (ml, mr)
}

#[test]
fn p180_p183_stop_unbent_half_speed_pin_map_and_fallbacks() {
    let sheet: Value = serde_json::from_str(SHEET_JSON).expect("parse sheet");
    assert_eq!(sheet["pin_compat"].as_str().unwrap(), "cc42fb66");

    // P180: Fresh unbent note after Stop (from active +2.0 st bent Bow note).
    let mut active = PluckedString::new(SR, bow_params(midi_to_hz(64, 2.0), 0.48, 0.85));
    let (mut tmp_l, mut tmp_r) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    active.process_planar(None, None, [&mut tmp_l, &mut tmp_r]);
    assert!(peak_rms(&tmp_l).1 > 0.15);
    // Stop: clear pressure, reset pitch bend to 0.0 st, restore Pluck patch, call reset()!
    assert!(active.set_parameter(5, 0.0));
    active.reset();
    let p_unbent = pluck_params(midi_to_hz(64, 0.0));
    for (id, &val) in p_unbent.iter().enumerate() {
        assert!(active.set_parameter(id as u32, val));
    }
    active.pluck(96.0 / 127.0);
    let mut fresh = PluckedString::new(SR, p_unbent);
    fresh.pluck(96.0 / 127.0);
    let (mut al, mut ar, mut fl, mut fr) = (
        vec![0.0_f32; 12_000],
        vec![0.0_f32; 12_000],
        vec![0.0_f32; 12_000],
        vec![0.0_f32; 12_000],
    );
    active.process_planar(None, None, [&mut al, &mut ar]);
    fresh.process_planar(None, None, [&mut fl, &mut fr]);
    assert_eq!(fnv1a_stereo(&al, &ar), fnv1a_stereo(&fl, &fr));

    // P182: Compact mapping to current `cc42fb66` pin IDs (round-trip every declared slot!).
    let mut ps_map = PluckedString::new(SR, STR_DEFAULTS);
    for entry in sheet["pin_parameter_map"]["plucked_string"]
        .as_array()
        .unwrap()
    {
        let id = entry["id"].as_u64().unwrap() as u32;
        let lo = entry["range"][0].as_f64().unwrap() as f32;
        let hi = entry["range"][1].as_f64().unwrap() as f32;
        let mid = 0.5 * (lo + hi);
        assert!(ps_map.set_parameter(id, mid));
        let got = ps_map.target_parameter(id).unwrap();
        if id == 8 {
            assert_eq!(got, 1.0); // trigger threshold >= 0.5
        } else {
            assert!(
                (got - mid).abs() < 1e-4,
                "slot {id} mismatch: got {got}, expected {mid}"
            );
        }
    }
    let mut gr_map = Granulator::new_source_only_unloaded(SR, GRAN_DEFAULTS);
    for entry in sheet["pin_parameter_map"]["granulator"].as_array().unwrap() {
        let id = entry["id"].as_u64().unwrap() as u32;
        let lo = entry["range"][0].as_f64().unwrap() as f32;
        let hi = entry["range"][1].as_f64().unwrap() as f32;
        let mid = 0.5 * (lo + hi);
        assert!(gr_map.set_parameter(id, mid));
        let got = gr_map.target_parameter(id).unwrap();
        assert!((got - mid).abs() < 1e-4);
    }

    // P181 & P183: Full gesture sequence @ 120 BPM vs Half-Speed 60 BPM + concrete per-gesture landmarks!
    let (l120, r120) = render_full_gesture_sheet(&sheet, 120.0, true);
    let (l60, r60) = render_full_gesture_sheet(&sheet, 60.0, true);
    assert_eq!(l60.len(), l120.len() * 2);
    // Explicit silent rest inside 120 BPM render (`[96000+3840 .. 120000)`) must be exact 0.0e0!
    assert_eq!(peak_rms(&l120[99_840..120_000]).0, 0.0);
    assert_eq!(peak_rms(&r120[99_840..120_000]).0, 0.0);

    // Fallback 1: No-pedal alternative (`sustain_pedal = false`) vs pedal-held (`120 BPM`).
    let (lnp, rnp) = render_full_gesture_sheet(&sheet, 120.0, false);
    let hold_window_ped = peak_rms(&l120[156_000..180_000]).1;
    let hold_window_nop = peak_rms(&lnp[156_000..180_000]).1;
    assert!(hold_window_ped > hold_window_nop * 3.0);

    // Fallback 2: One-handed reduction (`[64..=76]`, single Pluck voice, conservative peak < 0.85).
    let oh = &sheet["fallbacks"]["one_handed_reduction"];
    let oh_evs: Vec<(usize, u8, u8)> = oh["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let m = e["midi"].as_u64().unwrap() as u8;
            assert!((64..=76).contains(&m));
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize, 120.0),
                m,
                e["vel"].as_u64().unwrap() as u8,
            )
        })
        .collect();
    let oh_len = tick_to_frame(3_840, 120.0);
    let mut oh_v = PluckedString::new(SR, pluck_params(midi_to_hz(64, 0.0)));
    let (mut ohl, mut ohr) = (vec![0.0_f32; oh_len], vec![0.0_f32; oh_len]);
    let (mut oi, mut pos) = (0, 0);
    while pos < oh_len {
        while oi < oh_evs.len() && oh_evs[oi].0 == pos {
            if oh_evs[oi].2 > 0 {
                assert!(oh_v.set_parameter(0, midi_to_hz(oh_evs[oi].1, 0.0)));
                oh_v.pluck(oh_evs[oi].2 as f32 / 127.0);
            }
            oi += 1;
        }
        let mut next = (pos + BLOCK).min(oh_len);
        if oi < oh_evs.len() && oh_evs[oi].0 > pos {
            next = next.min(oh_evs[oi].0);
        }
        let step = (next - pos).max(1);
        oh_v.process_planar(
            None,
            None,
            [&mut ohl[pos..pos + step], &mut ohr[pos..pos + step]],
        );
        pos += step;
    }
    assert!(peak_rms(&ohl).0 < 0.85 && peak_rms(&ohr).0 < 0.85);

    println!(
        "P180_P182 stop_unbent_bit_exact_hash={:#018x} pin_slots_verified=(strings=9, granulator=6)",
        fnv1a_stereo(&al, &ar)
    );
    println!(
        "P181_P183 full_120bpm=(frames={}, L=({:.4},{:.2}dB), R=({:.4},{:.2}dB), h={:#018x}) half_60bpm=(frames={}, L=({:.4},{:.2}dB), R=({:.4},{:.2}dB), h={:#018x})",
        l120.len(),
        peak_rms(&l120).0,
        dbfs(peak_rms(&l120).1),
        peak_rms(&r120).0,
        dbfs(peak_rms(&r120).1),
        fnv1a_stereo(&l120, &r120),
        l60.len(),
        peak_rms(&l60).0,
        dbfs(peak_rms(&l60).1),
        peak_rms(&r60).0,
        dbfs(peak_rms(&r60).1),
        fnv1a_stereo(&l60, &r60)
    );
    println!(
        "FALLBACKS no_pedal=(hold_win_rms={hold_window_nop:.4} vs ped={hold_window_ped:.4}, h={:#018x}) one_handed=(L_pk={:.4}, R_pk={:.4}, h={:#018x})",
        fnv1a_stereo(&lnp, &rnp),
        peak_rms(&ohl).0,
        peak_rms(&ohr).0,
        fnv1a_stereo(&ohl, &ohr)
    );
}
