//! Scalar stereo port of the original BitCrusherNode, including optional bus B logic modes.

use crate::tail::block_peak;

pub const PARAM_COUNT: usize = 5;
pub const DEFAULTS: [f32; PARAM_COUNT] = [8.0, 4.0, 1.0, 0.8, 0.0];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() || id as usize >= PARAM_COUNT {
        return false;
    }
    params[id as usize] = match id {
        0 => value.clamp(2.0, 16.0),
        1 => value.clamp(1.0, 64.0),
        2 => value.clamp(0.0, 1.0),
        3 => value.clamp(0.0, 2.0),
        4 => value.round().clamp(0.0, 2.0),
        _ => unreachable!(),
    };
    true
}

fn quantize_code(value: f32, max_code: i32) -> i32 {
    let scaled = ((value.clamp(-1.0, 1.0) + 1.0) * 0.5) * max_code as f32;
    (scaled.round() as i32).clamp(0, max_code)
}

pub struct BitCrusher {
    target: [f32; PARAM_COUNT],
    current: [f32; 4],
    smoothing: f32,
    held: [f32; 2],
    counters: [f32; 2],
    cached_bits: f32,
    cached_levels: f32,
}

impl BitCrusher {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44100.0
        };
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        Self {
            target,
            current: [target[0], target[1], target[2], target[3]],
            smoothing: ((1.0 - (-1.0 / (0.01 * rate as f64)).exp()) as f32).clamp(0.0001, 1.0),
            held: [0.0; 2],
            counters: [0.0; 2],
            cached_bits: target[0],
            cached_levels: 2.0_f32.powf(target[0] - 1.0),
        }
    }

    pub fn reset(&mut self) {
        self.reset_to(self.target);
    }

    pub fn reset_to(&mut self, params: [f32; PARAM_COUNT]) {
        self.target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut self.target, id as u32, value);
        }
        self.current = [
            self.target[0],
            self.target[1],
            self.target[2],
            self.target[3],
        ];
        self.held = [0.0; 2];
        self.counters = [0.0; 2];
        self.cached_bits = self.target[0];
        self.cached_levels = 2.0_f32.powf(self.target[0] - 1.0);
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    /// Copy live sample-and-hold and smoothing state from another instance with zero allocation.
    pub fn transfer_state_from(&mut self, previous: &Self) {
        self.target = previous.target;
        self.current = previous.current;
        self.held = previous.held;
        self.counters = previous.counters;
        self.cached_bits = previous.cached_bits;
        self.cached_levels = previous.cached_levels;
    }

    pub fn is_bypassed(&self) -> bool {
        self.target[2] <= 1e-6 && self.current[2] <= 1e-6
    }

    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        bus_b: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
    ) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());

        // True zero-cost dry bypass when mix has settled at 0.
        if self.target[2] <= 1e-6 && self.current[2] <= 1e-6 {
            self.current[2] = 0.0;
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            return;
        }

        // Fast idle skip when input, optional bus B, and held sample are all silent.
        if self.held[0] == 0.0
            && self.held[1] == 0.0
            && block_peak([&in_l[..frames], &in_r[..frames]]) <= 1e-7
            && bus_b.is_none_or(|b| block_peak([&b[0][..frames], &b[1][..frames]]) <= 1e-7)
        {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.current = [
                self.target[0],
                self.target[1],
                self.target[2],
                self.target[3],
            ];
            return;
        }

        let smooth_needed = (self.target[0] - self.current[0]).abs() > 1e-5
            || (self.target[1] - self.current[1]).abs() > 1e-5
            || (self.target[2] - self.current[2]).abs() > 1e-6
            || (self.target[3] - self.current[3]).abs() > 1e-5;
        if !smooth_needed {
            self.current = [
                self.target[0],
                self.target[1],
                self.target[2],
                self.target[3],
            ];
            if self.cached_bits != self.current[0] {
                self.cached_bits = self.current[0];
                self.cached_levels = manifold_node::dsp_math::fast_exp2(self.cached_bits - 1.0);
            }
        }

        let logic_mode = self.target[4] as u32;
        let has_bus_b = bus_b.is_some();

        for frame in 0..frames {
            if smooth_needed {
                for id in 0..4 {
                    let cur = self.current[id];
                    let tgt = self.target[id];
                    let next = cur + (tgt - cur) * self.smoothing;
                    if next == cur || (tgt - next).abs() <= 1e-5 {
                        self.current[id] = tgt;
                    } else {
                        self.current[id] = next;
                    }
                }
            }
            if (self.current[0] - self.cached_bits).abs() > 1e-5 {
                self.cached_bits = self.current[0];
                self.cached_levels = manifold_node::dsp_math::fast_exp2(self.cached_bits - 1.0);
            }
            let levels = self.cached_levels;
            let inv_levels = 1.0 / levels;
            let interval = self.current[1].max(1.0);
            let wet_mix = self.current[2];
            let dry_mix = 1.0 - wet_mix;
            let out_gain = self.current[3];
            for (channel, input, destination) in [
                (0, in_l[frame], &mut out_l[frame]),
                (1, in_r[frame], &mut out_r[frame]),
            ] {
                self.counters[channel] += 1.0;
                if self.counters[channel] >= interval {
                    self.counters[channel] -= interval;
                    let other = bus_b.map_or(0.0, |bus| bus[channel][frame]);
                    let wet = match (logic_mode, has_bus_b) {
                        (1, true) => {
                            let max_code = ((levels * 2.0) as i32 - 1).max(1);
                            let a = quantize_code(input, max_code);
                            let b = quantize_code(other, max_code);
                            let middle = max_code / 2;
                            let xor = ((a - middle) ^ (b - middle)) + middle;
                            ((xor.clamp(0, max_code) as f32 / max_code as f32) * 2.0 - 1.0)
                                * out_gain
                        }
                        (2, true) => {
                            let quantized = (input * levels).round() * inv_levels;
                            if other.abs() > 0.001 {
                                quantized * out_gain
                            } else {
                                0.0
                            }
                        }
                        _ => ((input * levels).round() * inv_levels).clamp(-1.0, 1.0) * out_gain,
                    };
                    self.held[channel] = wet;
                }
                *destination = input * dry_mix + self.held[channel] * wet_mix;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn held_sample_and_external_logic_work_across_blocks() {
        let mut crusher = BitCrusher::new(48_000.0, [4.0, 4.0, 1.0, 1.0, 0.0]);
        let input = [0.8; 8];
        let silent = [0.0; 8];
        let mut left = [0.0; 8];
        let mut right = [0.0; 8];
        crusher.process_planar([&input, &input], None, [&mut left, &mut right]);
        assert_eq!(left[0], 0.0);
        assert!(left[3] > 0.0);
        crusher.set_parameter(4, 2.0);
        crusher.process_planar(
            [&input, &input],
            Some([&silent, &silent]),
            [&mut left, &mut right],
        );
        assert_eq!(left[3], 0.0);
        assert_eq!(right[3], 0.0);
        crusher.reset_to([4.0, 4.0, 1.0, 1.0, 0.0]);
        crusher.process_planar([&silent, &silent], None, [&mut left, &mut right]);
        assert_eq!(left[0], 0.0);
    }
}
