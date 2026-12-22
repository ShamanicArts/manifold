//! P9: Generated dry/wet `manifold/eq8` response fixtures (neutral, boosted bell,
//! dry/wet 50% blend, cut + high-shelf, dry bypass, and low-rate 24 kHz missing
//! Nyquist bins) with exact parameter sets, sample rates, and 64-bin `(bin, freq_hz, db)`
//! reference pairs. Distinct from Studio builtin EQ.

use manifold_node::{
    CustomNodeConfig, CustomNodeFactory, EQ8_FIXED_MAX_HZ, EQ8_FIXED_MIN_HZ, is_bin_below_nyquist,
    log_freq_bin_hz,
};
use manifold_pack_spectral::pack::{EQ8_RESPONSE_BINS, eq8_factory};
use serde_json::{Value, json};

const GOLDEN_FIXTURE_JSON: &str = include_str!("fixtures/eq8_response_v1.json");

struct ScenarioSpec {
    id: &'static str,
    description: &'static str,
    sample_rate_hz: f32,
    param_overrides: &'static [(u32, &'static str, f32)],
}

const SCENARIOS: &[ScenarioSpec] = &[
    ScenarioSpec {
        id: "neutral_48k",
        description: "All bands disabled, outputDb=0, mix=1.0 at 48 kHz (exact 0 dB across 64 bins).",
        sample_rate_hz: 48_000.0,
        param_overrides: &[],
    },
    ScenarioSpec {
        id: "boosted_bell_wet_48k",
        description: "Band 5 Vicanek peaking bell +6 dB @ 1000 Hz, Q=1.0, full wet (mix=1.0) at 48 kHz.",
        sample_rate_hz: 48_000.0,
        param_overrides: &[
            (20, "band5Enabled", 1.0),
            (21, "band5Curve", 0.0),
            (22, "band5Frequency", 1000.0),
            (23, "band5GainDb", 6.0),
            (24, "band5Q", 1.0),
            (41, "mix", 1.0),
        ],
    },
    ScenarioSpec {
        id: "boosted_bell_half_mix_48k",
        description: "Band 5 peaking bell +6 dB @ 1000 Hz, Q=1.0 blended 50/50 dry/wet (mix=0.5) at 48 kHz.",
        sample_rate_hz: 48_000.0,
        param_overrides: &[
            (20, "band5Enabled", 1.0),
            (21, "band5Curve", 0.0),
            (22, "band5Frequency", 1000.0),
            (23, "band5GainDb", 6.0),
            (24, "band5Q", 1.0),
            (41, "mix", 0.5),
        ],
    },
    ScenarioSpec {
        id: "cut_bell_and_high_shelf_48k",
        description: "Band 3 peaking cut -9 dB @ 300 Hz Q=1.4 + Band 8 high shelf -6 dB @ 8000 Hz, mix=1.0 at 48 kHz.",
        sample_rate_hz: 48_000.0,
        param_overrides: &[
            (10, "band3Enabled", 1.0),
            (11, "band3Curve", 0.0),
            (12, "band3Frequency", 300.0),
            (13, "band3GainDb", -9.0),
            (14, "band3Q", 1.4),
            (35, "band8Enabled", 1.0),
            (36, "band8Curve", 2.0),
            (37, "band8Frequency", 8000.0),
            (38, "band8GainDb", -6.0),
            (41, "mix", 1.0),
        ],
    },
    ScenarioSpec {
        id: "dry_bypass_48k",
        description: "Band 5 +12 dB @ 1000 Hz and outputDb=+6 dB bypassed via mix=0.0 at 48 kHz (exact 0 dB).",
        sample_rate_hz: 48_000.0,
        param_overrides: &[
            (20, "band5Enabled", 1.0),
            (21, "band5Curve", 0.0),
            (22, "band5Frequency", 1000.0),
            (23, "band5GainDb", 12.0),
            (24, "band5Q", 1.0),
            (40, "outputDb", 6.0),
            (41, "mix", 0.0),
        ],
    },
    ScenarioSpec {
        id: "low_rate_missing_nyquist_bins_24k",
        description: "Band 5 peaking +6 dB @ 1000 Hz at 24 kHz (Nyquist=12 kHz): bins >= 12 kHz report null.",
        sample_rate_hz: 24_000.0,
        param_overrides: &[
            (20, "band5Enabled", 1.0),
            (21, "band5Curve", 0.0),
            (22, "band5Frequency", 1000.0),
            (23, "band5GainDb", 6.0),
            (24, "band5Q", 1.0),
            (41, "mix", 1.0),
        ],
    },
];

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

fn build_eq8_fixture() -> Value {
    let factory = eq8_factory();
    let mut scenarios_json = Vec::with_capacity(SCENARIOS.len());

    for sc in SCENARIOS {
        let mut node = factory
            .prepare(&CustomNodeConfig::default(), sc.sample_rate_hz, 128)
            .expect("prepare eq8");
        for &(id, _, val) in sc.param_overrides {
            assert!(node.set_parameter(id, val), "set_parameter({id}, {val})");
        }
        node.reset();

        let mut bins = Vec::with_capacity(EQ8_RESPONSE_BINS);
        let mut available_bins = 0usize;
        let mut missing_bins = 0usize;
        for band in 0..EQ8_RESPONSE_BINS {
            let freq_hz =
                log_freq_bin_hz(band, EQ8_RESPONSE_BINS, EQ8_FIXED_MIN_HZ, EQ8_FIXED_MAX_HZ)
                    .expect("valid eq8 bin");
            let meter_db = node.meter(band);
            let below_nyquist = is_bin_below_nyquist(freq_hz, f64::from(sc.sample_rate_hz));
            assert_eq!(
                meter_db.is_some(),
                below_nyquist,
                "scenario {} band {band} freq={freq_hz} sr={} Nyquist mismatch",
                sc.id,
                sc.sample_rate_hz
            );
            if meter_db.is_some() {
                available_bins += 1;
            } else {
                missing_bins += 1;
            }
            bins.push(json!({
                "bin": band,
                "freq_hz": round6(freq_hz),
                "db": meter_db.map(|db| round6(f64::from(db))),
            }));
        }
        assert_eq!(node.meter(EQ8_RESPONSE_BINS), None);

        let params: Vec<Value> = sc
            .param_overrides
            .iter()
            .map(|&(id, name, value)| {
                json!({
                    "id": id,
                    "name": name,
                    "value": manifold_node::custom_node::decimal_f64(value),
                })
            })
            .collect();

        scenarios_json.push(json!({
            "id": sc.id,
            "description": sc.description,
            "sample_rate_hz": sc.sample_rate_hz,
            "nyquist_hz": f64::from(sc.sample_rate_hz) * 0.5,
            "available_bins": available_bins,
            "missing_bins": missing_bins,
            "parameters": params,
            "bins": bins,
        }));
    }

    json!({
        "fixture_kind": "manifold_eq8_response_fixture_v1",
        "license": "MIT",
        "device_type_id": "manifold/eq8",
        "device_version": "0.1.0",
        "distinct_from": "studio_builtin_eq",
        "response_bins": EQ8_RESPONSE_BINS,
        "fixed_grid_min_hz": EQ8_FIXED_MIN_HZ,
        "fixed_grid_max_hz": EQ8_FIXED_MAX_HZ,
        "units": "dB",
        "scenarios": scenarios_json,
    })
}

#[test]
fn eq8_response_fixtures_match_golden_and_verify_dry_wet_cut_bypass_and_nyquist() {
    let generated = build_eq8_fixture();
    let canonical = format!(
        "{}\n",
        serde_json::to_string_pretty(&generated).expect("serialize eq8 golden")
    );
    assert_eq!(canonical, GOLDEN_FIXTURE_JSON);

    let scenarios = generated["scenarios"].as_array().unwrap();
    // Neutral & dry bypass must be exact 0.0 dB across all 64 bins
    for idx in [0usize, 4usize] {
        for b in scenarios[idx]["bins"].as_array().unwrap() {
            assert_eq!(b["db"].as_f64(), Some(0.0));
        }
    }
    // Boosted bell wet (+6 dB @ 1 kHz) > half-mix > 0 dB near bin 36 (~1038 Hz)
    let wet_36 = scenarios[1]["bins"][36]["db"].as_f64().unwrap();
    let half_36 = scenarios[2]["bins"][36]["db"].as_f64().unwrap();
    assert!(wet_36 > 5.5 && wet_36 < 6.1, "wet_36={wet_36}");
    assert!(half_36 > 2.5 && half_36 < wet_36, "half_36={half_36}");

    // Cut bell (-9 dB @ 300 Hz, bin 25 ~307 Hz) + high shelf (-6 dB @ 8 kHz, bin 63 = 20 kHz)
    let cut_25 = scenarios[3]["bins"][25]["db"].as_f64().unwrap();
    let shelf_63 = scenarios[3]["bins"][63]["db"].as_f64().unwrap();
    assert!(cut_25 < -8.0, "cut_25={cut_25}");
    assert!(shelf_63 < -4.5, "shelf_63={shelf_63}");

    // Low-rate 24 kHz: Nyquist = 12 kHz -> 59 available bins, 5 missing (null) bins
    assert_eq!(scenarios[5]["available_bins"].as_u64(), Some(59));
    assert_eq!(scenarios[5]["missing_bins"].as_u64(), Some(5));
    let low_bins = scenarios[5]["bins"].as_array().unwrap();
    for entry in &low_bins[..59] {
        assert!(entry["db"].is_f64());
    }
    for entry in &low_bins[59..] {
        assert!(entry["db"].is_null());
    }
}
