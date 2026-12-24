//! Real-time-safe automation write engine (`Read` / `Touch` / `Latch` / `Write` / `Trim`)
//! and a lock-free bounded SPSC capture ring handing captured breakpoints from
//! the audio thread to the off-audio control thread.
//!
//! The audio-side paths ([`LaneWriteEngine::step`], [`AutomationCaptureProducer::push`])
//! perform no heap allocation, no locking and no panics. Thinning, vector
//! gathering and portable lane serialization live in [`crate::automation_thin`].

use std::cell::{Cell, UnsafeCell};
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Marks the first captured point of one undoable gesture / pass.
pub const FLAG_GESTURE_START: u8 = 1;
/// Marks the final captured point of one undoable gesture / pass.
pub const FLAG_GESTURE_END: u8 = 2;
/// Marks an abrupt value edge that must be preserved as a step instead of a ramp.
pub const FLAG_DISCONTINUITY: u8 = 4;

/// Automation write / read mode for one lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomationMode {
    /// Play the existing lane; ignore gestures for recording.
    Read,
    /// Override and record while touched, then ramp back to the lane on release.
    Touch,
    /// Record while touched, then keep holding and recording the last value until
    /// transport stop or [`LaneWriteEngine::unlatch`].
    Latch,
    /// Continuously overwrite and record from the moment transport plays.
    Write,
    /// Apply a relative delta to the playback lane while touched and record the
    /// clamped composite value.
    Trim,
}

/// One normalized automation point captured on the audio thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CapturedPoint {
    pub lane_id: u32,
    /// Groups points belonging to one undoable gesture / pass.
    pub gesture_seq: u64,
    pub ppq: f64,
    /// Normalized control value clamped to `0.0..=1.0`.
    pub value: f32,
    pub flags: u8,
}

impl CapturedPoint {
    const EMPTY: Self = Self {
        lane_id: 0,
        gesture_seq: 0,
        ppq: 0.0,
        value: 0.0,
        flags: 0,
    };
}

/// Sanitize a normalized control value: non-finite becomes `0.0`, otherwise clamp.
#[inline]
pub fn sanitize_normalized(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[repr(align(64))]
struct CachePadded<T>(T);

struct CaptureRingInner {
    slots: Box<[UnsafeCell<CapturedPoint>]>,
    capacity: usize,
    mask: usize,
    /// Consumer-owned monotonic wrapping cursor (never rewound).
    read_pos: CachePadded<AtomicUsize>,
    /// Producer-owned monotonic wrapping cursor (never rewound).
    write_pos: CachePadded<AtomicUsize>,
}

// SAFETY: `CaptureRingInner` is only reachable through the exclusive
// `AutomationCaptureProducer` and `AutomationCaptureConsumer` endpoints. A
// `CapturedPoint` (`Send`) transfers from the single producer to the single
// consumer with `Release`/`Acquire` ordering on `write_pos`/`read_pos`.
unsafe impl Send for CaptureRingInner {}
unsafe impl Sync for CaptureRingInner {}

/// Bounded lock-free SPSC ring for streaming captured automation points.
pub struct AutomationCaptureRing;

impl AutomationCaptureRing {
    /// Allocate a preallocated ring (capacity rounded up to a power of two).
    #[allow(clippy::new_ret_no_self)] // Paired endpoint constructor returns the SPSC halves.
    pub fn new(capacity: usize) -> (AutomationCaptureProducer, AutomationCaptureConsumer) {
        let capacity = capacity.max(1).next_power_of_two();
        let slots = (0..capacity)
            .map(|_| UnsafeCell::new(CapturedPoint::EMPTY))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let inner = Arc::new(CaptureRingInner {
            slots,
            capacity,
            mask: capacity - 1,
            read_pos: CachePadded(AtomicUsize::new(0)),
            write_pos: CachePadded(AtomicUsize::new(0)),
        });
        (
            AutomationCaptureProducer {
                inner: Arc::clone(&inner),
                dropped: 0,
                _not_sync: PhantomData,
            },
            AutomationCaptureConsumer {
                inner,
                _not_sync: PhantomData,
            },
        )
    }
}

/// Audio-thread endpoint of [`AutomationCaptureRing`].
///
/// `Send + !Sync + !Clone`: move it to the single audio callback owner.
pub struct AutomationCaptureProducer {
    inner: Arc<CaptureRingInner>,
    dropped: u64,
    _not_sync: PhantomData<Cell<()>>,
}

impl AutomationCaptureProducer {
    /// Wait-free enqueue. Returns `false` and records one drop when full.
    #[inline]
    pub fn push(&mut self, point: CapturedPoint) -> bool {
        let write = self.inner.write_pos.0.load(Ordering::Relaxed);
        let read = self.inner.read_pos.0.load(Ordering::Acquire);
        if write.wrapping_sub(read) >= self.inner.capacity {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        let index = write & self.inner.mask;
        // SAFETY: the sole producer owns this slot until it publishes `write_pos`.
        unsafe {
            *self.inner.slots[index].get() = point;
        }
        self.inner
            .write_pos
            .0
            .store(write.wrapping_add(1), Ordering::Release);
        true
    }

    #[inline]
    pub fn dropped_count(&self) -> u64 {
        self.dropped
    }

    #[inline]
    pub fn len(&self) -> usize {
        let write = self.inner.write_pos.0.load(Ordering::Relaxed);
        let read = self.inner.read_pos.0.load(Ordering::Acquire);
        write.wrapping_sub(read).min(self.inner.capacity)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        self.inner.capacity
    }
}

/// Control-thread endpoint of [`AutomationCaptureRing`].
///
/// `Send + !Sync + !Clone`: move it to the single control/reducer owner.
pub struct AutomationCaptureConsumer {
    inner: Arc<CaptureRingInner>,
    _not_sync: PhantomData<Cell<()>>,
}

impl AutomationCaptureConsumer {
    /// Wait-free dequeue of the next captured point.
    #[inline]
    pub fn pop(&mut self) -> Option<CapturedPoint> {
        let read = self.inner.read_pos.0.load(Ordering::Relaxed);
        let write = self.inner.write_pos.0.load(Ordering::Acquire);
        if read == write {
            return None;
        }
        let index = read & self.inner.mask;
        // SAFETY: the producer published this slot before advancing `write_pos`.
        let point = unsafe { *self.inner.slots[index].get() };
        self.inner
            .read_pos
            .0
            .store(read.wrapping_add(1), Ordering::Release);
        Some(point)
    }

    /// Off-audio drain into a caller-owned vector, bounded by `max`.
    pub fn drain_into(&mut self, dst: &mut Vec<CapturedPoint>, max: usize) -> usize {
        let mut count = 0;
        while count < max {
            let Some(point) = self.pop() else {
                break;
            };
            dst.push(point);
            count += 1;
        }
        count
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        self.inner.capacity
    }
}

/// Per-lane write configuration allocated on the control thread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneWriteConfig {
    pub lane_id: u32,
    pub mode: AutomationMode,
    pub touch_return_samples: u32,
    pub min_capture_interval_samples: u32,
}

impl Default for LaneWriteConfig {
    fn default() -> Self {
        Self {
            lane_id: 0,
            mode: AutomationMode::Read,
            touch_return_samples: 0,
            min_capture_interval_samples: 0,
        }
    }
}

/// Preallocated per-lane automation write state. Every method is allocation-free.
pub struct LaneWriteEngine {
    config: LaneWriteConfig,
    touched: bool,
    gesture_value: f32,
    gesture_anchor: f32,
    gesture_active: bool,
    gesture_seq: u64,
    latched: bool,
    latched_value: f32,
    has_gesture_input: bool,
    returning: bool,
    return_from: f32,
    return_elapsed: u32,
    return_total: u32,
    samples_since_capture: u32,
    last_ppq: f64,
    last_value: f32,
    needs_end_marker: bool,
    pending_end_ppq: f64,
    pending_end_value: f32,
    force_start_point: bool,
}

impl LaneWriteEngine {
    pub fn new(config: LaneWriteConfig) -> Self {
        Self {
            config,
            touched: false,
            gesture_value: 0.0,
            gesture_anchor: 0.0,
            gesture_active: false,
            gesture_seq: 0,
            latched: false,
            latched_value: 0.0,
            has_gesture_input: false,
            returning: false,
            return_from: 0.0,
            return_elapsed: 0,
            return_total: 0,
            samples_since_capture: 0,
            last_ppq: 0.0,
            last_value: 0.0,
            needs_end_marker: false,
            pending_end_ppq: 0.0,
            pending_end_value: 0.0,
            force_start_point: false,
        }
    }

    #[inline]
    pub fn config(&self) -> LaneWriteConfig {
        self.config
    }

    #[inline]
    pub fn lane_id(&self) -> u32 {
        self.config.lane_id
    }

    #[inline]
    pub fn mode(&self) -> AutomationMode {
        self.config.mode
    }

    #[inline]
    pub fn is_touched(&self) -> bool {
        self.touched
    }

    #[inline]
    pub fn is_latched(&self) -> bool {
        self.latched
    }

    #[inline]
    pub fn is_returning(&self) -> bool {
        self.returning
    }

    #[inline]
    pub fn gesture_seq(&self) -> u64 {
        self.gesture_seq
    }

    /// Begin (or continue) a physical touch gesture at `value`.
    pub fn begin_touch(&mut self, value: f32) {
        let value = sanitize_normalized(value);
        if self.touched {
            self.move_gesture(value);
            return;
        }
        self.touched = true;
        self.has_gesture_input = true;
        self.gesture_value = value;
        if self.returning {
            // Catch the lane mid-return: close the old gesture and start a new one.
            self.request_gesture_end();
            self.returning = false;
        }
        match self.config.mode {
            AutomationMode::Latch => {
                self.latched = true;
                self.latched_value = value;
            }
            AutomationMode::Trim => {
                self.gesture_anchor = value;
            }
            AutomationMode::Read | AutomationMode::Touch | AutomationMode::Write => {}
        }
    }

    /// Update the live gesture control value.
    pub fn move_gesture(&mut self, value: f32) {
        let value = sanitize_normalized(value);
        self.gesture_value = value;
        self.has_gesture_input = true;
        if self.config.mode == AutomationMode::Latch {
            // Latch also latches on a direct gesture change.
            self.latched = true;
            self.latched_value = value;
        }
    }

    /// Release physical touch. In `Touch` mode this starts the return ramp; in
    /// `Latch` and `Write` modes the last value keeps recording.
    pub fn end_touch(&mut self) {
        if !self.touched {
            return;
        }
        self.touched = false;
        match self.config.mode {
            AutomationMode::Touch => {
                if self.gesture_active && !self.returning {
                    let total = self.config.touch_return_samples;
                    if total == 0 {
                        self.request_gesture_end();
                    } else {
                        self.returning = true;
                        self.return_from = self.last_value;
                        self.return_elapsed = 0;
                        self.return_total = total;
                    }
                }
            }
            AutomationMode::Trim => {
                if self.gesture_active {
                    self.request_gesture_end();
                }
            }
            AutomationMode::Latch | AutomationMode::Write | AutomationMode::Read => {}
        }
    }

    /// Release any held latch and close the current gesture pass.
    pub fn unlatch(&mut self) {
        self.latched = false;
        if self.gesture_active {
            self.request_gesture_end();
        }
    }

    /// Transport stopped: release latch, cancel return ramps, close the pass.
    pub fn on_transport_stop(&mut self) {
        self.latched = false;
        self.returning = false;
        if self.gesture_active {
            self.request_gesture_end();
        }
        self.has_gesture_input = self.touched;
    }

    /// Switch write mode, cleanly closing any in-flight gesture.
    pub fn set_mode(&mut self, mode: AutomationMode) {
        self.has_gesture_input = self.touched;
        if self.config.mode == mode {
            return;
        }
        if self.gesture_active {
            self.request_gesture_end();
        }
        self.config.mode = mode;
        self.returning = false;
        self.latched = false;
        if mode == AutomationMode::Latch && self.touched {
            self.latched = true;
            self.latched_value = self.gesture_value;
        }
        if mode == AutomationMode::Trim && self.touched {
            self.gesture_anchor = self.gesture_value;
        }
    }

    /// Advance one audio block. Zero allocation, zero locks, never panics.
    pub fn step(
        &mut self,
        playing: bool,
        ppq: f64,
        playback_value: f32,
        block_frames: u32,
        producer: &mut AutomationCaptureProducer,
    ) -> f32 {
        let ppq = if ppq.is_finite() { ppq } else { self.last_ppq };
        let playback = sanitize_normalized(playback_value);
        self.samples_since_capture = self.samples_since_capture.saturating_add(block_frames);

        // Emit any end marker deferred by control-thread calls that lack a producer.
        self.flush_pending_end(producer, ppq);

        if !playing {
            self.latched = false;
            self.returning = false;
            if self.gesture_active {
                let value = self.last_value;
                self.gesture_active = false;
                self.emit_point(producer, ppq, value, true, FLAG_GESTURE_END);
            }
            self.has_gesture_input = self.touched;
            self.last_ppq = ppq;
            self.last_value = playback;
            return playback;
        }

        let output = match self.config.mode {
            AutomationMode::Read => {
                if self.gesture_active {
                    let value = self.last_value;
                    self.gesture_active = false;
                    self.emit_point(producer, ppq, value, true, FLAG_GESTURE_END);
                }
                self.returning = false;
                playback
            }
            AutomationMode::Touch => self.step_touch(ppq, playback, block_frames, producer),
            AutomationMode::Latch => self.step_latch(ppq, playback, producer),
            AutomationMode::Write => self.step_write(ppq, playback, producer),
            AutomationMode::Trim => self.step_trim(ppq, playback, producer),
        };
        self.last_ppq = ppq;
        self.last_value = output;
        output
    }

    fn step_touch(
        &mut self,
        ppq: f64,
        playback: f32,
        block_frames: u32,
        producer: &mut AutomationCaptureProducer,
    ) -> f32 {
        if self.returning {
            let total = self.return_total.max(1);
            let elapsed = self.return_elapsed.saturating_add(block_frames).min(total);
            self.return_elapsed = elapsed;
            let alpha = elapsed as f32 / total as f32;
            let smooth = alpha * alpha * (3.0 - 2.0 * alpha);
            let output =
                sanitize_normalized(self.return_from + (playback - self.return_from) * smooth);
            if elapsed >= total {
                self.returning = false;
                self.gesture_active = false;
                self.emit_point(producer, ppq, output, true, FLAG_GESTURE_END);
                return output;
            }
            self.emit_point(producer, ppq, output, false, 0);
            return output;
        }
        if self.touched {
            let value = self.gesture_value;
            if !self.gesture_active {
                self.start_gesture();
                let jump = (value - playback).abs() > 1e-6;
                let flags = if jump { FLAG_DISCONTINUITY } else { 0 };
                self.emit_point(producer, ppq, value, true, flags);
            } else {
                self.emit_point(producer, ppq, value, false, 0);
            }
            return value;
        }
        playback
    }

    fn step_latch(
        &mut self,
        ppq: f64,
        playback: f32,
        producer: &mut AutomationCaptureProducer,
    ) -> f32 {
        if self.touched {
            self.latched = true;
            self.latched_value = self.gesture_value;
        }
        if !self.latched {
            return playback;
        }
        let value = sanitize_normalized(self.latched_value);
        if !self.gesture_active {
            self.start_gesture();
            let jump = (value - playback).abs() > 1e-6;
            let flags = if jump { FLAG_DISCONTINUITY } else { 0 };
            self.emit_point(producer, ppq, value, true, flags);
        } else {
            self.emit_point(producer, ppq, value, false, 0);
        }
        value
    }

    fn step_write(
        &mut self,
        ppq: f64,
        playback: f32,
        producer: &mut AutomationCaptureProducer,
    ) -> f32 {
        let value = if self.touched || self.has_gesture_input {
            self.gesture_value
        } else {
            playback
        };
        let value = sanitize_normalized(value);
        if !self.gesture_active {
            self.start_gesture();
            let jump = (value - playback).abs() > 1e-6;
            let flags = if jump { FLAG_DISCONTINUITY } else { 0 };
            self.emit_point(producer, ppq, value, true, flags);
        } else {
            self.emit_point(producer, ppq, value, false, 0);
        }
        value
    }

    fn step_trim(
        &mut self,
        ppq: f64,
        playback: f32,
        producer: &mut AutomationCaptureProducer,
    ) -> f32 {
        if !self.touched {
            if self.gesture_active {
                let value = self.last_value;
                self.gesture_active = false;
                self.emit_point(producer, ppq, value, true, FLAG_GESTURE_END);
            }
            return playback;
        }
        let delta = self.gesture_value - self.gesture_anchor;
        let output = sanitize_normalized(playback + delta);
        if !self.gesture_active {
            self.start_gesture();
            let jump = (output - playback).abs() > 1e-6;
            let flags = if jump { FLAG_DISCONTINUITY } else { 0 };
            self.emit_point(producer, ppq, output, true, flags);
        } else {
            self.emit_point(producer, ppq, output, false, 0);
        }
        output
    }

    fn start_gesture(&mut self) {
        self.gesture_seq = self.gesture_seq.wrapping_add(1);
        if self.gesture_seq == 0 {
            self.gesture_seq = 1;
        }
        self.gesture_active = true;
        self.force_start_point = true;
        self.samples_since_capture = 0;
    }

    fn request_gesture_end(&mut self) {
        if self.gesture_active {
            self.gesture_active = false;
            self.needs_end_marker = true;
            self.pending_end_ppq = self.last_ppq;
            self.pending_end_value = self.last_value;
        }
    }

    fn flush_pending_end(&mut self, producer: &mut AutomationCaptureProducer, fallback_ppq: f64) {
        if !self.needs_end_marker {
            return;
        }
        self.needs_end_marker = false;
        let ppq = if self.pending_end_ppq.is_finite() {
            self.pending_end_ppq
        } else {
            fallback_ppq
        };
        let value = self.pending_end_value;
        self.emit_point(producer, ppq, value, true, FLAG_GESTURE_END);
    }

    fn emit_point(
        &mut self,
        producer: &mut AutomationCaptureProducer,
        ppq: f64,
        value: f32,
        force: bool,
        extra_flags: u8,
    ) {
        let value = sanitize_normalized(value);
        let mandatory = force
            || self.force_start_point
            || extra_flags & (FLAG_GESTURE_START | FLAG_GESTURE_END | FLAG_DISCONTINUITY) != 0;
        if !mandatory
            && self.config.min_capture_interval_samples > 0
            && self.samples_since_capture < self.config.min_capture_interval_samples
        {
            return;
        }
        let mut flags = extra_flags;
        if self.force_start_point {
            flags |= FLAG_GESTURE_START;
            self.force_start_point = false;
        }
        let point_ppq = if ppq.is_finite() { ppq } else { self.last_ppq };
        let point = CapturedPoint {
            lane_id: self.config.lane_id,
            gesture_seq: self.gesture_seq,
            ppq: point_ppq,
            value,
            flags,
        };
        let _ = producer.push(point);
        self.samples_since_capture = 0;
        self.last_ppq = point_ppq;
        self.last_value = value;
    }
}

/// Fixed-layout bank of lane write engines allocated off the audio thread.
/// Lookup during the audio callback is O(1) by slot index.
pub struct AutomationWriteBank {
    lanes: Vec<LaneWriteEngine>,
}

impl AutomationWriteBank {
    /// Preallocate engines for every lane configuration.
    pub fn new(configs: &[LaneWriteConfig]) -> Self {
        Self {
            lanes: configs.iter().copied().map(LaneWriteEngine::new).collect(),
        }
    }

    /// Preallocate from an owned configuration vector without reallocating.
    pub fn from_configs(configs: Vec<LaneWriteConfig>) -> Self {
        Self {
            lanes: configs.into_iter().map(LaneWriteEngine::new).collect(),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.lanes.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.lanes.is_empty()
    }

    #[inline]
    pub fn lanes(&self) -> &[LaneWriteEngine] {
        &self.lanes
    }

    #[inline]
    pub fn get(&self, slot: usize) -> Option<&LaneWriteEngine> {
        self.lanes.get(slot)
    }

    #[inline]
    pub fn get_mut(&mut self, slot: usize) -> Option<&mut LaneWriteEngine> {
        self.lanes.get_mut(slot)
    }

    /// Route one block to lane `slot` and return its effective normalized value.
    #[inline]
    pub fn step(
        &mut self,
        slot: usize,
        playing: bool,
        ppq: f64,
        playback_value: f32,
        block_frames: u32,
        producer: &mut AutomationCaptureProducer,
    ) -> Option<f32> {
        let engine = self.lanes.get_mut(slot)?;
        Some(engine.step(playing, ppq, playback_value, block_frames, producer))
    }

    #[inline]
    pub fn set_mode(&mut self, slot: usize, mode: AutomationMode) -> bool {
        let Some(engine) = self.lanes.get_mut(slot) else {
            return false;
        };
        engine.set_mode(mode);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn point(seq: u64) -> CapturedPoint {
        CapturedPoint {
            lane_id: (seq % 7) as u32,
            gesture_seq: seq,
            ppq: seq as f64 * 0.25,
            value: (seq % 1000) as f32 / 999.0,
            flags: if seq == 0 { FLAG_GESTURE_START } else { 0 },
        }
    }

    #[test]
    fn ring_preserves_fifo_when_full_and_accounts_overruns() {
        let (mut producer, mut consumer) = AutomationCaptureRing::new(3);
        assert_eq!(producer.capacity(), 4);
        for seq in 0..4u64 {
            assert!(producer.push(point(seq)));
        }
        assert_eq!(producer.len(), 4);
        assert!(!producer.push(point(4)));
        assert!(!producer.push(point(5)));
        assert_eq!(producer.dropped_count(), 2);

        let mut drained = Vec::new();
        assert_eq!(consumer.drain_into(&mut drained, 10), 4);
        assert_eq!(drained, (0..4u64).map(point).collect::<Vec<_>>());
        assert_eq!(producer.len(), 0);
        assert!(producer.push(point(6)));
        assert_eq!(producer.len(), 1);
        assert_eq!(consumer.pop(), Some(point(6)));
        assert!(consumer.pop().is_none());
    }

    #[test]
    fn ring_streams_half_a_million_points_in_order_between_threads() {
        const TOTAL: u64 = 500_000;
        let (mut producer, mut consumer) = AutomationCaptureRing::new(4096);
        let writer = thread::spawn(move || {
            for seq in 0..TOTAL {
                let p = point(seq);
                while producer.len() == producer.capacity() {
                    thread::yield_now();
                }
                assert!(producer.push(p));
            }
            producer.dropped_count()
        });
        let mut received = 0u64;
        while received < TOTAL {
            if let Some(p) = consumer.pop() {
                assert_eq!(p, point(received));
                received += 1;
            } else {
                thread::yield_now();
            }
        }
        assert_eq!(writer.join().unwrap(), 0);
        assert!(consumer.pop().is_none());
    }

    #[test]
    fn read_mode_never_records_and_returns_playback() {
        let mut engine = LaneWriteEngine::new(LaneWriteConfig {
            lane_id: 3,
            mode: AutomationMode::Read,
            touch_return_samples: 64,
            min_capture_interval_samples: 0,
        });
        let (mut producer, mut consumer) = AutomationCaptureRing::new(64);
        engine.begin_touch(0.9);
        for i in 0..8 {
            let out = engine.step(true, i as f64, 0.25, 128, &mut producer);
            assert_eq!(out, 0.25);
        }
        engine.end_touch();
        engine.on_transport_stop();
        let mut points = Vec::new();
        consumer.drain_into(&mut points, 100);
        assert!(points.is_empty());
    }

    #[test]
    fn touch_overrides_records_and_ramps_back_to_lane() {
        let mut engine = LaneWriteEngine::new(LaneWriteConfig {
            lane_id: 1,
            mode: AutomationMode::Touch,
            touch_return_samples: 256,
            min_capture_interval_samples: 0,
        });
        let (mut producer, mut consumer) = AutomationCaptureRing::new(256);

        assert_eq!(engine.step(true, 0.0, 0.2, 64, &mut producer), 0.2);
        engine.begin_touch(0.8);
        assert_eq!(engine.step(true, 0.5, 0.2, 64, &mut producer), 0.8);
        engine.move_gesture(0.95);
        assert_eq!(engine.step(true, 1.0, 0.2, 64, &mut producer), 0.95);
        engine.end_touch();

        let mut ramp = Vec::new();
        for i in 0..4 {
            let out = engine.step(true, 1.5 + i as f64 * 0.25, 0.2, 64, &mut producer);
            ramp.push(out);
            assert!((0.2 - 1e-6..=0.95 + 1e-6).contains(&out));
        }
        assert!(ramp[0] > ramp[1] && ramp[1] > ramp[2] && ramp[2] > ramp[3]);
        assert!((ramp[3] - 0.2).abs() < 1e-5);
        assert_eq!(engine.step(true, 2.5, 0.3, 64, &mut producer), 0.3);

        let mut points = Vec::new();
        consumer.drain_into(&mut points, 100);
        assert!(points.len() >= 4);
        assert_eq!(points[0].flags & FLAG_GESTURE_START, FLAG_GESTURE_START);
        assert_eq!(points[0].flags & FLAG_DISCONTINUITY, FLAG_DISCONTINUITY);
        assert_eq!(
            points[points.len() - 1].flags & FLAG_GESTURE_END,
            FLAG_GESTURE_END
        );
        assert!(points.iter().all(|p| p.gesture_seq == 1));
        assert!(points.iter().all(|p| p.lane_id == 1));
        let end = points[points.len() - 1];
        assert!((end.value - 0.2).abs() < 1e-5);
    }

    #[test]
    fn latch_holds_records_after_release_and_releases_on_transport_stop() {
        let mut engine = LaneWriteEngine::new(LaneWriteConfig {
            lane_id: 2,
            mode: AutomationMode::Latch,
            touch_return_samples: 128,
            min_capture_interval_samples: 0,
        });
        let (mut producer, mut consumer) = AutomationCaptureRing::new(256);

        assert_eq!(engine.step(true, 0.0, 0.1, 64, &mut producer), 0.1);
        engine.begin_touch(0.6);
        assert_eq!(engine.step(true, 0.5, 0.1, 64, &mut producer), 0.6);
        engine.end_touch();
        assert!(engine.is_latched());
        assert_eq!(engine.step(true, 1.0, 0.2, 64, &mut producer), 0.6);
        engine.on_transport_stop();
        assert_eq!(engine.step(false, 1.5, 0.2, 64, &mut producer), 0.2);
        assert!(!engine.is_latched());
        assert_eq!(engine.step(true, 2.0, 0.3, 64, &mut producer), 0.3);

        let mut points = Vec::new();
        consumer.drain_into(&mut points, 100);
        assert!(points.len() >= 3);
        assert_eq!(points[0].flags & FLAG_GESTURE_START, FLAG_GESTURE_START);
        assert_eq!(
            points[points.len() - 1].flags & FLAG_GESTURE_END,
            FLAG_GESTURE_END
        );
        assert!(points[1..points.len() - 1].iter().all(|p| p.value == 0.6));
    }

    #[test]
    fn latch_releases_when_transport_step_stops_playing() {
        let mut engine = LaneWriteEngine::new(LaneWriteConfig {
            lane_id: 2,
            mode: AutomationMode::Latch,
            touch_return_samples: 0,
            min_capture_interval_samples: 0,
        });
        let (mut producer, mut consumer) = AutomationCaptureRing::new(64);
        engine.begin_touch(0.7);
        assert_eq!(engine.step(true, 0.0, 0.1, 128, &mut producer), 0.7);
        engine.end_touch();
        assert_eq!(engine.step(false, 1.0, 0.1, 128, &mut producer), 0.1);
        assert_eq!(engine.step(true, 2.0, 0.4, 128, &mut producer), 0.4);
        let mut points = Vec::new();
        consumer.drain_into(&mut points, 100);
        assert!(points.iter().any(|p| p.flags & FLAG_GESTURE_END != 0));
    }

    #[test]
    fn write_mode_records_from_transport_play_without_touch() {
        let mut engine = LaneWriteEngine::new(LaneWriteConfig {
            lane_id: 4,
            mode: AutomationMode::Write,
            touch_return_samples: 0,
            min_capture_interval_samples: 0,
        });
        let (mut producer, mut consumer) = AutomationCaptureRing::new(256);
        assert_eq!(engine.step(true, 0.0, 0.4, 64, &mut producer), 0.4);
        assert_eq!(engine.step(true, 1.0, 0.5, 64, &mut producer), 0.5);
        engine.begin_touch(0.9);
        assert_eq!(engine.step(true, 2.0, 0.5, 64, &mut producer), 0.9);
        engine.end_touch();
        assert_eq!(engine.step(true, 3.0, 0.5, 64, &mut producer), 0.9);
        assert_eq!(engine.step(false, 4.0, 0.5, 64, &mut producer), 0.5);

        let mut points = Vec::new();
        consumer.drain_into(&mut points, 100);
        assert_eq!(points.len(), 5);
        assert_eq!(points[0].flags & FLAG_GESTURE_START, FLAG_GESTURE_START);
        assert_eq!(points[4].flags & FLAG_GESTURE_END, FLAG_GESTURE_END);
        assert_eq!(points[0].value, 0.4);
        assert_eq!(points[1].value, 0.5);
        assert_eq!(points[2].value, 0.9);
        assert!(points.iter().all(|p| p.gesture_seq == 1));
    }

    #[test]
    fn write_resets_gesture_input_across_stop_restart_and_mode_switch() {
        let mut engine = LaneWriteEngine::new(LaneWriteConfig {
            lane_id: 8,
            mode: AutomationMode::Write,
            touch_return_samples: 0,
            min_capture_interval_samples: 0,
        });
        let (mut producer, mut consumer) = AutomationCaptureRing::new(256);
        assert_eq!(engine.step(true, 0.0, 0.4, 64, &mut producer), 0.4);
        engine.begin_touch(0.9);
        assert_eq!(engine.step(true, 1.0, 0.4, 64, &mut producer), 0.9);
        engine.end_touch();
        assert_eq!(engine.step(false, 2.0, 0.4, 64, &mut producer), 0.4);
        assert_eq!(engine.step(true, 3.0, 0.3, 64, &mut producer), 0.3);
        engine.move_gesture(0.7);
        engine.on_transport_stop();
        assert_eq!(engine.step(true, 4.0, 0.2, 64, &mut producer), 0.2);
        let mut points = Vec::new();
        consumer.drain_into(&mut points, 256);
        assert!(points.iter().all(|p| p.value != 0.7));

        let mut switched = LaneWriteEngine::new(LaneWriteConfig {
            lane_id: 9,
            mode: AutomationMode::Read,
            touch_return_samples: 0,
            min_capture_interval_samples: 0,
        });
        let (mut other_producer, mut other_consumer) = AutomationCaptureRing::new(64);
        switched.move_gesture(0.85);
        switched.set_mode(AutomationMode::Write);
        assert_eq!(
            switched.step(true, 0.0, 0.25, 64, &mut other_producer),
            0.25
        );
        let mut other_points = Vec::new();
        other_consumer.drain_into(&mut other_points, 64);
        assert_eq!(other_points.len(), 1);
        assert_eq!(other_points[0].value, 0.25);
    }

    #[test]
    fn latch_touch_release_while_stopped_before_play_does_not_latch() {
        let mut engine = LaneWriteEngine::new(LaneWriteConfig {
            lane_id: 2,
            mode: AutomationMode::Latch,
            touch_return_samples: 0,
            min_capture_interval_samples: 0,
        });
        let (mut producer, mut consumer) = AutomationCaptureRing::new(64);
        engine.begin_touch(0.9);
        engine.end_touch();
        assert_eq!(engine.step(false, 0.0, 0.2, 64, &mut producer), 0.2);
        assert!(!engine.is_latched());
        assert_eq!(engine.step(true, 1.0, 0.2, 64, &mut producer), 0.2);
        let mut points = Vec::new();
        consumer.drain_into(&mut points, 64);
        assert!(points.is_empty());
    }

    #[test]
    fn trim_applies_signed_delta_clamped_and_records_composite() {
        let mut engine = LaneWriteEngine::new(LaneWriteConfig {
            lane_id: 5,
            mode: AutomationMode::Trim,
            touch_return_samples: 0,
            min_capture_interval_samples: 0,
        });
        let (mut producer, mut consumer) = AutomationCaptureRing::new(256);
        engine.begin_touch(0.5);
        assert!((engine.step(true, 0.0, 0.2, 64, &mut producer) - 0.2).abs() < 1e-6);
        engine.move_gesture(0.7);
        assert!((engine.step(true, 1.0, 0.2, 64, &mut producer) - 0.4).abs() < 1e-6);
        engine.move_gesture(1.0);
        assert_eq!(engine.step(true, 2.0, 0.8, 64, &mut producer), 1.0);
        engine.move_gesture(0.0);
        assert_eq!(engine.step(true, 3.0, 0.1, 64, &mut producer), 0.0);
        engine.end_touch();
        assert!((engine.step(true, 4.0, 0.1, 64, &mut producer) - 0.1).abs() < 1e-6);

        let mut points = Vec::new();
        consumer.drain_into(&mut points, 100);
        let values: Vec<f32> = points.iter().map(|p| p.value).collect();
        let expected = [0.2f32, 0.4, 1.0, 0.0, 0.0];
        assert_eq!(values.len(), expected.len());
        for (actual, expected) in values.iter().zip(expected) {
            assert!((actual - expected).abs() < 1e-5);
        }
        assert_eq!(points[0].flags & FLAG_GESTURE_START, FLAG_GESTURE_START);
        assert_eq!(
            points[points.len() - 1].flags & FLAG_GESTURE_END,
            FLAG_GESTURE_END
        );
    }

    #[test]
    fn non_finite_inputs_are_sanitized_and_interval_keeps_mandatory_markers() {
        let mut engine = LaneWriteEngine::new(LaneWriteConfig {
            lane_id: 6,
            mode: AutomationMode::Touch,
            touch_return_samples: 64,
            min_capture_interval_samples: 64,
        });
        let (mut producer, mut consumer) = AutomationCaptureRing::new(256);
        engine.begin_touch(f32::NAN);
        assert_eq!(engine.step(true, 0.0, f32::NAN, 16, &mut producer), 0.0);
        for i in 1..12 {
            let out = engine.step(true, i as f64 * 0.1, f32::INFINITY, 16, &mut producer);
            assert!(out.is_finite() && (0.0..=1.0).contains(&out));
        }
        engine.end_touch();
        for i in 0..8 {
            let out = engine.step(true, 2.0 + i as f64 * 0.1, f32::NAN, 16, &mut producer);
            assert!(out.is_finite() && (0.0..=1.0).contains(&out));
        }
        let mut points = Vec::new();
        consumer.drain_into(&mut points, 256);
        assert!(points.iter().all(|p| p.value.is_finite()));
        assert_eq!(points[0].flags & FLAG_GESTURE_START, FLAG_GESTURE_START);
        assert!(points.iter().any(|p| p.flags & FLAG_GESTURE_END != 0));
        let pg = points[0].ppq;
        assert!(points.len() < 20, "min interval should thin block captures");
        assert!(points[1].ppq > pg);
    }

    #[test]
    fn bank_routes_by_slot_without_allocating_and_tracks_mode_changes() {
        let configs = [
            LaneWriteConfig {
                lane_id: 10,
                mode: AutomationMode::Read,
                touch_return_samples: 0,
                min_capture_interval_samples: 0,
            },
            LaneWriteConfig {
                lane_id: 11,
                mode: AutomationMode::Touch,
                touch_return_samples: 64,
                min_capture_interval_samples: 0,
            },
        ];
        let mut bank = AutomationWriteBank::new(&configs);
        assert_eq!(bank.len(), 2);
        let (mut producer, mut consumer) = AutomationCaptureRing::new(64);
        assert!(bank.set_mode(0, AutomationMode::Write));
        assert_eq!(bank.step(0, true, 0.0, 0.3, 64, &mut producer), Some(0.3));
        assert_eq!(bank.step(1, true, 0.0, 0.7, 64, &mut producer), Some(0.7));
        assert_eq!(bank.step(9, true, 0.0, 0.7, 64, &mut producer), None);
        let mut points = Vec::new();
        consumer.drain_into(&mut points, 64);
        assert!(points.iter().any(|p| p.lane_id == 10));
        assert!(points.iter().all(|p| p.lane_id != 11));
    }
}
