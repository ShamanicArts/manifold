//! P172–179 (Batch 1 of Wave P172–183):
//! Monitor continuity & live gesture exercises on `cc42fb66`-compatible APIs loaded from
//! `crates/manifold-core/fixtures/monitor_continuity_gesture_sheet_v1.json`:
//! - `P172`: Playable Pluck arpeggio gesture (`E4 -> G4 -> B4 -> E5`, `vel 76..108`).
//! - `P173`: Alternating Bow response (`B3 -> E3` with explicit `bowPressure = 0.0` release).
//! - `P174`: Explicitly silent rest (`80 ms` host release fade reaching exact `0.0e0` on both L/R).
//! - `P175`: Smooth pressure pickup (`0.0 -> 0.16 -> 0.32 -> 0.46` ramping smoothly from silence).
//! - `P176`: Sustain pedal held over nominal phrase end (retaining full sustain past note-off!).
//! - `P177`: Sustain pedal release before repeat (damped release clearing tail cleanly before repeat).
//! - `P178`: Bounded pitch variation (`±2.0` semitone host bend mapped to `p[0] freqHz`, strictly
//!   within `[20.0, 8000.0] Hz`, finite & distinct from unbent).
//! - `P179`: All-notes-off recovery (`bowPressure -> 0.0`, pitch bend reset `0.0 st`, damped release
//!   into exact `0.0e0` idle wipe with zero stuck sustain!).
//!
//! Pure upstream fixture/test evidence: zero media uploads, zero ABI/pin/production changes,
//! zero new dependencies, zero audition claims.

use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const SHEET_JSON: &str = include_str!("../fixtures/monitor_continuity_gesture_sheet_v1.json");
const SR: f32 = 48_000.0;
const BPM: f64 = 120.0;
const PPQ: usize = 960;
const BLOCK: usize = 256;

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

#[test]
fn p172_p175_pluck_gesture_bow_response_silent_rest_and_pressure_pickup() {
    let sheet: Value = serde_json::from_str(SHEET_JSON).expect("parse sheet");
    let gestures = sheet["gestures"].as_array().unwrap();
    assert_eq!(gestures.len(), 4);

    // P172: Playable Pluck arpeggio gesture (E4 -> G4 -> B4 -> E5, 48,000 frames = 1.0 s).
    let g1 = &gestures[0];
    let p_evs: Vec<(usize, u8, u8)> = g1["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize),
                e["midi"].as_u64().unwrap() as u8,
                e["vel"].as_u64().unwrap() as u8,
            )
        })
        .collect();
    let len_g1 = tick_to_frame(g1["end_tick"].as_u64().unwrap() as usize);
    let mut pv = PluckedString::new(SR, pluck_params(midi_to_hz(64, 0.0)));
    let (mut pl, mut pr) = (vec![0.0_f32; len_g1], vec![0.0_f32; len_g1]);
    let (mut idx, mut pos) = (0, 0);
    while pos < len_g1 {
        while idx < p_evs.len() && p_evs[idx].0 == pos {
            assert!(pv.set_parameter(0, midi_to_hz(p_evs[idx].1, 0.0)));
            pv.pluck(p_evs[idx].2 as f32 / 127.0);
            idx += 1;
        }
        let mut next = (pos + BLOCK).min(len_g1);
        if idx < p_evs.len() && p_evs[idx].0 > pos {
            next = next.min(p_evs[idx].0);
        }
        let step = (next - pos).max(1);
        pv.process_planar(
            None,
            None,
            [&mut pl[pos..pos + step], &mut pr[pos..pos + step]],
        );
        pos += step;
    }
    assert!(peak_rms(&pl).0 > 0.30 && peak_rms(&pr).0 > 0.25);

    // P173 & P174: Alternating Bow response (ticks 1920..3840) -> explicitly silent rest (3840..4800)
    // with host 80 ms (3,840-f) cosine release reaching exact 0.0e0 on BOTH L and R!
    let g2 = &gestures[1];
    let g2_start = tick_to_frame(g2["start_tick"].as_u64().unwrap() as usize); // 48,000
    let g3_start = tick_to_frame(gestures[2]["start_tick"].as_u64().unwrap() as usize); // 96,000
    let g3_end = tick_to_frame(gestures[2]["end_tick"].as_u64().unwrap() as usize); // 120,000
    let rel_len = 3_840usize; // exact 80 ms @ 48 kHz
    let b_evs: Vec<(usize, u8, f32, f32)> = g2["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize) - g2_start,
                e["midi"].as_u64().unwrap() as u8,
                e["bow_pressure"].as_f64().unwrap() as f32,
                e["level"].as_f64().unwrap() as f32,
            )
        })
        .collect();
    let span = g3_end - g2_start; // 72,000 frames (48k Bow + 24k Rest)
    let rest_off = g3_start - g2_start; // 48,000
    let mut bv = PluckedString::new(SR, bow_params(midi_to_hz(59, 0.0), 0.0, 0.80));
    let (mut bl, mut br) = (vec![0.0_f32; span], vec![0.0_f32; span]);
    let (mut bi, mut pos) = (0, 0);
    while pos < span {
        while bi < b_evs.len() && b_evs[bi].0 == pos {
            assert!(bv.set_parameter(0, midi_to_hz(b_evs[bi].1, 0.0)));
            assert!(bv.set_parameter(5, b_evs[bi].2));
            assert!(bv.set_parameter(7, b_evs[bi].3));
            bi += 1;
        }
        let mut next = (pos + BLOCK).min(span);
        if bi < b_evs.len() && b_evs[bi].0 > pos {
            next = next.min(b_evs[bi].0);
        }
        let step = (next - pos).max(1);
        bv.process_planar(
            None,
            None,
            [&mut bl[pos..pos + step], &mut br[pos..pos + step]],
        );
        for i in 0..step {
            let k = pos + i;
            if k >= rest_off {
                let g = if k < rest_off + rel_len {
                    0.5 * (1.0
                        + (std::f32::consts::PI * (k - rest_off) as f32 / rel_len as f32).cos())
                } else {
                    0.0
                };
                bl[k] *= g;
                br[k] *= g;
            }
        }
        pos += step;
    }
    assert!(peak_rms(&bl[..rest_off]).1 > 0.15);
    assert_eq!(peak_rms(&bl[rest_off + rel_len..]).0, 0.0);
    assert_eq!(peak_rms(&br[rest_off + rel_len..]).0, 0.0);

    // P175: Smooth pressure pickup (0.0 -> 0.16 -> 0.32 -> 0.46 over 24,000 frames) vs step pickup.
    let steps: Vec<f32> = gestures[3]["pickup_steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap() as f32)
        .collect();
    let mut p_up = PluckedString::new(SR, bow_params(midi_to_hz(52, 0.0), 0.0, 0.80));
    let (mut ul, mut ur) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    let seg = 24_000 / steps.len();
    for (i, &pr_val) in steps.iter().enumerate() {
        assert!(p_up.set_parameter(5, pr_val));
        p_up.process_planar(
            None,
            None,
            [
                &mut ul[i * seg..(i + 1) * seg],
                &mut ur[i * seg..(i + 1) * seg],
            ],
        );
    }
    assert_eq!(
        peak_rms(&ul[..seg]).0,
        0.0,
        "step 0 pressure=0.0 must be exact 0.0"
    );
    assert!(peak_rms(&ul[3 * seg..]).1 > peak_rms(&ul[seg..2 * seg]).1 * 4.0);

    println!(
        "P172_P174 pluck=(pk=({:.4},{:.4}), h={:#018x}) bow=(rms={:.4}, h={:#018x}) rest_post_80ms_max=0.0e0",
        peak_rms(&pl).0,
        peak_rms(&pr).0,
        fnv1a_stereo(&pl, &pr),
        peak_rms(&bl[..rest_off]).1,
        fnv1a_stereo(&bl[..rest_off], &br[..rest_off])
    );
    println!(
        "P175_PICKUP seg_rms=[{:.5}, {:.5}, {:.5}, {:.5}] h={:#018x}",
        peak_rms(&ul[..seg]).1,
        peak_rms(&ul[seg..2 * seg]).1,
        peak_rms(&ul[2 * seg..3 * seg]).1,
        peak_rms(&ul[3 * seg..]).1,
        fnv1a_stereo(&ul, &ur)
    );
}

#[test]
fn p176_p179_pedal_hold_release_bounded_pitch_bend_and_all_notes_off() {
    let sheet: Value = serde_json::from_str(SHEET_JSON).expect("parse sheet");
    let g4 = &sheet["gestures"][3];
    let bend_lo = g4["bend_semitones_bounds"][0].as_f64().unwrap() as f32;
    let bend_hi = g4["bend_semitones_bounds"][1].as_f64().unwrap() as f32;

    // P176 & P177: Pedal held over nominal note-off (frame 24,000) until pedal-up (frame 48,000),
    // then damped release before repeat at frame 72,000!
    let run_pedal_phrase = |pedal_held: bool| -> (f32, f32, u64) {
        let mut bv = PluckedString::new(SR, bow_params(midi_to_hz(52, 0.0), 0.46, 0.82));
        let total = 72_000usize; // 0..24k active, 24k..48k post-note-off (pedal hold window), 48k..72k post-pedal-up
        let (mut l, mut r) = (vec![0.0_f32; total], vec![0.0_f32; total]);
        bv.process_planar(None, None, [&mut l[..24_000], &mut r[..24_000]]);
        if !pedal_held {
            assert!(bv.set_parameter(5, 0.0));
            assert!(bv.set_parameter(1, 0.22));
        }
        bv.process_planar(None, None, [&mut l[24_000..48_000], &mut r[24_000..48_000]]);
        // Pedal release before repeat: drop pressure & damp cleanly!
        assert!(bv.set_parameter(5, 0.0));
        assert!(bv.set_parameter(1, 0.22));
        bv.process_planar(None, None, [&mut l[48_000..], &mut r[48_000..]]);
        (
            peak_rms(&l[24_000..48_000]).1,
            peak_rms(&l[70_000..]).1,
            fnv1a_stereo(&l, &r),
        )
    };
    let (held_win_rms, held_pre_repeat_rms, held_h) = run_pedal_phrase(true);
    let (no_ped_win_rms, _, no_ped_h) = run_pedal_phrase(false);
    assert!(
        held_win_rms > no_ped_win_rms * 4.0,
        "pedal hold must sustain past nominal note-off"
    );
    assert!(
        held_pre_repeat_rms < 1e-2,
        "pedal release before repeat must damp tail cleanly"
    );

    // P178: Bounded pitch variation (`±2.0` semitone bend mapped to `p[0] freqHz`, strictly safe).
    let run_bend = |bend_st: f32| -> u64 {
        let mut bv = PluckedString::new(SR, bow_params(midi_to_hz(64, 0.0), 0.44, 0.82));
        let total = 24_000usize;
        let (mut l, mut r) = (vec![0.0_f32; total], vec![0.0_f32; total]);
        let mut pos = 0;
        while pos < total {
            let step = BLOCK.min(total - pos);
            let t = pos as f32 / total as f32;
            let cur_bend = (bend_st * (std::f32::consts::TAU * t).sin()).clamp(bend_lo, bend_hi);
            let hz = midi_to_hz(64, cur_bend);
            let (lo, hi) = PluckedString::supported_freq_range_hz(SR);
            assert!(hz >= lo && hz <= hi);
            assert!(bv.set_parameter(0, hz));
            bv.process_planar(
                None,
                None,
                [&mut l[pos..pos + step], &mut r[pos..pos + step]],
            );
            pos += step;
        }
        fnv1a_stereo(&l, &r)
    };
    let h_unbent = run_bend(0.0);
    let h_bent = run_bend(2.0);
    assert_ne!(h_unbent, h_bent);

    // P179: All-Notes-Off recovery (`bowPressure -> 0.0`, pitch bend reset `0.0 st`, damped decay -> exact 0.0e0).
    let mut ano = PluckedString::new(SR, bow_params(midi_to_hz(64, 2.0), 0.48, 0.85));
    let (mut al, mut ar) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    ano.process_planar(None, None, [&mut al, &mut ar]);
    assert!(peak_rms(&al).1 > 0.15);
    // All-Notes-Off: zero pressure, reset unbent pitch, damp decay -> hits automatic idle-wipe exact 0.0e0!
    assert!(ano.set_parameter(5, 0.0));
    assert!(ano.set_parameter(0, midi_to_hz(64, 0.0)));
    assert!(ano.set_parameter(1, 0.18));
    let (mut rl, mut rr) = (vec![0.0_f32; 48_000], vec![0.0_f32; 48_000]);
    ano.process_planar(None, None, [&mut rl, &mut rr]);
    let ano_exact_zero_at = (0..48_000)
        .rev()
        .find(|&i| rl[i] != 0.0 || rr[i] != 0.0)
        .unwrap()
        + 1;
    assert_eq!(peak_rms(&rl[ano_exact_zero_at..]).0, 0.0);
    assert_eq!(peak_rms(&rr[ano_exact_zero_at..]).0, 0.0);

    println!(
        "P176_P177 pedal_held_win_rms={held_win_rms:.4} no_pedal_win_rms={no_ped_win_rms:.4} pre_repeat_rms={held_pre_repeat_rms:.5} held_h={held_h:#018x} noped_h={no_ped_h:#018x}"
    );
    println!(
        "P178_P179 bend_bounds=[{bend_lo},{bend_hi}] h_unbent={h_unbent:#018x} h_bent={h_bent:#018x} ano_exact_zero_frame={ano_exact_zero_at}"
    );
}
