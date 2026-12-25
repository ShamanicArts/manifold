//! Causal stereo spectral descriptors from one preplanned transform.
//!
//! Measurements arrive at the final sample of a periodic Hann window. Left
//! and right contribute equal *power*, so opposite polarities do not cancel.
//! A valid frame starts the flux history. A gap resets it, including novelty.

use crate::stereo_fft::{StereoFft, StereoSpectrum};
use manifold_node::{CustomNode, CustomProcessCtx};

pub const WINDOW: usize = 2048;
pub const HOP: usize = 512;
pub const DEFAULTS: [f32; 3] = [0.0001, 0.85, 1.0];
const BINS: usize = WINDOW / 2;
const TICK: usize = 6;
const NOVELTY: usize = 8;
pub(crate) const OUTPUTS: [&str; 9] = [
    "centroidHz",
    "spreadHz",
    "rolloffHz",
    "flatness",
    "flux",
    "valid",
    "tick",
    "crest",
    "novelty",
];

pub struct SpectralFeatures {
    fft: StereoFft,
    spectrum: StereoSpectrum,
    samples: [Vec<f32>; 2],
    time: [Vec<f32>; 2],
    window: Vec<f32>,
    power: Vec<f64>,
    previous: Vec<f32>,
    hz_per_bin: f64,
    params: [f32; 3],
    controls: [f32; OUTPUTS.len()],
    write: usize,
    until_tick: usize,
}

impl SpectralFeatures {
    pub fn new(sample_rate: f32) -> Self {
        let stereo = || [vec![0.0; WINDOW], vec![0.0; WINDOW]];
        Self {
            fft: StereoFft::new(WINDOW),
            spectrum: StereoSpectrum::new(WINDOW),
            samples: stereo(),
            time: stereo(),
            window: (0..WINDOW)
                .map(|i| {
                    let phase = std::f64::consts::TAU * i as f64 / WINDOW as f64;
                    (0.5 - 0.5 * phase.cos()) as f32
                })
                .collect(),
            power: vec![0.0; BINS],
            previous: vec![0.0; BINS],
            hz_per_bin: sample_rate as f64 / WINDOW as f64,
            params: DEFAULTS,
            controls: [0.0; OUTPUTS.len()],
            write: 0,
            until_tick: WINDOW,
        }
    }

    // Remove the mean before windowing. Omitting only bin zero would allow
    // a DC offset to open the validity gate through the first Hann side bin.
    fn transform(&mut self) {
        for (ring, time) in self.samples.iter().zip(&mut self.time) {
            let mean = (ring.iter().map(|&v| v as f64).sum::<f64>() / WINDOW as f64) as f32;
            let (past, recent) = ring.split_at(self.write);
            for ((dst, &x), &w) in time
                .iter_mut()
                .zip(recent.iter().chain(past))
                .zip(&self.window)
            {
                *dst = (x - mean) * w;
            }
        }
        let [left, right] = &mut self.time;
        self.fft.forward(left, right, &mut self.spectrum);
    }

    fn measure(&mut self) {
        self.transform();
        let [minimum, rolloff, threshold] = self.params;
        let [_, _, _, _, last_flux, last_valid, ..] = self.controls;
        let mut total = 0.0;
        let mut moment = 0.0;
        let mut peak = 0.0_f64;
        // Positive bins 1..=N/2. Doubling interior bins and averaging the two
        // channels cancel. Nyquist occurs only once. Normalize by the transform
        // length and the periodic Hann sum of squares so total has RMS² units.
        const SCALE: f64 = 8.0 / (3.0 * (WINDOW * WINDOW) as f64);
        for (i, power) in self.power.iter_mut().enumerate() {
            let bin = i + 1;
            let mut p = 0.0;
            for channel in 0..2 {
                let re = self.spectrum.re[channel][bin] as f64;
                let im = self.spectrum.im[channel][bin] as f64;
                p += re * re + im * im;
            }
            p *= if bin == BINS { 0.5 * SCALE } else { SCALE };
            *power = p;
            total += p;
            peak = peak.max(p);
            moment += bin as f64 * p;
        }
        self.controls = [0.0; OUTPUTS.len()];
        self.controls[TICK] = 1.0;
        if !total.is_finite() || total < (minimum as f64).powi(2) {
            return;
        }

        let mean = total / BINS as f64;
        let center = moment / total;
        let mut variance = 0.0;
        let mut sum_log = 0.0;
        let mut cumulative = 0.0;
        let mut edge = 0;
        let mut flux = 0.0;
        for (i, &p) in self.power.iter().enumerate() {
            let bin = i + 1;
            variance += (bin as f64 - center).powi(2) * p;
            cumulative += p;
            if edge == 0 && cumulative >= total * rolloff as f64 {
                edge = bin;
            }
            // A relative floor keeps the flatness ratio independent of gain.
            sum_log += (p / mean).max(1e-12).ln();
            let compressed = (100.0 * p.sqrt() as f32).ln_1p();
            if last_valid > 0.0 {
                flux += (compressed - self.previous[i]).max(0.0);
            }
            self.previous[i] = compressed;
        }
        self.controls = [
            (center * self.hz_per_bin) as f32,
            ((variance / total).sqrt() * self.hz_per_bin) as f32,
            (edge as f64 * self.hz_per_bin) as f32,
            (sum_log / BINS as f64).exp().min(1.0) as f32,
            flux,
            1.0,
            1.0,
            (peak / mean) as f32,
            if last_flux < threshold && flux >= threshold {
                1.0
            } else {
                0.0
            },
        ];
    }

    // A host block need not align with a hop and can contain several ticks.
    // Write constant spans directly into the host buffers without scratch CV.
    fn publish(&self, ctx: &mut CustomProcessCtx<'_>, start: usize, end: usize) {
        if start == end {
            return;
        }
        for (i, &value) in self.controls.iter().enumerate() {
            if let Some(out) = ctx.output_control(i) {
                out[start..end].fill(value);
            }
        }
    }
}

impl CustomNode for SpectralFeatures {
    fn process(&mut self, ctx: &mut CustomProcessCtx<'_>) {
        let Some(channels) = ctx.input_audio(0) else {
            return;
        };
        let frames = ctx.frames();
        let mut start = 0;
        while start < frames {
            let count = self.until_tick.min(frames - start);
            let end = start + count;
            for (ring, src) in self.samples.iter_mut().zip(channels) {
                for (dst, &x) in ring[self.write..self.write + count]
                    .iter_mut()
                    .zip(&src[start..end])
                {
                    *dst = if x.is_finite() {
                        x.clamp(-1e12, 1e12)
                    } else {
                        0.0
                    };
                }
            }
            // WINDOW is a multiple of HOP. Every ring wrap is a tick.
            self.write = (self.write + count) % WINDOW;
            self.until_tick -= count;
            if self.until_tick == 0 {
                self.publish(ctx, start, end - 1);
                self.measure();
                self.publish(ctx, end - 1, end);
                self.controls[TICK] = 0.0;
                self.controls[NOVELTY] = 0.0;
                self.until_tick = HOP;
            } else {
                self.publish(ctx, start, end);
            }
            start = end;
        }
    }

    fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if !value.is_finite() {
            return false;
        }
        match id {
            0 => self.params[0] = value.clamp(1e-6, 1.0),
            1 => self.params[1] = value.clamp(0.01, 1.0),
            2 => self.params[2] = value.clamp(0.001, 4096.0),
            _ => return false,
        }
        true
    }

    fn parameter_target(&self, id: u32) -> Option<f32> {
        self.params.get(id as usize).copied()
    }

    fn reset(&mut self) {
        self.write = 0;
        self.until_tick = WINDOW;
        self.controls.fill(0.0);
        self.previous.fill(0.0);
        // Every sample and every scratch bin is overwritten before the next tick.
    }
}
