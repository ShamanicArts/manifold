//! Random-access streaming for multiple voices sharing one immutable source.
//!
//! One audio owner submits positions and reads ready pages. Only the I/O worker
//! reads the backend. A slot stays assigned to the same absolute source page
//! from request to publication, even if every voice seeks while a read is in
//! flight. A cold tap silences the entire output frame and advances time.
//!
//! Register the backend once with [`crate::StreamIoWorker::register_paged`] and
//! call [`PagedPlayback::prefetch`] on all cursors for this asset, e.g. the next
//! two callback lengths, before rendering each with [`PagedPlayback::read_planar`].
//! Refresh that lookahead on every callback. No waiting is required to render.
//! Registration and drop belong on the control thread. The playback methods
//! never change the number of slots, cursors or channels.

use crate::{StreamError, StreamFormat, StreamReadBackend};
use std::mem::size_of;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

const EMPTY: u8 = 0;
const REQUESTED: u8 = 1;
const READY: u8 = 2;
const FAILED: u8 = 3;
const NO_PAGE: u64 = u64::MAX;
const MAX_EXACT_FRAME: u64 = 1 << 53;

/// Cache slots are shared by all cursors. Each page covers the worker's
/// configured chunk size. Attack pinning rounds up to whole pages. Allow two
/// additional slots for interpolation unless the complete source fits. Size
/// your lookahead for the fastest voice and the worker polling interval.
#[derive(Clone, Copy, Debug)]
pub struct PageConfig {
    pub pages: usize,
    pub pinned_attack_frames: u64,
}

/// An independent source-frame trajectory. The half-open range confines
/// *both* interpolation taps. Rates are signed source frames per output frame.
#[derive(Clone, Copy, Debug)]
pub struct PageCursor {
    first: u64,
    end: u64,
    position: f64,
    rate: f64,
    looping: bool,
}
impl PageCursor {
    pub fn new(range: Range<u64>, position: f64, rate: f64, looping: bool) -> Option<Self> {
        if range.start >= range.end
            || range.end > MAX_EXACT_FRAME
            || !rate.is_finite()
            || rate.abs() > MAX_EXACT_FRAME as f64
            || !(range.start as f64..range.end as f64).contains(&position)
        {
            return None;
        }
        Some(Self {
            first: range.start,
            end: range.end,
            position,
            rate,
            looping,
        })
    }

    pub fn position(&self) -> f64 {
        self.position
    }
    pub fn set_rate(&mut self, rate: f64) -> bool {
        if !rate.is_finite() || rate.abs() > MAX_EXACT_FRAME as f64 {
            return false;
        }
        self.rate = rate;
        true
    }
    pub fn seek(&mut self, position: f64) -> bool {
        if !(self.first as f64..self.end as f64).contains(&position) {
            return false;
        }
        self.position = position;
        true
    }
    fn position_at(&self, offset: usize) -> Option<f64> {
        let p = self.position + offset as f64 * self.rate;
        if !p.is_finite() {
            return None;
        }
        let range = self.first as f64..self.end as f64;
        if range.contains(&p) {
            return Some(p);
        }
        if !self.looping {
            return None;
        }
        let wrapped = range.start + (p - range.start).rem_euclid(range.end - range.start);
        Some(if wrapped >= range.end {
            range.start
        } else {
            wrapped
        })
    }
    fn taps(&self, p: f64) -> (u64, u64, f32) {
        let i = p.floor() as u64;
        let t = (p - i as f64) as f32;
        let j = if t == 0. {
            i
        } else if i + 1 < self.end {
            i + 1
        } else if self.looping {
            self.first
        } else {
            i
        };
        (i, j, t)
    }
}

/// Sample accounting for one voice. EOF padding is separate from late pages.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRead {
    pub rendered: usize,
    pub starved: usize,
    pub ended: usize,
}

struct Slot {
    state: AtomicU8,
    page: AtomicU64,
    deadline: AtomicUsize,
    samples: Box<[AtomicU32]>,
}

struct Shared {
    slots: Box<[Slot]>,
    dropped: AtomicBool,
    closed: AtomicBool,
    read_errors: AtomicU64,
}

#[derive(Clone, Copy)]
struct Use {
    page: u64,
    stamp: u64,
}

/// Audio-side handle for one immutable asset. Keep separate cursors for
/// independently owned voices. Prepare and retire this handle off the callback.
pub struct PagedPlayback {
    format: StreamFormat,
    page_frames: usize,
    pinned: usize,
    shared: Arc<Shared>,
    used: Box<[Use]>,
    stamp: u64,
    hint: usize,
    memory_bytes: usize,
}

impl Drop for PagedPlayback {
    fn drop(&mut self) {
        self.shared.dropped.store(true, Ordering::Release);
    }
}

impl PagedPlayback {
    pub fn format(&self) -> StreamFormat {
        self.format
    }
    pub fn memory_bytes(&self) -> usize {
        self.memory_bytes
    }
    pub fn read_errors(&self) -> u64 {
        self.shared.read_errors.load(Ordering::Relaxed)
    }
    pub fn is_closed(&self) -> bool {
        self.shared.closed.load(Ordering::Acquire)
    }
    pub fn attack_ready(&self) -> bool {
        self.shared.slots[..self.pinned]
            .iter()
            .all(|s| s.state.load(Ordering::Acquire) == READY)
    }

    // Audio owns assignments. Once REQUESTED, the worker exclusively fills a
    // slot and releases it as READY or FAILED. Never evict a page in flight.
    fn request(&mut self, frame: u64, deadline: usize, protected_since: u64) -> Option<usize> {
        let page = frame / self.page_frames as u64;
        self.stamp = self.stamp.saturating_add(1);
        let matching = if self.used[self.hint].page == page {
            Some(self.hint)
        } else {
            self.used.iter().position(|u| u.page == page)
        };
        let index = if let Some(index) = matching {
            index
        } else {
            let index = self
                .used
                .iter()
                .enumerate()
                .skip(self.pinned)
                .filter(|(i, u)| {
                    u.stamp < protected_since
                        && self.shared.slots[*i].state.load(Ordering::Acquire) != REQUESTED
                })
                .min_by_key(|(_, u)| u.stamp)?
                .0;
            self.used[index].page = page;
            index
        };
        self.hint = index;
        self.used[index].stamp = self.stamp;
        let slot = &self.shared.slots[index];
        if matching.is_some() {
            match slot.state.load(Ordering::Acquire) {
                READY => return Some(index),
                REQUESTED => {
                    // Audio is the only deadline writer.
                    if deadline < slot.deadline.load(Ordering::Relaxed) {
                        slot.deadline.store(deadline, Ordering::Relaxed);
                    }
                    return None;
                }
                _ => {}
            }
        }
        slot.page.store(page, Ordering::Relaxed);
        slot.deadline.store(deadline, Ordering::Relaxed);
        slot.state.store(REQUESTED, Ordering::Release);
        None
    }

    /// Prevent one side of a mapped sample, grain or prefetch pass from
    /// evicting a page required by its other side.
    pub(crate) fn protect(&self) -> u64 {
        self.stamp.saturating_add(1)
    }

    pub(crate) fn request_range(
        &mut self,
        range: Range<u64>,
        deadline: usize,
        protected: u64,
    ) -> bool {
        let mut frame = range.start;
        let mut ready = true;
        while frame < range.end {
            ready &= self.request(frame, deadline, protected).is_some();
            frame += self.page_frames as u64 - frame % self.page_frames as u64;
        }
        ready
    }

    /// Copy one planar window, doing the page lookup once per crossed page.
    /// The caller must discard the whole window when any page is missing.
    pub(crate) fn copy_window(
        &mut self,
        channel: usize,
        mut start: u64,
        mut dst: &mut [f32],
        protected: u64,
    ) -> bool {
        let channels = usize::from(self.format.channels);
        debug_assert!(channel < channels && start + dst.len() as u64 <= self.format.total_frames);
        let mut ready = true;
        while !dst.is_empty() {
            let first = (start % self.page_frames as u64) as usize;
            let n = (self.page_frames - first).min(dst.len());
            if let Some(index) = self.request(start, 0, protected) {
                let samples = &self.shared.slots[index].samples;
                for (offset, value) in dst[..n].iter_mut().enumerate() {
                    let bits =
                        samples[(first + offset) * channels + channel].load(Ordering::Relaxed);
                    *value = f32::from_bits(bits);
                }
            } else {
                ready = false;
            }
            start += n as u64;
            dst = &mut dst[n..];
        }
        ready
    }

    /// Request all voices in playback-time order, so a fast reverse voice
    /// competes on wall time with a slow forward voice. No waits. Returns true
    /// when all required taps are resident. An oversized window keeps the
    /// earliest fitting pages. Call again after changing rates or seeking.
    pub fn prefetch(&mut self, voices: &[PageCursor], frames: usize) -> bool {
        if voices.iter().any(|v| v.end > self.format.total_frames) {
            return false;
        }
        if voices.is_empty() {
            return true;
        }
        let protected_since = self.stamp.saturating_add(1);
        let mut ready = true;
        for frame in 0..frames {
            for voice in voices {
                let Some(p) = voice.position_at(frame) else {
                    continue;
                };
                let (i, j, _) = voice.taps(p);
                ready &= self.request(i, frame, protected_since).is_some();
                if j != i && i / self.page_frames as u64 != j / self.page_frames as u64 {
                    ready &= self.request(j, frame, protected_since).is_some();
                }
            }
        }
        ready
    }

    /// Render signed varispeed with linear interpolation. Missing pages are
    /// requested immediately. Consult the returned counts to detect starvation.
    /// A range or shape mismatch leaves the cursor and output untouched.
    pub fn read_planar(
        &mut self,
        voice: &mut PageCursor,
        out: &mut [&mut [f32]],
        frames: usize,
    ) -> Option<PageRead> {
        if voice.end > self.format.total_frames
            || out.len() != self.format.channels as usize
            || out.iter().any(|c| c.len() < frames)
        {
            return None;
        }
        let mut report = PageRead::default();
        for c in out.iter_mut() {
            c[..frames].fill(0.);
        }
        let mut last = None;
        for frame in 0..frames {
            let Some(p) = voice.position_at(frame) else {
                report.ended = frames - frame;
                break;
            };
            last = Some(p);
            let (i, j, t) = voice.taps(p);
            let start = self.stamp.saturating_add(1);
            let left = self.request(i, 0, start);
            let right = if j == i || i / self.page_frames as u64 == j / self.page_frames as u64 {
                left
            } else {
                self.request(j, 0, start)
            };
            let (Some(a), Some(b)) = (left, right) else {
                report.starved += 1;
                continue;
            };
            let channels = out.len();
            let sample = |slot: usize, source: u64, ch: usize| {
                let offset = (source % self.page_frames as u64) as usize * channels + ch;
                f32::from_bits(self.shared.slots[slot].samples[offset].load(Ordering::Relaxed))
            };
            for (channel, dst) in out.iter_mut().enumerate() {
                let x = sample(a, i, channel);
                let y = sample(b, j, channel);
                let value = x + (y - x) * t;
                dst[frame] = if value.is_finite() { value } else { 0.0 };
            }
            report.rendered += 1;
        }
        if let Some(p) = last {
            voice.position = voice.position_at(frames).unwrap_or(p + voice.rate);
        }
        Some(report)
    }
}

pub(crate) struct PageJob {
    backend: Box<dyn StreamReadBackend>,
    format: StreamFormat,
    shared: Arc<Shared>,
    scratch: Vec<f32>,
    page_frames: usize,
    pub(crate) memory_bytes: usize,
}

impl PageJob {
    pub(crate) fn bytes(
        format: StreamFormat,
        config: PageConfig,
        page_frames: usize,
    ) -> Result<usize, StreamError> {
        if format.channels == 0
            || format.total_frames == 0
            || format.total_frames > MAX_EXACT_FRAME
            || page_frames == 0
            || config.pages == 0
            || config.pinned_attack_frames > format.total_frames
        {
            return Err(StreamError::InvalidFormat(
                "paged playback configuration".into(),
            ));
        }
        let pinned = config.pinned_attack_frames.div_ceil(page_frames as u64);
        let total_pages = format.total_frames.div_ceil(page_frames as u64);
        // Even a single linear read may straddle two unpinned pages.
        if (config.pages as u64) < (pinned + 2).min(total_pages) {
            return Err(StreamError::InvalidFormat(
                "no space for requested pages".into(),
            ));
        }
        let payload = format
            .samples_for_frames(page_frames)
            .and_then(|n| n.checked_mul(size_of::<f32>()))
            .ok_or(StreamError::BudgetExceeded)?;
        payload
            .checked_add(size_of::<Slot>() + size_of::<Use>())
            .and_then(|n| n.checked_mul(config.pages))
            .and_then(|n| n.checked_add(payload))
            .filter(|&n| n <= isize::MAX as usize)
            .ok_or(StreamError::BudgetExceeded)
    }

    pub(crate) fn prepare(
        backend: Box<dyn StreamReadBackend>,
        format: StreamFormat,
        config: PageConfig,
        page_frames: usize,
        memory_bytes: usize,
    ) -> (Self, PagedPlayback) {
        let pinned = config.pinned_attack_frames.div_ceil(page_frames as u64) as usize;
        let samples = page_frames * format.channels as usize;
        let slots = (0..config.pages)
            .map(|i| Slot {
                state: AtomicU8::new(if i < pinned { REQUESTED } else { EMPTY }),
                page: AtomicU64::new(i as u64),
                deadline: AtomicUsize::new(0),
                samples: (0..samples).map(|_| AtomicU32::new(0)).collect(),
            })
            .collect();
        let shared = Arc::new(Shared {
            slots,
            closed: AtomicBool::new(false),
            dropped: AtomicBool::new(false),
            read_errors: AtomicU64::new(0),
        });
        let used = (0..config.pages)
            .map(|i| Use {
                page: if i < pinned { i as u64 } else { NO_PAGE },
                stamp: 0,
            })
            .collect();
        let playback = PagedPlayback {
            format,
            page_frames,
            pinned,
            shared: shared.clone(),
            used,
            stamp: 0,
            hint: 0,
            memory_bytes,
        };
        (
            Self {
                backend,
                format,
                shared,
                scratch: vec![0.; samples],
                page_frames,
                memory_bytes,
            },
            playback,
        )
    }

    pub(crate) fn dropped(&self) -> bool {
        self.shared.dropped.load(Ordering::Acquire)
    }
    pub(crate) fn close(&self) {
        self.shared.closed.store(true, Ordering::Release);
    }

    /// At most one page per pass. The worker can service recording and linear
    /// streams between page loads. Only the worker mutates a requested slot.
    pub(crate) fn service(&mut self) -> bool {
        let Some(slot) = self
            .shared
            .slots
            .iter()
            .filter(|s| s.state.load(Ordering::Acquire) == REQUESTED)
            .min_by_key(|s| s.deadline.load(Ordering::Relaxed))
        else {
            return false;
        };
        let start = slot.page.load(Ordering::Relaxed) * self.page_frames as u64;
        let count = (self.format.total_frames - start).min(self.page_frames as u64) as usize;
        let channels = self.format.channels as usize;
        let mut filled = 0;
        while filled < count {
            let data = &mut self.scratch[filled * channels..count * channels];
            match self.backend.read_interleaved(start + filled as u64, data) {
                Ok(n) if n > 0 && n <= count - filled => filled += n,
                _ => {
                    self.shared.read_errors.fetch_add(1, Ordering::Relaxed);
                    slot.state.store(FAILED, Ordering::Release);
                    return true;
                }
            }
        }
        for (dst, src) in slot.samples.iter().zip(&self.scratch[..count * channels]) {
            dst.store(src.to_bits(), Ordering::Relaxed);
        }
        slot.state.store(READY, Ordering::Release);
        true
    }
}

#[cfg(test)]
mod tests;
