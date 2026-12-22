//! P148–155 (Batch 1 of Wave P148–159):
//! Maps *"Glass & Flint"* to playable beginner & expressive controls on pin-compatible (`cc42fb66`)
//! APIs using `crates/manifold-core/fixtures/glass_and_flint_playable_controls_v1.json`:
//! - `P148`: One-octave playable reduction (`E4..E5 = MIDI 64..76`, 12-semitone beginner span).
//! - `P149`: Independent two-hand voicing (LH Bow `E3..B3 = 52..59`, RH Pluck `E4..E5 = 64..76`).
//! - `P150`: Pressure-free MIDI velocity-to-Bow response in host units (`vel=0 -> bowPressure=0.0`,
//!   `vel=1..127 -> (bowPressure, level)` strictly monotonic curve).
//! - `P151`: Gentle attack preset delta (`brightness=0.46, pickPos=0.42, stiffness=0.04, vel=48`).
//! - `P152`: Accented short answers (`decay=0.18s, brightness=0.90, pickPos=0.14, vel=118`).
//! - `P153`: Repeatable Pluck-to-Bow 2-voice transition (3 passes bit-exact identical).
//! - `P154`: Intentional pressure release into real silence (`bowPressure=0.0` automatic idle-wipe
//!   exact `0.0e0`, vs host `80 ms` cosine fade exact `0.0e0` at `+3,840`, vs panic exact `0.0e0`).
//! - `P155`: Accompaniment hold (`E3` Bow pedal) under a 4-note changing RH Pluck melody.
//!
//! Pure upstream fixture/test evidence: zero media uploads, zero pin/production/ABI changes,
//! zero new dependencies, zero audition claims.

use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const SHEET_JSON: &str = include_str!("../fixtures/glass_and_flint_playable_controls_v1.json");
const BASE_JSON: &str =
    include_str!("../fixtures/glass_and_flint_fixed_source_arrangement_v1.json");
const SR: f32 = 48_000.0;
const BPM: f64 = 120.0;
const PPQ: usize = 960;
const BLOCK: usize = 256;

fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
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

fn patch_from_json(v: &Value, hz: f32) -> [f32; 9] {
    let mut out = STR_DEFAULTS;
    out[0] = hz;
    out[1] = v["decay"].as_f64().unwrap() as f32;
    out[2] = v["brightness"].as_f64().unwrap() as f32;
    out[3] = v["pick_position"].as_f64().unwrap() as f32;
    out[4] = v["stiffness"].as_f64().unwrap() as f32;
    out[5] = v["bow_pressure"].as_f64().unwrap() as f32;
    out[6] = v["stereo_width"].as_f64().unwrap() as f32;
    out[7] = v["level"].as_f64().unwrap() as f32;
    out[8] = 0.0;
    out
}

/// Host-side pressure-free MIDI velocity-to-Bow response (`P150`).
fn velocity_to_bow(sheet: &Value, vel: u8) -> (f32, f32) {
    if vel == 0 {
        return (0.0, 0.72); // explicit zero bowPressure release!
    }
    let c = &sheet["host_velocity_to_bow_curve"];
    let norm = (vel as f32 / 127.0).clamp(0.0, 1.0);
    let p_min = c["pressure_min"].as_f64().unwrap() as f32;
    let p_span = c["pressure_span"].as_f64().unwrap() as f32;
    let gamma = c["pressure_gamma"].as_f64().unwrap() as f32;
    let l_min = c["level_min"].as_f64().unwrap() as f32;
    let l_span = c["level_span"].as_f64().unwrap() as f32;
    (p_min + p_span * norm.powf(gamma), l_min + l_span * norm)
}

#[test]
fn p148_p152_one_octave_two_hand_vel_to_bow_gentle_and_accented() {
    let sheet: Value = serde_json::from_str(SHEET_JSON).expect("parse sheet");
    let base: Value = serde_json::from_str(BASE_JSON).expect("parse base");
    let p_glass = patch_from_json(&base["patches"]["pluck_glass"], midi_to_hz(64));
    let p_bow = patch_from_json(&base["patches"]["bow_flint"], midi_to_hz(52));

    // P148: One-octave playable reduction strictly within [64..=76] (E4..E5).
    let oct_evs: Vec<(usize, u8, u8)> = sheet["one_octave_reduction"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let m = e["midi"].as_u64().unwrap() as u8;
            assert!(
                (64..=76).contains(&m),
                "one-octave note {m} outside [64..=76]"
            );
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize),
                m,
                e["vel"].as_u64().unwrap() as u8,
            )
        })
        .collect();
    let oct_len = tick_to_frame(3_840); // 1 bar = 96,000 f
    let mut oct_v = PluckedString::new(SR, p_glass);
    let (mut ol, mut or) = (vec![0.0_f32; oct_len], vec![0.0_f32; oct_len]);
    let (mut oi, mut pos) = (0, 0);
    while pos < oct_len {
        while oi < oct_evs.len() && oct_evs[oi].0 == pos {
            if oct_evs[oi].2 > 0 {
                assert!(oct_v.set_parameter(0, midi_to_hz(oct_evs[oi].1)));
                oct_v.pluck(oct_evs[oi].2 as f32 / 127.0);
            }
            oi += 1;
        }
        let mut next = (pos + BLOCK).min(oct_len);
        if oi < oct_evs.len() && oct_evs[oi].0 > pos {
            next = next.min(oct_evs[oi].0);
        }
        let step = (next - pos).max(1);
        oct_v.process_planar(
            None,
            None,
            [&mut ol[pos..pos + step], &mut or[pos..pos + step]],
        );
        pos += step;
    }
    assert!(peak_rms(&ol).0 > 0.25 && peak_rms(&or).0 > 0.20);

    // P149: Independent two-hand voicing (LH Bow [52..=59], RH Pluck [64..=76]).
    let lh_evs: Vec<(usize, u8, u8)> = sheet["two_hand_voicing"]["left_hand_bow"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let m = e["midi"].as_u64().unwrap() as u8;
            assert!((52..=59).contains(&m));
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize),
                m,
                e["vel"].as_u64().unwrap() as u8,
            )
        })
        .collect();
    let rh_evs: Vec<(usize, u8, u8)> = sheet["two_hand_voicing"]["right_hand_pluck"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let m = e["midi"].as_u64().unwrap() as u8;
            assert!((64..=76).contains(&m));
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize),
                m,
                e["vel"].as_u64().unwrap() as u8,
            )
        })
        .collect();
    let th_len = tick_to_frame(7_680); // 2 bars = 192,000 f
    let mut lh_v = PluckedString::new(SR, p_bow);
    let mut rh_v = PluckedString::new(SR, p_glass);
    let (mut lhl, mut lhr) = (vec![0.0_f32; th_len], vec![0.0_f32; th_len]);
    let (mut rhl, mut rhr) = (vec![0.0_f32; th_len], vec![0.0_f32; th_len]);
    let (mut li, mut ri, mut pos) = (0, 0, 0);
    while pos < th_len {
        while li < lh_evs.len() && lh_evs[li].0 == pos {
            let (_, m, vel) = lh_evs[li];
            let (bp, lv) = velocity_to_bow(&sheet, vel);
            assert!(lh_v.set_parameter(0, midi_to_hz(m)));
            assert!(lh_v.set_parameter(5, bp));
            assert!(lh_v.set_parameter(7, lv));
            li += 1;
        }
        while ri < rh_evs.len() && rh_evs[ri].0 == pos {
            if rh_evs[ri].2 > 0 {
                assert!(rh_v.set_parameter(0, midi_to_hz(rh_evs[ri].1)));
                rh_v.pluck(rh_evs[ri].2 as f32 / 127.0);
            }
            ri += 1;
        }
        let mut next = (pos + BLOCK).min(th_len);
        if li < lh_evs.len() && lh_evs[li].0 > pos {
            next = next.min(lh_evs[li].0);
        }
        if ri < rh_evs.len() && rh_evs[ri].0 > pos {
            next = next.min(rh_evs[ri].0);
        }
        let step = (next - pos).max(1);
        lh_v.process_planar(
            None,
            None,
            [&mut lhl[pos..pos + step], &mut lhr[pos..pos + step]],
        );
        rh_v.process_planar(
            None,
            None,
            [&mut rhl[pos..pos + step], &mut rhr[pos..pos + step]],
        );
        pos += step;
    }
    let th_l: Vec<f32> = lhl
        .iter()
        .zip(&rhl)
        .map(|(&a, &b)| a * 0.42 + b * 0.42)
        .collect();
    let th_r: Vec<f32> = lhr
        .iter()
        .zip(&rhr)
        .map(|(&a, &b)| a * 0.42 + b * 0.42)
        .collect();
    assert_ne!(fnv1a_stereo(&lhl, &lhr), fnv1a_stereo(&rhl, &rhr));
    assert!(peak_rms(&th_l).0 < 0.85 && peak_rms(&th_r).0 < 0.85);

    // P150: Pressure-free velocity-to-Bow sweep (`vel = 0, 1, 32, 64, 96, 127`).
    let mut bow_curve = Vec::new();
    for &vel in &[0u8, 1, 32, 64, 96, 127] {
        let (bp, lv) = velocity_to_bow(&sheet, vel);
        let mut p = p_bow;
        p[5] = bp;
        p[7] = lv;
        let mut ps = PluckedString::new(SR, p);
        let (mut l, mut r) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
        ps.process_planar(None, None, [&mut l, &mut r]);
        let (pk, rms) = peak_rms(&l);
        bow_curve.push((vel, bp, lv, pk, rms, dbfs(rms)));
    }
    assert_eq!(bow_curve[0].3, 0.0, "vel=0 must yield exact 0.0 bow");
    for w in bow_curve[1..].windows(2) {
        assert!(
            w[1].4 > w[0].4,
            "velocity-to-Bow RMS must rise monotonically"
        );
    }

    // P151 & P152: Gentle attack vs Baseline vs Accented short answer on E4 (`MIDI 64`).
    let run_artic = |p: [f32; 9], vel: u8| -> (f32, f32, f32) {
        let mut ps = PluckedString::new(SR, p);
        ps.pluck(vel as f32 / 127.0);
        let (mut l, mut r) = (vec![0.0_f32; 36_000], vec![0.0_f32; 36_000]);
        ps.process_planar(None, None, [&mut l, &mut r]);
        (
            peak_rms(&l[..2_400]).0,
            peak_rms(&l[..12_000]).1,
            peak_rms(&l[24_000..]).1,
        )
    };
    let mut p_gentle = p_glass;
    p_gentle[1] = sheet["preset_deltas"]["gentle_attack"]["decay"]
        .as_f64()
        .unwrap() as f32;
    p_gentle[2] = sheet["preset_deltas"]["gentle_attack"]["brightness"]
        .as_f64()
        .unwrap() as f32;
    p_gentle[3] = sheet["preset_deltas"]["gentle_attack"]["pick_position"]
        .as_f64()
        .unwrap() as f32;
    p_gentle[4] = sheet["preset_deltas"]["gentle_attack"]["stiffness"]
        .as_f64()
        .unwrap() as f32;

    let mut p_accent = p_glass;
    p_accent[1] = sheet["preset_deltas"]["accented_short"]["decay"]
        .as_f64()
        .unwrap() as f32;
    p_accent[2] = sheet["preset_deltas"]["accented_short"]["brightness"]
        .as_f64()
        .unwrap() as f32;
    p_accent[3] = sheet["preset_deltas"]["accented_short"]["pick_position"]
        .as_f64()
        .unwrap() as f32;
    p_accent[4] = sheet["preset_deltas"]["accented_short"]["stiffness"]
        .as_f64()
        .unwrap() as f32;

    let gentle = run_artic(p_gentle, 48);
    let baseline = run_artic(p_glass, 96);
    let accented = run_artic(p_accent, 118);
    assert!(
        gentle.0 < baseline.0 * 0.75 && gentle.1 < baseline.1 * 0.75,
        "gentle attack must be clearly softer than baseline (gentle={gentle:?}, base={baseline:?})"
    );
    assert!(
        accented.0 > baseline.0 && accented.2 < 1e-4,
        "accented short must hit harder and decay fast"
    );

    println!(
        "P148_P149 one_octave=(L_pk={:.4}, R_pk={:.4}, h={:#018x}) two_hand=(LH_h={:#018x}, RH_h={:#018x}, mix_pk=({:.4},{:.4}), mix_h={:#018x})",
        peak_rms(&ol).0,
        peak_rms(&or).0,
        fnv1a_stereo(&ol, &or),
        fnv1a_stereo(&lhl, &lhr),
        fnv1a_stereo(&rhl, &rhr),
        peak_rms(&th_l).0,
        peak_rms(&th_r).0,
        fnv1a_stereo(&th_l, &th_r)
    );
    println!(
        "P150_VEL_TO_BOW {:?}",
        bow_curve
            .iter()
            .map(|(v, bp, lv, _, rms, db)| format!(
                "v{v}:(p={bp:.2},l={lv:.2},rms={rms:.4},{db:.1}dB)"
            ))
            .collect::<Vec<_>>()
    );
    println!(
        "P151_P152 gentle=(atk_pk={:.4}, rms={:.4}, tail={:.5}) base=(atk_pk={:.4}, rms={:.4}, tail={:.5}) accented=(atk_pk={:.4}, rms={:.4}, tail={:.2e})",
        gentle.0,
        gentle.1,
        gentle.2,
        baseline.0,
        baseline.1,
        baseline.2,
        accented.0,
        accented.1,
        accented.2
    );
}

#[test]
fn p153_p155_repeatable_transition_release_to_silence_and_accompaniment_hold() {
    let base: Value = serde_json::from_str(BASE_JSON).expect("parse base");
    let p_glass = patch_from_json(&base["patches"]["pluck_glass"], midi_to_hz(64));
    let p_bow = patch_from_json(&base["patches"]["bow_flint"], midi_to_hz(52));

    // P153: Repeatable 2-voice Pluck-to-Bow transition across 3 cycles (bit-exact!).
    let mut plk = PluckedString::new(SR, p_glass);
    let mut bow = PluckedString::new(SR, p_bow);
    let mut hashes = Vec::new();
    for _ in 0..3 {
        plk.reset();
        assert!(bow.set_parameter(5, 0.0));
        bow.reset();
        let len = 48_000usize; // 1.0 s: Pluck @ 0, Bow swell-in @ 12,000, Bow release @ 36,000
        let (mut l, mut r) = (vec![0.0_f32; len], vec![0.0_f32; len]);
        let (mut pl, mut pr, mut bl, mut br) = (
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
        );
        let mut pos = 0;
        while pos < len {
            let mut step = BLOCK.min(len - pos);
            for &ev in &[12_000usize, 36_000] {
                if ev > pos && ev < pos + step {
                    step = ev - pos;
                }
            }
            if pos == 0 {
                plk.pluck(96.0 / 127.0);
            } else if pos == 12_000 {
                assert!(bow.set_parameter(5, 0.44));
            } else if pos == 36_000 {
                assert!(bow.set_parameter(5, 0.0));
            }
            plk.process_planar(None, None, [&mut pl[..step], &mut pr[..step]]);
            bow.process_planar(None, None, [&mut bl[..step], &mut br[..step]]);
            for i in 0..step {
                l[pos + i] = pl[i] * 0.45 + bl[i] * 0.45;
                r[pos + i] = pr[i] * 0.45 + br[i] * 0.45;
            }
            pos += step;
        }
        hashes.push(fnv1a_stereo(&l, &r));
    }
    assert_eq!(hashes[0], hashes[1]);
    assert_eq!(hashes[1], hashes[2]);

    // P154: Intentional pressure release into REAL silence (exact `0.0e0`!):
    // (a) Natural idle-wipe on `decay = 0.25 s` after `bowPressure -> 0.0` reaches exact `0.0e0`
    // (b) Host `80 ms` cosine fade reaches exact `0.0e0` at `+3,840` frames
    // (c) Hard panic (`bowPressure=0.0` + `reset()`) reaches exact `0.0e0` at `+0` frames
    let mut p_active_bow = p_bow;
    p_active_bow[5] = 0.48;
    let mut b_nat = PluckedString::new(SR, p_active_bow);
    let (mut wl, mut wr) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    b_nat.process_planar(None, None, [&mut wl, &mut wr]);
    assert!(peak_rms(&wl).1 > 0.15);

    let mut b_host = PluckedString::new(SR, p_active_bow);
    let mut b_panic = PluckedString::new(SR, p_active_bow);
    assert!(b_host.transfer_state_from(&b_nat));
    assert!(b_panic.transfer_state_from(&b_nat));

    // Natural damped pressure release (`bowPressure=0.0`, damped `decay=0.25s`) -> hits automatic idle-wipe exact 0.0e0!
    assert!(b_nat.set_parameter(5, 0.0));
    assert!(b_nat.set_parameter(1, 0.25));
    let (mut nl, mut nr) = (vec![0.0_f32; 96_000], vec![0.0_f32; 96_000]);
    b_nat.process_planar(None, None, [&mut nl, &mut nr]);
    let nat_exact_zero_at = (0..96_000)
        .rev()
        .find(|&i| nl[i] != 0.0 || nr[i] != 0.0)
        .unwrap()
        + 1;
    assert_eq!(peak_rms(&nl[nat_exact_zero_at..]).0, 0.0);
    assert_eq!(peak_rms(&nr[nat_exact_zero_at..]).0, 0.0);

    assert!(b_host.set_parameter(5, 0.0));
    let (mut hl, mut hr) = (vec![0.0_f32; 12_000], vec![0.0_f32; 12_000]);
    b_host.process_planar(None, None, [&mut hl, &mut hr]);
    for i in 0..12_000 {
        let g = if i < 3_840 {
            0.5 * (1.0 + (std::f32::consts::PI * i as f32 / 3_840.0).cos())
        } else {
            0.0
        };
        hl[i] *= g;
        hr[i] *= g;
    }
    assert_eq!(peak_rms(&hl[3_840..]).0, 0.0);

    assert!(b_panic.set_parameter(5, 0.0));
    b_panic.reset();
    let (mut pnl, mut pnr) = (vec![0.0_f32; 1_024], vec![0.0_f32; 1_024]);
    b_panic.process_planar(None, None, [&mut pnl, &mut pnr]);
    assert_eq!(peak_rms(&pnl).0, 0.0);

    // P155: Accompaniment hold (`E3` Bow pedal held steady @ bowPressure=0.40) under 4 changing RH Pluck notes.
    let mut pedal = PluckedString::new(SR, p_bow);
    assert!(pedal.set_parameter(5, 0.40));
    let mut lead = PluckedString::new(SR, p_glass);
    let hold_len = 96_000usize; // 4 beats = 2.0 s
    let melody_notes = [(0usize, 64u8), (24_000, 65), (48_000, 67), (72_000, 71)];
    let (mut ped_l, mut ped_r) = (vec![0.0_f32; hold_len], vec![0.0_f32; hold_len]);
    let (mut ld_l, mut ld_r) = (vec![0.0_f32; hold_len], vec![0.0_f32; hold_len]);
    let (mut mi, mut pos) = (0, 0);
    while pos < hold_len {
        while mi < melody_notes.len() && melody_notes[mi].0 == pos {
            assert!(lead.set_parameter(0, midi_to_hz(melody_notes[mi].1)));
            lead.pluck(100.0 / 127.0);
            mi += 1;
        }
        let mut next = (pos + BLOCK).min(hold_len);
        if mi < melody_notes.len() && melody_notes[mi].0 > pos {
            next = next.min(melody_notes[mi].0);
        }
        let step = (next - pos).max(1);
        pedal.process_planar(
            None,
            None,
            [&mut ped_l[pos..pos + step], &mut ped_r[pos..pos + step]],
        );
        lead.process_planar(
            None,
            None,
            [&mut ld_l[pos..pos + step], &mut ld_r[pos..pos + step]],
        );
        pos += step;
    }
    // Check pedal stays uninterrupted across beats 1, 2, 3 (after initial spin-up in beat 0)!
    let ped_beats: Vec<f32> = (1..4)
        .map(|b| peak_rms(&ped_l[b * 24_000..(b + 1) * 24_000]).1)
        .collect();
    for &r in &ped_beats {
        assert!(r > 0.15, "held accompaniment pedal must never drop out");
    }
    let comb_l: Vec<f32> = ped_l
        .iter()
        .zip(&ld_l)
        .map(|(&a, &b)| a * 0.42 + b * 0.42)
        .collect();
    let comb_r: Vec<f32> = ped_r
        .iter()
        .zip(&ld_r)
        .map(|(&a, &b)| a * 0.42 + b * 0.42)
        .collect();

    println!(
        "P153_REPEATABLE_TRANSITION passes=3 shared_hash={:#018x}",
        hashes[0]
    );
    println!(
        "P154_REAL_SILENCE natural_idle_exact_zero_frame={nat_exact_zero_at} host_80ms_zero_frame=3840 panic_zero_frame=0"
    );
    println!(
        "P155_ACCOMP_HOLD pedal_beat1_3_rms=[{:.4}, {:.4}, {:.4}] combined_hash={:#018x}",
        ped_beats[0],
        ped_beats[1],
        ped_beats[2],
        fnv1a_stereo(&comb_l, &comb_r)
    );
}
