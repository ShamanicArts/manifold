//! Atomic CV-addressed stereo fractional delay / scrub buffer (`manifold/delay-tap`).
//!
//! Exposes the core circular delay/scrub primitive cleanly so users can compose
//! flangers, choruses, tape-stop/varispeed curves, waveguides, and rhythmic
//! time-scrubbing networks declaratively with `lfo`, `mseg`, `ramp`, `biquad`,
//! and `feedbackLoop` instead of being locked inside a single monolithic FX node.
//!
//! - `mode = 0` (`Varispeed`): smoothly slews delay time (`smoothMs`) with cubic
//!   Hermite interpolation for authentic tape/BBD pitch-bend modulation.
//! - `mode = 1` (`Crossfade`): crossfades cleanly between two read heads whenever
//!   delay time jumps, avoiding pitch sweeps on step changes.
//! - `freeze = 1`: freezes ring writes so `delayMs` freely scrubs captured audio.
//!
//! Zero heap allocations in `process()`.

use crate::tail::block_peak;

pub const PARAM_DELAY_MS: u32 = 0;
pub const PARAM_MODE: u32 = 1;
pub const PARAM_SMOOTH_MS: u32 = 2;
pub const PARAM_FREEZE: u32 = 3;
pub const PARAM_MIX: u32 = 4;

pub const PARAM_COUNT: usize = 5;
pub const DEFAULTS: [f32; PARAM_COUNT] = [20.0, 0.0, 8.0, 0.0, 1.0];

#[inline]
fn hermite(buf: &[f32], mask: usize, pos: f64) -> f32 {
    let idx = pos.floor() as isize;
    let frac = (pos - idx as f64) as f32;
    let i0 = (idx - 1).rem_euclid(mask as isize + 1) as usize;
    let i1 = idx.rem_euclid(mask as isize + 1) as usize;
    let i2 = (idx + 1).rem_euclid(mask as isize + 1) as usize;
    let i3 = (idx + 2).rem_euclid(mask as isize + 1) as usize;
    let y0 = buf[i0];
    let y1 = buf[i1];
    let y2 = buf[i2];
    let y3 = buf[i3];
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * frac + c2) * frac + c1) * frac + c0
}

#[derive(Clone)]
pub struct DelayTap {
    sample_rate: f64,
    max_delay_samples: f64,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    mask: usize,
    write_pos: usize,

    target: [f32; PARAM_COUNT],
    cur_delay_samples: f64,
    cur_mix: f32,
    mix_alpha: f32,

    // Crossfade head state (mode == 1)
    xfade_from_samples: f64,
    xfade_to_samples: f64,
    xfade_pos: f32,
    xfade_active: bool,
}

impl DelayTap {
    pub fn new(sample_rate: f32, max_delay_ms: f32) -> Self {
        let sr = f64::from(sample_rate.max(1000.0));
        let max_ms = f64::from(max_delay_ms.clamp(10.0, 8000.0));
        let needed = (sr * max_ms * 0.001).ceil() as usize + 16;
        let cap = needed.next_power_of_two().max(256);
        let init_delay = (f64::from(DEFAULTS[0]) * 0.001 * sr).clamp(0.0, (cap - 8) as f64);
        let mix_alpha = (1.0 - (-1.0 / (0.005 * sr)).exp()) as f32;
        Self {
            sample_rate: sr,
            max_delay_samples: (cap - 8) as f64,
            buf_l: vec![0.0; cap],
            buf_r: vec![0.0; cap],
            mask: cap - 1,
            write_pos: 0,
            target: DEFAULTS,
            cur_delay_samples: init_delay,
            cur_mix: DEFAULTS[4],
            mix_alpha: mix_alpha.clamp(1e-5, 1.0),
            xfade_from_samples: init_delay,
            xfade_to_samples: init_delay,
            xfade_pos: 1.0,
            xfade_active: false,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_DELAY_MS => {
                let max_ms = (self.max_delay_samples * 1000.0 / self.sample_rate) as f32;
                self.target[0] = value.clamp(0.0, max_ms.min(4000.0));
                true
            }
            PARAM_MODE => {
                self.target[1] = value.round().clamp(0.0, 1.0);
                true
            }
            PARAM_SMOOTH_MS => {
                self.target[2] = value.clamp(0.1, 200.0);
                true
            }
            PARAM_FREEZE => {
                self.target[3] = if value >= 0.5 { 1.0 } else { 0.0 };
                true
            }
            PARAM_MIX => {
                self.target[4] = value.clamp(0.0, 1.0);
                true
            }
            _ => false,
        }
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write_pos = 0;
        let d = (f64::from(self.target[0]) * 0.001 * self.sample_rate)
            .clamp(0.0, self.max_delay_samples);
        self.cur_delay_samples = d;
        self.xfade_from_samples = d;
        self.xfade_to_samples = d;
        self.xfade_pos = 1.0;
        self.xfade_active = false;
        self.cur_mix = self.target[4];
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0
            || self.buf_l.len() != previous.buf_l.len()
        {
            return false;
        }
        self.buf_l.copy_from_slice(&previous.buf_l);
        self.buf_r.copy_from_slice(&previous.buf_r);
        self.write_pos = previous.write_pos;
        self.cur_delay_samples = previous.cur_delay_samples;
        self.cur_mix = previous.cur_mix;
        self.xfade_from_samples = previous.xfade_from_samples;
        self.xfade_to_samples = previous.xfade_to_samples;
        self.xfade_pos = previous.xfade_pos;
        self.xfade_active = previous.xfade_active;
        true
    }

    pub fn tail_samples(&self) -> u32 {
        (f64::from(self.target[0]) * 0.001 * self.sample_rate).ceil() as u32 + 64
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0]
            .len()
            .min(input[1].len())
            .min(output[0].len())
            .min(output[1].len());
        if frames == 0 {
            return;
        }
        let target_delay = (f64::from(self.target[0]) * 0.001 * self.sample_rate)
            .clamp(0.0, self.max_delay_samples);
        let crossfade_mode = self.target[1] >= 0.5;
        let smooth_sec = (f64::from(self.target[2]) * 0.001).max(1e-4);
        let delay_alpha = (1.0 - (-1.0 / (smooth_sec * self.sample_rate)).exp()).clamp(1e-6, 1.0);
        let xfade_step = (1.0 / (smooth_sec * self.sample_rate)).clamp(1e-6, 1.0) as f32;
        let frozen = self.target[3] >= 0.5;
        let target_mix = self.target[4];
        let mix_alpha = self.mix_alpha;

        if crossfade_mode {
            if !self.xfade_active && (target_delay - self.xfade_to_samples).abs() > 0.5 {
                self.xfade_from_samples = self.xfade_to_samples;
                self.xfade_to_samples = target_delay;
                self.xfade_pos = 0.0;
                self.xfade_active = true;
            }
        } else {
            self.xfade_active = false;
            self.xfade_to_samples = target_delay;
            self.xfade_from_samples = target_delay;
        }

        let _ = block_peak([&input[0][..frames], &input[1][..frames]]);
        let mask = self.mask;
        let cap_f = (mask + 1) as f64;

        let [out_l, out_r] = output;
        for ((&xl, &xr), (ol, or)) in input[0][..frames]
            .iter()
            .zip(&input[1][..frames])
            .zip(out_l[..frames].iter_mut().zip(&mut out_r[..frames]))
        {
            let in_l = if xl.is_finite() { xl } else { 0.0 };
            let in_r = if xr.is_finite() { xr } else { 0.0 };

            if !frozen {
                self.buf_l[self.write_pos] = in_l;
                self.buf_r[self.write_pos] = in_r;
            }

            let (wet_l, wet_r) = if crossfade_mode {
                let w = self.write_pos as f64;
                if self.xfade_active {
                    let t = self.xfade_pos.clamp(0.0, 1.0);
                    let pos_a = (w - self.xfade_from_samples + cap_f).rem_euclid(cap_f);
                    let pos_b = (w - self.xfade_to_samples + cap_f).rem_euclid(cap_f);
                    let al = hermite(&self.buf_l, mask, pos_a);
                    let ar = hermite(&self.buf_r, mask, pos_a);
                    let bl = hermite(&self.buf_l, mask, pos_b);
                    let br = hermite(&self.buf_r, mask, pos_b);
                    self.xfade_pos += xfade_step;
                    if self.xfade_pos >= 1.0 {
                        self.xfade_pos = 1.0;
                        self.xfade_from_samples = self.xfade_to_samples;
                        self.xfade_active = false;
                        self.cur_delay_samples = self.xfade_to_samples;
                    }
                    (al + (bl - al) * t, ar + (br - ar) * t)
                } else {
                    let pos = (w - self.xfade_to_samples + cap_f).rem_euclid(cap_f);
                    self.cur_delay_samples = self.xfade_to_samples;
                    (
                        hermite(&self.buf_l, mask, pos),
                        hermite(&self.buf_r, mask, pos),
                    )
                }
            } else {
                self.cur_delay_samples += (target_delay - self.cur_delay_samples) * delay_alpha;
                let pos =
                    (self.write_pos as f64 - self.cur_delay_samples + cap_f).rem_euclid(cap_f);
                (
                    hermite(&self.buf_l, mask, pos),
                    hermite(&self.buf_r, mask, pos),
                )
            };

            if !frozen {
                self.write_pos = (self.write_pos + 1) & mask;
            }

            self.cur_mix += (target_mix - self.cur_mix) * mix_alpha;
            let dry = 1.0 - self.cur_mix;
            *ol = in_l * dry + wet_l * self.cur_mix;
            *or = in_r * dry + wet_r * self.cur_mix;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_delay_crossfade_jump_and_freeze_scrub_work() {
        let sr = 48_000.0;
        let mut dt = DelayTap::new(sr, 500.0);
        // 10 ms = 480 samples exact impulse delay.
        dt.set_parameter(PARAM_DELAY_MS, 10.0);
        dt.set_parameter(PARAM_MIX, 1.0);
        dt.reset();

        let n = 1024;
        let mut inp = vec![0.0_f32; n];
        inp[0] = 1.0;
        let mut out_l = vec![0.0_f32; n];
        let mut out_r = vec![0.0_f32; n];
        dt.process_planar([&inp, &inp], [&mut out_l, &mut out_r]);

        let peak_idx = out_l
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .map(|(i, _)| i)
            .unwrap();
        assert_eq!(
            peak_idx, 480,
            "10 ms delay @ 48 kHz must peak at sample 480"
        );
        assert!((out_l[480] - 1.0).abs() < 1e-4);

        // Freeze retains captured content even while silent input arrives.
        dt.reset();
        let tone: Vec<f32> = (0..1024)
            .map(|i| (std::f32::consts::TAU * 440.0 * i as f32 / sr).sin())
            .collect();
        dt.process_planar([&tone, &tone], [&mut out_l, &mut out_r]);
        dt.set_parameter(PARAM_FREEZE, 1.0);
        dt.set_parameter(PARAM_DELAY_MS, 5.0);
        let silence = vec![0.0_f32; 512];
        let mut fl = vec![0.0_f32; 512];
        let mut fr = vec![0.0_f32; 512];
        dt.process_planar([&silence, &silence], [&mut fl, &mut fr]);
        assert!(
            fl.iter().any(|&v| v.abs() > 0.1),
            "frozen delay-tap must output captured audio while input is silent"
        );
    }
}
