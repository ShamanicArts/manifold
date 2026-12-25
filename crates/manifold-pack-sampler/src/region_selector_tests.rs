use super::*;

fn zone(id: u32, trigger: Trigger) -> Region {
    Region {
        id,
        key: [36, 60],
        velocity: [70, 110],
        articulation: Some(3),
        trigger,
        gain: 0.75,
    }
}

#[test]
fn overlap_boundaries_and_release_are_per_occurrence() {
    let body = zone(901, Trigger::Attack);
    let room = Region {
        articulation: None,
        gain: 0.125,
        ..zone(12, Trigger::Attack)
    };
    let noise = zone(u32::MAX, Trigger::Release);
    let mut map = RegionSelector::new(&[body, room, noise]).unwrap();
    for key in [35, 36, 60, 61] {
        for velocity in [69, 70, 110, 111] {
            let inside = (36..=60).contains(&key) && (70..=110).contains(&velocity);
            let hit = map.attack(201, key, velocity, 3).unwrap();
            if inside {
                assert_eq!(
                    hit.as_slice(),
                    &[
                        Layer {
                            id: 901,
                            gain: 0.75
                        },
                        Layer {
                            id: 12,
                            gain: 0.125
                        }
                    ]
                );
            } else {
                assert!(hit.is_empty());
            }
            assert_eq!(map.active_notes(), usize::from(inside));
            let release = map.release(201);
            assert_eq!(release.len(), usize::from(inside));
            assert!(map.release(201).is_empty());
        }
    }
    map.attack(202, 42, 80, 3).unwrap();
    assert_eq!(
        map.attack(203, 42, 80, 4).unwrap().as_slice(),
        &[Layer {
            id: 12,
            gain: 0.125
        }]
    );
    assert_eq!(
        map.attack(202, 42, 80, 4),
        Err(SelectorError::DuplicateNote(202))
    );
    map.replace_regions(&[zone(7, Trigger::Release)]).unwrap();
    assert!(map.release(203).is_empty());
    assert_eq!(
        map.release(202).as_slice(),
        &[Layer {
            id: u32::MAX,
            gain: 0.75
        }]
    );
    assert!(map.attack(204, 42, 80, 3).unwrap().is_empty());
    assert_eq!(map.release(204).as_slice()[0].id, 7);
}

#[test]
fn invalid_table_is_never_partially_installed() {
    let original = zone(7, Trigger::Attack);
    let mut map = RegionSelector::new(&[original]).unwrap();
    let new = zone(8, Trigger::Attack);
    for bad in [
        Region {
            key: [36, 35],
            ..new
        },
        Region {
            velocity: [0, 128],
            ..new
        },
        Region {
            gain: f32::NAN,
            ..new
        },
        Region {
            gain: f32::INFINITY,
            ..new
        },
        Region { gain: -0.1, ..new },
    ] {
        assert_eq!(
            map.replace_regions(&[original, bad]),
            Err(SelectorError::InvalidRegion(8))
        );
    }
    assert_eq!(
        map.replace_regions(&[new; MAX_REGIONS + 1]),
        Err(SelectorError::TooManyRegions)
    );
    assert_eq!(
        map.replace_regions(&[new, new]),
        Err(SelectorError::DuplicateRegion(8))
    );
    assert_eq!(map.attack(0, 128, 80, 3), Err(SelectorError::InvalidStrike));
    assert_eq!(map.attack(0, 42, 128, 3), Err(SelectorError::InvalidStrike));
    assert_eq!(map.attack(0, 42, 80, 3).unwrap().as_slice()[0].id, 7);
}

#[test]
fn attack_and_release_capacity_are_checked_before_publishing() {
    for trigger in [Trigger::Attack, Trigger::Release] {
        let mut regions: Vec<_> = (0..MAX_LAYERS as u32 + 1)
            .map(|id| zone(id, trigger))
            .collect();
        regions.push(zone(90, Trigger::Attack));
        let mut map = RegionSelector::new(&regions).unwrap();
        assert_eq!(
            map.attack(201, 50, 72, 3),
            Err(SelectorError::TooManyLayers)
        );
        assert_eq!(map.active_notes(), 0);
        assert!(map.release(201).is_empty());
    }
    let mut map = RegionSelector::new(&[zone(70, Trigger::Release)]).unwrap();
    for id in 0..MAX_HELD as i32 {
        map.attack(id, 50, 80, 3).unwrap();
    }
    assert_eq!(
        map.attack(i32::MAX, 50, 80, 3),
        Err(SelectorError::NoFreeNote)
    );
    map.cancel(6);
    map.attack(i32::MAX, 50, 80, 3).unwrap();
    assert!(map.release(6).is_empty());
    for id in (0..MAX_HELD as i32).rev().filter(|&id| id != 6) {
        assert_eq!(map.release(id).as_slice()[0].id, 70);
    }
    assert_eq!(map.active_notes(), 1);
    map.reset();
    assert!(map.release(i32::MAX).is_empty());
}
