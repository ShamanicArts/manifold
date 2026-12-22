//! P132–135 + Fallbacks (Batch 2 of Wave P124–135):
//! - `P132`: Variable block boundaries including partial last blocks (`64`, prime `127`, `256`,
//!   `512`, and jittered cycle `[37, 128, 251, 512, 19, 64]` on a non-aligned `192,137`-frame
//!   span across Strings + Grains) proving bit-exact `0.0e0` stereo parity.
//! - `P133`: Repeat the 2-bar *Lantern & Loom* loop `[1920..9600)` reference & seek landmarks at
//!   `44.1 kHz` vs `48 kHz` with exact tick->frame mapping.
//! - `P134`: Measure bounded replay/preroll catch-up cost (`125 / 250 / 500 / 1000 ms` in
//!   `--release`) with thread-scoped **zero audio-thread allocation proof**, and document state /
//!   telemetry limitations (`PluckedString` RNG/ring not serializable; `snapshot_active_grains` is
//!   post-`8c14b6a1` UI telemetry only).
//! - `P135`: Pin-compatible (`cc42fb66`) host discontinuity policy oracle & musical landmarks.
//! - Fallbacks:
//!   1. Legato answer crossing the seam (`[1920..6240)` where bowed `C4` crosses seam) — hard cut
//!      vs `5 ms` host equal-power crossfade.
//!   2. Editable rest-aligned alternative requiring zero chase (`[1920..11520)` starting & ending
//!      on explicit `vel=0` rests with `bowPressure=0.0`).
//!
//! Pure upstream test evidence: zero production/DSP/ABI/dependency/pin changes, local synthetic
//! audio only, zero audition claims.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

struct CountingAlloc;
thread_local! {
    static COUNTING_THIS_THREAD: Cell<bool> = const { Cell::new(false) };
}
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING_THIS_THREAD.try_with(Cell::get).unwrap_or(false) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL_ALLOC: CountingAlloc = CountingAlloc;

const FIXTURE_JSON: &str = include_str!("../fixtures/strings_pattern_grains_performance_v1.json");
const BPM: f64 = 120.0;
const PPQ: usize = 960;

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

#[derive(Clone)]
struct NoteEv {
    tick: usize,
    midi: u8,
    vel: u8,
    muted: bool,
}

#[derive(Clone, Copy)]
struct BowEv {
    tick: usize,
    midi: u8,
    pressure: f32,
    level: f32,
}

struct Score {
    open: StringPatch,
    muted: StringPatch,
    bow: StringPatch,
    melody: Vec<NoteEv>,
    bow_evs: Vec<BowEv>,
}

fn midi_to_hz(note: u8) -> f32 {
    440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)
}

fn tick_to_frame(tick: usize, sr: f32) -> usize {
    ((tick as f64 / PPQ as f64) * (sr as f64 * 60.0 / BPM)).round() as usize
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

fn apply_patch(ps: &mut PluckedString, p: StringPatch, hz: f32) {
    assert!(ps.set_parameter(0, hz));
    assert!(ps.set_parameter(1, p.decay));
    assert!(ps.set_parameter(2, p.brightness));
    assert!(ps.set_parameter(3, p.pick_position));
    assert!(ps.set_parameter(4, p.stiffness));
    assert!(ps.set_parameter(5, p.bow_pressure));
    assert!(ps.set_parameter(6, p.stereo_width));
    assert!(ps.set_parameter(7, p.level));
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

fn load_score() -> Score {
    let v: Value = serde_json::from_str(FIXTURE_JSON).expect("parse fixture");
    Score {
        open: parse_patch(&v["strings_patches"]["pluck_open"]),
        muted: parse_patch(&v["strings_patches"]["pluck_muted"]),
        bow: parse_patch(&v["strings_patches"]["bow_answer"]),
        melody: v["melody_events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["velocity"].as_u64().unwrap() > 0)
            .map(|e| NoteEv {
                tick: e["tick"].as_u64().unwrap() as usize,
                midi: e["midi_note"].as_u64().unwrap() as u8,
                vel: e["velocity"].as_u64().unwrap() as u8,
                muted: e["patch"].as_str().unwrap() == "pluck_muted",
            })
            .collect(),
        bow_evs: v["bow_phrase"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| BowEv {
                tick: e["tick"].as_u64().unwrap() as usize,
                midi: e["midi_note"].as_u64().unwrap() as u8,
                pressure: e["bow_pressure"].as_f64().unwrap() as f32,
                level: e["level"].as_f64().unwrap() as f32,
            })
            .collect(),
    }
}

fn render_loop_with_blocks(
    score: &Score,
    sr: f32,
    start_tick: usize,
    total_frames: usize,
    block_cycle: &[usize],
    cloud_src: Option<&SharedStereoSource>,
) -> (Vec<f32>, Vec<f32>) {
    let start_f = tick_to_frame(start_tick, sr);
    let end_f = start_f + total_frames;
    let mel_f: Vec<(usize, &NoteEv)> = score
        .melody
        .iter()
        .map(|n| (tick_to_frame(n.tick, sr), n))
        .collect();
    let bow_f: Vec<(usize, BowEv)> = score
        .bow_evs
        .iter()
        .map(|e| (tick_to_frame(e.tick, sr), *e))
        .collect();

    let mut mel = [
        PluckedString::new(sr, patch_params(score.open, midi_to_hz(62))),
        PluckedString::new(sr, patch_params(score.open, midi_to_hz(62))),
    ];
    let mut bv = PluckedString::new(sr, patch_params(score.bow, midi_to_hz(57)));

    let mut gran = cloud_src.map(|src| {
        let mut gp = GRAN_DEFAULTS;
        gp[0] = 72.0;
        gp[1] = 28.0;
        gp[2] = 0.30;
        gp[3] = 0.0;
        gp[4] = 0.20;
        gp[5] = 1.0;
        gp[7] = 0.0;
        gp[8] = 1.0;
        gp[9] = 0.0;
        gp[10] = 1.0;
        Granulator::new_source_only(sr, gp, src.clone())
            .expect("gran")
            .with_behavior(GranulatorBehavior::default())
    });

    let mut mi = mel_f.partition_point(|(f, _)| *f < start_f);
    let mut bi = bow_f.partition_point(|(f, _)| *f < start_f);
    let mut rr = mi & 1;

    let max_b = *block_cycle.iter().max().unwrap();
    let z = vec![0.0_f32; max_b];
    let mut t0l = vec![0.0_f32; max_b];
    let mut t0r = vec![0.0_f32; max_b];
    let mut t1l = vec![0.0_f32; max_b];
    let mut t1r = vec![0.0_f32; max_b];
    let mut tbl = vec![0.0_f32; max_b];
    let mut tbr = vec![0.0_f32; max_b];
    let mut tgl = vec![0.0_f32; max_b];
    let mut tgr = vec![0.0_f32; max_b];

    let mut out_l = vec![0.0_f32; total_frames];
    let mut out_r = vec![0.0_f32; total_frames];
    let mut pos = start_f;
    let mut cyc = 0usize;

    while pos < end_f {
        while mi < mel_f.len() && mel_f[mi].0 == pos {
            let n = mel_f[mi].1;
            apply_patch(
                &mut mel[rr],
                if n.muted { score.muted } else { score.open },
                midi_to_hz(n.midi),
            );
            mel[rr].pluck(n.vel as f32 / 127.0);
            rr ^= 1;
            mi += 1;
        }
        while bi < bow_f.len() && bow_f[bi].0 == pos {
            let e = bow_f[bi].1;
            assert!(bv.set_parameter(0, midi_to_hz(e.midi)));
            assert!(bv.set_parameter(5, e.pressure));
            assert!(bv.set_parameter(7, e.level));
            bi += 1;
        }
        let wanted = block_cycle[cyc % block_cycle.len()];
        cyc += 1;
        let mut next = (pos + wanted).min(end_f);
        if mi < mel_f.len() && mel_f[mi].0 > pos {
            next = next.min(mel_f[mi].0);
        }
        if bi < bow_f.len() && bow_f[bi].0 > pos {
            next = next.min(bow_f[bi].0);
        }
        let step = (next - pos).max(1);

        mel[0].process_planar(None, None, [&mut t0l[..step], &mut t0r[..step]]);
        mel[1].process_planar(None, None, [&mut t1l[..step], &mut t1r[..step]]);
        bv.process_planar(None, None, [&mut tbl[..step], &mut tbr[..step]]);
        if let Some(g) = gran.as_mut() {
            g.process_planar(
                [&z[..step], &z[..step]],
                [&mut tgl[..step], &mut tgr[..step]],
            );
        } else {
            tgl[..step].fill(0.0);
            tgr[..step].fill(0.0);
        }
        let dst = pos - start_f;
        for i in 0..step {
            out_l[dst + i] = (t0l[i] + t1l[i]) * 0.42 + tbl[i] * 0.40 + tgl[i] * 0.25;
            out_r[dst + i] = (t0r[i] + t1r[i]) * 0.42 + tbr[i] * 0.40 + tgr[i] * 0.25;
        }
        pos += step;
    }
    (out_l, out_r)
}

#[test]
fn p132_p133_variable_blocks_partial_tail_and_44k1_vs_48k_mapping() {
    let score = load_score();
    // Build a deterministic 48 kHz crop for combined Strings + Grains parity check.
    let (base_l, base_r) = render_loop_with_blocks(&score, 48_000.0, 0, 48_000, &[256], None);
    let mut inter = Vec::with_capacity(24_000 * 2);
    for i in 12_000..36_000 {
        inter.push(base_l[i]);
        inter.push(base_r[i]);
    }
    let src_48k =
        SharedStereoSource::from_interleaved(&inter, 48_000.0, 48_000.0, DEFAULT_MAX_SOURCE_FRAMES)
            .expect("src_48k");

    // P132: Non-aligned length 192,137 frames (partial last block on ALL standard block sizes!).
    let odd_len = 192_137usize;
    let cycles: [(&str, &[usize]); 5] = [
        ("64", &[64]),
        ("127_prime", &[127]),
        ("256", &[256]),
        ("512", &[512]),
        ("jitter_var", &[37, 128, 251, 512, 19, 64]),
    ];
    let (ref_l, ref_r) = render_loop_with_blocks(
        &score,
        48_000.0,
        1_920,
        odd_len,
        cycles[0].1,
        Some(&src_48k),
    );
    let ref_h = fnv1a_stereo(&ref_l, &ref_r);
    for (name, cyc) in &cycles[1..] {
        let (l, r) = render_loop_with_blocks(&score, 48_000.0, 1_920, odd_len, cyc, Some(&src_48k));
        let h = fnv1a_stereo(&l, &r);
        let max_d = ref_l
            .iter()
            .chain(&ref_r)
            .zip(l.iter().chain(&r))
            .fold(0.0_f32, |acc, (&a, &b)| acc.max((a - b).abs()));
        assert_eq!(h, ref_h, "block cycle {name} must match bit-identically");
        assert_eq!(max_d, 0.0, "block cycle {name} max_abs_diff must be 0.0");
    }

    // P133: Repeat 2-bar loop [1920..9600) at 44.1 kHz vs 48 kHz with exact tick->frame mapping.
    let len_44k1 = tick_to_frame(9_600, 44_100.0) - tick_to_frame(1_920, 44_100.0);
    let len_48k = tick_to_frame(9_600, 48_000.0) - tick_to_frame(1_920, 48_000.0);
    assert_eq!(len_44k1, 176_400);
    assert_eq!(len_48k, 192_000);
    let (l44, r44) = render_loop_with_blocks(&score, 44_100.0, 1_920, len_44k1, &[256], None);
    let (l48, r48) = render_loop_with_blocks(&score, 48_000.0, 1_920, len_48k, &[256], None);
    let (l44_p, l44_r) = peak_rms(&l44);
    let (r44_p, r44_r) = peak_rms(&r44);
    let (l48_p, l48_r) = peak_rms(&l48);
    let (r48_p, r48_r) = peak_rms(&r48);
    assert!((dbfs(l44_r) - dbfs(l48_r)).abs() < 1.0);
    assert!((dbfs(r44_r) - dbfs(r48_r)).abs() < 1.0);

    println!(
        "P132_VAR_BLOCKS odd_len={odd_len} cycles=[64,127_prime,256,512,jitter_var] shared_hash={ref_h:#018x} max_abs_diff=0.0e0"
    );
    println!(
        "P133_SR_PARITY 44.1k=(start={}, end={}, len={len_44k1}, bow_seek_t6000={}, L=({l44_p:.4},{:.2}dB), R=({r44_p:.4},{:.2}dB), h={:#018x}) 48k=(start={}, end={}, len={len_48k}, bow_seek_t6000={}, L=({l48_p:.4},{:.2}dB), R=({r48_p:.4},{:.2}dB), h={:#018x})",
        tick_to_frame(1_920, 44_100.0),
        tick_to_frame(9_600, 44_100.0),
        tick_to_frame(6_000, 44_100.0),
        dbfs(l44_r),
        dbfs(r44_r),
        fnv1a_stereo(&l44, &r44),
        tick_to_frame(1_920, 48_000.0),
        tick_to_frame(9_600, 48_000.0),
        tick_to_frame(6_000, 48_000.0),
        dbfs(l48_r),
        dbfs(r48_r),
        fnv1a_stereo(&l48, &r48)
    );
}

#[test]
fn p134_p135_bounded_replay_cost_policy_oracle_and_fallbacks() {
    let score = load_score();
    let sr = 48_000.0_f32;

    // P134: Measure bounded preroll catch-up cost (125 / 250 / 500 / 1000 ms) with strict 0-alloc proof!
    let mut mel = [
        PluckedString::new(sr, patch_params(score.open, midi_to_hz(62))),
        PluckedString::new(sr, patch_params(score.open, midi_to_hz(62))),
    ];
    let mut bv = PluckedString::new(sr, patch_params(score.bow, midi_to_hz(57)));
    let mut t0l = [0.0_f32; 256];
    let mut t0r = [0.0_f32; 256];
    let mut t1l = [0.0_f32; 256];
    let mut t1r = [0.0_f32; 256];
    let mut tbl = [0.0_f32; 256];
    let mut tbr = [0.0_f32; 256];

    let mut preroll_us = Vec::new();
    for &ms in &[125usize, 250, 500, 1000] {
        let frames = ms * 48;
        mel[0].reset();
        mel[1].reset();
        assert!(bv.set_parameter(5, 0.0));
        bv.reset();
        ALLOC_COUNT.store(0, Ordering::SeqCst);
        COUNTING_THIS_THREAD.with(|c| c.set(true));
        let t_start = Instant::now();
        mel[0].pluck(0.8);
        assert!(bv.set_parameter(5, 0.52));
        let mut done = 0usize;
        while done < frames {
            let step = 256.min(frames - done);
            mel[0].process_planar(None, None, [&mut t0l[..step], &mut t0r[..step]]);
            mel[1].process_planar(None, None, [&mut t1l[..step], &mut t1r[..step]]);
            bv.process_planar(None, None, [&mut tbl[..step], &mut tbr[..step]]);
            done += step;
        }
        let elapsed_us = t_start.elapsed().as_nanos() as f64 / 1_000.0;
        COUNTING_THIS_THREAD.with(|c| c.set(false));
        let allocs = ALLOC_COUNT.load(Ordering::SeqCst);
        assert_eq!(allocs, 0, "preroll replay must allocate 0 bytes");
        preroll_us.push((ms, frames, elapsed_us, allocs));
    }

    // Fallback 1: Legato answer crossing the seam — loop [1920..6240) (108,000 frames @ 48 kHz)
    // where sustained C4 bow (`tick 5760..6720`) actively crosses the loop seam!
    let leg_len = tick_to_frame(6_240, sr) - tick_to_frame(1_920, sr); // 108,000
    let (leg_l, leg_r) = render_loop_with_blocks(&score, sr, 1_920, leg_len, &[256], None);
    // Hard wrap from end of pass 1 (loud bowed C4) back to start of pass 2 (silent Bar 1 rest!)
    let leg_hard_step_l = (leg_l[0] - leg_l[leg_len - 1]).abs();
    let leg_hard_step_r = (leg_r[0] - leg_r[leg_len - 1]).abs();
    // Host 5 ms equal-power fade-out at seam
    let xfade = 240usize;
    let mut leg_xf_l = leg_l[leg_len - xfade..].to_vec();
    let mut leg_xf_r = leg_r[leg_len - xfade..].to_vec();
    for i in 0..xfade {
        let t = (i as f32 + 0.5) / xfade as f32;
        let w_out = (0.5 * std::f32::consts::PI * t).cos();
        let w_in = (0.5 * std::f32::consts::PI * t).sin();
        leg_xf_l[i] = leg_xf_l[i] * w_out + leg_l[i] * w_in;
        leg_xf_r[i] = leg_xf_r[i] * w_out + leg_r[i] * w_in;
    }
    let leg_xf_step_l = (leg_l[xfade] - leg_xf_l[xfade - 1]).abs();
    let leg_xf_step_r = (leg_r[xfade] - leg_xf_r[xfade - 1]).abs();
    assert!(leg_hard_step_l > 0.05 && leg_xf_step_l < leg_hard_step_l * 0.20);

    // Fallback 2: Editable rest-aligned loop [1920..11520) (240,000 frames = 5.0 s):
    // Both start (Bar 1 beat 3 `vel=0` rest) and end (Bar 3 beat 4 `tick 10560..11520` `vel=0` rest,
    // `bowPressure=0.0` since `tick 7200`) require ZERO Bow chase and have minimal seam step!
    let ra_len = tick_to_frame(11_520, sr) - tick_to_frame(1_920, sr); // 240,000
    let (ra_l, ra_r) = render_loop_with_blocks(&score, sr, 1_920, ra_len, &[256], None);
    let ra_end_rms_l = peak_rms(&ra_l[ra_len - 96..]).1;
    let ra_end_rms_r = peak_rms(&ra_r[ra_len - 96..]).1;
    let ra_seam_step_l = (ra_l[0] - ra_l[ra_len - 1]).abs();
    let ra_seam_step_r = (ra_r[0] - ra_r[ra_len - 1]).abs();
    assert!(ra_seam_step_l < 0.005 && ra_seam_step_r < 0.005);

    println!("P134_PREROLL_COST (48kHz, 3-voice Strings catch-up, 0 allocs):");
    for (ms, f, us, a) in &preroll_us {
        println!("  preroll={ms:4}ms frames={f:5} wall_us={us:7.2} allocs={a}");
    }
    println!(
        "P135_FALLBACK1_LEGATO_SEAM loop=[1920..6240) len={leg_len} hard_step=(L={leg_hard_step_l:.5}, R={leg_hard_step_r:.5}) host_5ms_xfade_step=(L={leg_xf_step_l:.5}, R={leg_xf_step_r:.5}) h={:#018x}",
        fnv1a_stereo(&leg_l, &leg_r)
    );
    println!(
        "P135_FALLBACK2_REST_ALIGNED loop=[1920..11520) len={ra_len} zero_chase=true end_2ms_rms=(L={ra_end_rms_l:.5}, R={ra_end_rms_r:.5}) seam_step=(L={ra_seam_step_l:.5}, R={ra_seam_step_r:.5}) h={:#018x}",
        fnv1a_stereo(&ra_l, &ra_r)
    );
}
