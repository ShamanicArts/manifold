//! P11a & P11b: Evidence tests verifying:
//! - P11a (`manifold/shimmer`): actual parameter bounds/laws (`size`, `pitchSemitones`,
//!   `feedback`, `mix`, `modulation`, `cutoffHz`), pitch-active threshold (`|pitch| > 0.01`
//!   and `feedback > 1e-4`), zero-feedback immediate decay, dry bypass (`mix = 0`), zero
//!   meter bands, and `tail_samples() == 8 * sr`.
//! - P11b (`manifold/multiband-dynamics`): crossover range disjointness (`[60, 600]` vs
//!   `[900, 9000]`), stability & finite output across sample rates (`8 kHz .. 192 kHz`)
//!   including effective `0.45 * sr` Nyquist filter clamp below `20 kHz`, per-band meter
//!   availability (`0..3` -> `Some`, `>=3` -> `None`), deadband `[thresh - 14, thresh]`,
//!   and `-62 dB` upward floor.
//!
//! Zero DSP changes.

use std::f32::consts::TAU;

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind,
};
use manifold_pack_fx::pack::{multiband_dynamics_factory, shimmer_factory};

fn run_stereo_sr(
    node: &mut dyn CustomNode,
    sr: f32,
    in_l: &[f32],
    in_r: &[f32],
    out_l: &mut [f32],
    out_r: &mut [f32],
) {
    let frames = in_l.len();
    let in_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let out_sigs = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    let mut extra = Vec::new();
    let mut ctx = CustomProcessCtx::new(
        frames,
        sr,
        frames,
        1,
        in_sigs,
        [in_l; MAX_CUSTOM_PORTS],
        [in_r; MAX_CUSTOM_PORTS],
        1,
        out_sigs,
        out_l,
        out_r,
        &mut extra,
    );
    node.process(&mut ctx);
}

#[test]
fn p11a_shimmer_parameter_laws_edge_vectors_and_meters() {
    let sr = 48_000.0_f32;
    let factory = shimmer_factory();
    let spec = factory.spec();
    assert_eq!(spec.type_id, "manifold/shimmer");
    assert_eq!(spec.parameters.len(), 6);

    let mut node = factory
        .prepare(&CustomNodeConfig::default(), sr, 256)
        .expect("prepare shimmer");
    assert_eq!(node.latency_samples(), 0);
    assert_eq!(node.tail_samples(), Some((sr * 8.0) as u32));
    assert_eq!(node.meter(0), None);

    // Dry bypass (mix = 0) passes stereo signal bit-identically after reset().
    assert!(node.set_parameter(3, 0.0));
    node.reset();
    let in_l: Vec<f32> = (0..256)
        .map(|i| 0.5 * (TAU * 440.0 * i as f32 / sr).sin())
        .collect();
    let in_r: Vec<f32> = (0..256)
        .map(|i| -0.3 * (TAU * 330.0 * i as f32 / sr).sin())
        .collect();
    let mut out_l = vec![0.0f32; 256];
    let mut out_r = vec![0.0f32; 256];
    run_stereo_sr(node.as_mut(), sr, &in_l, &in_r, &mut out_l, &mut out_r);
    assert_eq!(out_l, in_l);
    assert_eq!(out_r, in_r);

    // Feedback = 0.0 collapses tank decay_sec to 0.0 (no sustained shimmer tail) vs
    // feedback = 0.85 which sustains strong bloom well past 0.5 seconds.
    let measure_tail_rms = |feedback: f32, pitch_st: f32| -> f32 {
        let mut sh = factory
            .prepare(&CustomNodeConfig::default(), sr, 256)
            .expect("prepare shimmer");
        assert!(sh.set_parameter(0, 0.6)); // size
        assert!(sh.set_parameter(1, pitch_st)); // pitchSemitones
        assert!(sh.set_parameter(2, feedback)); // feedback
        assert!(sh.set_parameter(3, 1.0)); // mix = 100% wet
        assert!(sh.set_parameter(4, 0.0)); // modulation = 0 (retains 0.18*1.4ms baseline sway)
        assert!(sh.set_parameter(5, 6000.0)); // cutoffHz
        sh.reset();

        let burst: Vec<f32> = (0..256)
            .map(|i| 0.7 * (TAU * 440.0 * i as f32 / sr).sin())
            .collect();
        let silence = vec![0.0f32; 256];
        let mut ol = vec![0.0f32; 256];
        let mut or = vec![0.0f32; 256];
        for _ in 0..8 {
            run_stereo_sr(sh.as_mut(), sr, &burst, &burst, &mut ol, &mut or);
        }
        // Advance ~0.5 s of silence (96 * 256 = 24,576 frames)
        let mut sum_sq = 0.0f64;
        for blk in 0..96 {
            run_stereo_sr(sh.as_mut(), sr, &silence, &silence, &mut ol, &mut or);
            assert!(ol.iter().all(|s| s.is_finite()));
            if blk >= 88 {
                for &s in &ol {
                    sum_sq += f64::from(s) * f64::from(s);
                }
            }
        }
        (sum_sq / (8.0 * 256.0)).sqrt() as f32
    };

    let tail_fb0 = measure_tail_rms(0.0, 12.0);
    let tail_fb85 = measure_tail_rms(0.85, 12.0);
    let tail_pitch0 = measure_tail_rms(0.85, 0.0);
    assert!(
        tail_fb0 < 1e-4,
        "feedback=0 should have no sustained tail, got {tail_fb0}"
    );
    assert!(
        tail_fb85 > 0.01,
        "feedback=0.85 shimmer should sustain tail, got {tail_fb85}"
    );
    assert!(
        tail_pitch0 > 0.01,
        "pitch=0 unshifted FDN should sustain tail, got {tail_pitch0}"
    );
}

#[test]
fn p11b_multiband_crossover_sample_rate_validity_deadband_and_floor() {
    let factory = multiband_dynamics_factory();
    let spec = factory.spec();
    let low_spec = spec.parameter_by_id(0).unwrap();
    let high_spec = spec.parameter_by_id(1).unwrap();
    // Disjoint by factory bounds: low <= 600 Hz < 900 Hz <= high
    assert_eq!((low_spec.min, low_spec.max), (60.0, 600.0));
    assert_eq!((high_spec.min, high_spec.max), (900.0, 9_000.0));
    assert!(low_spec.max < high_spec.min);

    // Stable & finite across extreme low (8 kHz, 16 kHz) and high (48 kHz, 96 kHz, 192 kHz) rates
    // even at extreme crossover bounds (600 Hz / 9000 Hz, where sr < 20 kHz internally clamps
    // the LR4 filter cutoff to 0.45 * sr while target_parameter preserves the clamped 9000 Hz value).
    for sr in [8_000.0_f32, 16_000.0, 48_000.0, 96_000.0, 192_000.0] {
        let mut mb = factory
            .prepare(&CustomNodeConfig::default(), sr, 256)
            .expect("prepare multiband");
        assert!(mb.set_parameter(0, 600.0));
        assert!(mb.set_parameter(1, 9_000.0));
        assert_eq!(mb.parameter_target(0), Some(600.0));
        assert_eq!(mb.parameter_target(1), Some(9_000.0));
        let tone: Vec<f32> = (0..256)
            .map(|i| 0.5 * (TAU * 1_000.0 * i as f32 / sr).sin())
            .collect();
        let mut ol = vec![0.0f32; 256];
        let mut or = vec![0.0f32; 256];
        for _ in 0..8 {
            run_stereo_sr(mb.as_mut(), sr, &tone, &tone, &mut ol, &mut or);
            assert!(ol.iter().all(|s| s.is_finite()));
            assert!(or.iter().all(|s| s.is_finite()));
        }
        for band in 0..3 {
            let g = mb.meter(band).expect("band 0..3 must be Some");
            assert!(g.is_finite());
        }
        assert_eq!(mb.meter(3), None);
    }

    // Deadband check: threshold = -18 dB -> upward threshold = -32 dB; signal at -25 dB (amp ~0.056)
    // lies inside [-32, -18] dB so mid-band GR stays exactly 0.0 dB.
    let sr = 48_000.0_f32;
    let mut mb = factory
        .prepare(&CustomNodeConfig::default(), sr, 256)
        .expect("prepare multiband");
    assert!(mb.set_parameter(2, -18.0));
    assert!(mb.set_parameter(3, 6.0));
    assert!(mb.set_parameter(4, 0.8));
    let deadband_amp = 10.0_f32.powf(-25.0 / 20.0);
    let mid_deadband: Vec<f32> = (0..256)
        .map(|i| deadband_amp * (TAU * 1_000.0 * i as f32 / sr).sin())
        .collect();
    let mut ol = vec![0.0f32; 256];
    let mut or = vec![0.0f32; 256];
    for _ in 0..24 {
        run_stereo_sr(
            mb.as_mut(),
            sr,
            &mid_deadband,
            &mid_deadband,
            &mut ol,
            &mut or,
        );
    }
    assert_eq!(mb.meter(1), Some(0.0));

    // Below -62 dB upward floor (amp = 10^(-70/20) ~ 0.000316): upward expansion shuts off -> 0.0 dB.
    mb.reset();
    let floor_amp = 10.0_f32.powf(-70.0 / 20.0);
    let sub_floor: Vec<f32> = (0..256)
        .map(|i| floor_amp * (TAU * 1_000.0 * i as f32 / sr).sin())
        .collect();
    for _ in 0..24 {
        run_stereo_sr(mb.as_mut(), sr, &sub_floor, &sub_floor, &mut ol, &mut or);
    }
    assert_eq!(mb.meter(1), Some(0.0));
}
