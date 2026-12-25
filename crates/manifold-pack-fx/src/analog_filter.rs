//! Multi-topology Zero-Delay Feedback (ZDF) nonlinear analog filter (`AnalogFilter`).
//!
//! 4 classic analog filter topologies with implicit zero-delay feedback, per-stage
//! soft saturation, audio-rate exponential FM input (`fm`), and optional 2x/4x
//! oversampling via `pack.rs`:
//! - `0: Ladder24` — Moog 4-pole 24 dB/oct transistor ladder with `bassComp` and
//!   smooth self-oscillation + 24/12 dB `morph`
//! - `1: Diode303` — Acid 303/EMS coupled 4-pole diode ladder with asymmetric squelch
//! - `2: SallenKey` — Korg MS-20 12 dB LP/HP with screaming diode feedback clipping
//! - `3: SemMorph` — Oberheim SEM 12 dB continuous `LP -> Notch -> HP -> BP` morph
//!
//! Zero heap allocations in `process`.

use manifold_node::dsp_math::{fast_exp2, fast_tan};
use std::f32::consts::PI;

pub const PARAM_COUNT: usize = 8;
pub const NUM_TOPOLOGIES: usize = 4;

pub const DEFAULTS: [f32; PARAM_COUNT] = [
    0.0,    // 0: topology (0=Ladder24, 1=Diode303, 2=SallenKey, 3=SemMorph)
    1200.0, // 1: cutoffHz (20..20000)
    0.35,   // 2: resonance (0..1.05, self-oscillates >= ~0.95)
    0.0,    // 3: driveDb (0..24)
    0.35,   // 4: bassComp (0..1)
    0.0,    // 5: morph (0..1)
    0.0,    // 6: fmDepth (-1..1, +-4 octaves audio-rate FM)
    1.0,    // 7: mix (0..1)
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
        0 => value.round().clamp(0.0, (NUM_TOPOLOGIES - 1) as f32),
        1 => value.clamp(20.0, 20_000.0),
        2 => value.clamp(0.0, 1.05),
        3 => value.clamp(0.0, 24.0),
        4 | 5 | 7 => value.clamp(0.0, 1.0),
        6 => value.clamp(-1.0, 1.0),
        _ => return false,
    };
    true
}

#[inline]
fn fast_tanh(x: f32) -> f32 {
    // Rational Padé [3/2] tanh approximation: slope 1 at 0, C1-clamped at +-3 -> +-1.
    // ~10x faster than libm tanhf in Wasm with identical warm transistor saturation knee.
    let c = x.clamp(-3.0, 3.0);
    let c2 = c * c;
    c * (27.0 + c2) / (27.0 + 9.0 * c2)
}

/// Secant gain `tanh(x) / x` in `(0, 1]` for Mystran's cheap nonlinear ZDF solve.
/// Exact `1.0` at `x = 0` so small-signal cutoff and resonance stay bit-accurate,
/// smoothly compressing each stage's transconductance under hot drive.
#[inline(always)]
fn fast_tanh_gain(x: f32) -> f32 {
    let a = x.abs();
    if a < 1e-4 {
        1.0
    } else if a >= 3.0 {
        1.0 / a
    } else {
        let a2 = a * a;
        (27.0 + a2) / (27.0 + 9.0 * a2)
    }
}

#[derive(Clone, Copy, Default)]
struct ChannelState {
    s: [f32; 4],
}

pub struct AnalogFilter {
    sample_rate: f32,
    target: [f32; PARAM_COUNT],
    target_drive_gain: f32,
    cutoff_hz: f32,
    resonance: f32,
    drive_gain: f32,
    bass_comp: f32,
    morph: f32,
    fm_depth: f32,
    mix: f32,
    smooth: f32,
    cached_fc: f32,
    cached_g: f32,
    channels: [ChannelState; 2],
}

impl AnalogFilter {
    pub fn new(sample_rate: f32, initial: [f32; PARAM_COUNT]) -> Self {
        let sr = sample_rate.max(1.0);
        let smooth = (1.0 - (-1.0 / (0.008 * sr)).exp()).clamp(1e-5, 1.0);
        let mut target = DEFAULTS;
        for (i, &v) in initial.iter().enumerate() {
            let _ = set_value(&mut target, i as u32, v);
        }
        let target_drive_gain = 10.0f32.powf(target[3] / 20.0);
        let fc = target[1].clamp(18.0, sr * 0.45);
        let g = (PI * fc / sr).tan();
        Self {
            sample_rate: sr,
            target,
            target_drive_gain,
            cutoff_hz: target[1],
            resonance: target[2],
            drive_gain: target_drive_gain,
            bass_comp: target[4],
            morph: target[5],
            fm_depth: target[6],
            mix: target[7],
            smooth,
            cached_fc: fc,
            cached_g: g,
            channels: [ChannelState::default(); 2],
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        let prev_topology = self.target[0];
        if !set_value(&mut self.target, id, value) {
            return false;
        }
        if id == 0 && (self.target[0] - prev_topology).abs() > 0.5 {
            self.channels = [ChannelState::default(); 2];
        }
        if id == 3 {
            self.target_drive_gain = 10.0f32.powf(self.target[3] / 20.0);
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn reset(&mut self) {
        self.channels = [ChannelState::default(); 2];
        self.cutoff_hz = self.target[1];
        self.resonance = self.target[2];
        self.target_drive_gain = 10.0f32.powf(self.target[3] / 20.0);
        self.drive_gain = self.target_drive_gain;
        self.bass_comp = self.target[4];
        self.morph = self.target[5];
        self.fm_depth = self.target[6];
        self.mix = self.target[7];
        let fc = self.cutoff_hz.clamp(18.0, self.sample_rate * 0.45);
        self.cached_fc = fc;
        self.cached_g = (PI * fc / self.sample_rate).tan();
    }

    pub fn is_bypassed(&self) -> bool {
        self.mix <= 1e-6 && self.target[7] <= 1e-6
    }

    pub fn snap_bypassed(&mut self) {
        self.cutoff_hz = self.target[1];
        self.resonance = self.target[2];
        self.drive_gain = self.target_drive_gain;
        self.bass_comp = self.target[4];
        self.morph = self.target[5];
        self.fm_depth = self.target[6];
        self.mix = self.target[7];
        self.channels = [ChannelState::default(); 2];
    }

    #[inline]
    fn flush_states(&mut self) {
        for ch in &mut self.channels {
            for s in &mut ch.s {
                *s = manifold_node::dsp_math::flush_denormal(*s);
            }
        }
    }

    #[inline]
    fn states_silent(&self) -> bool {
        self.channels
            .iter()
            .all(|ch| ch.s.iter().all(|s| s.abs() < 1e-7))
    }

    pub fn transfer_state_from(&mut self, previous: &Self) -> bool {
        if (self.sample_rate - previous.sample_rate).abs() > 1.0 {
            return false;
        }
        if (self.target[0] - previous.target[0]).abs() <= 0.5 {
            self.channels = previous.channels;
        }
        self.cutoff_hz = previous.cutoff_hz;
        self.resonance = previous.resonance;
        self.drive_gain = previous.drive_gain;
        self.bass_comp = previous.bass_comp;
        self.morph = previous.morph;
        self.fm_depth = previous.fm_depth;
        self.mix = previous.mix;
        self.cached_fc = previous.cached_fc;
        self.cached_g = previous.cached_g;
        true
    }

    #[inline]
    fn process_ladder24(
        st: &mut ChannelState,
        x: f32,
        g: f32,
        res: f32,
        bass_comp: f32,
        morph: f32,
    ) -> f32 {
        // Mystran cheap-nonlinear ZDF 4-pole transistor ladder (Huovilainen/Zavalishin §5.3):
        // linearizes each stage's transistor `tanh` around its instantaneous secant gain
        // `t_i = tanh(s_i * S) / (s_i * S)` and solves the implicit zero-delay feedback
        // loop in closed form. Bit-exact ZDF at small signal, authentic per-stage harmonic
        // bloom and smooth dynamic self-oscillation ceiling when driven.
        const INV_HEADROOM: f32 = 0.45;
        let t0 = fast_tanh_gain(st.s[0] * INV_HEADROOM);
        let t1 = fast_tanh_gain(st.s[1] * INV_HEADROOM);
        let t2 = fast_tanh_gain(st.s[2] * INV_HEADROOM);
        let t3 = fast_tanh_gain(st.s[3] * INV_HEADROOM);

        let d0 = 1.0 / (1.0 + g * t0);
        let g0 = g * d0;
        let s0 = st.s[0] * d0;

        let d1 = 1.0 / (1.0 + g * t1);
        let g1 = g * d1;
        let s1 = st.s[1] * d1;

        let d2 = 1.0 / (1.0 + g * t2);
        let g2 = g * d2;
        let s2 = st.s[2] * d2;

        let d3 = 1.0 / (1.0 + g * t3);
        let g3 = g * d3;
        let s3 = st.s[3] * d3;

        let g1_t0 = g1 * t0;
        let g2_t1 = g2 * t1;
        let g3_t2 = g3 * t2;
        let cascade_g = g0 * g1_t0 * g2_t1 * g3_t2;
        let s_sum = g3_t2 * (g2_t1 * (g1_t0 * s0 + s1) + s2) + s3;

        let k = res * 4.15;
        let comp = 1.0 + k * bass_comp;
        // One-step secant estimate of input differential-pair saturation `t_in`.
        let u_est = (x * comp - k * s_sum) / (1.0 + k * cascade_g);
        let t_in = fast_tanh_gain(u_est * INV_HEADROOM);
        let u = (x * comp - k * s_sum) / (1.0 + k * cascade_g * t_in);

        let y0 = g0 * (t_in * u) + s0;
        let y1 = g1_t0 * y0 + s1;
        let y2 = g2_t1 * y1 + s2;
        let y3 = g3_t2 * y2 + s3;

        st.s[0] = 2.0 * y0 - st.s[0];
        st.s[1] = 2.0 * y1 - st.s[1];
        st.s[2] = 2.0 * y2 - st.s[2];
        st.s[3] = 2.0 * y3 - st.s[3];

        // Morph smoothly between 24 dB (4-pole) and 12 dB (2-pole)
        y3 * (1.0 - morph) + y1 * morph
    }

    #[inline]
    fn process_diode303(st: &mut ChannelState, x: f32, g: f32, res: f32, bass_comp: f32) -> f32 {
        // Exact Zavalishin §5.4 coupled 4-stage TPT diode ladder (open-top TB-303/EMS topology,
        // unity DC passband, critical resonance k = 17) with Mystran per-stage diode secant
        // saturation. Scaling g by 1.52 balances resonant peak tuning (+37 ct at 4x OS) and
        // -3 dB cutoff cleanly across 1x and 4x OS.
        const DIODE_CUTOFF_SCALE: f32 = 1.52;
        const DIODE_INV_HEADROOM: f32 = 0.35;
        let gd = (g * DIODE_CUTOFF_SCALE).min(24.0);
        let h1 = 0.5 * gd * fast_tanh_gain(st.s[0] * DIODE_INV_HEADROOM);
        let h2 = 0.5 * gd * fast_tanh_gain(st.s[1] * DIODE_INV_HEADROOM);
        let h3 = 0.5 * gd * fast_tanh_gain(st.s[2] * DIODE_INV_HEADROOM);
        let h4 = 0.5 * gd * fast_tanh_gain(st.s[3] * DIODE_INV_HEADROOM);

        let g4 = h4 / (1.0 + h4);
        let s4 = st.s[3] / (1.0 + h4);

        let d3 = 1.0 / (1.0 + 2.0 * h3 - h3 * g4);
        let g3 = h3 * d3;
        let s3 = (st.s[2] + h3 * s4) * d3;

        let d2 = 1.0 / (1.0 + 2.0 * h2 - h2 * g3);
        let g2 = h2 * d2;
        let s2 = (st.s[1] + h2 * s3) * d2;

        let d1 = 1.0 / (1.0 + 3.0 * h1 - h1 * g2);
        let g1 = (2.0 * h1) * d1;
        let s1 = (st.s[0] + h1 * s2) * d1;

        let big_g = g1 * g2 * g3 * g4;
        let big_s = g4 * (g3 * (g2 * s1 + s2) + s3) + s4;

        let k = res * 17.5;
        let comp = 1.0 + k * bass_comp;
        let u = (x * comp - k * big_s) / (1.0 + k * big_g);
        // Zero-DC asymmetric acid-303 diode saturation (unity small-signal slope).
        const ASYM_DC_OFFSET: f32 = 0.079_957_36; // 2.0 * fast_tanh(0.04)
        let u_sat = fast_tanh((u + 0.08) * 0.5) * 2.0 - ASYM_DC_OFFSET;

        // Exact coupled forward solve matching the tridiagonal backward elimination above.
        let y1 = g1 * u_sat + s1;
        let y2 = g2 * y1 + s2;
        let y3 = g3 * y2 + s3;
        let y4 = g4 * y3 + s4;

        st.s[0] = 2.0 * y1 - st.s[0];
        st.s[1] = 2.0 * y2 - st.s[1];
        st.s[2] = 2.0 * y3 - st.s[2];
        st.s[3] = 2.0 * y4 - st.s[3];

        y4
    }

    #[inline]
    fn process_sallen_key(st: &mut ChannelState, x: f32, g: f32, res: f32, morph: f32) -> f32 {
        // Exact Zavalishin §5.5 implicit ZDF Korg MS-20 Sallen-Key LP/HP with asymmetric
        // diode resonance feedback clipping (`1 - k*G*(1-G)` positive feedback denominator).
        let cap_g = g / (1.0 + g);
        let one_minus_g = 1.0 - cap_g;
        let k = res * 2.02;

        let s1 = one_minus_g * st.s[0];
        let s2 = one_minus_g * st.s[1];

        let denom = (1.0 - k * cap_g * one_minus_g).max(0.15);
        let y1_lin = (cap_g * x + s1 - k * cap_g * s2) / denom;
        let y_bp_lin = one_minus_g * y1_lin - s2;
        // Zero-DC asymmetric MS-20 diode clipper in feedback (unity small-signal slope, warm H2 snarl).
        const INV_CLIP_SCALE: f32 = 1.0 / 0.65;
        const ASYM_SK_BIAS: f32 = 0.06;
        const ASYM_SK_OFFSET: f32 = 0.038_980_24; // fast_tanh(0.06 * 0.65)
        let fb =
            k * (fast_tanh((y_bp_lin + ASYM_SK_BIAS) * 0.65) - ASYM_SK_OFFSET) * INV_CLIP_SCALE;

        let y1 = cap_g * (x + fb) + s1;
        let y2 = cap_g * y1 + s2;
        st.s[0] = 2.0 * y1 - st.s[0];
        st.s[1] = 2.0 * y2 - st.s[1];

        if morph <= 1e-5 {
            y2
        } else {
            let y_bp = y1 - y2;
            let damping = (2.0 - k).max(0.0);
            let hp = x - damping * y_bp - y2;
            y2 * (1.0 - morph) + hp * morph
        }
    }

    #[inline]
    fn process_sem_morph(st: &mut ChannelState, x: f32, g: f32, res: f32, morph: f32) -> f32 {
        // Oberheim SEM 12 dB ZDF State-Variable Filter with OTA saturation & continuous morph:
        // morph 0.00 = LP, 0.33 = Notch, 0.67 = HP, 1.00 = BP.
        let r = (2.0 - 1.98 * res.min(0.995)).max(0.02);
        let d = 1.0 / (1.0 + g * (g + r));
        let hp = (x - r * st.s[0] - g * st.s[0] - st.s[1]) * d;
        let v1 = g * hp;
        let bp = fast_tanh(v1 + st.s[0]);
        st.s[0] = bp + v1;
        let v2 = g * bp;
        let lp = v2 + st.s[1];
        st.s[1] = lp + v2;
        let notch = lp + hp;

        if morph < 0.333_333_34 {
            let t = morph * 3.0;
            lp * (1.0 - t) + notch * t
        } else if morph < 0.666_666_7 {
            let t = (morph - 0.333_333_34) * 3.0;
            notch * (1.0 - t) + hp * t
        } else {
            let t = (morph - 0.666_666_7) * 3.0;
            hp * (1.0 - t) + bp * t
        }
    }

    #[inline]
    pub fn process_frame(&mut self, in_l: f32, in_r: f32, fm_l: f32, fm_r: f32) -> (f32, f32) {
        self.cutoff_hz += (self.target[1] - self.cutoff_hz) * self.smooth;
        self.resonance += (self.target[2] - self.resonance) * self.smooth;
        self.drive_gain += (self.target_drive_gain - self.drive_gain) * self.smooth;
        self.bass_comp += (self.target[4] - self.bass_comp) * self.smooth;
        self.morph += (self.target[5] - self.morph) * self.smooth;
        self.fm_depth += (self.target[6] - self.fm_depth) * self.smooth;
        self.mix += (self.target[7] - self.mix) * self.smooth;

        let topology = (self.target[0].round() as usize).min(NUM_TOPOLOGIES - 1);
        let max_fc = self.sample_rate * 0.45;
        let res = self.resonance;
        let drive = self.drive_gain;
        let bc = self.bass_comp;
        let morph = self.morph;
        let fm_amt = self.fm_depth * 4.0; // +-4 octaves exponential FM
        let has_fm = fm_amt.abs() > 1e-5;

        let shared_g = if !has_fm {
            let fc = self.cutoff_hz.clamp(18.0, max_fc);
            if (fc - self.cached_fc).abs() > 0.05 {
                self.cached_fc = fc;
                self.cached_g = fast_tan(PI * fc / self.sample_rate);
            }
            self.cached_g
        } else {
            0.0
        };

        let inputs = [in_l, in_r];
        let fms = [fm_l, fm_r];
        let mut outs = [0.0f32; 2];

        for ch in 0..2 {
            let g = if has_fm {
                let fc = (self.cutoff_hz * fast_exp2(fms[ch].clamp(-2.0, 2.0) * fm_amt))
                    .clamp(18.0, max_fc);
                fast_tan(PI * fc / self.sample_rate)
            } else {
                shared_g
            };
            let driven = inputs[ch] * drive;
            let wet = match topology {
                1 => Self::process_diode303(&mut self.channels[ch], driven, g, res, bc),
                2 => Self::process_sallen_key(&mut self.channels[ch], driven, g, res, morph),
                3 => Self::process_sem_morph(&mut self.channels[ch], driven, g, res, morph),
                _ => Self::process_ladder24(&mut self.channels[ch], driven, g, res, bc, morph),
            };
            outs[ch] = inputs[ch] * (1.0 - self.mix) + wet * self.mix;
        }
        (outs[0], outs[1])
    }

    pub fn process_planar(
        &mut self,
        input: [&[f32]; 2],
        fm: Option<[&[f32]; 2]>,
        output: [&mut [f32]; 2],
    ) {
        let frames = output[0]
            .len()
            .min(output[1].len())
            .min(input[0].len())
            .min(input[1].len());
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;

        // Fast dry bypass whenever wet mix is settled at 0 — even if cutoff/reso are CV-modulated.
        if self.is_bypassed() {
            out_l[..frames].copy_from_slice(&in_l[..frames]);
            out_r[..frames].copy_from_slice(&in_r[..frames]);
            self.snap_bypassed();
            return;
        }

        // Silent-sleep when input is quiet, filter states have settled, and resonance is below self-oscillation.
        if self.resonance < 0.90 && self.target[2] < 0.90 && self.states_silent() {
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
                self.snap_bypassed();
                return;
            }
        }

        let smooth_needed = (self.target[1] - self.cutoff_hz).abs() > 0.05
            || (self.target[2] - self.resonance).abs() > 1e-5
            || (self.target_drive_gain - self.drive_gain).abs() > 1e-5
            || (self.target[4] - self.bass_comp).abs() > 1e-5
            || (self.target[5] - self.morph).abs() > 1e-5
            || (self.target[6] - self.fm_depth).abs() > 1e-5
            || (self.target[7] - self.mix).abs() > 1e-5;

        let has_fm = fm.is_some() && (self.fm_depth.abs() > 1e-5 || self.target[6].abs() > 1e-5);

        if !smooth_needed && !has_fm {
            let max_fc = self.sample_rate * 0.45;
            let fc = self.cutoff_hz.clamp(18.0, max_fc);
            if (fc - self.cached_fc).abs() > 0.05 {
                self.cached_fc = fc;
                self.cached_g = (PI * fc / self.sample_rate).tan();
            }
            let g = self.cached_g;
            let topology = (self.target[0].round() as usize).min(NUM_TOPOLOGIES - 1);
            let res = self.resonance;
            let drive = self.drive_gain;
            let bc = self.bass_comp;
            let morph = self.morph;
            let mix = self.mix;
            let dry_mix = 1.0 - mix;

            // Settled block fast path (no parameter smoothing, no audio-rate FM):
            // compute `g` once per block and dispatch straight into the active topology.
            if topology == 0 {
                let full_wet = mix >= 0.999_99;
                let mut ch0 = self.channels[0];
                let mut ch1 = self.channels[1];
                for i in 0..frames {
                    let xl = in_l[i];
                    let wl = Self::process_ladder24(&mut ch0, xl * drive, g, res, bc, morph);
                    out_l[i] = if full_wet {
                        wl
                    } else {
                        xl * dry_mix + wl * mix
                    };

                    let xr = in_r[i];
                    let wr = Self::process_ladder24(&mut ch1, xr * drive, g, res, bc, morph);
                    out_r[i] = if full_wet {
                        wr
                    } else {
                        xr * dry_mix + wr * mix
                    };
                }
                self.channels[0] = ch0;
                self.channels[1] = ch1;
                self.flush_states();
                return;
            }

            for i in 0..frames {
                let xl = in_l[i];
                let xr = in_r[i];
                let wl = match topology {
                    1 => Self::process_diode303(&mut self.channels[0], xl * drive, g, res, bc),
                    2 => Self::process_sallen_key(&mut self.channels[0], xl * drive, g, res, morph),
                    _ => Self::process_sem_morph(&mut self.channels[0], xl * drive, g, res, morph),
                };
                let wr = match topology {
                    1 => Self::process_diode303(&mut self.channels[1], xr * drive, g, res, bc),
                    2 => Self::process_sallen_key(&mut self.channels[1], xr * drive, g, res, morph),
                    _ => Self::process_sem_morph(&mut self.channels[1], xr * drive, g, res, morph),
                };
                out_l[i] = xl * dry_mix + wl * mix;
                out_r[i] = xr * dry_mix + wr * mix;
            }
            self.flush_states();
            return;
        }

        for i in 0..frames {
            let xl = in_l.get(i).copied().unwrap_or(0.0);
            let xr = in_r.get(i).copied().unwrap_or(0.0);
            let (fl, fr) = match fm {
                Some([a, b]) => (
                    a.get(i).copied().unwrap_or(0.0),
                    b.get(i).copied().unwrap_or(0.0),
                ),
                None => (0.0, 0.0),
            };
            let (ol, or) = self.process_frame(xl, xr, fl, fr);
            out_l[i] = ol;
            out_r[i] = or;
        }
        self.flush_states();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ladder24_self_oscillates_and_bass_comp_preserves_low_end() {
        let sr = 48_000.0;
        // 1) Self-oscillation at resonance = 1.03 with tiny seed impulse
        let mut init = DEFAULTS;
        init[0] = 0.0; // Ladder24
        init[1] = 880.0;
        init[2] = 1.03;
        let mut f = AnalogFilter::new(sr, init);
        let n = 12_000;
        let mut imp = vec![0.0f32; n];
        imp[0] = 1e-3;
        let mut out_l = vec![0.0f32; n];
        let mut out_r = vec![0.0f32; n];
        f.process_planar([&imp, &imp], None, [&mut out_l, &mut out_r]);
        let tail_rms = (out_l[6_000..].iter().map(|s| s * s).sum::<f32>() / 6_000.0).sqrt();
        assert!(
            tail_rms > 0.15 && out_l.iter().all(|s| s.is_finite() && s.abs() < 2.0),
            "Ladder24 must self-oscillate cleanly and stay bounded: rms={tail_rms}"
        );

        // 2) bassComp recovers low-frequency passband amplitude at high resonance
        let mut low_no_comp = DEFAULTS;
        low_no_comp[1] = 2000.0;
        low_no_comp[2] = 0.85;
        low_no_comp[4] = 0.0;
        let mut low_comp = low_no_comp;
        low_comp[4] = 1.0;
        let mut f0 = AnalogFilter::new(sr, low_no_comp);
        let mut f1 = AnalogFilter::new(sr, low_comp);
        let sine: Vec<f32> = (0..4096)
            .map(|i| 0.3 * (std::f32::consts::TAU * 100.0 * i as f32 / sr).sin())
            .collect();
        let (mut l0, mut r0) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        let (mut l1, mut r1) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        f0.process_planar([&sine, &sine], None, [&mut l0, &mut r0]);
        f1.process_planar([&sine, &sine], None, [&mut l1, &mut r1]);
        let rms0 = (l0[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();
        let rms1 = (l1[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();
        assert!(
            rms1 > rms0 * 1.8,
            "bassComp=1 must boost low-end passband at high resonance: no_comp={rms0}, comp={rms1}"
        );
    }

    #[test]
    fn sem_morph_diode303_sallen_key_and_audio_rate_fm_work() {
        let sr = 48_000.0;
        let n = 4096;
        let low_tone: Vec<f32> = (0..n)
            .map(|i| 0.4 * (std::f32::consts::TAU * 120.0 * i as f32 / sr).sin())
            .collect();
        let high_tone: Vec<f32> = (0..n)
            .map(|i| 0.4 * (std::f32::consts::TAU * 6000.0 * i as f32 / sr).sin())
            .collect();

        // SEM Morph LP (0.0) passes 120 Hz and blocks 6 kHz; HP (0.67) blocks 120 Hz and passes 6 kHz
        let mut lp_init = DEFAULTS;
        lp_init[0] = 3.0; // SemMorph
        lp_init[1] = 1000.0;
        lp_init[2] = 0.2;
        lp_init[5] = 0.0;
        let mut hp_init = lp_init;
        hp_init[5] = 0.67;

        let mut flp = AnalogFilter::new(sr, lp_init);
        let mut fhp = AnalogFilter::new(sr, hp_init);
        let (mut ol, mut or) = (vec![0.0; n], vec![0.0; n]);
        flp.process_planar([&low_tone, &low_tone], None, [&mut ol, &mut or]);
        let lp_low = (ol[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();
        flp.reset();
        flp.process_planar([&high_tone, &high_tone], None, [&mut ol, &mut or]);
        let lp_high = (ol[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();

        fhp.process_planar([&low_tone, &low_tone], None, [&mut ol, &mut or]);
        let hp_low = (ol[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();
        fhp.reset();
        fhp.process_planar([&high_tone, &high_tone], None, [&mut ol, &mut or]);
        let hp_high = (ol[2048..].iter().map(|s| s * s).sum::<f32>() / 2048.0).sqrt();

        assert!(
            lp_low > lp_high * 5.0 && hp_high > hp_low * 5.0,
            "SemMorph LP/HP separation failed: lp=({lp_low},{lp_high}), hp=({hp_low},{hp_high})"
        );

        // Diode303 and SallenKey stay finite and musical under hot drive + high res + audio FM
        let fm_sig: Vec<f32> = (0..n)
            .map(|i| (std::f32::consts::TAU * 300.0 * i as f32 / sr).sin())
            .collect();
        for topo in [1.0f32, 2.0f32] {
            let mut init = DEFAULTS;
            init[0] = topo;
            init[1] = 900.0;
            init[2] = 0.85;
            init[3] = 12.0;
            init[6] = 0.5;
            let mut f = AnalogFilter::new(sr, init);
            f.process_planar(
                [&low_tone, &low_tone],
                Some([&fm_sig, &fm_sig]),
                [&mut ol, &mut or],
            );
            assert!(ol.iter().all(|s| s.is_finite() && s.abs() < 3.0));
            let rms = (ol[1024..].iter().map(|s| s * s).sum::<f32>() / 3072.0).sqrt();
            assert!(
                rms > 0.05,
                "topology {topo} must output audible signal: {rms}"
            );
        }
    }

    #[test]
    fn topology_switch_clears_stale_filter_state() {
        let sr = 48_000.0;
        let mut init = DEFAULTS;
        init[0] = 0.0; // Ladder24
        init[1] = 800.0;
        init[2] = 0.2;
        init[7] = 1.0;
        let mut f = AnalogFilter::new(sr, init);

        // Charge all 4 Ladder24 poles with DC = 0.5
        let dc = vec![0.5f32; 4096];
        let (mut ol, mut or) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        f.process_planar([&dc, &dc], None, [&mut ol, &mut or]);
        assert!(ol[4095] > 0.3);

        // Switch to 2-pole SemMorph and process 1s of silence
        assert!(f.set_parameter(0, 3.0));
        let silence_1s = vec![0.0f32; 48_000];
        let (mut sl, mut sr_buf) = (vec![0.0f32; 48_000], vec![0.0f32; 48_000]);
        f.process_planar([&silence_1s, &silence_1s], None, [&mut sl, &mut sr_buf]);

        // Switch back to Ladder24 in silence: must NOT bleed stale s[2]/s[3] state
        assert!(f.set_parameter(0, 0.0));
        let silence = vec![0.0f32; 512];
        let (mut bl, mut br) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        f.process_planar([&silence, &silence], None, [&mut bl, &mut br]);
        let peak = bl
            .iter()
            .chain(br.iter())
            .fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(
            peak < 1e-6,
            "Switching Ladder -> SEM -> Ladder bled stale state: peak={peak}"
        );
    }
}
