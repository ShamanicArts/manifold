//! D09, stereo-linked attenuation from a second stereo input.
//!
//! Two analysis FFTs and one inverse per 512 samples. Periodic Hann on
//! analysis and synthesis, padded with zeros at startup. The four squared
//! overlaps sum to 3/2. The programme and key exchange no phase or samples.
//! The real gain per bin is P/(P + strength*K), with a dry interpolation
//! and a lower bound in amplitude dB. P and K sum the powers of both ears.
//! Controls are observed at hop boundaries. No implicit key normalization.

use crate::stereo_fft::{StereoFft, StereoSpectrum};
use std::f32::consts::TAU;

/// Amount, key power multiplier, minimum bin gain in dB.
pub const DEFAULTS: [f32; 3] = [1.0, 31.0, -60.0];
const LIMITS: [(f32, f32); 3] = [(0., 1.), (0., 96.), (-96., 0.)];
const SIZE: usize = 2048;
const HOP: usize = SIZE / 4;
type Pair = [Vec<f32>; 2];
fn pair() -> Pair {
    [vec![0.; SIZE], vec![0.; SIZE]]
}

/// Stateful overlap-add processor. Allocate before entering the audio callback.
pub struct StereoMask {
    fft: StereoFft,
    window: Vec<f32>,
    history: Pair,
    side: Pair,
    accum: Pair,
    scratch: Pair,
    programme: StereoSpectrum,
    detector: StereoSpectrum,
    pos: usize,
    params: [f32; 3],
    floor: f32,
}

impl StereoMask {
    /// The frame size is fixed in samples, independent of device rate.
    pub fn new(_sample_rate: f32, params: [f32; 3]) -> Self {
        let mut processor = Self {
            fft: StereoFft::new(SIZE),
            window: (0..SIZE)
                .map(|i| 0.5 - 0.5 * (TAU * i as f32 / SIZE as f32).cos())
                .collect(),
            history: pair(),
            side: pair(),
            accum: pair(),
            scratch: pair(),
            programme: StereoSpectrum::new(SIZE),
            detector: StereoSpectrum::new(SIZE),
            pos: 0,
            params: DEFAULTS,
            floor: 10.0f32.powf(DEFAULTS[2] / 20.0),
        };
        for (i, value) in params.into_iter().enumerate() {
            processor.set_parameter(i as u32, value);
        }
        processor
    }

    /// Discard all analysis history and scheduled output, retaining the controls.
    pub fn reset(&mut self) {
        self.pos = 0;
        for buffer in [&mut self.history, &mut self.side, &mut self.accum] {
            for channel in buffer {
                channel.fill(0.);
            }
        }
        // Scratch and both spectra are completely overwritten by each transform.
    }

    /// Delay of a unity mask, including at zero amount.
    pub fn latency_samples(&self) -> usize {
        SIZE
    }

    /// Conservative drain time including lookahead. A shaped frame can ring
    /// up to one analysis window past the aligned input.
    pub fn tail_samples(&self) -> u32 {
        (2 * SIZE) as u32
    }

    /// Reject invalid IDs and non-finite controls. Clamp finite targets.
    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let idx = id as usize;
        let Some(&(min, max)) = LIMITS.get(idx) else {
            return false;
        };
        if !value.is_finite() {
            return false;
        }
        let v = value.clamp(min, max);
        if idx == 2 && self.params[idx] != v {
            self.floor = 10.0f32.powf(v / 20.0)
        }
        self.params[idx] = v;
        true
    }

    /// Read back the bounded target.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.params.get(id as usize).copied()
    }

    /// Render consecutive frames. Unavailable channels or samples are silence.
    pub fn process_planar(&mut self, audio: [&[f32]; 2], key: [&[f32]; 2], out: [&mut [f32]; 2]) {
        let read = |x: &[f32], i| {
            let v = x.get(i).copied().unwrap_or(0.0_f32);
            // Bound pathological samples before multiplication or FFTs.
            if v.is_finite() {
                v.clamp(-1e6, 1e6)
            } else {
                0.0
            }
        };
        for i in 0..out[0].len().max(out[1].len()) {
            let p = self.pos;
            for c in 0..2 {
                if let Some(y) = out[c].get_mut(i) {
                    *y = self.accum[c][p];
                }
                self.accum[c][p] = 0.;
                self.history[c][p] = read(audio[c], i);
                self.side[c][p] = read(key[c], i);
            }
            self.pos = (p + 1) % SIZE;
            if self.pos.is_multiple_of(HOP) {
                self.hop();
            }
        }
    }

    fn hop(&mut self) {
        let [left, right] = &mut self.scratch;
        for (history, spectrum) in [
            (&self.history, &mut self.programme),
            (&self.side, &mut self.detector),
        ] {
            for i in 0..SIZE {
                let j = (self.pos + i) % SIZE;
                left[i] = self.window[i] * history[0][j];
                right[i] = self.window[i] * history[1][j];
            }
            self.fft.forward(left, right, spectrum);
        }
        let [amount, strength, _] = self.params;
        for k in 0..=SIZE / 2 {
            let power = |s: &StereoSpectrum| {
                s.re[0][k] * s.re[0][k]
                    + s.im[0][k] * s.im[0][k]
                    + s.re[1][k] * s.re[1][k]
                    + s.im[1][k] * s.im[1][k]
            };
            let p = power(&self.programme);
            let total = p + strength * power(&self.detector);
            // In particular a silent key must be an identity at every level.
            if total <= p || total < 1e-30 {
                continue;
            }
            let mask = (p / total).max(self.floor);
            let gain = 1.0 - amount * (1.0 - mask);
            for c in 0..2 {
                self.programme.re[c][k] *= gain;
                self.programme.im[c][k] *= gain;
            }
        }
        self.fft.inverse(&self.programme, left, right);
        for i in 0..SIZE {
            let j = (self.pos + i) % SIZE;
            let w = self.window[i] * (2.0 / 3.0);
            self.accum[0][j] += left[i] * w;
            self.accum[1][j] += right[i] * w;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(audio: &Pair, key: &Pair, params: [f32; 3], chunk: usize) -> Pair {
        let n = audio[0].len();
        let mut mask = StereoMask::new(48000., params);
        let mut y = [vec![0.; n], vec![0.; n]];
        for i in (0..n).step_by(chunk) {
            let end = (i + chunk).min(n);
            let [l, r] = &mut y;
            mask.process_planar(
                [&audio[0][i..end], &audio[1][i..end]],
                [&key[0][i..end], &key[1][i..end]],
                [&mut l[i..end], &mut r[i..end]],
            );
        }
        y
    }

    #[test]
    fn unity_includes_both_boundaries_and_both_channels() {
        let n = SIZE * 5 + 217;
        let mut signal = [vec![0.; n], vec![0.; n]];
        let [left, right] = &mut signal;
        for (i, (l, r)) in left.iter_mut().zip(right).take(n - 2 * SIZE).enumerate() {
            *l = (i as f32 * 0.019).cos();
            *r = (i as f32 * 0.43).sin();
        }
        signal[1][n - 2 * SIZE - 1] = 1.;
        let silence = [vec![0.; n], vec![0.; n]];
        for (key, params) in [
            (&silence, DEFAULTS),
            (&signal, [0., 31., -96.]),
            (&signal, [1., 0., -96.]),
            (&signal, [1., 31., 0.]),
        ] {
            let y = render(&signal, key, params, 97);
            for c in 0..2 {
                for i in 0..n {
                    let want = if i < SIZE { 0. } else { signal[c][i - SIZE] };
                    assert!((y[c][i] - want).abs() < 2e-6, "{c} at {i}");
                }
            }
        }
    }

    #[test]
    fn linked_mask_preserves_polarity_and_rejects_key_leakage() {
        let n = 8 * SIZE;
        let tone: Vec<f32> = (0..n)
            .map(|i| (TAU * 41. * (i % SIZE) as f32 / SIZE as f32).sin())
            .collect();
        let silent = vec![0.; n];
        let neg = tone.iter().map(|v| -v).collect();
        let source = [tone.clone(), neg];
        let empty = [silent.clone(), silent.clone()];
        let key = [silent, tone];
        let dry = render(&empty, &key, DEFAULTS, 127);
        assert!(dry.iter().flatten().all(|&x| x == 0.0));
        // Equal stereo program powers and a right-only key. 2/(2+31)
        // falls below -12dB so the floor, not the raw mask, wins.
        let y = render(&source, &key, [1., 31., -12.], 127);
        let floor = 10.0f32.powf(-12. / 20.);
        for i in SIZE..n {
            assert!((y[0][i] - source[0][i - SIZE] * floor).abs() < 2e-6);
            assert!((y[0][i] + y[1][i]).abs() < 2e-6);
        }
    }

    #[test]
    fn three_bin_neighbour_survives_and_partitions_agree() {
        let n = 12 * SIZE;
        let tone = |bin: f32| -> Vec<f32> {
            (0..n)
                .map(|i| (TAU * bin * (i % SIZE) as f32 / SIZE as f32).sin())
                .collect()
        };
        let a = tone(40.);
        let b = tone(43.);
        let sum: Vec<_> = a.iter().zip(&b).map(|(x, y)| (x + y) * 0.4).collect();
        let key: Vec<_> = a.iter().map(|v| v * 0.4).collect();
        let key = [key.clone(), key];
        let source = [sum.clone(), sum];
        let y = render(&source, &key, DEFAULTS, n);
        for chunk in [1, 17, 128, 511, 1025] {
            let other = render(&source, &key, DEFAULTS, chunk);
            assert!(y == other, "partition {chunk}");
        }
        let mut target = 0.;
        let mut neighbour = 0.;
        let frames = 8 * SIZE;
        for i in 2 * SIZE..2 * SIZE + frames {
            target += y[0][i] * a[i];
            neighbour += y[0][i] * b[i];
        }
        let gain = |p: f32| 2. * p / frames as f32 / 0.4;
        assert!((gain(target) - 1. / 32.).abs() < 1e-4);
        assert!((gain(neighbour) - 1.).abs() < 1e-4);
    }

    #[test]
    fn reset_discards_the_tail_and_retains_bounded_targets() {
        let mut mask = StereoMask::new(44100., [f32::NAN, 300., -100.]);
        assert_eq!(mask.latency_samples(), 2048);
        assert_eq!(mask.tail_samples(), 4096);
        assert!(!mask.set_parameter(3, 0.));
        assert!(!mask.set_parameter(1, f32::INFINITY));
        assert!(mask.set_parameter(0, 0.75));
        let input = [f32::NAN, 1., f32::INFINITY, f32::MAX].repeat(1101);
        let mut y = vec![0.; input.len()];
        mask.process_planar([&input, &[]], [&input, &input], [&mut y, &mut []]);
        assert!(y.iter().all(|v| v.is_finite()));
        mask.reset();
        mask.process_planar([&[], &[]], [&[], &[]], [&mut y, &mut []]);
        assert!(y.iter().all(|&v| v == 0.));
        assert_eq!(mask.target_parameter(0), Some(0.75));
        assert_eq!(mask.target_parameter(1), Some(96.));
        assert_eq!(mask.target_parameter(2), Some(-96.));
        assert_eq!(mask.target_parameter(3), None);
    }
}
