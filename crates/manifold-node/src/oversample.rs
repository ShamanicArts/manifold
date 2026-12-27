//! Real-time-safe 2x and 4x stereo oversampling for nonlinear kernels.
//!
//! Both oversamplers are cascades of linear-phase half-band FIR filters run in
//! polyphase form. A half-band filter has every even-offset tap zero except the
//! centre tap (exactly 0.5), so one polyphase branch is a pure delay and the
//! other holds only the `K` distinct odd-offset taps. Interpolation and
//! decimation therefore cost `K` multiplies per channel per base-rate sample
//! per stage, and the filters are exactly linear phase.
//!
//! # Filters
//!
//! Taps are designed once at construction with a Kaiser window (no heap):
//!
//! | Stage | Rate | Taps `N = 4K - 1` | Passband | Stopband | Attenuation |
//! |---|---|---|---|---|---|
//! | 1 (2x) | 2 fs | 59 (`K = 15`) | `0.1875 * 2fs` (18 kHz at 48 kHz) | `0.3125 * 2fs` | ~110 dB |
//! | 2 (4x) | 4 fs | 27 (`K = 7`) | `0.09375 * 4fs` | `0.40625 * 4fs` | ~110 dB |
//!
//! Content between `0.375 fs` and `0.5 fs` (18–24 kHz at 48 kHz) is in the
//! transition band: it is preserved partially and may alias back into that
//! same band, never below it.
//!
//! # Latency
//!
//! A linear-phase FIR with centre tap `c = 2K - 1` delays by exactly `c`
//! samples at its own rate.
//!
//! * [`Oversampler2x`]: up `c1` + down `c1` samples at `2 fs` = `c1` = **29**
//!   base-rate samples.
//! * [`Oversampler4x`]: stage 1 up/down `2 * c1` + stage 2 up/down `c2` samples at
//!   `2 fs`, plus one `2 fs` alignment sample that makes the total an integer:
//!   `c1 + (c2 + 1) / 2` = 29 + 7 = **36** base-rate samples.
//!
//! The kernel output therefore lines up with the input exactly
//! [`latency_samples`](Oversampler2x::latency_samples) frames later, which is
//! what host plug-in delay compensation needs.
//!
//! # Real-time discipline
//!
//! The oversamplers stream one base-rate frame at a time through fixed-size
//! inline histories, so [`process_block`](Oversampler2x::process_block) needs
//! no scratch buffer, accepts any block length and never allocates, locks or
//! performs I/O.

/// Largest supported half-band side length `K` (taps per polyphase branch).
const MAX_SIDE: usize = 16;
/// History length for a half-band filter with `MAX_SIDE` side taps.
const MAX_HISTORY: usize = 2 * MAX_SIDE;

const STAGE1_SIDE: usize = 15;
const STAGE1_ATTENUATION_DB: f64 = 110.0;
const STAGE2_SIDE: usize = 7;
const STAGE2_ATTENUATION_DB: f64 = 110.0;
const STAGE3_SIDE: usize = 5;
const STAGE3_ATTENUATION_DB: f64 = 110.0;

/// Zeroth-order modified Bessel function of the first kind, by power series.
fn bessel_i0(x: f64) -> f64 {
    let quarter_x_squared = 0.25 * x * x;
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..64 {
        term *= quarter_x_squared / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

fn kaiser_beta(attenuation_db: f64) -> f64 {
    if attenuation_db > 50.0 {
        0.1102 * (attenuation_db - 8.7)
    } else if attenuation_db >= 21.0 {
        0.5842 * (attenuation_db - 21.0).powf(0.4) + 0.07886 * (attenuation_db - 21.0)
    } else {
        0.0
    }
}

/// The `K` distinct odd-offset taps of a Kaiser-windowed half-band lowpass.
/// `taps[j]` is the tap at offset `±(2j + 1)` from the centre (whose value is
/// exactly 0.5). They are normalised so each polyphase branch has unit DC gain.
#[derive(Clone, Copy)]
struct HalfBandTaps {
    side: usize,
    taps: [f32; MAX_SIDE],
}

impl HalfBandTaps {
    fn design(side: usize, attenuation_db: f64) -> Self {
        assert!((1..=MAX_SIDE).contains(&side));
        let centre = (2 * side - 1) as f64;
        let beta = kaiser_beta(attenuation_db);
        let window_norm = bessel_i0(beta);
        let mut raw = [0.0f64; MAX_SIDE];
        for (j, tap) in raw.iter_mut().enumerate().take(side) {
            let offset = (2 * j + 1) as f64;
            let sign = if j % 2 == 0 { 1.0 } else { -1.0 };
            let ideal = sign / (std::f64::consts::PI * offset);
            let ratio = offset / centre;
            let window = bessel_i0(beta * (1.0 - ratio * ratio).max(0.0).sqrt()) / window_norm;
            *tap = ideal * window;
        }
        // Each side of the centre must sum to 0.25 so that (0.5 + 2 * 0.25) = 1.
        let side_sum: f64 = raw.iter().take(side).sum();
        let scale = 0.25 / side_sum;
        let mut taps = [0.0f32; MAX_SIDE];
        for (out, value) in taps.iter_mut().zip(raw.iter()).take(side) {
            *out = (value * scale) as f32;
        }
        Self { side, taps }
    }

    /// Group delay in samples at the filter's own rate.
    fn centre(&self) -> usize {
        2 * self.side - 1
    }

    /// `Σ_j taps[j] * (h[K - 1 - j] + h[K + j])` over a newest-first history.
    #[inline]
    fn symmetric_sum(&self, history: &[f32]) -> f32 {
        use crate::simd::Simd4;

        let side = self.side;
        let mut acc = Simd4::zero();
        let mut j = 0;
        while j + 4 <= side {
            let t = Simd4::load_slice(&self.taps[j..]);
            let left = Simd4::load_slice_rev(&history[side - 4 - j..]);
            let right = Simd4::load_slice(&history[side + j..]);
            acc = t.mul_add(left + right, acc);
            j += 4;
        }
        let mut sum = acc.hsum();
        while j < side {
            sum += self.taps[j] * (history[side - 1 - j] + history[side + j]);
            j += 1;
        }
        sum
    }
}

/// Newest-first sample history stored twice so any window is one contiguous slice.
#[derive(Clone, Copy)]
struct History {
    len: usize,
    position: usize,
    samples: [f32; 2 * MAX_HISTORY],
}

impl History {
    fn new(len: usize) -> Self {
        assert!((1..=MAX_HISTORY).contains(&len));
        Self {
            len,
            position: 0,
            samples: [0.0; 2 * MAX_HISTORY],
        }
    }

    fn reset(&mut self) {
        self.position = 0;
        self.samples = [0.0; 2 * MAX_HISTORY];
    }

    #[inline]
    fn push(&mut self, value: f32) {
        self.position = if self.position == 0 {
            self.len - 1
        } else {
            self.position - 1
        };
        self.samples[self.position] = value;
        self.samples[self.position + self.len] = value;
    }

    /// `window()[m]` is the sample pushed `m` pushes ago (`0` = newest).
    #[inline]
    fn window(&self) -> &[f32] {
        &self.samples[self.position..self.position + self.len]
    }
}

/// Stereo 2x half-band interpolator: one input frame becomes two output frames.
#[derive(Clone, Copy)]
struct Interpolator {
    taps: HalfBandTaps,
    history: [History; 2],
}

impl Interpolator {
    fn new(taps: HalfBandTaps) -> Self {
        let history = History::new(2 * taps.side);
        Self {
            taps,
            history: [history; 2],
        }
    }

    fn reset(&mut self) {
        for history in &mut self.history {
            history.reset();
        }
    }

    /// Returns `(y[2n], y[2n + 1])` for each channel.
    #[inline]
    fn process(&mut self, input: [f32; 2]) -> [[f32; 2]; 2] {
        let mut even = [0.0; 2];
        let mut odd = [0.0; 2];
        for channel in 0..2 {
            let history = &mut self.history[channel];
            history.push(input[channel]);
            let window = history.window();
            even[channel] = 2.0 * self.taps.symmetric_sum(window);
            odd[channel] = window[self.taps.side - 1];
        }
        [even, odd]
    }
}

/// Stereo 2x half-band decimator: two input frames become one output frame.
#[derive(Clone, Copy)]
struct Decimator {
    taps: HalfBandTaps,
    even: [History; 2],
    odd: [History; 2],
}

impl Decimator {
    fn new(taps: HalfBandTaps) -> Self {
        let even = History::new(2 * taps.side);
        let odd = History::new(taps.side);
        Self {
            taps,
            even: [even; 2],
            odd: [odd; 2],
        }
    }

    fn reset(&mut self) {
        for history in self.even.iter_mut().chain(self.odd.iter_mut()) {
            history.reset();
        }
    }

    /// Consumes `(v[2n], v[2n + 1])` and returns `z[n]` for each channel.
    #[inline]
    fn process(&mut self, even: [f32; 2], odd: [f32; 2]) -> [f32; 2] {
        let mut out = [0.0; 2];
        for channel in 0..2 {
            self.even[channel].push(even[channel]);
            let centre = self.odd[channel].window()[self.taps.side - 1];
            out[channel] = 0.5 * centre + self.taps.symmetric_sum(self.even[channel].window());
            self.odd[channel].push(odd[channel]);
        }
        out
    }
}

#[inline]
fn run_kernel(kernel: &mut impl FnMut(f32, f32) -> (f32, f32), frame: [f32; 2]) -> [f32; 2] {
    let (left, right) = kernel(frame[0], frame[1]);
    [left, right]
}

fn process_planar(
    input: [&[f32]; 2],
    output: [&mut [f32]; 2],
    mut frame: impl FnMut(f32, f32) -> (f32, f32),
) {
    let [in_left, in_right] = input;
    let [out_left, out_right] = output;
    let frames = in_left
        .len()
        .min(in_right.len())
        .min(out_left.len())
        .min(out_right.len());
    debug_assert_eq!(in_left.len(), in_right.len());
    debug_assert_eq!(in_left.len(), out_left.len());
    debug_assert_eq!(in_left.len(), out_right.len());
    for index in 0..frames {
        let (left, right) = frame(in_left[index], in_right[index]);
        out_left[index] = left;
        out_right[index] = right;
    }
}

/// Stereo 2x oversampler: the kernel runs at twice the host sample rate.
#[derive(Clone)]
pub struct Oversampler2x {
    up: Interpolator,
    down: Decimator,
}

impl Default for Oversampler2x {
    fn default() -> Self {
        Self::new()
    }
}

impl Oversampler2x {
    pub const FACTOR: usize = 2;

    pub fn new() -> Self {
        let taps = HalfBandTaps::design(STAGE1_SIDE, STAGE1_ATTENUATION_DB);
        Self {
            up: Interpolator::new(taps),
            down: Decimator::new(taps),
        }
    }

    pub fn factor(&self) -> usize {
        Self::FACTOR
    }

    /// Exact delay, in host-rate samples, between input and kernel output.
    pub fn latency_samples(&self) -> usize {
        // Up and down filters each delay by `centre` samples at 2x: 2c / 2 = c.
        self.up.taps.centre()
    }

    /// Clear all filter history.
    pub fn reset(&mut self) {
        self.up.reset();
        self.down.reset();
    }

    /// Oversample one stereo host-rate frame through `kernel`.
    #[inline]
    pub fn process_frame(
        &mut self,
        left: f32,
        right: f32,
        mut kernel: impl FnMut(f32, f32) -> (f32, f32),
    ) -> (f32, f32) {
        let [first, second] = self.up.process([left, right]);
        let first = run_kernel(&mut kernel, first);
        let second = run_kernel(&mut kernel, second);
        let [out_left, out_right] = self.down.process(first, second);
        (out_left, out_right)
    }

    /// Oversample a planar stereo block through `kernel`. Allocation-free and
    /// valid for any block length.
    pub fn process_block(
        &mut self,
        input: [&[f32]; 2],
        output: [&mut [f32]; 2],
        mut kernel: impl FnMut(f32, f32) -> (f32, f32),
    ) {
        process_planar(input, output, |left, right| {
            self.process_frame(left, right, &mut kernel)
        });
    }
}

/// Stereo 4x oversampler: two cascaded half-band stages; the kernel runs at
/// four times the host sample rate.
#[derive(Clone)]
pub struct Oversampler4x {
    up1: Interpolator,
    up2: Interpolator,
    down2: Decimator,
    down1: Decimator,
    /// One 2x-rate sample of delay in front of stage 2, so total latency is a
    /// whole number of host-rate samples.
    align: [f32; 2],
}

impl Default for Oversampler4x {
    fn default() -> Self {
        Self::new()
    }
}

impl Oversampler4x {
    pub const FACTOR: usize = 4;

    pub fn new() -> Self {
        let stage1 = HalfBandTaps::design(STAGE1_SIDE, STAGE1_ATTENUATION_DB);
        let stage2 = HalfBandTaps::design(STAGE2_SIDE, STAGE2_ATTENUATION_DB);
        Self {
            up1: Interpolator::new(stage1),
            up2: Interpolator::new(stage2),
            down2: Decimator::new(stage2),
            down1: Decimator::new(stage1),
            align: [0.0; 2],
        }
    }

    pub fn factor(&self) -> usize {
        Self::FACTOR
    }

    /// Exact delay, in host-rate samples, between input and kernel output.
    pub fn latency_samples(&self) -> usize {
        // At 2x: stage 1 contributes 2 * c1, stage 2 (at 4x) contributes c2
        // (= 2 * c2 at 4x), plus the one-sample alignment: 2c1 + c2 + 1.
        let at_2x = 2 * self.up1.taps.centre() + self.up2.taps.centre() + 1;
        at_2x / 2
    }

    /// Clear all filter history.
    pub fn reset(&mut self) {
        self.up1.reset();
        self.up2.reset();
        self.down2.reset();
        self.down1.reset();
        self.align = [0.0; 2];
    }

    #[inline]
    fn process_2x_sample(
        &mut self,
        sample: [f32; 2],
        kernel: &mut impl FnMut(f32, f32) -> (f32, f32),
    ) -> [f32; 2] {
        let delayed = std::mem::replace(&mut self.align, sample);
        let [first, second] = self.up2.process(delayed);
        let first = run_kernel(kernel, first);
        let second = run_kernel(kernel, second);
        self.down2.process(first, second)
    }

    /// Oversample one stereo host-rate frame through `kernel`.
    #[inline]
    pub fn process_frame(
        &mut self,
        left: f32,
        right: f32,
        mut kernel: impl FnMut(f32, f32) -> (f32, f32),
    ) -> (f32, f32) {
        let [first, second] = self.up1.process([left, right]);
        let first = self.process_2x_sample(first, &mut kernel);
        let second = self.process_2x_sample(second, &mut kernel);
        let [out_left, out_right] = self.down1.process(first, second);
        (out_left, out_right)
    }

    /// Oversample a planar stereo block through `kernel`. Allocation-free and
    /// valid for any block length.
    pub fn process_block(
        &mut self,
        input: [&[f32]; 2],
        output: [&mut [f32]; 2],
        mut kernel: impl FnMut(f32, f32) -> (f32, f32),
    ) {
        process_planar(input, output, |left, right| {
            self.process_frame(left, right, &mut kernel)
        });
    }
}

/// Stereo 8x oversampler: three cascaded half-band stages; the kernel runs at
/// eight times the host sample rate with exact integer host-rate PDC latency.
#[derive(Clone)]
pub struct Oversampler8x {
    up1: Interpolator,
    up2: Interpolator,
    up3: Interpolator,
    down3: Decimator,
    down2: Decimator,
    down1: Decimator,
    /// One 4x-rate sample of delay in front of stage 3 so total latency is a
    /// whole number of host-rate samples (`c1 + (c2 + (c3 + 1) / 2) / 2 = 38`).
    align4: [f32; 2],
}

impl Default for Oversampler8x {
    fn default() -> Self {
        Self::new()
    }
}

impl Oversampler8x {
    pub const FACTOR: usize = 8;

    pub fn new() -> Self {
        let stage1 = HalfBandTaps::design(STAGE1_SIDE, STAGE1_ATTENUATION_DB);
        let stage2 = HalfBandTaps::design(STAGE2_SIDE, STAGE2_ATTENUATION_DB);
        let stage3 = HalfBandTaps::design(STAGE3_SIDE, STAGE3_ATTENUATION_DB);
        Self {
            up1: Interpolator::new(stage1),
            up2: Interpolator::new(stage2),
            up3: Interpolator::new(stage3),
            down3: Decimator::new(stage3),
            down2: Decimator::new(stage2),
            down1: Decimator::new(stage1),
            align4: [0.0; 2],
        }
    }

    pub fn factor(&self) -> usize {
        Self::FACTOR
    }

    /// Exact delay, in host-rate samples, between input and kernel output.
    pub fn latency_samples(&self) -> usize {
        let stage3_at_2x = self.up3.taps.centre().div_ceil(2);
        let stage2_and_3_at_1x = (self.up2.taps.centre() + stage3_at_2x) / 2;
        self.up1.taps.centre() + stage2_and_3_at_1x
    }

    /// Clear all filter history.
    pub fn reset(&mut self) {
        self.up1.reset();
        self.up2.reset();
        self.up3.reset();
        self.down3.reset();
        self.down2.reset();
        self.down1.reset();
        self.align4 = [0.0; 2];
    }

    #[inline]
    fn process_4x_sample(
        &mut self,
        sample: [f32; 2],
        kernel: &mut impl FnMut(f32, f32) -> (f32, f32),
    ) -> [f32; 2] {
        let delayed = std::mem::replace(&mut self.align4, sample);
        let [first, second] = self.up3.process(delayed);
        let first = run_kernel(kernel, first);
        let second = run_kernel(kernel, second);
        self.down3.process(first, second)
    }

    #[inline]
    fn process_2x_sample(
        &mut self,
        sample: [f32; 2],
        kernel: &mut impl FnMut(f32, f32) -> (f32, f32),
    ) -> [f32; 2] {
        let [first, second] = self.up2.process(sample);
        let first = self.process_4x_sample(first, kernel);
        let second = self.process_4x_sample(second, kernel);
        self.down2.process(first, second)
    }

    /// Oversample one stereo host-rate frame through `kernel`.
    #[inline]
    pub fn process_frame(
        &mut self,
        left: f32,
        right: f32,
        mut kernel: impl FnMut(f32, f32) -> (f32, f32),
    ) -> (f32, f32) {
        let [first, second] = self.up1.process([left, right]);
        let first = self.process_2x_sample(first, &mut kernel);
        let second = self.process_2x_sample(second, &mut kernel);
        let [out_left, out_right] = self.down1.process(first, second);
        (out_left, out_right)
    }

    /// Oversample a planar stereo block through `kernel`. Allocation-free and
    /// valid for any block length.
    pub fn process_block(
        &mut self,
        input: [&[f32]; 2],
        output: [&mut [f32]; 2],
        mut kernel: impl FnMut(f32, f32) -> (f32, f32),
    ) {
        process_planar(input, output, |left, right| {
            self.process_frame(left, right, &mut kernel)
        });
    }
}

/// Stereo 2x-to-1x linear-phase half-band decimator for synthesis oscillators
/// and waveguides that generate 2x-rate samples directly without upsampling.
#[derive(Clone)]
pub struct Decimator2x {
    down1: Decimator,
}

impl Default for Decimator2x {
    fn default() -> Self {
        Self::new()
    }
}

impl Decimator2x {
    pub fn new() -> Self {
        let stage1 = HalfBandTaps::design(STAGE1_SIDE, STAGE1_ATTENUATION_DB);
        Self {
            down1: Decimator::new(stage1),
        }
    }

    pub fn reset(&mut self) {
        self.down1.reset();
    }

    /// Decimate two consecutive 2x-rate stereo samples into one host-rate frame.
    #[inline]
    pub fn process(&mut self, samples: [[f32; 2]; 2]) -> [f32; 2] {
        self.down1.process(samples[0], samples[1])
    }
}

/// Stereo 4x-to-1x linear-phase half-band decimator for synthesis oscillators
/// that generate 4x-rate samples directly without needing an upsampling stage.
/// Uses the same 110 dB Kaiser-windowed polyphase half-band cascade as
/// [`Oversampler4x`] with zero heap allocation.
#[derive(Clone, Copy)]
pub struct Decimator4x {
    down2: Decimator,
    down1: Decimator,
}

impl Default for Decimator4x {
    fn default() -> Self {
        Self::new()
    }
}

impl Decimator4x {
    pub fn new() -> Self {
        let stage1 = HalfBandTaps::design(STAGE1_SIDE, STAGE1_ATTENUATION_DB);
        let stage2 = HalfBandTaps::design(STAGE2_SIDE, STAGE2_ATTENUATION_DB);
        Self {
            down2: Decimator::new(stage2),
            down1: Decimator::new(stage1),
        }
    }

    pub fn reset(&mut self) {
        self.down2.reset();
        self.down1.reset();
    }

    /// Decimate four consecutive 4x-rate stereo samples into one host-rate frame.
    #[inline]
    pub fn process(&mut self, samples: [[f32; 2]; 4]) -> [f32; 2] {
        let m0 = self.down2.process(samples[0], samples[1]);
        let m1 = self.down2.process(samples[2], samples[3]);
        self.down1.process(m0, m1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f64 = 48_000.0;
    /// One second at 48 kHz: every integer-Hz sine is exactly periodic in the
    /// window, so its harmonics and aliases land on exact 1 Hz DFT bins.
    const WINDOW: usize = 48_000;
    const WARMUP: usize = 4_096;
    const TEST_HZ: usize = 5_137;
    const DRIVE: f32 = 8.0;
    const PASSBAND_EDGE_HZ: usize = 18_000;

    /// Power of exact bin `bin` (Hz) over `signal`, by Goertzel in f64.
    fn bin_power(signal: &[f32], bin: usize) -> f64 {
        let omega = std::f64::consts::TAU * bin as f64 / signal.len() as f64;
        let coefficient = 2.0 * omega.cos();
        let (mut previous, mut before_previous) = (0.0f64, 0.0f64);
        for &sample in signal {
            let current = sample as f64 + coefficient * previous - before_previous;
            before_previous = previous;
            previous = current;
        }
        let power = previous * previous + before_previous * before_previous
            - coefficient * previous * before_previous;
        let scale = 2.0 / signal.len() as f64;
        power * scale * scale
    }

    fn fold(hz: usize) -> usize {
        let wrapped = hz % WINDOW;
        wrapped.min(WINDOW - wrapped)
    }

    /// Bins below the passband edge where odd harmonics of `TEST_HZ` fold
    /// back, excluding the legal in-band harmonics themselves.
    fn alias_bins() -> Vec<usize> {
        let legal: Vec<usize> = (1..)
            .step_by(2)
            .map(|k| k * TEST_HZ)
            .take_while(|&hz| hz < WINDOW / 2)
            .collect();
        let mut bins: Vec<usize> = (5..400)
            .step_by(2)
            .map(|k| fold(k * TEST_HZ))
            .filter(|&bin| bin > 0 && bin < PASSBAND_EDGE_HZ && !legal.contains(&bin))
            .collect();
        bins.sort_unstable();
        bins.dedup();
        bins
    }

    fn sine(hz: usize, amplitude: f64, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| {
                let phase = std::f64::consts::TAU * ((hz * n) % WINDOW) as f64 / RATE;
                (amplitude * phase.sin()) as f32
            })
            .collect()
    }

    enum Rate {
        Native,
        Twice(Box<Oversampler2x>),
        Quad(Box<Oversampler4x>),
    }

    fn render(rate: &mut Rate, input: &[f32], kernel: impl Fn(f32) -> f32 + Copy) -> Vec<f32> {
        let mut left = vec![0.0; input.len()];
        let mut right = vec![0.0; input.len()];
        let stereo = |l: f32, r: f32| (kernel(l), kernel(r));
        match rate {
            Rate::Native => {
                for (out, &x) in left.iter_mut().zip(input) {
                    *out = kernel(x);
                }
                right.copy_from_slice(&left);
            }
            Rate::Twice(os) => os.process_block([input, input], [&mut left, &mut right], stereo),
            Rate::Quad(os) => os.process_block([input, input], [&mut left, &mut right], stereo),
        }
        assert_eq!(left, right, "identical channels must render identically");
        left
    }

    /// Measured alias power below 18 kHz, in dB re full-scale sine power.
    fn alias_power_db(rate: &mut Rate, amplitude: f64) -> f64 {
        let input = sine(TEST_HZ, amplitude, WARMUP + WINDOW);
        let output = render(rate, &input, |x| (DRIVE * x).tanh());
        let steady = &output[WARMUP..];
        let alias: f64 = alias_bins().iter().map(|&bin| bin_power(steady, bin)).sum();
        10.0 * alias.max(1e-30).log10()
    }

    /// Alias power below 18 kHz that a perfect (brick-wall) oversampler at
    /// `factor` would still produce: harmonics that fold below 18 kHz inside the
    /// oversampled domain itself are created there and no filter can remove them.
    fn ideal_alias_power_db(factor: usize, amplitude: f64) -> f64 {
        // Sine-series coefficients of tanh(DRIVE * amplitude * sin θ) over one period.
        const POINTS: usize = 8_192;
        let shaped: Vec<f64> = (0..POINTS)
            .map(|m| {
                let theta = std::f64::consts::TAU * m as f64 / POINTS as f64;
                (DRIVE as f64 * amplitude * theta.sin()).tanh()
            })
            .collect();
        let internal = factor * WINDOW;
        let mut power = 0.0;
        for harmonic in (1..POINTS / 2).step_by(2) {
            let hz = harmonic * TEST_HZ;
            let wrapped = hz % internal;
            let folded = wrapped.min(internal - wrapped);
            if hz < WINDOW / 2 || folded >= PASSBAND_EDGE_HZ {
                continue;
            }
            let projection: f64 = shaped
                .iter()
                .enumerate()
                .map(|(m, y)| {
                    let turns = (harmonic * m % POINTS) as f64 / POINTS as f64;
                    y * (std::f64::consts::TAU * turns).sin()
                })
                .sum();
            let coefficient = 2.0 * projection / POINTS as f64;
            power += coefficient * coefficient;
        }
        10.0 * power.max(1e-30).log10()
    }

    fn alias_report(amplitude: f64) -> [(f64, f64); 3] {
        let native = alias_power_db(&mut Rate::Native, amplitude);
        let twice = alias_power_db(&mut Rate::Twice(Box::default()), amplitude);
        let quad = alias_power_db(&mut Rate::Quad(Box::default()), amplitude);
        let report = [
            (native, ideal_alias_power_db(1, amplitude)),
            (twice, ideal_alias_power_db(2, amplitude)),
            (quad, ideal_alias_power_db(4, amplitude)),
        ];
        println!(
            "tanh({DRIVE} x), {TEST_HZ} Hz at peak {amplitude}: alias power below 18 kHz \
             (measured / brick-wall bound, dB): 1x {:.1}/{:.1}, 2x {:.1}/{:.1}, 4x {:.1}/{:.1}",
            report[0].0, report[0].1, report[1].0, report[1].1, report[2].0, report[2].1
        );
        report
    }

    #[test]
    fn oversampling_rejects_waveshaper_aliases() {
        // tanh(8x) driven from a ±0.25 sine (2x into the knee): the classic
        // saturation case. 2x must reject >40 dB of aliasing and 4x >60 dB.
        let [(native, _), (twice, _), (quad, _)] = alias_report(0.25);
        assert!(
            native > -60.0,
            "1x should alias audibly, got {native:.1} dB"
        );
        assert!(native - twice > 40.0, "2x rejects {:.1} dB", native - twice);
        assert!(native - quad > 60.0, "4x rejects {:.1} dB", native - quad);
    }

    #[test]
    fn oversamplers_reach_the_brick_wall_bound_when_driven_hard() {
        // tanh(8x) from a ±0.5 sine is close to a square wave. Its 17th-21st
        // harmonics fold below 18 kHz inside the 96 kHz domain, so no 2x
        // oversampler can reject much more than 30 dB here. The filters must
        // not be the limit: measured aliasing sits on the brick-wall bound,
        // and 4x still clears 60 dB.
        let [
            (native, native_bound),
            (twice, twice_bound),
            (quad, quad_bound),
        ] = alias_report(0.5);
        assert!((native - native_bound).abs() < 0.1, "1x model mismatch");
        assert!(twice - twice_bound < 0.5, "2x filters leak: {twice:.1} dB");
        assert!(quad - quad_bound < 3.0, "4x filters leak: {quad:.1} dB");
        assert!(native - quad > 60.0, "4x rejects {:.1} dB", native - quad);
    }

    #[test]
    fn oversampling_preserves_the_wanted_signal() {
        let input = sine(TEST_HZ, 0.5, WARMUP + WINDOW);
        let shaper = |x: f32| (DRIVE * x).tanh();
        let reference = render(&mut Rate::Native, &input, shaper);
        let twice = render(&mut Rate::Twice(Box::default()), &input, shaper);
        let quad = render(&mut Rate::Quad(Box::default()), &input, shaper);
        for hz in [TEST_HZ, 3 * TEST_HZ] {
            let want = 10.0 * bin_power(&reference[WARMUP..], hz).log10();
            let got2 = 10.0 * bin_power(&twice[WARMUP..], hz).log10();
            let got4 = 10.0 * bin_power(&quad[WARMUP..], hz).log10();
            assert!(
                (want - got2).abs() < 0.1,
                "{hz} Hz: 1x {want:.2} vs 2x {got2:.2}"
            );
            assert!(
                (want - got4).abs() < 0.1,
                "{hz} Hz: 1x {want:.2} vs 4x {got4:.2}"
            );
        }
    }

    fn passband_ripple_db(mut make: impl FnMut() -> Rate) -> f64 {
        let mut worst = 0.0f64;
        for hz in [20, 100, 1_000, 5_137, 10_000, 15_000, 17_000, 18_000] {
            let input = sine(hz, 0.5, WARMUP + WINDOW);
            let output = render(&mut make(), &input, |x| x);
            let gain = bin_power(&output[WARMUP..], hz) / bin_power(&input[WARMUP..], hz);
            worst = worst.max((10.0 * gain.log10()).abs());
        }
        worst
    }

    #[test]
    fn passband_is_flat_to_18_khz() {
        let twice = passband_ripple_db(|| Rate::Twice(Box::default()));
        let quad = passband_ripple_db(|| Rate::Quad(Box::default()));
        println!("passband deviation to 18 kHz: 2x {twice:.4} dB, 4x {quad:.4} dB");
        assert!(twice < 0.5, "2x passband deviates {twice} dB");
        assert!(quad < 0.5, "4x passband deviates {quad} dB");
    }

    fn assert_output_is_input_delayed_by_latency(rate: &mut Rate, latency: usize) {
        // A mix of in-band tones: through an identity kernel, the output must be
        // the input shifted by exactly `latency` samples.
        let frames = WARMUP + 2_048;
        let input: Vec<f32> = sine(997, 0.3, frames)
            .iter()
            .zip(sine(7_919, 0.3, frames))
            .zip(sine(14_011, 0.2, frames))
            .map(|((a, b), c)| a + b + c)
            .collect();
        let output = render(rate, &input, |x| x);
        let worst = (WARMUP..frames)
            .map(|n| (output[n] - input[n - latency]).abs())
            .fold(0.0f32, f32::max);
        assert!(worst < 2e-4, "latency {latency}: worst error {worst}");
    }

    #[test]
    fn reported_latency_is_exact() {
        let twice = Oversampler2x::new();
        let quad = Oversampler4x::new();
        assert_eq!(twice.latency_samples(), 29);
        assert_eq!(quad.latency_samples(), 36);
        let latency = twice.latency_samples();
        assert_output_is_input_delayed_by_latency(&mut Rate::Twice(Box::new(twice)), latency);
        let latency = quad.latency_samples();
        assert_output_is_input_delayed_by_latency(&mut Rate::Quad(Box::new(quad)), latency);
    }

    #[test]
    fn reset_clears_history_and_any_block_size_matches_one_frame_at_a_time() {
        let input = sine(3_001, 0.8, 1_000);
        let kernel = |l: f32, r: f32| ((DRIVE * l).tanh(), (DRIVE * r).tanh());

        let mut blocks = Oversampler4x::new();
        let mut by_block = (vec![0.0; 1_000], vec![0.0; 1_000]);
        for (start, len) in [(0, 1), (1, 63), (64, 512), (576, 424)] {
            let range = start..start + len;
            blocks.process_block(
                [&input[range.clone()], &input[range.clone()]],
                [&mut by_block.0[range.clone()], &mut by_block.1[range]],
                kernel,
            );
        }
        let mut frames = Oversampler4x::new();
        for (n, &x) in input.iter().enumerate() {
            let (left, _) = frames.process_frame(x, x, kernel);
            assert_eq!(left, by_block.0[n]);
        }

        blocks.reset();
        let silence = [0.0f32; 256];
        let mut out = ([1.0f32; 256], [1.0f32; 256]);
        blocks.process_block([&silence, &silence], [&mut out.0, &mut out.1], kernel);
        assert!(out.0.iter().chain(out.1.iter()).all(|&x| x == 0.0));
    }

    #[test]
    fn oversampler_8x_matches_reported_latency_and_unity_dc() {
        let mut os = Oversampler8x::new();
        assert_eq!(os.latency_samples(), 38);
        let mut input = vec![0.0f32; 256];
        input[10] = 1.0;
        let mut out_l = vec![0.0f32; 256];
        let mut out_r = vec![0.0f32; 256];
        os.process_block([&input, &input], [&mut out_l, &mut out_r], |l, r| (l, r));
        let (peak_idx, peak_val) = out_l
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        assert_eq!(peak_idx, 10 + os.latency_samples());
        assert!(*peak_val > 0.90 && *peak_val <= 1.0, "peak={peak_val}");
        let dc_sum: f32 = out_l.iter().sum();
        assert!((dc_sum - 1.0).abs() < 1e-4, "dc_sum={dc_sum}");
    }
}
