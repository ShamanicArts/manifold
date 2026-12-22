//! P72: Document and verify `Granulator`'s exact historical first-grain spawn interval across
//! `44.1 kHz`, `48 kHz`, and `96 kHz`, explicitly covering both integer and fractional periods
//! (`interval = (sample_rate / density.max(1.0)) as i32`).
//!
//! Pure upstream verification/documentation test: zero production/DSP/ABI changes.

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, Granulator, GranulatorBehavior, SharedStereoSource,
};

fn make_dc_source(sr: f32) -> SharedStereoSource {
    // Non-zero constant +0.5 signal so the exact sample where grain #1 spawns is unambiguously
    // visible via `active_grain_count() == 1` (and via first non-zero output under Rect window).
    let frames = 4096usize;
    let pcm = vec![0.5_f32; frames * 2];
    SharedStereoSource::from_interleaved(&pcm, sr, sr, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid dc source")
}

/// Find the exact 0-based sample index at which grain #1 spawns (`active_grain_count()` transitions
/// `0 -> 1`) under historical default behavior (`immediate_first_grain: false`).
fn measure_first_spawn_sample(sr: f32, density_hz: f32) -> (usize, usize) {
    let src = make_dc_source(sr);
    let mut p = DEFAULTS;
    p[0] = 50.0; // grainSize ms
    p[1] = density_hz;
    p[2] = 0.5;
    p[4] = 0.0;
    p[5] = 1.0;
    p[7] = 4.0; // Rect window (1.0 on sample 0 of grain) to verify first non-zero sample matches spawn
    p[8] = 1.0; // Source mode
    p[9] = 0.0;
    p[10] = 1.0;

    let mut g = Granulator::new_source_only(sr, p, src)
        .expect("gran")
        .with_behavior(GranulatorBehavior::default());

    let z = [0.0_f32; 1];
    let mut l = [0.0_f32; 1];
    let mut r = [0.0_f32; 1];
    let max_scan = (sr / density_hz).ceil() as usize + 16;
    let mut spawn_sample = None;
    let mut first_audio_sample = None;

    for sample_idx in 0..max_scan {
        g.process_planar([&z, &z], [&mut l, &mut r]);
        if spawn_sample.is_none() && g.active_grain_count() >= 1 {
            spawn_sample = Some(sample_idx);
        }
        if first_audio_sample.is_none() && l[0].abs() > 1e-6 {
            first_audio_sample = Some(sample_idx);
        }
        if spawn_sample.is_some() && first_audio_sample.is_some() {
            break;
        }
    }
    (
        spawn_sample.expect("grain spawned"),
        first_audio_sample.expect("audio emitted"),
    )
}

#[test]
fn p72_exact_first_grain_interval_across_44k1_48k_96k_including_fractional_periods() {
    // Exact DSP rule in `Granulator::process_planar`:
    //   `let interval = (self.sample_rate / self.current[1].max(1.0)) as i32;` (truncation toward 0)
    //   `self.spawn_counter += 1;`
    //   `if self.spawn_counter >= interval.max(1) { self.spawn_counter = 0; self.spawn_grain(); }`
    //
    // Because `spawn_counter` starts at `0` and increments BEFORE the check on sample `0`,
    // `spawn_grain()` fires on exact 0-based sample index `interval - 1`, and the grain renders
    // its sample 0 (`age = 0`) on that very same sample `interval - 1`!
    // (Under Hann window `envelope(age=0) == 0.0`, audible output > 1e-6 emerges a few samples
    // later once `sin^2(pi * age / length)` rises; under Rect window it emerges right at `interval - 1`.)
    let cases: &[(f32, f32, bool)] = &[
        // (sample_rate, density_hz, is_exact_integer_period)
        (44_100.0, 10.0, true),  // 4410.0 -> 4410
        (44_100.0, 16.0, false), // 2756.25 -> 2756 (fractional .25 truncated!)
        (44_100.0, 18.0, true),  // 2450.0 -> 2450
        (44_100.0, 23.0, false), // 1917.391... -> 1917
        (44_100.0, 32.0, false), // 1378.125 -> 1378
        (48_000.0, 16.0, true),  // 3000.0 -> 3000
        (48_000.0, 18.0, false), // 2666.666... -> 2666 (fractional .67 truncated, NOT rounded!)
        (48_000.0, 23.0, false), // 2086.956... -> 2086 (fractional .96 truncated!)
        (48_000.0, 32.0, true),  // 1500.0 -> 1500
        (48_000.0, 64.0, true),  // 750.0 -> 750
        (96_000.0, 16.0, true),  // 6000.0 -> 6000
        (96_000.0, 23.0, false), // 4173.913... -> 4173
        (96_000.0, 37.0, false), // 2594.594... -> 2594
        (96_000.0, 64.0, true),  // 1500.0 -> 1500
    ];

    for &(sr, density, is_int) in cases {
        let exact_period = sr as f64 / density as f64;
        let expected_interval = ((sr / density.max(1.0)) as i32).max(1) as usize;
        let expected_zero_based_spawn = expected_interval - 1;
        let (spawn_idx, audio_idx) = measure_first_spawn_sample(sr, density);
        let frac = exact_period - expected_interval as f64;
        if is_int {
            assert!(frac.abs() < 1e-9);
        } else {
            assert!(frac > 0.0 && frac < 1.0);
        }
        assert_eq!(
            spawn_idx, expected_zero_based_spawn,
            "sr={sr} density={density}: expected spawn at {expected_zero_based_spawn} (interval={expected_interval}), got {spawn_idx}"
        );
        assert_eq!(
            audio_idx, expected_zero_based_spawn,
            "Rect window emits sample 0 on exact spawn sample {expected_zero_based_spawn}"
        );
        println!(
            "P72_INTERVAL sr={sr:.0} density={density:.0} exact_period={exact_period:.4} truncated_interval={expected_interval} spawn_sample_idx={spawn_idx} ms={:.3}",
            spawn_idx as f64 * 1000.0 / sr as f64
        );
    }
}
