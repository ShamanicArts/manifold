use manifold_pack_fx::compressor::{Compressor, DEFAULTS as COMP_DEFAULTS};
use manifold_pack_fx::multiband_dynamics::{
    MultibandDynamics, PARAM_ATTACK_MS, PARAM_MID_GAIN_DB, PARAM_MIX, PARAM_RELEASE_MS,
    PARAM_THRESHOLD_DB, PARAM_UP_DEPTH,
};
use manifold_pack_fx::stereo_delay::{StereoDelay, defaults as delay_defaults};
use manifold_pack_fx::time_shaper::TimeShaper;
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

#[test]
fn time_shaper_window_beats_sweep_has_no_splice_clicks() {
    let sr = 48_000.0_f32;
    let block = 1440usize; // ~33 Hz parameter update rate
    for mode in [0.0_f32, 2.0_f32, 3.0_f32] {
        let mut ts = TimeShaper::new(sr, [mode, 120.0, 1.0, 0.5, 0.0, 450.0, 1.0]);
        let mut sample_idx = 0usize;
        let mut prev = 0.0_f32;
        let mut max_d1 = 0.0_f32;
        let beat_steps = [0.25_f32, 0.5, 1.0, 2.0, 0.5, 1.5, 0.25, 1.0];

        // Warm up ring buffer for 1 second first so delayed taps read live 220 Hz sine.
        for _ in 0..34 {
            let mut inp = vec![0.0_f32; block];
            for s in &mut inp {
                *s = 0.5 * (TAU * 220.0 * sample_idx as f32 / sr).sin();
                sample_idx += 1;
            }
            let mut ol = vec![0.0_f32; block];
            let mut or = vec![0.0_f32; block];
            let mut outs = [&mut ol[..], &mut or[..]];
            ts.process_planar(&[&inp, &inp], None, None, &mut outs);
            prev = ol[block - 1];
        }

        // Sweep window_beats at 33 Hz and assert zero single-sample splice clicks.
        for &wb in &beat_steps {
            assert!(ts.set_parameter(2, wb));
            let mut inp = vec![0.0_f32; block];
            for s in &mut inp {
                *s = 0.5 * (TAU * 220.0 * sample_idx as f32 / sr).sin();
                sample_idx += 1;
            }
            let mut ol = vec![0.0_f32; block];
            let mut or = vec![0.0_f32; block];
            let mut outs = [&mut ol[..], &mut or[..]];
            ts.process_planar(&[&inp, &inp], None, None, &mut outs);
            for &s in &ol {
                max_d1 = max_d1.max((s - prev).abs());
                prev = s;
            }
        }
        assert!(
            max_d1 < 0.08,
            "TimeShaper mode={mode} window_beats sweep clicked (max_d1={max_d1:.4})"
        );
    }
}

#[test]
fn multiband_dynamics_threshold_and_gain_jumps_glide_click_free() {
    let sr = 48_000.0_f32;
    let block = 128usize;
    for tier in [0u8, 2u8] {
        let mut mb = MultibandDynamics::new(sr);
        mb.set_quality_tier(tier);
        assert!(mb.set_parameter(PARAM_THRESHOLD_DB, -12.0));
        assert!(mb.set_parameter(PARAM_MIX, 1.0));
        let mut sample_idx = 0usize;
        let mut prev2 = 0.0_f32;
        let mut prev1 = 0.0_f32;
        let mut max_d2 = 0.0_f32;

        // Warm up on a steady 500 Hz mid-band sine (amp 0.25 -> ~1.0 at +12 dB, natural d2 ~0.0043).
        for _ in 0..40 {
            let mut inp = [0.0_f32; 128];
            for s in &mut inp {
                *s = 0.25 * (TAU * 500.0 * sample_idx as f32 / sr).sin();
                sample_idx += 1;
            }
            let mut ol = [0.0_f32; 128];
            let mut or = [0.0_f32; 128];
            mb.process_planar([&inp, &inp], [&mut ol, &mut or]);
            prev2 = ol[block - 2];
            prev1 = ol[block - 1];
        }

        // Abruptly step threshold (-12 -> -36 dB) and mid band gain (0 -> +12 dB -> -12 dB).
        let steps: [(u32, f32); 4] = [
            (PARAM_THRESHOLD_DB, -36.0),
            (PARAM_MID_GAIN_DB, 12.0),
            (PARAM_THRESHOLD_DB, -6.0),
            (PARAM_MID_GAIN_DB, -12.0),
        ];
        for (param, val) in steps {
            assert!(mb.set_parameter(param, val));
            for _ in 0..8 {
                let mut inp = [0.0_f32; 128];
                for s in &mut inp {
                    *s = 0.25 * (TAU * 500.0 * sample_idx as f32 / sr).sin();
                    sample_idx += 1;
                }
                let mut ol = [0.0_f32; 128];
                let mut or = [0.0_f32; 128];
                mb.process_planar([&inp, &inp], [&mut ol, &mut or]);
                for &s in &ol {
                    let d2 = (s - 2.0 * prev1 + prev2).abs();
                    max_d2 = max_d2.max(d2);
                    prev2 = prev1;
                    prev1 = s;
                }
            }
        }
        assert!(
            max_d2 < 0.02,
            "MultibandDynamics tier={tier} threshold/gain jump clicked (max_d2={max_d2:.5})"
        );
    }
}

#[test]
fn stereo_delay_sync_division_switches_crossfade_click_free() {
    let sr = 48_000.0_f32;
    let block = 1440usize; // ~33 Hz switch cadence
    let mut params = delay_defaults();
    params[2] = 0.45; // feedback
    params[7] = 1.0; // 100% wet so we inspect the delay tap directly
    params[12] = 1.0; // tempo sync ON
    params[13] = 1.0; // 1/16
    params[14] = 2.0; // 1/8
    params[15] = 120.0;
    let mut delay = StereoDelay::new(sr, params);

    let mut sample_idx = 0usize;
    let mut prev_l = 0.0_f32;
    let mut prev_r = 0.0_f32;
    let mut max_d1 = 0.0_f32;

    // Warm up delay lines with 220 Hz sine for 1.5 seconds.
    for _ in 0..50 {
        let mut inp = vec![0.0_f32; block];
        for s in &mut inp {
            *s = 0.5 * (TAU * 220.0 * sample_idx as f32 / sr).sin();
            sample_idx += 1;
        }
        let mut ol = vec![0.0_f32; block];
        let mut or = vec![0.0_f32; block];
        delay.process_planar([&inp, &inp], [&mut ol, &mut or]);
        prev_l = ol[block - 1];
        prev_r = or[block - 1];
    }

    // Switch divL / divR across wide tempo divisions at 33 Hz.
    for &(dl, dr) in &[(4.0_f32, 0.0_f32), (0.0, 5.0), (6.0, 1.0), (2.0, 4.0)] {
        assert!(delay.set_parameter(13, dl));
        assert!(delay.set_parameter(14, dr));
        let mut inp = vec![0.0_f32; block];
        for s in &mut inp {
            *s = 0.5 * (TAU * 220.0 * sample_idx as f32 / sr).sin();
            sample_idx += 1;
        }
        let mut ol = vec![0.0_f32; block];
        let mut or = vec![0.0_f32; block];
        delay.process_planar([&inp, &inp], [&mut ol, &mut or]);
        for i in 0..block {
            max_d1 = max_d1
                .max((ol[i] - prev_l).abs())
                .max((or[i] - prev_r).abs());
            prev_l = ol[i];
            prev_r = or[i];
        }
    }
    assert!(
        max_d1 < 0.05,
        "StereoDelay sync division switch clicked (max_d1={max_d1:.4})"
    );
}
