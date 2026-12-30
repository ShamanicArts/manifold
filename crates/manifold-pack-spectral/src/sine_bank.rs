//! Fixed-capacity manual partial bank from the legacy SineBankNode.

use std::f64::consts::TAU;

pub use manifold_node::protocol::partials::{MAX_PARTIALS, Partial, PartialSet};

const MAX_UNISON: usize = 8;
pub const PARAM_COUNT: usize = 11;
pub const DEFAULTS: [f32; PARAM_COUNT] = [440.0, 0.8, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];

pub struct SineBank {
    sample_rate: f64,
    target: [f32; PARAM_COUNT],
    current_frequency: f32,
    current_amplitude: f32,
    current_detune: f32,
    current_spread: f32,
    frequency_smoothing: f32,
    amplitude_smoothing: f32,
    detune_smoothing: f32,
    spread_smoothing: f32,
    unison_smoothing: f32,
    partial_smoothing: f32,
    partials: PartialSet,
    running_phases: [[f64; MAX_PARTIALS]; MAX_UNISON],
    current_partial_amplitudes: [f32; MAX_PARTIALS],
    current_norm_sum: f32,
    unison_gains: [f32; MAX_UNISON],
    last_requested_unison: usize,
    previous_sync: f32,
    dc_r: f32,
    dc_x1: [f32; 2],
    dc_y1: [f32; 2],
    quality_tier: u8,
}

impl SineBank {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let rate = if sample_rate > 1.0 {
            sample_rate as f64
        } else {
            44_100.0
        };
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let smooth =
            |seconds: f64| ((1.0 - (-1.0 / (seconds * rate)).exp()) as f32).clamp(0.0001, 1.0);
        let mut node = Self {
            sample_rate: rate,
            target,
            current_frequency: target[0],
            current_amplitude: target[1],
            current_detune: target[5],
            current_spread: target[3],
            frequency_smoothing: smooth(0.020),
            amplitude_smoothing: smooth(0.010),
            detune_smoothing: smooth(0.012),
            spread_smoothing: smooth(0.012),
            unison_smoothing: smooth(0.008),
            partial_smoothing: smooth(0.005),
            partials: PartialSet::default(),
            running_phases: [[0.0; MAX_PARTIALS]; MAX_UNISON],
            current_partial_amplitudes: [0.0; MAX_PARTIALS],
            current_norm_sum: 0.0,
            unison_gains: [0.0; MAX_UNISON],
            last_requested_unison: 1,
            previous_sync: 0.0,
            dc_r: (-TAU * 12.0 / rate).exp() as f32,
            dc_x1: [0.0; 2],
            dc_y1: [0.0; 2],
            quality_tier: 0,
        };
        node.reset();
        node
    }

    /// Set the active per-block quality tier (`0` = Studio, `1` = Live, `2` = Eco).
    /// Zero-PDC-jump: Live caps effective unison at 2; Eco caps at 1 and prunes
    /// partials more than 48 dB below the loudest partial.
    #[inline]
    pub fn set_quality_tier(&mut self, tier: u8) {
        self.quality_tier = tier;
    }

    /// The accepted (unsmoothed) value of parameter `id`, for host readback.
    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        self.target.get(id as usize).copied()
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        set_value(&mut self.target, id, value)
    }

    pub fn load_partials(&mut self, next: PartialSet) -> bool {
        if !next.validate() {
            return false;
        }
        let previous_count = self.partials.count;
        let previous_partials = self.partials.partials;
        self.partials = next;
        for index in previous_count..next.count {
            for voice in &mut self.running_phases {
                voice[index] = next.partials[index].phase as f64;
            }
        }
        // Preserve retiring partials' frequency while fading their amplitude to 0
        // so reducing `count` never causes a single-sample step click.
        if next.count < previous_count {
            for (dst, prev) in self.partials.partials[next.count..previous_count]
                .iter_mut()
                .zip(&previous_partials[next.count..previous_count])
            {
                *dst = *prev;
                dst.amplitude = 0.0;
            }
        }
        true
    }

    pub fn reset(&mut self) {
        self.previous_sync = 0.0;
        self.current_frequency = self.target[0];
        self.current_amplitude = self.target[1];
        self.current_detune = self.target[5];
        self.current_spread = self.target[3];
        for voice in 0..MAX_UNISON {
            for index in 0..MAX_PARTIALS {
                self.running_phases[voice][index] = self.partials.partials[index].phase as f64;
            }
            self.unison_gains[voice] = if voice == 0 { 1.0 } else { 0.0 };
        }
        self.last_requested_unison = 1;
        self.current_partial_amplitudes.fill(0.0);
        self.current_norm_sum = 0.0;
        self.dc_x1 = [0.0; 2];
        self.dc_y1 = [0.0; 2];
    }

    #[inline]
    fn block_dc(&mut self, channel: usize, x: f32) -> f32 {
        let y = x - self.dc_x1[channel] + self.dc_r * self.dc_y1[channel];
        if y.is_finite() {
            self.dc_x1[channel] = x;
            self.dc_y1[channel] = y;
            y
        } else {
            self.dc_x1[channel] = 0.0;
            self.dc_y1[channel] = 0.0;
            0.0
        }
    }

    pub fn process_planar(&mut self, sync: Option<&[f32]>, output: [&mut [f32]; 2]) {
        let [left, right] = output;
        assert_eq!(left.len(), right.len());
        if let Some(sync) = sync {
            assert_eq!(sync.len(), left.len());
        }
        let raw_count = self.partials.count.min(MAX_PARTIALS);
        let eco_amp_floor = if self.quality_tier >= 2 {
            let mut peak_amp = 0.0f32;
            for partial in &self.partials.partials[..raw_count] {
                let a = partial.amplitude.max(0.0);
                if a > peak_amp {
                    peak_amp = a;
                }
            }
            // Prune partials below -48 dB relative to the loudest partial in Eco.
            (peak_amp * 0.004).max(1e-6)
        } else {
            0.0
        };
        // Keep rendering any retiring partials until their smoothed amplitude finishes fading out.
        let mut target_amps = [0.0f32; MAX_PARTIALS];
        let mut active = 0usize;
        for (index, amp) in self.current_partial_amplitudes.iter_mut().enumerate() {
            if index < raw_count {
                let raw = self.partials.partials[index].amplitude.max(0.0);
                let kept = if eco_amp_floor > 0.0 && raw < eco_amp_floor {
                    0.0
                } else {
                    raw
                };
                target_amps[index] = kept;
                if kept > 1e-6 || *amp > 1e-5 {
                    active = index + 1;
                } else if *amp <= 1e-5 {
                    *amp = 0.0;
                }
            } else if *amp > 1e-5 {
                active = index + 1;
            } else {
                *amp = 0.0;
            }
        }
        if self.target[2] < 0.5 || active == 0 {
            self.dc_x1 = [0.0; 2];
            self.dc_y1 = [0.0; 2];
            if active == 0 {
                self.current_norm_sum = 0.0;
            }
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        let requested_unison = (self.target[4] as usize).clamp(1, MAX_UNISON);
        let target_unison = if self.quality_tier >= 2 {
            1
        } else if self.quality_tier == 1 {
            requested_unison.min(2)
        } else {
            requested_unison
        };
        let layout_unison = if target_unison > self.last_requested_unison {
            for voice in self.last_requested_unison..target_unison {
                self.running_phases[voice] = self.running_phases[0];
                self.unison_gains[voice] = 0.0;
            }
            self.last_requested_unison = target_unison;
            target_unison
        } else {
            target_unison.max(self.last_requested_unison)
        };
        let voice_limit = layout_unison.clamp(1, MAX_UNISON);
        let placement_center = (layout_unison as f32 - 1.0) * 0.5;
        let mut amplitude_sum = 0.0f32;
        for &amp in &target_amps[..active] {
            amplitude_sum += amp;
        }
        let bank_normalizer = if amplitude_sum > 1e-6 {
            1.0 / amplitude_sum
        } else {
            1.0
        };
        let reference_fundamental = self.partials.fundamental.max(1.0);
        let sync_on = self.target[10] >= 0.5 && sync.is_some();
        let frames = left.len();

        // Hoist drive transfer normalization once per block (depends only on target[6..=9]).
        let drive = self.target[6];
        let drive_shape = self.target[7] as u32;
        let drive_bias = self.target[8];
        let drive_mix = self.target[9];
        let drive_active = drive > 0.0001 && drive_mix > 0.0001;
        let drive_offset = drive_bias * 0.75;
        let (drive_center, drive_inv_norm) = if drive_active {
            let center = apply_drive_transfer(drive_offset, drive, drive_shape);
            let pos = (apply_drive_transfer(1.0 + drive_offset, drive, drive_shape) - center).abs();
            let neg =
                (apply_drive_transfer(-1.0 + drive_offset, drive, drive_shape) - center).abs();
            (center, 1.0 / pos.max(neg).max(1e-6))
        } else {
            (0.0, 1.0)
        };

        let norm_settled = if amplitude_sum > 1e-6 {
            (amplitude_sum - self.current_norm_sum).abs() < 1e-5
        } else {
            self.current_norm_sum <= 1e-6
        };

        // Fast path when no hard-sync is active and frequency/detune/unison/partials have settled:
        // advance each active partial with a block-seeded QuadraturePhasor (0 libm sin() per sample!).
        let settled = !sync_on
            && norm_settled
            && (self.target[0] - self.current_frequency).abs()
                <= self.target[0].abs() * 1e-5 + 1e-3
            && (self.target[1] - self.current_amplitude).abs() < 1e-5
            && (self.target[5] - self.current_detune).abs() <= self.target[5].abs() * 1e-5 + 1e-4
            && (self.target[3] - self.current_spread).abs() < 1e-4
            && self.last_requested_unison == target_unison
            && (0..voice_limit).all(|v| {
                let tgt = if v < target_unison { 1.0 } else { 0.0 };
                (tgt - self.unison_gains[v]).abs() < 1e-4
            })
            && (0..active)
                .all(|i| (target_amps[i] - self.current_partial_amplitudes[i]).abs() < 1e-5);

        if settled {
            if self.current_amplitude <= 1e-6 {
                self.dc_x1 = [0.0; 2];
                self.dc_y1 = [0.0; 2];
                left.fill(0.0);
                right.fill(0.0);
                return;
            }
            left.fill(0.0);
            right.fill(0.0);
            let pitch_ratio = self.current_frequency.max(1.0) as f64 / reference_fundamental as f64;
            let inv_sr = 1.0 / self.sample_rate;
            let nyquist = self.sample_rate * 0.5;
            let mut contributing = 0usize;
            for voice in 0..voice_limit {
                let voice_gain = self.unison_gains[voice];
                if voice_gain <= 1e-4 {
                    continue;
                }
                contributing += 1;
                let voice_offset = voice as f32 - placement_center;
                let detune_semitones = voice_offset * self.current_detune / 100.0;
                let detune_ratio = 2.0f64.powf(detune_semitones as f64 / 12.0);
                let pan = if layout_unison > 1 {
                    (0.5 + voice_offset * (self.current_spread / (layout_unison - 1) as f32))
                        .clamp(0.0, 1.0)
                } else {
                    0.5
                };
                let pan_l = (1.0 - pan).sqrt() * voice_gain;
                let pan_r = pan.sqrt() * voice_gain;

                // Seed per-partial quadrature phasors once per block for this voice.
                let mut phasors =
                    [manifold_node::dsp_math::QuadraturePhasor::new(0.0, 0.0); MAX_PARTIALS];
                let mut amps = [0.0f32; MAX_PARTIALS];
                let mut n_active = 0usize;
                for index in 0..active {
                    let amp = self.current_partial_amplitudes[index];
                    if amp <= 1e-6 {
                        continue;
                    }
                    let rendered_frequency =
                        self.partials.partials[index].frequency as f64 * pitch_ratio * detune_ratio;
                    if rendered_frequency <= 0.0 || rendered_frequency >= nyquist {
                        continue;
                    }
                    // Smooth Nyquist fade over 0.45..0.495 sr prevents pop on pitch sweeps.
                    let nyq_taper = if rendered_frequency > self.sample_rate * 0.45 {
                        ((nyquist - rendered_frequency) / (self.sample_rate * 0.05)).clamp(0.0, 1.0)
                            as f32
                    } else {
                        1.0
                    };
                    let inc = TAU * rendered_frequency * inv_sr;
                    let start_phase = self.running_phases[voice][index];
                    phasors[n_active] =
                        manifold_node::dsp_math::QuadraturePhasor::new(start_phase, inc);
                    amps[n_active] = amp * nyq_taper;
                    self.running_phases[voice][index] =
                        manifold_node::dsp_math::wrap_tau_f64(start_phase + inc * frames as f64);
                    n_active += 1;
                }

                for frame in 0..frames {
                    let mut voice_sample = 0.0f32;
                    for slot in 0..n_active {
                        let (s, _) = phasors[slot].step();
                        voice_sample += s as f32 * amps[slot];
                    }
                    voice_sample *= bank_normalizer;
                    if drive_active {
                        let wet = ((apply_drive_transfer(
                            voice_sample + drive_offset,
                            drive,
                            drive_shape,
                        ) - drive_center)
                            * drive_inv_norm)
                            .clamp(-1.0, 1.0);
                        voice_sample =
                            (voice_sample + (wet - voice_sample) * drive_mix).clamp(-1.0, 1.0);
                    } else {
                        voice_sample = voice_sample.clamp(-1.0, 1.0);
                    }
                    if !voice_sample.is_finite() {
                        voice_sample = 0.0;
                    }
                    left[frame] += voice_sample * pan_l;
                    right[frame] += voice_sample * pan_r;
                }
            }
            let scale = if contributing > 0 {
                self.current_amplitude / (contributing as f32).sqrt()
            } else {
                0.0
            };
            if drive_active {
                for frame in 0..frames {
                    let l = left[frame] * scale;
                    let r = right[frame] * scale;
                    let l = if l.is_finite() { l } else { 0.0 };
                    let r = if r.is_finite() { r } else { 0.0 };
                    left[frame] = self.block_dc(0, l);
                    right[frame] = self.block_dc(1, r);
                }
            } else {
                self.dc_x1 = [0.0; 2];
                self.dc_y1 = [0.0; 2];
                for frame in 0..frames {
                    let l = left[frame] * scale;
                    let r = right[frame] * scale;
                    left[frame] = if l.is_finite() { l } else { 0.0 };
                    right[frame] = if r.is_finite() { r } else { 0.0 };
                }
            }
            return;
        }

        let inv_sr = 1.0 / self.sample_rate;
        let inv_tau = 1.0 / std::f32::consts::TAU;
        for frame in 0..frames {
            if sync_on && let Some(sync) = sync {
                let sample = sync[frame];
                if self.previous_sync <= 0.0 && sample > 0.0 {
                    self.reset();
                }
                self.previous_sync = sample;
            }
            let next_freq = self.current_frequency
                + (self.target[0] - self.current_frequency) * self.frequency_smoothing;
            self.current_frequency = if next_freq == self.current_frequency {
                self.target[0]
            } else {
                next_freq
            };
            let next_amp = self.current_amplitude
                + (self.target[1] - self.current_amplitude) * self.amplitude_smoothing;
            self.current_amplitude = if next_amp == self.current_amplitude {
                self.target[1]
            } else {
                next_amp
            };
            let next_det = self.current_detune
                + (self.target[5] - self.current_detune) * self.detune_smoothing;
            self.current_detune = if next_det == self.current_detune {
                self.target[5]
            } else {
                next_det
            };
            let next_spr = self.current_spread
                + (self.target[3] - self.current_spread) * self.spread_smoothing;
            self.current_spread = if next_spr == self.current_spread {
                self.target[3]
            } else {
                next_spr
            };
            let pitch_ratio = self.current_frequency.max(1.0) as f64 / reference_fundamental as f64;
            let mut live_amp_sum = 0.0f32;
            for (cur, &tgt) in self.current_partial_amplitudes[..active]
                .iter_mut()
                .zip(&target_amps[..active])
            {
                *cur += (tgt - *cur) * self.partial_smoothing;
                live_amp_sum += cur.max(0.0);
            }
            if amplitude_sum > 1e-6 {
                if self.current_norm_sum <= 1e-6 {
                    // Zero-to-nonzero attack: start denominator at target sum so the 5 ms
                    // partial attack envelope glides cleanly up from 0 instead of jumping to 1.
                    self.current_norm_sum = amplitude_sum;
                } else {
                    self.current_norm_sum +=
                        (amplitude_sum - self.current_norm_sum) * self.partial_smoothing;
                }
            } else if live_amp_sum <= 1e-6 {
                // Only clear the denominator once all retiring partials have reached silence,
                // avoiding any boost spike during last-partial release.
                self.current_norm_sum = 0.0;
            }
            let live_normalizer = if self.current_norm_sum > 1e-6 {
                1.0 / self.current_norm_sum.max(live_amp_sum)
            } else {
                1.0
            };
            let mut stereo = [0.0f32; 2];
            let mut contributing = 0;
            let mut higher_active = false;
            for voice in 0..voice_limit {
                let target_gain = if voice < target_unison { 1.0 } else { 0.0 };
                self.unison_gains[voice] +=
                    (target_gain - self.unison_gains[voice]) * self.unison_smoothing;
                let voice_gain = self.unison_gains[voice];
                if voice >= target_unison && voice_gain > 1e-4 {
                    higher_active = true;
                }
                if voice_gain <= 1e-4 {
                    continue;
                }
                contributing += 1;
                let voice_offset = voice as f32 - placement_center;
                let detune_semitones = voice_offset * self.current_detune / 100.0;
                let detune_ratio =
                    manifold_node::dsp_math::fast_exp2(detune_semitones * (1.0 / 12.0)) as f64;
                let mut voice_sample = 0.0f32;
                for index in 0..active {
                    let partial_amplitude = self.current_partial_amplitudes[index];
                    if partial_amplitude <= 1e-6 {
                        continue;
                    }
                    let rendered_frequency =
                        self.partials.partials[index].frequency as f64 * pitch_ratio * detune_ratio;
                    if rendered_frequency <= 0.0 || rendered_frequency >= self.sample_rate * 0.5 {
                        continue;
                    }
                    let nyq_taper = if rendered_frequency > self.sample_rate * 0.45 {
                        ((self.sample_rate * 0.5 - rendered_frequency) / (self.sample_rate * 0.05))
                            .clamp(0.0, 1.0) as f32
                    } else {
                        1.0
                    };
                    let phase = &mut self.running_phases[voice][index];
                    let s = manifold_node::dsp_math::fast_sin_unit(*phase as f32 * inv_tau);
                    voice_sample += s * partial_amplitude * nyq_taper;
                    *phase = manifold_node::dsp_math::wrap_tau_f64(
                        *phase + TAU * rendered_frequency * inv_sr,
                    );
                }
                voice_sample *= live_normalizer;
                if drive_active {
                    let wet =
                        ((apply_drive_transfer(voice_sample + drive_offset, drive, drive_shape)
                            - drive_center)
                            * drive_inv_norm)
                            .clamp(-1.0, 1.0);
                    voice_sample =
                        (voice_sample + (wet - voice_sample) * drive_mix).clamp(-1.0, 1.0);
                } else {
                    voice_sample = voice_sample.clamp(-1.0, 1.0);
                }
                if !voice_sample.is_finite() {
                    voice_sample = 0.0;
                }
                voice_sample *= voice_gain;
                let pan = if layout_unison > 1 {
                    (0.5 + voice_offset * (self.current_spread / (layout_unison - 1) as f32))
                        .clamp(0.0, 1.0)
                } else {
                    0.5
                };
                stereo[0] += voice_sample * (1.0 - pan).sqrt();
                stereo[1] += voice_sample * pan.sqrt();
            }
            if !higher_active {
                self.last_requested_unison = target_unison;
            }
            let unison_normalizer = if contributing > 0 {
                1.0 / (contributing as f32).sqrt()
            } else {
                0.0
            };
            let mut out_l = stereo[0] * unison_normalizer * self.current_amplitude;
            let mut out_r = stereo[1] * unison_normalizer * self.current_amplitude;
            if !out_l.is_finite() {
                out_l = 0.0;
            }
            if !out_r.is_finite() {
                out_r = 0.0;
            }
            if drive_active {
                out_l = self.block_dc(0, out_l);
                out_r = self.block_dc(1, out_r);
            } else {
                self.dc_x1 = [0.0; 2];
                self.dc_y1 = [0.0; 2];
            }
            left[frame] = out_l;
            right[frame] = out_r;
        }
    }
}

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    params
        .get_mut(id as usize)
        .map(|slot| {
            *slot = match id {
                0 => value.clamp(1.0, 20_000.0),
                1 | 2 | 3 | 9 | 10 => value.clamp(0.0, 1.0),
                4 => value.round().clamp(1.0, MAX_UNISON as f32),
                5 => value.clamp(0.0, 100.0),
                6 => value.clamp(0.0, 20.0),
                7 => value.round().clamp(0.0, 3.0),
                8 => value.clamp(-1.0, 1.0),
                _ => return false,
            };
            true
        })
        .unwrap_or(false)
}

fn apply_drive_transfer(sample: f32, drive: f32, shape: u32) -> f32 {
    if drive <= 0.0001 {
        return sample.clamp(-1.0, 1.0);
    }
    match shape {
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
            manifold_node::dsp_math::fast_tanh(sample * gain)
                / manifold_node::dsp_math::fast_tanh(gain).max(1e-6)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_upload_is_atomic_and_bounded() {
        let mut bank = SineBank::new(48_000.0, DEFAULTS);
        let mut set = PartialSet {
            count: 1,
            ..PartialSet::default()
        };
        set.partials[0] = Partial {
            frequency: 440.0,
            amplitude: 1.0,
            phase: 0.0,
            decay_rate: 0.0,
        };
        assert!(bank.load_partials(set));
        let mut invalid = set;
        invalid.partials[0].frequency = f32::NAN;
        assert!(!bank.load_partials(invalid));
        assert_eq!(bank.partials.partials[0].frequency, 440.0);
    }

    #[test]
    fn manual_bank_is_stereo_and_audible() {
        let mut params = DEFAULTS;
        params[1] = 0.8;
        let mut bank = SineBank::new(48_000.0, params);
        let mut set = PartialSet {
            count: 1,
            ..PartialSet::default()
        };
        set.partials[0] = Partial {
            frequency: 440.0,
            amplitude: 1.0,
            phase: 0.0,
            decay_rate: 0.0,
        };
        assert!(bank.load_partials(set));
        let mut left = [0.0; 128];
        let mut right = [0.0; 128];
        bank.process_planar(None, [&mut left, &mut right]);
        assert_eq!(left, right);
        assert!(left.iter().any(|value| value.abs() > 0.01));
    }

    #[test]
    fn driven_biased_sine_bank_stays_dc_clean_and_resets_blocker() {
        let sr = 48_000.0;
        let mut params = DEFAULTS;
        params[0] = 220.0;
        params[1] = 0.8;
        params[6] = 13.524; // drive
        params[7] = 2.0; // hard-clip shape
        params[8] = 0.228; // driveBias
        params[9] = 0.964; // driveMix
        let mut bank = SineBank::new(sr, params);
        let mut set = PartialSet {
            fundamental: 220.0,
            count: 1,
            ..PartialSet::default()
        };
        set.partials[0] = Partial {
            frequency: 220.0,
            amplitude: 1.0,
            phase: 0.0,
            decay_rate: 0.0,
        };
        assert!(bank.load_partials(set));

        let total = 24_000;
        let mut out_l = vec![0.0_f32; total];
        let mut out_r = vec![0.0_f32; total];
        for start in (0..total).step_by(128) {
            let end = (start + 128).min(total);
            bank.process_planar(None, [&mut out_l[start..end], &mut out_r[start..end]]);
        }
        assert!(out_l.iter().all(|v| v.is_finite()));
        assert!(out_r.iter().all(|v| v.is_finite()));
        let steady_l = &out_l[8_000..];
        let steady_r = &out_r[8_000..];
        let mean_l = steady_l.iter().copied().sum::<f32>() / steady_l.len() as f32;
        let mean_r = steady_r.iter().copied().sum::<f32>() / steady_r.len() as f32;
        let rms_l = (steady_l.iter().map(|v| v * v).sum::<f32>() / steady_l.len() as f32).sqrt();
        assert!(rms_l > 0.1, "expected audible driven output, rms={rms_l}");
        assert!(
            mean_l.abs() < 0.02 && mean_r.abs() < 0.02,
            "driven biased sine-bank leaked DC: mean_l={mean_l}, mean_r={mean_r}"
        );

        // Reset clears DC blocker history cleanly.
        bank.reset();
        assert_eq!(bank.dc_x1, [0.0; 2]);
        assert_eq!(bank.dc_y1, [0.0; 2]);
    }

    #[test]
    fn enabling_second_partial_at_crest_glides_normalization_without_step() {
        let sr = 48_000.0;
        let mut params = DEFAULTS;
        params[0] = 440.0;
        params[1] = 1.0;
        params[6] = 0.0; // drive off
        let mut bank = SineBank::new(sr, params);
        let mut one = PartialSet {
            fundamental: 440.0,
            count: 1,
            ..PartialSet::default()
        };
        one.partials[0] = Partial {
            frequency: 440.0,
            amplitude: 1.0,
            phase: 0.0,
            decay_rate: 0.0,
        };
        assert!(bank.load_partials(one));
        // Settle partial 1 for 250 ms, then advance to near a positive sine crest.
        let mut settle_l = vec![0.0_f32; 12_000];
        let mut settle_r = vec![0.0_f32; 12_000];
        bank.process_planar(None, [&mut settle_l, &mut settle_r]);
        let mut before_crest = 0.0_f32;
        let mut one_l = [0.0_f32; 1];
        let mut one_r = [0.0_f32; 1];
        for _ in 0..256 {
            bank.process_planar(None, [&mut one_l, &mut one_r]);
            before_crest = one_l[0];
            if before_crest > 0.69 {
                break;
            }
        }
        assert!(
            before_crest > 0.69,
            "expected near crest, got {before_crest}"
        );

        // Enable second partial with equal amplitude; first sample must NOT drop by 50%!
        let mut two = one;
        two.count = 2;
        two.partials[1] = Partial {
            frequency: 880.0,
            amplitude: 1.0,
            phase: 0.0,
            decay_rate: 0.0,
        };
        assert!(bank.load_partials(two));
        let mut next_l = [0.0_f32; 16];
        let mut next_r = [0.0_f32; 16];
        bank.process_planar(None, [&mut next_l, &mut next_r]);
        let step = (next_l[0] - before_crest).abs();
        assert!(
            step < 0.05,
            "enabling second partial at crest stepped by {step} (before={before_crest}, after={})",
            next_l[0]
        );
    }

    fn dft_magnitude(samples: &[f32], freq_hz: f64, sr: f64) -> f64 {
        let mut re = 0.0_f64;
        let mut im = 0.0_f64;
        for (i, &x) in samples.iter().enumerate() {
            let angle = TAU * freq_hz * i as f64 / sr;
            re += x as f64 * angle.cos();
            im -= x as f64 * angle.sin();
        }
        2.0 * (re * re + im * im).sqrt() / samples.len() as f64
    }

    #[test]
    fn j01_enabling_second_partial_at_crest_matches_control_and_settled_reference() {
        for &sr in &[48_000.0_f32, 96_000.0_f32] {
            for &block_size in &[16usize, 127, 128] {
                let mut params = DEFAULTS;
                params[0] = 125.0;
                params[1] = 1.0;
                params[6] = 0.0; // drive off

                let make_set = |a0: f32, a1: f32| {
                    let mut set = PartialSet {
                        fundamental: 125.0,
                        count: 2,
                        ..PartialSet::default()
                    };
                    set.partials[0] = Partial {
                        frequency: 125.0,
                        amplitude: a0,
                        phase: 0.0,
                        decay_rate: 0.0,
                    };
                    set.partials[1] = Partial {
                        frequency: 250.0,
                        amplitude: a1,
                        phase: 0.0,
                        decay_rate: 0.0,
                    };
                    set
                };

                let mut bank = SineBank::new(sr, params);
                let mut control = SineBank::new(sr, params);
                let mut steady_ref = SineBank::new(sr, params);
                assert!(bank.load_partials(make_set(1.0, 0.0)));
                assert!(control.load_partials(make_set(1.0, 0.0)));
                assert!(steady_ref.load_partials(make_set(1.0, 1.0)));

                // Run 250 ms in `block_size` chunks, then step to the next positive crest of 125 Hz.
                let settle_frames = (0.25 * sr) as usize;
                let mut l = vec![0.0_f32; block_size];
                let mut r = vec![0.0_f32; block_size];
                let mut cl = vec![0.0_f32; block_size];
                let mut cr = vec![0.0_f32; block_size];
                let mut rl = vec![0.0_f32; block_size];
                let mut rr = vec![0.0_f32; block_size];

                let mut done = 0usize;
                while done < settle_frames {
                    let n = (settle_frames - done).min(block_size);
                    bank.process_planar(None, [&mut l[..n], &mut r[..n]]);
                    control.process_planar(None, [&mut cl[..n], &mut cr[..n]]);
                    steady_ref.process_planar(None, [&mut rl[..n], &mut rr[..n]]);
                    done += n;
                }

                // Step one sample at a time until partial 1 is at a positive crest.
                let mut prev = 0.0_f32;
                let mut at_crest = false;
                for _ in 0..(sr as usize / 60) {
                    bank.process_planar(None, [&mut l[..1], &mut r[..1]]);
                    control.process_planar(None, [&mut cl[..1], &mut cr[..1]]);
                    steady_ref.process_planar(None, [&mut rl[..1], &mut rr[..1]]);
                    if prev > 0.70 && l[0] <= prev {
                        at_crest = true;
                        break;
                    }
                    prev = l[0];
                }
                assert!(at_crest, "failed to reach positive crest at sr={sr}");

                // Enable 2nd partial on `bank` only; compare first sample against unchanged control.
                assert!(bank.load_partials(make_set(1.0, 1.0)));
                bank.process_planar(None, [&mut l, &mut r]);
                control.process_planar(None, [&mut cl, &mut cr]);
                steady_ref.process_planar(None, [&mut rl, &mut rr]);

                let first_dev = (l[0] - cl[0]).abs();
                assert!(
                    first_dev < 0.005,
                    "sr={sr} block={block_size}: first-sample deviation {first_dev} >= 0.005 (bank={}, ctrl={})",
                    l[0],
                    cl[0]
                );

                // Run another 250 ms to settle, then measure exact integer-cycle DFT magnitudes.
                let mut done2 = 0usize;
                while done2 < settle_frames {
                    let n = (settle_frames - done2).min(block_size);
                    bank.process_planar(None, [&mut l[..n], &mut r[..n]]);
                    steady_ref.process_planar(None, [&mut rl[..n], &mut rr[..n]]);
                    done2 += n;
                }

                // 48000 / 125 = 384 samples/cycle; 8 cycles = 3072 @ 48k, 6144 @ 96k.
                let window = (sr as usize / 125) * 8;
                let mut bank_win = vec![0.0_f32; window];
                let mut bank_win_r = vec![0.0_f32; window];
                let mut ref_win = vec![0.0_f32; window];
                let mut ref_win_r = vec![0.0_f32; window];
                let mut pos = 0usize;
                while pos < window {
                    let n = (window - pos).min(block_size);
                    bank.process_planar(
                        None,
                        [&mut bank_win[pos..pos + n], &mut bank_win_r[pos..pos + n]],
                    );
                    steady_ref.process_planar(
                        None,
                        [&mut ref_win[pos..pos + n], &mut ref_win_r[pos..pos + n]],
                    );
                    pos += n;
                }

                let m125_bank = dft_magnitude(&bank_win, 125.0, sr as f64);
                let m125_ref = dft_magnitude(&ref_win, 125.0, sr as f64);
                let m250_bank = dft_magnitude(&bank_win, 250.0, sr as f64);
                let m250_ref = dft_magnitude(&ref_win, 250.0, sr as f64);
                assert!(
                    (m125_bank - m125_ref).abs() < 0.001,
                    "sr={sr} block={block_size}: 125 Hz settled mag {m125_bank} vs ref {m125_ref}"
                );
                assert!(
                    (m250_bank - m250_ref).abs() < 0.001,
                    "sr={sr} block={block_size}: 250 Hz settled mag {m250_bank} vs ref {m250_ref}"
                );
            }
        }
    }

    #[test]
    fn j01_attack_from_silence_and_release_to_silence_are_smooth() {
        let sr = 48_000.0_f32;
        let mut params = DEFAULTS;
        params[0] = 125.0;
        params[1] = 1.0;
        params[6] = 0.0;

        let make_set = |a0: f32, a1: f32| {
            let mut set = PartialSet {
                fundamental: 125.0,
                count: 2,
                ..PartialSet::default()
            };
            // Start at phase pi/2 so sin(phase) = 1.0 on sample 0, making the envelope directly visible.
            set.partials[0] = Partial {
                frequency: 125.0,
                amplitude: a0,
                phase: std::f32::consts::FRAC_PI_2,
                decay_rate: 0.0,
            };
            set.partials[1] = Partial {
                frequency: 250.0,
                amplitude: a1,
                phase: 0.0,
                decay_rate: 0.0,
            };
            set
        };

        let mut bank = SineBank::new(sr, params);
        assert!(bank.load_partials(make_set(0.0, 0.0)));
        let mut l = vec![0.0_f32; 512];
        let mut r = vec![0.0_f32; 512];
        bank.process_planar(None, [&mut l, &mut r]);
        assert!(l.iter().all(|&v| v == 0.0));

        // Attack [0, 0] -> [1, 0]: first sample must be small (~0.004 * 0.707 = 0.003), not ~0.707!
        assert!(bank.load_partials(make_set(1.0, 0.0)));
        let mut atk_l = vec![0.0_f32; 4096];
        let mut atk_r = vec![0.0_f32; 4096];
        bank.process_planar(None, [&mut atk_l, &mut atk_r]);
        assert!(
            atk_l[0].abs() < 0.02,
            "attack from silence jumped on sample 0: {}",
            atk_l[0]
        );
        // Envelope must rise smoothly over the first ~20 samples (near cos=1 peak).
        assert!(
            atk_l[10] > atk_l[0] * 5.0,
            "attack did not fade in smoothly: s0={}, s10={}",
            atk_l[0],
            atk_l[10]
        );
        let settled_peak = atk_l[2048..].iter().fold(0.0_f32, |m, &v| m.max(v.abs()));
        assert!(
            (settled_peak - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01,
            "attack did not settle to expected peak, got {settled_peak}"
        );

        // Release [1, 0] -> [0, 0]: cycle peaks must decay monotonically with no boost spike.
        assert!(bank.load_partials(make_set(0.0, 0.0)));
        let cycle = (sr as usize) / 125; // 384 samples
        let mut rel_l = vec![0.0_f32; cycle * 20];
        let mut rel_r = vec![0.0_f32; cycle * 20];
        bank.process_planar(None, [&mut rel_l, &mut rel_r]);

        let mut prev_peak = settled_peak + 1e-3;
        for c in 0..15 {
            let peak = rel_l[c * cycle..(c + 1) * cycle]
                .iter()
                .fold(0.0_f32, |m, &v| m.max(v.abs()));
            assert!(
                peak <= prev_peak,
                "release cycle {c} spiked above previous peak: {peak} > {prev_peak}"
            );
            prev_peak = peak;
        }
        let tail_peak = rel_l[cycle * 18..]
            .iter()
            .fold(0.0_f32, |m, &v| m.max(v.abs()));
        assert!(
            tail_peak < 1e-4,
            "release did not decay to silence, tail_peak={tail_peak}"
        );
    }

    #[test]
    fn quality_tier_scales_unison_and_prunes_tiny_partials_without_level_drop() {
        let sr = 48_000.0_f32;
        let mut set = PartialSet {
            count: MAX_PARTIALS,
            fundamental: 220.0,
            partials: [Partial {
                frequency: 0.0,
                amplitude: 0.0,
                phase: 0.0,
                decay_rate: 0.0,
            }; MAX_PARTIALS],
        };
        // 4 dominant harmonics + 60 sub--48 dB dust partials.
        for (i, slot) in set.partials.iter_mut().enumerate() {
            *slot = Partial {
                frequency: 220.0 * (i + 1) as f32,
                amplitude: if i < 4 { 1.0 / (i + 1) as f32 } else { 0.001 },
                phase: 0.0,
                decay_rate: 0.0,
            };
        }

        let make_bank = |tier: u8| {
            let mut b = SineBank::new(sr, DEFAULTS);
            b.set_parameter(0, 220.0);
            b.set_parameter(1, 0.8);
            b.set_parameter(2, 1.0);
            b.set_parameter(3, 0.8);
            b.set_parameter(4, 6.0);
            b.set_parameter(5, 18.0);
            b.set_quality_tier(tier);
            assert!(b.load_partials(set));
            b
        };

        let mut studio = make_bank(0);
        let mut live = make_bank(1);
        let mut eco = make_bank(2);
        let mut l_s = vec![0.0f32; 4096];
        let mut r_s = vec![0.0f32; 4096];
        let mut l_l = vec![0.0f32; 4096];
        let mut r_l = vec![0.0f32; 4096];
        let mut l_e = vec![0.0f32; 4096];
        let mut r_e = vec![0.0f32; 4096];

        studio.process_planar(None, [&mut l_s, &mut r_s]);
        live.process_planar(None, [&mut l_l, &mut r_l]);
        eco.process_planar(None, [&mut l_e, &mut r_e]);

        // Studio keeps all 6 unison voices; Live caps at 2; Eco caps at 1 and prunes < -48 dB partials.
        assert_eq!(studio.last_requested_unison, 6);
        assert_eq!(live.last_requested_unison, 2);
        assert_eq!(eco.last_requested_unison, 1);
        assert!(eco.current_partial_amplitudes[0] > 0.5);
        assert!(eco.current_partial_amplitudes[4] < 1e-4);

        let rms = |buf: &[f32]| (buf.iter().map(|&x| x * x).sum::<f32>() / buf.len() as f32).sqrt();
        let rms_s = rms(&l_s[2048..]);
        let rms_l = rms(&l_l[2048..]);
        let rms_e = rms(&l_e[2048..]);
        assert!(rms_s > 0.1 && rms_l > 0.1 && rms_e > 0.1);
        // Eco stays centered mono (L == R) with gain matched closely to Studio.
        let lr_diff = l_e[2048..]
            .iter()
            .zip(&r_e[2048..])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            lr_diff < 1e-5,
            "Eco single-voice should be mono-centered, diff={lr_diff}"
        );
        assert!(
            (rms_e / rms_s) > 0.5 && (rms_e / rms_s) < 2.0,
            "Eco RMS drifted wildly from Studio: studio={rms_s} eco={rms_e}"
        );
    }
}
