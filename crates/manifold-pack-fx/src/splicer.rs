//! Waveform-aligned varispeed reader: the pitch-shifting core behind
//! `pitchShifter` and `shimmer`.
//!
//! One read head glides through a delay ring at the pitch ratio. Before it runs
//! out of road a second head takes over. Instead of landing wherever the window
//! happens to end, the new head searches for the spot where the recent waveform
//! best matches what the old head is playing, so a sustained note continues in
//! phase through the crossfade instead of beating against itself.

use crate::ring::{Clock, Ring};
use manifold_node::simd::Simd4;

/// Rate of the decimated mono signal used for the coarse alignment search.
const SEARCH_RATE: f32 = 6000.0;
/// Half-width of the coarse search: 12 ms, so the full span covers one period of 42 Hz.
const SEARCH_REACH: usize = 72;
/// Waveform length compared for every coarse candidate: 20 ms.
const MATCH_POINTS: usize = 120;
const CANDIDATES: usize = 2 * SEARCH_REACH + 1;
/// Full-rate contiguous samples compared during fine alignment (5.33 ms at 48 kHz).
const FINE_POINTS: usize = 256;
const MAX_FINE_REACH: usize = 16;

#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut acc0 = Simd4::zero();
    let mut acc1 = Simd4::zero();
    let (a_chunks, a_rem) = a.as_chunks::<8>();
    let (b_chunks, b_rem) = b.as_chunks::<8>();
    for (x, y) in a_chunks.iter().zip(b_chunks.iter()) {
        let ax0 = Simd4::load_slice(&x[..4]);
        let ay0 = Simd4::load_slice(&y[..4]);
        let ax1 = Simd4::load_slice(&x[4..]);
        let ay1 = Simd4::load_slice(&y[4..]);
        acc0 = ax0.mul_add(ay0, acc0);
        acc1 = ax1.mul_add(ay1, acc1);
    }
    let mut sum = (acc0 + acc1).hsum();
    for (&x, &y) in a_rem.iter().zip(b_rem.iter()) {
        sum += x * y;
    }
    sum
}

/// Energy-matched WSOLA similarity `2 <r, c> / (||r||^2 + ||c||^2)` in `-1..=1`,
/// paired with true cosine correlation `<r, c> / (||r|| ||c||)` for exact
/// constant-power crossfade compensation.
///
/// Unlike scale-invariant cosine similarity, the energy-matched score penalizes
/// jumping from a quiet decay tail onto a loud transient attack (preventing
/// double-triggers and splice crackles on drums and percussive material).
#[inline]
fn wsola_similarity(reference: &[f32], reference_energy: f32, candidate: &[f32]) -> (f32, f32) {
    let cand_energy = dot(candidate, candidate);
    let total_energy = reference_energy + cand_energy;
    if total_energy <= 1.0e-18 {
        return (0.0, 0.0);
    }
    let cross = dot(reference, candidate);
    let wsola = (2.0 * cross) / total_energy;
    let prod_energy = reference_energy * cand_energy;
    let cosine = if prod_energy <= 1.0e-18 {
        0.0
    } else {
        (cross / prod_energy.sqrt()).clamp(-1.0, 1.0)
    };
    (wsola, cosine)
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
        let travel = (max_ratio - 1.0).max(1.0) * max_window * 0.95;
        (max_base.max(travel) + travel + sample_rate * 0.06) as usize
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

    /// Copy splicer history and head positions from another instance with zero allocation.
    pub fn copy_state_from(&mut self, other: &Self) {
        if self.coarse.len() != other.coarse.len() || self.decimation != other.decimation {
            return;
        }
        self.coarse.copy_from_slice(&other.coarse);
        self.coarse_write = other.coarse_write;
        self.partial = other.partial;
        self.partial_count = other.partial_count;
        self.lead = other.lead;
        self.previous = other.previous;
        self.age = other.age;
        self.fade = other.fade;
        self.fade_step = other.fade_step;
        self.match_quality = other.match_quality;
        self.placed = other.placed;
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
        let hold = window * 0.52;
        let fade_length = (window * 0.24).max(32.0);
        let drift = 1.0 - ratio;
        let max_delay = rings[0].max_delay();
        // A rising head needs enough road for one full segment plus its fade-out;
        // a falling head needs headroom below `max_delay`.
        let up_road = (-drift).max(0.0) * (hold + fade_length) + 4.0;
        let down_room = drift.max(0.0) * (hold + fade_length) + 4.0;
        let min_start = (up_road + self.reach).min(max_delay - 4.0);
        let max_start = (max_delay - down_room - self.reach).max(min_start);
        let start = base_delay.clamp(min_start, max_start);
        if !self.placed {
            self.placed = true;
            self.lead = start;
            self.age = 0.0;
            self.fade = 1.0;
        } else if self.fade >= 1.0 {
            let out_of_road_up = self.lead < (-drift).max(0.0) * fade_length + 4.0;
            let out_of_road_down = self.lead > max_delay - drift.max(0.0) * fade_length - 4.0;
            let settled = drift.abs() < 1.0e-5 && (self.lead - start).abs() < self.reach;
            if out_of_road_up || out_of_road_down || (self.age >= hold && !settled) {
                self.splice(rings, clock, start, ratio, fade_length);
                self.fade = 0.0;
                self.fade_step = 1.0 / fade_length;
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
        // Hann / raised-cosine crossfade (`sin^2(pi/2 * t)`): C1-continuous with
        // minimal sidelobe ripple and exact partition of unity.
        let rise = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
        let fall = 1.0 - rise;
        // Constant loudness whether the two heads agree (tones) or not (polyphonic/noise).
        let power = rise * rise + fall * fall + 2.0 * rise * fall * self.match_quality;
        let level = 1.0 / power.max(0.25).sqrt();
        [
            (lead[0] * rise + old[0] * fall) * level,
            (lead[1] * rise + old[1] * fall) * level,
        ]
    }

    /// Place the next head near `start`, phase- and amplitude-aligned over the
    /// actual upcoming crossfade waveform (Verhelst & Roelands WSOLA).
    fn splice(
        &mut self,
        rings: &[Ring; 2],
        clock: Clock,
        start: f32,
        ratio: f32,
        fade_length: f32,
    ) {
        self.previous = self.lead;
        let drift = 1.0 - ratio;
        let max_delay = rings[0].max_delay();
        let min_safe = ((-drift).max(0.0) * (fade_length + 4.0) + 4.0).min(max_delay - 4.0);
        let max_safe = (max_delay - drift.max(0.0) * (fade_length + 4.0) - 4.0).max(min_safe);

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

        let ref_back = bins_back(self.lead);
        let start_back = bins_back(start);
        let nearest_head = start_back.saturating_sub(SEARCH_REACH);
        // Shift the comparison window forward onto the exact audio that will be
        // crossfaded (`[lead - fade_len * ratio .. lead]`) whenever already buffered.
        let ideal_fwd_bins = ((fade_length * ratio) / step).round() as usize;
        let fwd_bins = ideal_fwd_bins
            .min(MATCH_POINTS)
            .min(ref_back)
            .min(nearest_head);

        let mut reference = [0.0f32; MATCH_POINTS];
        load(ref_back - fwd_bins, &mut reference);
        let energy = dot(&reference, &reference);
        if energy <= 1.0e-12 {
            self.lead = start.clamp(min_safe, max_safe);
            self.match_quality = 0.0;
            return;
        }

        let field_newest = nearest_head - fwd_bins;
        let mut field = [0.0f32; MATCH_POINTS + CANDIDATES - 1];
        load(field_newest, &mut field);
        let mut best_score = f32::MIN;
        let mut best_offset = SEARCH_REACH;
        let mut best_cosine = 0.0f32;
        for candidate in 0..CANDIDATES {
            // Offset 0 in `field` is the oldest candidate.
            let (score, cosine) = wsola_similarity(
                &reference,
                energy,
                &field[candidate..candidate + MATCH_POINTS],
            );
            if score > best_score {
                best_score = score;
                best_offset = CANDIDATES - 1 - candidate;
                best_cosine = cosine;
            }
        }
        let coarse_back = nearest_head + best_offset;
        let aligned =
            (self.lead + (coarse_back as f32 - ref_back as f32) * step).clamp(min_safe, max_safe);
        let (delay, fine_cosine) = self.refine(
            rings,
            clock,
            aligned,
            ratio,
            fade_length,
            min_safe,
            max_safe,
        );
        self.lead = delay.clamp(min_safe, max_safe);
        // Blend coarse-window (20 ms) and fine-window (5.3 ms) cosine correlation so
        // constant-power crossfade normalization stays faithful across the whole fade.
        self.match_quality = (0.65 * best_cosine + 0.35 * fine_cosine).clamp(0.0, 1.0);
    }

    /// Full-rate stride-1 search within one coarse bin either side of `aligned`,
    /// with parabolic sub-sample peak interpolation.
    #[allow(clippy::too_many_arguments)]
    fn refine(
        &self,
        rings: &[Ring; 2],
        clock: Clock,
        aligned: f32,
        ratio: f32,
        fade_length: f32,
        min_safe: f32,
        max_safe: f32,
    ) -> (f32, f32) {
        let reach = self.decimation.min(MAX_FINE_REACH);
        let mono = |delay: usize| rings[0].read_int(clock, delay) + rings[1].read_int(clock, delay);
        let ref_at = (self.lead.floor() as usize).max(2);
        let fraction = (self.lead - ref_at as f32).clamp(0.0, 1.0);
        let max_int = (rings[0].max_delay() as usize).saturating_sub(FINE_POINTS + 2);
        let min_centre = (min_safe.ceil() as usize).max(reach + 2);
        let max_centre = (max_safe.floor() as usize)
            .min(max_int.saturating_sub(reach))
            .max(min_centre);
        let centre = ((aligned - fraction).round() as usize).clamp(min_centre, max_centre);

        // Center the fine 256-sample window forward across the upcoming crossfade seam.
        let ideal_fwd = ((fade_length * ratio).round() as usize).min(FINE_POINTS);
        let max_fwd = ref_at
            .saturating_sub(2)
            .min((centre - reach).saturating_sub(2));
        let fwd = ideal_fwd.min(max_fwd);

        let mut reference = [0.0f32; FINE_POINTS];
        let ref_start = ref_at - fwd;
        for (offset, slot) in reference.iter_mut().enumerate() {
            *slot = mono(ref_start + offset);
        }
        let energy = dot(&reference, &reference);
        if energy <= 1.0e-12 {
            return (aligned, 0.0);
        }

        let count = 2 * reach + 1;
        let mut scores = [f32::MIN; 2 * MAX_FINE_REACH + 1];
        let mut cosines = [0.0f32; 2 * MAX_FINE_REACH + 1];
        let mut best_idx = reach;
        let mut best_score = f32::MIN;
        let mut candidate = [0.0f32; FINE_POINTS];
        for idx in 0..count {
            let at = centre - reach + idx;
            let cand_start = at - fwd;
            for (offset, slot) in candidate.iter_mut().enumerate() {
                *slot = mono(cand_start + offset);
            }
            let (score, cosine) = wsola_similarity(&reference, energy, &candidate);
            scores[idx] = score;
            cosines[idx] = cosine;
            if score > best_score {
                best_score = score;
                best_idx = idx;
            }
        }
        // Parabolic sub-sample refinement around the discrete correlation peak.
        let sub = if best_idx > 0 && best_idx + 1 < count {
            let s_prev = scores[best_idx - 1];
            let s_mid = scores[best_idx];
            let s_next = scores[best_idx + 1];
            let denom = s_prev - 2.0 * s_mid + s_next;
            if denom < -1.0e-6 {
                (0.5 * (s_prev - s_next) / denom).clamp(-0.5, 0.5)
            } else {
                0.0
            }
        } else {
            0.0
        };
        let best_at = (centre - reach + best_idx) as f32;
        (best_at + sub + fraction, cosines[best_idx])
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

    /// Copy band-limiter filter coefficients and states from another instance with zero allocation.
    pub fn copy_state_from(&mut self, other: &Self) {
        if self.sample_rate == other.sample_rate {
            self.ratio = other.ratio;
            self.stages = other.stages;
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
