// Direct kernel diagnostics. No audio device or Cargo dependency resolution.
#![allow(dead_code)]
extern crate self as manifold_node;
#[path = "../../../crates/manifold-pack-fx/src/convolver.rs"]
mod convolver;
#[path = "../../../crates/manifold-node/src/dsp_math.rs"]
mod dsp_math;
#[path = "../../../crates/manifold-pack-spatial/src/foa_encoder.rs"]
mod foa_encoder;
#[path = "../../../crates/manifold-pack-spatial/src/foa_rotator.rs"]
mod foa_rotator;
#[path = "../../../crates/manifold-pack-fx/src/limiter.rs"]
mod limiter;
#[path = "../../../crates/manifold-node/src/simd.rs"]
mod simd;
#[path = "../../../crates/manifold-pack-fx/src/tail.rs"]
mod tail;

fn reflection(frame: usize, chunk: usize) {
    let mut node = convolver::Convolver::new(48000.0);
    let mut ir = vec![0.0; (frame + 1) * 2];
    ir[2 * frame] = 1.0;
    assert!(node.load_stereo_interleaved(&ir));
    assert!(node.set_parameter(convolver::PARAM_MIX, 1.0));
    node.reset();
    let mut input = vec![0.0; frame + 256];
    input[0] = 1.0;
    let mut left = vec![0.0; input.len()];
    let mut right = left.clone();
    for ((x, l), r) in input
        .chunks(chunk)
        .zip(left.chunks_mut(chunk))
        .zip(right.chunks_mut(chunk))
    {
        node.process_planar([x, x], [l, r]);
    }
    let peak = left[frame..].iter().map(|x| x.abs()).fold(0.0, f32::max);
    println!(
        "IR[{frame}] accepted chunk={chunk} tail={} peak near tap={peak:.6}",
        node.tail_samples()
    );
}

fn field() {
    let mut encoder = foa_encoder::FoaEncoder::new(48000.0);
    let mut rotator = foa_rotator::FoaRotator::new(48000.0);
    rotator.set_parameter(foa_rotator::PARAM_SMOOTHING_MS, 0.0);
    rotator.set_parameter(foa_rotator::PARAM_YAW, 90.0);
    let mut peak_error = 0.0_f32;
    for az in [-180, -90, 0, 90, 180] {
        encoder.set_parameter(foa_encoder::PARAM_AZIMUTH, az as f32);
        encoder.set_parameter(foa_encoder::PARAM_AIR_ABSORPTION, 0.0);
        encoder.reset();
        let mut raw = [[0.0; 128]; 4];
        let [w, y, z, x] = &mut raw;
        encoder.process_planar([&[1.0; 128]; 2], [w, y, z, x]);
        let mut rotated = [[0.0; 128]; 4];
        let [rw, ry, rz, rx] = &mut rotated;
        rotator.process_planar([w, y, z, x], [rw, ry, rz, rx]);
        let initial = raw.map(|s| s[127]);
        let result = rotated.map(|s| s[127]);
        let [w, y, z, x] = initial;
        for (actual, wanted) in result.into_iter().zip([w, x, z, -y]) {
            peak_error = peak_error.max((actual - wanted).abs());
        }
        println!("az={az} before {initial:.4?} +90 yaw {result:.4?}");
    }
    assert!(peak_error < 1e-5);
    println!("max yaw error={peak_error:.9}");
}

fn limit() {
    for tp in [false, true] {
        let mut l = limiter::Limiter::with_options(48000.0, [-1.0, 60.0, 0.0, 0.0, 1.0], 2.0, tp);
        let a = std::f32::consts::FRAC_1_SQRT_2;
        let mut peak = 0.0_f32;
        for i in 0..48000 {
            let x = if i % 4 < 2 { a } else { -a };
            let output = l.process_sample([x, x]);
            if i >= 36000 {
                peak = peak.max(output[0].abs());
            }
        }
        println!(
            "limiter tp={tp} latency={} sample_peak={peak:.7} inferred steady Fs/4 sine peak dB={:.5}",
            l.latency_samples(),
            20.0 * (peak / a).log10()
        );
    }
}

fn main() {
    field();
    limit();
    for chunk in [128, 4096] {
        for f in [255, 256, 16383, 65535, 65536] {
            reflection(f, chunk);
        }
    }
}
