//! Real-time varispeed time-curve scrub, Vinyl Brake / Tape Stop, Half-Time,
//! and Reverse buffer FX (`manifold/time-shaper`).
//!
//! Enables rhythmic time-remapping, half-time, speed-ramp, reverse-buffer,
//! and vinyl brake / tape stop effects on live stereo audio streams with zero
//! allocations in `process()`.

use std::f64::consts::PI;

use manifold_node::TransportState;

use crate::tail::{SleepGate, block_peak, glide_coefficient};

pub const DEFAULTS: [f32; 7] = [0.0, 120.0, 1.0, 0.0, 0.0, 450.0, 1.0];

/// 4.0 seconds max stereo circular history (covers 1 bar @ 60 BPM or 4 beats @ 60 BPM).
const MAX_BUFFER_SECONDS: f64 = 4.0;

pub struct TimeShaper {
    sample_rate: f64,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    mask: usize,
    write_pos: usize,

    mode: u8,          // 0 = TimeCurve, 1 = TapeStop, 2 = HalfTime, 3 = Reverse
    tempo: f64,        // 20..300 BPM (manual fallback when host transport is invalid)
    host_tempo: f64,   // > 0 when locked to valid host transport BPM
    window_beats: f64, // 0.125..4.0 beats
    time_offset: f64,  // 0..1 normalized scrub depth
    stop_param: f64,   // 0..1 (>0.5 engages vinyl brake)
    brake_ms: f64,     // 20..2000 ms deceleration/spinup
    mix: f64,          // 0..1

    // TimeCurve smoothed delay offset (samples)
    smoothed_delay: f64,

    // TapeStop state
    tape_speed: f64, // 1.0 = normal, 0.0 = stopped
    tape_lag: f64,   // samples behind write_pos

    // HalfTime / Reverse dual-head phase (0..1 within window)
    window_phase: f64,
    // Click-free dual-state crossfade when `window_beats` / tempo changes live
    active_window: f64,
    xfade_old_window: f64,
    xfade_old_phase: f64,
    xfade_pos: f64,
    xfade_inc: f64,
    // Smoothed wet mix to prevent zipper clicks on mix automation
    cur_mix: f32,
    mix_smooth: f32,
    gate: SleepGate,
}

impl TimeShaper {
    pub fn new(sample_rate: f32, params: [f32; 7]) -> Self {
        let sr = (sample_rate as f64).max(8_000.0);
        let min_len = (sr * MAX_BUFFER_SECONDS).ceil() as usize;
        let cap = min_len.next_power_of_two().max(16_384);
        let mut s = Self {
            sample_rate: sr,
            buf_l: vec![0.0; cap],
            buf_r: vec![0.0; cap],
            mask: cap - 1,
            write_pos: 0,
            mode: 0,
            tempo: 120.0,
            host_tempo: 0.0,
            window_beats: 1.0,
            time_offset: 0.0,
            stop_param: 0.0,
            brake_ms: 450.0,
            mix: 1.0,
            smoothed_delay: 0.0,
            tape_speed: 1.0,
            tape_lag: 0.0,
            window_phase: 0.0,
            active_window: 0.0,
            xfade_old_window: 0.0,
            xfade_old_phase: 0.0,
            xfade_pos: 1.0,
            xfade_inc: 1.0 / (0.012 * sr).max(16.0),
            cur_mix: 1.0,
            mix_smooth: glide_coefficient(sr as f32, 0.008),
            gate: SleepGate::new(),
        };
        for (id, &val) in params.iter().enumerate() {
            s.set_parameter(id as u32, val);
        }
        s.cur_mix = s.mix as f32;
        s
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => {
                self.mode = value.round().clamp(0.0, 3.0) as u8;
                true
            }
            1 => {
                self.tempo = f64::from(value.clamp(20.0, 300.0));
                true
            }
            2 => {
                self.window_beats = f64::from(value.clamp(0.125, 4.0));
                true
            }
            3 => {
                self.time_offset = f64::from(value.clamp(0.0, 1.0));
                true
            }
            4 => {
                self.stop_param = f64::from(value.clamp(0.0, 1.0));
                true
            }
            5 => {
                self.brake_ms = f64::from(value.clamp(20.0, 2000.0));
                true
            }
            6 => {
                self.mix = f64::from(value.clamp(0.0, 1.0));
                true
            }
            _ => false,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        match id {
            0 => Some(self.mode as f32),
            1 => Some(self.tempo as f32),
            2 => Some(self.window_beats as f32),
            3 => Some(self.time_offset as f32),
            4 => Some(self.stop_param as f32),
            5 => Some(self.brake_ms as f32),
            6 => Some(self.mix as f32),
            _ => None,
        }
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write_pos = 0;
        self.host_tempo = 0.0;
        self.smoothed_delay = 0.0;
        self.tape_speed = 1.0;
        self.tape_lag = 0.0;
        self.window_phase = 0.0;
        self.active_window = 0.0;
        self.xfade_old_window = 0.0;
        self.xfade_old_phase = 0.0;
        self.xfade_pos = 1.0;
        self.cur_mix = self.mix as f32;
        self.gate.reset();
    }

    #[inline]
    fn effective_tempo(&self) -> f64 {
        if self.host_tempo > 0.0 {
            self.host_tempo
        } else {
            self.tempo
        }
    }

    /// Lock tempo and rhythmic window phase to host DAW transport when valid,
    /// falling back to manual `tempo` parameter whenever `transport.valid == false`.
    pub fn apply_host_transport(&mut self, transport: TransportState) {
        if !transport.valid {
            self.host_tempo = 0.0;
            return;
        }
        if transport.tempo_bpm.is_finite() && transport.tempo_bpm > 0.0 {
            self.host_tempo = transport.tempo_bpm.clamp(20.0, 300.0);
        } else {
            self.host_tempo = 0.0;
        }
        if transport.playing && transport.ppq_position.is_finite() {
            let beat_samples = (60.0 / self.effective_tempo()) * self.sample_rate;
            let max_buf = (self.mask - 8) as f64;
            let window_samples = (beat_samples * self.window_beats).clamp(256.0, max_buf * 0.48);
            let effective_beats = window_samples / beat_samples;
            self.window_phase = (transport.ppq_position / effective_beats).rem_euclid(1.0);
        }
    }

    #[inline]
    fn read_cubic(&self, delay_samples: f64) -> (f32, f32) {
        let max_lag = (self.mask - 4) as f64;
        let d = delay_samples.clamp(0.0, max_lag);
        // Never look ahead of `write_pos`: `write_pos + 1` holds 4-second-old stale audio!
        if d < 1.0 {
            let i0 = self.write_pos & self.mask;
            if d < 1e-5 {
                return (self.buf_l[i0], self.buf_r[i0]);
            }
            let i1 = i0.wrapping_sub(1) & self.mask;
            let frac = d as f32;
            return (
                self.buf_l[i0] + (self.buf_l[i1] - self.buf_l[i0]) * frac,
                self.buf_r[i0] + (self.buf_r[i1] - self.buf_r[i0]) * frac,
            );
        }
        let d_int = d.floor() as usize;
        let frac = (d - d_int as f64) as f32;

        // Read position = write_pos - d (with 4-point Hermite interpolation; d >= 1 guarantees im1 <= write_pos)
        let i0 = self.write_pos.wrapping_sub(d_int) & self.mask;
        let im1 = i0.wrapping_add(1) & self.mask;
        let i1 = i0.wrapping_sub(1) & self.mask;
        let i2 = i0.wrapping_sub(2) & self.mask;

        let l = hermite4(
            self.buf_l[im1],
            self.buf_l[i0],
            self.buf_l[i1],
            self.buf_l[i2],
            frac,
        );
        let r = hermite4(
            self.buf_r[im1],
            self.buf_r[i0],
            self.buf_r[i1],
            self.buf_r[i2],
            frac,
        );
        (l, r)
    }

    #[inline]
    fn read_dual_head(&self, phase: f64, window_samples: f64, rate_scale: f64) -> (f32, f32) {
        let p0 = phase;
        let p1 = (p0 + 0.5).fract();
        let w0 = (0.5 - 0.5 * (2.0 * PI * p0).cos()) as f32;
        let w1 = (0.5 - 0.5 * (2.0 * PI * p1).cos()) as f32;
        let d0 = p0 * rate_scale * window_samples + 4.0;
        let d1 = p1 * rate_scale * window_samples + 4.0;
        let (l0, r0) = self.read_cubic(d0);
        let (l1, r1) = self.read_cubic(d1);
        (l0 * w0 + l1 * w1, r0 * w0 + r1 * w1)
    }

    pub fn process_planar(
        &mut self,
        input: &[&[f32]],
        time_cv: Option<&[f32]>,
        stop_cv: Option<&[f32]>,
        output: &mut [&mut [f32]],
    ) {
        let frames = output.first().map_or(0, |ch| ch.len());
        if frames == 0 || input.is_empty() {
            return;
        }
        let in_l = input[0];
        let in_r = if input.len() > 1 { input[1] } else { input[0] };
        let stereo_out = output.len() > 1;
        let (out_l, mut out_r) = if stereo_out {
            let (first, rest) = output.split_at_mut(1);
            (&mut first[0][..frames], Some(&mut rest[0][..frames]))
        } else {
            (&mut output[0][..frames], None)
        };

        let in_peak = block_peak([&in_l[..frames], &in_r[..frames]]);
        if self.gate.skip(in_peak) {
            out_l.fill(0.0);
            if let Some(ref mut r) = out_r {
                r.fill(0.0);
            }
            self.cur_mix = self.mix as f32;
            self.tape_speed = 1.0;
            self.tape_lag = 0.0;
            return;
        }

        let beat_samples = (60.0 / self.effective_tempo()) * self.sample_rate;
        let max_buf = (self.mask - 8) as f64;
        let window_samples = (beat_samples * self.window_beats).clamp(256.0, max_buf * 0.48);
        if self.active_window <= 0.0 {
            self.active_window = window_samples;
            self.xfade_old_window = window_samples;
            self.xfade_pos = 1.0;
        }
        let brake_rate = 1.0 / (self.brake_ms * 0.001 * self.sample_rate).max(16.0);
        let spinup_rate = brake_rate * 2.5;
        let curve_slew = 1.0 - (-1.0 / (0.004 * self.sample_rate)).exp();

        let target_mix = self.mix as f32;
        let bypassed = target_mix <= 1e-5 && self.cur_mix <= 1e-5;
        let mut out_peak = 0.0f32;

        for i in 0..frames {
            let xl = in_l[i];
            let xr = in_r[i];

            self.write_pos = (self.write_pos + 1) & self.mask;
            self.buf_l[self.write_pos] = xl;
            self.buf_r[self.write_pos] = xr;

            if bypassed {
                // Keep tape/phase states idle while maintaining live history ring
                self.cur_mix = 0.0;
                self.tape_speed = 1.0;
                self.tape_lag = 0.0;
                self.active_window = window_samples;
                self.xfade_old_window = window_samples;
                self.xfade_pos = 1.0;
                out_l[i] = xl;
                if let Some(ref mut r) = out_r {
                    r[i] = xr;
                }
                continue;
            }

            self.cur_mix += (target_mix - self.cur_mix) * self.mix_smooth;
            let mix = self.cur_mix;
            let dry = 1.0 - mix;

            let (wl, wr) = match self.mode {
                0 => {
                    // TimeCurve: external CV adds onto `time_offset` so unconnected zero CV
                    // still honors parameter-only scrubbing. Bound per-sample slew rate so
                    // abrupt `window_beats` or offset jumps glide like tape without clicks.
                    let offset_norm = (self.time_offset + time_cv.map_or(0.0, |b| f64::from(b[i])))
                        .clamp(0.0, 1.0);
                    let target_delay = offset_norm * window_samples;
                    let step = ((target_delay - self.smoothed_delay) * curve_slew).clamp(-1.5, 1.5);
                    self.smoothed_delay += step;
                    self.read_cubic(self.smoothed_delay)
                }
                1 => {
                    // TapeStop: vinyl brake deceleration down to dead stop + spin-up on release
                    // Combine parameter and CV with max so unconnected zero CV never blocks stop_param.
                    let stop_val = self
                        .stop_param
                        .max(stop_cv.map_or(0.0, |b| f64::from(b[i])));
                    let braking = stop_val > 0.5;
                    if braking {
                        self.tape_speed = (self.tape_speed - brake_rate).max(0.0);
                        // Lag increases by (1 - speed) samples per output sample
                        self.tape_lag = (self.tape_lag + (1.0 - self.tape_speed)).min(max_buf);
                    } else if self.tape_speed < 1.0 || self.tape_lag > 0.5 {
                        self.tape_speed = (self.tape_speed + spinup_rate).min(1.0);
                        // Catch back up smoothly to live audio
                        self.tape_lag = (self.tape_lag * (1.0 - spinup_rate * 2.5)).max(0.0);
                    } else {
                        self.tape_lag = 0.0;
                    }
                    let (tl, tr) = self.read_cubic(self.tape_lag);
                    // Fade gently to silence as platter reaches standstill
                    let gain = (self.tape_speed * 14.0).clamp(0.0, 1.0) as f32;
                    (tl * gain, tr * gain)
                }
                2 => {
                    // HalfTime: dual-head 0.5x playback with click-free Hann crossfade and
                    // dual-state crossfade when `window_beats` changes live.
                    if self.xfade_pos >= 1.0 && (window_samples - self.active_window).abs() > 1.0 {
                        self.xfade_old_window = self.active_window;
                        self.xfade_old_phase = self.window_phase;
                        self.active_window = window_samples;
                        self.xfade_pos = 0.0;
                    }
                    let (nl, nr) = self.read_dual_head(self.window_phase, self.active_window, 0.5);
                    self.window_phase = (self.window_phase + 1.0 / self.active_window).fract();
                    if self.xfade_pos < 1.0 {
                        let (ol, or) =
                            self.read_dual_head(self.xfade_old_phase, self.xfade_old_window, 0.5);
                        self.xfade_old_phase =
                            (self.xfade_old_phase + 1.0 / self.xfade_old_window).fract();
                        let t = self.xfade_pos as f32;
                        let w = t * t * (3.0 - 2.0 * t);
                        self.xfade_pos = (self.xfade_pos + self.xfade_inc).min(1.0);
                        (ol * (1.0 - w) + nl * w, or * (1.0 - w) + nr * w)
                    } else {
                        (nl, nr)
                    }
                }
                _ => {
                    // Reverse: dual-head -1.0x reverse playback (delay sweeps 2 -> 2*window)
                    if self.xfade_pos >= 1.0 && (window_samples - self.active_window).abs() > 1.0 {
                        self.xfade_old_window = self.active_window;
                        self.xfade_old_phase = self.window_phase;
                        self.active_window = window_samples;
                        self.xfade_pos = 0.0;
                    }
                    let (nl, nr) = self.read_dual_head(self.window_phase, self.active_window, 2.0);
                    self.window_phase = (self.window_phase + 1.0 / self.active_window).fract();
                    if self.xfade_pos < 1.0 {
                        let (ol, or) =
                            self.read_dual_head(self.xfade_old_phase, self.xfade_old_window, 2.0);
                        self.xfade_old_phase =
                            (self.xfade_old_phase + 1.0 / self.xfade_old_window).fract();
                        let t = self.xfade_pos as f32;
                        let w = t * t * (3.0 - 2.0 * t);
                        self.xfade_pos = (self.xfade_pos + self.xfade_inc).min(1.0);
                        (ol * (1.0 - w) + nl * w, or * (1.0 - w) + nr * w)
                    } else {
                        (nl, nr)
                    }
                }
            };

            let ol = dry * xl + mix * wl;
            out_l[i] = ol;
            out_peak = out_peak.max(ol.abs());
            if let Some(ref mut r) = out_r {
                let or = dry * xr + mix * wr;
                r[i] = or;
                out_peak = out_peak.max(or.abs());
            }
        }
        let memory = (self.mask + 1).min((self.sample_rate * MAX_BUFFER_SECONDS) as usize);
        if self.gate.settle(in_peak.max(out_peak), frames, memory) {
            self.buf_l.fill(0.0);
            self.buf_r.fill(0.0);
            self.smoothed_delay = 0.0;
            self.tape_speed = 1.0;
            self.tape_lag = 0.0;
        }
    }
}

#[inline]
fn hermite4(xm1: f32, x0: f32, x1: f32, x2: f32, t: f32) -> f32 {
    let c = (x1 - xm1) * 0.5;
    let v = x0 - x1;
    let w = c + v;
    let a = w + v + (x2 - x0) * 0.5;
    let b_neg = w + a;
    (((a * t) - b_neg) * t + c) * t + x0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tape_stop_brakes_signal_to_standstill_and_recovers() {
        let sr = 48_000.0;
        let mut ts = TimeShaper::new(sr, [1.0, 120.0, 1.0, 0.0, 0.0, 120.0, 1.0]);
        let frames = 16_384;
        let input: Vec<f32> = (0..frames)
            .map(|i| (2.0 * std::f32::consts::PI * 440.0 * i as f32 / sr).sin() * 0.6)
            .collect();
        let mut stop_cv = vec![0.0f32; frames];
        // Engage brake from sample 2000..11000, then release
        for s in &mut stop_cv[2000..11000] {
            *s = 1.0;
        }
        let mut out_l = vec![0.0f32; frames];
        let mut out_r = vec![0.0f32; frames];
        {
            let mut outs = [&mut out_l[..], &mut out_r[..]];
            ts.process_planar(&[&input, &input], None, Some(&stop_cv), &mut outs);
        }
        // After 120 ms (5760 samples) of braking, sample ~9500 should be stopped (~0)
        let stopped_rms = (out_l[9000..10500].iter().map(|v| v * v).sum::<f32>() / 1500.0).sqrt();
        assert!(
            stopped_rms < 0.01,
            "expected vinyl brake to reach standstill, rms={stopped_rms}"
        );
        // After release, audio spins back up to live signal
        let live_rms = (out_l[14500..16000].iter().map(|v| v * v).sum::<f32>() / 1500.0).sqrt();
        assert!(
            live_rms > 0.3,
            "expected tape stop to spin back up after release, rms={live_rms}"
        );
    }

    #[test]
    fn halftime_and_reverse_produce_non_silent_transformed_audio() {
        let sr = 48_000.0;
        let frames = 24_000;
        let input: Vec<f32> = (0..frames)
            .map(|i| {
                let f = 220.0 + (i as f32 / frames as f32) * 440.0;
                (2.0 * std::f32::consts::PI * f * i as f32 / sr).sin() * 0.5
            })
            .collect();
        for mode in [2.0f32, 3.0f32] {
            let mut ts = TimeShaper::new(sr, [mode, 120.0, 0.5, 0.0, 0.0, 450.0, 1.0]);
            let mut out_l = vec![0.0f32; frames];
            let mut outs = [&mut out_l[..]];
            ts.process_planar(&[&input], None, None, &mut outs);
            let tail_rms = (out_l[12000..].iter().map(|v| v * v).sum::<f32>() / 12000.0).sqrt();
            assert!(
                tail_rms > 0.15,
                "mode {mode} produced silent output ({tail_rms})"
            );
        }
    }

    #[test]
    fn zero_delay_does_not_leak_stale_ring_buffer_audio() {
        let sr = 48_000.0;
        let mut ts = TimeShaper::new(sr, [0.0, 120.0, 1.0, 0.0, 0.0, 450.0, 1.0]);
        // Plant a loud sentinel in the slot right ahead of write_pos (4s stale slot).
        ts.buf_l[2] = 1.0;
        ts.buf_r[2] = 1.0;
        let zero = [0.0f32; 4];
        let mut ol = [0.0f32; 4];
        let mut or = [0.0f32; 4];
        {
            let mut outs = [&mut ol[..], &mut or[..]];
            ts.process_planar(&[&zero, &zero], None, None, &mut outs);
        }
        assert!(
            ol.iter().all(|v| v.abs() < 1e-6),
            "delay=0 leaked stale ring audio: {ol:?}"
        );
    }
}
