//! Wall position constraints must not depend on an individual wheel's velocity.
use super::*;
use crate::definition::RaceDefinition;

fn separating_wheel_impact(hz: u32, z_axis: bool, sign: i32, radius: i32) -> Simulation {
    let wall = Tracker {
        x: if z_axis { 0 } else { sign * radius },
        y: -5000,
        z: if z_axis { sign * radius } else { 0 },
        radx: if z_axis { 10_000 } else { radius },
        rady: 7100,
        radz: if z_axis { radius } else { 10_000 },
        xy: if z_axis { 0 } else { sign * 90 },
        zy: if z_axis { sign * 90 } else { 0 },
        skid: 0,
        damage: 1,
        notwall: false,
    };
    let track = Track {
        trackers: vec![wall],
        ..Track::default()
    };
    let definition = RaceDefinition::new(track, vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
    let mut simulation = Simulation::from_definition(&definition);
    let entity = simulation.entities[0];
    let direction = sign as f32;
    let (coordinates, extent) = {
        let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
        let coordinates = if z_axis {
            body.geometry.keyz
        } else {
            body.geometry.keyx
        };
        let extent = coordinates.map(|v| sign * v).into_iter().max().unwrap();
        body.x = if z_axis {
            0.0
        } else {
            direction * (-(extent as f32) - 1.0)
        };
        body.z = if z_axis {
            direction * (-(extent as f32) - 1.0)
        } else {
            0.0
        };
        (coordinates, extent)
    };
    {
        let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
        let velocity = coordinates.map(|v| {
            if sign * v == extent {
                -10.0 * direction
            } else {
                100.0 * direction
            }
        });
        if z_axis {
            physics.scz = velocity;
        } else {
            physics.scx = velocity;
        }
        physics.mtouch = false;
        physics.wtouch = false;
    }
    simulation
}

#[test]
fn separating_wheels_do_not_let_the_chassis_drift_through_a_wall() {
    for hz in [20, 21, 60, 120, 240] {
        for z_axis in [false, true] {
            for sign in [-1, 1] {
                let mut simulation = separating_wheel_impact(hz, z_axis, sign, 600);
                let direction = sign as f32;
                for _ in 0..3 {
                    simulation.step([Input::NEUTRAL]);
                    let state = simulation.snapshot();
                    let car = &state.cars[0];
                    let coordinates = if z_axis {
                        car.body.geometry.keyz
                    } else {
                        car.body.geometry.keyx
                    };
                    let center = if z_axis { car.body.z } else { car.body.x };
                    let penetration = coordinates
                        .map(|v| direction * (center + v as f32))
                        .into_iter()
                        .fold(f32::NEG_INFINITY, f32::max);
                    assert!(
                        penetration <= 0.001,
                        "{hz} Hz axis_z={z_axis} sign={sign}: wheel penetrated by {penetration}"
                    );
                }
            }
        }
    }
}

#[test]
fn resolving_separating_contact_does_not_add_an_impact_impulse() {
    for hz in [20, 21, 60, 120, 240] {
        for z_axis in [false, true] {
            for sign in [-1, 1] {
                for radius in [100, 287, 600] {
                    let mut simulation = separating_wheel_impact(hz, z_axis, sign, radius);
                    let before = simulation.snapshot();
                    simulation.step([Input::NEUTRAL]);
                    let state = simulation.snapshot();
                    let old = &before.cars[0];
                    let car = &state.cars[0];
                    let velocity = if z_axis {
                        car.physics.scz
                    } else {
                        car.physics.scx
                    };
                    let previous = if z_axis {
                        old.physics.scz
                    } else {
                        old.physics.scx
                    };
                    assert_eq!(
                        velocity, previous,
                        "positional correction invented a wall impulse at {hz} Hz"
                    );
                    assert_eq!(
                        car.physics.hitmag, old.physics.hitmag,
                        "separating contact added impact damage"
                    );
                }
            }
        }
    }
}

#[test]
fn a_separating_car_on_the_open_back_is_not_snapped_to_the_front() {
    for hz in [20, 21, 60, 120, 240] {
        for z_axis in [false, true] {
            for sign in [-1, 1] {
                for radius in [100, 287, 600] {
                    let mut simulation = separating_wheel_impact(hz, z_axis, sign, radius);
                    let entity = simulation.entities[0];
                    let direction = sign as f32;
                    {
                        let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
                        if z_axis {
                            body.z = 200.0 * direction;
                        } else {
                            body.x = 200.0 * direction;
                        }
                    }
                    {
                        let mut physics =
                            simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
                        if z_axis {
                            physics.scz.fill(-10.0 * direction);
                        } else {
                            physics.scx.fill(-10.0 * direction);
                        }
                    }
                    simulation.step([Input::NEUTRAL]);
                    let state = simulation.snapshot();
                    let car = &state.cars[0];
                    let center = if z_axis { car.body.z } else { car.body.x };
                    let expected =
                        direction * (200.0 - 10.0 * LEGACY_UPDATES_PER_SECOND / hz as f32);
                    assert!(
                        (center - expected).abs() < 0.001,
                        "{hz} Hz axis_z={z_axis} sign={sign} snapped a back-face arrival: {center} versus {expected}"
                    );
                    assert_eq!(car.physics.hitmag, 0);
                }
            }
        }
    }
}

#[test]
fn separating_wall_contacts_replay_through_ggrs() {
    for hz in [120, 240] {
        for z_axis in [false, true] {
            for sign in [-1, 1] {
                let mut reference = separating_wheel_impact(hz, z_axis, sign, 600);
                let mut replay =
                    crate::rollback::SyncTest::new(separating_wheel_impact(hz, z_axis, sign, 600))
                        .unwrap();
                for tick in 0..hz * 2 {
                    let input = [Input::from_bits(Input::UP).unwrap()];
                    reference.step(input);
                    replay.step(input).unwrap();
                    assert_eq!(
                        reference.snapshot(),
                        replay.snapshot(),
                        "{hz} Hz axis_z={z_axis} sign={sign} tick={tick}"
                    );
                }
                assert!(replay.state.rollbacks > 0);
                assert!(replay.state.replayed_frames > 0);
            }
        }
    }
}

fn resting_wall_driver(hz: u32) -> Simulation {
    let mut simulation = separating_wheel_impact(hz, true, 1, 600);
    let entity = simulation.entities[0];
    {
        let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
        body.z = -(body.geometry.keyz.into_iter().max().unwrap() as f32);
    }
    {
        let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.scx = [0.0; 4];
        physics.scz = [0.0; 4];
        physics.mtouch = true;
        physics.wtouch = true;
    }
    simulation
}

#[test]
fn a_resting_car_can_drive_along_a_wall_instead_of_jittering_in_place() {
    for hz in [21, 120, 240] {
        let mut simulation = resting_wall_driver(hz);
        let width = simulation.snapshot().cars[0].body.geometry.keyx;
        let width = (width.into_iter().max().unwrap() - width.into_iter().min().unwrap()) as f32;
        let mut progress = 0.0_f32;
        for _ in 0..hz * 3 {
            simulation.step([Input::from_bits(Input::UP | Input::LEFT).unwrap()]);
            progress = progress.max(simulation.snapshot().cars[0].body.x.abs());
        }
        assert!(
            progress > width,
            "{hz} Hz full throttle/steering only jittered {progress} units along the wall (car width {width})"
        );
    }
}

#[test]
fn wall_pressure_does_not_bounce_but_a_real_slow_impact_does() {
    for hz in [20, 21, 60, 120, 240] {
        for incoming in [0.0, 0.5] {
            let mut simulation = resting_wall_driver(hz);
            let entity = simulation.entities[0];
            {
                let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
                physics.speed = incoming;
                physics.scz.fill(incoming);
            }
            simulation.step([Input::from_bits(Input::UP).unwrap()]);
            let state = simulation.snapshot();
            let car = &state.cars[0];
            let bounced = car.physics.scz.iter().any(|v| *v < 0.0);
            assert_eq!(
                bounced,
                incoming > 0.0,
                "{hz} Hz incoming={incoming} misclassified drive pressure versus impact: {:?}",
                car.physics.scz
            );
            assert_eq!(
                car.physics.skid == 2,
                incoming > 0.0,
                "{hz} Hz incoming={incoming} incorrectly armed impact speed reconciliation"
            );
        }
    }
}

#[test]
fn steering_off_a_resting_wall_replays_through_ggrs() {
    for hz in [120, 240] {
        let mut reference = resting_wall_driver(hz);
        let mut replay = crate::rollback::SyncTest::new(resting_wall_driver(hz)).unwrap();
        for tick in 0..hz * 3 {
            let input = [Input::from_bits(Input::UP | Input::LEFT).unwrap()];
            reference.step(input);
            replay.step(input).unwrap();
            assert_eq!(
                reference.snapshot(),
                replay.snapshot(),
                "{hz} Hz pressure recovery diverged at tick {tick}"
            );
        }
        assert!(replay.state.rollbacks > 0);
        assert!(replay.state.replayed_frames > 0);
    }
}

#[test]
#[ignore = "bounded diagnosis of steering while pressed against a wall"]
fn trace_resting_wall_driver() {
    for hz in [21, 120, 240] {
        let mut simulation = resting_wall_driver(hz);
        for tick in 0..hz * 3 {
            simulation.step([Input::from_bits(Input::UP | Input::LEFT).unwrap()]);
            if tick % (hz / 4).max(1) == 0 || tick == hz * 3 - 1 {
                let state = simulation.snapshot();
                let car = &state.cars[0];
                println!(
                    "PRESS hz={hz} tick={tick} x={:.3} z={:.3} yaw={:.4} steer={:.3} speed={:.3} skid={} vx={:?} vz={:?}",
                    car.body.x,
                    car.body.z,
                    car.body.xz,
                    car.body.wxz,
                    car.physics.speed,
                    car.physics.skid,
                    car.physics.scx,
                    car.physics.scz
                );
            }
        }
    }
}
