//! P136–143 (Batch 1 of Wave P136–147):
//! Second original reusable musical arrangement for Studio fixed-source ingestion
//! (*"Glass & Flint"*, 4-bar E Phrygian Q/A, loaded from
//! `crates/manifold-core/fixtures/glass_and_flint_fixed_source_arrangement_v1.json`):
//! - `P136`: Short high-contrast Question/Answer score (`PPQ=960`, `120 BPM`, `48 kHz`).
//! - `P137`: Independent Pluck (Bar 1 Question) and Bow (Bar 2 Answer) statements.
//! - `P138`: Expressive Bow pressure (`0.22 -> 0.56 -> 0.30 -> 0.0`) & explicit zero rests.
//! - `P139`: Strictly monotonic dynamics across repeated `E4` notes (`vel = 36, 68, 96, 122`).
//! - `P140`: Gated Euclidean `E(5, 16)` `rotation=2` percussion answer (Bars 1 & 4 only; quiet/idle Bars 2–3).
//! - `P141`: Source-generating recipe with asymmetric stereo landmarks (Bar 1 L-biased vs Bar 2 R-biased).
//! - `P142`: Two seam-avoiding `600 ms` integer crops (`crop_1 = [14400..43200)`, `crop_2 = [134400..163200)`).
//! - `P143`: Rapid pad retrigger (`200 ms` + `60 ms` gap + `200 ms` + `60 ms` gap) into long cloud
//!   on fixed pre-cropped `crop_1` (`GranulatorBehavior::default()` delayed onset baseline).
//!
//! Pure upstream fixture/test evidence: zero production/DSP/ABI/dependency/pin changes,
//! local synthetic audio only, zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const FIXTURE_JSON: &str =
    include_str!("../fixtures/glass_and_flint_fixed_source_arrangement_v1.json");
const SR: f32 = 48_000.0;
const BPM: f64 = 120.0;
const PPQ: usize = 960;
const BLOCK: usize = 256;
const TOTAL_FRAMES: usize = 384_000; // 4 bars = 8.0 s @ 120 BPM, 48 kHz

#[derive(Clone, Copy)]
struct StringPatch {
    decay: f32,
    brightness: f32,
    pick_position: f32,
    stiffness: f32,
    bow_pressure: f32,
    stereo_width: f32,
    level: f32,
}

fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
}

fn tick_to_frame(tick: usize) -> usize {
    ((tick as f64 / PPQ as f64) * (SR as f64 * 60.0 / BPM)).round() as usize
}

fn parse_patch(v: &Value) -> StringPatch {
    StringPatch {
        decay: v["decay"].as_f64().unwrap() as f32,
        brightness: v["brightness"].as_f64().unwrap() as f32,
        pick_position: v["pick_position"].as_f64().unwrap() as f32,
        stiffness: v["stiffness"].as_f64().unwrap() as f32,
        bow_pressure: v["bow_pressure"].as_f64().unwrap() as f32,
        stereo_width: v["stereo_width"].as_f64().unwrap() as f32,
        level: v["level"].as_f64().unwrap() as f32,
    }
}

fn patch_params(p: StringPatch, hz: f32) -> [f32; 9] {
    let mut out = STR_DEFAULTS;
    out[0] = hz;
    out[1] = p.decay;
    out[2] = p.brightness;
    out[3] = p.pick_position;
    out[4] = p.stiffness;
    out[5] = p.bow_pressure;
    out[6] = p.stereo_width;
    out[7] = p.level;
    out[8] = 0.0;
    out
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

fn euclidean_rotated(steps: usize, pulses: usize, rot: usize) -> Vec<usize> {
    let mut base = Vec::new();
    for s in 0..steps {
        if ((s + 1) * pulses / steps) > (s * pulses / steps) {
            base.push(s);
        }
    }
    let mut out: Vec<usize> = base.into_iter().map(|s| (s + rot) % steps).collect();
    out.sort_unstable();
    out
}

#[test]
fn p136_p140_qa_statements_pressure_repeated_dynamics_and_gated_percussion() {
    let v: Value = serde_json::from_str(FIXTURE_JSON).expect("parse fixture");
    assert_eq!(
        v["schema"].as_str().unwrap(),
        "manifold.fixed_source_arrangement.v1"
    );

    let p_pluck = parse_patch(&v["patches"]["pluck_glass"]);
    let p_bow = parse_patch(&v["patches"]["bow_flint"]);
    let p_perc = parse_patch(&v["patches"]["perc_flint"]);

    // P136–137 & P139: Independent Pluck statement + repeated E4 dynamics (`vel = 36, 68, 96, 122`).
    let pluck_evs: Vec<(usize, u8, u8)> = v["pluck_events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize),
                e["midi_note"].as_u64().unwrap() as u8,
                e["velocity"].as_u64().unwrap() as u8,
            )
        })
        .collect();
    let zero_rest_count = pluck_evs.iter().filter(|e| e.2 == 0).count();
    assert_eq!(zero_rest_count, 3);

    // Measure each of the 4 repeated E4 hits cleanly on fresh instances AND in sequence!
    let mut repeat_peaks = Vec::new();
    for &vel in &[36u8, 68, 96, 122] {
        let mut ps = PluckedString::new(SR, patch_params(p_pluck, midi_to_hz(64)));
        ps.pluck(vel as f32 / 127.0);
        let mut l = vec![0.0_f32; 12_000];
        let mut r = vec![0.0_f32; 12_000];
        ps.process_planar(None, None, [&mut l, &mut r]);
        repeat_peaks.push((vel, peak_rms(&l).0, peak_rms(&l).1));
    }
    for w in repeat_peaks.windows(2) {
        assert!(
            w[1].1 > w[0].1 && w[1].2 > w[0].2,
            "repeated E4 dynamics must rise monotonically"
        );
    }

    // Render full independent Pluck stem (2 RR voices, vel=0 strictly ignored as rest/release!).
    let mut plk_v = [
        PluckedString::new(SR, patch_params(p_pluck, midi_to_hz(64))),
        PluckedString::new(SR, patch_params(p_pluck, midi_to_hz(64))),
    ];
    let mut plk_l = vec![0.0_f32; TOTAL_FRAMES];
    let mut plk_r = vec![0.0_f32; TOTAL_FRAMES];
    let (mut pi, mut rr, mut pos) = (0, 0, 0);
    let mut t0 = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
    let mut t1 = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
    while pos < TOTAL_FRAMES {
        while pi < pluck_evs.len() && pluck_evs[pi].0 == pos {
            let (_, midi, vel) = pluck_evs[pi];
            if vel > 0 {
                assert!(plk_v[rr].set_parameter(0, midi_to_hz(midi)));
                plk_v[rr].pluck(vel as f32 / 127.0);
                rr ^= 1;
            }
            pi += 1;
        }
        let mut next = (pos + BLOCK).min(TOTAL_FRAMES);
        if pi < pluck_evs.len() && pluck_evs[pi].0 > pos {
            next = next.min(pluck_evs[pi].0);
        }
        let step = (next - pos).max(1);
        plk_v[0].process_planar(None, None, [&mut t0.0[..step], &mut t0.1[..step]]);
        plk_v[1].process_planar(None, None, [&mut t1.0[..step], &mut t1.1[..step]]);
        for i in 0..step {
            plk_l[pos + i] = t0.0[i] + t1.0[i];
            plk_r[pos + i] = t0.1[i] + t1.1[i];
        }
        pos += step;
    }

    // P137–138: Independent Bow statement with expressive pressure (0.22 -> 0.56 -> 0.30 -> 0.0).
    let bow_evs: Vec<(usize, u8, f32, f32)> = v["bow_events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize),
                e["midi_note"].as_u64().unwrap() as u8,
                e["bow_pressure"].as_f64().unwrap() as f32,
                e["level"].as_f64().unwrap() as f32,
            )
        })
        .collect();
    let mut bow_v = PluckedString::new(SR, patch_params(p_bow, midi_to_hz(52)));
    let mut bow_l = vec![0.0_f32; TOTAL_FRAMES];
    let mut bow_r = vec![0.0_f32; TOTAL_FRAMES];
    let (mut bi, mut pos) = (0, 0);
    while pos < TOTAL_FRAMES {
        while bi < bow_evs.len() && bow_evs[bi].0 == pos {
            let (_, midi, pressure, level) = bow_evs[bi];
            assert!(bow_v.set_parameter(0, midi_to_hz(midi)));
            assert!(bow_v.set_parameter(5, pressure));
            assert!(bow_v.set_parameter(7, level));
            bi += 1;
        }
        let mut next = (pos + BLOCK).min(TOTAL_FRAMES);
        if bi < bow_evs.len() && bow_evs[bi].0 > pos {
            next = next.min(bow_evs[bi].0);
        }
        let step = (next - pos).max(1);
        bow_v.process_planar(
            None,
            None,
            [&mut bow_l[pos..pos + step], &mut bow_r[pos..pos + step]],
        );
        pos += step;
    }
    // Bar 1 Bow must be exact 0.0 (strict Q/A independence); Bar 2 crest > swell-in > post-release tail!
    assert_eq!(peak_rms(&bow_l[..96_000]).0, 0.0);
    let bow_in_rms = peak_rms(&bow_l[96_000..114_000]).1;
    let bow_crest_rms = peak_rms(&bow_l[114_000..144_000]).1;
    let bow_rel_tail_rms = peak_rms(&bow_l[168_000..192_000]).1;
    assert!(
        bow_crest_rms > bow_in_rms * 2.0
            && bow_rel_tail_rms > 1e-3
            && bow_rel_tail_rms < bow_crest_rms
    );

    // P140: Gated Euclidean E(5,16) rot=2 percussion answer (Bars 0 & 3 ONLY!).
    let pe = &v["perc_euclidean"];
    let steps = euclidean_rotated(
        pe["steps"].as_u64().unwrap() as usize,
        pe["pulses"].as_u64().unwrap() as usize,
        pe["rotation"].as_u64().unwrap() as usize,
    );
    let step_ticks = pe["step_ticks"].as_u64().unwrap() as usize;
    let notes: Vec<u8> = pe["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u8)
        .collect();
    let vels: Vec<u8> = pe["velocities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u8)
        .collect();
    let mut perc_evs = Vec::new();
    for bar in pe["gated_bars"].as_array().unwrap() {
        let b = bar.as_u64().unwrap() as usize;
        for (idx, &s) in steps.iter().enumerate() {
            perc_evs.push((
                tick_to_frame(b * 3_840 + s * step_ticks),
                notes[idx % notes.len()],
                vels[idx % vels.len()],
            ));
        }
    }
    let mut perc_v = PluckedString::new(SR, patch_params(p_perc, midi_to_hz(45)));
    let mut perc_l = vec![0.0_f32; TOTAL_FRAMES];
    let mut perc_r = vec![0.0_f32; TOTAL_FRAMES];
    let (mut ei, mut pos) = (0, 0);
    while pos < TOTAL_FRAMES {
        while ei < perc_evs.len() && perc_evs[ei].0 == pos {
            let (_, midi, vel) = perc_evs[ei];
            assert!(perc_v.set_parameter(0, midi_to_hz(midi)));
            perc_v.pluck(vel as f32 / 127.0);
            ei += 1;
        }
        let mut next = (pos + BLOCK).min(TOTAL_FRAMES);
        if ei < perc_evs.len() && perc_evs[ei].0 > pos {
            next = next.min(perc_evs[ei].0);
        }
        let step = (next - pos).max(1);
        perc_v.process_planar(
            None,
            None,
            [&mut perc_l[pos..pos + step], &mut perc_r[pos..pos + step]],
        );
        pos += step;
    }
    // Bar 3 breakdown (`[192,000..288,000)`) must be exact 0.0 (percussion gated off and idle-wiped)!
    assert!(peak_rms(&perc_l[..96_000]).0 > 0.15);
    assert_eq!(peak_rms(&perc_l[192_000..288_000]).0, 0.0);
    assert!(peak_rms(&perc_l[288_000..]).0 > 0.15);

    println!(
        "P136_P138 pluck_hash={:#018x} bow_hash={:#018x} bow_rms=(in={bow_in_rms:.5}, crest={bow_crest_rms:.5}, rel_tail={bow_rel_tail_rms:.5}) zero_rests={zero_rest_count}",
        fnv1a_stereo(&plk_l, &plk_r),
        fnv1a_stereo(&bow_l, &bow_r)
    );
    println!(
        "P139_REPEATED_E4 {:?}",
        repeat_peaks
            .iter()
            .map(|(vel, p, r)| format!("v{vel}:({p:.4},{r:.4})"))
            .collect::<Vec<_>>()
    );
    println!(
        "P140_GATED_PERC E(5,16)_rot2={steps:?} hits={} bar1_pk={:.4} bar3_gated_pk={:.1e} bar4_pk={:.4} perc_hash={:#018x}",
        perc_evs.len(),
        peak_rms(&perc_l[..96_000]).0,
        peak_rms(&perc_l[192_000..288_000]).0,
        peak_rms(&perc_l[288_000..]).0,
        fnv1a_stereo(&perc_l, &perc_r)
    );
}

#[test]
fn p141_p143_asymmetric_source_two_seam_safe_crops_and_rapid_retrigger_into_long_cloud() {
    let v: Value = serde_json::from_str(FIXTURE_JSON).expect("parse fixture");
    let p_pluck = parse_patch(&v["patches"]["pluck_glass"]);
    let p_bow = parse_patch(&v["patches"]["bow_flint"]);

    // P141: Source-generating recipe with asymmetric stereo landmarks:
    // Bar 1 Pluck scaled (L=1.0, R=0.45), Bar 2 Bow scaled (L=0.45, R=1.0).
    let mut plk = PluckedString::new(SR, patch_params(p_pluck, midi_to_hz(64)));
    let mut bow = PluckedString::new(SR, patch_params(p_bow, midi_to_hz(52)));
    let pluck_evs: Vec<(usize, u8, u8)> = v["pluck_events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["velocity"].as_u64().unwrap() > 0 && e["tick"].as_u64().unwrap() < 3_840)
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize),
                e["midi_note"].as_u64().unwrap() as u8,
                e["velocity"].as_u64().unwrap() as u8,
            )
        })
        .collect();
    let bow_evs: Vec<(usize, u8, f32, f32)> = v["bow_events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["tick"].as_u64().unwrap() < 7_680)
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize),
                e["midi_note"].as_u64().unwrap() as u8,
                e["bow_pressure"].as_f64().unwrap() as f32,
                e["level"].as_f64().unwrap() as f32,
            )
        })
        .collect();

    let src_total = 192_000usize; // Bars 1–2 (4.0 s)
    let mut src_l = vec![0.0_f32; src_total];
    let mut src_r = vec![0.0_f32; src_total];
    let (mut pi, mut bi, mut pos) = (0, 0, 0);
    let mut tpl = [0.0_f32; BLOCK];
    let mut tpr = [0.0_f32; BLOCK];
    let mut tbl = [0.0_f32; BLOCK];
    let mut tbr = [0.0_f32; BLOCK];
    while pos < src_total {
        while pi < pluck_evs.len() && pluck_evs[pi].0 == pos {
            assert!(plk.set_parameter(0, midi_to_hz(pluck_evs[pi].1)));
            plk.pluck(pluck_evs[pi].2 as f32 / 127.0);
            pi += 1;
        }
        while bi < bow_evs.len() && bow_evs[bi].0 == pos {
            assert!(bow.set_parameter(0, midi_to_hz(bow_evs[bi].1)));
            assert!(bow.set_parameter(5, bow_evs[bi].2));
            assert!(bow.set_parameter(7, bow_evs[bi].3));
            bi += 1;
        }
        let mut next = (pos + BLOCK).min(src_total);
        if pi < pluck_evs.len() && pluck_evs[pi].0 > pos {
            next = next.min(pluck_evs[pi].0);
        }
        if bi < bow_evs.len() && bow_evs[bi].0 > pos {
            next = next.min(bow_evs[bi].0);
        }
        let step = (next - pos).max(1);
        plk.process_planar(None, None, [&mut tpl[..step], &mut tpr[..step]]);
        bow.process_planar(None, None, [&mut tbl[..step], &mut tbr[..step]]);
        for i in 0..step {
            src_l[pos + i] = tpl[i] * 1.0 + tbl[i] * 0.45;
            src_r[pos + i] = tpr[i] * 0.45 + tbr[i] * 1.0;
        }
        pos += step;
    }

    // P142: Two seam-avoiding 600 ms integer crops: crop_1 [14400..43200), crop_2 [134400..163200).
    let c1_a = v["source_recipe"]["crop_1_frames_48k"][0].as_u64().unwrap() as usize;
    let c1_b = v["source_recipe"]["crop_1_frames_48k"][1].as_u64().unwrap() as usize;
    let c2_a = v["source_recipe"]["crop_2_frames_48k"][0].as_u64().unwrap() as usize;
    let c2_b = v["source_recipe"]["crop_2_frames_48k"][1].as_u64().unwrap() as usize;
    assert_eq!(c1_b - c1_a, 28_800);
    assert_eq!(c2_b - c2_a, 28_800);

    let c1_lr_ratio = peak_rms(&src_l[c1_a..c1_b]).1 / peak_rms(&src_r[c1_a..c1_b]).1;
    let c2_rl_ratio = peak_rms(&src_r[c2_a..c2_b]).1 / peak_rms(&src_l[c2_a..c2_b]).1;
    assert!(c1_lr_ratio > 2.0, "crop_1 must be strongly L-biased");
    assert!(c2_rl_ratio > 1.5, "crop_2 must be strongly R-biased");

    let mut inter1 = Vec::with_capacity(28_800 * 2);
    for i in c1_a..c1_b {
        inter1.push(src_l[i]);
        inter1.push(src_r[i]);
    }
    let crop1_src =
        SharedStereoSource::from_interleaved(&inter1, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
            .expect("crop1");

    // P143: Rapid pad retrigger into long cloud on fixed pre-cropped `crop_1`
    // (`GranulatorBehavior::default()` delayed onset baseline):
    // Pad 1 [0..9600), 60 ms gap, Pad 2 [12480..22080), 60 ms gap, Long cloud [24960..96000).
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 64.0;
    gp[1] = 32.0;
    gp[2] = 0.28;
    gp[3] = 0.0;
    gp[4] = 0.16;
    gp[5] = 1.0;
    gp[7] = 0.0;
    gp[8] = 1.0;
    gp[9] = 0.0;
    gp[10] = 1.0;

    let mut gran = Granulator::new_source_only(SR, gp, crop1_src)
        .expect("gran")
        .with_behavior(GranulatorBehavior::default());

    let p1_off = 9_600usize; // 200 ms
    let p2_on = 12_480usize; // +60 ms gap
    let p2_off = 22_080usize; // +200 ms
    let long_on = 24_960usize; // +60 ms gap
    let long_off = 82_560usize; // 1,200 ms long cloud
    let total_c = 96_000usize;
    let mut cl = vec![0.0_f32; total_c];
    let mut cr = vec![0.0_f32; total_c];
    let z = [0.0_f32; BLOCK];
    pos = 0;
    while pos < total_c {
        let mut step = BLOCK.min(total_c - pos);
        for &ev in &[p1_off, p2_on, p2_off, long_on, long_off] {
            if ev > pos && ev < pos + step {
                step = ev - pos;
            }
        }
        if pos == p1_off || pos == p2_off || pos == long_off {
            assert!(gran.set_parameter(5, 0.0));
        } else if pos == p2_on || pos == long_on {
            assert!(gran.set_parameter(5, 1.0));
        }
        gran.process_planar(
            [&z[..step], &z[..step]],
            [&mut cl[pos..pos + step], &mut cr[pos..pos + step]],
        );
        pos += step;
    }

    let p1_first_1e5 = (0..p1_off).find(|&i| cl[i].abs() > 1e-5).unwrap();
    let p2_first_1e5 = (p2_on..p2_off).find(|&i| cl[i].abs() > 1e-5).unwrap() - p2_on;
    let long_l_rms = peak_rms(&cl[long_on..long_off]).1;
    let long_r_rms = peak_rms(&cr[long_on..long_off]).1;
    assert!(p1_first_1e5 >= 1500 && p2_first_1e5 == 0);
    assert!(
        long_l_rms > long_r_rms * 2.0,
        "crop_1 L-bias must survive through fixed-source cloud"
    );

    println!(
        "P141_P142_CROPS crop1=[{c1_a}..{c1_b}) L_rms={:.5} R_rms={:.5} L/R={c1_lr_ratio:.2}x | crop2=[{c2_a}..{c2_b}) L_rms={:.5} R_rms={:.5} R/L={c2_rl_ratio:.2}x",
        peak_rms(&src_l[c1_a..c1_b]).1,
        peak_rms(&src_r[c1_a..c1_b]).1,
        peak_rms(&src_l[c2_a..c2_b]).1,
        peak_rms(&src_r[c2_a..c2_b]).1
    );
    println!(
        "P143_RAPID_INTO_LONG_CLOUD pad1_first_1e5={p1_first_1e5} pad2_warm_rel=+{p2_first_1e5} long_cloud=(L_rms={long_l_rms:.5}, R_rms={long_r_rms:.5}, L/R={:.2}x) hash={:#018x}",
        long_l_rms / long_r_rms,
        fnv1a_stereo(&cl, &cr)
    );
}
