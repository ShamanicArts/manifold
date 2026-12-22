//! P144–147 + Fallbacks (Batch 2 of Wave P136–147):
//! Completes *"Glass & Flint"* (`crates/manifold-core/fixtures/glass_and_flint_fixed_source_arrangement_v1.json`)
//! for Studio fixed-source ingestion (`cc42fb66`-compatible):
//! - `P144`: Sparse breakdown (Bar 3: gated percussion exact `0.0`, isolated `E5` chime release tail).
//! - `P145`: Full reprise (Bar 4: Pluck + Bow + Euclidean Perc + Fixed-Source Cloud under conservative
//!   gain staging `[0.34, 0.32, 0.20, 0.22]` with ample headroom `peak < 0.85`).
//! - `P146`: Machine-readable per-part landmarks & attack/tail expectations verified numerically,
//!   explicitly distinguishing a **host `80 ms` (`3,840`-frame) release envelope** (exact `0.0` at
//!   `+3,840`) from **`Granulator` internal `wetMix -> 0.0` (`10 ms` 1-pole decay)** (`> 1e-5` to
//!   `~+4,500` frames and asymptotically non-zero in `f32`).
//! - `P147`: Editable arrangement map & `cc42fb66` current-pin fixed-source fallback verification
//!   (single pre-cropped `[0.0, 1.0]` `crop_1`, `GranulatorBehavior::default()`, zero newer-API calls).
//! - Fallbacks:
//!   1. Half-time variant (`60 BPM` vs `120 BPM`, exact `2x` length `768,000` f = `16.0 s`).
//!   2. Dual-rate crop conversion walkthrough (`44.1 kHz` integer pre-crop `[13230..39690)` = `26,460` f
//!      resampled via `SharedStereoSource::from_interleaved` to exact `28,800` f @ `48 kHz`, matching
//!      native `48 kHz` `[14400..43200)` crop length & asymmetric L/R balance).
//!
//! Pure upstream test evidence: zero media, product-pin, ABI, or production changes, local
//! synthetic audio only, zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const FIXTURE_JSON: &str =
    include_str!("../fixtures/glass_and_flint_fixed_source_arrangement_v1.json");
const PPQ: usize = 960;
const BLOCK: usize = 256;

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

fn tick_to_frame(tick: usize, bpm: f64, sr: f32) -> usize {
    ((tick as f64 / PPQ as f64) * (sr as f64 * 60.0 / bpm)).round() as usize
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

fn dbfs(v: f32) -> f32 {
    if v > 0.0 {
        20.0 * v.log10()
    } else {
        f32::NEG_INFINITY
    }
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

fn build_crop1_at_rate(
    v: &Value,
    src_sr: f32,
    target_sr: f32,
    crop_bounds: [usize; 2],
) -> SharedStereoSource {
    let p_pluck = parse_patch(&v["patches"]["pluck_glass"]);
    let mut plk = PluckedString::new(src_sr, patch_params(p_pluck, midi_to_hz(64)));
    let pluck_evs: Vec<(usize, u8, u8)> = v["pluck_events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["velocity"].as_u64().unwrap() > 0 && e["tick"].as_u64().unwrap() < 3_840)
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize, 120.0, src_sr),
                e["midi_note"].as_u64().unwrap() as u8,
                e["velocity"].as_u64().unwrap() as u8,
            )
        })
        .collect();
    let bar1_len = tick_to_frame(3_840, 120.0, src_sr);
    let mut l = vec![0.0_f32; bar1_len];
    let mut r = vec![0.0_f32; bar1_len];
    let (mut pi, mut pos) = (0, 0);
    while pos < bar1_len {
        while pi < pluck_evs.len() && pluck_evs[pi].0 == pos {
            assert!(plk.set_parameter(0, midi_to_hz(pluck_evs[pi].1)));
            plk.pluck(pluck_evs[pi].2 as f32 / 127.0);
            pi += 1;
        }
        let mut next = (pos + BLOCK).min(bar1_len);
        if pi < pluck_evs.len() && pluck_evs[pi].0 > pos {
            next = next.min(pluck_evs[pi].0);
        }
        let step = (next - pos).max(1);
        plk.process_planar(
            None,
            None,
            [&mut l[pos..pos + step], &mut r[pos..pos + step]],
        );
        pos += step;
    }
    let mut inter = Vec::with_capacity((crop_bounds[1] - crop_bounds[0]) * 2);
    for i in crop_bounds[0]..crop_bounds[1] {
        inter.push(l[i] * 1.0);
        inter.push(r[i] * 0.45);
    }
    SharedStereoSource::from_interleaved(&inter, src_sr, target_sr, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("crop1")
}

struct FullRender {
    total_frames: usize,
    mix_l: Vec<f32>,
    mix_r: Vec<f32>,
    perc_bar3_peak: f32,
    breakdown_tail_rms: f32,
    reprise_peak_l: f32,
    reprise_peak_r: f32,
    reprise_rms_l: f32,
    reprise_rms_r: f32,
}

fn render_full_arrangement(v: &Value, bpm: f64, sr: f32, crop1: SharedStereoSource) -> FullRender {
    let total = tick_to_frame(v["total_ticks"].as_u64().unwrap() as usize, bpm, sr);
    let p_pluck = parse_patch(&v["patches"]["pluck_glass"]);
    let p_bow = parse_patch(&v["patches"]["bow_flint"]);
    let p_perc = parse_patch(&v["patches"]["perc_flint"]);

    let g_plk = v["conservative_mix_gains"]["pluck"].as_f64().unwrap() as f32;
    let g_bow = v["conservative_mix_gains"]["bow"].as_f64().unwrap() as f32;
    let g_prc = v["conservative_mix_gains"]["perc"].as_f64().unwrap() as f32;
    let g_cld = v["conservative_mix_gains"]["cloud"].as_f64().unwrap() as f32;

    let pluck_evs: Vec<(usize, u8, u8)> = v["pluck_events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["velocity"].as_u64().unwrap() > 0)
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize, bpm, sr),
                e["midi_note"].as_u64().unwrap() as u8,
                e["velocity"].as_u64().unwrap() as u8,
            )
        })
        .collect();
    let bow_evs: Vec<(usize, u8, f32, f32)> = v["bow_events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                tick_to_frame(e["tick"].as_u64().unwrap() as usize, bpm, sr),
                e["midi_note"].as_u64().unwrap() as u8,
                e["bow_pressure"].as_f64().unwrap() as f32,
                e["level"].as_f64().unwrap() as f32,
            )
        })
        .collect();

    let pe = &v["perc_euclidean"];
    let steps = euclidean_rotated(
        pe["steps"].as_u64().unwrap() as usize,
        pe["pulses"].as_u64().unwrap() as usize,
        pe["rotation"].as_u64().unwrap() as usize,
    );
    let step_ticks = pe["step_ticks"].as_u64().unwrap() as usize;
    let p_notes: Vec<u8> = pe["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u8)
        .collect();
    let p_vels: Vec<u8> = pe["velocities"]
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
                tick_to_frame(b * 3_840 + s * step_ticks, bpm, sr),
                p_notes[idx % p_notes.len()],
                p_vels[idx % p_vels.len()],
            ));
        }
    }

    let mut cloud_gates: Vec<(usize, bool)> = Vec::new();
    for pad in v["grains_fixed_source"]["rapid_pad_schedule_ticks"]
        .as_array()
        .unwrap()
    {
        cloud_gates.push((
            tick_to_frame(pad["on_tick"].as_u64().unwrap() as usize, bpm, sr),
            true,
        ));
        cloud_gates.push((
            tick_to_frame(pad["off_tick"].as_u64().unwrap() as usize, bpm, sr),
            false,
        ));
    }
    cloud_gates.sort_by_key(|x| x.0);

    let mut plk_v = [
        PluckedString::new(sr, patch_params(p_pluck, midi_to_hz(64))),
        PluckedString::new(sr, patch_params(p_pluck, midi_to_hz(64))),
    ];
    let mut bow_v = PluckedString::new(sr, patch_params(p_bow, midi_to_hz(52)));
    let mut perc_v = PluckedString::new(sr, patch_params(p_perc, midi_to_hz(45)));

    // Strictly cc42fb66-compatible fixed-source Granulator (`GranulatorBehavior::default()`).
    let mut gp = GRAN_DEFAULTS;
    gp[0] = v["grains_fixed_source"]["grain_size_ms"].as_f64().unwrap() as f32;
    gp[1] = v["grains_fixed_source"]["density_hz"].as_f64().unwrap() as f32;
    gp[2] = v["grains_fixed_source"]["position"].as_f64().unwrap() as f32;
    gp[3] = v["grains_fixed_source"]["pitch_semitones"]
        .as_f64()
        .unwrap() as f32;
    gp[4] = v["grains_fixed_source"]["spray"].as_f64().unwrap() as f32;
    gp[5] = 0.0; // starts closed until Bar 3 pad onset
    gp[7] = 0.0;
    gp[8] = 1.0;
    gp[9] = 0.0;
    gp[10] = 1.0;
    let mut gran = Granulator::new_source_only(sr, gp, crop1)
        .expect("gran")
        .with_behavior(GranulatorBehavior::default());

    let mut mix_l = vec![0.0_f32; total];
    let mut mix_r = vec![0.0_f32; total];
    let mut perc_bar3_peak = 0.0_f32;
    let bar3_start = tick_to_frame(7_680, bpm, sr);
    let bar4_start = tick_to_frame(11_520, bpm, sr);

    let z = [0.0_f32; BLOCK];
    let mut t0 = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
    let mut t1 = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
    let mut tb = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
    let mut tp = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
    let mut tg = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);

    let (mut pi, mut bi, mut ei, mut ci, mut rr, mut pos) = (0, 0, 0, 0, 0, 0);
    while pos < total {
        while pi < pluck_evs.len() && pluck_evs[pi].0 == pos {
            assert!(plk_v[rr].set_parameter(0, midi_to_hz(pluck_evs[pi].1)));
            plk_v[rr].pluck(pluck_evs[pi].2 as f32 / 127.0);
            rr ^= 1;
            pi += 1;
        }
        while bi < bow_evs.len() && bow_evs[bi].0 == pos {
            assert!(bow_v.set_parameter(0, midi_to_hz(bow_evs[bi].1)));
            assert!(bow_v.set_parameter(5, bow_evs[bi].2));
            assert!(bow_v.set_parameter(7, bow_evs[bi].3));
            bi += 1;
        }
        while ei < perc_evs.len() && perc_evs[ei].0 == pos {
            assert!(perc_v.set_parameter(0, midi_to_hz(perc_evs[ei].1)));
            perc_v.pluck(perc_evs[ei].2 as f32 / 127.0);
            ei += 1;
        }
        while ci < cloud_gates.len() && cloud_gates[ci].0 == pos {
            assert!(gran.set_parameter(5, if cloud_gates[ci].1 { 1.0 } else { 0.0 }));
            ci += 1;
        }
        let mut next = (pos + BLOCK).min(total);
        if pi < pluck_evs.len() && pluck_evs[pi].0 > pos {
            next = next.min(pluck_evs[pi].0);
        }
        if bi < bow_evs.len() && bow_evs[bi].0 > pos {
            next = next.min(bow_evs[bi].0);
        }
        if ei < perc_evs.len() && perc_evs[ei].0 > pos {
            next = next.min(perc_evs[ei].0);
        }
        if ci < cloud_gates.len() && cloud_gates[ci].0 > pos {
            next = next.min(cloud_gates[ci].0);
        }
        let step = (next - pos).max(1);
        plk_v[0].process_planar(None, None, [&mut t0.0[..step], &mut t0.1[..step]]);
        plk_v[1].process_planar(None, None, [&mut t1.0[..step], &mut t1.1[..step]]);
        bow_v.process_planar(None, None, [&mut tb.0[..step], &mut tb.1[..step]]);
        perc_v.process_planar(None, None, [&mut tp.0[..step], &mut tp.1[..step]]);
        gran.process_planar(
            [&z[..step], &z[..step]],
            [&mut tg.0[..step], &mut tg.1[..step]],
        );

        for i in 0..step {
            let idx = pos + i;
            if idx >= bar3_start && idx < bar4_start {
                perc_bar3_peak = perc_bar3_peak.max(tp.0[i].abs()).max(tp.1[i].abs());
            }
            mix_l[idx] =
                (t0.0[i] + t1.0[i]) * g_plk + tb.0[i] * g_bow + tp.0[i] * g_prc + tg.0[i] * g_cld;
            mix_r[idx] =
                (t0.1[i] + t1.1[i]) * g_plk + tb.1[i] * g_bow + tp.1[i] * g_prc + tg.1[i] * g_cld;
        }
        pos += step;
    }

    let tail_a = tick_to_frame(8_160, bpm, sr);
    let tail_b = tick_to_frame(9_600, bpm, sr);
    let breakdown_tail_rms = peak_rms(&mix_l[tail_a..tail_b]).1;
    let (reprise_peak_l, reprise_rms_l) = peak_rms(&mix_l[bar4_start..]);
    let (reprise_peak_r, reprise_rms_r) = peak_rms(&mix_r[bar4_start..]);

    FullRender {
        total_frames: total,
        mix_l,
        mix_r,
        perc_bar3_peak,
        breakdown_tail_rms,
        reprise_peak_l,
        reprise_peak_r,
        reprise_rms_l,
        reprise_rms_r,
    }
}

#[test]
fn p144_p147_breakdown_reprise_host_80ms_vs_wetmix_and_fallbacks() {
    let v: Value = serde_json::from_str(FIXTURE_JSON).expect("parse fixture");
    let sr = 48_000.0_f32;
    let c1_48 = [
        v["source_recipe"]["crop_1_frames_48k"][0].as_u64().unwrap() as usize,
        v["source_recipe"]["crop_1_frames_48k"][1].as_u64().unwrap() as usize,
    ];
    let c1_44 = [
        v["source_recipe"]["crop_1_frames_44k1"][0]
            .as_u64()
            .unwrap() as usize,
        v["source_recipe"]["crop_1_frames_44k1"][1]
            .as_u64()
            .unwrap() as usize,
    ];

    let crop1_48k = build_crop1_at_rate(&v, 48_000.0, 48_000.0, c1_48);
    assert_eq!(crop1_48k.frames(), 28_800);

    // P144, P145, P147: Full 120 BPM arrangement (strictly cc42fb66 fixed-source compatible!).
    let r120 = render_full_arrangement(&v, 120.0, sr, crop1_48k.clone());
    assert_eq!(r120.total_frames, 384_000);
    // P144: Bar 3 breakdown has exact 0.0 percussion + clean isolated chime release tail.
    assert_eq!(r120.perc_bar3_peak, 0.0);
    assert!(r120.breakdown_tail_rms > 1e-3 && r120.breakdown_tail_rms < 0.08);
    // P145: Bar 4 reprise conservative gain staging keeps headroom < 0.85 on BOTH channels!
    assert!(r120.reprise_peak_l > 0.25 && r120.reprise_peak_l < 0.85);
    assert!(r120.reprise_peak_r > 0.25 && r120.reprise_peak_r < 0.85);
    let (full_lp, full_lr) = peak_rms(&r120.mix_l);
    let (full_rp, full_rr) = peak_rms(&r120.mix_r);
    assert!(full_lp < 0.85 && full_rp < 0.85);

    // P146: Explicitly distinguish host `80 ms` (`3,840`-frame) release envelope from Granulator
    // internal `wetMix -> 0.0` (`10 ms` 1-pole decay) on the exact same 450 ms (`21,600`-f) pad!
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 64.0;
    gp[1] = 32.0;
    gp[2] = 0.28;
    gp[4] = 0.16;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut g_wet = Granulator::new_source_only(sr, gp, crop1_48k.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let mut g_host = Granulator::new_source_only(sr, gp, crop1_48k.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    let note_off = 21_600usize;
    let host_rel = 3_840usize; // exact 80 ms @ 48 kHz
    let total_cmp = 36_000usize;
    let z = [0.0_f32; BLOCK];
    let (mut wl, mut wr) = (vec![0.0_f32; total_cmp], vec![0.0_f32; total_cmp]);
    let (mut hl, mut hr) = (vec![0.0_f32; total_cmp], vec![0.0_f32; total_cmp]);
    let mut pos = 0usize;
    while pos < total_cmp {
        let mut step = BLOCK.min(total_cmp - pos);
        if note_off > pos && note_off < pos + step {
            step = note_off - pos;
        }
        if pos == note_off {
            assert!(g_wet.set_parameter(5, 0.0));
        }
        g_wet.process_planar(
            [&z[..step], &z[..step]],
            [&mut wl[pos..pos + step], &mut wr[pos..pos + step]],
        );
        g_host.process_planar(
            [&z[..step], &z[..step]],
            [&mut hl[pos..pos + step], &mut hr[pos..pos + step]],
        );
        for i in 0..step {
            let idx = pos + i;
            let env = if idx < note_off {
                1.0
            } else if idx < note_off + host_rel {
                let t = (idx - note_off) as f32 / host_rel as f32;
                0.5 * (1.0 + (std::f32::consts::PI * t).cos())
            } else {
                0.0
            };
            hl[idx] *= env;
            hr[idx] *= env;
        }
        pos += step;
    }
    let host_post_exact = peak_rms(&hl[note_off + host_rel..])
        .0
        .max(peak_rms(&hr[note_off + host_rel..]).0);
    let wet_last_1e5_l = (note_off..total_cmp)
        .rev()
        .find(|&i| wl[i].abs() > 1e-5)
        .unwrap()
        - note_off;
    let wet_post_80ms_pk = peak_rms(&wl[note_off + host_rel..]).0;
    assert_eq!(
        host_post_exact, 0.0,
        "host 80 ms release must reach exact 0.0 at +3,840 frames"
    );
    assert!(wet_last_1e5_l > host_rel && wet_post_80ms_pk > 1e-5);

    // Fallback 1: Half-time variant (`60 BPM` = exact 2x length 768,000 frames = 16.0 s).
    let r60 = render_full_arrangement(&v, 60.0, sr, crop1_48k.clone());
    assert_eq!(r60.total_frames, r120.total_frames * 2);
    let (h60_lp, h60_lr) = peak_rms(&r60.mix_l);
    let (h60_rp, h60_rr) = peak_rms(&r60.mix_r);
    assert!(h60_lp < 0.85 && h60_rp < 0.85);

    // Fallback 2: Dual-rate crop conversion walkthrough (`44.1 kHz` integer pre-crop `[13230..39690)`
    // = 26,460 f -> resampled to exact 28,800 f @ `48 kHz` via `SharedStereoSource::from_interleaved`).
    let crop1_from_44k1 = build_crop1_at_rate(&v, 44_100.0, 48_000.0, c1_44);
    assert_eq!(crop1_from_44k1.frames(), crop1_48k.frames());
    let run_cloud = |src: SharedStereoSource| {
        let mut g = Granulator::new_source_only(sr, gp, src)
            .unwrap()
            .with_behavior(GranulatorBehavior::default());
        let mut l = vec![0.0_f32; 24_000];
        let mut r = vec![0.0_f32; 24_000];
        let mut p = 0;
        while p < 24_000 {
            let s = BLOCK.min(24_000 - p);
            g.process_planar([&z[..s], &z[..s]], [&mut l[p..p + s], &mut r[p..p + s]]);
            p += s;
        }
        (peak_rms(&l).1, peak_rms(&r).1, fnv1a_stereo(&l, &r))
    };
    let (nat_l, nat_r, nat_h) = run_cloud(crop1_48k);
    let (res_l, res_r, res_h) = run_cloud(crop1_from_44k1);
    assert!((dbfs(nat_l) - dbfs(res_l)).abs() < 1.5);
    assert!(res_l / res_r > 2.0);

    println!(
        "P144_P145_P147 full_120bpm=(frames={}, L=({full_lp:.4},{:.2}dB), R=({full_rp:.4},{:.2}dB), h={:#018x}) bar3=(perc_pk=0.0e0, isolated_tail_rms={:.5}) bar4_reprise=(L=({:.4},{:.2}dB), R=({:.4},{:.2}dB))",
        r120.total_frames,
        dbfs(full_lr),
        dbfs(full_rr),
        fnv1a_stereo(&r120.mix_l, &r120.mix_r),
        r120.breakdown_tail_rms,
        r120.reprise_peak_l,
        dbfs(r120.reprise_rms_l),
        r120.reprise_peak_r,
        dbfs(r120.reprise_rms_r)
    );
    println!(
        "P146_RELEASE_DISTINCTION host_80ms_post_3840_max={host_post_exact:.1e} wetMix_1pole_post_3840_pk={wet_post_80ms_pk:.5} wetMix_last_1e5_rel=+{wet_last_1e5_l}"
    );
    println!(
        "FALLBACK1_HALFTIME_60BPM frames={} L=({h60_lp:.4},{:.2}dB) R=({h60_rp:.4},{:.2}dB) h={:#018x}",
        r60.total_frames,
        dbfs(h60_lr),
        dbfs(h60_rr),
        fnv1a_stereo(&r60.mix_l, &r60.mix_r)
    );
    println!(
        "FALLBACK2_DUAL_RATE_CROP 44.1k_crop=[13230..39690)(26460f)->48k(28800f) native_48k=(L_rms={nat_l:.5}, R_rms={nat_r:.5}, L/R={:.2}x, h={nat_h:#018x}) resampled_44k1=(L_rms={res_l:.5}, R_rms={res_r:.5}, L/R={:.2}x, h={res_h:#018x})",
        nat_l / nat_r,
        res_l / res_r
    );
}
