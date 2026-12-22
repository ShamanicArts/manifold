//! P18a: Audit of `SpectrumAnalyzer`, `FftSpectrum`, and `StereoFft`.
//!
//! Pure characterization & golden vector fixture — zero DSP behavior changes.
//! Defines and proves:
//! - Units:
//!   - `SpectrumAnalyzer`: 8-band one-pole filterbank (`[60, 120, 250, 500, 1000, 2500, 6000] Hz`),
//!     linear normalized `[0, 1]` envelope above `10^(floor_db/20)` (NOT FFT, NOT log dB).
//!   - `FftSpectrum`: 2048-pt / 1024-hop Hann-windowed FFT, 32 log-spaced bands over
//!     `[20 Hz, sr/2]`, coherent-gain window scale `2.0 / sum(w)`, per-band max power,
//!     normalized dB `((10*log10(power.max(1e-12)) - floor_db) / -floor_db).clamp(0, 1)`,
//!     plus `meter(32)` = parabolic log-power `peak_hz` (`0.0` if `peak_power < 1e-10`).
//!   - `StereoFft`: unscaled forward real-pair radix-2 FFT (`size / 2 + 1` bins per channel),
//!     `1/size` inverse, independent L/R channels (no mono collapse).
//! - DC / Nyquist:
//!   - `StereoFft`: DC `re[0] = N`, Nyquist `re[N/2] = N`, bin-centered interior cosine `re[k] = N/2`.
//!   - `FftSpectrum`: DC bin `0` excluded (`1..=1024`), though symmetric `N-1` Hann window leaks
//!     pure DC into bin `1`; Nyquist bin `1024` included with `2.0 / sum(w)` scale (+6.02 dB vs
//!     single-sided Nyquist convention).
//! - Channel aggregation:
//!   - `SpectrumAnalyzer` & `FftSpectrum` both sum mono `0.5 * (L + R)` -> anti-phase `L == -R`
//!     cancels to exact `0.0`!
//!   - `StereoFft` preserves independent L and R channels (`R = -L` for anti-phase).
//! - Silent floor & unavailable cases:
//!   - `FftSpectrum` returns `Some(0.0)` before first `2048` samples complete and `None` for `>= 33`.
//!   - `SpectrumAnalyzer` returns `None` for `>= 8`.
//!   - Non-finite inputs are sanitized to `0.0` in `FftSpectrum`.

use manifold_pack_spectral::fft_spectrum::{FFT_BANDS, FFT_HOP, FFT_SIZE, FftSpectrum};
use manifold_pack_spectral::spectrum_analyzer::SpectrumAnalyzer;
use manifold_pack_spectral::stereo_fft::{StereoFft, StereoSpectrum};
use serde_json::{Value, json};

const SR: f32 = 48_000.0;

fn round6(v: f32) -> f64 {
    (f64::from(v) * 1_000_000.0).round() / 1_000_000.0
}

fn run_fft_spectrum(in_l: &[f32], in_r: &[f32], smoothing: f32, floor_db: f32) -> (Vec<f32>, f32) {
    let mut node = FftSpectrum::new(SR, smoothing, floor_db);
    let mut out_l = vec![0.0f32; in_l.len()];
    let mut out_r = vec![0.0f32; in_r.len()];
    node.process_planar([in_l, in_r], [&mut out_l, &mut out_r]);
    // Audio pass-through invariant (when inputs are finite).
    if in_l.iter().all(|s| s.is_finite()) && in_r.iter().all(|s| s.is_finite()) {
        assert_eq!(out_l, in_l);
        assert_eq!(out_r, in_r);
    }
    let bands: Vec<f32> = (0..FFT_BANDS).map(|b| node.meter(b).unwrap()).collect();
    let peak_hz = node.meter(FFT_BANDS).unwrap();
    assert_eq!(node.meter(FFT_BANDS + 1), None);
    (bands, peak_hz)
}

fn run_spectrum_analyzer(
    in_l: &[f32],
    in_r: &[f32],
    sensitivity: f32,
    smoothing: f32,
    floor_db: f32,
) -> Vec<f32> {
    let mut node = SpectrumAnalyzer::new(SR, sensitivity, smoothing, floor_db);
    let mut out_l = vec![0.0f32; in_l.len()];
    let mut out_r = vec![0.0f32; in_r.len()];
    node.process_planar([in_l, in_r], [&mut out_l, &mut out_r]);
    assert_eq!(out_l, in_l);
    assert_eq!(out_r, in_r);
    let bands: Vec<f32> = (0..8).map(|b| node.band(b).unwrap()).collect();
    assert_eq!(node.band(8), None);
    bands
}

fn build_golden_vectors() -> Value {
    let n = FFT_SIZE; // 2048
    let frames = 4096usize; // 2 full FFT frames / 3 hops
    let bin_k = 43usize; // 43 * 48000 / 2048 = 1007.8125 Hz (exact bin center)
    let bin_hz = bin_k as f32 * SR / n as f32;

    // 1. Bin-centered sine (1007.8125 Hz, amp = 0.5 -> -6.0206 dBFS).
    let sine_bin: Vec<f32> = (0..frames)
        .map(|i| 0.5 * (std::f32::consts::TAU * bin_hz * i as f32 / SR).sin())
        .collect();
    let (fft_bin_bands, fft_bin_peak) = run_fft_spectrum(&sine_bin, &sine_bin, 0.0, -72.0);
    let sa_bin_bands = run_spectrum_analyzer(&sine_bin, &sine_bin, 1.0, 0.85, -72.0);

    // StereoFft on first 2048 samples of bin-centered cosine (0.5 * cos(2*pi*43*i/2048)).
    let fft = StereoFft::new(n);
    let mut spec = StereoSpectrum::new(n);
    let mut cos_l: Vec<f32> = (0..n)
        .map(|i| 0.5 * (std::f32::consts::TAU * bin_k as f32 * i as f32 / n as f32).cos())
        .collect();
    let mut cos_r: Vec<f32> = cos_l.iter().map(|s| -*s).collect(); // anti-phase R = -L
    fft.forward(&mut cos_l, &mut cos_r, &mut spec);
    let sfft_bin_re_l = spec.re[0][bin_k];
    let sfft_bin_im_l = spec.im[0][bin_k];
    let sfft_bin_re_r = spec.re[1][bin_k];
    let sfft_bin_im_r = spec.im[1][bin_k];

    // 2. Non-bin-centered musical sine (440.0 Hz, amp = 0.5).
    let sine_440: Vec<f32> = (0..frames)
        .map(|i| 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / SR).sin())
        .collect();
    let (fft_440_bands, fft_440_peak) = run_fft_spectrum(&sine_440, &sine_440, 0.0, -72.0);
    let sa_440_bands = run_spectrum_analyzer(&sine_440, &sine_440, 1.0, 0.85, -72.0);

    // 3. Anti-phase stereo sine (L = +sine_bin, R = -sine_bin).
    let neg_sine_bin: Vec<f32> = sine_bin.iter().map(|s| -*s).collect();
    let (fft_anti_bands, fft_anti_peak) = run_fft_spectrum(&sine_bin, &neg_sine_bin, 0.0, -72.0);
    let sa_anti_bands = run_spectrum_analyzer(&sine_bin, &neg_sine_bin, 1.0, 0.85, -72.0);

    // 4. Unit impulse (placed at sample 1024 = exact center of first 2048 Hann window so w[1024] == 1.0!).
    let mut imp_center = vec![0.0f32; n];
    imp_center[n / 2] = 1.0;
    let (fft_imp_bands, fft_imp_peak) = run_fft_spectrum(&imp_center, &imp_center, 0.0, -72.0);
    let mut imp_zero = vec![0.0f32; n];
    imp_zero[0] = 1.0;
    let sa_imp_bands = run_spectrum_analyzer(&imp_zero, &imp_zero, 1.0, 0.85, -72.0);
    let mut sfft_imp_l = imp_zero.clone();
    let mut sfft_imp_r = vec![0.0f32; n];
    let mut imp_spec = StereoSpectrum::new(n);
    fft.forward(&mut sfft_imp_l, &mut sfft_imp_r, &mut imp_spec);

    // 5. Pure DC (1.0) and Pure Nyquist ((-1)^i).
    let dc = vec![1.0f32; frames];
    let nyq: Vec<f32> = (0..frames)
        .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
        .collect();
    let (fft_dc_bands, fft_dc_peak) = run_fft_spectrum(&dc, &dc, 0.0, -72.0);
    let (fft_nyq_bands, fft_nyq_peak) = run_fft_spectrum(&nyq, &nyq, 0.0, -72.0);
    let mut sfft_dc = vec![1.0f32; n];
    let mut sfft_nyq: Vec<f32> = (0..n)
        .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
        .collect();
    let mut dc_nyq_spec = StereoSpectrum::new(n);
    fft.forward(&mut sfft_dc, &mut sfft_nyq, &mut dc_nyq_spec);

    // 6. Silence and Unavailable (pre-window: 1024 < 2048 samples).
    let silence = vec![0.0f32; frames];
    let (fft_sil_bands, fft_sil_peak) = run_fft_spectrum(&silence, &silence, 0.0, -72.0);
    let sa_sil_bands = run_spectrum_analyzer(&silence, &silence, 1.0, 0.85, -72.0);
    let (fft_unavail_bands, fft_unavail_peak) =
        run_fft_spectrum(&sine_bin[..FFT_HOP], &sine_bin[..FFT_HOP], 0.0, -72.0);

    // Exact FftSpectrum band-edge geometry (20 Hz .. 24 kHz log-spaced, 32 bands).
    let nyquist = SR * 0.5;
    let ratio = (nyquist / 20.0).ln();
    let band_edges_hz: Vec<f64> = (0..=FFT_BANDS)
        .map(|i| round6(20.0 * (ratio * (i as f32 / FFT_BANDS as f32)).exp()))
        .collect();

    json!({
        "schema": "manifold.spectrum_fft_vectors.v1",
        "sample_rate_hz": SR,
        "fft_size": FFT_SIZE,
        "fft_hop": FFT_HOP,
        "fft_bands": FFT_BANDS,
        "fft_bin_spacing_hz": round6(SR / FFT_SIZE as f32),
        "fft_band_edges_hz": band_edges_hz,
        "spectrum_analyzer_split_hz": [60.0, 120.0, 250.0, 500.0, 1000.0, 2500.0, 6000.0],
        "cases": {
            "sine_bin_43_1007_8125hz_amp_0_5": {
                "stereo_fft_antiphase_pair": {
                    "bin": bin_k,
                    "re_l": round6(sfft_bin_re_l),
                    "im_l": round6(sfft_bin_im_l),
                    "re_r": round6(sfft_bin_re_r),
                    "im_r": round6(sfft_bin_im_r)
                },
                "fft_spectrum": {
                    "peak_hz": round6(fft_bin_peak),
                    "bands": fft_bin_bands.iter().map(|&v| round6(v)).collect::<Vec<_>>()
                },
                "spectrum_analyzer": {
                    "bands": sa_bin_bands.iter().map(|&v| round6(v)).collect::<Vec<_>>()
                }
            },
            "sine_440hz_amp_0_5": {
                "fft_spectrum": {
                    "peak_hz": round6(fft_440_peak),
                    "bands": fft_440_bands.iter().map(|&v| round6(v)).collect::<Vec<_>>()
                },
                "spectrum_analyzer": {
                    "bands": sa_440_bands.iter().map(|&v| round6(v)).collect::<Vec<_>>()
                }
            },
            "antiphase_stereo_sine_1007_8125hz": {
                "fft_spectrum": {
                    "peak_hz": round6(fft_anti_peak),
                    "bands": fft_anti_bands.iter().map(|&v| round6(v)).collect::<Vec<_>>()
                },
                "spectrum_analyzer": {
                    "bands": sa_anti_bands.iter().map(|&v| round6(v)).collect::<Vec<_>>()
                }
            },
            "impulse": {
                "stereo_fft_bin0_re": round6(imp_spec.re[0][0]),
                "stereo_fft_bin43_re": round6(imp_spec.re[0][bin_k]),
                "stereo_fft_nyquist_re": round6(imp_spec.re[0][n / 2]),
                "fft_spectrum_centered_n_over_2": {
                    "peak_hz": round6(fft_imp_peak),
                    "bands": fft_imp_bands.iter().map(|&v| round6(v)).collect::<Vec<_>>()
                },
                "spectrum_analyzer_sample0": {
                    "bands": sa_imp_bands.iter().map(|&v| round6(v)).collect::<Vec<_>>()
                }
            },
            "dc_and_nyquist": {
                "stereo_fft_dc_bin0_re": round6(dc_nyq_spec.re[0][0]),
                "stereo_fft_dc_bin1_re": round6(dc_nyq_spec.re[0][1]),
                "stereo_fft_nyq_bin_last_re": round6(dc_nyq_spec.re[1][n / 2]),
                "stereo_fft_nyq_bin0_re": round6(dc_nyq_spec.re[1][0]),
                "fft_spectrum_dc": {
                    "peak_hz": round6(fft_dc_peak),
                    "bands": fft_dc_bands.iter().map(|&v| round6(v)).collect::<Vec<_>>()
                },
                "fft_spectrum_nyquist": {
                    "peak_hz": round6(fft_nyq_peak),
                    "bands": fft_nyq_bands.iter().map(|&v| round6(v)).collect::<Vec<_>>()
                }
            },
            "silence_and_unavailable": {
                "fft_spectrum_silence_peak_hz": round6(fft_sil_peak),
                "fft_spectrum_silence_max_band": round6(fft_sil_bands.iter().copied().fold(0.0f32, f32::max)),
                "spectrum_analyzer_silence_max_band": round6(sa_sil_bands.iter().copied().fold(0.0f32, f32::max)),
                "fft_spectrum_pre_window_1024_peak_hz": round6(fft_unavail_peak),
                "fft_spectrum_pre_window_1024_max_band": round6(fft_unavail_bands.iter().copied().fold(0.0f32, f32::max))
            }
        }
    })
}

#[test]
fn stereo_fft_exact_scaling_dc_nyquist_antiphase_and_roundtrip() {
    let n = 2048usize;
    let fft = StereoFft::new(n);
    let mut spec = StereoSpectrum::new(n);

    // 1. DC on L, Nyquist on R: exact N at bin 0 (L) and bin N/2 (R), 0 elsewhere.
    let mut l_dc = vec![1.0f32; n];
    let mut r_nyq: Vec<f32> = (0..n)
        .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
        .collect();
    fft.forward(&mut l_dc, &mut r_nyq, &mut spec);
    assert!((spec.re[0][0] - n as f32).abs() < 1e-3);
    assert!((spec.re[1][n / 2] - n as f32).abs() < 1e-3);
    for k in 1..=n / 2 {
        assert!(spec.re[0][k].abs() < 1e-3 && spec.im[0][k].abs() < 1e-3);
    }
    for k in 0..n / 2 {
        assert!(spec.re[1][k].abs() < 1e-3 && spec.im[1][k].abs() < 1e-3);
    }

    // 2. Anti-phase bin-centered cosine (k=43, amp=0.5): L re[43] = +512, R re[43] = -512.
    let k = 43usize;
    let orig_l: Vec<f32> = (0..n)
        .map(|i| 0.5 * (std::f32::consts::TAU * k as f32 * i as f32 / n as f32).cos())
        .collect();
    let orig_r: Vec<f32> = orig_l.iter().map(|s| -*s).collect();
    let mut work_l = orig_l.clone();
    let mut work_r = orig_r.clone();
    fft.forward(&mut work_l, &mut work_r, &mut spec);
    assert!((spec.re[0][k] - 512.0).abs() < 1e-2);
    assert!((spec.re[1][k] + 512.0).abs() < 1e-2);

    // Inverse roundtrip preserves both channels independently.
    let mut rec_l = vec![0.0f32; n];
    let mut rec_r = vec![0.0f32; n];
    fft.inverse(&spec, &mut rec_l, &mut rec_r);
    for i in 0..n {
        assert!((rec_l[i] - orig_l[i]).abs() < 1e-5);
        assert!((rec_r[i] - orig_r[i]).abs() < 1e-5);
    }

    // 3. Unit impulse at sample 0 -> flat real spectrum 1.0 + 0i across all bins 0..=N/2.
    let mut imp_l = vec![0.0f32; n];
    imp_l[0] = 1.0;
    let mut imp_r = vec![0.0f32; n];
    fft.forward(&mut imp_l, &mut imp_r, &mut spec);
    for bin in 0..=n / 2 {
        assert!((spec.re[0][bin] - 1.0).abs() < 1e-4);
        assert!(spec.im[0][bin].abs() < 1e-4);
    }
}

#[test]
fn fft_spectrum_and_spectrum_analyzer_contracts_and_unavailable_cases() {
    // 1. Coherent gain check: 0.5-amp (-6.0206 dBFS) bin-43 sine at -72 dB floor ->
    //    expected normalized dB = (-6.0206 - (-72.0)) / 72.0 = 0.91638.
    let bin_hz = 43.0 * SR / FFT_SIZE as f32;
    let sine: Vec<f32> = (0..4096)
        .map(|i| 0.5 * (std::f32::consts::TAU * bin_hz * i as f32 / SR).sin())
        .collect();
    let (bands, peak_hz) = run_fft_spectrum(&sine, &sine, 0.0, -72.0);
    let max_band = bands.iter().copied().fold(0.0f32, f32::max);
    let expected_norm = (-6.0206 + 72.0) / 72.0;
    assert!(
        (max_band - expected_norm).abs() < 0.005,
        "coherent gain expected ~{expected_norm:.4}, got {max_band:.4}"
    );
    assert!(
        (peak_hz - bin_hz).abs() < 0.5,
        "bin-centered peak_hz expected ~{bin_hz:.2}, got {peak_hz:.2}"
    );

    // 2. Anti-phase L == -R cancels to EXACT 0.0 in BOTH FftSpectrum and SpectrumAnalyzer!
    let neg: Vec<f32> = sine.iter().map(|s| -*s).collect();
    let (anti_fft, anti_peak) = run_fft_spectrum(&sine, &neg, 0.0, -72.0);
    assert_eq!(anti_peak, 0.0);
    assert!(anti_fft.iter().all(|&b| b == 0.0));
    let anti_sa = run_spectrum_analyzer(&sine, &neg, 1.0, 0.85, -72.0);
    assert!(anti_sa.iter().all(|&b| b == 0.0));

    // 3. Pre-window unavailable state (< 2048 samples): FftSpectrum returns Some(0.0) across all bands.
    let (pre_bands, pre_peak) = run_fft_spectrum(&sine[..2047], &sine[..2047], 0.0, -72.0);
    assert_eq!(pre_peak, 0.0);
    assert!(pre_bands.iter().all(|&b| b == 0.0));

    // 4. Non-finite input sanitization in FftSpectrum (NaN / Inf -> 0.0, never poisons meters).
    let mut bad = vec![f32::NAN; 2048];
    bad[100] = f32::INFINITY;
    bad[200] = f32::NEG_INFINITY;
    let (bad_bands, bad_peak) = run_fft_spectrum(&bad, &bad, 0.0, -72.0);
    assert_eq!(bad_peak, 0.0);
    assert!(bad_bands.iter().all(|&b| b == 0.0));
}

#[test]
fn spectrum_fft_golden_fixture_matches_committed_json() {
    let generated = build_golden_vectors();
    let pretty = format!("{}\n", serde_json::to_string_pretty(&generated).unwrap());

    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/spectrum_fft_vectors_v1.json"
        );
        std::fs::write(path, &pretty).unwrap();
    }

    let committed = include_str!("../fixtures/spectrum_fft_vectors_v1.json");
    assert_eq!(
        pretty, committed,
        "spectrum_fft_vectors_v1.json drifted from generated vectors"
    );
}
