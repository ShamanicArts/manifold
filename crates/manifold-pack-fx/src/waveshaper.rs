//! Stereo wave shaper: seven anti-aliased curves, drive/output gain, one-pole
//! pre/post tone filters, bias and wet mix.
//!
//! Bias moves the operating point, not the output: the curve's resting value is
//! subtracted and a DC blocker removes the offset asymmetric clipping creates.

use crate::adaa::{Curve, Shaper};
use crate::tail::{DcBlocker, SleepGate, block_peak, glide, glide_coefficient};
use manifold_node::dsp_math::fast_db_to_lin;

pub const PARAM_COUNT: usize = 7;
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 12.0, 0.0, 0.0, 0.0, 0.0, 1.0];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let bounded = match id {
        0 => value.round().clamp(0.0, 6.0),
        1 => value.clamp(0.0, 40.0),
        2 => value.clamp(-20.0, 20.0),
        3 | 4 => {
            if value <= 20.0 {
                0.0
            } else {
                value.clamp(20.0, 20_000.0)
            }
        }
        5 => value.clamp(-1.0, 1.0),
        6 => value.clamp(0.0, 1.0),
        _ => return false,
    };
    params[id as usize] = bounded;
    true
}

/// Gains and filters resolved from the smoothed controls.
#[derive(Clone, Copy, Default)]
struct Settings {
    drive: f32,
    output: f32,
    offset: f32,
    rest_level: f32,
    pre: f32,
    post: f32,
}

pub struct WaveShaper {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smoothing: f32,
    filter_smoothing: f32,
    settings: Settings,
    pre_state: [f32; 2],
    post_state: [f32; 2],
    shapers: [Shaper; 2],
    dc: [DcBlocker; 2],
    gate: SleepGate,
}

impl WaveShaper {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let mut node = Self {
            sample_rate,
            target,
            current: target,
            smoothing: glide_coefficient(sample_rate, 0.005),
            filter_smoothing: glide_coefficient(sample_rate, 0.05),
            settings: Settings::default(),
            pre_state: [0.0; 2],
            post_state: [0.0; 2],
            shapers: [Shaper::new(); 2],
            dc: [DcBlocker::new(sample_rate, 5.0); 2],
            gate: SleepGate::new(),
        };
        node.reset();
        node
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        self.current = previous.current;
        self.settings = previous.settings;
        self.pre_state = previous.pre_state;
        self.post_state = previous.post_state;
        self.shapers = previous.shapers;
        self.dc = previous.dc;
        self.gate = previous.gate;
        true
    }

    pub fn reset(&mut self) {
        self.current = self.target;
        self.resolve_settings();
        self.pre_state = [0.0; 2];
        self.post_state = [0.0; 2];
        for shaper in &mut self.shapers {
            shaper.reset();
            shaper.settle_at(self.settings.offset);
        }
        self.dc.iter_mut().for_each(DcBlocker::reset);
        self.gate.reset();
    }

    fn resolve_settings(&mut self) {
        let drive = fast_db_to_lin(self.current[1]);
        let offset = self.current[5] * drive;
        self.settings = Settings {
            drive,
            output: fast_db_to_lin(self.current[2]),
            offset,
            rest_level: self.curve().value(offset),
            pre: self.filter_coefficient(self.current[3]),
            post: self.filter_coefficient(self.current[4]),
        };
    }

    fn curve(&self) -> Curve {
        Curve::from_index(self.current[0] as usize)
    }

    fn filter_coefficient(&self, frequency: f32) -> f32 {
        if frequency <= 20.0 {
            return 0.0;
        }
        (-std::f32::consts::TAU * frequency / self.sample_rate)
            .exp()
            .clamp(0.0, 0.999)
    }

    #[inline(always)]
    fn filter(input: f32, state: &mut f32, coefficient: f32) -> f32 {
        if coefficient <= 0.0 {
            return input;
        }
        *state = input + coefficient * (*state - input);
        *state
    }

    /// Move every control one sample towards its target.
    #[inline(always)]
    fn advance_controls(&mut self) {
        if self.current == self.target {
            return;
        }
        self.current[0] = self.target[0];
        for id in [1, 2, 5, 6] {
            glide(&mut self.current[id], self.target[id], self.smoothing, 1e-5);
        }
        for id in [3, 4] {
            glide(
                &mut self.current[id],
                self.target[id],
                self.filter_smoothing,
                0.1,
            );
        }
        self.resolve_settings();
    }

    #[inline(always)]
    fn shape_frame(&mut self, input: [f32; 2], curve: Curve, settings: Settings) -> [f32; 2] {
        let mix = self.current[6];
        let mut out = [0.0; 2];
        for channel in 0..2 {
            let dry = input[channel];
            let toned = Self::filter(dry, &mut self.pre_state[channel], settings.pre);
            let shaped =
                self.shapers[channel].process(curve, toned, settings.drive, settings.offset);
            let centred = self.dc[channel].process(shaped - settings.rest_level);
            let wet = Self::filter(
                centred * settings.output,
                &mut self.post_state[channel],
                settings.post,
            );
            out[channel] = dry + (wet - dry) * mix;
        }
        out
    }

    /// One frame at the effective rate; used inside the oversamplers.
    #[inline(always)]
    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        self.advance_controls();
        self.shape_frame(input, self.curve(), self.settings)
    }

    /// True when the block can be skipped because nothing sounds.
    pub fn skip(&mut self, input: [&[f32]; 2]) -> bool {
        self.gate.skip(block_peak(input))
    }

    /// Call once per block after processing, with the block's input.
    pub fn settle(&mut self, input: [&[f32]; 2]) {
        let hidden = self
            .dc
            .iter()
            .map(DcBlocker::level)
            .chain(self.post_state.iter().map(|state| state.abs()))
            .fold(block_peak(input), f32::max);
        if self.gate.settle(hidden, input[0].len(), 64) {
            self.reset();
        }
    }

    pub fn is_bypassed(&self) -> bool {
        self.target[6] <= 1e-6 && self.current[6] <= 1e-6
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let (in_l, in_r) = (&in_l[..frames], &in_r[..frames]);
        if self.is_bypassed() {
            out_l[..frames].copy_from_slice(in_l);
            out_r[..frames].copy_from_slice(in_r);
            self.reset();
            return;
        }
        if self.skip([in_l, in_r]) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.reset();
            return;
        }
        let mut frame = 0;
        while frame < frames && self.current != self.target {
            let [left, right] = self.process_sample([in_l[frame], in_r[frame]]);
            out_l[frame] = left;
            out_r[frame] = right;
            frame += 1;
        }
        let (curve, settings) = (self.curve(), self.settings);
        for frame in frame..frames {
            let [left, right] = self.shape_frame([in_l[frame], in_r[frame]], curve, settings);
            out_l[frame] = left;
            out_r[frame] = right;
        }
        self.settle([in_l, in_r]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seven_curves_stay_finite_and_bypass_preserves_stereo() {
        let mut node = WaveShaper::new(48_000.0, DEFAULTS);
        let left = [-2.0, -1.0, 0.0, 1.0, 2.0];
        let right = [0.2, 0.3, 0.4, 0.5, 0.6];
        let mut out_l = [0.0; 5];
        let mut out_r = [0.0; 5];
        for curve in 0..7 {
            node.set_parameter(0, curve as f32);
            node.process_planar([&left, &right], [&mut out_l, &mut out_r]);
            assert!(out_l.iter().chain(out_r.iter()).all(|x| x.is_finite()));
        }
        node.set_parameter(6, 0.0);
        let zero = [0.0; 2048];
        let mut rendered_l = [0.0; 2048];
        let mut rendered_r = [0.0; 2048];
        node.process_planar([&zero, &zero], [&mut rendered_l, &mut rendered_r]);
        assert!(
            rendered_l
                .iter()
                .chain(rendered_r.iter())
                .all(|x| x.is_finite())
        );
        let mut dry_l = [0.0; 5];
        let mut dry_r = [0.0; 5];
        node.process_planar([&left, &right], [&mut dry_l, &mut dry_r]);
        for (actual, expected) in dry_l.iter().zip(left) {
            assert!((actual - expected).abs() < 0.01);
        }
        for (actual, expected) in dry_r.iter().zip(right) {
            assert!((actual - expected).abs() < 0.01);
        }
    }

    #[test]
    fn biased_asymmetric_curves_leave_no_dc_and_no_startup_step() {
        let n = 96_000;
        let sine: Vec<f32> = (0..n)
            .map(|i| 0.6 * (i as f32 * std::f32::consts::TAU / 192.0).sin())
            .collect();
        let silence = vec![0.0; n];
        for curve in 0..7 {
            let mut node = WaveShaper::new(48_000.0, [curve as f32, 18.0, 0.0, 0.0, 0.0, 0.4, 1.0]);
            let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
            node.process_planar([&silence, &silence], [&mut l, &mut r]);
            assert!(l.iter().all(|s| s.abs() < 1e-6), "curve {curve} thumps");
            node.process_planar([&sine, &sine], [&mut l, &mut r]);
            let tail = &l[n / 2..];
            let mean = tail.iter().sum::<f32>() / tail.len() as f32;
            assert!(mean.abs() < 2e-3, "curve {curve} leaves {mean} of dc");
        }
    }
}
