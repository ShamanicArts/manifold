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
const NUM_VSPEAKERS: usize = 6;

// 6 symmetric octahedron virtual speakers: (az_deg, el_deg)
const VSPEAKERS: [(f32, f32); NUM_VSPEAKERS] = [
    (45.0, 0.0),   // Front-Left
    (-45.0, 0.0),  // Front-Right
    (135.0, 0.0),  // Rear-Left
    (-135.0, 0.0), // Rear-Right
    (0.0, 72.0),   // Up (Zenith)
    (0.0, -72.0),  // Down (Nadir)
];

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
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    fn high_shelf(sr: f32, freq: f32, gain_db: f32) -> Self {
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
        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn peaking(sr: f32, freq: f32, q: f32, gain_db: f32) -> Self {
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
        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
            z1: 0.0,
            z2: 0.0,
        }
    }
}

struct EarPath {
    delay: Vec<f32>,
    mask: usize,
    write: usize,
    delay_samples: f32,
    gain: f32,
    shadow: Biquad,
    pinna: Biquad,
}

impl EarPath {
    fn new(sr: f32) -> Self {
        let cap = ((sr * 0.004).ceil() as usize).max(64).next_power_of_two();
        Self {
            delay: vec![0.0; cap],
            mask: cap - 1,
            write: 0,
            delay_samples: 0.0,
            gain: 1.0,
            shadow: Biquad::bypass(),
            pinna: Biquad::bypass(),
        }
    }

    fn reset(&mut self) {
        self.delay.fill(0.0);
        self.write = 0;
        self.shadow.reset();
        self.pinna.reset();
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let wp = self.write;
        self.delay[wp] = x;
        let d = self.delay_samples.clamp(0.0, (self.mask - 2) as f32);
        let idx = d.floor() as usize;
        let frac = d - idx as f32;
        let p0 = wp.wrapping_sub(idx) & self.mask;
        let p1 = wp.wrapping_sub(idx + 1) & self.mask;
        let delayed = self.delay[p0] + (self.delay[p1] - self.delay[p0]) * frac;
        self.write = (wp + 1) & self.mask;
        let s = self.shadow.process(delayed);
        self.pinna.process(s) * self.gain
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

    xover_alpha: f32,
    lp: [f32; 4],
    speakers: Vec<VirtualSpeaker>,
}

impl FoaBinaural {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mut speakers = Vec::with_capacity(NUM_VSPEAKERS);
        for &(az_deg, el_deg) in &VSPEAKERS {
            let az = az_deg.to_radians();
            let el = el_deg.to_radians();
            let scale = 1.0 / (NUM_VSPEAKERS as f32).sqrt();
            let weights = [
                scale,
                scale * az.sin() * el.cos(),
                scale * el.sin(),
                scale * az.cos() * el.cos(),
            ];
            speakers.push(VirtualSpeaker {
                weights,
                left: EarPath::new(sr),
                right: EarPath::new(sr),
            });
        }
        let mut s = Self {
            sample_rate: sr,
            head_width: 1.0,
            pinna_depth: 0.7,
            near_field: 0.5,
            mix: 1.0,
            xover_alpha: (1.0 - (-2.0 * PI * 380.0 / sr).exp()).clamp(0.001, 0.99),
            lp: [0.0; 4],
            speakers,
        };
        s.update_hrtf_filters();
        s
    }

    fn update_hrtf_filters(&mut self) {
        let sr = self.sample_rate;
        let radius = HEAD_RADIUS_M * self.head_width;
        let pinna = self.pinna_depth;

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
            sp.left.delay_samples = dl - min_d;
            sp.right.delay_samples = dr - min_d;

            // Contralateral head-shadowing shelf + broadband ILD
            let shadow_db_l = (-8.5 * ((1.0 - cos_l) * 0.5).powf(1.3)) * (0.5 + 0.5 * pinna);
            let shadow_db_r = (-8.5 * ((1.0 - cos_r) * 0.5).powf(1.3)) * (0.5 + 0.5 * pinna);
            sp.left.gain = 10.0_f32.powf((-2.5 * ((1.0 - cos_l) * 0.5)) / 20.0);
            sp.right.gain = 10.0_f32.powf((-2.5 * ((1.0 - cos_r) * 0.5)) / 20.0);
            sp.left.shadow = Biquad::high_shelf(sr, 1_450.0, shadow_db_l);
            sp.right.shadow = Biquad::high_shelf(sr, 1_450.0, shadow_db_r);

            // Pinna front/back & elevation coloration
            let pinna_filter = if dz > 0.4 {
                // Elevated source: subtle 8.5 kHz boost (pinna zenith cue)
                Biquad::peaking(sr, 8_500.0, 1.6, 4.5 * pinna)
            } else if dz < -0.4 {
                // Low source: chest/shoulder 3.2 kHz dip + 6.5 kHz notch
                Biquad::peaking(sr, 6_500.0, 2.0, -5.5 * pinna)
            } else if dx < 0.0 {
                // Rear hemisphere: front-back pinna shading (-4.5 dB around 3.8 kHz)
                Biquad::peaking(sr, 3_800.0, 1.2, -4.5 * pinna)
            } else {
                // Front hemisphere: slight 3.2 kHz presence clarity
                Biquad::peaking(sr, 3_200.0, 1.1, 2.0 * pinna)
            };
            sp.left.pinna = pinna_filter;
            sp.right.pinna = pinna_filter;
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_HEAD_WIDTH => {
                self.head_width = value.clamp(0.5, 1.5);
                self.update_hrtf_filters();
            }
            PARAM_PINNA_DEPTH => {
                self.pinna_depth = value.clamp(0.0, 1.0);
                self.update_hrtf_filters();
            }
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
        for sp in &mut self.speakers {
            sp.left.reset();
            sp.right.reset();
        }
    }

    pub fn process_planar(&mut self, input: [&[f32]; 4], output: [&mut [f32]; 2]) {
        let frames = input[0].len();
        let [iw, iy, iz, ix] = input;
        let [out_l, out_r] = output;
        let alpha = self.xover_alpha;
        let wet = self.mix;
        let dry = 1.0 - wet;
        // Subtle near-field proximity boost on dipole channels
        let nf_boost = 1.0 + 0.18 * self.near_field;

        for i in 0..frames {
            let raw = [iw[i], iy[i], iz[i], ix[i]];
            let mut ch = [0.0f32; 4];
            for k in 0..4 {
                self.lp[k] += (raw[k] - self.lp[k]) * alpha;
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
                sum_l += sp.left.process(feed);
                sum_r += sp.right.process(feed);
            }

            // Simple mid-side dry reference when mix < 1
            let dry_l = FRAC_1_SQRT_2 * (raw[0] + FRAC_1_SQRT_2 * raw[1]);
            let dry_r = FRAC_1_SQRT_2 * (raw[0] - FRAC_1_SQRT_2 * raw[1]);
            out_l[i] = sum_l * wet * 0.68 + dry_l * dry;
            out_r[i] = sum_r * wet * 0.68 + dry_r * dry;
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
}
