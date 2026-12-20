//! Waveform-aligned varispeed reader: the pitch-shifting core behind
//! `pitchShifter` and `shimmer`.
//!
//! One read head glides through a delay ring at the pitch ratio. Before it runs
//! out of road a second head takes over. Instead of landing wherever the window
//! happens to end, the new head searches for the spot where the recent waveform
//! best matches what the old head is playing, so a sustained note continues in
//! phase through the crossfade instead of beating against itself.

use crate::ring::{Clock, Ring};

/// Rate of the decimated mono signal used for the coarse alignment search.
const SEARCH_RATE: f32 = 6000.0;
/// Half-width of the coarse search: 12 ms, so the full span covers one period of 42 Hz.
const SEARCH_REACH: usize = 72;
/// Waveform length compared for every candidate: 20 ms.
const MATCH_POINTS: usize = 120;
const CANDIDATES: usize = 2 * SEARCH_REACH + 1;
const FINE_POINTS: usize = 64;

#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0f32; 8];
    for (x, y) in a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0.iter()) {
        for lane in 0..8 {
            lanes[lane] += x[lane] * y[lane];
        }
    }
    lanes.iter().sum()
}

/// Normalised similarity in `-1..=1`; silence matches nothing.
#[inline]
fn similarity(reference: &[f32], reference_energy: f32, candidate: &[f32]) -> f32 {
    let energy = reference_energy * dot(candidate, candidate);
    if energy <= 1.0e-18 {
        0.0
    } else {
        dot(reference, candidate) / energy.sqrt()
    }
}

pub struct Splicer {
    decimation: usize,
    reach: f32,
    /// Decimated mono history for the coarse search.
    coarse: Vec<f32>,
    coarse_write: usize,
    partial: f32,
    partial_count: usize,
    lead: f32,
    previous: f32,
    /// Samples since the last splice.
    age: f32,
    fade: f32,
    fade_step: f32,
    /// How alike the two heads were at the splice, for level-true crossfades.
    match_quality: f32,
    placed: bool,
}

impl Splicer {
    pub fn new(sample_rate: f32, max_delay: usize) -> Self {
        let decimation = ((sample_rate / SEARCH_RATE).round() as usize).max(1);
        let points = max_delay / decimation + CANDIDATES + MATCH_POINTS + 8;
        Self {
            decimation,
            reach: (SEARCH_REACH * decimation) as f32,
            coarse: vec![0.0; points.next_power_of_two()],
            coarse_write: 0,
            partial: 0.0,
            partial_count: 0,
            lead: 0.0,
            previous: 0.0,
            age: 0.0,
            fade: 1.0,
            fade_step: 0.0,
            match_quality: 0.0,
            placed: false,
        }
    }

    /// Longest delay a splicer may ask of its ring.
    pub fn headroom(sample_rate: f32, max_window: f32, max_ratio: f32, max_base: f32) -> usize {
        let travel = (max_ratio - 1.0).max(1.0) * max_window * 0.75;
        (max_base.max(travel) + travel + sample_rate * 0.05) as usize
    }

    pub fn reset(&mut self) {
        self.coarse.fill(0.0);
        self.coarse_write = 0;
        self.partial = 0.0;
        self.partial_count = 0;
        self.age = 0.0;
        self.fade = 1.0;
        self.placed = false;
    }

    /// Record the mono sum of the sample about to be written to the rings.
    #[inline(always)]
    pub fn feed(&mut self, mono: f32) {
        self.partial += mono;
        self.partial_count += 1;
        if self.partial_count == self.decimation {
            let mask = self.coarse.len() - 1;
            self.coarse[self.coarse_write & mask] = self.partial;
            self.coarse_write = self.coarse_write.wrapping_add(1);
            self.partial = 0.0;
            self.partial_count = 0;
        }
    }

    /// Next stereo sample at `ratio` times the original speed. `window` is the
    /// time between splices times two; `base_delay` is where heads aim to start.
    #[inline(always)]
    pub fn read(
        &mut self,
        rings: &[Ring; 2],
        clock: Clock,
        ratio: f32,
        window: f32,
        base_delay: f32,
    ) -> [f32; 2] {
        let hold = window * 0.5;
        let fade_length = window * 0.18;
        let drift = 1.0 - ratio;
        // A rising head needs enough road for one full segment plus its fade-out.
        let road = (-drift).max(0.0) * (hold + fade_length) + 4.0;
        let start = base_delay
            .max(road + self.reach)
            .min(rings[0].max_delay() - self.reach - 1.0);
        if !self.placed {
            self.placed = true;
            self.lead = start;
            self.age = 0.0;
            self.fade = 1.0;
        } else if self.fade >= 1.0 {
            let out_of_road = self.lead < (-drift).max(0.0) * fade_length + 3.0;
            let settled = drift.abs() < 1.0e-5 && (self.lead - start).abs() < self.reach;
            if out_of_road || (self.age >= hold && !settled) {
                self.splice(rings, clock, start);
                self.fade = 0.0;
                self.fade_step = 1.0 / fade_length.max(8.0);
                self.age = 0.0;
            }
        }
        let lead = [
            rings[0].read(clock, self.lead),
            rings[1].read(clock, self.lead),
        ];
        self.lead += drift;
        self.age += 1.0;
        if self.fade >= 1.0 {
            return lead;
        }
        let old = [
            rings[0].read(clock, self.previous),
            rings[1].read(clock, self.previous),
        ];
        self.previous += drift;
        self.fade += self.fade_step;
        let t = self.fade.min(1.0);
        let rise = t * t * (3.0 - 2.0 * t);
        let fall = 1.0 - rise;
        // Constant loudness whether the two heads agree (tones) or not (noise).
        let power = rise * rise + fall * fall + 2.0 * rise * fall * self.match_quality;
        let level = 1.0 / power.max(0.25).sqrt();
        [
            (lead[0] * rise + old[0] * fall) * level,
            (lead[1] * rise + old[1] * fall) * level,
        ]
    }

    /// Place the next head near `start`, phase-aligned with the current one.
    fn splice(&mut self, rings: &[Ring; 2], clock: Clock, start: f32) {
        self.previous = self.lead;
        let step = self.decimation as f32;
        let mask = self.coarse.len() - 1;
        let pending = self.partial_count as f32;
        // Coarse bins counted back from the newest complete one.
        let bins_back = |delay: f32| (((delay - pending) / step).max(0.0)) as usize;
        let load = |newest_back: usize, out: &mut [f32]| {
            let first = self
                .coarse_write
                .wrapping_sub(newest_back + out.len())
                .wrapping_sub(1);
            for (offset, slot) in out.iter_mut().enumerate() {
                *slot = self.coarse[first.wrapping_add(offset + 1) & mask];
            }
        };
        let mut reference = [0.0f32; MATCH_POINTS];
        let reference_back = bins_back(self.lead);
        load(reference_back, &mut reference);
        let energy = dot(&reference, &reference);
        if energy <= 1.0e-12 {
            self.lead = start;
            self.match_quality = 0.0;
            return;
        }
        let nearest = bins_back(start).saturating_sub(SEARCH_REACH);
        let mut field = [0.0f32; MATCH_POINTS + CANDIDATES - 1];
        load(nearest, &mut field);
        let mut best = (f32::MIN, SEARCH_REACH);
        for candidate in 0..CANDIDATES {
            // Offset 0 in `field` is the oldest candidate.
            let score = similarity(
                &reference,
                energy,
                &field[candidate..candidate + MATCH_POINTS],
            );
            if score > best.0 {
                best = (score, CANDIDATES - 1 - candidate);
            }
        }
        let coarse_back = nearest + best.1;
        let aligned = self.lead + (coarse_back as f32 - reference_back as f32) * step;
        let (delay, quality) = self.refine(rings, clock, aligned);
        self.lead = delay;
        self.match_quality = quality.clamp(0.0, 1.0);
    }

    /// Full-rate search within one coarse bin either side of `aligned`.
    fn refine(&self, rings: &[Ring; 2], clock: Clock, aligned: f32) -> (f32, f32) {
        let reach = self.decimation.min(32);
        let mono = |delay: usize| rings[0].read_int(clock, delay) + rings[1].read_int(clock, delay);
        let mut reference = [0.0f32; FINE_POINTS];
        let reference_at = (self.lead as usize).max(1);
        for (offset, slot) in reference.iter_mut().enumerate() {
            *slot = mono(reference_at + 2 * offset);
        }
        let energy = dot(&reference, &reference);
        let fraction = self.lead - reference_at as f32;
        let centre = ((aligned - fraction).round() as usize).max(reach + 2);
        let mut best = (f32::MIN, centre);
        for at in centre - reach..=centre + reach {
            let mut candidate = [0.0f32; FINE_POINTS];
            for (offset, slot) in candidate.iter_mut().enumerate() {
                *slot = mono(at + 2 * offset);
            }
            let score = similarity(&reference, energy, &candidate);
            if score > best.0 {
                best = (score, at);
            }
        }
        (best.1 as f32 + fraction, best.0)
    }
}

/// Fourth-order Butterworth low-pass that keeps upward shifts from folding
/// content past Nyquist.
pub struct BandLimiter {
    sample_rate: f32,
    ratio: f32,
    stages: [([f32; 3], [[f32; 2]; 2]); 2],
}

impl BandLimiter {
    pub fn new(sample_rate: f32) -> Self {
        let mut limiter = Self {
            sample_rate,
            ratio: f32::NAN,
            stages: [([0.0; 3], [[0.0; 2]; 2]); 2],
        };
        limiter.set_ratio(1.0);
        limiter
    }

    pub fn reset(&mut self) {
        for stage in &mut self.stages {
            stage.1 = [[0.0; 2]; 2];
        }
    }

    /// Retune for a playback speed. Cheap enough to call once per block.
    pub fn set_ratio(&mut self, ratio: f32) {
        if (ratio - self.ratio).abs() < 1.0e-4 {
            return;
        }
        self.ratio = ratio;
        let cutoff = (0.43 / ratio.max(1.0)).min(0.40) * self.sample_rate;
        let g = (std::f32::consts::PI * cutoff / self.sample_rate).tan();
        for (stage, damping) in self.stages.iter_mut().zip([1.847_759, 0.765_366_9]) {
            let a1 = 1.0 / (1.0 + g * (g + damping));
            stage.0 = [a1, g * a1, g * g * a1];
        }
    }

    #[inline(always)]
    pub fn process(&mut self, channel: usize, x: f32) -> f32 {
        let mut y = x;
        for (a, states) in &mut self.stages {
            let state = &mut states[channel];
            let v3 = y - state[1];
            let v1 = a[0] * state[0] + a[1] * v3;
            let v2 = state[1] + a[1] * state[0] + a[2] * v3;
            state[0] = 2.0 * v1 - state[0];
            state[1] = 2.0 * v2 - state[1];
            y = v2;
        }
        y
    }
}
