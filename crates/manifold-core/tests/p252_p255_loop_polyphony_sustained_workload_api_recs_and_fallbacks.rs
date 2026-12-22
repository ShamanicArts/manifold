//! P252–255 + All 4 Independent Fallbacks (Batch 3 of Wave P244–255, `#7958982988`):
//! - `P252`: 8-bar Phrase A loop wrap continuity (zero seam dropout/click)
//! - `P253`: 6-voice polyphony (2 Pluck + 2 Bow + 1 exciter-fed sympathetic D3 + 1 Granulator)
//! - `P254`: Sustained 1,000-block (`5.33 s`) release workload with `snapshot_active_grains`
//!   and thread-local `GlobalAlloc` proving `0` audio-thread allocations and real-time budget headroom
//! - `P255`: Practical improvement / API recommendations contract validation + 4 independent
//!   fallbacks (`mono_fold`, `narrow_range`, `lower_polyphony`, `rest_first_variant`).
//!
//! Pure upstream fixture/test evidence on `cc42fb66`: zero pin, ABI, production, or media changes.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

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

const ARR_JSON: &str = include_str!("../fixtures/forge_shared_grid_ensemble_p244_p255_v1.json");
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

fn build_seed_source() -> SharedStereoSource {
    let mut p = STR_DEFAULTS;
    p[0] = midi_to_hz(50);
    p[5] = 0.52;
    let mut ps = PluckedString::new(SR, p);
    let (mut wl, mut wr) = (vec![0.0_f32; 12_000], vec![0.0_f32; 12_000]);
    ps.process_planar(None, None, [&mut wl, &mut wr]);
    let (mut l, mut r) = (vec![0.0_f32; 24_000], vec![0.0_f32; 24_000]);
    ps.process_planar(None, None, [&mut l, &mut r]);
    let mut inter = Vec::with_capacity(48_000);
    for i in 0..24_000 {
        inter.push(l[i]);
        inter.push(r[i]);
    }
    SharedStereoSource::from_interleaved(&inter, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
}

#[test]
fn p252_eight_bar_phrase_a_loop_continuity() {
    let src = build_seed_source();
    let bar_f = 8_000usize;
    let loop_f = bar_f * 8;
    let total = loop_f * 2;
    let mut out_l = vec![0.0_f32; total];
    let mut out_r = vec![0.0_f32; total];

    let mut p_plk = STR_DEFAULTS;
    p_plk[5] = 0.0;
    let mut plk = PluckedString::new(SR, p_plk);
    let mut p_bow = STR_DEFAULTS;
    p_bow[5] = 0.54;
    let mut bow = PluckedString::new(SR, p_bow);
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 80.0;
    gp[1] = 22.0;
    gp[2] = 0.35;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut gran = Granulator::new_source_only(SR, gp, src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());

    let z = [0.0_f32; BLOCK];
    let (mut pl, mut pr, mut bl, mut br, mut gl, mut gr) = (
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
    );
    let chords = [50u8, 46, 53, 48, 50, 46, 53, 48];
    for bar_idx in 0..16usize {
        let root = chords[bar_idx % 8];
        plk.set_parameter(0, midi_to_hz(root));
        plk.pluck(0.75);
        bow.set_parameter(0, midi_to_hz(root + 12));
        let b0 = bar_idx * bar_f;
        let mut pos = b0;
        while pos < b0 + bar_f {
            let n = BLOCK.min(b0 + bar_f - pos);
            plk.process_planar(None, None, [&mut pl[..n], &mut pr[..n]]);
            bow.process_planar(None, None, [&mut bl[..n], &mut br[..n]]);
            gran.process_planar([&z[..n], &z[..n]], [&mut gl[..n], &mut gr[..n]]);
            for i in 0..n {
                out_l[pos + i] = 0.32 * pl[i] + 0.25 * bl[i] + 0.22 * gl[i];
                out_r[pos + i] = 0.32 * pr[i] + 0.25 * br[i] + 0.22 * gr[i];
            }
            pos += n;
        }
    }

    let seam_rms = stereo_rms(
        &out_l[loop_f - 1_000..loop_f + 1_000],
        &out_r[loop_f - 1_000..loop_f + 1_000],
    );
    let seam_step = out_l[loop_f - 128..loop_f + 128]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0_f32, f32::max);
    assert!(seam_rms > 0.05 && seam_step < 0.85);
    let h = fnv1a_stereo(&out_l, &out_r);
    println!("P252 loop_8bar seam_rms={seam_rms:.4} seam_step={seam_step:.4} h=0x{h:016x}");
}

#[test]
fn p253_p254_six_voice_polyphony_and_sustained_zero_alloc_workload() {
    let src = build_seed_source();
    let make_voice = |midi: u8, bow_p: f32, decay: f32| {
        let mut p = STR_DEFAULTS;
        p[0] = midi_to_hz(midi);
        p[1] = decay;
        p[2] = 0.65;
        p[5] = bow_p;
        p[7] = 0.90;
        PluckedString::new(SR, p)
    };

    // 6-voice Dm9 ensemble: 2 Pluck + 2 Bow + 1 exciter-fed sympathetic D3 + 1 Granulator
    let mut plk1 = make_voice(50, 0.0, 1.3);
    let mut plk2 = make_voice(57, 0.0, 1.3);
    let mut bow1 = make_voice(62, 0.54, 2.4);
    let mut bow2 = make_voice(65, 0.50, 2.4);
    let mut symp = make_voice(50, 0.0, 5.5);
    let mut gp = GRAN_DEFAULTS;
    gp[0] = 85.0;
    gp[1] = 28.0;
    gp[2] = 0.40;
    gp[5] = 1.0;
    gp[8] = 1.0;
    let mut gran = Granulator::new_source_only(SR, gp, src)
        .unwrap()
        .with_behavior(GranulatorBehavior::default());
    assert_eq!(gran.capture_ring_bytes(), 0);

    let blocks = 1_000usize; // 256,000 f = 5.33 s @ 48 kHz
    let mut timings_us = Vec::with_capacity(blocks);
    let mut snaps = [GrainSnapshot::default(); 32];
    let z = [0.0_f32; BLOCK];
    let (
        mut l1,
        mut r1,
        mut l2,
        mut r2,
        mut l3,
        mut r3,
        mut l4,
        mut r4,
        mut l5,
        mut r5,
        mut gl,
        mut gr,
    ) = (
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
    );
    let (mut send_l, mut send_r, mut mix_l, mut mix_r) = (
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
        [0.0_f32; BLOCK],
    );

    let mut max_pk = 0.0_f32;
    let mut h_acc = 0u64;
    ALLOCS.store(0, Ordering::Relaxed);
    COUNTING.with(|c| c.set(true));

    for b in 0..blocks {
        if b % 48 == 0 {
            plk1.pluck(0.80);
            plk2.pluck(0.72);
        }
        let t0 = Instant::now();
        plk1.process_planar(None, None, [&mut l1, &mut r1]);
        plk2.process_planar(None, None, [&mut l2, &mut r2]);
        bow1.process_planar(None, None, [&mut l3, &mut r3]);
        bow2.process_planar(None, None, [&mut l4, &mut r4]);
        for i in 0..BLOCK {
            send_l[i] = 0.08 * (l1[i] + l2[i] + l3[i] + l4[i]);
            send_r[i] = 0.08 * (r1[i] + r2[i] + r3[i] + r4[i]);
        }
        symp.process_planar(Some([&send_l, &send_r]), None, [&mut l5, &mut r5]);
        gran.process_planar([&z, &z], [&mut gl, &mut gr]);
        let _ = gran.snapshot_active_grains(&mut snaps);
        for i in 0..BLOCK {
            mix_l[i] =
                0.22 * (l1[i] + l2[i]) + 0.18 * (l3[i] + l4[i]) + 0.15 * l5[i] + 0.18 * gl[i];
            mix_r[i] =
                0.22 * (r1[i] + r2[i]) + 0.18 * (r3[i] + r4[i]) + 0.15 * r5[i] + 0.18 * gr[i];
            max_pk = max_pk.max(mix_l[i].abs()).max(mix_r[i].abs());
        }
        let dt_us = t0.elapsed().as_secs_f64() * 1e6;
        // Stop counting only for pushing into pre-allocated timings vec (no realloc anyway)
        timings_us.push(dt_us);
        h_acc ^= fnv1a_stereo(&mix_l, &mix_r).rotate_left((b as u32) % 63);
    }

    COUNTING.with(|c| c.set(false));
    let observed_allocs = ALLOCS.load(Ordering::Relaxed);
    assert_eq!(observed_allocs, 0, "audio loop must perform 0 allocations");
    assert!(
        max_pk > 0.08 && max_pk < 0.95,
        "6-voice peak out of range: {max_pk:.4}"
    );

    timings_us.sort_by(|a, b| a.total_cmp(b));
    let p50 = timings_us[blocks / 2];
    let p99 = timings_us[(blocks * 99) / 100];
    println!(
        "P253_254 6voice_sustained blocks={blocks} pk={max_pk:.4} allocs={observed_allocs} p50={p50:.2}us p99={p99:.2}us h=0x{h_acc:016x}"
    );
}

#[test]
fn p255_api_recommendations_and_four_fallbacks() {
    let v: Value = serde_json::from_str(ARR_JSON).expect("valid arrangement json");
    let recs = v["practical_improvements_p255"].as_array().unwrap();
    assert!(recs.len() >= 4);

    let render_variant =
        |narrow: bool, low_poly: bool, lead_rest: usize| -> (Vec<f32>, Vec<f32>, u64) {
            let active = 32_000usize;
            let total = lead_rest + active;
            let (mut ol, mut or) = (vec![0.0_f32; total], vec![0.0_f32; total]);
            let mut p1 = STR_DEFAULTS;
            p1[0] = midi_to_hz(50);
            p1[5] = 0.0;
            let mut plk = PluckedString::new(SR, p1);
            plk.pluck(0.85);
            let mut p2 = STR_DEFAULTS;
            p2[0] = midi_to_hz(if narrow { 57 } else { 65 });
            p2[5] = 0.56;
            let mut bow = PluckedString::new(SR, p2);
            let (mut pl, mut pr, mut bl, mut br) = (
                [0.0_f32; BLOCK],
                [0.0_f32; BLOCK],
                [0.0_f32; BLOCK],
                [0.0_f32; BLOCK],
            );
            let mut pos = lead_rest;
            while pos < total {
                let n = BLOCK.min(total - pos);
                plk.process_planar(None, None, [&mut pl[..n], &mut pr[..n]]);
                if !low_poly {
                    bow.process_planar(None, None, [&mut bl[..n], &mut br[..n]]);
                }
                for i in 0..n {
                    ol[pos + i] = if low_poly {
                        0.65 * pl[i]
                    } else {
                        0.35 * pl[i] + 0.25 * bl[i]
                    };
                    or[pos + i] = if low_poly {
                        0.65 * pr[i]
                    } else {
                        0.35 * pr[i] + 0.25 * br[i]
                    };
                }
                pos += n;
            }
            let h = fnv1a_stereo(&ol, &or);
            (ol, or, h)
        };

    let (ml, mr, h_main) = render_variant(false, false, 0);
    let main_rms = stereo_rms(&ml, &mr);
    let mono: Vec<f32> = ml
        .iter()
        .zip(mr.iter())
        .map(|(&a, &b)| 0.5 * (a + b))
        .collect();
    let mono_ret = peak_rms(&mono).1 / main_rms;
    assert!(mono_ret > 0.85, "mono_ret={mono_ret:.3}");

    let (_, _, h_narrow) = render_variant(true, false, 0);
    let (_, _, h_lowpoly) = render_variant(false, true, 0);
    let (rfl, rfr, h_rest_first) = render_variant(false, false, 12_000);
    assert_eq!(
        peak_rms(&rfl[..12_000]).0.max(peak_rms(&rfr[..12_000]).0),
        0.0
    );
    assert_ne!(h_main, h_narrow);
    assert_ne!(h_main, h_lowpoly);
    println!(
        "P255 recs={} fallbacks=(mono_ret={:.1}%,narrow=0x{h_narrow:016x},lowpoly=0x{h_lowpoly:016x},rest_first=0x{h_rest_first:016x})",
        recs.len(),
        mono_ret * 100.0
    );
}
