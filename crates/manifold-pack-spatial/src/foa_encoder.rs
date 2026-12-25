//! First-Order Ambisonics (ACN/SN3D) encoder with stereo spread, distance attenuation,
//! distance-coupled air absorption, and smooth Doppler propagation delay.
//!
//! Coordinate convention (AmbiX / ACN-SN3D):
//! - Azimuth `0°` = front (`+X`), `+90°` = left (`+Y`), `-90°` = right (`-Y`), `±180°` = rear (`-X`).
//! - Elevation `+90°` = up (`+Z`), `-90°` = down (`-Z`).
//! - Channel order: `[W, Y, Z, X]`:
//!   `W = 1`, `Y = sin(az) * cos(el)`, `Z = sin(el)`, `X = cos(az) * cos(el)`.

use std::f32::consts::PI;

const SPEED_OF_SOUND_MPS: f32 = 343.0;
const MAX_DOPPLER_SECONDS: f32 = 0.16; // ~55 meters
const MAX_DOPPLER_DISTANCE_M: f32 = 50.0;
pub const MAX_DISTANCE_M: f32 = 500.0;

pub const PARAM_AZIMUTH: u32 = 0;
pub const PARAM_ELEVATION: u32 = 1;
pub const PARAM_DISTANCE: u32 = 2;
pub const PARAM_SPREAD: u32 = 3;
pub const PARAM_ROLLOFF: u32 = 4;
pub const PARAM_AIR_ABSORPTION: u32 = 5;
pub const PARAM_DOPPLER: u32 = 6;
pub const PARAM_ORDER_WEIGHT: u32 = 7;

#[inline]
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1e-24 { 0.0 } else { x }
}

pub struct FoaEncoder {
    sample_rate: f32,
    azimuth_deg: f32,
    elevation_deg: f32,
    distance_m: f32,
    spread_deg: f32,
    rolloff: f32,
    air_absorption: f32,
    doppler: f32,
    order_weight: f32,

    // Smoothed states (per-sample one-pole)
    cur_az_rad: f32,
    cur_el_rad: f32,
    cur_spread_rad: f32,
    cur_dist_m: f32,
    cur_gain: f32,
    cur_order: f32,
    cur_delay_samples: f32,
    smooth_coeff: f32,
    doppler_coeff: f32,

    // Air absorption one-pole lowpass per stereo channel
    lp_l: f32,
    lp_r: f32,

    // Preallocated fractional Doppler delay ring per stereo channel
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    delay_mask: usize,
    write_pos: usize,

    idle_frames: usize,
    sleeping: bool,
}

impl FoaEncoder {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let min_len = ((sr * MAX_DOPPLER_SECONDS).ceil() as usize).max(256);
        let cap = min_len.next_power_of_two();
        let smooth_coeff = 1.0 - (-1.0 / (0.008 * sr)).exp();
        let doppler_coeff = 1.0 - (-1.0 / (0.025 * sr)).exp();
        Self {
            sample_rate: sr,
            azimuth_deg: 0.0,
            elevation_deg: 0.0,
            distance_m: 1.0,
            spread_deg: 0.0,
            rolloff: 1.0,
            air_absorption: 0.35,
            doppler: 0.0,
            order_weight: 1.0,
            cur_az_rad: 0.0,
            cur_el_rad: 0.0,
            cur_spread_rad: 0.0,
            cur_dist_m: 1.0,
            cur_gain: 1.0,
            cur_order: 1.0,
            cur_delay_samples: 0.0,
            smooth_coeff,
            doppler_coeff,
            lp_l: 0.0,
            lp_r: 0.0,
            delay_l: vec![0.0; cap],
            delay_r: vec![0.0; cap],
            delay_mask: cap - 1,
            write_pos: 0,
            idle_frames: cap,
            sleeping: true,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_AZIMUTH => self.azimuth_deg = value.clamp(-180.0, 180.0),
            PARAM_ELEVATION => self.elevation_deg = value.clamp(-90.0, 90.0),
            PARAM_DISTANCE => self.distance_m = value.clamp(0.25, MAX_DISTANCE_M),
            PARAM_SPREAD => self.spread_deg = value.clamp(0.0, 180.0),
            PARAM_ROLLOFF => self.rolloff = value.clamp(0.0, 2.0),
            PARAM_AIR_ABSORPTION => self.air_absorption = value.clamp(0.0, 1.0),
            PARAM_DOPPLER => self.doppler = value.clamp(0.0, 1.0),
            PARAM_ORDER_WEIGHT => self.order_weight = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_AZIMUTH => self.azimuth_deg,
            PARAM_ELEVATION => self.elevation_deg,
            PARAM_DISTANCE => self.distance_m,
            PARAM_SPREAD => self.spread_deg,
            PARAM_ROLLOFF => self.rolloff,
            PARAM_AIR_ABSORPTION => self.air_absorption,
            PARAM_DOPPLER => self.doppler,
            PARAM_ORDER_WEIGHT => self.order_weight,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.delay_l.fill(0.0);
        self.delay_r.fill(0.0);
        self.write_pos = 0;
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.cur_az_rad = self.azimuth_deg.to_radians();
        self.cur_el_rad = self.elevation_deg.to_radians();
        self.cur_spread_rad = self.spread_deg.to_radians();
        self.cur_dist_m = self.distance_m;
        self.cur_gain = self.distance_gain(self.distance_m);
        self.cur_order = self.order_weight;
        self.cur_delay_samples = self.target_delay_samples();
        self.idle_frames = self.delay_mask + 1;
        self.sleeping = true;
    }

    #[inline]
    fn distance_gain(&self, dist: f32) -> f32 {
        let extra = (dist - 1.0).max(0.0);
        1.0 / (1.0 + extra * self.rolloff)
    }

    #[inline]
    fn air_absorption_alpha(&self, dist: f32) -> Option<f32> {
        if self.air_absorption <= 1e-4 || dist <= 1.0 + 1e-4 {
            return None;
        }
        let near_frac =
            ((dist.min(MAX_DOPPLER_DISTANCE_M) - 1.0).max(0.0)) / (MAX_DOPPLER_DISTANCE_M - 1.0);
        let near_air = self.air_absorption * near_frac;
        let base_cutoff = (20_000.0 * (1.0 - near_air * 0.92)).clamp(900.0, 20_000.0);
        let cutoff = if dist > MAX_DOPPLER_DISTANCE_M {
            // Continue outer-field air absorption smoothly from 50 m to 500 m.
            let outer = ((dist - MAX_DOPPLER_DISTANCE_M)
                / (MAX_DISTANCE_M - MAX_DOPPLER_DISTANCE_M))
                .clamp(0.0, 1.0);
            let far_floor = 450.0_f32;
            let decay = (-2.0 * self.air_absorption * outer).exp();
            (far_floor + (base_cutoff - far_floor) * decay).clamp(far_floor, 20_000.0)
        } else {
            base_cutoff
        };
        if near_air <= 1e-4 && dist <= MAX_DOPPLER_DISTANCE_M {
            return None;
        }
        Some((1.0 - (-2.0 * PI * cutoff / self.sample_rate).exp()).clamp(0.02, 1.0))
    }

    #[inline]
    fn target_delay_samples(&self) -> f32 {
        if self.doppler <= 1e-4 {
            return 0.0;
        }
        // Keep Doppler delay cleanly bounded to the near-field ring buffer
        // (<= 50 m) so outer distance attenuation/air absorption up to 500 m
        // never overflows or double-delays the ring.
        let max_d = (self.delay_mask.saturating_sub(4)) as f32;
        let doppler_dist = self.distance_m.min(MAX_DOPPLER_DISTANCE_M);
        ((doppler_dist / SPEED_OF_SOUND_MPS) * self.sample_rate * self.doppler).clamp(0.0, max_d)
    }

    #[inline]
    fn read_cubic(buf: &[f32], mask: usize, write_pos: usize, delay: f32) -> f32 {
        let d = delay.max(1.0);
        let idx = d.floor() as usize;
        let frac = d - idx as f32;
        let p0 = (write_pos.wrapping_sub(idx.wrapping_sub(1))) & mask;
        let p1 = (write_pos.wrapping_sub(idx)) & mask;
        let p2 = (write_pos.wrapping_sub(idx + 1)) & mask;
        let p3 = (write_pos.wrapping_sub(idx + 2)) & mask;
        let y0 = buf[p0];
        let y1 = buf[p1];
        let y2 = buf[p2];
        let y3 = buf[p3];
        let c0 = y1;
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * frac + c2) * frac + c1) * frac + c0
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 4]) {
        let frames = input[0].len();
        let [in_l, in_r] = input;
        let [out_w, out_y, out_z, out_x] = output;

        // Idle silence fast-path once Doppler ring and air-absorption LPF have drained.
        let mut peak = 0.0f32;
        for i in 0..frames {
            peak = peak.max(in_l[i].abs()).max(in_r[i].abs());
        }
        let target_delay = self.target_delay_samples();
        let use_doppler = self.doppler > 1e-4 || self.cur_delay_samples > 0.5;
        let drain_limit = if use_doppler {
            (self.cur_delay_samples.max(target_delay).ceil() as usize) + 128
        } else {
            128
        };
        if peak < 1e-7 {
            if self.sleeping {
                out_w[..frames].fill(0.0);
                out_y[..frames].fill(0.0);
                out_z[..frames].fill(0.0);
                out_x[..frames].fill(0.0);
                return;
            }
            self.idle_frames = self.idle_frames.saturating_add(frames);
        } else {
            self.idle_frames = 0;
            self.sleeping = false;
        }

        let target_az = self.azimuth_deg.to_radians();
        let target_el = self.elevation_deg.to_radians();
        let target_spread = self.spread_deg.to_radians();
        let target_gain = self.distance_gain(self.distance_m);
        let mask = self.delay_mask;

        let mut az_diff0 = target_az - self.cur_az_rad;
        while az_diff0 > PI {
            az_diff0 -= 2.0 * PI;
        }
        while az_diff0 < -PI {
            az_diff0 += 2.0 * PI;
        }
        let settled = az_diff0.abs() < 1e-6
            && (target_el - self.cur_el_rad).abs() < 1e-6
            && (target_spread - self.cur_spread_rad).abs() < 1e-6
            && (self.distance_m - self.cur_dist_m).abs() < 1e-5
            && (target_gain - self.cur_gain).abs() < 1e-6
            && (self.order_weight - self.cur_order).abs() < 1e-6
            && (target_delay - self.cur_delay_samples).abs() < 1e-4;

        if settled {
            self.cur_az_rad = target_az;
            self.cur_el_rad = target_el;
            self.cur_spread_rad = target_spread;
            self.cur_dist_m = self.distance_m;
            self.cur_gain = target_gain;
            self.cur_order = self.order_weight;
            self.cur_delay_samples = target_delay;

            let air_alpha = self.air_absorption_alpha(self.cur_dist_m);
            let (sin_el, cos_el) = self.cur_el_rad.sin_cos();
            let ord = self.cur_order;
            let gain = self.cur_gain;

            if self.cur_spread_rad <= 1e-4 {
                let (sin_az, cos_az) = self.cur_az_rad.sin_cos();
                let wy = sin_az * cos_el * ord;
                let wz = sin_el * ord;
                let wx = cos_az * cos_el * ord;
                for i in 0..frames {
                    let wp = self.write_pos;
                    self.delay_l[wp] = in_l[i];
                    self.delay_r[wp] = in_r[i];
                    let (mut sl, mut sr) = if use_doppler {
                        (
                            Self::read_cubic(&self.delay_l, mask, wp, self.cur_delay_samples),
                            Self::read_cubic(&self.delay_r, mask, wp, self.cur_delay_samples),
                        )
                    } else {
                        (in_l[i], in_r[i])
                    };
                    self.write_pos = (wp + 1) & mask;
                    if let Some(alpha) = air_alpha {
                        self.lp_l = flush_denormal(self.lp_l + (sl - self.lp_l) * alpha);
                        self.lp_r = flush_denormal(self.lp_r + (sr - self.lp_r) * alpha);
                        sl = self.lp_l;
                        sr = self.lp_r;
                    } else {
                        self.lp_l = sl;
                        self.lp_r = sr;
                    }
                    let mono = 0.5 * (sl + sr) * gain;
                    out_w[i] = mono;
                    out_y[i] = mono * wy;
                    out_z[i] = mono * wz;
                    out_x[i] = mono * wx;
                }
            } else {
                let half = 0.5 * self.cur_spread_rad;
                let (sin_l, cos_l) = (self.cur_az_rad + half).sin_cos();
                let (sin_r, cos_r) = (self.cur_az_rad - half).sin_cos();
                let yl = sin_l * cos_el * ord;
                let yr = sin_r * cos_el * ord;
                let xl = cos_l * cos_el * ord;
                let xr = cos_r * cos_el * ord;
                let wz = sin_el * ord;
                for i in 0..frames {
                    let wp = self.write_pos;
                    self.delay_l[wp] = in_l[i];
                    self.delay_r[wp] = in_r[i];
                    let (mut sl, mut sr) = if use_doppler {
                        (
                            Self::read_cubic(&self.delay_l, mask, wp, self.cur_delay_samples),
                            Self::read_cubic(&self.delay_r, mask, wp, self.cur_delay_samples),
                        )
                    } else {
                        (in_l[i], in_r[i])
                    };
                    self.write_pos = (wp + 1) & mask;
                    if let Some(alpha) = air_alpha {
                        self.lp_l = flush_denormal(self.lp_l + (sl - self.lp_l) * alpha);
                        self.lp_r = flush_denormal(self.lp_r + (sr - self.lp_r) * alpha);
                        sl = self.lp_l;
                        sr = self.lp_r;
                    } else {
                        self.lp_l = sl;
                        self.lp_r = sr;
                    }
                    let l = 0.5 * sl * gain;
                    let r = 0.5 * sr * gain;
                    out_w[i] = l + r;
                    out_y[i] = l * yl + r * yr;
                    out_z[i] = (l + r) * wz;
                    out_x[i] = l * xl + r * xr;
                }
            }
        } else {
            for i in 0..frames {
                // Shortest-angle wrap for smooth 360-degree azimuth orbits.
                let mut az_diff = target_az - self.cur_az_rad;
                while az_diff > PI {
                    az_diff -= 2.0 * PI;
                }
                while az_diff < -PI {
                    az_diff += 2.0 * PI;
                }
                self.cur_az_rad += az_diff * self.smooth_coeff;
                if self.cur_az_rad > PI {
                    self.cur_az_rad -= 2.0 * PI;
                } else if self.cur_az_rad < -PI {
                    self.cur_az_rad += 2.0 * PI;
                }

                self.cur_el_rad += (target_el - self.cur_el_rad) * self.smooth_coeff;
                self.cur_spread_rad += (target_spread - self.cur_spread_rad) * self.smooth_coeff;
                self.cur_dist_m += (self.distance_m - self.cur_dist_m) * self.smooth_coeff;
                self.cur_gain += (target_gain - self.cur_gain) * self.smooth_coeff;
                self.cur_order += (self.order_weight - self.cur_order) * self.smooth_coeff;
                self.cur_delay_samples +=
                    (target_delay - self.cur_delay_samples) * self.doppler_coeff;

                let wp = self.write_pos;
                self.delay_l[wp] = in_l[i];
                self.delay_r[wp] = in_r[i];

                let (mut sl, mut sr) = if use_doppler {
                    (
                        Self::read_cubic(&self.delay_l, mask, wp, self.cur_delay_samples),
                        Self::read_cubic(&self.delay_r, mask, wp, self.cur_delay_samples),
                    )
                } else {
                    (in_l[i], in_r[i])
                };
                self.write_pos = (wp + 1) & mask;

                // Distance-coupled air absorption LPF (near + outer field up to 500 m)
                if let Some(alpha) = self.air_absorption_alpha(self.cur_dist_m) {
                    self.lp_l = flush_denormal(self.lp_l + (sl - self.lp_l) * alpha);
                    self.lp_r = flush_denormal(self.lp_r + (sr - self.lp_r) * alpha);
                    sl = self.lp_l;
                    sr = self.lp_r;
                } else {
                    self.lp_l = sl;
                    self.lp_r = sr;
                }

                sl *= self.cur_gain;
                sr *= self.cur_gain;

                let (sin_el, cos_el) = self.cur_el_rad.sin_cos();
                let ord = self.cur_order;

                if self.cur_spread_rad <= 1e-4 {
                    let mono = 0.5 * (sl + sr);
                    let (sin_az, cos_az) = self.cur_az_rad.sin_cos();
                    out_w[i] = mono;
                    out_y[i] = mono * sin_az * cos_el * ord;
                    out_z[i] = mono * sin_el * ord;
                    out_x[i] = mono * cos_az * cos_el * ord;
                } else {
                    let half = 0.5 * self.cur_spread_rad;
                    let (sin_l, cos_l) = (self.cur_az_rad + half).sin_cos();
                    let (sin_r, cos_r) = (self.cur_az_rad - half).sin_cos();
                    let l = 0.5 * sl;
                    let r = 0.5 * sr;
                    out_w[i] = l + r;
                    out_y[i] = (l * sin_l + r * sin_r) * cos_el * ord;
                    out_z[i] = (l + r) * sin_el * ord;
                    out_x[i] = (l * cos_l + r * cos_r) * cos_el * ord;
                }
            }
        }

        if self.idle_frames >= drain_limit {
            self.delay_l.fill(0.0);
            self.delay_r.fill(0.0);
            self.lp_l = 0.0;
            self.lp_r = 0.0;
            self.sleeping = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_cardinal_directions_in_acn_sn3d() {
        let mut enc = FoaEncoder::new(48_000.0);
        // +90° azimuth = Left (+Y), 0° elevation
        enc.set_parameter(PARAM_AZIMUTH, 90.0);
        enc.set_parameter(PARAM_ELEVATION, 0.0);
        enc.reset();
        let inp = [1.0f32; 64];
        let mut w = [0.0; 64];
        let mut y = [0.0; 64];
        let mut z = [0.0; 64];
        let mut x = [0.0; 64];
        enc.process_planar([&inp, &inp], [&mut w, &mut y, &mut z, &mut x]);
        assert!((w[63] - 1.0).abs() < 1e-4);
        assert!((y[63] - 1.0).abs() < 1e-4);
        assert!(z[63].abs() < 1e-4);
        assert!(x[63].abs() < 1e-4);

        // +90° elevation = Zenith (+Z)
        enc.set_parameter(PARAM_ELEVATION, 90.0);
        enc.reset();
        enc.process_planar([&inp, &inp], [&mut w, &mut y, &mut z, &mut x]);
        assert!((w[63] - 1.0).abs() < 1e-4);
        assert!((z[63] - 1.0).abs() < 1e-4);
        assert!(y[63].abs() < 1e-4);
        assert!(x[63].abs() < 1e-4);
    }
}
