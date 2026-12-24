//! Pure, allocation-free, sample-accurate timeline primitives.
//!
//! Everything in this module is safe for the audio `process()` callback: no
//! heap allocation, no locking, no panics, and saturating arithmetic around
//! `u64` sample positions.

use core::f64::consts::FRAC_PI_2;

/// Shape of a clip fade or crossfade ramp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FadeCurve {
    Linear,
    EqualPower,
    Exponential,
    SCurve,
}

/// Gain of a fade window at `pos` (0-based sample inside the window).
///
/// `len == 0` is a transparent no-op and always returns `1.0`. For a non-empty
/// window, `pos >= len` returns `1.0` for a fade-in and `0.0` for a fade-out.
pub fn fade_gain(pos: u64, len: u64, curve: FadeCurve, fade_in: bool) -> f32 {
    if len == 0 {
        return 1.0;
    }
    if pos >= len {
        return if fade_in { 1.0 } else { 0.0 };
    }
    let t = pos as f64 / len as f64;
    let gain = if fade_in {
        match curve {
            FadeCurve::Linear => t,
            FadeCurve::EqualPower => (t * FRAC_PI_2).sin(),
            FadeCurve::Exponential => t * t,
            FadeCurve::SCurve => t * t * (3.0 - 2.0 * t),
        }
    } else {
        match curve {
            FadeCurve::Linear => 1.0 - t,
            FadeCurve::EqualPower => (t * FRAC_PI_2).cos(),
            FadeCurve::Exponential => {
                let remaining = 1.0 - t;
                remaining * remaining
            }
            FadeCurve::SCurve => 1.0 - t * t * (3.0 - 2.0 * t),
        }
    };
    (gain as f32).clamp(0.0, 1.0)
}

/// A clip placed on a timeline, reading from an underlying source media buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimelineClip {
    /// Inclusive timeline start sample.
    pub start_sample: u64,
    /// Exclusive timeline end sample; `end_sample <= start_sample` is empty.
    pub end_sample: u64,
    /// Initial read position in the clip's source media.
    pub source_offset: u64,
    /// Optional loop region length relative to `source_offset`.
    pub loop_length: Option<u64>,
    pub fade_in_samples: u64,
    pub fade_in_curve: FadeCurve,
    pub fade_out_samples: u64,
    pub fade_out_curve: FadeCurve,
    pub gain: f32,
    pub muted: bool,
}

impl TimelineClip {
    /// Combined clip gain, fade-in, and fade-out at a timeline sample.
    ///
    /// Returns `0.0` when muted, empty, or outside `[start_sample, end_sample)`,
    /// or when `gain` is non-finite or non-positive. Fade windows are clamped
    /// to the clip duration and multiplied when they overlap, so degenerate
    /// fade lengths never divide by zero.
    pub fn clip_gain_at(&self, timeline_sample: u64) -> f32 {
        if self.muted
            || self.end_sample <= self.start_sample
            || !self.gain.is_finite()
            || self.gain <= 0.0
        {
            return 0.0;
        }
        if timeline_sample < self.start_sample || timeline_sample >= self.end_sample {
            return 0.0;
        }

        let duration = self.end_sample - self.start_sample;
        let offset = timeline_sample - self.start_sample;
        let mut gain = self.gain;

        let fade_in_len = self.fade_in_samples.min(duration);
        if fade_in_len > 0 {
            gain *= fade_gain(offset, fade_in_len, self.fade_in_curve, true);
        }

        let fade_out_len = self.fade_out_samples.min(duration);
        if fade_out_len > 0 {
            let fade_start = duration - fade_out_len;
            if offset >= fade_start {
                gain *= fade_gain(
                    offset - fade_start,
                    fade_out_len,
                    self.fade_out_curve,
                    false,
                );
            }
        }

        gain
    }
}

/// One contiguous source read covered by a render block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockClipSlice {
    /// Offset inside the render block, in `0..block_frames`.
    pub block_offset: usize,
    /// Contiguous frames before clip end or a clip-internal loop wrap.
    pub frames: usize,
    /// Timeline sample matching `block_offset`.
    pub timeline_start: u64,
    /// Contiguous source media start frame.
    pub source_start: u64,
    /// True if this slice begins directly on a clip-internal loop wrap.
    pub wrapped_at_start: bool,
}

/// Slice a clip's intersection with a render block into contiguous source reads.
///
/// Splits at clip ends, block bounds, and every clip-internal loop wrap. Writes
/// at most `out.len()` slices and returns the number written.
pub fn slice_clip_for_block(
    clip: &TimelineClip,
    block_start: u64,
    block_frames: usize,
    out: &mut [BlockClipSlice],
) -> usize {
    if block_frames == 0 || out.is_empty() || clip.end_sample <= clip.start_sample {
        return 0;
    }

    let block_end = block_start.saturating_add(block_frames as u64);
    let seg_start = block_start.max(clip.start_sample);
    let seg_end = block_end.min(clip.end_sample);
    if seg_start >= seg_end {
        return 0;
    }

    let loop_len = match clip.loop_length {
        Some(len) if len > 0 => len,
        _ => 0,
    };

    let mut cur = seg_start;
    let mut written = 0usize;
    while cur < seg_end && written < out.len() {
        let clip_pos = cur - clip.start_sample;
        let (source_start, until_wrap, wrapped_at_start) = if loop_len > 0 {
            let phase = clip_pos % loop_len;
            (
                clip.source_offset.saturating_add(phase),
                loop_len - phase,
                clip_pos > 0 && phase == 0,
            )
        } else {
            (clip.source_offset.saturating_add(clip_pos), u64::MAX, false)
        };

        let remaining = seg_end - cur;
        let chunk = remaining.min(until_wrap);
        out[written] = BlockClipSlice {
            block_offset: (cur - block_start).min(usize::MAX as u64) as usize,
            frames: chunk.min(usize::MAX as u64) as usize,
            timeline_start: cur,
            source_start,
            wrapped_at_start,
        };
        cur += chunk;
        written += 1;
    }
    written
}

/// One contiguous transport span covered by a render block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransportLoopSlice {
    /// Offset inside the render block.
    pub block_offset: usize,
    /// Contiguous frames before the next transport loop wrap.
    pub frames: usize,
    /// Timeline sample matching `block_offset`.
    pub timeline_start: u64,
    /// True if this slice starts on a wrap generated inside this call.
    pub wrapped_at_start: bool,
}

/// Split a render block at transport loop boundaries.
///
/// Wraps at `loop_end` back to `loop_start`, including multiple wraps when the
/// loop is shorter than the block. If `loop_end <= loop_start` or
/// `cursor >= loop_end`, the block passes through linearly without looping.
/// Returns `(slices_written, next_cursor)`; `next_cursor` is always the cursor
/// after all `block_frames`, even if `out` was too small to hold every slice.
pub fn split_block_for_transport_loop(
    cursor: u64,
    block_frames: usize,
    loop_start: u64,
    loop_end: u64,
    out: &mut [TransportLoopSlice],
) -> (usize, u64) {
    if block_frames == 0 {
        return (0, cursor);
    }

    let total = block_frames as u64;
    if loop_end <= loop_start || cursor >= loop_end {
        let next_cursor = cursor.saturating_add(total);
        if out.is_empty() {
            return (0, next_cursor);
        }
        out[0] = TransportLoopSlice {
            block_offset: 0,
            frames: block_frames,
            timeline_start: cursor,
            wrapped_at_start: false,
        };
        return (1, next_cursor);
    }

    let loop_len = loop_end - loop_start;
    let distance_to_wrap = loop_end - cursor;
    let next_cursor = if total < distance_to_wrap {
        cursor + total
    } else {
        let after_wrap = total - distance_to_wrap;
        loop_start + (after_wrap % loop_len)
    };

    let mut cur = cursor;
    let mut offset = 0usize;
    let mut written = 0usize;
    let mut wrapped = false;
    while offset < block_frames && written < out.len() {
        let remaining_until_wrap = loop_end - cur;
        let frames_left = block_frames - offset;
        let take = remaining_until_wrap.min(frames_left as u64) as usize;
        out[written] = TransportLoopSlice {
            block_offset: offset,
            frames: take,
            timeline_start: cur,
            wrapped_at_start: wrapped,
        };
        written += 1;
        offset += take;
        cur += take as u64;
        if cur == loop_end {
            cur = loop_start;
            wrapped = true;
        }
    }

    (written, next_cursor)
}

/// Punch-in/out recording window with smooth crossfaded edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PunchWindow {
    pub punch_in: Option<u64>,
    pub punch_out: Option<u64>,
    pub armed: bool,
    pub crossfade_samples: u64,
}

impl PunchWindow {
    /// Whether transport at `sample` is inside the armed punch region.
    pub fn is_recording_at(&self, sample: u64) -> bool {
        if !self.armed {
            return false;
        }
        if let Some(start) = self.punch_in
            && sample < start
        {
            return false;
        }
        if let Some(end) = self.punch_out
            && sample >= end
        {
            return false;
        }
        true
    }

    /// Punch gain at `sample`: `0.0` when unarmed or outside the window, with
    /// a fade-in starting at `punch_in` and a fade-out ending at `punch_out`.
    pub fn punch_gain_at(&self, sample: u64) -> f32 {
        if !self.armed {
            return 0.0;
        }
        if let (Some(start), Some(end)) = (self.punch_in, self.punch_out)
            && end <= start
        {
            return 0.0;
        }

        let fade_len = match (self.punch_in, self.punch_out) {
            (Some(start), Some(end)) => self.crossfade_samples.min(end - start),
            (None, Some(end)) => self.crossfade_samples.min(end),
            _ => self.crossfade_samples,
        };

        let mut gain = 1.0f32;
        if let Some(start) = self.punch_in {
            if sample < start {
                return 0.0;
            }
            gain *= fade_gain(sample - start, fade_len, FadeCurve::Linear, true);
        }
        if let Some(end) = self.punch_out {
            if sample >= end {
                return 0.0;
            }
            if fade_len > 0 {
                let fade_start = end - fade_len;
                if sample >= fade_start {
                    gain *= fade_gain(sample - fade_start, fade_len, FadeCurve::Linear, false);
                }
            }
        }
        gain
    }

    /// Fill `out` with punch gains beginning at `block_start`.
    pub fn fill_punch_envelope(&self, block_start: u64, out: &mut [f32]) {
        for (index, slot) in out.iter_mut().enumerate() {
            *slot = self.punch_gain_at(block_start.saturating_add(index as u64));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX_BLOCK: usize = 256;

    fn source_sample(index: u64) -> f32 {
        let mixed = (index % 4093) as f32;
        (mixed * 0.017).sin() * 0.3 + 0.05
    }

    fn render_timeline(pattern: &[usize], total_frames: usize) -> Vec<f32> {
        let clip = TimelineClip {
            start_sample: 300,
            end_sample: 3500,
            source_offset: 11,
            loop_length: Some(97),
            fade_in_samples: 400,
            fade_in_curve: FadeCurve::SCurve,
            fade_out_samples: 600,
            fade_out_curve: FadeCurve::EqualPower,
            gain: 0.8,
            muted: false,
        };
        let punch = PunchWindow {
            punch_in: Some(500),
            punch_out: Some(3400),
            armed: true,
            crossfade_samples: 128,
        };

        let mut output = Vec::with_capacity(total_frames);
        let mut rendered = 0usize;
        let mut pattern_index = 0usize;
        let mut cursor = 0u64;
        let mut block_buf = [0.0f32; MAX_BLOCK];
        let mut env_buf = [0.0f32; MAX_BLOCK];
        let mut transport_slices = [TransportLoopSlice {
            block_offset: 0,
            frames: 0,
            timeline_start: 0,
            wrapped_at_start: false,
        }; 32];
        let mut clip_slices = [BlockClipSlice {
            block_offset: 0,
            frames: 0,
            timeline_start: 0,
            source_start: 0,
            wrapped_at_start: false,
        }; 64];

        while rendered < total_frames {
            let requested = pattern[pattern_index % pattern.len()].min(MAX_BLOCK);
            pattern_index += 1;
            let block_frames = requested.min(total_frames - rendered);
            block_buf[..block_frames].fill(0.0);

            let (transport_count, next_cursor) = split_block_for_transport_loop(
                cursor,
                block_frames,
                250,
                3900,
                &mut transport_slices,
            );

            for transport_slice in &transport_slices[..transport_count] {
                let frames = transport_slice.frames;
                punch.fill_punch_envelope(transport_slice.timeline_start, &mut env_buf[..frames]);
                let clip_count = slice_clip_for_block(
                    &clip,
                    transport_slice.timeline_start,
                    frames,
                    &mut clip_slices,
                );
                for clip_slice in &clip_slices[..clip_count] {
                    for j in 0..clip_slice.frames {
                        let transport_offset = clip_slice.block_offset + j;
                        let timeline_sample = clip_slice.timeline_start + j as u64;
                        let source_index = clip_slice.source_start + j as u64;
                        let block_index = transport_slice.block_offset + transport_offset;
                        block_buf[block_index] = source_sample(source_index)
                            * clip.clip_gain_at(timeline_sample)
                            * env_buf[transport_offset];
                    }
                }
            }

            output.extend_from_slice(&block_buf[..block_frames]);
            cursor = next_cursor;
            rendered += block_frames;
        }
        output
    }

    #[test]
    fn irregular_block_partition_invariance_is_bit_exact() {
        let single = render_timeline(&[1], 4096);
        let irregular = render_timeline(&[17, 64, 113, 29, 128], 4096);
        let whole = render_timeline(&[256], 4096);

        assert_eq!(single.len(), 4096);
        assert!(single.iter().all(|sample| sample.is_finite()));
        assert!(single.iter().any(|sample| sample.abs() > 1e-3));
        for index in 0..single.len() {
            assert_eq!(
                single[index].to_bits(),
                irregular[index].to_bits(),
                "irregular partition mismatch at sample {index}"
            );
            assert_eq!(
                single[index].to_bits(),
                whole[index].to_bits(),
                "whole-block partition mismatch at sample {index}"
            );
        }
    }

    #[test]
    fn equal_power_crossfade_keeps_constant_power() {
        let fade_len = 512u64;
        for pos in 0..fade_len {
            let gain_in = fade_gain(pos, fade_len, FadeCurve::EqualPower, true);
            let gain_out = fade_gain(pos, fade_len, FadeCurve::EqualPower, false);
            let power = gain_in * gain_in + gain_out * gain_out;
            assert!((power - 1.0).abs() < 1e-6, "power {power} at {pos}");
        }

        let overlap_start = 1536u64;
        let overlap_end = 2048u64;
        let outgoing = TimelineClip {
            start_sample: 0,
            end_sample: overlap_end,
            source_offset: 0,
            loop_length: None,
            fade_in_samples: 0,
            fade_in_curve: FadeCurve::Linear,
            fade_out_samples: fade_len,
            fade_out_curve: FadeCurve::EqualPower,
            gain: 1.0,
            muted: false,
        };
        let incoming = TimelineClip {
            start_sample: overlap_start,
            end_sample: 3584,
            source_offset: 0,
            loop_length: None,
            fade_in_samples: fade_len,
            fade_in_curve: FadeCurve::EqualPower,
            fade_out_samples: 0,
            fade_out_curve: FadeCurve::Linear,
            gain: 1.0,
            muted: false,
        };

        for sample in overlap_start..overlap_end {
            let gain_out = outgoing.clip_gain_at(sample);
            let gain_in = incoming.clip_gain_at(sample);
            let power = gain_in * gain_in + gain_out * gain_out;
            assert!(
                (power - 1.0).abs() < 1e-6,
                "crossfade power {power} at sample {sample}"
            );
        }
    }

    #[test]
    fn short_transport_loop_splits_multiple_wraps() {
        let mut slices = [TransportLoopSlice {
            block_offset: 0,
            frames: 0,
            timeline_start: 0,
            wrapped_at_start: false,
        }; 8];
        let (count, next_cursor) = split_block_for_transport_loop(100, 64, 100, 119, &mut slices);
        assert_eq!(count, 4);
        assert_eq!(next_cursor, 107);
        assert_eq!(
            &slices[..count],
            &[
                TransportLoopSlice {
                    block_offset: 0,
                    frames: 19,
                    timeline_start: 100,
                    wrapped_at_start: false,
                },
                TransportLoopSlice {
                    block_offset: 19,
                    frames: 19,
                    timeline_start: 100,
                    wrapped_at_start: true,
                },
                TransportLoopSlice {
                    block_offset: 38,
                    frames: 19,
                    timeline_start: 100,
                    wrapped_at_start: true,
                },
                TransportLoopSlice {
                    block_offset: 57,
                    frames: 7,
                    timeline_start: 100,
                    wrapped_at_start: true,
                },
            ]
        );
        assert_eq!(slices[..count].iter().map(|s| s.frames).sum::<usize>(), 64);

        let mut single_samples = Vec::with_capacity(64);
        let mut cursor = 100u64;
        for _ in 0..64 {
            let mut one = [TransportLoopSlice {
                block_offset: 0,
                frames: 0,
                timeline_start: 0,
                wrapped_at_start: false,
            }; 1];
            let (one_count, next) = split_block_for_transport_loop(cursor, 1, 100, 119, &mut one);
            assert_eq!(one_count, 1);
            assert_eq!(one[0].frames, 1);
            single_samples.push(one[0].timeline_start);
            cursor = next;
        }
        assert_eq!(cursor, next_cursor);

        let expanded: Vec<u64> = slices[..count]
            .iter()
            .flat_map(|slice| {
                (0..slice.frames).map(move |offset| slice.timeline_start + offset as u64)
            })
            .collect();
        assert_eq!(expanded, single_samples);
    }

    #[test]
    fn clip_slicing_wraps_source_and_clamps_to_block() {
        let clip = TimelineClip {
            start_sample: 100,
            end_sample: 130,
            source_offset: 50,
            loop_length: Some(7),
            fade_in_samples: 0,
            fade_in_curve: FadeCurve::Linear,
            fade_out_samples: 0,
            fade_out_curve: FadeCurve::Linear,
            gain: 1.0,
            muted: false,
        };
        let mut slices = [BlockClipSlice {
            block_offset: 0,
            frames: 0,
            timeline_start: 0,
            source_start: 0,
            wrapped_at_start: false,
        }; 8];

        let count = slice_clip_for_block(&clip, 103, 20, &mut slices);
        assert_eq!(count, 4);
        assert_eq!(
            &slices[..count],
            &[
                BlockClipSlice {
                    block_offset: 0,
                    frames: 4,
                    timeline_start: 103,
                    source_start: 53,
                    wrapped_at_start: false,
                },
                BlockClipSlice {
                    block_offset: 4,
                    frames: 7,
                    timeline_start: 107,
                    source_start: 50,
                    wrapped_at_start: true,
                },
                BlockClipSlice {
                    block_offset: 11,
                    frames: 7,
                    timeline_start: 114,
                    source_start: 50,
                    wrapped_at_start: true,
                },
                BlockClipSlice {
                    block_offset: 18,
                    frames: 2,
                    timeline_start: 121,
                    source_start: 50,
                    wrapped_at_start: true,
                },
            ]
        );

        let tail_count = slice_clip_for_block(&clip, 125, 10, &mut slices);
        assert_eq!(tail_count, 2);
        assert_eq!(slices[0].timeline_start, 125);
        assert_eq!(slices[0].frames, 3);
        assert_eq!(slices[0].source_start, 54);
        assert!(!slices[0].wrapped_at_start);
        assert_eq!(slices[1].block_offset, 3);
        assert_eq!(slices[1].frames, 2);
        assert_eq!(slices[1].timeline_start, 128);
        assert_eq!(slices[1].source_start, 50);
        assert!(slices[1].wrapped_at_start);

        assert_eq!(slice_clip_for_block(&clip, 0, 50, &mut slices), 0);
        assert_eq!(slice_clip_for_block(&clip, 130, 50, &mut slices), 0);

        let unlooped = TimelineClip {
            loop_length: None,
            ..clip
        };
        let plain_count = slice_clip_for_block(&unlooped, 103, 20, &mut slices);
        assert_eq!(plain_count, 1);
        assert_eq!(slices[0].frames, 20);
        assert_eq!(slices[0].source_start, 53);
        assert!(!slices[0].wrapped_at_start);
    }

    #[test]
    fn punch_window_recording_and_envelope() {
        let window = PunchWindow {
            punch_in: Some(100),
            punch_out: Some(200),
            armed: true,
            crossfade_samples: 10,
        };
        assert!(!window.is_recording_at(99));
        assert!(window.is_recording_at(100));
        assert!(window.is_recording_at(199));
        assert!(!window.is_recording_at(200));
        assert_eq!(window.punch_gain_at(99), 0.0);
        assert_eq!(window.punch_gain_at(100), 0.0);
        assert!((window.punch_gain_at(105) - 0.5).abs() < 1e-6);
        assert_eq!(window.punch_gain_at(110), 1.0);
        assert_eq!(window.punch_gain_at(189), 1.0);
        assert_eq!(window.punch_gain_at(190), 1.0);
        assert!((window.punch_gain_at(195) - 0.5).abs() < 1e-6);
        assert!((window.punch_gain_at(199) - 0.1).abs() < 1e-6);
        assert_eq!(window.punch_gain_at(200), 0.0);

        let mut envelope = [0.0f32; 110];
        window.fill_punch_envelope(95, &mut envelope);
        for (offset, gain) in envelope.iter().enumerate() {
            assert_eq!(*gain, window.punch_gain_at(95 + offset as u64));
        }

        let disarmed = PunchWindow {
            armed: false,
            ..window
        };
        assert!(!disarmed.is_recording_at(150));
        assert_eq!(disarmed.punch_gain_at(150), 0.0);

        let hard_edges = PunchWindow {
            punch_in: Some(100),
            punch_out: Some(200),
            armed: true,
            crossfade_samples: 0,
        };
        assert_eq!(hard_edges.punch_gain_at(100), 1.0);
        assert_eq!(hard_edges.punch_gain_at(199), 1.0);
        assert_eq!(hard_edges.punch_gain_at(200), 0.0);

        let overlapping_crossfade = PunchWindow {
            punch_in: Some(100),
            punch_out: Some(110),
            armed: true,
            crossfade_samples: 100,
        };
        assert_eq!(overlapping_crossfade.punch_gain_at(100), 0.0);
        let midpoint = overlapping_crossfade.punch_gain_at(105);
        assert!(
            (midpoint - 0.25).abs() < 1e-6,
            "overlapping crossfade midpoint gain {midpoint}"
        );
        assert_eq!(overlapping_crossfade.punch_gain_at(110), 0.0);

        let open = PunchWindow {
            punch_in: None,
            punch_out: None,
            armed: true,
            crossfade_samples: 8,
        };
        assert!(open.is_recording_at(0));
        assert!(open.is_recording_at(u64::MAX));
        assert_eq!(open.punch_gain_at(0), 1.0);

        let inverted = PunchWindow {
            punch_in: Some(200),
            punch_out: Some(100),
            armed: true,
            crossfade_samples: 10,
        };
        assert!(!inverted.is_recording_at(150));
        assert_eq!(inverted.punch_gain_at(150), 0.0);
    }

    #[test]
    fn fade_curves_and_clip_edge_cases() {
        for curve in [
            FadeCurve::Linear,
            FadeCurve::EqualPower,
            FadeCurve::Exponential,
            FadeCurve::SCurve,
        ] {
            assert_eq!(fade_gain(0, 0, curve, true), 1.0);
            assert_eq!(fade_gain(0, 0, curve, false), 1.0);
            assert_eq!(fade_gain(0, 10, curve, true), 0.0);
            assert_eq!(fade_gain(10, 10, curve, true), 1.0);
            assert_eq!(fade_gain(100, 10, curve, true), 1.0);
            assert_eq!(fade_gain(0, 10, curve, false), 1.0);
            assert_eq!(fade_gain(10, 10, curve, false), 0.0);
            assert_eq!(fade_gain(100, 10, curve, false), 0.0);

            let mut previous_in = 0.0f32;
            let mut previous_out = 1.0f32;
            for pos in 0..10 {
                let gain_in = fade_gain(pos, 10, curve, true);
                let gain_out = fade_gain(pos, 10, curve, false);
                assert!(gain_in >= previous_in);
                assert!(gain_out <= previous_out);
                assert!(gain_in.is_finite() && gain_out.is_finite());
                previous_in = gain_in;
                previous_out = gain_out;
            }
        }

        for curve in [
            FadeCurve::Linear,
            FadeCurve::EqualPower,
            FadeCurve::Exponential,
            FadeCurve::SCurve,
        ] {
            for (pos, len) in [((1u64 << 25) - 1, 1u64 << 25), (u64::MAX - 1, u64::MAX)] {
                for fade_in in [true, false] {
                    let gain = fade_gain(pos, len, curve, fade_in);
                    assert!(
                        (0.0..=1.0).contains(&gain),
                        "out-of-range fade gain {gain} for {curve:?} fade_in={fade_in} at {pos}/{len}"
                    );
                }
            }
        }

        let muted = TimelineClip {
            start_sample: 10,
            end_sample: 20,
            source_offset: 0,
            loop_length: None,
            fade_in_samples: 0,
            fade_in_curve: FadeCurve::Linear,
            fade_out_samples: 0,
            fade_out_curve: FadeCurve::Linear,
            gain: 1.0,
            muted: true,
        };
        for sample in 0..30 {
            assert_eq!(muted.clip_gain_at(sample), 0.0);
        }

        let positive = TimelineClip {
            muted: false,
            ..muted
        };
        for bad_gain in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
            let invalid = TimelineClip {
                gain: bad_gain,
                ..positive
            };
            for sample in [9, 10, 15, 19, 20] {
                assert_eq!(invalid.clip_gain_at(sample), 0.0);
            }
        }

        let empty = TimelineClip {
            end_sample: 10,
            muted: false,
            ..muted
        };
        assert_eq!(empty.clip_gain_at(10), 0.0);
        let inverted = TimelineClip {
            start_sample: 20,
            end_sample: 10,
            muted: false,
            ..muted
        };
        assert_eq!(inverted.clip_gain_at(15), 0.0);

        let overlapping_fades = TimelineClip {
            start_sample: 10,
            end_sample: 20,
            source_offset: 0,
            loop_length: None,
            fade_in_samples: 30,
            fade_in_curve: FadeCurve::Linear,
            fade_out_samples: 30,
            fade_out_curve: FadeCurve::Linear,
            gain: 2.0,
            muted: false,
        };
        for sample in 10..20 {
            let gain = overlapping_fades.clip_gain_at(sample);
            assert!(gain.is_finite());
            assert!((0.0..=2.0).contains(&gain));
        }
        assert_eq!(overlapping_fades.clip_gain_at(10), 0.0);
        assert_eq!(overlapping_fades.clip_gain_at(20), 0.0);
    }

    #[test]
    fn transport_pass_through_and_zero_length_buffers() {
        let mut slices = [TransportLoopSlice {
            block_offset: 0,
            frames: 0,
            timeline_start: 0,
            wrapped_at_start: false,
        }; 4];

        let (count, next) = split_block_for_transport_loop(5, 10, 10, 10, &mut slices);
        assert_eq!(count, 1);
        assert_eq!(next, 15);
        assert_eq!(slices[0].frames, 10);
        assert_eq!(slices[0].timeline_start, 5);
        assert!(!slices[0].wrapped_at_start);

        let (count, next) = split_block_for_transport_loop(120, 10, 100, 110, &mut slices);
        assert_eq!(count, 1);
        assert_eq!(next, 130);
        assert_eq!(slices[0].timeline_start, 120);

        let (count, next) = split_block_for_transport_loop(50, 80, 100, 120, &mut slices);
        assert_eq!(count, 2);
        assert_eq!(
            slices[0],
            TransportLoopSlice {
                block_offset: 0,
                frames: 70,
                timeline_start: 50,
                wrapped_at_start: false,
            }
        );
        assert_eq!(
            slices[1],
            TransportLoopSlice {
                block_offset: 70,
                frames: 10,
                timeline_start: 100,
                wrapped_at_start: true,
            }
        );
        assert_eq!(next, 110);

        let (count, next) = split_block_for_transport_loop(50, 20, 100, 120, &mut slices);
        assert_eq!(count, 1);
        assert_eq!(slices[0].frames, 20);
        assert_eq!(slices[0].timeline_start, 50);
        assert!(!slices[0].wrapped_at_start);
        assert_eq!(next, 70);

        let (count, next) = split_block_for_transport_loop(115, 4, 100, 119, &mut slices);
        assert_eq!(count, 1);
        assert_eq!(next, 100);
        assert_eq!(slices[0].timeline_start, 115);
        assert_eq!(slices[0].frames, 4);

        let (count, next) = split_block_for_transport_loop(107, 0, 100, 119, &mut slices);
        assert_eq!(count, 0);
        assert_eq!(next, 107);

        let mut no_slices: [TransportLoopSlice; 0] = [];
        let (count, next) = split_block_for_transport_loop(100, 64, 100, 119, &mut no_slices);
        assert_eq!(count, 0);
        assert_eq!(next, 107);

        let clip = TimelineClip {
            start_sample: 0,
            end_sample: 100,
            source_offset: 0,
            loop_length: Some(10),
            fade_in_samples: 0,
            fade_in_curve: FadeCurve::Linear,
            fade_out_samples: 0,
            fade_out_curve: FadeCurve::Linear,
            gain: 1.0,
            muted: false,
        };
        let mut no_clip_slices: [BlockClipSlice; 0] = [];
        assert_eq!(slice_clip_for_block(&clip, 0, 50, &mut no_clip_slices), 0);

        let punch = PunchWindow {
            punch_in: Some(0),
            punch_out: Some(100),
            armed: true,
            crossfade_samples: 10,
        };
        punch.fill_punch_envelope(0, &mut []);
    }

    #[test]
    fn saturating_arithmetic_near_u64_max() {
        let clip = TimelineClip {
            start_sample: u64::MAX - 5,
            end_sample: u64::MAX,
            source_offset: u64::MAX - 2,
            loop_length: Some(3),
            fade_in_samples: 10,
            fade_in_curve: FadeCurve::EqualPower,
            fade_out_samples: 10,
            fade_out_curve: FadeCurve::Exponential,
            gain: 0.5,
            muted: false,
        };
        for sample in [0, u64::MAX - 5, u64::MAX - 4, u64::MAX - 1, u64::MAX] {
            let gain = clip.clip_gain_at(sample);
            assert!(gain.is_finite());
        }

        let mut clip_slices = [BlockClipSlice {
            block_offset: 0,
            frames: 0,
            timeline_start: 0,
            source_start: 0,
            wrapped_at_start: false,
        }; 8];
        let count = slice_clip_for_block(&clip, u64::MAX - 4, 10, &mut clip_slices);
        assert!(count > 0);
        assert!(clip_slices[..count].iter().all(|slice| slice.frames > 0));

        let mut transport_slices = [TransportLoopSlice {
            block_offset: 0,
            frames: 0,
            timeline_start: 0,
            wrapped_at_start: false,
        }; 8];
        let (count, next) =
            split_block_for_transport_loop(u64::MAX - 2, 8, 0, u64::MAX, &mut transport_slices);
        assert!(count > 0);
        let _ = next;

        let (count, next) = split_block_for_transport_loop(
            u64::MAX,
            9,
            u64::MAX - 5,
            u64::MAX,
            &mut transport_slices,
        );
        assert_eq!(count, 1);
        assert_eq!(next, u64::MAX);

        let (count, next) = split_block_for_transport_loop(
            u64::MAX - 3,
            20,
            u64::MAX - 5,
            u64::MAX,
            &mut transport_slices,
        );
        assert!(count > 0 && count <= transport_slices.len());
        assert_eq!(next, u64::MAX - 3);

        let punch = PunchWindow {
            punch_in: Some(u64::MAX - 5),
            punch_out: None,
            armed: true,
            crossfade_samples: 20,
        };
        let mut envelope = [0.0f32; 6];
        punch.fill_punch_envelope(u64::MAX - 2, &mut envelope);
        assert!(envelope.iter().all(|gain| gain.is_finite()));
        assert!(punch.punch_gain_at(u64::MAX).is_finite());
    }
}
