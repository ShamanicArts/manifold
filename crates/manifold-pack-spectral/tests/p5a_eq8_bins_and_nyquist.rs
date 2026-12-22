//! P5a: Verification test receipt for `manifold/eq8` fixed 64-bin response grid,
//! exact log-spaced bin frequencies (`20 * 1000^(b / 63)`), dB units, Nyquist
//! unavailability (`None` at/above `sample_rate * 0.5`), out-of-range bands, and
//! `reset()` behavior. Zero DSP changes.

use manifold_node::{CustomNodeConfig, CustomNodeFactory};
use manifold_pack_spectral::eq8::{self, Eq8};
use manifold_pack_spectral::pack::{EQ8_RESPONSE_BINS, eq8_factory};

fn eq8_bin_freq(band: usize) -> f32 {
    20.0 * 1000.0_f32.powf(band as f32 / (EQ8_RESPONSE_BINS - 1) as f32)
}

#[test]
fn eq8_fixed_64_bins_units_reset_and_nyquist_availability() {
    assert_eq!(EQ8_RESPONSE_BINS, 64);
    assert!((eq8_bin_freq(0) - 20.0).abs() < 1e-4);
    assert!((eq8_bin_freq(EQ8_RESPONSE_BINS - 1) - 20_000.0).abs() < 1e-2);

    // At 48 kHz (Nyquist = 24 kHz), all 64 bins [20 Hz .. 20 kHz] are available (`Some`)
    // and neutral defaults report exact 0.0 dB across all 64 bins; band >= 64 returns None.
    let factory = eq8_factory();
    let mut node_48k = factory
        .prepare(&CustomNodeConfig::default(), 48_000.0, 128)
        .expect("prepare eq8 @ 48k");
    for band in 0..EQ8_RESPONSE_BINS {
        let db = node_48k
            .meter(band)
            .unwrap_or_else(|| panic!("expected Some for band {band} at 48 kHz"));
        assert!(
            db.abs() < 1e-4,
            "neutral band {band} expected 0 dB, got {db}"
        );
    }
    assert_eq!(node_48k.meter(EQ8_RESPONSE_BINS), None);
    assert_eq!(node_48k.meter(EQ8_RESPONSE_BINS + 10), None);

    // Enable band 5 peaking +6 dB @ 1 kHz, Q=1.0; reset() snaps current to target so
    // response_db_at / meter immediately reflects the target curve.
    assert!(node_48k.set_parameter(20, 1.0)); // band5Enabled
    assert!(node_48k.set_parameter(21, 0.0)); // Peaking
    assert!(node_48k.set_parameter(22, 1000.0)); // 1 kHz
    assert!(node_48k.set_parameter(23, 6.0)); // +6 dB
    assert!(node_48k.set_parameter(24, 1.0)); // Q = 1.0
    node_48k.reset();

    // Bin 36 is ~1038 Hz (closest bin to 1 kHz on 64-bin log grid); must reflect ~+6 dB boost.
    let mut direct_eq = Eq8::new(48_000.0, eq8::defaults());
    direct_eq.set_parameter(20, 1.0);
    direct_eq.set_parameter(21, 0.0);
    direct_eq.set_parameter(22, 1000.0);
    direct_eq.set_parameter(23, 6.0);
    direct_eq.set_parameter(24, 1.0);
    direct_eq.reset();

    for band in 0..EQ8_RESPONSE_BINS {
        let node_db = node_48k.meter(band).expect("48 kHz bin must be Some");
        let direct_db = direct_eq
            .response_db_at(eq8_bin_freq(band))
            .expect("direct response must be Some");
        assert!((node_db - direct_db).abs() < 1e-5);
    }
    let at_1k = direct_eq.response_db_at(1000.0).unwrap();
    assert!(
        (at_1k - 6.0).abs() < 0.05,
        "1 kHz bell expected +6 dB, got {at_1k}"
    );

    // At low sample rates (e.g. 24 kHz -> Nyquist = 12 kHz, and 32 kHz -> Nyquist = 16 kHz),
    // fixed 64-bin grid frequencies at/above Nyquist MUST return None (unavailable), NOT 0.0 dB.
    for sr in [24_000.0_f32, 32_000.0_f32] {
        let nyquist = sr * 0.5;
        let node_low = factory
            .prepare(&CustomNodeConfig::default(), sr, 128)
            .expect("prepare eq8 @ low sr");
        let mut some_count = 0usize;
        let mut none_count = 0usize;
        for band in 0..EQ8_RESPONSE_BINS {
            let f = eq8_bin_freq(band);
            let m = node_low.meter(band);
            if f < nyquist {
                assert!(
                    m.is_some(),
                    "sr={sr} band={band} f={f} < nyquist={nyquist} must be Some"
                );
                some_count += 1;
            } else {
                assert_eq!(
                    m, None,
                    "sr={sr} band={band} f={f} >= nyquist={nyquist} must be None"
                );
                none_count += 1;
            }
        }
        assert!(
            some_count > 0 && none_count > 0,
            "sr={sr} should split cleanly at Nyquist"
        );
        assert_eq!(node_low.meter(EQ8_RESPONSE_BINS), None);
    }

    // Explicit edge checks on response_db_at: <= 0 Hz, >= Nyquist, NaN/Inf all return None.
    assert_eq!(direct_eq.response_db_at(0.0), None);
    assert_eq!(direct_eq.response_db_at(-100.0), None);
    assert_eq!(direct_eq.response_db_at(24_000.0), None);
    assert_eq!(direct_eq.response_db_at(f32::NAN), None);
    assert_eq!(direct_eq.response_db_at(f32::INFINITY), None);
}
