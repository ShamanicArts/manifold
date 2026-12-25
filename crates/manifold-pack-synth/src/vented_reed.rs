//! Quasistatic inward-striking reed, two bidirectional bore sections and
//! a variable resistive register vent. Pressure is normalized to closure,
//! wave impedance to one. The pickup observes DC-blocked mouth pressure.

use std::f32::consts::TAU;

pub(crate) const PARAMETERS: [(&str, f32, f32, f32); 9] = [
    ("freqHz", 40.0, 1200.0, 185.0),
    ("pressure", 0.0, 1.4, 0.51),
    ("aperture", 0.0, 0.78, 0.56),
    ("vent", 0.0, 1.0, 0.0),
    ("cutoffHz", 1500.0, 10000.0, 4000.0),
    ("noise", 0.0, 0.02, 0.0005),
    ("attackMs", 1.0, 45.0, 6.0),
    ("level", 0.0, 0.8, 0.32),
    ("hold", 0.0, 1.0, 0.0),
];

// delta + aperture * max(0,1-delta) * sign(delta) * sqrt(abs(delta))
//     = blowing pressure - 2 * returning wave.
// The open branch increases strictly for aperture < 1. Solve in
// x = sqrt(abs(delta)) to avoid a singular derivative at the origin.
// The nonnegative root lies between 0 and sqrt(abs(incident)).
fn pressure_drop(incident: f32, aperture: f32) -> f32 {
    if incident >= 1.0 || incident == 0.0 || aperture == 0.0 {
        return incident;
    }
    let t = incident.abs();
    let sign = incident.signum();
    let upper = t.sqrt();
    let mut x = t / ((t + 0.25 * aperture * aperture).sqrt() + 0.5 * aperture);
    for _ in 0..5 {
        let d = sign * x * x;
        let residual = x * x + aperture * x * (1.0 - d) - t;
        let slope = 2.0 * x + aperture * (1.0 - 3.0 * d);
        x = (x - residual / slope.max(1e-12)).clamp(0.0, upper);
    }
    sign * x * x
}

fn junction(a: f32, b: f32, vent: f32) -> (f32, f32) {
    // Equal pressure, outward volume velocities sum to zero. A fixed
    // nonnegative shunt absorbs vent * pressure^2 wave power.
    let pressure = 2.0 * (a + b) / (2.0 + vent);
    (pressure - a, pressure - b)
}

#[derive(Clone, Copy, Default)]
struct State {
    write: usize,
    valid: usize,
    length: f32,
    pressure: f32,
    vent: f32,
    reflected: f32,
    dc: f32,
    random: u32,
    release: u32,
    active: bool,
}

pub(crate) struct VentedReed {
    rate: f32,
    params: [f32; PARAMETERS.len()],
    // One pair of oppositely directed pressure waves per bore section.
    paths: Vec<[f32; 4]>,
    state: State,
    attack: f32,
    decay: f32,
    motion: f32,
    bell: f32,
    dc: f32,
    tail: u32,
}

impl VentedReed {
    pub(crate) fn new(rate: f32) -> Self {
        let mut reed = Self {
            rate,
            params: PARAMETERS.map(|(_, _, _, default)| default),
            paths: vec![[0.0; 4]; (rate / (4.0 * PARAMETERS[0].1)).ceil() as usize + 3],
            state: State::default(),
            attack: 0.0,
            decay: 1.0 - (-1.0 / (0.016 * rate)).exp(),
            motion: 1.0 - (-1.0 / (0.004 * rate)).exp(),
            bell: 0.0,
            dc: 1.0 - (-TAU * 16.0 / rate).exp(),
            tail: (rate * 0.5).ceil() as u32,
        };
        reed.update_filters();
        reed
    }

    fn update_filters(&mut self) {
        self.bell = 1.0 - (-TAU * self.params[4].min(self.rate * 0.45) / self.rate).exp();
        self.attack = 1.0 - (-1000.0 / (self.rate * self.params[6])).exp();
    }

    pub(crate) fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let Some(&(_, min, max, _)) = PARAMETERS.get(id as usize) else {
            return false;
        };
        if !value.is_finite() {
            return false;
        }
        self.params[id as usize] = if id == 8 {
            f32::from(value >= 0.5)
        } else {
            value.clamp(min, max)
        };
        if matches!(id, 4 | 6) {
            self.update_filters();
        }
        true
    }

    pub(crate) fn parameter_target(&self, id: u32) -> Option<f32> {
        self.params.get(id as usize).copied()
    }

    pub(crate) fn reset(&mut self) {
        // Invalidate previous wave history without clearing the delay storage.
        self.state = State::default();
    }

    pub(crate) fn tail_samples(&self) -> Option<u32> {
        (self.params[8] < 0.5).then_some(self.tail)
    }

    pub(crate) fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if previous.rate != self.rate {
            return false;
        }
        self.state = previous.state;
        self.paths.copy_from_slice(&previous.paths);
        true
    }

    fn read(&self, offset: usize, length: f32) -> (f32, f32) {
        let frames = length as usize;
        if frames > self.state.valid {
            return (0.0, 0.0);
        }
        let fraction = length - frames as f32;
        let n = self.paths.len();
        let at = self.state.write + n - frames;
        let index = if at >= n { at - n } else { at };
        let next = if index == 0 { n - 1 } else { index - 1 };
        let sample = |lane: usize| {
            let near = self.paths[index][lane];
            let far = if frames < self.state.valid {
                self.paths[next][lane]
            } else {
                0.0
            };
            near + fraction * (far - near)
        };
        (sample(offset), sample(offset + 1))
    }

    fn tick(&mut self, pitch: f32, gate: f32, blow: f32, register: f32) -> f32 {
        let open = gate > 0.5 || self.params[8] >= 0.5;
        if !open && !self.state.active {
            return 0.0;
        }
        let freq = if pitch > 0.0 { pitch } else { self.params[0] };
        // Compensate the low-frequency delay of the one-pole radiation filter.
        let desired =
            (self.rate / (4.0 * freq.clamp(40.0, 1200.0)) - 0.5 * (1.0 / self.bell - 1.0)).max(6.0);
        let vent = (self.params[3] + register).clamp(0.0, 1.0);
        if !self.state.active {
            self.state.active = true;
            self.state.length = desired;
            self.state.vent = vent;
            self.state.random = 0x6ae3_4175;
        }
        if open {
            self.state.release = self.tail;
        } else {
            self.state.release -= 1;
            if self.state.release == 0 {
                self.reset();
                return 0.0;
            }
        }
        self.state.length += self.motion * (desired - self.state.length);
        self.state.vent += self.motion * (vent - self.state.vent);
        let target = if open {
            (self.params[1] + blow).clamp(0.0, 1.4)
        } else {
            0.0
        };
        let k = if target > self.state.pressure {
            self.attack
        } else {
            self.decay
        };
        self.state.pressure += k * (target - self.state.pressure);
        self.state.random = self
            .state
            .random
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        let noise = self.state.random as f32 * (2.0 / u32::MAX as f32) - 1.0;
        let pressure = self.state.pressure * (1.0 + self.params[5] * noise);
        let (a, incoming) = self.read(0, self.state.length / 3.0);
        let (bell, b) = self.read(2, self.state.length * (2.0 / 3.0));
        let mouth = pressure - pressure_drop(pressure - 2.0 * incoming, self.params[2]);
        let (left, right) = junction(a, b, self.state.vent);
        self.state.reflected += self.bell * (bell - self.state.reflected);
        // Changing propagation times can inject work. Limit stored pressure
        // during extreme retuning independently of the output level.
        let waves = [mouth - incoming, left, right, -0.965 * self.state.reflected];
        self.paths[self.state.write] = waves.map(|x| x.clamp(-2.0, 2.0) * 0.995);
        self.state.valid = (self.state.valid + 1).min(self.paths.len());
        self.state.write += 1;
        if self.state.write == self.paths.len() {
            self.state.write = 0;
        }
        self.state.dc += self.dc * (mouth - self.state.dc);
        let fade = (self.state.release as f32 / (0.01 * self.rate)).min(1.0);
        ((mouth - self.state.dc) * self.params[7] * fade).clamp(-1.0, 1.0)
    }

    pub(crate) fn process(&mut self, inputs: [Option<&[f32]>; 4], [left, right]: [&mut [f32]; 2]) {
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let [pitch, gate, blow, register] = inputs.map(|port| {
                port.and_then(|cv| cv.get(i))
                    .copied()
                    .filter(|x| x.is_finite())
                    .unwrap_or(0.0)
            });
            *l = self.tick(pitch, gate, blow, register);
            *r = *l;
        }
    }
}

#[cfg(test)]
mod tests;
