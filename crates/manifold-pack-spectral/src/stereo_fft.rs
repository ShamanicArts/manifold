//! Power-of-two FFT that transforms two real signals for the price of one.

/// Twiddles and bit reversal for one size, prepared off the audio thread.
pub struct StereoFft {
    size: usize,
    cos: Vec<f32>,
    sin: Vec<f32>,
    reversed: Vec<u32>,
}

/// Half spectrum of a stereo pair: `size / 2 + 1` bins per channel.
#[derive(Clone)]
pub struct StereoSpectrum {
    pub re: [Vec<f32>; 2],
    pub im: [Vec<f32>; 2],
}

impl StereoSpectrum {
    pub fn new(size: usize) -> Self {
        let bins = || vec![0.0; size / 2 + 1];
        Self {
            re: [bins(), bins()],
            im: [bins(), bins()],
        }
    }

    pub fn clear(&mut self) {
        for part in self.re.iter_mut().chain(&mut self.im) {
            part.fill(0.0);
        }
    }
}

impl StereoFft {
    pub fn new(size: usize) -> Self {
        assert!(size.is_power_of_two() && size >= 4);
        let bits = size.trailing_zeros();
        // One contiguous run of factors per stage: 1, 2, 4 ... size / 2.
        let angles: Vec<f64> = (0..bits)
            .map(|stage| 1usize << stage)
            .flat_map(|half| (0..half).map(move |k| -std::f64::consts::PI * k as f64 / half as f64))
            .collect();
        Self {
            size,
            cos: angles.iter().map(|angle| angle.cos() as f32).collect(),
            sin: angles.iter().map(|angle| angle.sin() as f32).collect(),
            reversed: (0..size as u32)
                .map(|index| index.reverse_bits() >> (32 - bits))
                .collect(),
        }
    }

    /// Complex transform in place, unscaled. Swap the arguments for the inverse.
    fn run(&self, re: &mut [f32], im: &mut [f32]) {
        let (re, im) = (&mut re[..self.size], &mut im[..self.size]);
        for (index, &target) in self.reversed.iter().enumerate() {
            let target = target as usize;
            if index < target {
                re.swap(index, target);
                im.swap(index, target);
            }
        }
        let mut half = 1;
        while half < self.size {
            let cos = &self.cos[half - 1..half * 2 - 1];
            let sin = &self.sin[half - 1..half * 2 - 1];
            for (re, im) in re
                .chunks_exact_mut(half * 2)
                .zip(im.chunks_exact_mut(half * 2))
            {
                let (re_a, re_b) = re.split_at_mut(half);
                let (im_a, im_b) = im.split_at_mut(half);
                for k in 0..half {
                    let r = re_b[k] * cos[k] - im_b[k] * sin[k];
                    let i = re_b[k] * sin[k] + im_b[k] * cos[k];
                    re_b[k] = re_a[k] - r;
                    im_b[k] = im_a[k] - i;
                    re_a[k] += r;
                    im_a[k] += i;
                }
            }
            half *= 2;
        }
    }

    /// Spectra of the two real signals in `left` and `right`, which are consumed.
    pub fn forward(&self, left: &mut [f32], right: &mut [f32], out: &mut StereoSpectrum) {
        self.run(left, right);
        for k in 0..=self.size / 2 {
            let mirror = (self.size - k) % self.size;
            out.re[0][k] = 0.5 * (left[k] + left[mirror]);
            out.im[0][k] = 0.5 * (right[k] - right[mirror]);
            out.re[1][k] = 0.5 * (right[k] + right[mirror]);
            out.im[1][k] = 0.5 * (left[mirror] - left[k]);
        }
    }

    /// Real signals of `spectrum`, scaled so that it undoes [`Self::forward`].
    pub fn inverse(&self, spectrum: &StereoSpectrum, left: &mut [f32], right: &mut [f32]) {
        let scale = 1.0 / self.size as f32;
        let half = self.size / 2;
        let ([l_re, r_re], [l_im, r_im]) = (&spectrum.re, &spectrum.im);
        for k in 1..half {
            left[k] = scale * (l_re[k] - r_im[k]);
            right[k] = scale * (l_im[k] + r_re[k]);
            left[self.size - k] = scale * (l_re[k] + r_im[k]);
            right[self.size - k] = scale * (r_re[k] - l_im[k]);
        }
        for k in [0, half] {
            left[k] = scale * l_re[k];
            right[k] = scale * r_re[k];
        }
        self.run(right, left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separates_both_channels_and_comes_back() {
        let size = 256;
        let fft = StereoFft::new(size);
        let wave = |k: f32, i: usize| (std::f32::consts::TAU * k * i as f32 / size as f32).cos();
        let left: Vec<f32> = (0..size).map(|i| wave(5.0, i)).collect();
        let right: Vec<f32> = (0..size).map(|i| 0.5 * wave(9.0, i) + 0.25).collect();
        let (mut a, mut b) = (left.clone(), right.clone());
        let mut spectrum = StereoSpectrum::new(size);
        fft.forward(&mut a, &mut b, &mut spectrum);
        assert!((spectrum.re[0][5] - 128.0).abs() < 1e-3 && spectrum.re[0][9].abs() < 1e-3);
        assert!((spectrum.re[1][9] - 64.0).abs() < 1e-3 && spectrum.re[1][5].abs() < 1e-3);
        fft.inverse(&spectrum, &mut a, &mut b);
        for i in 0..size {
            assert!((a[i] - left[i]).abs() < 1e-5 && (b[i] - right[i]).abs() < 1e-5);
        }
    }
}
