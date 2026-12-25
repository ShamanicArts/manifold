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
    unison_gains: [f32; MAX_UNISON],
    last_requested_unison: usize,
    previous_sync: f32,
    dc_r: f32,
    dc_x1: [f32; 2],
    dc_y1: [f32; 2],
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
            unison_gains: [0.0; MAX_UNISON],
            last_requested_unison: 1,
            previous_sync: 0.0,
            dc_r: (-TAU * 12.0 / rate).exp() as f32,
            dc_x1: [0.0; 2],
            dc_y1: [0.0; 2],
        };
        node.reset();
        node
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
        // Keep rendering any retiring partials until their smoothed amplitude finishes fading out.
        let mut active = self.partials.count;
        for (index, amp) in self
            .current_partial_amplitudes
            .iter_mut()
            .enumerate()
            .skip(self.partials.count)
        {
            if *amp > 1e-5 {
                active = index + 1;
            } else {
                *amp = 0.0;
            }
        }
        if self.target[2] < 0.5 || active == 0 {
            self.dc_x1 = [0.0; 2];
            self.dc_y1 = [0.0; 2];
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        let target_unison = self.target[4] as usize;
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
        let amplitude_sum: f32 = self.partials.partials[..active]
            .iter()
            .map(|p| p.amplitude.max(0.0))
            .sum();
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

        // Fast path when no hard-sync is active and frequency/detune/unison/partials have settled:
        // advance each active partial with a block-seeded QuadraturePhasor (0 libm sin() per sample!).
        let settled = !sync_on
            && (self.target[0] - self.current_frequency).abs() < 1e-3
            && (self.target[1] - self.current_amplitude).abs() < 1e-5
            && (self.target[5] - self.current_detune).abs() < 1e-4
            && (self.target[3] - self.current_spread).abs() < 1e-4
            && self.last_requested_unison == target_unison
            && (0..voice_limit).all(|v| {
                let tgt = if v < target_unison { 1.0 } else { 0.0 };
                (tgt - self.unison_gains[v]).abs() < 1e-4
            })
            && (0..active).all(|i| {
                (self.partials.partials[i].amplitude - self.current_partial_amplitudes[i]).abs()
                    < 1e-5
            });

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
            self.current_frequency +=
                (self.target[0] - self.current_frequency) * self.frequency_smoothing;
            self.current_amplitude +=
                (self.target[1] - self.current_amplitude) * self.amplitude_smoothing;
            self.current_detune += (self.target[5] - self.current_detune) * self.detune_smoothing;
            self.current_spread += (self.target[3] - self.current_spread) * self.spread_smoothing;
            let pitch_ratio = self.current_frequency.max(1.0) as f64 / reference_fundamental as f64;
            let mut live_amp_sum = 0.0f32;
            for index in 0..active {
                self.current_partial_amplitudes[index] += (self.partials.partials[index].amplitude
                    - self.current_partial_amplitudes[index])
                    * self.partial_smoothing;
                live_amp_sum += self.current_partial_amplitudes[index].max(0.0);
            }
            let live_normalizer = if live_amp_sum > 1e-6 {
                1.0 / live_amp_sum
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
        // Advance to near the positive sine crest (~27 samples at 440 Hz / 48 kHz = quarter cycle).
        let mut l = [0.0_f32; 27];
        let mut r = [0.0_f32; 27];
        bank.process_planar(None, [&mut l, &mut r]);
        let before_crest = l[26];
        assert!(
            before_crest > 0.5,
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
}
