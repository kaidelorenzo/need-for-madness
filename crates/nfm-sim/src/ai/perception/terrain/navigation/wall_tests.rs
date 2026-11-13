use super::*;
use crate::legacy_physics::Tracker;

fn track() -> Track {
    let mut trackers: Vec<_> = (-500..500)
        .map(|i| Tracker {
            source_object: None,
            x: i * 5000,
            y: if i % 3 == 0 { -1000 } else { 200 },
            z: (i % 7) * 300,
            radx: 50,
            rady: 600,
            radz: 800,
            xy: if i % 2 == 0 { 90 } else { -90 },
            zy: 0,
            skid: 0,
            damage: 1,
            notwall: false,
        })
        .collect();
    // A multi-cell wall, a giant wall and an equally distant overlapping face.
    trackers.extend([
        Tracker {
            x: 2000,
            radx: 3000,
            radz: 4000,
            ..trackers[500]
        },
        Tracker {
            x: 0,
            z: -20_000,
            radx: 2_000_000,
            radz: 2_000_000,
            ..trackers[500]
        },
        trackers[500].clone(),
    ]);
    Track {
        trackers,
        ..Default::default()
    }
}
fn key(hit: Option<WallHit>) -> Option<(usize, u32)> {
    hit.map(|h| (h.tracker, h.distance.to_bits()))
}
#[test]
fn indexed_wall_sweeps_preserve_directed_hits_heights_margins_and_ties() {
    let track = track();
    let index = NavigationMap::new(&track);
    for x in [-2_500_000., -2000., -0.5, 0., 2000., 2_495_000.] {
        for height in [-100., 44., 1000., 2000.] {
            for margin in [-2000., 0., 50., 300., 2000.] {
                for end in [
                    [x + 6000., height, 900.],
                    [x - 6000., height, -900.],
                    [x, height + 3000., 0.],
                ] {
                    let start = [x, height, 0.];
                    for (from, to) in [(start, end), (end, start)] {
                        assert_eq!(
                            key(index.clearance(&track, from, to, margin)),
                            key(super::super::wall_clearance(&track, from, to, margin)),
                            "{from:?} -> {to:?}, margin={margin}"
                        );
                    }
                }
            }
        }
    }
}
#[test]
fn local_wall_queries_bound_narrow_phase_work_and_long_queries_fall_back() {
    let track = track();
    let index = NavigationMap::new(&track);
    let candidates = index.wall_candidates([-100., 44., 0.], [100., 44., 0.], 50.);
    assert!(
        candidates.len() <= 6,
        "nearby query tested {} of {} walls",
        candidates.len(),
        index.walls.len()
    );
    assert!(
        candidates.contains(&1001),
        "giant colliders must remain candidates"
    );
    assert_eq!(index.wall_candidates([-1e9; 3], [1e9; 3], 0.), index.walls);
}

#[test]
fn indexed_point_overlap_preserves_the_exhaustive_volume_test() {
    let track = track();
    let index = NavigationMap::new(&track);
    for x in [-2_500_000., -2000., -0.5, 0., 2000., 2_495_000.] {
        for height in [-100., 44., 1000., 2000.] {
            for margin in [-2000., 0., 50., 300., 2000.] {
                let position = [x, height, 0.0];
                let expected = index.walls(&track).any(|(_, wall)| {
                    let center = crate::world::position([wall.x, wall.y, wall.z]);
                    let extent = [wall.radx, wall.rady, wall.radz];
                    (0..3).all(|axis| {
                        (f64::from(position[axis]) - f64::from(center[axis])).abs()
                            < f64::from(extent[axis]) + f64::from(margin)
                    })
                });
                assert_eq!(
                    index.overlaps(&track, position, margin),
                    expected,
                    "position={position:?}, margin={margin}"
                );
            }
        }
    }
}
