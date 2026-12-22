//! P21a: Offline bounded characterization of `manifold/mod-delay` safe parameter
//! envelope vs gain, filter damping, saturation threshold, and feedback-loop mode.
//!
//! Strictly offline synthetic vectors with an explicit bounded stop threshold
//! (`STOP_THRESHOLD = 16.0` — aborts immediately before loud/runaway amplitude,
//! zero audio hardware/audition, zero edits to `mod_delay.rs`).

use manifold_pack_fx::mod_delay::{self, ModDelay};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;
const STOP_THRESHOLD: f32 = 16.0;
const MAX_BLOCKS: usize = 750; // 2.0 seconds at 48 kHz

#[derive(Debug)]
struct EnvelopeProbeResult {
    bounded: bool,
    peak: f32,
    trip_block: Option<usize>,
}

fn probe_mod_delay(
    params: [f32; mod_delay::PARAM_COUNT],
    external_insert_gain: Option<f32>,
) -> EnvelopeProbeResult {
    let mut node = ModDelay::new(SR, 5000.0, params);
    let mut in_l = [0.0f32; BLOCK];
    let mut in_r = [0.0f32; BLOCK];
    let mut out_l = [0.0f32; BLOCK];
    let mut out_r = [0.0f32; BLOCK];
    let mut send_l = [0.0f32; BLOCK];
    let mut send_r = [0.0f32; BLOCK];
    let mut ins_l = [0.0f32; BLOCK];
    let mut ins_r = [0.0f32; BLOCK];

    let mut peak = 0.0f32;
    for blk in 0..MAX_BLOCKS {
        if blk == 0 {
            for i in 0..BLOCK {
                let s = 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / SR).sin();
                in_l[i] = s;
                in_r[i] = s;
            }
        } else if blk == 1 {
            in_l.fill(0.0);
            in_r.fill(0.0);
        }

        let insert_opt = external_insert_gain.map(|g| {
            // Feed previous block's `send` tap scaled by `g` back into `insert` port.
            for i in 0..BLOCK {
                ins_l[i] = send_l[i] * g;
                ins_r[i] = send_r[i] * g;
            }
            [&ins_l[..], &ins_r[..]]
        });

        node.process_planar(
            [&in_l[..], &in_r[..]],
            insert_opt,
            [&mut out_l[..], &mut out_r[..]],
            Some([&mut send_l[..], &mut send_r[..]]),
        );

        for i in 0..BLOCK {
            let v = out_l[i].abs().max(out_r[i].abs());
            if !v.is_finite() || v > STOP_THRESHOLD {
                return EnvelopeProbeResult {
                    bounded: false,
                    peak: if v.is_finite() { v } else { f32::INFINITY },
                    trip_block: Some(blk),
                };
            }
            peak = peak.max(v);
        }
    }
    EnvelopeProbeResult {
        bounded: true,
        peak,
        trip_block: None,
    }
}

#[test]
fn characterize_feedback_vs_saturation_threshold_cliff() {
    // Wide open filters (20 Hz .. 20 kHz), short 15 ms delay (rapid loop iteration):
    // Measures exact behavioral cliff at `saturation == 1e-4` (`mod_delay.rs:437,785`).
    let feedbacks = [0.50f32, 0.95, 1.00, 1.05, 1.15];
    let saturations = [0.0f32, 1e-4, 2e-4, 0.01, 0.15, 1.0];

    for &fb in &feedbacks {
        for &sat in &saturations {
            let mut p = mod_delay::DEFAULTS;
            p[0] = 15.0;
            p[1] = 15.0;
            p[2] = fb;
            p[6] = 0.0; // no LFO
            p[7] = 20.0; // widest lowCut
            p[8] = 20_000.0; // widest highCut
            p[9] = sat;
            p[14] = 1.0; // pure wet
            p[16] = 0.0; // no drift

            let r = probe_mod_delay(p, None);
            eprintln!(
                "P21a grid fb={fb:.2} sat={sat:.4}: bounded={} peak={:.4} trip_blk={:?}",
                r.bounded, r.peak, r.trip_block
            );

            if fb <= 1.0 {
                // Unity or sub-unity feedback with DC blocker + TPT filters is always bounded.
                assert!(
                    r.bounded && r.peak < 2.0,
                    "fb={fb} sat={sat} unexpectedly tripped"
                );
            } else if sat <= 1e-4 {
                // At `sat <= 1e-4`, `fast_tanh` is skipped -> wideband `fb > 1.0` trips STOP_THRESHOLD!
                assert!(
                    !r.bounded,
                    "expected fb={fb} sat={sat} to trip bounded stop threshold ({STOP_THRESHOLD})"
                );
            } else {
                // Immediately above `sat > 1e-4` (`2e-4` and up), `fast_tanh(x * drive) / fast_tanh(drive)`
                // bounds feedback cleanly below 2.0!
                assert!(
                    r.bounded && r.peak < 2.0,
                    "fb={fb} sat={sat} should stay bounded by fast_tanh (peak={})",
                    r.peak
                );
            }
        }
    }
}

#[test]
fn characterize_filter_damping_and_loop_modes_at_zero_saturation() {
    // 1. Filter damping envelope at `feedback = 1.15, saturation = 0.0`:
    //    - Wideband (20..20000 Hz): trips STOP_THRESHOLD quickly.
    //    - Moderate LP damping (20..1200 Hz, still passing 440 Hz tone at >0.93x): STILL trips STOP_THRESHOLD!
    //    - Heavy band-restrictive damping (1200..800 Hz overlapping HP > LP): passband gain < 1/1.15
    //      stays bounded even at `sat = 0.0`!
    let filter_cases = [
        ("wide_20_20k", 20.0f32, 20_000.0f32, false),
        ("warm_80_2500", 80.0, 2500.0, false),
        ("narrow_1200_800", 1200.0, 800.0, true),
    ];
    for (label, hp, lp, expect_bounded) in filter_cases {
        let mut p = mod_delay::DEFAULTS;
        p[0] = 15.0;
        p[1] = 15.0;
        p[2] = 1.15;
        p[6] = 0.0;
        p[7] = hp;
        p[8] = lp;
        p[9] = 0.0; // saturation OFF
        p[14] = 1.0;
        p[16] = 0.0;
        let r = probe_mod_delay(p, None);
        eprintln!(
            "P21a filter {label:16} (hp={hp:.0}, lp={lp:.0}): bounded={} peak={:.4} trip_blk={:?}",
            r.bounded, r.peak, r.trip_block
        );
        assert_eq!(r.bounded, expect_bounded, "filter case {label}");
    }

    // 2. Feedback loop modes at `feedback = 1.15, saturation = 0.0`:
    //    - Ping-pong (`pingPong = 1.0`): same unitary cross-feedback norm -> STILL trips STOP_THRESHOLD!
    //    - Freeze (`freeze = 1.0`): forces `eff_fb = 1.0, eff_in = 0.0` regardless of `feedback = 1.15` -> bounded!
    let mut p_pp = mod_delay::DEFAULTS;
    p_pp[0] = 15.0;
    p_pp[1] = 19.0;
    p_pp[2] = 1.15;
    p_pp[3] = 1.0; // full ping-pong
    p_pp[6] = 0.0;
    p_pp[7] = 20.0;
    p_pp[8] = 20_000.0;
    p_pp[9] = 0.0;
    p_pp[14] = 1.0;
    p_pp[16] = 0.0;
    let r_pp = probe_mod_delay(p_pp, None);
    assert!(
        !r_pp.bounded,
        "ping-pong with fb=1.15 sat=0.0 also trips stop threshold"
    );

    let mut p_frz = p_pp;
    p_frz[13] = 1.0; // freeze = 1.0 -> eff_fb = 1.0, eff_in = 0.0
    let r_frz = probe_mod_delay(p_frz, None);
    assert!(
        r_frz.bounded && r_frz.peak <= 1.0,
        "freeze locks eff_fb=1.0 and stays bounded (peak={})",
        r_frz.peak
    );

    // 3. External `insert` feedback loop (`insertMix = 1.0`, `feedback = 0.90`, `saturation = 0.0`):
    //    - Unity external insert (`gain = 1.0`) -> loop gain 0.90 -> bounded!
    //    - Hot external insert (`gain = 1.5`, effective loop gain `1.35 > 1.0`) with `sat = 0.0` ->
    //      trips STOP_THRESHOLD EVEN THOUGH `feedback` parameter is `< 1.0` (`0.90`)!
    //    - Same hot external insert (`gain = 1.5`) WITH `saturation = 0.15` -> bounded by `fast_tanh`!
    let mut p_ext = mod_delay::DEFAULTS;
    p_ext[0] = 15.0;
    p_ext[1] = 15.0;
    p_ext[2] = 0.90; // sub-unity feedback param!
    p_ext[6] = 0.0;
    p_ext[7] = 20.0;
    p_ext[8] = 20_000.0;
    p_ext[9] = 0.0; // saturation OFF
    p_ext[14] = 1.0;
    p_ext[15] = 1.0; // insertMix = 1.0
    p_ext[16] = 0.0;

    let r_ext_unity = probe_mod_delay(p_ext, Some(1.0));
    let r_ext_hot_nosat = probe_mod_delay(p_ext, Some(1.5));
    let mut p_ext_sat = p_ext;
    p_ext_sat[9] = 0.15;
    let r_ext_hot_sat = probe_mod_delay(p_ext_sat, Some(1.5));
    eprintln!(
        "P21a ext insert (fb=0.90): unity_nosat={:?} hot1.5_nosat={:?} hot1.5_sat0.15={:?}",
        r_ext_unity, r_ext_hot_nosat, r_ext_hot_sat
    );
    assert!(r_ext_unity.bounded);
    assert!(
        !r_ext_hot_nosat.bounded,
        "external insert gain > 1/fb runs away even when feedback < 1.0 if sat == 0"
    );
    assert!(r_ext_hot_sat.bounded && r_ext_hot_sat.peak < 2.0);
}
