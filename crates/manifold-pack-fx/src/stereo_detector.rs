//! Stereo envelopes for the gain computer. The linked path combines *before*
//! applying the time constants. Squared mode smooths power, then returns
//! amplitude. Neither mode clamps valid audio to unity or sums signed samples.

const DEFAULTS: [f32; 4] = [0., 5., 80., 0.];
const MAX: [f32; 4] = [1., 500., 5000., 1000.];

#[derive(Default, Clone, Copy)]
struct Envelope {
    value: f64,
    remaining: usize,
}

#[derive(Clone)]
pub struct StereoDetector {
    rate: f64,
    values: [f32; 4],
    attack: f64,
    release: f64,
    hold: usize,
    channels: [Envelope; 3],
}

impl StereoDetector {
    pub fn new(sample_rate: f32) -> Self {
        let rate = if sample_rate.is_finite() {
            f64::from(sample_rate.max(1.))
        } else {
            48000.
        };
        let mut detector = Self {
            rate,
            values: DEFAULTS,
            attack: 0.,
            release: 0.,
            hold: 0,
            channels: [Envelope::default(); 3],
        };
        detector.update_times();
        detector
    }

    fn update_times(&mut self) {
        let alpha = |ms: f32| {
            if ms == 0. {
                1.
            } else {
                -(-1000. / (self.rate * f64::from(ms))).exp_m1()
            }
        };
        self.attack = alpha(self.values[1]);
        self.release = alpha(self.values[2]);
        self.hold = (self.rate * f64::from(self.values[3]) / 1000.).round() as usize;
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let id = id as usize;
        if id >= MAX.len() || !value.is_finite() {
            return false;
        }
        let value = value.clamp(0., MAX[id]);
        if id == 0 {
            let new_mode = value.round();
            if new_mode != self.values[0] {
                // Retain the previous output amplitude when changing domains.
                for channel in &mut self.channels {
                    channel.value = if new_mode == 0. {
                        channel.value.sqrt()
                    } else {
                        channel.value * channel.value
                    };
                }
                self.values[0] = new_mode;
            }
        } else if self.values[id] != value {
            self.values[id] = value;
            self.update_times();
            if id == 3 {
                for channel in &mut self.channels {
                    channel.remaining = channel.remaining.min(self.hold);
                }
            }
        }
        true
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        self.values.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.channels.fill(Envelope::default());
    }

    /// Left, right, linked. All three outputs are linear amplitudes.
    #[inline]
    pub fn tick(&mut self, input: [f32; 2]) -> [f32; 3] {
        let [l, r] = input.map(|x| {
            if x.is_finite() {
                f64::from(x.abs())
            } else {
                0.
            }
        });
        let power = self.values[0] != 0.;
        let targets = if power {
            [l * l, r * r, 0.5 * (l * l + r * r)]
        } else {
            [l, r, l.max(r)]
        };
        let mut levels = [0.; 3];
        for ((level, state), target) in levels.iter_mut().zip(&mut self.channels).zip(targets) {
            let coefficient = if target >= state.value {
                state.remaining = self.hold;
                self.attack
            } else if state.remaining > 0 {
                state.remaining -= 1;
                0.
            } else {
                self.release
            };
            state.value += (target - state.value) * coefficient;
            // Keep silent tails far above the f64 denormal range.
            if state.value < 1e-100 {
                state.value = 0.;
            }
            *level = if power {
                state.value.sqrt()
            } else {
                state.value
            } as f32;
        }
        levels
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gain_computer::GainComputer;

    fn near(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 2e-6, "{actual} vs {expected}");
    }

    #[test]
    fn amplitude_power_and_hold_follow_the_declared_domain_at_four_rates() {
        for hz in [32000, 44100, 48000, 96000] {
            for mode in [0, 1] {
                let mut detector = StereoDetector::new(hz as f32);
                assert!(detector.set_parameter(0, mode as f32));
                assert!(detector.set_parameter(1, 10.));
                assert!(detector.set_parameter(2, 100.));
                assert!(detector.set_parameter(3, 5.));
                let mut actual = [0.; 3];
                for _ in 0..hz / 100 {
                    actual = detector.tick([0.25, -1.]);
                }
                let a = 1. - (-1.0_f32).exp();
                let risen = if mode == 0 { a } else { a.sqrt() };
                near(actual[0], risen * 0.25);
                near(actual[1], risen);
                near(
                    actual[2],
                    risen
                        * if mode == 0 {
                            1.
                        } else {
                            (17.0_f32 / 32.).sqrt()
                        },
                );
                for _ in 0..(hz + 100) / 200 {
                    assert_eq!(detector.tick([0.; 2]), actual);
                }
                for _ in 0..hz / 10 {
                    actual = detector.tick([0.; 2]);
                }
                near(
                    actual[1],
                    risen
                        * if mode == 0 {
                            (-1.0_f32).exp()
                        } else {
                            (-0.5_f32).exp()
                        },
                );
            }
        }
    }

    #[test]
    fn silent_key_unity_and_right_only_key_match_the_gain_curve() {
        for hz in [32000, 44100, 48000, 96000] {
            let mut d = StereoDetector::new(hz as f32);
            let mut gain = GainComputer::new();
            assert!(d.set_parameter(1, 0.));
            assert!(d.set_parameter(2, 0.));
            assert!(gain.set_parameter(1, -12.));
            assert!(gain.set_parameter(3, 0.));
            let mut linear = [0.; 3];
            let mut db = [0.; 3];
            // Unchanged programme signal, external key connected.
            for key in [[0., 0.], [0., -1.], [0., 0.]] {
                let level = d.tick(key);
                gain.process_control_with_db(&level, &mut linear, Some(&mut db));
                near(linear[0], 1.);
                for k in [1, 2] {
                    let target = if key[1] == 0. { 0. } else { -9. };
                    near(db[k], target);
                    near(0.4 * linear[k], 0.4 * 10_f32.powf(target * 0.05));
                }
            }
        }
    }

    #[test]
    fn input_headroom_invalid_data_domain_switch_and_reset() {
        let mut d = StereoDetector::new(48000.);
        d.set_parameter(1, 0.);
        d.set_parameter(3, 5.);
        assert_eq!(d.tick([2., -2.]), [2.; 3]);
        d.set_parameter(0, 1.);
        assert_eq!(d.tick([0.; 2]), [2.; 3]);
        d.set_parameter(0, 0.);
        assert_eq!(d.tick([0.; 2]), [2.; 3]);
        d.reset();
        assert_eq!(d.tick([f32::NAN, f32::INFINITY]), [0.; 3]);
        assert!(!d.set_parameter(2, f32::NAN));
        assert!(!d.set_parameter(4, 1.));
        assert_eq!(d.parameter_target(2), Some(80.));
        d.set_parameter(0, 1.);
        near(d.tick([0., -1.])[2], 0.5_f32.sqrt());
        d.set_parameter(3, 0.);
        d.set_parameter(2, 0.);
        assert_eq!(d.tick([0.; 2]), [0.; 3]);
    }
}
