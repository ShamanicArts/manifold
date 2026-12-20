//! Saturating distortion: anti-aliased asymmetric tube saturation with DC blocking.
//!
//! Uses first-order antiderivative anti-aliasing (Parker et al., DAFx-16) on an
//! asymmetric zero-crossing tube curve (`Curve::Tube`) for musical even-harmonic
//! warmth without a resting-point step, followed by a soft ceiling and post-ceiling
//! DC blocker so neither asymmetric clipping nor ceiling compression leaves DC.

use crate::adaa::{Curve, Shaper};
use crate::tail::{DcBlocker, SleepGate, block_peak, glide, glide_coefficient, soft_ceiling};

pub struct Distortion {
    current: [f32; 3],
    target: [f32; 3],
    smoothing: f32,
    shapers: [Shaper; 2],
    /// Keeps offset input from skewing the clipper's duty cycle.
    input_dc: [DcBlocker; 2],
    /// Post-ceiling DC blocker removes offset from asymmetric tube & ceiling clipping.
    dc: [DcBlocker; 2],
    gate: SleepGate,
}

impl Distortion {
    pub fn new(sample_rate: f32, drive: f32, mix: f32, output: f32) -> Self {
        let values = [
            drive.clamp(1.0, 30.0),
            mix.clamp(0.0, 1.0),
            output.clamp(0.0, 2.0),
        ];
        let mut node = Self {
            current: values,
            target: values,
            smoothing: glide_coefficient(sample_rate, 0.01),
            shapers: [Shaper::new(); 2],
            input_dc: [DcBlocker::new(sample_rate, 15.0); 2],
            dc: [DcBlocker::new(sample_rate, 20.0); 2],
            gate: SleepGate::new(),
        };
        node.clear_history();
        node
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.target[0] = value.clamp(1.0, 30.0),
            1 => self.target[1] = value.clamp(0.0, 1.0),
            2 => self.target[2] = value.clamp(0.0, 2.0),
            _ => return false,
        }
        true
    }

    fn clear_history(&mut self) {
        for shaper in &mut self.shapers {
            shaper.reset();
        }
        self.input_dc
            .iter_mut()
            .chain(&mut self.dc)
            .for_each(DcBlocker::reset);
        self.gate.reset();
    }

    pub fn reset(&mut self) {
        self.current = self.target;
        self.clear_history();
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    /// Preparation compatibility is checked by ExecutionPlan before transfer.
    pub fn transfer_processing_state_from(&mut self, previous: &Self) {
        self.current = previous.current;
        self.shapers = previous.shapers;
        self.input_dc = previous.input_dc;
        self.dc = previous.dc;
        self.gate = previous.gate;
    }

    /// True when `input` is silent and nothing is still ringing.
    pub fn skip(&mut self, input: [&[f32]; 2]) -> bool {
        self.gate.skip(block_peak(input))
    }

    /// Call once per block after processing, with the block's input.
    pub fn settle(&mut self, input: [&[f32]; 2]) {
        let hidden = self.dc[0].level().max(self.dc[1].level());
        if self
            .gate
            .settle(block_peak(input).max(hidden), input[0].len(), 64)
        {
            self.reset();
        }
    }

    #[inline(always)]
    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        for (current, target) in self.current.iter_mut().zip(self.target) {
            glide(current, target, self.smoothing, 1e-5);
        }
        let [drive, mix, output] = self.current;
        let mut out = [0.0; 2];
        for channel in 0..2 {
            let x = input[channel];
            let centred = self.input_dc[channel].process(x);
            let shaped = self.shapers[channel].process(Curve::Tube, centred, drive, 0.0);
            let blended = (x + (shaped - x) * mix) * output;
            let bounded = soft_ceiling(blended, 0.85, 1.0);
            out[channel] = if mix > 1e-5 {
                self.dc[channel].process(bounded).clamp(-1.0, 1.0)
            } else {
                bounded
            };
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(node: &mut Distortion, input: impl Fn(usize) -> f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| node.process_sample([input(i); 2])[0])
            .collect()
    }

    #[test]
    fn offset_and_asymmetric_input_leave_no_dc() {
        let mut node = Distortion::new(48_000.0, 20.0, 1.0, 0.8);
        let out = render(
            &mut node,
            |i| 0.3 * (i as f32 * std::f32::consts::TAU / 240.0).sin() + 0.2,
            96_000,
        );
        let tail = &out[48_000..];
        let mean = tail.iter().sum::<f32>() / tail.len() as f32;
        assert!(mean.abs() < 1e-4, "dc {mean}");
        assert!(out.iter().all(|s| s.abs() <= 1.0));
    }

    #[test]
    fn high_drive_sine_stays_dc_centered_below_1e4() {
        let mut node = Distortion::new(48_000.0, 12.0, 1.0, 1.0);
        let out = render(
            &mut node,
            |i| 0.5 * (std::f32::consts::TAU * 5_000.0 * i as f32 / 48_000.0).sin(),
            48_000,
        );
        // Causal 20 Hz DC blocker settles in ~50 ms; steady-state DC must stay well under 1e-5
        // and the full 1-second mean (including onset transient) well under 1e-3.
        let full_dc = (out.iter().sum::<f32>() / out.len() as f32).abs();
        let steady_dc = (out[12_000..].iter().sum::<f32>() / (out.len() - 12_000) as f32).abs();
        assert!(
            full_dc < 1e-3 && steady_dc < 1e-5,
            "high-drive DC too high: full={full_dc}, steady={steady_dc}"
        );
    }

    #[test]
    fn silence_is_silent_and_never_thumps() {
        let mut node = Distortion::new(48_000.0, 30.0, 1.0, 2.0);
        assert!(
            render(&mut node, |_| 0.0, 4800)
                .iter()
                .all(|s| s.abs() < 1e-6)
        );
        render(&mut node, |i| (i as f32 * 0.1).sin(), 4800);
        let quiet = [0.0f32; 128];
        for _ in 0..1000 {
            render(&mut node, |_| 0.0, 128);
            node.settle([&quiet, &quiet]);
        }
        assert!(node.skip([&quiet, &quiet]));
    }
}
