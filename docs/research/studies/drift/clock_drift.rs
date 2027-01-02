//! Synthetic cadence, drift, timestamp-noise and dropped-observation sweep.
//! CSV frame errors are measured before rounding and block-edge clamping.
//! Run with cargo run -p manifold-io --example clock_drift.
use manifold_io::ClockOffsetEstimator;

const EPOCH: u64 = 1_798_000_000_000_000_000;
const PHASE: u64 = 12_345_678;

fn frames(c: &ClockOffsetEstimator, hardware: u64, host: u64) -> f64 {
    let error = hardware as i128 + c.offset_at_ns(hardware) - host as i128;
    error as f64 * 48_000. / 1e9
}

fn main() {
    println!(
        "scenario,cadence_ms,index,elapsed_s,drift_ppm,status,legacy_frames,tracked_frames,legacy_halfway,tracked_halfway,correction_ppm"
    );
    for ms in [10, 100, 1000] {
        for scenario in ["fast", "slow", "reverse", "noise", "jump"] {
            let mut legacy = ClockOffsetEstimator::new(0);
            let mut tracked = legacy.with_drift_tracking();
            let mut t = 0u64;
            let mut hardware = EPOCH;
            let mut shift = 0;
            for i in 0..=200 {
                let ppm: i64 = if scenario == "slow" || (scenario == "reverse" && i >= 100) {
                    -100
                } else {
                    100
                };
                let dt = ms * 1_000_000;
                let step = (dt as i64 + ppm * dt as i64 / 1_000_000) as u64;
                let host = EPOCH + PHASE + t;
                if scenario == "jump" && i == 100 {
                    shift = 12_000_000;
                }
                let actual = host + shift;
                let measured = if scenario == "noise" {
                    if i == 87 {
                        actual + 10_000_000
                    } else {
                        actual + ((i * 271) % 41) * 500 - 10_000
                    }
                } else {
                    actual
                };
                let status = if scenario == "noise" && (40..42).contains(&i) {
                    "Missing"
                } else {
                    legacy.observe(hardware, measured);
                    use manifold_io::ClockObservation::*;
                    match tracked.observe_checked(hardware, measured) {
                        Locked => "Locked",
                        Updated => "Updated",
                        Rejected => "Rejected",
                        Reacquired => "Reacquired",
                    }
                };
                let elapsed = t as f64 / 1e9;
                let at = frames(&legacy, hardware, actual);
                let corrected = frames(&tracked, hardware, actual);
                let mid = frames(&legacy, hardware + step / 2, actual + dt / 2);
                let predicted = frames(&tracked, hardware + step / 2, actual + dt / 2);
                let slope = tracked.rate_correction_ppm().unwrap_or(0.);
                println!(
                    "{scenario},{ms},{i},{elapsed:.3},{ppm},{status},{at:.6},{corrected:.6},{mid:.6},{predicted:.6},{slope:.5}"
                );
                t += dt;
                hardware += step;
            }
        }
    }
}
