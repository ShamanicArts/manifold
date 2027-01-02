//! Six- or twelve-stage stereo phaser.
//!
//! The notches sweep by octaves around a centre frequency, the way both the ear
//! and a photocell circuit hear it, so the low half of the cycle takes as long
//! as the high half. The feedback path saturates gently and blocks DC: resonance
//! thickens instead of whistling, even near full feedback.

use crate::tail::{DcBlocker, SleepGate, TailFlusher, block_peak, glide_coefficient};
use manifold_node::TransportState;
use manifold_node::dsp_math::{fast_exp2, fast_sin_unit, fast_tan, fast_tanh, wrap_unit_f32};

const DEFAULTS: [f32; 5] = [0.4, 0.7, 6.0, 0.2, 90.0];
const MAX_STAGES: usize = 12;
/// Centre of the sweep, and how far full depth moves it each way.
const CENTRE_HZ: f32 = 640.0;
const SWEEP_OCTAVES: f32 = 2.0;
/// Feedback level where the resonance starts to round off.
const FEEDBACK_HEADROOM: f32 = 1.25;
/// Samples between sweep updates; coefficients ramp linearly in between.
const CONTROL_INTERVAL: usize = 16;

pub fn defaults() -> [f32; 5] {
    DEFAULTS
}

pub fn set_value(values: &mut [f32; 5], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let bounded = match id {
        0 => value.clamp(0.1, 10.0),
        1 => value.clamp(0.0, 1.0),
        2 => {
            if value >= 9.0 {
                12.0
            } else {
                6.0
            }
        }
        3 => value.clamp(-0.95, 0.95),
        4 => value.clamp(0.0, 180.0),
        _ => return false,
    };
    values[id as usize] = bounded;
    true
}

/// One channel's allpass chain and feedback loop.
#[derive(Clone, Copy)]
struct Chain {
    stages: [f32; MAX_STAGES],
    feedback: f32,
    feedback_dc: DcBlocker,
    coefficient: f32,
}

impl Chain {
    fn new(sample_rate: f32) -> Self {
        Self {
            stages: [0.0; MAX_STAGES],
            feedback: 0.0,
            feedback_dc: DcBlocker::new(sample_rate, 20.0),
            coefficient: f32::NAN,
        }
    }

    fn clear(&mut self) {
        self.stages = [0.0; MAX_STAGES];
        self.feedback = 0.0;
        self.feedback_dc.reset();
        self.coefficient = f32::NAN;
    }

    fn level(&self) -> f32 {
        self.stages
            .iter()
            .fold(self.feedback.abs(), |peak, state| peak.max(state.abs()))
    }

    /// Shift the phase of `input` while the corner glides to `coefficient`.
    #[inline(always)]
    fn process<const STAGES: usize>(
        &mut self,
        input: &[f32],
        output: &mut [f32],
        coefficient: f32,
        feedback: f32,
    ) {
        let mut a = if self.coefficient.is_nan() {
            coefficient
        } else {
            self.coefficient
        };
        let step = (coefficient - a) / input.len() as f32;
        let mut states: [f32; STAGES] = self.stages[..STAGES].try_into().unwrap();
        let mut returned = self.feedback;
        for (out, &dry) in output.iter_mut().zip(input) {
            a += step;
            let resonance = fast_tanh(returned * (1.0 / FEEDBACK_HEADROOM)) * FEEDBACK_HEADROOM;
            let mut x = dry + self.feedback_dc.process(resonance) * feedback;
            for state in &mut states {
                let y = *state - a * x;
                *state = x + a * y;
                x = y;
            }
            returned = x;
            *out = 0.5 * (dry + x);
        }
        self.stages[..STAGES].copy_from_slice(&states);
        self.feedback = returned;
        self.coefficient = coefficient;
    }
}

/// Beats per cycle for tempo-synced phaser LFO divisions:
/// 0: 4/1, 1: 2/1, 2: 1/1, 3: 1/2, 4: 1/4, 5: 1/8, 6: 1/8d, 7: 1/16, 8: 1/16t.
const DIVISION_BEATS: [f32; 9] = [16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.75, 0.25, 1.0 / 6.0];

pub struct Phaser {
    sample_rate: f32,
    target: [f32; 5],
    current: [f32; 5],
    smooth: f32,
    chains: [Chain; 2],
    phase: f32,
    gate: SleepGate,
    tempo_sync: bool,
    division: usize,
    tempo_bpm: f32,
    host_bpm: Option<f32>,
    flusher: TailFlusher,
}

impl Phaser {
    pub fn new(sample_rate: f32, params: [f32; 5]) -> Self {
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        Self {
            sample_rate,
            target,
            current: target,
            smooth: glide_coefficient(sample_rate, 0.01),
            chains: [Chain::new(sample_rate); 2],
            phase: 0.0,
            gate: SleepGate::new(),
            tempo_sync: false,
            division: 4,
            tempo_bpm: 120.0,
            host_bpm: None,
            flusher: TailFlusher::new(),
        }
    }

    /// Arm a click-free ~3 ms raised-cosine tail fade-out followed by O(1) allpass clear.
    pub fn trigger_clear_tail(&mut self) {
        self.flusher.arm(self.sample_rate);
    }

    fn clear_history(&mut self) {
        self.chains.iter_mut().for_each(Chain::clear);
        self.gate.reset();
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            5 => Some(f32::from(self.tempo_sync)),
            6 => Some(self.division as f32),
            7 => Some(self.tempo_bpm),
            _ => self.target.get(id as usize).copied(),
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            5 => {
                self.tempo_sync = value >= 0.5;
                true
            }
            6 => {
                self.division = value.round().clamp(0.0, 8.0) as usize;
                true
            }
            7 => {
                self.tempo_bpm = value.clamp(20.0, 300.0);
                true
            }
            _ => set_value(&mut self.target, id, value),
        }
    }

    pub fn apply_host_transport(&mut self, transport: TransportState) {
        if transport.valid && transport.tempo_bpm.is_finite() && transport.tempo_bpm > 1.0 {
            self.host_bpm = Some((transport.tempo_bpm as f32).clamp(20.0, 300.0));
        } else {
            self.host_bpm = None;
        }
    }

    #[inline]
    fn effective_rate_hz(&self, base_rate: f32) -> f32 {
        if self.tempo_sync {
            let bpm = self.host_bpm.unwrap_or(self.tempo_bpm);
            return ((bpm / 60.0) / DIVISION_BEATS[self.division]).clamp(0.1, 10.0);
        }
        base_rate
    }

    pub fn reset(&mut self) {
        self.current = self.target;
        self.clear_history();
        self.flusher.reset();
        self.phase = 0.0;
    }

    /// Copy live allpass/LFO/parameter state from another instance at the same sample rate
    /// with zero allocation (used when splitting a mono-parameter phaser into stereo).
    pub fn transfer_state_from(&mut self, previous: &Self) {
        if self.sample_rate != previous.sample_rate {
            return;
        }
        self.target = previous.target;
        self.current = previous.current;
        self.chains = previous.chains;
        self.phase = previous.phase;
        self.gate = previous.gate;
        self.tempo_sync = previous.tempo_sync;
        self.division = previous.division;
        self.tempo_bpm = previous.tempo_bpm;
        self.host_bpm = previous.host_bpm;
        self.flusher = previous.flusher;
    }

    /// Allpass coefficient of one channel at LFO position `turn`.
    #[inline]
    fn coefficient(&self, turn: f32) -> f32 {
        self.coefficient_from_lfo(fast_sin_unit(turn))
    }

    #[inline]
    fn coefficient_from_lfo(&self, lfo: f32) -> f32 {
        let octaves = lfo.clamp(-1.0, 1.0) * SWEEP_OCTAVES * self.current[1];
        let hz = (CENTRE_HZ * fast_exp2(octaves)).min(0.4 * self.sample_rate);
        let g = fast_tan(std::f32::consts::PI * hz / self.sample_rate);
        (g - 1.0) / (g + 1.0)
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [mut out_l, mut out_r] = output;
        let frames = input[0]
            .len()
            .min(input[1].len())
            .min(out_l.len())
            .min(out_r.len());
        let input = [&input[0][..frames], &input[1][..frames]];
        out_l = &mut out_l[..frames];
        out_r = &mut out_r[..frames];
        let input_peak = block_peak(input);
        if !self.flusher.is_active() && self.gate.skip(input_peak) {
            out_l.fill(0.0);
            out_r.fill(0.0);
            self.current = self.target;
            let turn = self.effective_rate_hz(self.current[0]) / self.sample_rate * frames as f32;
            self.phase = wrap_unit_f32(self.phase + turn);
            return;
        }
        self.current[2] = self.target[2];
        let mut start = 0;
        while start < frames {
            let end = (start + CONTROL_INTERVAL).min(frames);
            let count = end - start;
            let amount = 1.0 - (1.0 - self.smooth).powi(count as i32);
            for id in [0, 1, 3, 4] {
                self.current[id] += (self.target[id] - self.current[id]) * amount;
            }
            let turn = self.effective_rate_hz(self.current[0]) / self.sample_rate * count as f32;
            self.phase = wrap_unit_f32(self.phase + turn);
            let spread = self.current[4] * (1.0 / 360.0);
            let feedback = self.current[3];
            for (channel, output) in [&mut *out_l, &mut *out_r].into_iter().enumerate() {
                let coefficient = self.coefficient(self.phase + spread * channel as f32);
                let input = &input[channel][start..end];
                let output = &mut output[start..end];
                let chain = &mut self.chains[channel];
                if self.target[2] >= 9.0 {
                    chain.process::<12>(input, output, coefficient, feedback);
                } else {
                    chain.process::<6>(input, output, coefficient, feedback);
                }
            }
            if self.flusher.is_active() {
                let mut cleared = false;
                for i in start..end {
                    if cleared {
                        out_l[i] = input[0][i];
                        out_r[i] = input[1][i];
                    } else {
                        let (flush_scale, flush_done) = self.flusher.step();
                        out_l[i] = input[0][i] + (out_l[i] - input[0][i]) * flush_scale;
                        out_r[i] = input[1][i] + (out_r[i] - input[1][i]) * flush_scale;
                        if flush_done {
                            self.clear_history();
                            cleared = true;
                        }
                    }
                }
            }
            start = end;
        }
        let activity = input_peak
            .max(self.chains[0].level())
            .max(self.chains[1].level());
        if !self.flusher.is_active() && self.gate.settle(activity, frames, 0) {
            self.chains.iter_mut().for_each(Chain::clear);
        }
    }

    pub fn process_planar_with_cv(
        &mut self,
        input: [&[f32]; 2],
        mod_cv: Option<&[f32]>,
        output: [&mut [f32]; 2],
    ) {
        if mod_cv.is_none() {
            self.process_planar(input, output);
            return;
        }
        let [mut out_l, mut out_r] = output;
        let frames = input[0]
            .len()
            .min(input[1].len())
            .min(out_l.len())
            .min(out_r.len());
        let input = [&input[0][..frames], &input[1][..frames]];
        out_l = &mut out_l[..frames];
        out_r = &mut out_r[..frames];
        let input_peak = block_peak(input);
        if !self.flusher.is_active() && self.gate.skip(input_peak) {
            out_l.fill(0.0);
            out_r.fill(0.0);
            self.current = self.target;
            let turn = self.effective_rate_hz(self.current[0]) / self.sample_rate * frames as f32;
            self.phase = wrap_unit_f32(self.phase + turn);
            return;
        }
        self.current[2] = self.target[2];
        let mut start = 0;
        while start < frames {
            let end = (start + CONTROL_INTERVAL).min(frames);
            let count = end - start;
            let amount = 1.0 - (1.0 - self.smooth).powi(count as i32);
            for id in [0, 1, 3, 4] {
                self.current[id] += (self.target[id] - self.current[id]) * amount;
            }
            let turn = self.effective_rate_hz(self.current[0]) / self.sample_rate * count as f32;
            self.phase = wrap_unit_f32(self.phase + turn);
            let spread = self.current[4] * (1.0 / 360.0);
            let feedback = self.current[3];
            let ext_val = mod_cv
                .and_then(|c| c.get(end - 1).copied())
                .filter(|v| v.is_finite())
                .map(|v| v.clamp(-1.0, 1.0));
            for (channel, output) in [&mut *out_l, &mut *out_r].into_iter().enumerate() {
                let coefficient = if let Some(cv) = ext_val {
                    let ch_cv = if channel == 1 {
                        // Apply stereo spread as phase/inversion offset on right channel.
                        cv * (1.0 - 2.0 * (spread * 2.0).min(1.0))
                    } else {
                        cv
                    };
                    self.coefficient_from_lfo(ch_cv)
                } else {
                    self.coefficient(self.phase + spread * channel as f32)
                };
                let input = &input[channel][start..end];
                let output = &mut output[start..end];
                let chain = &mut self.chains[channel];
                if self.target[2] >= 9.0 {
                    chain.process::<12>(input, output, coefficient, feedback);
                } else {
                    chain.process::<6>(input, output, coefficient, feedback);
                }
            }
            if self.flusher.is_active() {
                let mut cleared = false;
                for i in start..end {
                    if cleared {
                        out_l[i] = input[0][i];
                        out_r[i] = input[1][i];
                    } else {
                        let (flush_scale, flush_done) = self.flusher.step();
                        out_l[i] = input[0][i] + (out_l[i] - input[0][i]) * flush_scale;
                        out_r[i] = input[1][i] + (out_r[i] - input[1][i]) * flush_scale;
                        if flush_done {
                            self.clear_history();
                            cleared = true;
                        }
                    }
                }
            }
            start = end;
        }
        let activity = input_peak
            .max(self.chains[0].level())
            .max(self.chains[1].level());
        if !self.flusher.is_active() && self.gate.settle(activity, frames, 0) {
            self.chains.iter_mut().for_each(Chain::clear);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_spread_and_feedback_produce_finite_stereo() {
        let mut phaser = Phaser::new(48_000.0, defaults());
        let mut input_l = [0.0; 512];
        let mut input_r = [0.0; 512];
        input_l[0] = 1.0;
        input_r[0] = -0.5;
        let mut output_l = [0.0; 512];
        let mut output_r = [0.0; 512];
        phaser.process_planar([&input_l, &input_r], [&mut output_l, &mut output_r]);
        assert!(output_l.iter().all(|value| value.is_finite()));
        assert!(output_r.iter().all(|value| value.is_finite()));
        assert_ne!(output_l, output_r);
        assert!(phaser.set_parameter(2, 12.0));
        assert!(phaser.set_parameter(3, -0.75));
        phaser.process_planar([&input_l, &input_r], [&mut output_l, &mut output_r]);
        assert!(output_l.iter().all(|value| value.is_finite()));
        assert!(!phaser.set_parameter(8, 0.0));
    }

    /// Lowest and highest notch seen over one LFO cycle, from the response to
    /// short probes at fixed LFO positions.
    #[test]
    fn the_sweep_moves_by_octaves_not_by_hertz() {
        let mut phaser = Phaser::new(48_000.0, [0.1, 1.0, 6.0, 0.0, 0.0]);
        phaser.reset();
        let corner = |node: &Phaser, turn: f32| {
            let a = node.coefficient(turn);
            ((1.0 + a) / (1.0 - a)).atan() * 48_000.0 / std::f32::consts::PI
        };
        let (low, centre, high) = (
            corner(&phaser, 0.75),
            corner(&phaser, 0.0),
            corner(&phaser, 0.25),
        );
        assert!(
            (centre / low - high / centre).abs() < 0.05,
            "{low} {centre} {high}"
        );
        assert!(high / low > 15.0);
        assert!(phaser.set_parameter(1, 0.0));
    }

    #[test]
    fn full_feedback_stays_bounded_without_dc_and_sleeps() {
        for feedback in [0.95, -0.95] {
            let mut phaser = Phaser::new(48_000.0, [0.3, 1.0, 12.0, feedback, 90.0]);
            let loud: [f32; 128] = std::array::from_fn(|i| 0.5 + 0.5 * (i as f32 * 0.098).sin());
            let quiet = [0.0; 128];
            let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
            for block in 0..4000 {
                let input = if block < 2000 { &loud } else { &quiet };
                phaser.process_planar([input, input], [&mut l, &mut r]);
                assert!(l.iter().chain(&r).all(|s| s.abs() < 2.5));
            }
            assert!(phaser.gate.skip(0.0), "feedback {feedback} never decays");
        }
    }

    #[test]
    fn tempo_sync_uses_tempo_bpm_fallback_and_host_transport_and_clear_tail_flushes() {
        let sr = 48_000.0_f32;
        let mut phaser = Phaser::new(sr, [0.4, 1.0, 12.0, 0.94, 90.0]);
        assert!(phaser.set_parameter(5, 1.0)); // tempoSync = Sync
        assert!(phaser.set_parameter(6, 4.0)); // division = 1/4 (1 beat)
        assert!(phaser.set_parameter(7, 180.0)); // tempoBpm = 180 -> 3.0 Hz
        assert!((phaser.effective_rate_hz(0.4) - 3.0).abs() < 1e-4);

        // Valid host transport overrides tempoBpm fallback.
        phaser.apply_host_transport(TransportState {
            playing: true,
            tempo_bpm: 120.0,
            ppq_position: 0.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        });
        assert!((phaser.effective_rate_hz(0.4) - 2.0).abs() < 1e-4);

        // Excite resonant 12-stage phaser tail, then flush with CMD_CLEAR_TAIL.
        let mut burst = vec![0.0_f32; 2048];
        for (i, s) in burst.iter_mut().take(256).enumerate() {
            *s = 0.8 * (std::f32::consts::TAU * 640.0 * i as f32 / sr).sin();
        }
        let (mut ol, mut or) = (vec![0.0_f32; 2048], vec![0.0_f32; 2048]);
        phaser.process_planar([&burst, &burst], [&mut ol, &mut or]);
        assert!(
            phaser.chains[0].level() > 1e-3,
            "expected live phaser resonance before flush"
        );

        phaser.trigger_clear_tail();
        let silence = vec![0.0_f32; 480];
        let (mut fl, mut fr) = (vec![0.0_f32; 480], vec![0.0_f32; 480]);
        phaser.process_planar([&silence, &silence], [&mut fl, &mut fr]);
        let after_peak = fl[192..]
            .iter()
            .chain(&fr[192..])
            .fold(0.0_f32, |m, &s| m.max(s.abs()));
        assert!(
            after_peak < 1e-6,
            "CMD_CLEAR_TAIL must flush phaser tail within 4 ms, got {after_peak}"
        );
    }
}
