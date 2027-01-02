//! Strict zero-allocation & zero-deallocation real-time audio thread verification suite.
//!
//! Installs a custom `#[global_allocator]` tracking every heap allocation and deallocation
//! and asserts strictly `0` allocations and `0` deallocations during:
//! - `process_block()` / `process_frame()` and `reset()` across every architecture
//! - `BlockResampler::process()` and `reset()`
//! - `ModelSlot::poll_swap()` (including retire-ring saturation fallback), while confirming
//!   that retired models are deallocated ONLY when the control thread calls `reclaim_retired()`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use manifold_neural_rt::{
    Activation, BlockResampler, DenseLayer, GruLayer, GruModel, LinearFirModel, LstmLayer,
    LstmModel, MlpModel, ModelMetadata, ModelSlot, NeuralEffectModel, RETIRE_QUEUE_CAPACITY,
    load_json_model,
};
use serde_json::json;

struct CountingAllocator;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
    static DEALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: Delegates directly to `std::alloc::System` while updating `const`-initialized
// TLS counters (zero heap allocation in TLS access, complete isolation across test threads).
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        COUNTING.with(|c| {
            if c.get() {
                ALLOC_COUNT.with(|n| n.set(n.get() + 1));
            }
        });
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        COUNTING.with(|c| {
            if c.get() {
                DEALLOC_COUNT.with(|n| n.set(n.get() + 1));
            }
        });
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        COUNTING.with(|c| {
            if c.get() {
                ALLOC_COUNT.with(|n| n.set(n.get() + 1));
                DEALLOC_COUNT.with(|n| n.set(n.get() + 1));
            }
        });
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

fn measure_allocs<F: FnOnce()>(f: F) -> (usize, usize) {
    ALLOC_COUNT.with(|n| n.set(0));
    DEALLOC_COUNT.with(|n| n.set(0));
    COUNTING.with(|c| c.set(true));
    f();
    COUNTING.with(|c| c.set(false));
    let allocs = ALLOC_COUNT.with(Cell::get);
    let deallocs = DEALLOC_COUNT.with(Cell::get);
    (allocs, deallocs)
}

fn build_v07_wavenet() -> NeuralEffectModel {
    // Nested condition_dsp (1 -> 2) + parent WaveNet with FiLM + head1x1 + blended gating.
    let cond_w = vec![0.1_f32; 4 + (4 * 4 * 3 + 4 + 4 + 4 * 4 + 4) + (2 * 4 + 2) + 1];
    // Parent: in=1, cond=2, ch=4, bn=4, k=3, dil=[1, 2], blended => conv_out=8, head_size=1
    // rechannel: 4*1 = 4
    // per layer: conv(8*4*3 + 8 = 104) + mixin(8*2 = 16) + l1x1(4*4 + 4 = 20)
    //            + conv_pre_film(shift=true: 8*2 + 8 = 24) + act_post_film(shift=true: 8*2 + 8 = 24)
    //            = 188 per layer * 2 = 376
    // head_rechannel: 1*4 + 1 = 5
    // head_scale: 1
    let parent_w = vec![0.05_f32; 4 + 376 + 5 + 1];
    let doc = json!({
        "version": "0.7.0",
        "architecture": "WaveNet",
        "config": {
            "condition_dsp": {
                "version": "0.5.4",
                "architecture": "WaveNet",
                "config": {
                    "layers": [{
                        "input_size": 1,
                        "condition_size": 1,
                        "head_size": 2,
                        "channels": 4,
                        "kernel_size": 3,
                        "dilations": [1],
                        "activation": "Tanh",
                        "gated": false,
                        "head_bias": true
                    }],
                    "head": null,
                    "head_scale": 0.1
                },
                "weights": cond_w
            },
            "layers": [{
                "input_size": 1,
                "condition_size": 2,
                "head_size": 1,
                "channels": 4,
                "bottleneck": 4,
                "kernel_size": 3,
                "dilations": [1, 2],
                "activation": "SiLU",
                "secondary_activation": "Sigmoid",
                "gating_mode": "blended",
                "head_bias": true,
                "conv_pre_film": { "active": true, "shift": true },
                "activation_post_film": { "active": true, "shift": true }
            }],
            "head": null,
            "head_scale": 0.05
        },
        "weights": parent_w
    });
    load_json_model(&serde_json::to_vec(&doc).unwrap()).unwrap()
}

fn build_lstm() -> NeuralEffectModel {
    let h = 16;
    let l0 = LstmLayer::new(
        1,
        h,
        &vec![0.05; 4 * h * (1 + h)],
        vec![0.01; 4 * h],
        vec![0.1; h],
        vec![-0.1; h],
    )
    .unwrap();
    let m = LstmModel::new(
        vec![l0],
        &vec![0.1; h],
        vec![0.0],
        true,
        ModelMetadata::default(),
    )
    .unwrap();
    NeuralEffectModel::Lstm(Box::new(m))
}

fn build_gru() -> NeuralEffectModel {
    let h = 16;
    let l0 = GruLayer::new(
        1,
        h,
        &vec![0.05; 3 * h],
        &vec![0.05; 3 * h * h],
        vec![0.02; 3 * h],
        vec![-0.02; 3 * h],
        vec![0.0; h],
    )
    .unwrap();
    let m = GruModel::new(
        vec![l0],
        &vec![0.1; h],
        vec![0.0],
        true,
        ModelMetadata::default(),
    )
    .unwrap();
    NeuralEffectModel::Gru(Box::new(m))
}

fn build_mlp() -> MlpModel {
    let l0 = DenseLayer::new(
        1,
        16,
        &[0.1; 16],
        Some(vec![0.0; 16]),
        Activation::Siren(30.0),
    )
    .unwrap();
    let l1 = DenseLayer::new(16, 1, &[0.1; 16], Some(vec![0.0; 1]), Activation::Tanh).unwrap();
    MlpModel::new(vec![l0, l1], true, 64, ModelMetadata::default()).unwrap()
}

fn build_linear() -> NeuralEffectModel {
    let m = LinearFirModel::new(
        1,
        1,
        32,
        &[0.03; 32],
        Some(vec![0.0]),
        64,
        ModelMetadata::default(),
    )
    .unwrap();
    NeuralEffectModel::Linear(Box::new(m))
}

#[test]
fn test_zero_alloc_all_models_process_and_reset() {
    let input = vec![0.25_f32; 257];
    let mut output = vec![0.0_f32; 257];

    // WaveNet v0.7 with FiLM + condition_dsp (block 257 > internal max_block 64!)
    let mut wn = build_v07_wavenet();
    let (a, d) = measure_allocs(|| {
        for _ in 0..8 {
            wn.process_block(&input, &[], &mut output);
        }
        wn.reset();
        wn.process_block(&input, &[], &mut output);
    });
    assert_eq!((a, d), (0, 0), "WaveNet allocated/deallocated in RT path");

    // LSTM
    let mut lstm = build_lstm();
    let (a, d) = measure_allocs(|| {
        lstm.process_block(&input, &[], &mut output);
        lstm.reset();
        lstm.process_block(&input, &[], &mut output);
    });
    assert_eq!((a, d), (0, 0), "LSTM allocated/deallocated in RT path");

    // GRU
    let mut gru = build_gru();
    let (a, d) = measure_allocs(|| {
        gru.process_block(&input, &[], &mut output);
        gru.reset();
        gru.process_block(&input, &[], &mut output);
    });
    assert_eq!((a, d), (0, 0), "GRU allocated/deallocated in RT path");

    // MLP (both block and single-frame)
    let mut mlp = build_mlp();
    let mut single_out = [0.0_f32; 1];
    let (a, d) = measure_allocs(|| {
        mlp.process_block(&input, &[], &mut output);
        mlp.process_frame(&[0.5], &mut single_out);
        mlp.reset();
        mlp.process_block(&input, &[], &mut output);
    });
    assert_eq!((a, d), (0, 0), "MLP allocated/deallocated in RT path");

    // Linear FIR
    let mut lin = build_linear();
    let (a, d) = measure_allocs(|| {
        lin.process_block(&input, &[], &mut output);
        lin.reset();
        lin.process_block(&input, &[], &mut output);
    });
    assert_eq!((a, d), (0, 0), "Linear allocated/deallocated in RT path");
}

#[test]
fn test_zero_alloc_resampler() {
    let input = vec![0.3_f32; 512];
    let mut rs = BlockResampler::new(44_100.0, 48_000.0);
    let mut output = vec![0.0_f32; rs.max_output_frames(512)];

    let (a, d) = measure_allocs(|| {
        for _ in 0..8 {
            let n = rs.process(&input, &mut output);
            assert!(n > 0);
        }
        rs.reset();
        let n = rs.process(&input, &mut output);
        assert!(n > 0);
    });
    assert_eq!(
        (a, d),
        (0, 0),
        "BlockResampler allocated/deallocated in RT path"
    );
}

#[test]
fn test_zero_alloc_model_slot_swap_and_deferred_reclaim() {
    let slot: ModelSlot<NeuralEffectModel> = ModelSlot::new();
    let mut active = Box::new(build_lstm());
    let replacement = Box::new(build_gru());
    slot.stage(replacement);

    let input = vec![0.2_f32; 128];
    let mut output = vec![0.0_f32; 128];

    // Audio thread swap + process: MUST be strictly 0 allocs and 0 deallocs!
    let mut swapped = false;
    let (a, d) = measure_allocs(|| {
        swapped = slot.poll_swap(&mut active);
        active.process_block(&input, &[], &mut output);
    });
    assert!(swapped);
    assert_eq!(
        (a, d),
        (0, 0),
        "ModelSlot::poll_swap must not allocate or drop on audio thread"
    );
    assert_eq!(slot.retired_count(), 1);

    // Control thread reclaims retired model: deallocations MUST occur here!
    let mut reclaimed = 0;
    let (a_ctrl, d_ctrl) = measure_allocs(|| {
        reclaimed = slot.reclaim_retired();
    });
    assert_eq!(reclaimed, 1);
    assert_eq!(a_ctrl, 0);
    assert!(
        d_ctrl > 0,
        "reclaim_retired must drop retired Box<NeuralEffectModel> on control thread"
    );

    // Stress test: overflow RetireQueue (> 16 swaps without reclaiming) to verify
    // the 1-slot audio-side `pending_retire` fallback prevents ANY drop on the audio thread!
    let mut staged_batch: Vec<Box<NeuralEffectModel>> = (0..(RETIRE_QUEUE_CAPACITY + 2))
        .map(|_| Box::new(build_linear()))
        .collect();

    // First 16 swaps fill RetireQueue (16/16).
    for _ in 0..RETIRE_QUEUE_CAPACITY {
        slot.stage(staged_batch.pop().unwrap());
        let mut ok = false;
        let (a, d) = measure_allocs(|| {
            ok = slot.poll_swap(&mut active);
        });
        assert!(ok);
        assert_eq!((a, d), (0, 0));
    }
    assert_eq!(slot.retired_count(), RETIRE_QUEUE_CAPACITY);

    // 17th swap succeeds and parks displaced model in `pending_retire` (0 drops!).
    slot.stage(staged_batch.pop().unwrap());
    let mut ok17 = false;
    let (a, d) = measure_allocs(|| {
        ok17 = slot.poll_swap(&mut active);
    });
    assert!(ok17);
    assert_eq!((a, d), (0, 0));

    // 18th swap is deferred while `pending_retire` is occupied and queue is full (0 drops!).
    slot.stage(staged_batch.pop().unwrap());
    let mut ok18 = true;
    let (a, d) = measure_allocs(|| {
        ok18 = slot.poll_swap(&mut active);
    });
    assert!(
        !ok18,
        "swap must defer when queue and pending_retire are full"
    );
    assert_eq!((a, d), (0, 0));

    // Control thread reclaims the 16 queued models.
    assert_eq!(slot.reclaim_retired(), RETIRE_QUEUE_CAPACITY);

    // Next audio poll flushes `pending_retire` and completes the deferred 18th swap (0 drops!).
    let mut ok18_retry = false;
    let (a, d) = measure_allocs(|| {
        ok18_retry = slot.poll_swap(&mut active);
    });
    assert!(ok18_retry);
    assert_eq!((a, d), (0, 0));

    // Control thread reclaims the final 2 retired models cleanly.
    assert_eq!(slot.reclaim_retired(), 2);
}
