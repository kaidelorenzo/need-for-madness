use super::*;
use crate::{definition::RaceDefinition, rollback::SyncTest};
fn simulation(hz: u32, players: usize) -> Simulation {
    Simulation::from_definition(
        &RaceDefinition::new(
            Track {
                trackers: vec![],
                ..Track::default()
            },
            vec![CarDefinition::tornado(); players],
            0,
        )
        .unwrap()
        .with_tick_hz(hz)
        .unwrap(),
    )
}
fn input(bits: u8) -> Input {
    Input::from_bits(bits).unwrap()
}
#[test]
fn equal_time_driving_and_turning_remain_close_across_rates() {
    let mut baseline: Option<(f32, f32, f32, f32, f32)> = None;
    for hz in [30, 59, 60, 120, 144, 240] {
        let mut sim = simulation(hz, 1);
        for frame in 0..hz * 10 {
            sim.step([input(if (5 * hz..7 * hz).contains(&frame) {
                9
            } else {
                1
            })]);
        }
        let state = sim.snapshot();
        let car = &state.cars[0];
        if let Some((x, z, yaw, speed, power)) = baseline {
            let error = f64::from(car.body.x - x).hypot(f64::from(car.body.z - z));
            let distance = f64::from(x + 300.0).hypot(f64::from(z));
            assert!(
                error < distance * 0.04,
                "{hz} Hz travel: {error} / {distance}"
            );
            assert!((car.body.xz - yaw).abs() <= 3.0, "{hz} Hz steering");
            assert!(
                (car.physics.speed - speed).abs() < 8.0,
                "{hz} Hz speed: {} versus {speed}",
                car.physics.speed
            );
            assert!(
                (car.physics.power - power).abs() < 0.01,
                "{hz} Hz power timing: {} versus {power}",
                car.physics.power
            );
        } else {
            baseline = Some((
                car.body.x,
                car.body.z,
                car.body.xz,
                car.physics.speed,
                car.physics.power,
            ));
        }
        assert_eq!(car.physics.hitmag, 0);
        assert!((car.body.y - 206.0).abs() < f32::EPSILON);
    }
}
#[test]
fn equal_time_handbrake_turning_remains_close_across_rates() {
    let mut reference: Option<(f32, f32, f32, f32, f32, f32)> = None;
    for hz in [30, 59, 60, 120, 144, 240] {
        let mut sim = simulation(hz, 1);
        for frame in 0..hz * 6 {
            let handbrake = if frame > hz * 2 { Input::HANDBRAKE } else { 0 };
            sim.step([input(Input::UP | Input::LEFT | handbrake)]);
        }
        let car = &sim.snapshot().cars[0];
        if let Some((x, y, z, yaw, roll, speed)) = reference {
            let error = f64::from(car.body.x - x).hypot(f64::from(car.body.z - z));
            let distance = f64::from(x + 300.0).hypot(f64::from(z));
            let yaw_error = (car.body.xz - yaw + 180.0).rem_euclid(360.0) - 180.0;
            assert!(error < distance * 0.25, "{hz} Hz handbrake path");
            assert!(yaw_error.abs() <= 5.0, "{hz} Hz handbrake heading");
            assert!(
                (car.body.y - y).abs() <= 3.0,
                "{hz} Hz steering tilt changed ground height: {} versus {y}",
                car.body.y
            );
            assert!(
                (car.body.xy - roll).abs() <= 3.0,
                "{hz} Hz steering tilt changed body roll: {} versus {roll}",
                car.body.xy
            );
            assert!(
                (car.physics.speed - speed).abs() < 2.0,
                "{hz} Hz handbrake speed"
            );
        } else {
            reference = Some((
                car.body.x,
                car.body.y,
                car.body.z,
                car.body.xz,
                car.body.xy,
                car.physics.speed,
            ));
        }
    }
}

#[test]
fn gravity_uses_elapsed_simulation_time() {
    for hz in [30, 59, 60, 120, 144, 240] {
        let mut sim = simulation(hz, 1);
        sim.world.get_mut::<VehicleBody>(sim.entities[0]).unwrap().y = -20000.0;
        for _ in 0..hz * 2 {
            sim.step([Input::NEUTRAL]);
        }
        let state = sim.snapshot();
        let car = &state.cars[0];
        let expected_velocity = 14.0 * super::LEGACY_UPDATES_PER_SECOND;
        assert!(
            car.physics
                .scy
                .iter()
                .all(|velocity| (*velocity - expected_velocity).abs() < 0.001),
            "{hz} Hz gravity velocity: {:?}",
            car.physics.scy
        );
        assert!(
            (-14050.0..=-13750.0).contains(&car.body.y),
            "{hz} Hz fall: {}",
            car.body.y
        );
        assert!(!car.physics.wtouch);
    }
}

#[test]
fn airborne_chassis_motion_does_not_snap_between_configured_ticks() {
    for hz in [59, 120, 144, 240] {
        let mut sim = simulation(hz, 1);
        sim.world.get_mut::<VehicleBody>(sim.entities[0]).unwrap().y = -12_000.0;
        sim.world
            .get_mut::<VehiclePhysics>(sim.entities[0])
            .unwrap()
            .scy = [-20.0; 4];
        let mut previous_position: Option<[f32; 3]> = None;
        let mut previous_velocity: Option<[f32; 3]> = None;
        let mut max_vertical_acceleration = 0.0_f32;
        for _ in 0..hz * 2 {
            sim.step([input(Input::UP | Input::LEFT | Input::HANDBRAKE)]);
            let position = sim.snapshot().cars[0].continuous_world_position();
            if let Some(previous) = previous_position {
                let velocity: [f32; 3] =
                    std::array::from_fn(|axis| position[axis] - previous[axis]);
                if let Some(previous_velocity) = previous_velocity {
                    max_vertical_acceleration =
                        max_vertical_acceleration.max((velocity[1] - previous_velocity[1]).abs());
                }
                previous_velocity = Some(velocity);
            }
            previous_position = Some(position);
        }
        assert!(
            max_vertical_acceleration < 4.0,
            "{hz} Hz airborne chassis snapped by {max_vertical_acceleration} solver units per tick"
        );
    }
}

#[test]
fn ground_handbrake_latch_requires_release_before_air_controls() {
    let mut sim = simulation(120, 1);
    let car = sim.entities[0];
    sim.world.get_mut::<VehicleBody>(car).unwrap().y = -12_000.0;
    sim.world.get_mut::<VehiclePhysics>(car).unwrap().scy = [-20.0; 4];
    sim.world.get_mut::<VehiclePhysics>(car).unwrap().pushed = true;

    for _ in 0..120 {
        sim.step([input(Input::UP | Input::HANDBRAKE)]);
    }

    assert_eq!(sim.snapshot().cars[0].physics.loop_state, 0);
    sim.step([Input::NEUTRAL]);
    sim.step([input(Input::UP | Input::HANDBRAKE)]);
    let physics = &sim.snapshot().cars[0].physics;
    assert_eq!(physics.loop_state, 2);
    assert!(
        physics.ucomp > 0.0,
        "held forward input did not engage airborne pitch control"
    );
}

#[test]
fn simultaneous_air_brakes_apply_the_java_lift() {
    let mut glide = simulation(120, 1);
    let mut neutral = simulation(120, 1);
    for sim in [&mut glide, &mut neutral] {
        let car = sim.entities[0];
        sim.world.get_mut::<VehicleBody>(car).unwrap().y = -12_000.0;
        sim.world.get_mut::<VehiclePhysics>(car).unwrap().scy = [-20.0; 4];
    }
    for _ in 0..120 {
        glide.step([input(Input::UP | Input::DOWN | Input::HANDBRAKE)]);
        neutral.step([Input::NEUTRAL]);
    }
    let gliding = glide.snapshot();
    let coasting = neutral.snapshot();
    assert_eq!(gliding.cars[0].physics.loop_state, 2);
    assert!(gliding.cars[0].physics.dcomp > 0.0);
    assert!(
        gliding.cars[0].body.y < coasting.cars[0].body.y,
        "Up+Down+Space should apply Java's upward Down-control force"
    );
}

#[test]
fn stationary_capsized_car_rights_itself_after_the_java_delay() {
    let mut sim = simulation(120, 1);
    let car = sim.entities[0];
    let mut body = sim.world.get_mut::<VehicleBody>(car).unwrap();
    body.xy = 180.0;
    let mut physics = sim.world.get_mut::<VehiclePhysics>(car).unwrap();
    physics.pxy = 180.0;
    // Java waits thirty 20.75 Hz updates before rolling the car upright.
    for _ in 0..120 * 2 {
        sim.step([Input::NEUTRAL]);
    }
    let snapshot = sim.snapshot();
    assert!(
        snapshot.cars[0].physics.pxy.rem_euclid(360.0) < 10.0,
        "stationary capsized car did not right itself: {:?}",
        snapshot.cars[0].physics
    );
}

#[test]
fn destruction_delay_is_the_same_duration_at_every_rate() {
    for hz in [30, 59, 60, 120, 240] {
        let mut sim = simulation(hz, 1);
        sim.world
            .get_mut::<VehiclePhysics>(sim.entities[0])
            .unwrap()
            .hitmag = i32::MAX / 2;
        let ticks = (8 * hz * 53).div_ceil(1_100);
        for _ in 0..ticks - 1 {
            sim.step([Input::NEUTRAL]);
            assert!(!sim.snapshot().cars[0].physics.dest);
        }
        sim.step([Input::NEUTRAL]);
        assert!(sim.snapshot().cars[0].physics.dest, "{hz} Hz");
    }
}
#[test]
fn higher_rate_resolves_ground_contact_on_configured_ticks() {
    let mut first_contact = Vec::new();
    for hz in [30, 240] {
        let mut sim = simulation(hz, 1);
        sim.world.get_mut::<VehicleBody>(sim.entities[0]).unwrap().y = 30.0;
        sim.world
            .get_mut::<VehiclePhysics>(sim.entities[0])
            .unwrap()
            .scy = [100.0; 4];
        for tick in 1..=hz {
            sim.step([Input::NEUTRAL]);
            if sim.snapshot().cars[0].physics.wtouch {
                first_contact.push((tick, hz));
                break;
            }
        }
    }
    assert_eq!(first_contact.len(), 2);
    let (low, _) = first_contact[0];
    let (high, _) = first_contact[1];
    assert!(high < low * 8, "contacts: {first_contact:?}");
    assert_ne!(high % 8, 0, "contact must resolve inside an original tick");
}

#[test]
fn bump_road_surface_impulses_are_not_missed_at_arbitrary_rates() {
    let bump_track = || Track {
        trackers: vec![Tracker {
            x: 0,
            y: 250,
            z: 0,
            radx: 840,
            rady: 0,
            radz: 1_960,
            xy: 0,
            zy: 0,
            skid: 3,
            damage: 1,
            notwall: false,
        }],
        ..Track::default()
    };
    for hz in [30, 59, 120, 144, 240] {
        // The center tracker from bumproad.rad. Its zero vertical radius is
        // intentional: Java reads skid(3) by X/Z region and uses randomized
        // wheel impulses over the global ground rather than polygon collision.
        let track = bump_track();
        let definition = RaceDefinition::new(track, vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut strongest_lift = 0.0_f32;
        let mut minimum_y = f32::MAX;
        for _ in 0..hz {
            sim.step([input(Input::UP)]);
            minimum_y = minimum_y.min(sim.snapshot().cars[0].body.y);
            strongest_lift = strongest_lift.min(
                sim.snapshot().cars[0]
                    .physics
                    .scy
                    .into_iter()
                    .fold(0.0_f32, f32::min),
            );
        }
        assert!(
            (-40.0..-1.0).contains(&strongest_lift),
            "{hz} Hz missed the bump-road surface impulses: {strongest_lift}"
        );
        assert!(
            minimum_y < 206.0,
            "{hz} Hz rough-surface kick did not lift the chassis: {minimum_y}"
        );
    }
}

#[test]
fn rough_road_pulse_phase_and_motion_replay_at_every_rate() {
    for hz in [20, 30, 59, 60, 120, 144, 240] {
        for skid in [3, 4] {
            let mut track = Track {
                trackers: vec![Tracker {
                    x: 0,
                    y: 250,
                    z: 0,
                    radx: 100_000,
                    rady: 0,
                    radz: 100_000,
                    xy: 0,
                    zy: 0,
                    skid,
                    damage: 1,
                    notwall: false,
                }],
                ..Track::default()
            };
            track.checkpoints[0].z = 90_000;
            let definition = RaceDefinition::new(track, vec![CarDefinition::tornado()], 17)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let checkpoint = (0..hz)
                .find_map(|_| {
                    sim.step([input(Input::UP)]);
                    let state = sim.snapshot();
                    (state.cars[0].integration.rough_cooldown != 0.0).then_some(state)
                })
                .expect("rough-road event should leave an active cooldown");
            let mut changed = checkpoint.clone();
            changed.cars[0].integration.rough_cooldown = 0.0;
            assert_ne!(
                checkpoint.digest(),
                changed.digest(),
                "pulse phase must affect rollback agreement"
            );
            let hashes = (0..hz * 2)
                .map(|_| {
                    sim.step([input(Input::UP)]);
                    sim.snapshot().digest()
                })
                .collect::<Vec<_>>();
            sim.restore(&checkpoint);
            for (tick, expected) in hashes.into_iter().enumerate() {
                sim.step([input(Input::UP)]);
                assert_eq!(
                    sim.snapshot().digest(),
                    expected,
                    "{hz} Hz skid {skid} replay tick {tick}"
                );
            }
        }
    }
}

#[test]
#[ignore = "qualification remains open: docs/physics-contacts.md"]
fn rough_road_rate_ensemble_stays_within_twofold_ride_envelope() {
    let car = CarDefinition::tornado();
    let mut qualified = true;
    for skid in [3, 4] {
        let mut reference = None;
        for hz in [20, 30, 59, 60, 120, 144, 240] {
            let mut squared_height = 0.0_f64;
            let mut peak_lift = 0.0_f32;
            let mut speed_sum = 0.0_f64;
            for seed in 0..8 {
                let mut track = Track {
                    trackers: vec![Tracker {
                        x: 0,
                        y: 250,
                        z: 0,
                        radx: 100_000,
                        rady: 0,
                        radz: 100_000,
                        xy: 0,
                        zy: 0,
                        skid,
                        damage: 1,
                        notwall: false,
                    }],
                    ..Track::default()
                };
                for checkpoint in &mut track.checkpoints {
                    checkpoint.z = 90_000;
                }
                let definition = RaceDefinition::new(track, vec![car.clone()], seed)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap();
                let mut sim = Simulation::from_definition(&definition);
                let entity = sim.entities[0];
                for _ in 0..hz * 5 {
                    sim.step([input(Input::UP)]);
                    let body = sim.world.get::<VehicleBody>(entity).unwrap();
                    let dynamics = sim.world.get::<VehiclePhysics>(entity).unwrap();
                    speed_sum += f64::from(dynamics.speed.abs()) / f64::from(hz);
                    let height = f64::from((206.0 - body.y).max(0.0));
                    assert!(height.is_finite());
                    squared_height += height * height / f64::from(hz);
                    peak_lift = peak_lift.max(-dynamics.scy.iter().sum::<f32>() / 4.0);
                }
            }
            let rms = (squared_height / 40.0).sqrt();
            eprintln!(
                "ROUGH_ENSEMBLE skid={skid} hz={hz} rms={rms:.3} peak_lift={peak_lift:.3} mean_speed={:.3}",
                speed_sum / 40.0
            );
            if let Some((height, lift)) = reference {
                // This is an anti-rate-artifact bound, not Java replay parity
                // or proof that the stochastic distributions are identical.
                qualified &= (0.5..2.0).contains(&(rms / height));
                qualified &= (0.5..2.0).contains(&(peak_lift / lift));
            } else {
                reference = Some((rms, peak_lift));
            }
        }
    }
    // Deliberately fails until the coupled forward-speed/contact discrepancy
    // is resolved. Keep the qualification separate from replay guarantees.
    assert!(qualified, "rough-road ride envelope remains rate-dependent");
}

#[test]
fn derived_drive_surface_supports_every_wheel_at_arbitrary_rates() {
    let surfaces = vec![
        crate::stage::DriveSurface {
            vertices: [
                [-1_000, 180, -1_000],
                [1_000, 180, -1_000],
                [1_000, 180, 1_000],
            ],
        },
        crate::stage::DriveSurface {
            vertices: [
                [-1_000, 180, -1_000],
                [1_000, 180, 1_000],
                [-1_000, 180, 1_000],
            ],
        },
    ];
    for hz in [30, 59, 120, 144, 240] {
        let track = Track {
            trackers: Vec::new(),
            surfaces: surfaces.clone(),
            ..Track::default()
        };
        let definition = RaceDefinition::new(track, vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        for _ in 0..hz / 2 {
            sim.step([Input::NEUTRAL]);
        }
        assert!(
            sim.snapshot().cars[0].body.y <= 137.0,
            "{hz} Hz wheels fell through the derived surface: {}",
            sim.snapshot().cars[0].body.y
        );
    }
}

#[test]
fn wall_impact_damage_is_stable_across_tick_rates() {
    let mut results = Vec::new();
    for hz in [30, 59, 60, 120, 144, 240] {
        let track = Track {
            trackers: vec![Tracker {
                x: 0,
                y: 0,
                z: 8_000,
                radx: 2_000,
                rady: 1_000,
                radz: 100,
                xy: 0,
                zy: 90,
                skid: 0,
                damage: 3,
                notwall: false,
            }],
            ..Track::default()
        };
        let definition = RaceDefinition::new(track, vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut peak = 0;
        for _ in 0..hz * 10 {
            sim.step([input(Input::UP)]);
            peak = peak.max(sim.snapshot().cars[0].physics.hitmag);
        }
        results.push((hz, peak, sim.snapshot().cars[0].body.z));
    }
    assert!(results.iter().all(|(_, damage, _)| *damage > 0));
    let baseline = results[0].1;
    for (hz, damage, _) in results {
        assert!(
            (damage - baseline).abs() * 100 < baseline * 35,
            "{hz} Hz wall damage {damage} differs from 30 Hz damage {baseline}"
        );
    }
}

#[test]
fn new_car_contact_applies_the_full_impulse_at_every_tick_rate() {
    let outcome = |hz| {
        let mut sim = simulation(hz, 2);
        let [first, second] = [sim.entities[0], sim.entities[1]];
        sim.world.get_mut::<VehicleBody>(first).unwrap().x = 0.0;
        sim.world.get_mut::<VehicleBody>(first).unwrap().z = 0.0;
        sim.world.get_mut::<VehicleBody>(second).unwrap().x = 0.0;
        sim.world.get_mut::<VehicleBody>(second).unwrap().z = 100.0;
        {
            let mut physics = sim.world.get_mut::<VehiclePhysics>(first).unwrap();
            physics.power = 98.0;
            physics.speed = 120.0;
            physics.scz = [120.0; 4];
        }
        {
            let mut physics = sim.world.get_mut::<VehiclePhysics>(second).unwrap();
            physics.power = 75.0;
            physics.speed = -45.0;
            physics.scz = [-45.0; 4];
        }
        sim.step([Input::NEUTRAL; 2]);
        let state = sim.snapshot();
        (
            state.cars[1].physics.scz.into_iter().sum::<f32>() / 4.0,
            state.cars[1].physics.hitmag,
        )
    };
    let low_rate = outcome(30);
    let high_rate = outcome(120);
    assert_eq!(high_rate, low_rate);
    assert!(low_rate.1 > 0);
}

#[test]
fn half_pipe_slopes_fully_resolve_contact_at_every_tick_rate() {
    let model =
        crate::model::Model::parse_object(include_str!("../../../../assets/models/halfpipe.rad"))
            .unwrap();
    let trackers = model
        .trackers()
        .iter()
        .map(|tracker| crate::stage::transformed_tracker(tracker, [0, 250, 0], 0))
        .collect::<Vec<_>>();

    for hz in [30, 120] {
        let definition = RaceDefinition::new(
            Track {
                trackers: trackers.clone(),
                ..Track::default()
            },
            vec![CarDefinition::tornado()],
            0,
        )
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let car = sim.entities[0];
        {
            let mut body = sim.world.get_mut::<VehicleBody>(car).unwrap();
            body.x = 0.0;
            body.y = 206.0;
            body.z = -2_200.0;
            body.xz = 0.0;
        }
        let mut highest = f32::MAX;
        let mut furthest = f32::MIN;
        for _ in 0..hz * 4 {
            sim.step([input(Input::UP)]);
            let body = &sim.snapshot().cars[0].body;
            highest = highest.min(body.y);
            furthest = furthest.max(body.z);
        }
        assert!(
            highest < -200.0,
            "{hz} Hz car did not climb the half-pipe: height {highest}, distance {furthest}"
        );
        assert!(
            furthest > -100.0,
            "{hz} Hz car was blocked by the half-pipe: {furthest}"
        );
    }
}

#[test]
fn steering_away_from_a_wall_works_across_tick_rates() {
    let mut results = Vec::new();
    // These are the four inward faces produced by Track::boundary. Place the
    // Tornado's leading axle exactly on each face with no incoming momentum.
    let contacts = [
        (0.0, -27.0, 0.0, 0, 600, 0, 90, 2),
        (0.0, 27.0, 180.0, 0, -600, 0, -90, 3),
        (-27.0, 0.0, -90.0, 600, 0, 90, 0, 0),
        (27.0, 0.0, 90.0, -600, 0, -90, 0, 1),
    ];
    for hz in [20, 30, 59, 120, 144, 240] {
        for &(x, z, yaw, wall_x, wall_z, xy, zy, inward_axis) in &contacts {
            for steering in [Input::LEFT, Input::RIGHT] {
                let track = Track {
                    trackers: vec![Tracker {
                        x: wall_x,
                        y: -5_000,
                        z: wall_z,
                        radx: if xy == 0 { 7_200 } else { 600 },
                        rady: 7_100,
                        radz: if zy == 0 { 7_200 } else { 600 },
                        xy,
                        zy,
                        skid: 0,
                        damage: 1,
                        notwall: false,
                    }],
                    ..Track::default()
                };
                let definition = RaceDefinition::new(track, vec![CarDefinition::tornado()], 0)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap();
                let mut sim = Simulation::from_definition(&definition);
                {
                    let mut body = sim.world.get_mut::<VehicleBody>(sim.entities[0]).unwrap();
                    body.x = x;
                    body.z = z;
                    body.xz = yaw;
                }
                let start = [x, z];
                let mut max_clearance = 0.0_f32;
                for _ in 0..hz * 3 {
                    sim.step([input(Input::UP | steering)]);
                    let body = &sim.snapshot().cars[0].body;
                    let clearance = match inward_axis {
                        0 => start[0] - body.x,
                        1 => body.x - start[0],
                        2 => start[1] - body.z,
                        _ => body.z - start[1],
                    };
                    max_clearance = max_clearance.max(clearance);
                }
                results.push((hz, yaw, steering, max_clearance));
            }
        }
    }
    for (hz, yaw, steering, clearance) in &results {
        assert!(
            *clearance > 100.0,
            "{hz} Hz car facing {yaw} with input {steering:#x} remained pinned: {results:?}"
        );
    }
}

#[test]
fn maximum_steering_body_rock_does_not_accumulate_at_high_rate() {
    let hz = 120;
    let mut sim = simulation(hz, 1);
    for _ in 0..hz * 3 {
        sim.step([input(Input::UP | Input::LEFT)]);
    }
    let mut tilts = Vec::new();
    let mut rolls = Vec::new();
    for _ in 0..hz {
        sim.step([input(Input::UP | Input::LEFT)]);
        let car = &sim.snapshot().cars[0];
        assert!((car.body.wxz - 36.0).abs() < f32::EPSILON);
        tilts.push(car.physics.tilt);
        rolls.push(car.body.xy);
    }
    assert!(
        tilts.iter().any(|tilt| tilt.abs() > 1.0),
        "steering did not produce body tilt"
    );
    assert!(
        rolls.iter().all(|roll| roll.abs() < 10.0),
        "body roll accumulated at high rate: {rolls:?}"
    );
}
#[test]
fn rollback_restores_fractional_motion_and_contact_state() {
    for hz in [59, 60, 120, 144, 240] {
        let mut baseline = simulation(hz, 2);
        let mut session = SyncTest::new(simulation(hz, 2)).unwrap();
        let controls = |frame: u32| {
            [
                input(1 | if frame / hz % 2 == 1 { 4 } else { 0 }),
                input(if (frame / hz).is_multiple_of(2) { 1 } else { 2 }),
            ]
        };
        for frame in 0..hz * 3 {
            baseline.step(controls(frame));
            session.step(controls(frame)).unwrap();
        }
        assert!(session.state.rollbacks > 0);
        assert_eq!(session.snapshot(), baseline.snapshot(), "{hz} Hz");
    }
}

#[test]
fn every_builtin_handling_record_has_similar_equal_time_acceleration_and_braking() {
    for (index, car) in crate::catalog::CAR_NAMES.into_iter().enumerate() {
        let definition = Arc::new(
            CarDefinition::from_rad(
                // Car geometry cannot affect this straight-line, level-ground scenario.
                include_str!("../../../../assets/models/2000tornados.rad"),
                crate::car::BUILTIN_SPECS[index],
            )
            .unwrap(),
        );
        let mut reference: Option<(f32, f32)> = None;
        for hz in [30, 59, 60, 120, 144, 240] {
            let race = RaceDefinition::new(
                Track {
                    trackers: vec![],
                    ..Track::default()
                },
                vec![definition.clone()],
                0,
            )
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
            let mut sim = Simulation::from_definition(&race);
            for tick in 0..hz * 5 {
                sim.step([input(if tick < hz * 3 { 1 } else { 2 })]);
            }
            let state = sim.snapshot();
            let c = &state.cars[0];
            if let Some((z, speed)) = reference {
                assert!(
                    f64::from((c.body.z - z).abs()) < f64::from(z.abs()) * 0.04,
                    "{car} at {hz} Hz: travel {} vs {z}",
                    c.body.z
                );
                assert!(
                    f64::from((c.physics.speed - speed).abs()) < f64::from(definition.spec().handb),
                    "{car} at {hz} Hz: speed {} vs {speed}",
                    c.physics.speed
                );
            } else {
                reference = Some((c.body.z, c.physics.speed));
            }
        }
    }
}
