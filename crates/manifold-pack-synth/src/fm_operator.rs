//! Composable Thru-Zero Linear PM / TX81Z FM Operator (`FmOperator`).
//!
//! Designed to be wired in ANY topology in a Manifold graph (2-op, 4-op, 6-op,
//! stacked, parallel, branched, or inside `feedbackZone`), rather than locking
//! users into a fixed algorithm chart.
//!
//! Features:
//! - 8 authentic Yamaha TX81Z waveforms (`Sine`, `HalfSine`, `AbsSine`,
//!   `QuarterSine`, `AltSine`, `Camel`, `SquareSine`, `LogSaw`), DC-compensated.
//! - Thru-zero linear phase modulation via audio input port 0 (`pm`), scaled by
//!   `pmIndex` (`0..12` rad).
//! - Rising zero-crossing hard sync via audio input port 1 (`sync`).
//! - Classic DX7 2-sample averaged self-PM feedback (`feedback` `0..1`) that
//!   suppresses Nyquist hunting so saw-to-noise self-modulation stays smooth.
//! - Ratio (`freqHz * ratio + detuneHz`) or Fixed frequency (`fixedHz`) mode.
//! - Zero heap allocations in `process`.

use manifold_node::oversample::Decimator4x;
use std::f32::consts::TAU;

pub const PARAM_COUNT: usize = 9;
pub const NUM_WAVEFORMS: usize = 8;

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    0.0,   // 0: waveform (0..7 TX81Z waveforms)
    220.0, // 1: freqHz (15..20000)
    1.0,   // 2: ratio (0.25..16.0)
    0.0,   // 3: detuneHz (-50..50)
    0.0,   // 4: fixedMode (0=Ratio, 1=Fixed)
    440.0, // 5: fixedHz (1..16000)
    0.8,   // 6: level (0..2)
    1.0,   // 7: pmIndex (0..12 rad)
    0.0,   // 8: feedback (0..1 DX7 2-sample averaged self-PM)
];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let idx = id as usize;
    if idx >= PARAM_COUNT {
        return false;
    }
    params[idx] = match id {
        0 => value.round().clamp(0.0, (NUM_WAVEFORMS - 1) as f32),
        1 => value.clamp(15.0, 20_000.0),
        2 => value.clamp(0.25, 16.0),
        3 => value.clamp(-50.0, 50.0),
        4 => {
            if value >= 0.5 {
                1.0
            } else {
                0.0
            }
        }
        5 => value.clamp(1.0, 16_000.0),
        6 => value.clamp(0.0, 2.0),
        7 => value.clamp(0.0, 12.0),
        8 => value.clamp(0.0, 1.0),
        _ => return false,
    };
    true
}

/// Evaluate one of the 8 classic Yamaha TX81Z waveforms at normalized phase `p` in `[0, 1)`.
/// Rectified / half-cycle shapes subtract their analytical DC mean so they do not
/// introduce DC offsets into downstream FM operators or filters.
#[inline]
fn eval_tx81z(waveform: usize, phase: f32) -> f32 {
    let p = manifold_node::dsp_math::wrap_unit_f32(phase);
    match waveform {
        // W1: Pure sine
        0 => (TAU * p).sin(),
        // W2: Half-sine (positive arch on [0, 0.5), 0 on [0.5, 1)), DC = 1/pi
        1 => {
            let raw = if p < 0.5 { (TAU * p).sin() } else { 0.0 };
            (raw - std::f32::consts::FRAC_1_PI) * 1.45
        }
        // W3: Full-wave rectified sine |sin(2pi*p)|, DC = 2/pi
        2 => ((TAU * p).sin().abs() - 2.0 * std::f32::consts::FRAC_1_PI) * 1.65,
        // W4: Quarter-wave arches on [0, 0.25) and [0.5, 0.75), DC = 1/pi
        3 => {
            let raw = if p < 0.25 || (0.5..0.75).contains(&p) {
                (TAU * p).sin().abs()
            } else {
                0.0
            };
            (raw - std::f32::consts::FRAC_1_PI) * 1.55
        }
        // W5: Double-frequency sine on first half, silence on second half (zero DC)
        4 => {
            if p < 0.5 {
                (2.0 * TAU * p).sin()
            } else {
                0.0
            }
        }
        // W6: Double-frequency rectified twin peaks ("camel") on first half, DC = 1/pi
        5 => {
            let raw = if p < 0.5 {
                (2.0 * TAU * p).sin().abs()
            } else {
                0.0
            };
            (raw - std::f32::consts::FRAC_1_PI) * 1.55
        }
        // W7: Alternating rectified sine (first half positive, second half negative)
        6 => {
            let s = (2.0 * TAU * p).sin().abs();
            if p < 0.5 { s } else { -s }
        }
        // W8: Smooth log-saw / rounded ramp-sine hybrid (TX81Z-inspired brassy edge)
        _ => {
            // 1.0 / tanh(2.2)
            const INV_TANH_2_2: f32 = 1.024_860_4;
            let ramp = 1.0 - 2.0 * p;
            let shaped = manifold_node::dsp_math::fast_tanh(ramp * 2.2) * INV_TANH_2_2;
            let soft = (TAU * p).sin();
            0.72 * shaped + 0.28 * soft
        }
    }
}

pub struct FmOperator {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    freq_hz: f32,
    ratio: f32,
    detune_hz: f32,
    fixed_hz: f32,
    level: f32,
    pm_index: f32,
    feedback: f32,
    smooth: f32,
    phase: f64,
    fb_prev1: [f32; 2],
    fb_prev2: [f32; 2],
    prev_sync: f32,
    prev_pm: [f32; 2],
    decimator: Decimator4x,
    was_oversampled: bool,
    has_output: bool,
    os4_fade_remaining: u32,
    os4_fade_len: u32,
    os4_fade_fill: u32,
    os4_fade_phase: f64,
    dc_r: f32,
    dc_x: [f32; 2],
    dc_y: [f32; 2],
}

impl FmOperator {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let smooth = (1.0 - (-1.0 / (0.004 * sr)).exp()).clamp(1e-5, 1.0);
        let dc_r = (-TAU * 12.0 / sr).exp().clamp(0.95, 0.9999);
        // 24-sample fill guard lets the 18-sample 4x half-band decimator fill
        // completely before a ~2 ms 1x->4x crossfade engages on mid-note switch-on.
        let os4_fade_fill = 24u32;
        let os4_fade_ramp = ((sr * 0.002).round() as u32).max(16);
        let os4_fade_len = os4_fade_fill + os4_fade_ramp;
        let mut target = DEFAULTS;
        for (i, &v) in initial.iter().enumerate() {
            let _ = set_value(&mut target, i as u32, v);
        }
        Self {
            sample_rate: sr,
            target,
            freq_hz: target[1],
            ratio: target[2],
            detune_hz: target[3],
            fixed_hz: target[5],
            level: target[6],
            pm_index: target[7],
            feedback: target[8],
            smooth,
            phase: 0.0,
            fb_prev1: [0.0; 2],
            fb_prev2: [0.0; 2],
            prev_sync: 0.0,
            prev_pm: [0.0; 2],
            decimator: Decimator4x::new(),
            was_oversampled: false,
            has_output: false,
            os4_fade_remaining: 0,
            os4_fade_len,
            os4_fade_fill,
            os4_fade_phase: 0.0,
            dc_r,
            dc_x: [0.0; 2],
            dc_y: [0.0; 2],
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    /// Whether audio input port 0 (`pm`) currently affects output (`pmIndex > 0`).
    #[inline]
    pub fn uses_pm_input(&self) -> bool {
        self.pm_index > 1e-6 || self.target[7] > 1e-6
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.fb_prev1 = [0.0; 2];
        self.fb_prev2 = [0.0; 2];
        self.prev_sync = 0.0;
        self.prev_pm = [0.0; 2];
        self.decimator.reset();
        self.was_oversampled = false;
        self.has_output = false;
        self.os4_fade_remaining = 0;
        self.os4_fade_phase = 0.0;
        self.dc_x = [0.0; 2];
        self.dc_y = [0.0; 2];
        self.freq_hz = self.target[1];
        self.ratio = self.target[2];
        self.detune_hz = self.target[3];
        self.fixed_hz = self.target[5];
        self.level = self.target[6];
        self.pm_index = self.target[7];
        self.feedback = self.target[8];
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        self.phase = previous.phase;
        self.fb_prev1 = previous.fb_prev1;
        self.fb_prev2 = previous.fb_prev2;
        self.prev_sync = previous.prev_sync;
        self.prev_pm = previous.prev_pm;
        self.decimator = previous.decimator;
        self.was_oversampled = previous.was_oversampled;
        self.has_output = previous.has_output;
        self.os4_fade_remaining = previous.os4_fade_remaining;
        self.os4_fade_phase = previous.os4_fade_phase;
        self.freq_hz = previous.freq_hz;
        self.ratio = previous.ratio;
        self.detune_hz = previous.detune_hz;
        self.fixed_hz = previous.fixed_hz;
        self.level = previous.level;
        self.pm_index = previous.pm_index;
        self.feedback = previous.feedback;
        self.dc_x = previous.dc_x;
        self.dc_y = previous.dc_y;
        true
    }

    pub fn process_planar(
        &mut self,
        pm: Option<[&[f32]; 2]>,
        sync: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
    ) {
        let frames = output[0].len().min(output[1].len());
        let [out_l, out_r] = output;
        let wf = (self.target[0].round() as usize).min(NUM_WAVEFORMS - 1);
        let fixed_mode = self.target[4] >= 0.5;
        let inv_sr = 1.0 / f64::from(self.sample_rate);
        let inv_tau = 1.0 / TAU;
        let max_f = self.sample_rate * 0.45;

        // Silent idle fast path: keep phase coherent without running waveform math.
        if self.level <= 1e-6 && self.target[6] <= 1e-6 && sync.is_none() {
            let op_freq = if fixed_mode {
                self.target[5]
            } else {
                (self.target[1] * self.target[2] + self.target[3]).clamp(0.1, max_f)
            };
            self.freq_hz = self.target[1];
            self.ratio = self.target[2];
            self.detune_hz = self.target[3];
            self.fixed_hz = self.target[5];
            self.level = self.target[6];
            self.pm_index = self.target[7];
            self.feedback = self.target[8];
            self.phase = manifold_node::dsp_math::wrap_unit_f64(
                self.phase + f64::from(op_freq) * frames as f64 * inv_sr,
            );
            self.dc_x = [0.0; 2];
            self.dc_y = [0.0; 2];
            if self.was_oversampled {
                self.decimator.reset();
                self.was_oversampled = false;
            }
            self.has_output = false;
            self.os4_fade_remaining = 0;
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            return;
        }

        let os4_wanted = wf != 0
            || self.feedback > 1e-4
            || self.target[8] > 1e-4
            || sync.is_some()
            || (pm.is_some() && (self.pm_index > 1e-6 || self.target[7] > 1e-6));
        // Latch the 4x path once engaged until the idle fast path or reset()
        // clears it. When engaging 4x mid-note after playing on the 1x sine
        // path, let the decimator fill and crossfade cleanly from 1x to 4x.
        let use_os4 = os4_wanted || self.was_oversampled;
        if use_os4 && !self.was_oversampled {
            self.decimator.reset();
            if self.has_output {
                self.os4_fade_remaining = self.os4_fade_len;
                self.os4_fade_phase = self.phase;
            }
            self.was_oversampled = true;
        }
        if frames > 0 {
            self.has_output = true;
        }

        let mono_eval = pm.is_none()
            && (self.fb_prev1[0] - self.fb_prev1[1]).abs() < 1e-7
            && (self.fb_prev2[0] - self.fb_prev2[1]).abs() < 1e-7;

        let inv_sr4 = inv_sr * 0.25;
        for i in 0..frames {
            self.freq_hz += (self.target[1] - self.freq_hz) * self.smooth;
            self.ratio += (self.target[2] - self.ratio) * self.smooth;
            self.detune_hz += (self.target[3] - self.detune_hz) * self.smooth;
            self.fixed_hz += (self.target[5] - self.fixed_hz) * self.smooth;
            self.level += (self.target[6] - self.level) * self.smooth;
            self.pm_index += (self.target[7] - self.pm_index) * self.smooth;
            self.feedback += (self.target[8] - self.feedback) * self.smooth;

            let sync_reset = if let Some([sync_l, _]) = sync {
                let s = sync_l.get(i).copied().unwrap_or(0.0);
                let triggered = self.prev_sync <= 0.0 && s > 0.0;
                self.prev_sync = s;
                triggered
            } else {
                false
            };

            let op_freq = if fixed_mode {
                self.fixed_hz
            } else {
                (self.freq_hz * self.ratio + self.detune_hz).clamp(0.1, max_f)
            };

            if !use_os4 {
                if sync_reset {
                    self.phase = 0.0;
                }
                let raw = eval_tx81z(0, self.phase as f32);
                self.fb_prev2 = self.fb_prev1;
                self.fb_prev1 = [raw, raw];
                let out = raw * self.level;
                let yl = manifold_node::dsp_math::flush_denormal(
                    out - self.dc_x[0] + self.dc_r * self.dc_y[0],
                );
                self.dc_x[0] = manifold_node::dsp_math::flush_denormal(out);
                self.dc_y[0] = yl;
                let yr = manifold_node::dsp_math::flush_denormal(
                    out - self.dc_x[1] + self.dc_r * self.dc_y[1],
                );
                self.dc_x[1] = manifold_node::dsp_math::flush_denormal(out);
                self.dc_y[1] = yr;
                out_l[i] = yl;
                out_r[i] = yr;
                self.phase = manifold_node::dsp_math::wrap_unit_f64(
                    self.phase + f64::from(op_freq) * inv_sr,
                );
                continue;
            }

            // High-register feedback taper prevents >96 kHz harmonic foldback at C6..C7
            // while keeping full DX7 sawtooth brightness across bass through upper-mid registers.
            let fb_taper = 1.0 - ((op_freq / self.sample_rate - 0.009) * 20.0).clamp(0.0, 0.74);
            let fb_scale = self.feedback * 0.48 * fb_taper;
            let (pm_l, pm_r) = match pm {
                Some([a, b]) => (
                    a.get(i).copied().unwrap_or(0.0),
                    b.get(i).copied().unwrap_or(0.0),
                ),
                None => (0.0, 0.0),
            };
            let pm_scale = self.pm_index * inv_tau;
            let pm_start = self.prev_pm;
            let pm_delta = [pm_l - pm_start[0], pm_r - pm_start[1]];
            self.prev_pm = [pm_l, pm_r];
            let level = self.level;

            let mut sub = [[0.0f32; 2]; 4];
            for (step, slot) in sub.iter_mut().enumerate() {
                if step == 0 && sync_reset {
                    self.phase = 0.0;
                }
                let base_p = self.phase as f32;
                if mono_eval {
                    let fb = fb_scale * 0.5 * (self.fb_prev1[0] + self.fb_prev2[0]);
                    let raw = eval_tx81z(wf, base_p + fb);
                    self.fb_prev2 = self.fb_prev1;
                    self.fb_prev1 = [raw, raw];
                    let out = raw * level;
                    *slot = [out, out];
                } else {
                    let frac = (step + 1) as f32 * 0.25;
                    let pml = pm_start[0] + pm_delta[0] * frac;
                    let pmr = pm_start[1] + pm_delta[1] * frac;
                    let fb_l = fb_scale * 0.5 * (self.fb_prev1[0] + self.fb_prev2[0]);
                    let fb_r = fb_scale * 0.5 * (self.fb_prev1[1] + self.fb_prev2[1]);

                    let raw_l = eval_tx81z(wf, base_p + pml * pm_scale + fb_l);
                    let raw_r = eval_tx81z(wf, base_p + pmr * pm_scale + fb_r);

                    self.fb_prev2[0] = self.fb_prev1[0];
                    self.fb_prev1[0] = raw_l;
                    self.fb_prev2[1] = self.fb_prev1[1];
                    self.fb_prev1[1] = raw_r;

                    *slot = [raw_l * level, raw_r * level];
                }
                self.phase = manifold_node::dsp_math::wrap_unit_f64(
                    self.phase + f64::from(op_freq) * inv_sr4,
                );
            }
            let [dl_raw, dr_raw] = self.decimator.process(sub);
            let (dl, dr) = if self.os4_fade_remaining > 0 {
                let raw_1x = eval_tx81z(0, self.os4_fade_phase as f32) * level;
                self.os4_fade_phase = manifold_node::dsp_math::wrap_unit_f64(
                    self.os4_fade_phase + f64::from(op_freq) * inv_sr,
                );
                let ramp_len = self.os4_fade_len.saturating_sub(self.os4_fade_fill).max(1);
                let mix4 = if self.os4_fade_remaining > ramp_len {
                    0.0
                } else {
                    1.0 - (self.os4_fade_remaining as f32 / ramp_len as f32)
                };
                self.os4_fade_remaining -= 1;
                (
                    manifold_node::dsp_math::flush_denormal(raw_1x * (1.0 - mix4) + dl_raw * mix4),
                    manifold_node::dsp_math::flush_denormal(raw_1x * (1.0 - mix4) + dr_raw * mix4),
                )
            } else {
                (
                    manifold_node::dsp_math::flush_denormal(dl_raw),
                    manifold_node::dsp_math::flush_denormal(dr_raw),
                )
            };
            let yl = manifold_node::dsp_math::flush_denormal(
                dl - self.dc_x[0] + self.dc_r * self.dc_y[0],
            );
            self.dc_x[0] = dl;
            self.dc_y[0] = yl;
            let yr = manifold_node::dsp_math::flush_denormal(
                dr - self.dc_x[1] + self.dc_r * self.dc_y[1],
            );
            self.dc_x[1] = dr;
            self.dc_y[1] = yr;
            out_l[i] = yl;
            out_r[i] = yr;
        }
        self.freq_hz = manifold_node::dsp_math::flush_denormal(self.freq_hz);
        self.ratio = manifold_node::dsp_math::flush_denormal(self.ratio);
        self.detune_hz = manifold_node::dsp_math::flush_denormal(self.detune_hz);
        self.fixed_hz = manifold_node::dsp_math::flush_denormal(self.fixed_hz);
        self.level = manifold_node::dsp_math::flush_denormal(self.level);
        self.pm_index = manifold_node::dsp_math::flush_denormal(self.pm_index);
        self.feedback = manifold_node::dsp_math::flush_denormal(self.feedback);
        self.dc_x[0] = manifold_node::dsp_math::flush_denormal(self.dc_x[0]);
        self.dc_x[1] = manifold_node::dsp_math::flush_denormal(self.dc_x[1]);
        self.dc_y[0] = manifold_node::dsp_math::flush_denormal(self.dc_y[0]);
        self.dc_y[1] = manifold_node::dsp_math::flush_denormal(self.dc_y[1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dft_mag(buf: &[f32], freq_hz: f32, sr: f32) -> f32 {
        let n = buf.len();
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (k, &s) in buf.iter().enumerate() {
            let w = 0.5 * (1.0 - (2.0 * std::f64::consts::PI * k as f64 / n as f64).cos());
            let ang = 2.0 * std::f64::consts::PI * f64::from(freq_hz) * k as f64 / f64::from(sr);
            re += f64::from(s) * w * ang.cos();
            im -= f64::from(s) * w * ang.sin();
        }
        (re * re + im * im).sqrt() as f32
    }

    #[test]
    fn thru_zero_pm_produces_exact_fm_sidebands_and_dx_feedback_is_stable() {
        let sr = 48_000.0;
        let n = 4096;
        // Modulator at 220 Hz (ratio 1), carrier at 440 Hz (ratio 2) with pmIndex = 2.0
        let mut mod_init = DEFAULTS;
        mod_init[1] = 220.0;
        mod_init[6] = 1.0;
        let mut modulator = FmOperator::new(sr, mod_init);
        let (mut ml, mut mr) = (vec![0.0f32; n], vec![0.0f32; n]);
        modulator.process_planar(None, None, [&mut ml, &mut mr]);

        let mut car_init = DEFAULTS;
        car_init[1] = 220.0;
        car_init[2] = 2.0; // 440 Hz carrier
        car_init[6] = 1.0;
        car_init[7] = 2.0; // pmIndex = 2 rad
        let mut carrier = FmOperator::new(sr, car_init);
        let (mut cl, mut cr) = (vec![0.0f32; n], vec![0.0f32; n]);
        carrier.process_planar(Some([&ml, &mr]), None, [&mut cl, &mut cr]);

        let slice = &cl[1024..];
        let sideband_hi = dft_mag(slice, 660.0, sr); // fc + fm
        let sideband_lo = dft_mag(slice, 220.0, sr); // fc - fm
        let non_harmonic = dft_mag(slice, 530.0, sr);
        assert!(
            sideband_hi > non_harmonic * 50.0 && sideband_lo > non_harmonic * 50.0,
            "FM sidebands at 220/660 Hz must dominate: lo={sideband_lo}, hi={sideband_hi}, noise={non_harmonic}"
        );

        // Max DX feedback = 1.0 stays bounded and produces rich harmonics
        let mut fb_init = DEFAULTS;
        fb_init[1] = 220.0;
        fb_init[6] = 1.0;
        fb_init[8] = 1.0;
        let mut fb_op = FmOperator::new(sr, fb_init);
        let (mut fl, mut fr) = (vec![0.0f32; n], vec![0.0f32; n]);
        fb_op.process_planar(None, None, [&mut fl, &mut fr]);
        assert!(fl.iter().all(|s| s.is_finite() && s.abs() <= 1.5));
        let h2 = dft_mag(&fl[1024..], 440.0, sr);
        let h3 = dft_mag(&fl[1024..], 660.0, sr);
        assert!(
            h2 > 50.0 && h3 > 30.0,
            "Self-PM feedback must generate rich harmonics cleanly: h2={h2}, h3={h3}"
        );
    }

    #[test]
    fn all_tx81z_waveforms_and_hard_sync_work_cleanly() {
        let sr = 48_000.0;
        let n = 2048;
        for wf in 0..NUM_WAVEFORMS {
            let mut init = DEFAULTS;
            init[0] = wf as f32;
            init[1] = 330.0;
            init[6] = 1.0;
            let mut op = FmOperator::new(sr, init);
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            op.process_planar(None, None, [&mut l, &mut r]);
            let rms = (l.iter().map(|s| s * s).sum::<f32>() / n as f32).sqrt();
            let dc = l.iter().sum::<f32>() / n as f32;
            assert!(
                rms > 0.25 && dc.abs() < 0.08 && l.iter().all(|s| s.is_finite()),
                "TX81Z waveform {wf} failed sanity: rms={rms}, dc={dc}"
            );
        }

        // Hard sync: slave at 495 Hz synced to master at 110 Hz locks pitch to 110 Hz multiples
        let master: Vec<f32> = (0..4096)
            .map(|i| (TAU * 110.0 * i as f32 / sr).sin())
            .collect();
        let mut init = DEFAULTS;
        init[1] = 495.0;
        init[6] = 1.0;
        let mut slave = FmOperator::new(sr, init);
        let (mut l, mut r) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        slave.process_planar(None, Some([&master, &master]), [&mut l, &mut r]);
        let synced_f0 = dft_mag(&l[1024..], 110.0, sr);
        assert!(
            synced_f0 > 10.0,
            "Hard sync must inject master 110 Hz fundamental energy: {synced_f0}"
        );
    }

    #[test]
    fn feedback_and_pm_sweeps_stay_click_free_across_os4_threshold() {
        let sr = 48_000.0;
        let block = 64usize;
        let blocks = 96usize;
        let frames = block * blocks;
        let max_step_near = |signal: &[f32], switch_at: usize| -> f32 {
            let start = switch_at.saturating_sub(4 * block);
            let end = (switch_at + 4 * block).min(signal.len() - 1);
            let mut max_step = 0.0f32;
            for i in (start + 1)..=end {
                max_step = max_step.max((signal[i] - signal[i - 1]).abs());
            }
            max_step
        };

        // 1. Feedback sweep 0.5 -> 0.0 mid-note must not reset the decimator.
        let mut fb_init = DEFAULTS;
        fb_init[1] = 220.0;
        fb_init[6] = 1.0;
        fb_init[8] = 0.5;
        let mut fb_op = FmOperator::new(sr, fb_init);
        let (mut fb_left, mut fb_right) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        for b in 0..blocks {
            let range = b * block..(b + 1) * block;
            if b == 8 {
                fb_op.set_parameter(8, 0.0);
            }
            fb_op.process_planar(
                None,
                None,
                [&mut fb_left[range.clone()], &mut fb_right[range]],
            );
        }
        let switch_frames = (1e-4f32 / 0.5).ln() / (1.0 - fb_op.smooth).ln();
        let switch_block = ((switch_frames / block as f32).ceil() as usize).max(1);
        let switch_at = (8 + switch_block) * block;
        assert!(
            max_step_near(&fb_left, switch_at) < 0.05,
            "feedback sweep caused a phase/click jump: step={}",
            max_step_near(&fb_left, switch_at)
        );
        assert!(
            max_step_near(&fb_right, switch_at) < 0.05,
            "feedback sweep caused a right-channel click jump: step={}",
            max_step_near(&fb_right, switch_at)
        );

        // 2. PM-index sweep 0.5 -> 0.0 with a patched modulator must not reset it either.
        let modulator: Vec<f32> = (0..frames)
            .map(|i| 0.5 * (TAU * 137.0 * i as f32 / sr).sin())
            .collect();
        let mut pm_init = DEFAULTS;
        pm_init[1] = 220.0;
        pm_init[6] = 1.0;
        pm_init[7] = 0.5;
        let mut pm_op = FmOperator::new(sr, pm_init);
        let (mut pm_left, mut pm_right) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        for b in 0..blocks {
            let range = b * block..(b + 1) * block;
            if b == 8 {
                pm_op.set_parameter(7, 0.0);
            }
            pm_op.process_planar(
                Some([&modulator[range.clone()], &modulator[range.clone()]]),
                None,
                [&mut pm_left[range.clone()], &mut pm_right[range]],
            );
        }
        for threshold in [1e-4f32, 1e-6f32] {
            let pm_switch_frames = (threshold / 0.5).ln() / (1.0 - pm_op.smooth).ln();
            let pm_switch_block = ((pm_switch_frames / block as f32).ceil() as usize).max(1);
            let pm_switch_at = (8 + pm_switch_block) * block;
            assert!(
                max_step_near(&pm_left, pm_switch_at) < 0.05,
                "pmIndex sweep across {threshold} caused a phase/click jump: step={}",
                max_step_near(&pm_left, pm_switch_at)
            );
            assert!(
                max_step_near(&pm_right, pm_switch_at) < 0.05,
                "pmIndex sweep across {threshold} caused a right-channel click jump: step={}",
                max_step_near(&pm_right, pm_switch_at)
            );
        }

        // 3. Feedback sweep 0.0 -> 0.5 mid-note (1x -> 4x switch-on) must crossfade cleanly
        // without adding any click above an operator already running on the 4x path.
        let mut up_init = DEFAULTS;
        up_init[1] = 220.0;
        up_init[6] = 1.0;
        up_init[8] = 0.0;
        let mut up_op = FmOperator::new(sr, up_init);
        let mut ref_init = up_init;
        ref_init[8] = 2e-4; // starts directly on 4x path
        let mut ref_op = FmOperator::new(sr, ref_init);
        let (mut up_left, mut up_right) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        let (mut ref_left, mut ref_right) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        for b in 0..blocks {
            let range = b * block..(b + 1) * block;
            if b == 8 {
                up_op.set_parameter(8, 0.5);
                ref_op.set_parameter(8, 0.5);
            }
            up_op.process_planar(
                None,
                None,
                [&mut up_left[range.clone()], &mut up_right[range.clone()]],
            );
            ref_op.process_planar(
                None,
                None,
                [&mut ref_left[range.clone()], &mut ref_right[range]],
            );
        }
        let up_step_l = max_step_near(&up_left, 8 * block);
        let up_step_r = max_step_near(&up_right, 8 * block);
        let ref_step_l = max_step_near(&ref_left, 8 * block);
        // Immediate switch window (around block 8 handoff + decimator fill)
        let mut handoff_step = 0.0f32;
        for i in (8 * block - 4)..=(8 * block + 48) {
            handoff_step = handoff_step.max((up_left[i] - up_left[i - 1]).abs());
        }
        assert!(
            handoff_step < 0.05 && up_step_l <= ref_step_l + 0.02 && up_step_r <= ref_step_l + 0.02,
            "mid-note 1x->4x feedback sweep clicked: handoff={handoff_step}, left={up_step_l}, right={up_step_r}, ref={ref_step_l}"
        );

        // 4. Live-state transfer on a sounding oversampled operator must be sample-continuous.
        let mut live_init = DEFAULTS;
        live_init[1] = 220.0;
        live_init[6] = 1.0;
        live_init[8] = 0.4;
        let mut orig = FmOperator::new(sr, live_init);
        let (mut al, mut ar) = (vec![0.0f32; 256], vec![0.0f32; 256]);
        orig.process_planar(None, None, [&mut al, &mut ar]);
        let mut next = FmOperator::new(sr, live_init);
        assert!(next.transfer_state_from(&orig));
        let (mut bl, mut br) = (vec![0.0f32; 128], vec![0.0f32; 128]);
        let (mut cl, mut cr) = (vec![0.0f32; 128], vec![0.0f32; 128]);
        orig.process_planar(None, None, [&mut bl, &mut br]);
        next.process_planar(None, None, [&mut cl, &mut cr]);
        assert_eq!(bl, cl, "oversampled live-state transfer diverged on left");
        assert_eq!(br, cr, "oversampled live-state transfer diverged on right");

        // 5. Smoothers decaying to zero must flush denormals cleanly at block end.
        let mut decay_init = DEFAULTS;
        decay_init[1] = 220.0;
        decay_init[3] = 10.0;
        decay_init[6] = 1.0;
        decay_init[7] = 1.0;
        decay_init[8] = 0.5;
        let mut decay_op = FmOperator::new(sr, decay_init);
        decay_op.set_parameter(3, 0.0);
        decay_op.set_parameter(7, 0.0);
        decay_op.set_parameter(8, 0.0);
        let (mut dl, mut dr) = (vec![0.0f32; 128], vec![0.0f32; 128]);
        for _ in 0..200 {
            decay_op.process_planar(None, None, [&mut dl, &mut dr]);
        }
        for (name, val) in [
            ("detune_hz", decay_op.detune_hz),
            ("pm_index", decay_op.pm_index),
            ("feedback", decay_op.feedback),
        ] {
            assert!(
                val == 0.0 || val.abs() >= 1e-20,
                "FM smoother {name} stuck in denormal range: {val:e}"
            );
        }
    }

    #[test]
    fn high_feedback_rectified_waveforms_block_dc_and_reset_is_deterministic() {
        let sr = 48_000.0;
        let n = 24_000;
        let pm: Vec<f32> = (0..n)
            .map(|i| (TAU * 137.0 * i as f32 / sr).sin())
            .collect();
        for wf in [2.0f32, 4.0f32] {
            let mut init = DEFAULTS;
            init[0] = wf;
            init[1] = 220.0;
            init[6] = 1.0;
            init[7] = 5.237;
            init[8] = 0.954;
            let mut op = FmOperator::new(sr, init);
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            op.process_planar(Some([&pm, &pm]), None, [&mut l, &mut r]);
            let tail = &l[12_000..];
            let mean = tail.iter().copied().sum::<f32>() / tail.len() as f32;
            let rms = (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt();
            assert!(
                rms > 0.1 && mean.abs() < 0.02,
                "FM wf={wf} DC too high: mean={mean}, rms={rms}"
            );

            // Reset must clear DC blocker state for bit-exact replay against a fresh instance.
            op.reset();
            let mut fresh = FmOperator::new(sr, init);
            let (mut al, mut ar) = (vec![0.0f32; 2048], vec![0.0f32; 2048]);
            let (mut bl, mut br) = (vec![0.0f32; 2048], vec![0.0f32; 2048]);
            op.process_planar(Some([&pm[..2048], &pm[..2048]]), None, [&mut al, &mut ar]);
            fresh.process_planar(Some([&pm[..2048], &pm[..2048]]), None, [&mut bl, &mut br]);
            assert_eq!(al, bl);
            assert_eq!(ar, br);
        }
    }
}
