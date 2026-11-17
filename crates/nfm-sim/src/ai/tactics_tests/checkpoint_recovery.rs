//! Required gates remain valid from either side after a displaced landing.
use super::*;
use crate::stage::RoutePoint;

fn course(axis: Axis, hz: u32) -> RaceDefinition {
    let position = |distance| match axis {
        Axis::X => [distance, 250, 0],
        Axis::Z => [0, 250, distance],
    };
    let checkpoint = |distance| {
        let [x, y, z] = position(distance);
        Checkpoint { x, z, axis, y }
    };
    RaceDefinition::new(
        Track {
            trackers: vec![],
            checkpoints: vec![checkpoint(8000), checkpoint(24000)],
            route: [0, 8000, 16000, 24000]
                .into_iter()
                .enumerate()
                .map(|(i, distance)| RoutePoint {
                    position: position(distance),
                    kind: i8::from(i == 1 || i == 3),
                })
                .collect(),
            ..Track::default()
        },
        vec![CarDefinition::tornado(); 2],
        0,
    )
    .unwrap()
    .with_bots(1)
    .unwrap()
    .with_ai_profiles(&[Profile {
        goals: vec![Goal::Race(Racing::default())],
        ..Profile::advanced_racer()
    }])
    .unwrap()
    .with_tick_hz(hz)
    .unwrap()
}

fn crossing(axis: Axis, hz: u32, direction: f32, lateral: f32, yaw_offset: f32, height: f32) {
    let def = course(axis, hz);
    let mut sim = Simulation::from_definition(&def);
    let mut start = sim.snapshot();
    place(&mut start, 0, 100_000.0, 100_000.0, 0.0);
    let along = 8000.0 - direction * 2000.0;
    let (x, z, yaw) = match axis {
        Axis::X => (along, lateral, -90.0 * direction),
        Axis::Z => (lateral, along, if direction > 0.0 { 0.0 } else { 180.0 }),
    };
    place(&mut start, 1, x, z, 100.0);
    let car = &mut start.cars[1];
    car.body.xz = yaw + yaw_offset;
    car.physics.speed = 100.0 * libm::cosf(yaw_offset.to_radians());
    car.body.y -= height;
    if height > 0.0 {
        car.physics.scy.fill(60.0);
        car.physics.wtouch = false;
        car.physics.mtouch = false;
        car.physics.gtouch = false;
    }
    car.physics.scx.fill(if matches!(axis, Axis::X) {
        direction * 100.0
    } else {
        0.0
    });
    car.physics.scz.fill(if matches!(axis, Axis::Z) {
        direction * 100.0
    } else {
        0.0
    });
    sim.restore(&start);
    let mut replay = replay(&sim, &def);
    let mut collected = false;
    for _ in 0..hz * 10 {
        sim.step([Input::NEUTRAL]);
        replay.step([Input::NEUTRAL]).unwrap();
        assert_eq!(sim.snapshot(), replay.snapshot());
        if sim.snapshot().cars[1].progress.next_checkpoint == 1 {
            collected = true;
            break;
        }
    }
    let state = sim.snapshot();
    let body = &state.cars[1].body;
    assert!(
        collected,
        "{hz} Hz {axis:?} direction={direction} lateral={lateral} yaw_offset={yaw_offset}: missed gate at ({}, {}) yaw={}",
        body.x, body.z, body.xz
    );
}

#[test]
fn a_grounded_car_on_either_side_collects_the_gate_and_replays() {
    for hz in [21, 120] {
        for axis in [Axis::X, Axis::Z] {
            for direction in [-1.0, 1.0] {
                crossing(axis, hz, direction, 0.0, 0.0, 0.0);
            }
        }
    }
}

#[test]
fn displaced_sideways_landings_recover_through_either_side_of_the_gate() {
    for hz in [21, 120] {
        for axis in [Axis::X, Axis::Z] {
            for direction in [-1.0, 1.0] {
                for yaw in [-90.0, 90.0, 180.0] {
                    crossing(axis, hz, direction, 1000.0, yaw, 300.0);
                }
            }
        }
    }
}
