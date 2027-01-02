//! Contiguous rewind ring buffer, causal dilated Conv1D (general, grouped, depthwise),
//! Conv1x1, and NAM FiLM modulation layers.
//!
//! All scratch and history buffers are pre-allocated on construction so `process*` and
//! `reset` perform strictly zero heap allocations.

use alloc::vec;
use alloc::vec::Vec;

use crate::gemm::{PackedMatrix, matmul_block, matmul_block_add, matvec};

/// Default internal chunk size for block processing.
pub const DEFAULT_MAX_BLOCK: usize = 64;

/// Contiguous channel-major-per-frame (`[time][c_pad]`) causal history ring buffer.
///
/// Capacity is `max_lookback + rewind_slack + max_block` where
/// `rewind_slack = max_block.max(max_lookback.min(256))`.
/// Incoming blocks are written contiguously; a single `copy_within` rewind runs only when
/// `write_pos + frames > cap`.
#[derive(Debug, Clone)]
pub struct Conv1dRingBuffer {
    channels: usize,
    c_pad: usize,
    max_lookback: usize,
    max_block: usize,
    cap: usize,
    write_pos: usize,
    data: Vec<f32>,
}

impl Conv1dRingBuffer {
    /// Allocate a zero-initialized causal ring buffer for `channels`, `max_lookback`, and `max_block`.
    pub fn new(channels: usize, max_lookback: usize, max_block: usize) -> Self {
        let max_block = max_block.max(1);
        let c_pad = if channels == 0 {
            0
        } else {
            (channels + 3) & !3
        };
        let rewind_slack = max_block.max(max_lookback.min(256));
        let cap = (max_lookback + rewind_slack + max_block).max(1);
        Self {
            channels,
            c_pad,
            max_lookback,
            max_block,
            cap,
            write_pos: max_lookback,
            data: vec![0.0; cap * c_pad],
        }
    }

    /// Clear all history to zero and reset the write cursor without reallocating.
    #[inline]
    pub fn reset(&mut self) {
        self.data.fill(0.0);
        self.write_pos = self.max_lookback;
    }

    #[inline]
    pub fn channels(&self) -> usize {
        self.channels
    }

    #[inline]
    pub fn c_pad(&self) -> usize {
        self.c_pad
    }

    #[inline]
    pub fn max_lookback(&self) -> usize {
        self.max_lookback
    }

    #[inline]
    pub fn max_block(&self) -> usize {
        self.max_block
    }

    #[inline]
    pub fn capacity_frames(&self) -> usize {
        self.cap
    }

    /// Push `frames <= max_block` input frames into the ring buffer, returning the starting
    /// frame index `start_pos` at which they were stored.
    #[inline]
    pub fn push_block(&mut self, input: &[f32], in_stride: usize, frames: usize) -> usize {
        if frames == 0 || self.channels == 0 {
            return self.write_pos;
        }
        let frames = frames.min(self.max_block);

        if self.write_pos + frames > self.cap {
            let src_start = (self.write_pos - self.max_lookback) * self.c_pad;
            let src_end = self.write_pos * self.c_pad;
            self.data.copy_within(src_start..src_end, 0);
            self.write_pos = self.max_lookback;
        }

        let start_pos = self.write_pos;
        if in_stride == self.c_pad && self.channels == self.c_pad {
            let dst_start = start_pos * self.c_pad;
            let len = frames * self.c_pad;
            self.data[dst_start..dst_start + len].copy_from_slice(&input[..len]);
        } else {
            for f in 0..frames {
                let src = f * in_stride;
                let dst = (start_pos + f) * self.c_pad;
                self.data[dst..dst + self.channels]
                    .copy_from_slice(&input[src..src + self.channels]);
            }
        }

        self.write_pos += frames;
        start_pos
    }

    /// Contiguous slice starting at frame `tap_start` (with channel offset `ch_offset`).
    #[inline]
    pub fn slice_from(&self, tap_start: usize, ch_offset: usize) -> &[f32] {
        &self.data[tap_start * self.c_pad + ch_offset..]
    }
}

/// Causal dilated 1D convolution supporting general, grouped (`groups >= 1`), and
/// depthwise (`groups == in_channels == out_channels`) kernels.
///
/// Weight convention follows PyTorch / NAM `nn.Conv1d`:
/// - Flattened shape `(out_channels, in_channels / groups, kernel_size)`
/// - Tap `k = 0` multiplies the oldest sample `t - (kernel_size - 1) * dilation`
/// - Tap `k = kernel_size - 1` multiplies the current sample `t`.
#[derive(Debug, Clone)]
pub struct CausalConv1d {
    in_channels: usize,
    out_channels: usize,
    kernel_size: usize,
    dilation: usize,
    groups: usize,
    in_per_group: usize,
    out_per_group: usize,
    /// `[group][k]` packed `(out_per_group, in_per_group)` matrices (empty when depthwise fast path is used).
    taps: Vec<Vec<PackedMatrix>>,
    /// Depthwise fast path `[k * channels + c]` when `groups == in_channels == out_channels > 1`.
    depthwise_weights: Option<Vec<f32>>,
    bias: Option<Vec<f32>>,
    ring: Conv1dRingBuffer,
}

impl CausalConv1d {
    /// Construct a `CausalConv1d` from PyTorch-layout weights `(out_ch, in_ch / groups, kernel_size)`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_pytorch_weights(
        in_channels: usize,
        out_channels: usize,
        kernel_size: usize,
        dilation: usize,
        groups: usize,
        weights: &[f32],
        bias: Option<Vec<f32>>,
        max_block: usize,
    ) -> Result<Self, &'static str> {
        if in_channels == 0 || out_channels == 0 || kernel_size == 0 || dilation == 0 || groups == 0
        {
            return Err("CausalConv1d dimensions, dilation, and groups must be non-zero");
        }
        if !in_channels.is_multiple_of(groups) || !out_channels.is_multiple_of(groups) {
            return Err("CausalConv1d channels must be divisible by groups");
        }
        let in_per_group = in_channels / groups;
        let out_per_group = out_channels / groups;
        let expected_w = out_channels * in_per_group * kernel_size;
        if weights.len() != expected_w {
            return Err("CausalConv1d weight slice length mismatch");
        }
        if let Some(ref b) = bias
            && b.len() != out_channels
        {
            return Err("CausalConv1d bias length mismatch");
        }

        let max_lookback = (kernel_size - 1) * dilation;
        let ring = Conv1dRingBuffer::new(in_channels, max_lookback, max_block);

        let is_depthwise = groups > 1 && groups == in_channels && groups == out_channels;
        if is_depthwise {
            let mut dw = vec![0.0_f32; kernel_size * in_channels];
            for c in 0..in_channels {
                for k in 0..kernel_size {
                    dw[k * in_channels + c] = weights[c * kernel_size + k];
                }
            }
            return Ok(Self {
                in_channels,
                out_channels,
                kernel_size,
                dilation,
                groups,
                in_per_group,
                out_per_group,
                taps: Vec::new(),
                depthwise_weights: Some(dw),
                bias,
                ring,
            });
        }

        let mut taps = Vec::with_capacity(groups);
        let mut tap_row_major = vec![0.0_f32; out_per_group * in_per_group];
        for g in 0..groups {
            let mut group_taps = Vec::with_capacity(kernel_size);
            let out_base = g * out_per_group;
            for k in 0..kernel_size {
                for o_local in 0..out_per_group {
                    let o = out_base + o_local;
                    for j in 0..in_per_group {
                        let flat = (o * in_per_group + j) * kernel_size + k;
                        tap_row_major[o_local * in_per_group + j] = weights[flat];
                    }
                }
                group_taps.push(PackedMatrix::from_row_major(
                    out_per_group,
                    in_per_group,
                    &tap_row_major,
                ));
            }
            taps.push(group_taps);
        }

        Ok(Self {
            in_channels,
            out_channels,
            kernel_size,
            dilation,
            groups,
            in_per_group,
            out_per_group,
            taps,
            depthwise_weights: None,
            bias,
            ring,
        })
    }

    /// Export weights back to PyTorch-layout `(out_ch, in_ch / groups, kernel_size)`.
    pub fn to_pytorch_weights(&self) -> Vec<f32> {
        let mut out = vec![0.0_f32; self.out_channels * self.in_per_group * self.kernel_size];
        if let Some(ref dw) = self.depthwise_weights {
            for c in 0..self.in_channels {
                for k in 0..self.kernel_size {
                    out[c * self.kernel_size + k] = dw[k * self.in_channels + c];
                }
            }
            return out;
        }
        for g in 0..self.groups {
            let out_base = g * self.out_per_group;
            for k in 0..self.kernel_size {
                let mat = self.taps[g][k].to_row_major();
                for o_local in 0..self.out_per_group {
                    let o = out_base + o_local;
                    for j in 0..self.in_per_group {
                        out[(o * self.in_per_group + j) * self.kernel_size + k] =
                            mat[o_local * self.in_per_group + j];
                    }
                }
            }
        }
        out
    }

    #[inline]
    pub fn reset(&mut self) {
        self.ring.reset();
    }

    #[inline]
    pub fn in_channels(&self) -> usize {
        self.in_channels
    }

    #[inline]
    pub fn out_channels(&self) -> usize {
        self.out_channels
    }

    #[inline]
    pub fn kernel_size(&self) -> usize {
        self.kernel_size
    }

    #[inline]
    pub fn dilation(&self) -> usize {
        self.dilation
    }

    #[inline]
    pub fn groups(&self) -> usize {
        self.groups
    }

    #[inline]
    pub fn bias(&self) -> Option<&[f32]> {
        self.bias.as_deref()
    }

    #[inline]
    pub fn lookback(&self) -> usize {
        (self.kernel_size - 1) * self.dilation
    }

    /// Process a block of `frames` samples (chunked internally if `frames > max_block`).
    pub fn process_block(
        &mut self,
        input: &[f32],
        in_stride: usize,
        frames: usize,
        output: &mut [f32],
        out_stride: usize,
    ) {
        if frames == 0 {
            return;
        }
        let max_blk = self.ring.max_block();
        let mut offset = 0;
        while offset < frames {
            let chunk = (frames - offset).min(max_blk);
            self.process_chunk(
                &input[offset * in_stride..],
                in_stride,
                chunk,
                &mut output[offset * out_stride..],
                out_stride,
            );
            offset += chunk;
        }
    }

    fn process_chunk(
        &mut self,
        input: &[f32],
        in_stride: usize,
        frames: usize,
        output: &mut [f32],
        out_stride: usize,
    ) {
        let start_pos = self.ring.push_block(input, in_stride, frames);
        let c_pad = self.ring.c_pad();

        if let Some(ref dw) = self.depthwise_weights {
            let ch = self.in_channels;
            for f in 0..frames {
                let out_row = &mut output[f * out_stride..f * out_stride + ch];
                if let Some(ref b) = self.bias {
                    out_row.copy_from_slice(b);
                } else {
                    out_row.fill(0.0);
                }
                for k in 0..self.kernel_size {
                    let delay = (self.kernel_size - 1 - k) * self.dilation;
                    let tap_frame = start_pos + f - delay;
                    let in_row = self.ring.slice_from(tap_frame, 0);
                    let w_row = &dw[k * ch..k * ch + ch];
                    for c in 0..ch {
                        out_row[c] += w_row[c] * in_row[c];
                    }
                }
            }
            return;
        }

        if self.groups == 1 {
            let group_taps = &self.taps[0];
            for (k, mat) in group_taps.iter().enumerate() {
                let delay = (self.kernel_size - 1 - k) * self.dilation;
                let tap_start = start_pos - delay;
                let x_frames = self.ring.slice_from(tap_start, 0);
                if k == 0 {
                    matmul_block(
                        mat,
                        x_frames,
                        c_pad,
                        frames,
                        self.bias.as_deref(),
                        output,
                        out_stride,
                    );
                } else {
                    matmul_block_add(mat, x_frames, c_pad, frames, None, output, out_stride);
                }
            }
            return;
        }

        for g in 0..self.groups {
            let in_off = g * self.in_per_group;
            let out_off = g * self.out_per_group;
            let bias_slice = self
                .bias
                .as_deref()
                .map(|b| &b[out_off..out_off + self.out_per_group]);
            let group_taps = &self.taps[g];
            for (k, mat) in group_taps.iter().enumerate() {
                let delay = (self.kernel_size - 1 - k) * self.dilation;
                let tap_start = start_pos - delay;
                let x_frames = self.ring.slice_from(tap_start, in_off);
                let out_frames = &mut output[out_off..];
                if k == 0 {
                    matmul_block(
                        mat, x_frames, c_pad, frames, bias_slice, out_frames, out_stride,
                    );
                } else {
                    matmul_block_add(mat, x_frames, c_pad, frames, None, out_frames, out_stride);
                }
            }
        }
    }
}

/// Specialized `kernel_size = 1` convolution over [`PackedMatrix`], supporting `groups >= 1`.
#[derive(Debug, Clone)]
pub struct Conv1x1 {
    in_channels: usize,
    out_channels: usize,
    groups: usize,
    in_per_group: usize,
    out_per_group: usize,
    weights: Vec<PackedMatrix>,
    bias: Option<Vec<f32>>,
}

impl Conv1x1 {
    /// Construct from PyTorch-layout weights `(out_ch, in_ch / groups)`.
    pub fn from_pytorch_weights(
        in_channels: usize,
        out_channels: usize,
        groups: usize,
        weights: &[f32],
        bias: Option<Vec<f32>>,
    ) -> Result<Self, &'static str> {
        if in_channels == 0 || out_channels == 0 || groups == 0 {
            return Err("Conv1x1 dimensions and groups must be non-zero");
        }
        if !in_channels.is_multiple_of(groups) || !out_channels.is_multiple_of(groups) {
            return Err("Conv1x1 channels must be divisible by groups");
        }
        let in_per_group = in_channels / groups;
        let out_per_group = out_channels / groups;
        if weights.len() != out_channels * in_per_group {
            return Err("Conv1x1 weight length mismatch");
        }
        if let Some(ref b) = bias
            && b.len() != out_channels
        {
            return Err("Conv1x1 bias length mismatch");
        }

        let mut mats = Vec::with_capacity(groups);
        let group_w_len = out_per_group * in_per_group;
        for g in 0..groups {
            let slice = &weights[g * group_w_len..(g + 1) * group_w_len];
            mats.push(PackedMatrix::from_row_major(
                out_per_group,
                in_per_group,
                slice,
            ));
        }

        Ok(Self {
            in_channels,
            out_channels,
            groups,
            in_per_group,
            out_per_group,
            weights: mats,
            bias,
        })
    }

    /// Export weights in row-major `(out_ch, in_ch / groups)` order.
    pub fn to_pytorch_weights(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.out_channels * self.in_per_group);
        for mat in &self.weights {
            out.extend_from_slice(&mat.to_row_major());
        }
        out
    }

    #[inline]
    pub fn in_channels(&self) -> usize {
        self.in_channels
    }

    #[inline]
    pub fn out_channels(&self) -> usize {
        self.out_channels
    }

    #[inline]
    pub fn groups(&self) -> usize {
        self.groups
    }

    #[inline]
    pub fn bias(&self) -> Option<&[f32]> {
        self.bias.as_deref()
    }

    /// Overwrite `output` with `Conv1x1(input)`.
    #[inline]
    pub fn process_block(
        &self,
        input: &[f32],
        in_stride: usize,
        frames: usize,
        output: &mut [f32],
        out_stride: usize,
    ) {
        if frames == 0 {
            return;
        }
        if self.groups == 1 {
            matmul_block(
                &self.weights[0],
                input,
                in_stride,
                frames,
                self.bias.as_deref(),
                output,
                out_stride,
            );
            return;
        }
        for g in 0..self.groups {
            let in_off = g * self.in_per_group;
            let out_off = g * self.out_per_group;
            let bias_slice = self
                .bias
                .as_deref()
                .map(|b| &b[out_off..out_off + self.out_per_group]);
            matmul_block(
                &self.weights[g],
                &input[in_off..],
                in_stride,
                frames,
                bias_slice,
                &mut output[out_off..],
                out_stride,
            );
        }
    }

    /// Accumulate `output += Conv1x1(input)`.
    #[inline]
    pub fn process_block_add(
        &self,
        input: &[f32],
        in_stride: usize,
        frames: usize,
        output: &mut [f32],
        out_stride: usize,
    ) {
        if frames == 0 {
            return;
        }
        if self.groups == 1 {
            matmul_block_add(
                &self.weights[0],
                input,
                in_stride,
                frames,
                self.bias.as_deref(),
                output,
                out_stride,
            );
            return;
        }
        for g in 0..self.groups {
            let in_off = g * self.in_per_group;
            let out_off = g * self.out_per_group;
            let bias_slice = self
                .bias
                .as_deref()
                .map(|b| &b[out_off..out_off + self.out_per_group]);
            matmul_block_add(
                &self.weights[g],
                &input[in_off..],
                in_stride,
                frames,
                bias_slice,
                &mut output[out_off..],
                out_stride,
            );
        }
    }

    /// Single-frame overwrite `output = Conv1x1(input)`.
    #[inline]
    pub fn process_frame(&self, input: &[f32], output: &mut [f32]) {
        if self.groups == 1 {
            matvec(&self.weights[0], input, self.bias.as_deref(), output);
            return;
        }
        for g in 0..self.groups {
            let in_off = g * self.in_per_group;
            let out_off = g * self.out_per_group;
            let bias_slice = self
                .bias
                .as_deref()
                .map(|b| &b[out_off..out_off + self.out_per_group]);
            matvec(
                &self.weights[g],
                &input[in_off..in_off + self.in_per_group],
                bias_slice,
                &mut output[out_off..out_off + self.out_per_group],
            );
        }
    }
}

/// Feature-wise Linear Modulation (FiLM) layer matching NAM v0.7:
/// `Conv1x1(cond_dim, (shift ? 2 : 1) * input_dim, bias = true)` computing
/// `out = x * scale + shift` (when `shift == true`) or `out = x * scale` (when `shift == false`).
#[derive(Debug, Clone)]
pub struct FilmLayer {
    input_dim: usize,
    cond_dim: usize,
    shift: bool,
    conv: Conv1x1,
    max_block: usize,
    scratch: Vec<f32>,
}

impl FilmLayer {
    /// Construct a `FilmLayer` from PyTorch-layout `Conv1x1` weights and bias.
    pub fn new(
        cond_dim: usize,
        input_dim: usize,
        shift: bool,
        groups: usize,
        weights: &[f32],
        bias: Vec<f32>,
        max_block: usize,
    ) -> Result<Self, &'static str> {
        let out_dim = if shift { 2 * input_dim } else { input_dim };
        let conv = Conv1x1::from_pytorch_weights(cond_dim, out_dim, groups, weights, Some(bias))?;
        let max_block = max_block.max(1);
        Ok(Self {
            input_dim,
            cond_dim,
            shift,
            conv,
            max_block,
            scratch: vec![0.0; max_block * out_dim],
        })
    }

    #[inline]
    pub fn input_dim(&self) -> usize {
        self.input_dim
    }

    #[inline]
    pub fn cond_dim(&self) -> usize {
        self.cond_dim
    }

    #[inline]
    pub fn shift(&self) -> bool {
        self.shift
    }

    #[inline]
    pub fn groups(&self) -> usize {
        self.conv.groups()
    }

    #[inline]
    pub fn conv(&self) -> &Conv1x1 {
        &self.conv
    }

    /// Modulate `data` (`[frames][input_dim]` with `data_stride`) in place using `cond`.
    pub fn process_in_place(
        &mut self,
        data: &mut [f32],
        data_stride: usize,
        cond: &[f32],
        cond_stride: usize,
        frames: usize,
    ) {
        if frames == 0 {
            return;
        }
        let out_dim = self.conv.out_channels();
        let dim = self.input_dim;
        let mut offset = 0;

        while offset < frames {
            let chunk = (frames - offset).min(self.max_block);
            self.conv.process_block(
                &cond[offset * cond_stride..],
                cond_stride,
                chunk,
                &mut self.scratch,
                out_dim,
            );

            if self.shift {
                for f in 0..chunk {
                    let row =
                        &mut data[(offset + f) * data_stride..(offset + f) * data_stride + dim];
                    let scale = &self.scratch[f * out_dim..f * out_dim + dim];
                    let shift = &self.scratch[f * out_dim + dim..f * out_dim + 2 * dim];
                    for c in 0..dim {
                        row[c] = row[c] * scale[c] + shift[c];
                    }
                }
            } else {
                for f in 0..chunk {
                    let row =
                        &mut data[(offset + f) * data_stride..(offset + f) * data_stride + dim];
                    let scale = &self.scratch[f * out_dim..f * out_dim + dim];
                    for c in 0..dim {
                        row[c] *= scale[c];
                    }
                }
            }

            offset += chunk;
        }
    }
}
