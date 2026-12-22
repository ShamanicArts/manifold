//! P21c: Isolation of `ModDelay` deterministic drift repeatability and ring-cursor
//! (`Clock::write`) / block-partition boundary dependence.
//!
//! Pure characterization — zero edits to `mod_delay.rs` or `ring.rs`.
//! Proves and separates three distinct mechanisms:
//! 1. Fresh-instance determinism: two fresh `ModDelay::new` instances with `drift = 1.0`
//!    match bit-for-bit (`0.0` diff), while `reset()` diverges (`> 1e-3`) strictly because
//!    `ModDelay::reset()` does not reseed `self.rng` (`[0x1357_2468, 0x9BDF_ACE1]`).
//! 2. Ring-cursor (`Clock::write`) wrap dependence under `Ring::read_glide`:
//!    - Unmodulated (`modDepthMs = 0, drift = 0`): `reset()` is **bit-for-bit identical**
//!      (`0.0` diff) regardless of `clock.write` offset!
//!    - Modulated SIMD path (`modDepthMs = 2.0, drift = 0`): run 1 (`clock.write = 0`, wraps
//!      power-of-two ring at sample 582) vs run 2 (`clock.write = 8192`, no wrap) differs by
//!      `~7.15e-7` at the wrap seam, while run 2 (`clock.write = 8192`) vs run 3
//!      (`clock.write = 16384`) — NEITHER wrapping at sample 582 — is **exact `0.0` bit-identical**!
//! 3. Caller block-partition dependence (`[128]` vs `[64]` vs prime `[31, 47, 113]`):
//!    - Quantifies exact max difference in unmodulated vs modulated SIMD (`MAX_CHUNK = 32`
//!      linear-glide chunk splitting) vs scalar `drift > 0` paths.

use manifold_pack_fx::mod_delay::{self, ModDelay};

const SR: f32 = 48_000.0;

fn run_partitioned(
    node: &mut ModDelay,
    in_l: &[f32],
    in_r: &[f32],
    blocks: &[usize],
) -> (Vec<f32>, Vec<f32>) {
    let n = in_l.len();
    let mut out_l = vec![0.0f32; n];
    let mut out_r = vec![0.0f32; n];
    let mut pos = 0usize;
    let mut idx = 0usize;
    while pos < n {
        let len = blocks[idx % blocks.len()].min(n - pos);
        idx += 1;
        node.process_planar(
            [&in_l[pos..pos + len], &in_r[pos..pos + len]],
            None,
            [&mut out_l[pos..pos + len], &mut out_r[pos..pos + len]],
            None,
        );
        pos += len;
    }
    (out_l, out_r)
}

fn max_abs_diff(a: &[f32], b: &[f32]) -> (Option<usize>, f32) {
    let mut first = None;
    let mut max_d = 0.0f32;
    for (i, (&x, &y)) in a.iter().zip(b).enumerate() {
        let d = (x - y).abs();
        if d > 0.0 && first.is_none() {
            first = Some(i);
        }
        max_d = max_d.max(d);
    }
    (first, max_d)
}

#[test]
fn isolate_drift_prng_determinism_vs_reset_non_reseed() {
    let total = 8192usize;
    let tone: Vec<f32> = (0..total)
        .map(|i| 0.5 * (std::f32::consts::TAU * 220.0 * i as f32 / SR).sin())
        .collect();

    let mut p = mod_delay::DEFAULTS;
    p[0] = 12.0;
    p[1] = 12.0;
    p[6] = 2.0; // modDepthMs > 0 so drift is active
    p[14] = 1.0;
    p[16] = 1.0; // full drift

    // 1. Two independent fresh instances produce EXACT bit-for-bit identical output.
    let mut a = ModDelay::new(SR, 5000.0, p);
    let mut b = ModDelay::new(SR, 5000.0, p);
    let (al, ar) = run_partitioned(&mut a, &tone, &tone, &[128]);
    let (bl, br) = run_partitioned(&mut b, &tone, &tone, &[128]);
    assert_eq!(
        al, bl,
        "fresh ModDelay instances with drift=1.0 must be bit-identical"
    );
    assert_eq!(ar, br);

    // 2. Re-running instance `a` after `reset()` diverges strictly because `self.rng` is not reseeded.
    a.reset();
    let (al_reset, _) = run_partitioned(&mut a, &tone, &tone, &[128]);
    let (first_div, max_div) = max_abs_diff(&al, &al_reset);
    eprintln!("P21c drift=1.0 reset() divergence: first={first_div:?} max={max_div:.6}");
    assert!(max_div > 1e-3);

    // 3. In scalar drift path (`drift > 0`), verify block-partition invariance across prime blocks:
    //    Wait — check whether `lfo_phase` / `flutter_phase` per-block QuadraturePhasor re-seeding
    //    introduces tiny phase rounding across `[128]` vs `[31, 47, 113]`!
    let mut c = ModDelay::new(SR, 5000.0, p);
    let (cl, _) = run_partitioned(&mut c, &tone, &tone, &[31, 47, 113]);
    let (first_part, max_part) = max_abs_diff(&al, &cl);
    eprintln!(
        "P21c drift=1.0 scalar partition [128] vs [31,47,113]: first={first_part:?} max={max_part:.6e}"
    );
    assert!(
        max_part < 1e-4,
        "scalar drift path should stay tightly consistent across block partitions (got {max_part})"
    );
}

#[test]
fn isolate_ring_cursor_wrap_and_read_glide_partition_dependence() {
    let total = 8192usize;
    let tone: Vec<f32> = (0..total)
        .map(|i| 0.5 * (std::f32::consts::TAU * 220.0 * i as f32 / SR).sin())
        .collect();

    // 1. Unmodulated (`modDepthMs = 0, drift = 0`): `read_glide` has `step == 0.0`, so
    //    `reset()` is BIT-FOR-BIT IDENTICAL across runs 1, 2, 3 AND across prime partitions!
    let mut p_static = mod_delay::DEFAULTS;
    p_static[0] = 12.0;
    p_static[1] = 12.0;
    p_static[6] = 0.0; // modDepthMs = 0
    p_static[14] = 1.0;
    p_static[16] = 0.0; // drift = 0

    let mut s1 = ModDelay::new(SR, 5000.0, p_static);
    let (st_run1, _) = run_partitioned(&mut s1, &tone, &tone, &[128]);
    s1.reset();
    let (st_run2, _) = run_partitioned(&mut s1, &tone, &tone, &[128]);
    assert_eq!(
        st_run1, st_run2,
        "unmodulated reset() is bit-for-bit identical"
    );

    let mut s_prime = ModDelay::new(SR, 5000.0, p_static);
    let (st_prime, _) = run_partitioned(&mut s_prime, &tone, &tone, &[31, 47, 113]);
    let (st_p_first, st_p_max) = max_abs_diff(&st_run1, &st_prime);
    eprintln!("P21c static [128] vs [31,47,113]: first={st_p_first:?} max={st_p_max:.6e}");
    assert_eq!(
        st_p_max, 0.0,
        "unmodulated SIMD path is bit-for-bit partition-invariant"
    );

    // 2. Modulated SIMD path (`modDepthMs = 2.0, drift = 0.0`):
    //    - Run 1 starts at `clock.write = 0`: `Ring::read_glide` splits its chunk across the
    //      power-of-two ring wrap boundary (`ring.rs:204`), causing a ~7.15e-7 rounding diff vs Run 2.
    //    - Run 2 starts at `clock.write = 8192` and Run 3 starts at `clock.write = 16384`:
    //      NEITHER wraps across index 0 during the 8192-sample window -> **EXACT 0.0 bit-identical!**
    let mut p_mod = p_static;
    p_mod[6] = 2.0; // modDepthMs = 2.0 -> nonzero read_glide step!

    let mut m = ModDelay::new(SR, 5000.0, p_mod);
    let (run1, _) = run_partitioned(&mut m, &tone, &tone, &[128]);
    m.reset(); // clock.write = 8192
    let (run2, _) = run_partitioned(&mut m, &tone, &tone, &[128]);
    m.reset(); // clock.write = 16384
    let (run3, _) = run_partitioned(&mut m, &tone, &tone, &[128]);

    let (r12_first, r12_max) = max_abs_diff(&run1, &run2);
    let (r23_first, r23_max) = max_abs_diff(&run2, &run3);
    eprintln!(
        "P21c modulated SIMD reset(): run1(w=0) vs run2(w=8192) first={r12_first:?} max={r12_max:.6e} | run2(w=8192) vs run3(w=16384) first={r23_first:?} max={r23_max:.6e}"
    );
    assert!(
        r12_max > 0.0 && r12_max < 1e-5,
        "wrap-boundary read_glide split diff expected ~7e-7"
    );
    assert_eq!(
        r23_max, 0.0,
        "non-wrapping run2 vs run3 is bit-for-bit identical, isolating the ~7e-7 diff strictly to ring wrap"
    );

    // 3. Modulated SIMD partition invariance:
    //    - `[128]` vs `[64]` vs `[32]` (all multiples of `MAX_CHUNK = 32`): exact same 32-sample
    //      linear-glide chunks -> tight match (only tiny `QuadraturePhasor` block re-sync)!
    //    - `[128]` vs prime `[31, 47, 113]` (non-multiples of 32): splits `read_glide` linear
    //      chord approximations at different points -> larger but still small chord error.
    let mut m64 = ModDelay::new(SR, 5000.0, p_mod);
    let (run_64, _) = run_partitioned(&mut m64, &tone, &tone, &[64]);
    let mut m32 = ModDelay::new(SR, 5000.0, p_mod);
    let (run_32, _) = run_partitioned(&mut m32, &tone, &tone, &[32]);
    let mut m_prime = ModDelay::new(SR, 5000.0, p_mod);
    let (run_prime, _) = run_partitioned(&mut m_prime, &tone, &tone, &[31, 47, 113]);

    let (_, d_64) = max_abs_diff(&run1, &run_64);
    let (_, d_32) = max_abs_diff(&run1, &run_32);
    let (_, d_prime) = max_abs_diff(&run1, &run_prime);
    eprintln!(
        "P21c modulated SIMD partitions vs [128]: [64]={d_64:.6e} [32]={d_32:.6e} [31,47,113]={d_prime:.6e}"
    );
    assert!(d_64 < 1e-5 && d_32 < 1e-5);
    assert!(d_prime < 1e-3);
}
