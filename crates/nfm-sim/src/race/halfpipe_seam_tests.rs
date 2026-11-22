//! The actual paired halfpipe.rad layout on Ghosts and Magic (stage 20).
use super::*;
use crate::definition::RaceDefinition;

fn track(with_inner_walls: bool) -> Track {
    let model =
        crate::model::Model::parse_object(include_str!("../../../../assets/models/halfpipe.rad"))
            .unwrap();
    let trackers = [0, 1960]
        .into_iter()
        .enumerate()
        .flat_map(|(object, x)| {
            model
                .trackers()
                .iter()
                .enumerate()
                .filter(move |(index, _)| {
                    with_inner_walls || !matches!((object, *index), (0, 7) | (1, 6))
                })
                .map(move |(_, tracker)| {
                    let mut placed = crate::stage::transformed_tracker(tracker, [x, 250, 0], 0);
                    placed.source_object = Some(object);
                    placed
                })
        })
        .collect();
    Track {
        trackers,
        ..Track::default()
    }
}

fn simulation(hz: u32, fixes: bool, with_inner_walls: bool) -> Simulation {
    let definition =
        RaceDefinition::new(track(with_inner_walls), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap()
            .with_java_bug_fixes(fixes);
    let mut sim = Simulation::from_definition(&definition);
    let entity = sim.entities[0];
    {
        let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = 0.0;
        body.y = 166.0;
        body.z = -700.0;
        body.xz = -90.0;
    }
    {
        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.speed = 120.0;
        physics.scx = [120.0; 4];
    }
    sim
}

fn along_seam(hz: u32, with_inner_walls: bool) -> Simulation {
    let mut sim = simulation(hz, true, with_inner_walls);
    let entity = sim.entities[0];
    {
        let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = 980.0;
        body.z = -700.0;
        body.xz = 0.0;
    }
    {
        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.scx = [0.0; 4];
        physics.scz = [120.0; 4];
    }
    sim
}

#[test]
fn along_the_join_the_hidden_caps_do_not_impulse_a_supported_wheel() {
    for hz in [21, 120] {
        let mut full = along_seam(hz, true);
        let mut control = along_seam(hz, false);
        let mut replay = crate::rollback::SyncTest::new(along_seam(hz, true)).unwrap();
        for tick in 0..hz * 2 {
            let input = [Input::from_bits(Input::UP).unwrap()];
            full.step(input);
            control.step(input);
            replay.step(input).unwrap();
            let actual = full.snapshot();
            let without_caps = control.snapshot();
            assert_eq!(actual, replay.snapshot(), "{hz} Hz rollback at {tick}");
            let a = &actual.cars[0];
            let b = &without_caps.cars[0];
            assert_eq!(
                (
                    [
                        a.body.x, a.body.y, a.body.z, a.body.xz, a.body.xy, a.body.zy
                    ],
                    a.physics.scx,
                    a.physics.scy,
                    a.physics.scz,
                    a.physics.hitmag
                ),
                (
                    [
                        b.body.x, b.body.y, b.body.z, b.body.xz, b.body.xy, b.body.zy
                    ],
                    b.physics.scx,
                    b.physics.scy,
                    b.physics.scz,
                    b.physics.hitmag
                ),
                "{hz} Hz internal cap changed motion or damage at tick {tick}",
            );
        }
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
fn original_halfpipe_trackers_match_the_independent_java_fixture() {
    let actual = track(true)
        .trackers
        .into_iter()
        .map(|t| [t.x, t.y, t.z, t.xy, t.zy, t.radx, t.rady, t.radz])
        .collect::<Vec<_>>();
    let shape = [
        [0, -297, 210, 0, 90, 980, 490, 210],
        [0, -555, 700, 0, 0, 980, 210, 490],
        [0, 24, -169, 0, -32, 980, 175, 315],
        [0, 169, -529, 0, -14, 980, 140, 315],
        [0, 234, -914, 0, -5, 980, 140, 280],
        [0, 187, 1085, 0, -90, 980, 70, 140],
        [-875, 187, 235, 90, 0, 140, 70, 954],
        [875, 187, 235, -90, 0, 140, 70, 954],
    ];
    for object in 0..2 {
        for index in 0..8 {
            let mut expected = shape[index];
            expected[0] += i32::try_from(object).unwrap() * 1960;
            assert_eq!(
                actual[object * 8 + index],
                expected,
                "object={object} tracker={index}"
            );
        }
    }
}

#[test]
fn java_crosses_the_shared_halfpipe_edge_without_wall_damage() {
    let rows = include_str!("../../tests/fixtures/halfpipe_seam.csv")
        .lines()
        .map(|line| line.split(',').collect::<Vec<_>>())
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 48);
    for control in 0..2 {
        let run = &rows[control * 24..(control + 1) * 24];
        assert!(run.iter().all(|row| row[6] == "0" && row[7] == "-1"));
        assert!(run.last().unwrap()[2].parse::<i32>().unwrap() > 1960);
    }
    // Removing the hidden inner walls does not affect the original driving
    // result. The source's earlier slope contact owns these probes.
    for tick in 0..24 {
        assert_eq!(rows[tick][2..], rows[tick + 24][2..]);
    }
}

#[test]
#[ignore = "descriptive comparison of source ordering and repaired wall eligibility"]
fn report_halfpipe_seam_contact() {
    for hz in [21, 120] {
        for fixes in [false, true] {
            for inner in [true, false] {
                let mut sim = simulation(hz, fixes, inner);
                let mut maximum_loss = 0.0_f32;
                let mut previous = 120.0_f32;
                for _ in 0..hz {
                    sim.world
                        .get_mut::<VehiclePhysics>(sim.entities[0])
                        .unwrap()
                        .power = 98.0;
                    sim.step([Input::from_bits(Input::UP).unwrap()]);
                    let state = sim.snapshot();
                    maximum_loss = maximum_loss.max(previous - state.cars[0].physics.speed);
                    previous = state.cars[0].physics.speed;
                }
                let state = sim.snapshot();
                let car = &state.cars[0];
                println!(
                    "HALFPIPE hz={hz} fixes={fixes} inner={inner} x={:.3} z={:.3} speed={:.3} damage={} max_speed_loss={maximum_loss:.3}",
                    car.body.x, car.body.z, car.physics.speed, car.physics.hitmag
                );
            }
        }
    }
}

#[test]
fn repaired_walls_preserve_the_sources_traversable_halfpipe_join() {
    for hz in [20, 21, 60, 120, 240] {
        let mut full = simulation(hz, true, true);
        let mut without_caps = simulation(hz, true, false);
        for _ in 0..hz {
            for sim in [&mut full, &mut without_caps] {
                sim.world
                    .get_mut::<VehiclePhysics>(sim.entities[0])
                    .unwrap()
                    .power = 98.0;
                sim.step([Input::from_bits(Input::UP).unwrap()]);
            }
            let full = full.snapshot();
            let control = without_caps.snapshot();
            let (a, b) = (&full.cars[0], &control.cars[0]);
            assert_eq!(
                [a.body.x, a.body.y, a.body.z, a.physics.speed],
                [b.body.x, b.body.y, b.body.z, b.physics.speed],
                "{hz} Hz hidden cap changed motion"
            );
            assert_eq!(a.physics.hitmag, 0, "{hz} Hz hidden cap caused damage");
        }
        assert!(
            full.snapshot().cars[0].body.x > 1960.0,
            "{hz} Hz car must reach the second half-pipe"
        );
    }
}

#[test]
#[ignore = "diagnose paths along the paired-pipe seam"]
fn report_driving_along_halfpipe_seam() {
    for hz in [21, 120] {
        for fixes in [false, true] {
            for x in [800.0_f32, 980.0, 1160.0] {
                for direction in [-1.0_f32, 1.0] {
                    for walls in [false, true] {
                        let mut sim = simulation(hz, fixes, walls);
                        let e = sim.entities[0];
                        {
                            let mut body = sim.world.get_mut::<VehicleBody>(e).unwrap();
                            body.x = x;
                            body.z = -700.0 * direction;
                            body.xz = if direction > 0.0 { 0.0 } else { 180.0 };
                        }
                        {
                            let mut physics = sim.world.get_mut::<VehiclePhysics>(e).unwrap();
                            physics.scx = [0.0; 4];
                            physics.scz = [120.0 * direction; 4];
                        }
                        for _ in 0..hz * 2 {
                            sim.step([Input::from_bits(Input::UP).unwrap()]);
                        }
                        let c = &sim.snapshot().cars[0];
                        println!(
                            "SEAM hz={hz} fixes={fixes} x={x} dir={direction} walls={walls} end_x={} end_z={} speed={} damage={}",
                            c.body.x, c.body.z, c.physics.speed, c.physics.hitmag
                        );
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "compare AI wall queries across the half-pipe join"]
fn report_halfpipe_ai_wall_queries() {
    use crate::ai::perception::{TrackIndex, TrackView};
    for caps in [false, true] {
        let track = track(caps);
        let index = TrackIndex::new(&track);
        let view = TrackView {
            track: &track,
            index: &index,
        };
        for z in [-700.0, -200.0, 200.0, 700.0] {
            let hit = view.wall_clearance([0.0, 84.0, -z], [1960.0, 84.0, -z], 100.0);
            println!("AI_SEAM caps={caps} z={z} hit={hit:?}");
        }
    }
}

#[test]
#[ignore = "identify first cap-dependent response for the along-seam case"]
#[allow(
    clippy::float_cmp,
    reason = "Trace the first bit-identical deterministic state divergence"
)]
fn report_halfpipe_seam_first_difference() {
    for hz in [21, 120] {
        let mut control = simulation(hz, true, false);
        let mut full = simulation(hz, true, true);
        for sim in [&mut control, &mut full] {
            let entity = sim.entities[0];
            let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
            body.x = 980.0;
            body.z = -700.0;
            body.xz = 0.0;
            let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.scx = [0.0; 4];
            physics.scz = [120.0; 4];
        }
        for tick in 0..hz * 2 {
            control.step([Input::from_bits(Input::UP).unwrap()]);
            let trace = crate::legacy_physics::contact_trace::capture(|| {
                full.step([Input::from_bits(Input::UP).unwrap()]);
            });
            let a = control.snapshot();
            let b = full.snapshot();
            let a = &a.cars[0];
            let b = &b.cars[0];
            let pa = [
                a.body.x,
                a.body.y,
                a.body.z,
                a.body.xz,
                a.body.xy,
                a.body.zy,
                a.physics.speed,
            ];
            let pb = [
                b.body.x,
                b.body.y,
                b.body.z,
                b.body.xz,
                b.body.xy,
                b.body.zy,
                b.physics.speed,
            ];
            if pa != pb
                || a.physics.scx != b.physics.scx
                || a.physics.scy != b.physics.scy
                || a.physics.scz != b.physics.scz
            {
                for sample in trace.iter().filter(|s| {
                    ["probe_start", "free", "collision", "projected"].contains(&s.stage)
                }) {
                    println!(
                        "SEAM_PHASE hz={hz} tick={tick} stage={} points={:?} vx={:?}",
                        sample.stage, sample.points, sample.lateral_velocity
                    );
                }
                println!(
                    "SEAM_FIRST hz={hz} tick={tick} without={pa:?} with={pb:?} ax={:?} bx={:?} ay={:?} by={:?} az={:?} bz={:?}",
                    a.physics.scx,
                    b.physics.scx,
                    a.physics.scy,
                    b.physics.scy,
                    a.physics.scz,
                    b.physics.scz
                );
                break;
            }
        }
    }
}

#[test]
fn java_along_join_motion_does_not_depend_on_internal_caps() {
    let rows: Vec<Vec<_>> = include_str!("../../tests/fixtures/halfpipe_seam_along.csv")
        .lines()
        .map(|line| line.split(',').collect())
        .collect();
    assert_eq!(rows.len(), 84);
    for tick in 0..42 {
        assert_eq!(
            &rows[tick][2..7],
            &rows[tick + 42][2..7],
            "Java tick {tick}"
        );
    }
}

#[test]
fn ai_can_plan_across_a_supported_join_but_still_sees_exposed_walls() {
    use crate::ai::perception::TrackIndex;
    let track = track(true);
    let index = TrackIndex::new(&track);
    let view = index.view(&track);
    let start = [0.0, 84.0, 700.0];
    let end = [1960.0, 84.0, 700.0];
    assert!(view.wall_clearance(start, end, 100.0).is_none());
    assert!(view.ground_route(start, end, 100.0).is_ok());
    assert!(
        view.wall_clearance([-2000.0, 84.0, 700.0], start, 100.0)
            .is_some()
    );
    assert!(
        view.wall_clearance([0.0, 84.0, -200.0], [1960.0, 84.0, -200.0], 100.0)
            .is_some(),
        "outside the neighbouring support the cap remains an obstacle"
    );
}
