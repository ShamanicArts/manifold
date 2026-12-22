//! P19a: `manifold/mseg` shape, time, curve, sustain/loop, and release mapping
//! with exact numerical edge vectors for Studio graphical editors.
//!
//! Pure characterization & executable vectors — zero DSP behavior changes.

use manifold_node::{
    CustomNodeConfig, CustomNodeFactory, CustomProcessCtx, MAX_CUSTOM_PORTS, SignalKind,
    TransportState, resource,
};
use manifold_pack_synth::mseg::{DEFAULTS, Mseg};
use manifold_pack_synth::pack::mseg_factory;

const SR: f32 = 48_000.0;

fn eval_single_point_lookup(points: &[f32], phase: f32) -> f32 {
    let mut m = Mseg::new(SR, DEFAULTS);
    assert!(m.set_parameter(0, 3.0)); // Mode 3: CV-indexed Lookup Curve
    assert!(m.set_parameter(7, 0.0)); // smoothMs = 0 (exact raw curve)
    assert!(m.set_custom_points(&[1.0, 0.0, 1.0], points));
    let mut out = [0.0f32; 1];
    m.process_block_with_phase(None, Some(&[phase]), &mut out);
    out[0]
}

#[test]
fn curve_shaping_law_and_fast_powf_accuracy_vectors() {
    // 2-point ramp 0 -> 1 over [0, 1] with curve c in [-1.0, -0.5, 0.0, +0.5, +1.0].
    // Exact analytical law (`mseg.rs:437-447`):
    // - |c| < 1e-4: y = u
    // - c > 0 (concave/exp): y = fast_powf_unit(u, 1 + 4c)
    // - c < 0 (convex/log):  y = 1 - fast_powf_unit(1 - u, 1 + 4|c|)
    let curves = [-1.0f32, -0.5, 0.0, 0.5, 1.0];
    let phases = [0.0f32, 0.25, 0.5, 0.75, 1.0];

    let mut max_powf_err = 0.0f64;
    for &c in &curves {
        let pts = [0.0, 0.0, c, 1.0, 1.0, 0.0];
        let mut row = Vec::new();
        for &u in &phases {
            let y = eval_single_point_lookup(&pts, u);
            let expected = if c.abs() < 1e-4 {
                f64::from(u)
            } else if c > 0.0 {
                f64::from(u).powf(1.0 + 4.0 * f64::from(c))
            } else {
                1.0 - (1.0 - f64::from(u)).powf(1.0 + 4.0 * f64::from(-c))
            };
            let err = (f64::from(y) - expected).abs();
            max_powf_err = max_powf_err.max(err);
            // Exact endpoints always hold regardless of curve.
            if u == 0.0 {
                assert_eq!(y, 0.0, "c={c} u=0 must be exact 0.0");
            }
            if u == 1.0 {
                assert_eq!(y, 1.0, "c={c} u=1 must be exact 1.0");
            }
            // fast_powf_unit stays within 5e-3 of exact f64 powf across the unit interval.
            assert!(
                err < 5e-3,
                "c={c} u={u}: measured={y:.6} exact_powf={expected:.6} err={err:.6}"
            );
            row.push(y);
        }
        eprintln!(
            "P19a curve={c:+.1}: u=[0, .25, .5, .75, 1] -> [{:.5}, {:.5}, {:.5}, {:.5}, {:.5}]",
            row[0], row[1], row[2], row[3], row[4]
        );
    }
    eprintln!("P19a max |fast_powf_unit - f64::powf| across grid = {max_powf_err:.6e}");

    // Exact antisymmetry around (0.5, 0.5): y(u, +c) + y(1-u, -c) == 1.0.
    for &c in &[0.25f32, 0.5, 1.0] {
        let pos = [0.0, 0.0, c, 1.0, 1.0, 0.0];
        let neg = [0.0, 0.0, -c, 1.0, 1.0, 0.0];
        for &u in &[0.1f32, 0.25, 0.5, 0.75, 0.9] {
            let a = eval_single_point_lookup(&pos, u);
            let b = eval_single_point_lookup(&neg, 1.0 - u);
            assert!(
                (a + b - 1.0).abs() < 1e-4,
                "antisymmetry c={c} u={u}: a={a} b={b} sum={}",
                a + b
            );
        }
    }
}

#[test]
fn breakpoint_coincidence_clamping_non_finite_and_preset_lock_edges() {
    // 1. Coincident breakpoint (`b.time - a.time <= 1e-6`, `mseg.rs:299-306`):
    //    Because `eval_curve` scans segments in order with `t >= a.time && t <= b.time`,
    //    evaluating at exact step time `t == 0.5` hits the PRECEDING segment `[0.0, 0.5]` first
    //    (LEFT-continuous: returns `0.2`), and transitions to `0.9` for `t > 0.5`!
    //    Only when the coincident pair is at `t == 0.0` (so no earlier segment ends at `t`)
    //    does the `span <= 1e-6 -> b.value` branch execute directly.
    let step_pts = [0.0, 0.2, 0.0, 0.5, 0.2, 0.0, 0.5, 0.9, 0.0, 1.0, 0.9, 0.0];
    assert!((eval_single_point_lookup(&step_pts, 0.499) - 0.2).abs() < 1e-5);
    assert!((eval_single_point_lookup(&step_pts, 0.5) - 0.2).abs() < 1e-5);
    assert!((eval_single_point_lookup(&step_pts, 0.501) - 0.9).abs() < 1e-5);

    // 2. Breakpoints starting after 0.0 or ending before 1.0 hold flat boundary values.
    let inset_pts = [0.2, 0.3, 0.0, 0.8, 0.7, 0.0];
    assert!((eval_single_point_lookup(&inset_pts, 0.0) - 0.3).abs() < 1e-5);
    assert!((eval_single_point_lookup(&inset_pts, 0.19) - 0.3).abs() < 1e-5);
    assert!((eval_single_point_lookup(&inset_pts, 0.5) - 0.5).abs() < 1e-5);
    assert!((eval_single_point_lookup(&inset_pts, 0.81) - 0.7).abs() < 1e-5);
    assert!((eval_single_point_lookup(&inset_pts, 1.0) - 0.7).abs() < 1e-5);

    // 3. Out-of-order times clamp monotonically via `.max(prev_t)` (`mseg.rs:167`),
    //    making point 2 coincide with point 1 at t=0.6! Again left-continuous at exact t=0.6
    //    (returns point 1's value 0.2) and jumps to point 2's value 0.8 for t > 0.6.
    let unordered = [0.0, 0.0, 0.0, 0.6, 0.2, 0.0, 0.4, 0.8, 0.0, 1.0, 1.0, 0.0];
    assert!((eval_single_point_lookup(&unordered, 0.5) - (0.2 * 5.0 / 6.0)).abs() < 1e-4);
    assert!((eval_single_point_lookup(&unordered, 0.6) - 0.2).abs() < 1e-5);
    assert!(eval_single_point_lookup(&unordered, 0.601) > 0.8);

    // 4. Reject `< 2` points and non-finite inputs; DOCUMENTED GOTCHA: `set_custom_points`
    //    mutates `self.points[i]` in-place before encountering a later `NaN`, so a mid-array
    //    `NaN` returns `false` while having already overwritten earlier slots!
    let mut m = Mseg::new(SR, DEFAULTS);
    assert!(m.set_parameter(0, 3.0));
    assert!(m.set_parameter(7, 0.0));
    assert!(m.set_custom_points(&[1.0, 0.0, 1.0], &[0.0, 0.25, 0.0, 1.0, 0.75, 0.0]));
    assert!(!m.set_custom_points(&[], &[0.0, 0.5, 0.0])); // < 2 points rejected cleanly
    let mut out = [0.0f32; 1];
    m.process_block_with_phase(None, Some(&[0.0]), &mut out);
    assert!((out[0] - 0.25).abs() < 1e-6);

    // Now pass point 0 = (0.0, 0.9, 0.0) followed by point 1 with NaN value:
    // returns `false`, yet `points[0]` was mutated from 0.25 -> 0.9 before the NaN check!
    assert!(!m.set_custom_points(&[], &[0.0, 0.9, 0.0, 1.0, f32::NAN, 0.0]));
    m.process_block_with_phase(None, Some(&[0.0]), &mut out);
    eprintln!(
        "P19a set_custom_points mid-array NaN partial-write observation: points[0].value became {:.4}",
        out[0]
    );
    assert!(
        (out[0] - 0.9).abs() < 1e-6,
        "documented edge: mid-array NaN returns false after mutating earlier points in-place"
    );

    // 5. Preset lock after `custom_points = true` (`mseg.rs:212`):
    //    setting `preset` updates `target_parameter(5)` but does NOT overwrite custom breakpoints.
    assert!(m.set_custom_points(&[1.0, 0.0, 1.0], &[0.0, 0.42, 0.0, 1.0, 0.42, 0.0]));
    assert!(m.set_parameter(5, 1.0)); // Trance Gate preset
    assert_eq!(m.target_parameter(5), Some(1.0));
    m.process_block_with_phase(None, Some(&[0.5]), &mut out);
    assert!(
        (out[0] - 0.42).abs() < 1e-6,
        "changing preset param after custom points upload does not replace custom curve"
    );
}

#[test]
fn time_sync_divisions_and_ppq_phase_locking_vectors() {
    // Verify all 9 tempo-sync divisions (`DIVISION_BEATS = [16, 8, 4, 2, 1, 0.5, 0.75, 0.25, 1/6]`)
    // at 120 BPM (2 beats/sec) in Mode 2 (LFO) with a linear 0->1 ramp.
    let expected_beats = [16.0f64, 8.0, 4.0, 2.0, 1.0, 0.5, 0.75, 0.25, 1.0 / 6.0];
    let ramp = [0.0, 0.0, 0.0, 1.0, 1.0, 0.0];

    for (div, &beats) in expected_beats.iter().enumerate() {
        let mut m = Mseg::new(SR, DEFAULTS);
        assert!(m.set_parameter(0, 2.0)); // Mode 2: LFO
        assert!(m.set_parameter(2, 1.0)); // sync ON
        assert!(m.set_parameter(3, div as f32));
        assert!(m.set_parameter(4, 120.0)); // 2 beats/sec
        assert!(m.set_parameter(7, 0.0)); // zero smoothing
        assert!(m.set_custom_points(&[1.0, 0.0, 1.0], &ramp));

        // Lock to PPQ = 0.25 * beats -> exact phase = 0.25 -> output = 0.25!
        m.apply_host_transport(TransportState {
            valid: true,
            playing: true,
            tempo_bpm: 120.0,
            ppq_position: 0.25 * beats,
            bar_start_ppq: 0.0,
            time_sig_num: 4,
            time_sig_den: 4,
        });
        // Run 480 samples (10 ms = 0.02 beats) and check start and end phase progression.
        let mut out = vec![0.0f32; 480];
        m.process_block(None, &mut out);
        assert!(
            (f64::from(out[0]) - 0.25).abs() < 1e-5,
            "div={div} start phase expected 0.25, got {}",
            out[0]
        );
        let expected_end = (0.25 + (479.0 / f64::from(SR)) * (2.0 / beats)).rem_euclid(1.0);
        assert!(
            (f64::from(out[479]) - expected_end).abs() < 1e-4,
            "div={div} end phase expected {expected_end:.6}, got {:.6}",
            out[479]
        );
    }

    // Also verify CustomNode resource port (`resource::MSEG_POINTS`, slot 0) + bipolar mapping.
    let mut node = mseg_factory()
        .prepare(&CustomNodeConfig::new(), SR, 64)
        .unwrap();
    assert!(node.receive_resource(0, resource::MSEG_POINTS, &[1.0, 0.0, 1.0], &ramp));
    assert!(node.set_parameter(0, 3.0)); // Lookup mode
    assert!(node.set_parameter(6, 1.0)); // bipolar ON -> [0, 1] maps to [-1, +1]
    assert!(node.set_parameter(7, 0.0));
    let gate = [0.0f32; 3];
    let phase = [0.0f32, 0.5, 1.0];
    let mut out = [0.0f32; 3];
    let mut dummy_r = [0.0f32; 3];
    let in_sigs = [SignalKind::Control; MAX_CUSTOM_PORTS];
    let out_sigs = [SignalKind::Control; MAX_CUSTOM_PORTS];
    let mut extra = Vec::new();
    let mut in_l = [&gate[..]; MAX_CUSTOM_PORTS];
    in_l[1] = &phase[..];
    let mut ctx = CustomProcessCtx::new(
        3,
        SR,
        3,
        2,
        in_sigs,
        in_l,
        [&gate[..]; MAX_CUSTOM_PORTS],
        1,
        out_sigs,
        &mut out,
        &mut dummy_r,
        &mut extra,
    );
    node.process(&mut ctx);
    assert!((out[0] + 1.0).abs() < 1e-6);
    assert!(out[1].abs() < 1e-6);
    assert!((out[2] - 1.0).abs() < 1e-6);
}

#[test]
fn sustain_loop_and_release_scaling_edge_vectors() {
    let sr = 10_000.0_f32; // rate=1.0 Hz -> 10_000 samples per full [0..1] cycle (1 sample = 1e-4 phase)

    // 1. Early release scaling when `ref_sustain > 1e-4`:
    //    Points: (0.0, 0.0) -> (0.2, 1.0) -> (0.5, 0.5) [sustain_idx=2] -> (1.0, 0.0).
    //    Release at sample 2000 (phase = 0.2, peak = 1.0, BEFORE sustain_t = 0.5):
    //    `release_start_val = 1.0`, `ref_sustain = 0.5` -> release scales `(base / 0.5) * 1.0`
    //    so release starts smoothly at 1.0 (not jumping down to 0.5!) and decays linearly to 0.0
    //    over `(1.0 - 0.5) * 10_000 = 5000` samples!
    let mut m = Mseg::new(sr, DEFAULTS);
    assert!(m.set_parameter(0, 0.0)); // Mode 0: Envelope
    assert!(m.set_parameter(1, 1.0)); // 1.0 Hz -> 1.0 s cycle
    assert!(m.set_parameter(7, 0.0)); // zero smoothing
    assert!(m.set_custom_points(
        &[2.0, 1.0, 2.0],
        &[0.0, 0.0, 0.0, 0.2, 1.0, 0.0, 0.5, 0.5, 0.0, 1.0, 0.0, 0.0]
    ));

    let mut gate = vec![1.0f32; 2000];
    gate.extend(vec![0.0f32; 6000]);
    let mut out = vec![0.0f32; gate.len()];
    m.process_block(Some(&gate), &mut out);

    // Sample 1999: phase=0.1999 -> value ~0.9995.
    // Sample 2000: falling gate latches release_start_val = eval(0.2000) = 1.0, jumps phase=0.5.
    assert!(
        (out[2000] - 1.0).abs() < 1e-3,
        "early release must start smoothly at 1.0, got {}",
        out[2000]
    );
    // Mid-release (sample 4500 = 2500 samples into 5000-sample release): exact 0.5!
    assert!(
        (out[4500] - 0.5).abs() < 1e-3,
        "mid early-release expected 0.5, got {}",
        out[4500]
    );
    // After 5000 release samples (sample 7000+): idle at exact 0.0.
    assert_eq!(out[7005], 0.0);

    // 2. Edge vector: `ref_sustain <= 1e-4` (sustain breakpoint value == 0.0) with early release!
    //    Points: (0.0, 0.0) -> (0.2, 1.0) -> (0.5, 0.0) [sustain=0.0!] -> (1.0, 0.0).
    //    Early release at peak 1.0 cannot divide by `ref_sustain = 0.0`, so `mseg.rs:407-411`
    //    falls back to unscaled `base` = 0.0 -> instantaneous step from 1.0 to 0.0!
    let mut m_zero_sus = Mseg::new(sr, DEFAULTS);
    assert!(m_zero_sus.set_parameter(0, 0.0));
    assert!(m_zero_sus.set_parameter(1, 1.0));
    assert!(m_zero_sus.set_parameter(7, 0.0));
    assert!(m_zero_sus.set_custom_points(
        &[2.0, 1.0, 2.0],
        &[0.0, 0.0, 0.0, 0.2, 1.0, 0.0, 0.5, 0.0, 0.0, 1.0, 0.0, 0.0]
    ));
    let mut out_zs = vec![0.0f32; gate.len()];
    m_zero_sus.process_block(Some(&gate), &mut out_zs);
    assert!(out_zs[1999] > 0.99);
    assert_eq!(
        out_zs[2000], 0.0,
        "documented edge: ref_sustain==0 bypasses release scaling and steps to base(sustain_t)=0"
    );

    // 3. Edge vector: `sustain_t == 1.0` (`1.0 - sustain_t <= 1e-5`, `mseg.rs:404`):
    //    Release branch immediately outputs 0.0 (zero release tail).
    let mut m_end_sus = Mseg::new(sr, DEFAULTS);
    assert!(m_end_sus.set_parameter(0, 0.0));
    assert!(m_end_sus.set_parameter(1, 1.0));
    assert!(m_end_sus.set_parameter(7, 0.0));
    assert!(m_end_sus.set_custom_points(&[1.0, 0.0, 1.0], &[0.0, 0.0, 0.0, 1.0, 0.8, 0.0]));
    let mut gate_end = vec![1.0f32; 10_500];
    gate_end.extend(vec![0.0f32; 100]);
    let mut out_es = vec![0.0f32; gate_end.len()];
    m_end_sus.process_block(Some(&gate_end), &mut out_es);
    assert!((out_es[10_499] - 0.8).abs() < 1e-5);
    assert_eq!(out_es[10_500], 0.0);

    // 4. Mode 1 (Loop Envelope): loops phase over `[loop_start_t, loop_end_t)` while held,
    //    then transitions cleanly to release when gate falls!
    let mut m_loop = Mseg::new(sr, DEFAULTS);
    assert!(m_loop.set_parameter(0, 1.0)); // Mode 1: Loop Envelope
    assert!(m_loop.set_parameter(1, 1.0));
    assert!(m_loop.set_parameter(7, 0.0));
    // Points: (0.0, 0.0) -> (0.2, 0.2) [loop_start=1] -> (0.4, 0.8) [loop_end=2, sustain=2] -> (1.0, 0.0)
    assert!(m_loop.set_custom_points(
        &[2.0, 1.0, 2.0],
        &[0.0, 0.0, 0.0, 0.2, 0.2, 0.0, 0.4, 0.8, 0.0, 1.0, 0.0, 0.0]
    ));
    let mut gate_loop = vec![1.0f32; 8000]; // 0.8 s -> loops [0.2, 0.4) 3 times!
    gate_loop.extend(vec![0.0f32; 7000]);
    let mut out_lp = vec![0.0f32; gate_loop.len()];
    m_loop.process_block(Some(&gate_loop), &mut out_lp);
    // At sample 2000 (t=0.2): 0.2; sample 3000 (t=0.3): 0.5;
    // sample 4000 is 1 ULP below 0.4 (evaluates 0.8), then wraps to 0.2001 at sample 4001!
    assert!((out_lp[2000] - 0.2).abs() < 1e-3);
    assert!((out_lp[3000] - 0.5).abs() < 1e-3);
    assert!((out_lp[4000] - 0.8).abs() < 1e-3);
    assert!(
        (out_lp[4001] - 0.2).abs() < 1e-2,
        "loop wrap 1 at sample 4001 expected ~0.2, got {}",
        out_lp[4001]
    );
    assert!((out_lp[5001] - 0.5).abs() < 1e-2);
    assert!(
        (out_lp[6001] - 0.2).abs() < 1e-2,
        "loop wrap 2 at sample 6001 expected ~0.2, got {}",
        out_lp[6001]
    );
    // Release at sample 8000 (right at top of loop ~0.8) scales smoothly to 0 over 6000 samples.
    let rel_start = out_lp[8000];
    assert!(rel_start > 0.19 && rel_start <= 0.81);
    assert!((out_lp[11_000] - 0.5 * rel_start).abs() < 1e-2);
    assert_eq!(out_lp[14_010], 0.0);
}
