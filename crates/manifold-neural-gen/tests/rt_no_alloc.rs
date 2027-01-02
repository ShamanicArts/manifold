//! Real-time zero-allocation / zero-deallocation verification for `NeuralSamplerNode::process()`.
//!
//! Uses a custom `#[global_allocator]` with thread-local counting to prove that
//! `process()` performs strictly 0 heap allocations and 0 heap deallocations
//! across 12-voice polyphonic playback, live hit swaps, resampling, DSP post-finishing,
//! and 8-take lookahead round-robin (with retired `Arc<GeneratedAudio>` handles dropped
//! strictly off the audio thread).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use manifold_neural_gen::{
    GeneratedAudio, LOOKAHEAD_TAKES, MAX_VOICES, NeuralSamplerFactory, PARAM_GAIN,
    PARAM_RELOAD_EVERY_HIT, PARAM_TONE_AIR_DB, PARAM_TONE_BASS_DB, PARAM_TUNE_SEMITONES,
    PARAM_WIDTH, quantize_sample_24bit,
};
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomProcessCtx, EventKind, MAX_CUSTOM_PORTS, SignalKind,
};

struct CountingAllocator;

thread_local! {
    static COUNTING_ENABLED: Cell<bool> = const { Cell::new(false) };
    static THREAD_ALLOCS: Cell<usize> = const { Cell::new(0) };
    static THREAD_DEALLOCS: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNTING_ENABLED.with(|enabled| {
            if enabled.get() {
                THREAD_ALLOCS.with(|c| c.set(c.get() + 1));
            }
        });
        // SAFETY: delegates directly to the system allocator.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        COUNTING_ENABLED.with(|enabled| {
            if enabled.get() {
                THREAD_DEALLOCS.with(|c| c.set(c.get() + 1));
            }
        });
        // SAFETY: delegates directly to the system allocator.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

fn measure_rt_section<F: FnOnce()>(f: F) -> (usize, usize) {
    THREAD_ALLOCS.with(|c| c.set(0));
    THREAD_DEALLOCS.with(|c| c.set(0));
    COUNTING_ENABLED.with(|e| e.set(true));
    f();
    COUNTING_ENABLED.with(|e| e.set(false));
    let allocs = THREAD_ALLOCS.with(Cell::get);
    let deallocs = THREAD_DEALLOCS.with(Cell::get);
    (allocs, deallocs)
}

fn make_audio(seed: u32, frames: usize) -> Arc<GeneratedAudio> {
    let mut samples = Vec::with_capacity(frames * 2);
    let freq = 180.0 + f64::from(seed) * 25.0;
    for i in 0..frames {
        let t = i as f64 / 44_100.0;
        let env = (-t * 14.0).exp();
        let l = (t * freq * std::f64::consts::TAU).sin() * env * 0.7;
        let r = (t * (freq * 1.01) * std::f64::consts::TAU).cos() * env * 0.7;
        samples.push(quantize_sample_24bit(l as f32));
        samples.push(quantize_sample_24bit(r as f32));
    }
    Arc::new(
        GeneratedAudio::from_interleaved(
            44_100,
            2,
            samples,
            format!(r#"{{"seed":{seed}}}"#),
            BTreeMap::new(),
        )
        .unwrap(),
    )
}

#[test]
fn process_performs_zero_allocs_and_zero_deallocs_across_12_voices_swaps_and_lookahead() {
    let factory = NeuralSamplerFactory::model_free();
    let sample_rate = 48_000.0_f32; // Non-44.1 kHz to exercise 24-tap sinc resampler!
    let frames = 64usize;
    let (mut node, handle) = factory
        .prepare_with_handle(&CustomNodeConfig::new(), sample_rate, frames)
        .unwrap();

    // Activate all instant post-finisher stages + resampling + transposition.
    assert!(node.set_parameter(PARAM_GAIN, 0.9));
    assert!(node.set_parameter(PARAM_TUNE_SEMITONES, 2.5));
    assert!(node.set_parameter(PARAM_TONE_BASS_DB, 3.0));
    assert!(node.set_parameter(PARAM_TONE_AIR_DB, -2.0));
    assert!(node.set_parameter(PARAM_WIDTH, 1.35));

    // Pre-allocate planar audio buffers once off the audio thread.
    let mut out_l = vec![0.0_f32; frames];
    let mut out_r = vec![0.0_f32; frames];
    let mut extra = Vec::new();
    let in_signals = [SignalKind::Midi; MAX_CUSTOM_PORTS];
    let out_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let in_l: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];
    let in_r: [&[f32]; MAX_CUSTOM_PORTS] = [&[]; MAX_CUSTOM_PORTS];

    // Stage initial active audio + 8 lookahead takes off the audio thread.
    let initial = make_audio(1, 512);
    let initial_weak = Arc::downgrade(&initial);
    assert!(handle.publish_active(initial));

    let mut take_weaks = Vec::with_capacity(LOOKAHEAD_TAKES);
    let mut take_counters = Vec::with_capacity(LOOKAHEAD_TAKES);
    for ring in 0..LOOKAHEAD_TAKES {
        let take_audio = make_audio(100 + ring as u32, 384);
        take_weaks.push(Arc::downgrade(&take_audio));
        let struck = handle.publish_take(ring, take_audio).unwrap();
        take_counters.push(struck);
    }

    // 1. Exercise 12-voice polyphonic playback + voice stealing + live active hit swap.
    let replacement = make_audio(2, 512);
    let replacement_ready = Arc::new(AtomicUsize::new(0));
    let mut total_peak = 0.0_f32;

    let (allocs_1, deallocs_1) = measure_rt_section(|| {
        for block in 0..20 {
            if block < MAX_VOICES + 4 {
                node.send_event(EventKind::NoteOn {
                    channel: 0,
                    note: 36,
                    velocity: 110,
                });
            }
            let mut ctx = CustomProcessCtx::new(
                frames,
                sample_rate,
                frames,
                1,
                in_signals,
                in_l,
                in_r,
                1,
                out_signals,
                &mut out_l,
                &mut out_r,
                &mut extra,
            );
            node.process(&mut ctx);
            for &s in &out_l {
                total_peak = total_peak.max(s.abs());
            }
        }
    });
    assert_eq!(
        allocs_1, 0,
        "expected 0 allocations during 12-voice playback"
    );
    assert_eq!(
        deallocs_1, 0,
        "expected 0 deallocations during 12-voice playback"
    );
    assert!(total_peak > 0.05, "expected audible output");

    // Publish live hit replacement off the audio thread, then process until prior voices finish
    // so `initial` moves into `retired` WITHOUT dropping on the audio thread!
    assert!(handle.publish_active(replacement));
    replacement_ready.fetch_add(1, Ordering::Relaxed);

    let (allocs_2, deallocs_2) = measure_rt_section(|| {
        for _ in 0..20 {
            let mut ctx = CustomProcessCtx::new(
                frames,
                sample_rate,
                frames,
                1,
                in_signals,
                in_l,
                in_r,
                1,
                out_signals,
                &mut out_l,
                &mut out_r,
                &mut extra,
            );
            node.process(&mut ctx);
        }
    });
    assert_eq!(allocs_2, 0, "expected 0 allocations during live hit swap");
    assert_eq!(
        deallocs_2, 0,
        "expected 0 deallocations during live hit swap (Arc must NOT drop on audio thread)"
    );
    // `initial` MUST still be alive in the off-thread retirement queue until drained!
    assert!(
        initial_weak.upgrade().is_some(),
        "retired Arc<GeneratedAudio> must wait for off-thread drain"
    );
    assert!(handle.retired_count() >= 1);
    assert!(handle.drain_retired() >= 1);
    assert!(
        initial_weak.upgrade().is_none(),
        "retired Arc<GeneratedAudio> must drop once drained off-thread"
    );

    // 2. Exercise 8-take lookahead round-robin (both unheard takes and deterministic wrap-around).
    assert!(node.set_parameter(PARAM_RELOAD_EVERY_HIT, 1.0));
    let (allocs_3, deallocs_3) = measure_rt_section(|| {
        for _ in 0..(LOOKAHEAD_TAKES * 2) {
            node.send_event(EventKind::NoteOn {
                channel: 0,
                note: 38,
                velocity: 120,
            });
            let mut ctx = CustomProcessCtx::new(
                frames,
                sample_rate,
                frames,
                1,
                in_signals,
                in_l,
                in_r,
                1,
                out_signals,
                &mut out_l,
                &mut out_r,
                &mut extra,
            );
            node.process(&mut ctx);
        }
    });
    assert_eq!(
        allocs_3, 0,
        "expected 0 allocations during 8-take round-robin"
    );
    assert_eq!(
        deallocs_3, 0,
        "expected 0 deallocations during 8-take round-robin"
    );
    for (ring, counter) in take_counters.iter().enumerate() {
        assert_eq!(
            counter.load(Ordering::Acquire),
            2,
            "lookahead take {ring} should be struck twice across 16 round-robin hits"
        );
    }

    // Replace all 8 lookahead takes off-thread, run RT until old voices decay, prove 0 RT drops.
    for ring in 0..LOOKAHEAD_TAKES {
        assert!(
            handle
                .publish_take(ring, make_audio(200 + ring as u32, 256))
                .is_some()
        );
    }
    let (allocs_4, deallocs_4) = measure_rt_section(|| {
        for _ in 0..16 {
            let mut ctx = CustomProcessCtx::new(
                frames,
                sample_rate,
                frames,
                1,
                in_signals,
                in_l,
                in_r,
                1,
                out_signals,
                &mut out_l,
                &mut out_r,
                &mut extra,
            );
            node.process(&mut ctx);
        }
    });
    assert_eq!(
        allocs_4, 0,
        "expected 0 allocations during 8-take refill swap"
    );
    assert_eq!(
        deallocs_4, 0,
        "expected 0 deallocations during 8-take refill swap"
    );
    assert!(handle.drain_retired() >= LOOKAHEAD_TAKES);
    for (ring, weak) in take_weaks.iter().enumerate() {
        assert!(
            weak.upgrade().is_none(),
            "old lookahead take {ring} should drop after off-thread drain"
        );
    }
}
