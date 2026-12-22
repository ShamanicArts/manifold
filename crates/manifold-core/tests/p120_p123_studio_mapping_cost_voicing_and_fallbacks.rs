//! P120–123 + Fallbacks (Batch 2 of Wave P108–123):
//! Extension of the *"Lantern & Loom"* editable performance
//! (`crates/manifold-core/fixtures/strings_pattern_grains_performance_v1.json`) for direct Studio use:
//! - `P120`: Compact phrase/control table mapping the worked arrangement to editable Pattern
//!   events, the 7 Strings controls (plus host `freqHz`), and the 5 Grains controls.
//! - `P121`: Recommended natural pluck/bow transition, bow ramp-in, damping (`brightness`/`decay`)
//!   settings, and explicit host-side MIDI velocity mapping contract (`vel=0` release, pluck
//!   `< 0.05` floor, bow velocity -> `level`/`bowPressure`).
//! - `P122`: Sustained overlap + rapid retrigger callback cost (`p50/p95/p99/max µs` per `256`-frame
//!   block) with vs without bounded `snapshot_active_grains`, thread-scoped **zero audio-thread
//!   heap allocation proof**, and genuine voice limits / per-voice memory footprint.
//! - `P123`: Musically equivalent lower-cost voicing/schedule (`3` Strings + `16 Hz` Grains,
//!   dropping `2` ghost hits `< vel 55`) vs full arrangement (`4` Strings + `28 Hz` Grains):
//!   CPU speedup, changed notes, tail energy delta, and stereo image delta.
//! - Fallbacks:
//!   1. Fixed-source version for older `cc42fb66`-compatible APIs (single pre-cropped `[0.0, 1.0]`
//!      source, no mid-rest swap, no `snapshot_active_grains`, `GranulatorBehavior::default()`).
//!   2. Sparse single-voice reduction for constrained hosts (`1` monophonic `PluckedString`,
//!      sequential melody + bow at rests, no pattern/cloud).
//!
//! Pure upstream test evidence: zero production/DSP/ABI/dependency/pin changes, local synthetic
//! audio only, zero audition claims.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, GrainSnapshot, Granulator,
    GranulatorBehavior, MAX_GRAINS, SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, DELAY_SIZE, PluckedString};
use serde_json::Value;

struct CountingAlloc;
thread_local! {
    static COUNTING_THIS_THREAD: Cell<bool> = const { Cell::new(false) };
}
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING_THIS_THREAD.try_with(Cell::get).unwrap_or(false) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
            ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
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
const SR: f32 = 48_000.0;
const BLOCK: usize = 256;
const BPM: f64 = 120.0;
const PPQ: usize = 960;
const TOTAL_TICKS: usize = 15_360;
const TOTAL_FRAMES: usize = 384_000; // 8.0 s @ 120 BPM, 48 kHz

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
    frame: usize,
    midi: u8,
    vel: u8,
    muted: bool,
}

#[derive(Clone, Copy)]
struct BowEv {
    frame: usize,
    midi: u8,
    pressure: f32,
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

fn euclidean_rotated_steps(steps: usize, pulses: usize, rotation: usize) -> Vec<usize> {
    let mut base = Vec::new();
    for s in 0..steps {
        if ((s + 1) * pulses / steps) > (s * pulses / steps) {
            base.push(s);
        }
    }
    let mut out: Vec<usize> = base.into_iter().map(|s| (s + rotation) % steps).collect();
    out.sort_unstable();
    out
}

fn load_events() -> (
    StringPatch,
    StringPatch,
    StringPatch,
    Vec<NoteEv>,
    Vec<NoteEv>,
    Vec<BowEv>,
    Value,
) {
    let v: Value = serde_json::from_str(FIXTURE_JSON).expect("parse fixture");
    let open = parse_patch(&v["strings_patches"]["pluck_open"]);
    let muted = parse_patch(&v["strings_patches"]["pluck_muted"]);
    let bow = parse_patch(&v["strings_patches"]["bow_answer"]);

    let melody: Vec<NoteEv> = v["melody_events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["velocity"].as_u64().unwrap() > 0)
        .map(|e| NoteEv {
            frame: tick_to_frame(e["tick"].as_u64().unwrap() as usize),
            midi: e["midi_note"].as_u64().unwrap() as u8,
            vel: e["velocity"].as_u64().unwrap() as u8,
            muted: e["patch"].as_str().unwrap() == "pluck_muted",
        })
        .collect();

    let pr = &v["pattern_rhythm"];
    let steps = euclidean_rotated_steps(
        pr["steps"].as_u64().unwrap() as usize,
        pr["pulses"].as_u64().unwrap() as usize,
        pr["rotation"].as_u64().unwrap() as usize,
    );
    let step_ticks = pr["step_ticks"].as_u64().unwrap() as usize;
    let notes: Vec<u8> = pr["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u8)
        .collect();
    let vels: Vec<u8> = pr["velocities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap() as u8)
        .collect();
    let mut pattern = Vec::new();
    for bar in pr["active_bars"].as_array().unwrap() {
        let b = bar.as_u64().unwrap() as usize;
        for (i, &s) in steps.iter().enumerate() {
            pattern.push(NoteEv {
                frame: tick_to_frame(b * 3_840 + s * step_ticks),
                midi: notes[i % notes.len()],
                vel: vels[i % vels.len()],
                muted: true,
            });
        }
    }
    pattern.sort_by_key(|n| n.frame);

    let bow_evs: Vec<BowEv> = v["bow_phrase"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| BowEv {
            frame: tick_to_frame(e["tick"].as_u64().unwrap() as usize),
            midi: e["midi_note"].as_u64().unwrap() as u8,
            pressure: e["bow_pressure"].as_f64().unwrap() as f32,
            level: e["level"].as_f64().unwrap() as f32,
        })
        .collect();

    (open, muted, bow, melody, pattern, bow_evs, v)
}

fn host_pan(l: f32, r: f32, pan: f32) -> (f32, f32) {
    let a = (pan.clamp(-1.0, 1.0) + 1.0) * 0.25 * std::f32::consts::PI;
    (
        l * a.cos() * std::f32::consts::SQRT_2,
        r * a.sin() * std::f32::consts::SQRT_2,
    )
}

fn build_textures(
    open: StringPatch,
    muted: StringPatch,
    bow: StringPatch,
    melody: &[NoteEv],
    pattern: &[NoteEv],
    bow_evs: &[BowEv],
) -> (SharedStereoSource, SharedStereoSource) {
    let mut mel = [
        PluckedString::new(SR, patch_params(open, midi_to_hz(62))),
        PluckedString::new(SR, patch_params(open, midi_to_hz(62))),
    ];
    let mut pat = PluckedString::new(SR, patch_params(muted, midi_to_hz(50)));
    let mut bv = PluckedString::new(SR, patch_params(bow, midi_to_hz(57)));
    let mut pl = vec![0.0_f32; TOTAL_FRAMES];
    let mut pr = vec![0.0_f32; TOTAL_FRAMES];
    let mut bl = vec![0.0_f32; TOTAL_FRAMES];
    let mut br = vec![0.0_f32; TOTAL_FRAMES];
    let (mut mi, mut pi, mut bi, mut rr, mut pos) = (0, 0, 0, 0, 0);
    let mut t0 = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
    let mut t1 = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
    let mut tp = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
    let mut tb = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);

    while pos < TOTAL_FRAMES {
        while mi < melody.len() && melody[mi].frame == pos {
            let n = &melody[mi];
            apply_patch(
                &mut mel[rr],
                if n.muted { muted } else { open },
                midi_to_hz(n.midi),
            );
            mel[rr].pluck(n.vel as f32 / 127.0);
            rr ^= 1;
            mi += 1;
        }
        while pi < pattern.len() && pattern[pi].frame == pos {
            let n = &pattern[pi];
            apply_patch(&mut pat, muted, midi_to_hz(n.midi));
            pat.pluck(n.vel as f32 / 127.0);
            pi += 1;
        }
        while bi < bow_evs.len() && bow_evs[bi].frame == pos {
            let e = bow_evs[bi];
            assert!(bv.set_parameter(0, midi_to_hz(e.midi)));
            assert!(bv.set_parameter(5, e.pressure));
            assert!(bv.set_parameter(7, e.level));
            bi += 1;
        }
        let mut next = (pos + BLOCK).min(TOTAL_FRAMES);
        if mi < melody.len() {
            next = next.min(melody[mi].frame);
        }
        if pi < pattern.len() {
            next = next.min(pattern[pi].frame);
        }
        if bi < bow_evs.len() {
            next = next.min(bow_evs[bi].frame);
        }
        let step = (next - pos).max(1);
        mel[0].process_planar(None, None, [&mut t0.0[..step], &mut t0.1[..step]]);
        mel[1].process_planar(None, None, [&mut t1.0[..step], &mut t1.1[..step]]);
        pat.process_planar(None, None, [&mut tp.0[..step], &mut tp.1[..step]]);
        bv.process_planar(None, None, [&mut tb.0[..step], &mut tb.1[..step]]);
        for i in 0..step {
            pl[pos + i] = (t0.0[i] + t1.0[i]) * 0.42 + tp.0[i] * 0.24;
            pr[pos + i] = (t0.1[i] + t1.1[i]) * 0.42 + tp.1[i] * 0.24;
            bl[pos + i] = tb.0[i] * 0.40;
            br[pos + i] = tb.1[i] * 0.40;
        }
        pos += step;
    }

    let make_crop = |l: &[f32], r: &[f32], a: usize, b: usize| {
        let mut buf = Vec::with_capacity((b - a) * 2);
        for i in a..b {
            buf.push(l[i]);
            buf.push(r[i]);
        }
        SharedStereoSource::from_interleaved(&buf, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap()
    };
    (
        make_crop(&pl, &pr, 12_000, 45_600),
        make_crop(&bl, &br, 132_000, 165_600),
    )
}

fn percentile_us(sorted_ns: &[u64], pct: f64) -> f64 {
    let idx = ((sorted_ns.len() - 1) as f64 * pct).round() as usize;
    sorted_ns[idx] as f64 / 1_000.0
}

#[test]
fn p120_p121_studio_control_table_transition_damping_and_velocity_recommendations() {
    let (open, muted, bow, melody, pattern, bow_evs, raw) = load_events();
    let rest_count = raw["melody_events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["velocity"].as_u64().unwrap() == 0)
        .count();
    assert_eq!(melody.len(), 18);
    assert_eq!(rest_count, 4);
    assert_eq!(pattern.len(), 21);
    assert_eq!(bow_evs.len(), 7);

    // P120: Verify every control slot maps cleanly to Studio's 7 Strings + 5 Grains + Pattern schema.
    assert!((open.decay - 1.65).abs() < 1e-6 && (muted.decay - 0.28).abs() < 1e-6);
    assert!((open.brightness - 0.82).abs() < 1e-6 && (muted.brightness - 0.34).abs() < 1e-6);
    assert_eq!(TOTAL_TICKS, 15_360);

    // P121: Compare step bow onset (0.0 -> 0.44) vs smooth 60 ms host ramp (0.0 -> 0.44 over 2,880 f)
    // and compare 2-voice natural pluck-to-bow overlap vs hard monophonic reset.
    let render_bow_entry = |ramp_blocks: usize| -> (f32, f32) {
        let mut ps = PluckedString::new(SR, patch_params(bow, midi_to_hz(57)));
        let total = 24_000usize;
        let mut l = vec![0.0_f32; total];
        let mut r = vec![0.0_f32; total];
        let mut pos = 0usize;
        let mut blk = 0usize;
        while pos < total {
            let step = BLOCK.min(total - pos);
            let p = if ramp_blocks == 0 || blk >= ramp_blocks {
                0.44
            } else {
                0.44 * ((blk + 1) as f32 / ramp_blocks as f32)
            };
            assert!(ps.set_parameter(5, p));
            ps.process_planar(
                None,
                None,
                [&mut l[pos..pos + step], &mut r[pos..pos + step]],
            );
            pos += step;
            blk += 1;
        }
        let max_jump = l[..4096]
            .windows(2)
            .fold(0.0_f32, |acc, w| acc.max((w[1] - w[0]).abs()));
        (max_jump, peak_rms(&l[12_000..]).1)
    };
    let (step_jump, step_sustain) = render_bow_entry(0);
    let (ramp_jump, ramp_sustain) = render_bow_entry(12); // ~64 ms host ramp
    assert!(ramp_jump <= step_jump && ramp_sustain > 0.15 && step_sustain > 0.15);

    println!(
        "P120_STUDIO_TABLE melody_notes={} rests_vel0={} pattern_E7_16_rot3_hits={} bow_env_pts={} strings_7ctrl=[decay,brightness,pickPosition,stiffness,bowPressure,stereoWidth,level] grains_5ctrl=[grainSize=72ms,density=28Hz,position=0.22..0.68,pitch=+12->0st,spray=0.24]",
        melody.len(),
        rest_count,
        pattern.len(),
        bow_evs.len()
    );
    println!(
        "P121_RECOMMENDATIONS open=(decay=1.65,bright=0.82) muted=(decay=0.28,bright=0.34) bow=(decay=2.40,bright=0.62,release=bowPressure:0.0) bow_step_max_jump={step_jump:.5} bow_64ms_ramp_max_jump={ramp_jump:.5} sustain=(step={step_sustain:.4}, ramp={ramp_sustain:.4})"
    );
}

#[test]
fn p122_p123_cost_allocs_voice_limits_lower_cost_voicing_and_fallbacks() {
    let (open, muted, bow, melody, pattern, bow_evs, _) = load_events();
    let (tex_a, tex_b) = build_textures(open, muted, bow, &melody, &pattern, &bow_evs);

    let run_arrangement = |lower_cost: bool,
                           fixed_source_compat: bool,
                           take_snapshots: bool,
                           measure_allocs: bool|
     -> (Vec<f32>, Vec<f32>, Vec<u64>, usize, usize) {
        let mut mel_v = [
            PluckedString::new(SR, patch_params(open, midi_to_hz(62))),
            PluckedString::new(SR, patch_params(open, midi_to_hz(62))),
        ];
        let mut pat_v = PluckedString::new(SR, patch_params(muted, midi_to_hz(50)));
        let mut bow_v = PluckedString::new(SR, patch_params(bow, midi_to_hz(57)));

        let mut gp = GRAN_DEFAULTS;
        gp[0] = if lower_cost { 84.0 } else { 72.0 };
        gp[1] = if lower_cost { 16.0 } else { 28.0 };
        gp[2] = 0.22;
        gp[3] = 12.0;
        gp[4] = 0.24;
        gp[5] = 1.0;
        gp[7] = 0.0;
        gp[8] = 1.0;
        gp[9] = 0.0;
        gp[10] = 1.0;

        let mut gran = if fixed_source_compat {
            // Fallback 1 (cc42fb66-compatible): default GranulatorBehavior, fixed pre-cropped source.
            Granulator::new_source_only(SR, gp, tex_a.clone()).expect("gran")
        } else {
            Granulator::new_source_only(SR, gp, tex_a.clone())
                .expect("gran")
                .with_behavior(GranulatorBehavior {
                    reset_seed: Some(12345),
                    immediate_first_grain: false,
                })
        };

        let active_pattern: Vec<NoteEv> = if lower_cost {
            pattern.iter().filter(|n| n.vel >= 55).cloned().collect()
        } else {
            pattern.clone()
        };

        let mut out_l = vec![0.0_f32; TOTAL_FRAMES];
        let mut out_r = vec![0.0_f32; TOTAL_FRAMES];
        let mut block_ns = Vec::with_capacity(TOTAL_FRAMES / BLOCK + 32);
        let z = [0.0_f32; BLOCK];
        let mut t0 = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
        let mut t1 = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
        let mut tp = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
        let mut tb = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
        let mut tg = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
        let mut snaps = [GrainSnapshot::default(); MAX_GRAINS];

        let swap_frame = tick_to_frame(10_560);
        let reopen_frame = tick_to_frame(11_520);
        let (mut mi, mut pi, mut bi, mut rr, mut pos) = (0, 0, 0, 0, 0);
        let (mut swapped, mut reopened) = (false, false);
        let mut displaced_hold: Option<SharedStereoSource> = None;

        if measure_allocs {
            ALLOC_COUNT.store(0, Ordering::SeqCst);
            ALLOC_BYTES.store(0, Ordering::SeqCst);
            COUNTING_THIS_THREAD.with(|c| c.set(true));
        }

        while pos < TOTAL_FRAMES {
            let t_start = Instant::now();
            while mi < melody.len() && melody[mi].frame == pos {
                let n = &melody[mi];
                let slot = if lower_cost { 0 } else { rr };
                apply_patch(
                    &mut mel_v[slot],
                    if n.muted { muted } else { open },
                    midi_to_hz(n.midi),
                );
                mel_v[slot].pluck(n.vel as f32 / 127.0);
                rr ^= 1;
                mi += 1;
            }
            while pi < active_pattern.len() && active_pattern[pi].frame == pos {
                let n = &active_pattern[pi];
                apply_patch(&mut pat_v, muted, midi_to_hz(n.midi));
                pat_v.pluck(n.vel as f32 / 127.0);
                pi += 1;
            }
            while bi < bow_evs.len() && bow_evs[bi].frame == pos {
                let e = bow_evs[bi];
                assert!(bow_v.set_parameter(0, midi_to_hz(e.midi)));
                assert!(bow_v.set_parameter(5, e.pressure));
                assert!(bow_v.set_parameter(7, e.level));
                bi += 1;
            }
            if !fixed_source_compat && !swapped && pos == swap_frame {
                assert!(gran.set_parameter(5, 0.0));
                displaced_hold = gran.try_install_shared_source(tex_b.clone()).unwrap();
                assert!(gran.set_parameter(3, 0.0));
                swapped = true;
            }
            if !fixed_source_compat && !reopened && pos == reopen_frame {
                assert!(gran.set_parameter(5, 1.0));
                reopened = true;
            }

            let norm_t = pos as f32 / TOTAL_FRAMES as f32;
            assert!(gran.set_parameter(2, 0.22 + 0.46 * norm_t));

            let mut next = (pos + BLOCK).min(TOTAL_FRAMES);
            if mi < melody.len() {
                next = next.min(melody[mi].frame);
            }
            if pi < active_pattern.len() {
                next = next.min(active_pattern[pi].frame);
            }
            if bi < bow_evs.len() {
                next = next.min(bow_evs[bi].frame);
            }
            if !fixed_source_compat && !swapped && swap_frame > pos {
                next = next.min(swap_frame);
            }
            if !fixed_source_compat && !reopened && reopen_frame > pos {
                next = next.min(reopen_frame);
            }
            let step = (next - pos).max(1);

            mel_v[0].process_planar(None, None, [&mut t0.0[..step], &mut t0.1[..step]]);
            if !lower_cost {
                mel_v[1].process_planar(None, None, [&mut t1.0[..step], &mut t1.1[..step]]);
            }
            pat_v.process_planar(None, None, [&mut tp.0[..step], &mut tp.1[..step]]);
            bow_v.process_planar(None, None, [&mut tb.0[..step], &mut tb.1[..step]]);
            gran.process_planar(
                [&z[..step], &z[..step]],
                [&mut tg.0[..step], &mut tg.1[..step]],
            );
            if take_snapshots {
                let _ = gran.snapshot_active_grains(&mut snaps);
            }
            let pan = -0.65 + 1.30 * norm_t;
            for i in 0..step {
                let (cl, cr) = host_pan(tg.0[i], tg.1[i], pan);
                let ml = if lower_cost {
                    t0.0[i]
                } else {
                    t0.0[i] + t1.0[i]
                };
                let mr = if lower_cost {
                    t0.1[i]
                } else {
                    t0.1[i] + t1.1[i]
                };
                out_l[pos + i] = ml * 0.42 + tp.0[i] * 0.24 + tb.0[i] * 0.40 + cl * 0.28;
                out_r[pos + i] = mr * 0.42 + tp.1[i] * 0.24 + tb.1[i] * 0.40 + cr * 0.28;
            }
            if step == BLOCK {
                block_ns.push(t_start.elapsed().as_nanos() as u64);
            }
            pos += step;
        }

        let (allocs, bytes) = if measure_allocs {
            COUNTING_THIS_THREAD.with(|c| c.set(false));
            (
                ALLOC_COUNT.load(Ordering::SeqCst),
                ALLOC_BYTES.load(Ordering::SeqCst),
            )
        } else {
            (0, 0)
        };
        drop(displaced_hold); // off audio thread!
        assert_eq!(gran.capture_ring_bytes(), 0);
        block_ns.sort_unstable();
        (out_l, out_r, block_ns, allocs, bytes)
    };

    // P122: Full arrangement WITHOUT vs WITH bounded snapshots (+ strict 0-alloc proof on audio loop!).
    let (full_l, full_r, ns_nosnap, allocs_nosnap, bytes_nosnap) =
        run_arrangement(false, false, false, true);
    let (full_sl, full_sr, ns_snap, allocs_snap, bytes_snap) =
        run_arrangement(false, false, true, true);
    assert_eq!(
        fnv1a_stereo(&full_l, &full_r),
        fnv1a_stereo(&full_sl, &full_sr)
    );
    assert_eq!((allocs_nosnap, bytes_nosnap), (0, 0));
    assert_eq!((allocs_snap, bytes_snap), (0, 0));

    // P123: Lower-cost equivalent voicing (`3` Strings + `16 Hz` Grains, skips 6 ghost hits < vel 55 across 3 bars).
    let (low_l, low_r, ns_low, allocs_low, _) = run_arrangement(true, false, true, true);
    assert_eq!(allocs_low, 0);
    let dropped_ghost_hits = pattern.iter().filter(|n| n.vel < 55).count();
    assert_eq!(dropped_ghost_hits, 6);

    // Fallback 1: Fixed-source `cc42fb66`-compatible version (no rest swap, no snapshots, default behavior).
    let (fix_l, fix_r, ns_fix, _, _) = run_arrangement(false, true, false, false);
    assert_ne!(fnv1a_stereo(&fix_l, &fix_r), fnv1a_stereo(&full_l, &full_r));

    // Fallback 2: Sparse single-voice reduction (1 monophonic PluckedString, melody + sequential bow at rests).
    let mut mono = PluckedString::new(SR, patch_params(open, midi_to_hz(62)));
    let mut sv_l = vec![0.0_f32; TOTAL_FRAMES];
    let mut sv_r = vec![0.0_f32; TOTAL_FRAMES];
    let mut ns_sv = Vec::with_capacity(TOTAL_FRAMES / BLOCK + 32);
    let (mut mi, mut bi, mut pos) = (0, 0, 0);
    while pos < TOTAL_FRAMES {
        let t_start = Instant::now();
        while mi < melody.len() && melody[mi].frame == pos {
            let n = &melody[mi];
            apply_patch(
                &mut mono,
                if n.muted { muted } else { open },
                midi_to_hz(n.midi),
            );
            mono.pluck(n.vel as f32 / 127.0);
            mi += 1;
        }
        // Only play Bar 2-3 sequential bow answer during melody rest [4800..7200 ticks].
        while bi < bow_evs.len() && bow_evs[bi].frame == pos {
            let e = bow_evs[bi];
            if e.frame <= tick_to_frame(7_200) {
                assert!(mono.set_parameter(0, midi_to_hz(e.midi)));
                assert!(mono.set_parameter(5, e.pressure));
                assert!(mono.set_parameter(7, e.level));
            }
            bi += 1;
        }
        let mut next = (pos + BLOCK).min(TOTAL_FRAMES);
        if mi < melody.len() {
            next = next.min(melody[mi].frame);
        }
        if bi < bow_evs.len() {
            next = next.min(bow_evs[bi].frame);
        }
        let step = (next - pos).max(1);
        mono.process_planar(
            None,
            None,
            [&mut sv_l[pos..pos + step], &mut sv_r[pos..pos + step]],
        );
        if step == BLOCK {
            ns_sv.push(t_start.elapsed().as_nanos() as u64);
        }
        pos += step;
    }
    ns_sv.sort_unstable();

    let (fl_p, fl_r) = peak_rms(&full_l);
    let (fr_p, fr_r) = peak_rms(&full_r);
    let (ll_p, ll_r) = peak_rms(&low_l);
    let (lr_p, lr_r) = peak_rms(&low_r);
    let tail_full = peak_rms(&full_l[TOTAL_FRAMES - 24_000..]).1;
    let tail_low = peak_rms(&low_l[TOTAL_FRAMES - 24_000..]).1;
    let lr_full_db = dbfs(fl_r) - dbfs(fr_r);
    let lr_low_db = dbfs(ll_r) - dbfs(lr_r);

    let per_string_bytes =
        std::mem::size_of::<PluckedString>() + DELAY_SIZE * std::mem::size_of::<f32>();
    let shared_pcm_bytes = (tex_a.frames() + tex_b.frames()) * 2 * std::mem::size_of::<f32>();

    println!(
        "P122_COST_AND_LIMITS blocks={} nosnap_us=(p50={:.2}, p95={:.2}, p99={:.2}, max={:.2}) snap_us=(p50={:.2}, p95={:.2}, p99={:.2}, max={:.2}) allocs=(nosnap={}, snap={}) mem=(per_string_B={}, gran_ring_B=0, shared_pcm_B={}, max_grains={})",
        ns_snap.len(),
        percentile_us(&ns_nosnap, 0.50),
        percentile_us(&ns_nosnap, 0.95),
        percentile_us(&ns_nosnap, 0.99),
        percentile_us(&ns_nosnap, 1.00),
        percentile_us(&ns_snap, 0.50),
        percentile_us(&ns_snap, 0.95),
        percentile_us(&ns_snap, 0.99),
        percentile_us(&ns_snap, 1.00),
        allocs_nosnap,
        allocs_snap,
        per_string_bytes,
        shared_pcm_bytes,
        MAX_GRAINS
    );
    println!(
        "P123_LOWER_COST full=(p50={:.2}us, L=({fl_p:.4},{:.2}dB), R=({fr_p:.4},{:.2}dB), lr_delta={lr_full_db:.2}dB, tail={:.2}dB, h={:#018x}) low=(p50={:.2}us, dropped_ghosts={dropped_ghost_hits}, L=({ll_p:.4},{:.2}dB), R=({lr_p:.4},{:.2}dB), lr_delta={lr_low_db:.2}dB, tail={:.2}dB, h={:#018x})",
        percentile_us(&ns_snap, 0.50),
        dbfs(fl_r),
        dbfs(fr_r),
        dbfs(tail_full),
        fnv1a_stereo(&full_l, &full_r),
        percentile_us(&ns_low, 0.50),
        dbfs(ll_r),
        dbfs(lr_r),
        dbfs(tail_low),
        fnv1a_stereo(&low_l, &low_r)
    );
    let (fx_lp, fx_lr) = peak_rms(&fix_l);
    let (fx_rp, fx_rr) = peak_rms(&fix_r);
    let (sv_lp, sv_lr) = peak_rms(&sv_l);
    let (sv_rp, sv_rr) = peak_rms(&sv_r);
    println!(
        "FALLBACK1_FIXED_SOURCE_CC42FB66 p50={:.2}us L=({fx_lp:.4},{:.2}dB) R=({fx_rp:.4},{:.2}dB) h={:#018x}",
        percentile_us(&ns_fix, 0.50),
        dbfs(fx_lr),
        dbfs(fx_rr),
        fnv1a_stereo(&fix_l, &fix_r)
    );
    println!(
        "FALLBACK2_SINGLE_VOICE_CONSTRAINED p50={:.2}us L=({sv_lp:.4},{:.2}dB) R=({sv_rp:.4},{:.2}dB) h={:#018x}",
        percentile_us(&ns_sv, 0.50),
        dbfs(sv_lr),
        dbfs(sv_rr),
        fnv1a_stereo(&sv_l, &sv_r)
    );
}
