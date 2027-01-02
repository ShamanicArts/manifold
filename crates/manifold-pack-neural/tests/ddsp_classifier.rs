//! Integration, DSP accuracy, cross-language MFNN compatibility, and strict
//! zero-allocation real-time tests for `manifold/ddsp-voice` and
//! `manifold/neural-classifier`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f32::consts::TAU;

use manifold_neural_rt::decode_mfnn;
use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, EventKind, MAX_CUSTOM_PORTS,
    PARTIALS_BLOCK_FLOATS, SignalKind, resource,
};
use manifold_pack_neural::classifier::{
    CMD_CALIBRATE_CLASS, CMD_CALIBRATE_NOISE_FLOOR, CMD_RESET_PROTOTYPES, MicroTcnModel,
    PARAM_CALIBRATION_MODE, PARAM_NOISE_FLOOR_DB, TCN_EXACT_PARAM_COUNT, neural_classifier_factory,
};
use manifold_pack_neural::ddsp::{
    DdspModel, PARAM_INPUT_MODE, PARAM_NOISE_GAIN, PARAM_PRESET, ddsp_voice_factory,
};
use manifold_pack_neural::fft_mini::{Biquad, MpmPitchTracker, RealFft};

// ============================================================================
// Counting Global Allocator (TLS-isolated for zero-alloc RT verification)
// ============================================================================

struct CountingAllocator;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
    static DEALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: Delegates directly to `std::alloc::System` while incrementing const-initialized
// TLS counters (zero heap allocation in TLS access; isolated per test thread).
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
// Pre-allocated Test Harnesses (zero heap allocs inside `run_block`)
// ============================================================================

struct DdspHarness {
    sample_rate: f32,
    max_frames: usize,
    out0_partials: Vec<f32>,
    out0_dummy_r: Vec<f32>,
    extra_outputs: Vec<Vec<f32>>,
    zero_buf: Vec<f32>,
}

impl DdspHarness {
    fn new(sample_rate: f32, max_frames: usize) -> Self {
        Self {
            sample_rate,
            max_frames,
            out0_partials: vec![0.0; PARTIALS_BLOCK_FLOATS.max(max_frames)],
            out0_dummy_r: vec![0.0; max_frames],
            extra_outputs: vec![
                vec![0.0; max_frames * 2], // port 1: stereo audio `noise`
                vec![0.0; max_frames],     // port 2: control `f0Out`
                vec![0.0; max_frames],     // port 3: control `loudnessOut`
            ],
            zero_buf: vec![0.0; max_frames],
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_block(
        &mut self,
        node: &mut dyn CustomNode,
        frames: usize,
        audio_l: Option<&[f32]>,
        audio_r: Option<&[f32]>,
        pitch_ctrl: Option<&[f32]>,
        loudness_ctrl: Option<&[f32]>,
    ) {
        let mut in_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        in_signals[0] = SignalKind::Audio;
        in_signals[1] = SignalKind::Control;
        in_signals[2] = SignalKind::Control;
        in_signals[3] = SignalKind::Midi;

        let mut out_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        out_signals[0] = SignalKind::Partials;
        out_signals[1] = SignalKind::Audio;
        out_signals[2] = SignalKind::Control;
        out_signals[3] = SignalKind::Control;

        let z = &self.zero_buf[..frames];
        let mut in_l: [&[f32]; MAX_CUSTOM_PORTS] = [z; MAX_CUSTOM_PORTS];
        let mut in_r: [&[f32]; MAX_CUSTOM_PORTS] = [z; MAX_CUSTOM_PORTS];
        let mut mask = 0u32;

        if let Some(al) = audio_l {
            in_l[0] = &al[..frames];
            in_r[0] = audio_r.map(|r| &r[..frames]).unwrap_or(&al[..frames]);
            mask |= 1 << 0;
        }
        if let Some(p) = pitch_ctrl {
            in_l[1] = &p[..frames];
            mask |= 1 << 1;
        }
        if let Some(ld) = loudness_ctrl {
            in_l[2] = &ld[..frames];
            mask |= 1 << 2;
        }
        mask |= 1 << 3; // MIDI port

        let mut ctx = CustomProcessCtx::new(
            frames,
            self.sample_rate,
            self.max_frames,
            4,
            in_signals,
            in_l,
            in_r,
            4,
            out_signals,
            &mut self.out0_partials,
            &mut self.out0_dummy_r,
            &mut self.extra_outputs,
        )
        .with_input_connected_mask(mask);

        node.process(&mut ctx);
    }

    fn partials(&self) -> &[f32] {
        &self.out0_partials[..PARTIALS_BLOCK_FLOATS]
    }

    fn noise_l(&self, frames: usize) -> &[f32] {
        &self.extra_outputs[0][..frames]
    }

    fn noise_r(&self, frames: usize) -> &[f32] {
        &self.extra_outputs[0][self.max_frames..self.max_frames + frames]
    }

    fn f0_out(&self, frames: usize) -> &[f32] {
        &self.extra_outputs[1][..frames]
    }

    fn loudness_out(&self, frames: usize) -> &[f32] {
        &self.extra_outputs[2][..frames]
    }
}

struct ClassifierHarness {
    sample_rate: f32,
    max_frames: usize,
    out0_l: Vec<f32>,
    out0_r: Vec<f32>,
    extra_outputs: Vec<Vec<f32>>,
    zero_buf: Vec<f32>,
}

impl ClassifierHarness {
    fn new(sample_rate: f32, max_frames: usize) -> Self {
        Self {
            sample_rate,
            max_frames,
            out0_l: vec![0.0; max_frames],
            out0_r: vec![0.0; max_frames],
            extra_outputs: vec![
                vec![0.0; max_frames], // port 1: morphX
                vec![0.0; max_frames], // port 2: morphY
                vec![0.0; max_frames], // port 3: onsetGate
                vec![0.0; max_frames], // port 4: classId
                vec![0.0; max_frames], // port 5: confidence
            ],
            zero_buf: vec![0.0; max_frames],
        }
    }

    fn run_block(&mut self, node: &mut dyn CustomNode, frames: usize, mono_in: &[f32]) {
        let mut in_signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
        in_signals[0] = SignalKind::Audio;

        let mut out_signals = [SignalKind::Control; MAX_CUSTOM_PORTS];
        out_signals[0] = SignalKind::Midi;
        out_signals[1] = SignalKind::Control;
        out_signals[2] = SignalKind::Control;
        out_signals[3] = SignalKind::Control;
        out_signals[4] = SignalKind::Control;
        out_signals[5] = SignalKind::Control;

        let z = &self.zero_buf[..frames];
        let mut in_l: [&[f32]; MAX_CUSTOM_PORTS] = [z; MAX_CUSTOM_PORTS];
        let mut in_r: [&[f32]; MAX_CUSTOM_PORTS] = [z; MAX_CUSTOM_PORTS];
        in_l[0] = &mono_in[..frames];
        in_r[0] = &mono_in[..frames];

        let mut ctx = CustomProcessCtx::new(
            frames,
            self.sample_rate,
            self.max_frames,
            1,
            in_signals,
            in_l,
            in_r,
            6,
            out_signals,
            &mut self.out0_l,
            &mut self.out0_r,
            &mut self.extra_outputs,
        )
        .with_input_connected_mask(1);

        node.process(&mut ctx);
    }

    fn morph_x(&self, frames: usize) -> &[f32] {
        &self.extra_outputs[0][..frames]
    }

    fn morph_y(&self, frames: usize) -> &[f32] {
        &self.extra_outputs[1][..frames]
    }

    fn onset_gate(&self, frames: usize) -> &[f32] {
        &self.extra_outputs[2][..frames]
    }

    fn class_id(&self, frames: usize) -> &[f32] {
        &self.extra_outputs[3][..frames]
    }

    fn confidence(&self, frames: usize) -> &[f32] {
        &self.extra_outputs[4][..frames]
    }
}

// ============================================================================
// Deterministic Synthetic Test Signal Generators
// ============================================================================

struct TestPrng(u64);
impl TestPrng {
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        let bits = x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        (bits as f32) * (1.0 / 8_388_608.0) - 1.0
    }
}

fn synth_kick(sr: f32, len: usize, amp: f32) -> Vec<f32> {
    (0..len)
        .map(|n| {
            let t = n as f32 / sr;
            let env = (-t / 0.085).exp();
            // 80 Hz body with subtle classic kick pitch sweep starting near 95 Hz -> 80 Hz.
            let phase = TAU * (80.0 * t + 15.0 * 0.015 * (1.0 - (-t / 0.015).exp()));
            amp * env * phase.sin()
        })
        .collect()
}

fn synth_snare(sr: f32, len: usize, amp: f32, seed: u64) -> Vec<f32> {
    let mut rng = TestPrng(seed);
    let mut bp = Biquad::bandpass_hz(sr, 1_100.0, 4_500.0);
    (0..len)
        .map(|n| {
            let t = n as f32 / sr;
            let body = 0.45 * (-t / 0.045).exp() * (TAU * 205.0 * t).sin();
            let noise = bp.process_sample(rng.next()) * 1.45 * (-t / 0.095).exp();
            amp * (body + noise)
        })
        .collect()
}

fn synth_hihat(sr: f32, len: usize, amp: f32, seed: u64) -> Vec<f32> {
    let mut rng = TestPrng(seed);
    let mut bp = Biquad::bandpass_hz(sr, 6_500.0, 12_500.0);
    (0..len)
        .map(|n| {
            let t = n as f32 / sr;
            let env = (-t / 0.032).exp();
            let metallic = 0.4 * (TAU * 8_000.0 * t).sin() + 1.5 * bp.process_sample(rng.next());
            amp * env * metallic
        })
        .collect()
}

fn synth_tone_burst(sr: f32, len: usize, freq: f32, amp: f32, decay_s: f32) -> Vec<f32> {
    (0..len)
        .map(|n| {
            let t = n as f32 / sr;
            amp * (-t / decay_s).exp() * (TAU * freq * t).sin()
        })
        .collect()
}

// ============================================================================
// 1. manifold/ddsp-voice Tests
// ============================================================================

#[test]
fn ddsp_midi_and_control_partials_nyquist_and_ola_noise_click_free() {
    let sr = 48_000.0_f32;
    let factory = ddsp_voice_factory();
    assert!(factory.spec().valid());
    let mut node = factory.prepare(&CustomNodeConfig::new(), sr, 256).unwrap();
    let mut h = DdspHarness::new(sr, 256);

    // --- Control pitch mode at 1,500 Hz (harmonics 16..32 exceed 0.495 * 48k = 23,760 Hz!) ---
    let pitch_buf = vec![1_500.0_f32; 128];
    let ld_buf = vec![0.85_f32; 128];
    let mut prev_rev = 0.0_f32;

    for block in 0..8 {
        h.run_block(
            node.as_mut(),
            128,
            None,
            None,
            Some(&pitch_buf),
            Some(&ld_buf),
        );
        let p = h.partials();
        let rev = p[0];
        let count = p[1] as usize;
        let fund = p[2];

        assert!(rev >= 1.0 && rev <= 0x00FF_FFFF as f32);
        assert!(rev > prev_rev, "revision must increment every block");
        prev_rev = rev;
        assert!(count <= 32 && count == 32);
        assert!((fund - 1_500.0).abs() < 1.0);

        let nyq_cut = 0.495 * sr;
        let mut active_nonzero = 0usize;
        for k in 0..count {
            let base = 3 + k * 4;
            let fk = p[base];
            let ak = p[base + 1];
            let pk = p[base + 2];
            let dk = p[base + 3];
            assert!(fk.is_finite() && ak.is_finite() && pk == 0.0 && dk == 0.0);
            assert!(ak >= 0.0);

            let raw_harmonic = 1_500.0 * (k + 1) as f32;
            if raw_harmonic >= nyq_cut {
                assert_eq!(
                    ak,
                    0.0,
                    "block {block} harmonic {} ({raw_harmonic} Hz >= {nyq_cut} Hz) must have strictly 0 amp",
                    k + 1
                );
            } else if raw_harmonic <= 0.45 * sr {
                assert!(
                    (fk - raw_harmonic).abs() < 1.0e-2,
                    "stable slot {k} must map to harmonic {}",
                    k + 1
                );
                if ak > 0.0 {
                    active_nonzero += 1;
                }
            }
        }
        assert!(
            active_nonzero >= 10,
            "expected finite non-zero harmonics below Nyquist, got {active_nonzero}"
        );
    }

    // --- MIDI mode + OLA stereo noise click-freedom across unaligned (97-sample) block boundaries ---
    node.reset();
    assert!(node.set_parameter(PARAM_NOISE_GAIN, 0.8));
    assert!(node.set_parameter(PARAM_PRESET, 1.0)); // BreathyFlute (prominent noise)
    node.send_event(EventKind::NoteOn {
        channel: 0,
        note: 69, // A4 = 440 Hz
        velocity: 115,
    });

    let mut all_l = Vec::new();
    let mut all_r = Vec::new();
    let block_len = 97usize; // Deliberately non-power-of-two vs internal 128 OLA chunk!
    let mut boundaries = Vec::new();

    for _ in 0..40 {
        h.run_block(node.as_mut(), block_len, None, None, None, None);
        if !all_l.is_empty() {
            boundaries.push(all_l.len());
        }
        all_l.extend_from_slice(h.noise_l(block_len));
        all_r.extend_from_slice(h.noise_r(block_len));
    }

    // Verify MIDI pitch & loudness.
    assert!(
        (h.f0_out(block_len)[block_len - 1] - 440.0).abs() < 0.5,
        "MIDI A4 should track 440 Hz"
    );
    assert!(h.loudness_out(block_len)[block_len - 1] > 0.5);

    // Verify stereo non-zero decorrelated noise.
    let rms_l = (all_l.iter().map(|s| s * s).sum::<f32>() / all_l.len() as f32).sqrt();
    let rms_r = (all_r.iter().map(|s| s * s).sum::<f32>() / all_r.len() as f32).sqrt();
    let diff_rms = (all_l
        .iter()
        .zip(&all_r)
        .map(|(l, r)| (l - r) * (l - r))
        .sum::<f32>()
        / all_l.len() as f32)
        .sqrt();
    assert!(
        rms_l > 0.005 && rms_r > 0.005,
        "expected non-zero OLA noise (rms_l={rms_l}, rms_r={rms_r})"
    );
    assert!(
        diff_rms > 0.003,
        "expected decorrelated stereo OLA noise (diff_rms={diff_rms})"
    );
    assert!(all_l.iter().all(|s| s.is_finite()) && all_r.iter().all(|s| s.is_finite()));

    // Verify zero block-boundary click spikes: mean/max step at block boundaries must NOT
    // spike above interior steps (discarding first 500 samples of initial MIDI ramp).
    let mut interior_steps = Vec::new();
    let mut boundary_steps = Vec::new();
    for i in 500..all_l.len() {
        let step = (all_l[i] - all_l[i - 1]).abs();
        if boundaries.contains(&i) {
            boundary_steps.push(step);
        } else {
            interior_steps.push(step);
        }
    }
    let interior_max = interior_steps.iter().copied().fold(0.0_f32, f32::max);
    let boundary_max = boundary_steps.iter().copied().fold(0.0_f32, f32::max);
    let interior_mean = interior_steps.iter().sum::<f32>() / interior_steps.len() as f32;
    let boundary_mean = boundary_steps.iter().sum::<f32>() / boundary_steps.len() as f32;
    assert!(
        boundary_max <= interior_max * 1.35 + 1.0e-4 && boundary_mean <= interior_mean * 1.35,
        "block boundary click spike detected: b_max={boundary_max} vs i_max={interior_max}, b_mean={boundary_mean} vs i_mean={interior_mean}"
    );

    // Verify all 3 MIT starter presets produce genuinely distinct harmonic spectra.
    let mut preset_h2_ratios = [0.0_f32; 3];
    for (p_idx, ratio_slot) in preset_h2_ratios.iter_mut().enumerate() {
        node.reset();
        assert!(node.set_parameter(PARAM_PRESET, p_idx as f32));
        let pitch_220 = vec![220.0_f32; 128];
        let ld_hi = vec![0.9_f32; 128];
        for _ in 0..6 {
            h.run_block(
                node.as_mut(),
                128,
                None,
                None,
                Some(&pitch_220),
                Some(&ld_hi),
            );
        }
        let p = h.partials();
        // Sum harmonics 4..12 divided by fundamental (spectral brightness fingerprint).
        let f1 = p[3 + 1].max(1.0e-6);
        let upper: f32 = (3..12).map(|k| p[3 + k * 4 + 1]).sum();
        *ratio_slot = upper / f1;
    }
    assert!(
        (preset_h2_ratios[0] - preset_h2_ratios[1]).abs() > 0.1
            && (preset_h2_ratios[2] - preset_h2_ratios[1]).abs() > 0.1,
        "expected 3 distinct DDSP starter presets, got upper/f1 ratios {preset_h2_ratios:?}"
    );
}

#[test]
fn ddsp_audio_track_mpm_tracks_220hz_and_loudness() {
    let sr = 48_000.0_f32;
    let factory = ddsp_voice_factory();
    let mut node = factory.prepare(&CustomNodeConfig::new(), sr, 256).unwrap();
    assert!(node.set_parameter(PARAM_INPUT_MODE, 1.0)); // AudioTrack
    let mut h = DdspHarness::new(sr, 256);

    // 1. Track 220 Hz sine at amplitude 0.5 for ~100 ms.
    let mut phase = 0.0_f32;
    let mut buf = vec![0.0_f32; 128];
    for _ in 0..40 {
        for s in &mut buf {
            *s = 0.5 * phase.sin();
            phase = (phase + TAU * 220.0 / sr) % TAU;
        }
        h.run_block(node.as_mut(), 128, Some(&buf), Some(&buf), None, None);
    }
    let f0_220 = h.f0_out(128)[127];
    let ld_high = h.loudness_out(128)[127];
    assert!(
        (f0_220 - 220.0).abs() <= 3.0,
        "MPM AudioTrack expected 220 Hz ±3 Hz, got {f0_220} Hz"
    );
    assert!(ld_high > 0.65, "expected high loudness, got {ld_high}");

    // 2. Retrack to 330 Hz at lower amplitude (0.08) -> proves live pitch & loudness tracking.
    for _ in 0..40 {
        for s in &mut buf {
            *s = 0.08 * phase.sin();
            phase = (phase + TAU * 330.0 / sr) % TAU;
        }
        h.run_block(node.as_mut(), 128, Some(&buf), Some(&buf), None, None);
    }
    let f0_330 = h.f0_out(128)[127];
    let ld_low = h.loudness_out(128)[127];
    assert!(
        (f0_330 - 330.0).abs() <= 3.0,
        "MPM AudioTrack expected 330 Hz ±3 Hz, got {f0_330} Hz"
    );
    assert!(
        ld_low < ld_high - 0.15 && ld_low > 0.2,
        "expected loudness to drop monotonically: high={ld_high}, low={ld_low}"
    );
}

#[test]
fn ddsp_mfnn_receive_and_export_resource_round_trip() {
    let sr = 48_000.0_f32;
    let factory = ddsp_voice_factory();
    let mut node = factory.prepare(&CustomNodeConfig::new(), sr, 128).unwrap();

    // Serialize preset 2 (BrassHorn) as a custom MFNN-DDSP binary and upload via OPAQUE_STATE.
    let model = DdspModel::builtin_preset(2);
    let raw_bytes = model.to_mfnn_bytes();
    let meta = resource::encode_opaque_meta(raw_bytes.len());
    let mut packed = vec![0.0_f32; resource::opaque_state_float_len(raw_bytes.len())];
    resource::encode_opaque_bytes_at(&raw_bytes, 0, &mut packed);

    assert!(node.receive_resource(0, resource::OPAQUE_STATE, &meta, &packed));
    // Reject corrupt payload cleanly.
    assert!(!node.receive_resource(0, resource::OPAQUE_STATE, &[4.0, 0.0], &[1.0, 2.0]));

    // Run a block so ModelSlot polls the staged model into active use.
    let mut h = DdspHarness::new(sr, 128);
    let pitch = vec![220.0_f32; 128];
    let ld = vec![0.8_f32; 128];
    h.run_block(node.as_mut(), 128, None, None, Some(&pitch), Some(&ld));
    assert!(h.partials()[3 + 1] > 0.0);

    // Probe and export resource back out, verify exact byte round-trip.
    let (meta_len, data_len) = node
        .export_resource(0, resource::OPAQUE_STATE, 0, &mut [], &mut [])
        .expect("probe must succeed");
    assert_eq!(meta_len, 2);
    assert_eq!(data_len, packed.len());

    let mut out_meta = vec![0.0_f32; meta_len];
    let mut out_data = vec![0.0_f32; data_len];
    let (mw, dw) = node
        .export_resource(0, resource::OPAQUE_STATE, 0, &mut out_meta, &mut out_data)
        .expect("export must succeed");
    assert_eq!((mw, dw), (meta_len, data_len));

    let mut exported_bytes = Vec::new();
    assert!(resource::decode_opaque_bytes(
        &out_meta,
        &out_data,
        &mut exported_bytes
    ));
    assert_eq!(exported_bytes, raw_bytes);
    let decoded = DdspModel::from_mfnn_bytes(&exported_bytes).expect("round-trip decode");
    assert_eq!(decoded.n_harmonics, 32);
    assert_eq!(decoded.n_noise_bands, 65);
}

// ============================================================================
// 2. manifold/neural-classifier Tests
// ============================================================================

#[test]
fn classifier_tcn_exact_param_count_and_drum_latency_and_rumble_rejection() {
    let model = MicroTcnModel::builtin_starter();
    assert_eq!(model.param_count(), TCN_EXACT_PARAM_COUNT);
    assert_eq!(MicroTcnModel::ring_buffer_bytes(), 3_264);

    // Verify MFNN-TCN resource round-trip.
    let tcn_bytes = model.to_mfnn_bytes();
    let decoded = MicroTcnModel::from_mfnn_bytes(&tcn_bytes).expect("TCN decode");
    assert_eq!(decoded.param_count(), TCN_EXACT_PARAM_COUNT);

    let sr = 48_000.0_f32;
    let factory = neural_classifier_factory();
    assert!(factory.spec().valid());
    let mut node = factory.prepare(&CustomNodeConfig::new(), sr, 256).unwrap();
    let mut h = ClassifierHarness::new(sr, 256);

    // Helper: run a synthetic hit preceded by 60 ms silence and followed by full decaying tail,
    // returning all `(sample_offset_from_hit, note, velocity, class_id, confidence)` triggers.
    let mut run_hit = |hit_audio: &[f32]| -> Vec<(usize, u8, u8, f32, f32)> {
        node.reset();
        let lead_silence = 2_880usize; // 60 ms
        let mut stream = vec![0.0_f32; lead_silence];
        stream.extend_from_slice(hit_audio);
        stream.resize(stream.len() + 4_800, 0.0); // 100 ms trailing silence

        let mut events = Vec::new();
        let mut midi_buf = [(0usize, 0usize, EventKind::AllNotesOff); 32];
        let mut pos = 0usize;
        while pos + 128 <= stream.len() {
            h.run_block(node.as_mut(), 128, &stream[pos..pos + 128]);
            let count = node.drain_midi_output_timed(&mut midi_buf);
            for &(_, off, ev) in &midi_buf[..count] {
                if let EventKind::NoteOn { note, velocity, .. } = ev {
                    let abs_sample = pos + off;
                    let rel = abs_sample.saturating_sub(lead_silence);
                    let cls = h.class_id(128)[off];
                    let conf = h.confidence(128)[off];
                    assert_eq!(
                        h.onset_gate(128)[off],
                        1.0,
                        "onsetGate must pulse 1.0 at exact MIDI commit sample"
                    );
                    events.push((rel, note, velocity, cls, conf));
                }
            }
            pos += 128;
        }
        events
    };

    // 1. Kick (80 Hz burst + 150 ms decaying tail): < 10 ms (<= 480 samples), 0 double-triggers!
    let kick = synth_kick(sr, 7_200, 0.85);
    let kick_ev = run_hit(&kick);
    assert_eq!(
        kick_ev.len(),
        1,
        "kick must trigger exactly once (no double-triggers on tail), got {kick_ev:?}"
    );
    assert_eq!(kick_ev[0].1, 36, "kick MIDI note must be 36");
    assert_eq!(kick_ev[0].3 as usize, 1, "kick classId must be 1");
    assert!(
        kick_ev[0].0 <= 480,
        "kick latency {} samples exceeded 480 (< 10 ms @ 48 kHz)",
        kick_ev[0].0
    );
    assert!(kick_ev[0].4 >= 0.60);

    // 2. Snare (bandpass noise + body + 180 ms decaying tail): < 10 ms, 0 double-triggers!
    let snare = synth_snare(sr, 8_640, 0.85, 0x1111_2222);
    let snare_ev = run_hit(&snare);
    assert_eq!(
        snare_ev.len(),
        1,
        "snare must trigger exactly once, got {snare_ev:?}"
    );
    assert_eq!(snare_ev[0].1, 38, "snare MIDI note must be 38");
    assert_eq!(snare_ev[0].3 as usize, 2, "snare classId must be 2");
    assert!(
        snare_ev[0].0 <= 480,
        "snare latency {} samples exceeded 480",
        snare_ev[0].0
    );
    assert!(snare_ev[0].4 >= 0.60);

    // 3. Hi-Hat (8 kHz burst + decaying tail): < 10 ms, 0 double-triggers!
    let hihat = synth_hihat(sr, 4_800, 0.85, 0x3333_4444);
    let hat_ev = run_hit(&hihat);
    assert_eq!(
        hat_ev.len(),
        1,
        "hi-hat must trigger exactly once, got {hat_ev:?}"
    );
    assert_eq!(hat_ev[0].1, 42, "closed hi-hat MIDI note must be 42");
    assert_eq!(hat_ev[0].3 as usize, 3, "closed hi-hat classId must be 3");
    assert!(
        hat_ev[0].0 <= 480,
        "hi-hat latency {} samples exceeded 480",
        hat_ev[0].0
    );
    assert!(hat_ev[0].4 >= 0.60);

    // 4. Sub-60 Hz breath rumble (both 40 Hz smooth & 50 Hz abrupt burst): ZERO triggers!
    let rumble_40: Vec<f32> = (0..9_600)
        .map(|n| {
            let t = n as f32 / sr;
            let ramp = (t / 0.015).min(1.0);
            0.35 * ramp * (TAU * 40.0 * t).sin()
        })
        .collect();
    assert!(
        run_hit(&rumble_40).is_empty(),
        "40 Hz breath rumble must produce zero triggers"
    );

    let rumble_50 = synth_tone_burst(sr, 7_200, 50.0, 0.30, 0.12);
    assert!(
        run_hit(&rumble_50).is_empty(),
        "50 Hz sub-60 Hz burst must produce zero triggers"
    );

    // 5. Below-floor broadband noise (-62 dB < default -50 dB noiseFloorDb): ZERO triggers!
    let mut rng = TestPrng(0x5555_6666);
    let quiet_noise: Vec<f32> = (0..9_600).map(|_| 0.0008 * rng.next()).collect();
    assert!(
        run_hit(&quiet_noise).is_empty(),
        "below-floor noise must produce zero triggers"
    );
}

#[test]
fn classifier_four_shot_prototype_calibration_and_morph_xy_silence_freeze() {
    let sr = 48_000.0_f32;
    let factory = neural_classifier_factory();
    let mut node = factory.prepare(&CustomNodeConfig::new(), sr, 256).unwrap();
    let mut h = ClassifierHarness::new(sr, 256);

    let feed_audio =
        |node: &mut dyn CustomNode, h: &mut ClassifierHarness, audio: &[f32]| -> Vec<u8> {
            let mut notes = Vec::new();
            let mut midi_buf = [(0usize, EventKind::AllNotesOff); 32];
            let mut pos = 0usize;
            while pos + 128 <= audio.len() {
                h.run_block(node, 128, &audio[pos..pos + 128]);
                let c = node.drain_midi_output(&mut midi_buf);
                for &(_, ev) in &midi_buf[..c] {
                    if let EventKind::NoteOn { note, .. } = ev {
                        notes.push(note);
                    }
                }
                pos += 128;
            }
            notes
        };

    // --- 4-Shot Live Prototype Calibration (opcode = 1) ---
    // Two distinct custom sounds:
    //   Custom A (class 1): 420 Hz woodblock tone burst
    //   Custom B (class 2): 2,600 Hz metallic ping burst
    let silence_gap = vec![0.0_f32; 4_800]; // 100 ms gap (> 45 ms refractory)
    let custom_a = synth_tone_burst(sr, 3_200, 420.0, 0.75, 0.045);
    let custom_b = synth_tone_burst(sr, 3_200, 2_600.0, 0.75, 0.045);

    for _ in 0..4 {
        assert!(node.apply_command(CMD_CALIBRATE_CLASS, &[1.0]));
        feed_audio(node.as_mut(), &mut h, &custom_a);
        feed_audio(node.as_mut(), &mut h, &silence_gap);
    }
    for _ in 0..4 {
        assert!(node.apply_command(CMD_CALIBRATE_CLASS, &[2.0]));
        feed_audio(node.as_mut(), &mut h, &custom_b);
        feed_audio(node.as_mut(), &mut h, &silence_gap);
    }
    assert_eq!(
        node.meter(5),
        Some(8.0),
        "meter(5) calibratedCount must reflect 8 captured shots"
    );

    // Switch to PrototypeHead (`calibrationMode = 1`) and verify separation!
    assert!(node.set_parameter(PARAM_CALIBRATION_MODE, 1.0));
    let notes_a = feed_audio(node.as_mut(), &mut h, &custom_a);
    feed_audio(node.as_mut(), &mut h, &silence_gap);
    let notes_b = feed_audio(node.as_mut(), &mut h, &custom_b);
    feed_audio(node.as_mut(), &mut h, &silence_gap);

    assert_eq!(
        notes_a,
        vec![36],
        "Custom A must classify as class 1 (note 36)"
    );
    assert_eq!(
        notes_b,
        vec![38],
        "Custom B must classify as class 2 (note 38)"
    );

    // Ambient noise floor calibration command (`opcode = 3`) & reset (`opcode = 2`).
    assert!(node.apply_command(CMD_CALIBRATE_NOISE_FLOOR, &[6.0]));
    let floor = node.parameter_target(PARAM_NOISE_FLOOR_DB).unwrap();
    assert!((-80.0..=-15.0).contains(&floor));

    assert!(node.apply_command(CMD_RESET_PROTOTYPES, &[]));
    assert_eq!(node.meter(5), Some(0.0));
    assert_eq!(node.parameter_target(PARAM_CALIBRATION_MODE), Some(0.0));

    // --- Continuous (morphX, morphY) 1€ Filter tracking + silence-hold VAD freeze ---
    node.reset();
    assert!(node.set_parameter(PARAM_NOISE_FLOOR_DB, -50.0));

    // Dark steady tone (180 Hz sine) for 400 ms.
    let dark: Vec<f32> = (0..19_200)
        .map(|n| 0.5 * (TAU * 180.0 * (n as f32) / sr).sin())
        .collect();
    feed_audio(node.as_mut(), &mut h, &dark);
    let dark_x = node.meter(2).unwrap();
    let dark_y = node.meter(3).unwrap();
    assert!(
        dark_x < -0.25,
        "dark 180 Hz tone should produce negative morphX, got {dark_x}"
    );

    // Bright steady tone (6,000 Hz sine) for 400 ms.
    let bright: Vec<f32> = (0..19_200)
        .map(|n| 0.5 * (TAU * 6_000.0 * (n as f32) / sr).sin())
        .collect();
    let mut prev_x = dark_x;
    let mut max_block_jump = 0.0_f32;
    let mut pos = 0;
    while pos + 128 <= bright.len() {
        h.run_block(node.as_mut(), 128, &bright[pos..pos + 128]);
        let cur_x = h.morph_x(128)[127];
        max_block_jump = max_block_jump.max((cur_x - prev_x).abs());
        prev_x = cur_x;
        pos += 128;
    }
    let bright_x = node.meter(2).unwrap();
    assert!(
        bright_x > 0.25 && bright_x > dark_x + 0.6,
        "bright 6 kHz tone must push morphX strongly positive (dark={dark_x}, bright={bright_x})"
    );
    assert!(
        max_block_jump < 0.45,
        "1€ Filter must smooth morphX transition without step jump (max_jump={max_block_jump})"
    );

    // Noisy signal increases morphY relative to pure sine.
    let mut rng = TestPrng(0x7777_8888);
    let noisy: Vec<f32> = (0..19_200).map(|_| 0.4 * rng.next()).collect();
    feed_audio(node.as_mut(), &mut h, &noisy);
    let noisy_y = node.meter(3).unwrap();
    let noisy_y_ctrl = h.morph_y(128)[127];
    assert!(
        (noisy_y - noisy_y_ctrl).abs() < 1.0e-5,
        "morphY control port must match meter(3)"
    );
    assert!(
        noisy_y > dark_y + 0.3,
        "broadband noise should increase morphY over pure sine (dark_y={dark_y}, noisy_y={noisy_y})"
    );

    // Silence-hold VAD freezing: 500 ms of zeros must hold exact last (morphX, morphY)!
    let held_x = node.meter(2).unwrap();
    let held_y = node.meter(3).unwrap();
    let long_silence = vec![0.0_f32; 24_000];
    feed_audio(node.as_mut(), &mut h, &long_silence);
    let after_x = node.meter(2).unwrap();
    let after_y = node.meter(3).unwrap();
    assert!(
        (after_x - held_x).abs() < 1.0e-5 && (after_y - held_y).abs() < 1.0e-5,
        "morphX/morphY must freeze cleanly during silence: before=({held_x},{held_y}) after=({after_x},{after_y})"
    );
}

// ============================================================================
// 3. Strict Counting-Allocator Zero-Alloc / Zero-Dealloc RT Safety Test
// ============================================================================

#[test]
fn zero_alloc_and_zero_dealloc_in_rt_process_both_nodes() {
    let sr = 48_000.0_f32;
    let frames = 128usize;

    // --- Prepare manifold/ddsp-voice + staged hot-swap model off the audio thread ---
    let mut ddsp = ddsp_voice_factory()
        .prepare(&CustomNodeConfig::new(), sr, 256)
        .unwrap();
    let mut ddsp_h = DdspHarness::new(sr, 256);

    let ddsp_bytes = DdspModel::builtin_preset(1).to_mfnn_bytes();
    let ddsp_meta = resource::encode_opaque_meta(ddsp_bytes.len());
    let mut ddsp_packed = vec![0.0_f32; resource::opaque_state_float_len(ddsp_bytes.len())];
    resource::encode_opaque_bytes_at(&ddsp_bytes, 0, &mut ddsp_packed);
    assert!(ddsp.receive_resource(0, resource::OPAQUE_STATE, &ddsp_meta, &ddsp_packed));

    let sine_in: Vec<f32> = (0..frames)
        .map(|i| 0.5 * (TAU * 220.0 * (i as f32) / sr).sin())
        .collect();
    let pitch_in = vec![220.0_f32; frames];
    let ld_in = vec![0.8_f32; frames];

    let (ddsp_allocs, ddsp_deallocs) = measure_allocs(|| {
        // First block picks up the staged MFNN-DDSP model atomically via ModelSlot!
        ddsp.send_event(EventKind::NoteOn {
            channel: 0,
            note: 60,
            velocity: 100,
        });
        for mode in [0.0_f32, 1.0, 2.0] {
            let _ = ddsp.set_parameter(PARAM_INPUT_MODE, mode);
            for _ in 0..8 {
                ddsp_h.run_block(
                    ddsp.as_mut(),
                    frames,
                    Some(&sine_in),
                    Some(&sine_in),
                    Some(&pitch_in),
                    Some(&ld_in),
                );
            }
        }
        for preset in [0.0_f32, 1.0, 2.0] {
            let _ = ddsp.set_parameter(PARAM_PRESET, preset);
            ddsp_h.run_block(
                ddsp.as_mut(),
                frames,
                None,
                None,
                Some(&pitch_in),
                Some(&ld_in),
            );
        }
        let _ = ddsp.meter(0);
        let _ = ddsp.meter(1);
        ddsp.reset();
        ddsp_h.run_block(
            ddsp.as_mut(),
            frames,
            Some(&sine_in),
            Some(&sine_in),
            None,
            None,
        );
    });
    assert_eq!(
        (ddsp_allocs, ddsp_deallocs),
        (0, 0),
        "manifold/ddsp-voice MUST perform 0 allocs and 0 deallocs in RT path"
    );

    // --- Prepare manifold/neural-classifier + staged MFNN-TCN hot-swap off the audio thread ---
    let mut cls = neural_classifier_factory()
        .prepare(&CustomNodeConfig::new(), sr, 256)
        .unwrap();
    let mut cls_h = ClassifierHarness::new(sr, 256);

    let tcn_bytes = MicroTcnModel::builtin_starter().to_mfnn_bytes();
    let tcn_meta = resource::encode_opaque_meta(tcn_bytes.len());
    let mut tcn_packed = vec![0.0_f32; resource::opaque_state_float_len(tcn_bytes.len())];
    resource::encode_opaque_bytes_at(&tcn_bytes, 0, &mut tcn_packed);
    assert!(cls.receive_resource(0, resource::OPAQUE_STATE, &tcn_meta, &tcn_packed));

    let kick_audio = synth_kick(sr, frames * 8, 0.85);
    let mut midi_out = [(0usize, 0usize, EventKind::AllNotesOff); 32];

    // Arm prototype capture before measuring RT process() (verifies in-place prototype update is 0-alloc!).
    assert!(cls.apply_command(CMD_CALIBRATE_CLASS, &[1.0]));

    let (cls_allocs, cls_deallocs) = measure_allocs(|| {
        // First block swaps staged MicroTcnModel atomically via ModelSlot (0 drops on audio thread!).
        for chunk in kick_audio.chunks_exact(frames) {
            cls_h.run_block(cls.as_mut(), frames, chunk);
            let _ = cls.drain_midi_output_timed(&mut midi_out);
        }
        let _ = cls.set_parameter(PARAM_CALIBRATION_MODE, 1.0);
        for chunk in kick_audio.chunks_exact(frames) {
            cls_h.run_block(cls.as_mut(), frames, chunk);
            let _ = cls.drain_midi_output_timed(&mut midi_out);
        }
        for band in 0..6 {
            let _ = cls.meter(band);
        }
        cls.reset();
        cls_h.run_block(cls.as_mut(), frames, &kick_audio[..frames]);
    });
    assert_eq!(
        (cls_allocs, cls_deallocs),
        (0, 0),
        "manifold/neural-classifier MUST perform 0 allocs and 0 deallocs in RT path"
    );
}

// ============================================================================
// 4. Cross-Language Compatibility: Python export_mfnn.py -> Rust Decoders
// ============================================================================

#[test]
fn python_export_mfnn_demo_binaries_decode_cleanly_in_rust() {
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/neural-audio/export_mfnn.py"
    );
    let tmp_dir =
        std::env::temp_dir().join(format!("manifold_lane_c_mfnn_test_{}", std::process::id()));
    let status = std::process::Command::new("python3")
        .arg(script)
        .arg("--demo")
        .arg("--out-dir")
        .arg(&tmp_dir)
        .status()
        .expect("invoke python3 export_mfnn.py --demo");
    assert!(status.success(), "export_mfnn.py --demo failed");

    // 1. MLP -> manifold_neural_rt::decode_mfnn
    let mlp_bytes = std::fs::read(tmp_dir.join("demo_mlp.mfnn")).unwrap();
    let mut mlp_model = decode_mfnn(&mlp_bytes).expect("Rust decode of Python MLP MFNN");
    let mut y = [0.0_f32; 4];
    mlp_model.process_block(&[0.1, 0.2, -0.3, 0.5], &[], &mut y);
    assert!(y.iter().all(|v| v.is_finite()));

    // 2. DDSP -> DdspModel::from_mfnn_bytes (includes IRCAM [mlp]*2 unaliasing + GRU gate swap)
    let ddsp_bytes = std::fs::read(tmp_dir.join("demo_ddsp.mfnn")).unwrap();
    let mut ddsp_model =
        DdspModel::from_mfnn_bytes(&ddsp_bytes).expect("Rust decode of Python MFNN-DDSP");
    let mut harms = [0.0_f32; 32];
    let mut noise = [0.0_f32; 65];
    let amp = ddsp_model.step_hop(0.0, 0.5, 0.0, &mut harms, &mut noise);
    assert!(amp.is_finite() && amp > 0.0);
    assert!(harms.iter().all(|v| v.is_finite() && *v >= 0.0));
    assert!(noise.iter().all(|v| v.is_finite() && *v >= 0.0));

    // 3. TCN -> MicroTcnModel::from_mfnn_bytes (includes folded BatchNorm1d + exact 9,367 params)
    let tcn_bytes = std::fs::read(tmp_dir.join("demo_tcn.mfnn")).unwrap();
    let mut tcn_model =
        MicroTcnModel::from_mfnn_bytes(&tcn_bytes).expect("Rust decode of Python MFNN-TCN");
    assert_eq!(tcn_model.param_count(), TCN_EXACT_PARAM_COUNT);
    let mut h_out = [0.0_f32; 48];
    let mut logits = [0.0_f32; 5];
    let mut morph = [0.0_f32; 2];
    tcn_model.step_frame(&[0.1; 28], &mut h_out, &mut logits, &mut morph);
    assert!(logits.iter().all(|v| v.is_finite()));
    assert!(
        morph
            .iter()
            .all(|v| v.is_finite() && (-1.0..=1.0).contains(v))
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

// ============================================================================
// 5. Additional DSP & Edge-Case Verification Tests
// ============================================================================

#[test]
fn fft_mini_round_trip_and_mpm_accuracy_across_octaves() {
    for &n in &[128usize, 256, 512, 1024] {
        let fft = RealFft::new(n);
        let input: Vec<f32> = (0..n)
            .map(|i| {
                0.6 * (TAU * 3.0 * i as f32 / n as f32).sin()
                    + 0.4 * (TAU * 11.0 * i as f32 / n as f32).cos()
            })
            .collect();
        let mut re = vec![0.0_f32; n];
        let mut im = vec![0.0_f32; n];
        fft.forward_real(&input, &mut re, &mut im);

        let mut rec_re = vec![0.0_f32; n];
        let mut rec_im = vec![0.0_f32; n];
        fft.inverse_half_spectrum(
            &re[..fft.half_bins()],
            &im[..fft.half_bins()],
            &mut rec_re,
            &mut rec_im,
        );

        let max_err = input
            .iter()
            .zip(&rec_re)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(
            max_err < 1.0e-5,
            "RealFft({n}) round-trip max_err={max_err} exceeded 1e-5"
        );
    }

    // MPM accuracy across musical range (82.4 Hz E2, 220 Hz A3, 440 Hz A4, 880 Hz A5) at 44.1k & 48k.
    for &sr in &[44_100.0_f32, 48_000.0, 96_000.0] {
        for &target_hz in &[82.41_f32, 220.0, 440.0, 880.0] {
            let mut mpm = MpmPitchTracker::new(sr);
            let samples = (sr * 0.06) as usize; // 60 ms
            for n in 0..samples {
                let s = 0.5 * (TAU * target_hz * (n as f32) / sr).sin();
                mpm.push_sample(s);
            }
            let (f0, clarity) = mpm.analyze();
            let tol = (target_hz * 0.015).max(1.5);
            assert!(
                (f0 - target_hz).abs() <= tol && clarity > 0.85,
                "MPM @ {sr} Hz for {target_hz} Hz got f0={f0} Hz, clarity={clarity}"
            );
        }
    }
}

#[test]
fn ddsp_multi_sample_rate_and_nan_resilience() {
    for &sr in &[44_100.0_f32, 48_000.0, 96_000.0] {
        let mut node = ddsp_voice_factory()
            .prepare(&CustomNodeConfig::new(), sr, 256)
            .unwrap();
        let mut h = DdspHarness::new(sr, 256);

        // Poison inputs with NaN and +/-Inf, then verify clean finite recovery.
        let bad_audio = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.25]
            .into_iter()
            .cycle()
            .take(128)
            .collect::<Vec<_>>();
        let bad_ctrl = vec![f32::NAN; 128];
        assert!(node.set_parameter(PARAM_INPUT_MODE, 2.0)); // Hybrid
        h.run_block(
            node.as_mut(),
            128,
            Some(&bad_audio),
            Some(&bad_audio),
            Some(&bad_ctrl),
            Some(&bad_ctrl),
        );
        assert!(h.partials().iter().all(|v| v.is_finite()));
        assert!(h.noise_l(128).iter().all(|v| v.is_finite()));
        assert!(h.noise_r(128).iter().all(|v| v.is_finite()));
        assert!(h.f0_out(128).iter().all(|v| v.is_finite()));
        assert!(h.loudness_out(128).iter().all(|v| v.is_finite()));

        // Clean recovery at valid pitch/loudness.
        let pitch = vec![440.0_f32; 128];
        let ld = vec![0.75_f32; 128];
        for _ in 0..4 {
            h.run_block(node.as_mut(), 128, None, None, Some(&pitch), Some(&ld));
        }
        assert!(h.partials()[3 + 1] > 0.0);
        assert!(h.noise_l(128).iter().any(|&v| v != 0.0));
    }
}

#[test]
fn classifier_hop_alignments_flam_override_tcn_resource_and_nan_resilience() {
    let sr = 48_000.0_f32;
    let factory = neural_classifier_factory();
    let mut node = factory.prepare(&CustomNodeConfig::new(), sr, 256).unwrap();
    let mut h = ClassifierHarness::new(sr, 256);

    // 1. Verify MFNN-TCN receive_resource + export_resource exact round-trip.
    let raw_tcn = MicroTcnModel::builtin_starter().to_mfnn_bytes();
    let meta = resource::encode_opaque_meta(raw_tcn.len());
    let mut packed = vec![0.0_f32; resource::opaque_state_float_len(raw_tcn.len())];
    resource::encode_opaque_bytes_at(&raw_tcn, 0, &mut packed);
    assert!(node.receive_resource(0, resource::OPAQUE_STATE, &meta, &packed));

    let (ml, dl) = node
        .export_resource(0, resource::OPAQUE_STATE, 0, &mut [], &mut [])
        .unwrap();
    let mut out_m = vec![0.0_f32; ml];
    let mut out_d = vec![0.0_f32; dl];
    assert_eq!(
        node.export_resource(0, resource::OPAQUE_STATE, 0, &mut out_m, &mut out_d),
        Some((ml, dl))
    );
    let mut round_tripped = Vec::new();
    assert!(resource::decode_opaque_bytes(
        &out_m,
        &out_d,
        &mut round_tripped
    ));
    assert_eq!(round_tripped, raw_tcn);

    // 2. Verify pure 80 Hz sine burst kick across ALL hop-phase alignments (0, 32, 64, 96, 120).
    let pure_80_kick = synth_tone_burst(sr, 6_400, 80.0, 0.85, 0.085);
    for &phase_off in &[0usize, 32, 64, 96, 120] {
        node.reset();
        let lead = 2_560 + phase_off;
        let mut stream = vec![0.0_f32; lead];
        stream.extend_from_slice(&pure_80_kick);
        stream.resize(stream.len() + 3_200, 0.0);

        let mut triggers = Vec::new();
        let mut midi_buf = [(0usize, 0usize, EventKind::AllNotesOff); 32];
        let mut pos = 0usize;
        while pos + 128 <= stream.len() {
            h.run_block(node.as_mut(), 128, &stream[pos..pos + 128]);
            let c = node.drain_midi_output_timed(&mut midi_buf);
            for &(_, off, ev) in &midi_buf[..c] {
                if let EventKind::NoteOn { note, .. } = ev {
                    triggers.push(((pos + off).saturating_sub(lead), note));
                }
            }
            pos += 128;
        }
        assert_eq!(
            triggers.len(),
            1,
            "pure 80 Hz kick @ hop offset {phase_off} must trigger once, got {triggers:?}"
        );
        assert_eq!(triggers[0].1, 36);
        assert!(
            triggers[0].0 <= 480,
            "pure 80 Hz kick @ hop offset {phase_off} latency {} > 480",
            triggers[0].0
        );
    }

    // 3. Flam override test: soft kick (-24 dB) followed 28 ms later (inside 45 ms refractory!)
    //    by a loud snare (+20 dB jump, different class) -> MUST trigger BOTH Kick(36) & Snare(38)!
    node.reset();
    let lead = 2_560usize;
    let flam_gap = 1_344usize; // 28 ms @ 48 kHz (between 20 ms flam floor and 45 ms refractory)
    let soft_kick = synth_kick(sr, flam_gap, 0.08);
    let loud_snare = synth_snare(sr, 4_800, 0.90, 0xAAAA_BBBB);
    let mut stream = vec![0.0_f32; lead];
    stream.extend_from_slice(&soft_kick);
    stream.extend_from_slice(&loud_snare);
    stream.resize(stream.len() + 3_200, 0.0);

    let mut flam_notes = Vec::new();
    let mut midi_buf = [(0usize, 0usize, EventKind::AllNotesOff); 32];
    let mut pos = 0usize;
    while pos + 128 <= stream.len() {
        h.run_block(node.as_mut(), 128, &stream[pos..pos + 128]);
        let c = node.drain_midi_output_timed(&mut midi_buf);
        for &(_, _, ev) in &midi_buf[..c] {
            if let EventKind::NoteOn { note, .. } = ev {
                flam_notes.push(note);
            }
        }
        pos += 128;
    }
    assert_eq!(
        flam_notes,
        vec![36, 38],
        "flam override (>=20 ms, +14 dB, class change) must emit Kick then Snare"
    );

    // 4. NaN / Inf resilience: node stays finite and never panics.
    let bad = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0]
        .into_iter()
        .cycle()
        .take(128)
        .collect::<Vec<_>>();
    h.run_block(node.as_mut(), 128, &bad);
    assert!(h.morph_x(128).iter().all(|v| v.is_finite()));
    assert!(h.morph_y(128).iter().all(|v| v.is_finite()));
    assert!(h.confidence(128).iter().all(|v| v.is_finite()));
}
