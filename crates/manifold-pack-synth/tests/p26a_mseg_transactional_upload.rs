//! P26a: Test-only transactional upload preflight for `manifold/mseg`.
//!
//! Because `Mseg::set_custom_points` (`mseg.rs:160-174`) writes `self.points[i]` in-place
//! before validating later entries, a mid/late non-finite point returns `false` AFTER
//! mutating earlier breakpoints. This test defines and proves a host-side transactional
//! preflight validator that:
//! 1. Rejects invalid payloads (too few points, non-multiple-of-3 trailing floats, non-finite
//!    `meta` or late `data` values, or `> MAX_POINTS`) BEFORE touching `Mseg`, leaving the
//!    prior curve **100% bit-for-bit unchanged**.
//! 2. Preserves exact time-order clamping (`t_i >= t_{i-1}`) and duplicate-time left-continuity
//!    semantics when valid curves are committed.

use manifold_pack_synth::mseg::{DEFAULTS, MAX_POINTS, Mseg};

const SR: f32 = 48_000.0;

#[derive(Clone, Debug, PartialEq, Eq)]
enum MsegPreflightError {
    TooFewPoints {
        count: usize,
    },
    TrailingIncompletePoint {
        len: usize,
    },
    TooManyPoints {
        count: usize,
        max: usize,
    },
    NonFiniteMeta {
        index: usize,
    },
    NonFiniteData {
        point_index: usize,
        field: &'static str,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PreflightReport {
    point_count: usize,
    clamped_non_monotonic_times: usize,
    duplicate_time_pairs: usize,
}

/// Host-side transactional preflight: validates the ENTIRE `meta` and `data` payload
/// before calling `Mseg::set_custom_points`, guaranteeing all-or-nothing updates.
fn upload_mseg_points_transactional(
    mseg: &mut Mseg,
    meta: &[f32],
    data: &[f32],
) -> Result<PreflightReport, MsegPreflightError> {
    if !data.len().is_multiple_of(3) {
        return Err(MsegPreflightError::TrailingIncompletePoint { len: data.len() });
    }
    let count = data.len() / 3;
    if count < 2 {
        return Err(MsegPreflightError::TooFewPoints { count });
    }
    if count > MAX_POINTS {
        return Err(MsegPreflightError::TooManyPoints {
            count,
            max: MAX_POINTS,
        });
    }
    for (idx, &m) in meta.iter().enumerate() {
        if !m.is_finite() {
            return Err(MsegPreflightError::NonFiniteMeta { index: idx });
        }
    }
    let mut prev_t = -1.0f32;
    let mut clamped_non_monotonic_times = 0usize;
    let mut duplicate_time_pairs = 0usize;
    for i in 0..count {
        let t = data[i * 3];
        let v = data[i * 3 + 1];
        let c = data[i * 3 + 2];
        if !t.is_finite() {
            return Err(MsegPreflightError::NonFiniteData {
                point_index: i,
                field: "time",
            });
        }
        if !v.is_finite() {
            return Err(MsegPreflightError::NonFiniteData {
                point_index: i,
                field: "value",
            });
        }
        if !c.is_finite() {
            return Err(MsegPreflightError::NonFiniteData {
                point_index: i,
                field: "curve",
            });
        }
        let raw_clamped = t.clamp(0.0, 1.0);
        if prev_t >= 0.0 && raw_clamped < prev_t {
            clamped_non_monotonic_times += 1;
        }
        let eff_t = raw_clamped.max(prev_t.max(0.0));
        if prev_t >= 0.0 && (eff_t - prev_t).abs() <= 1e-6 {
            duplicate_time_pairs += 1;
        }
        prev_t = eff_t;
    }

    let ok = mseg.set_custom_points(meta, data);
    assert!(
        ok,
        "pre-validated payload must always be accepted by Mseg::set_custom_points"
    );
    Ok(PreflightReport {
        point_count: count,
        clamped_non_monotonic_times,
        duplicate_time_pairs,
    })
}

fn sample_curve(mseg: &mut Mseg, phases: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0f32; phases.len()];
    mseg.process_block_with_phase(None, Some(phases), &mut out);
    out
}

#[test]
fn transactional_preflight_rejects_invalid_late_points_without_mutating_prior_curve() {
    let mut m = Mseg::new(SR, DEFAULTS);
    assert!(m.set_parameter(0, 3.0)); // Mode 3: Lookup
    assert!(m.set_parameter(7, 0.0)); // zero smoothing

    // Commit valid baseline curve: (0.0, 0.2) -> (0.5, 0.8) -> (1.0, 0.4).
    let baseline = [0.0, 0.2, 0.0, 0.5, 0.8, 0.0, 1.0, 0.4, 0.0];
    let rep = upload_mseg_points_transactional(&mut m, &[1.0, 0.0, 1.0], &baseline).unwrap();
    assert_eq!(
        rep,
        PreflightReport {
            point_count: 3,
            clamped_non_monotonic_times: 0,
            duplicate_time_pairs: 0,
        }
    );

    let probes = [0.0f32, 0.25, 0.5, 0.75, 1.0];
    let before = sample_curve(&mut m, &probes);

    // Reject late NaN / Inf in time, value, curve, meta, incomplete triplet, < 2, and > MAX_POINTS!
    let bad_late_val = [0.0, 0.99, 0.0, 0.5, 0.11, 0.0, 1.0, f32::NAN, 0.0];
    assert_eq!(
        upload_mseg_points_transactional(&mut m, &[], &bad_late_val),
        Err(MsegPreflightError::NonFiniteData {
            point_index: 2,
            field: "value"
        })
    );
    let bad_late_time = [0.0, 0.99, 0.0, f32::INFINITY, 0.5, 0.0];
    assert_eq!(
        upload_mseg_points_transactional(&mut m, &[], &bad_late_time),
        Err(MsegPreflightError::NonFiniteData {
            point_index: 1,
            field: "time"
        })
    );
    let bad_late_curve = [0.0, 0.99, 0.0, 1.0, 0.5, f32::NEG_INFINITY];
    assert_eq!(
        upload_mseg_points_transactional(&mut m, &[], &bad_late_curve),
        Err(MsegPreflightError::NonFiniteData {
            point_index: 1,
            field: "curve"
        })
    );
    assert_eq!(
        upload_mseg_points_transactional(&mut m, &[f32::NAN], &baseline),
        Err(MsegPreflightError::NonFiniteMeta { index: 0 })
    );
    assert_eq!(
        upload_mseg_points_transactional(&mut m, &[], &[0.0, 0.5, 0.0, 1.0, 0.5]),
        Err(MsegPreflightError::TrailingIncompletePoint { len: 5 })
    );
    assert_eq!(
        upload_mseg_points_transactional(&mut m, &[], &[0.0, 0.5, 0.0]),
        Err(MsegPreflightError::TooFewPoints { count: 1 })
    );
    let too_many = vec![0.5f32; (MAX_POINTS + 1) * 3];
    assert_eq!(
        upload_mseg_points_transactional(&mut m, &[], &too_many),
        Err(MsegPreflightError::TooManyPoints {
            count: MAX_POINTS + 1,
            max: MAX_POINTS
        })
    );

    // Prior curve MUST be 100% bit-for-bit identical after every rejected upload!
    let after = sample_curve(&mut m, &probes);
    assert_eq!(
        before, after,
        "rejected transactional uploads must leave prior curve untouched"
    );
}

#[test]
fn transactional_preflight_reports_time_order_clamping_and_duplicate_time_left_continuity() {
    let mut m = Mseg::new(SR, DEFAULTS);
    assert!(m.set_parameter(0, 3.0));
    assert!(m.set_parameter(7, 0.0));

    // Out-of-order point 2 (t=0.3 < prev_t=0.6) clamps to 0.6 -> creates a duplicate-time step!
    let payload = [0.0, 0.1, 0.0, 0.6, 0.3, 0.0, 0.3, 0.9, 0.0, 1.0, 0.9, 0.0];
    let rep = upload_mseg_points_transactional(&mut m, &[1.0, 0.0, 1.0], &payload).unwrap();
    assert_eq!(rep.point_count, 4);
    assert_eq!(rep.clamped_non_monotonic_times, 1);
    assert_eq!(rep.duplicate_time_pairs, 1);

    // Left-continuity at duplicate time t = 0.6:
    // - t = 0.600 returns preceding segment endpoint `0.3`
    // - t = 0.601 steps to `0.9`!
    let vals = sample_curve(&mut m, &[0.0, 0.3, 0.6, 0.601, 1.0]);
    assert!((vals[0] - 0.1).abs() < 1e-6);
    assert!((vals[1] - 0.2).abs() < 1e-5);
    assert!((vals[2] - 0.3).abs() < 1e-6);
    assert!((vals[3] - 0.9).abs() < 1e-5);
    assert!((vals[4] - 0.9).abs() < 1e-6);
}
