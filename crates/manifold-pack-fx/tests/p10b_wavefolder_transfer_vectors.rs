//! P10b: Portable 65-point analytical **static transfer** golden vectors for
//! `manifold/wavefolder` across all 4 topologies (`Buchla`, `Serge`, `Chebyshev`,
//! `Asymmetric`), symmetric & biased symmetry, and dry/half/wet mix — explicitly
//! distinguished from FW4b's measured stateful processor responses.

use manifold_pack_fx::wavefolder::{
    eval_static_transfer, eval_static_transfer_zero_centered, sample_static_transfer_curve,
};
use serde_json::{Value, json};

const GOLDEN_FIXTURE_JSON: &str = include_str!("fixtures/wavefolder_static_transfer_v1.json");
const TOPOLOGY_NAMES: [&str; 4] = ["Buchla", "Serge", "Chebyshev", "Asymmetric"];
const SAMPLE_COUNT: usize = 65;

struct CurveCase {
    id: &'static str,
    topology: usize,
    folds: f32,
    symmetry: f32,
    mix: f32,
}

const CASES: &[CurveCase] = &[
    // All 4 topologies: symmetric wet (folds=2.5, sym=0.0, mix=1.0)
    CurveCase {
        id: "buchla_sym0_wet",
        topology: 0,
        folds: 2.5,
        symmetry: 0.0,
        mix: 1.0,
    },
    CurveCase {
        id: "serge_sym0_wet",
        topology: 1,
        folds: 2.5,
        symmetry: 0.0,
        mix: 1.0,
    },
    CurveCase {
        id: "chebyshev_sym0_wet",
        topology: 2,
        folds: 2.5,
        symmetry: 0.0,
        mix: 1.0,
    },
    CurveCase {
        id: "asymmetric_sym0_wet",
        topology: 3,
        folds: 2.5,
        symmetry: 0.0,
        mix: 1.0,
    },
    // All 4 topologies: biased symmetry (folds=4.0, sym=+0.5 / -0.5, mix=1.0)
    CurveCase {
        id: "buchla_sym_pos05_wet",
        topology: 0,
        folds: 4.0,
        symmetry: 0.5,
        mix: 1.0,
    },
    CurveCase {
        id: "serge_sym_neg05_wet",
        topology: 1,
        folds: 4.0,
        symmetry: -0.5,
        mix: 1.0,
    },
    CurveCase {
        id: "chebyshev_sym_pos05_wet",
        topology: 2,
        folds: 4.0,
        symmetry: 0.5,
        mix: 1.0,
    },
    CurveCase {
        id: "asymmetric_sym_neg05_wet",
        topology: 3,
        folds: 4.0,
        symmetry: -0.5,
        mix: 1.0,
    },
    // Dry / half / wet mix progression (Buchla folds=3.0, sym=0.25)
    CurveCase {
        id: "buchla_mix0_dry",
        topology: 0,
        folds: 3.0,
        symmetry: 0.25,
        mix: 0.0,
    },
    CurveCase {
        id: "buchla_mix05_half",
        topology: 0,
        folds: 3.0,
        symmetry: 0.25,
        mix: 0.5,
    },
    CurveCase {
        id: "buchla_mix1_wet",
        topology: 0,
        folds: 3.0,
        symmetry: 0.25,
        mix: 1.0,
    },
];

fn round6(v: f32) -> f64 {
    (f64::from(v) * 1_000_000.0).round() / 1_000_000.0
}

fn build_golden() -> Value {
    let mut curves = Vec::with_capacity(CASES.len());
    let mut buf = [0.0f32; SAMPLE_COUNT];
    for c in CASES {
        sample_static_transfer_curve(c.topology, c.folds, c.symmetry, c.mix, &mut buf);
        let raw_at_zero = eval_static_transfer(c.topology, 0.0, c.folds, c.symmetry);
        let zc_at_zero = eval_static_transfer_zero_centered(c.topology, 0.0, c.folds, c.symmetry);
        assert_eq!(zc_at_zero, 0.0);
        assert_eq!(buf[32], 0.0);
        let min_y = buf.iter().copied().fold(f32::INFINITY, f32::min);
        let max_y = buf.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        curves.push(json!({
            "id": c.id,
            "topology": c.topology,
            "topology_name": TOPOLOGY_NAMES[c.topology],
            "folds": manifold_node::custom_node::decimal_f64(c.folds),
            "symmetry": manifold_node::custom_node::decimal_f64(c.symmetry),
            "mix": manifold_node::custom_node::decimal_f64(c.mix),
            "raw_dc_offset_at_zero": round6(raw_at_zero),
            "min_y": round6(min_y),
            "max_y": round6(max_y),
            "samples": buf.iter().map(|&v| round6(v)).collect::<Vec<_>>(),
        }));
    }

    json!({
        "fixture_kind": "manifold_wavefolder_static_transfer_v1",
        "license": "MIT",
        "device_type_id": "manifold/wavefolder",
        "device_version": "0.1.0",
        "curve_semantics": "analytical_static_transfer",
        "distinct_from": "fw4b_measured_stateful_system_response",
        "ignores": [
            "drive_history",
            "parameter_smoothing",
            "adaa_integration",
            "oversampling",
            "dc_blocker_5hz",
            "tpt_tone_damping"
        ],
        "sample_count": SAMPLE_COUNT,
        "x_domain": [-1.0, 1.0],
        "x_formula": "-1.0 + 2.0 * i / (N - 1)",
        "curves": curves,
    })
}

#[test]
fn wavefolder_65_point_static_transfer_golden_vectors_match() {
    let generated = build_golden();
    let canonical = format!(
        "{}\n",
        serde_json::to_string_pretty(&generated).expect("serialize wavefolder golden")
    );
    assert_eq!(canonical, GOLDEN_FIXTURE_JSON);

    let curves = generated["curves"].as_array().unwrap();
    assert_eq!(curves.len(), CASES.len());
    // Verify dry curve equals exact x_i ramp and half-mix is exact midpoint of dry & wet.
    let dry = curves[8]["samples"].as_array().unwrap();
    let half = curves[9]["samples"].as_array().unwrap();
    let wet = curves[10]["samples"].as_array().unwrap();
    for i in 0..SAMPLE_COUNT {
        let x = -1.0 + 2.0 * (i as f64) / 64.0;
        let d = dry[i].as_f64().unwrap();
        let h = half[i].as_f64().unwrap();
        let w = wet[i].as_f64().unwrap();
        assert!((d - x).abs() < 1e-5, "dry[{i}]={d} vs x={x}");
        assert!((h - 0.5 * (d + w)).abs() < 2e-5, "half[{i}]={h} vs avg");
    }
}
