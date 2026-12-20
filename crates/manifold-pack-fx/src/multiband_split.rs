//! Phase-coherent 3-band Linkwitz-Riley 4th-order (LR4, 24 dB/oct) stereo
//! crossover splitter (`manifold/multiband-split`).
//!
//! Splits a stereo `audio` input into three phase-aligned stereo outputs
//! (`low`, `mid`, `high`) whose sum reproduces flat magnitude across both
//! crossover points (`lowHz` and `highHz`). Zero allocations in `process()`.

use std::f64::consts::PI;

use crate::tail::{SleepGate, block_peak, glide_coefficient};

pub const DEFAULTS: [f32; 2] = [220.0, 2800.0];

#[derive(Clone, Copy, Default)]
struct BiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    z1: f64,
    z2: f64,
}

impl Biquad {
    #[inline]
    fn tick(&mut self, x: f64, c: &BiquadCoeffs) -> f64 {
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        if self.z1.abs() < 1e-24 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1e-24 {
            self.z2 = 0.0;
        }
        y
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

fn butterworth_lp2(freq_hz: f64, sr: f64) -> BiquadCoeffs {
    let f = freq_hz.clamp(20.0, sr * 0.45);
    let w = 2.0 * PI * f / sr;
    let cos_w = w.cos();
    let alpha = w.sin() / std::f64::consts::SQRT_2;
    let a0 = 1.0 + alpha;
    BiquadCoeffs {
        b0: ((1.0 - cos_w) * 0.5) / a0,
        b1: (1.0 - cos_w) / a0,
        b2: ((1.0 - cos_w) * 0.5) / a0,
        a1: (-2.0 * cos_w) / a0,
        a2: (1.0 - alpha) / a0,
    }
}

fn butterworth_hp2(freq_hz: f64, sr: f64) -> BiquadCoeffs {
    let f = freq_hz.clamp(20.0, sr * 0.45);
    let w = 2.0 * PI * f / sr;
    let cos_w = w.cos();
    let alpha = w.sin() / std::f64::consts::SQRT_2;
    let a0 = 1.0 + alpha;
    BiquadCoeffs {
        b0: ((1.0 + cos_w) * 0.5) / a0,
        b1: -(1.0 + cos_w) / a0,
        b2: ((1.0 + cos_w) * 0.5) / a0,
        a1: (-2.0 * cos_w) / a0,
        a2: (1.0 - alpha) / a0,
    }
}

/// 2nd-order allpass matching the phase shift of an LR4 crossover at `freq_hz`.
/// Applying this to the `low` band at `high_hz` keeps `low + mid + high`
/// phase-coherent across the entire spectrum.
fn lr4_allpass(freq_hz: f64, sr: f64) -> BiquadCoeffs {
    let f = freq_hz.clamp(20.0, sr * 0.45);
    let w = 2.0 * PI * f / sr;
    let cos_w = w.cos();
    let alpha = w.sin() / std::f64::consts::SQRT_2;
    let a0 = 1.0 + alpha;
    BiquadCoeffs {
        b0: (1.0 - alpha) / a0,
        b1: (-2.0 * cos_w) / a0,
        b2: 1.0,
        a1: (-2.0 * cos_w) / a0,
        a2: (1.0 - alpha) / a0,
    }
}

#[derive(Clone, Copy, Default)]
struct ChannelState {
    lp_lo: [Biquad; 2],
    hp_lo: [Biquad; 2],
    ap_lo_match_hi: Biquad,
    lp_hi: [Biquad; 2],
    hp_hi: [Biquad; 2],
}

impl ChannelState {
    fn reset(&mut self) {
        for b in &mut self.lp_lo {
            b.reset();
        }
        for b in &mut self.hp_lo {
            b.reset();
        }
        self.ap_lo_match_hi.reset();
        for b in &mut self.lp_hi {
            b.reset();
        }
        for b in &mut self.hp_hi {
            b.reset();
        }
    }

    fn max_state(&self) -> f32 {
        let mut peak = self
            .ap_lo_match_hi
            .z1
            .abs()
            .max(self.ap_lo_match_hi.z2.abs());
        for b in self
            .lp_lo
            .iter()
            .chain(&self.hp_lo)
            .chain(&self.lp_hi)
            .chain(&self.hp_hi)
        {
            peak = peak.max(b.z1.abs()).max(b.z2.abs());
        }
        peak as f32
    }
}

pub struct MultibandSplit {
    sample_rate: f64,
    low_hz: f32,
    high_hz: f32,
    cur_low_hz: f64,
    cur_high_hz: f64,
    smooth: f64,
    c_lp_lo: BiquadCoeffs,
    c_hp_lo: BiquadCoeffs,
    c_ap_hi: BiquadCoeffs,
    c_lp_hi: BiquadCoeffs,
    c_hp_hi: BiquadCoeffs,
    ch: [ChannelState; 2],
    gate: SleepGate,
}

impl MultibandSplit {
    pub fn new(sample_rate: f32, params: [f32; 2]) -> Self {
        let sr = (sample_rate as f64).max(8_000.0);
        let lo = params[0].clamp(40.0, 1200.0);
        let hi = params[1].clamp(800.0, 12000.0);
        let mut s = Self {
            sample_rate: sr,
            low_hz: lo,
            high_hz: hi,
            cur_low_hz: f64::from(lo),
            cur_high_hz: f64::from(hi),
            smooth: f64::from(glide_coefficient(sr as f32, 0.01)),
            c_lp_lo: BiquadCoeffs::default(),
            c_hp_lo: BiquadCoeffs::default(),
            c_ap_hi: BiquadCoeffs::default(),
            c_lp_hi: BiquadCoeffs::default(),
            c_hp_hi: BiquadCoeffs::default(),
            ch: [ChannelState::default(); 2],
            gate: SleepGate::new(),
        };
        s.update_coeffs(s.cur_low_hz, s.cur_high_hz);
        s
    }

    fn update_coeffs(&mut self, low_hz: f64, high_hz: f64) {
        let lo = low_hz.clamp(40.0, 1200.0);
        let hi = high_hz.max(lo * 1.25).clamp(800.0, 12000.0);
        self.c_lp_lo = butterworth_lp2(lo, self.sample_rate);
        self.c_hp_lo = butterworth_hp2(lo, self.sample_rate);
        self.c_ap_hi = lr4_allpass(hi, self.sample_rate);
        self.c_lp_hi = butterworth_lp2(hi, self.sample_rate);
        self.c_hp_hi = butterworth_hp2(hi, self.sample_rate);
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => {
                self.low_hz = value.clamp(40.0, 1200.0);
                true
            }
            1 => {
                self.high_hz = value.clamp(800.0, 12000.0);
                true
            }
            _ => false,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.low_hz),
            1 => Some(self.high_hz),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        for c in &mut self.ch {
            c.reset();
        }
        self.cur_low_hz = f64::from(self.low_hz);
        self.cur_high_hz = f64::from(self.high_hz);
        self.update_coeffs(self.cur_low_hz, self.cur_high_hz);
        self.gate.reset();
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        self.ch = previous.ch;
        self.cur_low_hz = previous.cur_low_hz;
        self.cur_high_hz = previous.cur_high_hz;
        self.update_coeffs(self.cur_low_hz, self.cur_high_hz);
        self.gate = previous.gate;
        true
    }

    pub fn process_split(
        &mut self,
        input: &[&[f32]],
        mut low_out: Option<&mut [&mut [f32]]>,
        mut mid_out: Option<&mut [&mut [f32]]>,
        mut high_out: Option<&mut [&mut [f32]]>,
    ) {
        let frames = input.first().map_or(0, |ch| ch.len());
        if frames == 0 {
            return;
        }
        let in_l = input[0];
        let in_r = if input.len() > 1 { input[1] } else { input[0] };

        let in_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        if self.gate.skip(in_peak) {
            let zero_band = |band: &mut Option<&mut [&mut [f32]]>| {
                if let Some(out) = band.as_deref_mut() {
                    for ch in out.iter_mut() {
                        let n = frames.min(ch.len());
                        ch[..n].fill(0.0);
                    }
                }
            };
            zero_band(&mut low_out);
            zero_band(&mut mid_out);
            zero_band(&mut high_out);
            if (self.cur_low_hz - f64::from(self.low_hz)).abs() > 1e-3
                || (self.cur_high_hz - f64::from(self.high_hz)).abs() > 1e-3
            {
                self.cur_low_hz = f64::from(self.low_hz);
                self.cur_high_hz = f64::from(self.high_hz);
                self.update_coeffs(self.cur_low_hz, self.cur_high_hz);
            }
            return;
        }

        let target_lo = f64::from(self.low_hz);
        let target_hi = f64::from(self.high_hz);
        let gliding = (self.cur_low_hz - target_lo).abs() > 0.05
            || (self.cur_high_hz - target_hi).abs() > 0.5;
        let mut out_peak = 0.0f32;

        for start in (0..frames).step_by(32) {
            let end = (start + 32).min(frames);
            if gliding {
                let step = 1.0 - (1.0 - self.smooth).powi((end - start) as i32);
                self.cur_low_hz += (target_lo - self.cur_low_hz) * step;
                self.cur_high_hz += (target_hi - self.cur_high_hz) * step;
                if (self.cur_low_hz - target_lo).abs() <= 0.05 {
                    self.cur_low_hz = target_lo;
                }
                if (self.cur_high_hz - target_hi).abs() <= 0.5 {
                    self.cur_high_hz = target_hi;
                }
                self.update_coeffs(self.cur_low_hz, self.cur_high_hz);
            }

            for i in start..end {
                let x = [f64::from(in_l[i]), f64::from(in_r[i])];
                let mut l_band = [0.0f32; 2];
                let mut m_band = [0.0f32; 2];
                let mut h_band = [0.0f32; 2];

                for c in 0..2 {
                    let st = &mut self.ch[c];
                    let lo1 = st.lp_lo[0].tick(x[c], &self.c_lp_lo);
                    let lo2 = st.lp_lo[1].tick(lo1, &self.c_lp_lo);
                    let lo_aligned = st.ap_lo_match_hi.tick(lo2, &self.c_ap_hi);

                    let mh1 = st.hp_lo[0].tick(x[c], &self.c_hp_lo);
                    let mh2 = st.hp_lo[1].tick(mh1, &self.c_hp_lo);

                    let mid1 = st.lp_hi[0].tick(mh2, &self.c_lp_hi);
                    let mid2 = st.lp_hi[1].tick(mid1, &self.c_lp_hi);

                    let hi1 = st.hp_hi[0].tick(mh2, &self.c_hp_hi);
                    let hi2 = st.hp_hi[1].tick(hi1, &self.c_hp_hi);

                    l_band[c] = lo_aligned as f32;
                    m_band[c] = mid2 as f32;
                    h_band[c] = hi2 as f32;
                    out_peak = out_peak
                        .max(l_band[c].abs())
                        .max(m_band[c].abs())
                        .max(h_band[c].abs());
                }

                if let Some(ref mut out) = low_out {
                    if !out.is_empty() && i < out[0].len() {
                        out[0][i] = l_band[0];
                    }
                    if out.len() > 1 && i < out[1].len() {
                        out[1][i] = l_band[1];
                    }
                }
                if let Some(ref mut out) = mid_out {
                    if !out.is_empty() && i < out[0].len() {
                        out[0][i] = m_band[0];
                    }
                    if out.len() > 1 && i < out[1].len() {
                        out[1][i] = m_band[1];
                    }
                }
                if let Some(ref mut out) = high_out {
                    if !out.is_empty() && i < out[0].len() {
                        out[0][i] = h_band[0];
                    }
                    if out.len() > 1 && i < out[1].len() {
                        out[1][i] = h_band[1];
                    }
                }
            }
        }

        let hidden = in_peak
            .max(out_peak)
            .max(self.ch[0].max_state())
            .max(self.ch[1].max_state());
        let memory = (0.15 * self.sample_rate) as usize;
        if self.gate.settle(hidden, frames, memory) {
            for c in &mut self.ch {
                c.reset();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lr4_bands_separate_frequencies_and_sum_flat() {
        let sr = 48_000.0;
        let mut split = MultibandSplit::new(sr, [220.0, 2800.0]);
        let frames = 4096;

        // Test 80 Hz -> mostly low, 900 Hz -> mostly mid, 8000 Hz -> mostly high
        for &(freq, expect_band) in &[(80.0f32, 0), (900.0f32, 1), (8000.0f32, 2)] {
            split.reset();
            let input: Vec<f32> = (0..frames)
                .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / sr).sin())
                .collect();
            let mut lo = vec![0.0f32; frames];
            let mut mid = vec![0.0f32; frames];
            let mut hi = vec![0.0f32; frames];
            {
                let mut l_s = [&mut lo[..]];
                let mut m_s = [&mut mid[..]];
                let mut h_s = [&mut hi[..]];
                split.process_split(&[&input], Some(&mut l_s), Some(&mut m_s), Some(&mut h_s));
            }
            let rms = |buf: &[f32]| -> f32 {
                let tail = &buf[frames / 2..];
                (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt()
            };
            let r = [rms(&lo), rms(&mid), rms(&hi)];
            assert!(
                r[expect_band] > 0.65,
                "freq {freq}: expected band {expect_band} dominant, got {r:?}"
            );
            // Sum of all three bands should preserve unity RMS (~0.707)
            let sum: Vec<f32> = (0..frames).map(|i| lo[i] + mid[i] + hi[i]).collect();
            let sum_rms = rms(&sum);
            assert!(
                (sum_rms - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.03,
                "freq {freq}: flat sum RMS should be ~0.707, got {sum_rms}"
            );
        }

        // Exact flat-magnitude sum right at BOTH crossover frequencies (220 Hz, 2800 Hz).
        for &xo_freq in &[220.0f32, 2800.0] {
            split.reset();
            let input: Vec<f32> = (0..8192)
                .map(|i| (2.0 * std::f32::consts::PI * xo_freq * i as f32 / sr).sin())
                .collect();
            let (mut lo, mut mid, mut hi) = (vec![0.0; 8192], vec![0.0; 8192], vec![0.0; 8192]);
            {
                let (mut ls, mut ms, mut hs) = ([&mut lo[..]], [&mut mid[..]], [&mut hi[..]]);
                split.process_split(&[&input], Some(&mut ls), Some(&mut ms), Some(&mut hs));
            }
            let tail = 4096..8192;
            let sum_rms = (tail
                .clone()
                .map(|i| {
                    let s = lo[i] + mid[i] + hi[i];
                    s * s
                })
                .sum::<f32>()
                / tail.len() as f32)
                .sqrt();
            let err_db = 20.0 * (sum_rms / std::f32::consts::FRAC_1_SQRT_2).log10();
            assert!(
                err_db.abs() < 0.05,
                "crossover {xo_freq} Hz sum error too high: {err_db:.4} dB"
            );
        }
    }
}
