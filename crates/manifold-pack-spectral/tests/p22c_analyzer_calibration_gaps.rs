//! P22c: Analyzer calibration audit for gaps beyond `P18a`:
//! 1. Frequency step transitions (`440 Hz -> 2000 Hz`) & smoothing decay (`smoothing = 0` vs `0.85`).
//! 2. Silence, subnormal/denormal inputs (`1e-40`), and below-floor noise (`-90 dBFS` at `-72 dB` floor).
//! 3. Sample-rate scaling (`44.1 / 48 / 96 / 192 kHz`): bin spacing, empty low-band counts,
//!    and coherent-gain invariance across rates.
//! 4. Hann window scalloping loss (exact bin center `k = 43.0` vs half-bin `k = 43.5`) and
//!    parabolic `peak_hz` interpolation accuracy across fractional bin offsets.
//! 5. Reconstruction metadata & 50%-overlap Hann `StereoFft` COLA round-trip verification.
//!
//! Pure characterization — zero DSP changes.

use manifold_pack_spectral::fft_spectrum::{FFT_BANDS, FFT_HOP, FFT_SIZE, FftSpectrum};
use manifold_pack_spectral::spectrum_analyzer::SpectrumAnalyzer;
use manifold_pack_spectral::stereo_fft::{StereoFft, StereoSpectrum};

fn feed_blocks(node: &mut FftSpectrum, sig: &[f32], block: usize) {
    let mut ol = vec![0.0f32; block];
    let mut or = vec![0.0f32; block];
    for chunk in sig.chunks(block) {
        let n = chunk.len();
        node.process_planar([chunk, chunk], [&mut ol[..n], &mut or[..n]]);
    }
}

#[test]
fn frequency_transition_settling_and_smoothing_decay() {
    let sr = 48_000.0_f32;
    let tone_440: Vec<f32> = (0..4096)
        .map(|i| 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / sr).sin())
        .collect();
    let tone_2000: Vec<f32> = (0..4096)
        .map(|i| 0.5 * (std::f32::consts::TAU * 2000.0 * i as f32 / sr).sin())
        .collect();

    // 1. Zero smoothing (`smoothing = 0.0`):
    //    After 1 hop (1024 samples) of 2000 Hz, the 2048-sample window contains 50% 440 Hz + 50% 2000 Hz.
    //    After 2 hops (2048 samples) of 2000 Hz, the old 440 Hz content is 100% flushed!
    let mut fast = FftSpectrum::new(sr, 0.0, -72.0);
    feed_blocks(&mut fast, &tone_440, 256);
    assert!((fast.meter(FFT_BANDS).unwrap() - 440.0).abs() < 3.0);
    let band_440 = (0..FFT_BANDS)
        .max_by(|&a, &b| fast.meter(a).unwrap().total_cmp(&fast.meter(b).unwrap()))
        .unwrap();

    feed_blocks(&mut fast, &tone_2000[..FFT_SIZE], 256); // exactly 2 hops = 2048 samples
    let peak_after_2hops = fast.meter(FFT_BANDS).unwrap();
    let old_band_after_2hops = fast.meter(band_440).unwrap();
    assert!(
        (peak_after_2hops - 2000.0).abs() < 5.0,
        "after 2 hops (2048 samples) zero-smoothing peak_hz must lock 2000 Hz, got {peak_after_2hops}"
    );
    assert!(
        old_band_after_2hops < 0.05,
        "old 440 Hz band must clear after 2 hops at smoothing=0 (got {old_band_after_2hops})"
    );

    // 2. Heavy smoothing (`smoothing = 0.85`):
    //    Old 440 Hz band decays exponentially `0.85^k` per 1024-sample hop after window flushes.
    let mut smooth = FftSpectrum::new(sr, 0.85, -72.0);
    feed_blocks(&mut smooth, &tone_440, 256);
    let b440_initial = smooth.meter(band_440).unwrap();
    feed_blocks(&mut smooth, &tone_2000[..FFT_SIZE], 256);
    let b440_after_2 = smooth.meter(band_440).unwrap();
    feed_blocks(&mut smooth, &tone_2000[FFT_SIZE..], 256); // 2 more hops
    let b440_after_4 = smooth.meter(band_440).unwrap();
    assert!(
        b440_after_2 > 0.3 * b440_initial && b440_after_4 < b440_after_2,
        "smoothing=0.85 must retain exponential decay trail: init={b440_initial} -> +2={b440_after_2} -> +4={b440_after_4}"
    );
    assert!((smooth.meter(FFT_BANDS).unwrap() - 2000.0).abs() < 5.0);
}

#[test]
fn silence_denormals_and_sub_floor_clamping_across_analyzers() {
    let sr = 48_000.0_f32;
    let denormal = vec![1.0e-40_f32; 4096];
    let sub_floor_90db: Vec<f32> = (0..4096)
        .map(|i| 3.162e-5 * (std::f32::consts::TAU * 1000.0 * i as f32 / sr).sin()) // -90 dBFS (power ~1e-9)
        .collect();
    let below_peak_gate_110db: Vec<f32> = (0..4096)
        .map(|i| 3.162e-6 * (std::f32::consts::TAU * 1000.0 * i as f32 / sr).sin()) // -110 dBFS (power ~1e-11 < 1e-10)
        .collect();

    // FftSpectrum at -72 dB floor:
    // - Denormal (1e-40): all bands and peak_hz clamp to exact 0.0.
    let mut fft = FftSpectrum::new(sr, 0.0, -72.0);
    feed_blocks(&mut fft, &denormal, 128);
    assert_eq!(fft.meter(FFT_BANDS), Some(0.0));
    assert!((0..FFT_BANDS).all(|b| fft.meter(b) == Some(0.0)));

    // - DOCUMENTED CALIBRATION GAP: at -90 dBFS (below `floor_db = -72 dB`, above hardcoded
    //   `peak_power > 1e-10` = -100 dBFS), all 32 band meters read exact `0.0` while `meter(32)`
    //   (`peak_hz`) STILL reports ~1000 Hz! Only below -100 dBFS (`-110 dBFS`) does `peak_hz` zero.
    feed_blocks(&mut fft, &sub_floor_90db, 128);
    assert!((0..FFT_BANDS).all(|b| fft.meter(b) == Some(0.0)));
    let peak_at_neg90 = fft.meter(FFT_BANDS).unwrap();
    eprintln!(
        "P22c FftSpectrum at -90 dBFS (floor=-72 dB): max_band=0.0 peak_hz={peak_at_neg90:.2}"
    );
    assert!(
        (peak_at_neg90 - 1000.0).abs() < 15.0,
        "documented contract: peak_hz gate is hardcoded at 1e-10 (-100 dBFS), decoupled from floor_db"
    );

    feed_blocks(&mut fft, &below_peak_gate_110db, 128);
    assert_eq!(fft.meter(FFT_BANDS), Some(0.0));
    assert!((0..FFT_BANDS).all(|b| fft.meter(b) == Some(0.0)));

    // SpectrumAnalyzer at -72 dB floor (`floor_lin = 10^(-72/20) = 2.51e-4`):
    // denormals and -90 dBFS both clamp to exact 0.0 with zero NaN/Inf.
    let mut sa = SpectrumAnalyzer::new(sr, 1.0, 0.85, -72.0);
    let mut ol = vec![0.0f32; 4096];
    let mut or = vec![0.0f32; 4096];
    sa.process_planar([&denormal, &denormal], [&mut ol, &mut or]);
    assert!((0..8).all(|b| sa.band(b) == Some(0.0)));
    sa.process_planar([&sub_floor_90db, &sub_floor_90db], [&mut ol, &mut or]);
    assert!((0..8).all(|b| sa.band(b) == Some(0.0)));
}

#[test]
fn sample_rate_scaling_empty_low_bands_and_coherent_gain_invariance() {
    // Measure across 44.1 / 48 / 96 / 192 kHz:
    // 1. Coherent gain of a bin-centered 0.5-amp (-6.0206 dBFS) sine is invariant across ALL sample rates!
    // 2. Empty sub-band count (bands with zero integer FFT bins inside `[f_lo, f_hi)`) grows with sr
    //    because bin spacing `sr / 2048` widens while band 0 stays anchored at 20 Hz!
    let expected_norm = (-6.0206_f32 + 72.0) / 72.0; // 0.91638

    let mut empty_counts = Vec::new();
    for sr in [44_100.0_f32, 48_000.0, 96_000.0, 192_000.0] {
        // 1. Coherent gain invariance on bin k = 43.
        let k = 43usize;
        let freq = k as f32 * sr / FFT_SIZE as f32;
        let sine: Vec<f32> = (0..4096)
            .map(|i| 0.5 * (std::f32::consts::TAU * freq * i as f32 / sr).sin())
            .collect();
        let mut fft = FftSpectrum::new(sr, 0.0, -72.0);
        feed_blocks(&mut fft, &sine, 256);
        let peak_band = (0..FFT_BANDS)
            .map(|b| fft.meter(b).unwrap())
            .fold(0.0f32, f32::max);
        let peak_hz = fft.meter(FFT_BANDS).unwrap();
        assert!(
            (peak_band - expected_norm).abs() < 0.005,
            "sr={sr}: coherent gain drifted ({peak_band:.5} vs {expected_norm:.5})"
        );
        assert!((peak_hz - freq).abs() < 1.0);

        // 2. Centered impulse exposes exact permanently-empty bands (zero FFT bins mapped to them).
        let mut imp = vec![0.0f32; FFT_SIZE];
        imp[FFT_SIZE / 2] = 1.0;
        let mut fft_imp = FftSpectrum::new(sr, 0.0, -72.0);
        feed_blocks(&mut fft_imp, &imp, 256);
        let empty_bands: Vec<usize> = (0..FFT_BANDS)
            .filter(|&b| fft_imp.meter(b).unwrap() == 0.0)
            .collect();
        eprintln!(
            "P22c sr={sr:6.0} bin_hz={:6.2} coherent_norm={peak_band:.5} empty_bands({}): {:?}",
            sr / FFT_SIZE as f32,
            empty_bands.len(),
            empty_bands
        );
        empty_counts.push((sr, empty_bands.len()));
    }
    // Empty low-band count monotonically increases from 44.1 kHz -> 96 kHz -> 192 kHz!
    assert!(empty_counts[0].1 <= empty_counts[1].1);
    assert!(empty_counts[1].1 < empty_counts[2].1);
    assert!(empty_counts[2].1 < empty_counts[3].1);
}

#[test]
fn hann_scalloping_loss_parabolic_peak_accuracy_and_cola_reconstruction() {
    let sr = 48_000.0_f32;
    let bin_hz = sr / FFT_SIZE as f32; // 23.4375 Hz

    // 1. Scalloping loss & parabolic peak interpolation across fractional bin offsets 43.0 .. 43.75.
    //    For Hann window, worst-case half-bin scalloping loss is ~-1.42 dB (`~-0.0197` normalized at -72 dB).
    let mut norm_at_center = 0.0f32;
    let mut norm_at_half = 0.0f32;
    for frac in [0.0f32, 0.25, 0.5, 0.75] {
        let target_hz = (43.0 + frac) * bin_hz;
        let sine: Vec<f32> = (0..4096)
            .map(|i| 0.5 * (std::f32::consts::TAU * target_hz * i as f32 / sr).sin())
            .collect();
        let mut fft = FftSpectrum::new(sr, 0.0, -72.0);
        feed_blocks(&mut fft, &sine, 256);
        let peak_band = (0..FFT_BANDS)
            .map(|b| fft.meter(b).unwrap())
            .fold(0.0f32, f32::max);
        let est_hz = fft.meter(FFT_BANDS).unwrap();
        let hz_err = (est_hz - target_hz).abs();
        if frac == 0.0 {
            norm_at_center = peak_band;
        } else if frac == 0.5 {
            norm_at_half = peak_band;
        }
        eprintln!(
            "P22c scalloping k=43+{frac:.2} ({target_hz:.2} Hz): est_hz={est_hz:.2} err={hz_err:.2} Hz norm={peak_band:.5}"
        );
        assert!(
            hz_err < 2.5,
            "parabolic peak_hz error too large at k=43+{frac}: {hz_err:.2} Hz"
        );
    }
    let scalloping_db = (norm_at_half - norm_at_center) * 72.0;
    eprintln!("P22c Hann half-bin scalloping loss = {scalloping_db:.3} dB (theory ~ -1.42 dB)");
    assert!(
        (-1.60..=-1.25).contains(&scalloping_db),
        "expected Hann half-bin scalloping loss near -1.42 dB, got {scalloping_db:.3} dB"
    );

    // 2. Reconstruction metadata & exact 50%-overlap periodic Hann COLA via `StereoFft`:
    //    Periodic Hann `w[i] = 0.5 - 0.5 * cos(TAU * i / N)` satisfies `w[i] + w[i + N/2] == 1.0`
    //    identically (exact COLA unity gain = 1.0 at hop = N/2 = 1024!).
    let fft = StereoFft::new(FFT_SIZE);
    let mut spec = StereoSpectrum::new(FFT_SIZE);
    let periodic_hann: Vec<f32> = (0..FFT_SIZE)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT_SIZE as f32).cos())
        .collect();
    let window_sum: f32 = periodic_hann.iter().sum();
    assert!((window_sum - (FFT_SIZE as f32 * 0.5)).abs() < 1e-3);

    let total = 4 * FFT_SIZE;
    let src_l: Vec<f32> = (0..total)
        .map(|i| 0.4 * (std::f32::consts::TAU * 317.0 * i as f32 / sr).sin())
        .collect();
    let src_r: Vec<f32> = (0..total)
        .map(|i| 0.35 * (std::f32::consts::TAU * 613.0 * i as f32 / sr).cos())
        .collect();

    let mut out_l = vec![0.0f32; total];
    let mut out_r = vec![0.0f32; total];
    let mut wl = vec![0.0f32; FFT_SIZE];
    let mut wr = vec![0.0f32; FFT_SIZE];
    let mut rl = vec![0.0f32; FFT_SIZE];
    let mut rr = vec![0.0f32; FFT_SIZE];

    let mut pos = 0usize;
    while pos + FFT_SIZE <= total {
        for i in 0..FFT_SIZE {
            wl[i] = src_l[pos + i] * periodic_hann[i];
            wr[i] = src_r[pos + i] * periodic_hann[i];
        }
        fft.forward(&mut wl, &mut wr, &mut spec);
        fft.inverse(&spec, &mut rl, &mut rr);
        for i in 0..FFT_SIZE {
            out_l[pos + i] += rl[i];
            out_r[pos + i] += rr[i];
        }
        pos += FFT_HOP;
    }

    // Interior steady-state region `[FFT_HOP .. total - FFT_HOP]` reconstructs both channels < 1e-5!
    let mut max_err = 0.0f32;
    for i in FFT_HOP..(total - FFT_HOP) {
        max_err = max_err.max((out_l[i] - src_l[i]).abs());
        max_err = max_err.max((out_r[i] - src_r[i]).abs());
    }
    eprintln!("P22c StereoFft 50%-hop periodic-Hann COLA interior max_err = {max_err:.6e}");
    assert!(
        max_err < 1e-5,
        "COLA round-trip error exceeded 1e-5: {max_err}"
    );
}
