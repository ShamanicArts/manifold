//! P7a: Dual-orientation Euclidean pattern mask vectors (`compute_euclidean` legacy
//! vs `compute_euclidean_downbeat` Pattern v1), wrap rotations, zero/all pulses,
//! short-cycle buffer reuse, and clockwise-from-12 ring geometry.

use std::f32::consts::{FRAC_PI_2, PI};

use manifold_pack_compose::euclidean_seq::{
    MAX_STEPS, compute_euclidean, compute_euclidean_downbeat, euclidean_step_angle_rad,
};

fn hit_indices(mask: &[bool; MAX_STEPS], steps: usize) -> Vec<usize> {
    (0..steps).filter(|&i| mask[i]).collect()
}

struct Case {
    steps: usize,
    pulses: usize,
    rotation: usize,
    downbeat: &'static [usize],
    legacy: &'static [usize],
}

#[test]
fn canonical_downbeat_and_legacy_masks_match_exact_vectors() {
    let cases = [
        Case {
            steps: 16,
            pulses: 4,
            rotation: 0,
            downbeat: &[0, 4, 8, 12],
            legacy: &[3, 7, 11, 15],
        },
        Case {
            steps: 8,
            pulses: 3,
            rotation: 0,
            downbeat: &[0, 3, 6],
            legacy: &[2, 5, 7],
        },
        Case {
            steps: 8,
            pulses: 5,
            rotation: 0,
            downbeat: &[0, 2, 4, 5, 7],
            legacy: &[1, 3, 4, 6, 7],
        },
        Case {
            steps: 13,
            pulses: 5,
            rotation: 0,
            downbeat: &[0, 3, 6, 8, 11],
            legacy: &[2, 5, 7, 10, 12],
        },
        Case {
            steps: 16,
            pulses: 5,
            rotation: 0,
            downbeat: &[0, 4, 7, 10, 13],
            legacy: &[3, 6, 9, 12, 15],
        },
        Case {
            steps: 16,
            pulses: 0,
            rotation: 0,
            downbeat: &[],
            legacy: &[],
        },
        Case {
            steps: 16,
            pulses: 0,
            rotation: 5,
            downbeat: &[],
            legacy: &[],
        },
        Case {
            steps: 8,
            pulses: 8,
            rotation: 0,
            downbeat: &[0, 1, 2, 3, 4, 5, 6, 7],
            legacy: &[0, 1, 2, 3, 4, 5, 6, 7],
        },
        Case {
            steps: 8,
            pulses: 12,
            rotation: 3,
            downbeat: &[0, 1, 2, 3, 4, 5, 6, 7],
            legacy: &[0, 1, 2, 3, 4, 5, 6, 7],
        },
        Case {
            steps: 16,
            pulses: 4,
            rotation: 1,
            downbeat: &[1, 5, 9, 13],
            legacy: &[0, 4, 8, 12],
        },
        Case {
            steps: 8,
            pulses: 3,
            rotation: 1,
            downbeat: &[1, 4, 7],
            legacy: &[0, 3, 6],
        },
        Case {
            steps: 8,
            pulses: 3,
            rotation: 2,
            downbeat: &[0, 2, 5],
            legacy: &[1, 4, 7],
        },
        Case {
            steps: 13,
            pulses: 5,
            rotation: 1,
            downbeat: &[1, 4, 7, 9, 12],
            legacy: &[0, 3, 6, 8, 11],
        },
    ];

    let mut downbeat = [false; MAX_STEPS];
    let mut legacy = [false; MAX_STEPS];

    for case in &cases {
        compute_euclidean_downbeat(case.steps, case.pulses, case.rotation, &mut downbeat);
        compute_euclidean(case.steps, case.pulses, case.rotation, &mut legacy);

        assert_eq!(
            hit_indices(&downbeat, case.steps),
            case.downbeat,
            "downbeat mismatch for E({},{}) rot={}",
            case.pulses,
            case.steps,
            case.rotation
        );
        assert_eq!(
            hit_indices(&legacy, case.steps),
            case.legacy,
            "legacy mismatch for E({},{}) rot={}",
            case.pulses,
            case.steps,
            case.rotation
        );
        assert!(downbeat[case.steps..].iter().all(|&b| !b));
        assert!(legacy[case.steps..].iter().all(|&b| !b));
    }
}

#[test]
fn wrap_rotations_edge_clamps_and_short_cycle_buffer_reuse() {
    let mut a = [false; MAX_STEPS];
    let mut b = [false; MAX_STEPS];

    for &(steps, pulses) in &[(8usize, 3usize), (13, 5), (16, 4), (7, 3)] {
        for rot in 0..steps {
            compute_euclidean_downbeat(steps, pulses, rot, &mut a);
            compute_euclidean_downbeat(steps, pulses, rot + steps, &mut b);
            assert_eq!(a, b);
            compute_euclidean_downbeat(steps, pulses, rot + 3 * steps, &mut b);
            assert_eq!(a, b);

            compute_euclidean(steps, pulses, rot, &mut a);
            compute_euclidean(steps, pulses, rot + 2 * steps, &mut b);
            assert_eq!(a, b);
        }
    }

    // Exact relation between downbeat and legacy: legacy(n, k, r + 1) == downbeat(n, k, r)
    for n in 1..=MAX_STEPS {
        for k in 0..=n {
            compute_euclidean_downbeat(n, k, 0, &mut a);
            compute_euclidean(n, k, 1, &mut b);
            assert_eq!(
                a, b,
                "expected legacy rotated by +1 to equal downbeat for E({k},{n})"
            );
            assert_eq!(a[..n].iter().filter(|&&v| v).count(), k);
        }
    }

    // Short-cycle buffer reuse: dirty all-true buffer -> 5-step cycle leaves 5..32 false.
    let mut reused = [true; MAX_STEPS];
    compute_euclidean_downbeat(5, 2, 0, &mut reused);
    assert_eq!(hit_indices(&reused, 5), vec![0, 3]);
    assert!(reused[5..].iter().all(|&v| !v));

    reused.fill(true);
    compute_euclidean(5, 2, 0, &mut reused);
    assert_eq!(hit_indices(&reused, 5), vec![2, 4]);
    assert!(reused[5..].iter().all(|&v| !v));

    // steps = 0 clamps to 1 step; steps > MAX_STEPS clamps to MAX_STEPS.
    compute_euclidean_downbeat(0, 1, 0, &mut a);
    assert_eq!(hit_indices(&a, 1), vec![0]);
    assert!(a[1..].iter().all(|&v| !v));

    compute_euclidean_downbeat(64, 32, 0, &mut a);
    assert_eq!(a.iter().filter(|&&v| v).count(), MAX_STEPS);
}

#[test]
fn ring_step_angles_are_clockwise_from_twelve_oclock() {
    assert!((euclidean_step_angle_rad(0, 4) - (-FRAC_PI_2)).abs() < 1e-6);
    assert!((euclidean_step_angle_rad(1, 4) - 0.0).abs() < 1e-6);
    assert!((euclidean_step_angle_rad(2, 4) - FRAC_PI_2).abs() < 1e-6);
    assert!((euclidean_step_angle_rad(3, 4) - PI).abs() < 1e-6);
    assert!((euclidean_step_angle_rad(4, 4) - (-FRAC_PI_2)).abs() < 1e-6);
}
