//! Native physical-model diagnostics. See physical.md for a temporary Cargo project.
use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
use manifold_node::{CustomNodeConfig, CustomNodeFactory, NodeRegistry};
use manifold_pack_synth::{
    membrane_drum::MembraneDrum,
    pack::plucked_string_factory,
    plucked_string::{DEFAULTS, PluckedString},
};
use std::{f64::consts::TAU, sync::Arc};

fn peak(x: &[f32]) -> f32 {
    assert!(x.iter().all(|v| v.is_finite()));
    x.iter().map(|v| v.abs()).fold(0., f32::max)
}
fn diff(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0., f32::max)
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

fn render_pluck(p: &mut PluckedString, n: usize, impulse: bool) -> Vec<f32> {
    let mut x = vec![0.; n];
    if impulse {
        x[0] = 0.001;
    }
    let mut y = vec![0.; n];
    let mut right = [0.; 128];
    for (i, o) in x.chunks(128).zip(y.chunks_mut(128)) {
        p.process_planar(Some([i, i]), None, [o, &mut right[..i.len()]]);
    }
    y
}

fn projection(x: &[f32], cycles: f64) -> f64 {
    let (mut s, mut c) = (0., 0.);
    for (n, &v) in x.iter().enumerate() {
        let (sn, cs) = (TAU * cycles * n as f64 / x.len() as f64).sin_cos();
        s += sn * f64::from(v);
        c += cs * f64::from(v);
    }
    2. * s.hypot(c) / x.len() as f64
}

fn tuning() {
    for (sr, freq) in [(48000, 440), (48000, 1000), (96000, 1000)] {
        for stiffness in [0., 0.0001, 0.0002, 0.12] {
            let mut p = PluckedString::new(sr as f32, DEFAULTS);
            for (i, v) in [(0, freq as f32), (1, 10.), (2, 1.), (4, stiffness), (6, 0.)] {
                assert!(p.set_parameter(i, v));
            }
            let y = render_pluck(&mut p, sr, true);
            let (f, a) = ((freq - 5)..=(freq + 30))
                .map(|k| (k, projection(&y, k as f64)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            assert!(a > 1e-9);
            println!(
                "pluck sr={sr} target={freq} stiffness={stiffness} strongest={f} amplitude={a:.8}"
            );
        }
    }
}

fn prior_pick(v: f32, position: f32) -> Vec<f32> {
    let mut p = PluckedString::new(48000., DEFAULTS);
    for (i, x) in [(0, 110.), (1, 0.1), (3, position)] {
        assert!(p.set_parameter(i, x));
    }
    p.pluck(v);
    let y = render_pluck(&mut p, 96000, false);
    assert!(peak(&y[95000..]) < 1e-7);
    p.pluck(0.05);
    render_pluck(&mut p, 384, false)
}

fn pick() {
    for position in [0.05, 0.5, 0.95] {
        let a = prior_pick(0.05, position);
        let b = prior_pick(1., position);
        println!(
            "pick pos={position} quiet_after_quiet={:.6} quiet_after_loud={:.6} peak_difference={:.6}",
            peak(&a),
            peak(&b),
            diff(&a, &b)
        );
    }
}

fn drum(sr: usize, decay: f32) -> MembraneDrum {
    let mut p = MembraneDrum::new(sr as f32);
    for (id, value) in [(0, 250.), (1, decay), (2, 0.), (5, 1.), (7, 0.)] {
        assert!(p.set_parameter(id, value));
    }
    p
}
fn render_drum(p: &mut MembraneDrum, n: usize, block: usize) -> Vec<f32> {
    let mut left = vec![0.; n];
    let mut right = vec![0.; n];
    for (a, b) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
        p.process_planar([a, b]);
    }
    left
}

fn decay() {
    for sr in [48000, 96000] {
        for t in [0.15, 0.45, 1., 4.] {
            let mut p = drum(sr, t);
            p.strike(1.);
            let y = render_drum(&mut p, sr / 4, 128);
            let amp = |start: usize| projection(&y[start..start + sr / 25], 10.);
            let db = 20. * (amp(sr / 20) / amp(sr * 3 / 20)).log10();
            println!("drum sr={sr} decay={t} extrapolated={:.6}", 6. / db);
        }
    }
}

fn retrigger() {
    let mut p = drum(48000, 0.45);
    assert!(p.set_parameter(9, 1.));
    let a = render_drum(&mut p, 2048, 128);
    p.reset();
    let target = p.target_parameter(9);
    assert!(p.set_parameter(9, 1.));
    let b = render_drum(&mut p, 2048, 128);
    assert!(p.set_parameter(9, 0.));
    assert!(p.set_parameter(9, 1.));
    let c = render_drum(&mut p, 2048, 128);
    println!(
        "drum before_reset={:.6} reset_trigger={target:?} high_again={:.6} new_edge={:.6} repeat_diff={:.6}",
        peak(&a),
        peak(&b),
        peak(&c),
        diff(&a, &c)
    );
    let pair = |block| {
        let mut p = drum(48000, 0.45);
        p.strike(1.);
        let x = render_drum(&mut p, 5 * 48000, block);
        p.strike(1.);
        let y = render_drum(&mut p, 2048, block);
        (x, y)
    };
    let (a, b) = pair(16);
    let (c, d) = pair(127);
    println!(
        "drum block16_vs127 first_diff={:.7} second_diff={:.7}",
        diff(&a, &c),
        diff(&b, &d)
    );
}

fn graph() {
    let mut reg = NodeRegistry::new();
    reg.register_or_match(plucked_string_factory()).unwrap();
    let g = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Custom {
                    spec: Arc::new(plucked_string_factory().spec().clone()),
                    config: CustomNodeConfig::new(),
                },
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
        .compile_with_registry(48000., 128, false, None, &reg)
        .unwrap();
    for (i, v) in [(0, 220.), (1, 2.5)] {
        assert!(p.set_parameter(2, i, v));
    }
    p.reset_processing();
    let mut x = vec![0.; 48000];
    x[0] = 0.1;
    let mut left = vec![0.; 48000];
    let mut right = vec![0.; 48000];
    for ((a, b), input) in left
        .chunks_mut(128)
        .zip(right.chunks_mut(128))
        .zip(x.chunks(128))
    {
        p.process([input, input], [a, b]);
    }
    println!(
        "graph plucked exciter tail={:?} early_peak={:.6} late_rms={:.9}",
        p.tail_samples(),
        peak(&left[..128]),
        rms(&left[36000..])
    );
}
fn main() {
    tuning();
    pick();
    decay();
    retrigger();
    graph();
    timed_notes(manifold_pack_synth::pack::bowed_string_factory());
    timed_notes(manifold_pack_synth::pack::membrane_drum_factory());
    for sr in [48000., 96000.] {
        for pos in [0.5, 0.22] {
            for speed in [0.1, 1., 3.] {
                impact(pos, speed, sr);
            }
        }
    }
}

// Independent reference experiment. Nine masses, conservative contact,
// midpoint free motion and a discrete gradient for the contact potential.
// No damping, clipping, calibration to a real instrument or audio output.
fn impact(position: f64, speed: f64, sr: f64) {
    const N: usize = 8;
    const HAMMER: f64 = 0.008;
    const MASS: f64 = 0.005;
    const K: f64 = 2e8;
    let dt = 1. / sr;
    let (mut u, mut y) = (speed, 0.);
    let (mut q, mut v) = ([0.; N], [0.; N]);
    let mut b = [0.; N];
    let mut w2 = [0.; N];
    for i in 0..N {
        b[i] = (TAU * 0.5 * (i + 1) as f64 * position).sin();
        w2[i] = (TAU * 110. * (i + 1) as f64).powi(2);
    }
    let energy0 = 0.5 * HAMMER * u * u;
    let mut peak_error = 0.0_f64;
    let mut first_contact = 0;
    let mut finished = false;
    let mut onset = false;
    let mut peak_force = 0.0_f64;
    let potential = |d: f64| K * d.max(0.).powi(3) / 3.;
    let force = |a: f64, c: f64| {
        if a >= 0. && c >= 0. {
            K * (a * a + a * c + c * c) / 3.
        } else if a <= 0. && c <= 0. {
            0.
        } else {
            (potential(c) - potential(a)) / (c - a)
        }
    };
    let mut modal = [0.; N];
    for _ in 0..(0.05 * sr) as usize {
        let mut free = [0.; N];
        let mut beta = [0.; N];
        let mut alpha = 0.5 * dt * dt / HAMMER;
        let mut a = y;
        let mut d_free = y + u * dt;
        for i in 0..N {
            let corr = 1. / (1. + 0.25 * dt * dt * w2[i]);
            free[i] = q[i] + dt * corr * (v[i] - 0.5 * dt * w2[i] * q[i]);
            beta[i] = 0.5 * dt * dt * b[i] * corr / MASS;
            alpha += b[i] * beta[i];
            a -= b[i] * q[i];
            d_free -= b[i] * free[i];
        }
        let mut lo = 0.;
        let mut hi = K * a.max(d_free).max(0.).powi(2);
        if hi > 0. {
            for _ in 0..48 {
                let mid = (lo + hi) * 0.5;
                if mid > force(a, d_free - alpha * mid) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
        }
        let f = 0.5 * (lo + hi);
        peak_force = peak_force.max(f);
        if f > 0. {
            onset = true;
            if !finished {
                first_contact += 1;
            }
        } else if onset {
            finished = true;
        }
        let new_u = u - dt * f / HAMMER;
        y += 0.5 * dt * (u + new_u);
        u = new_u;
        let mut d = y;
        for i in 0..N {
            let q_next = free[i] + beta[i] * f;
            v[i] += dt * (b[i] * f / MASS - 0.5 * w2[i] * (q[i] + q_next));
            q[i] = q_next;
            d -= b[i] * q[i];
            modal[i] = 0.5 * MASS * (v[i] * v[i] + w2[i] * q[i] * q[i]);
        }
        let total = 0.5 * HAMMER * u * u + modal.iter().sum::<f64>() + potential(d);
        assert!(total.is_finite());
        peak_error = peak_error.max((total / energy0 - 1.).abs());
    }
    assert!(onset && finished);
    println!(
        "impact sr={sr:.0} position={position:.3} speed={speed:.1} duration_ms={:.4} peak_N={peak_force:.4} transfer={:.6} mode6={:.3e} max_relative_drift={peak_error:.2e}",
        1000. * first_contact as f64 / sr,
        modal.iter().sum::<f64>() / energy0,
        modal[5] / energy0
    );
}

fn timed_notes(f: impl CustomNodeFactory) {
    use manifold_node::{EventKind, TimedEvent};
    let mut reg = NodeRegistry::new();
    let spec = Arc::new(f.spec().clone());
    reg.register_or_match(f).unwrap();
    let g = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 2,
                kind: NodeKind::Custom {
                    spec: spec.clone(),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![Connection {
            from: 2,
            to: 3,
            input_port: 0,
            output_port: 0,
        }],
    };
    let mut p = g
        .compile_with_registry(48000., 128, false, None, &reg)
        .unwrap();
    for kind in [
        EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 127,
        },
        EventKind::NoteOnId {
            channel: 0,
            note: 60,
            velocity: 1.,
            note_id: 83,
        },
    ] {
        p.reset_processing();
        let mut left = [0.; 8192];
        let mut right = [0.; 128];
        let zero = [0.; 128];
        let events = [TimedEvent {
            node: 2,
            offset: 13,
            kind,
        }];
        for (n, out) in left.chunks_mut(128).enumerate() {
            p.process_with_events(
                [&zero, &zero],
                [out, &mut right],
                if n == 0 { &events } else { &[] },
            )
            .unwrap();
        }
        println!("graph {} {kind:?} peak={:.6}", spec.type_id, peak(&left));
    }
}
