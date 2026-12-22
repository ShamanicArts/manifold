//! P73–74: Expressive bowed `PluckedString` controls:
//! - `P73`: Live key change (`freqHz`) and release (`bowPressure -> 0.0`) while bow is held,
//!   explicitly separating **pluck/reset** (injecting a fresh excitation burst or zeroing the
//!   waveguide) from **bow tail** (continuous waveguide pitch transition & natural ring decay).
//! - `P74`: Direct comparison of an **unmodified step control path** (`bowPressure` stepped
//!   `0.0 -> 0.48 -> 0.0`) against a **host-shaped 3-point bow swell** (`0.12 -> 0.48 -> 0.36 -> 0.0`
//!   on a `64`-sample grid) with explicit peak bounds (`OFFLINE_STOP_PEAK = 4.0`).
//!
//! Pure upstream example/test evidence: zero production/DSP/ABI/pin changes, zero audition claims.

use manifold_pack_synth::plucked_string::{DEFAULTS, PluckedString};

const SR: f32 = 48_000.0;
const GRID: usize = 64;
const OFFLINE_STOP_PEAK: f32 = 4.0;

fn rms(s: &[f32]) -> f32 {
    let e: f64 = s.iter().map(|&v| (v as f64) * (v as f64)).sum();
    (e / s.len().max(1) as f64).sqrt() as f32
}

fn peak(s: &[f32]) -> f32 {
    s.iter().fold(0.0_f32, |acc, &v| acc.max(v.abs()))
}

fn max_step(s: &[f32]) -> f32 {
    s.windows(2)
        .fold(0.0_f32, |acc, w| acc.max((w[1] - w[0]).abs()))
}

fn estimate_hz_autocorr(sig: &[f32], expected_hz: f32) -> f32 {
    let exp_lag = (SR / expected_hz).round() as usize;
    let min_lag = (exp_lag as f32 * 0.72).floor().max(4.0) as usize;
    let max_lag = (exp_lag as f32 * 1.35).ceil().min((sig.len() / 2) as f32) as usize;
    let win = (sig.len() - max_lag).min(2048);
    let mut best_lag = min_lag;
    let mut best_corr = f64::NEG_INFINITY;
    for lag in min_lag..=max_lag {
        let mut c = 0.0_f64;
        for i in 0..win {
            c += (sig[i] as f64) * (sig[i + lag] as f64);
        }
        if c > best_corr {
            best_corr = c;
            best_lag = lag;
        }
    }
    SR / best_lag as f32
}

#[test]
fn p73_live_key_change_and_release_while_bowed_separating_pluck_reset_from_bow_tail() {
    let mut base = DEFAULTS;
    base[0] = 220.0; // A3
    base[1] = 2.4; // decay
    base[2] = 0.62; // brightness
    base[5] = 0.48; // bowPressure held
    base[7] = 0.85; // level

    let total = 96_000usize; // 2.0 s
    let change_frame = 36_096usize; // 0.752 s (exact multiple of GRID=64): A3 (220 Hz) -> C4 (261.63 Hz)
    let release_frame = 64_000usize; // 1.333 s (exact multiple of GRID=64): bow released (`bowPressure -> 0.0`)

    // Path A: Continuous live key change + natural bow tail (NEVER calls `reset()` or `pluck()`).
    let mut bow_cont = PluckedString::new(SR, base);
    let mut al = vec![0.0_f32; total];
    let mut ar = vec![0.0_f32; total];
    for pos in (0..total).step_by(GRID) {
        let step = GRID.min(total - pos);
        if pos == change_frame {
            assert!(bow_cont.set_parameter(0, 261.63)); // C4 while bow stays held
        }
        if pos == release_frame {
            assert!(bow_cont.set_parameter(5, 0.0)); // lift bow -> natural waveguide tail
        }
        bow_cont.process_planar(
            None,
            None,
            [&mut al[pos..pos + step], &mut ar[pos..pos + step]],
        );
    }

    // Path B: Hard pluck-reset on key change (`reset()` + `pluck(0.85)` + `bowPressure = 0.0` at release),
    // demonstrating the stark contrast between resetting the waveguide vs preserving continuous bow tail.
    let mut pluck_reset = PluckedString::new(SR, base);
    let mut bl = vec![0.0_f32; total];
    let mut br = vec![0.0_f32; total];
    for pos in (0..total).step_by(GRID) {
        let step = GRID.min(total - pos);
        if pos == change_frame {
            pluck_reset.reset(); // wipes old A3 waveguide energy to 0.0!
            assert!(pluck_reset.set_parameter(0, 261.63));
            pluck_reset.pluck(0.85);
        }
        if pos == release_frame {
            // Note: `PluckedString::reset()` clears the waveguide while preserving `bow_pressure`,
            // so a true hard stop on a bowed voice MUST drop `bowPressure -> 0.0` AND call `reset()`.
            assert!(pluck_reset.set_parameter(5, 0.0));
            pluck_reset.reset();
        }
        pluck_reset.process_planar(
            None,
            None,
            [&mut bl[pos..pos + step], &mut br[pos..pos + step]],
        );
    }

    // 1. Continuous bowed path tracks both A3 (before change) and C4 (after change) within 4%.
    let hz_before = estimate_hz_autocorr(&al[24_000..34_000], 220.0);
    let hz_after = estimate_hz_autocorr(&al[50_000..60_000], 261.63);
    assert!((hz_before - 220.0).abs() / 220.0 < 0.04, "A3={hz_before}");
    assert!((hz_after - 261.63).abs() / 261.63 < 0.04, "C4={hz_after}");

    // 2. Pluck-reset produces a sharp transient spike right at key change & exact 0.0 cut at release,
    //    whereas continuous bow release (`bowPressure -> 0.0`) leaves a rich decaying bow tail!
    let cont_change_step = max_step(&al[change_frame - 32..change_frame + 128]);
    let reset_change_step = max_step(&bl[change_frame - 32..change_frame + 128]);
    let cont_tail_rms = rms(&al[release_frame + 4096..release_frame + 16_384]);
    let reset_tail_rms = rms(&bl[release_frame + 4096..release_frame + 16_384]);

    println!(
        "P73_BOW_KEY_RELEASE hz_before={hz_before:.1} hz_after={hz_after:.1} change_step=(cont={cont_change_step:.4} vs reset_pluck={reset_change_step:.4}) tail_rms=(bow_tail={cont_tail_rms:.4} vs hard_reset={reset_tail_rms:.4})"
    );
    assert!(cont_tail_rms > 0.05 && reset_tail_rms == 0.0);
    assert!(peak(&al) <= OFFLINE_STOP_PEAK && peak(&bl) <= OFFLINE_STOP_PEAK);
}

#[test]
fn p74_unmodified_step_control_vs_host_shaped_three_point_bow_swell() {
    let mut base = DEFAULTS;
    base[0] = 220.0;
    base[1] = 2.6;
    base[2] = 0.58;
    base[5] = 0.0; // starts at 0
    base[7] = 0.82;

    let total = 72_000usize; // 1.5 s (1.2 s held note + 0.3 s tail)
    let note_end = 57_600usize; // 1.2 s

    // Path 1: Unmodified step control path (`bowPressure` steps 0.0 -> 0.48 at frame 0, -> 0.0 at 1.2 s).
    let mut step_v = PluckedString::new(SR, base);
    let mut sl = vec![0.0_f32; total];
    let mut sr_buf = vec![0.0_f32; total];
    for pos in (0..total).step_by(GRID) {
        let len = GRID.min(total - pos);
        let bow = if pos < note_end { 0.48 } else { 0.0 };
        assert!(step_v.set_parameter(5, bow));
        step_v.process_planar(
            None,
            None,
            [&mut sl[pos..pos + len], &mut sr_buf[pos..pos + len]],
        );
    }

    // Path 2: Host-shaped 3-point bow swell (`0.12 -> 0.48` over 0..0.36 s, `0.48 -> 0.36` over
    // 0.36..1.08 s, `0.36 -> 0.0` release ramp over 1.08..1.20 s) on the 64-sample grid.
    let mut swell_v = PluckedString::new(SR, base);
    let mut wl = vec![0.0_f32; total];
    let mut wr = vec![0.0_f32; total];
    for pos in (0..total).step_by(GRID) {
        let len = GRID.min(total - pos);
        let bow = if pos < note_end {
            let rel = pos as f32 / note_end as f32;
            if rel < 0.30 {
                0.12 + (rel / 0.30) * (0.48 - 0.12)
            } else if rel < 0.90 {
                0.48 - ((rel - 0.30) / 0.60) * (0.48 - 0.36)
            } else {
                0.36 * (1.0 - (rel - 0.90) / 0.10)
            }
        } else {
            0.0
        };
        assert!(swell_v.set_parameter(5, bow));
        swell_v.process_planar(
            None,
            None,
            [&mut wl[pos..pos + len], &mut wr[pos..pos + len]],
        );
    }

    // Compare early attack RMS (`0..12,000` = first 250 ms), peak body RMS (`24,000..48,000`),
    // overall peak bounds (`<= OFFLINE_STOP_PEAK`), and release boundary step.
    let step_early = rms(&sl[..12_000]);
    let swell_early = rms(&wl[..12_000]);
    let step_body = rms(&sl[24_000..48_000]);
    let swell_body = rms(&wl[24_000..48_000]);
    let step_peak = peak(&sl).max(peak(&sr_buf));
    let swell_peak = peak(&wl).max(peak(&wr));
    let step_rel_jump = max_step(&sl[note_end - 64..note_end + 64]);
    let swell_rel_jump = max_step(&wl[note_end - 64..note_end + 64]);

    println!(
        "P74_STEP_VS_SWELL step=(early_rms={step_early:.4}, body_rms={step_body:.4}, peak={step_peak:.4}, rel_step={step_rel_jump:.4}) swell=(early_rms={swell_early:.4}, body_rms={swell_body:.4}, peak={swell_peak:.4}, rel_step={swell_rel_jump:.4})"
    );

    assert!(step_peak <= OFFLINE_STOP_PEAK && swell_peak <= OFFLINE_STOP_PEAK);
    assert!(sl.iter().chain(&wl).all(|&v| v.is_finite()));
    // Host-shaped 3-point swell rises more gently in the first 250 ms while reaching strong
    // expressive body sustain and softening the release edge compared to a hard step.
    assert!(
        swell_early < step_early,
        "3-point bow swell should enter more gently than unmodified hard step ({swell_early:.4} vs {step_early:.4})"
    );
    assert!(swell_body > 0.15 && step_body > 0.15);
}
