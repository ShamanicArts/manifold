//! Signed audio-rate sine oscillator with independent stereo phases.
//!
//! Each input is a bipolar audio sample. A rising sync edge resets phase before
//! that sample. PM affects the read position only. FM controls the signed slope
//! for the next four substeps. AM scales the result, including through silence.
//! Modulation samples are held for one host frame. No input uses a block average.

use manifold_node::{
    dsp_math::{fast_sin_unit, wrap_unit_f64},
    oversample::Decimator4x,
};

pub const PARAM_COUNT: usize = 7;
pub(crate) const PARAMETERS: [(&str, f32, f32, f32, bool); PARAM_COUNT] = [
    ("freqHz", 0.0, 20_000.0, 220.0, false),
    ("deviationHz", 0.0, 20_000.0, 440.0, false),
    ("pmIndex", 0.0, 12.0, 1.0, false),
    ("amDepth", 0.0, 2.0, 1.0, false),
    ("level", 0.0, 1.0, 0.5, false),
    ("pmMode", 0.0, 1.0, 0.0, true),
    ("direction", 0.0, 1.0, 0.0, true),
];

// The two half-band filters delay 13 + 2*29 = 71 quarter samples.
// Carry one extra quarter sample across calls for integer host latency.
pub const LATENCY: usize = 18;

type Stereo<'a> = Option<[&'a [f32]; 2]>;

#[inline]
fn read(bus: Stereo<'_>, i: usize) -> [f32; 2] {
    let Some(channels) = bus else { return [0.0; 2] };
    channels.map(|channel| {
        let x = channel.get(i).copied().unwrap_or(0.0);
        if x.is_finite() {
            x.clamp(-1.0, 1.0)
        } else {
            0.0
        }
    })
}

pub struct ThroughZeroOsc {
    sample_rate: f64,
    target: [f32; PARAM_COUNT],
    phase: [f64; 2],
    sync_high: [bool; 2],
    carry: [f32; 2],
    decimator: Decimator4x,
}

impl ThroughZeroOsc {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: f64::from(sample_rate.max(1.0)),
            target: PARAMETERS.map(|p| p.3),
            phase: [0.0; 2],
            sync_high: [false; 2],
            carry: [0.0; 2],
            decimator: Decimator4x::new(),
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let Some(&(_, min, max, _, discrete)) = PARAMETERS.get(id as usize) else {
            return false;
        };
        if !value.is_finite() {
            return false;
        }
        let v = value.clamp(min, max);
        self.target[id as usize] = if discrete { v.round() } else { v };
        true
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.phase = [0.0; 2];
        self.sync_high = [false; 2];
        self.carry = [0.0; 2];
        self.decimator.reset();
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        self.phase = previous.phase;
        self.sync_high = previous.sync_high;
        self.carry = previous.carry;
        self.decimator.clone_from(&previous.decimator);
        true
    }

    pub fn process_planar(
        &mut self,
        fm: Stereo<'_>,
        pm: Stereo<'_>,
        sync: Stereo<'_>,
        am: Stereo<'_>,
        output: [&mut [f32]; 2],
    ) {
        let [base, deviation, index, depth, level, pm_mode, direction] = self.target;
        let limit = 0.45 * self.sample_rate;
        let min_hz = if direction == 0.0 { -limit } else { 0.0 };
        let substep = 0.25 / self.sample_rate;
        let [left, right] = output;

        for (i, (l, r)) in left.iter_mut().zip(right).enumerate() {
            let frequency = read(fm, i);
            let mut offset = read(pm, i);
            if pm_mode != 0.0 {
                offset = [0.5 * (offset[0] + offset[1]); 2];
            }
            let reset = read(sync, i);
            let amplitude = read(am, i);
            let mut block = [[0.0; 2]; 4];
            block[0] = self.carry;
            for channel in 0..2 {
                let high = reset[channel] > 0.0;
                if high && !self.sync_high[channel] {
                    self.phase[channel] = 0.0;
                }
                self.sync_high[channel] = high;

                let hz = f64::from(base + deviation * frequency[channel]).clamp(min_hz, limit);
                let step = hz * substep;
                let phase_offset = index * offset[channel] / std::f32::consts::TAU;
                let scale = level * (1.0 + depth * amplitude[channel]);
                let mut phase = self.phase[channel];
                for frame in &mut block[1..] {
                    frame[channel] = fast_sin_unit(phase as f32 + phase_offset) * scale;
                    phase = wrap_unit_f64(phase + step);
                }
                self.carry[channel] = fast_sin_unit(phase as f32 + phase_offset) * scale;
                self.phase[channel] = wrap_unit_f64(phase + step);
            }
            [*l, *r] = self.decimator.process(block);
        }
    }
}

#[cfg(test)]
mod tests;
