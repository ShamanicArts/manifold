//! Small pieces shared by every node that rings on after its input stops.

/// Level treated as silence: -126 dBFS, below the 20-bit noise floor.
pub const SILENCE: f32 = 5.0e-7;

/// Canonical `CustomNode::apply_command` opcode to click-freely fade out and
/// atomically clear a reverb/delay/stutter node's wet tail (~3 ms raised cosine
/// wet fade followed by O(1) `clear_history()`).
pub const CMD_CLEAR_TAIL: u32 = 1;

/// Zero-allocation 3 ms raised-cosine wet tail flusher.
#[derive(Clone, Copy, Debug)]
pub struct TailFlusher {
    rem: usize,
    total: usize,
}

impl Default for TailFlusher {
    fn default() -> Self {
        Self::new()
    }
}

impl TailFlusher {
    pub const fn new() -> Self {
        Self { rem: 0, total: 1 }
    }

    /// Arm a 3 ms raised-cosine wet fade-out. Idempotent while already fading.
    #[inline]
    pub fn arm(&mut self, sample_rate: f32) {
        if self.rem == 0 {
            let n = (sample_rate.max(1.0) * 0.003).round().max(1.0) as usize;
            self.total = n;
            self.rem = n;
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.rem = 0;
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        self.rem > 0
    }

    #[inline]
    pub fn remaining(&self) -> usize {
        self.rem
    }

    /// Advance one sample. Returns `(wet_scale, just_finished)`.
    /// When `just_finished` is `true`, caller MUST call `clear_history()` immediately.
    #[inline]
    pub fn step(&mut self) -> (f32, bool) {
        if self.rem == 0 {
            return (1.0, false);
        }
        self.rem -= 1;
        let frac = self.rem as f32 / self.total.max(1) as f32;
        let gain = 0.5 - 0.5 * (std::f32::consts::PI * frac).cos();
        (gain, self.rem == 0)
    }
}

/// Largest absolute sample across both channels.
#[inline]
pub fn block_peak(block: [&[f32]; 2]) -> f32 {
    let mut lanes = [0.0f32; 4];
    for channel in block {
        let (chunks, remainder) = channel.as_chunks::<4>();
        for chunk in chunks {
            for (lane, &sample) in lanes.iter_mut().zip(chunk) {
                let magnitude = sample.abs();
                if magnitude > *lane {
                    *lane = magnitude;
                }
            }
        }
        for &sample in remainder {
            lanes[0] = lanes[0].max(sample.abs());
        }
    }
    lanes[0].max(lanes[1]).max(lanes[2].max(lanes[3]))
}

/// Decides when a node whose tail has decayed may stop processing.
#[derive(Clone, Copy, Debug)]
pub struct SleepGate {
    asleep: bool,
    quiet: usize,
}

impl SleepGate {
    pub fn new() -> Self {
        Self {
            asleep: true,
            quiet: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// If this callback wakes a sleeping effect, exclude the same silent
    /// prefix that separate callbacks would have skipped. Check before skip().
    pub(crate) fn wake_offset(&self, input: [&[f32]; 2], peak: f32) -> usize {
        if !self.asleep || peak <= SILENCE {
            return 0;
        }
        input[0]
            .iter()
            .zip(input[1])
            .position(|(l, r)| l.abs().max(r.abs()) > SILENCE)
            .unwrap_or(input[0].len())
    }

    /// Call before processing. Returns true when the block can be skipped.
    #[inline]
    pub fn skip(&mut self, input_peak: f32) -> bool {
        // A NaN input must wake the node so its own sanitising runs.
        let silent = input_peak <= SILENCE;
        if !silent {
            self.asleep = false;
            self.quiet = 0;
        }
        self.asleep
    }

    /// Call after processing with the loudest wet or stored sample of the block.
    /// `memory` is the longest time, in samples, that energy can hide inside the
    /// node without showing at its output. Returns true when the node just slept.
    #[inline]
    pub fn settle(&mut self, activity: f32, frames: usize, memory: usize) -> bool {
        if activity > SILENCE {
            self.quiet = 0;
            return false;
        }
        self.quiet = self.quiet.saturating_add(frames);
        if self.quiet > memory {
            self.asleep = true;
        }
        self.asleep
    }
}

impl Default for SleepGate {
    fn default() -> Self {
        Self::new()
    }
}

/// Identity up to `knee`, then a smooth approach to `ceiling`.
#[inline(always)]
pub fn soft_ceiling(x: f32, knee: f32, ceiling: f32) -> f32 {
    let magnitude = x.abs();
    if magnitude <= knee {
        return x;
    }
    let room = ceiling - knee;
    let bent = knee + room * manifold_node::dsp_math::fast_tanh((magnitude - knee) / room);
    bent.copysign(x)
}

/// First-order DC blocker.
#[derive(Clone, Copy, Debug)]
pub struct DcBlocker {
    x: f32,
    y: f32,
    r: f32,
}

impl DcBlocker {
    pub fn new(sample_rate: f32, hz: f32) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            r: (1.0 - std::f32::consts::TAU * hz / sample_rate.max(1.0)).clamp(0.9, 0.99999),
        }
    }

    pub fn reset(&mut self) {
        self.x = 0.0;
        self.y = 0.0;
    }

    #[inline(always)]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = x - self.x + self.r * self.y;
        self.x = x;
        self.y = y;
        y
    }

    /// Magnitude still held in the filter, for sleep decisions.
    #[inline(always)]
    pub fn level(&self) -> f32 {
        self.y.abs()
    }

    #[inline(always)]
    pub(crate) fn state(&self) -> (f32, f32, f32) {
        (self.x, self.y, self.r)
    }

    #[inline(always)]
    pub(crate) fn set_state(&mut self, x: f32, y: f32) {
        self.x = x;
        self.y = y;
    }
}

/// Per-sample coefficient for a one-pole glide with time constant `seconds`.
pub fn glide_coefficient(sample_rate: f32, seconds: f32) -> f32 {
    (1.0 - (-1.0 / (f64::from(seconds) * f64::from(sample_rate.max(1.0)))).exp()).clamp(1e-5, 1.0)
        as f32
}

/// Approach `target`, landing on it exactly once the rest is inaudible.
#[inline(always)]
pub fn glide(current: &mut f32, target: f32, coefficient: f32, snap: f32) {
    let distance = target - *current;
    if distance.abs() <= snap {
        *current = target;
    } else {
        *current += distance * coefficient;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_waits_for_hidden_energy_and_wakes_on_input() {
        let mut gate = SleepGate::new();
        assert!(gate.skip(0.0));
        assert!(!gate.skip(0.1));
        assert!(!gate.settle(0.0, 128, 200));
        assert!(!gate.skip(0.0));
        assert!(gate.settle(0.0, 128, 200));
        assert!(gate.skip(0.0));
        assert!(!gate.skip(f32::NAN));
    }

    #[test]
    fn peak_sees_every_lane_and_the_remainder() {
        for at in 0..11 {
            let mut block = [0.0f32; 11];
            block[at] = -0.5;
            assert_eq!(block_peak([&block, &[0.0; 11]]), 0.5);
            assert_eq!(block_peak([&[0.0; 11], &block]), 0.5);
        }
    }
}
