//! P60a–c + Fallback 1: Type-enforced SPSC snapshot transport (`!Clone`, `&mut self`
//! `SnapshotProducer` / `SnapshotConsumer` endpoints) with host-side single-consume fan-out,
//! deterministic shared-clock snapshot age in audio frames at 30 Hz & 60 Hz, stalled-reader
//! non-blocking proof, `hide -> source replacement -> reveal` strict isolation (never displaying
//! a previous source's grains), and Fallback 1 snapshot age across transport loop wraparounds.
//!
//! Pure upstream example/test evidence: zero DSP/ABI/production changes.

use std::cell::UnsafeCell;
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, GrainSnapshot, Granulator, GranulatorBehavior, MAX_GRAINS,
    SharedStereoSource,
};

const SR: u64 = 48_000;
const BLOCK: u64 = 128;
const DIRTY_BIT: u8 = 0x04;
const IDX_MASK: u8 = 0x03;

/// Fixed caller-owned snapshot payload carrying both monotonic audio-clock frame (for truthful
/// age math even across transport loops) and musical transport position (for loop-aware UI).
#[derive(Clone, Copy, Debug)]
struct GrainSnapshotFrame {
    source_generation: u64,
    /// Monotonic audio-engine frame counter (never wraps backward on transport loops).
    monotonic_frame: u64,
    /// Musical transport position in frames (may wrap backward across `[loop_start, loop_end)`).
    transport_frame: u64,
    active_count: u8,
    grains: [GrainSnapshot; MAX_GRAINS],
}

impl Default for GrainSnapshotFrame {
    fn default() -> Self {
        Self {
            source_generation: 0,
            monotonic_frame: 0,
            transport_frame: 0,
            active_count: 0,
            grains: [GrainSnapshot {
                normalized_position: 0.0,
                normalized_age: 0.0,
                envelope: 0.0,
            }; MAX_GRAINS],
        }
    }
}

struct SnapshotChannelInner {
    slots: [UnsafeCell<GrainSnapshotFrame>; 3],
    mailbox: AtomicU8,
    writer_idx: UnsafeCell<u8>,
    reader_idx: UnsafeCell<u8>,
    vis_enabled: AtomicBool,
    /// Authoritative current source generation published by the audio thread on every source swap
    /// (so a consumer revealing after `hide -> source swap` rejects any stale unread pre-swap slot).
    live_source_generation: AtomicU64,
}

// SAFETY: Access to `writer_idx` is statically confined to the single non-Clone `SnapshotProducer`
// (`&mut self`), access to `reader_idx` is statically confined to the single non-Clone
// `SnapshotConsumer` (`&mut self`), and ownership of the third mailbox slot transfers exclusively
// via Acquire/Release atomic swaps on `mailbox`.
unsafe impl Sync for SnapshotChannelInner {}

/// Single-writer endpoint (`!Clone`, `&mut self` required to publish).
struct SnapshotProducer {
    inner: Arc<SnapshotChannelInner>,
    // `!Sync` ensures `&SnapshotProducer` cannot be shared across threads either.
    _not_sync: PhantomData<*mut ()>,
}

// SAFETY: Producer can be moved to the audio thread once; it is `!Clone` and `!Sync`.
unsafe impl Send for SnapshotProducer {}

/// Single-reader endpoint (`!Clone`, `&mut self` required to consume).
struct SnapshotConsumer {
    inner: Arc<SnapshotChannelInner>,
    last_consumed: Option<Arc<GrainSnapshotFrame>>,
    _not_sync: PhantomData<*mut ()>,
}

// SAFETY: Consumer can be moved to the UI/host thread once; it is `!Clone` and `!Sync`.
unsafe impl Send for SnapshotConsumer {}

fn snapshot_channel(vis_enabled: bool, initial_gen: u64) -> (SnapshotProducer, SnapshotConsumer) {
    let inner = Arc::new(SnapshotChannelInner {
        slots: [
            UnsafeCell::new(GrainSnapshotFrame::default()),
            UnsafeCell::new(GrainSnapshotFrame::default()),
            UnsafeCell::new(GrainSnapshotFrame::default()),
        ],
        mailbox: AtomicU8::new(1), // slot 0 = writer, slot 1 = mailbox, slot 2 = reader
        writer_idx: UnsafeCell::new(0),
        reader_idx: UnsafeCell::new(2),
        vis_enabled: AtomicBool::new(vis_enabled),
        live_source_generation: AtomicU64::new(initial_gen),
    });
    (
        SnapshotProducer {
            inner: inner.clone(),
            _not_sync: PhantomData,
        },
        SnapshotConsumer {
            inner,
            last_consumed: None,
            _not_sync: PhantomData,
        },
    )
}

impl SnapshotProducer {
    /// Notify transport of a source replacement on the audio thread. Immediately advances
    /// `live_source_generation` and publishes an empty frame for the new generation even if
    /// hidden, guaranteeing any pre-swap unread slot in `mailbox` is overwritten/invalidated.
    fn on_source_replaced(
        &mut self,
        new_generation: u64,
        monotonic_frame: u64,
        transport_frame: u64,
    ) {
        self.inner
            .live_source_generation
            .store(new_generation, Ordering::Release);
        // Overwrite writer slot with an empty frame stamped at `new_generation` and swap into
        // mailbox so no previous-source grains remain readable on reveal.
        // SAFETY: Exclusive `&mut self` on the sole non-Clone producer.
        let w = unsafe { *self.inner.writer_idx.get() };
        let slot = unsafe { &mut *self.inner.slots[w as usize].get() };
        slot.source_generation = new_generation;
        slot.monotonic_frame = monotonic_frame;
        slot.transport_frame = transport_frame;
        slot.active_count = 0;
        let prev = self.inner.mailbox.swap(w | DIRTY_BIT, Ordering::AcqRel);
        unsafe {
            *self.inner.writer_idx.get() = prev & IDX_MASK;
        }
    }

    /// Wait-free, zero-allocation publish from the audio thread. Never blocks even if the
    /// consumer is stalled indefinitely.
    fn publish(
        &mut self,
        gran: &Granulator,
        source_generation: u64,
        monotonic_frame: u64,
        transport_frame: u64,
    ) -> bool {
        if !self.inner.vis_enabled.load(Ordering::Relaxed) {
            return false;
        }
        // SAFETY: Exclusive `&mut self` on the sole non-Clone producer.
        let w = unsafe { *self.inner.writer_idx.get() };
        let slot = unsafe { &mut *self.inner.slots[w as usize].get() };
        let count = gran.snapshot_active_grains(&mut slot.grains);
        slot.source_generation = source_generation;
        slot.monotonic_frame = monotonic_frame;
        slot.transport_frame = transport_frame;
        slot.active_count = count as u8;
        let prev = self.inner.mailbox.swap(w | DIRTY_BIT, Ordering::AcqRel);
        unsafe {
            *self.inner.writer_idx.get() = prev & IDX_MASK;
        }
        true
    }
}

impl SnapshotConsumer {
    fn set_visible(&mut self, visible: bool) {
        self.inner.vis_enabled.store(visible, Ordering::Release);
        if !visible {
            // Clear host-retained view frame on hide so reveal never flashes stale pre-hide grains.
            self.last_consumed = None;
        }
    }

    /// Consume at most once per UI tick and share one immutable `Arc<GrainSnapshotFrame>` across
    /// all Studio views (`GranularView`, compact strip, inspector) without re-reading the mailbox.
    /// Rejects any frame whose `source_generation` lags behind `live_source_generation`.
    fn consume_for_views(&mut self) -> Option<Arc<GrainSnapshotFrame>> {
        let live_gen = self.inner.live_source_generation.load(Ordering::Acquire);
        let cur = self.inner.mailbox.load(Ordering::Acquire);
        if (cur & DIRTY_BIT) != 0 {
            // SAFETY: Exclusive `&mut self` on the sole non-Clone consumer.
            let r = unsafe { *self.inner.reader_idx.get() };
            let prev = self.inner.mailbox.swap(r, Ordering::AcqRel);
            let new_r = prev & IDX_MASK;
            let frame = unsafe {
                *self.inner.reader_idx.get() = new_r;
                *self.inner.slots[new_r as usize].get()
            };
            if frame.source_generation == live_gen {
                self.last_consumed = Some(Arc::new(frame));
            } else {
                self.last_consumed = None;
            }
        } else if let Some(ref cached) = self.last_consumed
            && cached.source_generation != live_gen
        {
            self.last_consumed = None;
        }
        self.last_consumed.clone()
    }
}

fn make_source(freq: f32) -> SharedStereoSource {
    let frames = 24_000usize;
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / SR as f32;
        let s = 0.25 * (2.0 * std::f32::consts::PI * freq * t).sin();
        pcm[f * 2] = s;
        pcm[f * 2 + 1] = s;
    }
    SharedStereoSource::from_interleaved(&pcm, SR as f32, SR as f32, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid source")
}

fn make_gran(source: SharedStereoSource, seed: u64) -> Granulator {
    let mut p = DEFAULTS;
    p[0] = 120.0;
    p[1] = 24.0;
    p[2] = 0.45;
    p[4] = 0.15;
    p[5] = 1.0;
    p[7] = 0.0;
    p[8] = 1.0;
    p[9] = 0.10;
    p[10] = 0.90;
    Granulator::new_source_only(SR as f32, p, source)
        .expect("gran")
        .with_behavior(GranulatorBehavior {
            reset_seed: Some(seed),
            immediate_first_grain: true,
        })
}

#[test]
fn p60a_b_simulated_clock_snapshot_age_at_30hz_60hz_shared_views_and_stalled_reader() {
    // Compile-time / design guarantee: `SnapshotProducer` and `SnapshotConsumer` do NOT implement
    // `Clone` or `Sync`; ownership is strictly one-writer / one-reader via `&mut self`.
    let source = make_source(220.0);
    let mut gran = make_gran(source, 0x6001);
    let (mut producer, mut consumer) = snapshot_channel(true, 1);

    let zero = [0.0_f32; BLOCK as usize];
    let mut ol = [0.0_f32; BLOCK as usize];
    let mut or = [0.0_f32; BLOCK as usize];

    // Measure sustained snapshot age in audio frames over 2.0 s (96,000 audio frames) using a
    // deterministic shared simulated audio-frame clock at BOTH 30 Hz (1600 frames/tick) and
    // 60 Hz (800 frames/tick), under both every-block publish and decimated stride publish.
    for &(label, ui_period_frames, publish_stride_blocks) in &[
        ("30hz_every_block", 1_600_u64, 1_u64),
        ("60hz_every_block", 800_u64, 1_u64),
        ("30hz_stride12", 1_600_u64, 12_u64),
        ("60hz_stride6", 800_u64, 6_u64),
    ] {
        gran.reset();
        let mut mono_frame = 0u64;
        let mut block_idx = 0u64;
        let mut next_ui = ui_period_frames;
        let mut ages = Vec::new();
        let mut reads = 0usize;

        while mono_frame < SR * 2 {
            gran.process_planar([&zero, &zero], [&mut ol, &mut or]);
            mono_frame += BLOCK;
            block_idx += 1;
            if block_idx.is_multiple_of(publish_stride_blocks) {
                assert!(producer.publish(&gran, 1, mono_frame, mono_frame));
            }
            while next_ui <= mono_frame {
                // Host consumes ONCE and fans out one `Arc<GrainSnapshotFrame>` to multiple views.
                let view_a = consumer.consume_for_views().expect("fresh view frame");
                let view_b = view_a.clone();
                assert!(Arc::ptr_eq(&view_a, &view_b));
                assert!(view_a.active_count >= 1);
                // Snapshot age measured at the simulated UI instant `next_ui` relative to the
                // audio frame that produced `view_a` (note: audio block finishing right at/before
                // `next_ui` gives age `next_ui.saturating_sub(frame)` or if block stepped past
                // `next_ui`, the previous block was `mono_frame - BLOCK <= next_ui`).
                let age_frames =
                    mono_frame.saturating_sub(view_a.monotonic_frame) + (mono_frame - next_ui);
                ages.push(age_frames);
                reads += 1;
                next_ui += ui_period_frames;
            }
        }
        ages.sort_unstable();
        let min_a = ages[0];
        let p50_a = ages[ages.len() / 2];
        let max_a = *ages.last().unwrap();
        println!(
            "P60b_AGE_FRAMES {label}: reads={reads} min={min_a} p50={p50_a} max={max_a} (max_ms={:.2})",
            max_a as f64 * 1000.0 / SR as f64
        );
        assert!(reads >= 59);
        if publish_stride_blocks == 1 {
            assert!(
                max_a < BLOCK,
                "every-block publish must keep snapshot age < 1 block ({BLOCK} frames), got {max_a}"
            );
        } else {
            assert!(
                max_a <= publish_stride_blocks * BLOCK + BLOCK,
                "decimated publish age bounded by stride + 1 block, got {max_a}"
            );
        }
    }

    // Stalled reader proof: consumer does NOT read for 2,000 consecutive audio blocks (5.33 s);
    // producer publishes all 2,000 blocks non-blocking, and when consumer wakes up it gets exact
    // latest frame immediately without backlog!
    let base_mono = 1_000_000_u64;
    for b in 1..=2_000_u64 {
        gran.process_planar([&zero, &zero], [&mut ol, &mut or]);
        assert!(producer.publish(&gran, 1, base_mono + b * BLOCK, b * BLOCK));
    }
    let woken = consumer
        .consume_for_views()
        .expect("woken consumer receives latest frame");
    assert_eq!(woken.monotonic_frame, base_mono + 2_000 * BLOCK);
}

#[test]
fn p60c_and_fallback1_hide_swap_reveal_isolation_and_transport_loop_age() {
    let src_a = make_source(220.0);
    let src_b = make_source(440.0);
    let mut gran = make_gran(src_a, 0x6002);
    let (mut producer, mut consumer) = snapshot_channel(true, 1);

    let zero = [0.0_f32; BLOCK as usize];
    let mut ol = [0.0_f32; BLOCK as usize];
    let mut or = [0.0_f32; BLOCK as usize];

    // 1. Source A (gen 1) publishes active grains; UI consumes and displays them.
    let mut mono = 0u64;
    for _ in 0..8 {
        gran.process_planar([&zero, &zero], [&mut ol, &mut or]);
        mono += BLOCK;
        assert!(producer.publish(&gran, 1, mono, mono));
    }
    let before_hide = consumer.consume_for_views().expect("gen 1 visible");
    assert_eq!(before_hide.source_generation, 1);
    assert!(before_hide.active_count >= 1);

    // Publish one more Source A frame that remains UNREAD in the mailbox right before hide!
    gran.process_planar([&zero, &zero], [&mut ol, &mut or]);
    mono += BLOCK;
    assert!(producer.publish(&gran, 1, mono, mono));

    // 2. UI hides the pane (`set_visible(false)`).
    consumer.set_visible(false);

    // 3. While hidden, audio thread replaces Source A -> Source B (`gen = 2`).
    let _retired = gran
        .try_install_shared_source(src_b)
        .expect("swap to source B");
    producer.on_source_replaced(2, mono, mono);

    // Confirm publish returns false while hidden (zero snapshot work).
    assert!(!producer.publish(&gran, 2, mono + BLOCK, mono + BLOCK));

    // 4. UI reveals (`set_visible(true)`) BEFORE any Source B audio block has even run:
    //    MUST NOT display any Source A (`gen = 1`) grains!
    consumer.set_visible(true);
    let on_reveal_pre_audio = consumer.consume_for_views();
    if let Some(frame) = on_reveal_pre_audio {
        assert_eq!(frame.source_generation, 2);
        assert_eq!(
            frame.active_count, 0,
            "reveal before Source B spawns must show 0 grains, never Source A grains"
        );
    }

    // 5. Source B runs and publishes -> UI displays strictly gen 2 grains.
    gran.process_planar([&zero, &zero], [&mut ol, &mut or]);
    mono += BLOCK;
    assert!(producer.publish(&gran, 2, mono, mono));
    let after_reveal = consumer.consume_for_views().expect("gen 2 visible");
    assert_eq!(after_reveal.source_generation, 2);
    assert!(after_reveal.active_count >= 1);

    // 6. Fallback 1: Snapshot age after a transport loop wraparound (`loop_start = 48_000`,
    //    `loop_end = 96_000`). Transport frame jumps backward (`95,936 -> 48,064`), yet
    //    monotonic_frame advances continuously so snapshot age stays strictly valid (`0..BLOCK`)!
    let loop_start = 48_000_u64;
    let loop_len = 48_000_u64;
    let mut transport = 95_744_u64; // 2 blocks before loop wrap
    for _ in 0..8 {
        gran.process_planar([&zero, &zero], [&mut ol, &mut or]);
        mono += BLOCK;
        transport = loop_start + ((transport - loop_start + BLOCK) % loop_len);
        assert!(producer.publish(&gran, 2, mono, transport));
        let snap = consumer.consume_for_views().expect("loop frame");
        let age = mono - snap.monotonic_frame;
        assert_eq!(age, 0);
        assert!(snap.transport_frame >= loop_start && snap.transport_frame < loop_start + loop_len);
    }
    // Verify transport actually wrapped backward into `[48_000, 48_768)`.
    assert!(transport < 49_000);
}
