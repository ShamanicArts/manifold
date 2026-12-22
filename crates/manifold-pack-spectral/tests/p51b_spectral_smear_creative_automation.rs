//! P51b: Existing creative spectral effect (`manifold/spectral-smear`) musically useful
//! automation example (`smear`, `morph`, `loopMs`, `decay`, `freeze`, `mix`) with explicit
//! `latency_samples()`, bounded offline tail decay, and clean `reset()` expectations.
//!
//! Pure upstream example/test evidence: zero DSP/ABI/production changes, bounded offline stop
//! limit (`OFFLINE_STOP_PEAK = 4.0`), zero audition claims.

use manifold_pack_spectral::spectral_smear::{DEFAULTS, SpectralSmear};

const SR: f32 = 48_000.0;
const BLOCK: usize = 256;
const OFFLINE_STOP_PEAK: f32 = 4.0;

fn check_bounded(l: &[f32], r: &[f32], ctx: &str) -> f32 {
    let mut peak = 0.0_f32;
    for &s in l.iter().chain(r.iter()) {
        assert!(s.is_finite(), "non-finite sample in {ctx}");
        let a = s.abs();
        assert!(
            a <= OFFLINE_STOP_PEAK,
            "stop ceiling breached in {ctx}: {a}"
        );
        peak = peak.max(a);
    }
    peak
}

fn rms_stereo(l: &[f32], r: &[f32]) -> f32 {
    let n = l.len().min(r.len()).max(1);
    let sum: f64 = l[..n]
        .iter()
        .zip(&r[..n])
        .map(|(&a, &b)| (a as f64) * (a as f64) + (b as f64) * (b as f64))
        .sum();
    (sum / (2.0 * n as f64)).sqrt() as f32
}

#[test]
fn p51b_spectral_smear_creative_automation_tail_and_reset_example() {
    // Musical creative automation arc over a 2-chord harmonic pad input (0..1.0 s),
    // followed by a frozen spectral sustain wash (1.0..1.5 s), then unfreeze & tail decay (1.5..3.0 s):
    // - Param 0 `smear`:  0.15 -> 0.85 (increasing spectral blur)
    // - Param 1 `morph`:  0.0  -> 1.0  (crossfade from rhythmic micro-loop to phase-locked spectral wash)
    // - Param 2 `loopMs`: 45.0 -> 90.0 (micro-loop length)
    // - Param 3 `decay`:  0.82         (long wash feedback, < 0.99 ceiling)
    // - Param 4 `mix`:    1.0          (full wet audition of automated spectral texture)
    // - Param 5 `freeze`: 0.0 -> 1.0 at 1.0 s -> 0.0 at 1.5 s
    let mut smear = SpectralSmear::new(SR, DEFAULTS);
    let latency = smear.latency_samples();
    assert_eq!(
        latency, 0,
        "SpectralSmear reports 0 declared dry/micro-loop latency (see p17a for 2048-sample FFT spectral onset)"
    );
    assert!(smear.set_parameter(3, 0.82));
    assert!(smear.set_parameter(4, 1.0));

    let zero = [0.0_f32; BLOCK];
    let mut in_l = [0.0_f32; BLOCK];
    let mut in_r = [0.0_f32; BLOCK];
    let mut out_l = [0.0_f32; BLOCK];
    let mut out_r = [0.0_f32; BLOCK];

    // Stage 1 (0..1.0 s = 188 blocks): harmonic input while sweeping smear 0.15->0.85, morph 0->1, loopMs 45->90.
    let mut stage1_peak = 0.0_f32;
    for b in 0..188usize {
        let frac = b as f32 / 187.0;
        assert!(smear.set_parameter(0, 0.15 + 0.70 * frac));
        assert!(smear.set_parameter(1, frac));
        assert!(smear.set_parameter(2, 45.0 + 45.0 * frac));
        for i in 0..BLOCK {
            let t = (b * BLOCK + i) as f32 / SR;
            let f1 = if b < 94 { 220.0 } else { 261.63 };
            let f2 = if b < 94 { 329.63 } else { 392.00 };
            in_l[i] = 0.22 * (std::f32::consts::TAU * f1 * t).sin()
                + 0.15 * (std::f32::consts::TAU * f2 * t).sin();
            in_r[i] = 0.22 * (std::f32::consts::TAU * f1 * t).cos()
                + 0.15 * (std::f32::consts::TAU * f2 * t).sin();
        }
        smear.process_planar(
            &[&in_l[..], &in_r[..]],
            None,
            None,
            None,
            &mut [&mut out_l[..], &mut out_r[..]],
        );
        stage1_peak = stage1_peak.max(check_bounded(&out_l, &out_r, "p51b stage1 automation"));
    }
    assert!(
        stage1_peak > 0.05,
        "stage 1 automated wash must produce audible bounded output"
    );

    // Stage 2 (1.0..1.5 s = 94 blocks): engage `freeze = 1.0` with silent input -> holds frozen spectral wash!
    assert!(smear.set_parameter(5, 1.0));
    let mut frozen_tail_rms = 0.0_f32;
    for b in 0..94usize {
        smear.process_planar(
            &[&zero[..], &zero[..]],
            None,
            None,
            None,
            &mut [&mut out_l[..], &mut out_r[..]],
        );
        check_bounded(&out_l, &out_r, "p51b frozen wash");
        if b == 93 {
            frozen_tail_rms = rms_stereo(&out_l, &out_r);
        }
    }
    assert!(
        frozen_tail_rms > 0.01,
        "frozen spectral wash must sustain energy on zero input (rms={frozen_tail_rms})"
    );

    // Stage 3 (1.5..3.0 s = 282 blocks): release `freeze = 0.0` + reduce `decay = 0.40` -> clean tail decay!
    assert!(smear.set_parameter(5, 0.0));
    assert!(smear.set_parameter(3, 0.40));
    let mut post_decay_rms = 0.0_f32;
    for b in 0..282usize {
        smear.process_planar(
            &[&zero[..], &zero[..]],
            None,
            None,
            None,
            &mut [&mut out_l[..], &mut out_r[..]],
        );
        check_bounded(&out_l, &out_r, "p51b unfreeze decay");
        if b == 281 {
            post_decay_rms = rms_stereo(&out_l, &out_r);
        }
    }
    assert!(
        post_decay_rms < frozen_tail_rms * 0.25,
        "unfreezing and lowering decay must decay tail cleanly (frozen={frozen_tail_rms}, decayed={post_decay_rms})"
    );

    // Stage 4: `reset()` clears all FFT/overlap/micro-loop buffers -> exact 0.0 silence immediately!
    smear.reset();
    for _ in 0..8 {
        smear.process_planar(
            &[&zero[..], &zero[..]],
            None,
            None,
            None,
            &mut [&mut out_l[..], &mut out_r[..]],
        );
        assert_eq!(
            check_bounded(&out_l, &out_r, "p51b post-reset silence"),
            0.0,
            "SpectralSmear::reset() must clear all residual buffers to exact 0.0"
        );
    }
}
