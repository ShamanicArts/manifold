//! Audio-rate control oscillator. It emits bipolar CV, not an audio signal.
//! Supports free Hz rates, tempo-synced beat divisions, and rising-edge phase reset.

/// Beats per cycle for tempo-synced LFO divisions:
/// 0: 4/1, 1: 2/1, 2: 1/1, 3: 1/2, 4: 1/4, 5: 1/8, 6: 1/8d, 7: 1/16, 8: 1/16t.
const DIVISION_BEATS: [f64; 9] = [16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.75, 0.25, 1.0 / 6.0];

pub struct Lfo {
    sample_rate: f64,
    phase: f64,
    waveform: u32,
    rate: f64,
    sync: bool,
    division: usize,
    tempo: f64,
    prev_reset: f32,
    phase_offset: f64,
    sh_value: f32,
    rng: u32,
}

impl Lfo {
    pub fn new(sample_rate: f32, waveform: u32, rate: f32) -> Self {
        Self {
            sample_rate: sample_rate as f64,
            phase: 0.0,
            waveform: waveform.min(5),
            rate: rate.clamp(0.05, 20.0) as f64,
            sync: false,
            division: 4, // 1/4 note
            tempo: 120.0,
            prev_reset: 0.0,
            phase_offset: 0.0,
            sh_value: 0.0,
            rng: 0x9E37_79B9,
        }
    }

    #[inline]
    fn next_sh(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.waveform = value.round().clamp(0.0, 5.0) as u32,
            1 => self.rate = value.clamp(0.05, 20.0) as f64,
            2 => self.sync = value >= 0.5,
            3 => self.division = value.round().clamp(0.0, 8.0) as usize,
            4 => self.tempo = value.clamp(20.0, 300.0) as f64,
            5 => {
                if value >= 0.5 && self.prev_reset < 0.5 {
                    self.phase = 0.0;
                }
                self.prev_reset = if value >= 0.5 { 1.0 } else { 0.0 };
            }
            6 => self.phase_offset = (value.clamp(0.0, 1.0)) as f64,
            _ => return false,
        }
        true
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.prev_reset = 0.0;
        self.sh_value = 0.0;
        self.rng = 0x9E37_79B9;
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.waveform as f32),
            1 => Some(self.rate as f32),
            2 => Some(if self.sync { 1.0 } else { 0.0 }),
            3 => Some(self.division as f32),
            4 => Some(self.tempo as f32),
            5 => Some(self.prev_reset),
            6 => Some(self.phase_offset as f32),
            _ => None,
        }
    }

    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        self.phase = previous.phase;
        self.prev_reset = previous.prev_reset;
        self.sh_value = previous.sh_value;
        self.rng = previous.rng;
        true
    }

    pub fn sync_enabled(&self) -> bool {
        self.sync
    }

    pub fn apply_host_tempo(&mut self, tempo_bpm: f64) {
        if self.sync && tempo_bpm.is_finite() && tempo_bpm > 0.0 {
            self.tempo = tempo_bpm.clamp(20.0, 300.0);
        }
    }

    /// Lock synced LFO tempo and (while host transport is playing) beat-grid
    /// phase directly to the DAW playhead `ppq_position`.
    pub fn apply_host_transport(&mut self, transport: manifold_node::TransportState) {
        if !self.sync || !transport.valid {
            return;
        }
        if transport.tempo_bpm.is_finite() && transport.tempo_bpm > 0.0 {
            self.tempo = transport.tempo_bpm.clamp(20.0, 300.0);
        }
        if transport.playing && transport.ppq_position.is_finite() {
            let beats = DIVISION_BEATS[self.division];
            self.phase = (transport.ppq_position / beats).rem_euclid(1.0);
        }
    }

    #[inline]
    fn effective_rate(&self) -> f64 {
        if self.sync {
            (self.tempo / 60.0) / DIVISION_BEATS[self.division]
        } else {
            self.rate
        }
    }

    #[inline]
    pub fn process_sample_with_reset(&mut self, reset_cv: f32) -> f32 {
        if reset_cv > 0.5 && self.prev_reset <= 0.5 {
            self.phase = 0.0;
        }
        self.prev_reset = reset_cv;
        self.process_sample()
    }

    pub fn process_sample(&mut self) -> f32 {
        self.process_sample_with_phase().0
    }

    /// Evaluate one sample and return `(bipolar_value, raw_phase_0_to_1)`.
    pub fn process_sample_with_phase(&mut self) -> (f32, f32) {
        let p = (self.phase + self.phase_offset).rem_euclid(1.0);
        let value = match self.waveform {
            1 => {
                if p < 0.25 {
                    p * 4.0
                } else if p < 0.75 {
                    2.0 - p * 4.0
                } else {
                    p * 4.0 - 4.0
                }
            }
            2 => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            3 => p * 2.0 - 1.0, // Saw Up (ramp)
            4 => 1.0 - p * 2.0, // Saw Down
            5 => f64::from(self.sh_value),
            _ => (std::f64::consts::TAU * p).sin(),
        } as f32;
        self.phase += self.effective_rate() / self.sample_rate;
        if self.phase >= 1.0 {
            self.phase -= self.phase.floor();
            self.sh_value = self.next_sh();
        }
        (value, p as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_restarts_phase_at_current_rate() {
        let mut lfo = Lfo::new(1000.0, 0, 2.0);
        assert!(lfo.set_parameter(1, 4.0));
        for _ in 0..300 {
            lfo.process_sample();
        }
        lfo.reset();
        let mut fresh = Lfo::new(1000.0, 0, 4.0);
        for _ in 0..100 {
            assert_eq!(lfo.process_sample(), fresh.process_sample());
        }
    }

    #[test]
    fn phase_continues_across_calls() {
        let mut a = Lfo::new(1_000.0, 0, 10.0);
        let mut b = Lfo::new(1_000.0, 0, 10.0);
        let first: Vec<_> = (0..100).map(|_| a.process_sample()).collect();
        for _ in 0..50 {
            b.process_sample();
        }
        let second: Vec<_> = (0..50).map(|_| b.process_sample()).collect();
        assert_eq!(&first[50..], &second);
    }

    #[test]
    fn tempo_sync_and_trigger_reset_drive_exact_rate() {
        let mut lfo = Lfo::new(1000.0, 2, 1.0);
        assert!(lfo.set_parameter(2, 1.0)); // sync on
        assert!(lfo.set_parameter(3, 4.0)); // 1/4 note = 1 beat
        assert!(lfo.set_parameter(4, 120.0)); // 120 BPM => 2 Hz (500 samples/cycle)
        for _ in 0..250 {
            assert_eq!(lfo.process_sample_with_reset(0.0), 1.0);
        }
        assert_eq!(lfo.process_sample_with_reset(0.0), -1.0);
        // Rising edge resets phase back to 0 (+1.0 on square wave).
        assert_eq!(lfo.process_sample_with_reset(1.0), 1.0);
    }

    #[test]
    fn host_transport_locks_phase_to_ppq_playhead_across_seeks() {
        let mut lfo = Lfo::new(48_000.0, 0, 1.0);
        assert!(lfo.set_parameter(2, 1.0)); // sync on
        assert!(lfo.set_parameter(3, 4.0)); // 1/4 note = 1.0 beat
        let transport = manifold_node::TransportState {
            valid: true,
            playing: true,
            tempo_bpm: 128.0,
            ppq_position: 3.25,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
        };
        lfo.apply_host_transport(transport);
        let sample = lfo.process_sample();
        assert!(
            (sample - 1.0).abs() < 1e-5,
            "expected +1.0 at quarter-cycle, got {sample}"
        );
        let mut seeked = transport;
        seeked.ppq_position = 7.75;
        lfo.apply_host_transport(seeked);
        let sample2 = lfo.process_sample();
        assert!(
            (sample2 + 1.0).abs() < 1e-5,
            "expected -1.0 at 3/4-cycle, got {sample2}"
        );
    }
}
