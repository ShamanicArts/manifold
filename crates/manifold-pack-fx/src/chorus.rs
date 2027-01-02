//! Stereo multi-voice chorus with a bucket-brigade voice.
//!
//! Real BBD choruses sound warm for three reasons this node models: a low-pass
//! before and after the delay line, gentle compression on the way in, and
//! smooth clock modulation. Voices are read with 4-point cubic interpolation.

use crate::ring::{Clock, MAX_CHUNK as CHUNK, Ring};
use crate::tail::{SILENCE, SleepGate, TailFlusher, block_peak, glide, glide_coefficient};
use manifold_node::TransportState;
use manifold_node::dsp_math::{fast_sin_unit, fast_tanh, wrap_unit_f32};

pub const PARAM_COUNT: usize = 7;
const DEFAULTS: [f32; PARAM_COUNT] = [0.6, 0.45, 3.0, 0.7, 0.1, 0.0, 0.5];

const BASE_DELAY_MS: f32 = 12.0;
const SWEEP_MS: f32 = 20.0;
/// Corner of each of the two reconstruction filters.
const BBD_CORNER_HZ: f32 = 11_500.0;
/// Input level where the bucket line starts to compress.
const BBD_HEADROOM: f32 = 1.6;

pub fn defaults() -> [f32; PARAM_COUNT] {
    DEFAULTS
}

pub fn set_value(values: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let bounded = match id {
        0 => value.clamp(0.05, 10.0),
        1 | 3 | 6 => value.clamp(0.0, 1.0),
        2 => value.round().clamp(1.0, 4.0),
        4 => value.clamp(0.0, 0.95),
        5 => value.round().clamp(0.0, 1.0),
        _ => return false,
    };
    values[id as usize] = bounded;
    true
}

fn starting_phases() -> [[f32; 4]; 2] {
    std::array::from_fn(|channel| {
        let side = channel as f32 * 0.25;
        std::array::from_fn(|voice| (voice as f32 * 0.23 + side) % 1.0)
    })
}

/// Two-pole Butterworth low-pass, one state per channel.
#[derive(Clone, Copy)]
struct Reconstruction {
    a1: f32,
    a2: f32,
    a3: f32,
    state: [[f32; 2]; 2],
}

impl Reconstruction {
    fn new(sample_rate: f32) -> Self {
        let hz = BBD_CORNER_HZ.min(0.42 * sample_rate);
        let g = (std::f32::consts::PI * hz / sample_rate).tan();
        let a1 = 1.0 / (1.0 + g * (g + std::f32::consts::SQRT_2));
        Self {
            a1,
            a2: g * a1,
            a3: g * g * a1,
            state: [[0.0; 2]; 2],
        }
    }

    #[inline(always)]
    fn process(&mut self, channel: usize, x: f32) -> f32 {
        let [ic1, ic2] = self.state[channel];
        let v3 = x - ic2;
        let v1 = self.a1 * ic1 + self.a2 * v3;
        let v2 = ic2 + self.a2 * ic1 + self.a3 * v3;
        self.state[channel] = [2.0 * v1 - ic1, 2.0 * v2 - ic2];
        v2
    }
}

/// Beats per cycle for tempo-synced chorus LFO divisions:
/// 0: 4/1, 1: 2/1, 2: 1/1, 3: 1/2, 4: 1/4, 5: 1/8, 6: 1/8d, 7: 1/16, 8: 1/16t.
const DIVISION_BEATS: [f32; 9] = [16.0, 8.0, 4.0, 2.0, 1.0, 0.5, 0.75, 0.25, 1.0 / 6.0];

pub struct Chorus {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    current: [f32; PARAM_COUNT],
    smooth: f32,
    phase: [[f32; 4]; 2],
    lines: [Ring; 2],
    clock: Clock,
    anti_alias: Reconstruction,
    reconstruct: Reconstruction,
    gate: SleepGate,
    quality_tier: u8,
    eco_mix: f32,
    eco_smooth: f32,
    tempo_sync: bool,
    division: usize,
    host_bpm: Option<f32>,
    ext_mod_active: bool,
    ext_mod_a: f32,
    ext_mod_b: f32,
    flusher: TailFlusher,
}

impl Chorus {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let longest = ((BASE_DELAY_MS + SWEEP_MS + 1.0) * 0.001 * sample_rate) as usize;
        Self {
            sample_rate,
            target,
            current: target,
            smooth: glide_coefficient(sample_rate, 0.01),
            phase: starting_phases(),
            lines: [Ring::new(longest), Ring::new(longest)],
            clock: Clock::default(),
            anti_alias: Reconstruction::new(sample_rate),
            reconstruct: Reconstruction::new(sample_rate),
            gate: SleepGate::new(),
            quality_tier: 0,
            eco_mix: 0.0,
            eco_smooth: glide_coefficient(sample_rate, 0.01),
            tempo_sync: false,
            division: 4,
            host_bpm: None,
            ext_mod_active: false,
            ext_mod_a: 0.0,
            ext_mod_b: 0.0,
            flusher: TailFlusher::new(),
        }
    }

    /// Arm a click-free ~3 ms wet fade-out followed by an atomic O(1) delay/filter clear.
    pub fn trigger_clear_tail(&mut self) {
        self.flusher.arm(self.sample_rate);
    }

    /// Set the active per-block quality tier (`0` = Studio, `1` = Live, `2` = Eco).
    /// Zero-PDC-jump: Studio/Live run all authored voices; Eco crossfades (~10 ms)
    /// extra voices past 2 out with equal-power RMS compensation and intact delay tails.
    #[inline]
    pub fn set_quality_tier(&mut self, tier: u8) {
        self.quality_tier = tier;
    }

    /// Restart a selected slot using its prepared delay storage.
    pub fn reconfigure(&mut self, params: [f32; PARAM_COUNT]) {
        self.target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut self.target, id as u32, value);
        }
        self.phase = starting_phases();
        self.rest();
    }

    /// Seal the delay lines and zero filter feedback state in O(1) without touching parameters.
    fn clear_history(&mut self) {
        self.clock.clear();
        for line in &mut self.lines {
            line.seal(self.clock);
        }
        self.anti_alias.state = [[0.0; 2]; 2];
        self.reconstruct.state = [[0.0; 2]; 2];
        self.gate.reset();
    }

    /// Land every control and forget the delay contents.
    fn rest(&mut self) {
        self.current = self.target;
        self.clear_history();
        self.eco_mix = if self.quality_tier >= 2 { 1.0 } else { 0.0 };
        self.flusher.reset();
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            7 => Some(f32::from(self.tempo_sync)),
            8 => Some(self.division as f32),
            _ => self.target.get(id as usize).copied(),
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            7 => {
                self.tempo_sync = value >= 0.5;
                true
            }
            8 => {
                self.division = value.round().clamp(0.0, 8.0) as usize;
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
        // Nested if required: manifold-blood does not lower let-chains.
        #[allow(clippy::collapsible_if)]
        if self.tempo_sync {
            if let Some(bpm) = self.host_bpm {
                return ((bpm / 60.0) / DIVISION_BEATS[self.division]).clamp(0.05, 10.0);
            }
        }
        base_rate
    }

    pub fn reset(&mut self) {
        self.reconfigure(self.target);
    }

    /// Copy live delay/LFO/filter state from another instance at the same sample rate
    /// with zero allocation (used when splitting a mono-parameter chorus into stereo).
    pub fn transfer_state_from(&mut self, previous: &Self) {
        if self.sample_rate != previous.sample_rate {
            return;
        }
        self.target = previous.target;
        self.current = previous.current;
        self.phase = previous.phase;
        self.clock = previous.clock;
        self.lines[0].copy_state_from(&previous.lines[0]);
        self.lines[1].copy_state_from(&previous.lines[1]);
        self.anti_alias = previous.anti_alias;
        self.reconstruct = previous.reconstruct;
        self.gate = previous.gate;
        self.quality_tier = previous.quality_tier;
        self.eco_mix = previous.eco_mix;
        self.tempo_sync = previous.tempo_sync;
        self.division = previous.division;
        self.host_bpm = previous.host_bpm;
        self.flusher = previous.flusher;
    }

    fn advance_phases(&mut self, frames: usize) {
        let step = self.effective_rate_hz(self.target[0]) / self.sample_rate * frames as f32;
        for phase in self.phase.iter_mut().flatten() {
            *phase = wrap_unit_f32(*phase + step);
        }
    }

    /// Every voice is far longer than a chunk, so a chunk of voices can be read
    /// before its own feedback is written. Returns the chunk's wet peak.
    #[inline]
    fn process_chunk(&mut self, dry: [&[f32]; 2], out: [&mut [f32]; 2]) -> f32 {
        let frames = dry[0].len();
        let per_frame = 1.0 / frames as f32;
        let voices = self.target[2] as usize;
        let average = 1.0 / voices as f32;
        // Detuned voices add in power, not in amplitude, so averaging alone makes
        // the effect quieter with every voice.
        let makeup = (voices as f32).sqrt().sqrt();
        let before = self.current;
        if before != self.target {
            let amount = 1.0 - (1.0 - self.smooth).powi(frames as i32);
            for id in 0..PARAM_COUNT {
                glide(&mut self.current[id], self.target[id], amount, 1e-6);
            }
        }
        let advance = self.effective_rate_hz(self.current[0]) / self.sample_rate * frames as f32;
        let ext_a = if self.ext_mod_active {
            Some(self.ext_mod_a)
        } else {
            None
        };
        let ext_b = if self.ext_mod_active {
            Some(self.ext_mod_b)
        } else {
            None
        };
        let feedback = self.current[4];
        let mix_step = (self.current[6] - before[6]) * per_frame;
        let eco_target = if self.quality_tier >= 2 { 1.0 } else { 0.0 };
        let eco_before = self.eco_mix;
        if (eco_target - self.eco_mix).abs() < 1e-4 {
            self.eco_mix = eco_target;
        } else {
            let step_k = 1.0 - (1.0 - self.eco_smooth).powi(frames as i32);
            self.eco_mix += (eco_target - self.eco_mix) * step_k;
            if (eco_target - self.eco_mix).abs() < 1e-4 {
                self.eco_mix = eco_target;
            }
        }
        let eco_after = self.eco_mix;
        let extra_voices = voices > 2;
        let mut peak = 0.0f32;
        for channel in 0..2 {
            let mut sum = [0.0; CHUNK];
            if !extra_voices || (eco_before == 0.0 && eco_after == 0.0) {
                for voice in 0..voices {
                    let phase = self.phase[channel][voice];
                    let next = wrap_unit_f32(phase + advance);
                    self.phase[channel][voice] = next;
                    let from = self.voice_delay(&before, channel, voice, voices, phase, ext_a);
                    let to = self.voice_delay(&self.current, channel, voice, voices, next, ext_b);
                    let mut row = [0.0; CHUNK];
                    let step = (to - from) * per_frame;
                    self.lines[channel].read_glide(self.clock, from, step, &mut row[..frames]);
                    for (total, sample) in sum.iter_mut().zip(row) {
                        *total += sample;
                    }
                }
            } else if eco_before == 1.0 && eco_after == 1.0 {
                let eco_scale = (voices as f32 * 0.5).sqrt();
                for voice in 0..2 {
                    let phase = self.phase[channel][voice];
                    let next = wrap_unit_f32(phase + advance);
                    self.phase[channel][voice] = next;
                    let from = self.voice_delay(&before, channel, voice, voices, phase, ext_a);
                    let to = self.voice_delay(&self.current, channel, voice, voices, next, ext_b);
                    let mut row = [0.0; CHUNK];
                    let step = (to - from) * per_frame;
                    self.lines[channel].read_glide(self.clock, from, step, &mut row[..frames]);
                    for (total, sample) in sum.iter_mut().zip(row) {
                        *total += sample;
                    }
                }
                #[allow(clippy::needless_range_loop)] // Blood-lowered phase-advance loop
                for voice in 2..voices {
                    let phase = self.phase[channel][voice];
                    self.phase[channel][voice] = wrap_unit_f32(phase + advance);
                }
                #[allow(clippy::needless_range_loop)] // Blood-lowered chunk scaling loop
                for i in 0..frames {
                    sum[i] *= eco_scale;
                }
            } else {
                for voice in 0..2 {
                    let phase = self.phase[channel][voice];
                    let next = wrap_unit_f32(phase + advance);
                    self.phase[channel][voice] = next;
                    let from = self.voice_delay(&before, channel, voice, voices, phase, ext_a);
                    let to = self.voice_delay(&self.current, channel, voice, voices, next, ext_b);
                    let mut row = [0.0; CHUNK];
                    let step = (to - from) * per_frame;
                    self.lines[channel].read_glide(self.clock, from, step, &mut row[..frames]);
                    for (total, sample) in sum.iter_mut().zip(row) {
                        *total += sample;
                    }
                }
                let mut extra_sum = [0.0; CHUNK];
                #[allow(clippy::needless_range_loop)] // Blood-lowered phase-advance loop
                for voice in 2..voices {
                    let phase = self.phase[channel][voice];
                    let next = wrap_unit_f32(phase + advance);
                    self.phase[channel][voice] = next;
                    let from = self.voice_delay(&before, channel, voice, voices, phase, ext_a);
                    let to = self.voice_delay(&self.current, channel, voice, voices, next, ext_b);
                    let mut row = [0.0; CHUNK];
                    let step = (to - from) * per_frame;
                    self.lines[channel].read_glide(self.clock, from, step, &mut row[..frames]);
                    for (total, sample) in extra_sum.iter_mut().zip(row) {
                        *total += sample;
                    }
                }
                let eco_step = (eco_after - eco_before) * per_frame;
                let extra_count = (voices - 2) as f32;
                let voices_f = voices as f32;
                let mut m = eco_before;
                for i in 0..frames {
                    m += eco_step;
                    let w = (1.0 - m).clamp(0.0, 1.0);
                    let comp = (voices_f / (2.0 + extra_count * w * w)).sqrt();
                    sum[i] = (sum[i] + extra_sum[i] * w) * comp;
                }
            }
            let mut stored = [0.0; CHUNK];
            let mut mix = before[6];
            for i in 0..frames {
                let wet = self.reconstruct.process(channel, sum[i] * average);
                let dry_s = dry[channel][i];
                let fed = self.anti_alias.process(channel, dry_s + wet * feedback);
                stored[i] = fast_tanh(fed * (1.0 / BBD_HEADROOM)) * BBD_HEADROOM;
                mix += mix_step;
                out[channel][i] = dry_s * (1.0 - mix) + wet * makeup * mix;
                peak = peak.max(wet.abs());
            }
            self.lines[channel].put_block(self.clock, &stored[..frames]);
        }
        self.clock.advance(frames);
        if self.flusher.is_active() {
            let mut cleared = false;
            let mut mix = before[6];
            for i in 0..frames {
                mix += mix_step;
                let dry_gain = 1.0 - mix;
                let dry_term_l = dry[0][i] * dry_gain;
                let dry_term_r = dry[1][i] * dry_gain;
                if cleared {
                    out[0][i] = dry_term_l;
                    out[1][i] = dry_term_r;
                } else {
                    let (flush_scale, flush_done) = self.flusher.step();
                    out[0][i] = dry_term_l + (out[0][i] - dry_term_l) * flush_scale;
                    out[1][i] = dry_term_r + (out[1][i] - dry_term_r) * flush_scale;
                    if flush_done {
                        self.clear_history();
                        cleared = true;
                    }
                }
            }
        }
        peak
    }

    /// Delay in samples of one voice at LFO `phase` (or external bipolar `ext_cv` in `-1..1`).
    #[inline]
    fn voice_delay(
        &self,
        controls: &[f32; PARAM_COUNT],
        channel: usize,
        voice: usize,
        voices: usize,
        phase: f32,
        ext_cv: Option<f32>,
    ) -> f32 {
        let side = if channel == 0 {
            0.0
        } else {
            0.25 * controls[3]
        };
        let offset = (voice as f32 - (voices - 1) as f32 * 0.5) * 0.12 + side;
        let lfo = if let Some(cv) = ext_cv {
            let sign = if channel == 1 && controls[3] > 0.5 {
                -1.0
            } else {
                1.0
            };
            (cv * sign + offset * 0.5).clamp(-1.0, 1.0)
        } else {
            let turn = wrap_unit_f32(phase + offset);
            if self.target[5] >= 0.5 {
                4.0 * (turn - 0.5).abs() - 1.0
            } else {
                fast_sin_unit(turn)
            }
        };
        let swept = BASE_DELAY_MS + controls[1] * SWEEP_MS * (0.5 + 0.5 * lfo);
        swept * 0.001 * self.sample_rate
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        self.ext_mod_active = false;
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        if self.target[6] <= 1e-5 && self.current[6] <= 1e-5 {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            self.advance_phases(frames);
            self.rest();
            return;
        }
        let input_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        if !self.flusher.is_active() && self.gate.skip(input_peak) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.current = self.target;
            self.advance_phases(frames);
            return;
        }

        let mut activity = input_peak;
        let mut start = 0;
        while start < frames {
            let end = (start + CHUNK).min(frames);
            let dry = [&in_l[start..end], &in_r[start..end]];
            let wet = [&mut out_l[start..end], &mut out_r[start..end]];
            activity = activity.max(self.process_chunk(dry, wet));
            start = end;
        }
        let memory = self.lines[0].max_delay() as usize;
        if !self.flusher.is_active()
            && input_peak <= SILENCE
            && self.gate.settle(activity, frames, memory)
        {
            self.rest();
        }
    }

    pub fn process_planar_with_cv(
        &mut self,
        input: [&[f32]; 2],
        mod_cv: Option<&[f32]>,
        output: [&mut [f32]; 2],
    ) {
        let Some(cv) = mod_cv else {
            self.process_planar(input, output);
            return;
        };
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        if self.target[6] <= 1e-5 && self.current[6] <= 1e-5 {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            self.advance_phases(frames);
            self.rest();
            return;
        }
        let input_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        if !self.flusher.is_active() && self.gate.skip(input_peak) {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            self.current = self.target;
            self.advance_phases(frames);
            return;
        }

        let mut activity = input_peak;
        let mut start = 0;
        while start < frames {
            let end = (start + CHUNK).min(frames);
            let dry = [&in_l[start..end], &in_r[start..end]];
            if let Some(sub) = cv.get(start..end)
                && !sub.is_empty()
            {
                let first = sub[0];
                let last = sub[sub.len() - 1];
                self.ext_mod_active = true;
                self.ext_mod_a = if first.is_finite() {
                    first.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                self.ext_mod_b = if last.is_finite() {
                    last.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
            } else {
                self.ext_mod_active = false;
            }
            let wet = [&mut out_l[start..end], &mut out_r[start..end]];
            activity = activity.max(self.process_chunk(dry, wet));
            start = end;
        }
        self.ext_mod_active = false;
        let memory = self.lines[0].max_delay() as usize;
        if !self.flusher.is_active()
            && input_peak <= SILENCE
            && self.gate.settle(activity, frames, memory)
        {
            self.rest();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_clears_delay_and_keeps_current_settings() {
        let mut chorus = Chorus::new(48_000.0, defaults());
        assert!(chorus.set_parameter(1, 0.8));
        let impulse = [1.0; 1024];
        chorus.process_planar([&impulse, &impulse], [&mut [0.0; 1024], &mut [0.0; 1024]]);
        chorus.reset();
        let mut click = [0.0; 1024];
        click[0] = 1.0;
        let mut fresh = Chorus::new(48_000.0, chorus.target);
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        let (mut fresh_l, mut fresh_r) = ([0.0; 1024], [0.0; 1024]);
        chorus.process_planar([&click, &click], [&mut l, &mut r]);
        fresh.process_planar([&click, &click], [&mut fresh_l, &mut fresh_r]);
        let close = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
        assert!(close(&l, &fresh_l) && close(&r, &fresh_r));
        assert_eq!(chorus.target[1], 0.8);
    }

    #[test]
    fn delayed_voices_survive_block_boundary_and_stay_finite() {
        let mut chorus = Chorus::new(48_000.0, defaults());
        let mut left = [0.0; 1024];
        let right = [0.0; 1024];
        left[0] = 1.0;
        let mut output_l = [0.0; 1024];
        let mut output_r = [0.0; 1024];
        chorus.process_planar([&left, &right], [&mut output_l, &mut output_r]);
        assert!(output_l.iter().skip(500).any(|sample| sample.abs() > 0.0));
        assert!(output_l.iter().all(|sample| sample.is_finite()));
        assert!(chorus.set_parameter(2, 4.0));
        assert!(chorus.set_parameter(5, 1.0));
        assert!(!chorus.set_parameter(9, 0.0));
    }

    #[test]
    fn full_feedback_stays_bounded_and_the_tail_sleeps() {
        let mut chorus = Chorus::new(48_000.0, [0.5, 1.0, 4.0, 1.0, 0.95, 1.0, 1.0]);
        let hot: [f32; 128] = std::array::from_fn(|i| if i % 50 < 25 { 1.0 } else { -1.0 });
        let quiet = [0.0; 128];
        let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
        for block in 0..8000 {
            let input = if block < 1000 { &hot } else { &quiet };
            chorus.process_planar([input, input], [&mut l, &mut r]);
            assert!(l.iter().chain(&r).all(|s| s.abs() < 3.5));
        }
        assert!(chorus.gate.skip(0.0));
    }

    #[test]
    fn clear_tail_fades_and_flushes_delay_history() {
        let mut chorus = Chorus::new(48_000.0, [0.8, 0.7, 4.0, 1.0, 0.92, 0.0, 1.0]);
        let hot: [f32; 256] = std::array::from_fn(|i| {
            0.6 * (std::f32::consts::TAU * 220.0 * i as f32 / 48_000.0).sin()
        });
        let quiet = [0.0f32; 256];
        let (mut l, mut r) = ([0.0f32; 256], [0.0f32; 256]);
        for _ in 0..32 {
            chorus.process_planar([&hot, &hot], [&mut l, &mut r]);
        }
        // Verify loud tail before flush.
        chorus.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        let pre_peak = l.iter().chain(&r).fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(
            pre_peak > 0.1,
            "expected loud chorus feedback tail, got {pre_peak}"
        );

        chorus.trigger_clear_tail();
        // ~3 ms fade (~144 samples) fits inside one 256-sample block.
        chorus.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        assert!(l.iter().chain(&r).all(|x| x.is_finite()));
        // Subsequent silent blocks must be bit-exact 0.0.
        chorus.process_planar([&quiet, &quiet], [&mut l, &mut r]);
        let post_peak = l.iter().chain(&r).fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(
            post_peak <= 1e-6,
            "expected cleared chorus tail <= 1e-6, got {post_peak}"
        );
    }
}
