//! Blockwise eight-line feedback delay network shared by `fdnTank` and `reverb`.
//!
//! Every line is longer than [`CHUNK`] samples, so a whole chunk can be read,
//! scattered, damped and written back before any of it is needed again. Working
//! on rows of samples instead of one sample at a time keeps the matrix stage in
//! straight vector loops.

use crate::ring::{Clock, MAX_CHUNK, Ring};
use manifold_node::simd::Simd4;

pub const LINES: usize = 8;
pub const CHUNK: usize = MAX_CHUNK;
/// Shortest delay that stays clear of the chunk being written.
pub const MIN_DELAY: f32 = (CHUNK + 3) as f32;

pub type Row = [f32; CHUNK];
pub type Rows = [Row; LINES];

pub const SILENT_ROWS: Rows = [[0.0; CHUNK]; LINES];

/// Signs that spread a stereo input evenly over the lines: even lines carry the
/// left channel, odd lines the right. Chosen so no line combination cancels.
pub const LEFT_SIGNS: [f32; 4] = [1.0, 1.0, 1.0, -1.0];
pub const RIGHT_SIGNS: [f32; 4] = [1.0, -1.0, 1.0, 1.0];

pub struct DelayBank {
    lines: [Ring; LINES],
    clock: Clock,
    /// Delay each line had reached at the end of the previous chunk.
    delays: [f32; LINES],
}

impl DelayBank {
    pub fn new(longest: [f32; LINES]) -> Self {
        Self {
            lines: longest.map(|samples| Ring::new(samples.ceil() as usize + CHUNK)),
            clock: Clock::default(),
            delays: [f32::NAN; LINES],
        }
    }

    pub fn clear(&mut self) {
        self.clock.clear();
        for line in &mut self.lines {
            line.seal(self.clock);
        }
        self.delays = [f32::NAN; LINES];
    }

    pub fn same_shape(&self, other: &Self) -> bool {
        self.lines
            .iter()
            .zip(&other.lines)
            .all(|(a, b)| a.capacity() == b.capacity())
    }

    /// Copy delay lines and clock state from another bank of identical shape with zero allocation.
    pub fn copy_state_from(&mut self, other: &Self) {
        if !self.same_shape(other) {
            return;
        }
        for (dst, src) in self.lines.iter_mut().zip(&other.lines) {
            dst.copy_state_from(src);
        }
        self.clock = other.clock;
        self.delays = other.delays;
    }

    /// Read the next `frames` samples of every line, gliding to `delays`.
    #[inline]
    pub fn read(&mut self, delays: [f32; LINES], frames: usize, rows: &mut Rows) {
        let per_frame = 1.0 / frames as f32;
        for (index, row) in rows.iter_mut().enumerate() {
            let goal = delays[index].max(MIN_DELAY);
            let from = if self.delays[index].is_nan() {
                goal
            } else {
                self.delays[index]
            };
            let step = (goal - from) * per_frame;
            self.lines[index].read_glide(self.clock, from, step, &mut row[..frames]);
            self.delays[index] = goal;
        }
    }

    /// Write one chunk into every line and move on.
    #[inline]
    pub fn write(&mut self, rows: &Rows, frames: usize) {
        for (line, row) in self.lines.iter_mut().zip(rows) {
            line.put_block(self.clock, &row[..frames]);
        }
        self.clock.advance(frames);
    }
}

#[inline(always)]
fn butterfly(rows: &mut Rows, a: usize, b: usize) {
    let [first, second] = rows.get_disjoint_mut([a, b]).unwrap();
    for (x, y) in first
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(second.as_chunks_mut::<4>().0.iter_mut())
    {
        let vx = Simd4::load(x);
        let vy = Simd4::load(y);
        (vx + vy).store(x);
        (vx - vy).store(y);
    }
}

#[inline(always)]
fn scale(rows: &mut Rows, gain: f32) {
    let g = Simd4::splat(gain);
    for row in rows {
        for chunk in row.as_chunks_mut::<4>().0 {
            (Simd4::load(chunk) * g).store(chunk);
        }
    }
}

/// Orthonormal 8x8 Walsh-Hadamard transform.
#[inline]
pub fn scatter_hadamard(rows: &mut Rows) {
    for (a, b) in [(0, 1), (2, 3), (4, 5), (6, 7)] {
        butterfly(rows, a, b);
    }
    for (a, b) in [(0, 2), (1, 3), (4, 6), (5, 7)] {
        butterfly(rows, a, b);
    }
    for (a, b) in [(0, 4), (1, 5), (2, 6), (3, 7)] {
        butterfly(rows, a, b);
    }
    scale(rows, std::f32::consts::FRAC_1_SQRT_2 * 0.5);
}

/// Orthonormal Householder reflection, negated for warmth.
#[inline]
pub fn scatter_householder(rows: &mut Rows) {
    let mut sum: Row = [0.0; CHUNK];
    for row in rows.iter() {
        for (total, sample) in sum
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(row.as_chunks::<4>().0)
        {
            (Simd4::load(total) + Simd4::load(sample)).store(total);
        }
    }
    let quarter = Simd4::splat(0.25);
    for row in rows {
        for (sample, total) in row
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(sum.as_chunks::<4>().0)
        {
            (quarter * Simd4::load(total) - Simd4::load(sample)).store(sample);
        }
    }
}

/// Figure-8 plate: two orthonormal 4x4 tanks cross-coupled by 45 degree rotations.
#[inline]
pub fn scatter_plate(rows: &mut Rows) {
    for (a, b) in [(0, 2), (4, 6), (1, 3), (5, 7)] {
        butterfly(rows, a, b);
    }
    for (a, b) in [(0, 4), (2, 6), (1, 5), (3, 7)] {
        butterfly(rows, a, b);
    }
    // Pair each output of the even tank with the next output of the odd tank.
    let odd = [rows[1], rows[3], rows[5], rows[7]];
    for (pair, partner) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
        rows[2 * pair + 1] = odd[partner];
        butterfly(rows, 2 * pair, 2 * pair + 1);
    }
    scale(rows, 0.5 * std::f32::consts::FRAC_1_SQRT_2);
}

/// Stereo mix of the line outputs: even lines left, odd lines right.
#[inline]
pub fn collect(rows: &Rows) -> [Row; 2] {
    let mut out = [[0.0; CHUNK]; 2];
    for pair in 0..4 {
        let gl = Simd4::splat(0.5 * LEFT_SIGNS[pair]);
        let gr = Simd4::splat(0.5 * RIGHT_SIGNS[pair]);
        let [out_l, out_r] = &mut out;
        for (dst, src) in out_l
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rows[2 * pair].as_chunks::<4>().0)
        {
            gl.mul_add(Simd4::load(src), Simd4::load(dst)).store(dst);
        }
        for (dst, src) in out_r
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(rows[2 * pair + 1].as_chunks::<4>().0)
        {
            gr.mul_add(Simd4::load(src), Simd4::load(dst)).store(dst);
        }
    }
    out
}

/// Schroeder allpass over an integer delay that may be shorter than a block but
/// never shorter than a chunk.
pub struct BlockAllpass {
    buf: Vec<f32>,
    at: usize,
    /// Samples written since the last clear; older slots read as silence.
    live: usize,
}

impl BlockAllpass {
    pub fn new(length: usize) -> Self {
        Self {
            buf: vec![0.0; length.max(16)],
            at: 0,
            live: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    pub fn clear(&mut self) {
        self.at = 0;
        self.live = 0;
    }

    /// Copy allpass delay history from another instance of identical length with zero allocation.
    pub fn copy_state_from(&mut self, other: &Self) {
        if self.buf.len() == other.buf.len() {
            self.buf.copy_from_slice(&other.buf);
            self.at = other.at;
            self.live = other.live;
        }
    }

    /// Process in place while the coefficient glides from `g` by `step` a sample.
    #[inline]
    pub fn process(&mut self, samples: &mut [f32], mut g: f32, step: f32) {
        let length = self.buf.len();
        if self.live >= length && step == 0.0 {
            let gv = Simd4::splat(g);
            let mut offset = 0;
            while offset < samples.len() {
                let seg = (samples.len() - offset).min(length - self.at);
                let buf_seg = &mut self.buf[self.at..self.at + seg];
                let smp_seg = &mut samples[offset..offset + seg];
                let (b_chunks, b_rem) = buf_seg.as_chunks_mut::<4>();
                let (s_chunks, s_rem) = smp_seg.as_chunks_mut::<4>();
                for (b, s) in b_chunks.iter_mut().zip(s_chunks.iter_mut()) {
                    let delayed = Simd4::load(b);
                    let input = Simd4::load(s);
                    let stored = input - gv * delayed;
                    gv.mul_add(stored, delayed).store(s);
                    stored.store(b);
                }
                for (b, s) in b_rem.iter_mut().zip(s_rem.iter_mut()) {
                    let delayed = *b;
                    let stored = *s - g * delayed;
                    *s = g * stored + delayed;
                    *b = stored;
                }
                self.at += seg;
                if self.at == length {
                    self.at = 0;
                }
                offset += seg;
            }
            return;
        }
        for sample in samples {
            let delayed = if self.live >= length {
                self.buf[self.at]
            } else {
                self.live += 1;
                0.0
            };
            let stored = *sample - g * delayed;
            *sample = g * stored + delayed;
            self.buf[self.at] = stored;
            self.at += 1;
            if self.at == length {
                self.at = 0;
            }
            g += step;
        }
    }
}

/// Slow band-limited noise for organic modulation, in `-1..=1`.
#[derive(Clone, Copy, Debug)]
pub struct Wander {
    seed: u32,
    rng: u32,
    first: f32,
    second: f32,
    start: f32,
    end: f32,
    remaining: usize,
}

impl Wander {
    pub fn new(seed: u32) -> Self {
        let initial = seed | 1;
        Self {
            seed: initial,
            rng: initial,
            first: 0.0,
            second: 0.0,
            start: 0.0,
            end: 0.0,
            remaining: 0,
        }
    }

    pub fn reset(&mut self) {
        self.rng = self.seed;
        self.first = 0.0;
        self.second = 0.0;
        self.start = 0.0;
        self.end = 0.0;
        self.remaining = 0;
    }

    /// Advance in samples. Interpolate within a fixed modulation interval,
    /// so splitting a callback consumes the same draws at the same positions.
    #[inline]
    pub fn advance(&mut self, per_sample: f32, mut frames: usize) -> f32 {
        while frames > 0 {
            if self.remaining == 0 {
                self.start = self.end;
                self.end = self.draw(per_sample);
                self.remaining = CHUNK;
            }
            let count = frames.min(self.remaining);
            self.remaining -= count;
            frames -= count;
        }
        if self.remaining == 0 {
            return self.end;
        }
        let t = (CHUNK - self.remaining) as f32 / CHUNK as f32;
        self.start + t * (self.end - self.start)
    }

    #[inline]
    fn draw(&mut self, per_sample: f32) -> f32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        let frames = CHUNK as f32;
        // One draw per chunk carries the energy of `frames` independent draws.
        let noise = ((x as f32) * (2.0 / u32::MAX as f32) - 1.0) / frames.sqrt();
        let k = (per_sample * frames).min(0.5);
        self.first += (noise - self.first) * k;
        self.second += (self.first - self.second) * k;
        (self.second * 18.0).clamp(-1.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wander_draws_follow_elapsed_samples_across_splits_and_resets() {
        let mut whole = Wander::new(531);
        let mut sliced = whole;
        let mut by_sample = whole;
        for i in 0..8000 {
            let k = 0.0001;
            let count = i % CHUNK + 1;
            let expected = whole.advance(k, count);
            sliced.advance(k, count / 2);
            assert_eq!(sliced.advance(k, count - count / 2), expected);
            for _ in 0..count {
                by_sample.advance(k, 1);
            }
            assert_eq!(by_sample.advance(k, 0), expected);
            if i == 14 {
                // Transfer the partial interval, then continue on the same clock.
                by_sample = whole;
            }
        }
        sliced.reset();
        assert_eq!(
            sliced.advance(0.0001, 15),
            Wander::new(531).advance(0.0001, 15)
        );
    }

    #[test]
    fn every_scattering_matrix_preserves_energy() {
        for (name, scatter) in [
            ("hadamard", scatter_hadamard as fn(&mut Rows)),
            ("householder", scatter_householder),
            ("plate", scatter_plate),
        ] {
            for line in 0..LINES {
                let mut rows = SILENT_ROWS;
                rows[line][3] = 1.0;
                rows[(line + 3) % LINES][3] = -0.5;
                scatter(&mut rows);
                let energy: f32 = rows.iter().map(|row| row[3] * row[3]).sum();
                assert!((energy - 1.25).abs() < 1e-5, "{name} line {line}: {energy}");
            }
        }
    }

    #[test]
    fn allpass_keeps_energy_and_forgets_in_constant_time() {
        let mut allpass = BlockAllpass::new(40);
        let mut energy = 0.0;
        let mut block = [0.0; CHUNK];
        block[0] = 1.0;
        for _ in 0..200 {
            allpass.process(&mut block, 0.6, 0.0);
            energy += block.iter().map(|x| x * x).sum::<f32>();
            block = [0.0; CHUNK];
        }
        assert!((energy - 1.0).abs() < 1e-4);
        block = [1.0; CHUNK];
        allpass.process(&mut block, 0.6, 0.0);
        allpass.clear();
        for _ in 0..4 {
            block = [0.0; CHUNK];
            allpass.process(&mut block, 0.6, 0.0);
            assert_eq!(block, [0.0; CHUNK]);
        }
    }

    #[test]
    fn block_allpass_simd_matches_scalar_reference() {
        let mut ap = BlockAllpass::new(37); // prime non-multiple of 4 to stress wrap + tail
        let mut ref_buf = [0.0f32; 37];
        let mut ref_at = 0usize;
        let mut ref_live = 0usize;
        let g = 0.63f32;

        for blk in 0..12 {
            let mut got: [f32; CHUNK] =
                std::array::from_fn(|i| ((blk * CHUNK + i) as f32 * 0.23).sin() * 0.7);
            let mut expected = got;
            ap.process(&mut got, g, 0.0);
            for s in &mut expected {
                let delayed = if ref_live >= 37 {
                    ref_buf[ref_at]
                } else {
                    ref_live += 1;
                    0.0
                };
                let stored = *s - g * delayed;
                *s = g * stored + delayed;
                ref_buf[ref_at] = stored;
                ref_at = (ref_at + 1) % 37;
            }
            let max_err = got
                .iter()
                .zip(&expected)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(
                max_err < 1e-6,
                "block {blk}: BlockAllpass Simd4 vs scalar max_err={max_err:.2e}"
            );
        }
    }
}
