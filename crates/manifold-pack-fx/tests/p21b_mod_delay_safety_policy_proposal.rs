//! P21b: Isolated safety policy proposal & regression vectors for `ModDelay`
//! covering saturation near threshold (`1e-4`), feedback automation, `reset()`,
//! and external `insert` feedback loops — zero edits to `mod_delay.rs`.
//!
//! Proposed upstream safety policy (for future approved DSP change):
//! 1. Keep `fast_tanh(fb * sat_drive) * sat_norm` when `saturation > 1e-4` for tape color.
//! 2. Apply an unconditional `soft_ceiling(x, knee = 1.0, limit = 2.0)` (identical to
//!    `crate::tail::soft_ceiling` already used in `StereoDelay`) in the feedback return
//!    BEFORE summing into the delay ring (and/or post-input sum), so:
//!    - Normal signals `|x| <= 1.0` are **bit-for-bit untouched** (`0.0` coloration).
//!    - The `saturation == 1e-4` discontinuity cliff disappears completely.
//!    - Feedback `> 1.0`, rapid feedback/saturation automation, and hot external `insert`
//!      loops self-oscillate smoothly below `limit = 2.0` and NEVER reach `Ring::put`'s
//!      `1.0e6` hard-zero drop cliff!

use manifold_node::dsp_math::fast_tanh;
use manifold_pack_fx::mod_delay::{self, ModDelay};
use manifold_pack_fx::tail::soft_ceiling;

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;

/// Proposed isolated feedback-path conditioner:
/// 1. Continuous dry-to-saturated blend `x + sat * (fast_tanh(x * drive) * norm - x)`
///    eliminating both the hard `sat == 1e-4` gate and the +2.37 dB small-signal loop-gain
///    jump (`drive / tanh(drive) = 1.313x` at `sat = 2e-4`, which causes `fb = 0.95` to
///    self-oscillate in the current code!).
/// 2. Unconditional `soft_ceiling(colored, 1.0, 2.0)` safety guard so `|x| <= 1.0` is
///    untouched while runaway feedback, automation dips, and hot external inserts stay
///    strictly bounded `<= 2.0`.
#[inline]
fn proposed_feedback_stage(x: f32, saturation: f32) -> f32 {
    let sat = saturation.clamp(0.0, 1.0);
    let colored = if sat > 0.0 {
        let drive = 1.0 + sat * 3.5;
        let norm = 1.0 / fast_tanh(drive);
        let shaped = fast_tanh(x * drive) * norm;
        x + sat * (shaped - x)
    } else {
        x
    };
    soft_ceiling(colored, 1.0, 2.0)
}

/// Current unguarded `ModDelay` feedback-path nonlinearity (for direct side-by-side comparison).
#[inline]
fn current_feedback_stage(x: f32, saturation: f32) -> f32 {
    if saturation > 1e-4 {
        let drive = 1.0 + saturation * 3.5;
        let norm = 1.0 / fast_tanh(drive);
        fast_tanh(x * drive) * norm
    } else {
        x
    }
}

#[test]
fn regression_vector_1_saturation_near_threshold_continuity_and_linearity() {
    // 1. Exact transparency below knee (|x| <= 1.0) at saturation == 0.0:
    for &x in &[-1.0f32, -0.5, -0.01, 0.0, 0.01, 0.5, 1.0] {
        assert_eq!(
            proposed_feedback_stage(x, 0.0),
            x,
            "proposed ceiling must be bit-for-bit transparent for |x| <= 1.0"
        );
    }

    // 2. Threshold continuity across `saturation = 1e-4` at hot drive `x = 5.0` AND small signal `x = 0.25`:
    //    - At `x = 5.0`: current jumps `5.0 -> 1.2855` across `1e-4` (jump = 3.7145!);
    //      proposed stays bounded `<= 2.0` and continuous (`jump < 1e-3`).
    //    - At `x = 0.25`: current jumps `0.25 -> 0.321` (+2.2 dB small-signal boost across `1e-4`!);
    //      proposed is continuous (`jump < 1e-4`).
    let cur_below = current_feedback_stage(5.0, 0.99e-4);
    let cur_above = current_feedback_stage(5.0, 1.01e-4);
    let prop_below = proposed_feedback_stage(5.0, 0.99e-4);
    let prop_above = proposed_feedback_stage(5.0, 1.01e-4);
    let cur_small_below = current_feedback_stage(0.25, 0.99e-4);
    let cur_small_above = current_feedback_stage(0.25, 1.01e-4);
    let prop_small_below = proposed_feedback_stage(0.25, 0.99e-4);
    let prop_small_above = proposed_feedback_stage(0.25, 1.01e-4);
    eprintln!(
        "P21b threshold x=5.0: current={cur_below:.4}->{cur_above:.4} | proposed={prop_below:.4}->{prop_above:.4}"
    );
    eprintln!(
        "P21b threshold x=0.25: current={cur_small_below:.4}->{cur_small_above:.4} | proposed={prop_small_below:.4}->{prop_small_above:.4}"
    );
    assert_eq!(cur_below, 5.0);
    assert!(cur_above < 1.35);
    assert!(
        (cur_small_above - cur_small_below) > 0.05,
        "current has +2.2 dB small-signal jump at 1e-4"
    );
    assert!(prop_below <= 2.0 && prop_above <= 2.0);
    assert!((prop_below - prop_above).abs() < 1e-3);
    assert!((prop_small_above - prop_small_below).abs() < 1e-4);

    // 3. Multi-iteration fixed-point stability at max feedback `1.15` across `sat = 0.0`..`1.0`:
    for &sat in &[0.0f32, 0.99e-4, 1.01e-4, 0.05, 0.15, 1.0] {
        let mut x_prop = 0.5f32;
        for _ in 0..2000 {
            x_prop = proposed_feedback_stage(x_prop, sat) * 1.15;
            assert!(
                x_prop.is_finite() && x_prop.abs() < 2.4,
                "sat={sat}: proposed policy must remain bounded < 2.4 (got {x_prop})"
            );
        }
    }
}

#[test]
fn regression_vector_2_feedback_and_saturation_automation_sweep() {
    // Automate feedback 0.5 -> 1.15 -> 0.5 while automating saturation 0.15 -> 0.0 -> 0.15!
    // Compare isolated loop model using `proposed_feedback_stage` against raw `ModDelay`
    // (stopped safely at STOP_LIMIT = 16.0).
    let delay_len = 720usize; // 15 ms at 48 kHz
    let total_blocks = 400usize; // ~1.07 s
    let mut ring = vec![0.0f32; delay_len];
    let mut idx = 0usize;
    let mut prop_peak = 0.0f32;

    for blk in 0..total_blocks {
        let (fb, sat) = if blk < 50 {
            (0.5, 0.15)
        } else if blk < 300 {
            (1.15, 0.0) // worst-case automated dip to saturation=0 while fb=1.15
        } else {
            (0.5, 0.15)
        };
        for i in 0..BLOCK {
            let input = if blk == 0 {
                0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / SR).sin()
            } else {
                0.0
            };
            let wet = ring[idx];
            let fb_sig = proposed_feedback_stage(wet, sat) * fb;
            let next = input + fb_sig;
            assert!(next.is_finite() && next.abs() < 2.5);
            ring[idx] = next;
            idx = (idx + 1) % delay_len;
            prop_peak = prop_peak.max(wet.abs());
        }
    }
    assert!(prop_peak > 1.0 && prop_peak < 2.5);

    // Confirm current unguarded ModDelay trips 16.0 under the exact same automation schedule.
    let mut p = mod_delay::DEFAULTS;
    p[0] = 15.0;
    p[1] = 15.0;
    p[2] = 0.5;
    p[6] = 0.0;
    p[7] = 20.0;
    p[8] = 20_000.0;
    p[9] = 0.15;
    p[14] = 1.0;
    p[16] = 0.0;
    let mut raw = ModDelay::new(SR, 5000.0, p);
    let mut tripped = false;
    let mut out_l = [0.0f32; BLOCK];
    let mut out_r = [0.0f32; BLOCK];
    for blk in 0..total_blocks {
        if blk == 50 {
            assert!(raw.set_parameter(2, 1.15));
            assert!(raw.set_parameter(9, 0.0));
        } else if blk == 300 {
            assert!(raw.set_parameter(2, 0.5));
            assert!(raw.set_parameter(9, 0.15));
        }
        let mut in_buf = [0.0f32; BLOCK];
        if blk == 0 {
            for (i, slot) in in_buf.iter_mut().enumerate() {
                *slot = 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / SR).sin();
            }
        }
        raw.process_planar(
            [&in_buf[..], &in_buf[..]],
            None,
            [&mut out_l[..], &mut out_r[..]],
            None,
        );
        if out_l.iter().any(|s| !s.is_finite() || s.abs() > 16.0) {
            tripped = true;
            break;
        }
    }
    assert!(
        tripped,
        "baseline regression vector: current ModDelay trips >16.0 during sat->0 automation"
    );
}

#[test]
fn regression_vector_3_and_4_reset_recovery_and_external_insert_guard() {
    // Vector 3: Reset clears elevated self-oscillating state immediately without lingering gain.
    let mut p = mod_delay::DEFAULTS;
    p[0] = 15.0;
    p[1] = 15.0;
    p[2] = 1.15;
    p[6] = 0.0;
    p[7] = 20.0;
    p[8] = 20_000.0;
    p[9] = 0.15;
    p[14] = 1.0;
    p[16] = 0.0;
    let mut node = ModDelay::new(SR, 5000.0, p);
    let mut in_l = [0.0f32; BLOCK];
    for (i, slot) in in_l.iter_mut().enumerate() {
        *slot = 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / SR).sin();
    }
    let zeros = [0.0f32; BLOCK];
    let mut out_l = [0.0f32; BLOCK];
    let mut out_r = [0.0f32; BLOCK];
    node.process_planar([&in_l, &in_l], None, [&mut out_l, &mut out_r], None);
    for _ in 0..80 {
        node.process_planar([&zeros, &zeros], None, [&mut out_l, &mut out_r], None);
    }
    assert!(
        out_l.iter().any(|s| s.abs() > 0.5),
        "self-oscillation active"
    );
    node.reset();
    node.process_planar([&zeros, &zeros], None, [&mut out_l, &mut out_r], None);
    assert!(
        out_l.iter().all(|&s| s == 0.0),
        "reset clears self-oscillation to exact 0.0"
    );

    // Vector 4: External `insert` loop (`send -> +12 dB external boost -> insert`) routed through
    // proposed unconditional `soft_ceiling` stays strictly bounded `< 2.5` even at `sat = 0.0`!
    let mut ext_state = 0.5f32;
    let ext_boost = 4.0f32; // +12 dB hot external insert
    for _ in 0..1000 {
        let after_insert = ext_state * ext_boost;
        let guarded = proposed_feedback_stage(after_insert, 0.0) * 1.15;
        assert!(
            guarded.is_finite() && guarded.abs() < 2.4,
            "proposed ceiling must bound +12 dB external insert loop even at sat=0.0 (got {guarded})"
        );
        ext_state = guarded;
    }
}
