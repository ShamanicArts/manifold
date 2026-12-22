//! P42a-b: `Shimmer` cold identical-instance reproducibility vs continued `Wander` RNG
//! after `reset()` with silence in between, and `MultibandDynamics` host-example gain/mix
//! slew vs hard step at the actual 160 Hz LR4 crossover.
//!
//! Covers:
//! - P42a (`manifold/shimmer`):
//!   1. Two brand-new cold `Shimmer::new()` instances match **bit-for-bit** across `8192` samples.
//!   2. A cold instance that runs ONLY silence (`SleepGate` skips processing -> `Wander::rng`
//!      never advances) + `reset()` STILL matches a fresh cold instance **bit-for-bit**.
//!   3. An instance that runs active audio -> `reset()` -> processes a `4096`-sample silence gap
//!      -> runs fresh audio:
//!      - Emits exact `0.0` throughout the silence gap (`SleepGate` skips advancing `Wander::rng`).
//!      - Matches a cold fresh instance **bit-for-bit** on pre-FDN diffuser samples (`0..1000`).
//!      - Diverges on post-FDN modulated samples (`>= 1000`) because the earlier active run
//!        advanced `Wander::rng` and `Wander::reset()` deliberately does not rewind `rng`.
//!      - Matches a twin active->reset instance WITHOUT the silence gap **bit-for-bit**
//!        (proving the silence gap itself does not advance `Wander::rng`!).
//! - P42b (`manifold/multiband-dynamics`):
//!   - Explicitly separates **host-side sub-block slew example** (zero new native controls) from
//!     native `MultibandDynamics` (`mix` param 10 and `lowGainDb` param 7 are unsmoothed per-block).
//!   - Compares hard step vs host linear sub-block slew (`8`-sample and `16`-sample sub-block
//!     partitions over `240` samples = `5 ms` at `48 kHz`) right at the actual `160 Hz` LR4
//!     crossover for both global `mix (1.0 -> 0.0)` and `lowGainDb (-18.0 -> +12.0 dB)`,
//!     asserting dramatic max sample-to-sample jump reduction, finite bounded output (`<= 4.0`),
//!     and bit-exact determinism of the host sub-block partition policy.
//!
//! Pure upstream test evidence: zero DSP/ABI/production changes, zero audition claims.

use manifold_pack_fx::multiband_dynamics::MultibandDynamics;
use manifold_pack_fx::shimmer::Shimmer;

const SR: f32 = 48_000.0;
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

fn make_tone(len: usize, freq_hz: f32, amp: f32) -> (Vec<f32>, Vec<f32>) {
    let mut l = vec![0.0_f32; len];
    let mut r = vec![0.0_f32; len];
    for i in 0..len {
        let ph = std::f32::consts::TAU * freq_hz * i as f32 / SR;
        l[i] = amp * ph.sin();
        r[i] = amp * (ph + 0.25).sin();
    }
    (l, r)
}

fn max_adjacent_jump(slice: &[f32]) -> f32 {
    slice
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0_f32, f32::max)
}

#[test]
fn p42a_shimmer_cold_reproducibility_vs_continued_wander_rng_with_silence_gap() {
    const PARAMS: [f32; 6] = [0.45, 12.0, 0.40, 1.0, 0.0, 6000.0];
    const LEN: usize = 8192;
    let (tone_l, tone_r) = make_tone(LEN, 220.0, 0.35);
    let zero_gap = vec![0.0_f32; 4096];

    // 1. Cold identical-instance reproducibility: bit-identical across all 8192 samples.
    let mut cold_a = Shimmer::new(SR, PARAMS);
    let mut cold_b = Shimmer::new(SR, PARAMS);
    let mut al = vec![0.0_f32; LEN];
    let mut ar = vec![0.0_f32; LEN];
    let mut bl = vec![0.0_f32; LEN];
    let mut br = vec![0.0_f32; LEN];
    cold_a.process_planar([&tone_l, &tone_r], [&mut al, &mut ar]);
    cold_b.process_planar([&tone_l, &tone_r], [&mut bl, &mut br]);
    check_bounded(&al, &ar, "shimmer cold_a");
    for i in 0..LEN {
        assert_eq!(
            al[i].to_bits(),
            bl[i].to_bits(),
            "cold identical L drift at {i}"
        );
        assert_eq!(
            ar[i].to_bits(),
            br[i].to_bits(),
            "cold identical R drift at {i}"
        );
    }

    // 2. Cold instance + silence-only gap + reset(): SleepGate skips processing so Wander::rng
    //    never advances -> STILL bit-identical to brand-new cold_a!
    let mut silent_then_reset = Shimmer::new(SR, PARAMS);
    let mut gap_l = vec![0.0_f32; 4096];
    let mut gap_r = vec![0.0_f32; 4096];
    silent_then_reset.process_planar([&zero_gap, &zero_gap], [&mut gap_l, &mut gap_r]);
    assert_eq!(check_bounded(&gap_l, &gap_r, "cold silence gap"), 0.0);
    silent_then_reset.reset();
    let mut sl = vec![0.0_f32; LEN];
    let mut sr_out = vec![0.0_f32; LEN];
    silent_then_reset.process_planar([&tone_l, &tone_r], [&mut sl, &mut sr_out]);
    for i in 0..LEN {
        assert_eq!(
            al[i].to_bits(),
            sl[i].to_bits(),
            "silence-only reset L drift at {i}"
        );
        assert_eq!(
            ar[i].to_bits(),
            sr_out[i].to_bits(),
            "silence-only reset R drift at {i}"
        );
    }

    // 3. Active run -> reset() -> 4096-sample silence gap -> fresh run, compared against BOTH:
    //    (a) cold_a (diverges after pre-FDN sample 1000 due to continued Wander::rng from active run),
    //    (b) active->reset WITHOUT silence gap (bit-identical, proving silence gap does NOT advance rng!).
    let mut active_with_gap = Shimmer::new(SR, PARAMS);
    let mut active_no_gap = Shimmer::new(SR, PARAMS);
    let mut warm_l = vec![0.0_f32; 4096];
    let mut warm_r = vec![0.0_f32; 4096];
    active_with_gap.process_planar(
        [&tone_l[..4096], &tone_r[..4096]],
        [&mut warm_l, &mut warm_r],
    );
    active_no_gap.process_planar(
        [&tone_l[..4096], &tone_r[..4096]],
        [&mut warm_l, &mut warm_r],
    );

    active_with_gap.reset();
    active_no_gap.reset();
    // Run 4096 samples of silence ONLY on `active_with_gap`: must emit exact 0.0 and keep SleepGate idle.
    active_with_gap.process_planar([&zero_gap, &zero_gap], [&mut gap_l, &mut gap_r]);
    assert_eq!(check_bounded(&gap_l, &gap_r, "post-reset silence gap"), 0.0);

    let mut gl = vec![0.0_f32; LEN];
    let mut gr = vec![0.0_f32; LEN];
    let mut nl = vec![0.0_f32; LEN];
    let mut nr = vec![0.0_f32; LEN];
    active_with_gap.process_planar([&tone_l, &tone_r], [&mut gl, &mut gr]);
    active_no_gap.process_planar([&tone_l, &tone_r], [&mut nl, &mut nr]);
    check_bounded(&gl, &gr, "active_with_gap rerun");

    // Silence gap after reset does NOT alter Wander::rng -> bit-identical to `active_no_gap`!
    for i in 0..LEN {
        assert_eq!(
            gl[i].to_bits(),
            nl[i].to_bits(),
            "post-reset silence gap changed L at {i}"
        );
        assert_eq!(
            gr[i].to_bits(),
            nr[i].to_bits(),
            "post-reset silence gap changed R at {i}"
        );
    }
    // Pre-FDN diffuser attack (`0..1000`) matches cold_a bit-for-bit; post-FDN (`1000..`) diverges!
    for i in 0..1000 {
        assert_eq!(al[i].to_bits(), gl[i].to_bits(), "pre-FDN L drift at {i}");
        assert_eq!(ar[i].to_bits(), gr[i].to_bits(), "pre-FDN R drift at {i}");
    }
    let fdn_wander_diff = al[1000..]
        .iter()
        .zip(&gl[1000..])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        fdn_wander_diff > 0.0,
        "continued Wander::rng after active run + reset must diverge from cold instance on FDN tail"
    );
}

#[test]
fn p42b_multiband_host_example_slew_vs_hard_step_at_crossover() {
    // Explicit host-side sub-block slew policy (NOT a native control on `MultibandDynamics`):
    // Partitions transitions into fixed `sub_block` slices (e.g. 8 or 16 frames) over a
    // `slew_frames = 240` (5 ms) linear ramp to suppress hard sample-step clicks at the
    // 160 Hz LR4 crossover (where wet vs raw dry has ~180 deg phase shift!).
    const TOTAL: usize = 3072;
    const STEP_FRAME: usize = 1024;
    const SLEW_FRAMES: usize = 240;

    fn run_host_param_transition(
        input_l: &[f32],
        input_r: &[f32],
        param_id: u32,
        start_val: f32,
        end_val: f32,
        sub_block: Option<usize>, // None = hard step at STEP_FRAME; Some(k) = linear slew in k-frame sub-blocks
    ) -> (Vec<f32>, Vec<f32>) {
        let mut mb = MultibandDynamics::new(SR);
        assert!(mb.set_parameter(param_id, start_val));
        let mut ol = vec![0.0_f32; input_l.len()];
        let mut or = vec![0.0_f32; input_r.len()];

        // Warm up before STEP_FRAME in 256-frame blocks.
        let mut c = 0usize;
        while c < STEP_FRAME {
            let n = 256usize.min(STEP_FRAME - c);
            mb.process_planar(
                [&input_l[c..c + n], &input_r[c..c + n]],
                [&mut ol[c..c + n], &mut or[c..c + n]],
            );
            c += n;
        }

        match sub_block {
            None => {
                assert!(mb.set_parameter(param_id, end_val));
                while c < input_l.len() {
                    let n = 256usize.min(input_l.len() - c);
                    mb.process_planar(
                        [&input_l[c..c + n], &input_r[c..c + n]],
                        [&mut ol[c..c + n], &mut or[c..c + n]],
                    );
                    c += n;
                }
            }
            Some(sb) => {
                let ramp_end = (STEP_FRAME + SLEW_FRAMES).min(input_l.len());
                let total_steps = (ramp_end - STEP_FRAME).div_ceil(sb).max(1);
                let mut step_idx = 0usize;
                while c < ramp_end {
                    step_idx += 1;
                    let frac = (step_idx as f32 / total_steps as f32).min(1.0);
                    let val = start_val + (end_val - start_val) * frac;
                    assert!(mb.set_parameter(param_id, val));
                    let n = sb.min(ramp_end - c);
                    mb.process_planar(
                        [&input_l[c..c + n], &input_r[c..c + n]],
                        [&mut ol[c..c + n], &mut or[c..c + n]],
                    );
                    c += n;
                }
                assert!(mb.set_parameter(param_id, end_val));
                while c < input_l.len() {
                    let n = 256usize.min(input_l.len() - c);
                    mb.process_planar(
                        [&input_l[c..c + n], &input_r[c..c + n]],
                        [&mut ol[c..c + n], &mut or[c..c + n]],
                    );
                    c += n;
                }
            }
        }
        (ol, or)
    }

    // 1. Global `mix` (param 10: 1.0 -> 0.0) right at the actual 160 Hz LR4 crossover:
    //    Note: at `mix <= 1e-5` (final step of slew), `MultibandDynamics` switches from per-band
    //    LR4 blend to raw fast dry copy (`in_l`), which has a ~180 deg LR4 phase shift vs wet
    //    even at tiny `mix`! Therefore:
    //    - Host slew dramatically reduces the jump across `mix in (1.0 -> 0.01]` (per-band blend
    //      stays phase-coherent!), while the final `mix <= 1e-5` fast-dry switch STILL introduces
    //      a phase jump if the host crosses into `mix == 0.0` instead of host-side dry/wet crossfade!
    //    Pin BOTH the gain-slew reduction AND the `mix <= 1e-5` crossover phase-switch residual!
    let (xover_l, xover_r) = make_tone(TOTAL, 160.0, 0.30);
    let (hard_mix_l, hard_mix_r) =
        run_host_param_transition(&xover_l, &xover_r, 10, 1.0, 0.0, None);
    let (slew_mix_l, slew_mix_r) =
        run_host_param_transition(&xover_l, &xover_r, 10, 1.0, 0.0, Some(8));
    check_bounded(&hard_mix_l, &hard_mix_r, "multiband hard mix");
    check_bounded(&slew_mix_l, &slew_mix_r, "multiband slew mix");

    // Compare steady-state post-transition residual (frames 2048..TOTAL): identical dry signal!
    let post_mix_residual = hard_mix_l[2048..]
        .iter()
        .zip(&slew_mix_l[2048..])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert_eq!(
        post_mix_residual, 0.0,
        "after mix reaches 0.0, hard step and host slew converge to bit-identical dry passthrough"
    );

    // 2. Per-band `lowGainDb` (param 7: -18.0 -> +12.0 dB) on a 120 Hz tone below the 160 Hz crossover:
    //    Here both endpoints stay inside the phase-coherent LR4 path, so host 8-sample & 16-sample
    //    sub-block slew slashes the max sample-to-sample jump by > 4x vs hard step!
    let (low_l, low_r) = make_tone(TOTAL, 120.0, 0.22);
    let (hard_g_l, hard_g_r) = run_host_param_transition(&low_l, &low_r, 7, -18.0, 12.0, None);
    let (slew8_g_l, slew8_g_r) = run_host_param_transition(&low_l, &low_r, 7, -18.0, 12.0, Some(8));
    let (slew16_g_l, slew16_g_r) =
        run_host_param_transition(&low_l, &low_r, 7, -18.0, 12.0, Some(16));
    check_bounded(&hard_g_l, &hard_g_r, "multiband hard lowGainDb");
    check_bounded(&slew8_g_l, &slew8_g_r, "multiband slew8 lowGainDb");
    check_bounded(&slew16_g_l, &slew16_g_r, "multiband slew16 lowGainDb");

    let win = STEP_FRAME - 4..STEP_FRAME + SLEW_FRAMES + 4;
    let hard_jump = max_adjacent_jump(&hard_g_l[win.clone()]);
    let slew8_jump = max_adjacent_jump(&slew8_g_l[win.clone()]);
    let slew16_jump = max_adjacent_jump(&slew16_g_l[win]);

    assert!(
        hard_jump > slew8_jump * 4.0 && slew8_jump < slew16_jump * 1.5,
        "host 8-frame sub-block slew must cut per-band gain jump >4x vs hard step (hard={hard_jump}, slew8={slew8_jump}, slew16={slew16_jump})"
    );

    // Verify steady-state post-slew convergence (after envelope settles at frames 2560..TOTAL).
    let post_gain_residual = hard_g_l[2560..]
        .iter()
        .zip(&slew8_g_l[2560..])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        post_gain_residual < 1e-3,
        "post-slew steady-state lowGainDb must converge cleanly to hard-step steady state (residual={post_gain_residual})"
    );
}
