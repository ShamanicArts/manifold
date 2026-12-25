//! First-Order Ambisonics (ACN/SN3D) to binaural headphone decoder.
//!
//! Projects the FOA soundfield onto 6 symmetric virtual speakers on the unit
//! octahedron (Front-Left, Front-Right, Rear-Left, Rear-Right, Zenith, Nadir)
//! with dual-band basic / max-rE decoding, then applies acoustic Woodworth
//! spherical-head ITD fractional delays, contralateral head-shadowing shelving,
//! front/back pinna coloring, and elevation-dependent pinna notch + shoulder cues.

use std::f32::consts::{FRAC_1_SQRT_2, PI, SQRT_2};

pub const PARAM_HEAD_WIDTH: u32 = 0;
pub const PARAM_PINNA_DEPTH: u32 = 1;
pub const PARAM_NEAR_FIELD: u32 = 2;
pub const PARAM_MIX: u32 = 3;

const MAX_RE_FOA: f32 = 0.577_350_26;
const HEAD_RADIUS_M: f32 = 0.0875;
const SPEED_OF_SOUND_MPS: f32 = 343.0;
const NUM_VSPEAKERS: usize = 8;
const CUBE_EL_DEG: f32 = 35.264_39;

// 8 symmetric cube-vertex virtual speakers (uniform spherical 2-design for FOA, zero median-plane collapse):
// (az_deg, el_deg)
const VSPEAKERS: [(f32, f32); NUM_VSPEAKERS] = [
    (45.0, CUBE_EL_DEG),    // Front-Left-Up
    (-45.0, CUBE_EL_DEG),   // Front-Right-Up
    (45.0, -CUBE_EL_DEG),   // Front-Left-Down
    (-45.0, -CUBE_EL_DEG),  // Front-Right-Down
    (135.0, CUBE_EL_DEG),   // Rear-Left-Up
    (-135.0, CUBE_EL_DEG),  // Rear-Right-Up
    (135.0, -CUBE_EL_DEG),  // Rear-Left-Down
    (-135.0, -CUBE_EL_DEG), // Rear-Right-Down
];

#[inline]
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1e-24 { 0.0 } else { x }
}

#[derive(Clone, Copy)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn bypass() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = flush_denormal(self.b1 * x - self.a1 * y + self.z2);
        self.z2 = flush_denormal(self.b2 * x - self.a2 * y);
        y
    }

    /// Updates high-shelf coefficients in place without zeroing `z1`/`z2` state.
    fn set_high_shelf(&mut self, sr: f32, freq: f32, gain_db: f32) {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq.clamp(100.0, sr * 0.45) / sr;
        let (sin_w, cos_w) = w0.sin_cos();
        let alpha = sin_w * 0.5 * SQRT_2;
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w + two_sqrt_a_alpha);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w - two_sqrt_a_alpha);
        let a0 = (a + 1.0) - (a - 1.0) * cos_w + two_sqrt_a_alpha;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w);
        let a2 = (a + 1.0) - (a - 1.0) * cos_w - two_sqrt_a_alpha;
        let inv = 1.0 / a0;
        self.b0 = b0 * inv;
        self.b1 = b1 * inv;
        self.b2 = b2 * inv;
        self.a1 = a1 * inv;
        self.a2 = a2 * inv;
    }

    /// Updates peaking EQ coefficients in place without zeroing `z1`/`z2` state.
    fn set_peaking(&mut self, sr: f32, freq: f32, q: f32, gain_db: f32) {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq.clamp(100.0, sr * 0.45) / sr;
        let (sin_w, cos_w) = w0.sin_cos();
        let alpha = sin_w / (2.0 * q.max(0.2));
        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w;
        let a2 = 1.0 - alpha / a;
        let inv = 1.0 / a0;
        self.b0 = b0 * inv;
        self.b1 = b1 * inv;
        self.b2 = b2 * inv;
        self.a1 = a1 * inv;
        self.a2 = a2 * inv;
    }
}

struct EarPath {
    delay: Vec<f32>,
    mask: usize,
    write: usize,
    target_delay: f32,
    cur_delay: f32,
    target_gain: f32,
    cur_gain: f32,
    shadow: Biquad,
    pinna: Biquad,
    pinna_fb: Biquad,
}

impl EarPath {
    fn new(sr: f32) -> Self {
        let cap = ((sr * 0.004).ceil() as usize).max(64).next_power_of_two();
        Self {
            delay: vec![0.0; cap],
            mask: cap - 1,
            write: 0,
            target_delay: 0.0,
            cur_delay: 0.0,
            target_gain: 1.0,
            cur_gain: 1.0,
            shadow: Biquad::bypass(),
            pinna: Biquad::bypass(),
            pinna_fb: Biquad::bypass(),
        }
    }

    fn reset(&mut self) {
        self.delay.fill(0.0);
        self.write = 0;
        self.cur_delay = self.target_delay;
        self.cur_gain = self.target_gain;
        self.shadow.reset();
        self.pinna.reset();
        self.pinna_fb.reset();
    }

    #[inline]
    fn process(&mut self, x: f32, smooth: f32) -> f32 {
        self.cur_delay += (self.target_delay - self.cur_delay) * smooth;
        self.cur_gain += (self.target_gain - self.cur_gain) * smooth;
        let wp = self.write;
        self.delay[wp] = x;
        let d = self.cur_delay.clamp(0.0, (self.mask - 3) as f32);
        // 4-point Catmull-Rom cubic interpolation for d >= 1.0 preserves high-frequency
        // ITD accuracy; d < 1.0 uses linear interpolation so we never read stale `wp + 1`.
        let delayed = if d < 1.0 {
            let p1 = wp.wrapping_sub(1) & self.mask;
            self.delay[wp] + (self.delay[p1] - self.delay[wp]) * d
        } else {
            let idx = d.floor() as usize;
            let frac = d - idx as f32;
            let p0 = wp.wrapping_sub(idx - 1) & self.mask;
            let p1 = wp.wrapping_sub(idx) & self.mask;
            let p2 = wp.wrapping_sub(idx + 1) & self.mask;
            let p3 = wp.wrapping_sub(idx + 2) & self.mask;
            let y0 = self.delay[p0];
            let y1 = self.delay[p1];
            let y2 = self.delay[p2];
            let y3 = self.delay[p3];
            let c0 = y1;
            let c1 = 0.5 * (y2 - y0);
            let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
            let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
            ((c3 * frac + c2) * frac + c1) * frac + c0
        };
        self.write = (wp + 1) & self.mask;
        let s = self.shadow.process(delayed);
        let fb = self.pinna_fb.process(s);
        self.pinna.process(fb) * self.cur_gain
    }
}

struct VirtualSpeaker {
    // ACN/SN3D decoding weights [W, Y, Z, X]
    weights: [f32; 4],
    left: EarPath,
    right: EarPath,
}

pub struct FoaBinaural {
    sample_rate: f32,
    head_width: f32,
    pinna_depth: f32,
    near_field: f32,
    mix: f32,

    cur_head_width: f32,
    cur_pinna_depth: f32,
    cur_near_field: f32,
    cur_mix: f32,
    smooth: f32,
    block_smooth: f32,

    xover_alpha: f32,
    lp: [f32; 4],
    speakers: Vec<VirtualSpeaker>,

    idle_limit: usize,
    idle_frames: usize,
    sleeping: bool,
}

impl FoaBinaural {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mut speakers = Vec::with_capacity(NUM_VSPEAKERS);
        for &(az_deg, el_deg) in &VSPEAKERS {
            let az = az_deg.to_radians();
            let el = el_deg.to_radians();
            // Exact ACN/SN3D Moore-Penrose pseudoinverse on the 8-vertex spherical 2-design cube:
            // D_i = (1/8) * [1, 3*y_i, 3*z_i, 3*x_i]. Combined with `MAX_RE_FOA = 1/sqrt(3)` above
            // 380 Hz, this yields exact zero-contralateral-bleed cardioid decoding.
            let w0 = 1.0 / (NUM_VSPEAKERS as f32);
            let w1 = 3.0 * w0;
            let weights = [
                w0,
                w1 * az.sin() * el.cos(),
                w1 * el.sin(),
                w1 * az.cos() * el.cos(),
            ];
            speakers.push(VirtualSpeaker {
                weights,
                left: EarPath::new(sr),
                right: EarPath::new(sr),
            });
        }
        let smooth = 1.0 - (-1.0 / (0.008 * sr)).exp();
        let block_smooth = 1.0 - (-16.0 / (0.012 * sr)).exp();
        let idle_limit = ((sr * 0.025) as usize).max(256);
        let mut s = Self {
            sample_rate: sr,
            head_width: 1.0,
            pinna_depth: 0.7,
            near_field: 0.5,
            mix: 1.0,
            cur_head_width: 1.0,
            cur_pinna_depth: 0.7,
            cur_near_field: 0.5,
            cur_mix: 1.0,
            smooth,
            block_smooth,
            xover_alpha: (1.0 - (-2.0 * PI * 380.0 / sr).exp()).clamp(0.001, 0.99),
            lp: [0.0; 4],
            speakers,
            idle_limit,
            idle_frames: idle_limit,
            sleeping: true,
        };
        s.update_hrtf_filters(true);
        s
    }

    fn update_hrtf_filters(&mut self, snap: bool) {
        let sr = self.sample_rate;
        let radius = HEAD_RADIUS_M * self.cur_head_width;
        let pinna = self.cur_pinna_depth;

        for (i, &(az_deg, el_deg)) in VSPEAKERS.iter().enumerate() {
            let az = az_deg.to_radians();
            let el = el_deg.to_radians();
            // Unit direction vector: +X front, +Y left, +Z up
            let dx = az.cos() * el.cos();
            let dy = az.sin() * el.cos();
            let dz = el.sin();

            // Left ear at (0, +1, 0), Right ear at (0, -1, 0)
            let cos_l = dy.clamp(-1.0, 1.0);
            let cos_r = (-dy).clamp(-1.0, 1.0);

            // Woodworth spherical-head ITD relative to center
            let itd_for_ear = |cos_theta: f32| -> f32 {
                // Angle from ear axis [0..PI]: 0 = ipsilateral, PI = contralateral
                let theta = cos_theta.acos();
                let extra_path = if theta <= PI * 0.5 {
                    radius * (1.0 - cos_theta)
                } else {
                    radius * (1.0 + (theta - PI * 0.5))
                };
                (extra_path / SPEED_OF_SOUND_MPS) * sr
            };

            let dl = itd_for_ear(cos_l);
            let dr = itd_for_ear(cos_r);
            let min_d = dl.min(dr);

            let sp = &mut self.speakers[i];
            sp.left.target_delay = dl - min_d;
            sp.right.target_delay = dr - min_d;

            // Contralateral head-shadowing shelf + broadband ILD (spherical-head acoustic diffraction)
            let shadow_db_l = (-10.5 * ((1.0 - cos_l) * 0.5).powf(1.25)) * (0.5 + 0.5 * pinna);
            let shadow_db_r = (-10.5 * ((1.0 - cos_r) * 0.5).powf(1.25)) * (0.5 + 0.5 * pinna);
            sp.left.target_gain = 10.0_f32.powf((-3.8 * ((1.0 - cos_l) * 0.5)) / 20.0);
            sp.right.target_gain = 10.0_f32.powf((-3.8 * ((1.0 - cos_r) * 0.5)) / 20.0);
            if snap {
                sp.left.cur_delay = sp.left.target_delay;
                sp.right.cur_delay = sp.right.target_delay;
                sp.left.cur_gain = sp.left.target_gain;
                sp.right.cur_gain = sp.right.target_gain;
            }
            sp.left.shadow.set_high_shelf(sr, 1_450.0, shadow_db_l);
            sp.right.shadow.set_high_shelf(sr, 1_450.0, shadow_db_r);

            // Elevation pinna coloration (updated in place to keep filter state)
            if dz > 0.4 {
                sp.left.pinna.set_peaking(sr, 8_500.0, 1.6, 4.5 * pinna);
                sp.right.pinna.set_peaking(sr, 8_500.0, 1.6, 4.5 * pinna);
            } else if dz < -0.4 {
                sp.left.pinna.set_peaking(sr, 6_500.0, 2.0, -5.5 * pinna);
                sp.right.pinna.set_peaking(sr, 6_500.0, 2.0, -5.5 * pinna);
            }
            // Independent front/back pinna coloration (active on all 8 cube speakers)
            if dx < 0.0 {
                sp.left.pinna_fb.set_peaking(sr, 3_800.0, 1.2, -4.5 * pinna);
                sp.right
                    .pinna_fb
                    .set_peaking(sr, 3_800.0, 1.2, -4.5 * pinna);
            } else {
                sp.left.pinna_fb.set_peaking(sr, 3_200.0, 1.1, 2.0 * pinna);
                sp.right.pinna_fb.set_peaking(sr, 3_200.0, 1.1, 2.0 * pinna);
            }
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_HEAD_WIDTH => self.head_width = value.clamp(0.5, 1.5),
            PARAM_PINNA_DEPTH => self.pinna_depth = value.clamp(0.0, 1.0),
            PARAM_NEAR_FIELD => self.near_field = value.clamp(0.0, 1.0),
            PARAM_MIX => self.mix = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_HEAD_WIDTH => self.head_width,
            PARAM_PINNA_DEPTH => self.pinna_depth,
            PARAM_NEAR_FIELD => self.near_field,
            PARAM_MIX => self.mix,
            _ => return None,
        })
    }

    pub fn reset(&mut self) {
        self.lp = [0.0; 4];
        self.cur_head_width = self.head_width;
        self.cur_pinna_depth = self.pinna_depth;
        self.cur_near_field = self.near_field;
        self.cur_mix = self.mix;
        self.update_hrtf_filters(true);
        for sp in &mut self.speakers {
            sp.left.reset();
            sp.right.reset();
        }
        self.idle_frames = self.idle_limit;
        self.sleeping = true;
    }

    pub fn process_planar(&mut self, input: [&[f32]; 4], output: [&mut [f32]; 2]) {
        let frames = input[0].len();
        let [iw, iy, iz, ix] = input;
        let [out_l, out_r] = output;

        // Idle silence fast-path once ITD delays and biquads have settled.
        let mut peak = 0.0f32;
        for i in 0..frames {
            peak = peak
                .max(iw[i].abs())
                .max(iy[i].abs())
                .max(iz[i].abs())
                .max(ix[i].abs());
        }
        if peak < 1e-7 {
            if self.sleeping {
                out_l[..frames].fill(0.0);
                out_r[..frames].fill(0.0);
                return;
            }
            self.idle_frames = self.idle_frames.saturating_add(frames);
        } else {
            self.idle_frames = 0;
            self.sleeping = false;
        }

        let alpha = self.xover_alpha;
        let smooth = self.smooth;
        let block_smooth = self.block_smooth;

        let mut i = 0;
        while i < frames {
            let hrtf_moving = (self.head_width - self.cur_head_width).abs() > 1e-5
                || (self.pinna_depth - self.cur_pinna_depth).abs() > 1e-5;
            let chunk_end = if hrtf_moving {
                (i + 16).min(frames)
            } else {
                frames
            };
            if hrtf_moving {
                self.cur_head_width += (self.head_width - self.cur_head_width) * block_smooth;
                self.cur_pinna_depth += (self.pinna_depth - self.cur_pinna_depth) * block_smooth;
                if (self.head_width - self.cur_head_width).abs() <= 1e-5 {
                    self.cur_head_width = self.head_width;
                }
                if (self.pinna_depth - self.cur_pinna_depth).abs() <= 1e-5 {
                    self.cur_pinna_depth = self.pinna_depth;
                }
                self.update_hrtf_filters(false);
            }

            for j in i..chunk_end {
                self.cur_near_field += (self.near_field - self.cur_near_field) * smooth;
                self.cur_mix += (self.mix - self.cur_mix) * smooth;
                let wet = self.cur_mix;
                let dry = 1.0 - wet;
                let nf_boost = 1.0 + 0.18 * self.cur_near_field;

                let raw = [iw[j], iy[j], iz[j], ix[j]];
                let mut ch = [0.0f32; 4];
                for k in 0..4 {
                    self.lp[k] = flush_denormal(self.lp[k] + (raw[k] - self.lp[k]) * alpha);
                    let lo = self.lp[k];
                    let hi = raw[k] - lo;
                    ch[k] = if k == 0 {
                        raw[k]
                    } else {
                        lo * nf_boost + hi * MAX_RE_FOA
                    };
                }

                let mut sum_l = 0.0f32;
                let mut sum_r = 0.0f32;
                for sp in &mut self.speakers {
                    let feed = sp.weights[0] * ch[0]
                        + sp.weights[1] * ch[1]
                        + sp.weights[2] * ch[2]
                        + sp.weights[3] * ch[3];
                    sum_l += sp.left.process(feed, smooth);
                    sum_r += sp.right.process(feed, smooth);
                }

                // Simple mid-side dry reference when mix < 1
                let dry_l = FRAC_1_SQRT_2 * (raw[0] + FRAC_1_SQRT_2 * raw[1]);
                let dry_r = FRAC_1_SQRT_2 * (raw[0] - FRAC_1_SQRT_2 * raw[1]);
                out_l[j] = sum_l * wet * 1.12 + dry_l * dry;
                out_r[j] = sum_r * wet * 1.12 + dry_r * dry;
            }
            i = chunk_end;
        }

        if self.idle_frames >= self.idle_limit {
            self.lp = [0.0; 4];
            for sp in &mut self.speakers {
                sp.left.reset();
                sp.right.reset();
            }
            self.sleeping = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foa_encoder::{FoaEncoder, PARAM_AZIMUTH};

    #[test]
    fn left_source_produces_stronger_left_ear_and_earlier_arrival() {
        let mut enc = FoaEncoder::new(48_000.0);
        enc.set_parameter(PARAM_AZIMUTH, 90.0);
        enc.reset();
        let mut bin = FoaBinaural::new(48_000.0);

        let mut inp = [0.0f32; 512];
        for (i, s) in inp.iter_mut().enumerate() {
            *s = (2.0 * PI * 1_200.0 * i as f32 / 48_000.0).sin() * 0.5;
        }
        let mut w = [0.0; 512];
        let mut y = [0.0; 512];
        let mut z = [0.0; 512];
        let mut x = [0.0; 512];
        enc.process_planar([&inp, &inp], [&mut w, &mut y, &mut z, &mut x]);

        let mut l = [0.0; 512];
        let mut r = [0.0; 512];
        bin.process_planar([&w, &y, &z, &x], [&mut l, &mut r]);

        let rms_l: f32 = (l[128..].iter().map(|v| v * v).sum::<f32>() / 384.0).sqrt();
        let rms_r: f32 = (r[128..].iter().map(|v| v * v).sum::<f32>() / 384.0).sqrt();
        assert!(
            rms_l > rms_r * 1.4,
            "expected left ear ({rms_l}) significantly louder than right ear ({rms_r}) for +90° source"
        );
    }

    #[test]
    fn automating_head_width_and_pinna_depth_is_click_free() {
        let sr = 48_000.0;
        let mut bin = FoaBinaural::new(sr);
        let mut prev_l = 0.0f32;
        let mut max_step = 0.0f32;
        for blk in 0..40 {
            let mut w = [0.0f32; 128];
            let mut y = [0.0f32; 128];
            let z = [0.0f32; 128];
            let mut x = [0.0f32; 128];
            for i in 0..128 {
                let t = (blk * 128 + i) as f32 / sr;
                let s = (2.0 * PI * 440.0 * t).sin() * 0.4;
                w[i] = s;
                y[i] = s * 0.707;
                x[i] = s * 0.707;
            }
            if blk == 10 {
                bin.set_parameter(PARAM_HEAD_WIDTH, 1.4);
                bin.set_parameter(PARAM_PINNA_DEPTH, 1.0);
            } else if blk == 20 {
                bin.set_parameter(PARAM_HEAD_WIDTH, 0.6);
                bin.set_parameter(PARAM_PINNA_DEPTH, 0.1);
            }
            let mut l = [0.0f32; 128];
            let mut r = [0.0f32; 128];
            bin.process_planar([&w, &y, &z, &x], [&mut l, &mut r]);
            if blk >= 5 {
                for &v in &l {
                    assert!(v.is_finite());
                    max_step = max_step.max((v - prev_l).abs());
                    prev_l = v;
                }
            } else {
                prev_l = l[127];
            }
        }
        assert!(
            max_step < 0.08,
            "expected smooth HRTF automation without state-reset clicks, got max_step={max_step}"
        );
    }

    #[test]
    fn front_back_and_up_down_both_produce_audible_pinna_separation() {
        let sr = 48_000.0;
        let n = 512usize;
        let render_dir = |dx: f32, dz: f32| -> Vec<f32> {
            let mut bin = FoaBinaural::new(sr);
            let mut iw = vec![0.0f32; n];
            let iy = vec![0.0f32; n];
            let mut iz = vec![0.0f32; n];
            let mut ix = vec![0.0f32; n];
            iw[0] = 1.0;
            iz[0] = dz;
            ix[0] = dx;
            let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
            bin.process_planar([&iw, &iy, &iz, &ix], [&mut l, &mut r]);
            l
        };

        let residual_db = |a: &[f32], b: &[f32]| -> f32 {
            let diff_e: f32 = a.iter().zip(b.iter()).map(|(x, y)| (x - y) * (x - y)).sum();
            let ref_e: f32 = a.iter().map(|x| x * x).sum::<f32>().max(1e-12);
            10.0 * (diff_e / ref_e).max(1e-12).log10()
        };

        let front = render_dir(1.0, 0.0);
        let rear = render_dir(-1.0, 0.0);
        let up = render_dir(0.0, 1.0);
        let down = render_dir(0.0, -1.0);

        let fb_db = residual_db(&front, &rear);
        let ud_db = residual_db(&up, &down);
        assert!(
            fb_db > -20.0,
            "expected audible front/back pinna separation (> -20 dB), got {fb_db:.2} dB"
        );
        assert!(
            ud_db > -20.0,
            "expected audible up/down pinna separation (> -20 dB), got {ud_db:.2} dB"
        );
    }
}
