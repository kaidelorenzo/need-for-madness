//! Configured-rate rules and concrete regressions. Endpoint comparisons live in `rate_reports`.
use super::*;
use crate::{definition::RaceDefinition, rollback::SyncTest};
pub(super) fn simulation(hz: u32, players: usize) -> Simulation {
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
pub(super) fn input(bits: u8) -> Input {
    Input::from_bits(bits).unwrap()
}
#[test]
fn flat_driving_remains_supported_without_damage_at_every_rate() {
    for hz in [20, 21, 30, 59, 60, 120, 144, 240] {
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
        assert_eq!(
            car.physics.hitmag, 0,
            "{hz} Hz unprovoked flat-ground damage"
        );
        assert!(
            (car.body.y - 206.0).abs() < f32::EPSILON,
            "{hz} Hz flat-ground support"
        );
        assert!(
            [
                car.body.x,
                car.body.z,
                car.body.xz,
                car.physics.speed,
                car.physics.power
            ]
            .into_iter()
            .all(f32::is_finite),
            "{hz} Hz invalid state"
        );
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
        let actual = car.physics.motion_velocity()[1];
        assert!(
            (actual - expected_velocity).abs() < 0.001,
            "{hz} Hz gravity motion rate: {actual}"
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
fn rough_road_motion_and_random_stream_replay_at_every_rate() {
    for hz in [20, 30, 59, 60, 120, 144, 240] {
        for skid in [3, 4] {
            let mut track = Track {
                trackers: vec![Tracker {
                    source_object: None,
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
            for _ in 0..hz {
                sim.step([input(Input::UP)]);
            }
            let checkpoint = sim.snapshot();
            let mut changed = checkpoint.clone();
            changed.random.random();
            assert_ne!(
                checkpoint.digest(),
                changed.digest(),
                "rough contact RNG is rollback state"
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
fn rough_road_still_perturbs_body_motion_at_high_tick_rates() {
    let track = super::rough_recovery_tests::road();
    let car = CarDefinition::tornado();
    // Exercise the reported configuration first, then the surrounding rates.
    for hz in [120, 21, 60, 240] {
        let mut peak_height = 0.0_f32;
        let mut peak_wheel_lift = 0.0_f32;
        for seed in 0..8 {
            let definition = RaceDefinition::new(track.clone(), vec![car.clone()], seed)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let mut initial = sim.snapshot();
            let c = &mut initial.cars[0];
            c.body.x = 0.0;
            c.body.z = 0.0;
            c.physics.speed = 200.0;
            c.physics.scz = [200.0; 4];
            c.physics.mtouch = true;
            c.physics.wtouch = true;
            let floor_height = initial.cars[0].body.y;
            sim.restore(&initial);
            let mut states = Vec::new();
            for _ in 0..hz * 2 / 5 {
                sim.step([Input::NEUTRAL]);
                let state = sim.snapshot();
                let c = &state.cars[0];
                peak_height = peak_height.max(floor_height - c.body.y);
                for v in c.physics.scy {
                    peak_wheel_lift = peak_wheel_lift.max(-v);
                }
                states.push(state);
            }
            sim.restore(&initial);
            for state in states {
                sim.step([Input::NEUTRAL]);
                assert_eq!(sim.snapshot(), state, "rough-road motion must replay");
            }
        }
        // Preserve the actual source burst and replay; body lift is an
        // observation, not a new minimum that justifies changing contact rules.
        assert!(
            peak_wheel_lift > car.spec().grip,
            "{hz} Hz: rough wheel kicks collapsed to {peak_wheel_lift}"
        );
        println!("ROUGH_PRESENCE hz={hz} wheel_lift={peak_wheel_lift} body_lift={peak_height}");
    }
}

#[test]
fn a_supported_rough_update_preserves_the_ordered_source_burst() {
    let track = super::rough_recovery_tests::road();
    for hz in [21, 60, 120, 240] {
        let mut states = Vec::new();
        for experimental in [false, true] {
            let definition = RaceDefinition::new(track.clone(), vec![CarDefinition::tornado()], 17)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap()
                .with_experimental_scaling(experimental)
                .with_scheduled_roughness(false);
            let mut sim = Simulation::from_definition(&definition);
            let mut start = sim.snapshot();
            let c = &mut start.cars[0];
            c.body.x = 0.0;
            c.body.z = 0.0;
            c.physics.speed = 200.0;
            c.physics.scz = [200.0; 4];
            c.physics.mtouch = true;
            c.physics.wtouch = true;
            sim.restore(&start);
            sim.step([Input::NEUTRAL]);
            states.push(sim.snapshot());
        }
        assert!(states[0].cars[0].physics.scy.iter().any(|v| *v < 0.0));
        assert_eq!(
            states[1].cars[0].physics.scy, states[0].cars[0].physics.scy,
            "{hz} Hz: the burst must keep the same ordered velocity assignments"
        );
        assert_eq!(
            states[1].random, states[0].random,
            "{hz} Hz: the adaptation must not skip assignments or add sampling draws"
        );
    }
}

#[test]
#[ignore = "rough-road rate report; ride measurements are observations, not parity targets"]
fn report_rough_road_rate_ensemble() {
    let car = CarDefinition::tornado();
    for skid in [3, 4] {
        for hz in [20, 21, 30, 59, 60, 120, 144, 240] {
            let mut squared_height = 0.0_f64;
            let mut peak_lift = 0.0_f32;
            let mut speed_sum = 0.0_f64;
            for seed in 0..8 {
                let mut track = Track {
                    trackers: vec![Tracker {
                        source_object: None,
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
        }
    }
}

pub(super) fn wall_impacts() -> Vec<(u32, i32, f32)> {
    let mut results = Vec::new();
    for hz in [20, 21, 30, 59, 60, 120, 144, 240] {
        let track = Track {
            trackers: vec![Tracker {
                source_object: None,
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
    results
}
#[test]
fn wall_impacts_cause_damage_at_every_rate() {
    for (hz, damage, z) in wall_impacts() {
        assert!(damage > 0, "{hz} Hz collision did not cause damage");
        assert!(z.is_finite(), "{hz} Hz invalid wall response");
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
    for hz in [20, 21, 60, 120, 144, 240] {
        assert_eq!(outcome(hz), low_rate, "{hz} Hz collision impulse/damage");
    }
    assert!(low_rate.1 > 0);
}

/// Keep the impact and the later ground response visible separately. A correct
/// instantaneous push does not establish that the victim has the same launch.
#[test]
#[ignore = "descriptive contact/launch comparison; not an equality contract across rates"]
fn report_car_contact_launch_at_authored_and_high_rates() {
    for (attacker_name, attacker_slot, source) in [
        (
            "Tornado",
            0,
            include_str!("../../../../assets/models/2000tornados.rad"),
        ),
        (
            "MightyEight",
            12,
            include_str!("../../../../assets/models/audir8.rad"),
        ),
        (
            "Masheen",
            13,
            include_str!("../../../../assets/models/masheen.rad"),
        ),
        (
            "RadicalOne",
            14,
            include_str!("../../../../assets/models/radicalone.rad"),
        ),
    ] {
        let attacker = std::sync::Arc::new(
            CarDefinition::from_rad(source, crate::car::BUILTIN_SPECS[attacker_slot]).unwrap(),
        );
        for (label, offset, target_speed) in [
            ("rear", 0.0, 0.0),
            ("head_on", 0.0, -45.0),
            ("offset", 80.0, 0.0),
        ] {
            for experimental in [false, true] {
                for hz in [21, 120] {
                    let definition = RaceDefinition::new(
                        Track {
                            trackers: vec![],
                            ..Track::default()
                        },
                        vec![attacker.clone(), CarDefinition::tornado()],
                        0,
                    )
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap()
                    .with_experimental_scaling(experimental);
                    let mut sim = Simulation::from_definition(&definition);
                    for (slot, entity) in sim.entities.iter().copied().enumerate() {
                        {
                            let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
                            body.x = if slot == 0 { 0.0 } else { offset };
                            body.z = if slot == 0 { 0.0 } else { 100.0 };
                            body.y = 250.0
                                - if slot == 0 {
                                    attacker.geometry().grat
                                } else {
                                    CarDefinition::tornado().geometry().grat
                                } as f32;
                            body.xz = 0.0;
                            body.xy = 0.0;
                            body.zy = 0.0;
                        }
                        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                        physics.power = 98.0;
                        physics.speed = if slot == 0 { 120.0 } else { target_speed };
                        physics.scz = [physics.speed; 4];
                    }
                    let initial = sim.snapshot();
                    let mut peak = 0.0_f32;
                    let mut upward = 0.0_f32;
                    let mut first = None;
                    for _ in 0..hz {
                        sim.step([Input::NEUTRAL; 2]);
                        let state = sim.snapshot();
                        first.get_or_insert_with(|| state.cars[1].physics.clone());
                        peak = peak.max(initial.cars[1].body.y - state.cars[1].body.y);
                        upward =
                            upward.max(-state.cars[1].physics.scy.into_iter().sum::<f32>() / 4.0);
                    }
                    let first = first.unwrap();
                    let end = sim.snapshot();
                    println!(
                        "CONTACT attacker={attacker_name} case={label} experimental={experimental} hz={hz} first_vy={:.3} first_vz={:.3} first_damage={} peak_cm={peak:.3} peak_upward={upward:.3} final_damage={}",
                        first.scy.into_iter().sum::<f32>() / 4.0,
                        first.scz.into_iter().sum::<f32>() / 4.0,
                        first.hitmag,
                        end.cars[1].physics.hitmag
                    );
                }
            }
        }
    }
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
    // Require ascent above the center of the steep face and forward passage
    // beyond it, rather than a recorded trajectory's particular apex height.
    let steep_face = trackers.iter().find(|tracker| tracker.zy == -32).unwrap();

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
            highest < steep_face.y as f32 - CarDefinition::tornado().geometry().grat as f32,
            "{hz} Hz car did not climb the half-pipe: height {highest}, distance {furthest}"
        );
        assert!(
            furthest > steep_face.z as f32,
            "{hz} Hz car was blocked by the half-pipe: {furthest}"
        );
    }
}

#[test]
fn steering_away_from_a_wall_works_across_tick_rates() {
    let mut results = Vec::new();
    // These are the four inward faces produced by Track::boundary. Place the
    // Tornado near each face with no incoming momentum. The historical 27-unit
    // placement overlaps the current scaled model slightly; clean face contact
    // is covered separately in wall_contact_tests.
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
                        source_object: None,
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
fn every_builtin_handling_record_can_accelerate_and_brake_at_every_rate() {
    for (index, car) in crate::catalog::CAR_NAMES.into_iter().enumerate() {
        let definition = Arc::new(
            CarDefinition::from_rad(
                // Car geometry cannot affect this straight-line, level-ground scenario.
                include_str!("../../../../assets/models/2000tornados.rad"),
                crate::car::BUILTIN_SPECS[index],
            )
            .unwrap(),
        );
        for hz in [20, 21, 30, 59, 60, 120, 144, 240] {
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
            let initial_z = sim.snapshot().cars[0].body.z;
            for _ in 0..hz * 3 {
                sim.step([input(Input::UP)]);
            }
            let accelerated = sim.snapshot();
            let speed = accelerated.cars[0].physics.speed;
            assert!(
                speed > 0.0 && accelerated.cars[0].body.z > initial_z,
                "{car} at {hz} Hz must accelerate forward"
            );
            for _ in 0..hz * 2 {
                sim.step([input(Input::DOWN)]);
            }
            let state = sim.snapshot();
            let c = &state.cars[0];
            assert!(
                [
                    c.body.x,
                    c.body.y,
                    c.body.z,
                    c.physics.speed,
                    c.physics.power
                ]
                .into_iter()
                .all(f32::is_finite),
                "{car} at {hz} Hz invalid state"
            );
            assert!(
                c.physics.speed < speed,
                "{car} at {hz} Hz braking did not reduce speed"
            );
            assert_eq!(c.physics.hitmag, 0, "{car} at {hz} Hz unprovoked damage");
        }
    }
}
