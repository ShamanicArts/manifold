//! Stereo phase vocoder with prepared FFT storage and no process-time allocation.
//!
//! Mode 0 shifts spectral peaks to their new pitch. Mode 1 stretches time and then
//! resamples, which moves formants with the pitch like a tape would.
//!
//! Both work on whole peaks (Laroche and Dolson, 1999): the bins around a partial
//! turn together, so its waveform survives instead of washing out, and left and
//! right always turn by the same angle, so the stereo image does too.

use crate::stereo_fft::{StereoFft, StereoSpectrum};

pub const PARAM_COUNT: usize = 5;
/// Mode, semitones, time stretch, wet mix, FFT order.
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 0.0, 1.0, 0.0, 11.0];

pub fn set_value(params: &mut [f32; PARAM_COUNT], id: u32, value: f32) -> bool {
    if !value.is_finite() {
        return false;
    }
    let Some(slot) = params.get_mut(id as usize) else {
        return false;
    };
    *slot = match id {
        0 => value.round().clamp(0.0, 1.0),
        1 => value.clamp(-24.0, 24.0),
        2 => value.clamp(0.25, 4.0),
        3 => value.clamp(0.0, 1.0),
        4 => value.round().clamp(9.0, 12.0),
        _ => return false,
    };
    true
}

fn principal(phase: f32) -> f32 {
    phase - std::f32::consts::TAU * (phase / std::f32::consts::TAU + 0.5).floor()
}

/// Output ring length, in FFT frames.
const RING_FRAMES: usize = 8;
/// How far stretched audio may run ahead of the output before it is spliced back.
const MAX_LEAD_FRAMES: usize = 4;
/// Window overlap below this is treated as an edge instead of being amplified.
const WEIGHT_FLOOR: f32 = 0.25;

pub struct PhaseVocoder {
    target: [f32; PARAM_COUNT],
    current_pitch: f32,
    current_mix: f32,
    smoothing: f32,
    size: usize,
    hop: usize,
    fft: StereoFft,
    window: Vec<f32>,
    work: [Vec<f32>; 2],
    spectrum: StereoSpectrum,
    previous: StereoSpectrum,
    shifted: StereoSpectrum,
    power: Vec<f32>,
    peaks: Vec<usize>,
    /// Accumulated rotation of the partial each bin belongs to.
    rotation: Vec<f32>,

    input: [Vec<f32>; 2],
    input_write: usize,
    /// Overlap-added frames, and the summed window weight to divide them by.
    output: [Vec<f32>; 2],
    weight: Vec<f32>,
    read: usize,
    read_fraction: f32,
    /// Samples the output moved since the last frame, and input samples likewise.
    read_advance: usize,
    elapsed: usize,
    /// Start of the newest frame, relative to `read`.
    lead: usize,
    lead_fraction: f32,
    until_hop: usize,
    mode: usize,
    bypassed: bool,
    silent_frames: usize,
}

impl PhaseVocoder {
    pub fn new(sample_rate: f32, params: [f32; PARAM_COUNT]) -> Self {
        let mut target = DEFAULTS;
        for (id, value) in params.into_iter().enumerate() {
            set_value(&mut target, id as u32, value);
        }
        let size = 1usize << target[4] as usize;
        let hop = size / 4;
        let bins = size / 2 + 1;
        let ring = size * RING_FRAMES;
        let rate = if sample_rate.is_finite() && sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let stereo = |len: usize| [vec![0.0; len], vec![0.0; len]];
        Self {
            target,
            current_pitch: target[1],
            current_mix: target[3],
            smoothing: (1.0 - (-1.0 / (0.01 * rate)).exp()).clamp(0.0001, 1.0),
            size,
            hop,
            fft: StereoFft::new(size),
            window: (0..size)
                .map(|index| 0.5 - 0.5 * (std::f32::consts::TAU * index as f32 / size as f32).cos())
                .collect(),
            work: stereo(size),
            spectrum: StereoSpectrum::new(size),
            previous: StereoSpectrum::new(size),
            shifted: StereoSpectrum::new(size),
            power: vec![0.0; bins],
            peaks: Vec::with_capacity(bins),
            rotation: vec![0.0; bins],
            input: stereo(size * 2),
            input_write: 0,
            output: stereo(ring),
            weight: vec![0.0; ring],
            read: 0,
            read_fraction: 0.0,
            read_advance: 0,
            elapsed: 0,
            lead: 0,
            lead_fraction: 0.0,
            until_hop: hop,
            mode: target[0] as usize,
            bypassed: false,
            silent_frames: ring,
        }
    }

    fn clear_signal(&mut self) {
        for ring in self.input.iter_mut().chain(&mut self.output) {
            ring.fill(0.0);
        }
        self.weight.fill(0.0);
        self.previous.clear();
        self.rotation.fill(0.0);
        self.input_write = 0;
        self.read = 0;
        self.read_fraction = 0.0;
        self.read_advance = 0;
        self.elapsed = 0;
        self.lead = 0;
        self.lead_fraction = 0.0;
        self.until_hop = self.hop;
        self.silent_frames = self.size * RING_FRAMES;
    }

    /// Clear per-voice spectral history at note-on without rebuilding FFT storage.
    pub fn reset(&mut self) {
        self.clear_signal();
        self.mode = self.target[0] as usize;
        self.current_pitch = self.target[1];
        self.current_mix = self.target[3];
        self.bypassed = false;
    }

    pub fn target_parameter(&self, id: usize) -> f32 {
        self.target[id]
    }

    /// Transfer spectral rings and cursors in constant storage work; the retired
    /// plan owns the candidate's unused buffers until off-callback disposal.
    pub fn transfer_owned_history(&mut self, old: &mut Self) -> bool {
        if self.size != old.size {
            return false;
        }
        let targets = self.target;
        std::mem::swap(self, old);
        self.target = targets;
        true
    }

    pub fn latency_samples(&self) -> usize {
        self.size
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == 4 {
            // FFT storage and window must be rebuilt off the callback.
            return value.is_finite()
                && value.round().clamp(9.0, 12.0) as usize == self.size.trailing_zeros() as usize;
        }
        set_value(&mut self.target, id, value)
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [left, right] = input;
        let [out_left, out_right] = output;
        let frames = left
            .len()
            .min(right.len())
            .min(out_left.len())
            .min(out_right.len());
        if self.target[3] < 0.001 && self.current_mix < 0.001 {
            out_left[..frames].copy_from_slice(&left[..frames]);
            out_right[..frames].copy_from_slice(&right[..frames]);
            self.current_pitch = self.target[1];
            self.current_mix = self.target[3];
            self.bypassed = true;
            return;
        }
        let mode = self.target[0] as usize;
        if std::mem::take(&mut self.bypassed) || mode != self.mode {
            // What the rings hold belongs to another moment or another time base.
            self.clear_signal();
            self.mode = mode;
        }
        let in_peak = left[..frames]
            .iter()
            .chain(&right[..frames])
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        if in_peak <= 1e-7 && self.silent_frames >= self.size * RING_FRAMES {
            out_left[..frames].fill(0.0);
            out_right[..frames].fill(0.0);
            self.current_pitch = self.target[1];
            self.current_mix = self.target[3];
            return;
        }

        let input_mask = self.size * 2 - 1;
        let smooth_needed = (self.target[1] - self.current_pitch).abs() > 1e-4
            || (self.target[3] - self.current_mix).abs() > 1e-5;
        let mut pitch_ratio = 2.0_f32.powf(self.current_pitch * (1.0 / 12.0));
        let mut out_peak = 0.0f32;
        for frame in 0..frames {
            if smooth_needed {
                self.current_pitch += (self.target[1] - self.current_pitch) * self.smoothing;
                self.current_mix += (self.target[3] - self.current_mix) * self.smoothing;
                pitch_ratio = 2.0_f32.powf(self.current_pitch * (1.0 / 12.0));
            }
            let dry = [left[frame], right[frame]];
            for (ring, sample) in self.input.iter_mut().zip(dry) {
                ring[self.input_write] = if sample.is_finite() { sample } else { 0.0 };
            }
            self.input_write = (self.input_write + 1) & input_mask;

            let wet = if mode == 0 {
                self.read_whole()
            } else {
                self.read_resampled(pitch_ratio)
            };
            let mix = self.current_mix;
            out_left[frame] = dry[0] * (1.0 - mix) + wet[0] * mix;
            out_right[frame] = dry[1] * (1.0 - mix) + wet[1] * mix;
            out_peak = out_peak.max(wet[0].abs()).max(wet[1].abs());

            self.elapsed += 1;
            self.until_hop -= 1;
            if self.until_hop == 0 {
                let exact_ratio = 2.0_f32.powf(self.current_pitch / 12.0);
                self.process_hop(exact_ratio);
            }
        }
        if in_peak > 1e-7 || out_peak > 1e-7 {
            self.silent_frames = 0;
        } else {
            self.silent_frames = self
                .silent_frames
                .saturating_add(frames)
                .min(self.size * RING_FRAMES);
        }
    }

    #[inline(always)]
    fn read_whole(&mut self) -> [f32; 2] {
        let index = self.read;
        let gain = 1.0 / self.weight[index].max(WEIGHT_FLOOR);
        let wet = [self.output[0][index] * gain, self.output[1][index] * gain];
        self.advance(1);
        wet
    }

    #[inline(always)]
    fn read_resampled(&mut self, ratio: f32) -> [f32; 2] {
        let mask = self.weight.len() - 1;
        let t = self.read_fraction;
        let weights = [
            t * (-0.5 + t * (1.0 - 0.5 * t)),
            1.0 + t * t * (1.5 * t - 2.5),
            t * (0.5 + t * (2.0 - 1.5 * t)),
            t * t * (0.5 * t - 0.5),
        ];
        let mut wet = [0.0; 2];
        for (offset, weight) in weights.into_iter().enumerate() {
            let index = (self.read + mask + offset) & mask;
            let gain = weight / self.weight[index].max(WEIGHT_FLOOR);
            wet[0] += self.output[0][index] * gain;
            wet[1] += self.output[1][index] * gain;
        }
        let position = t + ratio;
        let whole = position as usize;
        self.read_fraction = position - whole as f32;
        self.advance(whole);
        wet
    }

    /// Step the output on, wiping what no later read can reach.
    #[inline(always)]
    fn advance(&mut self, samples: usize) {
        let mask = self.weight.len() - 1;
        for _ in 0..samples {
            // The resampler still looks one sample back.
            let spent = (self.read + mask) & mask;
            self.output[0][spent] = 0.0;
            self.output[1][spent] = 0.0;
            self.weight[spent] = 0.0;
            self.read = (self.read + 1) & mask;
        }
        self.read_advance += samples;
    }

    /// Place the next frame and return how far it lies from the previous one.
    fn place_frame(&mut self) -> f32 {
        let advance = std::mem::take(&mut self.read_advance);
        let stretch = if self.mode == 0 { 1.0 } else { self.target[2] };
        let wanted = self.lead as f32 + self.lead_fraction + advance as f32 * (stretch - 1.0);
        let before = self.lead as f32 - advance as f32;
        // Audio cannot be consumed faster than it arrives, so a lead below zero
        // means there is nothing left to compress.
        let wanted = wanted.max(0.0);
        self.lead = wanted as usize;
        self.lead_fraction = wanted - self.lead as f32;
        if self.lead > self.size * MAX_LEAD_FRAMES {
            self.splice_back();
        }
        self.lead as f32 - before
    }

    /// Stretched audio has run too far ahead: fade what is queued and start again
    /// at the output. The weight fades along, so the splice keeps its level.
    fn splice_back(&mut self) {
        let mask = self.weight.len() - 1;
        for offset in 0..self.size * (MAX_LEAD_FRAMES + 2) {
            let gain = (1.0 - offset as f32 / self.size as f32).max(0.0);
            let index = (self.read + offset) & mask;
            self.output[0][index] *= gain;
            self.output[1][index] *= gain;
            self.weight[index] *= gain;
        }
        self.lead = 0;
        self.lead_fraction = 0.0;
    }

    fn process_hop(&mut self, pitch_ratio: f32) {
        let elapsed = std::mem::take(&mut self.elapsed) as f32;
        let synthesis_hop = self.place_frame();
        let input_mask = self.size * 2 - 1;
        let start = self.input_write.wrapping_sub(self.size) & input_mask;
        for (work, ring) in self.work.iter_mut().zip(&self.input) {
            let (newer, older) = ring.split_at(start);
            let recent = older.iter().chain(newer);
            for ((slot, &sample), &window) in work.iter_mut().zip(recent).zip(&self.window) {
                *slot = sample * window;
            }
        }
        let [left, right] = &mut self.work;
        self.fft.forward(left, right, &mut self.spectrum);

        let (shift, spread) = if self.mode == 0 {
            (pitch_ratio, pitch_ratio - 1.0)
        } else {
            (1.0, synthesis_hop / elapsed - 1.0)
        };
        self.find_peaks();
        self.move_peaks(elapsed, shift, spread);
        std::mem::swap(&mut self.previous, &mut self.spectrum);

        let [left, right] = &mut self.work;
        self.fft.inverse(&self.shifted, left, right);
        let mask = self.weight.len() - 1;
        for index in 0..self.size {
            let position = (self.read + self.lead + index) & mask;
            let window = self.window[index];
            self.output[0][position] += left[index] * window;
            self.output[1][position] += right[index] * window;
            self.weight[position] += window * window;
        }
        // Resampling upwards thins the synthesis frames out; step the analysis
        // hop down with `pitch_ratio` so overlap stays at or above 75% (N / 4).
        self.until_hop = if self.mode == 1 && pitch_ratio > 1.0 {
            ((self.hop as f32) / pitch_ratio)
                .floor()
                .clamp((self.hop / 4).max(1) as f32, self.hop as f32) as usize
        } else {
            self.hop
        };
    }

    /// Local maxima of the combined stereo power, two bins clear on either side.
    fn find_peaks(&mut self) {
        let bins = self.power.len();
        let ([l_re, r_re], [l_im, r_im]) = (&self.spectrum.re, &self.spectrum.im);
        for k in 0..bins {
            self.power[k] =
                l_re[k] * l_re[k] + l_im[k] * l_im[k] + r_re[k] * r_re[k] + r_im[k] * r_im[k];
        }
        self.peaks.clear();
        let power = &self.power;
        for k in 0..bins {
            let here = power[k];
            if here > 1e-12
                && power[k.saturating_sub(2)..k].iter().all(|&p| p < here)
                && power[k + 1..(k + 3).min(bins)].iter().all(|&p| p <= here)
            {
                self.peaks.push(k);
            }
        }
    }

    /// Turn and move the region around every peak. `shift` scales its frequency,
    /// `spread` is the extra phase it gathers per radian of its own.
    fn move_peaks(&mut self, elapsed: f32, shift: f32, spread: f32) {
        let bins = self.power.len();
        let bin_phase = std::f32::consts::TAU / self.size as f32;
        self.shifted.clear();
        let mut start = 0;
        for index in 0..self.peaks.len() {
            let peak = self.peaks[index];
            let end = self
                .peaks
                .get(index + 1)
                .map_or(bins, |&next| (peak + next).div_ceil(2));

            // Phase the partial gained since the last frame, both channels weighed
            // by their power, unwrapped around the bin's own frequency.
            let (mut real, mut imag) = (0.0, 0.0);
            for channel in 0..2 {
                let (a, b) = (
                    self.spectrum.re[channel][peak],
                    self.spectrum.im[channel][peak],
                );
                let (c, d) = (
                    self.previous.re[channel][peak],
                    self.previous.im[channel][peak],
                );
                real += a * c + b * d;
                imag += b * c - a * d;
            }
            let expected = peak as f32 * bin_phase * elapsed;
            let gained = expected + principal(imag.atan2(real) - expected);
            let rotation = principal(self.rotation[peak] + gained * spread);
            self.rotation[start..end].fill(rotation);

            // Whole bins move by copying. The rest of the shift is a phase that has
            // to agree with the neighbouring frames at the middle of this one.
            let offset = peak as f32 * (shift - 1.0)
                + (gained - expected) / (elapsed * bin_phase) * (shift - 1.0);
            let whole = offset.round();
            let centre = (offset - whole) * std::f32::consts::PI;
            // Away from the middle they drift apart a little; make up for the loss.
            let gain = 1.0 + 0.39 * (offset - whole).powi(2);
            let (sin, cos) = (rotation + centre).sin_cos();
            let (sin, cos) = (sin * gain, cos * gain);
            let whole = whole as isize;
            let first = (start as isize).max(-whole) as usize;
            let last = (end as isize).min(bins as isize - whole).max(0) as usize;
            start = end;
            if last <= first {
                continue;
            }
            let target = (first as isize + whole) as usize;
            for channel in 0..2 {
                let re = &self.spectrum.re[channel][first..last];
                let im = &self.spectrum.im[channel][first..last];
                let count = re.len();
                let out_re = &mut self.shifted.re[channel][target..target + count];
                let out_im = &mut self.shifted.im[channel][target..target + count];
                for k in 0..count {
                    out_re[k] += re[k] * cos - im[k] * sin;
                    out_im[k] += re[k] * sin + im[k] * cos;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dry_bypass_is_exact_and_order_is_prepare_only() {
        let mut vocoder = PhaseVocoder::new(48_000.0, DEFAULTS);
        let input = [0.1, -0.2, 0.3, 0.0];
        let mut left = [0.0; 4];
        let mut right = [0.0; 4];
        vocoder.process_planar([&input, &input], [&mut left, &mut right]);
        assert_eq!(left, input);
        assert_eq!(right, input);
        assert_eq!(vocoder.latency_samples(), 2048);
        assert!(!vocoder.set_parameter(4, 12.0));
    }

    #[test]
    fn both_modes_make_finite_wet_audio_without_stereo_cursor_split() {
        for mode in [0.0, 1.0] {
            let mut params = DEFAULTS;
            params[0] = mode;
            params[1] = 7.0;
            params[3] = 1.0;
            let mut vocoder = PhaseVocoder::new(48_000.0, params);
            let count = 8192;
            let source: Vec<_> = (0..count)
                .map(|frame| (std::f32::consts::TAU * 220.0 * frame as f32 / 48_000.0).sin() * 0.3)
                .collect();
            let mut left = vec![0.0; count];
            let mut right = vec![0.0; count];
            vocoder.process_planar([&source, &source], [&mut left, &mut right]);
            assert!(left.iter().all(|value| value.is_finite()));
            assert!(left.iter().zip(&right).all(|(a, b)| (a - b).abs() < 1e-6));
            assert!(left.iter().skip(2048).any(|value| value.abs() > 0.01));
            let tail = &left[4096..8192];
            let (best_lag, _) = (110..=240)
                .map(|lag| {
                    (
                        lag,
                        tail.iter()
                            .zip(&tail[lag..])
                            .map(|(a, b)| a * b)
                            .sum::<f32>(),
                    )
                })
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            let pitch = 48_000.0 / best_lag as f32;
            assert!((pitch - 329.6).abs() < 15.0, "mode {mode}, pitch {pitch}");
        }
    }

    #[test]
    fn mode0_impulse_arrives_at_exact_reported_latency_without_ghost_leak() {
        let mut params = DEFAULTS;
        params[0] = 0.0; // pitch mode
        params[1] = 0.0; // 0 semitones (unity)
        params[3] = 1.0; // 100% wet
        params[4] = 9.0; // N = 512
        let mut vocoder = PhaseVocoder::new(48_000.0, params);
        let lat = vocoder.latency_samples();
        assert_eq!(lat, 512);
        let total = lat * 4;
        let mut input = vec![0.0f32; total];
        input[0] = 1.0;
        let mut left = vec![0.0f32; total];
        let mut right = vec![0.0f32; total];
        vocoder.process_planar([&input, &input], [&mut left, &mut right]);
        let (peak_idx, peak_val) = left
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap();
        let ghost_energy: f32 = left[lat * 2..].iter().map(|v| v * v).sum();
        eprintln!(
            "phase_vocoder N={lat}: peak_idx={peak_idx} val={peak_val:.4} ghost_energy_2n={ghost_energy:.6}"
        );
        assert!(
            peak_idx.abs_diff(lat) <= 1,
            "impulse peak must arrive at reported latency {lat} (±1), got {peak_idx} (val={peak_val})"
        );
        assert!(
            ghost_energy < 1e-6,
            "unexpected 2*N wrap-around ghost energy: {ghost_energy}"
        );
    }

    fn render(params: [f32; PARAM_COUNT], source: [&[f32]; 2]) -> [Vec<f32>; 2] {
        let mut node = PhaseVocoder::new(48_000.0, params);
        let mut out = [vec![0.0; source[0].len()], vec![0.0; source[0].len()]];
        let [left, right] = &mut out;
        for start in (0..source[0].len()).step_by(128) {
            let span = start..(start + 128).min(source[0].len());
            node.process_planar(
                source.map(|channel| &channel[span.clone()]),
                [&mut left[span.clone()], &mut right[span.clone()]],
            );
        }
        out
    }

    /// Power of `hz` against everything else, in dB.
    fn purity(signal: &[f32], hz: f32) -> f32 {
        let (mut re, mut im, mut total) = (0.0f64, 0.0f64, 0.0f64);
        let (mut coherent, mut squared) = (0.0f64, 0.0f64);
        for (n, &x) in signal.iter().enumerate() {
            let place = std::f64::consts::TAU * n as f64 / signal.len() as f64;
            let window =
                0.36 - 0.49 * place.cos() + 0.14 * (2.0 * place).cos() - 0.01 * (3.0 * place).cos();
            let (s, c) = (std::f64::consts::TAU * f64::from(hz) * n as f64 / 48_000.0).sin_cos();
            re += f64::from(x) * window * c;
            im += f64::from(x) * window * s;
            total += (f64::from(x) * window).powi(2);
            coherent += window;
            squared += window * window;
        }
        let tone = 2.0 * (re * re + im * im) / (coherent * coherent) * squared;
        (10.0 * (tone / (total - tone).max(total * 1e-9)).log10()) as f32
    }

    #[test]
    fn shifted_tones_keep_their_level_their_purity_and_their_place() {
        let count = 48_000;
        let tone = |gain: f32| -> Vec<f32> {
            (0..count)
                .map(|n| gain * (std::f32::consts::TAU * 440.0 * n as f32 / 48_000.0).sin())
                .collect()
        };
        let (left, right) = (tone(0.4), tone(-0.1));
        for mode in [0.0, 1.0] {
            for semitones in [-12.0f32, -5.0, 7.0, 12.0, 19.0] {
                let out = render([mode, semitones, 1.0, 1.0, 11.0], [&left, &right]);
                let steady = &out[0][16_000..];
                let rms = (steady.iter().map(|v| v * v).sum::<f32>() / steady.len() as f32).sqrt();
                let level = 20.0 * (rms / (0.4 * 0.5f32.sqrt())).log10();
                let clean = purity(steady, 440.0 * 2.0f32.powf(semitones / 12.0));
                let label = format!("mode {mode}, {semitones} st: {level} dB, {clean} dB clean");
                assert!(level.abs() < 0.3 && clean > 35.0, "{label}");
                for n in 16_000..count {
                    assert!((out[0][n] * -0.25 - out[1][n]).abs() < 1e-3, "{label}");
                }
            }
        }
    }

    #[test]
    fn stretching_for_seconds_stays_at_level() {
        let source: Vec<f32> = (0..96_000)
            .map(|n| 0.4 * (std::f32::consts::TAU * 440.0 * n as f32 / 48_000.0).sin())
            .collect();
        for stretch in [0.5, 1.5, 4.0] {
            let out = render([1.0, 0.0, stretch, 1.0, 11.0], [&source, &source]);
            for block in out[0][8_192..].as_chunks::<4_800>().0 {
                let rms = (block.iter().map(|v| v * v).sum::<f32>() / 4_800.0).sqrt();
                assert!((rms / 0.283 - 1.0).abs() < 0.25, "stretch {stretch}: {rms}");
            }
        }
    }
}
