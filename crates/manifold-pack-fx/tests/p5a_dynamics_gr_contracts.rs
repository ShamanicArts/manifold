//! P5a: Verification test receipt for dynamics `meter(band)` sign conventions,
//! measurement points, reset values, bypass/idle behavior, and `Some` vs `None`
//! band availability across all five dynamics processors:
//! - `manifold/compressor` (band 0, negative dB <= 0.0, reset 0.0)
//! - `manifold/noise-gate` (band 0, negative dB <= 0.0, reset == rangeDb)
//! - `manifold/limiter` (band 0, POSITIVE dB >= 0.0 preserved verbatim, reset 0.0)
//! - `manifold/multiband-dynamics` (bands 0..3 Low/Mid/High, signed bipolar dB:
//!   negative downward compression / positive upward expansion, reset 0.0, dry-bypass 0.0)
//! - `manifold/transient-shaper` (band 0, unsigned normalized [0, 1] activity, reset 0.0)
//!
//! Zero DSP changes.

use std::f32::consts::TAU;

use manifold_node::{
    CustomNode, CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind,
};
use manifold_pack_fx::pack::{
    compressor_factory, limiter_factory, multiband_dynamics_factory, noise_gate_factory,
    transient_shaper_factory,
};

fn run_stereo(
    node: &mut dyn CustomNode,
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
        48_000.0,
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
fn all_five_dynamics_processors_match_documented_gr_signs_reset_and_band_availability() {
    let sr = 48_000.0_f32;
    let frames = 256usize;
    let loud = vec![0.9f32; frames];
    let silence = vec![0.0f32; frames];
    let mut out_l = vec![0.0f32; frames];
    let mut out_r = vec![0.0f32; frames];

    // 1. manifold/compressor: band 0 only, NEGATIVE dB on reduction, 0.0 at rest / after reset.
    let mut comp = compressor_factory()
        .prepare(&CustomNodeConfig::default(), sr, frames)
        .expect("prepare compressor");
    assert_eq!(comp.meter(0), Some(0.0));
    assert_eq!(comp.meter(1), None);
    for _ in 0..8 {
        run_stereo(comp.as_mut(), &loud, &loud, &mut out_l, &mut out_r);
    }
    let comp_gr = comp.meter(0).expect("compressor band 0");
    assert!(
        comp_gr < -3.0,
        "compressor active GR must be negative dB, got {comp_gr}"
    );
    assert_eq!(comp.meter(1), None);
    comp.reset();
    assert_eq!(comp.meter(0), Some(0.0));

    // 2. manifold/noise-gate: band 0 only, NEGATIVE dB when closed (initialized to rangeDb = -60.0),
    //    approaches 0.0 dB when opened by loud signal, returns to rangeDb on reset().
    let mut gate = noise_gate_factory()
        .prepare(&CustomNodeConfig::default(), sr, frames)
        .expect("prepare noise-gate");
    let gate_init = gate.meter(0).expect("gate band 0");
    assert!(
        (gate_init - (-60.0)).abs() < 1e-3,
        "noise-gate initial GR should equal default rangeDb (-60 dB), got {gate_init}"
    );
    assert_eq!(gate.meter(1), None);
    for _ in 0..12 {
        run_stereo(gate.as_mut(), &loud, &loud, &mut out_l, &mut out_r);
    }
    let gate_open = gate.meter(0).expect("gate open band 0");
    assert!(
        gate_open > -1.0 && gate_open <= 0.01,
        "noise-gate open GR should approach 0 dB, got {gate_open}"
    );
    gate.reset();
    assert!(
        (gate.meter(0).unwrap() - (-60.0)).abs() < 1e-3,
        "noise-gate reset should restore rangeDb (-60 dB)"
    );

    // 3. manifold/limiter: band 0 only, POSITIVE dB on reduction (preserved verbatim, opposite sign
    //    to compressor/noise-gate!), 0.0 at rest / after reset.
    let mut lim = limiter_factory()
        .prepare(&CustomNodeConfig::default(), sr, frames)
        .expect("prepare limiter");
    assert_eq!(lim.meter(0), Some(0.0));
    assert_eq!(lim.meter(1), None);
    assert!(lim.set_parameter(0, -6.0)); // thresholdDb = -6 dB
    for _ in 0..8 {
        run_stereo(lim.as_mut(), &loud, &loud, &mut out_l, &mut out_r);
    }
    let lim_gr = lim.meter(0).expect("limiter band 0");
    assert!(
        lim_gr > 2.0,
        "limiter active GR must remain POSITIVE dB, got {lim_gr}"
    );
    assert_eq!(lim.meter(1), None);
    lim.reset();
    assert_eq!(lim.meter(0), Some(0.0));

    // 4. manifold/multiband-dynamics (OTT): bands 0..3 (Low, Mid, High), >=3 returns None;
    //    SIGNED BIPOLAR dB (negative downward compression on loud mid tone, positive upward
    //    expansion on quiet mid tone); dry bypass (mix=0) & reset() report exact 0.0.
    let mut mb = multiband_dynamics_factory()
        .prepare(&CustomNodeConfig::default(), sr, frames)
        .expect("prepare multiband-dynamics");
    for band in 0..3 {
        assert_eq!(mb.meter(band), Some(0.0));
    }
    assert_eq!(mb.meter(3), None);

    assert!(mb.set_parameter(2, -16.0)); // thresholdDb
    assert!(mb.set_parameter(3, 8.0)); // downRatio
    assert!(mb.set_parameter(4, 0.85)); // upDepth

    let loud_1k: Vec<f32> = (0..frames)
        .map(|i| 0.75 * (TAU * 1_000.0 * i as f32 / sr).sin())
        .collect();
    for _ in 0..16 {
        run_stereo(mb.as_mut(), &loud_1k, &loud_1k, &mut out_l, &mut out_r);
    }
    let mid_down_gr = mb.meter(1).expect("multiband mid band");
    assert!(
        mid_down_gr < -2.0,
        "multiband downward compression on loud mid tone must be NEGATIVE dB, got {mid_down_gr}"
    );

    // Dry bypass zeroes all 3 GR bands once the smoothed mix settles to 0.
    assert!(mb.set_parameter(10, 0.0)); // mix = 0
    for _ in 0..16 {
        run_stereo(mb.as_mut(), &loud_1k, &loud_1k, &mut out_l, &mut out_r);
    }
    for band in 0..3 {
        assert_eq!(mb.meter(band), Some(0.0));
    }

    // Quiet mid tone with mix=1 triggers POSITIVE upward expansion GR.
    assert!(mb.set_parameter(10, 1.0));
    mb.reset();
    let quiet_1k: Vec<f32> = (0..frames)
        .map(|i| 0.008 * (TAU * 1_000.0 * i as f32 / sr).sin())
        .collect();
    for _ in 0..24 {
        run_stereo(mb.as_mut(), &quiet_1k, &quiet_1k, &mut out_l, &mut out_r);
    }
    let mid_up_gr = mb.meter(1).expect("multiband mid upward band");
    assert!(
        mid_up_gr > 1.0,
        "multiband upward expansion on quiet mid tone must be POSITIVE dB, got {mid_up_gr}"
    );
    mb.reset();
    for band in 0..3 {
        assert_eq!(mb.meter(band), Some(0.0));
    }
    assert_eq!(mb.meter(3), None);

    // 5. manifold/transient-shaper: band 0 only, unsigned normalized [0, 1] transient activity
    //    (NOT dB), 0.0 at silence / after reset.
    let mut ts = transient_shaper_factory()
        .prepare(&CustomNodeConfig::default(), sr, frames)
        .expect("prepare transient-shaper");
    assert_eq!(ts.meter(0), Some(0.0));
    assert_eq!(ts.meter(1), None);
    run_stereo(ts.as_mut(), &loud, &loud, &mut out_l, &mut out_r);
    let ts_act = ts.meter(0).expect("transient-shaper band 0");
    assert!(
        ts_act > 0.0 && ts_act <= 1.0,
        "transient-shaper meter must be unsigned normalized in (0, 1], got {ts_act}"
    );
    ts.reset();
    assert_eq!(ts.meter(0), Some(0.0));
    run_stereo(ts.as_mut(), &silence, &silence, &mut out_l, &mut out_r);
    assert_eq!(ts.meter(0), Some(0.0));
}
