// Use the F or G manifold-core with default features disabled. No audio playback.
use manifold_core::control_math::Ramp;
use manifold_core::slew_limiter::SlewLimiter;

fn main() {
    for rate in [44100, 48000, 96000, 192000] {
        for ms in [1, 10, 100, 1000, 10000, 60000, 120000, 300000, 600000] {
            let target = (f64::from(ms) * f64::from(rate) * 0.001).round() as i64;
            let mut ramp = Ramp::new(rate as f32, ms as f32, 0);
            let mut last = -1.0;
            let mut last_change = 0;
            let mut first_one = None;
            for n in 0..=(target + target / 2 + 100) {
                let p = ramp.process_sample(if n == 0 { 1.0 } else { 0.0 });
                assert!(p.value.is_finite() && p.value >= last);
                if p.value != last {
                    last_change = n;
                }
                if p.value == 1.0 {
                    first_one.get_or_insert(n);
                }
                if p.done != 0.0 {
                    let endpoint = ramp.process_sample(0.0);
                    assert_eq!((endpoint.value, endpoint.done), (1.0, 0.0));
                    let first = first_one.unwrap_or(n + 1);
                    println!(
                        "ramp {rate} {ms}ms target={target} done={n} firstOne={first} delta={} previous={}",
                        n + 1 - target,
                        p.value
                    );
                    break;
                }
                if n >= target + 100 && n - last_change >= 100 {
                    println!(
                        "ramp {rate} {ms}ms target={target} unchanged={} from={} until={n} no done",
                        p.value, last_change
                    );
                    break;
                }
                last = p.value;
                assert!(n < target + target / 2 + 100);
            }
        }
    }
    for d in [16, 480, 4800, 48000, 96000] {
        let mut slew = SlewLimiter::new(d as f32, d as f32);
        let mut l = [0.0; 256];
        let mut r = [0.0; 256];
        let mut n = 0;
        let mut prev = -1.0;
        let mut first = None;
        let mut last_change = 0;
        while n < 20 * d {
            slew.process_planar([&[1.0; 256], &[0.5; 256]], [&mut l, &mut r]);
            for (&y, &z) in l.iter().zip(&r) {
                n += 1;
                assert_eq!(y, 2.0 * z);
                if y >= 0.999 && first.is_none() {
                    first = Some(n);
                }
                if y != prev {
                    last_change = n;
                }
                prev = y;
            }
        }
        println!(
            "slew divisor={d} first999={first:?} final={prev} gap={} centsPerOctave={} lastChange={last_change} through={n}",
            1.0 - prev,
            1200.0 * (1.0 - prev)
        );
    }
    for ms in [1.0_f32, 1.00390625, 1.0078125, 1.015625, 10.0, 10.00390625] {
        let mut r = Ramp::new(48000.0, ms, 2);
        let period = f64::from(ms) * 48.0;
        let mut wraps = 0;
        for n in 0..=6_000_000 {
            if r.process_sample(0.0).done > 0.5 {
                wraps += 1;
                if wraps == 10000 {
                    println!(
                        "free run ms={ms} period={period} frames={} expected={} delta={}",
                        n + 1,
                        period * 10000.0,
                        f64::from(n + 1) - period * 10000.0
                    );
                    break;
                }
            }
        }
        assert_eq!(wraps, 10000);
    }
}
