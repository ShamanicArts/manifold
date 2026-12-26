//! Diagnostic harness. See synthesis.md for the isolated rustc invocation.
//! Calls the pinned kernels directly. This bypasses graph and product adapters.

#![allow(dead_code)]
extern crate self as manifold_node;
pub use events::EventKind;
pub use oversample::Decimator2x;

#[path = "crates/manifold-pack-synth/src/bowed_string.rs"]
mod bowed_string;

#[path = "crates/manifold-node/src/dsp_math.rs"]
mod dsp_math;
#[path = "crates/manifold-node/src/events.rs"]
mod events;
#[path = "crates/manifold-core/src/extended_additive.rs"]
mod extended_additive;
#[path = "crates/manifold-pack-synth/src/fm_operator.rs"]
mod fm_operator;
#[path = "crates/manifold-pack-fx/src/modal_bank.rs"]
mod modal_bank;
#[path = "crates/manifold-core/src/oscillator.rs"]
mod oscillator;
#[path = "crates/manifold-node/src/oversample.rs"]
mod oversample;
#[path = "crates/manifold-node/src/simd.rs"]
mod simd;
#[path = "crates/manifold-pack-fx/src/tail.rs"]
mod tail;
#[path = "crates/manifold-core/src/voice.rs"]
mod voice;
#[path = "crates/manifold-pack-synth/src/wavetable_osc.rs"]
mod wavetable_osc;

use std::f64::consts::TAU;

fn sync(unison: usize, advance: usize) -> [f32; 2] {
    let mut osc = oscillator::Oscillator::new(48_000.0, 1_000.0, 1.0, 0);
    assert!(osc.set_parameter(3, 1.0));
    assert!(osc.set_parameter(10, unison as f32));
    for _ in 0..advance {
        osc.process_stereo_sample(Some(-1.0));
    }
    let edge = osc.process_stereo_sample(Some(1.0));
    let following = osc.process_stereo_sample(Some(1.0));
    [edge[0], following[0]]
}

fn cycle(n: usize, k: usize) -> Vec<f32> {
    (0..n)
        .map(|i| (TAU * k as f64 * i as f64 / n as f64).sin() as f32)
        .collect()
}

fn amplitude(x: &[f32], k: usize) -> f64 {
    let mut re = 0.0;
    let mut im = 0.0;
    for (i, &v) in x.iter().enumerate() {
        let phase = TAU * k as f64 * i as f64 / x.len() as f64;
        re += f64::from(v) * phase.cos();
        im += f64::from(v) * phase.sin();
    }
    2.0 * re.hypot(im) / x.len() as f64
}

fn import(n: usize, k: usize, gain: f32) -> f64 {
    // Retain a reference fundamental. Pure rejected harmonics would leave
    // near-silence before the per-frame peak normalizer, confusing the result.
    let mut pcm = cycle(n, 1);
    for (v, high) in pcm.iter_mut().zip(cycle(n, k)) {
        *v = gain * (*v + 0.5 * high);
    }
    let mut osc = wavetable_osc::WavetableOsc::new(48_000.0, wavetable_osc::DEFAULTS);
    assert!(osc.set_custom_wavetable(&[1.0, n as f32], &pcm));
    let mut data = vec![0.0; wavetable_osc::TABLE_SIZE];
    let mut meta = [0.0; 3];
    let result = osc.export_wavetable(9, 0, &mut meta, &mut data);
    assert_eq!(result, Some((3, data.len())));
    let fundamental = amplitude(&data, 1);
    assert!(fundamental.is_finite() && fundamental > 0.0);
    println!(
        "import n={n} k={k} gain={gain} fundamental={fundamental:.6} ratio24={:.6}",
        amplitude(&data, 24) / fundamental
    );
    fundamental
}

fn pm(sign: f32) -> (Vec<f32>, Vec<f32>) {
    const N: usize = 4096;
    let modulator = cycle(N, 31);
    let right: Vec<_> = modulator.iter().map(|x| sign * x).collect();
    let mut wt_params = wavetable_osc::DEFAULTS;
    wt_params[9] = 1.0;
    let mut wt = wavetable_osc::WavetableOsc::new(48_000.0, wt_params);
    let mut fm = fm_operator::FmOperator::new(48_000.0, fm_operator::DEFAULTS);
    let mut left_wt = vec![0.0; N];
    let mut left_fm = vec![0.0; N];
    let mut scratch = vec![0.0; N];
    let input = Some([modulator.as_slice(), right.as_slice()]);
    wt.process_planar(input, [&mut left_wt, &mut scratch]);
    fm.process_planar(input, None, [&mut left_fm, &mut scratch]);
    (left_wt, left_fm)
}

fn rms_difference(a: &[f32], b: &[f32]) -> f64 {
    let e: f64 = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| f64::from(x - y).powi(2))
        .sum();
    (e / a.len() as f64).sqrt()
}

fn decay(sr: usize, requested: f32) -> f64 {
    let mut bank =
        modal_bank::ModalBank::new(sr as f32, [6.0, 500.0, 0.0, 1.0, requested, 0.5, 0.0, 1.0]);
    assert!(bank.set_custom_modes(&[1.0, 1.0, 1.0]));
    let mut excitation = vec![0.0; sr * 2];
    excitation[0] = 0.25;
    let mut output = vec![0.0; excitation.len()];
    let mut scratch = output.clone();
    bank.process_planar([&excitation, &excitation], [&mut output, &mut scratch]);
    let energy = |offset| {
        output[offset..offset + sr / 10]
            .iter()
            .map(|&v| f64::from(v).powi(2))
            .sum::<f64>()
    };
    let drop_db = 10.0 * (energy(sr / 10) / energy(sr / 10 + sr / 2)).log10();
    assert!(drop_db.is_finite() && drop_db > 0.0);
    60.0 * 0.5 / drop_db
}

fn switch(index: f32) -> f32 {
    let mut init = wavetable_osc::DEFAULTS;
    init[1] = 1_000.0;
    let mut wt = wavetable_osc::WavetableOsc::new(48_000.0, init);
    let (mut left, mut right) = ([0.0; 204], [0.0; 204]);
    let zero = [0.0; 204];
    for (l, r) in left.chunks_mut(32).zip(right.chunks_mut(32)) {
        wt.process_planar(Some([&zero, &zero]), [l, r]);
    }
    let before = left[203];
    assert!(wt.set_parameter(9, index));
    wt.process_planar(Some([&zero, &zero]), [&mut left[..32], &mut right[..32]]);
    (left[0] - before).abs()
}

fn bowed_pitch(sr: usize, note: u8) -> (f32, f64) {
    let mut s = bowed_string::BowedString::new(sr as f32);
    assert!(s.set_parameter(bowed_string::PARAM_VIBRATO_DEPTH, 0.0));
    assert!(s.set_parameter(bowed_string::PARAM_BODY_RESONANCE, 0.0));
    s.send_event(EventKind::NoteOn {
        channel: 0,
        note,
        velocity: 110,
    });
    let freq = s.target_parameter(0).unwrap();
    let mut left = vec![0.0; sr * 2];
    let mut right = left.clone();
    s.process_planar([&mut left, &mut right]);
    // Restrict the DFT search to the expected low string band. An estimate
    // of its strongest line, not a general-purpose pitch detector.
    let max_bin = (25..=64)
        .max_by(|a, b| amplitude(&left[sr..], *a).total_cmp(&amplitude(&left[sr..], *b)))
        .unwrap();
    (freq, max_bin as f64)
}

fn main() {
    for unison in [1, 2, 4, 8] {
        let a = sync(unison, 9600);
        let b = sync(unison, 9612);
        println!(
            "sync unison={unison} edge_delta={:.7} next_delta={:.7}",
            (a[0] - b[0]).abs(),
            (a[1] - b[1]).abs()
        );
    }
    import(2048, 1000, 1.0);
    import(2048, 24, 1.0);
    import(2048, 24, 0.01);
    import(2048, 32, 1.0);
    let (a, b) = pm(1.0);
    let (c, d) = pm(-1.0);
    println!(
        "PM flip right, RMS difference on left WT={:.6} FM={:.6}",
        rms_difference(&a, &c),
        rms_difference(&b, &d)
    );
    for index in [0.0, 0.01, 0.3] {
        println!(
            "zero PM signal, index 0 to {index}, boundary step={:.6}",
            switch(index)
        );
    }
    for sr in [48_000, 96_000] {
        for note in [24, 27, 32] {
            let (freq, peak) = bowed_pitch(sr, note);
            println!("bow sr={sr} note={note} target={freq:.3} peak={peak} Hz");
        }
    }
    for sr in [44_100, 48_000, 96_000] {
        for t in [1.0, 15.0] {
            println!(
                "modal sr={sr} requested={t}s extrapolated={:.5}s",
                decay(sr, t)
            );
        }
    }
}
