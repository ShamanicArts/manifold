//! P25c: Golden display-semantics fixture contrasting normalized band meters `[0, 1]`
//! vs absolute `peak_hz` / `floor_db` gating AND retained smoothing history across
//! silent bypass vs immediate `reset()`.
//!
//! Pure characterization — zero DSP changes.

use manifold_pack_spectral::fft_spectrum::{FFT_BANDS, FFT_HOP, FftSpectrum};
use serde_json::{Value, json};

const SR: f32 = 48_000.0;

fn round6(v: f32) -> f64 {
    (f64::from(v) * 1_000_000.0).round() / 1_000_000.0
}

fn feed(node: &mut FftSpectrum, sig: &[f32]) {
    let mut ol = vec![0.0f32; sig.len()];
    let mut or = vec![0.0f32; sig.len()];
    node.process_planar([sig, sig], [&mut ol, &mut or]);
}

fn max_band_and_peak(node: &FftSpectrum) -> (f32, f32) {
    let max_b = (0..FFT_BANDS)
        .map(|b| node.meter(b).unwrap())
        .fold(0.0f32, f32::max);
    (max_b, node.meter(FFT_BANDS).unwrap())
}

fn make_bin43_sine(frames: usize, amp: f32) -> Vec<f32> {
    let hz = 43.0 * SR / 2048.0; // 1007.8125 Hz
    (0..frames)
        .map(|i| amp * (std::f32::consts::TAU * hz * i as f32 / SR).sin())
        .collect()
}

fn build_display_semantics_fixture() -> Value {
    // 1. Contrast normalized band meters vs absolute `peak_hz` gate (`1e-10` = -100 dBFS)
    //    across two `floor_db` settings (`-72 dB` vs `-96 dB`) at 5 amplitudes:
    //    -6 dBFS (0.5), -60 dBFS (1e-3), -90 dBFS (3.162278e-5), -110 dBFS (3.162278e-6), silence (0.0).
    let levels = [
        ("neg6_dbfs", 0.5_f32),
        ("neg60_dbfs", 1.0e-3_f32),
        ("neg90_dbfs", 3.162_277_7e-5_f32),
        ("neg110_dbfs", 3.162_277_7e-6_f32),
        ("silence", 0.0_f32),
    ];

    let mut gating_rows = Vec::new();
    for (label, amp) in levels {
        let sig = make_bin43_sine(4096, amp);
        let mut f72 = FftSpectrum::new(SR, 0.0, -72.0);
        feed(&mut f72, &sig);
        let (b72, p72) = max_band_and_peak(&f72);

        let mut f96 = FftSpectrum::new(SR, 0.0, -96.0);
        feed(&mut f96, &sig);
        let (b96, p96) = max_band_and_peak(&f96);

        gating_rows.push(json!({
            "case": label,
            "amplitude": round6(amp),
            "floor_neg72_max_band_norm": round6(b72),
            "floor_neg72_peak_hz": round6(p72),
            "floor_neg96_max_band_norm": round6(b96),
            "floor_neg96_peak_hz": round6(p96),
        }));
    }

    // 2. Retained smoothing history across silent bypass (`smoothing = 0.85`) vs immediate `reset()`.
    let loud = make_bin43_sine(4096, 0.5);
    let hop_silence = vec![0.0f32; FFT_HOP]; // 1024 samples = 1 hop
    let mut smoothed = FftSpectrum::new(SR, 0.85, -72.0);
    feed(&mut smoothed, &loud);
    let (b_active, p_active) = max_band_and_peak(&smoothed);

    // Feed 1, 2, 3, 4 silent hops (simulating silent audio / upstream bypass while node keeps running).
    let mut decay_hops = Vec::new();
    for hop in 1..=4usize {
        feed(&mut smoothed, &hop_silence);
        let (b, p) = max_band_and_peak(&smoothed);
        decay_hops.push(json!({
            "silent_hops": hop,
            "max_band_norm": round6(b),
            "peak_hz": round6(p),
        }));
    }

    // Now call `reset()`: both bands AND `peak_hz` drop to exact `0.0` immediately.
    smoothed.reset();
    let (b_reset, p_reset) = max_band_and_peak(&smoothed);

    json!({
        "schema": "manifold.analyzer_display_semantics.v1",
        "sample_rate_hz": SR,
        "test_tone_hz": 1007.8125,
        "peak_hz_hardcoded_power_gate": 1e-10,
        "peak_hz_hardcoded_gate_dbfs": -100.0,
        "normalized_vs_absolute_gating": gating_rows,
        "smoothing_history_vs_reset": {
            "smoothing": 0.85,
            "floor_db": -72.0,
            "active_max_band_norm": round6(b_active),
            "active_peak_hz": round6(p_active),
            "silent_bypass_decay": decay_hops,
            "after_reset_max_band_norm": round6(b_reset),
            "after_reset_peak_hz": round6(p_reset),
        }
    })
}

#[test]
fn analyzer_display_semantics_fixture_matches_and_proves_gating_and_history_contracts() {
    let generated = build_display_semantics_fixture();
    let pretty = format!("{}\n", serde_json::to_string_pretty(&generated).unwrap());

    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/fixtures/analyzer_display_semantics_v1.json"
        );
        std::fs::write(path, &pretty).unwrap();
    }

    let committed = include_str!("../fixtures/analyzer_display_semantics_v1.json");
    assert_eq!(
        pretty, committed,
        "analyzer_display_semantics_v1.json drifted"
    );

    // Assert key semantic contrasts directly on the parsed fixture!
    let doc: Value = serde_json::from_str(committed).unwrap();
    let rows = doc["normalized_vs_absolute_gating"].as_array().unwrap();
    let neg90 = rows.iter().find(|r| r["case"] == "neg90_dbfs").unwrap();
    // At -90 dBFS: -72 dB floor clamps band to 0.0, -96 dB floor keeps band > 0.0,
    // and BOTH floors STILL emit live ~1007.8 Hz `peak_hz` because -90 dBFS > -100 dBFS!
    assert_eq!(neg90["floor_neg72_max_band_norm"].as_f64().unwrap(), 0.0);
    assert!(neg90["floor_neg96_max_band_norm"].as_f64().unwrap() > 0.05);
    assert!((neg90["floor_neg72_peak_hz"].as_f64().unwrap() - 1007.8125).abs() < 1.0);
    assert!((neg90["floor_neg96_peak_hz"].as_f64().unwrap() - 1007.8125).abs() < 1.0);

    // At -110 dBFS: below both floors AND below -100 dBFS peak gate -> all 0.0!
    let neg110 = rows.iter().find(|r| r["case"] == "neg110_dbfs").unwrap();
    assert_eq!(neg110["floor_neg96_max_band_norm"].as_f64().unwrap(), 0.0);
    assert_eq!(neg110["floor_neg96_peak_hz"].as_f64().unwrap(), 0.0);

    // Retained smoothing history: after 2 silent hops (`2048` samples), `peak_hz` drops to 0.0
    // immediately (unsmoothed), while smoothed band retains >0.3 and decays by exact 0.85x per hop!
    // Then `reset()` zeroes everything immediately.
    let hist = &doc["smoothing_history_vs_reset"];
    let hops = hist["silent_bypass_decay"].as_array().unwrap();
    let h1 = hops[0]["max_band_norm"].as_f64().unwrap();
    let h2 = hops[1]["max_band_norm"].as_f64().unwrap();
    let h3 = hops[2]["max_band_norm"].as_f64().unwrap();
    let h4 = hops[3]["max_band_norm"].as_f64().unwrap();
    assert_eq!(hops[1]["peak_hz"].as_f64().unwrap(), 0.0);
    assert!(h2 > 0.3 && h3 < h2 && h4 < h3);
    assert!(((h2 / h1) - 0.85).abs() < 1e-4);
    assert!(((h3 / h2) - 0.85).abs() < 1e-4);
    assert!(((h4 / h3) - 0.85).abs() < 1e-4);
    assert_eq!(hist["after_reset_max_band_norm"].as_f64().unwrap(), 0.0);
    assert_eq!(hist["after_reset_peak_hz"].as_f64().unwrap(), 0.0);
}
