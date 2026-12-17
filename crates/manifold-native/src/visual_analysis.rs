//! Bounded output-only presentation telemetry. Never controls the audio graph.
//! Self-contained radix-2 Hann FFT so `manifold-native` builds with zero pack crates.
use std::sync::atomic::{AtomicU32, Ordering};

const FFT_SIZE: usize = 2048;
const FFT_HOP: usize = FFT_SIZE / 2;
pub const FFT_BANDS: usize = 32;
pub const SCOPE_SAMPLES: usize = 128;

struct OutputFft {
    sample_rate: f32,
    smoothing: f32,
    floor_db: f32,
    ring: [f32; FFT_SIZE],
    window: [f32; FFT_SIZE],
    real: [f32; FFT_SIZE],
    imag: [f32; FFT_SIZE],
    twiddle_real: [f32; FFT_SIZE / 2],
    twiddle_imag: [f32; FFT_SIZE / 2],
    bin_band: [u8; FFT_SIZE / 2 + 1],
    bands: [f32; FFT_BANDS],
    peak_hz: f32,
    window_sum: f32,
    write: usize,
    filled: usize,
    hop: usize,
}

impl OutputFft {
    fn new(sample_rate: f32, smoothing: f32, floor_db: f32) -> Self {
        let window = std::array::from_fn(|index| {
            0.5 - 0.5 * (std::f32::consts::TAU * index as f32 / (FFT_SIZE - 1) as f32).cos()
        });
        let twiddle_real = std::array::from_fn(|index| {
            (std::f32::consts::TAU * index as f32 / FFT_SIZE as f32).cos()
        });
        let twiddle_imag = std::array::from_fn(|index| {
            -(std::f32::consts::TAU * index as f32 / FFT_SIZE as f32).sin()
        });
        let log_span = (sample_rate * 0.5 / 20.0).ln();
        let bin_band = std::array::from_fn(|bin| {
            if bin == 0 {
                return 0;
            }
            let hz = bin as f32 * sample_rate / FFT_SIZE as f32;
            ((hz / 20.0).ln() / log_span * FFT_BANDS as f32)
                .floor()
                .clamp(0.0, (FFT_BANDS - 1) as f32) as u8
        });
        Self {
            sample_rate,
            smoothing: smoothing.clamp(0.0, 0.99),
            floor_db: floor_db.clamp(-96.0, -24.0),
            ring: [0.0; FFT_SIZE],
            window,
            real: [0.0; FFT_SIZE],
            imag: [0.0; FFT_SIZE],
            twiddle_real,
            twiddle_imag,
            bin_band,
            bands: [0.0; FFT_BANDS],
            peak_hz: 0.0,
            window_sum: window.iter().sum(),
            write: 0,
            filled: 0,
            hop: 0,
        }
    }

    fn meter(&self, band: usize) -> Option<f32> {
        if band == FFT_BANDS {
            Some(self.peak_hz)
        } else {
            self.bands.get(band).copied()
        }
    }

    fn push_sample(&mut self, mono: f32) {
        self.ring[self.write] = if mono.is_finite() { mono } else { 0.0 };
        self.write = (self.write + 1) % FFT_SIZE;
        self.filled = (self.filled + 1).min(FFT_SIZE);
        self.hop += 1;
        if self.filled == FFT_SIZE && self.hop >= FFT_HOP {
            self.analyze_window();
            self.hop = 0;
        }
    }

    fn analyze_window(&mut self) {
        for index in 0..FFT_SIZE {
            self.real[index] = self.ring[(self.write + index) % FFT_SIZE] * self.window[index];
            self.imag[index] = 0.0;
        }
        let bits = FFT_SIZE.trailing_zeros();
        for index in 0..FFT_SIZE {
            let reversed = index.reverse_bits() >> (usize::BITS - bits);
            if reversed > index {
                self.real.swap(index, reversed);
                self.imag.swap(index, reversed);
            }
        }
        let mut width = 2;
        while width <= FFT_SIZE {
            let half = width / 2;
            let stride = FFT_SIZE / width;
            for base in (0..FFT_SIZE).step_by(width) {
                for offset in 0..half {
                    let twiddle = offset * stride;
                    let other = base + offset + half;
                    let even = base + offset;
                    let real = self.real[other] * self.twiddle_real[twiddle]
                        - self.imag[other] * self.twiddle_imag[twiddle];
                    let imag = self.real[other] * self.twiddle_imag[twiddle]
                        + self.imag[other] * self.twiddle_real[twiddle];
                    self.real[other] = self.real[even] - real;
                    self.imag[other] = self.imag[even] - imag;
                    self.real[even] += real;
                    self.imag[even] += imag;
                }
            }
            width *= 2;
        }
        let scale = 2.0 / self.window_sum;
        let mut band_power = [0.0f32; FFT_BANDS];
        let mut peak_power = 0.0f32;
        let mut peak_bin = 0usize;
        for bin in 1..=FFT_SIZE / 2 {
            let real = self.real[bin] * scale;
            let imag = self.imag[bin] * scale;
            let power = real * real + imag * imag;
            let band = self.bin_band[bin] as usize;
            band_power[band] = band_power[band].max(power);
            if power > peak_power {
                peak_power = power;
                peak_bin = bin;
            }
        }
        for (band, power) in band_power.into_iter().enumerate() {
            let db = 10.0 * power.max(1e-12).log10();
            let level = ((db - self.floor_db) / -self.floor_db).clamp(0.0, 1.0);
            self.bands[band] = self.bands[band] * self.smoothing + level * (1.0 - self.smoothing);
        }
        if peak_power < 1e-10 {
            self.peak_hz = 0.0;
        } else {
            let magnitude = |bin: usize| {
                (self.real[bin] * self.real[bin] + self.imag[bin] * self.imag[bin]).sqrt()
            };
            let offset = if peak_bin > 1 && peak_bin < FFT_SIZE / 2 {
                let left = magnitude(peak_bin - 1);
                let center = magnitude(peak_bin);
                let right = magnitude(peak_bin + 1);
                let denominator = left - 2.0 * center + right;
                if denominator.abs() > 1e-9 {
                    (0.5 * (left - right) / denominator).clamp(-0.5, 0.5)
                } else {
                    0.0
                }
            } else {
                0.0
            };
            self.peak_hz = (peak_bin as f32 + offset) * self.sample_rate / FFT_SIZE as f32;
        }
    }
}

pub struct OutputSpectrum {
    fft: Box<OutputFft>,
    scope_l: [f32; SCOPE_SAMPLES],
    scope_r: [f32; SCOPE_SAMPLES],
    scope_write: usize,
    sample_rate: f32,
}
impl OutputSpectrum {
    pub fn prepare(sample_rate: f32) -> Self {
        Self {
            fft: Box::new(OutputFft::new(sample_rate, 0.65, -72.0)),
            scope_l: [0.0; SCOPE_SAMPLES],
            scope_r: [0.0; SCOPE_SAMPLES],
            scope_write: 0,
            sample_rate,
        }
    }
    pub fn process(&mut self, channels: [&[f32]; 2], mailbox: &SpectrumMailbox) {
        let mut peak = 0.0f32;
        for (&left, &right) in channels[0].iter().zip(channels[1]) {
            let l = if left.is_finite() { left } else { 0.0 };
            let r = if right.is_finite() { right } else { 0.0 };
            let mono = (l + r) * 0.5;
            peak = peak.max(l.abs()).max(r.abs());
            self.scope_l[self.scope_write] = l;
            self.scope_r[self.scope_write] = r;
            self.scope_write = (self.scope_write + 1) % SCOPE_SAMPLES;
            self.fft.push_sample(mono);
        }
        mailbox.sequence.fetch_add(1, Ordering::SeqCst);
        for (band, value) in mailbox.values.iter().enumerate() {
            value.store(
                self.fft.meter(band).unwrap_or(0.0).to_bits(),
                Ordering::SeqCst,
            );
        }
        for i in 0..SCOPE_SAMPLES {
            let idx = (self.scope_write + i) % SCOPE_SAMPLES;
            mailbox.waveform[i].store(self.scope_l[idx].to_bits(), Ordering::SeqCst);
            mailbox.waveform_r[i].store(self.scope_r[idx].to_bits(), Ordering::SeqCst);
        }
        mailbox.peak.store(peak.to_bits(), Ordering::SeqCst);
        mailbox
            .sample_rate
            .store(self.sample_rate.to_bits(), Ordering::SeqCst);
        mailbox.sequence.fetch_add(1, Ordering::SeqCst);
    }
}

pub struct SpectrumMailbox {
    sequence: AtomicU32,
    values: [AtomicU32; FFT_BANDS + 1],
    waveform: [AtomicU32; SCOPE_SAMPLES],
    waveform_r: [AtomicU32; SCOPE_SAMPLES],
    peak: AtomicU32,
    sample_rate: AtomicU32,
}
pub struct SpectrumSnapshot {
    pub bands: [f32; FFT_BANDS],
    pub waveform: [f32; SCOPE_SAMPLES],
    pub waveform_r: [f32; SCOPE_SAMPLES],
    pub peak: f32,
    pub peak_hz: f32,
    pub sample_rate: f32,
}
impl SpectrumMailbox {
    pub fn new() -> Self {
        Self {
            sequence: AtomicU32::new(0),
            values: std::array::from_fn(|_| AtomicU32::new(0)),
            waveform: std::array::from_fn(|_| AtomicU32::new(0)),
            waveform_r: std::array::from_fn(|_| AtomicU32::new(0)),
            peak: AtomicU32::new(0),
            sample_rate: AtomicU32::new(0),
        }
    }
    /// Reader never blocks; skip a UI frame if the writer overlaps all attempts.
    pub fn snapshot(&self) -> Option<SpectrumSnapshot> {
        for _ in 0..3 {
            let before = self.sequence.load(Ordering::SeqCst);
            if !before.is_multiple_of(2) {
                continue;
            }
            let bands =
                std::array::from_fn(|i| f32::from_bits(self.values[i].load(Ordering::SeqCst)));
            let waveform =
                std::array::from_fn(|i| f32::from_bits(self.waveform[i].load(Ordering::SeqCst)));
            let waveform_r =
                std::array::from_fn(|i| f32::from_bits(self.waveform_r[i].load(Ordering::SeqCst)));
            let peak = f32::from_bits(self.peak.load(Ordering::SeqCst));
            let peak_hz = f32::from_bits(self.values[FFT_BANDS].load(Ordering::SeqCst));
            let sample_rate = f32::from_bits(self.sample_rate.load(Ordering::SeqCst));
            if before == self.sequence.load(Ordering::SeqCst) {
                return Some(SpectrumSnapshot {
                    bands,
                    waveform,
                    waveform_r,
                    peak,
                    peak_hz,
                    sample_rate,
                });
            }
        }
        None
    }
}
impl Default for SpectrumMailbox {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn output_tap_resolves_pitch_and_clears_after_silence() {
        let mut tap = OutputSpectrum::prepare(48_000.0);
        let mailbox = SpectrumMailbox::new();
        let tone: Vec<_> = (0..8192)
            .map(|i| (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * 0.2)
            .collect();
        tap.process([&tone, &tone], &mailbox);
        let result = mailbox.snapshot().unwrap();
        assert!((result.peak_hz - 440.0).abs() < 5.0);
        assert!(result.bands.iter().any(|v| *v > 0.7));
        let silence = [0.0; 8192];
        for _ in 0..4 {
            tap.process([&silence, &silence], &mailbox);
        }
        let silent = mailbox.snapshot().unwrap();
        assert_eq!(silent.peak_hz, 0.0);
        assert!(silent.bands.iter().all(|v| *v < 0.001));
    }
}
