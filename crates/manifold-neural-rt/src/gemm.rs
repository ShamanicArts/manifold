//! Transposed `[m_blocks][K][8]` packed small-matrix GEMV and 4-frame GEMM kernels.
//!
//! Matrices are padded to multiples of 8 output rows and packed so each reduction step `k`
//! accesses 8 contiguous output weights (`[m_blocks][k_len][8]`), giving optimal vector
//! utilization on x86_64, aarch64, and WebAssembly `simd128`.

use alloc::vec;
use alloc::vec::Vec;

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
use core::arch::wasm32::{f32x4_add, f32x4_mul, v128_load, v128_load32_splat, v128_store};

/// Packed weight matrix stored in `[m_blocks][cols][8]` transposed layout.
///
/// `m_pad = (rows + 7) & !7`, `m_blocks = m_pad / 8`. Padding lanes (`row >= rows`)
/// are always zero-filled.
#[derive(Debug, Clone, PartialEq)]
pub struct PackedMatrix {
    rows: usize,
    cols: usize,
    m_pad: usize,
    m_blocks: usize,
    data: Vec<f32>,
}

impl PackedMatrix {
    /// Allocate a zero-initialized packed matrix of shape `(rows, cols)`.
    pub fn zeros(rows: usize, cols: usize) -> Self {
        let m_pad = (rows + 7) & !7;
        let m_blocks = m_pad / 8;
        Self {
            rows,
            cols,
            m_pad,
            m_blocks,
            data: vec![0.0; m_blocks * cols * 8],
        }
    }

    /// Pack a row-major matrix of shape `(rows, cols)` (`data[r * cols + c]`).
    ///
    /// # Panics
    /// Panics if `data.len() != rows * cols`.
    pub fn from_row_major(rows: usize, cols: usize, data: &[f32]) -> Self {
        assert_eq!(
            data.len(),
            rows * cols,
            "PackedMatrix::from_row_major length mismatch"
        );
        let mut packed = Self::zeros(rows, cols);
        for r in 0..rows {
            let mb = r / 8;
            let lane = r % 8;
            let block_base = mb * cols * 8;
            let row_base = r * cols;
            for k in 0..cols {
                packed.data[block_base + k * 8 + lane] = data[row_base + k];
            }
        }
        packed
    }

    /// Pack a column-major matrix of shape `(rows, cols)` (`data[c * rows + r]`).
    ///
    /// # Panics
    /// Panics if `data.len() != rows * cols`.
    pub fn from_col_major(rows: usize, cols: usize, data: &[f32]) -> Self {
        assert_eq!(
            data.len(),
            rows * cols,
            "PackedMatrix::from_col_major length mismatch"
        );
        let mut packed = Self::zeros(rows, cols);
        for c in 0..cols {
            let col_base = c * rows;
            for r in 0..rows {
                let mb = r / 8;
                let lane = r % 8;
                packed.data[(mb * cols + c) * 8 + lane] = data[col_base + r];
            }
        }
        packed
    }

    /// Unpack weights back to row-major `(rows, cols)` order (for serialization/inspection).
    pub fn to_row_major(&self) -> Vec<f32> {
        let mut out = vec![0.0; self.rows * self.cols];
        for r in 0..self.rows {
            let mb = r / 8;
            let lane = r % 8;
            let block_base = mb * self.cols * 8;
            let row_base = r * self.cols;
            for k in 0..self.cols {
                out[row_base + k] = self.data[block_base + k * 8 + lane];
            }
        }
        out
    }

    #[inline]
    pub fn rows(&self) -> usize {
        self.rows
    }

    #[inline]
    pub fn cols(&self) -> usize {
        self.cols
    }

    #[inline]
    pub fn m_pad(&self) -> usize {
        self.m_pad
    }

    #[inline]
    pub fn m_blocks(&self) -> usize {
        self.m_blocks
    }

    #[inline]
    pub fn as_slice(&self) -> &[f32] {
        &self.data
    }

    #[inline]
    pub fn block_slice(&self, mb: usize) -> &[f32] {
        let block_len = self.cols * 8;
        let start = mb * block_len;
        &self.data[start..start + block_len]
    }
}

/// 1-frame × 8-output fused accumulate: `acc[0..8] += sum_k w_block[k*8 + 0..8] * x[k]`.
///
/// `w_block` must have length `>= x.len() * 8`.
#[inline]
pub fn gemv_1x8_add(w_block: &[f32], x: &[f32], acc: &mut [f32; 8]) {
    let k_len = x.len();
    debug_assert!(w_block.len() >= k_len * 8);

    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        if w_block.len() < k_len * 8 {
            return;
        }
        // SAFETY: `acc` holds 8 contiguous f32s; `w_block` has at least `k_len * 8` f32s;
        // `x` has `k_len` f32s. On wasm32, `v128_load`/`v128_store` allow unaligned accesses.
        unsafe {
            let acc_ptr = acc.as_mut_ptr();
            let mut a0 = v128_load(acc_ptr as *const _);
            let mut a1 = v128_load(acc_ptr.add(4) as *const _);
            let mut w_ptr = w_block.as_ptr();
            let x_ptr = x.as_ptr();

            for k in 0..k_len {
                let vx = v128_load32_splat(x_ptr.add(k) as *const _);
                let w0 = v128_load(w_ptr as *const _);
                let w1 = v128_load(w_ptr.add(4) as *const _);
                a0 = f32x4_add(a0, f32x4_mul(w0, vx));
                a1 = f32x4_add(a1, f32x4_mul(w1, vx));
                w_ptr = w_ptr.add(8);
            }

            v128_store(acc_ptr as *mut _, a0);
            v128_store(acc_ptr.add(4) as *mut _, a1);
        }
    }

    #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
    {
        let mut a0 = acc[0];
        let mut a1 = acc[1];
        let mut a2 = acc[2];
        let mut a3 = acc[3];
        let mut a4 = acc[4];
        let mut a5 = acc[5];
        let mut a6 = acc[6];
        let mut a7 = acc[7];

        for (k, &xk) in x.iter().enumerate() {
            let w = &w_block[k * 8..k * 8 + 8];
            a0 += w[0] * xk;
            a1 += w[1] * xk;
            a2 += w[2] * xk;
            a3 += w[3] * xk;
            a4 += w[4] * xk;
            a5 += w[5] * xk;
            a6 += w[6] * xk;
            a7 += w[7] * xk;
        }

        acc[0] = a0;
        acc[1] = a1;
        acc[2] = a2;
        acc[3] = a3;
        acc[4] = a4;
        acc[5] = a5;
        acc[6] = a6;
        acc[7] = a7;
    }
}

/// 4-frame × 8-output fused accumulate:
/// `acc[f][0..8] += sum_k w_block[k*8 + 0..8] * x_f[k]` for `f in 0..4`.
///
/// Uses 8 `v128` accumulators + 2 weight vectors + 4 splatted inputs (14 live registers)
/// under WebAssembly `simd128`, and scalar-unrolled registers elsewhere.
#[inline]
pub fn gemm_4x8_add(
    w_block: &[f32],
    x0: &[f32],
    x1: &[f32],
    x2: &[f32],
    x3: &[f32],
    acc: &mut [[f32; 8]; 4],
) {
    let k_len = x0.len();
    debug_assert_eq!(x1.len(), k_len);
    debug_assert_eq!(x2.len(), k_len);
    debug_assert_eq!(x3.len(), k_len);
    debug_assert!(w_block.len() >= k_len * 8);

    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        if w_block.len() < k_len * 8 || x1.len() < k_len || x2.len() < k_len || x3.len() < k_len {
            return;
        }
        // SAFETY: All pointers are valid for the loop bounds checked above; wasm32 `v128_load`
        // and `v128_store` accept arbitrary alignment.
        unsafe {
            let p0 = acc[0].as_mut_ptr();
            let p1 = acc[1].as_mut_ptr();
            let p2 = acc[2].as_mut_ptr();
            let p3 = acc[3].as_mut_ptr();

            let mut a00 = v128_load(p0 as *const _);
            let mut a01 = v128_load(p0.add(4) as *const _);
            let mut a10 = v128_load(p1 as *const _);
            let mut a11 = v128_load(p1.add(4) as *const _);
            let mut a20 = v128_load(p2 as *const _);
            let mut a21 = v128_load(p2.add(4) as *const _);
            let mut a30 = v128_load(p3 as *const _);
            let mut a31 = v128_load(p3.add(4) as *const _);

            let mut w_ptr = w_block.as_ptr();
            let x0_ptr = x0.as_ptr();
            let x1_ptr = x1.as_ptr();
            let x2_ptr = x2.as_ptr();
            let x3_ptr = x3.as_ptr();

            for k in 0..k_len {
                let w0 = v128_load(w_ptr as *const _);
                let w1 = v128_load(w_ptr.add(4) as *const _);

                let vx0 = v128_load32_splat(x0_ptr.add(k) as *const _);
                let vx1 = v128_load32_splat(x1_ptr.add(k) as *const _);
                let vx2 = v128_load32_splat(x2_ptr.add(k) as *const _);
                let vx3 = v128_load32_splat(x3_ptr.add(k) as *const _);

                a00 = f32x4_add(a00, f32x4_mul(w0, vx0));
                a01 = f32x4_add(a01, f32x4_mul(w1, vx0));
                a10 = f32x4_add(a10, f32x4_mul(w0, vx1));
                a11 = f32x4_add(a11, f32x4_mul(w1, vx1));
                a20 = f32x4_add(a20, f32x4_mul(w0, vx2));
                a21 = f32x4_add(a21, f32x4_mul(w1, vx2));
                a30 = f32x4_add(a30, f32x4_mul(w0, vx3));
                a31 = f32x4_add(a31, f32x4_mul(w1, vx3));

                w_ptr = w_ptr.add(8);
            }

            v128_store(p0 as *mut _, a00);
            v128_store(p0.add(4) as *mut _, a01);
            v128_store(p1 as *mut _, a10);
            v128_store(p1.add(4) as *mut _, a11);
            v128_store(p2 as *mut _, a20);
            v128_store(p2.add(4) as *mut _, a21);
            v128_store(p3 as *mut _, a30);
            v128_store(p3.add(4) as *mut _, a31);
        }
    }

    #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
    {
        let mut r0 = acc[0];
        let mut r1 = acc[1];
        let mut r2 = acc[2];
        let mut r3 = acc[3];

        for k in 0..k_len {
            let w = &w_block[k * 8..k * 8 + 8];
            let s0 = x0[k];
            let s1 = x1[k];
            let s2 = x2[k];
            let s3 = x3[k];

            for lane in 0..8 {
                let wk = w[lane];
                r0[lane] += wk * s0;
                r1[lane] += wk * s1;
                r2[lane] += wk * s2;
                r3[lane] += wk * s3;
            }
        }

        acc[0] = r0;
        acc[1] = r1;
        acc[2] = r2;
        acc[3] = r3;
    }
}

/// Overwrite `out[0..mat.rows()]` with `mat * x[0..mat.cols()] + bias`.
#[inline]
pub fn matvec(mat: &PackedMatrix, x: &[f32], bias: Option<&[f32]>, out: &mut [f32]) {
    let rows = mat.rows();
    let cols = mat.cols();
    if rows == 0 || x.len() < cols || out.len() < rows {
        return;
    }
    let x_slice = &x[..cols];

    for mb in 0..mat.m_blocks() {
        let row_start = mb * 8;
        let rem = (rows - row_start).min(8);
        let mut acc = [0.0_f32; 8];
        if let Some(b) = bias
            && b.len() >= row_start + rem
        {
            acc[..rem].copy_from_slice(&b[row_start..row_start + rem]);
        }
        gemv_1x8_add(mat.block_slice(mb), x_slice, &mut acc);
        out[row_start..row_start + rem].copy_from_slice(&acc[..rem]);
    }
}

/// Accumulate `out[0..mat.rows()] += mat * x[0..mat.cols()] + bias`.
#[inline]
pub fn matvec_add(mat: &PackedMatrix, x: &[f32], bias: Option<&[f32]>, out: &mut [f32]) {
    let rows = mat.rows();
    let cols = mat.cols();
    if rows == 0 || x.len() < cols || out.len() < rows {
        return;
    }
    let x_slice = &x[..cols];

    for mb in 0..mat.m_blocks() {
        let row_start = mb * 8;
        let rem = (rows - row_start).min(8);
        let mut acc = [0.0_f32; 8];
        acc[..rem].copy_from_slice(&out[row_start..row_start + rem]);
        if let Some(b) = bias
            && b.len() >= row_start + rem
        {
            for lane in 0..rem {
                acc[lane] += b[row_start + lane];
            }
        }
        gemv_1x8_add(mat.block_slice(mb), x_slice, &mut acc);
        out[row_start..row_start + rem].copy_from_slice(&acc[..rem]);
    }
}

/// Block matrix multiply (overwrite):
/// `out_frames[f][0..rows] = mat * x_frames[f][0..cols] + bias` for `f in 0..frames`.
///
/// Chunks `frames` by 4 using [`gemm_4x8_add`] and finishes any remainder with [`gemv_1x8_add`].
#[inline]
pub fn matmul_block(
    mat: &PackedMatrix,
    x_frames: &[f32],
    frame_stride: usize,
    frames: usize,
    bias: Option<&[f32]>,
    out_frames: &mut [f32],
    out_stride: usize,
) {
    let rows = mat.rows();
    let cols = mat.cols();
    if rows == 0 || frames == 0 {
        return;
    }
    let needed_x = (frames - 1) * frame_stride + cols;
    let needed_out = (frames - 1) * out_stride + rows;
    if x_frames.len() < needed_x || out_frames.len() < needed_out {
        return;
    }

    let mut f = 0;
    while f + 4 <= frames {
        let x0 = &x_frames[f * frame_stride..f * frame_stride + cols];
        let x1 = &x_frames[(f + 1) * frame_stride..(f + 1) * frame_stride + cols];
        let x2 = &x_frames[(f + 2) * frame_stride..(f + 2) * frame_stride + cols];
        let x3 = &x_frames[(f + 3) * frame_stride..(f + 3) * frame_stride + cols];

        for mb in 0..mat.m_blocks() {
            let row_start = mb * 8;
            let rem = (rows - row_start).min(8);
            let mut acc = [[0.0_f32; 8]; 4];
            if let Some(b) = bias
                && b.len() >= row_start + rem
            {
                let bs = &b[row_start..row_start + rem];
                acc[0][..rem].copy_from_slice(bs);
                acc[1][..rem].copy_from_slice(bs);
                acc[2][..rem].copy_from_slice(bs);
                acc[3][..rem].copy_from_slice(bs);
            }
            gemm_4x8_add(mat.block_slice(mb), x0, x1, x2, x3, &mut acc);

            for (i, row_acc) in acc.iter().enumerate() {
                let dst = (f + i) * out_stride + row_start;
                out_frames[dst..dst + rem].copy_from_slice(&row_acc[..rem]);
            }
        }
        f += 4;
    }

    while f < frames {
        let xf = &x_frames[f * frame_stride..f * frame_stride + cols];
        let out_f = &mut out_frames[f * out_stride..f * out_stride + rows];
        matvec(mat, xf, bias, out_f);
        f += 1;
    }
}

/// Block matrix multiply (accumulate):
/// `out_frames[f][0..rows] += mat * x_frames[f][0..cols] + bias` for `f in 0..frames`.
///
/// Chunks `frames` by 4 using [`gemm_4x8_add`] and finishes any remainder with [`gemv_1x8_add`].
#[inline]
pub fn matmul_block_add(
    mat: &PackedMatrix,
    x_frames: &[f32],
    frame_stride: usize,
    frames: usize,
    bias: Option<&[f32]>,
    out_frames: &mut [f32],
    out_stride: usize,
) {
    let rows = mat.rows();
    let cols = mat.cols();
    if rows == 0 || frames == 0 {
        return;
    }
    let needed_x = (frames - 1) * frame_stride + cols;
    let needed_out = (frames - 1) * out_stride + rows;
    if x_frames.len() < needed_x || out_frames.len() < needed_out {
        return;
    }

    let mut f = 0;
    while f + 4 <= frames {
        let x0 = &x_frames[f * frame_stride..f * frame_stride + cols];
        let x1 = &x_frames[(f + 1) * frame_stride..(f + 1) * frame_stride + cols];
        let x2 = &x_frames[(f + 2) * frame_stride..(f + 2) * frame_stride + cols];
        let x3 = &x_frames[(f + 3) * frame_stride..(f + 3) * frame_stride + cols];

        for mb in 0..mat.m_blocks() {
            let row_start = mb * 8;
            let rem = (rows - row_start).min(8);
            let mut acc = [[0.0_f32; 8]; 4];
            for (i, row_acc) in acc.iter_mut().enumerate() {
                let src = (f + i) * out_stride + row_start;
                row_acc[..rem].copy_from_slice(&out_frames[src..src + rem]);
                if let Some(b) = bias
                    && b.len() >= row_start + rem
                {
                    for lane in 0..rem {
                        row_acc[lane] += b[row_start + lane];
                    }
                }
            }
            gemm_4x8_add(mat.block_slice(mb), x0, x1, x2, x3, &mut acc);

            for (i, row_acc) in acc.iter().enumerate() {
                let dst = (f + i) * out_stride + row_start;
                out_frames[dst..dst + rem].copy_from_slice(&row_acc[..rem]);
            }
        }
        f += 4;
    }

    while f < frames {
        let xf = &x_frames[f * frame_stride..f * frame_stride + cols];
        let out_f = &mut out_frames[f * out_stride..f * out_stride + rows];
        matvec_add(mat, xf, bias, out_f);
        f += 1;
    }
}
