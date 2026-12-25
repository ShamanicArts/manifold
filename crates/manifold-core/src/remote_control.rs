//! Host-fed control sources. `control-input` is a control value that any host
//! route can set: OSC or UDP/TCP messages addressed to the node's path, agent
//! and script events, or the parameter by hand. `link-clock` follows the host's
//! Ableton Link session (tempo, beat, play state) and runs the beat between
//! snapshots at audio rate, so the graph sees a continuous phase and
//! sample-placed beat and bar ticks rather than 50 ms control updates.
//!
//! Both receive `EventKind::Control { index, value }`; neither has signal
//! inputs, so no DSP kernel ever parses a network packet.

use crate::events::EventKind;

pub const CONTROL_INPUT_DEFAULTS: [f32; 2] = [0.0, 5.0];
pub const CONTROL_INPUT_RANGE: f32 = 1.0e6;

pub struct ControlInput {
    sample_rate: f32,
    smooth_ms: f32,
    coefficient: f32,
    target: f32,
    current: f32,
}

impl ControlInput {
    pub fn new(sample_rate: f32, params: [f32; 2]) -> Self {
        let mut node = Self {
            sample_rate: if sample_rate > 1.0 {
                sample_rate
            } else {
                48_000.0
            },
            smooth_ms: 5.0,
            coefficient: 1.0,
            target: 0.0,
            current: 0.0,
        };
        for (id, value) in params.into_iter().enumerate() {
            node.set_parameter(id as u32, value);
        }
        node.current = node.target;
        node
    }

    fn refresh(&mut self) {
        self.coefficient = if self.smooth_ms <= 0.0 {
            1.0
        } else {
            (1.0 - (-1.0 / (self.smooth_ms * 0.001 * self.sample_rate)).exp()).clamp(0.0001, 1.0)
        };
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.target),
            1 => Some(self.smooth_ms),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.target = value.clamp(-CONTROL_INPUT_RANGE, CONTROL_INPUT_RANGE),
            1 => {
                self.smooth_ms = value.clamp(0.0, 500.0);
                self.refresh();
            }
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.current = self.target;
    }

    /// Index 0 is the value; other indices are ignored so one routed message
    /// shape serves every host-fed node.
    pub fn event(&mut self, event: EventKind) {
        if let EventKind::Control { index: 0, value } = event {
            self.set_parameter(0, value);
        }
    }

    pub fn process(&mut self, out: &mut [f32]) {
        for sample in out {
            self.current += (self.target - self.current) * self.coefficient;
            *sample = self.current;
        }
    }
}

pub const LINK_CLOCK_DEFAULTS: [f32; 1] = [4.0];
pub const LINK_TEMPO: u8 = 0;
pub const LINK_BEAT: u8 = 1;
pub const LINK_PLAYING: u8 = 2;
pub const LINK_QUANTUM: u8 = 3;
/// Control bit mask. 1 releases tempo and position, 2 releases run state.
pub const LINK_RELEASE: u8 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LinkClockFrame {
    /// Position within the quantum, 0–1.
    pub phase: f32,
    /// One-sample pulse on each beat.
    pub beat: f32,
    /// One-sample pulse on each bar (quantum boundary).
    pub bar: f32,
    /// High for the first half of each beat.
    pub gate: f32,
    pub tempo: f32,
    pub playing: f32,
}

pub struct LinkClock {
    sample_rate: f64,
    quantum: f32,
    tempo: f64,
    beat: f64,
    playing: bool,
    synced: bool,
    play_override: bool,
    origin: f64,
    beat_error: f64,
    has_host_anchor: bool,
    last_beat_idx: i64,
    last_bar_idx: i64,
    pending_beat_tick: bool,
    pending_bar_tick: bool,
    bias: f64,
    last: LinkClockFrame,
}

impl LinkClock {
    pub fn new(sample_rate: f32, params: [f32; 1]) -> Self {
        let mut node = Self {
            sample_rate: if sample_rate > 1.0 {
                f64::from(sample_rate)
            } else {
                48_000.0
            },
            quantum: 4.0,
            tempo: 120.0,
            beat: 0.0,
            playing: false,
            synced: false,
            play_override: false,
            origin: 0.0,
            beat_error: 0.0,
            has_host_anchor: false,
            last_beat_idx: 0,
            last_bar_idx: 0,
            pending_beat_tick: false,
            pending_bar_tick: false,
            bias: 0.0,
            last: LinkClockFrame::default(),
        };
        for (id, value) in params.into_iter().enumerate() {
            node.set_parameter(id as u32, value);
        }
        node
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.quantum),
            _ => None,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() || id != 0 {
            return false;
        }
        self.set_grid(value.clamp(0.25, 64.0), 0.0);
        true
    }

    fn set_grid(&mut self, quantum: f32, origin: f64) {
        if self.quantum != quantum || (self.origin - origin).abs() > 1e-9 {
            self.quantum = quantum;
            self.origin = origin;
            self.last_bar_idx = ((self.beat - origin) / f64::from(quantum)).floor() as i64;
            self.pending_bar_tick = false;
        }
    }

    fn release_grid(&mut self) {
        self.synced = false;
        self.has_host_anchor = false;
        self.bias = 0.0;
        self.beat_error = 0.0;
        self.pending_beat_tick = false;
        self.pending_bar_tick = false;
    }

    pub fn reset(&mut self) {
        self.release_grid();
        self.play_override = false;
        self.playing = false;
        self.origin = 0.0;
        self.last_beat_idx = self.beat.floor() as i64;
        self.last_bar_idx = (self.beat / f64::from(self.quantum)).floor() as i64;
        self.pending_beat_tick = false;
        self.pending_bar_tick = false;
        self.last = LinkClockFrame::default();
    }

    pub fn last(&self) -> LinkClockFrame {
        self.last
    }

    /// Lock `LinkClock` to DAW host transport when explicit Link events have
    /// not taken ownership.
    pub fn apply_host_transport(&mut self, transport: crate::TransportState) {
        if !transport.valid {
            return;
        }
        if !self.play_override {
            self.playing = transport.playing;
        }
        if self.synced {
            return;
        }
        if transport.tempo_bpm.is_finite() && transport.tempo_bpm > 0.0 {
            self.tempo = transport.tempo_bpm.clamp(20.0, 999.0);
        }
        if transport.time_sig_num > 0 && transport.time_sig_den > 0 {
            let q = (4.0 * f32::from(transport.time_sig_num) / f32::from(transport.time_sig_den))
                .clamp(0.25, 64.0);
            let origin = if transport.bar_start_ppq.is_finite() {
                transport.bar_start_ppq.rem_euclid(f64::from(q))
            } else {
                0.0
            };
            self.set_grid(q, origin);
        }
        let quantum = f64::from(self.quantum);
        if transport.ppq_position.is_finite() {
            let next_beat = transport.ppq_position;
            let next_beat_idx = next_beat.floor() as i64;
            let next_bar_idx = ((next_beat - self.origin) / quantum).floor() as i64;
            let delta = next_beat - self.beat;
            if self.has_host_anchor && self.playing && delta.abs() < 0.5 {
                // Preserve exact integer beat/bar crossings that land on a block
                // or event-split boundary without double-firing when the previous
                // sub-span already crossed the boundary.
                if next_beat_idx > self.last_beat_idx {
                    self.pending_beat_tick = true;
                    self.last_beat_idx = next_beat_idx;
                }
                if next_bar_idx > self.last_bar_idx {
                    self.pending_bar_tick = true;
                    self.last_bar_idx = next_bar_idx;
                }
            } else {
                self.last_beat_idx = next_beat_idx;
                self.last_bar_idx = next_bar_idx;
                self.pending_beat_tick = false;
                self.pending_bar_tick = false;
            }
            self.beat = next_beat;
            self.has_host_anchor = true;
            self.beat_error = 0.0;
        }
    }

    pub fn event(&mut self, event: EventKind) {
        let EventKind::Control { index, value } = event else {
            return;
        };
        if !value.is_finite() {
            return;
        }
        match index {
            LINK_TEMPO if value > 0.0 => self.tempo = f64::from(value.clamp(20.0, 999.0)),
            LINK_BEAT => {
                // Snapshots arrive every few tens of milliseconds and each one
                // is a little old by the time it reaches the graph. The clock
                // runs itself between them; a small error is slewed out over
                // the next snapshots so a constant delivery delay becomes a
                // constant offset instead of a yank backwards every update,
                // and only a large error (a transport jump) is taken at once.
                let beat = f64::from(value);
                let error = beat - self.beat;
                if !self.synced || error.abs() > 0.5 {
                    self.beat = beat;
                    self.origin = 0.0;
                    self.beat_error = 0.0;
                    self.last_beat_idx = beat.floor() as i64;
                    self.last_bar_idx = (beat / f64::from(self.quantum)).floor() as i64;
                    self.pending_beat_tick = false;
                    self.pending_bar_tick = false;
                    self.bias = 0.0;
                    self.synced = true;
                } else {
                    // Every snapshot reads behind the running clock by about
                    // the same delivery delay. Track that bias and correct only
                    // what moves, so a steady delay never slows the clock.
                    self.bias += (error - self.bias) * 0.2;
                    self.beat += (error - self.bias) * 0.1;
                }
            }
            LINK_PLAYING => {
                self.play_override = true;
                self.playing = value >= 0.5;
            }
            LINK_RELEASE if matches!(value, 1.0 | 2.0 | 3.0) => {
                if value as u8 & 1 != 0 {
                    self.release_grid();
                }
                if value as u8 & 2 != 0 {
                    self.play_override = false;
                    self.playing = false;
                }
            }
            LINK_QUANTUM => {
                self.set_parameter(0, value);
            }
            _ => {}
        }
    }

    pub fn process_sample(&mut self) -> LinkClockFrame {
        let quantum = f64::from(self.quantum);
        let should_advance = !self.has_host_anchor || self.synced || self.playing;
        let (beat_tick, bar_tick) = if should_advance {
            // Compensated accumulation keeps exact fractional-meter boundaries
            // from slipping one sample on long blocks without host anchors.
            let increment = self.tempo / 60.0 / self.sample_rate - self.beat_error;
            let next = self.beat + increment;
            self.beat_error = (next - self.beat) - increment;
            self.beat = next;
            let after_beat_idx = self.beat.floor() as i64;
            let after_bar_idx = ((self.beat - self.origin) / quantum).floor() as i64;
            let b_tick = self.pending_beat_tick || after_beat_idx > self.last_beat_idx;
            let r_tick = self.pending_bar_tick || after_bar_idx > self.last_bar_idx;
            if after_beat_idx > self.last_beat_idx {
                self.last_beat_idx = after_beat_idx;
            }
            if after_bar_idx > self.last_bar_idx {
                self.last_bar_idx = after_bar_idx;
            }
            self.pending_beat_tick = false;
            self.pending_bar_tick = false;
            (b_tick, r_tick)
        } else {
            self.pending_beat_tick = false;
            self.pending_bar_tick = false;
            (false, false)
        };
        let within = (self.beat - self.origin).rem_euclid(quantum);
        self.last = LinkClockFrame {
            phase: (within / quantum) as f32,
            beat: f32::from(beat_tick),
            bar: f32::from(bar_tick),
            gate: f32::from(self.beat.rem_euclid(1.0) < 0.5),
            tempo: self.tempo as f32,
            playing: f32::from(self.playing),
        };
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn odd_meter(ppq: f64, origin: f64) -> crate::TransportState {
        crate::TransportState {
            valid: true,
            playing: true,
            tempo_bpm: 120.0,
            ppq_position: ppq,
            bar_start_ppq: origin,
            time_sig_num: 7,
            time_sig_den: 8,
        }
    }

    #[test]
    fn fractional_grid_preserves_meter_origin_and_period_across_splits() {
        for block in [1, 17, 63, 128, 511, 200_000] {
            let mut node = LinkClock::new(48000.0, [4.0]);
            let mut bars = Vec::new();
            for i in 0..168_002usize {
                if i % block == 0 {
                    let ppq = i as f64 / 24_000.0;
                    node.apply_host_transport(odd_meter(ppq, (ppq / 3.5).floor() * 3.5));
                }
                if node.process_sample().bar > 0.0 {
                    bars.push(i + 1);
                }
            }
            assert_eq!(node.target_parameter(0), Some(3.5));
            assert_eq!(bars.len(), 2, "block={block} {bars:?}");
            for (&frame, expected) in bars.iter().zip([84_000, 168_000]) {
                assert_eq!(frame, expected, "block={block}");
            }
        }
        let mut node = LinkClock::new(48_000.0, [4.0]);
        node.apply_host_transport(odd_meter(5.25, 3.5 + 0.75));
        assert!((node.process_sample().phase - 1.0 / 3.5).abs() < 0.0001);
    }

    #[test]
    fn explicit_play_and_grid_return_independently_to_the_host() {
        let mut n = LinkClock::new(48_000.0, [4.0]);
        for value in [0.25, 3.5, 4.0, 32.0, 64.0] {
            n.event(EventKind::Control {
                index: LINK_QUANTUM,
                value,
            });
            assert_eq!(n.target_parameter(0), Some(value));
        }
        let host = odd_meter(0.0, 0.0);
        for (index, value) in [(LINK_TEMPO, 123.0), (LINK_BEAT, 10.0), (LINK_PLAYING, 0.0)] {
            n.event(EventKind::Control { index, value });
        }
        n.apply_host_transport(host);
        let f = n.process_sample();
        assert_eq!((f.tempo, f.playing), (123.0, 0.0));
        n.event(EventKind::Control {
            index: LINK_RELEASE,
            value: 2.0,
        });
        n.apply_host_transport(host);
        let f = n.process_sample();
        assert_eq!((f.tempo, f.playing), (123.0, 1.0));
        n.event(EventKind::Control {
            index: LINK_PLAYING,
            value: 0.0,
        });
        n.event(EventKind::Control {
            index: LINK_RELEASE,
            value: 1.0,
        });
        n.apply_host_transport(host);
        let f = n.process_sample();
        assert_eq!((f.tempo, f.playing, f.phase), (120.0, 0.0, 0.0));
        n.event(EventKind::Control {
            index: LINK_BEAT,
            value: 81.0,
        });
        n.reset();
        n.apply_host_transport(host);
        let f = n.process_sample();
        assert_eq!((f.tempo, f.playing, f.beat, f.bar), (120.0, 1.0, 0.0, 0.0));
    }

    #[test]
    fn control_input_follows_events_and_the_parameter_with_smoothing() {
        let mut node = ControlInput::new(8_000.0, [220.0, 0.0]);
        let mut out = [0.0; 8];
        node.process(&mut out);
        assert_eq!(out, [220.0; 8], "starts on its parameter value");
        node.event(EventKind::Control {
            index: 0,
            value: 440.0,
        });
        node.process(&mut out);
        assert_eq!(out, [440.0; 8], "no smoothing: immediate");
        assert_eq!(
            node.target_parameter(0),
            Some(440.0),
            "the event is the new parameter value"
        );
        node.event(EventKind::Control {
            index: 1,
            value: 1.0,
        });
        node.process(&mut out);
        assert_eq!(out, [440.0; 8], "other indices are ignored");
        assert!(node.set_parameter(1, 10.0));
        assert!(node.set_parameter(0, 0.0));
        node.process(&mut out);
        assert!(
            out[0] > 400.0 && out[7] < out[0],
            "ramps down over 10 ms: {out:?}"
        );
    }

    #[test]
    fn link_clock_runs_the_beat_between_snapshots_and_ticks_bars() {
        // 120 BPM at 1 kHz: a beat every 500 samples, a bar every 2000.
        let mut node = LinkClock::new(1_000.0, [4.0]);
        node.event(EventKind::Control {
            index: LINK_TEMPO,
            value: 120.0,
        });
        node.event(EventKind::Control {
            index: LINK_BEAT,
            value: 0.0,
        });
        node.event(EventKind::Control {
            index: LINK_PLAYING,
            value: 1.0,
        });
        let (mut beats, mut bars) = (0, 0);
        // 4100 samples: beat 8.2, so the eighth beat and second bar have passed.
        for _ in 0..4_100 {
            let frame = node.process_sample();
            beats += frame.beat as u32;
            bars += frame.bar as u32;
        }
        assert_eq!((beats, bars), (8, 2));
        let frame = node.last();
        assert!(
            (frame.phase - 0.05).abs() < 0.005,
            "0.2 beats into the bar: {}",
            frame.phase
        );
        assert_eq!((frame.tempo, frame.playing), (120.0, 1.0));
        // A slightly late snapshot nudges the beat; a jump is taken at once.
        node.event(EventKind::Control {
            index: LINK_BEAT,
            value: 8.1,
        });
        let nudged = node.process_sample().phase;
        assert!(
            nudged > 0.045 && nudged < 0.05,
            "a fraction of the 0.1 beat error: {nudged}"
        );
        // Snapshots that stay the same amount behind stop moving the clock.
        for _ in 0..40 {
            let behind = (node.beat - 0.1) as f32;
            node.event(EventKind::Control {
                index: LINK_BEAT,
                value: behind,
            });
            node.process_sample();
        }
        let before = node.beat;
        node.event(EventKind::Control {
            index: LINK_BEAT,
            value: (before - 0.1) as f32,
        });
        assert!(
            (node.beat - before).abs() < 1e-3,
            "a steady delay is bias, not drift: {}",
            node.beat - before
        );
        node.event(EventKind::Control {
            index: LINK_BEAT,
            value: 10.0,
        });
        assert!(
            (node.process_sample().phase - 0.5).abs() < 0.01,
            "jumped to beat 10 of a 4 quantum"
        );
        node.event(EventKind::Control {
            index: LINK_PLAYING,
            value: 0.0,
        });
        assert_eq!(node.process_sample().playing, 0.0);
    }

    #[test]
    fn link_clock_host_transport_is_partition_and_split_invariant() {
        // 48 kHz @ 120 BPM = 24_000 samples/beat; 8 beats = 192_000 samples.
        let sr = 48_000.0_f64;
        let total_frames = 192_000usize;
        for block_size in [32usize, 64, 128, 512] {
            let mut node = LinkClock::new(sr as f32, [4.0]);
            let mut beats = 0u32;
            let mut bars = 0u32;
            let mut pos = 0usize;
            while pos < total_frames {
                let n = block_size.min(total_frames - pos);
                let ppq = (pos as f64 / sr) * 2.0; // 120 BPM = 2 beats/sec
                node.apply_host_transport(crate::TransportState {
                    valid: true,
                    playing: true,
                    tempo_bpm: 120.0,
                    ppq_position: ppq,
                    bar_start_ppq: (ppq / 4.0).floor() * 4.0,
                    time_sig_num: 4,
                    time_sig_den: 4,
                });
                for _ in 0..n {
                    let frame = node.process_sample();
                    beats += frame.beat as u32;
                    bars += frame.bar as u32;
                }
                pos += n;
            }
            // Final boundary anchor at exact beat 8.0 triggers the 8th beat / 2nd bar.
            node.apply_host_transport(crate::TransportState {
                valid: true,
                playing: true,
                tempo_bpm: 120.0,
                ppq_position: 8.0,
                bar_start_ppq: 8.0,
                time_sig_num: 4,
                time_sig_den: 4,
            });
            let f = node.process_sample();
            beats += f.beat as u32;
            bars += f.bar as u32;
            assert_eq!(
                (beats, bars),
                (8, 2),
                "block_size={block_size} missed or doubled pulses"
            );
        }

        // Stopped host transport must emit zero beat/bar pulses.
        let mut stopped = LinkClock::new(sr as f32, [4.0]);
        for _ in 0..100 {
            stopped.apply_host_transport(crate::TransportState {
                valid: true,
                playing: false,
                tempo_bpm: 120.0,
                ppq_position: 1.9999,
                bar_start_ppq: 0.0,
                time_sig_num: 4,
                time_sig_den: 4,
            });
            for _ in 0..128 {
                let frame = stopped.process_sample();
                assert_eq!(frame.beat, 0.0);
                assert_eq!(frame.bar, 0.0);
            }
        }
    }
}
