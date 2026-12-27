//! Physical-modeling Helmholtz stick-slip bowed string waveguide (`manifold/bowed-string`).
//!
//! Splits the string into nut-side and bridge-side waveguides around `bowPosition`,
//! applies Julius Smith's nonlinear stick-slip bow-hair friction table (`bowForce`,
//! `bowVelocity`), bridge loss filtering, wooden violin/cello body resonance, and
//! expressive vibrato. Plays via MIDI NoteOn/NoteOff or continuous bow velocity!

use std::f32::consts::PI;

use manifold_node::{Decimator2x, EventKind};

pub const PARAM_FREQ_HZ: u32 = 0;
pub const PARAM_BOW_FORCE: u32 = 1; // 0.5..8.0 (stick-slip friction slope)
pub const PARAM_BOW_VELOCITY: u32 = 2; // 0..1 continuous bow speed
pub const PARAM_BOW_POSITION: u32 = 3; // 0.05..0.45 (bridge -> fingerboard)
pub const PARAM_BRIGHTNESS: u32 = 4; // 0..1 string damping
pub const PARAM_BODY_RESONANCE: u32 = 5; // 0..1 wooden body formant mix
pub const PARAM_VIBRATO_RATE: u32 = 6; // 0.5..10 Hz
pub const PARAM_VIBRATO_DEPTH: u32 = 7; // 0..1 (semitones)
pub const PARAM_LEVEL: u32 = 8;

const MIN_DELAY_FREQ_HZ: f32 = 20.0;

struct FracDelay {
    buf: Vec<f32>,
    mask: usize,
    write: usize,
}

impl FracDelay {
    fn new(cap: usize) -> Self {
        let len = cap.max(64).next_power_of_two();
        Self {
            buf: vec![0.0; len],
            mask: len - 1,
            write: 0,
        }
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.write = 0;
    }

    #[inline]
    fn write_sample(&mut self, x: f32) {
        self.buf[self.write] = x;
        self.write = (self.write + 1) & self.mask;
    }

    #[inline]
    fn read(&self, delay: f32) -> f32 {
        let d = delay.clamp(2.0, (self.mask - 3) as f32);
        let i = d.floor() as usize;
        let frac = d - i as f32;
        let p0 = self.write.wrapping_sub(i.wrapping_sub(1)) & self.mask;
        let p1 = self.write.wrapping_sub(i) & self.mask;
        let p2 = self.write.wrapping_sub(i + 1) & self.mask;
        let p3 = self.write.wrapping_sub(i + 2) & self.mask;
        let y0 = self.buf[p0];
        let y1 = self.buf[p1];
        let y2 = self.buf[p2];
        let y3 = self.buf[p3];
        let c0 = y1;
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * frac + c2) * frac + c1) * frac + c0
    }
}

#[derive(Clone, Copy)]
struct BodyResonator {
    b0: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl BodyResonator {
    fn new(sr: f32, freq: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * freq.clamp(80.0, sr * 0.42) / sr;
        let (s, c) = w0.sin_cos();
        let alpha = s / (2.0 * q);
        let inv = 1.0 / (1.0 + alpha);
        Self {
            b0: alpha * inv,
            b2: -alpha * inv,
            a1: (-2.0 * c) * inv,
            a2: (1.0 - alpha) * inv,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    fn flush_denormals(&mut self) {
        self.z1 = manifold_node::dsp_math::flush_denormal(self.z1);
        self.z2 = manifold_node::dsp_math::flush_denormal(self.z2);
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = -self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

pub struct BowedString {
    sample_rate: f32,
    freq_hz: f32,
    bow_force: f32,
    bow_velocity: f32,
    bow_position: f32,
    brightness: f32,
    body_resonance: f32,
    vibrato_rate: f32,
    vibrato_depth: f32,
    level: f32,

    nut: FracDelay,
    bridge: FracDelay,
    max_total_delay: f32,
    bridge_lp: f32,
    dc_x1: f32,
    dc_y1: f32,
    dc_r: f32,
    out_dc_x: [f32; 2],
    out_dc_y: [f32; 2],
    out_dc_r: f32,
    body_a: BodyResonator, // ~280 Hz air cavity
    body_b: BodyResonator, // ~510 Hz main wood
    body_c: BodyResonator, // ~1450 Hz bridge hill
    decimator: Decimator2x,
    vib_phase: f32,
    gate_env: f32,
    midi_gate: bool,
    active_note: Option<u8>,
    midi_vel: f32,
    rng: u32,
    quiet_samples: usize,
}

impl BowedString {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let sr2 = sr * 2.0;
        let delay_cap = ((sr2 / MIN_DELAY_FREQ_HZ).ceil() as usize + 64).max(4096);
        let delay_len = delay_cap.max(64).next_power_of_two();
        let max_total_delay = (delay_len - 17) as f32;
        let out_dc_r = (-2.0 * PI * 12.0 / sr).exp().clamp(0.95, 0.9999);
        Self {
            sample_rate: sr,
            freq_hz: 220.0,
            bow_force: 3.2,
            bow_velocity: 0.55,
            bow_position: 0.14,
            brightness: 0.65,
            body_resonance: 0.55,
            vibrato_rate: 5.4,
            vibrato_depth: 0.18,
            level: 0.5,
            nut: FracDelay::new(delay_cap),
            bridge: FracDelay::new(delay_cap),
            max_total_delay,
            bridge_lp: 0.0,
            dc_x1: 0.0,
            dc_y1: 0.0,
            dc_r: 1.0 - (2.0 * PI * 15.0 / sr2).min(0.05),
            out_dc_x: [0.0; 2],
            out_dc_y: [0.0; 2],
            out_dc_r,
            body_a: BodyResonator::new(sr2, 280.0, 5.5),
            body_b: BodyResonator::new(sr2, 510.0, 4.5),
            body_c: BodyResonator::new(sr2, 1_450.0, 3.8),
            decimator: Decimator2x::new(),
            vib_phase: 0.0,
            gate_env: 0.0,
            midi_gate: false,
            active_note: None,
            midi_vel: 0.85,
            rng: 0x9E37_79B9,
            quiet_samples: (sr * 0.5) as usize,
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            PARAM_FREQ_HZ => self.freq_hz = value.clamp(32.0, 4_200.0),
            PARAM_BOW_FORCE => self.bow_force = value.clamp(0.5, 8.0),
            PARAM_BOW_VELOCITY => self.bow_velocity = value.clamp(0.0, 1.0),
            PARAM_BOW_POSITION => self.bow_position = value.clamp(0.05, 0.45),
            PARAM_BRIGHTNESS => self.brightness = value.clamp(0.0, 1.0),
            PARAM_BODY_RESONANCE => self.body_resonance = value.clamp(0.0, 1.0),
            PARAM_VIBRATO_RATE => self.vibrato_rate = value.clamp(0.5, 10.0),
            PARAM_VIBRATO_DEPTH => self.vibrato_depth = value.clamp(0.0, 1.0),
            PARAM_LEVEL => self.level = value.clamp(0.0, 1.5),
            _ => return false,
        }
        true
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            PARAM_FREQ_HZ => self.freq_hz,
            PARAM_BOW_FORCE => self.bow_force,
            PARAM_BOW_VELOCITY => self.bow_velocity,
            PARAM_BOW_POSITION => self.bow_position,
            PARAM_BRIGHTNESS => self.brightness,
            PARAM_BODY_RESONANCE => self.body_resonance,
            PARAM_VIBRATO_RATE => self.vibrato_rate,
            PARAM_VIBRATO_DEPTH => self.vibrato_depth,
            PARAM_LEVEL => self.level,
            _ => return None,
        })
    }

    /// Returns the `manifold-node-v1` sentinel `u32::MAX` for no known upper bound.
    /// The bow stops driving the string after release, but the waveguide can
    /// keep ringing for many seconds. Its silence detector retires it by level.
    pub fn tail_samples(&self) -> u32 {
        u32::MAX
    }

    pub fn send_event(&mut self, event: EventKind) {
        match event {
            EventKind::NoteOn { note, velocity, .. } => {
                if velocity == 0 {
                    if self.active_note == Some(note) {
                        self.midi_gate = false;
                        self.active_note = None;
                    }
                } else {
                    self.freq_hz =
                        (440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)).clamp(32.0, 4_200.0);
                    self.midi_vel = (velocity as f32 / 127.0).clamp(0.1, 1.0);
                    self.midi_gate = true;
                    self.active_note = Some(note);
                }
            }
            EventKind::NoteOff { note, .. } => {
                if self.active_note == Some(note) {
                    self.midi_gate = false;
                    self.active_note = None;
                }
            }
            EventKind::NoteOnId { note, velocity, .. } => {
                if !velocity.is_finite() || velocity <= 0.0 {
                    if self.active_note == Some(note) {
                        self.midi_gate = false;
                        self.active_note = None;
                    }
                } else {
                    self.freq_hz =
                        (440.0 * 2.0_f32.powf((note as f32 - 69.0) / 12.0)).clamp(32.0, 4_200.0);
                    self.midi_vel = velocity.clamp(0.1, 1.0);
                    self.midi_gate = true;
                    self.active_note = Some(note);
                }
            }
            EventKind::NoteOffId { note, .. } => {
                if self.active_note == Some(note) {
                    self.midi_gate = false;
                    self.active_note = None;
                }
            }
            EventKind::AllNotesOff => {
                self.midi_gate = false;
                self.active_note = None;
            }
            EventKind::ControlChange { controller, .. } => {
                if controller == 123 {
                    self.midi_gate = false;
                    self.active_note = None;
                } else if controller == 120 {
                    self.reset();
                }
            }
            EventKind::Panic => {
                self.reset();
            }
            _ => {}
        }
    }

    pub fn reset(&mut self) {
        self.nut.reset();
        self.bridge.reset();
        self.bridge_lp = 0.0;
        self.dc_x1 = 0.0;
        self.dc_y1 = 0.0;
        self.out_dc_x = [0.0; 2];
        self.out_dc_y = [0.0; 2];
        self.body_a.reset();
        self.body_b.reset();
        self.body_c.reset();
        self.decimator.reset();
        self.vib_phase = 0.0;
        self.gate_env = 0.0;
        self.midi_gate = false;
        self.active_note = None;
        self.midi_vel = 0.85;
        self.rng = 0x9E37_79B9;
        self.quiet_samples = (self.sample_rate * 0.5) as usize;
    }

    #[inline]
    fn bow_table(delta_v: f32, slope: f32) -> f32 {
        // Julius Smith's STK Friedlander bow reflection curve
        let x = (delta_v * slope).abs() + 0.75;
        let r = 1.0 / (x * x * x * x);
        r.clamp(0.01, 0.98)
    }

    pub fn process_planar(&mut self, output: [&mut [f32]; 2]) {
        self.process_planar_ext(None, None, None, None, output);
    }

    pub fn process_planar_ext(
        &mut self,
        exciter: Option<[&[f32]; 2]>,
        gate_cv: Option<&[f32]>,
        pitch_hz_cv: Option<&[f32]>,
        pressure_cv: Option<&[f32]>,
        output: [&mut [f32]; 2],
    ) {
        let frames = output[0].len();
        let [ol, or] = output;
        let sr = self.sample_rate;
        let sr2 = sr * 2.0;
        let vib_inc = 2.0 * PI * self.vibrato_rate / sr;
        let atk = 1.0 - (-1.0 / (0.045 * sr)).exp();
        let rel = 1.0 - (-1.0 / (0.14 * sr)).exp();
        let lp_alpha_1x = (0.18 + 0.74 * self.brightness).clamp(0.1, 0.95);
        // Equivalent 1-pole bridge damping cutoff at 2x internal waveguide rate.
        let lp_b = (1.0 - lp_alpha_1x).sqrt();
        let lp_alpha = 1.0 - lp_b;
        let midi_target_gate = if self.midi_gate { self.midi_vel } else { 0.0 };
        let sleep_threshold = (sr * 0.25) as usize;

        if exciter.is_none()
            && gate_cv.is_none()
            && midi_target_gate <= 1e-6
            && self.gate_env <= 1e-6
            && self.quiet_samples >= sleep_threshold
        {
            ol.fill(0.0);
            or.fill(0.0);
            return;
        }

        let mut block_peak = 0.0f32;
        let mut max_target_gate = midi_target_gate;
        for i in 0..frames {
            let cv_gate = if let Some(g) = gate_cv {
                let v = if i < g.len() { g[i] } else { 0.0 };
                if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let target_gate = midi_target_gate.max(cv_gate);
            max_target_gate = max_target_gate.max(target_gate);
            let env_c = if target_gate > self.gate_env {
                atk
            } else {
                rel
            };
            self.gate_env += (target_gate - self.gate_env) * env_c;

            let ext_in = if let Some([el, er]) = exciter {
                let l = if i < el.len() { el[i] } else { 0.0 };
                let r = if i < er.len() { er[i] } else { 0.0 };
                let m = 0.5 * (l + r);
                if m.is_finite() {
                    m.clamp(-2.0, 2.0)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            if ext_in.abs() > 1e-5 {
                self.quiet_samples = 0;
            }

            let base_freq = if let Some(p) = pitch_hz_cv {
                let v = if i < p.len() { p[i] } else { 0.0 };
                if v.is_finite() && v > 20.0 {
                    v.clamp(32.0, 4_200.0)
                } else {
                    self.freq_hz
                }
            } else {
                self.freq_hz
            };
            let bow_force = if let Some(p) = pressure_cv {
                let v = if i < p.len() { p[i] } else { 0.0 };
                if v.is_finite() {
                    (self.bow_force * (0.25 + v.clamp(0.0, 2.0))).clamp(0.5, 8.0)
                } else {
                    self.bow_force
                }
            } else {
                self.bow_force
            };

            self.vib_phase += vib_inc;
            if self.vib_phase >= 2.0 * PI {
                self.vib_phase -= 2.0 * PI;
            }
            let vib_mul = if self.vibrato_depth > 1e-4 {
                manifold_node::dsp_math::fast_exp2(
                    (self.vib_phase.sin() * self.vibrato_depth * 0.5) / 12.0,
                )
            } else {
                1.0
            };
            let f0 = (base_freq * vib_mul).max(30.0);
            // The two delay lines and bridge lowpass form one round trip at 2x rate.
            // Compensate the filter phase in samples. Shortening the whole period
            // by a fixed fraction would transpose the fundamental in the bass.
            let w0 = (2.0 * PI * f0 / sr2).clamp(1e-4, PI * 0.9);
            let (sin_w, cos_w) = w0.sin_cos();
            let lp_delay = ((lp_b * sin_w).atan2(1.0 - lp_b * cos_w) / w0).clamp(0.0, 8.0);
            let total_delay = (sr2 / f0 - lp_delay + 0.04).clamp(16.0, self.max_total_delay);
            let d_bridge = (total_delay * self.bow_position).max(4.0);
            let d_nut = (total_delay - d_bridge).max(4.0);
            let bow_v = self.bow_velocity * self.gate_env * 0.32;

            // Step the nonlinear stick-slip waveguide + body + output soft-clip at 2x rate
            // and decimate with a 110 dB Kaiser half-band FIR to suppress high-register aliasing.
            let mut sub = [[0.0f32; 2]; 2];
            for slot in &mut sub {
                let mut r = self.rng;
                r ^= r << 13;
                r ^= r >> 17;
                r ^= r << 5;
                self.rng = r;
                let rosin = ((r as f32 / u32::MAX as f32) - 0.5) * 0.004;

                let nut_out = -self.nut.read(d_nut);
                let bridge_raw = self.bridge.read(d_bridge);
                self.bridge_lp += (bridge_raw - self.bridge_lp) * lp_alpha;
                let bridge_out = -self.bridge_lp * 0.992;

                let string_vel = nut_out + bridge_out;
                let delta_v = bow_v - string_vel + rosin * self.gate_env;
                let new_vel = delta_v * Self::bow_table(delta_v, bow_force) + ext_in * 0.25;

                self.nut
                    .write_sample((bridge_out + new_vel).clamp(-2.0, 2.0));
                self.bridge
                    .write_sample((nut_out + new_vel).clamp(-2.0, 2.0));

                let raw = bridge_out;
                let dc = raw - self.dc_x1 + self.dc_r * self.dc_y1;
                self.dc_x1 = raw;
                self.dc_y1 = dc;

                let body = self.body_a.process(dc) * 1.4
                    + self.body_b.process(dc) * 1.1
                    + self.body_c.process(dc) * 0.7;
                let mixed = dc * (1.0 - 0.5 * self.body_resonance) + body * self.body_resonance;
                let out_s = manifold_node::dsp_math::fast_tanh(mixed * self.level * 1.8);
                let out_r = manifold_node::dsp_math::fast_tanh(
                    out_s * 0.94 + body * self.body_resonance * 0.14 * self.level,
                );
                *slot = [out_s, out_r];
            }
            let [out_s, out_r] = self.decimator.process(sub);
            let yl = out_s - self.out_dc_x[0] + self.out_dc_r * self.out_dc_y[0];
            self.out_dc_x[0] = out_s;
            self.out_dc_y[0] = yl;
            let yr = out_r - self.out_dc_x[1] + self.out_dc_r * self.out_dc_y[1];
            self.out_dc_x[1] = out_r;
            self.out_dc_y[1] = yr;
            ol[i] = yl;
            or[i] = yr;
            block_peak = block_peak.max(yl.abs()).max(yr.abs());
        }
        self.bridge_lp = manifold_node::dsp_math::flush_denormal(self.bridge_lp);
        self.dc_y1 = manifold_node::dsp_math::flush_denormal(self.dc_y1);
        self.out_dc_y[0] = manifold_node::dsp_math::flush_denormal(self.out_dc_y[0]);
        self.out_dc_y[1] = manifold_node::dsp_math::flush_denormal(self.out_dc_y[1]);
        self.body_a.flush_denormals();
        self.body_b.flush_denormals();
        self.body_c.flush_denormals();
        if max_target_gate <= 1e-6 && block_peak <= 1e-6 {
            self.quiet_samples = self.quiet_samples.saturating_add(frames);
            if self.quiet_samples >= sleep_threshold {
                self.nut.reset();
                self.bridge.reset();
                self.bridge_lp = 0.0;
                self.dc_x1 = 0.0;
                self.dc_y1 = 0.0;
                self.out_dc_x = [0.0; 2];
                self.out_dc_y = [0.0; 2];
                self.body_a.reset();
                self.body_b.reset();
                self.body_c.reset();
                self.decimator.reset();
                self.gate_env = 0.0;
            }
        } else {
            self.quiet_samples = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bowed_string_sustains_helmholtz_oscillation_on_midi_note() {
        let mut s = BowedString::new(48_000.0);
        s.send_event(EventKind::NoteOn {
            channel: 0,
            note: 69, // A4 440 Hz
            velocity: 110,
        });
        let mut ol = vec![0.0f32; 8192];
        let mut or = vec![0.0f32; 8192];
        s.process_planar([&mut ol, &mut or]);
        let rms: f32 = (ol[4096..].iter().map(|v| v * v).sum::<f32>() / 4096.0).sqrt();
        assert!(
            rms > 0.03 && rms.is_finite(),
            "expected sustained bowed tone, rms={rms}"
        );
    }

    #[test]
    fn bowed_string_panic_silences_immediately_and_reset_is_bit_exact() {
        let mut a = BowedString::new(48_000.0);
        let mut b = BowedString::new(48_000.0);
        a.send_event(EventKind::NoteOn {
            channel: 0,
            note: 64,
            velocity: 115,
        });
        let mut ol = vec![0.0f32; 4096];
        let mut or = vec![0.0f32; 4096];
        a.process_planar([&mut ol, &mut or]);
        let active_rms: f32 = (ol[2048..].iter().map(|v| v * v).sum::<f32>() / 2048.0).sqrt();
        assert!(active_rms > 0.02);

        // Panic kills sustained bow excitation immediately.
        a.send_event(EventKind::Panic);
        let mut pl = vec![0.0f32; 256];
        let mut pr = vec![0.0f32; 256];
        a.process_planar([&mut pl, &mut pr]);
        assert!(
            pl.iter().chain(pr.iter()).all(|&v| v == 0.0),
            "Panic must silence BowedString immediately"
        );

        // Reset restores rng, vib_phase, and waveguides for bit-exact replay vs fresh instance.
        a.reset();
        a.send_event(EventKind::NoteOn {
            channel: 0,
            note: 69,
            velocity: 100,
        });
        b.send_event(EventKind::NoteOn {
            channel: 0,
            note: 69,
            velocity: 100,
        });
        let mut al = vec![0.0f32; 2048];
        let mut ar = vec![0.0f32; 2048];
        let mut bl = vec![0.0f32; 2048];
        let mut br = vec![0.0f32; 2048];
        a.process_planar([&mut al, &mut ar]);
        b.process_planar([&mut bl, &mut br]);
        assert_eq!(
            al, bl,
            "reset left channel must match fresh instance bit-for-bit"
        );
        assert_eq!(
            ar, br,
            "reset right channel must match fresh instance bit-for-bit"
        );
    }

    #[test]
    fn post_clip_dc_is_blocked_at_high_freq_and_level() {
        let sr = 48_000.0;
        let mut s = BowedString::new(sr);
        s.send_event(EventKind::NoteOn {
            channel: 0,
            note: 69,
            velocity: 127,
        });
        assert!(s.set_parameter(PARAM_FREQ_HZ, 3047.68));
        assert!(s.set_parameter(PARAM_BOW_FORCE, 1.051));
        assert!(s.set_parameter(PARAM_BOW_VELOCITY, 0.85));
        assert!(s.set_parameter(PARAM_LEVEL, 1.243));
        let n = 24_000;
        let (mut ol, mut or) = (vec![0.0f32; n], vec![0.0f32; n]);
        s.process_planar([&mut ol, &mut or]);
        let tail_l = &ol[12_000..];
        let tail_r = &or[12_000..];
        let mean_l = tail_l.iter().copied().sum::<f32>() / tail_l.len() as f32;
        let mean_r = tail_r.iter().copied().sum::<f32>() / tail_r.len() as f32;
        assert!(
            mean_l.abs() < 0.02 && mean_r.abs() < 0.02,
            "BowedString post-clip DC too high: mean_l={mean_l}, mean_r={mean_r}"
        );
    }

    #[test]
    fn bass_round_trip_stays_in_tune_across_rates_and_velocities() {
        // A 5% frequency bound lets a 44-cent error pass. Compare actual cycles
        // after the attack, independently of the reported frequency parameter.
        for (rate, note, velocity) in [
            (44_100, 24, 110),
            (48_000, 27, 64),
            (96_000, 32, 127),
            (192_000, 36, 110),
            (48_000, 69, 110),
        ] {
            let mut s = BowedString::new(rate as f32);
            assert!(s.set_parameter(PARAM_VIBRATO_DEPTH, 0.0));
            assert!(s.set_parameter(PARAM_BODY_RESONANCE, 0.0));
            s.send_event(EventKind::NoteOn {
                channel: 0,
                note,
                velocity,
            });
            let mut left = vec![0.0; rate];
            let mut right = vec![0.0; rate];
            s.process_planar([&mut left, &mut right]);
            let tail = &left[rate / 2..];
            let power = tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32;
            assert!(power.is_finite() && power > 0.02_f32.powi(2));

            let target = 440.0 * 2.0_f64.powf((f64::from(note) - 69.0) / 12.0);
            let period = rate as f64 / target;
            // Find the lag minimizing squared difference over the same window
            // for every candidate. The search spans a semitone on either side.
            let error = |lag: usize| {
                (0..rate / 4)
                    .step_by(rate / 12_000)
                    .map(|i| (tail[i] - tail[i + lag]).powi(2))
                    .sum::<f32>()
            };
            let lag = ((period * 0.94) as usize..=(period * 1.06).ceil() as usize)
                .map(|lag| (lag, error(lag)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap()
                .0;
            let cents = 1200.0 * (period / lag as f64).log2();
            assert!(cents.abs() < 5.0, "MIDI {note} at {rate} Hz: {cents} cents");
        }
    }

    #[test]
    fn low_midi_notes_track_accurate_pitch_at_96khz() {
        let sr = 96_000.0f32;
        for (note, expected_hz) in [(24u8, 32.703f32), (27u8, 38.891f32)] {
            let mut s = BowedString::new(sr);
            assert!(s.set_parameter(PARAM_VIBRATO_DEPTH, 0.0));
            assert!(s.set_parameter(PARAM_BOW_VELOCITY, 0.75));
            s.send_event(EventKind::NoteOn {
                channel: 0,
                note,
                velocity: 120,
            });
            let n = 96_000;
            let (mut ol, mut or) = (vec![0.0f32; n], vec![0.0f32; n]);
            s.process_planar([&mut ol, &mut or]);
            let tail = &ol[48_000..];
            let rms = (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt();
            assert!(rms > 0.02, "note {note} at 96kHz too quiet: rms={rms}");

            // Autocorrelation lag search across 25..75 Hz (lags 1280..3840 at 96 kHz).
            let min_lag = (sr / 75.0) as usize;
            let max_lag = (sr / 25.0) as usize;
            let win = 24_000;
            let mut best_lag = min_lag;
            let mut best_corr = f64::NEG_INFINITY;
            for lag in min_lag..=max_lag {
                let mut sum = 0.0f64;
                for i in (0..win).step_by(4) {
                    sum += f64::from(tail[i]) * f64::from(tail[i + lag]);
                }
                if sum > best_corr {
                    best_corr = sum;
                    best_lag = lag;
                }
            }
            let measured_hz = sr / best_lag as f32;
            let err_ratio = (measured_hz - expected_hz).abs() / expected_hz;
            assert!(
                err_ratio < 0.05,
                "96kHz note {note} expected ~{expected_hz:.2} Hz, got {measured_hz:.2} Hz"
            );
        }
    }

    #[test]
    fn note_on_id_and_note_off_id_excite_and_release_string() {
        let mut s = BowedString::new(48_000.0);
        s.send_event(EventKind::NoteOnId {
            channel: 0,
            note: 69,
            note_id: 42,
            velocity: 0.9,
        });
        let (mut ol, mut or) = (vec![0.0f32; 8192], vec![0.0f32; 8192]);
        s.process_planar([&mut ol, &mut or]);
        let active_rms = (ol[4096..].iter().map(|v| v * v).sum::<f32>() / 4096.0).sqrt();
        assert!(
            active_rms > 0.03,
            "NoteOnId must excite BowedString, got rms={active_rms}"
        );

        s.send_event(EventKind::NoteOffId {
            channel: 0,
            note: 69,
            note_id: 42,
        });
        let (mut rel_l, mut rel_r) = (vec![0.0f32; 48_000], vec![0.0f32; 48_000]);
        s.process_planar([&mut rel_l, &mut rel_r]);
        let tail_rms = (rel_l[40_000..].iter().map(|v| v * v).sum::<f32>() / 8000.0).sqrt();
        assert!(
            tail_rms < active_rms * 0.05,
            "NoteOffId must release BowedString, tail_rms={tail_rms} vs active={active_rms}"
        );
    }
}
