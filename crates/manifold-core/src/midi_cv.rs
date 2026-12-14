//! MIDI continuous control as graph control signals: `midi-cc` follows one
//! controller number, `midi-bend` follows the pitch wheel. Both smooth the
//! stepped MIDI values with a one-pole so a knob sweep is a ramp, not stairs.

use crate::events::EventKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiCvSource {
    /// Controller value 0–127 as 0–1.
    ControlChange,
    /// 14-bit wheel as −1–1 with 8192 at rest.
    PitchBend,
}

/// Channel 16 means any channel.
pub const ANY_CHANNEL: u8 = 16;
pub const CC_DEFAULTS: [f32; 3] = [1.0, ANY_CHANNEL as f32, 5.0];
pub const BEND_DEFAULTS: [f32; 2] = [ANY_CHANNEL as f32, 5.0];

pub struct MidiCv {
    source: MidiCvSource,
    sample_rate: f32,
    controller: u8,
    channel: u8,
    smooth_ms: f32,
    coefficient: f32,
    target: f32,
    current: f32,
}

impl MidiCv {
    pub fn new(sample_rate: f32, source: MidiCvSource, params: &[f32]) -> Self {
        let mut node = Self {
            source,
            sample_rate: if sample_rate > 1.0 {
                sample_rate
            } else {
                48_000.0
            },
            controller: 1,
            channel: ANY_CHANNEL,
            smooth_ms: 5.0,
            coefficient: 1.0,
            target: 0.0,
            current: 0.0,
        };
        for (id, value) in params.iter().enumerate() {
            node.set_parameter(id as u32, *value);
        }
        node.refresh_coefficient();
        node
    }

    fn refresh_coefficient(&mut self) {
        self.coefficient = if self.smooth_ms <= 0.0 {
            1.0
        } else {
            (1.0 - (-1.0 / (self.smooth_ms * 0.001 * self.sample_rate)).exp()).clamp(0.0001, 1.0)
        };
    }

    /// Parameter ids: cc = controller, channel, smooth ms; bend = channel, smooth ms.
    fn slot(&self, id: u32) -> Option<u32> {
        match (self.source, id) {
            (MidiCvSource::ControlChange, 0..=2) => Some(id),
            (MidiCvSource::PitchBend, 0..=1) => Some(id + 1),
            _ => None,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match self.slot(id)? {
            0 => f32::from(self.controller),
            1 => f32::from(self.channel),
            _ => self.smooth_ms,
        })
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match self.slot(id) {
            Some(0) => self.controller = value.round().clamp(0.0, 127.0) as u8,
            Some(1) => self.channel = value.round().clamp(0.0, f32::from(ANY_CHANNEL)) as u8,
            Some(_) => {
                self.smooth_ms = value.clamp(0.0, 500.0);
                self.refresh_coefficient();
            }
            None => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.current = self.target;
    }

    fn channel_matches(&self, channel: u8) -> bool {
        self.channel == ANY_CHANNEL || self.channel == channel
    }

    pub fn event(&mut self, event: EventKind) {
        match (self.source, event) {
            (
                MidiCvSource::ControlChange,
                EventKind::ControlChange {
                    channel,
                    controller,
                    value,
                },
            ) if controller == self.controller && self.channel_matches(channel) => {
                self.target = f32::from(value.min(127)) / 127.0;
            }
            (MidiCvSource::PitchBend, EventKind::PitchBend { channel, value })
                if self.channel_matches(channel) =>
            {
                self.target = (f32::from(value.min(16383)) - 8192.0) / 8192.0;
            }
            _ => {}
        }
    }

    pub fn value(&self) -> f32 {
        self.current
    }

    pub fn process(&mut self, out: &mut [f32]) {
        for sample in out {
            self.current += (self.target - self.current) * self.coefficient;
            *sample = self.current;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cc_follows_its_controller_and_channel_only() {
        let mut node = MidiCv::new(8_000.0, MidiCvSource::ControlChange, &[74.0, 2.0, 0.0]);
        node.event(EventKind::ControlChange {
            channel: 2,
            controller: 1,
            value: 127,
        });
        node.event(EventKind::ControlChange {
            channel: 0,
            controller: 74,
            value: 127,
        });
        let mut out = [0.0; 4];
        node.process(&mut out);
        assert_eq!(out, [0.0; 4], "other controller and other channel ignored");
        node.event(EventKind::ControlChange {
            channel: 2,
            controller: 74,
            value: 127,
        });
        node.process(&mut out);
        assert_eq!(out, [1.0; 4], "no smoothing: immediate");
        assert_eq!(node.target_parameter(0), Some(74.0));
        assert!(node.set_parameter(1, f32::from(ANY_CHANNEL)));
        node.event(EventKind::ControlChange {
            channel: 9,
            controller: 74,
            value: 0,
        });
        node.process(&mut out);
        assert_eq!(out, [0.0; 4], "any channel");
    }

    #[test]
    fn bend_is_bipolar_and_smoothing_ramps() {
        let mut node = MidiCv::new(
            8_000.0,
            MidiCvSource::PitchBend,
            &[ANY_CHANNEL as f32, 10.0],
        );
        assert_eq!(node.target_parameter(1), Some(10.0));
        assert_eq!(
            node.target_parameter(2),
            None,
            "bend has no controller parameter"
        );
        let mut out = [0.0; 80];
        node.process(&mut out);
        assert!(out.iter().all(|v| *v == 0.0), "at rest");
        node.event(EventKind::PitchBend {
            channel: 0,
            value: 16383,
        });
        node.process(&mut out);
        assert!(out[0] > 0.0 && out[0] < 0.1, "ramps from rest: {}", out[0]);
        assert!(out[79] > out[0], "still rising within 10 ms");
        node.event(EventKind::PitchBend {
            channel: 0,
            value: 0,
        });
        for _ in 0..20 {
            node.process(&mut out);
        }
        assert!((out[79] + 1.0).abs() < 1e-3, "settles at -1: {}", out[79]);
    }
}
