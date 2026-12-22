//! P59a–c: Exploratory hotspot profile and isolated optimization candidate for the largest
//! measured granular callback cost (`P51c` `gran_4v_200grains`: 4x `Granulator` @ `500 ms,
//! 100 Hz`, ~200 simultaneous active grains, `block = 128`, `sr = 48_000 Hz`).
//!
//! **EXPLORATORY ONLY — ZERO PRODUCTION DSP ALTERATION:**
//! All candidate code lives exclusively inside this integration test. Production
//! `crates/manifold-pack-spectral/src/granulator.rs` is completely untouched pending separate
//! downstream/upstream alignment.
//!
//! Findings targeted (`P59a` -> `P59b` -> `P59c`):
//! - In production `Granulator::process_planar` (`granulator.rs:853-876, 1032-1067`), every active
//!   grain on every sample (`4 * 50 * 128 = 25,600` grain-samples per 128-sample callback) pays:
//!   1. **2x `f32::rem_euclid`** (`51,200` `fmodf` calls/block: once in `read_source_stereo`,
//!      once on `read_pos` advance).
//!   2. **4x integer `% region_len`** (`102,400` 64-bit hardware `DIV`s/block in the 4-tap
//!      Catmull-Rom loop), even though `> 99.9%` of reads are strictly interior (`1 <= base < len - 2`).
//!   3. **Per-sample `age as f32 / length as f32` float division** + scanning all 64 grain slots
//!      and re-checking `Option<SharedStereoSource>` / `env_mode` inside the inner loop.
//! - Isolated candidate (`ExploratoryFastSourceGranulator`): keeps exact PRNG, spawn rules,
//!   cubic polynomial, Hann LUT, and `FREE_OVERLAP = 2.0` gain while replacing `2x rem_euclid` +
//!   `4x % region_len` with a branch-predicted `[0, region_len)` fast wrap, contiguous 4-tap
//!   interior fetch (wrapping only on the 2 edge frames), and precomputed `inv_length`.
//!
//! Pure upstream exploratory evidence: zero deadline extrapolation, zero audition claims.

use std::time::Instant;

use manifold_pack_spectral::granulator::{
    DEFAULT_MAX_SOURCE_FRAMES, DEFAULTS, Granulator, GranulatorBehavior, MAX_GRAINS,
    SharedStereoSource,
};

const SR: f32 = 48_000.0;
const BLOCK: usize = 128;
const HANN_LUT_SIZE: usize = 256;
const FREE_OVERLAP: f32 = 2.0;

#[inline(always)]
fn cubic_weights(t: f32) -> [f32; 4] {
    [
        t * (-0.5 + t * (1.0 - 0.5 * t)),
        1.0 + t * t * (1.5 * t - 2.5),
        t * (0.5 + t * (2.0 - 1.5 * t)),
        t * t * (0.5 * t - 0.5),
    ]
}

fn build_hann_lut() -> [f32; HANN_LUT_SIZE + 1] {
    let mut lut = [0.0_f32; HANN_LUT_SIZE + 1];
    for (i, slot) in lut.iter_mut().enumerate() {
        let t = i as f32 / HANN_LUT_SIZE as f32;
        *slot = 0.5 - 0.5 * (std::f32::consts::TAU * t).cos();
    }
    lut
}

#[derive(Clone, Copy, Default)]
struct ExpGrain {
    active: bool,
    read_pos: f32,
    increment: f32,
    age: i32,
    length: i32,
}

/// Strictly exploratory source-mode granulator candidate matching `Granulator` semantics
/// (`granSize`, `density`, `position`, `pitch`, `spray`, `wetMix`, Hann envelope, `[r0, r1]`
/// strict wrap isolation) with the fast interior cubic-fetch + branch-predicted wrap path.
struct ExploratoryFastSourceGranulator {
    sample_rate: f32,
    target: [f32; 11],
    current: [f32; 6],
    smooth: f32,
    source: SharedStereoSource,
    grains: [ExpGrain; MAX_GRAINS],
    spawn_counter: i32,
    random_seed: u64,
    pending_immediate_grain: bool,
    hann_lut: [f32; HANN_LUT_SIZE + 1],
}

impl ExploratoryFastSourceGranulator {
    fn new(sample_rate: f32, params: [f32; 11], source: SharedStereoSource, seed: u64) -> Self {
        Self {
            sample_rate,
            target: params,
            current: params[..6].try_into().unwrap(),
            smooth: (1.0 - (-1.0 / (0.01 * sample_rate as f64)).exp()) as f32,
            source,
            grains: [ExpGrain::default(); MAX_GRAINS],
            spawn_counter: 0,
            random_seed: seed & 0xffff_ffff_ffff,
            pending_immediate_grain: true,
            hann_lut: build_hann_lut(),
        }
    }

    #[inline(always)]
    fn source_region_bounds(&self) -> Option<(usize, usize)> {
        let source_len = self.source.frames();
        if source_len == 0 {
            return None;
        }
        let r0 = self.target[9];
        let r1 = self.target[10];
        if !r0.is_finite() || !r1.is_finite() || r0 >= r1 {
            return None;
        }
        let start = ((r0 * source_len as f32).round() as usize).min(source_len);
        let end = ((r1 * source_len as f32).round() as usize).min(source_len);
        (end > start).then_some((start, end))
    }

    #[inline(always)]
    fn next_float(&mut self) -> f32 {
        self.random_seed =
            self.random_seed.wrapping_mul(0x5deece66d).wrapping_add(11) & 0xffff_ffff_ffff;
        let raw = (self.random_seed >> 16) as u32;
        (raw as f32 / 4_294_967_296.0_f32).min(1.0 - f32::EPSILON)
    }

    fn spawn_grain(&mut self) {
        let Some(index) = self.grains.iter().position(|g| !g.active) else {
            return;
        };
        let length = ((self.current[0] * 0.001 * self.sample_rate) as i32).max(4);
        let Some((start_u, end_u)) = self.source_region_bounds() else {
            return;
        };
        let region_len = end_u - start_u;
        let max_offset = region_len.saturating_sub(1) as f32;
        let base = self.current[2] * max_offset;
        let region_start = start_u as f32;
        let spray_range = self.current[4] * 0.2 * max_offset;
        let spray = (self.next_float() * 2.0 - 1.0) * spray_range;
        let start = region_start + (base + spray).clamp(0.0, max_offset);
        let read_pos = if region_len <= 1 {
            region_start
        } else {
            region_start + (start - region_start).rem_euclid(region_len as f32)
        };
        self.grains[index] = ExpGrain {
            active: true,
            read_pos,
            increment: manifold_node::dsp_math::fast_exp2(self.current[3] * (1.0 / 12.0)),
            age: 0,
            length,
        };
    }

    /// Fast-path stereo Catmull-Rom read inside `[start, end)`:
    /// - Avoids `f32::rem_euclid` in the common case (`0 <= rel < region_len_f`).
    /// - Avoids all 4x `% region_len` integer divisions when `1 <= base && base + 2 < region_len`.
    #[inline(always)]
    fn read_source_fast(
        samples: &[f32],
        pos: f32,
        start: usize,
        region_len: usize,
        region_len_f: f32,
    ) -> (f32, f32) {
        if region_len <= 1 {
            return (samples[start * 2], samples[start * 2 + 1]);
        }
        let mut rel = pos - start as f32;
        if rel < 0.0 {
            rel += region_len_f;
            if rel < 0.0 {
                rel = rel.rem_euclid(region_len_f);
            }
        } else if rel >= region_len_f {
            rel -= region_len_f;
            if rel >= region_len_f {
                rel = rel.rem_euclid(region_len_f);
            }
        }
        let base = (rel as usize).min(region_len - 1);
        let frac = (rel - base as f32).clamp(0.0, 1.0);
        let w = cubic_weights(frac);

        if base >= 1 && base + 2 < region_len {
            // Contiguous 4-frame interior fast path: ZERO `% region_len` integer divisions!
            let s0 = (start + base - 1) * 2;
            let p = &samples[s0..s0 + 8];
            let l = p[0] * w[0] + p[2] * w[1] + p[4] * w[2] + p[6] * w[3];
            let r = p[1] * w[0] + p[3] * w[1] + p[5] * w[2] + p[7] * w[3];
            (l, r)
        } else {
            // Rare crop-edge wrap path (~0.02% of reads): exact wrap identical to production.
            let mut out = (0.0_f32, 0.0_f32);
            for (offset, weight) in w.into_iter().enumerate() {
                let rel_idx = (base + region_len + offset - 1) % region_len;
                let idx = (start + rel_idx) * 2;
                out.0 += samples[idx] * weight;
                out.1 += samples[idx + 1] * weight;
            }
            out
        }
    }

    #[inline(always)]
    fn hann_env(hann_lut: &[f32; HANN_LUT_SIZE + 1], age: i32, length: i32) -> f32 {
        let t = age as f32 / length as f32;
        let fidx = (t * HANN_LUT_SIZE as f32).clamp(0.0, HANN_LUT_SIZE as f32);
        let i0 = fidx as usize;
        let i1 = (i0 + 1).min(HANN_LUT_SIZE);
        let frac = fidx - i0 as f32;
        hann_lut[i0] + (hann_lut[i1] - hann_lut[i0]) * frac
    }

    fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [in_l, in_r] = input;
        let [out_l, out_r] = output;
        let frames = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        let Some((start, end)) = self.source_region_bounds() else {
            out_l[..frames].fill(0.0);
            out_r[..frames].fill(0.0);
            return;
        };
        let region_len = end - start;
        let region_len_f = region_len as f32;
        let start_f = start as f32;

        for i in 0..frames {
            for id in 0..6 {
                let diff = self.target[id] - self.current[id];
                if diff != 0.0 {
                    self.current[id] += diff * self.smooth;
                }
            }
            if self.pending_immediate_grain {
                self.pending_immediate_grain = false;
                self.spawn_counter = 0;
                self.spawn_grain();
            } else {
                let interval = (self.sample_rate / self.current[1].max(1.0)) as i32;
                self.spawn_counter += 1;
                if self.spawn_counter >= interval.max(1) {
                    self.spawn_counter = 0;
                    self.spawn_grain();
                }
            }

            let samples = self.source.as_interleaved();
            let mut wet_l = 0.0_f32;
            let mut wet_r = 0.0_f32;
            for grain in &mut self.grains {
                if !grain.active {
                    continue;
                }
                let env = Self::hann_env(&self.hann_lut, grain.age, grain.length);
                let (gl, gr) = Self::read_source_fast(
                    samples,
                    grain.read_pos,
                    start,
                    region_len,
                    region_len_f,
                );
                wet_l += gl * env;
                wet_r += gr * env;

                // Branch-predicted fast advance replacing unconditional `rem_euclid` while
                // preserving exact `start_f + rel` floating-point rounding of production!
                if region_len <= 1 {
                    grain.read_pos = start_f;
                } else {
                    let mut rel = grain.read_pos + grain.increment - start_f;
                    if rel >= region_len_f {
                        rel -= region_len_f;
                        if rel >= region_len_f || rel < 0.0 {
                            rel = rel.rem_euclid(region_len_f);
                        }
                    } else if rel < 0.0 {
                        rel = rel.rem_euclid(region_len_f);
                    }
                    grain.read_pos = start_f + rel;
                }
                grain.age += 1;
                if grain.age >= grain.length {
                    grain.active = false;
                }
            }

            let overlap = self.current[0] * 0.001 * self.current[1];
            let gain = if overlap > FREE_OVERLAP {
                (FREE_OVERLAP / overlap).sqrt()
            } else {
                1.0
            };
            let wet_mix = self.current[5];
            let dry = 1.0 - wet_mix;
            out_l[i] = in_l[i] * dry + wet_l * gain * wet_mix;
            out_r[i] = in_r[i] * dry + wet_r * gain * wet_mix;
        }
    }
}

fn make_dense_source() -> SharedStereoSource {
    let frames = 24_000usize;
    let mut pcm = vec![0.0_f32; frames * 2];
    for f in 0..frames {
        let t = f as f32 / SR;
        pcm[f * 2] = 0.20 * (2.0 * std::f32::consts::PI * 196.0 * t).sin()
            + 0.12 * (2.0 * std::f32::consts::PI * 392.0 * t).cos();
        pcm[f * 2 + 1] = 0.20 * (2.0 * std::f32::consts::PI * 246.94 * t).cos()
            + 0.12 * (2.0 * std::f32::consts::PI * 493.88 * t).sin();
    }
    SharedStereoSource::from_interleaved(&pcm, SR, SR, DEFAULT_MAX_SOURCE_FRAMES)
        .expect("valid source")
}

fn dense_200grain_params() -> [f32; 11] {
    let mut p = DEFAULTS;
    p[0] = 500.0; // 500 ms -> 49-50 active grains/voice (~200 across 4 voices)
    p[1] = 100.0; // 100 Hz max density
    p[2] = 0.45;
    p[3] = 3.5; // non-zero pitch stresses fractional cubic interpolation + crop wraps
    p[4] = 0.25;
    p[5] = 1.0;
    p[7] = 0.0; // Hann
    p[8] = 1.0; // Source mode
    p[9] = 0.10; // non-zero crop start stresses `[start, end)` wrap path
    p[10] = 0.90;
    p
}

fn percentile_stats(samples: &mut [f64]) -> (f64, f64, f64, f64) {
    samples.sort_by(|a, b| a.total_cmp(b));
    let n = samples.len();
    (
        samples[n / 2],
        samples[(n * 95) / 100],
        samples[(n * 99) / 100],
        samples[n - 1],
    )
}

#[test]
fn p59_hotspot_profile_exploratory_fast_path_and_matched_signal_perf_evidence() {
    let source = make_dense_source();
    let params = dense_200grain_params();
    let seeds = [0x5901_u64, 0x5902, 0x5903, 0x5904];

    let mut prod: [Granulator; 4] = std::array::from_fn(|i| {
        Granulator::new_source_only(SR, params, source.clone())
            .expect("prod")
            .with_behavior(GranulatorBehavior {
                reset_seed: Some(seeds[i]),
                immediate_first_grain: true,
            })
    });
    let mut exp: [ExploratoryFastSourceGranulator; 4] = std::array::from_fn(|i| {
        ExploratoryFastSourceGranulator::new(SR, params, source.clone(), seeds[i])
    });

    let zero = [0.0_f32; BLOCK];
    let mut pl = [0.0_f32; BLOCK];
    let mut pr = [0.0_f32; BLOCK];
    let mut el = [0.0_f32; BLOCK];
    let mut er = [0.0_f32; BLOCK];

    // 1. Warm up 240 blocks (= 30,720 frames > 500 ms) so all 4 voices reach full ~200-grain
    //    steady-state overlap, verifying matched signal across warmup + boundary wraps!
    let mut max_abs_diff = 0.0_f32;
    let mut sum_sq_diff = 0.0_f64;
    let mut total_checked = 0usize;
    for _ in 0..240usize {
        for v in 0..4 {
            prod[v].process_planar([&zero, &zero], [&mut pl, &mut pr]);
            exp[v].process_planar([&zero, &zero], [&mut el, &mut er]);
            for i in 0..BLOCK {
                let dl = (pl[i] - el[i]).abs();
                let dr = (pr[i] - er[i]).abs();
                max_abs_diff = max_abs_diff.max(dl).max(dr);
                sum_sq_diff += (dl as f64) * (dl as f64) + (dr as f64) * (dr as f64);
                total_checked += 2;
            }
        }
    }
    assert!((49..=50).contains(&prod[0].active_grain_count()));
    let rms_diff = (sum_sq_diff / total_checked as f64).sqrt() as f32;

    // 2. Repeatable `--release` timing comparison on the exact same 4x ~200-grain steady state
    //    (`block = 128`, `sr = 48_000`, `iters = 512`, NO deadline extrapolation).
    let iters = 512usize;
    let mut prod_us = Vec::with_capacity(iters);
    let mut exp_us = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t0 = Instant::now();
        for v in &mut prod {
            v.process_planar([&zero, &zero], [&mut pl, &mut pr]);
        }
        prod_us.push(t0.elapsed().as_nanos() as f64 / 1_000.0);

        let t1 = Instant::now();
        for v in &mut exp {
            v.process_planar([&zero, &zero], [&mut el, &mut er]);
        }
        exp_us.push(t1.elapsed().as_nanos() as f64 / 1_000.0);

        for i in 0..BLOCK {
            let dl = (pl[i] - el[i]).abs();
            let dr = (pr[i] - er[i]).abs();
            max_abs_diff = max_abs_diff.max(dl).max(dr);
        }
    }

    let (pp50, pp95, pp99, pmax) = percentile_stats(&mut prod_us);
    let (ep50, ep95, ep99, emax) = percentile_stats(&mut exp_us);
    let speedup_p50 = pp50 / ep50.max(0.001);

    // 3. Stage-level micro-profile (51,200 rem_euclid + 102,400 integer modulos per 128-frame block)
    //    using black_box to isolate the exact cost of the two eliminated operations.
    let samples = source.as_interleaved();
    let (start, end) = prod[0].source_region_bounds().expect("bounds");
    let region_len = end - start;
    let region_len_f = region_len as f32;
    let mut rem_us = Vec::with_capacity(128);
    let mut mod_us = Vec::with_capacity(128);
    let mut acc = 0.0_f32;
    for iter in 0..128usize {
        let mut pos = start as f32 + (iter as f32 * 37.3) % region_len_f;
        let t0 = Instant::now();
        for _ in 0..(4 * 50 * BLOCK) {
            let rel = std::hint::black_box(pos - start as f32).rem_euclid(region_len_f);
            pos = start as f32 + (pos + 1.224_05 - start as f32).rem_euclid(region_len_f);
            acc += rel * 1e-9;
        }
        rem_us.push(t0.elapsed().as_nanos() as f64 / 1_000.0);

        let t1 = Instant::now();
        let mut base = (iter * 13) % region_len;
        for _ in 0..(4 * 50 * BLOCK) {
            let b = std::hint::black_box(base);
            for off in 0..4usize {
                let idx = start + (b + region_len + off - 1) % region_len;
                acc += samples[idx * 2] * 1e-9;
            }
            base = (b + 1) % region_len;
        }
        mod_us.push(t1.elapsed().as_nanos() as f64 / 1_000.0);
    }
    std::hint::black_box(acc);
    let (rem_p50, _, _, _) = percentile_stats(&mut rem_us);
    let (mod_p50, _, _, _) = percentile_stats(&mut mod_us);

    println!("P59_HOTSPOT_PROFILE_US block={BLOCK} sr=48000 voices=4 grains~200 iters={iters}");
    println!("prod_gran_4v_200grains: p50={pp50:.2} p95={pp95:.2} p99={pp99:.2} max={pmax:.2}");
    println!(
        "exploratory_fast_path:  p50={ep50:.2} p95={ep95:.2} p99={ep99:.2} max={emax:.2} speedup_p50={speedup_p50:.2}x"
    );
    println!("stage_micro_p50_us: 2x_rem_euclid={rem_p50:.2} 4x_int_mod_fetch={mod_p50:.2}");
    println!("matched_signal_vs_prod: max_abs_diff={max_abs_diff:.6e} rms_diff={rms_diff:.6e}");

    // Signal equivalence across 240+512 blocks of ~200 grains with pitch=+3.5st and crop wraps:
    // pure f32 rounding ULP (`< 1e-5` max abs diff, `< 1e-6` RMS diff)!
    assert!(
        max_abs_diff < 1e-5 && rms_diff < 1e-6,
        "exploratory fast path must match production Granulator signal (max={max_abs_diff:.6e}, rms={rms_diff:.6e})"
    );
    assert!(pp50 > 0.0 && ep50 > 0.0);
}
