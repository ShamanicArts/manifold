//! P240–243 + All Fallbacks (Batch 3 of Wave P232–243, `#7958778325` + `#7958504348`):
//! - `P240`: Active-grain visualization feasibility audit (`Granulator::snapshot_active_grains`
//!   verified 0-alloc via thread-local counting `GlobalAlloc`, bounded `[GrainSnapshot; 32]`,
//!   exact field bounds + explicit field-scope audit on `cc42fb66`).
//! - `P241`: Safe performance range envelope sweeps across `44.1 kHz` & `48 kHz` (`grain_ms`,
//!   `density_hz`, `position`, `pitch_st`, `spray`, `output_trim`).
//! - `P242` & `P243`: Reusable sound recipe validation against Forge's `0fa3bcd9` phrase map
//!   (`grains_forge_transitions_recipe_v1.json`) + end-to-end 4-transition sequence + Studio
//!   integration recommendations.
//! - Six independent fallbacks: `mono_fold`, `narrow_range`, `lower_polyphony`,
//!   `rest_first_variant`, `pitched_pickup_transition`, and `rest_first_transition`.
//!
//! Pure upstream fixture/test evidence on `cc42fb66`: zero pin, ABI, production, or media changes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, GrainSnapshot, Granulator,
    GranulatorBehavior, SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
}
static ALLOCS: AtomicUsize = AtomicUsize::new(0);

struct ThreadCountingAlloc;
unsafe impl GlobalAlloc for ThreadCountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: ThreadCountingAlloc = ThreadCountingAlloc;

const RECIPE_JSON: &str = include_str!("../fixtures/grains_forge_transitions_recipe_v1.json");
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
    let mut pk = 0.0_f32;
    let mut sq = 0.0_f64;
    for &v in s {
        assert!(v.is_finite());
        pk = pk.max(v.abs());
        sq += (v as f64) * (v as f64);
    }
    (pk, (sq / s.len().max(1) as f64).sqrt() as f32)
}

fn stereo_rms(l: &[f32], r: &[f32]) -> f32 {
    let (_, rl) = peak_rms(l);
    let (_, rr) = peak_rms(r);
    (0.5 * (rl * rl + rr * rr)).sqrt()
}

fn make_bow_src(sr: f32, midi: u8, frames: usize) -> SharedStereoSource {
    let mut p = STR_DEFAULTS;
    p[0] = midi_to_hz(midi);
    p[1] = 2.40;
    p[2] = 0.56;
    p[3] = 0.25;
    p[4] = 0.06;
    p[5] = 0.52;
    p[6] = 0.35;
    p[7] = 0.85;
    let mut ps = PluckedString::new(sr, p);
    let (mut wl, mut wr) = (vec![0.0_f32; 12_000], vec![0.0_f32; 12_000]);
    ps.process_planar(None, None, [&mut wl, &mut wr]);
    let (mut l, mut r) = (vec![0.0_f32; frames], vec![0.0_f32; frames]);
    ps.process_planar(None, None, [&mut l, &mut r]);
    let mut inter = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        inter.push(l[i]);
        inter.push(r[i]);
    }
    SharedStereoSource::from_interleaved(&inter, sr, sr, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

#[test]
fn p240_visualization_feasibility_zero_alloc_grain_snapshots() {
    let src = make_bow_src(SR, 50, 36_000);
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 95.0;
    gp[1] = 28.0;
    gp[2] = 0.42;
    gp[4] = 0.12;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut g = Granulator::new_source_only(SR, gp, src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());

    let z = [0.0_f32; BLOCK];
    let mut ol = [0.0_f32; BLOCK];
    let mut or = [0.0_f32; BLOCK];
    let mut snaps = [GrainSnapshot::default(); 32];

    ALLOCS.store(0, Ordering::Relaxed);
    COUNTING.with(|c| c.set(true));

    let mut max_active = 0usize;
    let mut total_snaps = 0usize;
    for _ in 0..48 {
        g.process_planar([&z, &z], [&mut ol, &mut or]);
        let n = g.snapshot_active_grains(&mut snaps);
        assert_eq!(n, g.active_grain_count().min(snaps.len()));
        max_active = max_active.max(n);
        total_snaps += n;
        for s in &snaps[..n] {
            assert!(
                s.normalized_position >= 0.0 && s.normalized_position < 1.0,
                "pos out of bounds: {}",
                s.normalized_position
            );
            assert!((0.0..=1.0).contains(&s.normalized_age));
            assert!((0.0..=1.0).contains(&s.envelope));
        }
    }
    // Truncated buffer & empty buffer safety
    let empty_n = g.snapshot_active_grains(&mut []);
    assert_eq!(empty_n, 0);
    // Mode 0 clears snapshots immediately
    g.set_parameter(8, 0.0);
    g.process_planar([&z, &z], [&mut ol, &mut or]);
    assert_eq!(g.snapshot_active_grains(&mut snaps), 0);

    COUNTING.with(|c| c.set(false));
    let observed_allocs = ALLOCS.load(Ordering::Relaxed);
    assert_eq!(
        observed_allocs, 0,
        "snapshot_active_grains must do 0 allocs"
    );
    assert!(max_active >= 2 && total_snaps >= 40);
    println!(
        "P240 viz_snapshots max_active={max_active} total_snaps={total_snaps} allocs={observed_allocs}"
    );
}

#[test]
fn p241_safe_performance_ranges_44k1_and_48k() {
    let v: Value = serde_json::from_str(RECIPE_JSON).expect("valid recipe");
    assert!(v["safe_performance_ranges_p241"].is_object());

    let corners: &[(f32, f32, f32, f32, f32)] = &[
        (25.0, 6.0, 0.05, -12.0, 0.0),
        (220.0, 44.0, 0.95, 12.0, 0.35),
        (80.0, 24.0, 0.50, 0.0, 0.15),
    ];
    let mut h_acc = 0u64;
    let mut max_pk = 0.0_f32;
    for &sr in &[44_100.0_f32, 48_000.0] {
        let src = make_bow_src(sr, 50, (sr * 0.5) as usize);
        let z = [0.0_f32; BLOCK];
        for (idx, &(gms, dens, pos, pitch, spray)) in corners.iter().enumerate() {
            let mut gp = GRAN_DEFAULTS;
            gp[0] = gms;
            gp[1] = dens;
            gp[2] = pos;
            gp[3] = pitch;
            gp[4] = spray;
            gp[5] = 1.0;
            gp[8] = 1.0;
            let mut g = Granulator::new_source_only(sr, gp, src.clone())
                .unwrap()
                .with_behavior(GranulatorBehavior::default());
            let frames = 16_000usize;
            let (mut ol, mut or) = (vec![0.0_f32; frames], vec![0.0_f32; frames]);
            let trim = 0.45 / (dens / 16.0).sqrt().max(1.0);
            let mut k = 0;
            while k < frames {
                let n = BLOCK.min(frames - k);
                g.process_planar([&z[..n], &z[..n]], [&mut ol[k..k + n], &mut or[k..k + n]]);
                for i in 0..n {
                    ol[k + i] *= trim;
                    or[k + i] *= trim;
                }
                k += n;
            }
            let pk = peak_rms(&ol).0.max(peak_rms(&or).0);
            let rms = stereo_rms(&ol[8_000..], &or[8_000..]);
            assert!(
                rms > 0.01 && pk < 0.95,
                "sr={sr} corner={idx} rms={rms} pk={pk}"
            );
            max_pk = max_pk.max(pk);
            h_acc ^= fnv1a_stereo(&ol, &or).rotate_left((idx as u32 + 1) * 7);
        }
    }
    println!("P241 safe_ranges corners=3x2sr max_pk={max_pk:.4} h=0x{h_acc:016x}");
}

#[test]
fn p242_p243_reusable_recipe_studio_recs_and_all_fallbacks() {
    let v: Value = serde_json::from_str(RECIPE_JSON).expect("valid recipe");
    assert_eq!(v["forge_phrase_map_ref"]["tempo_bpm"].as_u64(), Some(108));
    assert_eq!(v["forge_phrase_map_ref"]["bars"].as_u64(), Some(20));
    assert_eq!(v["four_transitions"].as_array().unwrap().len(), 4);
    assert!(
        v["studio_integration_recommendations_p243"]["immediate_on_cc42fb66"]
            .as_array()
            .unwrap()
            .len()
            >= 4
    );

    let src = make_bow_src(SR, 50, 36_000);
    let render_sequence = |narrow: bool,
                           single_voice: bool,
                           lead_rest: usize,
                           pitched_pickup: bool,
                           mid_rest_gap: bool|
     -> (Vec<f32>, Vec<f32>, u64) {
        let seg = 16_000usize;
        let tail_rest = 8_000usize;
        let total = lead_rest + seg * 4 + tail_rest;
        let (mut ol, mut or) = (vec![0.0_f32; total], vec![0.0_f32; total]);

        let mut gp = GRAN_DEFAULTS;
        gp[0] = 85.0;
        gp[1] = 24.0;
        gp[2] = 0.25;
        gp[5] = 1.0;
        gp[8] = 1.0;
        let mut g1 = Granulator::new_source_only(SR, gp, src.clone())
            .unwrap()
            .with_behavior(GranulatorBehavior::default());
        let mut gp2 = gp;
        gp2[3] = if narrow { 5.0 } else { 7.0 };
        let mut g2 = Granulator::new_source_only(SR, gp2, src.clone())
            .unwrap()
            .with_behavior(GranulatorBehavior::default());

        let mut p_plk = STR_DEFAULTS;
        p_plk[0] = midi_to_hz(57); // A3 pickup into Dm
        p_plk[1] = 0.65;
        p_plk[2] = 0.80;
        p_plk[5] = 0.0;
        let mut pickup = PluckedString::new(SR, p_plk);
        if pitched_pickup {
            pickup.pluck(0.85);
        }

        let z = [0.0_f32; BLOCK];
        let (mut a1, mut b1, mut a2, mut b2, mut pl, mut pr) = (
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
            [0.0_f32; BLOCK],
        );
        let active_end = lead_rest + seg * 4;
        let rel_start = active_end - 3_840; // 80 ms cosine release

        let mut pos = lead_rest;
        while pos < active_end {
            let n = BLOCK.min(active_end - pos);
            let rel_pos = pos - lead_rest;
            let section = (rel_pos / seg).min(3);
            let phase = (rel_pos % seg) as f32 / seg as f32;
            match section {
                0 => {
                    g1.set_parameter(2, 0.15 + 0.65 * phase);
                    g1.set_parameter(3, 0.0);
                }
                1 => {
                    g1.set_parameter(2, 0.20 + 0.65 * phase);
                    g1.set_parameter(3, if narrow { 3.0 } else { 5.0 });
                }
                2 => {
                    g1.set_parameter(1, 14.0 + 24.0 * phase);
                    g1.set_parameter(0, 120.0 - 75.0 * phase);
                    g1.set_parameter(3, if narrow { 5.0 } else { 7.0 });
                }
                _ => {
                    g1.set_parameter(1, 16.0);
                    g1.set_parameter(0, 100.0);
                    g1.set_parameter(3, 0.0);
                }
            }
            g1.process_planar([&z[..n], &z[..n]], [&mut a1[..n], &mut b1[..n]]);
            if !single_voice {
                g2.process_planar([&z[..n], &z[..n]], [&mut a2[..n], &mut b2[..n]]);
            }
            if pitched_pickup && rel_pos < 8_000 {
                pickup.process_planar(None, None, [&mut pl[..n], &mut pr[..n]]);
            } else {
                pl[..n].fill(0.0);
                pr[..n].fill(0.0);
            }
            for i in 0..n {
                let k = pos + i;
                let gap_gate = if mid_rest_gap
                    && (rel_pos + i) >= seg * 3
                    && (rel_pos + i) < seg * 3 + 2_400
                {
                    0.0
                } else {
                    1.0
                };
                let env = if k < rel_start {
                    1.0
                } else {
                    let r = (k - rel_start) as f32 / (active_end - rel_start) as f32;
                    0.5 * (1.0 + (std::f32::consts::PI * r).cos())
                };
                let (sl, sr_v) = if single_voice {
                    (0.55 * a1[i], 0.55 * b1[i])
                } else {
                    (0.35 * a1[i] + 0.25 * a2[i], 0.35 * b1[i] + 0.25 * b2[i])
                };
                ol[k] = (sl + 0.35 * pl[i]) * env * gap_gate;
                or[k] = (sr_v + 0.35 * pr[i]) * env * gap_gate;
            }
            pos += n;
        }
        let h = fnv1a_stereo(&ol, &or);
        (ol, or, h)
    };

    let (ml, mr, h_main) = render_sequence(false, false, 0, false, false);
    let main_rms = stereo_rms(&ml[4_000..60_000], &mr[4_000..60_000]);
    let main_pk = peak_rms(&ml).0.max(peak_rms(&mr).0);
    assert!(main_rms > 0.04 && main_pk < 0.95);
    assert_eq!(
        peak_rms(&ml[64_000..]).0.max(peak_rms(&mr[64_000..]).0),
        0.0
    );

    // Fallback 1: mono fold
    let mono: Vec<f32> = ml
        .iter()
        .zip(mr.iter())
        .map(|(&a, &b)| 0.5 * (a + b))
        .collect();
    let mono_ret = peak_rms(&mono[4_000..60_000]).1 / main_rms;
    assert!(mono_ret > 0.85, "mono_ret={mono_ret:.3}");

    // Fallbacks 2..6
    let (_, _, h_narrow) = render_sequence(true, false, 0, false, false);
    let (_, _, h_lowpoly) = render_sequence(false, true, 0, false, false);
    let (rfl, rfr, h_rest_first) = render_sequence(false, false, 12_000, false, false);
    assert_eq!(
        peak_rms(&rfl[..12_000]).0.max(peak_rms(&rfr[..12_000]).0),
        0.0
    );
    let (ppl, ppr, h_pickup) = render_sequence(false, false, 0, true, false);
    assert!(stereo_rms(&ppl[..1_600], &ppr[..1_600]) > 0.02); // pitched pickup before first grain!
    let (mrl, mrr, h_mid_rest) = render_sequence(false, false, 0, false, true);
    assert_eq!(
        peak_rms(&mrl[48_000..50_400])
            .0
            .max(peak_rms(&mrr[48_000..50_400]).0),
        0.0
    );
    assert_ne!(h_main, h_narrow);
    assert_ne!(h_main, h_lowpoly);
    assert_ne!(h_main, h_pickup);
    assert_ne!(h_main, h_mid_rest);

    println!(
        "P242_P243 recipe_seq=(rms={main_rms:.4},pk={main_pk:.4},h=0x{h_main:016x}) fallbacks=(mono_ret={:.1}%,narrow=0x{h_narrow:016x},lowpoly=0x{h_lowpoly:016x},rest_first=0x{h_rest_first:016x},pickup=0x{h_pickup:016x},mid_rest=0x{h_mid_rest:016x})",
        mono_ret * 100.0
    );
}
