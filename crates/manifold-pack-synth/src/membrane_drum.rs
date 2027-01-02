//! Physical Chladni modal percussion & drum synthesizer (`manifold/membrane-drum`).
//!
//! Synthesizes circular drum membranes (kicks, toms, snares, tablas, timpani, bells)
//! from 12 real Bessel-function `J_mn` radial/azimuthal mode ratios with pitch-tension
//! strike bend, radial mallet strike-position weighting, mallet hardness exciter, and
//! physical snare-wire rattle!

use std::f32::consts::PI;

use manifold_node::EventKind;

pub const PARAM_PITCH_HZ: u32 = 0; // 30..800 Hz fundamental
pub const PARAM_DECAY_S: u32 = 1; // 0.04..4.0 s
pub const PARAM_PITCH_DROP: u32 = 2; // 0..24 semitones impact tension drop
pub const PARAM_PITCH_DECAY_MS: u32 = 3; // 5..300 ms
pub const PARAM_STRIKE_POS: u32 = 4; // 0=center .. 1=rim
pub const PARAM_HARDNESS: u32 = 5; // 0=felt .. 1=wood/metal mallet
pub const PARAM_INHARMONIC: u32 = 6; // 0=harmonic .. 1=true circular membrane .. 2=metallic plate
pub const PARAM_SNARE_BUZZ: u32 = 7; // 0..1 snare wire rattle
pub const PARAM_LEVEL: u32 = 8;
pub const PARAM_TRIGGER: u32 = 9;
pub const PARAM_PITCH_TRACK: u32 = 10; // 0=Off (preserve pitchHz), 1=On (track MIDI note)
pub const PARAM_STEREO_SPREAD: u32 = 11; // 0=true mono .. 1=full alternating overtone pan (default 0.24 = legacy 0.62/0.38)

const NUM_MODES: usize = 12;
const REFERENCE_RATE: f32 = 48_000.0;

// True circular membrane Bessel zero ratios j_{m,n} / j_{0,1}
const MEMBRANE_RATIOS: [f32; NUM_MODES] = [
    1.000, 1.593, 2.135, 2.295, 2.653, 2.917, 3.155, 3.500, 3.600, 3.652, 4.059, 4.154,
];
// Azimuthal order m (m=0 modes peak at center; m>0 modes peak toward rim!)
const MODE_IS_RADIAL: [bool; NUM_MODES] = [
    true, false, false, true, false, false, false, false, true, false, false, false,
];

#[derive(Clone, Copy, Default)]
struct ModeRes {
    y1: f64,
    y2: f64,
}

pub struct MembraneDrum {
    sample_rate: f32,
    pitch_hz: f32,
    decay_s: f32,
    pitch_drop: f32,
    pitch_decay_ms: f32,
    strike_pos: f32,
    hardness: f32,
    inharmonic: f32,
    snare_buzz: f32,
    level: f32,
    last_trig: f32,
    pitch_track: bool,
    stereo_spread: f32,

    modes: [ModeRes; NUM_MODES],
    exciter_env: f32,
    pitch_env: f32,
    snare_env: f32,
    snare_bp_z1: f32,
    snare_bp_z2: f32,
    snare_a1: f32,
    snare_a2: f32,
    snare_gain: f32,
    rng: u32,
    snare_rng: u32,
    quiet_samples: usize,
    prev_cv_trig: f32,
}

// For y[n] = x[n] + a1*y[n-1] - a2*y[n-2], the steady-state output
// variance for unit white noise follows from the first two autocorrelations.
// Retain the designed 48 kHz wire level even when the pole radius clamps.
fn snare_filter(sr: f32) -> (f32, f32, f32) {
    let w = 2.0 * PI * 2_800.0_f32.min(sr * 0.42) / sr;
    let r = (-PI * 1_400.0 / sr).exp().clamp(0.4, 0.96);
    let a1 = 2.0 * r * w.cos();
    let a2 = r * r;
    let variance = (1.0 + a2) / ((1.0 - a2) * ((1.0 + a2) * (1.0 + a2) - a1 * a1));
    (a1, a2, variance)
}

impl MembraneDrum {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let (snare_a1, snare_a2, variance) = snare_filter(sr);
        let (_, _, reference_variance) = snare_filter(REFERENCE_RATE);
        let reference_gain = (1.0 - (-PI * 1_400.0 / REFERENCE_RATE).exp()) * 1.15;
        let snare_gain = reference_gain * (reference_variance / variance).sqrt();
        Self {
            sample_rate: sr,
            pitch_hz: 110.0,
            decay_s: 0.45,
            pitch_drop: 8.0,
            pitch_decay_ms: 45.0,
            strike_pos: 0.3,
            hardness: 0.65,
            inharmonic: 1.0,
            snare_buzz: 0.0,
            level: 0.7,
            last_trig: 0.0,
            pitch_track: true,
            stereo_spread: 0.24,
            modes: [ModeRes::default(); NUM_MODES],
            exciter_env: 0.0,
            pitch_env: 0.0,
            snare_env: 0.0,
            snare_bp_z1: 0.0,
            snare_bp_z2: 0.0,
            snare_a1,
            snare_a2,
            snare_gain,
            rng: 0xDEAD_BEEF,
            snare_rng: 0xCAFE_BABE,
            quiet_samples: (sr * 0.2) as usize,
            prev_cv_trig: 0.0,
        }
    }

    pub fn strike(&mut self, velocity: f32) {
        let v = velocity.clamp(0.05, 1.0);
        self.exciter_env = v;
        self.pitch_env = v;
        self.snare_env = v;
        self.quiet_samples = 0;
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_PITCH_HZ => self.pitch_hz = value.clamp(30.0, 800.0),
            PARAM_DECAY_S => self.decay_s = value.clamp(0.04, 4.0),
            PARAM_PITCH_DROP => self.pitch_drop = value.clamp(0.0, 24.0),
            PARAM_PITCH_DECAY_MS => self.pitch_decay_ms = value.clamp(5.0, 300.0),
            PARAM_STRIKE_POS => self.strike_pos = value.clamp(0.0, 1.0),
            PARAM_HARDNESS => self.hardness = value.clamp(0.0, 1.0),
            PARAM_INHARMONIC => self.inharmonic = value.clamp(0.0, 2.0),
            PARAM_SNARE_BUZZ => self.snare_buzz = value.clamp(0.0, 1.0),
            PARAM_LEVEL => self.level = value.clamp(0.0, 1.5),
            PARAM_TRIGGER => {
                if value >= 0.5 && self.last_trig < 0.5 {
                    self.strike(1.0);
                }
                self.last_trig = value;
            }
            PARAM_PITCH_TRACK => self.pitch_track = value >= 0.5,
            PARAM_STEREO_SPREAD => self.stereo_spread = value.clamp(0.0, 1.0),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_PITCH_HZ => self.pitch_hz,
            PARAM_DECAY_S => self.decay_s,
            PARAM_PITCH_DROP => self.pitch_drop,
            PARAM_PITCH_DECAY_MS => self.pitch_decay_ms,
            PARAM_STRIKE_POS => self.strike_pos,
            PARAM_HARDNESS => self.hardness,
            PARAM_INHARMONIC => self.inharmonic,
            PARAM_SNARE_BUZZ => self.snare_buzz,
            PARAM_LEVEL => self.level,
            PARAM_TRIGGER => self.last_trig,
            PARAM_PITCH_TRACK => {
                if self.pitch_track {
                    1.0
                } else {
                    0.0
                }
            }
            PARAM_STEREO_SPREAD => self.stereo_spread,
            _ => return None,
        })
    }

    /// Bounded modal ring-out tail estimate in samples (~T120 + settle margin).
    pub fn tail_samples(&self) -> u32 {
        let tail_sec = (2.0 * self.decay_s + 0.25).clamp(0.25, 10.0);
        (tail_sec * self.sample_rate).round() as u32
    }

    // Blood's EventKind lowerer rejects guarded match arms (`pat if cond =>`),
    // so keep the velocity checks inside the match arms.
    #[allow(clippy::collapsible_match)]
    pub fn send_event(&mut self, event: EventKind) {
        match event {
            EventKind::NoteOn { note, velocity, .. } => {
                if velocity > 0 {
                    if self.pitch_track {
                        // Pitch-track drum across keyboard (C2 = 36 -> 65.4 Hz, C3 = 48 -> 130.8 Hz)
                        self.pitch_hz =
                            (440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)).clamp(30.0, 800.0);
                    }
                    self.strike(velocity as f32 / 127.0);
                }
            }
            EventKind::NoteOnId { note, velocity, .. } => {
                if velocity.is_finite() && velocity > 0.0 {
                    if self.pitch_track {
                        self.pitch_hz =
                            (440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)).clamp(30.0, 800.0);
                    }
                    self.strike(velocity);
                }
            }
            _ => {}
        }
    }

    pub fn reset(&mut self) {
        self.modes = [ModeRes::default(); NUM_MODES];
        self.exciter_env = 0.0;
        self.pitch_env = 0.0;
        self.snare_env = 0.0;
        self.snare_bp_z1 = 0.0;
        self.snare_bp_z2 = 0.0;
        self.rng = 0xDEAD_BEEF;
        self.snare_rng = 0xCAFE_BABE;
        self.last_trig = 0.0;
        self.quiet_samples = (self.sample_rate * 0.2) as usize;
        self.prev_cv_trig = 0.0;
    }

    #[inline]
    fn next_noise(&mut self) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    #[inline]
    fn next_snare_noise(&mut self) -> f32 {
        let mut x = self.snare_rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.snare_rng = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    pub fn process_planar(&mut self, output: [&mut [f32]; 2]) {
        self.process_planar_ext(None, None, None, output);
    }

    pub fn process_planar_ext(
        &mut self,
        exciter: Option<[&[f32]; 2]>,
        trigger: Option<&[f32]>,
        pitch_hz_cv: Option<&[f32]>,
        output: [&mut [f32]; 2],
    ) {
        let frames = output[0].len().min(output[1].len());
        let [ol, or] = output;
        let sr = self.sample_rate;
        let sr64 = f64::from(sr);
        let sleep_threshold = (sr64 * 0.1).round() as usize;
        let has_external = exciter.is_some() || trigger.is_some();
        if !has_external
            && self.exciter_env <= 1e-7
            && self.snare_env <= 1e-7
            && self.quiet_samples >= sleep_threshold
        {
            ol[..frames].fill(0.0);
            or[..frames].fill(0.0);
            return;
        }
        // Nested if required: manifold-blood does not lower let-chains.
        #[allow(clippy::collapsible_if)]
        if let Some(p_cv) = pitch_hz_cv {
            if !p_cv.is_empty() {
                let v = p_cv[0];
                if v.is_finite() && v > 20.0 {
                    self.pitch_hz = v.clamp(30.0, 800.0);
                }
            }
        }

        let exc_decay = (-1.0 / ((0.001 + (1.0 - self.hardness) * 0.009) * sr)).exp();
        let pitch_decay = (-1.0 / ((self.pitch_decay_ms * 0.001) * sr).max(1.0)).exp();
        let snare_decay = (-1.0 / ((0.06 + self.decay_s * 0.35) * sr)).exp();

        // Precompute mode strike gains, f64 physical-time decay radii, and steady-state
        // resonator poles once per block (zero per-sample powf/exp, sample-rate invariant T60).
        let mut mode_gain = [0.0f64; NUM_MODES];
        let mut mode_ratio = [1.0f64; NUM_MODES];
        let mut mode_r = [0.0f64; NUM_MODES];
        let mut mode_a2 = [0.0f64; NUM_MODES];
        let mut mode_a1_base = [0.0f64; NUM_MODES];
        let max_fk = sr64 * 0.44;
        let two_pi_over_sr = std::f64::consts::TAU / sr64;
        let gain_floor = 6.907_755_278_982_137_f64 / (0.5 * sr64);
        for k in 0..NUM_MODES {
            let harm = (k + 1) as f64;
            let mem = f64::from(MEMBRANE_RATIOS[k]);
            let inharm = f64::from(self.inharmonic);
            mode_ratio[k] = if inharm <= 1.0 {
                harm + (mem - harm) * inharm
            } else {
                mem + (mem.powf(1.35) - mem) * (inharm - 1.0)
            };
            let pos_w = if MODE_IS_RADIAL[k] {
                1.0 - 0.65 * f64::from(self.strike_pos)
            } else {
                0.15 + 0.95 * f64::from(self.strike_pos)
            };
            let bright_w = (1.0 / mode_ratio[k]).powf(1.6 - 1.15 * f64::from(self.hardness));
            let mode_t60 = (f64::from(self.decay_s) / mode_ratio[k].powf(1.15)).max(0.005);
            let r = (-6.907_755_278_982_137_f64 / (mode_t60 * sr64).max(8.0))
                .exp()
                .min(1.0 - 1e-12);
            mode_r[k] = r;
            mode_a2[k] = r * r;
            mode_gain[k] = pos_w * bright_w * (1.0 - r).max(gain_floor) * 6.0;
            let fk = (f64::from(self.pitch_hz) * mode_ratio[k]).min(max_fk);
            mode_a1_base[k] = -2.0 * r * (two_pi_over_sr * fk).cos();
        }

        // A fixed-duration impact contributes sr samples per second. Their
        // coherent pressure sums linearly, but independent noise adds in power.
        // Normalize before the modes and nonlinear drive, preserving the 48 kHz mix.
        let dt = REFERENCE_RATE / sr;
        let pressure = 0.35 * dt;
        let roughness = 0.65 * dt.sqrt();
        let level_drive = self.level * 1.4;
        let pitch_drop_oct = self.pitch_drop / 12.0;

        for i in 0..frames {
            // Nested if required: manifold-blood does not lower let-chains.
            #[allow(clippy::collapsible_if)]
            if let Some(trig) = trigger {
                if i < trig.len() {
                    let t = if trig[i].is_finite() { trig[i] } else { 0.0 };
                    if t > 0.5 && self.prev_cv_trig <= 0.5 {
                        self.strike(1.0);
                    }
                    self.prev_cv_trig = t;
                }
            }
            let ext_exc = if let Some([el, er]) = exciter {
                let a = if i < el.len() { el[i] } else { 0.0 };
                let b = if i < er.len() { er[i] } else { 0.0 };
                let m = 0.5 * (a + b);
                if m.is_finite() {
                    f64::from(m.clamp(-2.0, 2.0)) * 0.35
                } else {
                    0.0
                }
            } else {
                0.0
            };
            if ext_exc.abs() > 1e-6 {
                self.quiet_samples = 0;
            }
            if ext_exc.abs() <= 1e-6
                && self.exciter_env <= 1e-7
                && self.snare_env <= 1e-7
                && self.quiet_samples >= sleep_threshold
            {
                ol[i] = 0.0;
                or[i] = 0.0;
                continue;
            }

            let exc = ext_exc
                + if self.exciter_env > 1e-7 {
                    let n = self.next_noise();
                    let v =
                        f64::from(self.exciter_env * (pressure + roughness * n * self.hardness));
                    self.exciter_env *= exc_decay;
                    if self.exciter_env <= 1e-7 {
                        self.exciter_env = 0.0;
                    }
                    v
                } else {
                    self.exciter_env = 0.0;
                    0.0
                };

            let pitch_moving = self.pitch_env > 1e-5 && pitch_drop_oct.abs() > 1e-5;
            let f0 = if pitch_moving {
                f64::from(
                    self.pitch_hz
                        * manifold_node::dsp_math::fast_exp2(pitch_drop_oct * self.pitch_env),
                )
            } else {
                f64::from(self.pitch_hz)
            };
            self.pitch_env *= pitch_decay;
            if self.pitch_env <= 1e-7 {
                self.pitch_env = 0.0;
            }

            let mut sum_l = 0.0f64;
            let mut sum_r = 0.0f64;
            let spread_half = 0.5 * f64::from(self.stereo_spread);
            for k in 0..NUM_MODES {
                let a1 = if pitch_moving {
                    let fk = (f0 * mode_ratio[k]).min(max_fk);
                    -2.0 * mode_r[k] * (two_pi_over_sr * fk).cos()
                } else {
                    mode_a1_base[k]
                };
                let m = &mut self.modes[k];
                let mut y = exc * mode_gain[k] - a1 * m.y1 - mode_a2[k] * m.y2;
                if y.abs() < 1e-30 {
                    y = 0.0;
                }
                m.y2 = m.y1;
                m.y1 = y;
                // Alternating stereo spatial spread on higher overtones
                // (default 0.24 => legacy 0.62 / 0.38; 0.0 => exact mono)
                let pan = if k == 0 {
                    0.5
                } else if k % 2 == 0 {
                    0.5 + spread_half
                } else {
                    0.5 - spread_half
                };
                sum_l += y * pan;
                sum_r += y * (1.0 - pan);
            }

            // Snare wire rattle (bandpassed noise excited by membrane energy, isolated PRNG stream)
            if self.snare_buzz > 1e-4 && (self.snare_env > 1e-7 || self.snare_bp_z1.abs() > 1e-7) {
                let raw_snare = if self.snare_env > 1e-7 {
                    self.next_snare_noise() * self.snare_env * self.snare_buzz
                } else {
                    0.0
                };
                let mut y = raw_snare * self.snare_gain + self.snare_a1 * self.snare_bp_z1
                    - self.snare_a2 * self.snare_bp_z2;
                y = manifold_node::dsp_math::flush_denormal(y);
                self.snare_bp_z2 = self.snare_bp_z1;
                self.snare_bp_z1 = y;
                sum_l += f64::from(y * 0.85);
                sum_r += f64::from(y * 0.85);
            }
            self.snare_env *= snare_decay;
            if self.snare_env <= 1e-7 {
                self.snare_env = 0.0;
            }

            let l = manifold_node::dsp_math::fast_tanh((sum_l as f32) * level_drive);
            let r = manifold_node::dsp_math::fast_tanh((sum_r as f32) * level_drive);
            ol[i] = l;
            or[i] = r;

            // Per-sample sleep accounting keeps quiet entry and PRNG state bit-identical
            // across arbitrary callback block partitions.
            let sample_peak = l.abs().max(r.abs());
            if self.exciter_env <= 1e-7 && self.snare_env <= 1e-7 && sample_peak <= 1e-7 {
                self.quiet_samples = self.quiet_samples.saturating_add(1);
                if self.quiet_samples == sleep_threshold {
                    self.modes = [ModeRes::default(); NUM_MODES];
                    self.snare_bp_z1 = 0.0;
                    self.snare_bp_z2 = 0.0;
                    self.exciter_env = 0.0;
                    self.pitch_env = 0.0;
                    self.snare_env = 0.0;
                }
            } else {
                self.quiet_samples = 0;
            }
        }
    }
}

#[cfg(test)]
mod levels;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn membrane_drum_strikes_and_decays_cleanly() {
        let mut d = MembraneDrum::new(48_000.0);
        d.set_parameter(PARAM_DECAY_S, 0.25);
        d.strike(1.0);
        let mut ol = vec![0.0f32; 24_000];
        let mut or = vec![0.0f32; 24_000];
        d.process_planar([&mut ol, &mut or]);
        let attack_pk = ol[..2048].iter().map(|v| v.abs()).fold(0.0f32, f32::max);
        let tail_pk = ol[20_000..].iter().map(|v| v.abs()).fold(0.0f32, f32::max);
        assert!(
            attack_pk > 0.2,
            "expected strong drum attack, got {attack_pk}"
        );
        assert!(
            tail_pk < attack_pk * 0.15,
            "expected decay, tail={tail_pk} vs attack={attack_pk}"
        );
    }

    #[test]
    fn reset_reseeds_rng_for_bit_exact_replay_and_note_on_id_excites_drum() {
        let mut a = MembraneDrum::new(48_000.0);
        let mut b = MembraneDrum::new(48_000.0);
        a.set_parameter(PARAM_SNARE_BUZZ, 0.7);
        b.set_parameter(PARAM_SNARE_BUZZ, 0.7);
        a.strike(1.0);
        let (mut wl, mut wr) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        a.process_planar([&mut wl, &mut wr]);

        a.reset();
        a.send_event(EventKind::NoteOnId {
            channel: 0,
            note: 48,
            note_id: 9,
            velocity: 0.85,
        });
        b.send_event(EventKind::NoteOnId {
            channel: 0,
            note: 48,
            note_id: 9,
            velocity: 0.85,
        });
        let (mut al, mut ar) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        let (mut bl, mut br) = (vec![0.0f32; 4096], vec![0.0f32; 4096]);
        a.process_planar([&mut al, &mut ar]);
        b.process_planar([&mut bl, &mut br]);
        let peak = al.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
        assert!(peak > 0.2, "NoteOnId must excite MembraneDrum, peak={peak}");
        assert_eq!(al, bl, "MembraneDrum left channel diverged after reset");
        assert_eq!(ar, br, "MembraneDrum right channel diverged after reset");
    }

    #[test]
    fn membrane_decay_matches_physical_t60_at_48k_and_96k_and_is_block_partition_invariant() {
        let proj_mag = |samples: &[f32], sr: f64, freq: f64| -> f64 {
            let mut re = 0.0_f64;
            let mut im = 0.0_f64;
            for (k, &s) in samples.iter().enumerate() {
                let a = std::f64::consts::TAU * freq * k as f64 / sr;
                re += f64::from(s) * a.cos();
                im -= f64::from(s) * a.sin();
            }
            (re * re + im * im).sqrt()
        };

        // 1) Physical T60 accuracy across 48 kHz and 96 kHz (previously capped at ~0.48s / 0.24s)
        for &sr in &[48_000.0_f32, 96_000.0] {
            for &req_decay in &[0.15_f32, 0.45, 1.0, 4.0] {
                let mut d = MembraneDrum::new(sr);
                d.set_parameter(PARAM_PITCH_HZ, 250.0);
                d.set_parameter(PARAM_DECAY_S, req_decay);
                d.set_parameter(PARAM_PITCH_DROP, 0.0);
                d.set_parameter(PARAM_HARDNESS, 1.0);
                d.set_parameter(PARAM_SNARE_BUZZ, 0.0);
                d.set_parameter(PARAM_LEVEL, 0.2); // linear region below soft-clip knee
                d.strike(0.5);

                let total = (sr * 0.25) as usize;
                let (mut ol, mut or) = (vec![0.0_f32; total], vec![0.0_f32; total]);
                d.process_planar([&mut ol, &mut or]);

                let w_len = (sr * 0.04) as usize;
                let s1 = (sr * 0.05) as usize;
                let s2 = (sr * 0.15) as usize;
                let m1 = proj_mag(&ol[s1..s1 + w_len], f64::from(sr), 250.0);
                let m2 = proj_mag(&ol[s2..s2 + w_len], f64::from(sr), 250.0);
                assert!(m1 > 0.0 && m2 > 0.0 && m1 > m2);
                let db_drop = 20.0 * (m1 / m2).log10();
                let est_t60 = 60.0 * 0.1 / db_drop;
                let rel_err = (est_t60 - f64::from(req_decay)).abs() / f64::from(req_decay);
                assert!(
                    rel_err < 0.05,
                    "O13 T60 regression: sr={sr} req={req_decay}s est={est_t60:.4}s (rel_err={rel_err:.4})"
                );
            }
        }

        // 2) Block-size invariance: 16-frame vs 127-frame chunks across two hits 5 seconds apart
        let sr = 48_000.0_f32;
        let gap = (sr as usize) * 5;
        let hit_len = 4096usize;
        let run_chunked = |chunk: usize| -> (Vec<f32>, Vec<f32>) {
            let mut d = MembraneDrum::new(sr);
            d.set_parameter(PARAM_DECAY_S, 0.25);
            d.set_parameter(PARAM_SNARE_BUZZ, 0.5);
            d.strike(1.0);
            let mut hit1 = vec![0.0_f32; hit_len];
            let mut scratch = vec![0.0_f32; hit_len];
            let mut pos = 0;
            while pos < hit_len {
                let n = chunk.min(hit_len - pos);
                d.process_planar([&mut hit1[pos..pos + n], &mut scratch[pos..pos + n]]);
                pos += n;
            }
            let rem = gap - hit_len;
            let mut tmp_l = vec![0.0_f32; chunk];
            let mut tmp_r = vec![0.0_f32; chunk];
            let mut done = 0;
            while done < rem {
                let n = chunk.min(rem - done);
                d.process_planar([&mut tmp_l[..n], &mut tmp_r[..n]]);
                done += n;
            }
            d.strike(1.0);
            let mut hit2 = vec![0.0_f32; hit_len];
            pos = 0;
            while pos < hit_len {
                let n = chunk.min(hit_len - pos);
                d.process_planar([&mut hit2[pos..pos + n], &mut scratch[pos..pos + n]]);
                pos += n;
            }
            (hit1, hit2)
        };

        let (h1_16, h2_16) = run_chunked(16);
        let (h1_127, h2_127) = run_chunked(127);
        assert_eq!(
            h1_16, h1_127,
            "O13 first hit diverged between 16 and 127 frame chunks"
        );
        assert_eq!(
            h2_16, h2_127,
            "O13 second hit after 5s diverged between 16 and 127 frame chunks"
        );
    }

    #[test]
    fn pitch_track_off_preserves_pitch_hz_on_midi_strikes() {
        let mut d = MembraneDrum::new(48_000.0);
        assert!(d.set_parameter(PARAM_PITCH_HZ, 234.5));
        assert!(d.set_parameter(PARAM_PITCH_TRACK, 0.0));
        d.send_event(EventKind::NoteOn {
            channel: 0,
            note: 36,
            velocity: 100,
        });
        assert!((d.target_parameter(PARAM_PITCH_HZ).unwrap() - 234.5).abs() < 1e-4);
        d.send_event(EventKind::NoteOnId {
            channel: 0,
            note: 72,
            velocity: 0.8,
            note_id: 7,
        });
        assert!((d.target_parameter(PARAM_PITCH_HZ).unwrap() - 234.5).abs() < 1e-4);
        let mut out_l = [0.0_f32; 64];
        let mut out_r = [0.0_f32; 64];
        d.process_planar([&mut out_l, &mut out_r]);
        assert!(out_l.iter().any(|s| s.abs() > 1e-4));

        assert!(d.set_parameter(PARAM_PITCH_TRACK, 1.0));
        d.send_event(EventKind::NoteOn {
            channel: 0,
            note: 69,
            velocity: 100,
        });
        assert!((d.target_parameter(PARAM_PITCH_HZ).unwrap() - 440.0).abs() < 1e-3);
    }

    #[test]
    fn stereo_spread_zero_produces_bit_exact_mono_and_default_keeps_stereo_spread() {
        let mut mono = MembraneDrum::new(48_000.0);
        assert!(mono.set_parameter(PARAM_STEREO_SPREAD, 0.0));
        assert_eq!(mono.target_parameter(PARAM_STEREO_SPREAD), Some(0.0));
        mono.strike(1.0);
        let (mut ml, mut mr) = (vec![0.0_f32; 4096], vec![0.0_f32; 4096]);
        mono.process_planar([&mut ml, &mut mr]);
        assert!(ml.iter().any(|v| v.abs() > 0.1));
        assert_eq!(ml, mr, "stereoSpread=0.0 must yield bit-exact mono L==R");

        let mut wide = MembraneDrum::new(48_000.0);
        assert!((wide.target_parameter(PARAM_STEREO_SPREAD).unwrap() - 0.24).abs() < 1e-6);
        wide.strike(1.0);
        let (mut wl, mut wr) = (vec![0.0_f32; 4096], vec![0.0_f32; 4096]);
        wide.process_planar([&mut wl, &mut wr]);
        let max_side = wl
            .iter()
            .zip(wr.iter())
            .map(|(l, r)| (l - r).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_side > 1e-3,
            "default stereoSpread=0.24 must retain stereo overtone spread, got {max_side}"
        );
    }
}
