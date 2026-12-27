use manifold_pack_fx::compressor::{Compressor, DEFAULTS as COMP_DEFAULTS};
use manifold_pack_fx::multiband_dynamics::{
    MultibandDynamics, PARAM_ATTACK_MS, PARAM_MIX, PARAM_RELEASE_MS, PARAM_THRESHOLD_DB,
    PARAM_UP_DEPTH,
};
use std::f32::consts::TAU;

#[test]
#[allow(clippy::needless_range_loop)]
fn wave5_ott_floor_crossing_has_no_18db_step_jump() {
    for tier in [0u8, 2u8] {
        let mut mb = MultibandDynamics::new(48_000.0);
        mb.set_quality_tier(tier);
        assert!(mb.set_parameter(PARAM_THRESHOLD_DB, -16.0));
        assert!(mb.set_parameter(PARAM_UP_DEPTH, 0.85));
        assert!(mb.set_parameter(PARAM_ATTACK_MS, 2.0));
        assert!(mb.set_parameter(PARAM_RELEASE_MS, 25.0));
        assert!(mb.set_parameter(PARAM_MIX, 1.0));

        // Sweep amplitude smoothly from -50 dB down to -72 dB across 16_384 samples (~341 ms),
        // crossing the -62 dB upward-compression floor slowly.
        let total = 16_384usize;
        let block = 32usize;
        let mut prev_gr: Option<f32> = None;
        let mut max_gr_jump = 0.0_f32;
        let mut prev_out = 0.0_f32;
        let mut max_out_step = 0.0_f32;

        for start in (0..total).step_by(block) {
            let mut in_l = [0.0_f32; 32];
            for j in 0..block {
                let idx = start + j;
                let t = idx as f32 / total as f32;
                let db = -50.0 - 22.0 * t; // -50 dB -> -72 dB
                let amp = 10.0_f32.powf(db * 0.05);
                in_l[j] = amp * (TAU * 1_000.0 * idx as f32 / 48_000.0).sin();
            }
            let mut out_l = [0.0_f32; 32];
            let mut out_r = [0.0_f32; 32];
            mb.process_planar([&in_l, &in_l], [&mut out_l, &mut out_r]);

            if start >= 1024 {
                if let Some(gr) = mb.meter(1) {
                    if let Some(p) = prev_gr {
                        max_gr_jump = max_gr_jump.max((gr - p).abs());
                    }
                    prev_gr = Some(gr);
                }
                for &s in &out_l {
                    max_out_step = max_out_step.max((s - prev_out).abs());
                    prev_out = s;
                }
            } else {
                prev_out = out_l[block - 1];
            }
        }
        assert!(
            max_gr_jump < 1.5,
            "tier={tier}: OTT upward floor crossing must ramp smoothly, not cliff by 18 dB (max_gr_jump={max_gr_jump:.2} dB)"
        );
        assert!(
            max_out_step < 0.02,
            "tier={tier}: OTT floor crossing clicked in audio output (max_out_step={max_out_step:.5})"
        );
    }
}

#[test]
#[allow(clippy::needless_range_loop)]
fn wave5_compressor_makeup_jump_glides_without_click() {
    let mut params = COMP_DEFAULTS;
    params[0] = 0.0; // threshold 0 dB -> no GR on 0.1 DC
    params[5] = 0.0; // makeup 0 dB
    params[10] = 1.0; // 100% wet
    let mut comp = Compressor::new(48_000.0, params);

    let input = [0.1_f32; 512];
    let mut out_l = [0.0_f32; 512];
    let mut out_r = [0.0_f32; 512];
    comp.process_planar([&input, &input], [&mut out_l, &mut out_r]);
    let before = out_l[511];
    assert!((before - 0.1).abs() < 1e-3);

    // Jump makeup instantaneously from 0 dB to +18 dB (~7.94x).
    assert!(comp.set_parameter(5, 18.0));
    comp.process_planar([&input, &input], [&mut out_l, &mut out_r]);

    let mut prev = before;
    let mut max_step = 0.0_f32;
    for &s in &out_l {
        max_step = max_step.max((s - prev).abs());
        prev = s;
    }
    assert!(
        max_step < 0.05,
        "Compressor makeup gain jumped instantaneously instead of gliding (max_step={max_step:.4})"
    );
    // After 512 samples (~10.7 ms at 48 kHz), glide should have moved substantially toward ~0.794
    assert!(
        out_l[511] > 0.55,
        "Compressor makeup glide too slow: reached {} after 10.7 ms (target ~0.794)",
        out_l[511]
    );
}
