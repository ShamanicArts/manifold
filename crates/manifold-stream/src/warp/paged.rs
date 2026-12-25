//! The page-backed version of the beat mapper. No disk seeks, synthesis
//! windows or overlapping audio are shared between independent clip voices.
use super::{Source, TransportSpan, WarpEngine, WarpError, WarpMap, WarpMode, cubic_hermite};
use crate::PagedPlayback;
use std::ops::Range;

/// Late Hermite reads silence both channels. A late WSOLA window skips one
/// grain while letting already scheduled overlap drain normally. A late
/// transient-protection tap counts as a starved frame but retains that overlap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WarpRead {
    pub starved_frames: usize,
    pub missed_grains: usize,
}

struct TransientGuard {
    anchors: Box<[u64]>,
    radius: u32,
    fade: u32,
}

impl TransientGuard {
    fn weight(&self, pos: f64) -> f32 {
        let upper = self.anchors.partition_point(|&a| (a as f64) < pos);
        let before = upper
            .checked_sub(1)
            .map_or(f64::INFINITY, |i| pos - self.anchors[i] as f64);
        let after = self
            .anchors
            .get(upper)
            .map_or(f64::INFINITY, |&a| a as f64 - pos);
        let x = ((before.min(after) - f64::from(self.radius)) / f64::from(self.fade)).clamp(0., 1.);
        (1. - x * x * (3. - 2. * x)) as f32
    }
}

/// Per-voice, marker-driven processing over a shared [`PagedPlayback`].
///
/// Prepare on the control thread. Supply absolute source frames in the map
/// (use the asset sample rate in [`WarpMap::from_bpm`]) and the output sample
/// rate in [`Self::new`]. Varispeed follows the resulting rate ratio. WSOLA
/// preserves pitch in output-rate frames and rejects rate-mismatched PCM.
/// Call [`Self::reset`] before replacing the asset or hard-seeking. Natural
/// loop wraps retain the same de-click and overlap state as [`WarpEngine`].
pub struct PagedWarp {
    engine: WarpEngine,
    windows: Vec<Vec<f32>>,
    previous: Vec<Vec<f32>>,
    guard: Option<TransientGuard>,
}

impl PagedWarp {
    pub fn new(channels: usize, output_rate: f64, max_frames: usize) -> Result<Self, WarpError> {
        let engine = WarpEngine::new(channels, output_rate, max_frames)?;
        let windows = vec![vec![0.0; engine.window_size + 2 * engine.search_radius]; channels];
        let previous = vec![vec![0.0; engine.hop]; channels];
        Ok(Self {
            engine,
            windows,
            previous,
            guard: None,
        })
    }

    /// Opt into transient protection before playback. Pass strictly increasing
    /// absolute **source frames**, independently of the tempo-map markers.
    /// In WSOLA mode, use mapped Hermite samples within `radius` of each
    /// attack, fading back over `fade` additional source frames on each side.
    /// Overlapping ranges take the strongest weight. This trades local pitch
    /// preservation for attack timing without resetting the grain scheduler.
    /// Choose a radius covering the measured transient displacement and a
    /// nonzero fade. Dense marks may approach continuous varispeed playback.
    /// An empty list disables protection. This preparation call may allocate.
    pub fn with_transients(
        mut self,
        anchors: Vec<u64>,
        radius: u32,
        fade: u32,
    ) -> Result<Self, WarpError> {
        if anchors.is_empty() {
            self.guard = None;
            return Ok(self);
        }
        if fade == 0 {
            return Err(WarpError::InvalidFrames);
        }
        if anchors.windows(2).any(|p| p[0] >= p[1]) {
            return Err(WarpError::NonMonotonicSource);
        }
        self.guard = Some(TransientGuard {
            anchors: anchors.into_boxed_slice(),
            radius,
            fade,
        });
        Ok(self)
    }

    /// Includes the bounded candidate search and prior half-window. The
    /// shared I/O cache is charged separately to the worker.
    pub fn memory_bytes(&self) -> usize {
        self.engine.memory_bytes()
            + (self.engine.window_size + 2 * self.engine.search_radius + self.engine.hop)
                * self.engine.channels
                * std::mem::size_of::<f32>()
            + self
                .guard
                .as_ref()
                .map_or(0, |g| std::mem::size_of_val(g.anchors.as_ref()))
    }
    pub fn reset(&mut self) {
        self.engine.reset();
    }

    fn validate(
        &self,
        pages: &PagedPlayback,
        map: &WarpMap,
        mode: WarpMode,
    ) -> Result<(), WarpError> {
        if mode == WarpMode::Wsola
            && f64::from(pages.format().sample_rate) != self.engine.sample_rate
        {
            return Err(WarpError::InvalidSampleRate);
        }
        if pages.format().channels as usize != self.engine.channels {
            return Err(WarpError::InvalidChannels);
        }
        if pages.format().total_frames != map.total_source_frames()
            || self
                .guard
                .as_ref()
                .and_then(|g| g.anchors.last())
                .is_some_and(|&a| a >= map.total_source_frames())
        {
            return Err(WarpError::OutOfBounds);
        }
        Ok(())
    }

    /// Request the intervals touched by the upcoming transport span, including
    /// a loop's outgoing de-click or the WSOLA search radius. The span starts
    /// at this voice's next output frame and may cover several blocks. Refresh
    /// after a seek, mode or tempo change. Does not advance the voice.
    pub fn prefetch(
        &self,
        pages: &mut PagedPlayback,
        frames: usize,
        span: &TransportSpan,
        map: &WarpMap,
        mode: WarpMode,
    ) -> Result<bool, WarpError> {
        self.validate(pages, map, mode)?;
        let total = map.total_source_frames();
        let protected = pages.protect();
        let mut ready = true;
        let position = |index: usize| map.beat_to_source_frame(span.ppq_at_frame(index, frames));
        let engine = &self.engine;
        match mode {
            WarpMode::Varispeed => {
                let mut path = engine.trajectory;
                if engine.last_mode != Some(mode) {
                    path.prev = None;
                    path.remaining = 0;
                }
                for i in 0..frames {
                    let pos = position(i);
                    let (_, rem, old) = path.advance(pos, i, None, engine.varispeed_xfade_len);
                    ready &= pages.request_range(taps(pos, total), i, protected);
                    if rem > 0
                        && old.is_finite()
                        && old >= 0.0
                        && old <= total.saturating_sub(2) as f64
                    {
                        ready &= pages.request_range(taps(old, total), i, protected);
                    }
                }
            }
            WarpMode::Wsola => {
                let first = if engine.last_mode == Some(mode) {
                    engine
                        .next_synthesis_frame
                        .saturating_sub(engine.emit_frame) as usize
                } else {
                    0
                };
                let request_grain = |pages: &mut PagedPlayback, i: usize, pos: f64| {
                    pages.request_range(search_window(engine, pos, total), i, protected)
                };
                if let Some(guard) = &self.guard {
                    let mut next = first;
                    for i in 0..frames {
                        let pos = position(i);
                        if i == next {
                            ready &= request_grain(pages, i, pos);
                            next = next.saturating_add(engine.hop);
                        }
                        if guard.weight(pos) > 0.0 {
                            ready &= pages.request_range(taps(pos, total), i, protected);
                        }
                    }
                } else {
                    for i in (first..frames).step_by(engine.hop) {
                        ready &= request_grain(pages, i, position(i));
                    }
                }
            }
        }
        Ok(ready)
    }

    /// Same transport and DSP semantics as [`WarpEngine::process_block`],
    /// with an absolute paged source instead of resident slices. No allocation,
    /// locks or I/O. Late reads are counted without delaying transport.
    pub fn process_block(
        &mut self,
        pages: &mut PagedPlayback,
        out: &mut [&mut [f32]],
        frames: usize,
        span: &TransportSpan,
        map: &WarpMap,
        mode: WarpMode,
    ) -> Result<WarpRead, WarpError> {
        self.validate(pages, map, mode)?;
        let mut report = WarpRead::default();
        let mut reader = Reader {
            protected: pages.protect(),
            pages,
            windows: &mut self.windows,
            previous: &mut self.previous,
            report: &mut report,
            late: false,
        };
        let mapper = |i: usize| map.beat_to_source_frame(span.ppq_at_frame(i, frames));
        self.engine
            .process_with_mapper(&mut reader, 0.0, out, frames, mode, None, mapper)?;
        if mode == WarpMode::Wsola
            && let Some(guard) = &self.guard
        {
            let mut src = &mut reader;
            for i in 0..frames {
                let pos = mapper(i);
                let weight = guard.weight(pos);
                if weight == 0.0 {
                    continue;
                }
                src.protected = src.pages.protect();
                let mut attack = [0.; 2];
                for (ch, value) in attack.iter_mut().enumerate().take(out.len()) {
                    *value = src.cubic(ch, pos);
                }
                // A missing attack read falls back to the scheduled overlap on
                // both channels. Report the miss even if that overlap is audible.
                if src.missed_sample() {
                    continue;
                }
                for (ch, channel) in out.iter_mut().enumerate() {
                    let x = channel[i] * (1.0 - weight) + attack[ch] * weight;
                    channel[i] = x;
                    if i + 1 == frames {
                        self.engine.last_out[ch] = x;
                    }
                }
            }
        }
        Ok(report)
    }
}

fn taps(pos: f64, total: u64) -> Range<u64> {
    if pos >= total as f64 {
        return total..total;
    }
    let anchor = pos.floor() as u64;
    anchor.saturating_sub(1)..(anchor + 3).min(total)
}

fn search_window(engine: &WarpEngine, pos: f64, total: u64) -> Range<u64> {
    let window = engine.window_size as u64;
    let radius = engine.search_radius as u64;
    let base = (pos.round() as u64).min(total.saturating_sub(window));
    base.saturating_sub(radius)..(base + radius + window).min(total)
}

struct Reader<'a> {
    pages: &'a mut PagedPlayback,
    windows: &'a mut [Vec<f32>],
    previous: &'a mut [Vec<f32>],
    report: &'a mut WarpRead,
    protected: u64,
    late: bool,
}

impl Source for &mut Reader<'_> {
    fn channels(&self) -> usize {
        self.pages.format().channels as usize
    }
    fn frames(&self, _channel: usize) -> u64 {
        self.pages.format().total_frames
    }

    fn cubic(&mut self, channel: usize, pos: f64) -> f32 {
        let range = taps(pos, self.frames(channel));
        let mut buffer = [0.0; 4];
        let window = &mut buffer[..(range.end - range.start) as usize];
        if !self
            .pages
            .copy_window(channel, range.start, window, self.protected)
        {
            self.late = true;
            return 0.0;
        }
        cubic_hermite(window, pos - range.start as f64)
    }
    fn missed_sample(&mut self) -> bool {
        self.protected = self.pages.protect();
        let missed = std::mem::take(&mut self.late);
        self.report.starved_frames += usize::from(missed);
        missed
    }
    fn grain(&mut self, engine: &mut WarpEngine, _origin: f64, desired: f64) {
        let range = search_window(engine, desired, self.frames(0));
        let count = (range.end - range.start) as usize;
        let protected = self.pages.protect();
        let mut ready = true;
        for (ch, window) in self.windows.iter_mut().enumerate() {
            ready &= self
                .pages
                .copy_window(ch, range.start, &mut window[..count], protected);
        }
        if !ready {
            self.report.missed_grains += 1;
            engine.has_prev_source = false;
            return;
        }
        let mut source: [&[f32]; 2] = [&[], &[]];
        for (dst, data) in source.iter_mut().zip(self.windows.iter()) {
            *dst = &data[..count];
        }
        engine.generate_wsola_frame(
            &source[..engine.channels],
            range.start as f64,
            desired,
            Some(self.previous),
        );
        // Save the template now, so an unrelated subsequent page eviction or
        // long loop jump cannot discard the previous half-window.
        let start = (engine.prev_source_start as u64 - range.start) as usize + engine.hop;
        for (template, window) in self.previous.iter_mut().zip(source) {
            for (i, x) in template.iter_mut().enumerate() {
                *x = window.get(start + i).copied().unwrap_or_default();
            }
        }
    }
}
