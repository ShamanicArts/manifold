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
        if !set_value(&mut self.target, id, value) {
            return false;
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
        self.cached_g = fast_tan(PI * fc / self.sample_rate);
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
        self.channels = previous.channels;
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
        let cap_g = g / (1.0 + g);
        let g2 = cap_g * cap_g;
        let g3 = g2 * cap_g;
        let g4 = g2 * g2;
        let s_sum = g3 * st.s[0] + g2 * st.s[1] + cap_g * st.s[2] + st.s[3];
        // Self-oscillation threshold for 4-pole ladder is k = 4.0; allow up to ~4.45
        // stabilized smoothly by transistor tanh saturation with musical headroom.
        let k = res * 4.25;
        // Classic Moog/Jupiter bass-compensation: subtracting bass_comp * x from the
        // feedback path cancels the 1/(1+k) DC attenuation smoothly up to unity at 1.0.
        let comp = 1.0 + k * bass_comp;
        let u = (x * comp - k * s_sum) / (1.0 + k * g4);
        let mut sig = fast_tanh(u * 0.45) * (1.0 / 0.45);
        let mut y = [0.0f32; 4];
        const STAGE_SCALE: f32 = 0.55;
        const INV_STAGE_SCALE: f32 = 1.0 / STAGE_SCALE;
        for (slot, state) in y.iter_mut().zip(st.s.iter_mut()) {
            let v = (sig - *state) * cap_g;
            let out = v + *state;
            *state = out + v;
            // Subtle transistor stage saturation preserves warm self-oscillation ceiling
            sig = fast_tanh(out * STAGE_SCALE) * INV_STAGE_SCALE;
            *slot = sig;
        }
        // Morph smoothly between 24 dB (4-pole) and 12 dB (2-pole)
        y[3] * (1.0 - morph) + y[1] * morph
    }

    #[inline]
    fn process_diode303(st: &mut ChannelState, x: f32, g: f32, res: f32, bass_comp: f32) -> f32 {
        // Zavalishin coupled 4-stage TPT diode ladder (TB-303 / EMS topology).
        let g_clamped = g.min(10.0);
        let a = g_clamped / (1.0 + g_clamped);
        let g4 = 0.5 * a / (1.0 + a - 0.5 * a);
        let g3 = 0.5 * a / (1.0 + a - 0.5 * a * g4);
        let g2 = 0.5 * a / (1.0 + a - 0.5 * a * g3);
        let g1 = a / (1.0 + a - a * g2);

        let s4 = st.s[3] / (1.0 + a);
        let s3 = (st.s[2] + a * s4) / (1.0 + a - 0.5 * a * g4);
        let s2 = (st.s[1] + a * s3) / (1.0 + a - 0.5 * a * g3);
        let s1 = (st.s[0] + a * s2) / (1.0 + a - a * g2);

        let big_g = g1 * g2 * g3 * g4;
        let big_s = g4 * (g3 * (g2 * s1 + s2) + s3) + s4;

        // Diode ladder self-oscillation occurs near k = 17; asymmetric diode squelch
        let k = res * 16.5;
        let comp = 1.0 + res * bass_comp * 1.4;
        let u_raw = (x * comp - k * big_s) / (1.0 + k * big_g);
        let u = fast_tanh(u_raw + 0.14) - 0.139_092;

        // Forward pass through the 4 coupled stages
        let mut y1 = (a * u + st.s[0]) / (1.0 + a);
        let mut y2 = (0.5 * a * y1 + st.s[1]) / (1.0 + a);
        let mut y3 = (0.5 * a * y2 + st.s[2]) / (1.0 + a);
        let y4 = (0.5 * a * y3 + st.s[3]) / (1.0 + a);

        // Coupled backward correction
        y3 = (0.5 * a * (y2 + y4) + st.s[2]) / (1.0 + a);
        y2 = (0.5 * a * (y1 + y3) + st.s[1]) / (1.0 + a);
        y1 = (a * (u + 0.5 * y2) + st.s[0]) / (1.0 + a);

        st.s[0] = 2.0 * y1 - st.s[0];
        st.s[1] = 2.0 * y2 - st.s[1];
        st.s[2] = 2.0 * y3 - st.s[2];
        st.s[3] = 2.0 * y4 - st.s[3];

        // Soft diode output ceiling + level normalization (~2x gain restores unity passband)
        fast_tanh(y4 * 2.2)
    }

    #[inline]
    fn process_sallen_key(st: &mut ChannelState, x: f32, g: f32, res: f32, morph: f32) -> f32 {
        // Korg MS-20 Sallen-Key ZDF with screaming asymmetric diode resonance clipper.
        let cap_g = g / (1.0 + g);
        let k = res * 2.05;
        // Blend LP input (morph=0) and HP input (morph=1)
        let hp_in = x * morph;
        let lp_in = x * (1.0 - morph);

        let fb_est = st.s[0] - st.s[1];
        let u_lp =
            (lp_in + k * fast_tanh(fb_est * 1.6) * 0.625) / (1.0 + k * cap_g * (1.0 - cap_g));
        let v1 = (u_lp - st.s[0]) * cap_g;
        let y1 = v1 + st.s[0];
        st.s[0] = y1 + v1;

        let bp_fb = fast_tanh((y1 - st.s[1]) * 1.5) * 0.666_666_7;
        let v2 = (y1 + k * bp_fb * 0.5 - st.s[1]) * cap_g;
        let y2 = v2 + st.s[1];
        st.s[1] = y2 + v2;

        // High-pass complement derived cleanly from input minus LP
        let hp_out = hp_in - y2 * morph + (y1 - y2) * k * 0.35 * morph;
        fast_tanh(y2 * (1.0 - morph) + hp_out)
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
                self.cached_g = fast_tan(PI * fc / self.sample_rate);
            }
            let g = self.cached_g;
            let topology = (self.target[0].round() as usize).min(NUM_TOPOLOGIES - 1);
            let res = self.resonance;
            let drive = self.drive_gain;
            let bc = self.bass_comp;
            let morph = self.morph;
            let mix = self.mix;
            let dry_mix = 1.0 - mix;

            // Hoisted Ladder24 fast path: precompute block invariants once instead of 256x/block.
            if topology == 0 {
                let cap_g = g / (1.0 + g);
                let g2 = cap_g * cap_g;
                let g3 = g2 * cap_g;
                let g4 = g2 * g2;
                let k = res * 4.25;
                let comp = 1.0 + k * bc;
                let inv_denom = 1.0 / (1.0 + k * g4);
                let one_minus_morph = 1.0 - morph;
                let full_wet = mix >= 0.999_99;
                const STAGE_SCALE: f32 = 0.55;
                const INV_STAGE_SCALE: f32 = 1.0 / STAGE_SCALE;
                const INV_INPUT_SCALE: f32 = 1.0 / 0.45;

                let mut ch0 = self.channels[0];
                let mut ch1 = self.channels[1];
                for i in 0..frames {
                    let xl = in_l[i];
                    let dl = xl * drive;
                    let s_sum_l = g3 * ch0.s[0] + g2 * ch0.s[1] + cap_g * ch0.s[2] + ch0.s[3];
                    let ul = (dl * comp - k * s_sum_l) * inv_denom;
                    let mut sig = fast_tanh(ul * 0.45) * INV_INPUT_SCALE;
                    let v0 = (sig - ch0.s[0]) * cap_g;
                    let o0 = v0 + ch0.s[0];
                    ch0.s[0] = o0 + v0;
                    sig = fast_tanh(o0 * STAGE_SCALE) * INV_STAGE_SCALE;
                    let v1 = (sig - ch0.s[1]) * cap_g;
                    let o1 = v1 + ch0.s[1];
                    ch0.s[1] = o1 + v1;
                    let y1 = fast_tanh(o1 * STAGE_SCALE) * INV_STAGE_SCALE;
                    let v2 = (y1 - ch0.s[2]) * cap_g;
                    let o2 = v2 + ch0.s[2];
                    ch0.s[2] = o2 + v2;
                    sig = fast_tanh(o2 * STAGE_SCALE) * INV_STAGE_SCALE;
                    let v3 = (sig - ch0.s[3]) * cap_g;
                    let o3 = v3 + ch0.s[3];
                    ch0.s[3] = o3 + v3;
                    let y3 = fast_tanh(o3 * STAGE_SCALE) * INV_STAGE_SCALE;
                    let wl = y3 * one_minus_morph + y1 * morph;
                    out_l[i] = if full_wet {
                        wl
                    } else {
                        xl * dry_mix + wl * mix
                    };

                    let xr = in_r[i];
                    let dr = xr * drive;
                    let s_sum_r = g3 * ch1.s[0] + g2 * ch1.s[1] + cap_g * ch1.s[2] + ch1.s[3];
                    let ur = (dr * comp - k * s_sum_r) * inv_denom;
                    let mut sig = fast_tanh(ur * 0.45) * INV_INPUT_SCALE;
                    let v0 = (sig - ch1.s[0]) * cap_g;
                    let o0 = v0 + ch1.s[0];
                    ch1.s[0] = o0 + v0;
                    sig = fast_tanh(o0 * STAGE_SCALE) * INV_STAGE_SCALE;
                    let v1 = (sig - ch1.s[1]) * cap_g;
                    let o1 = v1 + ch1.s[1];
                    ch1.s[1] = o1 + v1;
                    let y1 = fast_tanh(o1 * STAGE_SCALE) * INV_STAGE_SCALE;
                    let v2 = (y1 - ch1.s[2]) * cap_g;
                    let o2 = v2 + ch1.s[2];
                    ch1.s[2] = o2 + v2;
                    sig = fast_tanh(o2 * STAGE_SCALE) * INV_STAGE_SCALE;
                    let v3 = (sig - ch1.s[3]) * cap_g;
                    let o3 = v3 + ch1.s[3];
                    ch1.s[3] = o3 + v3;
                    let y3 = fast_tanh(o3 * STAGE_SCALE) * INV_STAGE_SCALE;
                    let wr = y3 * one_minus_morph + y1 * morph;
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
}
