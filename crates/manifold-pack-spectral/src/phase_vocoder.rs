//! Stereo phase vocoder with prepared FFT storage and no process-time allocation.
//!
//! Mode 0 shifts spectral peaks to their new pitch. Mode 1 stretches time and then
//! resamples, which moves formants with the pitch like a tape would.
//!
//! Both work on whole peaks (Laroche and Dolson, 1999): the bins around a partial
//! turn together, so its waveform survives instead of washing out, and left and
//! right always turn by the same angle, so the stereo image does too.

use crate::stereo_fft::{StereoFft, StereoSpectrum};
use manifold_node::simd::Simd4;

pub const PARAM_COUNT: usize = 6;
/// Mode, semitones, time stretch, wet mix, FFT order, formant preserve.
pub const DEFAULTS: [f32; PARAM_COUNT] = [0.0, 0.0, 1.0, 0.0, 11.0, 0.0];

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
        5 => value.clamp(0.0, 1.0),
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
    sample_rate: f32,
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
    prev_power: Vec<f32>,
    flux_avg: f32,
    /// Number of hops after startup or transient reset where isolated ±1 peak locking runs.
    onset_lock_hops: usize,
    /// Accumulated rotation of each bin.
    rotation: Vec<f32>,
    /// Preallocated scratch buffers for zero-alloc True-Envelope formant preservation.
    log_mag: Vec<f32>,
    env: Vec<f32>,
    env_smooth: Vec<f32>,
    env_primed: bool,
    env_tmp: Vec<f32>,
    prefix: Vec<f32>,

    input: [Vec<f32>; 2],
    input_write: usize,
    /// Overlap-added frames, and the summed window weight to divide them by.
    output: [Vec<f32>; 2],
    weight: Vec<f32>,
    read: usize,
    read_fraction: f32,
    prev_read_frac: f32,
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
        // 87.5% overlap (hop = N / 8) halves phase-unwrapping ambiguity and preserves
        // polyphonic chord harmonics cleanly across both bin-mapping and stretch modes.
        let hop = (size / 8).max(1);
        let bins = size / 2 + 1;
        let ring = size * RING_FRAMES;
        let rate = if sample_rate.is_finite() && sample_rate > 1.0 {
            sample_rate
        } else {
            44_100.0
        };
        let stereo = |len: usize| [vec![0.0; len], vec![0.0; len]];
        Self {
            sample_rate: rate,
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
            prev_power: vec![0.0; bins],
            flux_avg: 0.0,
            onset_lock_hops: 24,
            rotation: vec![0.0; bins],
            log_mag: vec![0.0; bins],
            env: vec![0.0; bins],
            env_smooth: vec![0.0; bins],
            env_primed: false,
            env_tmp: vec![0.0; bins],
            prefix: vec![0.0; bins + 1],
            input: stereo(size * 2),
            input_write: 0,
            output: stereo(ring),
            weight: vec![0.0; ring],
            read: 0,
            read_fraction: 0.0,
            prev_read_frac: 0.0,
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
        self.prev_power.fill(0.0);
        self.flux_avg = 0.0;
        self.onset_lock_hops = 24;
        self.rotation.fill(0.0);
        self.env_smooth.fill(0.0);
        self.env_primed = false;
        self.input_write = 0;
        self.read = 0;
        self.read_fraction = 0.0;
        self.prev_read_frac = 0.0;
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
            let dry_in = [left[frame], right[frame]];
            // Read the latency-matched dry sample (`self.size` frames ago) from the
            // preallocated input ring before writing the incoming frame.
            let dry_pos = self.input_write.wrapping_sub(self.size) & input_mask;
            let delayed_dry = [self.input[0][dry_pos], self.input[1][dry_pos]];
            for (ring, sample) in self.input.iter_mut().zip(dry_in) {
                ring[self.input_write] = if sample.is_finite() { sample } else { 0.0 };
            }
            self.input_write = (self.input_write + 1) & input_mask;

            let wet = if mode == 0 {
                self.read_whole()
            } else {
                self.read_resampled(pitch_ratio)
            };
            let mix = self.current_mix;
            out_left[frame] = delayed_dry[0] * (1.0 - mix) + wet[0] * mix;
            out_right[frame] = delayed_dry[1] * (1.0 - mix) + wet[1] * mix;
            out_peak = out_peak
                .max(wet[0].abs())
                .max(wet[1].abs())
                .max(delayed_dry[0].abs())
                .max(delayed_dry[1].abs());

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

    /// Place the next frame and return `(exact_synthesis_hop, integer_extra_slot, sub_sample_frac)`.
    fn place_frame(&mut self) -> (f32, usize, f32) {
        let advance = std::mem::take(&mut self.read_advance);
        if self.mode == 0 {
            self.lead = 0;
            self.lead_fraction = 0.0;
            self.prev_read_frac = 0.0;
            return (advance as f32, 0, 0.0);
        }
        let exact_advance = advance as f32 + (self.read_fraction - self.prev_read_frac);
        self.prev_read_frac = self.read_fraction;
        let stretch = self.target[2];
        let cur_lead = self.lead as f32 + self.lead_fraction;
        let wanted = (cur_lead + exact_advance * (stretch - 1.0)).max(0.0);
        let before = cur_lead - exact_advance;
        self.lead = wanted as usize;
        self.lead_fraction = wanted - self.lead as f32;
        if self.lead > self.size * MAX_LEAD_FRAMES {
            self.splice_back();
        }
        let synthesis_hop = (self.lead as f32 + self.lead_fraction) - before;
        let total_frac = self.read_fraction + self.lead_fraction;
        let extra = total_frac.floor() as usize;
        let sub_frac = total_frac - extra as f32;
        (synthesis_hop, extra, sub_frac)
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
        let (synthesis_hop, extra_slot, sub_frac) = self.place_frame();
        let input_mask = self.size * 2 - 1;
        let start = self.input_write.wrapping_sub(self.size) & input_mask;
        let first_len = (self.size * 2 - start).min(self.size);
        for (work, ring) in self.work.iter_mut().zip(&self.input) {
            Self::mul_window_simd(
                &ring[start..start + first_len],
                &self.window[..first_len],
                &mut work[..first_len],
            );
            if first_len < self.size {
                let rem = self.size - first_len;
                Self::mul_window_simd(
                    &ring[..rem],
                    &self.window[first_len..],
                    &mut work[first_len..],
                );
            }
        }
        let [left, right] = &mut self.work;
        self.fft.forward(left, right, &mut self.spectrum);

        let (shift, spread) = if self.mode == 0 {
            (pitch_ratio, pitch_ratio - 1.0)
        } else {
            (1.0, synthesis_hop / elapsed.max(1.0) - 1.0)
        };
        self.analyze_flux();
        self.shift_spectrum(elapsed.max(1.0), shift, spread, sub_frac, pitch_ratio);
        std::mem::swap(&mut self.previous, &mut self.spectrum);

        let [left, right] = &mut self.work;
        self.fft.inverse(&self.shifted, left, right);
        let mask = self.weight.len() - 1;
        let pos0 = (self.read + self.lead + extra_slot) & mask;
        let ola_first = (self.weight.len() - pos0).min(self.size);
        let [out_l, out_r] = &mut self.output;
        Self::ola_segment_simd(
            &left[..ola_first],
            &right[..ola_first],
            &self.window[..ola_first],
            &mut out_l[pos0..pos0 + ola_first],
            &mut out_r[pos0..pos0 + ola_first],
            &mut self.weight[pos0..pos0 + ola_first],
        );
        if ola_first < self.size {
            let rem = self.size - ola_first;
            Self::ola_segment_simd(
                &left[ola_first..],
                &right[ola_first..],
                &self.window[ola_first..],
                &mut out_l[..rem],
                &mut out_r[..rem],
                &mut self.weight[..rem],
            );
        }
        // Resampling upwards thins the synthesis frames out; step the analysis
        // hop down with `pitch_ratio` so overlap stays at or above 87.5% (N / 8).
        self.until_hop = if self.mode == 1 && pitch_ratio > 1.0 {
            ((self.hop as f32) / pitch_ratio)
                .floor()
                .clamp((self.hop / 4).max(1) as f32, self.hop as f32) as usize
        } else {
            self.hop
        };
    }

    #[inline]
    fn mul_window_simd(src: &[f32], win: &[f32], dst: &mut [f32]) {
        let (s_chunks, s_rem) = src.as_chunks::<4>();
        let (w_chunks, w_rem) = win.as_chunks::<4>();
        let (d_chunks, d_rem) = dst.as_chunks_mut::<4>();
        for ((s, w), d) in s_chunks
            .iter()
            .zip(w_chunks.iter())
            .zip(d_chunks.iter_mut())
        {
            (Simd4::load(s) * Simd4::load(w)).store(d);
        }
        for ((&s, &w), d) in s_rem.iter().zip(w_rem.iter()).zip(d_rem.iter_mut()) {
            *d = s * w;
        }
    }

    #[inline]
    fn ola_segment_simd(
        left: &[f32],
        right: &[f32],
        win: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
        weight: &mut [f32],
    ) {
        let n4 = win.len() & !3;
        let mut i = 0;
        while i < n4 {
            let w = Simd4::load_slice(&win[i..]);
            let vl = Simd4::load_slice(&left[i..]);
            let vr = Simd4::load_slice(&right[i..]);
            w.mul_add(vl, Simd4::load_slice(&out_l[i..]))
                .store_slice(&mut out_l[i..]);
            w.mul_add(vr, Simd4::load_slice(&out_r[i..]))
                .store_slice(&mut out_r[i..]);
            w.mul_add(w, Simd4::load_slice(&weight[i..]))
                .store_slice(&mut weight[i..]);
            i += 4;
        }
        for i in n4..win.len() {
            let w = win[i];
            out_l[i] += left[i] * w;
            out_r[i] += right[i] * w;
            weight[i] += w * w;
        }
    }

    /// Half-wave-rectified spectral-flux transient detector (Duxbury et al., 2002)
    /// that resets accumulated phase rotation on sharp percussive/chord onsets so
    /// vertical phase coherence survives without pre-echo smearing.
    fn analyze_flux(&mut self) {
        let bins = self.power.len();
        let ([l_re, r_re], [l_im, r_im]) = (&self.spectrum.re, &self.spectrum.im);
        let n4 = bins & !3;
        let mut k = 0;
        let mut total_v = Simd4::zero();
        let mut flux_v = Simd4::zero();
        let zero = Simd4::zero();
        while k < n4 {
            let lr = Simd4::load_slice(&l_re[k..]);
            let li = Simd4::load_slice(&l_im[k..]);
            let rr = Simd4::load_slice(&r_re[k..]);
            let ri = Simd4::load_slice(&r_im[k..]);
            let p = lr.mul_add(lr, li.mul_add(li, rr.mul_add(rr, ri * ri)));
            let prev = Simd4::load_slice(&self.prev_power[k..]);
            let diff = (p.sqrt() - prev.sqrt()).max(zero);
            p.store_slice(&mut self.power[k..]);
            p.store_slice(&mut self.prev_power[k..]);
            total_v = total_v + p;
            flux_v = flux_v + diff;
            k += 4;
        }
        let mut total_energy = total_v.hsum();
        let mut flux = flux_v.hsum();
        for k in n4..bins {
            let p = l_re[k] * l_re[k] + l_im[k] * l_im[k] + r_re[k] * r_re[k] + r_im[k] * r_im[k];
            let prev = self.prev_power[k];
            let diff = p.sqrt() - prev.sqrt();
            if diff > 0.0 {
                flux += diff;
            }
            total_energy += p;
            self.power[k] = p;
            self.prev_power[k] = p;
        }
        if total_energy > 1e-8 && self.flux_avg > 1e-6 && flux > self.flux_avg * 3.2 {
            self.rotation.fill(0.0);
            self.onset_lock_hops = 6;
        }
        self.flux_avg = self.flux_avg * 0.85 + flux * 0.15;
    }

    /// O(BINS) symmetric box filter using preallocated prefix sums (zero heap alloc).
    fn box_smooth(src: &[f32], dst: &mut [f32], prefix: &mut [f32], radius: usize) {
        let n = src.len();
        prefix[0] = 0.0;
        for i in 0..n {
            prefix[i + 1] = prefix[i] + src[i];
        }
        for (i, slot) in dst.iter_mut().enumerate().take(n) {
            let lo = i.saturating_sub(radius);
            let hi = (i + radius + 1).min(n);
            *slot = (prefix[hi] - prefix[lo]) / (hi - lo) as f32;
        }
    }

    /// Zero-alloc iterative True-Envelope vocal-tract estimator (Röbel & Rodet, ICMC 2005)
    /// using 2-pass triangular smoothing + temporal EMA across hops to prevent harmonic
    /// scalloping and frame-to-frame bubbling on gliding high-F0 vocals.
    fn compute_true_envelope(&mut self) {
        let bins = self.power.len();
        let peak_p = self.power.iter().copied().fold(0.0f32, f32::max);
        let floor_p = (peak_p * 1e-6).max(1e-16);
        for k in 0..bins {
            let lm = 0.5 * (self.power[k].max(floor_p)).ln();
            self.log_mag[k] = lm;
            self.env[k] = lm;
        }
        // ~250 Hz half-width bridges harmonic valleys cleanly even up to F0 = 350-400 Hz
        // so moving partials never scallop between odd/even harmonics while preserving
        // broad vocal-tract formants (F1/F2/F3).
        let radius = ((250.0 * self.size as f32 / self.sample_rate).round() as usize)
            .clamp(3, (bins / 10).max(3));
        for _ in 0..3 {
            Self::box_smooth(&self.env, &mut self.env_tmp, &mut self.prefix, radius);
            Self::box_smooth(&self.env_tmp, &mut self.env, &mut self.prefix, radius);
            for k in 0..bins {
                if self.log_mag[k] > self.env[k] {
                    self.env[k] = self.log_mag[k];
                }
            }
        }
        Self::box_smooth(&self.env, &mut self.env_tmp, &mut self.prefix, radius);
        Self::box_smooth(&self.env_tmp, &mut self.env, &mut self.prefix, radius);

        // Temporal smoothing across hops (~20 ms time constant) eliminates watery
        // frame-to-frame gain flutter without smearing syllable transitions.
        if !self.env_primed || peak_p <= 1e-10 {
            self.env_smooth.copy_from_slice(&self.env);
            self.env_primed = peak_p > 1e-10;
        } else {
            let alpha = 0.28f32;
            let keep = 1.0 - alpha;
            let av = Simd4::splat(alpha);
            let kv = Simd4::splat(keep);
            let (sm_chunks, sm_rem) = self.env_smooth[..bins].as_chunks_mut::<4>();
            let (ev_chunks, ev_rem) = self.env[..bins].as_chunks::<4>();
            for (sm, ev) in sm_chunks.iter_mut().zip(ev_chunks.iter()) {
                av.mul_add(Simd4::load(ev), Simd4::load(sm) * kv).store(sm);
            }
            for (sm, &ev) in sm_rem.iter_mut().zip(ev_rem.iter()) {
                *sm = *sm * keep + ev * alpha;
            }
        }
    }

    #[inline(always)]
    fn sample_envelope(env: &[f32], pos: f32) -> f32 {
        let last = (env.len() - 1) as f32;
        let clamped = pos.clamp(0.0, last);
        let i0 = clamped.floor() as usize;
        let i1 = (i0 + 1).min(env.len() - 1);
        let frac = clamped - i0 as f32;
        env[i0] + (env[i1] - env[i0]) * frac
    }

    /// Apply temporally-smoothed True-Envelope formant restoration to `self.shifted`.
    fn apply_formant_preserve(&mut self, pitch_ratio: f32) {
        let fp = self.target[5];
        if fp <= 1e-4 || (pitch_ratio - 1.0).abs() <= 1e-4 {
            return;
        }
        self.compute_true_envelope();
        let bins = self.power.len();
        let bin_hz = self.sample_rate / self.size as f32;
        // Vocal formants live below ~5.5 kHz; taper correction smoothly above 6 kHz
        // so high-frequency air/sibilance isn't artificially pumped.
        let taper_start = 6_000.0f32;
        let taper_span = 4_000.0f32;
        if self.mode == 0 {
            let inv_ratio = 1.0 / pitch_ratio;
            for k in 1..bins.saturating_sub(1) {
                let freq = k as f32 * bin_hz;
                let band_w = if freq <= taper_start {
                    1.0
                } else {
                    (1.0 - (freq - taper_start) / taper_span).clamp(0.0, 1.0)
                };
                let src_env = Self::sample_envelope(&self.env_smooth, k as f32 * inv_ratio);
                let gain = ((self.env_smooth[k] - src_env) * fp * band_w)
                    .exp()
                    .clamp(0.28, 3.2);
                for channel in 0..2 {
                    self.shifted.re[channel][k] *= gain;
                    self.shifted.im[channel][k] *= gain;
                }
            }
        } else {
            let nyq = (bins - 1) as f32;
            for k in 1..bins.saturating_sub(1) {
                let dst = k as f32 * pitch_ratio;
                let gain = if dst >= nyq {
                    0.0
                } else {
                    let freq = dst * bin_hz;
                    let band_w = if freq <= taper_start {
                        1.0
                    } else {
                        (1.0 - (freq - taper_start) / taper_span).clamp(0.0, 1.0)
                    };
                    let dst_env = Self::sample_envelope(&self.env_smooth, dst);
                    ((dst_env - self.env_smooth[k]) * fp * band_w)
                        .exp()
                        .clamp(0.28, 3.2)
                };
                for channel in 0..2 {
                    self.shifted.re[channel][k] *= gain;
                    self.shifted.im[channel][k] *= gain;
                }
            }
        }
    }

    /// Stereo-locked instantaneous-frequency phase propagation with:
    /// - Transient/startup-gated monotonic-slope ±1 peak locking (self-heals attacks
    ///   while letting sustained polyphonic chords run pure per-bin phase propagation).
    /// - Exact sub-sample frame alignment (`exp(-j * k * bin_phase * sub_frac)`) in Mode 1.
    /// - 5-tap Hann-centered Dirichlet fractional-bin interpolation in Mode 0.
    /// - Optional True-Envelope vocal formant preservation (`formantPreserve`).
    fn shift_spectrum(
        &mut self,
        elapsed: f32,
        shift: f32,
        spread: f32,
        sub_frac: f32,
        pitch_ratio: f32,
    ) {
        let bins = self.power.len();
        let bin_phase = std::f32::consts::TAU / self.size as f32;
        let inv_elapsed_bp = 1.0 / (elapsed * bin_phase);
        self.shifted.clear();

        // Step 1: advance per-bin phase rotation from combined stereo cross-spectrum.
        // Skip bins with silent previous frame so startup/note-on zeroes never inject
        // permanent inter-bin phase skew.
        for k in 1..bins.saturating_sub(1) {
            if self.power[k] <= 1e-14 {
                continue;
            }
            let prev_p = self.previous.re[0][k] * self.previous.re[0][k]
                + self.previous.im[0][k] * self.previous.im[0][k]
                + self.previous.re[1][k] * self.previous.re[1][k]
                + self.previous.im[1][k] * self.previous.im[1][k];
            if prev_p > 1e-14 {
                let (mut real, mut imag) = (0.0f32, 0.0f32);
                for channel in 0..2 {
                    let a = self.spectrum.re[channel][k];
                    let b = self.spectrum.im[channel][k];
                    let c = self.previous.re[channel][k];
                    let d = self.previous.im[channel][k];
                    real += a * c + b * d;
                    imag += b * c - a * d;
                }
                let expected = k as f32 * bin_phase * elapsed;
                let gained = expected + principal(imag.atan2(real) - expected);
                self.rotation[k] = principal(self.rotation[k] + gained * spread);
            }
        }

        // Step 2: lock monotonic ±1 side-lobe bins with a tight isolation threshold during
        // steady sustain (`pk > 200x` the ±2 bin, i.e. >23 dB clear valley so closely spaced
        // polyphonic chord partials stay pure per-bin for ~28-29 dB HNR) and a broader
        // `4x` threshold during startup/transient hops (`onset_lock_hops > 0`).
        let valley_ratio = if self.onset_lock_hops > 0 {
            self.onset_lock_hops -= 1;
            4.0
        } else {
            200.0
        };
        for k in 2..bins.saturating_sub(2) {
            let pk = self.power[k];
            if pk <= 1e-12 || pk <= self.power[k - 1] || pk < self.power[k + 1] {
                continue;
            }
            let r = self.rotation[k];
            if self.power[k - 1] > self.power[k - 2] && pk > valley_ratio * self.power[k - 2] {
                self.rotation[k - 1] = r;
            }
            if self.power[k + 1] > self.power[k + 2] && pk > valley_ratio * self.power[k + 2] {
                self.rotation[k + 1] = r;
            }
        }

        // Mode 1 (stretch + resample) or unity Mode 0 (0 semitones): stereo-locked
        // phase propagation + exact sub-sample linear-phase alignment.
        if (shift - 1.0).abs() < 1e-6 {
            for channel in 0..2 {
                self.shifted.re[channel][0] = self.spectrum.re[channel][0];
                self.shifted.im[channel][0] = self.spectrum.im[channel][0];
                self.shifted.re[channel][bins - 1] = self.spectrum.re[channel][bins - 1];
                self.shifted.im[channel][bins - 1] = self.spectrum.im[channel][bins - 1];
            }
            let end = bins.saturating_sub(1);
            let mut k = 1;
            while k + 4 <= end {
                let mut cos_a = [0.0f32; 4];
                let mut sin_a = [0.0f32; 4];
                for j in 0..4 {
                    let kk = k + j;
                    let (s, c) = (self.rotation[kk] - (kk as f32) * bin_phase * sub_frac).sin_cos();
                    sin_a[j] = s;
                    cos_a[j] = c;
                }
                let cv = Simd4::load(&cos_a);
                let sv = Simd4::load(&sin_a);
                for channel in 0..2 {
                    let re = Simd4::load_slice(&self.spectrum.re[channel][k..]);
                    let im = Simd4::load_slice(&self.spectrum.im[channel][k..]);
                    (re * cv - im * sv).store_slice(&mut self.shifted.re[channel][k..]);
                    (re * sv + im * cv).store_slice(&mut self.shifted.im[channel][k..]);
                }
                k += 4;
            }
            while k < end {
                let align_phase = self.rotation[k] - (k as f32) * bin_phase * sub_frac;
                let (sin, cos) = align_phase.sin_cos();
                for channel in 0..2 {
                    let re = self.spectrum.re[channel][k];
                    let im = self.spectrum.im[channel][k];
                    self.shifted.re[channel][k] = re * cos - im * sin;
                    self.shifted.im[channel][k] = re * sin + im * cos;
                }
                k += 1;
            }
            self.apply_formant_preserve(pitch_ratio);
            return;
        }

        // Mode 0 (frequency-domain pitch shift): true instantaneous bin frequency mapped
        // through a 5-tap Hann-centered Dirichlet fractional-bin kernel.
        let pi = std::f32::consts::PI;
        for k in 1..bins.saturating_sub(1) {
            if self.power[k] <= 1e-14 {
                continue;
            }
            // Anchor instantaneous frequency to the owning peak when on a monotonic side-lobe
            // so all bins of a partial translate by the exact same fractional offset.
            let anchor = if k >= 2
                && self.power[k - 1] > self.power[k]
                && self.power[k - 1] >= self.power[k - 2]
            {
                k - 1
            } else if k + 2 < bins
                && self.power[k + 1] > self.power[k]
                && self.power[k + 1] > self.power[k + 2]
            {
                k + 1
            } else {
                k
            };
            let prev_p = self.previous.re[0][anchor] * self.previous.re[0][anchor]
                + self.previous.im[0][anchor] * self.previous.im[0][anchor]
                + self.previous.re[1][anchor] * self.previous.re[1][anchor]
                + self.previous.im[1][anchor] * self.previous.im[1][anchor];
            let true_bin = if prev_p > 1e-14 {
                let (mut real, mut imag) = (0.0f32, 0.0f32);
                for channel in 0..2 {
                    let a = self.spectrum.re[channel][anchor];
                    let b = self.spectrum.im[channel][anchor];
                    let c = self.previous.re[channel][anchor];
                    let d = self.previous.im[channel][anchor];
                    real += a * c + b * d;
                    imag += b * c - a * d;
                }
                let expected = anchor as f32 * bin_phase * elapsed;
                let gained = expected + principal(imag.atan2(real) - expected);
                (gained * inv_elapsed_bp).clamp(0.0, (bins - 1) as f32)
            } else {
                anchor as f32
            };

            let offset = true_bin * (shift - 1.0);
            let whole = offset.round() as isize;
            let frac = offset - whole as f32;
            let (sin, cos) = (self.rotation[k] + pi * frac).sin_cos();
            let rot_re = [
                self.spectrum.re[0][k] * cos - self.spectrum.im[0][k] * sin,
                self.spectrum.re[1][k] * cos - self.spectrum.im[1][k] * sin,
            ];
            let rot_im = [
                self.spectrum.re[0][k] * sin + self.spectrum.im[0][k] * cos,
                self.spectrum.re[1][k] * sin + self.spectrum.im[1][k] * cos,
            ];

            if frac.abs() < 1e-4 {
                let dst = k as isize + whole;
                if dst > 0 && (dst as usize) < bins - 1 {
                    let d = dst as usize;
                    for channel in 0..2 {
                        self.shifted.re[channel][d] += rot_re[channel];
                        self.shifted.im[channel][d] += rot_im[channel];
                    }
                }
            } else {
                let s_pi = (pi * frac).sin();
                for m in -2isize..=2 {
                    let dst = k as isize + whole + m;
                    if dst > 0 && (dst as usize) < bins - 1 {
                        // `sin(pi * frac) / (pi * (frac - m))` equals `(-1)^m * sinc(frac - m)`,
                        // matching the alternating bin polarity of the N/2-centered Hann window.
                        let w = s_pi / (pi * (frac - m as f32));
                        let d = dst as usize;
                        for channel in 0..2 {
                            self.shifted.re[channel][d] += rot_re[channel] * w;
                            self.shifted.im[channel][d] += rot_im[channel] * w;
                        }
                    }
                }
            }
        }
        self.apply_formant_preserve(pitch_ratio);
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
                let out = render([mode, semitones, 1.0, 1.0, 11.0, 0.0], [&left, &right]);
                let steady = &out[0][16_000..];
                let rms = (steady.iter().map(|v| v * v).sum::<f32>() / steady.len() as f32).sqrt();
                let level = 20.0 * (rms / (0.4 * 0.5f32.sqrt())).log10();
                let clean = purity(steady, 440.0 * 2.0f32.powf(semitones / 12.0));
                let label = format!("mode {mode}, {semitones} st: {level} dB, {clean} dB clean");
                assert!(level.abs() < 0.3 && clean > 35.0, "{label}");
                for (&l, &r) in out[0][16_000..count].iter().zip(&out[1][16_000..count]) {
                    assert!((l * -0.25 - r).abs() < 1e-3, "{label}");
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
            let out = render([1.0, 0.0, stretch, 1.0, 11.0, 0.0], [&source, &source]);
            for block in out[0][8_192..].as_chunks::<4_800>().0 {
                let rms = (block.iter().map(|v| v * v).sum::<f32>() / 4_800.0).sqrt();
                assert!((rms / 0.283 - 1.0).abs() < 0.25, "stretch {stretch}: {rms}");
            }
        }
    }

    #[test]
    fn formant_preserve_anchors_vowel_envelope_on_upward_shift() {
        // Synthesize a 150 Hz harmonic vowel with a strong F1 peak at 750 Hz (h5)
        // and low energy at 1125 Hz (~500 Hz shifted up +7 st). With formantPreserve = 1,
        // energy around 750 Hz must dominate energy around 1125 Hz after +7 st shifting.
        let sr = 48_000.0f32;
        let count = 32_768;
        let f0 = 150.0f32;
        let band_energy = |sig: &[f32], center_hz: f32| -> f32 {
            let mut sum = 0.0f32;
            for step in -3..=3 {
                let f = center_hz + step as f32 * 35.0;
                let (mut re, mut im) = (0.0f64, 0.0f64);
                for (n, &x) in sig.iter().enumerate() {
                    let w = 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / sig.len() as f64).cos();
                    let a = std::f64::consts::TAU * f64::from(f) * n as f64 / f64::from(sr);
                    re += f64::from(x) * w * a.cos();
                    im -= f64::from(x) * w * a.sin();
                }
                sum += (re * re + im * im) as f32;
            }
            sum.sqrt()
        };
        let mut vowel = vec![0.0f32; count];
        for k in 1..=30 {
            let freq = k as f32 * f0;
            // Sharp F1 formant centered at 750 Hz (BW 120 Hz)
            let df = (freq - 750.0) / 120.0;
            let amp = 0.25 / (1.0 + df * df).sqrt();
            for (n, slot) in vowel.iter_mut().enumerate() {
                *slot += amp * (std::f32::consts::TAU * freq * n as f32 / sr).sin();
            }
        }
        for mode in [0.0f32, 1.0] {
            let raw = render([mode, 7.0, 1.0, 1.0, 11.0, 0.0], [&vowel, &vowel]);
            let preserved = render([mode, 7.0, 1.0, 1.0, 11.0, 1.0], [&vowel, &vowel]);
            let raw_ratio = band_energy(&raw[0][12_000..], 750.0)
                / band_energy(&raw[0][12_000..], 1_125.0).max(1e-9);
            let fp_ratio = band_energy(&preserved[0][12_000..], 750.0)
                / band_energy(&preserved[0][12_000..], 1_125.0).max(1e-9);
            assert!(
                fp_ratio > raw_ratio * 1.6,
                "mode {mode}: formantPreserve=1 should restore F1 (750 vs 1125 Hz): raw={raw_ratio:.2}, preserved={fp_ratio:.2}"
            );
        }
    }

    #[test]
    fn simd_window_and_ola_match_scalar_reference() {
        let n = 131; // non-multiple of 4
        let src: Vec<f32> = (0..n).map(|i| (i as f32 * 0.19).sin()).collect();
        let win: Vec<f32> = (0..n)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
            .collect();
        let right: Vec<f32> = (0..n).map(|i| (i as f32 * 0.31).cos()).collect();

        let mut dst_simd = vec![0.0f32; n];
        PhaseVocoder::mul_window_simd(&src, &win, &mut dst_simd);
        let max_win_err = dst_simd
            .iter()
            .enumerate()
            .map(|(i, &v)| (v - src[i] * win[i]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_win_err < 1e-6,
            "mul_window_simd max_err={max_win_err:.2e}"
        );

        let (mut ol_s, mut or_s, mut wt_s) = (vec![0.1; n], vec![-0.2; n], vec![0.3; n]);
        let (mut ol_r, mut or_r, mut wt_r) = (ol_s.clone(), or_s.clone(), wt_s.clone());
        PhaseVocoder::ola_segment_simd(&src, &right, &win, &mut ol_s, &mut or_s, &mut wt_s);
        for i in 0..n {
            ol_r[i] += src[i] * win[i];
            or_r[i] += right[i] * win[i];
            wt_r[i] += win[i] * win[i];
        }
        let max_ola_err = ol_s
            .iter()
            .chain(&or_s)
            .chain(&wt_s)
            .zip(ol_r.iter().chain(&or_r).chain(&wt_r))
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_ola_err < 1e-6,
            "ola_segment_simd max_err={max_ola_err:.2e}"
        );
    }

    #[test]
    fn neutral_half_mix_aligns_dry_and_wet_impulses_without_double_transient() {
        let mut params = DEFAULTS;
        params[0] = 0.0; // pitch mode
        params[1] = 0.0; // 0 semitones
        params[2] = 1.0; // unit stretch
        params[3] = 0.5; // 50/50 dry/wet mix
        params[4] = 11.0; // N = 2048
        let mut vocoder = PhaseVocoder::new(48_000.0, params);
        let lat = vocoder.latency_samples();
        assert_eq!(lat, 2048);

        let impulse_at = 4096usize;
        let total = impulse_at + lat * 2;
        let mut in_l = vec![0.0f32; total];
        let in_r = vec![0.0f32; total];
        in_l[impulse_at] = 1.0;
        let mut out_l = vec![0.0f32; total];
        let mut out_r = vec![0.0f32; total];
        vocoder.process_planar([&in_l, &in_r], [&mut out_l, &mut out_r]);

        // Uncompensated early dry spike must not exist at `impulse_at`.
        assert!(
            out_l[impulse_at].abs() < 1e-4,
            "uncompensated early dry impulse leaked at {impulse_at}: {}",
            out_l[impulse_at]
        );
        // Dry and wet impulses must coincide at `impulse_at + lat` with combined amplitude ~1.0.
        let expected_idx = impulse_at + lat;
        assert!(
            (out_l[expected_idx] - 1.0).abs() < 0.05,
            "aligned 50/50 impulse at {expected_idx} should be ~1.0, got {}",
            out_l[expected_idx]
        );
        // No secondary transient (> 0.1) anywhere outside the aligned peak neighborhood.
        let stray_peaks: Vec<(usize, f32)> = out_l
            .iter()
            .enumerate()
            .filter(|&(idx, &v)| idx.abs_diff(expected_idx) > 2 && v.abs() > 0.1)
            .map(|(idx, &v)| (idx, v))
            .collect();
        assert!(
            stray_peaks.is_empty(),
            "unexpected secondary transient(s): {stray_peaks:?}"
        );
    }
}
