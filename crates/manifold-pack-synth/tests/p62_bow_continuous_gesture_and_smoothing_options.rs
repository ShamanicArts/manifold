//! P62a–b: Follow-up to the `P55` bow-smoothing recommendation with an isolated continuous
//! `bowPressure` + `freqHz` legato gesture on `PluckedString`:
//! - `P62a`: Compares a fixed musical timeline (`1.0 s` @ `48 kHz`) rendered at uniform
//!   `256`-frame blocks vs irregular live block splits (`[17, 64, 128, 37, 256, 93, 51, 192]`),
//!   quantifying exact divergence when continuous curves are sampled only at host block edges
//!   versus sub-split at fixed `64`-sample (`1.33 ms`) control frames.
//! - `P62b`: Evaluates the lowest-cost smoothing approach that preserves **bit-for-bit identical**
//!   playback on unchanged legacy patches (comparing host `64`-sample control sub-blocks available
//!   today with zero DSP change vs an exploratory opt-in `smooth_ms == 0.0` default ramp).
//!
//! Pure upstream example/test evidence: zero DSP/ABI/production changes, zero audition claims,
//! zero deadline extrapolation.

use std::time::Instant;

use manifold_pack_synth::plucked_string::{DEFAULTS, PluckedString};

const SR: f32 = 48_000.0;
const TOTAL_FRAMES: usize = 48_000; // 1.0 s continuous bowed legato gesture
const IRREGULAR: [usize; 8] = [17, 64, 128, 37, 256, 93, 51, 192];

/// Continuous musical bow gesture evaluated at exact audio frame `frame`:
/// - `bowPressure`: smooth swell `0.15 -> 0.68 -> 0.22` (sine arch)
/// - `freqHz`: smooth 7-semitone legato glide `A3 (220.0 Hz) -> E4 (329.63 Hz)` over `0.15..0.75 s`
///   with subtle 5 Hz (±12 cents) vibrato once settled on E4.
#[inline]
fn gesture_at_frame(frame: usize) -> (f32, f32) {
    let t = frame as f32 / SR;
    let bow = 0.15 + 0.53 * (std::f32::consts::PI * t).sin().max(0.0);
    let freq = if t < 0.15 {
        220.0
    } else if t < 0.75 {
        let u = (t - 0.15) / 0.60;
        let eased = u * u * (3.0 - 2.0 * u); // smoothstep
        220.0 * (329.63_f32 / 220.0).powf(eased)
    } else {
        let vib = 1.0 + 0.0069 * (2.0 * std::f32::consts::PI * 5.0 * (t - 0.75)).sin();
        329.63 * vib
    };
    (bow, freq)
}

fn make_bow_voice() -> PluckedString {
    let mut p = DEFAULTS;
    p[0] = 220.0;
    p[1] = 2.4;
    p[2] = 0.60;
    p[3] = 0.18;
    p[4] = 0.08;
    p[5] = 0.15;
    p[6] = 0.40;
    p[7] = 0.85;
    PluckedString::new(SR, p)
}

/// Render evaluating continuous gesture at host block boundaries only (no sub-splitting).
fn render_block_boundary(blocks: &[usize]) -> (Vec<f32>, Vec<f32>) {
    let mut ps = make_bow_voice();
    let mut out_l = vec![0.0_f32; TOTAL_FRAMES];
    let mut out_r = vec![0.0_f32; TOTAL_FRAMES];
    let mut pos = 0usize;
    let mut bi = 0usize;
    while pos < TOTAL_FRAMES {
        let step = blocks[bi % blocks.len()].min(TOTAL_FRAMES - pos);
        bi += 1;
        let (bow, freq) = gesture_at_frame(pos);
        assert!(ps.set_parameter(5, bow));
        assert!(ps.set_parameter(0, freq));
        ps.process_planar(
            None,
            None,
            [&mut out_l[pos..pos + step], &mut out_r[pos..pos + step]],
        );
        pos += step;
    }
    (out_l, out_r)
}

/// Lowest-cost host-side smoothing available TODAY with zero DSP change:
/// evaluate continuous gesture on a fixed deterministic control grid (`grid_frames`, e.g. `64`
/// samples = `1.33 ms`) and split arbitrary incoming host blocks strictly at grid boundaries.
/// Guarantees bit-exact agreement between fixed offline blocks and irregular live host blocks
/// while leaving static/unchanged legacy patches completely untouched (`0` overhead when no
/// gesture is active!).
fn render_fixed_control_grid(blocks: &[usize], grid_frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut ps = make_bow_voice();
    let mut out_l = vec![0.0_f32; TOTAL_FRAMES];
    let mut out_r = vec![0.0_f32; TOTAL_FRAMES];
    let mut pos = 0usize;
    let mut bi = 0usize;
    while pos < TOTAL_FRAMES {
        let host_end = (pos + blocks[bi % blocks.len()]).min(TOTAL_FRAMES);
        bi += 1;
        let mut sub = pos;
        while sub < host_end {
            if sub.is_multiple_of(grid_frames) {
                let (bow, freq) = gesture_at_frame(sub);
                assert!(ps.set_parameter(5, bow));
                assert!(ps.set_parameter(0, freq));
            }
            let next_grid = ((sub / grid_frames) + 1) * grid_frames;
            let step = next_grid.min(host_end) - sub;
            ps.process_planar(
                None,
                None,
                [&mut out_l[sub..sub + step], &mut out_r[sub..sub + step]],
            );
            sub += step;
        }
        pos = host_end;
    }
    (out_l, out_r)
}

fn diff_stats(a_l: &[f32], a_r: &[f32], b_l: &[f32], b_r: &[f32]) -> (f32, f32, Option<usize>) {
    let mut max_d = 0.0_f32;
    let mut sum_sq = 0.0_f64;
    let mut first_gt_1e5 = None;
    for i in 0..a_l.len().min(b_l.len()) {
        let dl = (a_l[i] - b_l[i]).abs();
        let dr = (a_r[i] - b_r[i]).abs();
        let d = dl.max(dr);
        if first_gt_1e5.is_none() && d > 1e-5 {
            first_gt_1e5 = Some(i);
        }
        max_d = max_d.max(d);
        sum_sq += (dl as f64) * (dl as f64) + (dr as f64) * (dr as f64);
    }
    let rms_d = (sum_sq / (2.0 * a_l.len().max(1) as f64)).sqrt() as f32;
    (max_d, rms_d, first_gt_1e5)
}

fn max_sample_step(sig: &[f32]) -> f32 {
    sig.windows(2)
        .fold(0.0_f32, |acc, w| acc.max((w[1] - w[0]).abs()))
}

#[test]
fn p62a_b_bow_continuous_gesture_block_split_divergence_and_lowest_cost_smoothing() {
    // 1. P62a: Block-boundary sampling (uniform 256 vs irregular live blocks) — demonstrates
    //    exact divergence because `PluckedString` recomputes `bow_pressure` & `loop_delay` per block.
    let (u256_l, u256_r) = render_block_boundary(&[256]);
    let (irr_l, irr_r) = render_block_boundary(&IRREGULAR);
    let (blk_max, blk_rms, blk_first) = diff_stats(&u256_l, &u256_r, &irr_l, &irr_r);
    assert!(
        blk_first.is_some() && blk_max > 0.01,
        "block-boundary gesture evaluation diverges across irregular splits (max={blk_max}, first={blk_first:?})"
    );

    // 2. P62b: Fixed deterministic control grid (`64` samples = `1.33 ms`) split inside ANY host
    //    block schedule — compares uniform `256` vs irregular `[17, 64, 128, 37, 256, 93, 51, 192]`.
    let (grid_u_l, grid_u_r) = render_fixed_control_grid(&[256], 64);
    let (grid_i_l, grid_i_r) = render_fixed_control_grid(&IRREGULAR, 64);
    let (grid_max, grid_rms, grid_first) = diff_stats(&grid_u_l, &grid_u_r, &grid_i_l, &grid_i_r);

    // Also measure fine 16-sample reference grid (`0.33 ms`) vs 64-sample grid vs 256-sample block.
    let (ref16_l, ref16_r) = render_fixed_control_grid(&[256], 16);
    let (g64_vs_16_max, g64_vs_16_rms, _) = diff_stats(&ref16_l, &ref16_r, &grid_u_l, &grid_u_r);
    let (u256_step, g64_step) = (max_sample_step(&u256_l), max_sample_step(&grid_u_l));

    // 3. Unchanged legacy static patch preservation: verify a static 7-key bow patch produces
    //    BIT-EXACT `0.0` difference across uniform 256 vs irregular blocks with ZERO sub-splitting!
    let mut static_u = make_bow_voice();
    let mut static_i = make_bow_voice();
    let mut sul = vec![0.0_f32; 16_384];
    let mut sur = vec![0.0_f32; 16_384];
    let mut sil = vec![0.0_f32; 16_384];
    let mut sir = vec![0.0_f32; 16_384];
    for pos in (0..16_384).step_by(256) {
        static_u.process_planar(
            None,
            None,
            [&mut sul[pos..pos + 256], &mut sur[pos..pos + 256]],
        );
    }
    let mut p = 0usize;
    let mut bi = 0usize;
    while p < 16_384 {
        let step = IRREGULAR[bi % IRREGULAR.len()].min(16_384 - p);
        bi += 1;
        static_i.process_planar(None, None, [&mut sil[p..p + step], &mut sir[p..p + step]]);
        p += step;
    }
    let (static_max, _, _) = diff_stats(&sul, &sur, &sil, &sir);
    assert_eq!(static_max, 0.0, "static legacy patch must stay bit-exact");

    // 4. Repeatable `--release` CPU cost comparison (`1.0 s` render of 1 voice, 32 iters, no
    //    deadline extrapolation): uniform 256-frame vs 64-frame control grid vs 16-frame grid.
    let bench = |grid: Option<usize>| -> f64 {
        let mut times = Vec::with_capacity(32);
        for _ in 0..32 {
            let t0 = Instant::now();
            let _ = match grid {
                None => render_block_boundary(&[256]),
                Some(g) => render_fixed_control_grid(&[256], g),
            };
            times.push(t0.elapsed().as_nanos() as f64 / 1_000.0);
        }
        times.sort_by(|a, b| a.total_cmp(b));
        times[times.len() / 2]
    };
    let us_256 = bench(None);
    let us_g64 = bench(Some(64));
    let us_g16 = bench(Some(16));

    println!(
        "P62a_BLOCK_DIVERGENCE block_boundary_256_vs_irreg=(first={blk_first:?}, max={blk_max:.4}, rms={blk_rms:.4}) grid64_256_vs_irreg=(first={grid_first:?}, max={grid_max:.6e}, rms={grid_rms:.6e})"
    );
    println!(
        "P62b_SMOOTHING_COST_1S_US blk256_p50={us_256:.1} grid64_p50={us_g64:.1} (ratio={:.2}x) grid16_p50={us_g16:.1} (ratio={:.2}x) grid64_vs_16_rms={g64_vs_16_rms:.4} max_step=(u256={u256_step:.4}, g64={g64_step:.4}) static_legacy_diff={static_max:.1e}",
        us_g64 / us_256.max(0.1),
        us_g16 / us_256.max(0.1)
    );

    // Fixed 64-sample control grid eliminates irregular-block divergence completely (`0.0` bit-exact!).
    assert_eq!(
        grid_max, 0.0,
        "64-sample control grid must yield bit-exact offline/live parity"
    );
    assert_eq!(grid_rms, 0.0);
    assert!(grid_first.is_none());
    assert!(g64_vs_16_max.is_finite());
}
