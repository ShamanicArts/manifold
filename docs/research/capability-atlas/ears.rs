// Direct FOA impulse geometry and scalar interaural measurements.
#![allow(dead_code)]
#[path = "../../../crates/manifold-pack-spatial/src/foa_binaural.rs"]
mod foa_binaural;
#[path = "../../../crates/manifold-pack-spatial/src/foa_encoder.rs"]
mod foa_encoder;
use foa_encoder::*;
fn encode(sr: f32, az: f32, el: f32, distance: f32, doppler: f32) -> [Vec<f32>; 4] {
    let mut enc = FoaEncoder::new(sr);
    for (id, val) in [
        (PARAM_AZIMUTH, az),
        (PARAM_ELEVATION, el),
        (PARAM_AIR_ABSORPTION, 0.),
        (PARAM_DISTANCE, distance),
        (PARAM_DOPPLER, doppler),
        (PARAM_ROLLOFF, 1.),
        (PARAM_SPREAD, 0.),
    ] {
        assert!(enc.set_parameter(id, val));
    }
    enc.reset();
    let mut x = vec![0.; (sr * 0.2) as usize];
    x[0] = 0.01;
    let mut foa = std::array::from_fn(|_| vec![0.; x.len()]);
    let [w, y, z, a] = &mut foa;
    enc.process_planar([&x, &x], [w, y, z, a]);
    foa
}
fn peak(s: &[f32]) -> usize {
    s.iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap()
        .0
}
fn energy(s: &[f32]) -> f64 {
    s.iter().map(|x| f64::from(*x).powi(2)).sum()
}
fn main() {
    front_back(48000.);
    front_back(96000.);
    for sr in [48000., 96000.] {
        for d in [0.25, 1., 10., 50., 80.] {
            let [w, ..] = encode(sr, 0., 0., d, 1.);
            println!(
                "rate {sr} distance {d} W peak {} sum/input {:.6}",
                peak(&w),
                w.iter().sum::<f32>() / 0.01
            );
        }
        for (az, el) in [
            (-90., 0.),
            (-45., 0.),
            (0., 0.),
            (45., 0.),
            (90., 0.),
            (180., 0.),
            (0., 90.),
            (0., -90.),
        ] {
            let [w, y, z, x] = encode(sr, az, el, 1., 0.);
            let mut ears = foa_binaural::FoaBinaural::new(sr);
            ears.reset();
            let mut l = vec![0.; w.len()];
            let mut r = l.clone();
            ears.process_planar([&w, &y, &z, &x], [&mut l, &mut r]);
            let (el2, er2) = (energy(&l), energy(&r));
            assert!(el2 > 0. && er2 > 0. && el2.is_finite() && er2.is_finite());
            println!(
                "az={az} el={el} peaks={},{} ILD L/R={:.4}dB energy/input={:.5}",
                peak(&l),
                peak(&r),
                10. * (el2 / er2).log10(),
                (el2 + er2) / 0.0001
            );
        }
    }
}

fn front_back(rate: f32) {
    let render = |az, el| {
        let [w, y, z, x] = encode(rate, az, el, 1., 0.);
        let mut ears = foa_binaural::FoaBinaural::new(rate);
        ears.reset();
        let mut l = vec![0.; w.len()];
        let mut r = l.clone();
        ears.process_planar([&w, &y, &z, &x], [&mut l, &mut r]);
        l.extend(r);
        l
    };
    for ((az, el), (b, c)) in [
        ((0., 0.), (180., 0.)),
        ((45., 0.), (135., 0.)),
        ((0., 90.), (0., -90.)),
        ((90., 0.), (-90., 0.)),
    ] {
        let a = render(az, el);
        let t = render(b, c);
        let residual: Vec<_> = a.iter().zip(t).map(|(x, y)| *x - y).collect();
        println!(
            "{rate} pair {az}/{el} vs {b}/{c}: {:.3} dB diff rel. first",
            10. * (energy(&residual) / energy(&a)).log10()
        );
    }
}
