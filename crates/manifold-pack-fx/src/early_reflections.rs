//! Geometric multi-tap stereo Early Reflections generator (`EarlyReflections`).
//!
//! Features:
//! - 6 built-in room reflection geometries (`Studio`, `Room`, `Chamber`, `Hall`,
//!   `Plate`, `Cathedral`) PLUS room `6: Custom` populated via `manifold-node-v1`
//!   `receive_resource` (`resource::TAP_TABLE`, packed `[left_ms, right_ms, gain, ...]`).
//! - Click-free 25 ms dual-pattern crossfade on room changes.
//! - Continuous `shape` (`-1..+1`) envelope tilt: front-loaded dry room (`-1`) ->
//!   natural acoustic decay (`0`) -> gated 80s room (`+0.5`) -> reverse bloom (`+1`).
//! - 16 stereo cubic-Hermite taps, pre-delay, TPT wall damping & mud low-cut,
//!   stereo width, dry/wet mix.
//! - Pre-allocated stereo delay rings: zero heap allocations in `process`.

pub const PARAM_COUNT: usize = 8;
pub const BUILTIN_ROOMS: usize = 6;
pub const CUSTOM_ROOM_INDEX: usize = 6;
pub const NUM_ROOMS: usize = 7;
pub const NUM_TAPS: usize = 16;
const MAX_PRE_DELAY_MS: f32 = 250.0;
const MAX_CUSTOM_TAP_MS: f32 = 250.0;
const MAX_SIZE: f32 = 2.5;

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    3.0,    // 0: room (0=Studio..5=Cathedral, 6=Custom)
    1.0,    // 1: size (0.25..2.5)
    10.0,   // 2: preDelayMs (0..250)
    6500.0, // 3: dampHz (800..18000)
    90.0,   // 4: lowCutHz (20..1000)
    1.0,    // 5: width (0..1)
    0.35,   // 6: mix (0..1)
    0.0,    // 7: shape (-1..+1: dry slap -> natural -> gated -> reverse bloom)
];

#[derive(Clone, Copy)]
struct TapPattern {
    left_ms: [f32; NUM_TAPS],
    right_ms: [f32; NUM_TAPS],
    gains: [f32; NUM_TAPS],
    count: usize,
}

const ROOM_PATTERNS: [TapPattern; BUILTIN_ROOMS] = [
    // 0: Studio — tight, dry tracking room (3.6..25.8 ms)
    TapPattern {
        left_ms: [
            3.61, 5.17, 6.83, 8.29, 9.71, 11.23, 12.67, 14.09, 15.53, 16.97, 18.43, 19.87, 21.31,
            22.73, 24.19, 25.61,
        ],
        right_ms: [
            4.13, 5.69, 7.19, 8.77, 10.19, 11.63, 13.07, 14.51, 15.97, 17.41, 18.89, 20.29, 21.79,
            23.11, 24.67, 25.93,
        ],
        gains: [
            0.95, -0.84, 0.78, -0.71, 0.66, -0.60, 0.55, -0.50, 0.46, -0.42, 0.38, -0.34, 0.31,
            -0.28, 0.25, -0.22,
        ],
        count: NUM_TAPS,
    },
    // 1: Room — warm live room (6.8..41.9 ms)
    TapPattern {
        left_ms: [
            6.83, 9.19, 11.63, 13.81, 16.27, 18.73, 21.11, 23.47, 25.93, 28.33, 30.67, 32.99,
            35.29, 37.61, 39.89, 41.77,
        ],
        right_ms: [
            7.43, 9.97, 12.29, 14.71, 17.09, 19.51, 21.79, 24.23, 26.63, 29.03, 31.37, 33.71,
            36.07, 38.33, 40.51, 42.19,
        ],
        gains: [
            0.92, -0.85, 0.80, -0.74, 0.69, -0.63, 0.58, -0.53, 0.48, -0.44, 0.40, -0.36, 0.33,
            -0.29, 0.26, -0.23,
        ],
        count: NUM_TAPS,
    },
    // 2: Chamber — reflective studio echo chamber (9.8..56.4 ms)
    TapPattern {
        left_ms: [
            9.83, 12.91, 15.97, 19.13, 22.07, 25.31, 28.43, 31.67, 34.69, 37.93, 41.11, 44.21,
            47.29, 50.39, 53.47, 56.23,
        ],
        right_ms: [
            10.61, 13.73, 16.93, 19.99, 23.09, 26.21, 29.27, 32.51, 35.57, 38.77, 41.77, 44.93,
            48.13, 51.19, 54.17, 56.83,
        ],
        gains: [
            0.88, -0.86, 0.82, -0.78, 0.73, -0.68, 0.64, -0.59, 0.55, -0.50, 0.46, -0.42, 0.38,
            -0.34, 0.30, -0.27,
        ],
        count: NUM_TAPS,
    },
    // 3: Hall — lateral-rich concert hall (14.2..86.3 ms)
    TapPattern {
        left_ms: [
            14.23, 18.89, 23.71, 28.57, 33.43, 38.21, 43.37, 48.17, 53.03, 57.83, 62.71, 67.61,
            72.43, 77.17, 81.91, 86.29,
        ],
        right_ms: [
            15.97, 20.63, 25.49, 30.23, 35.11, 39.89, 44.81, 49.73, 54.49, 59.39, 64.27, 69.07,
            73.93, 78.73, 83.53, 87.83,
        ],
        gains: [
            0.86, -0.82, 0.85, -0.79, 0.75, -0.71, 0.66, -0.62, 0.57, -0.52, 0.48, -0.43, 0.39,
            -0.35, 0.31, -0.27,
        ],
        count: NUM_TAPS,
    },
    // 4: Plate — tight bright mechanical plate scatter (2.9..34.1 ms)
    TapPattern {
        left_ms: [
            2.93, 4.49, 6.13, 7.97, 9.83, 11.87, 13.99, 16.07, 18.23, 20.53, 22.81, 25.03, 27.29,
            29.57, 31.81, 34.07,
        ],
        right_ms: [
            3.31, 4.91, 6.59, 8.39, 10.31, 12.37, 14.47, 16.63, 18.79, 21.11, 23.39, 25.57, 27.89,
            30.11, 32.51, 34.61,
        ],
        gains: [
            0.90, -0.88, 0.84, -0.82, 0.78, -0.75, 0.71, -0.68, 0.64, -0.60, 0.56, -0.52, 0.48,
            -0.44, 0.40, -0.36,
        ],
        count: NUM_TAPS,
    },
    // 5: Cathedral — vaulted stone nave early reflections (22.1..127.9 ms)
    TapPattern {
        left_ms: [
            22.13, 29.09, 36.23, 43.39, 50.59, 57.79, 64.91, 72.13, 79.33, 86.47, 93.71, 100.91,
            108.07, 115.27, 121.63, 127.91,
        ],
        right_ms: [
            24.77, 31.87, 38.89, 46.03, 53.23, 60.43, 67.63, 74.77, 81.91, 89.23, 96.31, 103.43,
            110.57, 117.77, 124.21, 130.07,
        ],
        gains: [
            0.85, -0.80, 0.82, -0.77, 0.74, -0.70, 0.66, -0.63, 0.58, -0.54, 0.50, -0.46, 0.42,
            -0.38, 0.34, -0.30,
        ],
        count: NUM_TAPS,
    },
];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let idx = id as usize;
    if idx >= PARAM_COUNT {
        return false;
    }
    params[idx] = match id {
        0 => value.round().clamp(0.0, (NUM_ROOMS - 1) as f32),
        1 => value.clamp(0.25, MAX_SIZE),
        2 => value.clamp(0.0, MAX_PRE_DELAY_MS),
        3 => value.clamp(800.0, 18_000.0),
        4 => value.clamp(20.0, 1000.0),
        5 | 6 => value.clamp(0.0, 1.0),
        7 => value.clamp(-1.0, 1.0),
        _ => return false,
    };
    true
}

#[inline]
fn read_cubic(buf: &[f32], mask: usize, pos: f64) -> f32 {
    let cap = buf.len() as f64;
    let wrapped = pos.rem_euclid(cap);
    let i0 = wrapped.floor() as usize & mask;
    let t = (wrapped - wrapped.floor()) as f32;
    let im1 = i0.wrapping_sub(1) & mask;
    let i1 = (i0 + 1) & mask;
    let i2 = (i0 + 2) & mask;
    let ym1 = buf[im1];
    let y0 = buf[i0];
    let y1 = buf[i1];
    let y2 = buf[i2];
    let c0 = y0;
    let c1 = 0.5 * (y1 - ym1);
    let c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
    let c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
    ((c3 * t + c2) * t + c1) * t + c0
}

#[inline]
fn compute_shaped_gains(pat: &TapPattern, shape: f32) -> ([f32; NUM_TAPS], f32) {
    let mut out = [0.0f32; NUM_TAPS];
    let count = pat.count.clamp(1, NUM_TAPS);
    let denom = (count.saturating_sub(1)).max(1) as f32;
    let mut sum_sq = 0.0f32;
    let mut base_sq = 0.0f32;

    for (t, dst) in out.iter_mut().enumerate().take(count) {
        let g = pat.gains[t];
        let sign = if g < 0.0 { -1.0 } else { 1.0 };
        let mag = g.abs();
        base_sq += mag * mag;
        let u = t as f32 / denom;
        let shaped = if shape < 0.0 {
            let k = -shape;
            mag * (1.0 - 0.85 * u).powf(k * 2.2)
        } else if shape <= 0.5 {
            // 0 -> natural decay, 0.5 -> flat gated 80s reflection cluster
            let t_blend = shape * 2.0;
            mag * (1.0 - t_blend) + 0.72 * t_blend
        } else {
            // 0.5 -> flat gated, 1.0 -> rising reverse-bloom reflections
            let t_blend = (shape - 0.5) * 2.0;
            let rev = 0.15 + 0.85 * u * u;
            0.72 * (1.0 - t_blend) + rev * t_blend
        };
        *dst = sign * shaped;
        sum_sq += shaped * shaped;
    }

    // Preserve consistent RMS loudness across any shape setting or custom tap count
    let target_rms = base_sq.sqrt().max(0.25);
    let current_rms = sum_sq.sqrt().max(1e-5);
    let norm = (0.36 * (target_rms / current_rms)).clamp(0.1, 1.2);
    (out, norm)
}

pub struct EarlyReflections {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    size: f32,
    pre_delay_ms: f32,
    width: f32,
    mix: f32,
    shape: f32,
    smooth: f32,
    // Click-free room crossfade state
    active_room: usize,
    prev_room: usize,
    room_xfade: f32,
    room_xfade_step: f32,
    // Custom room pattern populated via `receive_resource(TAP_TABLE)`
    custom_pattern: TapPattern,
    ring_l: Vec<f32>,
    ring_r: Vec<f32>,
    mask: usize,
    write: usize,
    lp_l: f32,
    lp_r: f32,
    hp_l: f32,
    hp_r: f32,
}

impl EarlyReflections {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let max_total_ms = MAX_PRE_DELAY_MS + MAX_CUSTOM_TAP_MS * MAX_SIZE + 8.0;
        let min_cap = ((f64::from(max_total_ms) * 0.001 * f64::from(sr)).ceil() as usize) + 16;
        let cap = min_cap.next_power_of_two().max(256);
        let smooth = 1.0 - (-1.0 / (0.015 * sr)).exp();
        let room_xfade_step = 1.0 / (0.025 * sr).max(1.0);

        let mut target = DEFAULTS;
        for (i, &v) in initial.iter().enumerate() {
            let _ = set_value(&mut target, i as u32, v);
        }
        let init_room = (target[0].round() as usize).min(NUM_ROOMS - 1);

        Self {
            sample_rate: sr,
            target,
            size: target[1],
            pre_delay_ms: target[2],
            width: target[5],
            mix: target[6],
            shape: target[7],
            smooth,
            active_room: init_room,
            prev_room: init_room,
            room_xfade: 1.0,
            room_xfade_step,
            custom_pattern: ROOM_PATTERNS[3],
            ring_l: vec![0.0; cap],
            ring_r: vec![0.0; cap],
            mask: cap - 1,
            write: 0,
            lp_l: 0.0,
            lp_r: 0.0,
            hp_l: 0.0,
            hp_r: 0.0,
        }
    }

    /// Installs a custom user tap table (`[left_ms, right_ms, gain, ...]`, 1..=16 taps)
    /// into room slot `6` (`Custom`) without allocation.
    pub fn set_custom_taps(&mut self, packed: &[f32]) -> bool {
        if packed.len() < 3 || !packed.len().is_multiple_of(3) {
            return false;
        }
        let count = (packed.len() / 3).min(NUM_TAPS);
        if count == 0 || packed.iter().any(|v| !v.is_finite()) {
            return false;
        }
        let mut pat = TapPattern {
            left_ms: [0.0; NUM_TAPS],
            right_ms: [0.0; NUM_TAPS],
            gains: [0.0; NUM_TAPS],
            count,
        };
        for t in 0..count {
            pat.left_ms[t] = packed[t * 3].clamp(0.1, MAX_CUSTOM_TAP_MS);
            pat.right_ms[t] = packed[t * 3 + 1].clamp(0.1, MAX_CUSTOM_TAP_MS);
            pat.gains[t] = packed[t * 3 + 2].clamp(-2.0, 2.0);
        }
        self.custom_pattern = pat;
        true
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.ring_l.fill(0.0);
        self.ring_r.fill(0.0);
        self.write = 0;
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.hp_l = 0.0;
        self.hp_r = 0.0;
        self.size = self.target[1];
        self.pre_delay_ms = self.target[2];
        self.width = self.target[5];
        self.mix = self.target[6];
        self.shape = self.target[7];
        let desired_room = (self.target[0].round() as usize).min(NUM_ROOMS - 1);
        self.active_room = desired_room;
        self.prev_room = desired_room;
        self.room_xfade = 1.0;
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if self.ring_l.len() != previous.ring_l.len() {
            return false;
        }
        self.ring_l.copy_from_slice(&previous.ring_l);
        self.ring_r.copy_from_slice(&previous.ring_r);
        self.write = previous.write;
        self.lp_l = previous.lp_l;
        self.lp_r = previous.lp_r;
        self.hp_l = previous.hp_l;
        self.hp_r = previous.hp_r;
        self.custom_pattern = previous.custom_pattern;
        self.active_room = previous.active_room;
        self.prev_room = previous.prev_room;
        self.room_xfade = previous.room_xfade;
        true
    }

    #[inline]
    fn pattern(&self, idx: usize) -> &TapPattern {
        if idx >= BUILTIN_ROOMS {
            &self.custom_pattern
        } else {
            &ROOM_PATTERNS[idx]
        }
    }

    #[inline]
    fn sample_pattern(
        &self,
        write_f: f64,
        pre_samp: f64,
        size_f: f64,
        pat: &TapPattern,
        gains: &[f32; NUM_TAPS],
        norm: f32,
    ) -> (f32, f32) {
        let ms_to_samp = f64::from(self.sample_rate) * 0.001;
        let max_samp = (self.ring_l.len() - 4) as f64;
        let mut sum_l = 0.0f32;
        let mut sum_r = 0.0f32;
        for (t, &g) in gains.iter().enumerate().take(pat.count) {
            let d_l =
                (pre_samp + f64::from(pat.left_ms[t]) * size_f * ms_to_samp).clamp(1.0, max_samp);
            let d_r =
                (pre_samp + f64::from(pat.right_ms[t]) * size_f * ms_to_samp).clamp(1.0, max_samp);
            if (t & 1) == 0 {
                sum_l += g * read_cubic(&self.ring_l, self.mask, write_f - d_l);
                sum_r += g * read_cubic(&self.ring_r, self.mask, write_f - d_r);
            } else {
                sum_l += g * read_cubic(&self.ring_r, self.mask, write_f - d_l);
                sum_r += g * read_cubic(&self.ring_l, self.mask, write_f - d_r);
            }
        }
        (sum_l * norm, sum_r * norm)
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = output[0].len().min(output[1].len());
        let sr = f64::from(self.sample_rate);
        let ms_to_samp = sr * 0.001;

        let desired_room = (self.target[0].round() as usize).min(NUM_ROOMS - 1);
        if desired_room != self.active_room && self.room_xfade >= 1.0 {
            self.prev_room = self.active_room;
            self.active_room = desired_room;
            self.room_xfade = 0.0;
        }

        let pat_curr = *self.pattern(self.active_room);
        let pat_prev = *self.pattern(self.prev_room);

        let damp_hz = self.target[3].min(self.sample_rate * 0.45);
        let lp_g = (std::f32::consts::PI * damp_hz / self.sample_rate).tan();
        let lp_k = lp_g / (1.0 + lp_g);

        let lc_hz = self.target[4].min(self.sample_rate * 0.45);
        let hp_g = (std::f32::consts::PI * lc_hz / self.sample_rate).tan();
        let hp_k = hp_g / (1.0 + hp_g);

        let t_size = self.target[1];
        let t_pre = self.target[2];
        let t_width = self.target[5];
        let t_mix = self.target[6];
        let t_shape = self.target[7];

        let mut cached_shape = self.shape;
        let (mut gains_curr, mut norm_curr) = compute_shaped_gains(&pat_curr, cached_shape);
        let (mut gains_prev, mut norm_prev) = compute_shaped_gains(&pat_prev, cached_shape);

        let [in_l, in_r] = input;
        let [out_l, out_r] = output;

        for i in 0..frames {
            self.size += (t_size - self.size) * self.smooth;
            self.pre_delay_ms += (t_pre - self.pre_delay_ms) * self.smooth;
            self.width += (t_width - self.width) * self.smooth;
            self.mix += (t_mix - self.mix) * self.smooth;
            self.shape += (t_shape - self.shape) * self.smooth;

            if (self.shape - cached_shape).abs() > 0.002 {
                cached_shape = self.shape;
                (gains_curr, norm_curr) = compute_shaped_gains(&pat_curr, cached_shape);
                (gains_prev, norm_prev) = compute_shaped_gains(&pat_prev, cached_shape);
            }

            let xl = in_l.get(i).copied().unwrap_or(0.0);
            let xr = in_r.get(i).copied().unwrap_or(0.0);

            self.ring_l[self.write] = xl;
            self.ring_r[self.write] = xr;

            let write_f = self.write as f64;
            let pre_samp = f64::from(self.pre_delay_ms) * ms_to_samp;
            let size_f = f64::from(self.size);

            let (mut wl, mut wr) =
                self.sample_pattern(write_f, pre_samp, size_f, &pat_curr, &gains_curr, norm_curr);

            if self.room_xfade < 1.0 {
                let (pl, pr) = self.sample_pattern(
                    write_f,
                    pre_samp,
                    size_f,
                    &pat_prev,
                    &gains_prev,
                    norm_prev,
                );
                let x = self.room_xfade;
                wl = pl * (1.0 - x) + wl * x;
                wr = pr * (1.0 - x) + wr * x;
                self.room_xfade = (self.room_xfade + self.room_xfade_step).min(1.0);
            }

            // Wall absorption TPT low-pass
            let vl = (wl - self.lp_l) * lp_k;
            wl = vl + self.lp_l;
            self.lp_l = wl + vl;

            let vr = (wr - self.lp_r) * lp_k;
            wr = vr + self.lp_r;
            self.lp_r = wr + vr;

            // Mud-cut TPT high-pass
            let hl = (wl - self.hp_l) * hp_k;
            let low_l = hl + self.hp_l;
            self.hp_l = low_l + hl;
            wl -= low_l;

            let hr = (wr - self.hp_r) * hp_k;
            let low_r = hr + self.hp_r;
            self.hp_r = low_r + hr;
            wr -= low_r;

            let mid = 0.5 * (wl + wr);
            let side = 0.5 * (wl - wr) * self.width;
            let wet_l = mid + side;
            let wet_r = mid - side;

            let dry = 1.0 - self.mix;
            out_l[i] = xl * dry + wet_l * self.mix;
            out_r[i] = xr * dry + wet_r * self.mix;

            self.write = (self.write + 1) & self.mask;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first_peak_sample(room: f32, pre_delay_ms: f32) -> usize {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = room;
        init[2] = pre_delay_ms;
        init[6] = 1.0;
        let mut er = EarlyReflections::new(sr, init);
        let n = 12_000;
        let mut imp = vec![0.0f32; n];
        imp[0] = 1.0;
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        er.process_planar([&imp, &imp], [&mut out_l, &mut out_r]);
        out_l
            .iter()
            .position(|&s| s.abs() > 0.05)
            .expect("must emit early reflections")
    }

    #[test]
    fn early_reflections_rooms_and_pre_delay_behave_accurately() {
        let studio_onset = first_peak_sample(0.0, 0.0);
        let cathedral_onset = first_peak_sample(5.0, 0.0);
        let studio_predelay = first_peak_sample(0.0, 20.0);

        assert!(
            studio_onset < 250 && cathedral_onset > 950,
            "Studio ({studio_onset}) should arrive much earlier than Cathedral ({cathedral_onset})"
        );
        let shift = studio_predelay as isize - studio_onset as isize;
        assert!(
            (shift - 960).abs() <= 4,
            "20 ms pre-delay should shift onset by ~960 samples, got {shift}"
        );
    }

    #[test]
    fn early_reflections_shape_bloom_and_custom_tap_table_work() {
        let sr = 48_000.0;
        // 1) Reverse bloom shape = +1.0 puts more energy in late taps than early taps
        let mut init = DEFAULTS;
        init[0] = 3.0; // Hall (14..86 ms)
        init[2] = 0.0;
        init[3] = 18_000.0; // bright so damping doesn't skew
        init[6] = 1.0;
        init[7] = 1.0; // full reverse bloom
        let mut er = EarlyReflections::new(sr, init);
        let n = 8_000;
        let mut imp = vec![0.0f32; n];
        imp[0] = 1.0;
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        er.process_planar([&imp, &imp], [&mut out_l, &mut out_r]);
        let early_e: f32 = out_l[500..2200].iter().map(|s| s * s).sum();
        let late_e: f32 = out_l[2500..4500].iter().map(|s| s * s).sum();
        assert!(
            late_e > early_e * 2.0,
            "shape=+1.0 reverse bloom must concentrate energy in later taps: early={early_e}, late={late_e}"
        );

        // 2) Custom TAP_TABLE geometry lands taps at exact user-supplied times
        let mut custom_init = DEFAULTS;
        custom_init[0] = CUSTOM_ROOM_INDEX as f32;
        custom_init[2] = 0.0;
        custom_init[3] = 18_000.0;
        custom_init[6] = 1.0;
        let mut cer = EarlyReflections::new(sr, custom_init);
        // 2 taps: L=10ms (480) / R=15ms (720) gain 1.0, and L=30ms (1440) / R=35ms (1680) gain 0.8
        assert!(cer.set_custom_taps(&[10.0, 15.0, 1.0, 30.0, 35.0, 0.8]));
        out_l.fill(0.0);
        out_r.fill(0.0);
        cer.process_planar([&imp, &imp], [&mut out_l, &mut out_r]);
        let peak_l = out_l[400..600]
            .iter()
            .map(|s| s.abs())
            .fold(0.0f32, f32::max);
        let peak_r = out_r[650..800]
            .iter()
            .map(|s| s.abs())
            .fold(0.0f32, f32::max);
        let quiet_before = out_l[0..400].iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(
            peak_l > 0.15 && peak_r > 0.15 && quiet_before < 1e-4,
            "custom tap table must hit exact L=10ms / R=15ms taps: peak_l={peak_l}, peak_r={peak_r}, before={quiet_before}"
        );
    }
}
