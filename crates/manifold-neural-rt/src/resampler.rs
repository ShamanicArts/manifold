//! Lightweight zero-allocation polyphase Kaiser-windowed sinc block resampler
//! (24-tap × 256-phase precomputed in `new()`, zero allocations in `process()`).

use alloc::vec;
use alloc::vec::Vec;

use crate::math::{abs_f64, flush_subnormal_f32, sanitize_input_f32, sin_f64, sqrt_f64};

/// Number of FIR taps per polyphase filter row.
pub const RESAMPLER_TAPS: usize = 24;
/// Half-width (group delay in input samples for non-unity ratios).
const HALF_TAPS: usize = RESAMPLER_TAPS / 2;
/// Number of polyphase intervals (table stores `PHASES + 1` rows for linear interpolation).
pub const RESAMPLER_PHASES: usize = 256;
/// Kaiser window shape parameter (`beta = 7.5` gives ~-78 dB stopband attenuation with 24 taps).
const KAISER_BETA: f64 = 7.5;
/// Default pre-allocated chunk size for incoming blocks.
const DEFAULT_MAX_INPUT_BLOCK: usize = 256;

/// Modified zero-order Bessel function `I_0(x)` computed via power series (`no_std`).
fn bessel_i0(x: f64) -> f64 {
    let half_x = 0.5 * x;
    let half_x2 = half_x * half_x;
    let mut sum = 1.0_f64;
    let mut term = 1.0_f64;
    for k in 1..=28 {
        let kf = k as f64;
        term *= half_x2 / (kf * kf);
        sum += term;
        if term <= sum * 1.0e-16 {
            break;
        }
    }
    sum
}

/// Normalized `sinc(x) = sin(pi * x) / (pi * x)` with `sinc(0) = 1.0`.
#[inline]
fn sinc_f64(x: f64) -> f64 {
    if abs_f64(x) < 1.0e-12 {
        1.0
    } else {
        let px = core::f64::consts::PI * x;
        sin_f64(px) / px
    }
}

/// Zero-allocation polyphase Kaiser-windowed sinc resampler for clean sample-rate
/// adaptation (e.g. `44.1 kHz <-> 48 kHz <-> 96 kHz`).
///
/// Precomputes a `24-tap × 256-phase` (+1 guard row for linear phase interpolation) table
/// and contiguous history ring in [`BlockResampler::new`]. Both [`BlockResampler::process`]
/// and [`BlockResampler::reset`] perform strictly zero heap allocations.
#[derive(Debug, Clone)]
pub struct BlockResampler {
    src_rate: f64,
    dst_rate: f64,
    step: f64,
    bypass: bool,
    /// `(RESAMPLER_PHASES + 1) * RESAMPLER_TAPS` coefficients.
    table: Vec<f32>,
    /// Contiguous history + input staging buffer of capacity `(RESAMPLER_TAPS - 1) + max_chunk`.
    history: Vec<f32>,
    max_chunk: usize,
    /// Number of valid samples currently in `history` (at least `RESAMPLER_TAPS - 1`).
    filled: usize,
    /// Fractional read cursor into `history` (in `[0.0, filled)`).
    read_pos: f64,
}

impl BlockResampler {
    /// Construct a resampler converting `src_rate -> dst_rate`, precomputing the
    /// 24-tap × 256-phase Kaiser-windowed sinc polyphase table.
    pub fn new(src_rate: f64, dst_rate: f64) -> Self {
        Self::with_max_block(src_rate, dst_rate, DEFAULT_MAX_INPUT_BLOCK)
    }

    /// Construct a resampler with a custom internal staging chunk size.
    pub fn with_max_block(src_rate: f64, dst_rate: f64, max_input_block: usize) -> Self {
        let src_rate = if src_rate.is_finite() && src_rate > 0.0 {
            src_rate
        } else {
            48_000.0
        };
        let dst_rate = if dst_rate.is_finite() && dst_rate > 0.0 {
            dst_rate
        } else {
            src_rate
        };
        let ratio = dst_rate / src_rate;
        let step = src_rate / dst_rate;
        let bypass = abs_f64(ratio - 1.0) < 1.0e-9;

        let cutoff = if ratio < 1.0 { 0.45 * ratio } else { 0.45 };

        let inv_i0_beta = 1.0 / bessel_i0(KAISER_BETA);
        let mut table = vec![0.0_f32; (RESAMPLER_PHASES + 1) * RESAMPLER_TAPS];

        for p in 0..=RESAMPLER_PHASES {
            let frac = (p as f64) / (RESAMPLER_PHASES as f64);
            let mut row_f64 = [0.0_f64; RESAMPLER_TAPS];
            let mut sum = 0.0_f64;

            for (t, coeff) in row_f64.iter_mut().enumerate() {
                // Tap 11 aligns with integer index `idx`, tap 12 with `idx + 1`.
                let offset = (t as f64) - ((HALF_TAPS - 1) as f64) - frac;
                let u = offset / (HALF_TAPS as f64);
                let win = if abs_f64(u) < 1.0 {
                    bessel_i0(KAISER_BETA * sqrt_f64(1.0 - u * u)) * inv_i0_beta
                } else {
                    0.0
                };
                let h = 2.0 * cutoff * sinc_f64(2.0 * cutoff * offset) * win;
                *coeff = h;
                sum += h;
            }

            let inv_sum = if abs_f64(sum) > 1.0e-12 {
                1.0 / sum
            } else {
                1.0
            };
            let row = &mut table[p * RESAMPLER_TAPS..(p + 1) * RESAMPLER_TAPS];
            for t in 0..RESAMPLER_TAPS {
                row[t] = (row_f64[t] * inv_sum) as f32;
            }
        }

        let max_chunk = max_input_block.max(16);
        let hist_prefix = RESAMPLER_TAPS - 1;
        let history = vec![0.0_f32; hist_prefix + max_chunk];

        Self {
            src_rate,
            dst_rate,
            step,
            bypass,
            table,
            history,
            max_chunk,
            filled: hist_prefix,
            read_pos: 0.0,
        }
    }

    #[inline]
    pub fn src_rate(&self) -> f64 {
        self.src_rate
    }

    #[inline]
    pub fn dst_rate(&self) -> f64 {
        self.dst_rate
    }

    /// Group delay in output samples (`0.0` when `src_rate == dst_rate`).
    #[inline]
    pub fn latency_samples(&self) -> f64 {
        if self.bypass {
            0.0
        } else {
            (HALF_TAPS as f64) * (self.dst_rate / self.src_rate)
        }
    }

    /// Group delay in input samples (`0.0` when `src_rate == dst_rate`).
    #[inline]
    pub fn input_latency_samples(&self) -> f64 {
        if self.bypass { 0.0 } else { HALF_TAPS as f64 }
    }

    /// Upper bound on output frames that can be produced from `input_frames`.
    #[inline]
    pub fn max_output_frames(&self, input_frames: usize) -> usize {
        if self.bypass {
            return input_frames;
        }
        let approx = ((input_frames as f64) * (self.dst_rate / self.src_rate)) as usize;
        approx + 4
    }

    /// Clear delay history and reset phase cursor without reallocating.
    #[inline]
    pub fn reset(&mut self) {
        self.history.fill(0.0);
        self.filled = RESAMPLER_TAPS - 1;
        self.read_pos = 0.0;
    }

    /// Resample `input` into `output`, returning the number of output samples written.
    ///
    /// Strictly zero heap allocations for any input length.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) -> usize {
        if input.is_empty() || output.is_empty() {
            return 0;
        }

        if self.bypass {
            let n = input.len().min(output.len());
            for i in 0..n {
                output[i] = sanitize_input_f32(input[i]);
            }
            return n;
        }

        let mut in_offset = 0;
        let mut out_written = 0;
        let hist_prefix = RESAMPLER_TAPS - 1;

        while in_offset < input.len() && out_written < output.len() {
            let space = self.history.len() - self.filled;
            let chunk = (input.len() - in_offset).min(space).min(self.max_chunk);

            // Sanitize incoming audio into the contiguous staging tail.
            for i in 0..chunk {
                self.history[self.filled + i] = sanitize_input_f32(input[in_offset + i]);
            }
            self.filled += chunk;
            in_offset += chunk;

            // Emit resampled frames while 24-tap window fits inside `history[..filled]`.
            while out_written < output.len() {
                let idx = self.read_pos as usize;
                if idx + RESAMPLER_TAPS > self.filled {
                    break;
                }
                let frac = self.read_pos - (idx as f64);
                let phase_f = frac * (RESAMPLER_PHASES as f64);
                let p0 = (phase_f as usize).min(RESAMPLER_PHASES - 1);
                let alpha = (phase_f - (p0 as f64)) as f32;

                let row0 = &self.table[p0 * RESAMPLER_TAPS..(p0 + 1) * RESAMPLER_TAPS];
                let row1 = &self.table[(p0 + 1) * RESAMPLER_TAPS..(p0 + 2) * RESAMPLER_TAPS];
                let win = &self.history[idx..idx + RESAMPLER_TAPS];

                let mut acc0 = 0.0_f32;
                let mut acc1 = 0.0_f32;
                for t in 0..RESAMPLER_TAPS {
                    let s = win[t];
                    acc0 += s * row0[t];
                    acc1 += s * row1[t];
                }
                output[out_written] = flush_subnormal_f32(acc0 + alpha * (acc1 - acc0));
                out_written += 1;
                self.read_pos += self.step;
            }

            // Rewind consumed samples, preserving the trailing `RESAMPLER_TAPS - 1` samples
            // (or whatever starts at `floor(read_pos)`).
            let consumed = (self.read_pos as usize).min(self.filled.saturating_sub(hist_prefix));
            if consumed > 0 {
                self.history.copy_within(consumed..self.filled, 0);
                self.filled -= consumed;
                self.read_pos -= consumed as f64;
            }
        }

        out_written
    }
}
