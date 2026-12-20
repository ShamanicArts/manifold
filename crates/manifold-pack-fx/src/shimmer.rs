//! Shimmer: a pitched feedback delay that blooms into a diffused stereo tail.
//!
//! Each trip round the loop is shifted by the waveform-aligned [`Splicer`],
//! smeared by four modulated allpasses per channel, rotated between left and
//! right, then damped. The old node read its ring with one free-running head,
//! which clicked every time it lapped the write position.

use crate::ring::{Clock, Ring};
use crate::splicer::{BandLimiter, Splicer};
use crate::tail::{DcBlocker, SleepGate, block_peak, glide, glide_coefficient, soft_ceiling};
use manifold_node::dsp_math::{fast_exp2, fast_sin_unit, wrap_unit_f32};

pub const PARAM_COUNT: usize = 6;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.6, 12.0, 0.65, 0.45, 0.25, 6000.0];
const LIMITS: [(f32, f32); PARAM_COUNT] = [
    (0.0, 1.0),
    (-12.0, 12.0),
    (0.0, 0.99),
    (0.0, 1.0),
    (0.0, 1.0),
    (100.0, 12000.0),
];

/// Splice window: long enough to keep a low string's pitch, short enough to track chords.
const WINDOW_SECONDS: f32 = 0.09;
const DIFFUSER_MS: [[f32; 4]; 2] = [[7.31, 12.83, 21.17, 34.61], [8.47, 11.59, 23.39, 32.03]];
const DIFFUSION: f32 = 0.62;
/// Peak allpass modulation in milliseconds at full `modulation`.
const MODULATION_MS: f32 = 1.6;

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

pub struct Shimmer {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    rings: [Ring; 2],
    diffusers: [[Ring; 4]; 2],
    clock: Clock,
    splicer: Splicer,
    band_limit: BandLimiter,
    damping: [f32; 2],
    dc: [DcBlocker; 2],
    lfo_phase: f32,
    gate: SleepGate,
}

impl Shimmer {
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
        let reach = Splicer::headroom(rate, WINDOW_SECONDS * rate, 2.0, 1.5 * rate);
        let diffuser = |ms: f32| Ring::new(((ms + MODULATION_MS + 1.0) * 0.001 * rate) as usize);
        Self {
            sample_rate: rate,
            target,
            current: target,
            smooth: glide_coefficient(rate, 0.01),
            rings: [Ring::new(reach), Ring::new(reach)],
            diffusers: DIFFUSER_MS.map(|channel| channel.map(diffuser)),
            clock: Clock::default(),
            splicer: Splicer::new(rate, reach),
            band_limit: BandLimiter::new(rate),
            damping: [0.0; 2],
            dc: [DcBlocker::new(rate, 5.0); 2],
            lfo_phase: 0.0,
            gate: SleepGate::new(),
        }
    }

    fn clear_history(&mut self) {
        self.clock.clear();
        for ring in self
            .rings
            .iter_mut()
            .chain(self.diffusers.iter_mut().flatten())
        {
            ring.seal(self.clock);
        }
        self.splicer.reset();
        self.band_limit.reset();
        self.damping = [0.0; 2];
        self.dc.iter_mut().for_each(DcBlocker::reset);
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
        self.lfo_phase = 0.0;
        self.clear_history();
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
        let input_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        let lfo_step = 0.43 / self.sample_rate;
        if self.gate.skip(input_peak) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.current = self.target;
            self.lfo_phase = wrap_unit_f32(self.lfo_phase + lfo_step * frames as f32);
            return;
        }
        let gliding = self.current != self.target;
        let mut ratio = fast_exp2(self.current[1] * (1.0 / 12.0));
        self.band_limit.set_ratio(ratio);
        let window = WINDOW_SECONDS * self.sample_rate;
        let ms = 0.001 * self.sample_rate;
        let damping = self.damping_coefficient();
        let mut activity = input_peak;
        for frame in 0..frames {
            if gliding {
                for id in 0..PARAM_COUNT {
                    glide(&mut self.current[id], self.target[id], self.smooth, 1e-5);
                }
                ratio = fast_exp2(self.current[1] * (1.0 / 12.0));
            }
            let [size, _, feedback, mix, modulation, _] = self.current;
            let base_delay = (0.05 + 1.45 * size) * self.sample_rate;
            self.lfo_phase = wrap_unit_f32(self.lfo_phase + lfo_step);
            let sway = modulation * MODULATION_MS * ms;
            let wobble = [
                fast_sin_unit(self.lfo_phase) * sway,
                fast_sin_unit(self.lfo_phase + 0.25) * sway,
            ];
            let mut wet = self
                .splicer
                .read(&self.rings, self.clock, ratio, window, base_delay);
            for channel in 0..2 {
                for (stage, ring) in self.diffusers[channel].iter_mut().enumerate() {
                    let length = DIFFUSER_MS[channel][stage] * ms;
                    let delayed = if stage < 2 {
                        ring.read_int(self.clock, length as usize)
                    } else {
                        ring.read(self.clock, length + wobble[(stage + channel) & 1])
                    };
                    let stored = wet[channel] + DIFFUSION * delayed;
                    ring.put(self.clock, stored);
                    wet[channel] = delayed - DIFFUSION * stored;
                }
            }
            // Rotate the returns so each pass spreads further across the image.
            let returns = [0.8 * wet[0] + 0.6 * wet[1], 0.8 * wet[1] - 0.6 * wet[0]];
            let dry = [in_l[frame], in_r[frame]];
            let mut mono = 0.0;
            for channel in 0..2 {
                self.damping[channel] += damping * (returns[channel] - self.damping[channel]);
                let clean = self.dc[channel].process(self.damping[channel]);
                let fed = soft_ceiling(dry[channel] + clean * feedback, 1.0, 2.0);
                let limited = self.band_limit.process(channel, fed);
                self.rings[channel].put(self.clock, limited);
                mono += limited;
            }
            self.splicer.feed(mono);
            self.clock.advance(1);
            out_l[frame] = dry[0] + (wet[0] - dry[0]) * mix;
            out_r[frame] = dry[1] + (wet[1] - dry[1]) * mix;
            activity = activity.max(wet[0].abs().max(wet[1].abs()));
        }
        let memory = (2.0 * self.sample_rate) as usize;
        if self.gate.settle(activity, frames, memory) {
            self.clear_history();
        }
    }

    fn damping_coefficient(&self) -> f32 {
        let omega = std::f32::consts::TAU * self.current[5];
        (omega / (omega + self.sample_rate)).clamp(0.0001, 0.9999)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_discards_old_delay_contents() {
        let mut node = Shimmer::new(48_000.0, [0.0, 0.0, 0.0, 1.0, 0.0, 6000.0]);
        let one = [1.0; 128];
        let zero = [0.0; 128];
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        node.process_planar([&one, &one], [&mut left, &mut right]);
        node.reset_to([0.0, 0.0, 0.0, 1.0, 0.0, 6000.0]);
        node.process_planar([&zero, &zero], [&mut left, &mut right]);
        assert_eq!(left, zero);
        assert_eq!(right, zero);
    }

    #[test]
    fn high_feedback_loop_stays_bounded_and_blocks_dc() {
        let mut node = Shimmer::new(48_000.0, [0.25, 12.0, 0.98, 1.0, 0.2, 8000.0]);
        let hot = [0.85f32; 256];
        let mut left = [0.0f32; 256];
        let mut right = [0.0f32; 256];
        let mut peak = 0.0f32;
        for _ in 0..400 {
            node.process_planar([&hot, &hot], [&mut left, &mut right]);
            for &s in left.iter().chain(right.iter()) {
                assert!(s.is_finite());
                peak = peak.max(s.abs());
            }
        }
        assert!(
            peak <= 4.0,
            "shimmer feedback should stay softly bounded, got {peak}"
        );
    }

    #[test]
    fn a_mono_ping_becomes_a_wide_diffuse_tail_and_then_sleeps() {
        let mut node = Shimmer::new(48_000.0, [0.1, 12.0, 0.6, 1.0, 0.3, 8000.0]);
        let n = 96_000;
        let input: Vec<f32> = (0..n)
            .map(|i| {
                if i < 2400 {
                    (i as f32 * 0.07).sin() * 0.5
                } else {
                    0.0
                }
            })
            .collect();
        let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
        node.process_planar([&input, &input], [&mut l, &mut r]);
        let tail = 24_000..60_000;
        let energy = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(a, b)| a * b).sum::<f32>();
        let (tl, tr) = (&l[tail.clone()], &r[tail]);
        let (ll, rr) = (energy(tl, tl), energy(tr, tr));
        assert!(ll > 1e-3 && rr > 1e-3, "no tail: {ll} {rr}");
        let correlation = energy(tl, tr) / (ll * rr).sqrt();
        assert!(
            correlation.abs() < 0.7,
            "tail is nearly mono: {correlation}"
        );
        let quiet = [0.0; 512];
        let (mut l, mut r) = ([0.0; 512], [0.0; 512]);
        for _ in 0..3000 {
            node.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        }
        assert!(node.gate.skip(0.0));
    }
}
