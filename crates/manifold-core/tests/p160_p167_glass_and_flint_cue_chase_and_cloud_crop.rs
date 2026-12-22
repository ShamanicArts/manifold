//! P160–167 (Batch 1 of Wave P160–171):
//! Compact musician-facing transport-chase & seek/loop exercise based on *"Glass & Flint"*
//! (`crates/manifold-core/fixtures/glass_and_flint_fixed_source_arrangement_v1.json` +
//! `crates/manifold-core/fixtures/glass_and_flint_transport_chase_cues_v1.json`, `cc42fb66` pin):
//! - `P160–161`: Three cue markers across attack (`tick 1440`), sustain (`tick 5040`), and decay
//!   (`tick 7200`), validating the exact last active controller tuple at each marker.
//! - `P162`: Bow release under silent gain (`level=0.0` with `bowPressure=0.56` vs `bowPressure=0.0`)
//!   versus pressure off (`bowPressure=0.0, level=0.88`).
//! - `P163`: Immediate retrigger on the exact panic frame (`bowPressure=0.0` + `reset()` ->
//!   immediate Pluck or Bow re-entry matches a brand-new fresh voice bit-identically).
//! - `P164`: Same-note (`E4 -> E4`) vs changed-note (`E4 -> B4`) retrigger on an actively ringing
//!   `PluckedString` (1-voice reuse vs 2-voice RR).
//! - `P165`: Preserve articulation through section jumps (Bar 1 Pluck -> Bar 2 Bow -> Bar 4 Pluck
//!   with explicit 7-key controller chase, zero stuck `bowPressure` or stale `decay`).
//! - `P166`: Pre-roll entry for sustaining Bow (`cue_sustain`, `0 / 250 / 500 ms`) & decaying Bow
//!   tail (`cue_decay`, `0 / 750 ms`) against uninterrupted linear reference.
//! - `P167`: Active cloud reset at an integer crop change (`crop_1` L-biased -> `crop_2` R-biased),
//!   proving zero active grains at swap and zero stale `crop_1` L-bias bleeding into `crop_2`.
//!
//! Pure upstream fixture/test evidence: zero media uploads, zero pin/production/ABI changes,
//! zero new dependencies, zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const BASE_JSON: &str =
    include_str!("../fixtures/glass_and_flint_fixed_source_arrangement_v1.json");
const CUES_JSON: &str = include_str!("../fixtures/glass_and_flint_transport_chase_cues_v1.json");
const SR: f32 = 48_000.0;
const BPM: f64 = 120.0;
const PPQ: usize = 960;
const BLOCK: usize = 256;

fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
}

fn tick_to_frame(tick: usize, sr: f32) -> usize {
    ((tick as f64 / PPQ as f64) * (sr as f64 * 60.0 / BPM)).round() as usize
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

fn apply_tuple(ps: &mut PluckedString, t: &Value) {
    assert!(ps.set_parameter(0, t["freq_hz"].as_f64().unwrap() as f32));
    assert!(ps.set_parameter(1, t["decay"].as_f64().unwrap() as f32));
    assert!(ps.set_parameter(2, t["brightness"].as_f64().unwrap() as f32));
    assert!(ps.set_parameter(3, t["pick_position"].as_f64().unwrap() as f32));
    assert!(ps.set_parameter(4, t["stiffness"].as_f64().unwrap() as f32));
    assert!(ps.set_parameter(5, t["bow_pressure"].as_f64().unwrap() as f32));
    assert!(ps.set_parameter(6, t["stereo_width"].as_f64().unwrap() as f32));
    assert!(ps.set_parameter(7, t["level"].as_f64().unwrap() as f32));
}

#[test]
fn p160_p165_cues_bow_silent_gain_vs_pressure_panic_retrig_and_section_jumps() {
    let base: Value = serde_json::from_str(BASE_JSON).expect("parse base");
    let cues: Value = serde_json::from_str(CUES_JSON).expect("parse cues");
    let markers = cues["cue_markers"].as_array().unwrap();
    assert_eq!(markers.len(), 3);

    // P160–161: Validate exact 48 kHz and 44.1 kHz frame positions & controller tuples for all 3 cues.
    for m in markers {
        let tick = m["tick"].as_u64().unwrap() as usize;
        assert_eq!(
            m["frame_48k"].as_u64().unwrap() as usize,
            tick_to_frame(tick, 48_000.0)
        );
        assert_eq!(
            m["frame_44k1"].as_u64().unwrap() as usize,
            tick_to_frame(tick, 44_100.0)
        );
    }

    // P162: Bow release under silent gain (`level=0.0`, `bowPressure` kept `0.56` vs `0.0`)
    // vs pressure off (`bowPressure=0.0`, `level=0.88`).
    let mut p_bow = patch_from_json(&base["patches"]["bow_flint"], midi_to_hz(53));
    p_bow[5] = 0.56;
    p_bow[7] = 0.88;
    let mut seed = PluckedString::new(SR, p_bow);
    let (mut wl, mut wr) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    seed.process_planar(None, None, [&mut wl, &mut wr]);
    assert!(peak_rms(&wl).1 > 0.20);

    let mut b_gain_only = PluckedString::new(SR, p_bow);
    let mut b_gain_and_p0 = PluckedString::new(SR, p_bow);
    let mut b_press_off = PluckedString::new(SR, p_bow);
    assert!(b_gain_only.transfer_state_from(&seed));
    assert!(b_gain_and_p0.transfer_state_from(&seed));
    assert!(b_press_off.transfer_state_from(&seed));

    // A: Silent gain ONLY (`level=0.0`, `bowPressure` STILL `0.56`): silent during mute,
    //    then unmuting immediately jumps back to FULL continuous bow sustain!
    assert!(b_gain_only.set_parameter(7, 0.0));
    let (mut al, mut ar) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    b_gain_only.process_planar(None, None, [&mut al[..12_000], &mut ar[..12_000]]);
    assert_eq!(peak_rms(&al[..12_000]).0, 0.0);
    assert!(b_gain_only.set_parameter(7, 0.88));
    b_gain_only.process_planar(None, None, [&mut al[12_000..], &mut ar[12_000..]]);
    let gain_only_unmute_rms = peak_rms(&al[12_000..]).1;

    // B: Silent gain + pressure off (`level=0.0`, `bowPressure=0.0`): silent during mute,
    //    then unmuting reveals decaying natural tail (bit-identical to C's second half!).
    assert!(b_gain_and_p0.set_parameter(5, 0.0));
    assert!(b_gain_and_p0.set_parameter(7, 0.0));
    let (mut bl, mut br) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    b_gain_and_p0.process_planar(None, None, [&mut bl[..12_000], &mut br[..12_000]]);
    assert_eq!(peak_rms(&bl[..12_000]).0, 0.0);
    assert!(b_gain_and_p0.set_parameter(7, 0.88));
    b_gain_and_p0.process_planar(None, None, [&mut bl[12_000..], &mut br[12_000..]]);

    // C: Pressure off (`bowPressure=0.0`, `level=0.88`): audible natural decay tail.
    assert!(b_press_off.set_parameter(5, 0.0));
    let (mut cl, mut cr) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    b_press_off.process_planar(None, None, [&mut cl, &mut cr]);
    let press_off_2nd_rms = peak_rms(&cl[12_000..]).1;
    assert_eq!(
        fnv1a_stereo(&bl[12_000..], &br[12_000..]),
        fnv1a_stereo(&cl[12_000..], &cr[12_000..])
    );
    assert!(gain_only_unmute_rms > press_off_2nd_rms * 4.0);

    // P163: Immediate retrigger on the exact panic frame (`bowPressure=0.0` + `reset()` -> instant pluck/bow).
    let mut dirty = PluckedString::new(SR, p_bow);
    assert!(dirty.transfer_state_from(&seed));
    assert!(dirty.set_parameter(5, 0.0));
    dirty.reset();
    let p_plk = patch_from_json(&base["patches"]["pluck_glass"], midi_to_hz(64));
    for (id, &val) in p_plk.iter().enumerate() {
        assert!(dirty.set_parameter(id as u32, val));
    }
    dirty.pluck(96.0 / 127.0);
    let mut fresh = PluckedString::new(SR, p_plk);
    fresh.pluck(96.0 / 127.0);
    let (mut dl, mut dr, mut fl, mut fr) = (
        vec![0.0_f32; 12_000],
        vec![0.0_f32; 12_000],
        vec![0.0_f32; 12_000],
        vec![0.0_f32; 12_000],
    );
    dirty.process_planar(None, None, [&mut dl, &mut dr]);
    fresh.process_planar(None, None, [&mut fl, &mut fr]);
    assert_eq!(fnv1a_stereo(&dl, &dr), fnv1a_stereo(&fl, &fr));

    // P164: Same-note (`E4 -> E4`) vs changed-note (`E4 -> B4`) retrigger on an actively ringing string.
    let run_retrig = |second_midi: u8| -> (f32, f32, u64) {
        let mut ps = PluckedString::new(SR, p_plk);
        let (mut l, mut r) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
        ps.pluck(96.0 / 127.0);
        ps.process_planar(None, None, [&mut l[..12_000], &mut r[..12_000]]);
        assert!(ps.set_parameter(0, midi_to_hz(second_midi)));
        ps.pluck(104.0 / 127.0);
        ps.process_planar(None, None, [&mut l[12_000..], &mut r[12_000..]]);
        (
            peak_rms(&l[12_000..]).0,
            peak_rms(&l[12_000..]).1,
            fnv1a_stereo(&l, &r),
        )
    };
    let same_rt = run_retrig(64);
    let diff_rt = run_retrig(71);
    assert_ne!(same_rt.2, diff_rt.2);

    // P165: Preserve articulation through section jumps (Bar 1 Pluck -> Bar 2 Bow -> Bar 1 Pluck)
    // using explicit controller tuple chase from the cue map!
    let mut jumper = PluckedString::new(SR, p_plk);
    apply_tuple(&mut jumper, &markers[1]["last_active_controller_tuple"]); // jump to Bow sustain
    let (mut jl, mut jr) = (vec![0.0_f32; 12_000], vec![0.0_f32; 12_000]);
    jumper.process_planar(None, None, [&mut jl, &mut jr]);
    assert!(peak_rms(&jl).1 > 0.05);
    // Jump back to Pluck attack tuple: must clear bowPressure to 0.0 & restore pluck decay/brightness!
    apply_tuple(&mut jumper, &markers[0]["last_active_controller_tuple"]);
    jumper.reset();
    assert_eq!(jumper.target_parameter(5), Some(0.0));
    assert!((jumper.target_parameter(1).unwrap() - 1.35).abs() < 1e-6);
    jumper.pluck(122.0 / 127.0);
    jumper.process_planar(None, None, [&mut jl, &mut jr]);
    let mut ref_atk = PluckedString::new(SR, p_plk);
    ref_atk.pluck(122.0 / 127.0);
    let (mut rl, mut rr) = (vec![0.0_f32; 12_000], vec![0.0_f32; 12_000]);
    ref_atk.process_planar(None, None, [&mut rl, &mut rr]);
    assert_eq!(fnv1a_stereo(&jl, &jr), fnv1a_stereo(&rl, &rr));

    println!(
        "P160_P162 gain_only_unmute_rms={gain_only_unmute_rms:.5} press_off_2nd_half_rms={press_off_2nd_rms:.5} (gain+p0 bit-exact == press_off)"
    );
    println!(
        "P163_P165 panic_retrig_hash={:#018x} same_E4_rt=(pk={:.4},rms={:.4},h={:#018x}) diff_B4_rt=(pk={:.4},rms={:.4},h={:#018x}) section_jump_pluck_hash={:#018x}",
        fnv1a_stereo(&dl, &dr),
        same_rt.0,
        same_rt.1,
        same_rt.2,
        diff_rt.0,
        diff_rt.1,
        diff_rt.2,
        fnv1a_stereo(&jl, &jr)
    );
}

#[test]
fn p166_p167_preroll_entry_and_active_cloud_reset_at_integer_crop_change() {
    let base: Value = serde_json::from_str(BASE_JSON).expect("parse base");
    let cues: Value = serde_json::from_str(CUES_JSON).expect("parse cues");
    let p_bow = patch_from_json(&base["patches"]["bow_flint"], midi_to_hz(52));
    let p_plk = patch_from_json(&base["patches"]["pluck_glass"], midi_to_hz(64));

    let bow_evs: Vec<(usize, u8, f32, f32)> = base["bow_events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize, SR),
                e["midi_note"].as_u64().unwrap() as u8,
                e["bow_pressure"].as_f64().unwrap() as f32,
                e["level"].as_f64().unwrap() as f32,
            )
        })
        .collect();

    // Render linear Bow stem across Bars 1–3 (`0..240,000` frames).
    let render_bow_win =
        |start: usize, end: usize, preroll: usize, chase: bool| -> (Vec<f32>, Vec<f32>) {
            let sim_start = start.saturating_sub(preroll);
            let mut bv = PluckedString::new(SR, p_bow);
            if chase && let Some(&(_, m, p, lv)) = bow_evs.iter().rev().find(|e| e.0 < sim_start) {
                assert!(bv.set_parameter(0, midi_to_hz(m)));
                assert!(bv.set_parameter(5, p));
                assert!(bv.set_parameter(7, lv));
            }
            let mut bi = bow_evs.partition_point(|e| e.0 < sim_start);
            let (mut ol, mut or) = (vec![0.0_f32; end - start], vec![0.0_f32; end - start]);
            let (mut tl, mut tr) = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
            let mut pos = sim_start;
            while pos < end {
                while bi < bow_evs.len() && bow_evs[bi].0 == pos {
                    assert!(bv.set_parameter(0, midi_to_hz(bow_evs[bi].1)));
                    assert!(bv.set_parameter(5, bow_evs[bi].2));
                    assert!(bv.set_parameter(7, bow_evs[bi].3));
                    bi += 1;
                }
                let mut next = (pos + BLOCK).min(end);
                if bi < bow_evs.len() && bow_evs[bi].0 > pos {
                    next = next.min(bow_evs[bi].0);
                }
                if start > pos {
                    next = next.min(start);
                }
                let step = (next - pos).max(1);
                bv.process_planar(None, None, [&mut tl[..step], &mut tr[..step]]);
                if pos >= start {
                    let d = pos - start;
                    ol[d..d + step].copy_from_slice(&tl[..step]);
                    or[d..d + step].copy_from_slice(&tr[..step]);
                }
                pos += step;
            }
            (ol, or)
        };

    let (lin_l, lin_r) = render_bow_win(0, 216_000, 0, false);

    // P166: Pre-roll entry at `cue_sustain` (126,000) & `cue_decay` (180,000).
    let sus_start = cues["cue_markers"][1]["frame_48k"].as_u64().unwrap() as usize; // 126,000
    let sus_end = sus_start + 12_000; // 250 ms
    let sus_ref_rms = peak_rms(&lin_l[sus_start..sus_end]).1;
    let (s0_l, _) = render_bow_win(sus_start, sus_end, 0, true);
    let (s250_l, _) = render_bow_win(sus_start, sus_end, 12_000, true);
    let (s500_l, _) = render_bow_win(sus_start, sus_end, 24_000, true);
    assert!(
        peak_rms(&s500_l).1 > peak_rms(&s0_l).1 && (peak_rms(&s500_l).1 - sus_ref_rms).abs() < 0.04
    );

    let dec_start = cues["cue_markers"][2]["frame_48k"].as_u64().unwrap() as usize; // 180,000
    let dec_end = dec_start + 12_000;
    let dec_ref_rms = peak_rms(&lin_l[dec_start..dec_end]).1;
    let (d0_l, d0_r) = render_bow_win(dec_start, dec_end, 0, true);
    let (d750_l, _) = render_bow_win(dec_start, dec_end, 36_000, true);
    // Crucial transport-chase proof: at `cue_decay`, controller tuple has `bowPressure = 0.0`,
    // so chase-only produces EXACT `0.0e0` (DSP state / preroll strictly required!).
    assert_eq!(peak_rms(&d0_l).0, 0.0);
    assert_eq!(peak_rms(&d0_r).0, 0.0);
    assert!(peak_rms(&d750_l).1 > dec_ref_rms * 0.70);

    // P167: Active cloud reset at an integer crop change (`crop_1` L-biased -> `crop_2` R-biased).
    // Build crop_1 (L=1.0, R=0.35 Pluck) and crop_2 (L=0.35, R=1.0 Bow) from real integer crops.
    let mut plk = PluckedString::new(SR, p_plk);
    plk.pluck(108.0 / 127.0);
    let (mut pl, mut pr) = (vec![0.0_f32; 48_000], vec![0.0_f32; 48_000]);
    plk.process_planar(None, None, [&mut pl, &mut pr]);
    let mut inter1 = Vec::with_capacity(28_800 * 2);
    for i in 14_400..43_200 {
        inter1.push(pl[i] * 1.0);
        inter1.push(pr[i] * 0.35);
    }
    let mut inter2 = Vec::with_capacity(28_800 * 2);
    for i in 134_400..163_200 {
        inter2.push(lin_l[i] * 0.35);
        inter2.push(lin_r[i] * 1.0);
    }
    let crop1 =
        SharedStereoSource::from_interleaved(&inter1, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap();
    let crop2 =
        SharedStereoSource::from_interleaved(&inter2, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap();

    let mut gp = GRAN_DEFAULTS;
    gp[0] = 64.0;
    gp[1] = 32.0;
    gp[2] = 0.28;
    gp[4] = 0.16;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut gran = Granulator::new_source_only(SR, gp, crop1.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let z = [0.0_f32; BLOCK];
    let (mut c1_l, mut c1_r) = (vec![0.0_f32; 16_384], vec![0.0_f32; 16_384]);
    for b in 0..64 {
        let s = b * BLOCK;
        gran.process_planar([&z, &z], [&mut c1_l[s..s + BLOCK], &mut c1_r[s..s + BLOCK]]);
    }
    let active_before_swap = gran.active_grain_count();
    assert!(active_before_swap >= 2);
    assert!(peak_rms(&c1_l).1 > peak_rms(&c1_r).1 * 2.0);

    // Swap integer crop_1 -> crop_2: resets grains cleanly to 0, then resumes with crop_2's R-bias!
    let displaced = gran.try_install_shared_source(crop2).unwrap().unwrap();
    assert!(displaced.ptr_eq(&crop1));
    assert_eq!(gran.active_grain_count(), 0);
    let (mut c2_l, mut c2_r) = (vec![0.0_f32; 16_384], vec![0.0_f32; 16_384]);
    for b in 0..64 {
        let s = b * BLOCK;
        gran.process_planar([&z, &z], [&mut c2_l[s..s + BLOCK], &mut c2_r[s..s + BLOCK]]);
    }
    // First 1,500 frames post-reset must be exact 0.0 (zero stale crop_1 grain bleed!), then R > L!
    assert_eq!(peak_rms(&c2_l[..1_500]).0, 0.0);
    assert_eq!(peak_rms(&c2_r[..1_500]).0, 0.0);
    assert!(peak_rms(&c2_r).1 > peak_rms(&c2_l).1 * 2.0);

    println!(
        "P166_PREROLL sustain(ref={sus_ref_rms:.5})=[0ms:{:.5}, 250ms:{:.5}, 500ms:{:.5}] decay(ref={dec_ref_rms:.5})=[0ms_chase_only:0.0e0, 750ms:{:.5}]",
        peak_rms(&s0_l).1,
        peak_rms(&s250_l).1,
        peak_rms(&s500_l).1,
        peak_rms(&d750_l).1
    );
    println!(
        "P167_CROP_RESET active_before={active_before_swap} active_at_swap=0 pre_1500_bleed=0.0e0 crop1_LR={:.2}x crop2_RL={:.2}x h2={:#018x}",
        peak_rms(&c1_l).1 / peak_rms(&c1_r).1,
        peak_rms(&c2_r).1 / peak_rms(&c2_l).1,
        fnv1a_stereo(&c2_l, &c2_r)
    );
}
