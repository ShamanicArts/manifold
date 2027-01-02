// Standalone diagnostic. Uses the release's actual meter and no external crates.
#![allow(dead_code)]
#[path = "../../../crates/manifold-pack-daw/src/loudness_meter.rs"]
mod loudness_meter;
use loudness_meter::LoudnessMeter;

const SR: usize = 48_000;
const HOP: usize = SR / 10;

fn pass(meter: &mut LoudnessMeter, x: &[f32]) {
    let mut left = vec![0.0; x.len()];
    let mut right = vec![0.0; x.len()];
    meter.process_planar([x, x], [&mut left, &mut right]);
    assert_eq!(left, x);
    assert_eq!(right, x);
}

fn average(energies: &[f64]) -> f64 {
    assert!(!energies.is_empty());
    energies.iter().sum::<f64>() / energies.len() as f64
}

fn programme(levels: [f64; 2], size: usize) {
    let mut meter = LoudnessMeter::new(SR as f32);
    let mut blocks = vec![];
    for hop in 0..200 {
        let gain = 10_f64.powf(levels[hop / 100] / 20.0);
        let tone: Vec<_> = (0..HOP)
            .map(|i| (gain * (std::f64::consts::TAU * 1000.0 * i as f64 / SR as f64).sin()) as f32)
            .collect();
        for chunk in tone.chunks(size) {
            pass(&mut meter, chunk);
        }
        let momentary = meter.meter(0).unwrap() as f64;
        if hop >= 3 && momentary > -70.0 {
            // Omit the constant K offset in both directions. Isolate gating from filtering.
            blocks.push(10_f64.powf(momentary / 10.0));
        }
    }
    let threshold = average(&blocks) / 10.0;
    let retained: Vec<_> = blocks.iter().copied().filter(|e| *e > threshold).collect();
    let two_stage = 10.0 * average(&retained).log10();
    println!(
        "levels={levels:?} chunk={size} running={:.4} two_stage={two_stage:.4} kept={}/{}",
        meter.meter(2).unwrap(),
        retained.len(),
        blocks.len()
    );
}

fn main() {
    for size in [127, 128, HOP] {
        programme([-40.0, -10.0], size);
        programme([-10.0, -40.0], size);
    }
    // sin(2*pi*n/4 + pi/4), exact continuous sinusoid amplitude 1.
    let mut meter = LoudnessMeter::new(SR as f32);
    let a = std::f32::consts::FRAC_1_SQRT_2;
    pass(&mut meter, &[a, a, -a, -a].repeat(12000));
    println!(
        "12 kHz phase pi/4: indicated {:.4} dBTP",
        meter.meter(3).unwrap()
    );
}
