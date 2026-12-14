//! Schroeder allpass from the legacy AllpassNode: `state = x + g·state[n−d]`,
//! `y = state[n−d] − g·state`, with an interpolated read and a fixed maximum
//! delay chosen at construction.

pub const PARAM_COUNT: usize = 2;
pub const DEFAULTS: [f32; PARAM_COUNT] = [2.0, 0.5];
pub const ABSOLUTE_MAX_DELAY_MS: f32 = 2000.0;

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let bounded = match id {
        0 => value.clamp(0.0, ABSOLUTE_MAX_DELAY_MS),
        1 => value.clamp(-0.999, 0.999),
        _ => return false,
    };
    params[id as usize] = bounded;
    true
}

fn read_interpolated(buffer: &[f32], index: f32) -> f32 {
    let size = buffer.len() as f32;
    let mut index = index % size;
    if index < 0.0 {
        index += size;
    }
    let lower = index.floor();
    let fraction = index - lower;
    let i0 = lower as usize % buffer.len();
    let i1 = (i0 + 1) % buffer.len();
    buffer[i0] + (buffer[i1] - buffer[i0]) * fraction
}

pub struct Allpass {
    sample_rate: f32,
    max_delay_ms: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    lines: [Vec<f32>; 2],
    write: usize,
}

impl Allpass {
    pub fn new(sample_rate: f32, max_delay_ms: f32, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let max_delay_ms = if max_delay_ms.is_finite() {
            max_delay_ms.clamp(0.1, ABSOLUTE_MAX_DELAY_MS)
        } else {
            10.0
        };
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        target[0] = target[0].min(max_delay_ms);
        let size = ((max_delay_ms * 0.001 * rate).ceil() as usize).max(2) + 2;
        Self {
            sample_rate: rate,
            max_delay_ms,
            target,
            current: target,
            smooth: ((1.0 - (-1.0 / (0.005 * rate as f64)).exp()) as f32).clamp(0.0001, 1.0),
            lines: [vec![0.0; size], vec![0.0; size]],
            write: 0,
        }
    }

    pub fn max_delay_ms(&self) -> f32 {
        self.max_delay_ms
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !set_value(&mut self.target, id, value) {
            return false;
        }
        self.target[0] = self.target[0].min(self.max_delay_ms);
        true
    }

    pub fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.write = 0;
        self.current = self.target;
    }

    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        for (current, target) in self.current.iter_mut().zip(self.target) {
            *current += (target - *current) * self.smooth;
        }
        let [delay_ms, feedback] = self.current;
        let delay_samples = (delay_ms * 0.001 * self.sample_rate).max(1.0);
        let size = self.lines[0].len();
        let read_index = self.write as f32 - delay_samples;
        let mut out = [0.0; 2];
        for channel in 0..2 {
            let delayed = read_interpolated(&self.lines[channel], read_index);
            let x = if input[channel].is_finite() {
                input[channel]
            } else {
                0.0
            };
            let state = x + feedback * delayed;
            let y = delayed - feedback * state;
            self.lines[channel][self.write] = if state.is_finite() { state } else { 0.0 };
            out[channel] = if y.is_finite() { y } else { 0.0 };
        }
        self.write = (self.write + 1) % size;
        out
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [left, right] = output;
        for frame in 0..left.len().min(right.len()) {
            let out = self.process_sample([input[0][frame], input[1][frame]]);
            left[frame] = out[0];
            right[frame] = out[1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allpass_passes_energy_and_smears_the_impulse() {
        let mut allpass = Allpass::new(1000.0, 50.0, [10.0, 0.5]);
        let mut out = Vec::new();
        for frame in 0..200 {
            let x = if frame == 0 { 1.0 } else { 0.0 };
            out.push(allpass.process_sample([x, x])[0]);
        }
        assert!((out[0] + 0.5).abs() < 1e-6, "direct path is −g: {}", out[0]);
        assert!(
            (out[10] - 0.75).abs() < 1e-6,
            "first echo 1 − g²: {}",
            out[10]
        );
        let energy: f32 = out.iter().map(|v| v * v).sum();
        assert!((energy - 1.0).abs() < 1e-3, "unit energy: {energy}");
    }

    #[test]
    fn zero_feedback_is_a_pure_delay() {
        let mut allpass = Allpass::new(1000.0, 50.0, [5.0, 0.0]);
        let mut out = Vec::new();
        for frame in 0..10 {
            let x = if frame == 0 { 1.0 } else { 0.0 };
            out.push(allpass.process_sample([x, x])[1]);
        }
        assert!(out[..5].iter().all(|v| v.abs() < 1e-6));
        assert!((out[5] - 1.0).abs() < 1e-6);
    }
}
