use manifold_pack_fx::convolver::*;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::Instant,
};
struct Counter;
static BYTES: AtomicUsize = AtomicUsize::new(0);
static EVENTS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            BYTES.fetch_add(l.size(), Relaxed);
            EVENTS.fetch_add(1, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        BYTES.fetch_sub(l.size(), Relaxed);
        EVENTS.fetch_add(1, Relaxed);
        unsafe { System.dealloc(p, l) };
    }
}
#[global_allocator]
static ALLOCATOR: Counter = Counter;
const RATE: usize = 96000;
const BLOCK: usize = 128;
const MEASURE: usize = 1024;
fn prepared(ir: &[f32], four: bool) -> Convolver {
    let mut c = Convolver::new(RATE as f32);
    if four {
        assert!(c.load_true_stereo_interleaved(ir));
    } else {
        assert!(c.load_stereo_interleaved(ir));
    }
    c.set_parameter(PARAM_MIX, 1.);
    c.set_parameter(PARAM_HIGH_CUT_HZ, 16000.);
    c.reset();
    c
}

fn render(c: &mut Convolver, n: usize) -> f32 {
    let l = [0.24; 512];
    let r = [-0.17; 512];
    let mut ol = [0.; 512];
    let mut or = [0.; 512];
    c.process_planar([&l[..n], &r[..n]], [&mut ol[..n], &mut or[..n]]);
    std::hint::black_box(ol[n - 1] + or[n - 1])
}

fn report(name: &str, mut times: Vec<u128>, checksum: f32) {
    times.sort_unstable();
    let n = times.len();
    let q = |k: usize| times[(n * k).div_ceil(100) - 1] as f64 * 0.001;
    println!(
        "{name}, n={n}, microseconds p50={:.3} p95={:.3} p99={:.3} max={:.3} above_128_frame_budget={} checksum={:.7}",
        q(50),
        q(95),
        q(99),
        q(100),
        times
            .iter()
            .filter(|&&x| x * RATE as u128 > BLOCK as u128 * 1_000_000_000)
            .count(),
        checksum
    );
}

fn pair(ir: &[f32], offset: bool) {
    let before = BYTES.load(Relaxed);
    let mut a = prepared(ir, true);
    let mut b = prepared(ir, true);
    let bytes = BYTES.load(Relaxed) - before;
    let mut checksum = 0.;
    let mut times = Vec::with_capacity(MEASURE);
    let mut even = Vec::with_capacity(MEASURE / 2);
    let mut odd = Vec::with_capacity(MEASURE / 2);
    let start_events = EVENTS.load(Relaxed);
    if offset {
        render(&mut b, BLOCK);
    }
    for i in 0..(64 + MEASURE) {
        let t = Instant::now();
        checksum += render(&mut a, BLOCK) + render(&mut b, BLOCK);
        let dt = t.elapsed().as_nanos();
        if i >= 64 {
            times.push(dt);
            if i % 2 == 0 {
                even.push(dt);
            } else {
                odd.push(dt);
            }
        }
    }
    let events = EVENTS.load(Relaxed) - start_events;
    assert_eq!(events, 0);
    println!(
        "two maximum true stereo nodes, stagger={offset}, additional live heap bytes={bytes}, allocation or free events in audio={events}"
    );
    report("pair", times, checksum);
    report("even", even, checksum);
    report("odd", odd, checksum);
}

fn change(ir: &[f32]) {
    let mut c = prepared(ir, true);
    let mut spike = Vec::with_capacity(128);
    let mut normal = Vec::with_capacity(128);
    let mut sum = 0.;
    let events = EVENTS.load(Relaxed);
    for _ in 0..128 {
        c.set_parameter(PARAM_PRESET, 4.);
        render(&mut c, 512);
        render(&mut c, 16);
        c.set_parameter(PARAM_PRESET, 0.);
        render(&mut c, 112);
        let t = Instant::now();
        sum += render(&mut c, BLOCK);
        spike.push(t.elapsed().as_nanos());
        render(&mut c, BLOCK);
        let t = Instant::now();
        sum += render(&mut c, BLOCK);
        normal.push(t.elapsed().as_nanos());
    }
    assert_eq!(EVENTS.load(Relaxed), events);
    report("active swap on FFT boundary", spike, sum);
    report("steady FFT boundary", normal, sum);
}

fn drain() {
    const N: usize = 5200;
    const SWAP: usize = 1000;
    const FADE: usize = 240;
    const TAIL: usize = 3073;
    let mut a = vec![0.; 2 * (TAIL + 1)];
    a[0] = 0.5;
    a[TAIL * 2] = 0.4;
    let mut b = vec![0.; 2 * 514];
    b[0] = -0.25;
    b[2 * 513] = 0.23;
    let mut old = prepared(&a, false);
    let mut new = prepared(&b, false);
    let mut hard = prepared(&a, false);
    let mut src = [0.; N];
    src[SWAP - 1] = 0.5;
    src[SWAP + 80] = 0.2;
    src[SWAP + FADE] = 0.3;
    let mut in_a = [0.; N];
    let mut in_b = [0.; N];
    let mut oracle = [0.; N];
    for i in 0..N {
        let w = (i.saturating_sub(SWAP) as f32 / FADE as f32).min(1.);
        in_a[i] = src[i] * (1. - w);
        in_b[i] = src[i] * w;
        for (latency, level) in [
            (0, 0.5 * in_a[i] - 0.25 * in_b[i]),
            (TAIL, 0.4 * in_a[i]),
            (513, 0.23 * in_b[i]),
        ] {
            if i + latency < N {
                oracle[i + latency] += level;
            }
        }
    }
    let alpha = 1. - (-2. * std::f32::consts::PI * 16000. / RATE as f32).exp();
    let mut state = 0.;
    for v in &mut oracle {
        state += (*v - state) * alpha;
        *v = state;
    }
    let mut out_a = [0.; N];
    let mut out_b = [0.; N];
    let mut out_hard = [0.; N];
    let mut right = [0.; N];
    let events = EVENTS.load(Relaxed);
    for i in (0..N).step_by(37) {
        let j = (i + 37).min(N);
        old.process_planar(
            [&in_a[i..j], &[0.; 37][..j - i]],
            [&mut out_a[i..j], &mut right[i..j]],
        );
        new.process_planar(
            [&in_b[i..j], &[0.; 37][..j - i]],
            [&mut out_b[i..j], &mut right[i..j]],
        );
    }
    assert_eq!(EVENTS.load(Relaxed), events);
    hard.process_planar(
        [&src[..SWAP], &[0.; SWAP]],
        [&mut out_hard[..SWAP], &mut right[..SWAP]],
    );
    // A resource replacement is offline. The call is never timed as a callback.
    assert!(hard.load_stereo_interleaved(&b));
    hard.process_planar(
        [&src[SWAP..], &[0.; N - SWAP]],
        [&mut out_hard[SWAP..], &mut right[SWAP..]],
    );
    let error = (0..N)
        .map(|i| (out_a[i] + out_b[i] - oracle[i]).abs())
        .fold(0f32, f32::max);
    let echo = SWAP - 1 + TAIL;
    println!(
        "old echo frame {echo}, oracle={:.8}, drained={:.8}, hard replacement={:.8}, maximum overlap error={error:.9}",
        oracle[echo],
        out_a[echo] + out_b[echo],
        out_hard[echo]
    );
    assert!(error < 1e-6 && oracle[echo] > 0.1 && out_hard[echo].abs() < 1e-6);
}

fn main() {
    let ir: Vec<_> = (0..4 * MAX_IR_FRAMES)
        .map(|i| (i as f32 * 0.31).sin() * 0.001)
        .collect();
    println!("rate={RATE}, callback={BLOCK}, maximum actual IR frames={MAX_IR_FRAMES}");
    let reverse = std::env::args().any(|a| a == "--reverse");
    pair(&ir, reverse);
    pair(&ir, !reverse);
    change(&ir);
    drain();
}
