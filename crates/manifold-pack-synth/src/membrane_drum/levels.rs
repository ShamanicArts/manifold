//! O13. Rate changes must preserve strike energy as well as physical decay time.
use super::*;

const RATES: [f32; 6] = [8_000.0, 22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0];

fn render(mut drum: MembraneDrum, seconds: f32) -> Vec<f32> {
    let n = (drum.sample_rate * seconds).round() as usize;
    let mut left = vec![0.0; n];
    let mut right = vec![0.0; n];
    drum.process_planar([&mut left, &mut right]);
    left.extend(right);
    assert!(left.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    left
}

fn power(samples: &[f32]) -> f64 {
    samples.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / samples.len() as f64
}

#[test]
fn felt_and_default_strikes_preserve_level() {
    for sr in RATES {
        for felt in [true, false] {
            let mut drum = MembraneDrum::new(sr);
            drum.set_parameter(PARAM_PITCH_HZ, 130.81278);
            if felt {
                // Isolate the coherent force in the linear part of the drive curve.
                drum.set_parameter(PARAM_HARDNESS, 0.0);
                drum.set_parameter(PARAM_PITCH_DROP, 0.0);
                drum.set_parameter(PARAM_LEVEL, 0.02);
                drum.set_parameter(PARAM_DECAY_S, 0.25);
            }
            drum.strike(1.0);
            let db = 10.0 * power(&render(drum, 0.5)).log10();
            // Anchor to the original 48 kHz output. Default hits include noise.
            let (reference, tolerance) = if felt { (-40.16, 0.15) } else { (-21.80, 1.5) };
            assert!(
                (db - reference).abs() < tolerance,
                "sr={sr} felt={felt} dBFS={db}"
            );
        }
    }
}

fn noise_power(sr: f32) -> (f64, f64) {
    let impact = |seed: u32| {
        let mut drum = MembraneDrum::new(sr);
        drum.set_parameter(PARAM_PITCH_HZ, 400.0);
        drum.set_parameter(PARAM_DECAY_S, 0.12);
        drum.set_parameter(PARAM_LEVEL, 0.02);
        drum.set_parameter(PARAM_HARDNESS, 1.0);
        drum.set_parameter(PARAM_PITCH_DROP, 0.0);
        drum.rng ^= seed.wrapping_mul(0x9e37_79b9);
        drum.strike(1.0);
        render(drum, 0.08)
    };
    let mut mallet = 0.0;
    let mut wires = 0.0;
    for seed in 0_u32..16 {
        // Difference two hits at low drive to cancel the shared pressure.
        let mut a = impact(seed);
        for (x, y) in a.iter_mut().zip(impact(seed + 64)) {
            *x -= y;
        }
        mallet += power(&a);
        let mut drum = MembraneDrum::new(sr);
        drum.set_parameter(PARAM_SNARE_BUZZ, 1.0);
        drum.set_parameter(PARAM_LEVEL, 0.02);
        drum.snare_rng ^= seed.wrapping_mul(0x9e37_79b9);
        drum.strike(1.0);
        drum.exciter_env = 0.0;
        wires += power(&render(drum, 0.08));
    }
    (mallet / 16.0, wires / 16.0)
}

#[test]
fn impact_noise_and_snare_wires_preserve_power_independently() {
    let (impact_ref, wire_ref) = noise_power(48_000.0);
    for sr in RATES {
        let (impact, wire) = noise_power(sr);
        let impact_db = 10.0 * (impact / impact_ref).log10();
        let wire_db = 10.0 * (wire / wire_ref).log10();
        assert!(
            impact_db.abs() < 2.0,
            "sr={sr} impact change={impact_db} dB"
        );
        assert!(wire_db.abs() < 0.35, "sr={sr} wire change={wire_db} dB");
    }
}
