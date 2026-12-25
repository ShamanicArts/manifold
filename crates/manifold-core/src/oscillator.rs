//! Scalar standard-waveform port of the legacy OscillatorNode.

use crate::extended_additive::PreparedRecipe;
use crate::voice::poly_blep;
use std::f64::consts::TAU;

const INV_TAU: f64 = 1.0 / TAU;

#[inline(always)]
fn wrap_tau(mut phase: f64) -> f64 {
    if phase >= TAU {
        phase -= TAU;
        if phase >= TAU {
            phase = phase.rem_euclid(TAU);
        }
    } else if phase < 0.0 {
        phase = phase.rem_euclid(TAU);
    }
    phase
}

#[inline(always)]
fn wrap_unit(mut p: f64) -> f64 {
    if p >= 1.0 {
        p -= 1.0;
        if p >= 1.0 {
            p = p.rem_euclid(1.0);
        }
    } else if p < 0.0 {
        p = p.rem_euclid(1.0);
    }
    p
}

#[inline(always)]
fn poly_blep_f32(t: f32, dt: f32, inv_dt: f32) -> f32 {
    if t < dt {
        let x = t * inv_dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) * inv_dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

#[inline(always)]
fn wrap_unit_f32(mut p: f32) -> f32 {
    if p >= 1.0 {
        p -= 1.0;
    }
    p
}

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
#[inline(always)]
fn poly_blep_v4(
    p: core::arch::wasm32::v128,
    dt: core::arch::wasm32::v128,
    inv_dt: core::arch::wasm32::v128,
) -> core::arch::wasm32::v128 {
    use core::arch::wasm32::*;
    let one = f32x4_splat(1.0);
    let zero = f32x4_splat(0.0);
    let m_lo = f32x4_lt(p, dt);
    let x_lo = f32x4_mul(p, inv_dt);
    let b_lo = f32x4_sub(f32x4_sub(f32x4_add(x_lo, x_lo), f32x4_mul(x_lo, x_lo)), one);
    let hi_edge = f32x4_sub(one, dt);
    let m_hi = f32x4_gt(p, hi_edge);
    let x_hi = f32x4_mul(f32x4_sub(p, one), inv_dt);
    let b_hi = f32x4_add(f32x4_add(f32x4_mul(x_hi, x_hi), f32x4_add(x_hi, x_hi)), one);
    v128_bitselect(b_lo, v128_bitselect(b_hi, zero, m_hi), m_lo)
}

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
#[inline(always)]
fn hsum_v4(v: core::arch::wasm32::v128) -> f32 {
    use core::arch::wasm32::*;
    let shuf = i32x4_shuffle::<2, 3, 0, 1>(v, v);
    let sum2 = f32x4_add(v, shuf);
    let shuf2 = i32x4_shuffle::<1, 0, 3, 2>(sum2, sum2);
    f32x4_extract_lane::<0>(f32x4_add(sum2, shuf2))
}

pub struct Oscillator {
    sample_rate: f64,
    phase: f64,
    waveform: u32,
    pulse_width: f32,
    target_frequency: f32,
    frequency: f32,
    target_amplitude: f32,
    amplitude: f32,
    frequency_smoothing: f32,
    amplitude_smoothing: f32,
    sync_enabled: bool,
    previous_sync_sample: f32,
    noise_state: u32,
    drive: f32,
    drive_shape: u32,
    drive_bias: f32,
    drive_mix: f32,
    retrigger_on_level_rise: bool,
    unison: usize,
    unison_phases: [f64; 8],
    unison_gains: [f32; 8],
    layout_unison: usize,
    detune_cents: f32,
    current_detune_cents: f32,
    spread: f32,
    current_spread: f32,
    detune_smoothing: f32,
    spread_smoothing: f32,
    unison_smoothing: f32,
    has_processed: bool,
    render_mode: u32,
    current_render_mix: f32,
    render_smoothing: f32,
    additive_partials: usize,
    additive_tilt: f32,
    additive_drift: f32,
    additive_recipe: Box<PreparedRecipe>,
    // Cached unison detune multipliers and equal-power pan gains.
    cached_unison_layout: usize,
    cached_detune_cents: f32,
    cached_spread: f32,
    cached_detune_mult: [f64; 8],
    cached_pan_l: [f32; 8],
    cached_pan_r: [f32; 8],
}

impl Oscillator {
    pub fn new(sample_rate: f32, frequency: f32, amplitude: f32, waveform: u32) -> Self {
        let sample_rate = sample_rate as f64;
        let frequency = frequency.clamp(1.0, 20_000.0);
        let amplitude = amplitude.clamp(0.0, 1.0);
        Self {
            sample_rate,
            phase: 0.0,
            waveform: waveform.min(7),
            pulse_width: 0.5,
            target_frequency: frequency,
            frequency,
            target_amplitude: amplitude,
            amplitude,
            frequency_smoothing: ((1.0 - (-1.0 / (0.020 * sample_rate)).exp()) as f32)
                .clamp(0.0001, 1.0),
            amplitude_smoothing: ((1.0 - (-1.0 / (0.010 * sample_rate)).exp()) as f32)
                .clamp(0.0001, 1.0),
            sync_enabled: false,
            previous_sync_sample: 0.0,
            noise_state: 0x9e37_79b9,
            drive: 0.0,
            drive_shape: 0,
            drive_bias: 0.0,
            drive_mix: 1.0,
            retrigger_on_level_rise: false,
            unison: 1,
            unison_phases: [0.0; 8],
            unison_gains: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            layout_unison: 1,
            detune_cents: 0.0,
            current_detune_cents: 0.0,
            spread: 0.0,
            current_spread: 0.0,
            detune_smoothing: ((1.0 - (-1.0 / (0.012 * sample_rate)).exp()) as f32)
                .clamp(0.0001, 1.0),
            spread_smoothing: ((1.0 - (-1.0 / (0.012 * sample_rate)).exp()) as f32)
                .clamp(0.0001, 1.0),
            unison_smoothing: ((1.0 - (-1.0 / (0.008 * sample_rate)).exp()) as f32)
                .clamp(0.0001, 1.0),
            has_processed: false,
            render_mode: 0,
            current_render_mix: 0.0,
            render_smoothing: ((1.0 - (-1.0 / (0.008 * sample_rate)).exp()) as f32)
                .clamp(0.0001, 1.0),
            additive_partials: 8,
            additive_tilt: 0.0,
            additive_drift: 0.0,
            additive_recipe: Box::new(PreparedRecipe::new()),
            cached_unison_layout: 0,
            cached_detune_cents: f32::NAN,
            cached_spread: f32::NAN,
            cached_detune_mult: [1.0; 8],
            cached_pan_l: [std::f32::consts::FRAC_1_SQRT_2; 8],
            cached_pan_r: [std::f32::consts::FRAC_1_SQRT_2; 8],
        }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.waveform = value.round().clamp(0.0, 7.0) as u32,
            1 => {
                self.target_frequency = value.clamp(1.0, 20_000.0);
                if !self.has_processed {
                    self.frequency = self.target_frequency;
                }
            }
            2 => {
                let next = value.clamp(0.0, 1.0);
                if self.retrigger_on_level_rise && self.target_amplitude <= 0.001 && next > 0.001 {
                    self.phase = 0.0;
                    self.unison_phases.fill(0.0);
                }
                self.target_amplitude = next;
                if !self.has_processed {
                    self.amplitude = next;
                }
            }
            3 => self.sync_enabled = value >= 0.5,
            4 => self.pulse_width = value.clamp(0.01, 0.99),
            5 => self.drive = value.clamp(0.0, 20.0),
            6 => self.drive_shape = value.round().clamp(0.0, 3.0) as u32,
            7 => self.drive_bias = value.clamp(-1.0, 1.0),
            8 => self.drive_mix = value.clamp(0.0, 1.0),
            9 => self.retrigger_on_level_rise = value >= 0.5,
            10 => self.unison = value.round().clamp(1.0, 8.0) as usize,
            11 => {
                self.detune_cents = value.clamp(0.0, 100.0);
                if !self.has_processed {
                    self.current_detune_cents = self.detune_cents;
                }
            }
            12 => {
                self.spread = value.clamp(0.0, 1.0);
                if !self.has_processed {
                    self.current_spread = self.spread;
                }
            }
            13 => {
                self.render_mode = value.round().clamp(0.0, 1.0) as u32;
                if !self.has_processed {
                    self.current_render_mix = self.render_mode as f32;
                }
            }
            14 => self.additive_partials = value.round().clamp(1.0, 12.0) as usize,
            15 => self.additive_tilt = value.clamp(-1.0, 1.0),
            16 => self.additive_drift = value.clamp(0.0, 1.0),
            _ => return false,
        }
        if matches!(id, 0 | 4 | 14 | 15 | 16) {
            self.additive_recipe.rebuild(
                self.waveform,
                self.additive_partials,
                self.additive_tilt,
                self.additive_drift,
                self.pulse_width,
            );
        }
        true
    }

    /// Restart phase and smoothing from the currently selected controls.
    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.unison_phases.fill(0.0);
        self.unison_gains = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        self.layout_unison = 1;
        self.current_detune_cents = self.detune_cents;
        self.current_spread = self.spread;
        self.current_render_mix = self.render_mode as f32;
        self.frequency = self.target_frequency;
        self.amplitude = self.target_amplitude;
        self.previous_sync_sample = 0.0;
        self.noise_state = 0x9e37_79b9;
        self.has_processed = false;
        self.cached_unison_layout = 0;
    }

    /// After authored targets have been settled, edits are live even when no
    /// sample has rendered yet. Do not confuse first render with preparation.
    pub fn finish_preparation(&mut self) {
        self.has_processed = true;
    }

    pub fn meter(&self, band: usize) -> Option<f32> {
        match band {
            0 => Some(self.target_frequency),
            1 => Some(self.target_amplitude),
            2 => Some(f32::from(self.sync_enabled)),
            _ => None,
        }
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        Some(match id {
            0 => self.waveform as f32,
            1 => self.target_frequency,
            2 => self.target_amplitude,
            3 => u32::from(self.sync_enabled) as f32,
            4 => self.pulse_width,
            5 => self.drive,
            6 => self.drive_shape as f32,
            7 => self.drive_bias,
            8 => self.drive_mix,
            9 => u32::from(self.retrigger_on_level_rise) as f32,
            10 => self.unison as f32,
            11 => self.detune_cents,
            12 => self.spread,
            13 => self.render_mode as f32,
            14 => self.additive_partials as f32,
            15 => self.additive_tilt,
            16 => self.additive_drift,
            _ => return None,
        })
    }

    /// Carry sounding history without replacing the candidate's controls or
    /// prepared additive recipe. All copied storage is scalar or fixed size.
    pub fn transfer_processing_state_from(&mut self, previous: &Self) -> bool {
        if self.sample_rate != previous.sample_rate {
            return false;
        }
        self.phase = previous.phase;
        self.frequency = previous.frequency;
        self.amplitude = previous.amplitude;
        self.previous_sync_sample = previous.previous_sync_sample;
        self.noise_state = previous.noise_state;
        self.unison_phases = previous.unison_phases;
        self.unison_gains = previous.unison_gains;
        self.layout_unison = previous.layout_unison;
        self.current_detune_cents = previous.current_detune_cents;
        self.current_spread = previous.current_spread;
        self.has_processed = previous.has_processed;
        self.current_render_mix = previous.current_render_mix;
        self.cached_unison_layout = 0;
        true
    }

    #[inline]
    fn ensure_unison_cache(&mut self, layout: usize) {
        if self.cached_unison_layout == layout
            && (self.current_detune_cents - self.cached_detune_cents).abs() <= 1e-6
            && (self.current_spread - self.cached_spread).abs() <= 1e-6
        {
            return;
        }
        let center = (layout as f32 - 1.0) * 0.5;
        let inv_layout = 1.0 / layout.max(1) as f32;
        for index in 0..layout {
            let offset = index as f32 - center;
            self.cached_detune_mult[index] = detune_multiplier(offset * self.current_detune_cents);
            let pan = (0.5 + offset * self.current_spread * inv_layout).clamp(0.0, 1.0);
            self.cached_pan_l[index] = (1.0 - pan).sqrt();
            self.cached_pan_r[index] = pan.sqrt();
        }
        self.cached_unison_layout = layout;
        self.cached_detune_cents = self.current_detune_cents;
        self.cached_spread = self.current_spread;
    }

    #[inline]
    fn consume_sync_edge(&mut self, sync: Option<f32>) {
        if self.sync_enabled
            && let Some(sample) = sync
        {
            if self.previous_sync_sample <= 0.0 && sample > 0.0 {
                self.phase = 0.0;
                self.unison_phases.fill(0.0);
            }
            self.previous_sync_sample = sample;
        }
    }

    pub fn process_sample(&mut self, sync: Option<f32>) -> f32 {
        self.has_processed = true;
        self.consume_sync_edge(sync);
        self.frequency += (self.target_frequency - self.frequency) * self.frequency_smoothing;
        self.amplitude += (self.target_amplitude - self.amplitude) * self.amplitude_smoothing;
        self.current_render_mix +=
            (self.render_mode as f32 - self.current_render_mix) * self.render_smoothing;
        let waveform = self.render_waveform(self.phase, self.frequency);
        self.phase += TAU * self.frequency as f64 / self.sample_rate;
        while self.phase >= TAU {
            self.phase -= TAU;
        }
        self.shape_sample(waveform) * self.amplitude * std::f32::consts::FRAC_1_SQRT_2
    }

    /// Render prepared unison voices into a stereo frame without allocating.
    pub fn process_stereo_sample(&mut self, sync: Option<f32>) -> [f32; 2] {
        let additive_active = self.render_mode == 1 || self.current_render_mix >= 0.5;
        let effective_unison = if additive_active {
            self.unison.min(3)
        } else {
            self.unison
        };
        let extra = if additive_active && self.unison > effective_unison {
            (self.unison - effective_unison) as f32 / (8 - effective_unison) as f32
        } else {
            0.0
        };
        let target_detune = (self.detune_cents * (1.0 + extra * 1.15)).clamp(0.0, 100.0);
        let target_spread = (self.spread + extra * 0.35).clamp(0.0, 1.0);
        if effective_unison == 1 && self.layout_unison == 1 {
            self.current_detune_cents +=
                (target_detune - self.current_detune_cents) * self.detune_smoothing;
            self.current_spread += (target_spread - self.current_spread) * self.spread_smoothing;
            let value = self.process_sample(sync);
            return [value, value];
        }
        if effective_unison > self.layout_unison {
            for index in self.layout_unison..effective_unison {
                self.unison_phases[index] = self.phase;
                self.unison_gains[index] = 0.0;
            }
            self.layout_unison = effective_unison;
        }
        self.current_detune_cents +=
            (target_detune - self.current_detune_cents) * self.detune_smoothing;
        self.current_spread += (target_spread - self.current_spread) * self.spread_smoothing;
        let layout = self.layout_unison;
        self.ensure_unison_cache(layout);
        // Consume any rising sync edge once BEFORE capturing `phase_before` so lane 0
        // and every unison lane advance deterministically from 0.0 with zero prehistory.
        self.consume_sync_edge(sync);
        let phase_before = self.phase;
        let main = self.process_sample(None) * std::f32::consts::SQRT_2;
        let base_increment = TAU * self.frequency as f64 / self.sample_rate;
        let mut left = 0.0;
        let mut right = 0.0;
        let mut contributing = 0;
        let mut higher_active = false;
        for index in 0..layout {
            let target_gain = if index < effective_unison { 1.0 } else { 0.0 };
            self.unison_gains[index] +=
                (target_gain - self.unison_gains[index]) * self.unison_smoothing;
            let gain = self.unison_gains[index];
            if index >= effective_unison && gain > 1e-4 {
                higher_active = true;
            }
            if gain <= 1e-4 {
                continue;
            }
            contributing += 1;
            let frequency_multiplier = self.cached_detune_mult[index];
            let sample = if index == 0 {
                self.phase = wrap_tau(phase_before + base_increment * frequency_multiplier);
                main
            } else {
                let phase = self.unison_phases[index];
                let wave =
                    self.render_waveform(phase, self.frequency * frequency_multiplier as f32);
                self.unison_phases[index] = wrap_tau(phase + base_increment * frequency_multiplier);
                self.shape_sample(wave) * self.amplitude
            } * gain;
            left += sample * self.cached_pan_l[index];
            right += sample * self.cached_pan_r[index];
        }
        if !higher_active {
            self.layout_unison = effective_unison;
        }
        let normalization = 1.0 / (contributing as f32).sqrt();
        [left * normalization, right * normalization]
    }

    /// Block-oriented stereo render with a zero-allocation steady-state fast path.
    pub fn process_stereo_block(
        &mut self,
        sync: Option<&[f32]>,
        left_out: &mut [f32],
        right_out: &mut [f32],
    ) {
        let frames = left_out.len().min(right_out.len());
        if frames == 0 {
            return;
        }
        let standard_only = self.render_mode == 0 && self.current_render_mix <= 0.0001;
        let no_drive = self.drive <= 0.0001 || self.drive_mix <= 0.0001;
        let no_sync = sync.is_none() || !self.sync_enabled;
        let layout = self.layout_unison;
        let layout_steady = standard_only
            && no_drive
            && no_sync
            && self.unison == layout
            && (self.detune_cents - self.current_detune_cents).abs() <= 1e-4
            && (self.spread - self.current_spread).abs() <= 1e-5
            && (0..layout).all(|i| (1.0 - self.unison_gains[i]).abs() <= 1e-4);

        if !layout_steady {
            for frame in 0..frames {
                let value = self.process_stereo_sample(sync.map(|samples| samples[frame]));
                left_out[frame] = value[0];
                right_out[frame] = value[1];
            }
            return;
        }

        // If frequency or amplitude is gliding (e.g., on chord note changes),
        // stay on the fast SIMD block kernel by stepping smoothers per 16-sample
        // sub-chunk (~0.33 ms) instead of dropping back to scalar f64 per sample.
        let pitch_or_amp_gliding = (self.target_frequency - self.frequency).abs() > 1e-4
            || (self.target_amplitude - self.amplitude).abs() > 1e-5;
        if pitch_or_amp_gliding && frames > 16 {
            let mut offset = 0;
            while offset < frames {
                let step = (frames - offset).min(16);
                let step_f = step as f32;
                let df = (self.target_frequency - self.frequency)
                    * (1.0 - (1.0 - self.frequency_smoothing).powf(step_f));
                self.frequency += df;
                if (self.target_frequency - self.frequency).abs() <= 1e-3 {
                    self.frequency = self.target_frequency;
                }
                let da = (self.target_amplitude - self.amplitude)
                    * (1.0 - (1.0 - self.amplitude_smoothing).powf(step_f));
                self.amplitude += da;
                if (self.target_amplitude - self.amplitude).abs() <= 1e-4 {
                    self.amplitude = self.target_amplitude;
                }
                self.process_steady_stereo_span(
                    layout,
                    &mut left_out[offset..offset + step],
                    &mut right_out[offset..offset + step],
                );
                offset += step;
            }
            return;
        }

        if pitch_or_amp_gliding {
            let step_f = frames as f32;
            self.frequency += (self.target_frequency - self.frequency)
                * (1.0 - (1.0 - self.frequency_smoothing).powf(step_f));
            self.amplitude += (self.target_amplitude - self.amplitude)
                * (1.0 - (1.0 - self.amplitude_smoothing).powf(step_f));
        }
        self.process_steady_stereo_span(layout, &mut left_out[..frames], &mut right_out[..frames]);
    }

    fn process_steady_stereo_span(
        &mut self,
        layout: usize,
        left_out: &mut [f32],
        right_out: &mut [f32],
    ) {
        let frames = left_out.len();
        self.has_processed = true;
        let inv_sr = 1.0 / self.sample_rate;
        let freq = self.frequency as f64;
        let amp = self.amplitude;
        if layout == 1 {
            let dt_norm = (freq * inv_sr).clamp(0.0, 0.499);
            let inc = TAU * freq * inv_sr;
            let scale = amp * std::f32::consts::FRAC_1_SQRT_2;
            let mut phase = self.phase;
            for frame in 0..frames {
                let s = self.waveform_at(phase, dt_norm).clamp(-1.0, 1.0) * scale;
                phase = wrap_tau(phase + inc);
                left_out[frame] = s;
                right_out[frame] = s;
            }
            self.phase = phase;
            return;
        }

        self.ensure_unison_cache(layout);
        let norm_amp = amp / (layout as f32).sqrt();
        let mut pan_l = [0.0f32; 8];
        let mut pan_r = [0.0f32; 8];
        for i in 0..layout {
            pan_l[i] = self.cached_pan_l[i] * norm_amp;
            pan_r[i] = self.cached_pan_r[i] * norm_amp;
        }

        // Fast normalized-phase f32 kernels for the most common synth waveforms
        // (sawtooth & supersaw): zero per-sample match, zero f64, zero division.
        if self.waveform == 1 || self.waveform == 7 {
            let mut p_norm = [0.0f32; 8];
            let mut dt_f = [0.0f32; 8];
            let mut inv_dt_f = [0.0f32; 8];
            for i in 0..layout {
                let raw_p = if i == 0 {
                    self.phase
                } else {
                    self.unison_phases[i]
                };
                p_norm[i] = (raw_p * INV_TAU).rem_euclid(1.0) as f32;
                let dt = (freq * self.cached_detune_mult[i] * inv_sr).clamp(1e-7, 0.499) as f32;
                dt_f[i] = dt;
                inv_dt_f[i] = 1.0 / dt;
            }
            if self.waveform == 1 {
                #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
                if layout >= 4 {
                    use core::arch::wasm32::*;
                    let one = f32x4_splat(1.0);
                    let neg_one = f32x4_splat(-1.0);
                    let two = f32x4_splat(2.0);
                    let mut pv = f32x4(p_norm[0], p_norm[1], p_norm[2], p_norm[3]);
                    let dtv = f32x4(dt_f[0], dt_f[1], dt_f[2], dt_f[3]);
                    let invv = f32x4(inv_dt_f[0], inv_dt_f[1], inv_dt_f[2], inv_dt_f[3]);
                    let plv = f32x4(pan_l[0], pan_l[1], pan_l[2], pan_l[3]);
                    let prv = f32x4(pan_r[0], pan_r[1], pan_r[2], pan_r[3]);
                    for frame in 0..frames {
                        let raw = f32x4_sub(
                            f32x4_sub(f32x4_mul(two, pv), one),
                            poly_blep_v4(pv, dtv, invv),
                        );
                        let s = f32x4_pmin(f32x4_pmax(raw, neg_one), one);
                        let next_p = f32x4_add(pv, dtv);
                        pv = v128_bitselect(f32x4_sub(next_p, one), next_p, f32x4_ge(next_p, one));
                        let mut l = hsum_v4(f32x4_mul(s, plv));
                        let mut r = hsum_v4(f32x4_mul(s, prv));
                        for i in 4..layout {
                            let p = p_norm[i];
                            let sc = ((2.0 * p - 1.0) - poly_blep_f32(p, dt_f[i], inv_dt_f[i]))
                                .clamp(-1.0, 1.0);
                            p_norm[i] = wrap_unit_f32(p + dt_f[i]);
                            l += sc * pan_l[i];
                            r += sc * pan_r[i];
                        }
                        left_out[frame] = l;
                        right_out[frame] = r;
                    }
                    p_norm[0] = f32x4_extract_lane::<0>(pv);
                    p_norm[1] = f32x4_extract_lane::<1>(pv);
                    p_norm[2] = f32x4_extract_lane::<2>(pv);
                    p_norm[3] = f32x4_extract_lane::<3>(pv);
                } else {
                    for frame in 0..frames {
                        let mut l = 0.0f32;
                        let mut r = 0.0f32;
                        for i in 0..layout {
                            let p = p_norm[i];
                            let s = ((2.0 * p - 1.0) - poly_blep_f32(p, dt_f[i], inv_dt_f[i]))
                                .clamp(-1.0, 1.0);
                            p_norm[i] = wrap_unit_f32(p + dt_f[i]);
                            l += s * pan_l[i];
                            r += s * pan_r[i];
                        }
                        left_out[frame] = l;
                        right_out[frame] = r;
                    }
                }
                #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
                for frame in 0..frames {
                    let mut l = 0.0f32;
                    let mut r = 0.0f32;
                    for i in 0..layout {
                        let p = p_norm[i];
                        let s = ((2.0 * p - 1.0) - poly_blep_f32(p, dt_f[i], inv_dt_f[i]))
                            .clamp(-1.0, 1.0);
                        p_norm[i] = wrap_unit_f32(p + dt_f[i]);
                        l += s * pan_l[i];
                        r += s * pan_r[i];
                    }
                    left_out[frame] = l;
                    right_out[frame] = r;
                }
            } else {
                let mut dt2 = [0.0f32; 8];
                let mut inv_dt2 = [0.0f32; 8];
                let mut dt3 = [0.0f32; 8];
                let mut inv_dt3 = [0.0f32; 8];
                for i in 0..layout {
                    let d2 = (dt_f[i] * 1.01).min(0.499);
                    let d3 = (dt_f[i] * 0.99).min(0.499);
                    dt2[i] = d2;
                    inv_dt2[i] = 1.0 / d2;
                    dt3[i] = d3;
                    inv_dt3[i] = 1.0 / d3;
                }
                #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
                if layout >= 4 {
                    use core::arch::wasm32::*;
                    let one = f32x4_splat(1.0);
                    let neg_one = f32x4_splat(-1.0);
                    let two = f32x4_splat(2.0);
                    let half = f32x4_splat(0.5);
                    let k101 = f32x4_splat(1.01);
                    let k099 = f32x4_splat(0.99);
                    let mut pv = f32x4(p_norm[0], p_norm[1], p_norm[2], p_norm[3]);
                    let dtv = f32x4(dt_f[0], dt_f[1], dt_f[2], dt_f[3]);
                    let invv = f32x4(inv_dt_f[0], inv_dt_f[1], inv_dt_f[2], inv_dt_f[3]);
                    let dt2v = f32x4(dt2[0], dt2[1], dt2[2], dt2[3]);
                    let inv2v = f32x4(inv_dt2[0], inv_dt2[1], inv_dt2[2], inv_dt2[3]);
                    let dt3v = f32x4(dt3[0], dt3[1], dt3[2], dt3[3]);
                    let inv3v = f32x4(inv_dt3[0], inv_dt3[1], inv_dt3[2], inv_dt3[3]);
                    let plv = f32x4(pan_l[0], pan_l[1], pan_l[2], pan_l[3]);
                    let prv = f32x4(pan_r[0], pan_r[1], pan_r[2], pan_r[3]);
                    for frame in 0..frames {
                        let s1 = f32x4_sub(
                            f32x4_sub(f32x4_mul(two, pv), one),
                            poly_blep_v4(pv, dtv, invv),
                        );
                        let p2_raw = f32x4_mul(pv, k101);
                        let p2 =
                            v128_bitselect(f32x4_sub(p2_raw, one), p2_raw, f32x4_ge(p2_raw, one));
                        let p3 = f32x4_mul(pv, k099);
                        let s2 = f32x4_sub(
                            f32x4_sub(f32x4_mul(two, p2), one),
                            poly_blep_v4(p2, dt2v, inv2v),
                        );
                        let s3 = f32x4_sub(
                            f32x4_sub(f32x4_mul(two, p3), one),
                            poly_blep_v4(p3, dt3v, inv3v),
                        );
                        let raw =
                            f32x4_mul(f32x4_add(s1, f32x4_mul(half, f32x4_add(s2, s3))), half);
                        let s = f32x4_pmin(f32x4_pmax(raw, neg_one), one);
                        let next_p = f32x4_add(pv, dtv);
                        pv = v128_bitselect(f32x4_sub(next_p, one), next_p, f32x4_ge(next_p, one));
                        let mut l = hsum_v4(f32x4_mul(s, plv));
                        let mut r = hsum_v4(f32x4_mul(s, prv));
                        for i in 4..layout {
                            let p = p_norm[i];
                            let sc1 = (2.0 * p - 1.0) - poly_blep_f32(p, dt_f[i], inv_dt_f[i]);
                            let mut p2s = p * 1.01;
                            if p2s >= 1.0 {
                                p2s -= 1.0;
                            }
                            let p3s = p * 0.99;
                            let sc2 = (2.0 * p2s - 1.0) - poly_blep_f32(p2s, dt2[i], inv_dt2[i]);
                            let sc3 = (2.0 * p3s - 1.0) - poly_blep_f32(p3s, dt3[i], inv_dt3[i]);
                            let sc = ((sc1 + 0.5 * sc2 + 0.5 * sc3) * 0.5).clamp(-1.0, 1.0);
                            p_norm[i] = wrap_unit_f32(p + dt_f[i]);
                            l += sc * pan_l[i];
                            r += sc * pan_r[i];
                        }
                        left_out[frame] = l;
                        right_out[frame] = r;
                    }
                    p_norm[0] = f32x4_extract_lane::<0>(pv);
                    p_norm[1] = f32x4_extract_lane::<1>(pv);
                    p_norm[2] = f32x4_extract_lane::<2>(pv);
                    p_norm[3] = f32x4_extract_lane::<3>(pv);
                } else {
                    for frame in 0..frames {
                        let mut l = 0.0f32;
                        let mut r = 0.0f32;
                        for i in 0..layout {
                            let p = p_norm[i];
                            let s1 = (2.0 * p - 1.0) - poly_blep_f32(p, dt_f[i], inv_dt_f[i]);
                            let mut p2 = p * 1.01;
                            if p2 >= 1.0 {
                                p2 -= 1.0;
                            }
                            let p3 = p * 0.99;
                            let s2 = (2.0 * p2 - 1.0) - poly_blep_f32(p2, dt2[i], inv_dt2[i]);
                            let s3 = (2.0 * p3 - 1.0) - poly_blep_f32(p3, dt3[i], inv_dt3[i]);
                            let s = ((s1 + 0.5 * s2 + 0.5 * s3) * 0.5).clamp(-1.0, 1.0);
                            p_norm[i] = wrap_unit_f32(p + dt_f[i]);
                            l += s * pan_l[i];
                            r += s * pan_r[i];
                        }
                        left_out[frame] = l;
                        right_out[frame] = r;
                    }
                }
                #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
                for frame in 0..frames {
                    let mut l = 0.0f32;
                    let mut r = 0.0f32;
                    for i in 0..layout {
                        let p = p_norm[i];
                        let s1 = (2.0 * p - 1.0) - poly_blep_f32(p, dt_f[i], inv_dt_f[i]);
                        let mut p2 = p * 1.01;
                        if p2 >= 1.0 {
                            p2 -= 1.0;
                        }
                        let p3 = p * 0.99;
                        let s2 = (2.0 * p2 - 1.0) - poly_blep_f32(p2, dt2[i], inv_dt2[i]);
                        let s3 = (2.0 * p3 - 1.0) - poly_blep_f32(p3, dt3[i], inv_dt3[i]);
                        let s = ((s1 + 0.5 * s2 + 0.5 * s3) * 0.5).clamp(-1.0, 1.0);
                        p_norm[i] = wrap_unit_f32(p + dt_f[i]);
                        l += s * pan_l[i];
                        r += s * pan_r[i];
                    }
                    left_out[frame] = l;
                    right_out[frame] = r;
                }
            }
            self.phase = f64::from(p_norm[0]) * TAU;
            for (dst, &src) in self.unison_phases[1..layout]
                .iter_mut()
                .zip(&p_norm[1..layout])
            {
                *dst = f64::from(src) * TAU;
            }
            return;
        }

        let base_inc = TAU * freq * inv_sr;
        let mut incs = [0.0f64; 8];
        let mut dts = [0.0f64; 8];
        let mut phases = [0.0f64; 8];
        for i in 0..layout {
            let mult = self.cached_detune_mult[i];
            incs[i] = base_inc * mult;
            dts[i] = (freq * mult * inv_sr).clamp(0.0, 0.499);
            phases[i] = if i == 0 {
                self.phase
            } else {
                self.unison_phases[i]
            };
        }

        for frame in 0..frames {
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            for i in 0..layout {
                let s = self.waveform_at(phases[i], dts[i]).clamp(-1.0, 1.0);
                phases[i] = wrap_tau(phases[i] + incs[i]);
                l += s * pan_l[i];
                r += s * pan_r[i];
            }
            left_out[frame] = l;
            right_out[frame] = r;
        }
        self.phase = phases[0];
        self.unison_phases[1..layout].copy_from_slice(&phases[1..layout]);
    }

    fn render_waveform(&mut self, phase: f64, frequency: f32) -> f32 {
        let dt_norm = (f64::from(frequency) / self.sample_rate).clamp(0.0, 0.499);
        let mix = self.current_render_mix.clamp(0.0, 1.0);
        if mix <= 0.0001 {
            return self.waveform_at(phase, dt_norm);
        }
        let additive =
            self.additive_recipe
                .sample((phase / TAU) as f32, frequency, self.sample_rate);
        if mix >= 0.9999 {
            return additive;
        }
        let standard = self.waveform_at(phase, dt_norm);
        standard + (additive - standard) * mix
    }

    #[inline]
    fn waveform_at(&mut self, phase: f64, dt_norm: f64) -> f32 {
        let p = wrap_unit(phase * INV_TAU);
        match self.waveform {
            1 => ((2.0 * p - 1.0) - poly_blep(p, dt_norm)) as f32,
            2 => {
                let base = if p < 0.5 { 1.0 } else { -1.0 };
                let half = if p + 0.5 >= 1.0 { p - 0.5 } else { p + 0.5 };
                (base + poly_blep(p, dt_norm) - poly_blep(half, dt_norm)) as f32
            }
            3 => 1.0 - 4.0 * (p as f32 - 0.5).abs(),
            4 => {
                let sine = phase.sin() as f32;
                let saw_blep = ((2.0 * p - 1.0) - poly_blep(p, dt_norm)) as f32;
                0.45 * sine + 0.55 * saw_blep
            }
            5 => {
                // The C++ standard branch uses std::rand, whose sequence varies by runtime.
                // Fixed state makes authored projects reproducible in native and Wasm.
                let mut state = self.noise_state;
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                self.noise_state = state;
                (state as f64 / u32::MAX as f64 * 2.0 - 1.0) as f32
            }
            6 => {
                let pw = f64::from(self.pulse_width).clamp(0.05, 0.95);
                let base = if p < pw { 1.0 } else { -1.0 };
                // Apply PolyBLEP whenever both high and low segments span at least one sample.
                if pw > dt_norm && (1.0 - pw) > dt_norm {
                    let fall = if p >= pw { p - pw } else { p - pw + 1.0 };
                    (base + poly_blep(p, dt_norm) - poly_blep(fall, dt_norm)) as f32
                } else {
                    base as f32
                }
            }
            7 => {
                let saw_blep = ((2.0 * p - 1.0) - poly_blep(p, dt_norm)) as f32;
                let mut p2 = p * 1.01;
                if p2 >= 1.0 {
                    p2 -= 1.0;
                }
                let p3 = p * 0.99;
                let s2 = ((2.0 * p2 - 1.0) - poly_blep(p2, (dt_norm * 1.01).min(0.499))) as f32;
                let s3 = ((2.0 * p3 - 1.0) - poly_blep(p3, (dt_norm * 0.99).min(0.499))) as f32;
                (saw_blep + 0.5 * s2 + 0.5 * s3) * 0.5
            }
            _ => phase.sin() as f32,
        }
    }

    fn drive_transfer(&self, sample: f32) -> f32 {
        let drive = self.drive;
        if drive <= 0.0001 {
            return sample.clamp(-1.0, 1.0);
        }
        match self.drive_shape {
            1 => {
                let gain = 1.0 + drive * 1.35;
                (sample * gain).atan() / gain.atan()
            }
            2 => (sample * (1.0 + drive * 1.2)).clamp(-1.0, 1.0),
            3 => {
                let mut x = (sample * (1.0 + drive * 1.1)).clamp(-32.0, 32.0);
                while !(-1.0..=1.0).contains(&x) {
                    x = if x > 1.0 { 2.0 - x } else { -2.0 - x };
                }
                x
            }
            _ => {
                let gain = 1.0 + drive * 0.85;
                (sample * gain).tanh() / gain.tanh()
            }
        }
    }

    fn shape_sample(&self, sample: f32) -> f32 {
        if self.drive <= 0.0001 || self.drive_mix <= 0.0001 {
            return sample.clamp(-1.0, 1.0);
        }
        let bias = self.drive_bias * 0.75;
        let center = self.drive_transfer(bias);
        let positive = (self.drive_transfer(1.0 + bias) - center).abs();
        let negative = (self.drive_transfer(-1.0 + bias) - center).abs();
        let normalizer = positive.max(negative).max(1e-6);
        let wet = ((self.drive_transfer(sample + bias) - center) / normalizer).clamp(-1.0, 1.0);
        (sample + (wet - sample) * self.drive_mix).clamp(-1.0, 1.0)
    }
}

// |cents| <= 350 (8 voices, 100-cent control), so the tenth-order exponential
// series is within floating-point precision of exp2(cents / 1200). Unlike
// platform libm powf, its arithmetic is reproducible in native and Wasm.
pub(crate) fn detune_multiplier(cents: f32) -> f64 {
    let x = cents as f64 * (std::f64::consts::LN_2 / 1200.0);
    const COEFFICIENTS: [f64; 11] = [
        1.0,
        1.0,
        0.5,
        1.0 / 6.0,
        1.0 / 24.0,
        1.0 / 120.0,
        1.0 / 720.0,
        1.0 / 5040.0,
        1.0 / 40320.0,
        1.0 / 362880.0,
        1.0 / 3628800.0,
    ];
    let mut result = COEFFICIENTS[10];
    for index in (0..10).rev() {
        result = COEFFICIENTS[index] + x * result;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{Oscillator, detune_multiplier};

    #[test]
    fn deterministic_detune_approximates_cents_ratio() {
        for cents in [-350.0, -100.0, 0.0, 100.0, 350.0] {
            let reference = 2.0_f64.powf(cents / 1200.0);
            assert!((detune_multiplier(cents as f32) - reference).abs() < 1e-12);
        }
    }

    #[test]
    fn authored_controls_settle_before_first_audio_frame() {
        let mut authored = Oscillator::new(48_000.0, 220.0, 0.0, 1);
        assert!(authored.set_parameter(1, 440.0));
        assert!(authored.set_parameter(2, 0.4));
        assert!(authored.set_parameter(10, 4.0));
        assert!(authored.set_parameter(11, 60.0));
        assert!(authored.set_parameter(12, 1.0));
        let mut prepared = Oscillator::new(48_000.0, 440.0, 0.4, 1);
        for (id, value) in [(10, 4.0), (11, 60.0), (12, 1.0)] {
            assert!(prepared.set_parameter(id, value));
        }
        prepared.reset();
        for _ in 0..128 {
            assert_eq!(
                authored.process_stereo_sample(None),
                prepared.process_stereo_sample(None)
            );
        }
    }

    #[test]
    fn reset_restarts_phase_with_the_current_frequency_and_level() {
        let mut oscillator = Oscillator::new(48_000.0, 220.0, 0.4, 0);
        assert!(oscillator.set_parameter(1, 880.0));
        assert!(oscillator.set_parameter(2, 0.6));
        for _ in 0..1000 {
            oscillator.process_sample(None);
        }
        oscillator.reset();
        let mut fresh = Oscillator::new(48_000.0, 880.0, 0.6, 0);
        for _ in 0..128 {
            assert_eq!(oscillator.process_sample(None), fresh.process_sample(None));
        }
    }

    #[test]
    fn raw_audio_rising_edge_resets_phase_only_when_sync_is_enabled() {
        let signal = [-1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0];
        let mut free = Oscillator::new(100.0, 10.0, 1.0, 0);
        let mut synced = Oscillator::new(100.0, 10.0, 1.0, 0);
        assert!(synced.set_parameter(3, 1.0));
        let free_output: Vec<_> = signal
            .iter()
            .map(|&sample| free.process_sample(Some(sample)))
            .collect();
        let sync_output: Vec<_> = signal
            .iter()
            .map(|&sample| synced.process_sample(Some(sample)))
            .collect();
        assert!(free_output[3].abs() > 0.5);
        assert!(sync_output[3].abs() < 1e-6);
        assert!(sync_output[4].abs() > 0.3);
        assert!(sync_output[6].abs() < 1e-6);
        assert!(synced.process_sample(None).is_finite());
    }

    #[test]
    fn quarter_width_pulse_matches_legacy_high_phase_fraction() {
        let mut pulse = Oscillator::new(400.0, 100.0, 1.0, 6);
        assert!(pulse.set_parameter(4, 0.25));
        let samples: Vec<_> = (0..8).map(|_| pulse.process_sample(None)).collect();
        assert!(samples[0] > 0.7 && samples[4] > 0.7);
        assert!(
            samples[1..4]
                .iter()
                .chain(&samples[5..8])
                .all(|value| *value < -0.7)
        );
    }

    #[test]
    fn extended_standard_waveforms_and_drive_are_audible_and_reproducible() {
        let mut saw = Oscillator::new(48_000.0, 220.0, 0.4, 1);
        let mut supersaw = Oscillator::new(48_000.0, 220.0, 0.4, 7);
        let mut noise = Oscillator::new(48_000.0, 220.0, 0.4, 5);
        let mut driven = Oscillator::new(48_000.0, 220.0, 0.4, 1);
        assert!(driven.set_parameter(5, 12.0));
        assert!(driven.set_parameter(6, 3.0));
        assert!(driven.set_parameter(7, 0.25));
        assert!(driven.set_parameter(8, 1.0));
        let mut saw_difference = 0.0;
        let mut drive_difference = 0.0;
        let mut noise_peak: f32 = 0.0;
        for _ in 0..256 {
            let dry = saw.process_sample(None);
            saw_difference += (dry - supersaw.process_sample(None)).abs();
            drive_difference += (dry - driven.process_sample(None)).abs();
            noise_peak = noise_peak.max(noise.process_sample(None).abs());
        }
        assert!(saw_difference > 0.01);
        assert!(drive_difference > 0.01);
        assert!(noise_peak > 0.2);
        noise.reset();
        let mut fresh = Oscillator::new(48_000.0, 220.0, 0.4, 5);
        for _ in 0..16 {
            assert_eq!(noise.process_sample(None), fresh.process_sample(None));
        }
    }

    #[test]
    fn optional_voice_level_rise_resets_phase_without_restarting_amplitude_smoothing() {
        let mut voice = Oscillator::new(400.0, 100.0, 0.0, 0);
        assert!(voice.set_parameter(9, 1.0));
        for _ in 0..3 {
            voice.process_sample(None);
        }
        assert!(voice.set_parameter(2, 0.4));
        assert!(voice.process_sample(None).abs() < 1e-6);
        assert!(voice.process_sample(None) > 0.0);
        assert!(voice.set_parameter(2, 0.0));
        for _ in 0..3 {
            voice.process_sample(None);
        }
        assert!(voice.set_parameter(2, 0.4));
        assert!(voice.process_sample(None).abs() < 1e-6);
    }

    #[test]
    fn unison_spread_separates_channels_and_returns_to_one_voice_without_phase_reset() {
        let mut oscillator = Oscillator::new(48_000.0, 220.0, 0.4, 1);
        assert!(oscillator.set_parameter(10, 4.0));
        assert!(oscillator.set_parameter(11, 60.0));
        assert!(oscillator.set_parameter(12, 1.0));
        let mut difference = 0.0;
        for _ in 0..4096 {
            let [left, right] = oscillator.process_stereo_sample(None);
            difference += (left - right).abs();
            assert!(left.is_finite() && right.is_finite());
        }
        assert!(difference > 1.0);
        assert!(oscillator.set_parameter(10, 1.0));
        for _ in 0..4096 {
            let [left, right] = oscillator.process_stereo_sample(None);
            assert!(left.is_finite() && right.is_finite());
        }
        assert_eq!(oscillator.layout_unison, 1);
        let [left, right] = oscillator.process_stereo_sample(None);
        assert!((left - right).abs() < 1e-6);
    }

    #[test]
    fn additive_render_changes_spectrum_and_accepts_live_shape_controls() {
        let mut standard = Oscillator::new(48_000.0, 220.0, 0.4, 1);
        let mut additive = Oscillator::new(48_000.0, 220.0, 0.4, 1);
        assert!(additive.set_parameter(13, 1.0));
        assert!(additive.set_parameter(14, 12.0));
        let mut unchanged = Oscillator::new(48_000.0, 220.0, 0.4, 1);
        assert!(unchanged.set_parameter(13, 1.0));
        assert!(unchanged.set_parameter(14, 12.0));
        let mut mode_difference = 0.0;
        for _ in 0..256 {
            mode_difference +=
                (standard.process_sample(None) - additive.process_sample(None)).abs();
            unchanged.process_sample(None);
        }
        assert!(mode_difference > 1.0);
        assert!(additive.set_parameter(15, 0.8));
        assert!(additive.set_parameter(16, 0.7));
        let mut difference = 0.0;
        for _ in 0..256 {
            difference += (unchanged.process_sample(None) - additive.process_sample(None)).abs();
        }
        assert!(difference > 0.1);
    }

    #[test]
    fn polyblep_suppresses_aliasing_on_saw_square_and_pwm() {
        let sr = 48_000.0_f64;
        let f0 = 3520.0_f64;
        let alias_hz = 2240.0_f64; // 13 * 3520 = 45760 -> folds to 2240 Hz
        let n = 4096usize;
        let dft_mag = |samples: &[f32], freq: f64| -> f64 {
            let mut re = 0.0_f64;
            let mut im = 0.0_f64;
            for (k, &s) in samples.iter().enumerate() {
                let w = 0.5 * (1.0 - (super::TAU * k as f64 / samples.len() as f64).cos());
                let ang = super::TAU * freq * k as f64 / sr;
                re += f64::from(s) * w * ang.cos();
                im -= f64::from(s) * w * ang.sin();
            }
            (re * re + im * im).sqrt().max(1e-12)
        };
        // Naive saw baseline
        let mut ph = 0.0_f64;
        let naive_saw: Vec<f32> = (0..n)
            .map(|_| {
                let v = (2.0 * ph - 1.0) as f32;
                ph = (ph + f0 / sr).fract();
                v
            })
            .collect();
        let naive_ratio = 20.0 * (dft_mag(&naive_saw, alias_hz) / dft_mag(&naive_saw, f0)).log10();

        for &(wf, pw, label) in &[(1u32, 0.5f32, "saw"), (2, 0.5, "square"), (6, 0.3, "pwm")] {
            let mut osc = Oscillator::new(sr as f32, f0 as f32, 1.0, wf);
            osc.set_parameter(4, pw);
            let buf: Vec<f32> = (0..n).map(|_| osc.process_sample(None)).collect();
            let ratio = 20.0 * (dft_mag(&buf, alias_hz) / dft_mag(&buf, f0)).log10();
            assert!(
                ratio < naive_ratio - 18.0,
                "{label} PolyBLEP must cut 2240 Hz fold-back alias by >18 dB: naive={naive_ratio:.1} dB, blep={ratio:.1} dB"
            );
        }
    }

    #[test]
    fn unison_hard_sync_converges_deterministically_independent_of_prehistory() {
        let sr = 48_000.0_f32;
        for &voices in &[1u32, 2, 4, 8] {
            let make_osc = || {
                let mut osc = Oscillator::new(sr, 1000.0, 0.8, 0); // Sine 1 kHz
                assert!(osc.set_parameter(3, 1.0)); // sync_enabled = true
                assert!(osc.set_parameter(10, voices as f32));
                assert!(osc.set_parameter(11, 0.0)); // detune = 0
                assert!(osc.set_parameter(12, 0.0)); // spread = 0
                osc
            };
            let mut a = make_osc();
            let mut b = make_osc();

            // Warm both instances so unison gains settle, ending a quarter-cycle (12 samples) apart.
            for _ in 0..9600 {
                let _ = a.process_stereo_sample(Some(-1.0));
            }
            for _ in 0..9612 {
                let _ = b.process_stereo_sample(Some(-1.0));
            }

            // Deliver rising sync edge + held positive gate, then verify 64 samples converge.
            let mut max_diff = 0.0_f32;
            for _ in 0..64 {
                let [al, ar] = a.process_stereo_sample(Some(1.0));
                let [bl, br] = b.process_stereo_sample(Some(1.0));
                max_diff = max_diff.max((al - bl).abs()).max((ar - br).abs());
            }
            assert!(
                max_diff < 1e-5,
                "O01 regression: voices={voices} diverged after hard sync edge: max_diff={max_diff}"
            );

            // Also verify repeated sync pulse via process_stereo_block including edge at last sample.
            let mut sync_blk = vec![-1.0_f32; 32];
            sync_blk[31] = 1.0;
            let (mut al1, mut ar1) = (vec![0.0; 32], vec![0.0; 32]);
            let (mut bl1, mut br1) = (vec![0.0; 32], vec![0.0; 32]);
            // Advance `b` by 7 samples first to re-introduce a phase offset.
            for _ in 0..7 {
                let _ = b.process_stereo_sample(Some(-1.0));
            }
            a.process_stereo_block(Some(&sync_blk), &mut al1, &mut ar1);
            b.process_stereo_block(Some(&sync_blk), &mut bl1, &mut br1);
            let follow_sync = vec![-1.0_f32; 64];
            let (mut al2, mut ar2) = (vec![0.0; 64], vec![0.0; 64]);
            let (mut bl2, mut br2) = (vec![0.0; 64], vec![0.0; 64]);
            a.process_stereo_block(Some(&follow_sync), &mut al2, &mut ar2);
            b.process_stereo_block(Some(&follow_sync), &mut bl2, &mut br2);
            let blk_diff = al2
                .iter()
                .zip(&bl2)
                .chain(ar2.iter().zip(&br2))
                .map(|(x, y)| (x - y).abs())
                .fold(0.0_f32, f32::max);
            assert!(
                blk_diff < 1e-5,
                "O01 block-end edge regression: voices={voices} diverged: blk_diff={blk_diff}"
            );
        }
    }
}
