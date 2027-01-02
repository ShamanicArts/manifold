//! Atomic zero-crossing-anchored dual-head stereo micro-looper (`manifold/micro-looper`).
//!
//! Captures live stereo audio into a preallocated circular buffer, anchors fresh
//! captures to a rising zero-crossing so short loops (1..500 ms) lock cleanly
//! without clicks, and plays them through dual Hann-crossfaded heads with
//! continuous signed `speed` (`-2..4`, including reverse) and `freeze`.
//!
//! Extracted from monolithic smear/stutter processors so users can compose
//! micro-loopers, pitch-locked sustainers, rhythmic stutters, and hybrid
//! smear networks declaratively. Zero heap allocations in `process()`.

use std::f64::consts::PI;

pub const PARAM_LOOP_MS: u32 = 0;
pub const PARAM_SPEED: u32 = 1;
pub const PARAM_FREEZE: u32 = 2;
pub const PARAM_CROSSFADE: u32 = 3;
pub const PARAM_MIX: u32 = 4;
pub const PARAM_TEMPO_SYNC: u32 = 5;
pub const PARAM_DIVISION: u32 = 6;
pub const PARAM_BPM: u32 = 7;

pub const PARAM_COUNT: usize = 8;
pub const DEFAULTS: [f32; PARAM_COUNT] = [40.0, 1.0, 0.0, 0.2, 1.0, 0.0, 3.0, 120.0];

pub const DEFAULT_MAX_LOOP_SEC: f64 = 0.6;
pub const MAX_CONFIG_LOOP_SEC: f64 = 4.0;

#[inline]
fn division_to_beats(index: u32) -> f64 {
    match index {
        0 => 0.125,     // 1/32
        1 => 0.25,      // 1/16
        2 => 0.5,       // 1/8
        3 => 1.0,       // 1/4
        4 => 2.0,       // 1/2
        5 => 4.0,       // 1/1
        6 => 8.0,       // 2/1
        7 => 1.0 / 3.0, // 1/8T
        _ => 1.0,
    }
}

#[inline]
fn read_linear(buf: &[f32], len: usize, pos: f64) -> f32 {
    if len == 0 {
        return 0.0;
    }
    let wrapped = pos.rem_euclid(len as f64);
    let i0 = wrapped.floor() as usize % len;
    let i1 = (i0 + 1) % len;
    let frac = (wrapped - wrapped.floor()) as f32;
    buf[i0] + (buf[i1] - buf[i0]) * frac
}

#[derive(Clone)]
pub struct MicroLooper {
    sample_rate: f64,
    max_loop_ms: f32,
    ring_l: Vec<f32>,
    ring_r: Vec<f32>,
    ring_mask: usize,
    ring_write: usize,

    hold_l: Vec<f32>,
    hold_r: Vec<f32>,
    hold_len: usize,
    phase: f64,
    frozen_latched: bool,
    has_capture: bool,

    target: [f32; PARAM_COUNT],
    host_bpm: Option<f64>,
    cur_mix: f32,
    mix_alpha: f32,
}

impl MicroLooper {
    pub fn new(sample_rate: f32) -> Self {
        Self::with_max_loop_seconds(sample_rate, DEFAULT_MAX_LOOP_SEC as f32)
    }

    pub fn with_max_loop_seconds(sample_rate: f32, max_loop_seconds: f32) -> Self {
        let sr = f64::from(sample_rate.max(1000.0));
        let max_sec = if max_loop_seconds.is_finite() {
            f64::from(max_loop_seconds).clamp(DEFAULT_MAX_LOOP_SEC, MAX_CONFIG_LOOP_SEC)
        } else {
            DEFAULT_MAX_LOOP_SEC
        };
        let max_loop_ms = if (max_sec - DEFAULT_MAX_LOOP_SEC).abs() < 1e-6 {
            500.0_f32
        } else {
            (max_sec * 1000.0) as f32
        };
        let hold_cap = (sr * max_sec).ceil() as usize + 64;
        let ring_cap = (hold_cap * 2).next_power_of_two().max(1024);
        let mix_alpha = (1.0 - (-1.0 / (0.005 * sr)).exp()) as f32;
        Self {
            sample_rate: sr,
            max_loop_ms,
            ring_l: vec![0.0; ring_cap],
            ring_r: vec![0.0; ring_cap],
            ring_mask: ring_cap - 1,
            ring_write: 0,
            hold_l: vec![0.0; hold_cap],
            hold_r: vec![0.0; hold_cap],
            hold_len: ((sr * 0.04) as usize).clamp(32, hold_cap),
            phase: 0.0,
            frozen_latched: false,
            has_capture: false,
            target: DEFAULTS,
            host_bpm: None,
            cur_mix: DEFAULTS[4],
            mix_alpha: mix_alpha.clamp(1e-5, 1.0),
        }
    }

    pub fn apply_host_transport(&mut self, transport: manifold_node::TransportState) {
        if transport.valid && transport.tempo_bpm.is_finite() && transport.tempo_bpm > 1.0 {
            self.host_bpm = Some(transport.tempo_bpm.clamp(20.0, 300.0));
        } else {
            self.host_bpm = None;
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_LOOP_MS => {
                self.target[0] = value.clamp(1.0, self.max_loop_ms);
                true
            }
            PARAM_SPEED => {
                self.target[1] = value.clamp(-2.0, 4.0);
                true
            }
            PARAM_FREEZE => {
                self.target[2] = if value >= 0.5 { 1.0 } else { 0.0 };
                true
            }
            PARAM_CROSSFADE => {
                self.target[3] = value.clamp(0.02, 0.5);
                true
            }
            PARAM_MIX => {
                self.target[4] = value.clamp(0.0, 1.0);
                true
            }
            PARAM_TEMPO_SYNC => {
                self.target[5] = if value >= 0.5 { 1.0 } else { 0.0 };
                true
            }
            PARAM_DIVISION => {
                self.target[6] = value.round().clamp(0.0, 7.0);
                true
            }
            PARAM_BPM => {
                self.target[7] = value.clamp(20.0, 300.0);
                true
            }
            _ => false,
        }
    }

    pub fn parameter_target(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.ring_l.fill(0.0);
        self.ring_r.fill(0.0);
        self.hold_l.fill(0.0);
        self.hold_r.fill(0.0);
        self.ring_write = 0;
        self.phase = 0.0;
        self.frozen_latched = false;
        self.has_capture = false;
        self.cur_mix = self.target[4];
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0
            || self.ring_l.len() != previous.ring_l.len()
            || self.hold_l.len() != previous.hold_l.len()
        {
            return false;
        }
        self.ring_l.copy_from_slice(&previous.ring_l);
        self.ring_r.copy_from_slice(&previous.ring_r);
        self.ring_write = previous.ring_write;
        self.hold_l.copy_from_slice(&previous.hold_l);
        self.hold_r.copy_from_slice(&previous.hold_r);
        self.hold_len = previous.hold_len;
        self.phase = previous.phase;
        self.frozen_latched = previous.frozen_latched;
        self.has_capture = previous.has_capture;
        self.cur_mix = previous.cur_mix;
        true
    }

    fn capture_slice(&mut self, desired_len: usize) {
        let len = desired_len.clamp(32, self.hold_l.len());
        let mask = self.ring_mask;
        // Anchor start to a rising zero-crossing within a short lookback window
        // so the captured micro-loop begins on a clean phase boundary.
        let search = (len / 2).min(512);
        let mut best_offset = len;
        let mut prev = self.ring_l[self.ring_write.wrapping_sub(len + 1) & mask];
        for back in 0..search {
            let off = len + back;
            let cur = self.ring_l[self.ring_write.wrapping_sub(off) & mask];
            if prev <= 0.0 && cur > 0.0 {
                best_offset = off;
                break;
            }
            prev = cur;
        }
        let start = self.ring_write.wrapping_sub(best_offset);
        for (k, (hl, hr)) in self.hold_l[..len]
            .iter_mut()
            .zip(&mut self.hold_r[..len])
            .enumerate()
        {
            let idx = start.wrapping_add(k) & mask;
            *hl = self.ring_l[idx];
            *hr = self.ring_r[idx];
        }
        self.hold_len = len;
        self.has_capture = true;
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0]
            .len()
            .min(input[1].len())
            .min(output[0].len())
            .min(output[1].len());
        if frames == 0 {
            return;
        }

        let desired_sec = if self.target[5] >= 0.5 {
            let bpm = self.host_bpm.unwrap_or_else(|| f64::from(self.target[7]));
            let beats = division_to_beats(self.target[6].round() as u32);
            (60.0 / bpm.max(20.0)) * beats
        } else {
            f64::from(self.target[0]) * 0.001
        };
        let desired_len =
            ((desired_sec * self.sample_rate).round() as usize).clamp(32, self.hold_l.len());
        let speed = f64::from(self.target[1]);
        let want_freeze = self.target[2] >= 0.5;
        let xfade = f64::from(self.target[3]).clamp(0.02, 0.5);
        let target_mix = self.target[4];
        let mix_alpha = self.mix_alpha;

        let mask = self.ring_mask;
        let [out_l, out_r] = output;
        for ((&xl, &xr), (ol, or)) in input[0][..frames]
            .iter()
            .zip(&input[1][..frames])
            .zip(out_l[..frames].iter_mut().zip(&mut out_r[..frames]))
        {
            let in_l = if xl.is_finite() { xl } else { 0.0 };
            let in_r = if xr.is_finite() { xr } else { 0.0 };

            self.ring_l[self.ring_write] = in_l;
            self.ring_r[self.ring_write] = in_r;
            self.ring_write = (self.ring_write + 1) & mask;

            if want_freeze && !self.frozen_latched {
                self.capture_slice(desired_len);
                self.phase = 0.0;
                self.frozen_latched = true;
            } else if !want_freeze {
                self.frozen_latched = false;
                if !self.has_capture {
                    self.hold_len = desired_len;
                }
            }

            let (wet_l, wet_r) = if self.frozen_latched && self.has_capture {
                let len = self.hold_len.max(32);
                let len_f = len as f64;
                let p_a = self.phase.rem_euclid(len_f);
                let p_b = (self.phase + 0.5 * len_f).rem_euclid(len_f);
                let norm_a = p_a / len_f;
                // Smooth dual-head Hann crossfade near loop wrap boundaries.
                let w_a = if norm_a < xfade {
                    0.5 * (1.0 - (PI * norm_a / xfade).cos())
                } else if norm_a > 1.0 - xfade {
                    0.5 * (1.0 - (PI * (1.0 - norm_a) / xfade).cos())
                } else {
                    1.0
                } as f32;
                let w_b = 1.0 - w_a;
                let al = read_linear(&self.hold_l, len, p_a);
                let ar = read_linear(&self.hold_r, len, p_a);
                let bl = read_linear(&self.hold_l, len, p_b);
                let br = read_linear(&self.hold_r, len, p_b);
                self.phase = (self.phase + speed).rem_euclid(len_f);
                (al * w_a + bl * w_b, ar * w_a + br * w_b)
            } else {
                // Live continuous micro-loop refresh on every wrap when unfrozen.
                let len_f = desired_len as f64;
                let prev_phase = self.phase;
                let next_phase = prev_phase + speed;
                if !self.has_capture || next_phase >= len_f || next_phase < 0.0 {
                    self.capture_slice(desired_len);
                }
                let len = self.hold_len.max(32);
                let lf = len as f64;
                let p_a = self.phase.rem_euclid(lf);
                let p_b = (self.phase + 0.5 * lf).rem_euclid(lf);
                let norm_a = p_a / lf;
                let w_a = if norm_a < xfade {
                    0.5 * (1.0 - (PI * norm_a / xfade).cos())
                } else if norm_a > 1.0 - xfade {
                    0.5 * (1.0 - (PI * (1.0 - norm_a) / xfade).cos())
                } else {
                    1.0
                } as f32;
                let w_b = 1.0 - w_a;
                let al = read_linear(&self.hold_l, len, p_a);
                let ar = read_linear(&self.hold_r, len, p_a);
                let bl = read_linear(&self.hold_l, len, p_b);
                let br = read_linear(&self.hold_r, len, p_b);
                self.phase = next_phase.rem_euclid(lf);
                (al * w_a + bl * w_b, ar * w_a + br * w_b)
            };

            self.cur_mix += (target_mix - self.cur_mix) * mix_alpha;
            let dry = 1.0 - self.cur_mix;
            *ol = in_l * dry + wet_l * self.cur_mix;
            *or = in_r * dry + wet_r * self.cur_mix;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn micro_looper_freezes_sustains_and_reverses_cleanly() {
        let sr = 48_000.0;
        let mut ml = MicroLooper::new(sr);
        ml.set_parameter(PARAM_LOOP_MS, 25.0);
        ml.set_parameter(PARAM_MIX, 1.0);
        ml.reset();

        let n = 2048;
        let tone: Vec<f32> = (0..n)
            .map(|i| (std::f32::consts::TAU * 330.0 * i as f32 / sr).sin())
            .collect();
        let (mut ol, mut or) = (vec![0.0_f32; n], vec![0.0_f32; n]);
        ml.process_planar([&tone, &tone], [&mut ol, &mut or]);

        // Freeze and feed silence — must sustain cleanly with finite energy.
        ml.set_parameter(PARAM_FREEZE, 1.0);
        ml.set_parameter(PARAM_SPEED, -1.0);
        let silence = vec![0.0_f32; n];
        let (mut fl, mut fr) = (vec![0.0_f32; n], vec![0.0_f32; n]);
        ml.process_planar([&silence, &silence], [&mut fl, &mut fr]);

        let rms = (fl.iter().map(|&v| v * v).sum::<f32>() / n as f32).sqrt();
        assert!(
            rms > 0.2,
            "frozen reverse micro-loop must sustain (rms={rms})"
        );
        assert!(fl.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn micro_looper_extended_capacity_and_tempo_sync_capture_two_beat_phrase() {
        let sr = 10_000.0; // 2 beats at 131 BPM ≈ 0.916 s ≈ 9,160 samples
        let mut ml = MicroLooper::with_max_loop_seconds(sr, 2.0);
        assert!(ml.set_parameter(PARAM_TEMPO_SYNC, 1.0));
        assert!(ml.set_parameter(PARAM_DIVISION, 4.0)); // 1/2 note = 2 beats
        assert!(ml.set_parameter(PARAM_MIX, 1.0));
        let transport = manifold_node::TransportState {
            playing: true,
            tempo_bpm: 131.0,
            ppq_position: 0.0,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
            valid: true,
        };
        ml.apply_host_transport(transport);

        // Feed 1.2s of tone so the full 2-beat window is populated, then freeze.
        let n = 12_000;
        let tone: Vec<f32> = (0..n)
            .map(|i| (std::f32::consts::TAU * 220.0 * i as f32 / sr).sin() * 0.5)
            .collect();
        let (mut ol, mut or) = (vec![0.0_f32; n], vec![0.0_f32; n]);
        ml.process_planar([&tone, &tone], [&mut ol, &mut or]);

        ml.set_parameter(PARAM_FREEZE, 1.0);
        let silence = vec![0.0_f32; 2_000];
        let (mut fl, mut fr) = (vec![0.0_f32; 2_000], vec![0.0_f32; 2_000]);
        ml.process_planar([&silence, &silence], [&mut fl, &mut fr]);

        let expected_len = ((60.0 / 131.0) * 2.0 * f64::from(sr)).round() as usize;
        assert!(
            (ml.hold_len as isize - expected_len as isize).abs() <= 2,
            "expected ~2-beat hold_len {expected_len}, got {}",
            ml.hold_len
        );
        let rms = (fl.iter().map(|&v| v * v).sum::<f32>() / fl.len() as f32).sqrt();
        assert!(
            rms > 0.15,
            "2-beat tempo-synced freeze must sustain (rms={rms})"
        );
    }
}
