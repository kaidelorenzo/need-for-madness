use super::*;
use crate::legacy_physics::Tracker;
fn slope(x: i32, y: i32, z: i32, angle: i32) -> Tracker {
    Tracker {
        source_object: None,
        x,
        y,
        z,
        radx: 500,
        rady: 1000,
        radz: 500,
        xy: 0,
        zy: angle,
        skid: 0,
        damage: 1,
        notwall: false,
    }
}
#[test]
fn connected_ramp_faces_share_a_feature_but_bridges_and_separate_ramps_do_not() {
    let track = Track {
        trackers: vec![
            slope(0, 0, 0, -30),
            slope(0, -577, 1000, -30),
            slope(0, -5000, 0, -30),
            slope(5000, 0, 0, -30),
        ],
        ..Track::default()
    };
    let map = NavigationMap::new(&track);
    assert_eq!(map.supports().len(), 4);
    assert_eq!(
        map.ramps()
            .iter()
            .map(|r| r.trackers.clone())
            .collect::<Vec<_>>(),
        vec![vec![0, 1], vec![2], vec![3]]
    );
    assert!(
        map.connections()
            .iter()
            .any(|c| c.from == SurfaceKind::Tracker(0) && c.to == SurfaceKind::Tracker(1))
    );
    assert!(
        !map.connections()
            .iter()
            .any(|c| c.from == SurfaceKind::Tracker(0) && c.to == SurfaceKind::Tracker(2))
    );
}
#[test]
fn finite_height_clips_a_slopes_support_polygon() {
    let track = Track {
        trackers: vec![Tracker {
            rady: 100,
            ..slope(0, 0, 0, -45)
        }],
        ..Track::default()
    };
    let map = NavigationMap::new(&track);
    assert!(
        map.supports()[0]
            .boundary
            .iter()
            .all(|p| p[2].abs() <= 100.01)
    );
}

#[test]
fn a_launch_lane_reaches_the_compound_crest_instead_of_the_first_facets_edge() {
    for sideways in [false, true] {
        let mut trackers = vec![slope(0, -39, 0, -30), slope(0, -616, 1000, -30)];
        if sideways {
            for t in &mut trackers {
                t.x = t.z;
                t.z = 0;
                t.xy = t.zy;
                t.zy = 0;
            }
        }
        let track = Track {
            trackers,
            ..Track::default()
        };
        let map = NavigationMap::new(&track);
        let direction = if sideways { [1.0, 0.0] } else { [0.0, -1.0] };
        let run = map.ramp_run(0, 0, [0.0; 3], direction, 55.0).unwrap();
        assert!(run.points[0][1] < 2.0);
        assert!(run.points.last().unwrap()[1] > 1100.0);
        assert_eq!(run.points.len(), 3, "entry, shared seam, actual crest");
        assert!(run.lateral_clearance[0] < -400.0 && run.lateral_clearance[1] > 400.0);
    }
}
#[test]
fn a_connected_but_too_narrow_face_cannot_extend_the_launch_lane() {
    let track = Track {
        trackers: vec![
            slope(0, -39, 0, -30),
            Tracker {
                radx: 30,
                ..slope(0, -616, 1000, -30)
            },
        ],
        ..Track::default()
    };
    let map = NavigationMap::new(&track);
    assert_eq!(map.ramps().len(), 1);
    let run = map.ramp_run(0, 0, [0.0; 3], [0.0, -1.0], 55.0).unwrap();
    assert!(run.points.last().unwrap()[1] < 600.0);
    assert!(map.ramp_run(0, 1, [0.0; 3], [0.0, -1.0], 55.0).is_none());
}
#[test]
fn surfaces_touching_at_a_single_corner_do_not_form_one_ramp() {
    let track = Track {
        trackers: vec![slope(0, 0, 0, -30), slope(1000, -577, 1000, -30)],
        ..Track::default()
    };
    assert_eq!(NavigationMap::new(&track).ramps().len(), 2);
}

#[test]
fn launch_queries_use_the_compound_crest_and_shared_feature_identity() {
    use crate::{
        ai::perception::terrain::TerrainIndex, definition::RaceDefinition, input::Input,
        race::Simulation, roster::PlayerCount,
    };
    let track = Track {
        trackers: vec![slope(0, -39, 0, -30), slope(0, -616, 1000, -30)],
        ..Track::default()
    };
    let mut sim =
        Simulation::from_definition(&RaceDefinition::practice(PlayerCount::new(1).unwrap()));
    sim.step([Input::NEUTRAL]);
    let mut car = sim.ai_observations()[0].clone();
    car.position = [0.0, car.wheel_offset, 2000.0];
    car.speed = 200.0;
    let index = TerrainIndex::new(&track);
    let launches = index.launches(&track, &car, 12000.0, [0.0; 3]);
    assert_eq!(
        launches.len(),
        1,
        "the upper face is not an independently mountable jump"
    );
    assert_eq!(launches[0].ramp, 0);
    assert_eq!(launches[0].tracker, 0);
    assert!(launches[0].origin[1] > 1100.0);
}

#[test]
fn overlapping_different_slopes_join_where_their_support_planes_meet() {
    let track = Track {
        trackers: vec![
            Tracker {
                source_object: None,
                x: 0,
                y: 170,
                z: 186_418,
                radx: 300,
                rady: 200,
                radz: 500,
                xy: 0,
                zy: -11,
                skid: 0,
                damage: 1,
                notwall: false,
            },
            Tracker {
                source_object: None,
                x: 0,
                y: -151,
                z: 187_174,
                radx: 300,
                rady: 300,
                radz: 350,
                xy: 0,
                zy: -35,
                skid: 0,
                damage: 1,
                notwall: false,
            },
        ],
        ..Track::default()
    };
    let map = NavigationMap::new(&track);
    assert_eq!(map.ramps().len(), 1);
    let run = map
        .ramp_run(0, 0, [0.0, 0.0, -186_418.0], [0.0, -1.0], 55.0)
        .unwrap();
    assert!(run.points.last().unwrap()[1] > 640.0);
    assert_eq!(run.surface, SurfaceKind::Tracker(1));
    assert_eq!(map.supports(), NavigationMap::new(&track).supports());
    assert_eq!(map.connections(), NavigationMap::new(&track).connections());
}
#[test]
fn opposite_sides_remain_distinct_ascent_features_even_when_their_surfaces_meet() {
    let track = Track {
        trackers: vec![slope(0, -39, 0, -30), slope(0, -39, 1000, 30)],
        ..Track::default()
    };
    let map = NavigationMap::new(&track);
    assert_eq!(map.ramps().len(), 2);
    assert!(
        map.connections()
            .iter()
            .any(|c| c.from == SurfaceKind::Tracker(0) && c.to == SurfaceKind::Tracker(1))
    );
}

#[test]
fn zero_volume_artwork_does_not_establish_an_elevated_support() {
    let track = Track {
        trackers: vec![Tracker {
            rady: 0,
            zy: 0,
            ..slope(0, -1000, 0, 0)
        }],
        ..Track::default()
    };
    let map = NavigationMap::new(&track);
    assert_eq!(map.supports(), []);
    assert!(map.connections_from(SurfaceKind::Ground).next().is_none());
}

#[test]
fn a_blocked_alignment_point_uses_another_part_of_the_run_up_lane() {
    use crate::{
        ai::perception::terrain::TerrainIndex, definition::RaceDefinition, input::Input,
        race::Simulation, roster::PlayerCount,
    };
    let mut track = Track {
        trackers: vec![Tracker {
            source_object: None,
            x: 0,
            y: -327,
            z: 5000,
            radx: 1000,
            rady: 1000,
            radz: 1000,
            xy: 0,
            zy: -30,
            skid: 0,
            damage: 1,
            notwall: false,
        }],
        ..Track::default()
    };
    let mut sim =
        Simulation::from_definition(&RaceDefinition::practice(PlayerCount::new(1).unwrap()));
    sim.step([Input::NEUTRAL]);
    let mut car = sim.ai_observations()[0].clone();
    car.position = [0.0, car.wheel_offset, 0.0];
    car.speed = 200.0;
    let initial = TerrainIndex::new(&track).launches(&track, &car, 12000.0, [0.0; 3]);
    assert_eq!(initial.len(), 1);
    let entry = initial[0].entry;
    for (xy, zy) in [(90, 0), (-90, 0), (0, 90), (0, -90)] {
        track.trackers.push(Tracker {
            source_object: None,
            x: entry[0] as i32,
            y: 0,
            z: -entry[2] as i32,
            radx: 300,
            rady: 1000,
            radz: 300,
            xy,
            zy,
            skid: 0,
            damage: 3,
            notwall: false,
        });
    }
    let index = TerrainIndex::new(&track);
    let alternatives = index.launches(&track, &car, 12000.0, [0.0; 3]);
    assert_eq!(
        alternatives.len(),
        1,
        "a blocked nominal entry does not block the entire lane"
    );
    assert!(
        alternatives[0].entry[0].abs() > 300.0 + car.radius
            || -alternatives[0].entry[2] > -entry[2] + 300.0 + car.radius
    );
    assert!(alternatives[0].approach_distance > 0.0);
}
#[test]
fn static_wall_occupancy_distinguishes_preferred_space_from_the_footprint() {
    let track = Track {
        trackers: [-300, 300]
            .map(|x| crate::legacy_physics::Tracker {
                source_object: None,
                x,
                y: 0,
                z: 0,
                radx: 100,
                rady: 1000,
                radz: 100,
                xy: 90,
                zy: 0,
                skid: 0,
                damage: 3,
                notwall: false,
            })
            .to_vec(),
        ..Track::default()
    };
    let map = NavigationMap::new(&track);
    let point = [0.0, 44.0, 0.0];
    assert!(map.overlaps(&track, point, 310.0));
    assert!(!map.overlaps(&track, point, 65.0));
    assert!(!map.overlaps(&track, [0.0, 3044.0, 0.0], 310.0));
    assert!(
        map.clearance(&track, point, point, 310.0).is_none(),
        "zero-length directed rays do not test occupancy"
    );
}
