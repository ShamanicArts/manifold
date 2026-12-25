// Aggregate-only comparison for the installed MIT KEMAR normal pinna dataset.
// Bill Gardner and Keith Martin, MIT Media Laboratory, 1994.
use manifold_pack_spatial::{
    foa_binaural::FoaBinaural,
    measured::{MeasuredFoa, Measurement},
};
use std::io::{Read, stdin};
const RATE: u32 = 44100;
const N: usize = 512;
type Response = [[f32; N]; 2];

fn direction(m: Measurement) -> [f32; 4] {
    let (sa, ca) = m.azimuth_deg.to_radians().sin_cos();
    let (se, ce) = m.elevation_deg.to_radians().sin_cos();
    [1., sa * ce, se, ca * ce]
}

fn reference(m: Measurement) -> Response {
    m.ears.map(|ear| ear.try_into().unwrap())
}

fn projected(fit: &MeasuredFoa, m: Measurement) -> Response {
    let b = direction(m);
    let mut out = [[0.; N]; 2];
    for (i, tap) in fit.taps().iter().enumerate() {
        for ear in 0..2 {
            out[ear][i] = tap[ear].iter().zip(b).map(|(a, v)| a * v).sum();
        }
    }
    out
}

fn analytic(m: Measurement) -> Response {
    let input = direction(m).map(|v| {
        let mut y = [0.; N];
        y[0] = v;
        y
    });
    let mut out = [[0.; N]; 2];
    let mut d = FoaBinaural::new(RATE as f32);
    d.process_planar(
        input.each_ref().map(|e| &e[..]),
        out.each_mut().map(|e| &mut e[..]),
    );
    out
}

fn level(r: &Response) -> f64 {
    let [l, r] = r
        .each_ref()
        .map(|ear| ear.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>());
    10. * (l / r).log10()
}

fn peak_lag(r: &Response) -> f64 {
    let [l, r] = r.each_ref().map(|ear| {
        (0..N)
            .max_by(|&i, &j| ear[i].abs().total_cmp(&ear[j].abs()))
            .unwrap() as f64
    });
    r - l
}

fn smooth(x: &Response) -> Response {
    let mut out = [[0.; N]; 2];
    for ear in 0..2 {
        let mut sum = 0.;
        for i in 0..N {
            sum += f64::from(x[ear][i]);
            if i >= 24 {
                sum -= f64::from(x[ear][i - 24]);
            }
            out[ear][i] = (sum / 24.) as f32;
        }
    }
    out
}

#[derive(Default)]
struct Energy {
    error: f64,
    signal: f64,
}
impl Energy {
    fn observe(&mut self, actual: &Response, estimate: &Response) {
        for (&x, &y) in actual.iter().flatten().zip(estimate.iter().flatten()) {
            self.error += (f64::from(x) - f64::from(y)).powi(2);
            self.signal += f64::from(x).powi(2);
        }
    }
    fn db(&self) -> f64 {
        10. * (self.error / self.signal).log10()
    }
}

#[derive(Default)]
struct Stats {
    count: usize,
    full: Energy,
    low: Energy,
    ild: f64,
    lag: f64,
}
impl Stats {
    fn observe(&mut self, actual: &Response, estimate: &Response) {
        self.full.observe(actual, estimate);
        self.low.observe(&smooth(actual), &smooth(estimate));
        self.ild += (level(actual) - level(estimate)).abs();
        self.lag += (peak_lag(actual) - peak_lag(estimate)).abs();
        self.count += 1;
    }
    fn report(&self, method: &str) {
        let n = self.count as f64;
        println!(
            "{method} held out {}, normalized residual {:.3} dB, 24-sample boxcar residual {:.3} dB, mean absolute interaural level error {:.3} dB, peak-lag error {:.3} frames",
            self.count,
            self.full.db(),
            self.low.db(),
            self.ild / n,
            self.lag / n
        );
    }
}
fn main() {
    let mut raw = vec![0u8; 710 * 1027 * 4];
    stdin().read_exact(&mut raw).unwrap();
    let samples: Vec<_> = raw
        .chunks_exact(4)
        .map(|a| f32::from_le_bytes(a.try_into().unwrap()))
        .collect();
    let scan: Vec<_> = samples
        .chunks_exact(1027)
        .map(|a| Measurement {
            azimuth_deg: a[0],
            elevation_deg: a[1],
            distance_m: a[2],
            rate_hz: RATE,
            weight: 1.,
            ears: [&a[3..3 + N], &a[3 + N..]],
            delay_frames: [0.; 2],
        })
        .collect();
    let mut near = Stats::default();
    let mut fit = Stats::default();
    for fold in 0..5 {
        let train: Vec<_> = scan
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(i, m)| (i % 5 != fold).then_some(m))
            .collect();
        let foa = MeasuredFoa::fit(RATE, &train).unwrap();
        let basis: Vec<_> = train.iter().copied().map(direction).collect();
        for m in scan.iter().copied().skip(fold).step_by(5) {
            let b = direction(m);
            let cosine = |i: usize| basis[i].iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
            let best = (0..train.len())
                .max_by(|&i, &j| cosine(i).total_cmp(&cosine(j)))
                .unwrap();
            let actual = reference(m);
            near.observe(&actual, &reference(train[best]));
            fit.observe(&actual, &projected(&foa, m));
        }
    }
    near.report("Nearest training direction");
    fit.report("Measured FOA time-domain least squares");
    let front = scan
        .iter()
        .copied()
        .find(|m| m.azimuth_deg == 0. && m.elevation_deg == 0.)
        .unwrap();
    let rear = scan
        .iter()
        .copied()
        .find(|m| m.azimuth_deg == 180. && m.elevation_deg == 0.)
        .unwrap();
    let full = MeasuredFoa::fit(RATE, &scan).unwrap();
    for (method, front, rear) in [
        ("Measured original", reference(front), reference(rear)),
        (
            "Measured FOA full fit",
            projected(&full, front),
            projected(&full, rear),
        ),
        (
            "Analytic Manifold FOA default",
            analytic(front),
            analytic(rear),
        ),
    ] {
        let mut e = Energy::default();
        e.observe(&front, &rear);
        println!("{method} front/rear normalized difference {:.3} dB", e.db());
    }
    let mut decoder = full.decoder(RATE).unwrap();
    let expected = projected(&full, front);
    let mut max_error = 0f32;
    for i in 0..N {
        let frame = decoder.render_frame(if i == 0 { direction(front) } else { [0.; 4] });
        for ear in 0..2 {
            max_error = max_error.max((frame[ear] - expected[ear][i]).abs());
        }
    }
    assert!(max_error < 1e-6);
    println!("Impulse through reference FIR versus projected taps max abs error {max_error:.9}");
}
