//! Portable 4-lane `f32` SIMD helper for DSP inner loops.
//!
//! Uses explicit `v128` intrinsics on `wasm32` (`+simd128`), SSE intrinsics on
//! `x86_64`, and a clean `[f32; 4]` scalar fallback everywhere else. All public
//! operations are safe, allocation-free, and deterministic across targets.

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
use core::arch::wasm32::{
    f32x4, f32x4_add, f32x4_extract_lane, f32x4_max, f32x4_mul, f32x4_splat, f32x4_sqrt, f32x4_sub,
    i32x4_shuffle, v128, v128_load, v128_store,
};

#[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
use core::arch::x86_64::{
    __m128, _mm_add_ps, _mm_add_ss, _mm_cvtss_f32, _mm_loadu_ps, _mm_max_ps, _mm_movehl_ps,
    _mm_mul_ps, _mm_set_ps, _mm_set1_ps, _mm_shuffle_ps, _mm_sqrt_ps, _mm_storeu_ps, _mm_sub_ps,
};

/// 4-lane `f32` vector with identical arithmetic semantics across Wasm SIMD128,
/// x86_64 SSE, and scalar fallback targets.
#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Simd4(Repr);

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
type Repr = v128;

#[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
type Repr = __m128;

#[cfg(not(any(
    all(target_arch = "wasm32", target_feature = "simd128"),
    all(target_arch = "x86_64", target_feature = "sse"),
)))]
type Repr = [f32; 4];

impl Simd4 {
    #[inline(always)]
    pub fn zero() -> Self {
        Self::splat(0.0)
    }

    #[inline(always)]
    pub fn splat(v: f32) -> Self {
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            Self(f32x4_splat(v))
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            // SAFETY: SSE is enabled by `target_feature = "sse"`.
            Self(unsafe { _mm_set1_ps(v) })
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            Self([v; 4])
        }
    }

    #[inline(always)]
    pub fn load(src: &[f32; 4]) -> Self {
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            // SAFETY: `src` is a valid 4-element `f32` array; `v128_load` allows unaligned loads.
            Self(unsafe { v128_load(src.as_ptr().cast::<v128>()) })
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            // SAFETY: `src` is a valid 4-element `f32` array and SSE is enabled.
            Self(unsafe { _mm_loadu_ps(src.as_ptr()) })
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            Self(*src)
        }
    }

    #[inline(always)]
    pub fn load_slice(src: &[f32]) -> Self {
        assert!(src.len() >= 4, "Simd4::load_slice requires >= 4 floats");
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            // SAFETY: length >= 4 verified above; `v128_load` allows unaligned loads.
            Self(unsafe { v128_load(src.as_ptr().cast::<v128>()) })
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            // SAFETY: length >= 4 verified above and SSE is enabled.
            Self(unsafe { _mm_loadu_ps(src.as_ptr()) })
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            Self([src[0], src[1], src[2], src[3]])
        }
    }

    /// Load 4 consecutive floats in reversed lane order `[src[3], src[2], src[1], src[0]]`.
    #[inline(always)]
    pub fn load_slice_rev(src: &[f32]) -> Self {
        let v = Self::load_slice(src);
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            Self(i32x4_shuffle::<3, 2, 1, 0>(v.0, v.0))
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            // SAFETY: SSE is enabled; 0x1B = _MM_SHUFFLE(0, 1, 2, 3) reverses the 4 lanes.
            Self(unsafe { _mm_shuffle_ps::<0x1B>(v.0, v.0) })
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            Self([v.0[3], v.0[2], v.0[1], v.0[0]])
        }
    }

    #[inline(always)]
    pub fn store(self, dst: &mut [f32; 4]) {
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            // SAFETY: `dst` is a valid mutable 4-element `f32` array.
            unsafe { v128_store(dst.as_mut_ptr().cast::<v128>(), self.0) };
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            // SAFETY: `dst` is a valid mutable 4-element `f32` array and SSE is enabled.
            unsafe { _mm_storeu_ps(dst.as_mut_ptr(), self.0) };
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            *dst = self.0;
        }
    }

    #[inline(always)]
    pub fn new(a: f32, b: f32, c: f32, d: f32) -> Self {
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            Self(f32x4(a, b, c, d))
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            // SAFETY: SSE is enabled; `_mm_set_ps` takes lanes in reverse order (d, c, b, a).
            Self(unsafe { _mm_set_ps(d, c, b, a) })
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            Self([a, b, c, d])
        }
    }

    #[inline(always)]
    pub fn store_slice(self, dst: &mut [f32]) {
        assert!(dst.len() >= 4, "Simd4::store_slice requires >= 4 floats");
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            // SAFETY: length >= 4 verified above; `v128_store` allows unaligned stores.
            unsafe { v128_store(dst.as_mut_ptr().cast::<v128>(), self.0) };
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            // SAFETY: length >= 4 verified above and SSE is enabled.
            unsafe { _mm_storeu_ps(dst.as_mut_ptr(), self.0) };
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            dst[0] = self.0[0];
            dst[1] = self.0[1];
            dst[2] = self.0[2];
            dst[3] = self.0[3];
        }
    }

    #[inline(always)]
    pub fn max(self, rhs: Self) -> Self {
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            Self(f32x4_max(self.0, rhs.0))
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            Self(unsafe { _mm_max_ps(self.0, rhs.0) })
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            Self([
                self.0[0].max(rhs.0[0]),
                self.0[1].max(rhs.0[1]),
                self.0[2].max(rhs.0[2]),
                self.0[3].max(rhs.0[3]),
            ])
        }
    }

    #[inline(always)]
    pub fn sqrt(self) -> Self {
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            Self(f32x4_sqrt(self.0))
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            Self(unsafe { _mm_sqrt_ps(self.0) })
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            Self([
                self.0[0].sqrt(),
                self.0[1].sqrt(),
                self.0[2].sqrt(),
                self.0[3].sqrt(),
            ])
        }
    }

    #[inline(always)]
    pub fn to_array(self) -> [f32; 4] {
        let mut out = [0.0f32; 4];
        self.store(&mut out);
        out
    }

    /// Compute `self * b + c` lane-wise.
    #[inline(always)]
    pub fn mul_add(self, b: Self, c: Self) -> Self {
        (self * b) + c
    }

    /// Horizontal sum of all 4 lanes.
    #[inline(always)]
    pub fn hsum(self) -> f32 {
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            let hi = i32x4_shuffle::<2, 3, 0, 1>(self.0, self.0);
            let sum2 = f32x4_add(self.0, hi);
            let odd = i32x4_shuffle::<1, 0, 3, 2>(sum2, sum2);
            f32x4_extract_lane::<0>(f32x4_add(sum2, odd))
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            unsafe {
                let hi = _mm_movehl_ps(self.0, self.0);
                let sum2 = _mm_add_ps(self.0, hi);
                let odd = _mm_shuffle_ps::<0x55>(sum2, sum2);
                _mm_cvtss_f32(_mm_add_ss(sum2, odd))
            }
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            (self.0[0] + self.0[2]) + (self.0[1] + self.0[3])
        }
    }
}

impl core::ops::Add for Simd4 {
    type Output = Self;

    #[inline(always)]
    fn add(self, rhs: Self) -> Self {
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            Self(f32x4_add(self.0, rhs.0))
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            Self(unsafe { _mm_add_ps(self.0, rhs.0) })
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            Self([
                self.0[0] + rhs.0[0],
                self.0[1] + rhs.0[1],
                self.0[2] + rhs.0[2],
                self.0[3] + rhs.0[3],
            ])
        }
    }
}

impl core::ops::Sub for Simd4 {
    type Output = Self;

    #[inline(always)]
    fn sub(self, rhs: Self) -> Self {
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            Self(f32x4_sub(self.0, rhs.0))
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            Self(unsafe { _mm_sub_ps(self.0, rhs.0) })
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            Self([
                self.0[0] - rhs.0[0],
                self.0[1] - rhs.0[1],
                self.0[2] - rhs.0[2],
                self.0[3] - rhs.0[3],
            ])
        }
    }
}

impl core::ops::Mul for Simd4 {
    type Output = Self;

    #[inline(always)]
    fn mul(self, rhs: Self) -> Self {
        #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
        {
            Self(f32x4_mul(self.0, rhs.0))
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "sse"))]
        {
            Self(unsafe { _mm_mul_ps(self.0, rhs.0) })
        }
        #[cfg(not(any(
            all(target_arch = "wasm32", target_feature = "simd128"),
            all(target_arch = "x86_64", target_feature = "sse"),
        )))]
        {
            Self([
                self.0[0] * rhs.0[0],
                self.0[1] * rhs.0[1],
                self.0[2] * rhs.0[2],
                self.0[3] * rhs.0[3],
            ])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Simd4;

    #[test]
    fn arithmetic_reverse_and_hsum_match_scalar() {
        let a = Simd4::load(&[1.5, -2.25, 3.75, 4.0]);
        let b = Simd4::load(&[2.0, 4.0, -1.0, 0.5]);
        assert_eq!((a + b).to_array(), [3.5, 1.75, 2.75, 4.5]);
        assert_eq!((a - b).to_array(), [-0.5, -6.25, 4.75, 3.5]);
        assert_eq!((a * b).to_array(), [3.0, -9.0, -3.75, 2.0]);
        assert_eq!(
            a.mul_add(b, Simd4::splat(1.0)).to_array(),
            [4.0, -8.0, -2.75, 3.0]
        );
        assert_eq!(
            Simd4::load_slice_rev(&[10.0, 20.0, 30.0, 40.0, 50.0]).to_array(),
            [40.0, 30.0, 20.0, 10.0]
        );
        assert!((a.hsum() - 7.0).abs() < 1e-6);
        assert_eq!(
            Simd4::new(1.0, 4.0, 9.0, 16.0).sqrt().to_array(),
            [1.0, 2.0, 3.0, 4.0]
        );
        assert_eq!(
            Simd4::new(-1.0, 5.0, 2.0, -3.0)
                .max(Simd4::zero())
                .to_array(),
            [0.0, 5.0, 2.0, 0.0]
        );
        let mut out = [0.0f32; 5];
        Simd4::new(2.0, 4.0, 6.0, 8.0).store_slice(&mut out[1..]);
        assert_eq!(out, [0.0, 2.0, 4.0, 6.0, 8.0]);
    }
}
