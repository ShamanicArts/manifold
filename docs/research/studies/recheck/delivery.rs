#![allow(dead_code)]
extern crate self as manifold_node;
mod dsp_math;
mod limiter;
mod simd;
mod tail;

use std::f64::consts::PI;
use std::io::{self, Write};

fn main() {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for case in std::env::args().skip(1) {
        let (shape, mode) = case.split_once('/').unwrap();
        let (makeup, clip, mix, tp) = match mode {
            "sample" => (0.0, 0.0, 1.0, false),
            "wet" | "toggle" => (0.0, 0.0, 1.0, true),
            "soft" => (0.0, 0.2, 1.0, true),
            "boost" => (3.0, 0.0, 1.0, true),
            "half" => (0.0, 0.0, 0.5, true),
            "dry" => (0.0, 0.0, 0.0, true),
            _ => panic!(),
        };
        let mut l =
            limiter::Limiter::with_options(48000.0, [-1.0, 60.0, makeup, clip, mix], 2.0, tp);
        let delay = l.latency_samples();
        assert_eq!(delay, if tp { 102 } else { 96 });
        let mut input = [0.0; 9600];
        for i in 0..input.len() {
            let x = match shape {
                "impulse" => {
                    if i == 4000 {
                        1.5
                    } else {
                        0.0
                    }
                }
                "reverse" => match i {
                    4000 => 1.5,
                    4001 => -1.5,
                    _ => 0.0,
                },
                _ => {
                    let (hz, phase) = shape.split_once('_').unwrap();
                    let t = i as f64;
                    let angle = 2.0 * PI * hz.parse::<f64>().unwrap() * t / 48000.0
                        + PI * phase.parse::<f64>().unwrap() / 16.0;
                    let edge = ((t.min(9599.0 - t) - 480.0) / 960.0).clamp(0.0, 1.0);
                    angle.sin() * (0.5 - 0.5 * (PI * edge).cos())
                }
            } as f32;
            input[i] = x;
            if mode == "toggle" && (i == 2400 || i == 5800) {
                assert!(l.set_parameter(4, if i == 2400 { 0.0 } else { 1.0 }));
            }
            let [y, r] = l.process_sample([x, 0.0]);
            assert!(y.is_finite() && r == 0.0);
            if mode == "dry" {
                assert_eq!(y, if i < delay { 0.0 } else { input[i - delay] });
            }
            out.write_all(&y.to_le_bytes()).unwrap();
        }
    }
    out.flush().unwrap();
}
