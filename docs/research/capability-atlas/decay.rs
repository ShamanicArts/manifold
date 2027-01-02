// Time-domain checks. Standalone from repository root, no external crates.
#![allow(dead_code)]
extern crate self as manifold_node;
#[path = "../../../crates/manifold-pack-fx/src/compressor.rs"]
mod compressor;
#[path = "../../../crates/manifold-pack-fx/src/convolver.rs"]
mod convolver;
#[path = "../../../crates/manifold-node/src/dsp_math.rs"]
mod dsp_math;
#[path = "../../../crates/manifold-pack-fx/src/fdn_tank.rs"]
mod fdn_tank;
#[path = "../../../crates/manifold-pack-fx/src/ring.rs"]
mod ring;
#[path = "../../../crates/manifold-node/src/simd.rs"]
mod simd;
#[path = "../../../crates/manifold-pack-fx/src/tail.rs"]
mod tail;
#[path = "../../../crates/manifold-pack-fx/src/tank.rs"]
mod tank;

fn compressor_ms(rate: usize, ms: f32) {
    let mut p = compressor::defaults();
    p[2] = 0.01;
    p[3] = ms;
    let mut c = compressor::Compressor::new(rate as f32, p);
    let mut a = [0.; 256];
    let mut b = a;
    c.process_planar([&[1.; 256]; 2], [&mut a, &mut b]);
    let initial = c.gain_reduction_db();
    let mut n = 0;
    while c.gain_reduction_db().abs() > initial.abs() / std::f32::consts::E && n < rate * 6 {
        c.process_planar([&[0.01]; 2], [&mut a[..1], &mut b[..1]]);
        n += 1;
    }
    println!(
        "rate={rate} release={ms} initial={initial:.4} dB tau={:.3}ms",
        n as f64 * 1000. / rate as f64
    );
}

fn tank_decay(topology: usize, size: f32, diffuse: f32, block: usize) {
    let rate = 48000;
    let mut p = fdn_tank::DEFAULTS;
    p[0] = topology as f32;
    p[1] = 2.;
    p[2] = size;
    p[4] = 1.;
    p[6] = 1.;
    p[8] = 0.;
    p[12] = 1.;
    p[14] = diffuse;
    p[15] = 0.;
    let mut node = fdn_tank::FdnTank::new(rate as f32, p);
    let mut input = vec![0.; rate * 6];
    input[0] = 0.01;
    let mut l = vec![0.; input.len()];
    let mut r = l.clone();
    for ((x, a), b) in input
        .chunks(block)
        .zip(l.chunks_mut(block))
        .zip(r.chunks_mut(block))
    {
        node.process_planar([x, x], None, [a, b], None);
    }
    // Backwards integrated stereo energy. Fit the -5 to -35 dB portion.
    let mut energy = 0.;
    let mut sum: Vec<_> = l
        .iter()
        .zip(&r)
        .rev()
        .map(|(&a, &b)| {
            energy += f64::from(a).powi(2) + f64::from(b).powi(2);
            energy
        })
        .collect();
    sum.reverse();
    assert!(energy > 0. && energy.is_finite());
    let (mut n, mut sx, mut sy, mut sxx, mut sxy) = (0., 0., 0., 0., 0.);
    for (i, &e) in sum.iter().enumerate() {
        let y = 10. * (e / energy).log10();
        if (-35. ..=-5.).contains(&y) {
            let x = i as f64 / rate as f64;
            n += 1.;
            sx += x;
            sy += y;
            sxx += x * x;
            sxy += x * y;
        }
    }
    let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx);
    println!(
        "topology={topology} size={size} diffuse={diffuse} block={block} fitted_T60={:.4}s",
        -60. / slope
    );
}

fn matrix(tap: usize, channel: usize) {
    let mut node = convolver::Convolver::new(48000.);
    let mut ir = vec![0.; (tap + 1) * 4];
    ir[tap * 4..].copy_from_slice(&[0.1, 0.2, 0.3, 0.4]);
    assert!(node.load_true_stereo_interleaved(&ir));
    assert!(node.set_parameter(convolver::PARAM_MIX, 1.));
    node.reset();
    let mut input = [[0.; 1024]; 2];
    input[channel][0] = 1.;
    let mut l = [0.; 1024];
    let mut r = l;
    node.process_planar([&input[0], &input[1]], [&mut l, &mut r]);
    println!(
        "IR tap {tap} input {channel} L {:.6} R {:.6} ratio {:.5}",
        l[tap],
        r[tap],
        r[tap] / l[tap]
    );
}
#[path = "../../../crates/manifold-pack-fx/src/noise_gate.rs"]
mod noise_gate;
fn gate_ms(rate: usize, ms: f32) {
    let mut g = noise_gate::NoiseGate::new(rate as f32);
    for (id, v) in [(1, 0.1), (2, 0.), (3, ms), (6, 1.)] {
        assert!(g.set_parameter(id, v));
    }
    let mut a = [0.; 1024];
    let mut b = a;
    g.process_planar([&[1.; 1024]; 2], Some([&[1.; 1024]; 2]), [&mut a, &mut b]);
    let at = 0.001 + (a[1023] - 0.001) / std::f32::consts::E;
    a[0] = a[1023];
    let mut n = 0;
    while a[0] > at && n < 3 * rate {
        g.process_planar([&[1.]; 2], Some([&[0.]; 2]), [&mut a[..1], &mut b[..1]]);
        n += 1;
    }
    println!(
        "gate rate={rate} release={ms} tau={:.3}ms",
        n as f64 * 1000. / rate as f64
    );
}
fn main() {
    for rate in [48000, 96000, 192000] {
        for ms in [120., 2000.] {
            gate_ms(rate, ms);
        }
    }
    for rate in [44100, 48000, 96000, 192000] {
        for ms in [50., 100., 250., 1000., 5000.] {
            compressor_ms(rate, ms);
        }
    }
    for tap in [0, 255, 256, 513] {
        for ch in [0, 1] {
            matrix(tap, ch);
        }
    }
    for topology in 0..3 {
        for (size, diffuse, block) in [
            (1., 0., 128),
            (1., 0., 127),
            (0.25, 0., 128),
            (1., 1., 128),
            (0.25, 1., 128),
        ] {
            tank_decay(topology, size, diffuse, block);
        }
    }
}
