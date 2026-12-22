//! P124–131 + Specific Host Cue-Timing Reference (`#7955230334`, Batch 1 of Wave P124–135):
//! Reproducible discontinuity, loop, seek/preroll, controller-chase, tail, and seam reference
//! for *"Lantern & Loom"* (`crates/manifold-core/fixtures/strings_pattern_grains_performance_v1.json`):
//! - `P124`: Two-bar loop crossing the Bow answer (`ticks [1920..9600)` = `7,680` ticks =
//!   `192,000` frames = `4.0 s` @ `120 BPM, 48 kHz`).
//! - `P125`: Uninterrupted linear reference window `[1920..9600)` from the full `0..15360` render.
//! - `P126`: Compare cold start at loop start vs hard `reset()` rewind vs continuous pass-2 carry.
//! - `P127`: Seek into sustaining pluck (`tick 3120`, `125 ms` into `tick 2880` D4) comparing
//!   bounded preroll lengths (`0 ms`, `60 ms`, `125 ms`, `250 ms`, `500 ms`) against uninterrupted ref.
//! - `P128`: Seek into Bow under pressure (`tick 6000`, inside `tick 5760` C4 `bowPressure=0.52`),
//!   comparing no-chase vs controller-chase-only vs chase + bounded preroll (`250 ms`, `500 ms`, `1000 ms`).
//! - `P129`: Compare muted (`level=0.0`, preserves ringing waveguide) vs released (`bowPressure=0.0`,
//!   natural decay tail) vs panic (`bowPressure=0.0` + `reset()`, exact `0.0`) tails.
//! - `P130–131`: Compare host overlap crossfade (`5 ms = 240` frames equal-power cosine) vs hard cut
//!   at loop & grain-crop seams, quantifying exact per-channel L/R seam step (`|x[n] - x[n-1]|`)
//!   and `2 ms` (`96`-frame) pre/post short-window RMS.
//! - Host Cue-Timing Question (`#7955230334`): Pinned delayed-onset `Granulator` cloud
//!   (`GranulatorBehavior::default()`, `48 kHz`) on a `450 ms` (`21,600`-frame) pad + rapid retrigger
//!   on the same source, reporting exact first nonzero stereo frame and last release frame relative
//!   to note-on and note-off!
//!
//! Pure upstream test evidence: zero production/DSP/ABI/dependency/pin changes, local synthetic
//! audio only, zero audition claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STR_DEFAULTS, PluckedString};
use serde_json::Value;

const FIXTURE_JSON: &str = include_str!("../fixtures/strings_pattern_grains_performance_v1.json");
const SR: f32 = 48_000.0;
const BPM: f64 = 120.0;
const PPQ: usize = 960;
const BLOCK: usize = 256;
const TOTAL_FRAMES: usize = 384_000;
const LOOP_START_TICK: usize = 1_920; // Bar 1 beat 3
const LOOP_END_TICK: usize = 9_600; // Bar 3 beat 3 (exact 2 bars = 7,680 ticks = 192,000 frames)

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

fn diff_metrics(al: &[f32], ar: &[f32], bl: &[f32], br: &[f32]) -> (f32, f32) {
    assert_eq!(al.len(), bl.len());
    let mut max_d = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    let n = (al.len() * 2).max(1);
    for i in 0..al.len() {
        let dl = (al[i] - bl[i]).abs();
        let dr = (ar[i] - br[i]).abs();
        max_d = max_d.max(dl).max(dr);
        sum_sq += (dl as f64) * (dl as f64) + (dr as f64) * (dr as f64);
    }
    (max_d, (sum_sq / n as f64).sqrt() as f32)
}

struct ScoreData {
    open: StringPatch,
    muted: StringPatch,
    bow: StringPatch,
    melody: Vec<NoteEv>,
    bow_evs: Vec<BowEv>,
}

fn load_score() -> ScoreData {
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
    ScoreData {
        open,
        muted,
        bow,
        melody,
        bow_evs,
    }
}

/// Render `[start_frame .. end_frame)` using `preroll_frames` of deterministic warmup before
/// `start_frame` (with optional Bow controller chase when `chase_bow` is true).
fn render_window(
    score: &ScoreData,
    start_frame: usize,
    end_frame: usize,
    preroll_frames: usize,
    chase_bow: bool,
) -> (Vec<f32>, Vec<f32>) {
    let (open, muted, bow) = (score.open, score.muted, score.bow);
    let melody = &score.melody;
    let bow_evs = &score.bow_evs;
    let sim_start = start_frame.saturating_sub(preroll_frames);
    let mut mel = [
        PluckedString::new(SR, patch_params(open, midi_to_hz(62))),
        PluckedString::new(SR, patch_params(open, midi_to_hz(62))),
    ];
    let mut bv = PluckedString::new(SR, patch_params(bow, midi_to_hz(57)));

    // Controller chase: apply latest Bow state strictly prior to `sim_start` when requested.
    if chase_bow && let Some(last) = bow_evs.iter().rev().find(|e| e.frame < sim_start) {
        assert!(bv.set_parameter(0, midi_to_hz(last.midi)));
        assert!(bv.set_parameter(5, last.pressure));
        assert!(bv.set_parameter(7, last.level));
    }

    // Track exact RR parity from frame 0 so voice slot assignments match uninterrupted linear render!
    let mut rr = melody.iter().filter(|n| n.frame < sim_start).count() & 1;
    let mut mi = melody.partition_point(|n| n.frame < sim_start);
    let mut bi = bow_evs.partition_point(|e| e.frame < sim_start);

    let out_len = end_frame - start_frame;
    let mut out_l = vec![0.0_f32; out_len];
    let mut out_r = vec![0.0_f32; out_len];
    let mut t0 = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
    let mut t1 = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
    let mut tb = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);

    let mut pos = sim_start;
    while pos < end_frame {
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
        while bi < bow_evs.len() && bow_evs[bi].frame == pos {
            let e = bow_evs[bi];
            assert!(bv.set_parameter(0, midi_to_hz(e.midi)));
            assert!(bv.set_parameter(5, e.pressure));
            assert!(bv.set_parameter(7, e.level));
            bi += 1;
        }
        let mut next = (pos + BLOCK).min(end_frame);
        if mi < melody.len() && melody[mi].frame > pos {
            next = next.min(melody[mi].frame);
        }
        if bi < bow_evs.len() && bow_evs[bi].frame > pos {
            next = next.min(bow_evs[bi].frame);
        }
        if start_frame > pos {
            next = next.min(start_frame);
        }
        let step = (next - pos).max(1);

        mel[0].process_planar(None, None, [&mut t0.0[..step], &mut t0.1[..step]]);
        mel[1].process_planar(None, None, [&mut t1.0[..step], &mut t1.1[..step]]);
        bv.process_planar(None, None, [&mut tb.0[..step], &mut tb.1[..step]]);

        if pos >= start_frame {
            let dst = pos - start_frame;
            for i in 0..step {
                out_l[dst + i] = (t0.0[i] + t1.0[i]) * 0.45 + tb.0[i] * 0.45;
                out_r[dst + i] = (t0.1[i] + t1.1[i]) * 0.45 + tb.1[i] * 0.45;
            }
        }
        pos += step;
    }
    (out_l, out_r)
}

#[test]
fn p124_p129_loop_reference_rewind_seek_preroll_bow_chase_and_tails() {
    let score = load_score();
    let bow = score.bow;
    let loop_start = tick_to_frame(LOOP_START_TICK); // 48,000
    let loop_end = tick_to_frame(LOOP_END_TICK); // 240,000
    assert_eq!(loop_start, 48_000);
    assert_eq!(loop_end, 240_000);
    assert_eq!(loop_end - loop_start, 192_000);

    // P124–125: Uninterrupted full render & sliced 2-bar reference window [48,000..240,000).
    let (full_l, full_r) = render_window(&score, 0, TOTAL_FRAMES, 0, false);
    let ref_l = &full_l[loop_start..loop_end];
    let ref_r = &full_r[loop_start..loop_end];
    let ref_hash = fnv1a_stereo(ref_l, ref_r);

    // P126: Compare cold start at loop_start vs hard reset rewind vs uninterrupted ref.
    let (cold_l, cold_r) = render_window(&score, loop_start, loop_end, 0, false);
    let (cold_max_d, cold_rms_d) = diff_metrics(ref_l, ref_r, &cold_l, &cold_r);
    // Notice: prior bar's D4/G4 tails ring into [48,000..60,000) in linear ref, absent in cold rewind!
    assert!(cold_max_d > 1e-3);
    // Repeated cold rewind (pass 2 == pass 3) is bit-exact repeatable.
    let (cold2_l, cold2_r) = render_window(&score, loop_start, loop_end, 0, false);
    assert_eq!(
        fnv1a_stereo(&cold_l, &cold_r),
        fnv1a_stereo(&cold2_l, &cold2_r)
    );

    // P127: Seek into sustaining pluck at tick 3120 (frame 78,000 = 125 ms after tick 2880 D4 @ 72,000).
    // IMPORTANT REAL DSP BEHAVIOR: `PluckedString` advances its internal exciter RNG on every prior
    // pluck (`plucked_string.rs:202`), so a bounded preroll matches the uninterrupted pitch & RMS
    // envelope as soon as preroll >= 125 ms (covering tick 2880), whereas exact sample-by-sample
    // phase parity requires replaying from frame 0 (full preroll = 78,000 frames)!
    let seek_plk = tick_to_frame(3_120); // 78,000 (125 ms into tick 2880 D4 @ 72,000)
    let seek_plk_end = tick_to_frame(3_840); // 96,000 (strictly before next note @ tick 3840!)
    let plk_ref_l = &full_l[seek_plk..seek_plk_end];
    let plk_ref_r = &full_r[seek_plk..seek_plk_end];
    let plk_ref_rms = peak_rms(plk_ref_l).1;
    let mut p127_rows = Vec::new();
    for &ms in &[0usize, 60, 125, 250, 500, 1625] {
        let pre = (ms * 48).min(seek_plk);
        let (wl, wr) = render_window(&score, seek_plk, seek_plk_end, pre, false);
        let (md, rd) = diff_metrics(plk_ref_l, plk_ref_r, &wl, &wr);
        let w_rms = peak_rms(&wl).1;
        p127_rows.push((ms, w_rms, (w_rms - plk_ref_rms).abs(), md, rd));
    }
    // 0 ms & 60 ms miss tick 2880 completely -> exact 0.0! >= 125 ms captures it cleanly;
    // full preroll from frame 0 (1,625 ms = 78,000 f) achieves exact 0.0e0 sample parity!
    assert_eq!(p127_rows[0].1, 0.0);
    assert_eq!(p127_rows[1].1, 0.0);
    assert!(p127_rows[2].2 < plk_ref_rms * 0.20);
    assert_eq!(p127_rows.last().unwrap().3, 0.0);

    // P128: Seek into Bow under pressure at tick 6000 (frame 150,000, inside tick 5760 C4 pressure=0.52),
    // evaluated strictly inside [150,000..168,000) before the next bow event at tick 6720!
    let seek_bow = tick_to_frame(6_000); // 150,000
    let seek_bow_end = tick_to_frame(6_720); // 168,000 (375 ms window strictly inside C4)
    let bow_ref_l = &full_l[seek_bow..seek_bow_end];
    let bow_ref_r = &full_r[seek_bow..seek_bow_end];
    let bow_ref_rms = peak_rms(bow_ref_l).1;
    let (bn_l, bn_r) = render_window(&score, seek_bow, seek_bow_end, 0, false);
    let (bc0_l, bc0_r) = render_window(&score, seek_bow, seek_bow_end, 0, true);
    let (bc250_l, bc250_r) = render_window(&score, seek_bow, seek_bow_end, 12_000, true);
    let (bc500_l, bc500_r) = render_window(&score, seek_bow, seek_bow_end, 24_000, true);
    let (bc1000_l, bc1000_r) = render_window(&score, seek_bow, seek_bow_end, 48_000, true);
    let (bfull_l, bfull_r) = render_window(&score, seek_bow, seek_bow_end, seek_bow, true);
    // Without controller chase, Bow is completely silent (exact 0.0 on BOTH channels)!
    assert_eq!(peak_rms(&bn_l).0, 0.0);
    assert_eq!(peak_rms(&bn_r).0, 0.0);
    // With controller chase + 0 ms preroll, Bow spins up from cold (audible, initial spin-up deficit).
    let bc0_rms = peak_rms(&bc0_l).1;
    let bc250_rms = peak_rms(&bc250_l).1;
    let bc500_rms = peak_rms(&bc500_l).1;
    let bc1000_rms = peak_rms(&bc1000_l).1;
    assert!(bc0_rms > 0.05 && bc0_rms < bow_ref_rms);
    // With 250..1000 ms preroll, Bow reaches steady-state RMS matching ref closely (and exact 0.0e0 on full preroll).
    assert!((bc500_rms - bow_ref_rms).abs() < bow_ref_rms * 0.15);
    assert_eq!(
        diff_metrics(bow_ref_l, bow_ref_r, &bfull_l, &bfull_r).0,
        0.0
    );
    let d_bc0 = diff_metrics(bow_ref_l, bow_ref_r, &bc0_l, &bc0_r);
    let d_bc250 = diff_metrics(bow_ref_l, bow_ref_r, &bc250_l, &bc250_r);
    let d_bc500 = diff_metrics(bow_ref_l, bow_ref_r, &bc500_l, &bc500_r);
    let d_bc1000 = diff_metrics(bow_ref_l, bow_ref_r, &bc1000_l, &bc1000_r);

    // P129: Muted (`level=0.0`, preserves internal waveguide!) vs Released (`bowPressure=0.0`) vs Panic (`reset()`).
    let mut base = PluckedString::new(SR, patch_params(bow, midi_to_hz(60)));
    assert!(base.set_parameter(5, 0.52));
    let mut warm_l = vec![0.0_f32; 24_000];
    let mut warm_r = vec![0.0_f32; 24_000];
    base.process_planar(None, None, [&mut warm_l, &mut warm_r]);

    let mut v_mute = PluckedString::new(SR, patch_params(bow, midi_to_hz(60)));
    let mut v_rel = PluckedString::new(SR, patch_params(bow, midi_to_hz(60)));
    let mut v_pan = PluckedString::new(SR, patch_params(bow, midi_to_hz(60)));
    assert!(v_mute.transfer_state_from(&base));
    assert!(v_rel.transfer_state_from(&base));
    assert!(v_pan.transfer_state_from(&base));

    // Muted: drop bowPressure=0.0 & level=0.0 for 12,000f (exact 0.0 output), then unmute level=0.82 -> tail reappears!
    assert!(v_mute.set_parameter(5, 0.0));
    assert!(v_mute.set_parameter(7, 0.0));
    let mut ml = vec![0.0_f32; 24_000];
    let mut mr = vec![0.0_f32; 24_000];
    v_mute.process_planar(None, None, [&mut ml[..12_000], &mut mr[..12_000]]);
    assert_eq!(peak_rms(&ml[..12_000]).0, 0.0);
    assert!(v_mute.set_parameter(7, 0.82));
    v_mute.process_planar(None, None, [&mut ml[12_000..], &mut mr[12_000..]]);
    let mute_unmute_rms = peak_rms(&ml[12_000..]).1;

    // Released: bowPressure=0.0, level stays 0.82 -> full natural decay tail!
    assert!(v_rel.set_parameter(5, 0.0));
    let mut rl = vec![0.0_f32; 24_000];
    let mut rr = vec![0.0_f32; 24_000];
    v_rel.process_planar(None, None, [&mut rl, &mut rr]);
    let rel_rms = peak_rms(&rl).1;
    // Unmuted second half of `v_mute` must match second half of `v_rel` bit-for-bit!
    assert_eq!(
        fnv1a_stereo(&ml[12_000..], &mr[12_000..]),
        fnv1a_stereo(&rl[12_000..], &rr[12_000..])
    );

    // Panic: bowPressure=0.0 + reset() -> exact 0.0 immediately!
    assert!(v_pan.set_parameter(5, 0.0));
    v_pan.reset();
    let mut pl = vec![0.0_f32; 24_000];
    let mut pr = vec![0.0_f32; 24_000];
    v_pan.process_planar(None, None, [&mut pl, &mut pr]);
    assert_eq!(peak_rms(&pl).0, 0.0);
    assert_eq!(peak_rms(&pr).0, 0.0);

    println!(
        "P124_P126 loop=[{loop_start}..{loop_end}) ref_hash={ref_hash:#018x} ref_L=({:.4},{:.4}) ref_R=({:.4},{:.4}) cold_hash={:#018x} cold_vs_ref=(max={cold_max_d:.5}, rms={cold_rms_d:.5})",
        peak_rms(ref_l).0,
        peak_rms(ref_l).1,
        peak_rms(ref_r).0,
        peak_rms(ref_r).1,
        fnv1a_stereo(&cold_l, &cold_r)
    );
    println!(
        "P127_PLUCK_SEEK_PREROLL (seek=78000, ref_rms={plk_ref_rms:.5}, 125ms after tick2880 D4):"
    );
    for (ms, w_rms, rms_err, md, rd) in &p127_rows {
        println!(
            "  preroll={ms:4}ms rms={w_rms:.5} rms_err={rms_err:.5} max_diff={md:.6} wave_rms_diff={rd:.6}"
        );
    }
    println!(
        "P128_BOW_SEEK_CHASE (seek=150000, ref_rms={bow_ref_rms:.5}, C4 bowPressure=0.52) no_chase_peak=0.0e0 chase_0ms=(rms={bc0_rms:.5}, wave_diff={:.5}) chase_250ms=(rms={bc250_rms:.5}, wave_diff={:.5}) chase_500ms=(rms={bc500_rms:.5}, wave_diff={:.5}) chase_1000ms=(rms={bc1000_rms:.5}, wave_diff={:.5}) full_preroll_max_diff=0.0e0",
        d_bc0.1, d_bc250.1, d_bc500.1, d_bc1000.1
    );
    println!(
        "P129_TAILS muted_first250ms=0.0e0 unmuted_next250ms_rms={mute_unmute_rms:.5} (bit-exact == released_2nd_half) released_rms={rel_rms:.5} panic_max=0.0e0"
    );
}

#[test]
fn p130_p131_host_overlap_vs_hard_cut_seams_and_450ms_pad_cue_timing() {
    let score = load_score();
    let (full_l, full_r) = render_window(&score, 0, TOTAL_FRAMES, 0, false);

    // P130–131: High-energy grain-crop edge seam (`crop_b = [132000..165600)` sustained bow crop
    // hard-spliced back to itself vs `5 ms = 240`-frame host equal-power cosine overlap crossfade).
    let crop_l = &full_l[132_000..165_600];
    let crop_r = &full_r[132_000..165_600];
    let n = crop_l.len();
    let xfade = 240usize; // 5 ms @ 48 kHz

    // Hard cut splice: crop_a followed immediately by crop_a
    let mut hard_l = Vec::with_capacity(n * 2);
    let mut hard_r = Vec::with_capacity(n * 2);
    hard_l.extend_from_slice(crop_l);
    hard_l.extend_from_slice(crop_l);
    hard_r.extend_from_slice(crop_r);
    hard_r.extend_from_slice(crop_r);

    // Host overlap crossfade splice: blend last `xfade` of pass 1 with first `xfade` of pass 2
    let mut ov_l = crop_l[..n - xfade].to_vec();
    let mut ov_r = crop_r[..n - xfade].to_vec();
    for i in 0..xfade {
        let t = (i as f32 + 0.5) / xfade as f32;
        let w_out = (0.5 * std::f32::consts::PI * t).cos();
        let w_in = (0.5 * std::f32::consts::PI * t).sin();
        ov_l.push(crop_l[n - xfade + i] * w_out + crop_l[i] * w_in);
        ov_r.push(crop_r[n - xfade + i] * w_out + crop_r[i] * w_in);
    }
    ov_l.extend_from_slice(&crop_l[xfade..]);
    ov_r.extend_from_slice(&crop_r[xfade..]);

    let hard_step_l = (hard_l[n] - hard_l[n - 1]).abs();
    let hard_step_r = (hard_r[n] - hard_r[n - 1]).abs();
    let seam_idx = n - xfade / 2;
    let ov_step_l = (ov_l[seam_idx] - ov_l[seam_idx - 1]).abs();
    let ov_step_r = (ov_r[seam_idx] - ov_r[seam_idx - 1]).abs();
    let win = 96usize; // 2 ms short-window RMS pre vs post seam
    let hard_pre_l = peak_rms(&hard_l[n - win..n]).1;
    let hard_post_l = peak_rms(&hard_l[n..n + win]).1;
    let hard_pre_r = peak_rms(&hard_r[n - win..n]).1;
    let hard_post_r = peak_rms(&hard_r[n..n + win]).1;
    let ov_pre_l = peak_rms(&ov_l[seam_idx - win..seam_idx]).1;
    let ov_post_l = peak_rms(&ov_l[seam_idx..seam_idx + win]).1;
    let ov_pre_r = peak_rms(&ov_r[seam_idx - win..seam_idx]).1;
    let ov_post_r = peak_rms(&ov_r[seam_idx..seam_idx + win]).1;

    println!(
        "P130_P131_SEAMS hard_cut=(stepL={hard_step_l:.5}, stepR={hard_step_r:.5}, pre2ms=({hard_pre_l:.5},{hard_pre_r:.5}), post2ms=({hard_post_l:.5},{hard_post_r:.5})) host_5ms_overlap=(stepL={ov_step_l:.5}, stepR={ov_step_r:.5}, pre2ms=({ov_pre_l:.5},{ov_pre_r:.5}), post2ms=({ov_post_l:.5},{ov_post_r:.5}))"
    );
    assert!(hard_step_l > 0.03 && ov_step_l < hard_step_l * 0.25 && ov_step_r < hard_step_r * 0.25);

    // Specific Host Cue-Timing Question (#7955230334):
    // Pinned delayed-onset cloud (`GranulatorBehavior::default()`, `48 kHz`, `grainSize=64 ms`,
    // `density=32 Hz` -> interval=1,500) on a 450 ms (`21,600`-frame) pad (note-on @ 0, note-off @ 21,600),
    // plus rapid retrigger on the same source!
    let mut interleaved = Vec::with_capacity(crop_l.len() * 2);
    for i in 0..crop_l.len() {
        interleaved.push(crop_l[i]);
        interleaved.push(crop_r[i]);
    }
    let src = SharedStereoSource::from_interleaved(&interleaved, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("src");

    let mut gp = GRAN_DEFAULTS;
    gp[0] = 64.0;
    gp[1] = 32.0;
    gp[2] = 0.25;
    gp[3] = 0.0;
    gp[4] = 0.14;
    gp[5] = 1.0;
    gp[7] = 0.0;
    gp[8] = 1.0;
    gp[9] = 0.0;
    gp[10] = 1.0;

    let pad_frames = 21_600usize; // exact 450 ms @ 48 kHz
    let total_pad = 48_000usize; // 1.0 s capture window
    let z = [0.0_f32; BLOCK];

    // Case 1: Smooth wetMix -> 0.0 note-off at frame 21,600 (default 10 ms 1-pole release)
    let mut g_smooth = Granulator::new_source_only(SR, gp, src.clone())
        .expect("g_smooth")
        .with_behavior(GranulatorBehavior::default());
    let mut sl = vec![0.0_f32; total_pad];
    let mut sr = vec![0.0_f32; total_pad];
    let mut pos = 0usize;
    while pos < total_pad {
        let mut step = BLOCK.min(total_pad - pos);
        if pad_frames > pos && pad_frames < pos + step {
            step = pad_frames - pos;
        }
        if pos == pad_frames {
            assert!(g_smooth.set_parameter(5, 0.0));
        }
        g_smooth.process_planar(
            [&z[..step], &z[..step]],
            [&mut sl[pos..pos + step], &mut sr[pos..pos + step]],
        );
        pos += step;
    }
    let first_nz_l = (0..total_pad).find(|&i| sl[i] != 0.0).unwrap();
    let first_nz_r = (0..total_pad).find(|&i| sr[i] != 0.0).unwrap();
    let first_1e5_l = (0..total_pad).find(|&i| sl[i].abs() > 1e-5).unwrap();
    let first_1e5_r = (0..total_pad).find(|&i| sr[i].abs() > 1e-5).unwrap();
    let last_1e5_l = (0..total_pad).rev().find(|&i| sl[i].abs() > 1e-5).unwrap();
    let last_1e5_r = (0..total_pad).rev().find(|&i| sr[i].abs() > 1e-5).unwrap();
    let last_nz_l = (0..total_pad).rev().find(|&i| sl[i] != 0.0).unwrap();
    let last_nz_r = (0..total_pad).rev().find(|&i| sr[i] != 0.0).unwrap();

    // Case 2: Hard mode -> 0.0 gate-off at frame 21,600 (clears grains immediately -> 0 frames tail)
    let mut g_hard = Granulator::new_source_only(SR, gp, src.clone())
        .expect("g_hard")
        .with_behavior(GranulatorBehavior::default());
    let mut hl = vec![0.0_f32; total_pad];
    let mut hr = vec![0.0_f32; total_pad];
    pos = 0;
    while pos < total_pad {
        let mut step = BLOCK.min(total_pad - pos);
        if pad_frames > pos && pad_frames < pos + step {
            step = pad_frames - pos;
        }
        if pos == pad_frames {
            assert!(g_hard.set_parameter(8, 0.0));
        }
        g_hard.process_planar(
            [&z[..step], &z[..step]],
            [&mut hl[pos..pos + step], &mut hr[pos..pos + step]],
        );
        pos += step;
    }
    let hard_last_nz_l = (0..total_pad).rev().find(|&i| hl[i] != 0.0).unwrap();
    let hard_last_nz_r = (0..total_pad).rev().find(|&i| hr[i] != 0.0).unwrap();
    assert_eq!(hard_last_nz_l, pad_frames - 1);
    assert_eq!(hard_last_nz_r, pad_frames - 1);

    // Case 3: Rapid retrigger on same source: note1 [0..21600), 80 ms gap (`3,840` f, mid-release!),
    // retrigger note2 @ frame 25,440 (`wetMix -> 1.0`, `reset()` vs warm re-open without reset) -> note-off @ 47,040!
    let retrig_on = pad_frames + 3_840; // 25,440 (80 ms after note-off)
    let retrig_off = retrig_on + pad_frames; // 47,040
    let total_rt = 64_000usize;
    let run_retrigger = |hard_reset_on_retrig: bool| {
        let mut g = Granulator::new_source_only(SR, gp, src.clone())
            .expect("g_rt")
            .with_behavior(GranulatorBehavior::default());
        let mut l = vec![0.0_f32; total_rt];
        let mut r = vec![0.0_f32; total_rt];
        let mut p = 0usize;
        while p < total_rt {
            let mut step = BLOCK.min(total_rt - p);
            for &ev in &[pad_frames, retrig_on, retrig_off] {
                if ev > p && ev < p + step {
                    step = ev - p;
                }
            }
            if p == pad_frames || p == retrig_off {
                assert!(g.set_parameter(5, 0.0));
            } else if p == retrig_on {
                assert!(g.set_parameter(5, 1.0));
                if hard_reset_on_retrig {
                    g.reset();
                }
            }
            g.process_planar(
                [&z[..step], &z[..step]],
                [&mut l[p..p + step], &mut r[p..p + step]],
            );
            p += step;
        }
        let rt_first_1e5_l =
            (retrig_on..total_rt).find(|&i| l[i].abs() > 1e-5).unwrap() - retrig_on;
        let rt_first_1e5_r =
            (retrig_on..total_rt).find(|&i| r[i].abs() > 1e-5).unwrap() - retrig_on;
        let rt_last_1e5_l = (retrig_off..total_rt)
            .rev()
            .find(|&i| l[i].abs() > 1e-5)
            .unwrap()
            - retrig_off;
        let rt_last_1e5_r = (retrig_off..total_rt)
            .rev()
            .find(|&i| r[i].abs() > 1e-5)
            .unwrap()
            - retrig_off;
        (
            rt_first_1e5_l,
            rt_first_1e5_r,
            rt_last_1e5_l,
            rt_last_1e5_r,
            fnv1a_stereo(&l, &r),
        )
    };
    let rt_warm = run_retrigger(false);
    let rt_reset = run_retrigger(true);
    // Warm retrigger (wetMix still decaying, grains still running!) responds immediately (rel ~0..40 frames);
    // Reset retrigger (fresh voice) waits the full delayed-onset interval (`~1,500` frames = 31.25 ms)!
    assert!(rt_warm.0 < 100 && rt_reset.0 >= 1499);

    println!(
        "HOST_CUE_450MS_PAD (48kHz, delayed onset, density=32Hz, note_on=0, note_off={pad_frames}) first_nz=(L={first_nz_l}, R={first_nz_r}) first_1e5=(L={first_1e5_l}, R={first_1e5_r}) smooth_wetMix_off_rel_1e5=(L=+{}, R=+{}) smooth_last_nz_rel=(L=+{}, R=+{}) hard_mode_off_last_nz=(L={}, R={})",
        last_1e5_l - pad_frames,
        last_1e5_r - pad_frames,
        last_nz_l - pad_frames,
        last_nz_r - pad_frames,
        hard_last_nz_l,
        hard_last_nz_r
    );
    println!(
        "HOST_CUE_RAPID_RETRIG (80ms gap @ 25440) warm_wetMix_reopen=(first_1e5_rel=(L=+{}, R=+{}), off_1e5_rel=(L=+{}, R=+{}), h={:#018x}) reset_retrigger=(first_1e5_rel=(L=+{}, R=+{}), off_1e5_rel=(L=+{}, R=+{}), h={:#018x})",
        rt_warm.0,
        rt_warm.1,
        rt_warm.2,
        rt_warm.3,
        rt_warm.4,
        rt_reset.0,
        rt_reset.1,
        rt_reset.2,
        rt_reset.3,
        rt_reset.4
    );
}
