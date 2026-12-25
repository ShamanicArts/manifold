//! Power-of-two delay rings with O(1) clearing.
//!
//! Every delay-based node in this pack shares the same two problems: a reset or
//! a sleep must not `fill` megabytes inside an audio callback, and a fractional
//! read must not cost four separate masked lookups. [`Clock`] solves the first
//! (history older than the last clear reads as silence), [`Ring`] the second
//! (three mirrored guard samples make every 4-point window contiguous).

/// Samples one block operation may read ahead of the shared clock.
pub const MAX_CHUNK: usize = 32;

/// Shared write position for one or more [`Ring`]s written in lock-step.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    write: usize,
    /// Samples written since the last [`Clock::clear`].
    live: usize,
}

impl Clock {
    #[inline(always)]
    pub fn advance(&mut self, samples: usize) {
        self.write = self.write.wrapping_add(samples);
        self.live = self.live.saturating_add(samples);
    }

    /// Forget all history in O(1). Call [`Ring::seal`] on every ring that shares
    /// this clock so interpolation across the seam sees silence.
    #[inline]
    pub fn clear(&mut self) {
        self.write = 0;
        self.live = 0;
    }
}

/// 4-point Catmull-Rom weights, oldest sample first. `t` is the position between
/// the two middle samples, measured from the older one.
#[inline(always)]
pub fn cubic_weights(t: f32) -> [f32; 4] {
    let t2 = t * t;
    [
        t * (-0.5 + t * (1.0 - 0.5 * t)),
        1.0 + t2 * (1.5 * t - 2.5),
        t * (0.5 + t * (2.0 - 1.5 * t)),
        t2 * (0.5 * t - 0.5),
    ]
}

/// A delay whose integer offset and interpolation weights are already resolved.
#[derive(Clone, Copy, Debug)]
pub struct FixedTap {
    whole: usize,
    weights: [f32; 4],
}

impl FixedTap {
    /// `delay` in samples, at least 2.
    pub fn new(delay: f32) -> Self {
        let delay = delay.max(2.0);
        let whole = delay as usize;
        Self {
            whole,
            weights: cubic_weights(1.0 - (delay - whole as f32)),
        }
    }
}

pub struct Ring {
    buf: Vec<f32>,
    mask: usize,
}

impl Ring {
    const GUARD: usize = 3;

    /// Room for reads up to `max_delay` samples behind the clock.
    pub fn new(max_delay: usize) -> Self {
        let capacity = (max_delay + 4 + MAX_CHUNK).next_power_of_two().max(64);
        Self {
            buf: vec![0.0; capacity + Self::GUARD],
            mask: capacity - 1,
        }
    }

    pub fn capacity(&self) -> usize {
        self.mask + 1
    }

    /// Copy delay history from another ring of identical size with zero heap allocation.
    pub fn copy_state_from(&mut self, other: &Self) {
        if self.buf.len() == other.buf.len() && self.mask == other.mask {
            self.buf.copy_from_slice(&other.buf);
        }
    }

    /// Longest delay [`Ring::read`] accepts.
    #[inline(always)]
    pub fn max_delay(&self) -> f32 {
        (self.mask + 1 - 4 - MAX_CHUNK) as f32
    }

    /// Silence the samples an interpolated read can touch across a cleared clock.
    pub fn seal(&mut self, clock: Clock) {
        for back in 1..=3 {
            self.store(clock.write.wrapping_sub(back), 0.0);
        }
    }

    #[inline(always)]
    fn store(&mut self, at: usize, value: f32) {
        let index = at & self.mask;
        self.buf[index] = value;
        if index < Self::GUARD {
            let mirror = self.mask + 1 + index;
            self.buf[mirror] = value;
        }
    }

    /// Write the sample at the clock's position. Runaway and non-finite values
    /// are dropped so one bad input cannot poison a feedback loop.
    #[inline(always)]
    pub fn put(&mut self, clock: Clock, value: f32) {
        self.store(clock.write, if value.abs() < 1.0e6 { value } else { 0.0 });
    }

    /// Write consecutive samples starting at the clock's position.
    #[inline]
    pub fn put_block(&mut self, clock: Clock, values: &[f32]) {
        let start = clock.write & self.mask;
        let end = start + values.len();
        if start >= Self::GUARD && end <= self.mask + 1 {
            for (slot, &value) in self.buf[start..end].iter_mut().zip(values) {
                *slot = if value.abs() < 1.0e6 { value } else { 0.0 };
            }
        } else {
            for (offset, &value) in values.iter().enumerate() {
                let value = if value.abs() < 1.0e6 { value } else { 0.0 };
                self.store(clock.write.wrapping_add(offset), value);
            }
        }
    }

    /// `whole` samples behind the clock (`1` is the most recent write).
    #[inline(always)]
    pub fn read_int(&self, clock: Clock, whole: usize) -> f32 {
        if whole > clock.live {
            return 0.0;
        }
        self.buf[clock.write.wrapping_sub(whole) & self.mask]
    }

    #[inline(always)]
    fn window(&self, write: usize, whole: usize) -> [f32; 4] {
        let start = write.wrapping_sub(whole + 2) & self.mask;
        let window = &self.buf[start..start + 4];
        [window[0], window[1], window[2], window[3]]
    }

    /// Catmull-Rom read `delay` samples behind the clock, before the current
    /// sample is written. Delays between one and two samples interpolate linearly
    /// because their newest neighbour does not exist yet.
    #[inline(always)]
    pub fn read(&self, clock: Clock, delay: f32) -> f32 {
        let delay = delay.clamp(1.0, self.max_delay());
        let whole = delay as usize;
        if whole > clock.live {
            return 0.0;
        }
        let fraction = delay - whole as f32;
        if whole < 2 {
            let newer = self.read_int(clock, 1);
            return newer + (self.read_int(clock, 2) - newer) * fraction;
        }
        let x = self.window(clock.write, whole);
        let w = cubic_weights(1.0 - fraction);
        x[0] * w[0] + x[1] * w[1] + x[2] * w[2] + x[3] * w[3]
    }

    /// Read `out.len()` consecutive samples while the delay glides linearly from
    /// `delay` by `step` per sample. The whole glide must stay at or above
    /// `out.len() + 2` samples unless the block has already been written.
    ///
    /// The whole-sample part of a slow glide rarely changes, so the block splits
    /// into a few runs that read contiguous memory and vectorise.
    #[inline]
    pub fn read_glide(&self, clock: Clock, delay: f32, step: f32, out: &mut [f32]) {
        let max = self.max_delay();
        let capacity = self.mask + 1;
        let frames = out.len();
        let mut at = 0;
        while at < frames {
            let d = (delay + step * at as f32).clamp(2.0, max);
            let whole = d as usize;
            let fraction = d - whole as f32;
            // Samples left before the glide crosses into the next whole delay.
            let room = if step > 0.0 {
                (1.0 - fraction) / step
            } else if step < 0.0 {
                fraction / -step
            } else {
                frames as f32
            };
            let mut run = (room as usize + 1).min(frames - at);
            let live = clock.live + at;
            if whole > live {
                run = run.min(whole - live);
                out[at..at + run].fill(0.0);
                at += run;
                continue;
            }
            let start = clock.write.wrapping_add(at).wrapping_sub(whole + 2) & self.mask;
            run = run.min(capacity - start);
            let source = &self.buf[start..start + run + 3];
            let target = &mut out[at..at + run];
            let (x0, x1) = (&source[..run], &source[1..run + 1]);
            let (x2, x3) = (&source[2..run + 2], &source[3..run + 3]);
            let first = 1.0 - fraction;
            for i in 0..run {
                let w = cubic_weights(first - step * i as i32 as f32);
                target[i] = x0[i] * w[0] + x1[i] * w[1] + x2[i] * w[2] + x3[i] * w[3];
            }
            at += run;
        }
    }

    /// Add `gain` times a settled tap to every sample of `out`.
    #[inline]
    pub fn accumulate_tap(&self, clock: Clock, tap: &FixedTap, gain: f32, out: &mut [f32]) {
        let frames = out.len();
        let start = clock.write.wrapping_sub(tap.whole + 2) & self.mask;
        let w = tap.weights.map(|weight| weight * gain);
        if tap.whole <= clock.live && start + frames + 3 <= self.buf.len() {
            let source = &self.buf[start..start + frames + 3];
            for (sample, x) in out.iter_mut().zip(source.windows(4)) {
                *sample += x[0] * w[0] + x[1] * w[1] + x[2] * w[2] + x[3] * w[3];
            }
            return;
        }
        for (offset, sample) in out.iter_mut().enumerate() {
            if tap.whole <= clock.live + offset {
                let x = self.window(clock.write.wrapping_add(offset), tap.whole);
                *sample += x[0] * w[0] + x[1] * w[1] + x[2] * w[2] + x[3] * w[3];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(ring: &mut Ring, clock: &mut Clock, samples: usize, value: impl Fn(usize) -> f32) {
        for i in 0..samples {
            ring.put(*clock, value(i));
            clock.advance(1);
        }
    }

    #[test]
    fn reads_land_on_the_requested_delay_across_the_wrap() {
        let mut ring = Ring::new(50);
        let mut clock = Clock::default();
        let wave = |i: usize| (i as f32 * 0.11).sin();
        fill(&mut ring, &mut clock, 1000, wave);
        for delay in 1..50usize {
            assert_eq!(ring.read_int(clock, delay), wave(1000 - delay));
            assert!((ring.read(clock, delay as f32) - wave(1000 - delay)).abs() < 1e-6);
            let between = ((1000.0 - delay as f32 - 0.5) * 0.11).sin();
            let tolerance = if delay < 2 { 2e-3 } else { 1e-4 };
            assert!((ring.read(clock, delay as f32 + 0.5) - between).abs() < tolerance);
        }
    }

    #[test]
    fn block_reads_match_single_reads() {
        let mut ring = Ring::new(200);
        let mut clock = Clock::default();
        fill(&mut ring, &mut clock, 777, |i| (i as f32 * 0.37).sin());
        let mut glide = [0.0; MAX_CHUNK];
        let mut settled = [0.0; MAX_CHUNK];
        ring.read_glide(clock, 100.3, 0.01, &mut glide);
        ring.accumulate_tap(clock, &FixedTap::new(64.7), 0.5, &mut settled);
        for i in 0..MAX_CHUNK {
            assert!((glide[i] - ring.read(clock, 100.3 + 0.01 * i as f32)).abs() < 1e-4);
            assert!((settled[i] - 0.5 * ring.read(clock, 64.7)).abs() < 1e-6);
            ring.put(clock, 0.0);
            clock.advance(1);
        }
    }

    #[test]
    fn glides_in_both_directions_follow_single_reads() {
        let mut ring = Ring::new(400);
        let mut clock = Clock::default();
        fill(&mut ring, &mut clock, 2000, |i| (i as f32 * 0.29).sin());
        for step in [-0.9, -0.13, -0.002, 0.0, 0.004, 0.4, 1.7] {
            for phase in 0..40 {
                let delay = 150.0 + phase as f32 * 0.37;
                let mut out = [0.0; MAX_CHUNK];
                ring.read_glide(clock, delay, step, &mut out);
                let mut later = clock;
                for (i, &got) in out.iter().enumerate() {
                    let wanted = ring.read(later, delay + step * i as f32);
                    assert!(
                        (got - wanted).abs() < 1e-3,
                        "step {step}: {got} vs {wanted}"
                    );
                    later.advance(1);
                }
            }
            ring.put(clock, 0.2);
            clock.advance(1);
        }
    }

    #[test]
    fn cleared_history_is_silent_and_new_history_is_not() {
        let mut ring = Ring::new(100);
        let mut clock = Clock::default();
        fill(&mut ring, &mut clock, 300, |_| 1.0);
        clock.clear();
        ring.seal(clock);
        for age in 0..100 {
            for delay in 1..100 {
                let expected = if delay == age { 0.5 } else { 0.0 };
                assert_eq!(ring.read_int(clock, delay), expected);
                assert_eq!(ring.read(clock, delay as f32), expected);
            }
            ring.put(clock, if age == 0 { 0.5 } else { 0.0 });
            clock.advance(1);
        }
    }
}
