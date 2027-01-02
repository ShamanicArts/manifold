#!/bin/sh
# Invoke from a Manifold checkout with the requested revision available.
# Usage: sh bowed-sweep.sh REVISION [sweep|hann] > results.txt
# Both tests render synthetic calibration events into memory only.
set -eu
revision=$(git rev-parse --verify "${1:-HEAD}^{commit}")
mode=${2:-sweep}
case "$mode" in sweep|hann) ;; *) echo "Use sweep or hann" >&2; exit 2;; esac
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
target=${CARGO_TARGET_DIR:-"$work/target"}
cargo build -p manifold-node --locked --target-dir "$target"
git show "$revision:crates/manifold-pack-synth/src/bowed_string.rs" >"$work/bowed_string.rs"
cat >"$work/probe.rs" <<'RUST'
#[path = "bowed_string.rs"]
mod bowed;
use manifold_node::EventKind;
use std::f64::consts::TAU;
fn corr(x: &[f32], t: f64) -> (f64, f64) {
    let min = (0.88 * t).floor() as usize;
    let max = (1.12 * t).ceil() as usize;
    let f = |lag: usize| {
        let (mut ab, mut aa, mut bb) = (0., 0., 0.);
        for i in (0..x.len() - max).step_by(x.len() / 12000) {
            let a = f64::from(x[i]);
            let b = f64::from(x[i + lag]);
            aa += a * a;
            bb += b * b;
            ab += a * b;
        }
        ab / (aa * bb).sqrt()
    };
    let mut best = (min, -2.);
    let step = (t / 240.).ceil() as usize;
    for lag in (min..=max).step_by(step) {
        let y = f(lag);
        if y > best.1 {
            best = (lag, y);
        }
    }
    for lag in (best.0 - step)..=(best.0 + step) {
        let y = f(lag);
        if y > best.1 {
            best = (lag, y);
        }
    }
    let l = f(best.0 - 1);
    let r = f(best.0 + 1);
    let lag = best.0 as f64 + 0.5 * (l - r) / (l + r - 2. * best.1);
    (lag, best.1)
}
fn sweep() {
    println!(
        "rate note velocity speed force position brightness body target measured cents corr rms peak"
    );
    for sr in [44100, 48000, 96000, 192000] {
        for (velocity, speed, force, position, brightness, body) in [
            (110, 0.55, 3.2, 0.14, 0.65, 0.0),  // atlas fixture
            (120, 0.75, 3.2, 0.14, 0.65, 0.55), // original unit test
            (64, 0.55, 3.2, 0.14, 0.65, 0.55),  // soft MIDI
            (127, 0.55, 3.2, 0.14, 0.65, 0.55), // fortissimo MIDI
            (100, 0.43, 3.7, 0.21, 0.45, 0.25), // softer, more damping
            (100, 0.71, 2.8, 0.09, 0.85, 0.6),  // faster near bridge
        ] {
            for note in [24u8, 27, 32, 36, 40, 43, 48, 55, 60, 69, 81, 93] {
                let mut s = bowed::BowedString::new(sr as f32);
                for (id, val) in [
                    (7, 0.0),
                    (5, body),
                    (2, speed),
                    (1, force),
                    (3, position),
                    (4, brightness),
                ] {
                    assert!(s.set_parameter(id, val));
                }
                s.send_event(EventKind::NoteOn {
                    channel: 0,
                    note,
                    velocity,
                });
                let target = s.target_parameter(0).unwrap() as f64;
                let mut l = vec![0.0; sr + sr / 2];
                let mut r = l.clone();
                s.process_planar([&mut l, &mut r]);
                assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()));
                let x = &l[sr / 2..];
                let (lag, q) = corr(x, sr as f64 / target);
                let measured = sr as f64 / lag;
                let cents = 1200. * (measured / target).log2();
                let rms = (x.iter().map(|&a| f64::from(a).powi(2)).sum::<f64>() / sr as f64).sqrt();
                let peak = x.iter().map(|y| y.abs()).fold(0.0f32, f32::max);
                println!(
                    "{sr} {note} {velocity} {speed} {force} {position} {brightness} {body} {target:.5} {measured:.5} {cents:.4} {q:.6} {rms:.6} {peak:.6}"
                );
            }
        }
    }
}

fn hann(x: &[f32], target: f64) -> f64 {
    let sr = x.len() as f64;
    let samples: Vec<_> = x
        .iter()
        .enumerate()
        .step_by(x.len() / 24000)
        .map(|(n, y)| {
            let phase = TAU * n as f64 / sr;
            (phase, (1. - phase.cos()) * f64::from(*y))
        })
        .collect();
    let energy = |hz: f64| {
        let (mut re, mut im) = (0., 0.);
        for (phase, y) in &samples {
            let (s, c) = (phase * hz).sin_cos();
            re += c * y;
            im += s * y;
        }
        re * re + im * im
    };
    let mut best = (target, 0.);
    for n in -12..=12 {
        let hz = target * (1. + n as f64 * 0.01);
        let y = energy(hz);
        if y > best.1 {
            best = (hz, y);
        }
    }
    let (mut lo, mut hi) = (best.0 - target * 0.01, best.0 + target * 0.01);
    for _ in 0..21 {
        let a = (lo * 2. + hi) / 3.;
        let b = (lo + hi * 2.) / 3.;
        if energy(a) > energy(b) {
            hi = b
        } else {
            lo = a
        }
    }
    (lo + hi) * 0.5
}
fn narrowband() {
    for sr in [44100, 48000, 96000, 192000] {
        for note in [24u8, 27, 32, 36, 48] {
            let mut s = bowed::BowedString::new(sr as f32);
            assert!(s.set_parameter(bowed::PARAM_VIBRATO_DEPTH, 0.0));
            assert!(s.set_parameter(bowed::PARAM_BODY_RESONANCE, 0.0));
            s.send_event(EventKind::NoteOn {
                channel: 0,
                note,
                velocity: 110,
            });
            let target = s.target_parameter(0).unwrap() as f64;
            let mut l = vec![0.0; sr * 3];
            let mut r = l.clone();
            s.process_planar([&mut l, &mut r]);
            assert!(l.iter().chain(r.iter()).all(|x| x.is_finite()));
            for i in [1, 2] {
                let x = &l[sr * i..sr * (i + 1)];
                let (lag, q) = corr(x, sr as f64 / target);
                let ac = sr as f64 / lag;
                let dft = hann(x, target);
                let cents = 1200. * (dft / target).log2();
                println!("{sr} {note} {target:.4} {i} {dft:.5} {ac:.5} {q:.5} {cents:+.2}");
            }
        }
    }
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("sweep") => sweep(),
        Some("hann") => narrowband(),
        _ => panic!("expected sweep or hann"),
    }
}
RUST
rustc --edition 2024 -A dead_code -C opt-level=2 "$work/probe.rs" \
  --extern manifold_node="$target/debug/libmanifold_node.rlib" \
  -L dependency="$target/debug/deps" -o "$work/probe"
"$work/probe" "$mode"
