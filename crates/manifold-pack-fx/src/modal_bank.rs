//! 16-mode coupled physical-modeling resonator bank (`ModalBank`).
//!
//! Feed ANY audio exciter (2 ms noise burst, drum loop, pluck, bowed saw, mic)
//! into 16 unconditionally-stable coupled-form resonant modes:
//! - 6 built-in physical geometries (`String`, `Bar`, `Bell`, `Membrane`, `Plate`,
//!   `Tube`) PLUS `6: Custom` populated via `manifold-node-v1` `receive_resource`
//!   (`resource::MODAL_TABLE`, packed `[freq_ratio, decay_mult, amp, ...]`).
//! - Continuous `structure` (`-1..1`) inharmonicity/stiffness morph.
//! - Physical strike/pluck `position` (`0..1`): models real nodal cancellations
//!   `sin(pi * (m + 1) * position)` (e.g. `position = 0.5` cancels even harmonics).
//! - Exact analytical per-mode RT60 decay (`dampingSec` + `brightness` tilt) and
//!   per-mode stereo spread.
//! - Zero heap allocations in `process`.

use std::f32::consts::PI;

use crate::tail::DcBlocker;

pub const PARAM_COUNT: usize = 8;
pub const NUM_MODES: usize = 16;
pub const BUILTIN_GEOMETRIES: usize = 6;
pub const CUSTOM_GEOMETRY_INDEX: usize = 6;
pub const NUM_GEOMETRIES: usize = 7;

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    0.0,   // 0: geometry (0=String, 1=Bar, 2=Bell, 3=Membrane, 4=Plate, 5=Tube, 6=Custom)
    220.0, // 1: freqHz (25..4000)
    0.0,   // 2: structure (-1..1 inharmonicity/stiffness morph)
    0.65,  // 3: brightness (0..1 HF mode amplitude & decay tilt)
    2.0,   // 4: dampingSec (0.05..15.0 fundamental RT60)
    0.22,  // 5: position (0..1 strike/pluck position along body)
    0.7,   // 6: stereoSpread (0..1)
    1.0,   // 7: mix (0..1)
];

#[derive(Clone, Copy)]
struct ModeTable {
    ratios: [f32; NUM_MODES],
    decays: [f32; NUM_MODES],
    amps: [f32; NUM_MODES],
    count: usize,
}

const GEOMETRIES: [ModeTable; BUILTIN_GEOMETRIES] = [
    // 0: String — harmonic overtones with subtle physical dispersion
    ModeTable {
        ratios: [
            1.0, 2.001, 3.004, 4.009, 5.018, 6.029, 7.044, 8.062, 9.084, 10.11, 11.14, 12.18,
            13.22, 14.27, 15.33, 16.39,
        ],
        decays: [
            1.0, 0.88, 0.76, 0.65, 0.56, 0.48, 0.41, 0.35, 0.30, 0.25, 0.21, 0.18, 0.15, 0.13,
            0.11, 0.09,
        ],
        amps: [
            1.0, 0.85, 0.72, 0.62, 0.53, 0.46, 0.40, 0.35, 0.30, 0.26, 0.23, 0.20, 0.17, 0.15,
            0.13, 0.11,
        ],
        count: NUM_MODES,
    },
    // 1: Bar / Marimba — free-free Euler-Bernoulli wooden bar ratios (1, 2.76, 5.40, 8.93...)
    ModeTable {
        ratios: [
            1.0, 2.756, 5.404, 8.933, 13.34, 18.64, 24.81, 31.87, 3.98, 6.82, 10.45, 15.10, 20.6,
            27.1, 34.4, 42.5,
        ],
        decays: [
            1.0, 0.62, 0.38, 0.24, 0.16, 0.11, 0.08, 0.06, 0.45, 0.28, 0.18, 0.12, 0.08, 0.06,
            0.05, 0.04,
        ],
        amps: [
            1.0, 0.68, 0.42, 0.26, 0.17, 0.12, 0.08, 0.06, 0.22, 0.14, 0.10, 0.07, 0.05, 0.04,
            0.03, 0.02,
        ],
        count: NUM_MODES,
    },
    // 2: Bell — bronze church/tubular bell partial series (hum, prime, minor 3rd, 5th, nominal...)
    ModeTable {
        ratios: [
            0.5, 1.0, 1.183, 1.506, 2.0, 2.514, 2.662, 3.011, 3.58, 4.166, 4.78, 5.43, 6.18, 6.95,
            7.82, 8.74,
        ],
        decays: [
            1.25, 1.0, 0.85, 0.72, 0.68, 0.52, 0.48, 0.44, 0.36, 0.30, 0.25, 0.21, 0.18, 0.15,
            0.13, 0.11,
        ],
        amps: [
            0.75, 1.0, 0.82, 0.65, 0.90, 0.58, 0.48, 0.52, 0.38, 0.34, 0.28, 0.24, 0.20, 0.17,
            0.14, 0.12,
        ],
        count: NUM_MODES,
    },
    // 3: Membrane / Drum — circular drumhead Bessel J_mn zeros
    ModeTable {
        ratios: [
            1.0, 1.593, 2.136, 2.295, 2.653, 2.917, 3.155, 3.50, 3.60, 3.89, 4.06, 4.38, 4.60,
            4.90, 5.13, 5.45,
        ],
        decays: [
            1.0, 0.72, 0.58, 0.52, 0.44, 0.38, 0.33, 0.28, 0.25, 0.22, 0.19, 0.17, 0.15, 0.13,
            0.11, 0.10,
        ],
        amps: [
            1.0, 0.82, 0.68, 0.62, 0.54, 0.46, 0.40, 0.34, 0.30, 0.26, 0.23, 0.20, 0.17, 0.15,
            0.13, 0.11,
        ],
        count: NUM_MODES,
    },
    // 4: Plate — metallic sheet Chladni mode cluster
    ModeTable {
        ratios: [
            1.0, 1.47, 2.09, 2.56, 3.145, 3.79, 4.33, 5.08, 5.71, 6.49, 7.28, 8.15, 9.04, 10.12,
            11.31, 12.64,
        ],
        decays: [
            1.0, 0.92, 0.84, 0.76, 0.68, 0.61, 0.55, 0.49, 0.44, 0.39, 0.35, 0.31, 0.28, 0.25,
            0.22, 0.19,
        ],
        amps: [
            0.90, 0.86, 0.80, 0.74, 0.68, 0.62, 0.56, 0.50, 0.45, 0.40, 0.36, 0.32, 0.28, 0.25,
            0.22, 0.19,
        ],
        count: NUM_MODES,
    },
    // 5: Tube — stopped cylindrical pipe (odd harmonics emphasized)
    ModeTable {
        ratios: [
            1.0, 3.0, 5.0, 7.0, 9.0, 11.0, 13.0, 15.0, 2.0, 4.0, 6.0, 8.0, 10.0, 12.0, 14.0, 16.0,
        ],
        decays: [
            1.0, 0.85, 0.72, 0.60, 0.50, 0.42, 0.35, 0.29, 0.45, 0.36, 0.28, 0.22, 0.18, 0.14,
            0.11, 0.09,
        ],
        amps: [
            1.0, 0.82, 0.68, 0.56, 0.45, 0.36, 0.29, 0.23, 0.18, 0.14, 0.11, 0.09, 0.07, 0.05,
            0.04, 0.03,
        ],
        count: NUM_MODES,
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
        0 => value.round().clamp(0.0, (NUM_GEOMETRIES - 1) as f32),
        1 => value.clamp(25.0, 4000.0),
        2 => value.clamp(-1.0, 1.0),
        3 | 5 | 6 | 7 => value.clamp(0.0, 1.0),
        4 => value.clamp(0.05, 15.0),
        _ => return false,
    };
    true
}

pub struct ModalBank {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    freq_hz: f32,
    structure: f32,
    brightness: f32,
    damping_sec: f32,
    position: f32,
    stereo_spread: f32,
    mix: f32,
    smooth: f32,
    custom_table: ModeTable,
    // Coupled-form complex resonator states in f64 (zero-alloc fixed arrays; avoids f32 pole-radius
    // quantization and unit-circle drift on long decays at high sample rates).
    re: [f64; NUM_MODES],
    im: [f64; NUM_MODES],
    // Precomputed per-block/per-update mode coefficients
    cos_w: [f64; NUM_MODES],
    sin_w: [f64; NUM_MODES],
    radius: [f64; NUM_MODES],
    gain_l: [f32; NUM_MODES],
    gain_r: [f32; NUM_MODES],
    active_modes: usize,
    cached_key: [f32; 7],
    exc_dc: DcBlocker,
}

impl ModalBank {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let smooth = (1.0 - (-1.0 / (0.012 * sr)).exp()).clamp(1e-5, 1.0);
        let mut target = DEFAULTS;
        for (i, &v) in initial.iter().enumerate() {
            let _ = set_value(&mut target, i as u32, v);
        }
        let mut bank = Self {
            sample_rate: sr,
            target,
            freq_hz: target[1],
            structure: target[2],
            brightness: target[3],
            damping_sec: target[4],
            position: target[5],
            stereo_spread: target[6],
            mix: target[7],
            smooth,
            custom_table: GEOMETRIES[0],
            re: [0.0; NUM_MODES],
            im: [0.0; NUM_MODES],
            cos_w: [1.0; NUM_MODES],
            sin_w: [0.0; NUM_MODES],
            radius: [0.0; NUM_MODES],
            gain_l: [0.0; NUM_MODES],
            gain_r: [0.0; NUM_MODES],
            active_modes: NUM_MODES,
            cached_key: [f32::NAN; 7],
            exc_dc: DcBlocker::new(sr, 15.0),
        };
        bank.recompute_modes();
        bank
    }

    /// Installs custom physical modes (`[ratio, decay_mult, amp, ...]`, 1..=16 modes)
    /// into geometry slot `6` (`Custom`) without allocation.
    pub fn set_custom_modes(&mut self, packed: &[f32]) -> bool {
        if packed.len() < 3 || !packed.len().is_multiple_of(3) {
            return false;
        }
        let count = (packed.len() / 3).min(NUM_MODES);
        if count == 0 || packed.iter().any(|v| !v.is_finite()) {
            return false;
        }
        let mut table = ModeTable {
            ratios: [1.0; NUM_MODES],
            decays: [0.5; NUM_MODES],
            amps: [0.0; NUM_MODES],
            count,
        };
        for m in 0..count {
            table.ratios[m] = packed[m * 3].clamp(0.1, 32.0);
            table.decays[m] = packed[m * 3 + 1].clamp(0.02, 4.0);
            table.amps[m] = packed[m * 3 + 2].clamp(0.0, 2.0);
        }
        self.custom_table = table;
        self.cached_key[0] = f32::NAN; // Force mode refresh on next block
        true
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.re = [0.0; NUM_MODES];
        self.im = [0.0; NUM_MODES];
        self.freq_hz = self.target[1];
        self.structure = self.target[2];
        self.brightness = self.target[3];
        self.damping_sec = self.target[4];
        self.position = self.target[5];
        self.stereo_spread = self.target[6];
        self.mix = self.target[7];
        self.cached_key[0] = f32::NAN;
        self.exc_dc.reset();
        self.recompute_modes();
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        self.freq_hz = previous.freq_hz;
        self.structure = previous.structure;
        self.brightness = previous.brightness;
        self.damping_sec = previous.damping_sec;
        self.position = previous.position;
        self.stereo_spread = previous.stereo_spread;
        self.mix = previous.mix;
        self.exc_dc = previous.exc_dc;
        self.re = previous.re;
        self.im = previous.im;
        self.custom_table = previous.custom_table;
        self.cached_key[0] = f32::NAN;
        true
    }

    pub fn is_bypassed(&self) -> bool {
        self.mix <= 1e-5 && self.target[7] <= 1e-5
    }

    fn recompute_modes(&mut self) {
        let geom_idx = (self.target[0].round() as usize).min(NUM_GEOMETRIES - 1);
        let key = [
            geom_idx as f32,
            self.freq_hz,
            self.structure,
            self.brightness,
            self.damping_sec,
            self.position,
            self.stereo_spread,
        ];
        if key
            .iter()
            .zip(&self.cached_key)
            .all(|(a, b)| (*a - *b).abs() < 1e-4)
        {
            return;
        }
        self.cached_key = key;

        let table = if geom_idx >= BUILTIN_GEOMETRIES {
            &self.custom_table
        } else {
            &GEOMETRIES[geom_idx]
        };
        self.active_modes = table.count.clamp(1, NUM_MODES);

        let sr = f64::from(self.sample_rate);
        let max_f = self.sample_rate * 0.45;
        let stiffness_exp = 1.0 + 0.35 * self.structure;
        let pos = self.position.clamp(0.02, 0.98);
        let bright = self.brightness;
        let spread = self.stereo_spread;

        for m in 0..self.active_modes {
            let base_r = table.ratios[m];
            // Morph harmonic ratio smoothly with `structure` while pinning fundamental ratio = 1.0
            let r = if (base_r - 1.0).abs() < 1e-4 {
                1.0
            } else {
                base_r.powf(stiffness_exp)
            };
            let fm = self.freq_hz * r;
            if fm >= max_f || fm < 15.0 {
                // Gently damp out modes that move above Nyquist rather than hard-zeroing
                // their state in a single sample (prevents sweep clicks).
                self.radius[m] = 0.0;
                self.gain_l[m] = 0.0;
                self.gain_r[m] = 0.0;
                continue;
            }
            // Smooth Nyquist roll-off taper between 0.40*sr and 0.45*sr eliminates sweep pops.
            let nyq_start = self.sample_rate * 0.40;
            let nyq_fade = if fm > nyq_start {
                ((max_f - fm) / (max_f - nyq_start)).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let w = std::f64::consts::TAU * f64::from(fm) / sr;
            let (sin_w, cos_w) = w.sin_cos();
            self.cos_w[m] = cos_w;
            self.sin_w[m] = sin_w;

            // Brightness tilts both high-mode decay time and excitation amplitude.
            // Evaluate pole radius directly in f64 physical time units (no rate-dependent f32 cap).
            let order_norm = (m as f32) / (NUM_MODES as f32 - 1.0);
            let bright_decay = (0.15 + 0.85 * bright).powf(order_norm * 1.8);
            let t60 = (f64::from(self.damping_sec)
                * f64::from(table.decays[m])
                * f64::from(bright_decay))
            .clamp(0.008, 60.0);
            let rad = 10.0f64.powf(-3.0 / (t60 * sr)).min(1.0 - 1e-12);
            self.radius[m] = rad;

            // Physical strike/pluck nodal cancellation: sin(pi * (m + 1) * position)
            let nodal = (PI * (m as f32 + 1.0) * pos).sin().abs();
            let bright_amp = (0.08 + 0.92 * bright).powf(order_norm * 2.4);
            // Energy normalization scaled gently by bandwidth so long decays don't clip
            let exc_scale = (((1.0 - rad).sqrt() * 2.4) as f32).clamp(0.02, 0.85);
            let amp = table.amps[m] * nodal * bright_amp * exc_scale * nyq_fade * 0.45;

            // Alternate odd/even modes across stereo field for natural physical body width
            let pan = if (m & 1) == 0 { -spread } else { spread };
            let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
            self.gain_l[m] = amp * angle.cos();
            self.gain_r[m] = amp * angle.sin();
        }
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = output[0]
            .len()
            .min(output[1].len())
            .min(input[0].len())
            .min(input[1].len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;

        // Fast dry bypass when wet mix has settled at 0.
        if self.mix <= 1e-5 && self.target[7] <= 1e-5 {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            self.freq_hz = self.target[1];
            self.structure = self.target[2];
            self.brightness = self.target[3];
            self.damping_sec = self.target[4];
            self.position = self.target[5];
            self.stereo_spread = self.target[6];
            self.mix = self.target[7];
            self.re = [0.0; NUM_MODES];
            self.im = [0.0; NUM_MODES];
            return;
        }

        // Silent-sleep when input and all modal resonators are quiet (eliminates Wasm denormal traps).
        let modes_quiet = self.re[..self.active_modes]
            .iter()
            .chain(self.im[..self.active_modes].iter())
            .all(|v| v.abs() < 1e-7);
        if modes_quiet {
            let mut in_peak = 0.0f32;
            for i in 0..frames {
                let a = in_l[i].abs().max(in_r[i].abs());
                if a > in_peak {
                    in_peak = a;
                }
            }
            if in_peak <= 1e-7 {
                out_l[..frames].fill(0.0);
                out_r[..frames].fill(0.0);
                self.re = [0.0; NUM_MODES];
                self.im = [0.0; NUM_MODES];
                self.freq_hz = self.target[1];
                self.structure = self.target[2];
                self.brightness = self.target[3];
                self.damping_sec = self.target[4];
                self.position = self.target[5];
                self.stereo_spread = self.target[6];
                self.mix = self.target[7];
                return;
            }
        }

        // Smooth block-step controls once per sub-block (max 32 samples) so recompute_modes stays ultra-cheap
        for start in (0..frames).step_by(32) {
            let end = (start + 32).min(frames);
            let step_smooth = (1.0 - (1.0 - self.smooth).powi((end - start) as i32)).min(1.0);
            self.freq_hz += (self.target[1] - self.freq_hz) * step_smooth;
            self.structure += (self.target[2] - self.structure) * step_smooth;
            self.brightness += (self.target[3] - self.brightness) * step_smooth;
            self.damping_sec += (self.target[4] - self.damping_sec) * step_smooth;
            self.position += (self.target[5] - self.position) * step_smooth;
            self.stereo_spread += (self.target[6] - self.stereo_spread) * step_smooth;
            self.mix += (self.target[7] - self.mix) * step_smooth;
            self.recompute_modes();

            let active = self.active_modes;
            let dry_g = 1.0 - self.mix;
            let wet_g = self.mix;

            for i in start..end {
                let xl = in_l[i];
                let xr = in_r[i];
                let exc = f64::from(self.exc_dc.process(0.5 * (xl + xr)));

                let mut sum_l = 0.0f32;
                let mut sum_r = 0.0f32;
                for m in 0..active {
                    let r = self.radius[m];
                    if r == 0.0 {
                        continue;
                    }
                    let c = self.cos_w[m];
                    let s = self.sin_w[m];
                    let re = self.re[m];
                    let im = self.im[m];
                    let n_re = r * (c * re - s * im) + exc;
                    let n_im = r * (s * re + c * im);
                    self.re[m] = n_re;
                    self.im[m] = n_im;
                    let im_f32 = n_im as f32;
                    sum_l += im_f32 * self.gain_l[m];
                    sum_r += im_f32 * self.gain_r[m];
                }
                // Gentle safety limiter protects extreme sustained resonance
                let wl = manifold_node::dsp_math::fast_tanh(sum_l * 1.4);
                let wr = manifold_node::dsp_math::fast_tanh(sum_r * 1.4);
                out_l[i] = xl * dry_g + wl * wet_g;
                out_r[i] = xr * dry_g + wr * wet_g;
            }
            for m in 0..active {
                if self.re[m].abs() < 1e-30 {
                    self.re[m] = 0.0;
                }
                if self.im[m].abs() < 1e-30 {
                    self.im[m] = 0.0;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dft_mag(samples: &[f32], sr: f32, freq: f32) -> f32 {
        let m = samples.len();
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (k, &s) in samples.iter().enumerate() {
            let w = 0.5 * (1.0 - (std::f64::consts::TAU * k as f64 / m as f64).cos());
            let a = std::f64::consts::TAU * f64::from(freq) * k as f64 / f64::from(sr);
            re += f64::from(s) * w * a.cos();
            im -= f64::from(s) * w * a.sin();
        }
        (re * re + im * im).sqrt() as f32
    }

    #[test]
    fn modal_bank_position_cancels_even_harmonics_and_custom_table_rings_accurately() {
        let sr = 48_000.0;
        let n = 16_384;
        let mut imp = vec![0.0f32; n];
        imp[0] = 1.0;

        // 1) Plucking string at center (position=0.5) cancels 2nd harmonic (440 Hz) while keeping 1st (220 Hz) and 3rd (660 Hz)!
        let mut init = DEFAULTS;
        init[0] = 0.0; // String
        init[1] = 220.0;
        init[3] = 0.9;
        init[5] = 0.5; // 12th fret node
        init[6] = 0.0; // mono so L captures all modes equally
        let mut mb = ModalBank::new(sr, init);
        let (mut ol, mut or) = (vec![0.0; n], vec![0.0; n]);
        mb.process_planar([&imp, &imp], [&mut ol, &mut or]);
        let f1 = dft_mag(&ol, sr, 220.0);
        let f2 = dft_mag(&ol, sr, 440.0);
        let f3 = dft_mag(&ol, sr, 660.0);
        assert!(
            f1 > f2 * 25.0 && f3 > f2 * 10.0,
            "position=0.5 must cancel 2nd harmonic node: f1={f1}, f2={f2}, f3={f3}"
        );

        // 2) Custom MODAL_TABLE resource rings at user-supplied inharmonic ratio (e.g. 2.75x = 550 Hz for f0=200)
        let mut cinit = DEFAULTS;
        cinit[0] = CUSTOM_GEOMETRY_INDEX as f32;
        cinit[1] = 200.0;
        cinit[3] = 1.0;
        cinit[5] = 0.17;
        cinit[6] = 0.0;
        let mut cmb = ModalBank::new(sr, cinit);
        assert!(cmb.set_custom_modes(&[1.0, 1.0, 1.0, 2.75, 1.0, 1.0]));
        ol.fill(0.0);
        or.fill(0.0);
        cmb.process_planar([&imp, &imp], [&mut ol, &mut or]);
        let m1 = dft_mag(&ol, sr, 200.0);
        let m2 = dft_mag(&ol, sr, 550.0);
        let off = dft_mag(&ol, sr, 375.0);
        assert!(
            m1 > off * 10.0 && m2 > off * 10.0,
            "custom MODAL_TABLE must ring at 200 Hz and 550 Hz: m1={m1}, m2={m2}, off={off}"
        );
    }

    #[test]
    fn long_modal_decay_matches_requested_t60_across_44k1_48k_and_96k() {
        for &sr in &[44_100.0_f32, 48_000.0, 96_000.0] {
            for &requested_t60 in &[1.0_f32, 15.0] {
                let mut init = DEFAULTS;
                init[0] = CUSTOM_GEOMETRY_INDEX as f32;
                init[1] = 500.0; // 500 Hz single mode
                init[3] = 1.0; // full brightness
                init[4] = requested_t60;
                init[5] = 0.5; // centred excitation (sin(pi/2) = 1.0)
                init[6] = 0.0; // no stereo spread
                init[7] = 1.0; // 100% wet
                let mut mb = ModalBank::new(sr, init);
                assert!(mb.set_custom_modes(&[1.0, 1.0, 1.0]));

                let total = (sr * 0.8) as usize;
                let mut imp = vec![0.0_f32; total];
                // Small impulse stays strictly inside linear region of output soft-limiter
                imp[0] = 0.05;
                let (mut ol, mut or) = (vec![0.0_f32; total], vec![0.0_f32; total]);
                mb.process_planar([&imp, &imp], [&mut ol, &mut or]);

                let win_len = (sr * 0.1) as usize;
                let w1_start = (sr * 0.1) as usize;
                let w2_start = (sr * 0.6) as usize;
                let e1: f64 = ol[w1_start..w1_start + win_len]
                    .iter()
                    .map(|&v| f64::from(v) * f64::from(v))
                    .sum();
                let e2: f64 = ol[w2_start..w2_start + win_len]
                    .iter()
                    .map(|&v| f64::from(v) * f64::from(v))
                    .sum();
                assert!(e1 > 0.0 && e2 > 0.0 && e1 > e2);
                let db_drop = 10.0 * (e1 / e2).log10();
                let dt_sec = 0.5_f64;
                let est_t60 = 60.0 * dt_sec / db_drop;
                let rel_err = (est_t60 - f64::from(requested_t60)).abs() / f64::from(requested_t60);
                assert!(
                    rel_err < 0.02,
                    "O09 regression: sr={sr} requested T60={requested_t60}s got est={est_t60:.4}s (rel_err={rel_err:.4})"
                );
            }
        }
    }
}
