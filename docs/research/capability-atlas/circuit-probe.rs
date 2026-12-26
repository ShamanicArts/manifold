//! Standalone native pack diagnostics. Build from the temporary project in circuits.md.
//! All file access, printing, allocation and analysis here are test harness work.
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind,
};
use manifold_pack_fx::pack::{analog_filter_factory, distortion_factory, wave_shaper_factory};
use std::f64::consts::TAU;

const SR: f32 = 48000.0;
const BLOCK: usize = 128;
const N: usize = 8192;
const BIN: usize = 1195;

fn prepare(f: impl CustomNodeFactory, factor: usize, values: &[(u32, f32)]) -> Box<dyn CustomNode> {
    let config = CustomNodeConfig::new().with("oversample", factor as f64);
    let mut p = f.prepare(&config, SR, BLOCK).unwrap();
    for &(id, v) in values {
        assert!(p.set_parameter(id, v));
    }
    p.reset();
    p
}

fn run(p: &mut dyn CustomNode, input: &[f32], fm: Option<&[f32]>) -> Vec<f32> {
    let mut left = vec![0.; input.len()];
    let mut right = vec![0.; BLOCK];
    let signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    for (k, out) in left.chunks_mut(BLOCK).enumerate() {
        let range = (k * BLOCK)..(k * BLOCK + out.len());
        let mut ports = [&[] as &[f32]; MAX_CUSTOM_PORTS];
        ports[0] = &input[range.clone()];
        if let Some(fm) = fm {
            ports[1] = &fm[range];
        }
        let n = out.len();
        let mut ctx = CustomProcessCtx::new(
            n,
            SR,
            BLOCK,
            if fm.is_some() { 2 } else { 1 },
            signals,
            ports,
            ports,
            1,
            signals,
            out,
            &mut right[..n],
            &mut [],
        );
        p.process(&mut ctx);
    }
    assert!(left.iter().all(|x| x.is_finite()));
    left
}

fn max_abs(x: &[f32]) -> f32 {
    x.iter().map(|v| v.abs()).fold(0.0, f32::max)
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

fn pulse() {
    let mut x = [0.0; BLOCK];
    x[0] = 0.25;
    for factor in [1, 2, 4, 8] {
        for mix in [0.0, 0.0001] {
            let mut p = prepare(analog_filter_factory(), factor, &[(7, mix)]);
            let y = run(&mut *p, &x, None);
            let peak = y
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap()
                .0;
            println!(
                "filter OS={factor} mix={mix} latency={} peak_frame={peak} peak={:.6}",
                p.latency_samples(),
                y[peak]
            );
        }
    }
    for v in [0.25, 0.95, 1.0] {
        let mut p = prepare(distortion_factory(), 1, &[(1, 0.), (2, 1.)]);
        x[0] = v;
        println!(
            "distortion 1x mix=0 x={v} y={:.6}",
            run(&mut *p, &x, None)[0]
        );
    }
}

fn state() {
    for next in [0, 1, 2, 3] {
        let mut p = prepare(analog_filter_factory(), 1, &[(1, 1000.), (2, 0.), (4, 0.)]);
        let _ = run(&mut *p, &[0.5; 2048], None);
        assert!(p.set_parameter(0, next as f32));
        let silence = run(&mut *p, &[0.; 48000], None);
        assert!(p.set_parameter(0, 0.));
        let after = run(&mut *p, &[0.; BLOCK], None);
        println!(
            "ladder->{next}->ladder quiet_end={:.7} resumed_peak={:.7}",
            max_abs(&silence[48000 - BLOCK..]),
            max_abs(&after)
        );
    }
    for mode in 0..4 {
        for res in [0.8, 1.05] {
            let mut p = prepare(
                analog_filter_factory(),
                1,
                &[(0, mode as f32), (1, 1000.), (2, res)],
            );
            let mut x = vec![0.; SR as usize];
            x[0] = 0.1;
            let y = run(&mut *p, &x, None);
            println!(
                "mode={mode} r={res} tail={:?} rms_0.75_to_1s={:.8}",
                p.tail_samples(),
                rms(&y[36000..])
            );
        }
    }
}

fn sine(length: usize, bin: usize, amp: f32) -> Vec<f32> {
    (0..length)
        .map(|i| amp * (TAU * bin as f64 * i as f64 / N as f64).sin() as f32)
        .collect()
}
fn mag(x: &[f32], bin: usize) -> f64 {
    let (mut a, mut b) = (0., 0.);
    for (i, &v) in x.iter().enumerate() {
        let (s, c) = (TAU * bin as f64 * i as f64 / N as f64).sin_cos();
        a += s * f64::from(v);
        b += c * f64::from(v);
    }
    2. * a.hypot(b) / x.len() as f64
}

fn alias() {
    let x = sine(2 * N, BIN, 0.8);
    println!("hard clip tone {:.4} Hz", SR as f64 * BIN as f64 / N as f64);
    for factor in [1, 2, 4, 8] {
        let mut p = prepare(
            wave_shaper_factory(),
            factor,
            &[(0, 3.), (1, 18.), (2, 0.), (6, 1.)],
        );
        let y = run(&mut *p, &x, None);
        let m = |h: usize| mag(&y[N..], (h * BIN) % N);
        let db = |h| 20. * (m(h) / m(1)).log10();
        println!(
            "clip OS={factor} fund={:.6} H3={:.3} folded5={:.3} folded7={:.3} folded11={:.3} folded13={:.3} folded25={:.3} dBc",
            m(1),
            db(3),
            db(5),
            db(7),
            db(11),
            db(13),
            db(25)
        );
    }
}

fn main() {
    pulse();
    state();
    alias();
    graph_checks();
    fm_timing();
    solver_comparison();
    stress();
}

use manifold_core::graph::{Connection, ExecutionPlan, GraphDescription, NodeKind, NodeSpec};
use manifold_node::NodeRegistry;
use std::sync::Arc;

fn graph(factor: usize, resonance: f32, mix: f32) -> ExecutionPlan {
    let mut registry = NodeRegistry::new();
    manifold_pack_fx::register_all(&mut registry).unwrap();
    let filter = NodeKind::Custom {
        spec: Arc::new(analog_filter_factory().spec().clone()),
        config: CustomNodeConfig::new().with("oversample", factor as f64),
    };
    let g = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: filter,
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 1,
                to: 2,
                input_port: 0,
                output_port: 0,
            },
            Connection {
                from: 2,
                to: 3,
                input_port: 0,
                output_port: 0,
            },
        ],
    };
    let mut p = g
        .compile_with_registry(SR, BLOCK, false, None, &registry)
        .unwrap();
    for (id, v) in [(1, 1000.), (2, resonance), (7, mix)] {
        assert!(p.set_parameter(2, id, v));
    }
    p.reset_processing();
    p
}

fn play(p: &mut ExecutionPlan, x: &[f32]) -> Vec<f32> {
    let mut left = vec![0.; x.len()];
    let mut right = vec![0.; BLOCK];
    for (input, out) in x.chunks(BLOCK).zip(left.chunks_mut(BLOCK)) {
        p.process([input, input], [out, &mut right[..input.len()]]);
    }
    assert!(left.iter().all(|v| v.is_finite()));
    left
}

fn graph_checks() {
    let mut x = vec![0.; 48000];
    x[0] = 0.1;
    for factor in [1, 2, 4, 8] {
        for mix in [0., 0.0001] {
            let mut p = graph(factor, 0.35, mix);
            let y = play(&mut p, &x[..BLOCK]);
            let k = y
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap()
                .0;
            println!(
                "graph OS={factor} mix={mix} latency={} peak_frame={k}",
                p.latency_samples()
            );
        }
    }
    let mut p = graph(1, 1.05, 1.);
    let y = play(&mut p, &x);
    println!(
        "graph ladder r=1.05 tail={:?} rms_0.75_to_1s={:.8}",
        p.tail_samples(),
        rms(&y[36000..])
    );
    for quiet in [12032, 48000] {
        let mut p = graph(1, 0., 1.);
        let _ = play(&mut p, &[0.5; 2048]);
        assert!(p.set_parameter(2, 0, 3.));
        let _ = play(&mut p, &vec![0.; quiet]);
        assert!(p.set_parameter(2, 0, 0.));
        let y = play(&mut p, &[0.; BLOCK]);
        println!(
            "graph ladder->SEM->ladder quiet={quiet} resumed_peak={:.7}",
            max_abs(&y)
        );
    }
}

// Peak change caused by a 1-frame CV pulse relative to a synchronous input impulse.
fn fm_timing() {
    for factor in [1, 2, 4, 8] {
        let mut p = prepare(
            analog_filter_factory(),
            factor,
            &[(1, 1000.), (2, 0.), (4, 0.), (6, 1.)],
        );
        let mut x = [0.; BLOCK];
        x[16] = 0.1;
        let mut fm = [0.; BLOCK];
        let baseline = run(&mut *p, &x, Some(&fm));
        let mut d = vec![];
        for offset in 0..=40 {
            p.reset();
            fm[16 + offset] = 1.;
            let y = run(&mut *p, &x, Some(&fm));
            fm[16 + offset] = 0.;
            d.push(
                y.iter()
                    .zip(&baseline)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0., f32::max),
            );
        }
        let k = d
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        println!(
            "filter FM OS={factor} synchronous_delta={:.9} max_offset={k} max_delta={:.7}",
            d[0], d[k]
        );
    }
}

// Independent thought experiment. No Manifold node is represented by this solver.
// One shunt capacitor and identical opposed ideal exponential diodes.
// Backward Euler applied to a source resistor and the capacitor current.
fn solver_comparison() {
    let g = 1.0 / 4700.0;
    let gc = 4.7e-9 * f64::from(SR);
    let vt = 0.045;
    let scale = 4.0e-9;
    let d = g + gc;
    let residual = |v: f64, q: f64| d * v + scale * (v / vt).sinh() - q;
    let derivative = |v: f64| d + scale / vt * (v / vt).cosh();
    for harmonic in [31, 1195] {
        let source = sine(N, harmonic, 4.0);
        for tight in [false, true] {
            let mut old = 0.0;
            let mut errors = [0.0_f64; 4];
            let mut misses = [0_usize; 4];
            for &x in &source {
                let q = g * f64::from(x) + gc * old;
                let limit = q / d;
                let (lo, hi) = (limit.min(0.0), limit.max(0.0));
                let (mut a, mut b) = (lo, hi);
                for _ in 0..56 {
                    let m = 0.5 * (a + b);
                    if residual(m, q) > 0. {
                        b = m;
                    } else {
                        a = m;
                    }
                }
                let exact = 0.5 * (a + b);
                let bound = vt * (q / scale).asinh();
                let (lo, hi) = if tight {
                    (lo.max(bound.min(0.0)), hi.min(bound.max(0.0)))
                } else {
                    (lo, hi)
                };
                for (j, budget) in [1, 4, 8, 16].into_iter().enumerate() {
                    let (mut a, mut b) = (lo, hi);
                    let mut v = if tight {
                        if q > 0. { b } else { a }
                    } else {
                        old.clamp(a, b)
                    };
                    for _ in 0..budget {
                        let r = residual(v, q);
                        if r.abs() < 1e-14 {
                            break;
                        }
                        if r > 0. {
                            b = v;
                        } else {
                            a = v;
                        }
                        let next = v - r / derivative(v);
                        v = if next > a && next < b {
                            next
                        } else {
                            0.5 * (a + b)
                        };
                    }
                    let e = (v - exact).abs();
                    errors[j] = errors[j].max(e);
                    misses[j] += usize::from(e > 1e-5);
                }
                old = exact; // Each solve sees the same oracle state, isolating local error.
            }
            println!(
                "RC oracle bin={harmonic} tight={tight} max_error_V={errors:?} above_10uV={misses:?}"
            );
        }
    }
}

fn stress() {
    let x = sine(N, BIN, 0.8);
    let fm = sine(N, 891, 1.);
    for mode in 0..4 {
        let mut peak = 0.0_f32;
        let mut worst = (0., 0.);
        for cutoff in [200., 3000., 10000., 20000.] {
            for depth in [0., 1.] {
                let mut p = prepare(
                    analog_filter_factory(),
                    1,
                    &[
                        (0, mode as f32),
                        (1, cutoff),
                        (2, 1.05),
                        (3, 24.),
                        (6, depth),
                    ],
                );
                let y = run(&mut *p, &x, Some(&fm));
                let a = max_abs(&y);
                if a > peak {
                    peak = a;
                    worst = (cutoff, depth);
                }
            }
        }
        println!("1x stress mode={mode} peak={peak:.6} fc/depth={worst:?}");
    }
}
