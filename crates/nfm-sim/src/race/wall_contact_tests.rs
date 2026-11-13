//! Wall position constraints must not depend on an individual wheel's velocity.
use super::*;
use crate::definition::RaceDefinition;

fn separating_wheel_impact(
    hz: u32,
    z_axis: bool,
    sign: i32,
    radius: i32,
    experimental: bool,
) -> Simulation {
    let wall = Tracker {
        source_object: None,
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
        .unwrap()
        .with_experimental_scaling(experimental);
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
                let mut simulation = separating_wheel_impact(hz, z_axis, sign, 600, true);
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
                    let mut simulation = separating_wheel_impact(hz, z_axis, sign, radius, true);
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
                    let mut simulation = separating_wheel_impact(hz, z_axis, sign, radius, true);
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
    for experimental in [false, true] {
        for hz in [20, 21, 120, 240] {
            for z_axis in [false, true] {
                for sign in [-1, 1] {
                    let mut reference =
                        separating_wheel_impact(hz, z_axis, sign, 600, experimental);
                    let mut replay = crate::rollback::SyncTest::new(separating_wheel_impact(
                        hz,
                        z_axis,
                        sign,
                        600,
                        experimental,
                    ))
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
}

fn resting_wall_driver(hz: u32, experimental: bool) -> Simulation {
    let mut simulation = separating_wheel_impact(hz, true, 1, 600, experimental);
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
        let mut simulation = resting_wall_driver(hz, true);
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
    check_wall_pressure_does_not_bounce_but_a_real_slow_impact_does(false);
}

#[test]
fn experimental_wall_pressure_does_not_bounce_but_a_real_slow_impact_does() {
    check_wall_pressure_does_not_bounce_but_a_real_slow_impact_does(true);
}

fn check_wall_pressure_does_not_bounce_but_a_real_slow_impact_does(experimental: bool) {
    for hz in [20, 21, 60, 120, 240] {
        for incoming in [0.0, 0.5] {
            let mut simulation = resting_wall_driver(hz, experimental);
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
    for experimental in [false, true] {
        for hz in [20, 21, 120, 240] {
            let mut reference = resting_wall_driver(hz, experimental);
            let mut replay =
                crate::rollback::SyncTest::new(resting_wall_driver(hz, experimental)).unwrap();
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
}

#[test]
#[ignore = "bounded diagnosis of steering while pressed against a wall"]
fn trace_resting_wall_driver() {
    for experimental in [false, true] {
        for hz in [21, 120, 240] {
            let mut simulation = resting_wall_driver(hz, experimental);
            for tick in 0..hz * 3 {
                simulation.step([Input::from_bits(Input::UP | Input::LEFT).unwrap()]);
                if tick % (hz / 4).max(1) == 0 || tick == hz * 3 - 1 {
                    let state = simulation.snapshot();
                    let car = &state.cars[0];
                    println!(
                        "PRESS experimental={experimental} hz={hz} tick={tick} x={:.3} z={:.3} yaw={:.4} steer={:.3} speed={:.3} skid={} vx={:?} vz={:?}",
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
}

#[test]
fn experimental_a_real_wall_impact_rebounds_the_translating_chassis() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        for z_axis in [false, true] {
            for sign in [-1, 1] {
                let mut sim = separating_wheel_impact(hz, z_axis, sign, 600, true);
                let entity = sim.entities[0];
                {
                    let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                    if z_axis {
                        physics.scz.fill(sign as f32 * 100.0);
                    } else {
                        physics.scx.fill(sign as f32 * 100.0);
                    }
                }
                sim.step([Input::NEUTRAL]);
                let snapshot = sim.snapshot();
                let car = &snapshot.cars[0];
                let velocities = if z_axis {
                    car.physics.scz
                } else {
                    car.physics.scx
                };
                let normal_mean = sign as f32 * velocities.into_iter().sum::<f32>() / 4.0;
                assert!(
                    normal_mean < 0.0,
                    "{hz} Hz z_axis={z_axis} sign={sign} wall impact left chassis translating inward: {velocities:?}"
                );
            }
        }
    }
}

fn physical_wall_distances(car: &CarSnapshot, z_axis: bool, sign: i32, boundary: f32) -> [f64; 4] {
    let (sr, cr) = f64::from(car.physics.pxy).to_radians().sin_cos();
    let (sp, cp) = f64::from(car.physics.pzy).to_radians().sin_cos();
    let (sh, ch) = f64::from(car.body.xz).to_radians().sin_cos();
    let height = if car.physics.capsized {
        crate::legacy_physics::TORNADO.flipy + car.physics.squash
    } else {
        car.body.geometry.grat
    };
    std::array::from_fn(|k| {
        let x = f64::from(car.body.geometry.keyx[k]) * cr - f64::from(height) * sr;
        let y = f64::from(car.body.geometry.keyx[k]) * sr + f64::from(height) * cr;
        let z = y * sp + f64::from(car.body.geometry.keyz[k]) * cp;
        let normal = if z_axis {
            f64::from(car.body.z) + x * sh + z * ch
        } else {
            f64::from(car.body.x) + x * ch - z * sh
        };
        f64::from(sign) * (normal - f64::from(boundary))
    })
}

#[test]
#[expect(
    clippy::cast_possible_truncation,
    reason = "Install finite centimetre-scale fixtures in the f32 solver pose"
)]
fn experimental_wall_clearance_survives_rotation_and_translated_tracks() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        for z_axis in [false, true] {
            for sign in [-1, 1] {
                for radius in [100, 287, 600] {
                    for (heading, pitch, roll) in
                        [(0.0, 0.0, 0.0), (45.0, 20.0, 10.0), (170.0, 0.0, 180.0)]
                    {
                        for boundary in [0.0, 300_000.0] {
                            let mut sim = separating_wheel_impact(hz, z_axis, sign, radius, true);
                            let entity = sim.entities[0];
                            {
                                let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
                                body.x = 0.0;
                                body.z = 0.0;
                                body.y = -500.0;
                                body.xz = heading;
                                body.zy = pitch;
                                body.xy = roll;
                            }
                            {
                                let mut physics =
                                    sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                                physics.pzy = pitch;
                                physics.pxy = roll;
                                physics.capsized = roll.abs() > 90.0;
                                if z_axis {
                                    physics.scz.fill(sign as f32 * 100.0);
                                } else {
                                    physics.scx.fill(sign as f32 * 100.0);
                                }
                            }
                            let snapshot = sim.snapshot();
                            let extent =
                                physical_wall_distances(&snapshot.cars[0], z_axis, sign, 0.0)
                                    .into_iter()
                                    .fold(f64::NEG_INFINITY, f64::max);
                            let origin = boundary - sign as f32 * (extent as f32 + 1.0);
                            {
                                let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
                                if z_axis {
                                    body.z = origin;
                                } else {
                                    body.x = origin;
                                }
                            }
                            {
                                let mut track = sim.world.resource_mut::<Track>();
                                if z_axis {
                                    track.trackers[0].z += boundary as i32;
                                } else {
                                    track.trackers[0].x += boundary as i32;
                                }
                            }
                            for tick in 0..4 {
                                sim.step([Input::NEUTRAL]);
                                let snapshot = sim.snapshot();
                                let distances = physical_wall_distances(
                                    &snapshot.cars[0],
                                    z_axis,
                                    sign,
                                    boundary,
                                );
                                assert!(
                                    distances.into_iter().all(|v| v <= 0.1),
                                    "{hz} Hz z={z_axis} sign={sign} radius={radius} pose={heading}/{pitch}/{roll} boundary={boundary} tick={tick}: {distances:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn experimental_a_finite_wall_does_not_block_motion_past_its_end() {
    for hz in [20, 21, 120, 240] {
        for z_axis in [false, true] {
            for sign in [-1, 1] {
                let mut sim = separating_wheel_impact(hz, z_axis, sign, 600, true);
                let entity = sim.entities[0];
                {
                    let mut track = sim.world.resource_mut::<Track>();
                    if z_axis {
                        track.trackers[0].radx = 10;
                    } else {
                        track.trackers[0].radz = 10;
                    }
                }
                {
                    let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
                    if z_axis {
                        body.x = 1000.0;
                    } else {
                        body.z = 1000.0;
                    }
                }
                {
                    let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                    if z_axis {
                        physics.scz.fill(sign as f32 * 100.0);
                    } else {
                        physics.scx.fill(sign as f32 * 100.0);
                    }
                }
                let before = sim.snapshot();
                sim.step([Input::NEUTRAL]);
                let after = sim.snapshot();
                let a = &before.cars[0];
                let b = &after.cars[0];
                let displacement = if z_axis {
                    b.body.z - a.body.z
                } else {
                    b.body.x - a.body.x
                };
                let expected = sign as f32 * 100.0 * LEGACY_UPDATES_PER_SECOND / hz as f32;
                assert!(
                    (displacement - expected).abs() < 0.01,
                    "{hz} Hz z={z_axis} sign={sign} passed wall end but moved {displacement} vs {expected}"
                );
                assert_eq!(b.physics.hitmag, 0);
                assert!(
                    if z_axis { b.physics.scz } else { b.physics.scx }
                        .iter()
                        .all(|v| (*v - sign as f32 * 100.0).abs() < 0.001)
                );
            }
        }
    }
}

#[test]
fn experimental_perpendicular_walls_keep_both_rigid_clearances() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        let mut sim = separating_wheel_impact(hz, false, 1, 600, true);
        let entity = sim.entities[0];
        {
            let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
            body.z = -56.0;
            body.y = -500.0;
        }
        {
            let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.scx.fill(100.0);
            physics.scz.fill(100.0);
        }
        {
            let mut track = sim.world.resource_mut::<Track>();
            let mut other = track.trackers[0].clone();
            other.x = 0;
            other.z = 600;
            other.radx = 10_000;
            other.radz = 600;
            other.xy = 0;
            other.zy = 90;
            track.trackers.push(other);
        }
        for _ in 0..4 {
            sim.step([Input::NEUTRAL]);
            let snapshot = sim.snapshot();
            for z_axis in [false, true] {
                let distances = physical_wall_distances(&snapshot.cars[0], z_axis, 1, 0.0);
                assert!(
                    distances.into_iter().all(|v| v <= 0.1),
                    "{hz} Hz corner z={z_axis}: {distances:?}"
                );
            }
        }
    }
}

fn sidewall_driver(hz: u32, z_axis: bool, sign: i32) -> Simulation {
    let mut sim = separating_wheel_impact(hz, z_axis, sign, 600, true);
    let mut start = sim.snapshot();
    let car = &mut start.cars[0];
    car.body.y = 250.0 - car.body.geometry.grat as f32;
    car.body.xz = if z_axis { 90.0 } else { 0.0 };
    let extent = car
        .body
        .geometry
        .keyx
        .into_iter()
        .map(i32::abs)
        .max()
        .unwrap() as f32;
    if z_axis {
        car.body.x = 0.0;
        car.body.z = -(sign as f32) * (extent + 1.0);
    } else {
        car.body.x = -(sign as f32) * (extent + 1.0);
        car.body.z = 0.0;
    }
    car.physics.speed = 200.0;
    car.physics.scx = if z_axis { [-200.0; 4] } else { [0.0; 4] };
    car.physics.scz = if z_axis { [0.0; 4] } else { [200.0; 4] };
    car.physics.scy = [0.0; 4];
    car.physics.mtouch = true;
    car.physics.wtouch = true;
    sim.restore(&start);
    sim
}

#[test]
fn experimental_steering_along_a_wall_cannot_rotate_the_car_through_it() {
    for hz in [20, 21, 60, 120, 240] {
        for z_axis in [false, true] {
            for sign in [-1, 1] {
                for steering in [0, Input::LEFT, Input::RIGHT] {
                    let mut sim = sidewall_driver(hz, z_axis, sign);
                    let mut progress = 0.0_f32;
                    for tick in 0..hz * 5 {
                        sim.step([Input::from_bits(Input::UP | steering).unwrap()]);
                        let state = sim.snapshot();
                        let car = &state.cars[0];
                        let along = if z_axis { car.body.x } else { car.body.z };
                        progress = progress.max(along.abs());
                        // Stop before the finite wall's end; that exit is legal.
                        if along.abs() > 9000.0 {
                            break;
                        }
                        let distances = physical_wall_distances(car, z_axis, sign, 0.0);
                        assert!(
                            distances.into_iter().all(|depth| depth <= 0.1),
                            "{hz} Hz axis={z_axis} sign={sign} steering={steering} tick={tick}: car rotated through wall, distances={distances:?}"
                        );
                    }
                    assert!(progress > 130.0, "wall constraint froze forward movement");
                }
            }
        }
    }
}

#[test]
fn experimental_sidewall_steering_replays_through_ggrs() {
    for hz in [21, 120] {
        let mut reference = sidewall_driver(hz, false, 1);
        let mut replay = crate::rollback::SyncTest::new(sidewall_driver(hz, false, 1)).unwrap();
        for tick in 0..hz * 2 {
            let input = [Input::from_bits(Input::UP | Input::RIGHT).unwrap()];
            reference.step(input);
            replay.step(input).unwrap();
            assert_eq!(
                reference.snapshot(),
                replay.snapshot(),
                "{hz} Hz sidewall diverged at tick {tick}"
            );
        }
        assert!(replay.state.rollbacks > 0);
        assert!(replay.state.replayed_frames > 0);
    }
}
