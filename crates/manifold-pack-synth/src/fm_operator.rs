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
    dc_r: f32,
    dc_x: [f32; 2],
    dc_y: [f32; 2],
}

impl FmOperator {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let smooth = (1.0 - (-1.0 / (0.004 * sr)).exp()).clamp(1e-5, 1.0);
        let dc_r = (-TAU * 12.0 / sr).exp().clamp(0.95, 0.9999);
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

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.fb_prev1 = [0.0; 2];
        self.fb_prev2 = [0.0; 2];
        self.prev_sync = 0.0;
        self.prev_pm = [0.0; 2];
        self.decimator.reset();
        self.was_oversampled = false;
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
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            return;
        }

        let use_os4 = wf != 0
            || self.feedback > 1e-4
            || self.target[8] > 1e-4
            || sync.is_some()
            || (pm.is_some() && (self.pm_index > 1e-4 || self.target[7] > 1e-4));
        if use_os4 != self.was_oversampled {
            self.decimator.reset();
            self.was_oversampled = use_os4;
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
                let yl = out - self.dc_x[0] + self.dc_r * self.dc_y[0];
                self.dc_x[0] = out;
                self.dc_y[0] = yl;
                let yr = out - self.dc_x[1] + self.dc_r * self.dc_y[1];
                self.dc_x[1] = out;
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
            let [dl, dr] = self.decimator.process(sub);
            let yl = dl - self.dc_x[0] + self.dc_r * self.dc_y[0];
            self.dc_x[0] = dl;
            self.dc_y[0] = yl;
            let yr = dr - self.dc_x[1] + self.dc_r * self.dc_y[1];
            self.dc_x[1] = dr;
            self.dc_y[1] = yr;
            out_l[i] = yl;
            out_r[i] = yr;
        }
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
