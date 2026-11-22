use super::*;

#[test]
fn batched_wheel_sweeps_preserve_full_wall_obstruction() {
    let walls: Vec<_> = [(90, 0), (-90, 0), (0, 90), (0, -90), (90, 90)]
        .into_iter()
        .flat_map(|(xy, zy)| {
            [0, 800].map(move |x| crate::legacy_physics::Tracker {
                source_object: None,
                x,
                y: 250,
                z: 0,
                radx: 100,
                rady: 75,
                radz: 200,
                xy,
                zy,
                skid: 0,
                damage: 1,
                notwall: false,
            })
        })
        .collect();
    let sweep = GroundSweep {
        view: None,
        walls: walls
            .iter()
            .enumerate()
            .map(|(i, wall)| SweepWall::new(i, wall))
            .collect(),
    };
    for x in [
        -500.0, -110.0, -100.0, -99.0, 0.0, 99.0, 100.0, 110.0, 500.0,
    ] {
        for y in [-100.0, 44.0, 100.0] {
            for z in [-201.0, -200.0, 0.0, 200.0, 201.0] {
                for delta in [
                    [0.0; 3],
                    [30.0, 0.0, 0.0],
                    [-30.0, 0.0, 0.0],
                    [0.0, 0.0, 30.0],
                    [0.0, 0.0, -30.0],
                    [900.0, 200.0, 500.0],
                ] {
                    let from = [x, y, z];
                    let to = std::array::from_fn(|a| from[a] + delta[a]);
                    for margin in [0.0, 30.0, 100.25, -500.0] {
                        assert_eq!(
                            sweep.blocked([from; 4], [to; 4], margin),
                            terrain::wall_clearance_in(walls.iter().enumerate(), from, to, margin)
                                .is_some(),
                            "{from:?} -> {to:?} margin={margin}"
                        );
                    }
                }
            }
        }
    }
    for x in -20..=20 {
        let from = std::array::from_fn(|ray| {
            [
                x as f32 * 37.0 + ray as f32 * 150.0,
                44.0 + ray as f32 * 50.0,
                -600.0,
            ]
        });
        let to =
            std::array::from_fn(|ray| [from[ray][0] - ray as f32 * 100.0, from[ray][1], 600.0]);
        for margin in [0.0, 30.0, 100.25] {
            let reference = from.into_iter().zip(to).any(|(a, b)| {
                terrain::wall_clearance_in(walls.iter().enumerate(), a, b, margin).is_some()
            });
            assert_eq!(sweep.blocked(from, to, margin), reference);
        }
    }
    for coordinate in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let from = [coordinate, 44.0, 0.0];
        let to = [0.0, 44.0, 0.0];
        assert_eq!(
            sweep.blocked([from; 4], [to; 4], 0.0),
            terrain::wall_clearance_in(walls.iter().enumerate(), from, to, 0.0).is_some()
        );
    }
}

#[test]
fn indexed_material_queries_preserve_source_order_height_independence_and_boundaries() {
    let make = |radius, y, skid| crate::legacy_physics::Tracker {
        source_object: None,
        x: 0,
        y,
        z: 0,
        radx: radius,
        rady: 200,
        radz: radius,
        xy: 0,
        zy: 0,
        skid,
        damage: 1,
        notwall: true,
    };
    let mut wall = make(500, 250, 4);
    wall.zy = 90;
    let track = Track {
        // The large cell fallback is interleaved in authored order with local
        // entries. A raised patch still sets source material below its deck.
        trackers: vec![
            make(1000, 250, 1),
            make(100_000, 250, 2),
            make(500, -1000, 0),
            wall,
        ],
        ..Track::default()
    };
    let index = TrackIndex::new(&track);
    let view = TrackView {
        track: &track,
        index: &index,
    };
    let materials = view.material_window([0.0, 44.0, 0.0], 2500.0);
    for x in [
        -2500.0, -1000.0, -500.0, -499.0, 0.0, 499.0, 500.0, 1000.0, 2500.0,
    ] {
        for z in [-2500.0, -500.0, 0.0, 500.0, 2500.0] {
            for y in [44.0, 2000.0] {
                let expected = terrain::grip_scale(crate::legacy_physics::surface_skid(
                    &track.trackers,
                    [x, -z],
                ));
                assert_eq!(view.grip_scale([x, y, z]), expected);
                assert_eq!(
                    terrain::grip_scale(crate::legacy_physics::surface_skid(&materials, [x, -z])),
                    expected
                );
            }
        }
    }
    assert_eq!(view.surface_below([0.0, 44.0, 0.0]).unwrap().skid, Some(1));
    assert_eq!(
        view.grip_scale([0.0, 44.0, 0.0]),
        1.0,
        "support material and the source arcade tyre classification are distinct queries"
    );
}
use crate::{
    race::{Axis, Checkpoint},
    stage::RoutePoint,
};
fn track() -> Track {
    Track {
        trackers: vec![],
        checkpoints: vec![
            Checkpoint {
                x: 0,
                y: 250,
                z: 0,
                axis: Axis::Z,
            },
            Checkpoint {
                x: 0,
                y: 250,
                z: 10_000,
                axis: Axis::Z,
            },
        ],
        route: vec![
            RoutePoint {
                position: [0, 250, 0],
                kind: 1,
            },
            RoutePoint {
                position: [0, 250, 5_000],
                kind: -2,
            },
            RoutePoint {
                position: [0, 250, 10_000],
                kind: 1,
            },
            RoutePoint {
                position: [0, 250, 15_000],
                kind: -3,
            },
            RoutePoint {
                position: [40_000, 250, 20_000],
                kind: 0,
            },
        ],
        ..Track::default()
    }
}
#[test]
fn route_queries_are_gate_bounded_preserve_hints_and_measure_lateral_error() {
    let track = track();
    let index = TrackIndex::new(&track);
    let view = TrackView {
        track: &track,
        index: &index,
    };
    let progress = Progress {
        next_checkpoint: 1,
        ..Progress::default()
    };
    let route = view.project([300., 0., -2000.], 0., &progress).unwrap();
    assert!((route.lateral_offset - 300.0).abs() < 0.01);
    assert!(route.heading_error.abs() < 0.01);
    assert!((route.distance - 2000.0).abs() < 0.01);
    assert!((route.distance_to_gate - 8000.0).abs() < 0.01);
    let ramp = view.ahead(route, 2000.0).unwrap();
    assert_eq!(ramp.kind, -2);
    assert_eq!(ramp.position, [0., 0., -4000.]);
    let gate = view.ahead(route, 50_000.0).unwrap();
    assert!(gate.checkpoint);
    assert_eq!(gate.position, [0., 0., -10_000.]);
    let next_lap = Progress {
        completed_laps: 1,
        ..progress
    };
    let later = view.project([300., 0., -2000.], 0., &next_lap).unwrap();
    assert!((later.distance - route.distance - 20_000.0).abs() < 0.01);
}
#[test]
fn terrain_queries_distinguish_physical_bridge_levels() {
    let mut track = track();
    track.trackers.push(crate::legacy_physics::Tracker {
        source_object: None,
        x: 0,
        y: -750,
        z: 0,
        radx: 1000,
        rady: 200,
        radz: 1000,
        xy: 0,
        zy: 0,
        skid: 2,
        damage: 1,
        notwall: false,
    });
    let index = TrackIndex::new(&track);
    let view = TrackView {
        track: &track,
        index: &index,
    };
    assert_eq!(
        view.surface_below([0., 500., 0.]).unwrap().kind,
        SurfaceKind::Ground
    );
    let deck = view.surface_below([0., 1500., 0.]).unwrap();
    assert_eq!(deck.position[1], 1000.0);
    assert_eq!(deck.kind, SurfaceKind::Tracker(0));
    assert_eq!(deck.skid, Some(2));
    let below = index
        .terrain
        .landing(&track, [0., 500., 0.], [0.; 3], 44.)
        .unwrap();
    let above = index
        .terrain
        .landing(&track, [0., 1500., 0.], [0.; 3], 44.)
        .unwrap();
    assert_eq!(below.surface.kind, SurfaceKind::Ground);
    assert_eq!(above.surface.kind, SurfaceKind::Tracker(0));
}
#[test]
fn ground_level_authored_support_retains_roughness_metadata() {
    let mut track = track();
    track.trackers.push(crate::legacy_physics::Tracker {
        source_object: None,
        x: 0,
        y: 250,
        z: 0,
        radx: 1000,
        rady: 200,
        radz: 1000,
        xy: 0,
        zy: 0,
        skid: 2,
        damage: 1,
        notwall: false,
    });
    let index = TrackIndex::new(&track);
    let surface = index.view(&track).surface_below([0., 500., 0.]).unwrap();
    assert_eq!(surface.kind, SurfaceKind::Tracker(0));
    assert_eq!(surface.skid, Some(2));
    assert_eq!(surface.position[1], 0.0);
}
#[test]
fn ramp_forecast_uses_future_horizontal_position_and_slope_normal() {
    let mut track = track();
    track.trackers.push(crate::legacy_physics::Tracker {
        source_object: None,
        x: 3000,
        y: -750,
        z: 0,
        radx: 1000,
        rady: 2000,
        radz: 1000,
        xy: 30,
        zy: 0,
        skid: 0,
        damage: 1,
        notwall: false,
    });
    let index = TrackIndex::new(&track);
    let impact = index
        .terrain
        .landing(&track, [0., 3000., 0.], [140., 0., 0.], 44.)
        .unwrap();
    assert_eq!(impact.surface.kind, SurfaceKind::Tracker(0));
    assert!(impact.surface.position[0] > 2000.0);
    assert!((impact.surface.normal[0] - 0.5).abs() < 0.01);
    assert!(impact.seconds > 0.0 && impact.sampling_seconds <= 0.025);
}

#[test]
fn observations_expose_actual_contacts_and_power_dependent_handling() {
    use crate::{definition::RaceDefinition, race::Simulation};
    let definition = RaceDefinition::practice(crate::roster::PlayerCount::new(1).unwrap());
    let mut sim = Simulation::from_definition(&definition);
    assert!(sim.ai_observations().is_empty());
    let mut state = sim.snapshot();
    let car = &mut state.cars[0];
    car.physics.mtouch = false;
    car.physics.wtouch = true;
    car.physics.capsized = true;
    car.physics.power = 30.0;
    car.physics.speed = 40.0;
    sim.restore(&state);
    sim.step([Input::NEUTRAL]);
    let me = &sim.ai_observations()[0];
    assert!(me.contact.wheel_support && !me.contact.settling_support && me.contact.capsized);
    assert_eq!(me.power, 30.0);
    let acceleration = me.ground_speed_change(Input::from_bits(Input::UP).unwrap());
    let braking = me.ground_speed_change(Input::from_bits(Input::DOWN).unwrap());
    assert!(acceleration > 0.0 && braking < 0.0);
    let mut full = me.clone();
    full.power = 98.0;
    assert!(full.ground_speed_change(Input::from_bits(Input::UP).unwrap()) > acceleration);
}
#[test]
fn wall_queries_share_the_driver_clearance_model_and_ignore_other_levels() {
    let mut track = track();
    track.trackers.push(crate::legacy_physics::Tracker {
        source_object: None,
        x: 0,
        y: 0,
        z: 2000,
        radx: 1000,
        rady: 1000,
        radz: 100,
        xy: 0,
        zy: 90,
        skid: 0,
        damage: 1,
        notwall: false,
    });
    let index = TrackIndex::new(&track);
    let view = index.view(&track);
    let hit = view
        .wall_clearance([0., 0., 0.], [0., 0., -5000.], 100.)
        .unwrap();
    assert_eq!(hit.tracker, 0);
    assert!((hit.distance - 1800.0).abs() < 0.01);
    assert!(
        view.wall_clearance([0., 5000., 0.], [0., 5000., -5000.], 100.)
            .is_none()
    );
}

#[test]
fn swept_wall_queries_use_the_height_at_the_crossing() {
    let mut track = track();
    track.trackers.push(crate::legacy_physics::Tracker {
        source_object: None,
        x: 0,
        y: 0,
        z: 4000,
        radx: 1000,
        rady: 1000,
        radz: 100,
        xy: 0,
        zy: 90,
        skid: 0,
        damage: 1,
        notwall: false,
    });
    let index = TrackIndex::new(&track);
    let view = index.view(&track);
    assert!(
        view.wall_clearance([0., 3000., 0.], [0., 0., -5000.], 100.)
            .is_some()
    );
    assert!(
        view.wall_clearance([0., 0., 0.], [0., 3000., -5000.], 100.)
            .is_none()
    );
}

#[test]
fn wall_visibility_is_directed_and_empty_trackers_do_not_become_obstacles() {
    for z_axis in [false, true] {
        for sign in [-1, 1] {
            let barrier = crate::legacy_physics::Tracker {
                source_object: None,
                x: if z_axis { 0 } else { sign * 600 },
                y: -5000,
                z: if z_axis { sign * 600 } else { 0 },
                radx: if z_axis { 1000 } else { 600 },
                rady: 7100,
                radz: if z_axis { 600 } else { 1000 },
                xy: if z_axis { 0 } else { sign * 90 },
                zy: if z_axis { sign * 90 } else { 0 },
                skid: 0,
                damage: 1,
                notwall: false,
            };
            let mut track = track();
            track.trackers = vec![barrier];
            let axis = if z_axis { 2 } else { 0 };
            let inward = if z_axis { -sign as f32 } else { sign as f32 };
            let mut front = [0.0; 3];
            front[axis] = -inward * 1000.0;
            let mut back = [0.0; 3];
            back[axis] = inward * 1000.0;
            let index = TrackIndex::new(&track);
            let view = index.view(&track);
            assert!(view.wall_clearance(front, back, 100.0).is_some());
            assert!(view.wall_clearance(back, front, 100.0).is_none());
            assert!(view.ground_route(front, back, 100.0).is_ok());
            assert!(
                view.ground_route(back, front, 100.0)
                    .is_ok_and(|r| r.points().len() == 1)
            );
            for zero_axis in 0..3 {
                let mut empty = track.clone();
                match zero_axis {
                    0 => empty.trackers[0].radx = 0,
                    1 => empty.trackers[0].rady = 0,
                    _ => empty.trackers[0].radz = 0,
                }
                let index = TrackIndex::new(&empty);
                assert!(
                    index
                        .view(&empty)
                        .wall_clearance(front, back, 100.0)
                        .is_none()
                );
            }
        }
    }
}

#[test]
fn raised_rough_artwork_does_not_become_an_ai_landing_surface() {
    use std::sync::Arc;
    let model=Arc::new(crate::model::Model::parse_object(
        "tracks(1)\n<track>\nradx(1000)\nradz(1000)\nskid(3)\n</track>\n<p>\np(-1000,-300,-1000)\np(1000,-300,-1000)\np(1000,-300,1000)\np(-1000,-300,1000)\n</p>"
    ).unwrap());
    let track = Track::parse_stage("chk(0,0,0,0,1)", |_| Ok(model.clone())).unwrap();
    let index = TrackIndex::new(&track);
    let view = index.view(&track);
    let ground = view.surface_below([0.0, 500.0, 0.0]).unwrap();
    assert_eq!(
        ground.position[1], 0.0,
        "collision support is flat despite 300 cm raised artwork"
    );
    assert_eq!(ground.skid, Some(3));
    let landing = index
        .terrain
        .landing(&track, [0.0, 500.0, 0.0], [0.0; 3], 44.0)
        .unwrap();
    assert_eq!(landing.surface.position[1], 0.0);
    assert_eq!(view.navigation().supports().len(), 1);
    assert!(
        track.objects[0].model.polygons()[0]
            .vertices
            .iter()
            .all(|p| p[1] == -300),
        "the original art is retained"
    );
}

#[test]
fn wheel_sweeps_respect_supported_seams_without_hiding_exposed_walls() {
    let model = crate::model::Model::parse_object(include_str!(
        "../../../../../assets/models/halfpipe.rad"
    ))
    .unwrap();
    let trackers = [0, 1960]
        .into_iter()
        .enumerate()
        .flat_map(|(owner, x)| {
            model.trackers().iter().map(move |tracker| {
                let mut tracker = crate::stage::transformed_tracker(tracker, [x, 250, 0], 0);
                tracker.source_object = Some(owner);
                tracker
            })
        })
        .collect();
    let track = Track {
        trackers,
        ..Track::default()
    };
    let index = TrackIndex::new(&track);
    let view = index.view(&track);
    let sweep = view.ground_sweep([0.0, 84.0, 700.0], 4000.0, 100.0);
    assert!(!sweep.blocked([[0.0, 84.0, 700.0]; 4], [[1960.0, 84.0, 700.0]; 4], 100.0));
    assert!(sweep.blocked([[-2000.0, 84.0, 700.0]; 4], [[0.0, 84.0, 700.0]; 4], 100.0));
}
