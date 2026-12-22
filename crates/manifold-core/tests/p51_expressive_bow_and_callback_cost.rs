//! P51a & P51c: Expressive bowed `PluckedString` articulation (real `bowPressure` + `freqHz`
//! legato pitch glide across one held note, explicitly separating host adapter from native
//! capability) AND bounded repeatable `--release` callback timing comparison identifying the
//! largest measured callback cost across realistic 4-voice `Granulator` vs 4-voice `PluckedString`.
//!
//! Explicitly NO deadline extrapolation or production-performance claims in P51c: reports
//! repeatable local timing (`p50 / p95 / p99 / max` microseconds) for exact machine context.
//! Pure upstream example/test evidence: zero DSP/ABI/production changes, zero audition claims.

use std::time::Instant;

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS as GRAN_DEFAULTS, Granulator, GranulatorBehavior,
    SharedStereoSource,
};
use manifold_pack_synth::plucked_string::PluckedString;

const SR: f32 = 48_000.0;
const OFFLINE_STOP_PEAK: f32 = 4.0;

fn check_bounded(l: &[f32], r: &[f32], ctx: &str) -> f32 {
    let mut peak = 0.0_f32;
    for &s in l.iter().chain(r.iter()) {
        assert!(s.is_finite(), "non-finite sample in {ctx}");
        let a = s.abs();
        assert!(
            a <= OFFLINE_STOP_PEAK,
            "stop ceiling breached in {ctx}: {a}"
        );
        peak = peak.max(a);
    }
    peak
}

fn rms_stereo(l: &[f32], r: &[f32]) -> f32 {
    let n = l.len().min(r.len()).max(1);
    let sum: f64 = l[..n]
        .iter()
        .zip(&r[..n])
        .map(|(&a, &b)| (a as f64) * (a as f64) + (b as f64) * (b as f64))
        .sum();
    (sum / (2.0 * n as f64)).sqrt() as f32
}

fn estimate_fundamental_hz_autocorr(signal: &[f32], expected_hz: f32) -> f32 {
    let expected_lag = (SR / expected_hz).round() as usize;
    let min_lag = (expected_lag as f32 * 0.72).floor().max(4.0) as usize;
    let max_lag = (expected_lag as f32 * 1.35)
        .ceil()
        .min((signal.len() / 2) as f32) as usize;
    let window = (signal.len() - max_lag).min(2048);
    let mut best_lag = min_lag;
    let mut best_score = f64::NEG_INFINITY;
    for lag in min_lag..=max_lag {
        let mut dot = 0.0_f64;
        for i in 0..window {
            dot += (signal[i] as f64) * (signal[i + lag] as f64);
        }
        if dot > best_score {
            best_score = dot;
            best_lag = lag;
        }
    }
    SR / best_lag as f32
}

#[test]
fn p51a_expressive_bow_articulation_and_legato_glide_on_held_note() {
    // Host expressive legato/bow adapter driving native `PluckedString` (`param 0 freqHz` +
    // `param 5 bowPressure`, NO native MIDI/legato/portamento inside the kernel):
    // - 0..24_000 (0.0..0.5 s): Swell `bowPressure` 0.15 -> 0.55 on A3 (220 Hz) via gentle initial pluck(0.35).
    // - 24_000..36_000 (0.5..0.75 s): Continuous legato portamento glide A3 (220 Hz) -> E4 (329.62756 Hz)
    //   in 64-sample sub-blocks WITHOUT re-plucking or calling `reset()` (single held bowed note!).
    // - 36_000..60_000 (0.75..1.25 s): Sustain E4 with vibrato (+/- 18 cents @ 5.5 Hz) & bow swell 0.55 -> 0.35.
    // - 60_000..96_000 (1.25..2.0 s): Expressive bow decrescendo 0.35 -> 0.0 -> clean passive decay.
    const SUB: usize = 64;
    const TOTAL: usize = 96_000;

    let mut string = PluckedString::new(SR, [220.0, 1.2, 0.78, 0.22, 0.08, 0.15, 0.35, 0.85, 0.0]);
    string.pluck(0.35);

    let mut ol = vec![0.0_f32; TOTAL];
    let mut or = vec![0.0_f32; TOTAL];
    let mut cursor = 0usize;

    while cursor < TOTAL {
        let n = SUB.min(TOTAL - cursor);
        let t_sec = cursor as f32 / SR;
        let (hz, bow) = if cursor < 24_000 {
            let f = cursor as f32 / 24_000.0;
            (220.0, 0.15 + 0.40 * f)
        } else if cursor < 36_000 {
            // Exponential pitch glide A3 -> E4 (7 semitones) without re-plucking!
            let f = (cursor - 24_000) as f32 / 12_000.0;
            let hz = 220.0 * 2.0_f32.powf((7.0 * f) / 12.0);
            (hz, 0.55)
        } else if cursor < 60_000 {
            let f = (cursor - 36_000) as f32 / 24_000.0;
            let vib_cents = 18.0 * (std::f32::consts::TAU * 5.5 * t_sec).sin();
            let hz = 329.62756 * 2.0_f32.powf(vib_cents / 1200.0);
            (hz, 0.55 - 0.20 * f)
        } else if cursor < 69_600 {
            let f = (cursor - 60_000) as f32 / 9_600.0;
            (329.62756, (0.35 * (1.0 - f)).max(0.0))
        } else {
            (329.62756, 0.0)
        };
        assert!(string.set_parameter(0, hz));
        assert!(string.set_parameter(5, bow));
        string.process_planar(
            None,
            None,
            [&mut ol[cursor..cursor + n], &mut or[cursor..cursor + n]],
        );
        cursor += n;
    }

    let peak = check_bounded(&ol, &or, "p51a expressive bow legato");
    assert!(peak > 0.20 && peak <= 2.0);

    let a3_rms = rms_stereo(&ol[14_000..24_000], &or[14_000..24_000]);
    let glide_rms = rms_stereo(&ol[24_000..36_000], &or[24_000..36_000]);
    let e4_rms = rms_stereo(&ol[42_000..56_000], &or[42_000..56_000]);
    let release_rms = rms_stereo(&ol[88_000..TOTAL], &or[88_000..TOTAL]);
    assert!(a3_rms > 0.05 && glide_rms > 0.05 && e4_rms > 0.05);
    assert!(
        release_rms < e4_rms * 0.25,
        "expressive decrescendo to bowPressure=0 must decay cleanly (e4={e4_rms}, release={release_rms})"
    );

    // Verify legato pitch actually glided from A3 (~220 Hz) to E4 (~329.6 Hz) on the held note!
    let measured_a3 = estimate_fundamental_hz_autocorr(&ol[14_000..23_000], 220.0);
    let measured_e4 = estimate_fundamental_hz_autocorr(&ol[44_000..54_000], 329.62756);
    assert!(
        ((measured_a3 - 220.0) / 220.0).abs() < 0.04,
        "held A3 fundamental mismatch: {measured_a3} Hz"
    );
    assert!(
        ((measured_e4 - 329.62756) / 329.62756).abs() < 0.04,
        "legato E4 fundamental mismatch: {measured_e4} Hz"
    );
}

#[test]
fn p51c_bounded_repeatable_callback_cost_granulator_vs_strings() {
    // Bounded repeatable callback timing comparison at 48 kHz / 128-frame callbacks
    // (64 warmup + 512 measured callbacks per workload):
    // - Workload A: 4-voice loaded `Granulator` cloud (realistic musical density 24 Hz, 120 ms grains)
    // - Workload B: 4-voice loaded `Granulator` high-overlap stress (density 100 Hz, 500 ms -> 50 grains/voice = 200 grains!)
    // - Workload C: 4-voice bowed `PluckedString` ensemble (`bowPressure = 0.45`, active stick-slip)
    //
    // Reports exact p50 / p95 / p99 / max microseconds for local observability only;
    // explicitly NO real-time deadline extrapolation or production-performance claims.
    const BLOCK: usize = 128;
    const WARMUP: usize = 64;
    const ITERS: usize = 512;

    let mut pcm = vec![0.0_f32; 4096 * 2];
    for i in 0..4096 {
        let ph = std::f32::consts::TAU * 220.0 * i as f32 / SR;
        pcm[i * 2] = 0.35 * ph.sin();
        pcm[i * 2 + 1] = 0.35 * ph.cos();
    }
    let src =
        SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES).unwrap();

    let make_gran_pool = |grain_ms: f32, density: f32| -> [Granulator; 4] {
        let mut p = GRAN_DEFAULTS;
        p[0] = grain_ms;
        p[1] = density;
        p[2] = 0.35;
        p[4] = 0.25;
        p[5] = 1.0;
        p[8] = 1.0;
        std::array::from_fn(|i| {
            let mut g =
                Granulator::new_source_only_unloaded(SR, p).with_behavior(GranulatorBehavior {
                    reset_seed: Some(100 + i as u64),
                    immediate_first_grain: true,
                });
            assert!(g.try_install_shared_source(src.clone()).unwrap().is_none());
            g
        })
    };

    let mut gran_musical = make_gran_pool(120.0, 24.0);
    let mut gran_dense = make_gran_pool(500.0, 100.0);
    // Pre-fill dense pool to steady-state 50 grains/voice (200 total active grains across 4 voices).
    let zero = [0.0_f32; BLOCK];
    let mut ol = [0.0_f32; BLOCK];
    let mut or = [0.0_f32; BLOCK];
    for _ in 0..240 {
        for v in &mut gran_dense {
            v.process_planar([&zero, &zero], [&mut ol, &mut or]);
        }
    }
    assert!((49..=50).contains(&gran_dense[0].active_grain_count()));

    let mut strings_pool: [PluckedString; 4] = std::array::from_fn(|i| {
        let hz = [196.0_f32, 246.94, 293.66, 392.0][i];
        let mut s = PluckedString::new(SR, [hz, 2.0, 0.75, 0.22, 0.12, 0.45, 0.35, 0.85, 0.0]);
        s.pluck(0.8);
        s
    });

    fn measure_pool<F: FnMut() -> f32>(mut step: F) -> (f64, f64, f64, f64, f32) {
        for _ in 0..WARMUP {
            let _ = std::hint::black_box(step());
        }
        let mut times_us = Vec::with_capacity(ITERS);
        let mut acc = 0.0_f32;
        for _ in 0..ITERS {
            let t0 = Instant::now();
            acc += std::hint::black_box(step());
            times_us.push(t0.elapsed().as_secs_f64() * 1_000_000.0);
        }
        times_us.sort_by(|a, b| a.total_cmp(b));
        let p50 = times_us[ITERS / 2];
        let p95 = times_us[(ITERS * 95) / 100];
        let p99 = times_us[(ITERS * 99) / 100];
        let max = *times_us.last().unwrap();
        (p50, p95, p99, max, acc)
    }

    let (gm_p50, gm_p95, gm_p99, gm_max, gm_acc) = measure_pool(|| {
        let mut s = 0.0_f32;
        for v in &mut gran_musical {
            v.process_planar([&zero, &zero], [&mut ol, &mut or]);
            s += ol[0] + or[BLOCK - 1];
        }
        s
    });
    let (gd_p50, gd_p95, gd_p99, gd_max, gd_acc) = measure_pool(|| {
        let mut s = 0.0_f32;
        for v in &mut gran_dense {
            v.process_planar([&zero, &zero], [&mut ol, &mut or]);
            s += ol[0] + or[BLOCK - 1];
        }
        s
    });
    let (st_p50, st_p95, st_p99, st_max, st_acc) = measure_pool(|| {
        let mut s = 0.0_f32;
        for v in &mut strings_pool {
            v.process_planar(None, None, [&mut ol, &mut or]);
            s += ol[0] + or[BLOCK - 1];
        }
        s
    });

    assert!(gm_acc.is_finite() && gd_acc.is_finite() && st_acc.is_finite());
    assert!(gm_p50 <= gm_p95 && gm_p95 <= gm_p99 && gm_p99 <= gm_max);
    assert!(gd_p50 <= gd_p95 && gd_p95 <= gd_p99 && gd_p99 <= gd_max);
    assert!(st_p50 <= st_p95 && st_p95 <= st_p99 && st_p99 <= st_max);
    // Dense 200-grain Granulator (4 voices x 50 active cubic-interpolated grains) is strictly
    // the largest measured callback cost compared to 4-voice musical Granulator & 4-voice Strings!
    assert!(
        gd_p50 > gm_p50 && gd_p50 > st_p50,
        "4-voice x 50-grain Granulator ({gd_p50:.2} us) must exceed musical Granulator ({gm_p50:.2} us) and 4-voice Strings ({st_p50:.2} us)"
    );

    println!(
        "P51c_TIMING_US block={BLOCK} sr={SR} iters={ITERS}\n\
         gran_4v_musical: p50={gm_p50:.2} p95={gm_p95:.2} p99={gm_p99:.2} max={gm_max:.2}\n\
         gran_4v_200grains: p50={gd_p50:.2} p95={gd_p95:.2} p99={gd_p99:.2} max={gd_max:.2}\n\
         strings_4v_bowed: p50={st_p50:.2} p95={st_p95:.2} p99={st_p99:.2} max={st_max:.2}"
    );
}
