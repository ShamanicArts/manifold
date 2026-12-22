//! P100–103 + Fallbacks (Batch 1 of Wave P100–107):
//! - `P100–101`: Quantifies minimum supported MIDI velocity on `PluckedString` (pluck & bow)
//!   and documents exact velocity applicability (pluck `0.05` floor -> MIDI `1..=6` collapse;
//!   MIDI `7` first distinct step; gate `[0.25, 1.0]`; param-8 trigger fixed `1.0`; bow has no
//!   internal velocity slot and is governed by `bowPressure > 0.001` + host-side mapping).
//! - `P102–103`: Distinguishes intentional true-zero rests (`0.0` exact) from natural release
//!   tails after `1` beat (`24,000` frames) and `4` beats (`96,000` frames @ `120 BPM`, `48 kHz`)
//!   for both pluck and bow, including exact waveguide idle-wipe transition (`DELAY_SIZE = 8,192`).
//! - Fallbacks:
//!   1. Note scheduled at end-of-range (`range_end`, `range_end - 1`, `range_end - 2`) comparing
//!      pluck's 1-sample `sin(0)=0` onset delay vs bow's immediate rosin onset.
//!   2. Non-integral beat rounding (`127 BPM @ 48 kHz`, `117 BPM @ 48 kHz`, `128 BPM @ 44.1 kHz`)
//!      comparing cumulative `round(n * fpb)` vs naive `n * floor(fpb)` drift and audio hash delta.
//!
//! Pure upstream test evidence: zero production/DSP/ABI/pin changes, synthetic signals only,
//! zero new fixtures, zero audition claims.

use manifold_pack_synth::plucked_string::{DEFAULTS, DELAY_SIZE, PluckedString};

const SR_48K: f32 = 48_000.0;
const KEY60_HZ: f32 = 261.625_56;
const BEAT_120BPM_48K: usize = 24_000;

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

fn peak_rms_dbfs(l: &[f32], r: &[f32]) -> (f32, f32, f32) {
    let mut peak = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    let count = (l.len() + r.len()).max(1);
    for &v in l.iter().chain(r.iter()) {
        assert!(v.is_finite());
        peak = peak.max(v.abs());
        sum_sq += (v as f64) * (v as f64);
    }
    let rms = (sum_sq / count as f64).sqrt() as f32;
    let dbfs = if rms > 0.0 {
        20.0 * rms.log10()
    } else {
        f32::NEG_INFINITY
    };
    (peak, rms, dbfs)
}

fn studio_pluck_params() -> [f32; 9] {
    let mut p = DEFAULTS;
    p[0] = KEY60_HZ;
    p[1] = 1.2;
    p[2] = 0.72;
    p[3] = 0.22;
    p[4] = 0.12;
    p[5] = 0.0;
    p[6] = 0.35;
    p[7] = 0.85;
    p[8] = 0.0;
    p
}

fn studio_bow_params(bow_pressure: f32) -> [f32; 9] {
    let mut p = DEFAULTS;
    p[0] = KEY60_HZ;
    p[1] = 2.4;
    p[2] = 0.58;
    p[3] = 0.25;
    p[4] = 0.08;
    p[5] = bow_pressure;
    p[6] = 0.35;
    p[7] = 0.85;
    p[8] = 0.0;
    p
}

#[test]
fn p100_p101_min_midi_velocity_pluck_and_bow_applicability() {
    // 1. Pluck MIDI velocity sweep: `PluckedString::pluck(vel)` clamps `burst_vel = vel.clamp(0.05, 1.5)`.
    //    Therefore MIDI velocities 0..=6 (0.0..0.04724) all collapse bit-identically onto 0.05,
    //    and MIDI velocity 7 (7/127 = 0.055118) is the first distinct step above the DSP floor!
    let frames = BEAT_120BPM_48K; // 0.5 s = 1 beat @ 120 BPM
    let midi_vels: [u8; 10] = [0, 1, 2, 6, 7, 8, 32, 64, 96, 127];
    let mut results = Vec::new();
    for &mv in &midi_vels {
        let mut ps = PluckedString::new(SR_48K, studio_pluck_params());
        ps.pluck(mv as f32 / 127.0);
        let mut l = vec![0.0_f32; frames];
        let mut r = vec![0.0_f32; frames];
        ps.process_planar(None, None, [&mut l, &mut r]);
        let (peak, rms, dbfs) = peak_rms_dbfs(&l, &r);
        let hash = fnv1a_stereo(&l, &r);
        results.push((mv, peak, rms, dbfs, hash));
    }

    // MIDI 0, 1, 2, 6 all hit the 0.05 clamp -> bit-identical hash & quiet-but-audible level.
    let floor_hash = results[0].4;
    for &(mv, peak, rms, _, hash) in &results[..4] {
        assert_eq!(hash, floor_hash, "MIDI vel {mv} should clamp to 0.05 floor");
        assert!(
            peak > 0.01 && rms > 0.002,
            "MIDI vel {mv} clamped floor must be cleanly audible above PCM dither"
        );
    }
    // MIDI 7 is the first distinct velocity above the 0.05 floor; 7..127 is strictly monotonic.
    assert_ne!(
        results[4].4, floor_hash,
        "MIDI vel 7 must exceed 0.05 floor"
    );
    for w in results[3..].windows(2) {
        assert!(
            w[1].2 > w[0].2,
            "expected strictly rising RMS from vel {} ({}) to vel {} ({})",
            w[0].0,
            w[0].2,
            w[1].0,
            w[1].2
        );
    }

    // Verify alternative trigger paths:
    // - Gate input clamps `g.clamp(0.25, 1.0)` (cannot go below 0.25 -> ~MIDI 32).
    // - Param 8 `trigger` always fires `pluck(1.0)` (MIDI 127).
    let mut ps_gate = PluckedString::new(SR_48K, studio_pluck_params());
    let mut gate = vec![0.0_f32; frames];
    gate[0] = 0.51; // lowest valid rising gate > 0.5 -> pluck(0.51)
    let mut gl = vec![0.0_f32; frames];
    let mut gr = vec![0.0_f32; frames];
    ps_gate.process_planar(None, Some(&gate), [&mut gl, &mut gr]);
    let mut ps_direct_51 = PluckedString::new(SR_48K, studio_pluck_params());
    ps_direct_51.pluck(0.51);
    let mut dl = vec![0.0_f32; frames];
    let mut dr = vec![0.0_f32; frames];
    ps_direct_51.process_planar(None, None, [&mut dl, &mut dr]);
    assert_eq!(fnv1a_stereo(&gl, &gr), fnv1a_stereo(&dl, &dr));

    let mut ps_p8 = PluckedString::new(SR_48K, studio_pluck_params());
    assert!(ps_p8.set_parameter(8, 1.0));
    ps_p8.process_planar(None, None, [&mut gl, &mut gr]);
    assert_eq!(fnv1a_stereo(&gl, &gr), results.last().unwrap().4); // matches MIDI 127

    // 2. Bow velocity applicability:
    //    `PluckedString` bow mode has NO internal MIDI velocity slot! Bowing is gated strictly
    //    by `(bowPressure as f64) > 0.001_f64` and scaled at output by `p[7] level`.
    //    Subtle IEEE-754 f32->f64 edge: `0.001_f32 as f64 == 0.0010000000474974513 > 0.001_f64`,
    //    so `0.001_f32` ACTUALLY activates faint rosin (`~1.87e-5`) while `0.000999_f32` is exact `0.0`!
    let bow_pressures = [0.0_f32, 0.000999, 0.001, 0.002, 0.01, 0.05, 0.15, 0.46, 1.0];
    let mut bow_rows = Vec::new();
    for &bp in &bow_pressures {
        let mut ps = PluckedString::new(SR_48K, studio_bow_params(bp));
        let mut l = vec![0.0_f32; frames];
        let mut r = vec![0.0_f32; frames];
        ps.process_planar(None, None, [&mut l, &mut r]);
        let (peak, rms, dbfs) = peak_rms_dbfs(&l, &r);
        let hash = fnv1a_stereo(&l, &r);
        bow_rows.push((bp, peak, rms, dbfs, hash));
    }
    assert_eq!(bow_rows[0].1, 0.0, "bowPressure=0.0 must be exact 0.0");
    assert_eq!(
        bow_rows[1].1, 0.0,
        "bowPressure=0.000999_f32 (<= 0.001_f64) must be exact 0.0"
    );
    assert!(
        bow_rows[2].1 > 0.0 && bow_rows[2].1 < 1e-4,
        "bowPressure=0.001_f32 rounds above 0.001_f64 and emits faint rosin"
    );
    assert!(bow_rows[3].1 > bow_rows[2].1);

    // Host-mapped MIDI velocity 1/127 -> `bowPressure=0.46`, `level=0.85 * (1/127)` vs `vel=96`.
    let render_host_vel_bow = |mv: u8| -> (f32, f32, f32) {
        let mut p = studio_bow_params(0.46);
        p[7] = 0.85 * (mv as f32 / 127.0);
        let mut ps = PluckedString::new(SR_48K, p);
        let mut l = vec![0.0_f32; frames];
        let mut r = vec![0.0_f32; frames];
        ps.process_planar(None, None, [&mut l, &mut r]);
        peak_rms_dbfs(&l, &r)
    };
    let (bv1_p, bv1_r, bv1_db) = render_host_vel_bow(1);
    let (bv96_p, bv96_r, bv96_db) = render_host_vel_bow(96);
    assert!(bv1_p > 1e-4 && (bv96_p / bv1_p - 96.0).abs() < 0.05);

    println!(
        "P100_PLUCK_VELOCITIES (MIDI 60, 48kHz, 1 beat = 24000f, burst_vel=vel.clamp(0.05,1.5)):"
    );
    for (mv, peak, rms, dbfs, hash) in &results {
        println!("  vel={mv:3} peak={peak:.6} rms={rms:.6} dbfs={dbfs:6.2} hash={hash:#018x}");
    }
    println!(
        "P101_BOW_PRESSURE_SWEEP (MIDI 60, 48kHz, 1 beat = 24000f, active iff (bowPressure as f64) > 0.001):"
    );
    for (bp, peak, rms, dbfs, hash) in &bow_rows {
        println!(
            "  bowPressure={bp:.6} peak={peak:.6} rms={rms:.6} dbfs={dbfs:7.2} hash={hash:#018x}"
        );
    }
    println!(
        "P101_BOW_HOST_LEVEL_VEL vel1=(peak={bv1_p:.6}, rms={bv1_r:.6}, dbfs={bv1_db:.2}) vel96=(peak={bv96_p:.6}, rms={bv96_r:.6}, dbfs={bv96_db:.2}) ratio={:.2}x",
        bv96_p / bv1_p
    );
}

#[test]
fn p102_p103_true_zero_rests_vs_natural_release_tails_1beat_and_4beats() {
    let beat = BEAT_120BPM_48K; // 24,000 frames = 0.5 s
    let zero_beat = vec![0.0_f32; beat];
    let zero_beat_hash = fnv1a_stereo(&zero_beat, &zero_beat);

    // 1. Intentional TRUE ZERO rests:
    //    (a) Empty score / idle instance (never triggered)
    //    (b) Explicit hard-stop rest after sounding bow (`bowPressure=0.0` + `reset()`)
    let mut idle = PluckedString::new(SR_48K, studio_pluck_params());
    let mut il = vec![0.0_f32; beat];
    let mut ir = vec![0.0_f32; beat];
    idle.process_planar(None, None, [&mut il, &mut ir]);
    assert_eq!(fnv1a_stereo(&il, &ir), zero_beat_hash);

    let mut hard_stop_bow = PluckedString::new(SR_48K, studio_bow_params(0.46));
    hard_stop_bow.process_planar(None, None, [&mut il, &mut ir]);
    assert!(peak_rms_dbfs(&il, &ir).0 > 0.05);
    assert!(hard_stop_bow.set_parameter(5, 0.0));
    hard_stop_bow.reset();
    hard_stop_bow.process_planar(None, None, [&mut il, &mut ir]);
    assert_eq!(fnv1a_stereo(&il, &ir), zero_beat_hash);

    // 2. Natural release tail after 1 beat (0.5 s) and 4 beats (2.0 s) of rest:
    //    - Pluck (`decay = 1.2 s`, `vel = 96/127`): triggers at frame 0, rings naturally for 6 beats.
    //    - Bow (`decay = 2.4 s`, `bowPressure = 0.46` for beat 0, then `0.0` at beat 1): rings for 5 beats.
    //    - Fast-decay Pluck (`decay = 0.15 s`): reaches automatic waveguide idle-wipe (`quiet_samples == 8192`)
    //      BEFORE beat 4, proving natural transition from quiet tail to exact `0.0`!
    let measure_tail = |mut ps: PluckedString, bow_active_beats: usize, total_beats: usize| {
        let total = beat * total_beats;
        let mut l = vec![0.0_f32; total];
        let mut r = vec![0.0_f32; total];
        if bow_active_beats > 0 {
            let cut = beat * bow_active_beats;
            ps.process_planar(None, None, [&mut l[..cut], &mut r[..cut]]);
            assert!(ps.set_parameter(5, 0.0));
            ps.process_planar(None, None, [&mut l[cut..], &mut r[cut..]]);
        } else {
            ps.pluck(96.0 / 127.0);
            ps.process_planar(None, None, [&mut l, &mut r]);
        }
        let release_origin = if bow_active_beats > 0 {
            beat * bow_active_beats
        } else {
            0
        };
        let b1 = release_origin + beat;
        let b4 = release_origin + beat * 4;
        let m1 = peak_rms_dbfs(&l[b1..b1 + beat], &r[b1..b1 + beat]);
        let m4 = peak_rms_dbfs(&l[b4..b4 + beat], &r[b4..b4 + beat]);
        let last_nonzero = (0..total).rev().find(|&i| l[i] != 0.0 || r[i] != 0.0);
        (
            m1,
            m4,
            last_nonzero,
            fnv1a_stereo(&l[b4..b4 + beat], &r[b4..b4 + beat]),
        )
    };

    let (plk_1b, plk_4b, plk_last_nz, plk_4b_h) =
        measure_tail(PluckedString::new(SR_48K, studio_pluck_params()), 0, 6);
    let (bow_1b, bow_4b, bow_last_nz, bow_4b_h) =
        measure_tail(PluckedString::new(SR_48K, studio_bow_params(0.46)), 1, 6);

    let mut fast_p = studio_pluck_params();
    fast_p[1] = 0.15;
    let (fast_1b, fast_4b, fast_last_nz, fast_4b_h) =
        measure_tail(PluckedString::new(SR_48K, fast_p), 0, 6);

    println!(
        "P102_TRUE_ZERO_REST zero_beat_hash={zero_beat_hash:#018x} (idle == hard_stop_bow == exact 0.0)"
    );
    println!(
        "P103_PLUCK_TAIL (decay=1.2s) after_1beat=(peak={:.6}, rms={:.6}, dbfs={:.2}) after_4beats=(peak={:.6}, rms={:.6}, dbfs={:.2}) last_nz={:?} beat4_hash={plk_4b_h:#018x}",
        plk_1b.0, plk_1b.1, plk_1b.2, plk_4b.0, plk_4b.1, plk_4b.2, plk_last_nz
    );
    println!(
        "P103_BOW_TAIL   (decay=2.4s) after_1beat=(peak={:.6}, rms={:.6}, dbfs={:.2}) after_4beats=(peak={:.6}, rms={:.6}, dbfs={:.2}) last_nz={:?} beat4_hash={bow_4b_h:#018x}",
        bow_1b.0, bow_1b.1, bow_1b.2, bow_4b.0, bow_4b.1, bow_4b.2, bow_last_nz
    );
    println!(
        "P103_FAST_PLUCK (decay=0.15s) after_1beat=(peak={:.6}, rms={:.6}, dbfs={:.2}) after_4beats=(peak={:.1e}, exact_zero=true) idle_wipe_last_nz={:?}",
        fast_1b.0, fast_1b.1, fast_1b.2, fast_4b.0, fast_last_nz
    );

    assert!(plk_1b.0 > 1e-3 && plk_4b.0 > 0.0 && plk_1b.1 > plk_4b.1 * 10.0);
    assert!(bow_1b.0 > 1e-2 && bow_4b.0 > 1e-4 && bow_1b.1 > bow_4b.1 * 3.0);
    // Fast decay must hit automatic waveguide idle wipe (exact 0.0) well before beat 4!
    assert_eq!(fast_4b.0, 0.0);
    assert_eq!(fast_4b_h, zero_beat_hash);
    assert!(fast_last_nz.unwrap() > DELAY_SIZE && fast_last_nz.unwrap() < beat * 4);
}

#[test]
fn p100_p103_fallbacks_end_of_range_and_non_integral_beat_rounding() {
    // Fallback 1: Note scheduled right at end-of-range (`range = 48,000` frames).
    // Pluck burst window starts with `sin(0) == 0.0`, so `start = range - 1` produces exact 0.0
    // inside `[0, range)`, whereas `start = range - 2` produces 1 nonzero sample at `range - 1`.
    // Bow rosin starts on the exact onset frame `start`, so `start = range - 1` IS nonzero!
    let range = 48_000usize;
    let render_at = |is_bow: bool, start: usize| -> (f32, usize) {
        let mut ps = PluckedString::new(
            SR_48K,
            if is_bow {
                studio_bow_params(0.0)
            } else {
                studio_pluck_params()
            },
        );
        let mut l = vec![0.0_f32; range];
        let mut r = vec![0.0_f32; range];
        if start < range {
            ps.process_planar(None, None, [&mut l[..start], &mut r[..start]]);
            if is_bow {
                assert!(ps.set_parameter(5, 0.46));
            } else {
                ps.pluck(96.0 / 127.0);
            }
            ps.process_planar(None, None, [&mut l[start..], &mut r[start..]]);
        } else {
            ps.process_planar(None, None, [&mut l, &mut r]);
        }
        let peak = l.iter().chain(&r).fold(0.0_f32, |acc, &v| acc.max(v.abs()));
        let nz = (0..range).filter(|&i| l[i] != 0.0 || r[i] != 0.0).count();
        (peak, nz)
    };

    let (plk_end, plk_end_nz) = render_at(false, range);
    let (plk_m1, plk_m1_nz) = render_at(false, range - 1);
    let (plk_m2, plk_m2_nz) = render_at(false, range - 2);
    let (bow_end, bow_end_nz) = render_at(true, range);
    let (bow_m1, bow_m1_nz) = render_at(true, range - 1);
    let (bow_m2, bow_m2_nz) = render_at(true, range - 2);

    assert_eq!((plk_end, plk_end_nz), (0.0, 0));
    assert_eq!((plk_m1, plk_m1_nz), (0.0, 0)); // sin(0)=0 on trigger frame -> clipped out!
    assert!(plk_m2 > 1e-4 && plk_m2_nz == 1);
    assert_eq!((bow_end, bow_end_nz), (0.0, 0));
    assert!(bow_m1 > 1e-4 && bow_m1_nz == 1); // bow excites immediately on onset frame!
    assert!(bow_m2 > 1e-4 && bow_m2_nz == 2);

    // Fallback 2: Non-integral beat rounding across 16 beats (`127 BPM @ 48 kHz`, `117 BPM @ 48 kHz`,
    // `128 BPM @ 44.1 kHz`). Compare cumulative `round(b * fpb)` (bounded <= 0.5 frame error)
    // against naive `b * floor(fpb)` (linearly accumulating drift) on an actual audio render!
    let cases = [
        ("127bpm_48k", 127.0_f64, 48_000.0_f64),
        ("117bpm_48k", 117.0_f64, 48_000.0_f64),
        ("128bpm_44k1", 128.0_f64, 44_100.0_f64),
    ];
    println!(
        "FALLBACK1_END_OF_RANGE pluck[end=({plk_end:.1e},{plk_end_nz}), end-1=({plk_m1:.1e},{plk_m1_nz}), end-2=({plk_m2:.5},{plk_m2_nz})] bow[end=({bow_end:.1e},{bow_end_nz}), end-1=({bow_m1:.5},{bow_m1_nz}), end-2=({bow_m2:.5},{bow_m2_nz})]"
    );
    for (label, bpm, sr) in cases {
        let fpb = sr * 60.0 / bpm;
        let beats = 16usize;
        let round_onsets: Vec<usize> = (0..beats)
            .map(|b| (b as f64 * fpb).round() as usize)
            .collect();
        let floor_step = fpb.floor() as usize;
        let floor_onsets: Vec<usize> = (0..beats).map(|b| b * floor_step).collect();
        let max_round_err = (0..beats)
            .map(|b| (round_onsets[b] as f64 - b as f64 * fpb).abs())
            .fold(0.0_f64, f64::max);
        let max_floor_drift = round_onsets[beats - 1] - floor_onsets[beats - 1];

        // Render beat 15..16 comparison slice around the 16th beat onset (`b = 15`)
        let render_onsets = |onsets: &[usize]| -> u64 {
            let total = round_onsets[beats - 1] + 2_048;
            let mut ps = PluckedString::new(sr as f32, studio_pluck_params());
            let mut l = vec![0.0_f32; total];
            let mut r = vec![0.0_f32; total];
            let mut pos = 0usize;
            for &ev in onsets {
                if ev > pos {
                    ps.process_planar(None, None, [&mut l[pos..ev], &mut r[pos..ev]]);
                    pos = ev;
                }
                ps.pluck(96.0 / 127.0);
            }
            if pos < total {
                ps.process_planar(None, None, [&mut l[pos..], &mut r[pos..]]);
            }
            fnv1a_stereo(&l, &r)
        };
        let h_round = render_onsets(&round_onsets);
        let h_floor = render_onsets(&floor_onsets);
        assert!(max_round_err <= 0.500_001);
        assert!(max_floor_drift >= 2);
        assert_ne!(h_round, h_floor);
        println!(
            "FALLBACK2_BEAT_ROUND {label} fpb={fpb:.5} beat15_round={} beat15_floor={} drift_frames={max_floor_drift} max_round_err={max_round_err:.3}f h_round={h_round:#018x} h_floor={h_floor:#018x}",
            round_onsets[beats - 1],
            floor_onsets[beats - 1]
        );
    }
}
