//! Bounded temporal partial extraction for the background source-analysis worker.
//! Audio callbacks only receive a selected, validated `PartialSet` snapshot.

use crate::sine_bank::{MAX_PARTIALS, Partial, PartialSet};
use manifold_pack_sampler::sample_analysis::analyze_stereo;
use std::f64::consts::TAU;
use std::ops::Range;

pub use manifold_node::protocol::partials::{MAX_TEMPORAL_FRAMES, TemporalFrame};

const WINDOW: usize = 2048;
const HOP: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtractionMode {
    HarmonicProjection,
    SpectralPeaks,
}

pub struct TemporalAnalysis {
    pub source_rate: f32,
    pub source_frames: usize,
    pub region: Range<usize>,
    pub global_fundamental: f32,
    pub global_partials: PartialSet,
    pub pitch_confidence: f32,
    pub mode: ExtractionMode,
    pub window_size: usize,
    pub hop_size: usize,
    pub frames: Vec<TemporalFrame>,
}

impl TemporalAnalysis {
    /// Prepare one source spectrum for Add or Morph on the worker/control side.
    /// This mirrors `TemporalPartialData::interpolateAtPosition`; the result can
    /// be published as a bounded target at a later audio block boundary.
    pub fn partials_at(&self, position: f32, smooth: f32, contrast: f32) -> PartialSet {
        interpolate_temporal_frames(&self.frames, position, smooth, contrast)
    }

    /// Exact starting source-PCM frame coordinate persisted on analyzed frame `index`.
    pub fn frame_source_start(&self, index: usize) -> Option<usize> {
        self.frames.get(index).map(|frame| frame.source_start)
    }

    /// Exact source-PCM window range `[start, end)` covered by analyzed frame `index`.
    pub fn frame_source_range(&self, index: usize) -> Option<Range<usize>> {
        let start = self.frame_source_start(index)?;
        let end = start.saturating_add(self.window_size).min(self.region.end);
        Some(start..end)
    }

    /// Center source-PCM frame coordinate of analyzed frame `index`.
    pub fn frame_source_center(&self, index: usize) -> Option<usize> {
        let range = self.frame_source_range(index)?;
        Some(range.start + (range.end - range.start) / 2)
    }

    /// Map a normalized `[0, 1]` playhead position back to the exact source-PCM
    /// start coordinate using the persisted per-frame coordinates rather than
    /// `index * hop_size`.
    pub fn source_frame_at_position(&self, position: f32) -> Option<usize> {
        let first = self.frames.first()?;
        if self.frames.len() == 1 {
            return Some(first.source_start);
        }
        let pos = position.clamp(0.0, 1.0);
        for pair in self.frames.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if b.position >= pos {
                let span = b.position - a.position;
                if span <= 1e-6 {
                    return Some(a.source_start);
                }
                let frac = ((pos - a.position) / span).clamp(0.0, 1.0) as f64;
                let delta = b.source_start as f64 - a.source_start as f64;
                return Some((a.source_start as f64 + delta * frac).round() as usize);
            }
        }
        self.frames.last().map(|frame| frame.source_start)
    }
}

/// Evaluate the original temporal interpolation at one playhead position.
/// Work is bounded by the published frame and partial counts.
pub fn interpolate_temporal_frames(
    frames: &[TemporalFrame],
    position: f32,
    smooth: f32,
    contrast: f32,
) -> PartialSet {
    let Some(first) = frames.first() else {
        return PartialSet::default();
    };
    if frames.len() == 1 {
        return first.partials;
    }
    let pos = position.clamp(0.0, 1.0);
    let smooth = smooth.clamp(0.0, 1.0);
    let contrast = contrast.clamp(0.0, 2.0);
    let mut lo = frames.len() - 1;
    let mut hi = frames.len() - 1;
    for index in 0..frames.len() - 1 {
        if frames[index + 1].position >= pos {
            lo = index;
            hi = index + 1;
            break;
        }
    }
    if lo == hi {
        return frames[lo].partials;
    }
    let a = frames[lo].partials;
    let b = frames[hi].partials;
    let span = frames[hi].position - frames[lo].position;
    let raw_frac = if span > 1e-6 {
        ((pos - frames[lo].position) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let frac = if smooth <= 0.001 {
        if raw_frac >= 0.5 { 1.0 } else { 0.0 }
    } else {
        let edge0 = 0.5 - 0.5 * smooth;
        let edge1 = 0.5 + 0.5 * smooth;
        if raw_frac <= edge0 {
            0.0
        } else if raw_frac >= edge1 {
            1.0
        } else {
            let t = (raw_frac - edge0) / (edge1 - edge0).max(1e-6);
            t * t * (3.0 - 2.0 * t)
        }
    };
    let mut out = PartialSet {
        fundamental: a.fundamental + (b.fundamental - a.fundamental) * frac,
        count: a.count.max(b.count),
        ..PartialSet::default()
    };
    for index in 0..out.count {
        let pa = if index < a.count {
            a.partials[index]
        } else {
            Partial::default()
        };
        let pb = if index < b.count {
            b.partials[index]
        } else {
            Partial::default()
        };
        // On partial birth or death, hold the active partial's pitch while its
        // amplitude fades smoothly from/to zero (avoids 0 Hz siren pitch sweeps).
        let frequency = if pa.frequency <= 0.01 && pb.frequency <= 0.01 {
            0.0
        } else if pa.frequency <= 0.01 {
            pb.frequency
        } else if pb.frequency <= 0.01 {
            pa.frequency
        } else {
            (pa.frequency.ln() + (pb.frequency.ln() - pa.frequency.ln()) * frac).exp()
        };
        let raw_amplitude = pa.amplitude + (pb.amplitude - pa.amplitude) * frac;
        let contrast_amplitude = if raw_amplitude > 0.001 {
            raw_amplitude.powf(1.15 - contrast * 0.45) * (1.0 + contrast * 0.85)
        } else {
            0.0
        };
        let gate_thresh = (0.006 - contrast * 0.002).max(1e-4);
        let gated_amplitude = if contrast_amplitude <= gate_thresh * 0.5 {
            0.0
        } else if contrast_amplitude < gate_thresh {
            let t = (contrast_amplitude - gate_thresh * 0.5) / (gate_thresh * 0.5);
            contrast_amplitude * t * t * (3.0 - 2.0 * t)
        } else {
            contrast_amplitude
        };
        out.partials[index] = Partial {
            frequency,
            amplitude: gated_amplitude,
            phase: pa.phase + (pb.phase - pa.phase) * frac,
            decay_rate: pa.decay_rate + (pb.decay_rate - pa.decay_rate) * frac,
        };
    }
    if smooth > 0.001 {
        let prev = frames[lo.saturating_sub(1)].partials;
        let next = frames[(hi + 1).min(frames.len() - 1)].partials;
        let smear_mix = 0.15 + smooth * 0.85;
        for index in 0..out.count {
            let prev_partial = if index < prev.count {
                prev.partials[index]
            } else {
                Partial::default()
            };
            let next_partial = if index < next.count {
                next.partials[index]
            } else {
                Partial::default()
            };
            let base = &mut out.partials[index];
            let average_amplitude =
                (prev_partial.amplitude + base.amplitude + next_partial.amplitude) / 3.0;
            let mut log_sum = 0.0;
            let mut log_weight = 0.0;
            for (frequency, weight) in [
                (prev_partial.frequency, 0.75),
                (base.frequency, 1.5),
                (next_partial.frequency, 0.75),
            ] {
                if frequency > 0.01 {
                    log_sum += frequency.ln() * weight;
                    log_weight += weight;
                }
            }
            let average_frequency = if log_weight > 0.0 {
                (log_sum / log_weight).exp()
            } else {
                base.frequency
            };
            base.amplitude += (average_amplitude - base.amplitude) * smear_mix;
            if average_frequency > 0.01 {
                base.frequency += (average_frequency - base.frequency) * smear_mix;
            }
        }
    }
    out
}

/// Source region uses absolute frame indices in the decoded stereo buffer.
/// Analysis may allocate and must run off the audio callback.
pub fn analyze_temporal_stereo(
    stereo: &[f32],
    source_rate: f32,
    region: Range<usize>,
    requested_frames: usize,
) -> Option<TemporalAnalysis> {
    let source_frames = stereo.len() / 2;
    if !stereo.len().is_multiple_of(2)
        || region.start >= region.end
        || region.end > source_frames
        || requested_frames == 0
        || requested_frames > MAX_TEMPORAL_FRAMES
        || region.len() < 256
    {
        return None;
    }
    let source = &stereo[region.start * 2..region.end * 2];
    let summary = analyze_stereo(source, source_rate)?;
    let mono: Vec<f32> = source
        .as_chunks::<2>()
        .0
        .iter()
        .map(|channels| 0.5 * (channels[0] + channels[1]))
        .collect();
    let window_size = WINDOW.min(mono.len());
    let possible = 1 + (mono.len() - window_size) / HOP;
    let frame_count = possible.min(requested_frames);
    let mono_energy: f64 = mono.iter().map(|sample| (*sample as f64).powi(2)).sum();
    let tracked_pitch = summary.pitch_hz.filter(|_| mono_energy > 1e-8);
    let mode = if tracked_pitch.is_some() {
        ExtractionMode::HarmonicProjection
    } else {
        ExtractionMode::SpectralPeaks
    };
    let global_size = mono.len().min(8192).next_power_of_two();
    let global_size = if global_size > mono.len() {
        global_size / 2
    } else {
        global_size
    };
    let global_start = if tracked_pitch.is_some() {
        (mono.len() - global_size) / 2
    } else {
        0
    };
    let global_partials = if global_size < 512 {
        PartialSet::default()
    } else if let Some(pitch) = tracked_pitch {
        harmonic_partials(
            &mono[global_start..global_start + global_size],
            source_rate,
            pitch,
        )
    } else {
        peak_partials_with_projection(&mono[..global_size], &mono, source_rate)
    };
    let global_fundamental = tracked_pitch.unwrap_or({
        if global_partials.count > 0 {
            global_partials.fundamental
        } else {
            0.0
        }
    });
    let mut frames = Vec::with_capacity(frame_count);
    let last_start = mono.len() - window_size;
    for index in 0..frame_count {
        let start = if frame_count == 1 {
            last_start / 2
        } else {
            last_start * index / (frame_count - 1)
        };
        let position = if last_start == 0 {
            0.5
        } else {
            start as f32 / last_start as f32
        };
        let window = &mono[start..start + window_size];
        let rms = (window
            .iter()
            .map(|sample| (*sample as f64).powi(2))
            .sum::<f64>()
            / window_size as f64)
            .sqrt() as f32;
        let mut partials = if let Some(pitch) = tracked_pitch {
            harmonic_partials(window, source_rate, pitch)
        } else {
            peak_partials(window, source_rate)
        };
        if tracked_pitch.is_none() && global_fundamental > 0.0 {
            partials.fundamental = global_fundamental;
        }
        let weight: f32 = partials.partials[..partials.count]
            .iter()
            .map(|partial| partial.amplitude)
            .sum();
        let brightness = if weight > 0.0 {
            (partials.partials[..partials.count]
                .iter()
                .map(|partial| partial.frequency * partial.amplitude)
                .sum::<f32>()
                / weight
                / (source_rate * 0.5))
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        frames.push(TemporalFrame {
            position,
            source_start: region.start + start,
            rms,
            brightness,
            partials,
        });
    }
    let effective_hop = if frame_count > 1 {
        last_start / (frame_count - 1)
    } else {
        HOP.min(mono.len())
    };
    Some(TemporalAnalysis {
        source_rate,
        source_frames,
        region,
        global_fundamental,
        global_partials,
        pitch_confidence: summary.pitch_confidence,
        mode,
        window_size,
        hop_size: effective_hop,
        frames,
    })
}

#[derive(Clone, Copy, Default)]
struct Projection {
    frequency: f32,
    amplitude: f32,
    phase: f32,
}

fn windowed_samples(window: &[f32]) -> (Vec<f64>, f64) {
    let mut sum = 0.0;
    let weighted = window
        .iter()
        .enumerate()
        .map(|(index, &sample)| {
            let hann = 0.5 - 0.5 * (TAU * index as f64 / (window.len() - 1) as f64).cos();
            sum += hann;
            sample as f64 * hann
        })
        .collect();
    (weighted, sum)
}

fn projection(weighted: &[f64], window_sum: f64, source_rate: f32, frequency: f32) -> Projection {
    let step = TAU * frequency as f64 / source_rate as f64;
    let (cos_step, sin_step) = (step.cos(), step.sin());
    let (mut cos_phase, mut sin_phase) = (1.0, 0.0);
    let mut re = 0.0;
    let mut im = 0.0;
    for &sample in weighted {
        re += sample * cos_phase;
        im -= sample * sin_phase;
        (cos_phase, sin_phase) = (
            cos_phase * cos_step - sin_phase * sin_step,
            sin_phase * cos_step + cos_phase * sin_step,
        );
    }
    Projection {
        frequency,
        amplitude: (2.0 * re.hypot(im) / window_sum) as f32,
        phase: im.atan2(re) as f32,
    }
}

fn harmonic_partials(window: &[f32], rate: f32, fundamental: f32) -> PartialSet {
    let (weighted, window_sum) = windowed_samples(window);
    let mut candidates = [Projection::default(); MAX_PARTIALS];
    let mut candidate_count = 0;
    let mut strongest = 0.0f32;
    for harmonic in 1..=MAX_PARTIALS {
        let expected = fundamental * harmonic as f32;
        if expected >= (rate * 0.475).min(24_000.0) {
            break;
        }
        let width = (expected * if harmonic == 1 { 0.03 } else { 0.025 }).max(6.0);
        let mut best = Projection::default();
        for step in 0..11 {
            let frequency = (expected + width * (step as f32 / 5.0 - 1.0))
                .clamp(20.0, (rate * 0.475).min(24_000.0));
            let candidate = projection(&weighted, window_sum, rate, frequency);
            if candidate.amplitude > best.amplitude {
                best = candidate;
            }
        }
        if best.amplitude > 1e-5 {
            strongest = strongest.max(best.amplitude);
            candidates[candidate_count] = best;
            candidate_count += 1;
        }
    }
    let mut result = PartialSet {
        fundamental,
        ..PartialSet::default()
    };
    if strongest > 0.0 {
        for candidate in candidates[..candidate_count].iter().copied() {
            if candidate.amplitude < strongest * 0.02 {
                continue;
            }
            result.partials[result.count] = Partial {
                frequency: candidate.frequency,
                amplitude: candidate.amplitude / strongest,
                phase: candidate.phase,
                decay_rate: 0.0,
            };
            result.count += 1;
        }
    }
    result
}

fn peak_partials(window: &[f32], rate: f32) -> PartialSet {
    peak_partials_with_projection(window, window, rate)
}

fn peak_partials_with_projection(
    fft_window: &[f32],
    measure_window: &[f32],
    rate: f32,
) -> PartialSet {
    let size = fft_window.len().next_power_of_two();
    let mut real = vec![0.0f32; size];
    let mut imag = vec![0.0f32; size];
    let (weighted, window_sum) = windowed_samples(measure_window);
    for (index, &sample) in fft_window.iter().enumerate() {
        let norm = index as f32 / (fft_window.len() - 1) as f32;
        let hann = 0.5 * (1.0 - (std::f32::consts::TAU * norm).cos());
        real[index] = sample * hann;
    }
    let bits = size.trailing_zeros();
    for index in 0..size {
        let reversed = index.reverse_bits() >> (usize::BITS - bits);
        if reversed > index {
            real.swap(index, reversed);
            imag.swap(index, reversed);
        }
    }
    let mut width = 2;
    while width <= size {
        let half = width / 2;
        for base in (0..size).step_by(width) {
            for offset in 0..half {
                let angle = -std::f32::consts::TAU * offset as f32 / width as f32;
                let (cos, sin) = (angle.cos(), angle.sin());
                let other = base + offset + half;
                let even = base + offset;
                let re = real[other] * cos - imag[other] * sin;
                let im = real[other] * sin + imag[other] * cos;
                real[other] = real[even] - re;
                imag[other] = imag[even] - im;
                real[even] += re;
                imag[even] += im;
            }
        }
        width *= 2;
    }
    let magnitude = |bin: usize| real[bin].hypot(imag[bin]);
    let bins = size / 2;
    let max_frequency = (rate * 0.475).min(24_000.0);
    let usable = |bin: usize| {
        bin >= 2
            && bin < bins - 1
            && (20.0..max_frequency).contains(&(bin as f32 * rate / size as f32))
    };
    let strongest_magnitude = (2..bins - 1).map(magnitude).fold(0.0f32, f32::max);
    if strongest_magnitude <= 1e-8 {
        return PartialSet::default();
    }
    let local_floor = strongest_magnitude * 0.004;
    let band_floor = strongest_magnitude * 0.0015;
    let raw_floor = strongest_magnitude * 0.0008;
    let min_spacing = (12.0 * size as f32 / rate).round().max(1.0) as usize;
    let mut local_peaks: Vec<(usize, f32)> = (2..bins - 1)
        .filter(|&bin| {
            usable(bin)
                && magnitude(bin) >= local_floor
                && magnitude(bin) >= magnitude(bin - 1)
                && magnitude(bin) >= magnitude(bin + 1)
        })
        .map(|bin| (bin, magnitude(bin)))
        .collect();
    let mut selected_bins = Vec::with_capacity(MAX_PARTIALS);
    let too_close = |selected: &[usize], bin: usize| {
        selected
            .iter()
            .any(|&existing| existing.abs_diff(bin) < min_spacing)
    };
    let log_min = 20.0f64.ln();
    let log_max = (max_frequency as f64).ln();
    for band in 0..MAX_PARTIALS {
        let start = (((log_min + (log_max - log_min) * band as f64 / MAX_PARTIALS as f64).exp()
            * size as f64
            / rate as f64)
            .floor() as usize)
            .clamp(2, bins - 2);
        let end = (((log_min + (log_max - log_min) * (band + 1) as f64 / MAX_PARTIALS as f64).exp()
            * size as f64
            / rate as f64)
            .ceil() as usize)
            .clamp(start, bins - 2);
        let mut best_local = None;
        let mut best_any = None;
        for bin in start..=end {
            if !usable(bin) {
                continue;
            }
            let level = magnitude(bin);
            if best_any.is_none_or(|(_, best): (usize, f32)| level > best) {
                best_any = Some((bin, level));
            }
            if level >= magnitude(bin - 1)
                && level >= magnitude(bin + 1)
                && best_local.is_none_or(|(_, best): (usize, f32)| level > best)
            {
                best_local = Some((bin, level));
            }
        }
        if let Some((bin, level)) = best_local.or(best_any)
            && level >= band_floor
            && !too_close(&selected_bins, bin)
        {
            selected_bins.push(bin);
        }
    }
    local_peaks.sort_by(|a, b| b.1.total_cmp(&a.1));
    for (bin, _) in local_peaks {
        if selected_bins.len() >= MAX_PARTIALS {
            break;
        }
        if !too_close(&selected_bins, bin) {
            selected_bins.push(bin);
        }
    }
    if selected_bins.len() < MAX_PARTIALS {
        let mut raw_bins: Vec<_> = (2..bins - 1)
            .filter(|&bin| usable(bin) && magnitude(bin) >= raw_floor)
            .map(|bin| (bin, magnitude(bin)))
            .collect();
        raw_bins.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (bin, _) in raw_bins {
            if selected_bins.len() >= MAX_PARTIALS {
                break;
            }
            if !too_close(&selected_bins, bin) {
                selected_bins.push(bin);
            }
        }
    }
    let mut measured = Vec::new();
    for bin in selected_bins {
        let left = magnitude(bin - 1);
        let center = magnitude(bin);
        let right = magnitude(bin + 1);
        let denominator = left - 2.0 * center + right;
        let delta = if denominator.abs() > 1e-8 {
            (0.5 * (left - right) / denominator).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let frequency = (bin as f32 + delta) * rate / size as f32;
        if !(20.0..max_frequency).contains(&frequency) {
            continue;
        }
        let candidate = projection(&weighted, window_sum, rate, frequency);
        if candidate.amplitude > 1e-5 {
            measured.push(candidate);
        }
    }
    let Some(strongest) = measured
        .iter()
        .max_by(|a, b| a.amplitude.total_cmp(&b.amplitude))
        .copied()
    else {
        return PartialSet::default();
    };
    let mut result = PartialSet {
        fundamental: strongest.frequency,
        ..PartialSet::default()
    };
    measured.sort_by(|a, b| a.frequency.total_cmp(&b.frequency));
    for candidate in measured {
        result.partials[result.count] = Partial {
            frequency: candidate.frequency,
            amplitude: candidate.amplitude / strongest.amplitude,
            phase: candidate.phase,
            decay_rate: 0.0,
        };
        result.count += 1;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_a_tone_across_a_region() {
        let rate = 48_000.0;
        let mut stereo = vec![0.0; 24_000 * 2];
        for frame in 0..24_000 {
            let tone = 0.6 * (std::f32::consts::TAU * 440.0 * frame as f32 / rate).sin()
                + 0.2 * (std::f32::consts::TAU * 880.0 * frame as f32 / rate).sin();
            stereo[frame * 2] = tone;
            stereo[frame * 2 + 1] = tone;
        }
        let result = analyze_temporal_stereo(&stereo, rate, 2048..22_000, 8).unwrap();
        assert_eq!(result.mode, ExtractionMode::HarmonicProjection);
        assert_eq!(result.frames.len(), 8);
        assert!((result.global_fundamental - 440.0).abs() < 2.0);
        assert_eq!(result.frames[0].source_start, 2048);
        assert!(result.frames.iter().all(|frame| frame.partials.validate()));
        assert!(
            result.frames[0].partials.partials[..result.frames[0].partials.count]
                .iter()
                .any(|partial| (partial.frequency - 880.0).abs() < 15.0 && partial.amplitude > 0.1)
        );
    }

    #[test]
    fn transient_uses_peaks_and_silence_is_empty() {
        let mut stereo = vec![0.0; 8192 * 2];
        stereo[0] = 1.0;
        stereo[1] = 1.0;
        let result = analyze_temporal_stereo(&stereo, 48_000.0, 0..8192, 4).unwrap();
        assert_eq!(result.mode, ExtractionMode::SpectralPeaks);
        assert!(result.frames.iter().all(|frame| frame.partials.validate()));
        let silence = vec![0.0; 8192 * 2];
        let empty = analyze_temporal_stereo(&silence, 48_000.0, 0..8192, 4).unwrap();
        assert!(empty.frames.iter().all(|frame| frame.partials.count == 0));
        let mut noise = vec![0.0; 8192 * 2];
        let mut seed = 0x9e37_79b9_u32;
        for stereo_frame in noise.as_chunks_mut::<2>().0 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let value = (seed as f32 / u32::MAX as f32 - 0.5) * 0.4;
            stereo_frame.copy_from_slice(&[value, value]);
        }
        let broad = analyze_temporal_stereo(&noise, 48_000.0, 0..8192, 4).unwrap();
        assert_eq!(broad.mode, ExtractionMode::SpectralPeaks);
        assert!(broad.frames.iter().any(|frame| frame.partials.count > 0));
        assert!(broad.frames.iter().all(|frame| frame.partials.validate()));
    }

    #[test]
    fn persists_exact_source_frame_coordinates_across_region() {
        let rate = 48_000.0;
        let total = 12_000;
        let mut stereo = vec![0.0f32; total * 2];
        for frame in 0..total {
            let s = 0.5 * (std::f32::consts::TAU * 220.0 * frame as f32 / rate).sin();
            stereo[frame * 2] = s;
            stereo[frame * 2 + 1] = s;
        }
        let result = analyze_temporal_stereo(&stereo, rate, 0..total, 8).unwrap();
        assert_eq!(result.frames.len(), 8);
        assert_eq!(result.window_size, 2048);

        let starts: Vec<usize> = result.frames.iter().map(|f| f.source_start).collect();
        assert_eq!(starts, vec![0, 1421, 2843, 4265, 5686, 7108, 8530, 9952]);
        // Frame 7 (last frame) maps accurately to 9952..12000 instead of 7 * 1024 = 7168.
        assert_eq!(result.frame_source_start(7), Some(9952));
        assert_eq!(result.frame_source_range(7), Some(9952..12_000));
        assert_eq!(result.source_frame_at_position(0.0), Some(0));
        assert_eq!(result.source_frame_at_position(1.0), Some(9952));

        // Non-zero region offset preserves absolute PCM coordinates on every frame.
        let shifted = analyze_temporal_stereo(&stereo, rate, 1000..11_000, 8).unwrap();
        assert_eq!(shifted.frame_source_start(0), Some(1000));
        let last_idx = shifted.frames.len() - 1;
        assert_eq!(
            shifted.frame_source_range(last_idx),
            Some((11_000 - shifted.window_size)..11_000)
        );
        assert_eq!(
            shifted.source_frame_at_position(1.0),
            shifted.frame_source_start(last_idx)
        );
    }

    #[test]
    fn rejects_invalid_regions_and_samples() {
        let mut stereo = vec![0.0; 1024 * 2];
        let inverted = std::ops::Range {
            start: 500,
            end: 200,
        };
        assert!(analyze_temporal_stereo(&stereo, 48_000.0, inverted, 1).is_none());
        assert!(analyze_temporal_stereo(&stereo, 48_000.0, 0..2048, 1).is_none());
        stereo[8] = f32::NAN;
        assert!(analyze_temporal_stereo(&stereo, 48_000.0, 0..1024, 1).is_none());
    }
}
