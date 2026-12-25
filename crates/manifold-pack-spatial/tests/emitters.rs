use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static ALLOCATIONS: Cell<Option<usize>> = const { Cell::new(None) };
    static DEALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

struct CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

impl CountingAllocator {
    fn record() {
        let _ = ALLOCATIONS.try_with(|count| {
            if let Some(value) = count.get() {
                count.set(Some(value + 1));
            }
        });
    }
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::record();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        Self::record();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        Self::record();
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ALLOCATIONS.try_with(Cell::get).ok().flatten().is_some() {
            DEALLOCATIONS.with(|count| count.set(count.get() + 1));
        }
        unsafe { System.dealloc(ptr, layout) }
    }
}

use manifold_pack_spatial::emitters::*;

fn budget(voices: usize) -> VoiceBudget {
    VoiceBudget {
        voices,
        reserved: 0,
        rooms: 0,
        hold_frames: 0,
        hysteresis: 0.,
        fade_frames: 2,
    }
}
fn source(asset: u64) -> Emitter {
    Emitter {
        asset,
        seed: 731 + asset,
        start_frame: 0,
        length: 64,
        loop_start: Some(16),
        policy: VirtualPolicy::Advance,
    }
}
fn level(level: f32) -> Pose {
    Pose {
        level,
        ..Pose::default()
    }
}

#[test]
fn ranking_stable_ties_hold_hysteresis_and_reserved_speech() {
    let mut pool = EmitterPool::new(
        5,
        VoiceBudget {
            reserved: 1,
            hold_frames: 128,
            hysteresis: 0.2,
            ..budget(2)
        },
    )
    .unwrap();
    let mut plan = pool.plan();
    let a = pool.insert(source(0), level(1.)).unwrap();
    pool.insert(source(1), level(1.)).unwrap();
    let c = pool.insert(source(2), level(1.)).unwrap();
    pool.schedule(0, 1, &mut plan).unwrap();
    let assets = |plan: &VoicePlan| plan.voices().map(|v| v.asset).collect::<Vec<_>>();
    assert_eq!(assets(&plan), [0, 1]);
    pool.set_pose(c, level(5.)).unwrap();
    pool.schedule(64, 1, &mut plan).unwrap();
    assert_eq!(assets(&plan), [0, 1]);
    pool.set_pose(c, level(1.1)).unwrap();
    pool.schedule(128, 1, &mut plan).unwrap();
    assert_eq!(assets(&plan), [0, 1]);
    pool.set_pose(c, level(1.3)).unwrap();
    pool.schedule(129, 1, &mut plan).unwrap();
    assert_eq!(assets(&plan), [0, 2]);
    pool.insert(
        source(3),
        Pose {
            level: 0.02,
            priority: true,
            ..Pose::default()
        },
    )
    .unwrap();
    let stats = pool.schedule(130, 1, &mut plan).unwrap();
    assert_eq!(assets(&plan), [3, 2]);
    assert_eq!((stats.promoted, stats.demoted), (1, 1));
    pool.remove(a).unwrap();
    let id = pool.insert(source(4), level(1.)).unwrap();
    assert_ne!(a, id);
    assert_eq!(
        pool.set_pose(a, level(99.)),
        Err(SceneError::UnknownEmitter)
    );
}

#[test]
fn hidden_clock_continues_pauses_or_restarts_and_expired_strikes_stay_silent() {
    for (policy, age, frame) in [
        (VirtualPolicy::Advance, 104, 56),
        (VirtualPolicy::Pause, 10, 10),
        (VirtualPolicy::Restart, 0, 0),
    ] {
        let mut pool = EmitterPool::new(2, budget(1)).unwrap();
        let id = pool
            .insert(
                Emitter {
                    policy,
                    start_frame: 5,
                    ..source(4)
                },
                level(1.),
            )
            .unwrap();
        let mut plan = pool.plan();
        assert_eq!(pool.schedule(4, 0, &mut plan).unwrap().selected, 0);
        pool.schedule(5, 0, &mut plan).unwrap();
        pool.set_pose(id, level(0.)).unwrap();
        assert_eq!(pool.schedule(15, 0, &mut plan).unwrap().virtualized, 1);
        pool.set_pose(id, level(1.)).unwrap();
        pool.schedule(109, 0, &mut plan).unwrap();
        assert_eq!(
            plan.voices().next(),
            Some(VoiceSample {
                id,
                seed: 735,
                asset: 4,
                age,
                source_frame: frame
            })
        );
        pool.remove(id).unwrap();
        pool.insert(
            Emitter {
                policy,
                start_frame: 110,
                loop_start: None,
                ..source(2)
            },
            level(1.),
        )
        .unwrap();
        pool.schedule(110, 0, &mut plan).unwrap();
        assert_eq!(pool.schedule(174, 0, &mut plan).unwrap().selected, 0);
        assert_eq!(pool.schedule(190, 0, &mut plan).unwrap().selected, 0);
    }
}

#[test]
fn stale_updates_and_bad_rooms_leave_direct_field_and_timeline_intact() {
    let b = VoiceBudget {
        rooms: 2,
        fade_frames: 1,
        ..budget(1)
    };
    let mut pool = EmitterPool::new(2, b).unwrap();
    let mut old = pool.plan();
    let mut plan = pool.plan();
    let mut mix = EmitterRenderer::new(b, 10).unwrap();
    let mut rooms = [[0.; 4]; 2];
    let pose = Pose {
        azimuth: std::f32::consts::FRAC_PI_2,
        room: Some(1),
        send: 0.5,
        distance_m: 4.,
        ..Pose::default()
    };
    let id = pool.insert(source(6), pose).unwrap();
    pool.schedule(0, 1, &mut old).unwrap();
    pool.schedule(5, 2, &mut plan).unwrap();
    mix.apply(&plan).unwrap();
    assert_eq!(mix.apply(&old), Err(SceneError::StalePlan));
    assert_eq!(
        mix.render_frame(&mut [], |_| 0.),
        Err(SceneError::CapacityMismatch)
    );
    assert_eq!(mix.frame(), 10);
    let field = mix
        .render_frame(&mut rooms, |v| {
            assert_eq!(v.source_frame, 10);
            1.
        })
        .unwrap();
    assert_eq!(rooms[0], [0.; 4]);
    assert_eq!(rooms[1], field);
    assert_eq!(field[..3], [0.25, 0.25, 0.]);
    assert!(field[3].abs() < 1e-6);
    assert_eq!(
        pool.set_pose(
            id,
            Pose {
                room: Some(2),
                ..pose
            }
        ),
        Err(SceneError::InvalidPose)
    );
    assert_eq!(
        pool.set_pose(
            id,
            Pose {
                salience: f32::NAN,
                ..pose
            }
        ),
        Err(SceneError::InvalidPose)
    );
    assert_eq!(pool.schedule(12, 1, &mut plan), Err(SceneError::StalePlan));
    pool.set_pose(
        id,
        Pose {
            transmission: 0.,
            ..pose
        },
    )
    .unwrap();
    pool.schedule(12, 3, &mut plan).unwrap();
    assert_eq!(mix.apply(&plan), Err(SceneError::FuturePlan));
    mix.render_frame(&mut rooms, |_| 1.).unwrap();
    mix.apply(&plan).unwrap();
    let closed = mix.render_frame(&mut rooms, |_| 1.).unwrap();
    assert_eq!(closed, [0.; 4]);
    assert_eq!(rooms[1], field);
}

#[test]
fn release_then_promotion_never_exceeds_one_source_per_slot() {
    let b = VoiceBudget {
        fade_frames: 4,
        ..budget(1)
    };
    let mut pool = EmitterPool::new(2, b).unwrap();
    let mut plan = pool.plan();
    let mut mix = EmitterRenderer::new(b, 0).unwrap();
    let a = pool.insert(source(0), level(1.)).unwrap();
    pool.insert(source(1), level(0.9)).unwrap();
    let mut frames = Vec::new();
    for i in 0..12 {
        if i == 4 {
            pool.set_pose(a, level(0.)).unwrap();
        }
        pool.schedule(i, 0, &mut plan).unwrap();
        mix.apply(&plan).unwrap();
        let mut calls = 0;
        let x = mix
            .render_frame(&mut [], |v| {
                calls += 1;
                assert_eq!(v.source_frame, i);
                if v.asset == 0 { 1. } else { -1. }
            })
            .unwrap();
        assert!(calls <= 1);
        frames.push(x[0]);
    }
    assert_eq!(frames[..8], [0.25, 0.5, 0.75, 1., 0.75, 0.5, 0.25, 0.]);
    assert_eq!(frames[11], -0.9);
}

#[test]
fn ten_thousand_moving_emitters_are_bounded_under_teleport_no_allocations() {
    let budget = VoiceBudget {
        rooms: 2,
        reserved: 5,
        hold_frames: 4,
        hysteresis: 0.05,
        fade_frames: 5,
        ..budget(64)
    };
    let mut pool = EmitterPool::new(10000, budget).unwrap();
    let ids: Vec<_> = (0..10000)
        .map(|i| pool.insert(source(i), level(1.)).unwrap())
        .collect();
    assert_eq!(pool.insert(source(10000), level(1.)), Err(SceneError::Full));
    let mut renderer = EmitterRenderer::new(budget, 0).unwrap();
    let mut plan = pool.plan();
    let mut rooms = [[0.; 4]; 2];
    DEALLOCATIONS.with(|n| n.set(0));
    ALLOCATIONS.with(|n| n.set(Some(0)));
    for block in 0..15 {
        let centre = if block % 2 == 0 { 0 } else { 9000 };
        for (i, id) in ids.iter().enumerate() {
            let pose = Pose {
                distance_m: 1. + i.abs_diff(centre) as f32,
                room: Some((i + block) % 2),
                send: 0.3,
                transmission: if block % 3 == 0 { 0. } else { 1. },
                priority: i == 8654,
                ..Pose::default()
            };
            pool.set_pose(*id, pose).unwrap();
        }
        let stats = pool
            .schedule(renderer.frame(), block as u64, &mut plan)
            .unwrap();
        assert_eq!((stats.selected, stats.virtualized), (64, 9936));
        assert!(plan.voices().any(|s| s.asset == 8654));
        renderer.apply(&plan).unwrap();
        for _ in 0..[1, 17, 32, 63, 128][block % 5] {
            let mut ids = [u64::MAX; 64];
            let mut n = 0;
            let out = renderer
                .render_frame(&mut rooms, |v| {
                    assert!(!ids[..n].contains(&v.asset));
                    ids[n] = v.asset;
                    n += 1;
                    (v.source_frame as f32 - 32.) / 128.
                })
                .unwrap();
            assert!(n <= 64 && out.into_iter().all(f32::is_finite));
        }
    }
    assert_eq!(ALLOCATIONS.with(|n| n.replace(None)), Some(0));
    assert_eq!(DEALLOCATIONS.with(Cell::get), 0);
}

#[test]
fn repeated_pose_publication_does_not_restart_interpolation() {
    let render = |repeat: bool| {
        let b = VoiceBudget {
            fade_frames: 8,
            ..budget(1)
        };
        let mut scene = EmitterPool::new(2, b).unwrap();
        let mut mix = EmitterRenderer::new(b, 0).unwrap();
        let mut plan = scene.plan();
        let id = scene.insert(source(0), level(1.)).unwrap();
        let mut out = [0.; 24];
        for (i, x) in out.iter_mut().enumerate() {
            if i == 8 {
                scene.set_pose(id, level(0.5)).unwrap();
            }
            if i == 0 || i == 8 || repeat {
                scene.schedule(i as u64, 0, &mut plan).unwrap();
                mix.apply(&plan).unwrap();
            }
            *x = mix.render_frame(&mut [], |_| 1.).unwrap()[0];
        }
        out
    };
    let once = render(false);
    assert_eq!(once, render(true));
    assert_eq!(once[15], 0.5);
}

#[test]
fn invalid_capacities_and_loop_ranges_fail_before_state_changes() {
    assert!(matches!(
        EmitterPool::new(usize::MAX, budget(4)),
        Err(SceneError::InvalidBudget)
    ));
    assert!(matches!(
        EmitterRenderer::new(budget(usize::MAX), 0),
        Err(SceneError::InvalidBudget)
    ));
    let mut pool = EmitterPool::new(1, budget(1)).unwrap();
    assert_eq!(
        pool.insert(
            Emitter {
                length: 16,
                ..source(0)
            },
            Pose::default()
        ),
        Err(SceneError::InvalidSource)
    );
    assert!(pool.insert(source(1), Pose::default()).is_ok());
}
