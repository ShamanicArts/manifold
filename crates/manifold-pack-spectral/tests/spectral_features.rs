mod support;
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind,
};
use manifold_pack_spectral::{
    pack::spectral_features_factory,
    spectral_features::{HOP, WINDOW},
};

const RATE: f32 = 48_000.0;
const FIRST: usize = WINDOW - 1;
type Lanes = [Vec<f32>; 9];

fn prepared(rate: f32) -> Box<dyn CustomNode> {
    spectral_features_factory()
        .prepare(&CustomNodeConfig::new(), rate, 4096)
        .unwrap()
}

fn measure(node: &mut dyn CustomNode, rate: f32, l: &[f32], r: &[f32], size: usize) -> Lanes {
    let mut result: Lanes = std::array::from_fn(|_| Vec::new());
    for (left, right) in l.chunks(size).zip(r.chunks(size)) {
        let n = left.len();
        let mut first = vec![f32::NAN; n];
        let mut spare = vec![0.; n];
        let mut extra = vec![vec![f32::NAN; size]; 8];
        let mut ctx = CustomProcessCtx::new(
            n,
            rate,
            size,
            1,
            [SignalKind::Audio; MAX_CUSTOM_PORTS],
            [left; MAX_CUSTOM_PORTS],
            [right; MAX_CUSTOM_PORTS],
            9,
            [SignalKind::Control; MAX_CUSTOM_PORTS],
            &mut first,
            &mut spare,
            &mut extra,
        );
        let ((), allocs, frees) = support::measure_no_alloc_or_dealloc(|| node.process(&mut ctx));
        assert_eq!((allocs, frees), (0, 0));
        for (lane, values) in result.iter_mut().zip(std::iter::once(&first).chain(&extra)) {
            assert!(values[..n].iter().all(|x| x.is_finite()));
            lane.extend_from_slice(&values[..n]);
        }
    }
    result
}

fn wave(bin: usize, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            (0.5 * (std::f64::consts::TAU * ((i * bin) % WINDOW) as f64 / WINDOW as f64).sin())
                as f32
        })
        .collect()
}

fn close(a: f32, b: f32, tolerance: f32) {
    assert!((a - b).abs() <= tolerance, "{a} versus {b}");
}

#[test]
fn stereo_power_preserves_antiphase_and_a_single_loud_channel() {
    let x = wave(32, WINDOW);
    let anti: Vec<_> = x.iter().map(|v| -v).collect();
    for rate in [8000., 44100., 48000., 96000., 192000.] {
        let mut node = prepared(rate);
        for (l, r) in [(&x, &anti), (&x, &x), (&x, &vec![0.; WINDOW])] {
            node.reset();
            let out = measure(&mut *node, rate, l, r, 127);
            let bin = rate / WINDOW as f32;
            close(out[0][FIRST], 32. * bin, 0.01);
            close(out[1][FIRST], bin / 3_f32.sqrt(), 0.01);
            assert_eq!(out[2][FIRST], 33. * bin);
            assert!(out[3][FIRST] < 1e-6 && out[7][FIRST] > 600.);
            assert_eq!(out[5][FIRST], 1.);
            assert_eq!(out[4][FIRST] + out[8][FIRST], 0.);
        }
    }
}

#[test]
fn two_equal_bands_move_spread_and_quantile_independently() {
    let mut node = prepared(RATE);
    let bin = RATE / WINDOW as f32;
    let mut prior = 0.;
    for gap in [8, 64] {
        let (left, right) = (wave(128 - gap, WINDOW), wave(128 + gap, WINDOW));
        let out = measure(&mut *node, RATE, &left, &right, WINDOW);
        close(out[0][FIRST], 128. * bin, 0.01);
        close(
            out[1][FIRST],
            ((gap * gap) as f32 + 1. / 3.).sqrt() * bin,
            0.01,
        );
        assert!(out[1][FIRST] > prior);
        prior = out[1][FIRST];
        assert_eq!(out[2][FIRST], (128 + gap) as f32 * bin);
        assert!(node.set_parameter(1, 0.25));
        let low = measure(&mut *node, RATE, &left, &right, WINDOW);
        assert_eq!(low[2][FIRST], (128 - gap) as f32 * bin);
        assert!(node.set_parameter(1, 0.85));
        node.reset();
    }
}

#[test]
fn matched_rms_noise_is_flatter_than_a_tone_and_a_nyquist_tone_is_retained() {
    let tone = wave(32, WINDOW);
    let mut seed = 37u32;
    let mut noise: Vec<_> = (0..WINDOW)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 8388608. - 1.
        })
        .collect();
    let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
    let match_rms = (energy(&tone) / energy(&noise)).sqrt();
    for v in &mut noise {
        *v *= match_rms;
    }
    let render = |x: &[f32]| measure(&mut *prepared(RATE), RATE, x, x, 64);
    let dark = render(&tone);
    let bright = render(&noise);
    assert!(bright[3][FIRST] > 0.35 && dark[3][FIRST] < 1e-6);
    assert!(bright[0][FIRST] > 10. * dark[0][FIRST]);
    assert!(bright[7][FIRST] < 20. && dark[7][FIRST] > 600.);
    let nyquist: Vec<_> = (0..WINDOW)
        .map(|i| if i % 2 == 0 { 0.25 } else { -0.25 })
        .collect();
    assert_eq!(render(&nyquist)[2][FIRST], RATE / 2.);
}

#[test]
fn validity_guard_rejects_silence_dc_and_quiet_frames_before_flatness() {
    let mut node = prepared(RATE);
    assert!(node.set_parameter(0, 0.4));
    assert!(!node.set_parameter(0, f32::NAN));
    assert!(!node.set_parameter(3, 0.2));
    node.reset();
    assert_eq!(node.parameter_target(0), Some(0.4));
    let tone = wave(37, WINDOW);
    for x in [
        tone.clone(),
        vec![0.; WINDOW],
        vec![0.75; WINDOW],
        vec![f32::INFINITY; WINDOW],
    ] {
        node.reset();
        let out = measure(&mut *node, RATE, &x, &x, 511);
        for (i, port) in out.iter().enumerate() {
            if i == 6 {
                assert_eq!(port[FIRST], 1.);
            } else {
                assert!(port.iter().all(|&v| v == 0.));
            }
        }
    }
    node.set_parameter(0, 0.0001);
    let mut x = tone;
    x.extend(vec![0.; WINDOW * 2]);
    x.extend(wave(223, WINDOW));
    node.reset();
    let out = measure(&mut *node, RATE, &x, &x, 256);
    assert_eq!(out[5][3 * WINDOW - 1], 0.);
    let next = out[5][3 * WINDOW..].iter().position(|&x| x > 0.).unwrap() + 3 * WINDOW;
    assert_eq!(out[4][next] + out[8][next], 0.);
}

#[test]
fn tick_heads_are_sample_exact_and_an_equal_level_colour_change_is_novel() {
    let mut x = wave(32, WINDOW * 2);
    x.extend(wave(160, WINDOW * 2 + 241));
    let mut node = prepared(RATE);
    let out = measure(&mut *node, RATE, &x, &x, 1);
    for size in [31, 64, 127, 128, 257, 1024, 4096] {
        let ((), allocs, frees) = support::measure_no_alloc_or_dealloc(|| node.reset());
        assert_eq!((allocs, frees), (0, 0));
        assert_eq!(out, measure(&mut *node, RATE, &x, &x, size));
    }
    let mut events = Vec::new();
    for i in 0..x.len() {
        if i >= FIRST && (i - FIRST).is_multiple_of(HOP) {
            assert_eq!(out[6][i], 1.);
            if out[8][i] > 0. {
                events.push(i);
            }
        } else {
            assert_eq!(out[6][i] + out[8][i], 0.);
            for (index, lane) in out.iter().enumerate() {
                if i > 0 && index != 6 && index != 8 {
                    assert_eq!(lane[i], lane[i - 1]);
                }
            }
        }
    }
    assert_eq!(events, [2 * WINDOW + HOP - 1]);
    assert!(out[4][events[0]] > 1.0);
    assert_eq!(out[4][FIRST + HOP], 0.);
    node.reset();
    assert!(node.set_parameter(2, 4096.));
    let muted = measure(&mut *node, RATE, &x, &x, 257);
    assert_eq!(out[4], muted[4]);
    assert!(muted[8].iter().all(|&x| x == 0.));
}
