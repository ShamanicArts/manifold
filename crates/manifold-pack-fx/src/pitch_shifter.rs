//! Time-domain pitch shifter with waveform-aligned splices.
//!
//! The reader itself lives in [`crate::splicer`]; this node adds the band limit
//! that keeps upward shifts alias-free, pitched feedback and the dry/wet mix.

use crate::ring::{Clock, Ring};
use crate::splicer::{BandLimiter, Splicer};
use crate::tail::{SleepGate, TailFlusher, block_peak, glide, glide_coefficient, soft_ceiling};
use manifold_node::dsp_math::fast_exp2;

pub const PARAM_COUNT: usize = 4;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 80.0, 0.0, 1.0];
const LIMITS: [(f32, f32); PARAM_COUNT] = [(-24.0, 24.0), (20.0, 200.0), (0.0, 0.95), (0.0, 1.0)];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    let Some(&(low, high)) = LIMITS.get(id as usize) else {
        return false;
    };
    if !value.is_finite() {
        return false;
    }
    params[id as usize] = value.clamp(low, high);
    true
}

pub struct PitchShifter {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    rings: [Ring; 2],
    clock: Clock,
    splicer: Splicer,
    band_limit: BandLimiter,
    fb_dc_r: f32,
    fb_dc_x: [f32; 2],
    fb_dc_y: [f32; 2],
    gate: SleepGate,
    dormant_bypass: bool,
    flusher: TailFlusher,
}

impl PitchShifter {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let longest_window = LIMITS[1].1 * 0.001 * rate;
        let reach = Splicer::headroom(rate, longest_window, 4.0, longest_window);
        let fb_dc_r = (-std::f32::consts::TAU * 15.0 / rate)
            .exp()
            .clamp(0.95, 0.9999);
        Self {
            sample_rate: rate,
            target,
            current: target,
            smooth: glide_coefficient(rate, 0.01),
            rings: [Ring::new(reach), Ring::new(reach)],
            clock: Clock::default(),
            splicer: Splicer::new(rate, reach),
            band_limit: BandLimiter::new(rate),
            fb_dc_r,
            fb_dc_x: [0.0; 2],
            fb_dc_y: [0.0; 2],
            gate: SleepGate::new(),
            dormant_bypass: false,
            flusher: TailFlusher::new(),
        }
    }

    /// Arm a click-free ~3 ms wet fade-out followed by an atomic O(1) ring/splicer clear.
    pub fn trigger_clear_tail(&mut self) {
        self.flusher.arm(self.sample_rate);
    }

    fn clear_history(&mut self) {
        self.clock.clear();
        for ring in &mut self.rings {
            ring.seal(self.clock);
        }
        self.splicer.reset();
        self.band_limit.reset();
        self.fb_dc_x = [0.0; 2];
        self.fb_dc_y = [0.0; 2];
        self.gate.reset();
    }

    pub fn reset(&mut self) {
        self.reset_to(self.target);
    }

    pub fn reset_to(&mut self, params: [f32; PARAM_COUNT]) {
        self.target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut self.target, id as u32, value);
        }
        self.current = self.target;
        self.clear_history();
        self.dormant_bypass = false;
        self.flusher.reset();
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let dormant = !self.flusher.is_active()
            && self.target[3] <= 1.0e-4
            && self.current[3] <= 1.0e-4
            && self.target[2] <= 1.0e-4
            && self.current[2] <= 1.0e-4;
        if dormant != self.dormant_bypass {
            self.clear_history();
            self.dormant_bypass = dormant;
        }
        if dormant {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            return;
        }
        let input_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        if !self.flusher.is_active() && self.gate.skip(input_peak) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.current = self.target;
            return;
        }
        let gliding = self.current != self.target;
        let mut ratio = 2.0_f32.powf(self.current[0] * (1.0 / 12.0));
        self.band_limit.set_ratio(ratio);
        let mut activity = input_peak;
        for frame in 0..frames {
            if gliding {
                for id in 0..PARAM_COUNT {
                    glide(&mut self.current[id], self.target[id], self.smooth, 1e-5);
                }
                ratio = fast_exp2(self.current[0] * (1.0 / 12.0));
            }
            let [_, window_ms, feedback, mix] = self.current;
            let window = window_ms * 0.001 * self.sample_rate;
            let wet = self
                .splicer
                .read(&self.rings, self.clock, ratio, window, window);
            let dry = [in_l[frame], in_r[frame]];
            let mut wet_clean = [0.0f32; 2];
            for channel in 0..2 {
                let fb_in = wet[channel];
                let clean = fb_in - self.fb_dc_x[channel] + self.fb_dc_r * self.fb_dc_y[channel];
                self.fb_dc_x[channel] = fb_in;
                self.fb_dc_y[channel] = clean;
                wet_clean[channel] = clean;
            }
            let (flush_scale, flush_done) = self.flusher.step();
            let wet_out = [wet_clean[0] * flush_scale, wet_clean[1] * flush_scale];
            if flush_done {
                self.clear_history();
            } else {
                let mut mono = 0.0;
                for channel in 0..2 {
                    let fed = soft_ceiling(dry[channel] + wet_clean[channel] * feedback, 1.5, 3.0);
                    let limited = self.band_limit.process(channel, fed);
                    self.rings[channel].put(self.clock, limited);
                    mono += limited;
                }
                self.splicer.feed(mono);
                self.clock.advance(1);
            }
            out_l[frame] = dry[0] + (wet_out[0] - dry[0]) * mix;
            out_r[frame] = dry[1] + (wet_out[1] - dry[1]) * mix;
            activity = activity.max(wet_out[0].abs().max(wet_out[1].abs()));
        }
        self.fb_dc_y[0] = manifold_node::dsp_math::flush_denormal(self.fb_dc_y[0]);
        self.fb_dc_y[1] = manifold_node::dsp_math::flush_denormal(self.fb_dc_y[1]);
        let memory = self.rings[0].max_delay() as usize;
        if !self.flusher.is_active() && self.gate.settle(activity, frames, memory) {
            self.clear_history();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dormant_bypass_discards_old_delay_history() {
        let mut node = PitchShifter::new(48_000.0, [12.0, 40.0, 0.0, 1.0]);
        let source = [0.3; 128];
        let silence = [0.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        node.process_planar([&source, &source], [&mut left, &mut right]);
        node.reset_to([12.0, 40.0, 0.0, 0.0]);
        node.process_planar([&silence, &silence], [&mut left, &mut right]);
        assert_eq!(left, silence);
        node.set_parameter(3, 1.0);
        node.process_planar([&silence, &silence], [&mut left, &mut right]);
        assert_eq!(left, silence);
        assert_eq!(right, silence);
    }

    /// Residual of `signal` after removing a least-squares sine at `hz`, in dB.
    fn residual_db(signal: &[f32], hz: f64) -> f64 {
        let w = std::f64::consts::TAU * hz / 48_000.0;
        let (mut s, mut c, mut total) = (0.0, 0.0, 0.0);
        for (i, &x) in signal.iter().enumerate() {
            let (sin, cos) = (w * i as f64).sin_cos();
            s += f64::from(x) * sin;
            c += f64::from(x) * cos;
            total += f64::from(x).powi(2);
        }
        let tone = 2.0 * (s * s + c * c) / signal.len() as f64;
        10.0 * ((total - tone).max(1e-12) / total).log10()
    }

    fn shift_sine(semitones: f32, hz: f64) -> Vec<f32> {
        let mut node = PitchShifter::new(48_000.0, [semitones, 80.0, 0.0, 1.0]);
        let n = 48_000;
        let input: Vec<f32> = (0..n)
            .map(|i| 0.5 * (std::f64::consts::TAU * hz * i as f64 / 48_000.0).sin() as f32)
            .collect();
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        node.process_planar([&input, &input], [&mut l, &mut r]);
        l[24_000..].to_vec()
    }

    #[test]
    fn a_sustained_note_shifts_to_one_clean_note() {
        for (semitones, hz) in [(12.0, 220.0), (7.0, 330.0), (-12.0, 440.0), (3.0, 97.0)] {
            let out = shift_sine(semitones, hz);
            let wanted = hz * 2f64.powf(f64::from(semitones) / 12.0);
            let residual = residual_db(&out, wanted);
            assert!(
                residual < -24.0,
                "{hz} Hz at {semitones} st leaves {residual:.1} dB of splice residue"
            );
        }
    }

    #[test]
    fn content_shifted_past_nyquist_is_removed_not_folded() {
        // 15 kHz up an octave belongs at 30 kHz; unfiltered it folds to 18 kHz.
        let out = shift_sine(12.0, 15_000.0);
        let rms = (out.iter().map(|x| x * x).sum::<f32>() / out.len() as f32).sqrt();
        assert!(rms < 0.06, "folded residue {rms}");
    }

    #[test]
    fn extreme_shifts_and_feedback_stay_finite_then_sleep() {
        for semitones in [-24.0, 24.0] {
            let mut node = PitchShifter::new(48_000.0, [semitones, 200.0, 0.8, 1.0]);
            let hot: [f32; 128] = std::array::from_fn(|i| if i % 37 < 18 { 0.9 } else { -0.9 });
            let quiet = [0.0; 128];
            let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
            for block in 0..20_000 {
                let input = if block < 800 { &hot } else { &quiet };
                node.process_planar([input, input], [&mut l, &mut r]);
                assert!(l.iter().chain(&r).all(|s| s.is_finite() && s.abs() < 5.0));
            }
            assert!(node.gate.skip(0.0), "{semitones} st tail never slept");
        }
    }

    #[test]
    fn wsola_shifts_sines_chords_and_transients_cleanly_without_clicks() {
        let sr = 48_000.0f64;
        let n = 48_000usize;
        // Complex 4-note Cm9 chord (C4, Eb4, G4, D5)
        let chord_freqs = [261.63, 311.13, 392.00, 587.33];
        let chord: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f64 / sr;
                chord_freqs
                    .iter()
                    .map(|&f| (std::f64::consts::TAU * f * t).sin())
                    .sum::<f64>() as f32
                    * 0.18
            })
            .collect();
        // Percussive exponential bursts every 250 ms (kick/snare transient stress)
        let drums: Vec<f32> = (0..n)
            .map(|i| {
                let local = (i % 12_000) as f64 / sr;
                let env = (-local * 28.0).exp();
                let tone =
                    (std::f64::consts::TAU * (90.0 + 140.0 * (-local * 40.0).exp()) * local).sin();
                (env * tone * 0.7) as f32
            })
            .collect();

        for &semitones in &[7.0f32, -5.0, 12.0, -12.0] {
            // Pure sine purity check
            let sine_out = shift_sine(semitones, 330.0);
            let wanted = 330.0 * 2.0_f64.powf(f64::from(semitones) / 12.0);
            let res = residual_db(&sine_out, wanted);
            assert!(
                res < -30.0,
                "sine {semitones} st residual {res:.2} dB (expected < -30 dB)"
            );
            let max_d2_sine = sine_out
                .windows(3)
                .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_d2_sine < 0.08,
                "sine {semitones} st click spike max_d2={max_d2_sine:.4}"
            );

            // Polyphonic chord smoothness check (bounded 2nd derivative = zero splice pop)
            let mut node = PitchShifter::new(sr as f32, [semitones, 80.0, 0.0, 1.0]);
            let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
            node.process_planar([&chord, &chord], [&mut l, &mut r]);
            let tail = &l[12_000..];
            let rms = (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt();
            let max_d2 = tail
                .windows(3)
                .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
                .fold(0.0f32, f32::max);
            assert!(rms > 0.15, "chord {semitones} st lost energy rms={rms:.4}");
            assert!(
                max_d2 < 0.10,
                "chord {semitones} st splice discontinuity max_d2={max_d2:.4}"
            );

            // Transient drum bursts stay bounded and finite without runaway spikes
            let mut dnode = PitchShifter::new(sr as f32, [semitones, 80.0, 0.0, 1.0]);
            let (mut dl, mut dr) = (vec![0.0; n], vec![0.0; n]);
            dnode.process_planar([&drums, &drums], [&mut dl, &mut dr]);
            let peak = dl.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
            assert!(
                dl.iter().all(|x| x.is_finite()) && peak < 1.25 && peak > 0.2,
                "drums {semitones} st peak={peak:.4}"
            );
        }
    }

    #[test]
    fn downward_feedback_loop_blocks_dc_accumulation() {
        let sr = 48_000.0;
        let mut node = PitchShifter::new(sr, [-22.054, 115.7, 0.783, 1.0]);
        let n = 48_000;
        let input: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / sr;
                let s = (std::f32::consts::TAU * 65.0 * t).sin();
                0.5 * s + 0.25 * (std::f32::consts::TAU * 130.0 * t).cos()
            })
            .collect();
        let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
        node.process_planar([&input, &input], [&mut l, &mut r]);
        let tail = &l[24_000..];
        let mean = tail.iter().copied().sum::<f32>() / tail.len() as f32;
        assert!(
            mean.abs() < 0.025,
            "PitchShifter downward feedback leaked DC: mean={mean}"
        );

        // Reset must clear feedback DC state for bit-exact replay vs fresh instance.
        node.reset();
        let mut fresh = PitchShifter::new(sr, [-22.054, 115.7, 0.783, 1.0]);
        let (mut al, mut ar) = (vec![0.0f32; 2048], vec![0.0f32; 2048]);
        let (mut bl, mut br) = (vec![0.0f32; 2048], vec![0.0f32; 2048]);
        node.process_planar([&input[..2048], &input[..2048]], [&mut al, &mut ar]);
        fresh.process_planar([&input[..2048], &input[..2048]], [&mut bl, &mut br]);
        assert_eq!(al, bl);
        assert_eq!(ar, br);
    }

    #[test]
    fn clear_tail_fades_and_flushes_delay_history() {
        let sr = 48_000.0;
        let mut node = PitchShifter::new(sr, [7.0, 80.0, 0.88, 1.0]);
        let hot: [f32; 256] =
            std::array::from_fn(|i| 0.6 * (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin());
        let quiet = [0.0f32; 256];
        let (mut l, mut r) = ([0.0f32; 256], [0.0f32; 256]);
        for _ in 0..40 {
            node.process_planar([&hot, &hot], [&mut l, &mut r]);
        }
        node.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        let pre_peak = l.iter().chain(&r).fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(
            pre_peak > 0.05,
            "expected loud pitch-shifter feedback tail, got {pre_peak}"
        );

        node.trigger_clear_tail();
        node.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        node.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        let post_peak = l.iter().chain(&r).fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(
            post_peak <= 1e-6,
            "expected cleared pitch-shifter tail <= 1e-6, got {post_peak}"
        );
    }
}
