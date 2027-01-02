//! Integration, harmonic quality, hot-swap, round-trip, zero-allocation RT, and
//! numerical stress test suite for `manifold/neural-amp` and `manifold/neural-mlp`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f32::consts::TAU;

use manifold_neural_rt::{
    Activation, DenseLayer, LinearFirModel, MlpModel, ModelMetadata, NeuralEffectModel, encode_mfnn,
};
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS,
    NodeRegistry, SignalKind, node_abi::ModuleHost, resource,
};
use manifold_pack_neural::amp::{
    CMD_REPREWARM, CMD_SELECT_STARTER, NeuralAmp, PARAM_CALIBRATE, PARAM_COND1, PARAM_DC_BLOCK,
    PARAM_INPUT_DB, PARAM_MIX, PARAM_OUTPUT_DB, PARAM_STEREO_MODE,
};
use manifold_pack_neural::mlp::{
    NeuralMlp, PARAM_DRIVE, PARAM_MIX as MLP_PARAM_MIX, PARAM_MODE, PARAM_PRESET, PARAM_SLEW_MS,
};
use manifold_pack_neural::{neural_amp_factory, neural_mlp_factory, register_all};

// ============================================================================
// Thread-local counting global allocator for strict zero-alloc RT verification
// ============================================================================

struct CountingAllocator;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
    static DEALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: Delegates directly to `System` while incrementing const-initialized
// thread-local counters (zero heap allocation, full isolation across threads).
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
    (ALLOC_COUNT.with(Cell::get), DEALLOC_COUNT.with(Cell::get))
}

// ============================================================================
// Test helpers (zero-alloc process harnesses, Opaque State codec, THD)
// ============================================================================

fn encode_opaque(bytes: &[u8]) -> ([f32; 2], Vec<f32>) {
    let meta = resource::encode_opaque_meta(bytes.len());
    let mut data = vec![0.0_f32; resource::opaque_state_float_len(bytes.len())];
    resource::encode_opaque_bytes_at(bytes, 0, &mut data);
    (meta, data)
}

fn export_opaque_bytes(node: &dyn CustomNode) -> Vec<u8> {
    let (meta_len, data_len) = node
        .export_resource(0, resource::OPAQUE_STATE, 0, &mut [], &mut [])
        .expect("OPAQUE_STATE size probe must succeed");
    assert_eq!(meta_len, 2);
    assert!(data_len > 0);
    let mut meta = vec![0.0_f32; meta_len];
    let mut data = vec![0.0_f32; data_len];
    let (mw, dw) = node
        .export_resource(0, resource::OPAQUE_STATE, 0, &mut meta, &mut data)
        .expect("OPAQUE_STATE export must succeed");
    assert_eq!((mw, dw), (meta_len, data_len));
    let mut decoded = Vec::new();
    assert!(resource::decode_opaque_bytes(&meta, &data, &mut decoded));
    decoded
}

fn sine_wave(frames: usize, sr: f32, freq_hz: f32, amp: f32) -> Vec<f32> {
    (0..frames)
        .map(|i| amp * (TAU * freq_hz * (i as f32) / sr).sin())
        .collect()
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

/// Measure Total Harmonic Distortion (ratio, e.g. 0.05 = 5%) of `signal`
/// relative to `fundamental_hz` at `sample_rate` using Hann-windowed DFT bins
/// for harmonics 1..=10.
fn measure_thd(signal: &[f32], sample_rate: f64, fundamental_hz: f64) -> f64 {
    let n = signal.len();
    assert!(n >= 512);
    // Remove DC mean before harmonic DFT.
    let mean = signal.iter().map(|&s| f64::from(s)).sum::<f64>() / (n as f64);

    let mag_sq = |freq: f64| -> f64 {
        let mut re = 0.0_f64;
        let mut im = 0.0_f64;
        let omega = std::f64::consts::TAU * freq / sample_rate;
        for (i, &s) in signal.iter().enumerate() {
            let win = 0.5 * (1.0 - (std::f64::consts::TAU * i as f64 / n as f64).cos());
            let v = (f64::from(s) - mean) * win;
            let phase = omega * (i as f64);
            re += v * phase.cos();
            im -= v * phase.sin();
        }
        re * re + im * im
    };

    let f1 = mag_sq(fundamental_hz);
    assert!(f1 > 1e-12, "fundamental energy too small: {f1}");
    let mut harm_sum = 0.0_f64;
    for k in 2..=10 {
        let fk = fundamental_hz * (k as f64);
        if fk < 0.45 * sample_rate {
            harm_sum += mag_sq(fk);
        }
    }
    (harm_sum / f1).sqrt()
}

/// Process a `NeuralAmp` (as `&mut dyn CustomNode`) with stereo audio and optional `cond1..3`.
fn run_amp(
    node: &mut dyn CustomNode,
    sr: f32,
    in_l: &[f32],
    in_r: &[f32],
    conds: [Option<&[f32]>; 3],
    out_l: &mut [f32],
    out_r: &mut [f32],
) {
    let frames = in_l.len();
    let zeros = [0.0_f32; 4096];
    let z = &zeros[..frames.min(zeros.len())];
    let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    input_signals[0] = SignalKind::Audio;
    input_signals[1] = SignalKind::Control;
    input_signals[2] = SignalKind::Control;
    input_signals[3] = SignalKind::Control;

    let mut mask = 1u32;
    let mut input_left = [z; MAX_CUSTOM_PORTS];
    let mut input_right = [z; MAX_CUSTOM_PORTS];
    input_left[0] = in_l;
    input_right[0] = in_r;
    for (idx, c) in conds.iter().enumerate() {
        if let Some(slice) = c {
            input_left[1 + idx] = slice;
            mask |= 1u32 << (1 + idx);
        }
    }

    let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    output_signals[0] = SignalKind::Audio;
    let mut extra: [Vec<f32>; 0] = [];
    let mut ctx = CustomProcessCtx::new(
        frames,
        sr,
        frames,
        4,
        input_signals,
        input_left,
        input_right,
        1,
        output_signals,
        out_l,
        out_r,
        &mut extra,
    )
    .with_input_connected_mask(mask);
    node.process(&mut ctx);
}

/// Pre-allocated test harness buffers for `NeuralMlp` (zero allocations inside `run()`).
struct MlpBuffers {
    out_l: Vec<f32>,
    out_r: Vec<f32>,
    extra_outputs: Vec<Vec<f32>>,
    zeros: Vec<f32>,
}

impl MlpBuffers {
    fn new(max_frames: usize) -> Self {
        Self {
            out_l: vec![0.0; max_frames],
            out_r: vec![0.0; max_frames],
            extra_outputs: vec![vec![0.0; max_frames * 2]; 4],
            zeros: vec![0.0; max_frames],
        }
    }

    fn run(
        &mut self,
        node: &mut dyn CustomNode,
        sr: f32,
        in_l: &[f32],
        in_r: &[f32],
        xs: [Option<&[f32]>; 4],
    ) {
        let frames = in_l.len();
        let max_frames = self.out_l.len();
        let z = &self.zeros[..frames];

        let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        input_signals[0] = SignalKind::Audio;
        for s in input_signals.iter_mut().take(5).skip(1) {
            *s = SignalKind::Control;
        }

        let mut mask = 1u32;
        let mut input_left = [z; MAX_CUSTOM_PORTS];
        let mut input_right = [z; MAX_CUSTOM_PORTS];
        input_left[0] = in_l;
        input_right[0] = in_r;
        for (k, x) in xs.iter().enumerate() {
            if let Some(slice) = x {
                input_left[1 + k] = slice;
                mask |= 1u32 << (1 + k);
            }
        }

        let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        output_signals[0] = SignalKind::Audio;
        for s in output_signals.iter_mut().take(5).skip(1) {
            *s = SignalKind::Control;
        }

        let mut ctx = CustomProcessCtx::new(
            frames,
            sr,
            max_frames,
            5,
            input_signals,
            input_left,
            input_right,
            5,
            output_signals,
            &mut self.out_l[..frames],
            &mut self.out_r[..frames],
            &mut self.extra_outputs,
        )
        .with_input_connected_mask(mask);
        node.process(&mut ctx);
    }

    fn y(&self, idx: usize, frames: usize) -> &[f32] {
        &self.extra_outputs[idx][..frames]
    }
}

/// Build a valid `.nam` v0.5.4 WaveNet JSON payload with known calibration metadata.
fn sample_nam_wavenet_json(head_scale: f32, input_level_dbu: f64, loudness: f64) -> Vec<u8> {
    // 1 LayerArray: in=1, cond=1, ch=2, bn=2, head_size=1, k=3, dil=[1], gated=false, head_bias=true
    // rechannel: 2*1 = 2
    // layer0: conv(2*2*3 + 2 = 14) + mixin(2*1 = 2) + l1x1(2*2 + 2 = 6) = 22
    // head_rechannel: 1*2 + 1 = 3
    // trailing head_scale: 1
    // Total = 28 weights
    let weights: [f32; 28] = [
        // rechannel (2)
        1.5, -1.2, // conv w (12) + b (2)
        0.2, 0.5, 1.4, -0.1, 0.3, 0.6, -0.2, 0.4, 1.3, 0.15, -0.25, 0.8, 0.25, -0.20,
        // mixin (2)
        1.1, -0.9, // layer1x1 w (4) + b (2)
        0.4, -0.2, 0.2, 0.4, 0.05, -0.05, // head_rechannel w (2) + b (1)
        0.8, -0.7, 0.0, // head_scale (1)
        head_scale,
    ];
    let w_str = weights
        .iter()
        .map(|w| format!("{w}"))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{
            "version": "0.5.4",
            "architecture": "WaveNet",
            "metadata": {{
                "name": "Test NAM WaveNet",
                "gear_type": "amp",
                "input_level_dbu": {input_level_dbu},
                "loudness": {loudness}
            }},
            "sample_rate": 48000.0,
            "config": {{
                "layers": [{{
                    "input_size": 1,
                    "condition_size": 1,
                    "head_size": 1,
                    "channels": 2,
                    "kernel_size": 3,
                    "dilations": [1],
                    "activation": "Tanh",
                    "gated": false,
                    "head_bias": true
                }}],
                "head": null,
                "head_scale": {head_scale}
            }},
            "weights": [{w_str}]
        }}"#
    )
    .into_bytes()
}

// ============================================================================
// 1. Starter neural-amp quality, parameters, stereoMode, dcBlock, resampling
// ============================================================================

#[test]
fn neural_amp_starters_enrich_harmonics_and_respect_all_parameters() {
    let sr = 48_000.0_f32;
    let frames = 4096;
    let sine = sine_wave(frames, sr, 440.0, 0.5);

    let factory = neural_amp_factory();
    assert!(factory.spec().valid());
    let mut node = factory
        .prepare(&CustomNodeConfig::new(), sr, frames)
        .expect("prepare neural-amp");

    // Verify all 3 built-in starter models (0 = WarmTubeGru, 1 = CrunchWaveNet, 2 = CleanPreampMlp).
    for starter_idx in [0u32, 1, 2] {
        if starter_idx > 0 {
            assert!(node.apply_command(CMD_SELECT_STARTER, &[starter_idx as f32]));
        }
        let mut out_l = vec![0.0_f32; frames];
        let mut out_r = vec![0.0_f32; frames];
        // Settle 1 block then measure steady-state block.
        run_amp(
            node.as_mut(),
            sr,
            &sine,
            &sine,
            [None, None, None],
            &mut out_l,
            &mut out_r,
        );
        run_amp(
            node.as_mut(),
            sr,
            &sine,
            &sine,
            [None, None, None],
            &mut out_l,
            &mut out_r,
        );

        assert!(out_l.iter().all(|s| s.is_finite()));
        assert!(out_r.iter().all(|s| s.is_finite()));
        let level = rms(&out_l);
        assert!(
            level > 0.05,
            "starter {starter_idx} produced near-silent audio: rms={level}"
        );
        let thd = measure_thd(&out_l[512..], f64::from(sr), 440.0);
        assert!(
            thd > 0.005,
            "starter {starter_idx} THD too low: {:.3}% (expected > 0.5%)",
            thd * 100.0
        );
        assert_eq!(node.meter(1), Some(1.0));
        assert_eq!(node.meter(2), Some(48_000.0));
        assert_eq!(node.meter(3), Some(0.0));
        assert!(node.meter(0).unwrap() > -40.0);
    }

    // Return to starter 0 (WarmTubeGru) and verify mix, inputDb, outputDb, cond1.
    assert!(node.apply_command(CMD_SELECT_STARTER, &[0.0]));
    let mut out_l = vec![0.0_f32; 512];
    let mut out_r = vec![0.0_f32; 512];
    run_amp(
        node.as_mut(),
        sr,
        &sine[..512],
        &sine[..512],
        [None, None, None],
        &mut out_l,
        &mut out_r,
    );

    // mix = 0.0 -> dry passthrough (after 32-sample ramp)
    assert!(node.set_parameter(PARAM_MIX, 0.0));
    node.reset();
    run_amp(
        node.as_mut(),
        sr,
        &sine[..512],
        &sine[..512],
        [None, None, None],
        &mut out_l,
        &mut out_r,
    );
    let max_dry_err = out_l
        .iter()
        .zip(&sine[..512])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        max_dry_err < 1e-6,
        "mix=0 must pass dry signal unmodified, err={max_dry_err}"
    );

    // outputDb = +6 dB vs 0 dB (wet)
    assert!(node.set_parameter(PARAM_MIX, 1.0));
    assert!(node.set_parameter(PARAM_OUTPUT_DB, 0.0));
    node.reset();
    run_amp(
        node.as_mut(),
        sr,
        &sine[..1024],
        &sine[..1024],
        [None, None, None],
        &mut vec![0.0; 1024],
        &mut vec![0.0; 1024],
    );
    let mut ref_l = vec![0.0_f32; 1024];
    let mut ref_r = vec![0.0_f32; 1024];
    run_amp(
        node.as_mut(),
        sr,
        &sine[..1024],
        &sine[..1024],
        [None, None, None],
        &mut ref_l,
        &mut ref_r,
    );
    let rms_0db = rms(&ref_l);

    assert!(node.set_parameter(PARAM_OUTPUT_DB, 6.0));
    node.reset();
    run_amp(
        node.as_mut(),
        sr,
        &sine[..1024],
        &sine[..1024],
        [None, None, None],
        &mut vec![0.0; 1024],
        &mut vec![0.0; 1024],
    );
    let mut boost_l = vec![0.0_f32; 1024];
    let mut boost_r = vec![0.0_f32; 1024];
    run_amp(
        node.as_mut(),
        sr,
        &sine[..1024],
        &sine[..1024],
        [None, None, None],
        &mut boost_l,
        &mut boost_r,
    );
    let ratio = rms(&boost_l) / rms_0db;
    assert!(
        (ratio - 1.995).abs() < 0.05,
        "outputDb +6 dB expected ~2.0x gain, got {ratio}"
    );

    // inputDb = -12 dB vs +12 dB changes harmonic distortion / output level
    assert!(node.set_parameter(PARAM_OUTPUT_DB, 0.0));
    assert!(node.set_parameter(PARAM_INPUT_DB, -12.0));
    node.reset();
    let mut quiet_l = vec![0.0_f32; frames];
    let mut quiet_r = vec![0.0_f32; frames];
    run_amp(
        node.as_mut(),
        sr,
        &sine,
        &sine,
        [None, None, None],
        &mut quiet_l,
        &mut quiet_r,
    );
    let thd_quiet = measure_thd(&quiet_l[512..], f64::from(sr), 440.0);

    assert!(node.set_parameter(PARAM_INPUT_DB, 12.0));
    node.reset();
    let mut hot_l = vec![0.0_f32; frames];
    let mut hot_r = vec![0.0_f32; frames];
    run_amp(
        node.as_mut(),
        sr,
        &sine,
        &sine,
        [None, None, None],
        &mut hot_l,
        &mut hot_r,
    );
    let thd_hot = measure_thd(&hot_l[512..], f64::from(sr), 440.0);
    assert!(
        thd_hot > thd_quiet,
        "higher inputDb should increase harmonic saturation: hot={thd_hot:.4} vs quiet={thd_quiet:.4}"
    );

    // cond1 parameter + connected control port modifies output
    assert!(node.set_parameter(PARAM_INPUT_DB, 0.0));
    assert!(node.set_parameter(PARAM_COND1, 0.0));
    node.reset();
    let mut c0_l = vec![0.0_f32; 512];
    let mut c0_r = vec![0.0_f32; 512];
    run_amp(
        node.as_mut(),
        sr,
        &sine[..512],
        &sine[..512],
        [None, None, None],
        &mut c0_l,
        &mut c0_r,
    );
    let cond_cv = vec![0.8_f32; 512];
    node.reset();
    let mut c1_l = vec![0.0_f32; 512];
    let mut c1_r = vec![0.0_f32; 512];
    run_amp(
        node.as_mut(),
        sr,
        &sine[..512],
        &sine[..512],
        [Some(&cond_cv), None, None],
        &mut c1_l,
        &mut c1_r,
    );
    let cond_diff: f32 = c0_l
        .iter()
        .zip(&c1_l)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        cond_diff > 1e-3,
        "cond1 CV input should modulate starter model, diff={cond_diff}"
    );

    // stereoMode: 0 = MonoSumToStereo vs 1 = DualMono
    let zeros_512 = vec![0.0_f32; 512];
    assert!(node.set_parameter(PARAM_STEREO_MODE, 0.0));
    node.reset();
    let mut ms_l = vec![0.0_f32; 512];
    let mut ms_r = vec![0.0_f32; 512];
    run_amp(
        node.as_mut(),
        sr,
        &sine[..512],
        &zeros_512,
        [None, None, None],
        &mut ms_l,
        &mut ms_r,
    );
    assert_eq!(
        ms_l, ms_r,
        "MonoSumToStereo must emit identical wet L and R"
    );
    assert!(rms(&ms_r) > 0.05);

    assert!(node.set_parameter(PARAM_STEREO_MODE, 1.0));
    node.reset();
    let mut dm_l = vec![0.0_f32; 512];
    let mut dm_r = vec![0.0_f32; 512];
    run_amp(
        node.as_mut(),
        sr,
        &sine[..512],
        &zeros_512,
        [None, None, None],
        &mut dm_l,
        &mut dm_r,
    );
    assert!(rms(&dm_l) > 0.05);
    assert!(
        rms(&dm_r) < 1e-3,
        "DualMono with silent R input must keep R silent, got rms={}",
        rms(&dm_r)
    );

    // dcBlock = 1 vs 0 on a DC-biased linear FIR model
    let dc_fir = LinearFirModel::new(
        1,
        1,
        1,
        &[1.0],
        Some(vec![0.4]),
        64,
        ModelMetadata {
            architecture: "Linear".into(),
            sample_rate: Some(48_000.0),
            ..ModelMetadata::default()
        },
    )
    .unwrap();
    let mfnn = encode_mfnn(&NeuralEffectModel::Linear(Box::new(dc_fir)));
    let (meta, data) = encode_opaque(&mfnn);
    assert!(node.receive_resource(0, resource::OPAQUE_STATE, &meta, &data));

    assert!(node.set_parameter(PARAM_DC_BLOCK, 0.0));
    let mut dc_off_l = vec![0.0_f32; 4096];
    let mut dc_off_r = vec![0.0_f32; 4096];
    run_amp(
        node.as_mut(),
        sr,
        &vec![0.0; 4096],
        &vec![0.0; 4096],
        [None, None, None],
        &mut dc_off_l,
        &mut dc_off_r,
    );
    let mean_off = dc_off_l[2048..].iter().sum::<f32>() / 2048.0;
    assert!(
        (mean_off - 0.4).abs() < 1e-3,
        "dcBlock=0 should pass DC bias 0.4, got {mean_off}"
    );

    assert!(node.set_parameter(PARAM_DC_BLOCK, 1.0));
    let mut dc_on_l = vec![0.0_f32; 4096];
    let mut dc_on_r = vec![0.0_f32; 4096];
    // Run several blocks so the 10 Hz DC blocker settles completely.
    for _ in 0..8 {
        run_amp(
            node.as_mut(),
            sr,
            &vec![0.0; 4096],
            &vec![0.0; 4096],
            [None, None, None],
            &mut dc_on_l,
            &mut dc_on_r,
        );
    }
    let mean_on = dc_on_l[2048..].iter().sum::<f32>() / 2048.0;
    assert!(
        mean_on.abs() < 0.02,
        "dcBlock=1 should block DC bias, got {mean_on}"
    );
}

#[test]
fn neural_amp_resamples_cleanly_at_44100_hz_and_reports_latency() {
    let host_sr = 44_100.0_f32;
    let factory = neural_amp_factory();
    let mut node = factory
        .prepare(&CustomNodeConfig::new(), host_sr, 1024)
        .unwrap();

    // Default starter expects 48 kHz -> resampler active at 44.1 kHz host rate.
    assert_eq!(node.meter(2), Some(48_000.0));
    let latency = node.meter(3).unwrap();
    assert!(
        latency > 10.0,
        "expected non-zero resampler latency at 44.1 kHz, got {latency}"
    );
    assert_eq!(node.latency_samples(), latency.round() as usize);

    let sine = sine_wave(4096, host_sr, 440.0, 0.5);
    let mut out_l = vec![0.0_f32; 4096];
    let mut out_r = vec![0.0_f32; 4096];
    run_amp(
        node.as_mut(),
        host_sr,
        &sine,
        &sine,
        [None, None, None],
        &mut out_l,
        &mut out_r,
    );
    assert!(out_l.iter().all(|s| s.is_finite()));
    assert!(rms(&out_l[512..]) > 0.05);
    let thd = measure_thd(&out_l[512..], f64::from(host_sr), 440.0);
    assert!(thd > 0.005, "resampled amp THD too low: {thd}");
}

// ============================================================================
// 2. Hot-swap .nam JSON + MFNN binary & export_resource round-trip
// ============================================================================

#[test]
fn neural_amp_hotswaps_nam_json_and_mfnn_and_roundtrips_export_resource() {
    let sr = 48_000.0_f32;
    let frames = 512;
    let sine = sine_wave(frames, sr, 440.0, 0.4);

    let factory = neural_amp_factory();
    let mut node = factory
        .prepare(&CustomNodeConfig::new(), sr, frames)
        .unwrap();

    // Baseline output from starter WarmTubeGru.
    let mut base_l = vec![0.0_f32; frames];
    let mut base_r = vec![0.0_f32; frames];
    run_amp(
        node.as_mut(),
        sr,
        &sine,
        &sine,
        [None, None, None],
        &mut base_l,
        &mut base_r,
    );

    // 1. Hot-swap a .nam JSON WaveNet with explicit NAM calibration metadata.
    let nam_bytes = sample_nam_wavenet_json(0.45, 18.0, -12.0);
    let (nam_meta, nam_data) = encode_opaque(&nam_bytes);
    assert!(node.receive_resource(0, resource::OPAQUE_STATE, &nam_meta, &nam_data));
    assert!(node.apply_command(CMD_REPREWARM, &[]));

    let mut nam_cal_l = vec![0.0_f32; frames];
    let mut nam_cal_r = vec![0.0_f32; frames];
    run_amp(
        node.as_mut(),
        sr,
        &sine,
        &sine,
        [None, None, None],
        &mut nam_cal_l,
        &mut nam_cal_r,
    );
    assert!(nam_cal_l.iter().all(|s| s.is_finite()));
    assert!(rms(&nam_cal_l) > 0.01);
    let diff_from_starter: f32 = base_l
        .iter()
        .zip(&nam_cal_l)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        diff_from_starter > 0.02,
        ".nam JSON hot-swap did not change output: max_diff={diff_from_starter}"
    );

    // Verify calibrate toggle (1 -> 0) changes output level when NAM metadata is present.
    assert!(node.set_parameter(PARAM_CALIBRATE, 0.0));
    node.reset();
    let mut nam_uncal_l = vec![0.0_f32; frames];
    let mut nam_uncal_r = vec![0.0_f32; frames];
    run_amp(
        node.as_mut(),
        sr,
        &sine,
        &sine,
        [None, None, None],
        &mut nam_uncal_l,
        &mut nam_uncal_r,
    );
    assert!(
        rms(&nam_uncal_l) > rms(&nam_cal_l) * 1.4,
        "calibrate=1 (-6 dB input, -6 dB loudness) should attenuate relative to calibrate=0"
    );
    assert!(node.set_parameter(PARAM_CALIBRATE, 1.0));

    // Export .nam model as compact MFNN via export_resource (both full and chunked offset readback)
    // and restore into fresh node.
    let exported_nam_mfnn = export_opaque_bytes(node.as_ref());
    assert!(exported_nam_mfnn.starts_with(&manifold_neural_rt::MFNN_MAGIC));

    // Verify chunked export_resource with non-zero float offset matches single-shot export byte-for-byte.
    let (m_len, total_floats) = node
        .export_resource(0, resource::OPAQUE_STATE, 0, &mut [], &mut [])
        .unwrap();
    let mut chunk_meta = vec![0.0_f32; m_len];
    let mut chunk_data = vec![0.0_f32; total_floats];
    let mut off = 0usize;
    while off < total_floats {
        let end = (off + 17).min(total_floats);
        let (_, dw) = node
            .export_resource(
                0,
                resource::OPAQUE_STATE,
                off as u32,
                &mut chunk_meta,
                &mut chunk_data[off..end],
            )
            .unwrap();
        assert_eq!(dw, end - off);
        off = end;
    }
    let mut chunk_decoded = Vec::new();
    assert!(resource::decode_opaque_bytes(
        &chunk_meta,
        &chunk_data,
        &mut chunk_decoded
    ));
    assert_eq!(chunk_decoded, exported_nam_mfnn);

    let mut restored = factory
        .prepare(&CustomNodeConfig::new(), sr, frames)
        .unwrap();
    let (exp_meta, exp_data) = encode_opaque(&exported_nam_mfnn);
    assert!(restored.receive_resource(0, resource::OPAQUE_STATE, &exp_meta, &exp_data));

    node.reset();
    restored.reset();
    let mut a_l = vec![0.0_f32; frames];
    let mut a_r = vec![0.0_f32; frames];
    let mut b_l = vec![0.0_f32; frames];
    let mut b_r = vec![0.0_f32; frames];
    run_amp(
        node.as_mut(),
        sr,
        &sine,
        &sine,
        [None, None, None],
        &mut a_l,
        &mut a_r,
    );
    run_amp(
        restored.as_mut(),
        sr,
        &sine,
        &sine,
        [None, None, None],
        &mut b_l,
        &mut b_r,
    );
    let max_rt_err: f32 = a_l
        .iter()
        .zip(&b_l)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max);
    assert!(
        max_rt_err < 1e-6,
        "export_resource -> receive_resource round-trip mismatch: {max_rt_err}"
    );

    // 2. Hot-swap a distinct MFNN binary model (Linear inverting FIR) and verify change + round-trip.
    let fir = LinearFirModel::new(
        1,
        1,
        3,
        &[-0.25, 0.5, -0.75],
        Some(vec![0.0]),
        64,
        ModelMetadata {
            name: Some("Test FIR".into()),
            architecture: "Linear".into(),
            sample_rate: Some(48_000.0),
            ..ModelMetadata::default()
        },
    )
    .unwrap();
    let fir_bytes = encode_mfnn(&NeuralEffectModel::Linear(Box::new(fir)));
    let (fir_meta, fir_data) = encode_opaque(&fir_bytes);
    assert!(node.receive_resource(0, resource::OPAQUE_STATE, &fir_meta, &fir_data));

    let mut fir_l = vec![0.0_f32; frames];
    let mut fir_r = vec![0.0_f32; frames];
    run_amp(
        node.as_mut(),
        sr,
        &sine,
        &sine,
        [None, None, None],
        &mut fir_l,
        &mut fir_r,
    );
    let fir_diff: f32 = a_l
        .iter()
        .zip(&fir_l)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max);
    assert!(fir_diff > 0.05, "MFNN hot-swap did not change output");

    // Corrupt / wrong-slot / wrong-kind payloads are rejected cleanly without crashing.
    assert!(!node.receive_resource(1, resource::OPAQUE_STATE, &fir_meta, &fir_data));
    assert!(!node.receive_resource(0, resource::STEREO_PCM, &fir_meta, &fir_data));
    let (bad_meta, bad_data) = encode_opaque(b"not a valid model");
    assert!(!node.receive_resource(0, resource::OPAQUE_STATE, &bad_meta, &bad_data));
    assert!(!node.apply_command(CMD_SELECT_STARTER, &[99.0]));
    assert!(!node.apply_command(999, &[]));
}

// ============================================================================
// 3. manifold/neural-mlp: ControlMap + AudioShaper (SIREN) + MFNN hot-swap
// ============================================================================

#[test]
fn neural_mlp_works_in_control_map_and_audio_shaper_and_hotswaps_mfnn() {
    let sr = 48_000.0_f32;
    let frames = 2048;
    let factory = neural_mlp_factory();
    assert!(factory.spec().valid());
    let mut node = factory
        .prepare(&CustomNodeConfig::new(), sr, frames)
        .expect("prepare neural-mlp");
    let mut bufs = MlpBuffers::new(frames);

    // --- Mode 0: ControlMap (x0..x3 -> y0..y3 with smooth slew) ---
    let silence = vec![0.0_f32; frames];
    let x0 = vec![0.7_f32; frames];
    let x1 = vec![-0.4_f32; frames];
    let x2 = vec![0.3_f32; frames];
    let x3 = vec![0.6_f32; frames];

    assert!(node.set_parameter(PARAM_MODE, 0.0));
    assert!(node.set_parameter(PARAM_SLEW_MS, 25.0));
    bufs.run(
        node.as_mut(),
        sr,
        &silence,
        &silence,
        [Some(&x0), Some(&x1), Some(&x2), Some(&x3)],
    );

    // With 25 ms slew (tau = 1200 samples), y0 should start near 0 and converge smoothly.
    let y0 = bufs.y(0, frames);
    assert!(y0.iter().all(|v| v.is_finite()));
    assert!(
        y0[0].abs() < y0[frames - 1].abs(),
        "slewMs=25 should ramp smoothly from 0 toward target"
    );
    let max_step = y0
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        max_step < 0.01,
        "slewed control output jumped abruptly: max_step={max_step}"
    );
    // Meters 0..3 match the final y0..y3 values.
    for k in 0..4 {
        let m = node.meter(k).expect("meter 0..3 present");
        let last = bufs.y(k, frames)[frames - 1];
        assert!(
            (m - last).abs() < 1e-6,
            "meter({k})={m} != y{k}[last]={last}"
        );
    }
    assert_eq!(node.meter(4), None);

    // Different x inputs produce distinct y outputs.
    let settled_a: [f32; 4] = std::array::from_fn(|k| node.meter(k).unwrap());
    assert!(node.set_parameter(PARAM_SLEW_MS, 0.0));
    let x0_b = vec![-0.8_f32; frames];
    let x1_b = vec![0.5_f32; frames];
    bufs.run(
        node.as_mut(),
        sr,
        &silence,
        &silence,
        [Some(&x0_b), Some(&x1_b), Some(&x2), Some(&x3)],
    );
    let settled_b: [f32; 4] = std::array::from_fn(|k| node.meter(k).unwrap());
    let delta: f32 = settled_a
        .iter()
        .zip(&settled_b)
        .map(|(a, b)| (a - b).abs())
        .sum();
    assert!(
        delta > 0.5,
        "changing x0..x3 must significantly change y0..y3: delta={delta}"
    );

    // --- Mode 1: AudioShaper with SIREN Wavefolder (preset 1) ---
    let sine = sine_wave(frames, sr, 440.0, 0.5);
    assert!(node.set_parameter(PARAM_MODE, 1.0));
    assert!(node.set_parameter(PARAM_PRESET, 1.0)); // SirenWavefolder
    assert!(node.set_parameter(PARAM_DRIVE, 2.0));
    assert!(node.set_parameter(MLP_PARAM_MIX, 1.0));

    bufs.run(node.as_mut(), sr, &sine, &sine, [None, None, None, None]);
    assert!(bufs.out_l.iter().all(|s| s.is_finite()));
    assert!(rms(&bufs.out_l) > 0.05);
    let thd_siren = measure_thd(&bufs.out_l, f64::from(sr), 440.0);
    assert!(
        thd_siren > 0.02,
        "SIREN wavefolder should create rich harmonics, got THD={:.2}%",
        thd_siren * 100.0
    );

    // Conditioning x0 modulates SIREN audio waveshaping output.
    let dry_siren = bufs.out_l.clone();
    bufs.run(
        node.as_mut(),
        sr,
        &sine,
        &sine,
        [Some(&x0), None, None, None],
    );
    let cond_diff: f32 = dry_siren
        .iter()
        .zip(&bufs.out_l)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        cond_diff > 0.02,
        "x0 control input should modulate AudioShaper output, diff={cond_diff}"
    );

    // Preset 2 (HarmonicShaper) also enriches harmonics cleanly.
    assert!(node.set_parameter(PARAM_PRESET, 2.0));
    bufs.run(node.as_mut(), sr, &sine, &sine, [None, None, None, None]);
    let thd_harm = measure_thd(&bufs.out_l, f64::from(sr), 440.0);
    assert!(
        thd_harm > 0.01,
        "HarmonicShaper THD too low: {:.2}%",
        thd_harm * 100.0
    );

    // --- Hot-swap custom MFNN MLP weights (1 -> 4 SIREN -> 1 Identity) & round-trip ---
    let l0 = DenseLayer::new(
        1,
        4,
        &[1.0, -2.0, 3.0, -4.0],
        Some(vec![0.1, -0.2, 0.3, -0.1]),
        Activation::Siren(2.5),
    )
    .unwrap();
    let l1 = DenseLayer::new(
        4,
        1,
        &[0.4, -0.3, 0.25, -0.2],
        Some(vec![0.0]),
        Activation::Identity,
    )
    .unwrap();
    let custom_mlp = MlpModel::new(vec![l0, l1], false, 64, ModelMetadata::default()).unwrap();
    let custom_bytes = encode_mfnn(&NeuralEffectModel::Mlp(Box::new(custom_mlp)));
    let (c_meta, c_data) = encode_opaque(&custom_bytes);
    assert!(node.receive_resource(0, resource::OPAQUE_STATE, &c_meta, &c_data));

    let pre_swap = bufs.out_l.clone();
    bufs.run(node.as_mut(), sr, &sine, &sine, [None, None, None, None]);
    let swap_diff: f32 = pre_swap
        .iter()
        .zip(&bufs.out_l)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(swap_diff > 0.05, "custom MFNN swap did not change output");

    // Round-trip via export_resource into a fresh neural-mlp node.
    let exported = export_opaque_bytes(node.as_ref());
    let mut fresh = factory
        .prepare(&CustomNodeConfig::new(), sr, frames)
        .unwrap();
    assert!(fresh.set_parameter(PARAM_MODE, 1.0));
    assert!(fresh.set_parameter(PARAM_DRIVE, 2.0));
    let (em, ed) = encode_opaque(&exported);
    assert!(fresh.receive_resource(0, resource::OPAQUE_STATE, &em, &ed));

    let mut bufs_fresh = MlpBuffers::new(frames);
    bufs_fresh.run(fresh.as_mut(), sr, &sine, &sine, [None, None, None, None]);
    let rt_err: f32 = bufs
        .out_l
        .iter()
        .zip(&bufs_fresh.out_l)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        rt_err < 1e-6,
        "neural-mlp export_resource round-trip mismatch: {rt_err}"
    );
}

// ============================================================================
// 4. Strict zero-allocation & zero-deallocation RT test (including ModelSlot swap!)
// ============================================================================

#[test]
fn zero_allocations_and_zero_deallocations_in_rt_process_across_live_swaps() {
    let sr = 48_000.0_f32;
    let frames = 256;
    let sine = sine_wave(frames, sr, 440.0, 0.45);
    let cond = vec![0.25_f32; frames];

    // --- Test A: NeuralAmp (including resampled 44.1 kHz AND live ModelSlot swap!) ---
    for test_sr in [48_000.0_f32, 44_100.0_f32] {
        let mut amp = NeuralAmp::new(test_sr);
        let mut out_l = vec![0.0_f32; frames];
        let mut out_r = vec![0.0_f32; frames];

        // Stage a replacement model off-audio BEFORE entering the RT section.
        let fir = LinearFirModel::new(
            1,
            1,
            8,
            &[0.125; 8],
            Some(vec![0.0]),
            64,
            ModelMetadata {
                architecture: "Linear".into(),
                sample_rate: Some(48_000.0),
                ..ModelMetadata::default()
            },
        )
        .unwrap();
        let mfnn = encode_mfnn(&NeuralEffectModel::Linear(Box::new(fir)));
        let (meta, data) = encode_opaque(&mfnn);
        assert!(amp.receive_resource(0, resource::OPAQUE_STATE, &meta, &data));

        // Build stack-only CustomProcessCtx and run audio callback, parameter edits,
        // live ModelSlot::poll_swap, stereoMode flip, reset(), and meter().
        let zeros = [0.0_f32; 256];
        let mut extra: [Vec<f32>; 0] = [];
        let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        input_signals[0] = SignalKind::Audio;
        input_signals[1] = SignalKind::Control;
        input_signals[2] = SignalKind::Control;
        input_signals[3] = SignalKind::Control;
        let mut input_left = [&zeros[..]; MAX_CUSTOM_PORTS];
        let mut input_right = [&zeros[..]; MAX_CUSTOM_PORTS];
        input_left[0] = &sine;
        input_right[0] = &sine;
        input_left[1] = &cond;
        let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        output_signals[0] = SignalKind::Audio;

        let (allocs, deallocs) = measure_allocs(|| {
            // Block 1 triggers live ModelSlot::poll_swap (old model pushed to RetireQueue, NOT dropped!).
            for iter in 0..6 {
                if iter == 2 {
                    assert!(amp.set_parameter(PARAM_STEREO_MODE, 1.0));
                    assert!(amp.set_parameter(PARAM_INPUT_DB, 6.0));
                    assert!(amp.set_parameter(PARAM_MIX, 0.75));
                }
                if iter == 4 {
                    amp.reset();
                }
                let mut ctx = CustomProcessCtx::new(
                    frames,
                    test_sr,
                    frames,
                    4,
                    input_signals,
                    input_left,
                    input_right,
                    1,
                    output_signals,
                    &mut out_l,
                    &mut out_r,
                    &mut extra,
                )
                .with_input_connected_mask(0b0011);
                amp.process(&mut ctx);
                let _ = amp.meter(0);
                let _ = amp.meter(1);
                let _ = amp.meter(2);
                let _ = amp.meter(3);
            }
        });

        assert_eq!(
            (allocs, deallocs),
            (0, 0),
            "NeuralAmp at {test_sr} Hz allocated/deallocated in RT path: ({allocs}, {deallocs})"
        );
        // Confirm the old model was retired (not dropped on audio thread) and frees cleanly off-audio.
        assert_eq!(amp.retired_count(), 1);
        let (ctrl_a, ctrl_d) = measure_allocs(|| {
            assert_eq!(amp.reclaim_retired(), 1);
        });
        assert_eq!(ctrl_a, 0);
        assert!(
            ctrl_d > 0,
            "control-thread reclaim_retired must deallocate displaced model"
        );
    }

    // --- Test B: NeuralMlp (ControlMap + AudioShaper + preset switch + live ModelSlot swap!) ---
    let mut mlp = NeuralMlp::new(sr);
    let mut bufs = MlpBuffers::new(frames);

    // Stage custom MLP #1, swap it in, then stage custom MLP #2 so the swap displaces a Box!
    let make_mlp_bytes = |scale: f32| {
        let l0 = DenseLayer::new(
            5,
            8,
            &[scale; 40],
            Some(vec![0.0; 8]),
            Activation::Siren(2.0),
        )
        .unwrap();
        let l1 = DenseLayer::new(8, 4, &[0.1; 32], Some(vec![0.0; 4]), Activation::Tanh).unwrap();
        let m = MlpModel::new(vec![l0, l1], false, 64, ModelMetadata::default()).unwrap();
        encode_mfnn(&NeuralEffectModel::Mlp(Box::new(m)))
    };

    let (m1, d1) = encode_opaque(&make_mlp_bytes(0.2));
    assert!(mlp.receive_resource(0, resource::OPAQUE_STATE, &m1, &d1));

    // Process 1 block off-counter to install custom MLP #1 into `mlp.custom`.
    {
        let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        input_signals[0] = SignalKind::Audio;
        for s in input_signals.iter_mut().take(5).skip(1) {
            *s = SignalKind::Control;
        }
        let mut input_left = [&bufs.zeros[..frames]; MAX_CUSTOM_PORTS];
        let mut input_right = [&bufs.zeros[..frames]; MAX_CUSTOM_PORTS];
        input_left[0] = &sine;
        input_right[0] = &sine;
        input_left[1] = &cond;
        let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        output_signals[0] = SignalKind::Audio;
        for s in output_signals.iter_mut().take(5).skip(1) {
            *s = SignalKind::Control;
        }
        let mut ctx = CustomProcessCtx::new(
            frames,
            sr,
            frames,
            5,
            input_signals,
            input_left,
            input_right,
            5,
            output_signals,
            &mut bufs.out_l,
            &mut bufs.out_r,
            &mut bufs.extra_outputs,
        )
        .with_input_connected_mask(0b0011);
        mlp.process(&mut ctx);
    }

    // Stage custom MLP #2 off-audio so the next RT process() swaps #2 in and retires #1!
    let (m2, d2) = encode_opaque(&make_mlp_bytes(0.35));
    assert!(mlp.receive_resource(0, resource::OPAQUE_STATE, &m2, &d2));

    let mut input_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    input_signals[0] = SignalKind::Audio;
    for s in input_signals.iter_mut().take(5).skip(1) {
        *s = SignalKind::Control;
    }
    let mut input_left = [&bufs.zeros[..frames]; MAX_CUSTOM_PORTS];
    let mut input_right = [&bufs.zeros[..frames]; MAX_CUSTOM_PORTS];
    input_left[0] = &sine;
    input_right[0] = &sine;
    input_left[1] = &cond;
    let mut output_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    output_signals[0] = SignalKind::Audio;
    for s in output_signals.iter_mut().take(5).skip(1) {
        *s = SignalKind::Control;
    }

    let (allocs, deallocs) = measure_allocs(|| {
        for iter in 0..6 {
            match iter {
                0 => {
                    // Picks up staged custom MLP #2 via poll_swap_option (retires #1, 0 drops!).
                    assert!(mlp.set_parameter(PARAM_MODE, 0.0));
                }
                1 => {
                    assert!(mlp.set_parameter(PARAM_MODE, 1.0));
                    assert!(mlp.set_parameter(PARAM_DRIVE, 3.0));
                }
                2 => {
                    // Switching built-in presets on audio thread MUST NOT allocate!
                    assert!(mlp.set_parameter(PARAM_PRESET, 1.0));
                }
                3 => {
                    assert!(mlp.set_parameter(PARAM_PRESET, 2.0));
                }
                4 => {
                    mlp.reset();
                }
                _ => {
                    assert!(mlp.set_parameter(PARAM_PRESET, 0.0));
                    assert!(mlp.set_parameter(PARAM_MODE, 0.0));
                }
            }
            let mut ctx = CustomProcessCtx::new(
                frames,
                sr,
                frames,
                5,
                input_signals,
                input_left,
                input_right,
                5,
                output_signals,
                &mut bufs.out_l,
                &mut bufs.out_r,
                &mut bufs.extra_outputs,
            )
            .with_input_connected_mask(0b0011);
            mlp.process(&mut ctx);
            for b in 0..4 {
                let _ = mlp.meter(b);
            }
        }
    });

    assert_eq!(
        (allocs, deallocs),
        (0, 0),
        "NeuralMlp allocated/deallocated in RT path: ({allocs}, {deallocs})"
    );
    assert_eq!(mlp.retired_count(), 1);
    let (ctrl_a, ctrl_d) = measure_allocs(|| {
        assert_eq!(mlp.reclaim_retired(), 1);
    });
    assert_eq!(ctrl_a, 0);
    assert!(
        ctrl_d > 0,
        "control-thread reclaim_retired must deallocate displaced custom MLP"
    );
}

// ============================================================================
// 5. Numerical stress test (NaN / +Inf / -Inf / 1e10 / subnormals)
// ============================================================================

#[test]
fn stress_nan_inf_extreme_inputs_stay_100_percent_finite() {
    let sr = 48_000.0_f32;
    let frames = 256;
    let poison = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1.0e10,
        -1.0e10,
        1.0e-42,
        -1.0e-42,
        0.5,
    ];
    let bad_audio: Vec<f32> = (0..frames).map(|i| poison[i % poison.len()]).collect();
    let bad_ctrl: Vec<f32> = (0..frames)
        .map(|i| poison[(i + 3) % poison.len()])
        .collect();
    let clean = sine_wave(frames, sr, 440.0, 0.4);

    // --- NeuralAmp across all 3 starters, both stereo modes, and 44.1 kHz resampling ---
    let amp_factory = neural_amp_factory();
    for test_sr in [48_000.0_f32, 44_100.0_f32] {
        let mut amp = amp_factory
            .prepare(&CustomNodeConfig::new(), test_sr, frames)
            .unwrap();
        assert!(!amp.set_parameter(PARAM_INPUT_DB, f32::NAN));
        assert!(!amp.set_parameter(PARAM_MIX, f32::INFINITY));

        for starter in [0.0_f32, 1.0, 2.0] {
            assert!(amp.apply_command(CMD_SELECT_STARTER, &[starter]));
            for stereo in [0.0_f32, 1.0] {
                assert!(amp.set_parameter(PARAM_STEREO_MODE, stereo));
                assert!(amp.set_parameter(PARAM_INPUT_DB, 24.0));
                assert!(amp.set_parameter(PARAM_OUTPUT_DB, 24.0));

                let mut out_l = vec![0.0_f32; frames];
                let mut out_r = vec![0.0_f32; frames];
                run_amp(
                    amp.as_mut(),
                    test_sr,
                    &bad_audio,
                    &bad_audio,
                    [Some(&bad_ctrl), Some(&bad_ctrl), Some(&bad_ctrl)],
                    &mut out_l,
                    &mut out_r,
                );
                assert!(
                    out_l.iter().all(|s| s.is_finite()),
                    "amp starter={starter} sr={test_sr} stereo={stereo} emitted non-finite L"
                );
                assert!(
                    out_r.iter().all(|s| s.is_finite()),
                    "amp starter={starter} sr={test_sr} stereo={stereo} emitted non-finite R"
                );
                for b in 0..4 {
                    assert!(amp.meter(b).unwrap().is_finite());
                }

                // Must recover cleanly on normal audio without latched NaNs.
                assert!(amp.set_parameter(PARAM_INPUT_DB, 0.0));
                assert!(amp.set_parameter(PARAM_OUTPUT_DB, 0.0));
                run_amp(
                    amp.as_mut(),
                    test_sr,
                    &clean,
                    &clean,
                    [None, None, None],
                    &mut out_l,
                    &mut out_r,
                );
                assert!(out_l.iter().all(|s| s.is_finite()));
                assert!(rms(&out_l) > 0.01);
            }
        }
    }

    // --- NeuralMlp across both modes and all 3 presets ---
    let mlp_factory = neural_mlp_factory();
    let mut mlp = mlp_factory
        .prepare(&CustomNodeConfig::new(), sr, frames)
        .unwrap();
    let mut bufs = MlpBuffers::new(frames);
    assert!(!mlp.set_parameter(PARAM_DRIVE, f32::NAN));
    assert!(!mlp.set_parameter(PARAM_SLEW_MS, f32::NEG_INFINITY));

    for mode in [0.0_f32, 1.0] {
        assert!(mlp.set_parameter(PARAM_MODE, mode));
        assert!(mlp.set_parameter(PARAM_DRIVE, 12.0));
        for preset in [0.0_f32, 1.0, 2.0] {
            assert!(mlp.set_parameter(PARAM_PRESET, preset));
            bufs.run(
                mlp.as_mut(),
                sr,
                &bad_audio,
                &bad_audio,
                [
                    Some(&bad_ctrl),
                    Some(&bad_ctrl),
                    Some(&bad_ctrl),
                    Some(&bad_ctrl),
                ],
            );
            assert!(
                bufs.out_l.iter().all(|s| s.is_finite()),
                "mlp mode={mode} preset={preset} emitted non-finite audio L"
            );
            assert!(
                bufs.out_r.iter().all(|s| s.is_finite()),
                "mlp mode={mode} preset={preset} emitted non-finite audio R"
            );
            for k in 0..4 {
                assert!(
                    bufs.y(k, frames).iter().all(|s| s.is_finite()),
                    "mlp mode={mode} preset={preset} emitted non-finite y{k}"
                );
                assert!(mlp.meter(k).unwrap().is_finite());
            }
        }
    }
}

// ============================================================================
// 6. Registry, ModuleHost ABI, and live-edit state handoff
// ============================================================================

#[test]
fn registry_and_module_host_lifecycle_work_end_to_end() {
    let mut registry = NodeRegistry::new();
    register_all(&mut registry).expect("register_all succeeds");
    assert!(registry.contains("manifold/neural-amp"));
    assert!(registry.contains("manifold/neural-mlp"));
    // Idempotent re-registration succeeds.
    register_all(&mut registry).expect("idempotent register_all");

    let mut host = ModuleHost::new();
    host.ensure_init(|r| register_all(r).unwrap());
    let manifest = host.manifest_json();
    assert!(manifest.contains("manifold/neural-amp"));
    assert!(manifest.contains("manifold/neural-mlp"));

    let amp_h = host.create("manifold/neural-amp", r#"{"mix": 0.8}"#, 48_000.0, 128);
    assert_ne!(amp_h, 0);
    assert!((host.parameter_target(amp_h, PARAM_MIX) - 0.8).abs() < 1e-6);

    let mlp_h = host.create(
        "manifold/neural-mlp",
        r#"{"mode": 1, "preset": 1}"#,
        48_000.0,
        128,
    );
    assert_ne!(mlp_h, 0);
    assert_eq!(host.parameter_target(mlp_h, PARAM_MODE), 1.0);
    assert_eq!(host.parameter_target(mlp_h, PARAM_PRESET), 1.0);

    // Feed audio into ModuleHost ABI and process both handles.
    let sine = sine_wave(128, 48_000.0, 440.0, 0.5);
    unsafe {
        std::slice::from_raw_parts_mut(host.input_ptr(amp_h, 0, 0), 128).copy_from_slice(&sine);
        std::slice::from_raw_parts_mut(host.input_ptr(amp_h, 0, 1), 128).copy_from_slice(&sine);
        std::slice::from_raw_parts_mut(host.input_ptr(mlp_h, 0, 0), 128).copy_from_slice(&sine);
        std::slice::from_raw_parts_mut(host.input_ptr(mlp_h, 0, 1), 128).copy_from_slice(&sine);
    }
    assert_eq!(host.process(amp_h, 128), 1);
    assert_eq!(host.process(mlp_h, 128), 1);

    let amp_out = unsafe { std::slice::from_raw_parts(host.output_ptr(amp_h, 0, 0), 128) };
    let mlp_out = unsafe { std::slice::from_raw_parts(host.output_ptr(mlp_h, 0, 0), 128) };
    assert!(amp_out.iter().all(|s| s.is_finite()) && rms(amp_out) > 0.05);
    assert!(mlp_out.iter().all(|s| s.is_finite()) && rms(mlp_out) > 0.05);

    // Live-edit state transfer across sibling amp instances succeeds cleanly.
    let amp_h2 = host.create("manifold/neural-amp", "{}", 48_000.0, 128);
    assert_eq!(host.transfer_state(amp_h2, amp_h, 0), 1);
    assert_eq!(host.transfer_state(amp_h2, mlp_h, 0), 0);
}
