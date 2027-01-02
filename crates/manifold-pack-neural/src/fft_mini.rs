//! Zero-dependency, zero-allocation real-time FFT, Mel filterbank, biquad filters,
//! and causal McLeod Pitch Method (MPM) pitch tracker for `manifold-pack-neural`.
//!
//! All scratch buffers, twiddle tables, bit-reversal permutations, and filterbank
//! weights are pre-allocated at construction time so every audio-thread method
//! executes with strictly zero heap allocations, zero locks, and zero panics.

use core::f32::consts::{PI, TAU};

use manifold_neural_rt::flush_subnormal_f32;

// ============================================================================
// Radix-2 Real / Complex FFT (N = 128, 256, 512, 1024, ...)
// ============================================================================

/// Precomputed radix-2 Cooley-Tukey FFT plan for power-of-two lengths (`N >= 4`).
#[derive(Debug, Clone)]
pub struct RealFft {
    size: usize,
    log2_size: u32,
    inv_size: f32,
    bitrev: Vec<usize>,
    cos_twiddle: Vec<f32>,
    sin_twiddle: Vec<f32>,
}

impl RealFft {
    /// Create a precomputed FFT plan for a power-of-two length `size` (`>= 4`).
    ///
    /// # Panics
    /// Panics if `size < 4` or `!size.is_power_of_two()` (control-thread construction only).
    pub fn new(size: usize) -> Self {
        assert!(
            size >= 4 && size.is_power_of_two(),
            "RealFft size must be a power of two >= 4, got {size}"
        );
        let log2_size = size.trailing_zeros();
        let mut bitrev = vec![0usize; size];
        for (i, slot) in bitrev.iter_mut().enumerate() {
            *slot = i.reverse_bits() >> (usize::BITS - log2_size);
        }

        let half = size / 2;
        let mut cos_twiddle = vec![0.0_f32; half];
        let mut sin_twiddle = vec![0.0_f32; half];
        for k in 0..half {
            let angle = -TAU * (k as f32) / (size as f32);
            cos_twiddle[k] = angle.cos();
            sin_twiddle[k] = angle.sin();
        }

        Self {
            size,
            log2_size,
            inv_size: 1.0 / (size as f32),
            bitrev,
            cos_twiddle,
            sin_twiddle,
        }
    }

    #[inline]
    pub fn size(&self) -> usize {
        self.size
    }

    #[inline]
    pub fn half_bins(&self) -> usize {
        self.size / 2 + 1
    }

    /// In-place radix-2 complex FFT (`inverse = false`) or IFFT (`inverse = true`,
    /// scaled by `1 / N`).
    ///
    /// Strictly zero heap allocations. Does nothing if slices are shorter than `self.size`.
    pub fn fft_complex(&self, re: &mut [f32], im: &mut [f32], inverse: bool) {
        let n = self.size;
        if re.len() < n || im.len() < n {
            return;
        }

        // Bit-reversal permutation.
        for (i, &j) in self.bitrev.iter().enumerate().take(n) {
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }

        let sin_sign = if inverse { -1.0_f32 } else { 1.0_f32 };

        let mut half_step = 1usize;
        for stage in 0..self.log2_size {
            let step = half_step << 1;
            let twiddle_stride = n >> (stage + 1);

            let mut base = 0usize;
            while base < n {
                for k in 0..half_step {
                    let tw_idx = k * twiddle_stride;
                    let wr = self.cos_twiddle[tw_idx];
                    let wi = self.sin_twiddle[tw_idx] * sin_sign;

                    let i0 = base + k;
                    let i1 = i0 + half_step;

                    let xr = re[i1];
                    let xi = im[i1];
                    let tr = wr * xr - wi * xi;
                    let ti = wr * xi + wi * xr;

                    let ur = re[i0];
                    let ui = im[i0];
                    re[i0] = ur + tr;
                    im[i0] = ui + ti;
                    re[i1] = ur - tr;
                    im[i1] = ui - ti;
                }
                base += step;
            }
            half_step = step;
        }

        if inverse {
            let scale = self.inv_size;
            for i in 0..n {
                re[i] *= scale;
                im[i] *= scale;
            }
        }
    }

    /// Forward FFT of a real input slice (zero-padded if `input.len() < N`,
    /// truncated to `N` if longer). Writes full `N`-bin complex output into
    /// `out_re[..N]` and `out_im[..N]`.
    pub fn forward_real(&self, input: &[f32], out_re: &mut [f32], out_im: &mut [f32]) {
        let n = self.size;
        if out_re.len() < n || out_im.len() < n {
            return;
        }
        let copy_len = input.len().min(n);
        out_re[..copy_len].copy_from_slice(&input[..copy_len]);
        out_re[copy_len..n].fill(0.0);
        out_im[..n].fill(0.0);
        self.fft_complex(out_re, out_im, false);
    }

    /// Inverse real FFT from a non-negative half-spectrum (`0..=N/2`).
    /// Reconstructs conjugate symmetry and writes `N` real time-domain samples into `out_re[..N]`.
    pub fn inverse_half_spectrum(
        &self,
        half_re: &[f32],
        half_im: &[f32],
        out_re: &mut [f32],
        scratch_im: &mut [f32],
    ) {
        let n = self.size;
        let half = n / 2;
        if half_re.len() <= half
            || half_im.len() <= half
            || out_re.len() < n
            || scratch_im.len() < n
        {
            return;
        }

        out_re[0] = half_re[0];
        scratch_im[0] = 0.0;
        out_re[half] = half_re[half];
        scratch_im[half] = 0.0;

        for k in 1..half {
            let r = half_re[k];
            let i = half_im[k];
            out_re[k] = r;
            scratch_im[k] = i;
            out_re[n - k] = r;
            scratch_im[n - k] = -i;
        }

        self.fft_complex(out_re, scratch_im, true);
    }

    /// Compute one-sided power spectrum `re[k]^2 + im[k]^2` for `k in 0..=N/2`.
    #[inline]
    pub fn power_spectrum(&self, re: &[f32], im: &[f32], power: &mut [f32]) {
        let bins = self.half_bins();
        if re.len() < bins || im.len() < bins || power.len() < bins {
            return;
        }
        for k in 0..bins {
            power[k] = re[k] * re[k] + im[k] * im[k];
        }
    }
}

// ============================================================================
// Window Functions
// ============================================================================

/// Periodic Hann window of length `len`: `0.5 * (1 - cos(2*pi*i / len))`.
/// Ideal for STFT analysis and constant-overlap-add framing.
pub fn hann_window_periodic(len: usize) -> Vec<f32> {
    if len == 0 {
        return Vec::new();
    }
    let inv = TAU / (len as f32);
    (0..len)
        .map(|i| 0.5 * (1.0 - (inv * i as f32).cos()))
        .collect()
}

/// Symmetric Hann window of length `len`: `0.5 * (1 - cos(2*pi*i / (len - 1)))`.
/// Ideal for linear-phase FIR impulse windowing (tapers cleanly to 0 at both ends).
pub fn hann_window_symmetric(len: usize) -> Vec<f32> {
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        return vec![1.0];
    }
    let inv = TAU / ((len - 1) as f32);
    (0..len)
        .map(|i| 0.5 * (1.0 - (inv * i as f32).cos()))
        .collect()
}

// ============================================================================
// Sparse Precomputed 24-Band Mel Filterbank
// ============================================================================

#[inline]
fn hz_to_mel(hz: f32) -> f32 {
    2595.0 * (1.0 + hz.max(0.0) / 700.0).log10()
}

#[inline]
fn mel_to_hz(mel: f32) -> f32 {
    700.0 * (10.0_f32.powf(mel / 2595.0) - 1.0)
}

/// Sparse CSR triangular Mel filterbank for zero-allocation audio-thread evaluation.
#[derive(Debug, Clone)]
pub struct MelFilterbank {
    n_mels: usize,
    n_bins: usize,
    band_starts: Vec<usize>,
    band_lens: Vec<usize>,
    weight_offsets: Vec<usize>,
    weights: Vec<f32>,
}

impl MelFilterbank {
    /// Precompute `n_mels` triangular filters spanning `[f_min, f_max]` over an
    /// `fft_size`-point real FFT at `sample_rate`.
    pub fn new(sample_rate: f32, fft_size: usize, n_mels: usize, f_min: f32, f_max: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let n_bins = fft_size / 2 + 1;
        let nyquist = sr * 0.5;
        let f_lo = f_min.clamp(0.0, nyquist * 0.5);
        let f_hi = f_max.clamp(f_lo + 100.0, nyquist);

        let mel_lo = hz_to_mel(f_lo);
        let mel_hi = hz_to_mel(f_hi);

        let mut hz_points = Vec::with_capacity(n_mels + 2);
        for i in 0..=(n_mels + 1) {
            let frac = i as f32 / (n_mels + 1) as f32;
            hz_points.push(mel_to_hz(mel_lo + frac * (mel_hi - mel_lo)));
        }

        let bin_hz = sr / (fft_size as f32);
        let mut band_starts = Vec::with_capacity(n_mels);
        let mut band_lens = Vec::with_capacity(n_mels);
        let mut weight_offsets = Vec::with_capacity(n_mels);
        let mut weights = Vec::new();

        for m in 0..n_mels {
            let f_left = hz_points[m];
            let f_center = hz_points[m + 1];
            let f_right = hz_points[m + 2];

            let start_bin =
                ((f_left / bin_hz).floor() as isize).clamp(0, (n_bins - 1) as isize) as usize;
            let end_bin =
                ((f_right / bin_hz).ceil() as isize).clamp(0, (n_bins - 1) as isize) as usize;

            let offset = weights.len();
            let mut sum_w = 0.0_f32;
            let mut first_nz = None;
            let mut last_nz = 0usize;

            let mut local_w = Vec::new();
            for k in start_bin..=end_bin {
                let fk = k as f32 * bin_hz;
                let w = if fk >= f_left && fk <= f_center && f_center > f_left {
                    (fk - f_left) / (f_center - f_left)
                } else if fk > f_center && fk <= f_right && f_right > f_center {
                    (f_right - fk) / (f_right - f_center)
                } else {
                    0.0
                };
                if w > 0.0 {
                    if first_nz.is_none() {
                        first_nz = Some(k);
                    }
                    last_nz = k;
                    sum_w += w;
                }
                local_w.push((k, w));
            }

            if let Some(s_bin) = first_nz {
                // Keep peak-1.0 triangular critical-band weights so equal-amplitude
                // tones across low/mid/high Mel bands yield equal band energy.
                let _ = sum_w;
                band_starts.push(s_bin);
                band_lens.push(last_nz - s_bin + 1);
                weight_offsets.push(offset);
                for (k, w) in local_w {
                    if k >= s_bin && k <= last_nz {
                        weights.push(w);
                    }
                }
            } else {
                // Very narrow low-frequency band falling between FFT bins: snap to nearest bin.
                let nearest = ((f_center / bin_hz).round() as usize).min(n_bins - 1);
                band_starts.push(nearest);
                band_lens.push(1);
                weight_offsets.push(offset);
                weights.push(1.0);
            }
        }

        Self {
            n_mels,
            n_bins,
            band_starts,
            band_lens,
            weight_offsets,
            weights,
        }
    }

    #[inline]
    pub fn n_mels(&self) -> usize {
        self.n_mels
    }

    /// Compute log-Mel band energies `log2(1.0 + 10.0 * E_m)` into `out_mel[..n_mels]`.
    /// Zero heap allocations.
    #[inline]
    pub fn apply_log2(&self, power: &[f32], out_mel: &mut [f32]) {
        if power.len() < self.n_bins || out_mel.len() < self.n_mels {
            return;
        }
        for m in 0..self.n_mels {
            let start = self.band_starts[m];
            let len = self.band_lens[m];
            let w_off = self.weight_offsets[m];
            let mut energy = 0.0_f32;
            for i in 0..len {
                energy += power[start + i] * self.weights[w_off + i];
            }
            out_mel[m] = (1.0 + 10.0 * energy.max(0.0)).log2();
        }
    }
}

// ============================================================================
// Lightweight Transposed Direct-Form II Biquad
// ============================================================================

/// Second-order IIR biquad filter (Transposed Direct-Form II) with denormal flushing.
#[derive(Debug, Clone, Copy)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    pub const fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// 2nd-order Butterworth high-pass filter (`Q = 1 / sqrt(2)`).
    pub fn highpass_butterworth(sample_rate: f32, cutoff_hz: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let fc = cutoff_hz.clamp(5.0, sr * 0.45);
        let w0 = TAU * fc / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / core::f32::consts::SQRT_2;

        let b0 = (1.0 + cos_w0) * 0.5;
        let b1 = -(1.0 + cos_w0);
        let b2 = (1.0 + cos_w0) * 0.5;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;

        Self::from_normalized(b0, b1, b2, a0, a1, a2)
    }

    /// 2nd-order Butterworth low-pass filter (`Q = 1 / sqrt(2)`).
    pub fn lowpass_butterworth(sample_rate: f32, cutoff_hz: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let fc = cutoff_hz.clamp(20.0, sr * 0.45);
        let w0 = TAU * fc / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / core::f32::consts::SQRT_2;

        let b0 = (1.0 - cos_w0) * 0.5;
        let b1 = 1.0 - cos_w0;
        let b2 = (1.0 - cos_w0) * 0.5;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;

        Self::from_normalized(b0, b1, b2, a0, a1, a2)
    }

    /// Constant-0-dB-peak 2nd-order bandpass filter spanning approximately `[f_low, f_high]`.
    pub fn bandpass_hz(sample_rate: f32, f_low: f32, f_high: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let lo = f_low.clamp(10.0, sr * 0.4);
        let hi = f_high.clamp(lo + 10.0, sr * 0.45);
        let fc = (lo * hi).sqrt();
        let bw = hi - lo;
        let q = (fc / bw).clamp(0.25, 20.0);

        let w0 = TAU * fc / sr;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q);

        let b0 = alpha;
        let b1 = 0.0;
        let b2 = -alpha;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;

        Self::from_normalized(b0, b1, b2, a0, a1, a2)
    }

    fn from_normalized(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        let inv_a0 = 1.0 / a0;
        Self {
            b0: b0 * inv_a0,
            b1: b1 * inv_a0,
            b2: b2 * inv_a0,
            a1: a1 * inv_a0,
            a2: a2 * inv_a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = flush_subnormal_f32(self.b1 * x - self.a1 * y + self.z2);
        self.z2 = flush_subnormal_f32(self.b2 * x - self.a2 * y);
        flush_subnormal_f32(y)
    }
}

// ============================================================================
// Causal McLeod Pitch Method (MPM) Pitch Tracker (~16 kHz decimated)
// ============================================================================

/// Window length at ~16 kHz (32 ms full window; responds in < 16 ms for tones >= 100 Hz).
pub const MPM_WINDOW: usize = 512;
/// FFT size for exact linear autocorrelation (`MPM_WINDOW + MPM_MAX_LAG <= MPM_FFT_SIZE`).
pub const MPM_FFT_SIZE: usize = 1024;
/// Maximum autocorrelation lag at ~16 kHz (`16000 / 320 = 50 Hz`).
pub const MPM_MAX_LAG: usize = 320;

/// Causal, zero-allocation McLeod Pitch Method (MPM) pitch & clarity tracker.
///
/// Decimates incoming host-rate audio to ~16 kHz through a 2nd-order Butterworth
/// anti-aliasing filter, computes the exact linear Normalized Square Difference
/// Function (NSDF) via `1024`-pt FFT autocorrelation, and refines the first
/// above-threshold key maximum with parabolic interpolation.
#[derive(Debug, Clone)]
pub struct MpmPitchTracker {
    decim_factor: usize,
    decim_sr: f32,
    decim_counter: usize,
    aa_filter: Biquad,
    ring: Vec<f32>,
    ring_pos: usize,
    fft: RealFft,
    frame_scratch: Vec<f32>,
    re_scratch: Vec<f32>,
    im_scratch: Vec<f32>,
    nsdf_scratch: Vec<f32>,
    last_f0: f32,
    last_clarity: f32,
}

impl MpmPitchTracker {
    pub fn new(host_sample_rate: f32) -> Self {
        let host_sr = host_sample_rate.max(8_000.0);
        let decim_factor = (host_sr / 16_000.0).round().max(1.0) as usize;
        let decim_sr = host_sr / (decim_factor as f32);
        let aa_cutoff = (decim_sr * 0.42).min(host_sr * 0.45);
        let aa_filter = if decim_factor > 1 {
            Biquad::lowpass_butterworth(host_sr, aa_cutoff)
        } else {
            Biquad::identity()
        };

        Self {
            decim_factor,
            decim_sr,
            decim_counter: 0,
            aa_filter,
            ring: vec![0.0; MPM_WINDOW],
            ring_pos: 0,
            fft: RealFft::new(MPM_FFT_SIZE),
            frame_scratch: vec![0.0; MPM_WINDOW],
            re_scratch: vec![0.0; MPM_FFT_SIZE],
            im_scratch: vec![0.0; MPM_FFT_SIZE],
            nsdf_scratch: vec![0.0; MPM_MAX_LAG + 1],
            last_f0: 220.0,
            last_clarity: 0.0,
        }
    }

    #[inline]
    pub fn decimated_sample_rate(&self) -> f32 {
        self.decim_sr
    }

    #[inline]
    pub fn last_f0(&self) -> f32 {
        self.last_f0
    }

    #[inline]
    pub fn last_clarity(&self) -> f32 {
        self.last_clarity
    }

    pub fn reset(&mut self) {
        self.decim_counter = 0;
        self.aa_filter.reset();
        self.ring.fill(0.0);
        self.ring_pos = 0;
        self.frame_scratch.fill(0.0);
        self.re_scratch.fill(0.0);
        self.im_scratch.fill(0.0);
        self.nsdf_scratch.fill(0.0);
        self.last_f0 = 220.0;
        self.last_clarity = 0.0;
    }

    /// Push one host-rate sample into the anti-aliased decimator and circular ring.
    /// Returns `true` when a new decimated sample was written. Zero allocations.
    #[inline]
    pub fn push_sample(&mut self, sample: f32) -> bool {
        let filtered = self.aa_filter.process_sample(sample);
        self.decim_counter += 1;
        if self.decim_counter >= self.decim_factor {
            self.decim_counter = 0;
            self.ring[self.ring_pos] = filtered;
            self.ring_pos += 1;
            if self.ring_pos >= MPM_WINDOW {
                self.ring_pos = 0;
            }
            true
        } else {
            false
        }
    }

    /// Analyze the current causal window and return `(f0_hz, clarity)` in `[0, 1]`.
    /// Strictly zero heap allocations.
    pub fn analyze(&mut self) -> (f32, f32) {
        // Linearize ring buffer oldest -> newest and remove DC offset.
        let mut mean = 0.0_f64;
        let first_len = MPM_WINDOW - self.ring_pos;
        self.frame_scratch[..first_len].copy_from_slice(&self.ring[self.ring_pos..MPM_WINDOW]);
        self.frame_scratch[first_len..MPM_WINDOW].copy_from_slice(&self.ring[..self.ring_pos]);

        for &s in &self.frame_scratch {
            mean += f64::from(s);
        }
        let mean_f32 = (mean / (MPM_WINDOW as f64)) as f32;

        let mut energy = 0.0_f64;
        for s in &mut self.frame_scratch {
            *s -= mean_f32;
            let v = f64::from(*s);
            energy += v * v;
        }

        if energy < 1.0e-8 {
            self.last_clarity = 0.0;
            return (self.last_f0, 0.0);
        }

        // Exact linear autocorrelation r(tau) via zero-padded 1024-pt FFT:
        // R = IFFT(|FFT(x_padded)|^2).
        self.fft.forward_real(
            &self.frame_scratch,
            &mut self.re_scratch,
            &mut self.im_scratch,
        );
        for k in 0..MPM_FFT_SIZE {
            let r = self.re_scratch[k];
            let i = self.im_scratch[k];
            self.re_scratch[k] = r * r + i * i;
            self.im_scratch[k] = 0.0;
        }
        self.fft
            .fft_complex(&mut self.re_scratch, &mut self.im_scratch, true);

        // Compute NSDF(tau) = 2 * r(tau) / m(tau) using f64 running denominator.
        let mut m_tau = 2.0 * energy;
        self.nsdf_scratch[0] = 1.0;
        for tau in 1..=MPM_MAX_LAG {
            let left = f64::from(self.frame_scratch[tau - 1]);
            let right = f64::from(self.frame_scratch[MPM_WINDOW - tau]);
            m_tau = (m_tau - left * left - right * right).max(0.0);
            let r_tau = f64::from(self.re_scratch[tau]);
            self.nsdf_scratch[tau] = if m_tau > 1.0e-12 {
                ((2.0 * r_tau) / m_tau).clamp(-1.0, 1.0) as f32
            } else {
                0.0
            };
        }

        // Key-maxima peak picking (McLeod & Wyvill 2005).
        let tau_min = ((self.decim_sr / 2_000.0).floor() as usize).max(4);
        let tau_max = ((self.decim_sr / 50.0).ceil() as usize).min(MPM_MAX_LAG - 1);

        // Skip initial positive lobe starting from tau = 0 until first non-positive crossing.
        let mut tau = 1usize;
        while tau < tau_max && self.nsdf_scratch[tau] > 0.0 {
            tau += 1;
        }

        let mut peaks = [(0usize, 0.0_f32); 64];
        let mut peak_count = 0usize;
        let mut max_peak = 0.0_f32;

        while tau < tau_max {
            // Skip negative lobe.
            while tau < tau_max && self.nsdf_scratch[tau] <= 0.0 {
                tau += 1;
            }
            if tau >= tau_max {
                break;
            }

            // Find peak within this positive lobe.
            let mut best_tau = tau;
            let mut best_val = self.nsdf_scratch[tau];
            while tau < tau_max && self.nsdf_scratch[tau] > 0.0 {
                let v = self.nsdf_scratch[tau];
                if v > best_val {
                    best_val = v;
                    best_tau = tau;
                }
                tau += 1;
            }

            if best_tau >= tau_min && best_tau < tau_max && peak_count < peaks.len() {
                peaks[peak_count] = (best_tau, best_val);
                peak_count += 1;
                if best_val > max_peak {
                    max_peak = best_val;
                }
            }
        }

        if peak_count == 0 || max_peak <= 0.0 {
            self.last_clarity = 0.0;
            return (self.last_f0, 0.0);
        }

        // Choose the first key maximum reaching `k_thresh * max_peak` to avoid octave errors.
        let thresh = 0.88 * max_peak;
        let mut chosen = peaks[0];
        for &(pt, pv) in &peaks[..peak_count] {
            if pv >= thresh {
                chosen = (pt, pv);
                break;
            }
        }

        // Parabolic interpolation around chosen lag.
        let idx = chosen.0;
        let y0 = self.nsdf_scratch[idx - 1];
        let y1 = self.nsdf_scratch[idx];
        let y2 = self.nsdf_scratch[idx + 1];
        let denom = y0 - 2.0 * y1 + y2;
        let delta = if denom.abs() > 1.0e-12 {
            (0.5 * (y0 - y2) / denom).clamp(-0.5, 0.5)
        } else {
            0.0
        };

        let refined_tau = (idx as f32 + delta).max(1.0);
        let clarity = (y1 - 0.25 * (y0 - y2) * delta).clamp(0.0, 1.0);
        let f0 = (self.decim_sr / refined_tau).clamp(30.0, 4_000.0);

        if clarity > 0.25 {
            self.last_f0 = f0;
        }
        self.last_clarity = clarity;
        (f0, clarity)
    }
}

/// Fast cosine taper from `1.0` at `t <= 0` down to `0.0` at `t >= 1`.
#[inline]
pub fn raised_cosine_taper(t: f32) -> f32 {
    if t <= 0.0 {
        1.0
    } else if t >= 1.0 {
        0.0
    } else {
        0.5 * (1.0 + (PI * t).cos())
    }
}
