//! P24b: Offline bounded comparison of `ModDelay` feedback safety candidates
//! across factory defaults, saturation-threshold automation, summed input, freeze,
//! and dry/wet output boundaries (strict offline `STOP_THRESHOLD = 16.0`, zero
//! audition, zero edits to `mod_delay.rs`).
//!
//! Explicitly distinguishes the two policy components (extending `P21b` without duplication):
//! - **`CeilingOnly`:** keeps `ModDelay`'s existing `sat > 1e-4` `fast_tanh` gate and adds
//!   unconditional `soft_ceiling(x, 1.0, 2.0)`. **Strictly transparent (`0.0` delta) for
//!   `|x| <= 1.0` at all saturations**, but retains the `1e-4` small-signal jump.
//! - **`ContinuousBlendPlusCeiling`:** blends `x + sat * (shaped - x)` + `soft_ceiling(x, 1.0, 2.0)`.
//!   Eliminates the `1e-4` jump, **and measurably changes tone at nonzero `sat < 1.0`**
//!   (quantified below against `Current` at factory `sat = 0.15`!).
//! - **Full summed-input & output boundary accounting:** explicitly tracks both the feedback
//!   return (`<= 2.0` under ceiling), the summed ring write `in * eff_in + fb * eff_fb`
//!   (which can exceed `2.0` when `|in| > 0` sums with hot feedback unless guarded post-sum),
//!   `freeze = 1.0` (`eff_fb = 1.0, eff_in = 0.0`), and final `out = in*(1-m) + wet*m`.

use manifold_node::dsp_math::fast_tanh;
use manifold_pack_fx::mod_delay::{self, ModDelay};
use manifold_pack_fx::tail::soft_ceiling;

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;
const STOP_THRESHOLD: f32 = 16.0;

#[derive(Clone, Copy, Debug)]
enum CandidatePolicy {
    /// Existing `ModDelay` feedback nonlinearity (`sat > 1e-4` gate, no ceiling).
    Current,
    /// Existing `sat > 1e-4` gate + unconditional `soft_ceiling(x, 1.0, 2.0)` on feedback return.
    /// Zero tone delta vs `Current` whenever feedback return stays `|x| <= 1.0`.
    CeilingOnly,
    /// Continuous `x + sat * (shaped - x)` + unconditional `soft_ceiling(x, 1.0, 2.0)` on
    /// feedback return. Eliminates `1e-4` discontinuity; changes tone at nonzero `sat < 1.0`.
    ContinuousBlendPlusCeiling,
    /// Same continuous blend + `soft_ceiling` applied **post-sum** (`in * eff_in + fb * eff_fb`)
    /// so even hot summed input + max feedback stays bounded `<= 2.0` inside the delay ring.
    ContinuousBlendPostSumCeiling,
}

#[inline]
fn apply_feedback_nl(x: f32, sat: f32, policy: CandidatePolicy) -> f32 {
    match policy {
        CandidatePolicy::Current => {
            if sat > 1e-4 {
                let d = 1.0 + sat * 3.5;
                fast_tanh(x * d) / fast_tanh(d)
            } else {
                x
            }
        }
        CandidatePolicy::CeilingOnly => {
            let s = apply_feedback_nl(x, sat, CandidatePolicy::Current);
            soft_ceiling(s, 1.0, 2.0)
        }
        CandidatePolicy::ContinuousBlendPlusCeiling => {
            let s = if sat > 0.0 {
                let d = 1.0 + sat * 3.5;
                let shaped = fast_tanh(x * d) / fast_tanh(d);
                x + sat * (shaped - x)
            } else {
                x
            };
            soft_ceiling(s, 1.0, 2.0)
        }
        CandidatePolicy::ContinuousBlendPostSumCeiling => {
            if sat > 0.0 {
                let d = 1.0 + sat * 3.5;
                let shaped = fast_tanh(x * d) / fast_tanh(d);
                x + sat * (shaped - x)
            } else {
                x
            }
        }
    }
}

#[derive(Debug)]
struct LoopMetrics {
    bounded: bool,
    ring_write_peak: f32,
    wet_peak: f32,
    out_peak: f32,
    out_samples: Vec<f32>,
}

/// Offline fixed-delay loop model matching `ModDelay`'s exact signal flow:
/// read -> 1-pole HP(80 Hz)/LP(8 kHz) -> feedback NL -> freeze mix -> input sum -> 5 Hz DC blocker -> ring -> dry/wet mix.
fn simulate_loop(
    policy: CandidatePolicy,
    input: &[f32],
    delay_samples: usize,
    fb_schedule: &[f32],
    sat_schedule: &[f32],
    freeze_schedule: &[f32],
    mix: f32,
) -> LoopMetrics {
    let mut ring = vec![0.0f32; delay_samples];
    let mut idx = 0usize;
    let hp_g = {
        let g = (std::f32::consts::PI * 80.0 / SR).tan();
        g / (1.0 + g)
    };
    let lp_g = {
        let g = (std::f32::consts::PI * 8000.0 / SR).tan();
        g / (1.0 + g)
    };
    let dc_r = (1.0 - std::f64::consts::TAU * 5.0 / f64::from(SR)) as f32;
    let mut hp_s = 0.0f32;
    let mut lp_s = 0.0f32;
    let mut dc_x = 0.0f32;
    let mut dc_y = 0.0f32;

    let mut ring_write_peak = 0.0f32;
    let mut wet_peak = 0.0f32;
    let mut out_peak = 0.0f32;
    let mut out_samples = Vec::with_capacity(input.len());

    for (i, &x) in input.iter().enumerate() {
        let wet = ring[idx];
        // TPT HP -> LP
        let hp_v = (wet - hp_s) * hp_g;
        let hp = wet - (hp_v + hp_s);
        hp_s = hp_v + (hp_v + hp_s);
        let lp_v = (hp - lp_s) * lp_g;
        let lp = lp_v + lp_s;
        lp_s = lp_v + lp;

        let sat = sat_schedule[i];
        let fb = fb_schedule[i];
        let fz = freeze_schedule[i];
        let eff_fb = fb * (1.0 - fz) + fz;
        let eff_in = 1.0 - fz;

        let fb_shaped = apply_feedback_nl(lp, sat, policy);
        let mut raw = x * eff_in + fb_shaped * eff_fb;
        if matches!(policy, CandidatePolicy::ContinuousBlendPostSumCeiling) {
            raw = soft_ceiling(raw, 1.0, 2.0);
        }
        let dc = raw - dc_x + dc_r * dc_y;
        dc_x = raw;
        dc_y = dc;

        let out = x * (1.0 - mix) + wet * mix;
        ring_write_peak = ring_write_peak.max(dc.abs());
        wet_peak = wet_peak.max(wet.abs());
        out_peak = out_peak.max(out.abs());

        if !out.is_finite() || out.abs() > STOP_THRESHOLD || dc.abs() > STOP_THRESHOLD {
            return LoopMetrics {
                bounded: false,
                ring_write_peak,
                wet_peak,
                out_peak,
                out_samples,
            };
        }

        ring[idx] = dc;
        idx = (idx + 1) % delay_samples;
        out_samples.push(out);
    }

    LoopMetrics {
        bounded: true,
        ring_write_peak,
        wet_peak,
        out_peak,
        out_samples,
    }
}

fn rms_and_max_delta(a: &[f32], b: &[f32]) -> (f32, f32) {
    let n = a.len().min(b.len());
    let mut sum_sq = 0.0f64;
    let mut max_d = 0.0f32;
    for i in 0..n {
        let d = (a[i] - b[i]).abs();
        sum_sq += f64::from(d) * f64::from(d);
        max_d = max_d.max(d);
    }
    ((sum_sq / n.max(1) as f64).sqrt() as f32, max_d)
}

#[test]
fn measure_factory_default_tone_deltas_and_ceiling_only_transparency() {
    let n = 16_384usize;
    let delay = 720usize; // 15 ms
    // Moderate factory-level musical burst (amp = 0.5 -> feedback stays strictly <= 1.0!).
    let mut burst = vec![0.0f32; n];
    for (i, slot) in burst.iter_mut().enumerate().take(960) {
        *slot = 0.5 * (std::f32::consts::TAU * 330.0 * i as f32 / SR).sin();
    }
    let fb = vec![mod_delay::DEFAULTS[2]; n]; // 0.45
    let sat = vec![mod_delay::DEFAULTS[9]; n]; // 0.15
    let fz = vec![0.0f32; n];
    let mix = mod_delay::DEFAULTS[14]; // 0.4

    let cur = simulate_loop(CandidatePolicy::Current, &burst, delay, &fb, &sat, &fz, mix);
    let ceil_only = simulate_loop(
        CandidatePolicy::CeilingOnly,
        &burst,
        delay,
        &fb,
        &sat,
        &fz,
        mix,
    );
    let blend = simulate_loop(
        CandidatePolicy::ContinuousBlendPlusCeiling,
        &burst,
        delay,
        &fb,
        &sat,
        &fz,
        mix,
    );

    let (rms_co, max_co) = rms_and_max_delta(&cur.out_samples, &ceil_only.out_samples);
    let (rms_bl, max_bl) = rms_and_max_delta(&cur.out_samples, &blend.out_samples);
    eprintln!(
        "P24b factory default (fb=0.45, sat=0.15): CeilingOnly delta rms={rms_co:.6e} max={max_co:.6e} | ContinuousBlend delta rms={rms_bl:.5} max={max_bl:.5}"
    );

    // CeilingOnly is BIT-FOR-BIT transparent (`0.0` delta) vs Current when |fb| <= 1.0!
    assert_eq!(max_co, 0.0, "CeilingOnly must have 0.0 delta below knee");
    // ContinuousBlendPlusCeiling measurably changes tone at factory sat=0.15 (nonzero delta!).
    assert!(
        max_bl > 0.01,
        "documented contract: ContinuousBlend alters tone at nonzero sat=0.15 (max_delta={max_bl})"
    );
}

#[test]
fn measure_summed_input_automation_and_freeze_boundary_bounds() {
    let n = 64_000usize; // 1.33 s
    let delay = 720usize; // 15 ms

    // Hot sustained input (amp = 1.5) + feedback automation (0.45 -> 1.15) + sat dip (0.15 -> 0.0)
    // + freeze transition (0 -> 1 -> 0) to prove actual summed-input, freeze, and output bounds!
    let hot_in: Vec<f32> = (0..n)
        .map(|i| {
            if !(16_000..44_000).contains(&i) {
                1.5 * (std::f32::consts::TAU * 440.0 * i as f32 / SR).sin()
            } else {
                0.0
            }
        })
        .collect();
    let mut fb = vec![0.45f32; n];
    let mut sat = vec![0.15f32; n];
    let mut fz = vec![0.0f32; n];
    for i in 0..n {
        if (8_000..38_000).contains(&i) {
            fb[i] = 1.15;
            sat[i] = 0.0; // automation dip across 1e-4 threshold (41 echoes -> trips >16 on Current)
        }
        if (38_000..52_000).contains(&i) {
            fz[i] = 1.0; // freeze engages mid-oscillation while hot input resumes at 44_000!
        }
    }

    for (label, policy) in [
        ("Current", CandidatePolicy::Current),
        ("CeilingOnly", CandidatePolicy::CeilingOnly),
        ("Blend+FbCeil", CandidatePolicy::ContinuousBlendPlusCeiling),
        (
            "Blend+PostSum",
            CandidatePolicy::ContinuousBlendPostSumCeiling,
        ),
    ] {
        let m = simulate_loop(policy, &hot_in, delay, &fb, &sat, &fz, 0.5);
        eprintln!(
            "P24b hot+auto+freeze {label:14}: bounded={} ring_write_pk={:.4} wet_pk={:.4} out_pk={:.4}",
            m.bounded, m.ring_write_peak, m.wet_peak, m.out_peak
        );
        match policy {
            CandidatePolicy::Current => {
                assert!(
                    !m.bounded,
                    "Current must trip STOP_THRESHOLD during fb=1.15 sat=0 dip"
                );
            }
            CandidatePolicy::CeilingOnly | CandidatePolicy::ContinuousBlendPlusCeiling => {
                // Bounded under feedback-return ceiling, though `in * eff_in + fb * eff_fb`
                // can transiently reach `|in| + 2.0 * 1.15 = ~3.8` in ring_write when hot input sums!
                assert!(m.bounded && m.ring_write_peak < 4.5 && m.out_peak < 4.5);
            }
            CandidatePolicy::ContinuousBlendPostSumCeiling => {
                // Post-sum ceiling strictly bounds ring write near 2.0 (plus minor DC blocker overshoot)
                // and keeps output strictly lower than feedback-only ceiling!
                assert!(m.bounded && m.ring_write_peak < 2.5 && m.out_peak < 2.5);
            }
        }
    }

    // Also cross-check real `ModDelay` freeze boundary (`freeze = 0 -> 1 -> 0` at `sat = 0.15, fb = 1.15`):
    let mut p = mod_delay::DEFAULTS;
    p[0] = 15.0;
    p[1] = 15.0;
    p[2] = 1.15;
    p[6] = 0.0;
    p[9] = 0.15;
    p[14] = 0.5;
    p[16] = 0.0;
    let mut md = ModDelay::new(SR, 5000.0, p);
    let mut out_l = [0.0f32; BLOCK];
    let mut out_r = [0.0f32; BLOCK];
    let mut md_peak = 0.0f32;
    for blk in 0..(n / BLOCK) {
        let start = blk * BLOCK;
        if start == 24_000 {
            assert!(md.set_parameter(13, 1.0)); // freeze ON
        } else if start == 36_000 {
            assert!(md.set_parameter(13, 0.0)); // freeze OFF
        }
        md.process_planar(
            [&hot_in[start..start + BLOCK], &hot_in[start..start + BLOCK]],
            None,
            [&mut out_l, &mut out_r],
            None,
        );
        for &s in &out_l {
            assert!(s.is_finite() && s.abs() < STOP_THRESHOLD);
            md_peak = md_peak.max(s.abs());
        }
    }
    eprintln!(
        "P24b live ModDelay (sat=0.15, fb=1.15, hot_in=1.5, freeze 0->1->0) out_peak={md_peak:.4}"
    );
    assert!(md_peak > 1.0 && md_peak < 3.5);
}
