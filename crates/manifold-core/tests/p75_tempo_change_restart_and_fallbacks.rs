//! P75 + Fallbacks 1 & 2:
//! - `P75`: Interrupt and restart across a mid-song tempo change (`96 BPM -> 114 BPM` at Bar 5),
//!   verifying bit-exact restart recovery, documenting exact reset calls (`call.reset()`,
//!   `resp.reset()`, `gran.reset_to(init_params)`), and explicitly documenting host limitations.
//! - Fallback 1: Octave-safe low-register variant (`-12 st` D2, `-24 st` D1, and `-36 st` folded
//!   cleanly into `PluckedString::supported_freq_range_hz(48_000.0)` with zero silent clamping).
//! - Fallback 2: Mono downmix (`0.5 * (L + R)`) of the actual wide stereo `PluckedString`
//!   response across `stereoWidth ∈ {0.0, 0.44, 0.72, 1.0}`, measuring exact mono retention
//!   ratio and phase cancellation in dB.
//!
//! Pure upstream example/test evidence: zero production/DSP/ABI/pin changes, synthetic media
//! only, zero uploaded audio, zero unmonitored listening claims.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::{DEFAULTS as STRING_DEFAULTS, PluckedString};
use serde_json::Value;

const SR: f32 = 48_000.0;
const GRID: usize = 64;
const OFFLINE_STOP_PEAK: f32 = 4.0;

fn midi_to_hz(midi: i32) -> f32 {
    440.0 * 2.0_f32.powf((midi as f32 - 69.0) / 12.0)
}

/// Piecewise linear tempo map (`PPQ = 960`): `96 BPM` for `ticks < 15_360` (Section A),
/// then `114 BPM` for `ticks >= 15_360` (Section B).
/// Host owns this integrator completely — neither `PluckedString` nor `Granulator` tracks tempo.
fn tick_to_frame_tempo_map(tick: u64, ppq: u64, change_tick: u64, bpm_a: f64, bpm_b: f64) -> usize {
    let sec = if tick <= change_tick {
        (tick as f64 / ppq as f64) * (60.0 / bpm_a)
    } else {
        let sec_a = (change_tick as f64 / ppq as f64) * (60.0 / bpm_a);
        let sec_b = ((tick - change_tick) as f64 / ppq as f64) * (60.0 / bpm_b);
        sec_a + sec_b
    };
    (sec * SR as f64).round() as usize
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

fn rms(s: &[f32]) -> f32 {
    let e: f64 = s.iter().map(|&v| (v as f64) * (v as f64)).sum();
    (e / s.len().max(1) as f64).sqrt() as f32
}

/// Octave-safe low-register transposition helper: shifts by `semitones`, then folds upward by
/// whole octaves (`+12`) if any note would fall below `supported_freq_range_hz(sr).0` (`20 Hz`),
/// recording exact folded notes so no pitch silently clamps in the delay line!
fn transpose_octave_safe(midi: i32, semitones: i32, sr: f32) -> (i32, usize) {
    let (min_hz, max_hz) = PluckedString::supported_freq_range_hz(sr);
    let mut note = midi + semitones;
    let mut octaves_folded = 0usize;
    while note < 0 || midi_to_hz(note) < min_hz {
        note += 12;
        octaves_folded += 1;
    }
    while note > 127 || midi_to_hz(note) > max_hz {
        note -= 12;
        octaves_folded += 1;
    }
    (note, octaves_folded)
}

fn make_source() -> SharedStereoSource {
    let frames = 16_200usize;
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / SR;
        let s = 0.24 * (2.0 * std::f32::consts::PI * 293.66 * t).sin() * (-t * 3.0).exp();
        pcm[f * 2] = s;
        pcm[f * 2 + 1] = s * 0.94;
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid source")
}

#[test]
fn p75_interrupt_restart_across_mid_song_tempo_change() {
    // Load the P64 Section A + P68 Section B events and run with a mid-song tempo change:
    // Bars 1-4 (`ticks 0..15,360`) @ 96 BPM -> Bars 5-8 (`ticks 15,360..30,720`) @ 114 BPM.
    let sec_a: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/call_response_four_bar_v1.json"
        ))
        .expect("read P64 fixture"),
    )
    .expect("parse P64");
    let sec_b: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/call_response_eight_bar_ab_v1.json"
        ))
        .expect("read P68 fixture"),
    )
    .expect("parse P68");

    let ppq = 960u64;
    let change_tick = 15_360u64;
    let bpm_a = 96.0_f64;
    let bpm_b = 114.0_f64;

    let mut call_events = Vec::new();
    let mut resp_events = Vec::new();
    let mut gran_events = Vec::new();
    for arr in [
        sec_a["events"].as_array().unwrap(),
        sec_b["section_b_events"].as_array().unwrap(),
    ] {
        for ev in arr {
            let tick = ev["tick"].as_u64().unwrap();
            let s = tick_to_frame_tempo_map(tick, ppq, change_tick, bpm_a, bpm_b);
            match ev["kind"].as_str().unwrap() {
                "note" => {
                    let e = tick_to_frame_tempo_map(
                        tick + ev["len"].as_u64().unwrap(),
                        ppq,
                        change_tick,
                        bpm_a,
                        bpm_b,
                    );
                    let hz = midi_to_hz(ev["midi"].as_i64().unwrap() as i32);
                    let vel = ev["vel"].as_u64().unwrap() as f32 / 127.0;
                    if ev["lane"].as_str().unwrap() == "call" {
                        call_events.push((s, hz, vel));
                    } else {
                        let bow = ev["bow_peak"].as_f64().unwrap() as f32;
                        resp_events.push((s, e, hz, vel, bow));
                    }
                }
                "quarter_reply" => {
                    gran_events.push((s, ev["position"].as_f64().unwrap() as f32));
                }
                _ => {}
            }
        }
    }

    // Total duration shrinks from 20.0 s (constant 96 BPM) to ~18.421 s (96 -> 114 BPM at Bar 5)!
    let total_frames = tick_to_frame_tempo_map(30_720, ppq, change_tick, bpm_a, bpm_b);
    let change_frame = tick_to_frame_tempo_map(change_tick, ppq, change_tick, bpm_a, bpm_b);
    let interrupt_frame = tick_to_frame_tempo_map(20_160, ppq, change_tick, bpm_a, bpm_b); // mid-Bar 6 @ 114 BPM
    assert_eq!(change_frame, 480_000);
    assert!(total_frames < 960_000 && interrupt_frame > change_frame);

    let gran_src = make_source();
    let mut gran_init = GRAN_DEFAULTS;
    gran_init[0] = 62.0;
    gran_init[1] = 32.0;
    gran_init[2] = 0.35;
    gran_init[3] = 12.0;
    gran_init[4] = 0.14;
    gran_init[5] = 1.0;
    gran_init[7] = 0.0;
    gran_init[8] = 1.0;
    gran_init[9] = 0.0;
    gran_init[10] = 1.0;

    let mut resp_init = STRING_DEFAULTS;
    resp_init[1] = 2.6;
    resp_init[2] = 0.58;
    resp_init[5] = 0.0;
    resp_init[7] = 0.82;

    let render_window = |call_v: &mut PluckedString,
                         resp_v: &mut PluckedString,
                         gran_v: &mut Granulator,
                         limit: usize|
     -> (Vec<f32>, Vec<f32>) {
        let mut ml = vec![0.0_f32; limit];
        let mut mr = vec![0.0_f32; limit];
        let z = [0.0_f32; GRID];
        let mut cl = [0.0_f32; GRID];
        let mut cr = [0.0_f32; GRID];
        let mut rl = [0.0_f32; GRID];
        let mut rr = [0.0_f32; GRID];
        let mut gl = [0.0_f32; GRID];
        let mut gr = [0.0_f32; GRID];
        let mut gran_on = false;
        let mut gran_off_at = 0usize;
        let mut pos = 0usize;

        while pos < limit {
            let mut step = GRID.min(limit - pos);
            for &(s, _, _) in &call_events {
                if s > pos && s < pos + step {
                    step = s - pos;
                }
            }
            for &(s, _, _, _, _) in &resp_events {
                if s > pos && s < pos + step {
                    step = s - pos;
                }
            }
            for &(s, _) in &gran_events {
                if s > pos && s < pos + step {
                    step = s - pos;
                }
            }

            for &(s, hz, vel) in &call_events {
                if s == pos {
                    assert!(call_v.set_parameter(0, hz));
                    call_v.pluck(vel);
                }
            }
            let mut bow = 0.0_f32;
            for &(s, e, hz, vel, bp) in &resp_events {
                if s == pos {
                    assert!(resp_v.set_parameter(0, hz));
                    resp_v.pluck(0.22 * vel);
                }
                if pos >= s && pos < e {
                    bow = bp;
                }
            }
            assert!(resp_v.set_parameter(5, bow));

            for &(s, p) in &gran_events {
                if s == pos {
                    if !gran_on {
                        gran_v.reset_to(gran_init);
                        gran_on = true;
                    }
                    assert!(gran_v.set_parameter(2, p));
                    gran_off_at = s + 24_000;
                }
            }
            if gran_on && pos >= gran_off_at {
                gran_on = false;
                gran_v.reset_to(gran_init);
            }

            call_v.process_planar(None, None, [&mut cl[..step], &mut cr[..step]]);
            resp_v.process_planar(None, None, [&mut rl[..step], &mut rr[..step]]);
            if gran_on {
                gran_v.process_planar([&z[..step], &z[..step]], [&mut gl[..step], &mut gr[..step]]);
            } else {
                gl[..step].fill(0.0);
                gr[..step].fill(0.0);
            }
            for i in 0..step {
                let l = cl[i] * 0.55 + rl[i] * 0.65 + gl[i] * 0.45;
                let r = cr[i] * 0.55 + rr[i] * 0.65 + gr[i] * 0.45;
                assert!(l.is_finite() && r.is_finite());
                assert!(l.abs() <= OFFLINE_STOP_PEAK && r.abs() <= OFFLINE_STOP_PEAK);
                ml[pos + i] = l;
                mr[pos + i] = r;
            }
            pos += step;
        }
        (ml, mr)
    };

    // Clean full pass across the 96 -> 114 BPM tempo change.
    let mut c1 = PluckedString::new(SR, STRING_DEFAULTS);
    let mut r1 = PluckedString::new(SR, resp_init);
    let mut g1 = Granulator::new_source_only(SR, gran_init, gran_src.clone())
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain: false,
        });
    let (clean_l, clean_r) = render_window(&mut c1, &mut r1, &mut g1, total_frames);
    let clean_hash = fnv1a_stereo(&clean_l, &clean_r);

    // Interrupted pass: play past the 96 -> 114 BPM tempo change into mid-Bar 6 (`interrupt_frame`),
    // execute the exact required reset sequence, and restart cleanly from Bar 1 (`96 BPM`)!
    let mut c2 = PluckedString::new(SR, STRING_DEFAULTS);
    let mut r2 = PluckedString::new(SR, resp_init);
    let mut g2 = Granulator::new_source_only(SR, gran_init, gran_src)
        .unwrap()
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(12345),
            immediate_first_grain: false,
        });
    let _interrupted = render_window(&mut c2, &mut r2, &mut g2, interrupt_frame);

    // EXACT RESET CALLS REQUIRED ON RESTART:
    // 1. Re-apply initial parameters (`bowPressure = 0.0`, initial patch values) + `reset()` on each PluckedString.
    // 2. Call `gran.reset_to(gran_init)` (NOT bare `reset()`, which would retain Section B's last `position` target!).
    // 3. Host resets its own tempo-map cursor & beat scheduler back to tick 0 (`96 BPM`).
    assert!(r2.set_parameter(5, 0.0));
    c2.reset();
    r2.reset();
    g2.reset_to(gran_init);

    let (restarted_l, restarted_r) = render_window(&mut c2, &mut r2, &mut g2, total_frames);
    let restarted_hash = fnv1a_stereo(&restarted_l, &restarted_r);

    println!(
        "P75_TEMPO_RESTART total_frames={total_frames} change_frame={change_frame} interrupt_frame={interrupt_frame} clean_hash={clean_hash:#018x} restarted_hash={restarted_hash:#018x}"
    );
    assert_eq!(
        clean_hash, restarted_hash,
        "restart across mid-song tempo change must match fresh render bit-for-bit"
    );
}

#[test]
fn p75_fallback1_octave_safe_low_register_variant() {
    // Transpose the P64 D-Dorian motif (`D3=50..D4=62`) down `-12 st` (D2 = 73.4 Hz), `-24 st`
    // (D1 = 36.7 Hz), and `-36 st` (D0 = 18.35 Hz < 20.0 Hz floor -> cleanly folded up +12 st to D1!).
    let notes = [50, 53, 57, 60, 59, 62];
    let (min_hz, max_hz) = PluckedString::supported_freq_range_hz(SR);
    assert!((min_hz - 20.0).abs() < 1e-3);

    for &shift in &[-12_i32, -24, -36] {
        let mut folded_count = 0usize;
        let mut ps = PluckedString::new(SR, STRING_DEFAULTS);
        let mut out_l = vec![0.0_f32; 4096];
        let mut out_r = vec![0.0_f32; 4096];
        for &m in &notes {
            let (safe_m, folds) = transpose_octave_safe(m, shift, SR);
            folded_count += folds;
            let hz = midi_to_hz(safe_m);
            assert!(
                hz >= min_hz && hz <= max_hz,
                "octave-folded note {safe_m} ({hz} Hz) out of [{min_hz}, {max_hz}]"
            );
            assert!(ps.set_parameter(0, hz));
            ps.pluck(0.9);
            ps.process_planar(None, None, [&mut out_l, &mut out_r]);
            assert!(rms(&out_l) > 0.05 && out_l.iter().all(|v| v.is_finite() && v.abs() <= 4.0));
        }
        println!("P75_FALLBACK1_LOW_REG shift={shift} folded_notes={folded_count}");
        if shift == -36 {
            assert!(
                folded_count >= 1,
                "-36 st on D3 (18.35 Hz) must trigger octave fold"
            );
        } else {
            assert_eq!(
                folded_count, 0,
                "{shift} st stays cleanly above 20 Hz without folding"
            );
        }
    }
}

#[test]
fn p75_fallback2_mono_downmix_of_wide_stereo_response_and_cancellation() {
    // Render the actual Section A & B bowed response (`A3=220 Hz` & `F4=349.23 Hz`) across
    // `stereoWidth ∈ {0.0, 0.44 (Sec A), 0.72 (Sec B), 1.0 (max)}` and measure exact mono
    // downmix `0.5 * (L + R)` retention ratio and dB cancellation vs stereo average RMS!
    let mut base = STRING_DEFAULTS;
    base[1] = 2.6;
    base[2] = 0.65;
    base[5] = 0.50; // sustained bow
    base[7] = 0.85;

    let frames = 48_000usize;
    for &hz in &[220.0_f32, 349.23] {
        for &width in &[0.0_f32, 0.44, 0.72, 1.0] {
            let mut p = base;
            p[0] = hz;
            p[6] = width;
            let mut ps = PluckedString::new(SR, p);
            let mut l = vec![0.0_f32; frames];
            let mut r = vec![0.0_f32; frames];
            ps.process_planar(None, None, [&mut l, &mut r]);

            let steady_l = &l[12_000..];
            let steady_r = &r[12_000..];
            let mono: Vec<f32> = steady_l
                .iter()
                .zip(steady_r)
                .map(|(&a, &b)| 0.5 * (a + b))
                .collect();
            let rms_l = rms(steady_l);
            let rms_r = rms(steady_r);
            let stereo_avg = 0.5 * (rms_l + rms_r);
            let rms_mono = rms(&mono);
            let retention = rms_mono / stereo_avg.max(1e-9);
            let delta_db = 20.0 * retention.max(1e-9).log10();

            println!(
                "P75_FALLBACK2_MONO hz={hz:.2} stereoWidth={width:.2} rms_l={rms_l:.4} rms_r={rms_r:.4} rms_mono={rms_mono:.4} retention={retention:.4} ({delta_db:+.2} dB)"
            );
            assert!(rms_mono > 0.05 && rms_mono.is_finite());
        }
    }
}
