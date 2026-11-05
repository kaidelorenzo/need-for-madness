//! Real car-motion regressions for singular vertical-span contact.
use super::{
    contacts::{before_contact, definition, flat_angle, flat_ground_wheel_heights},
    *,
};

fn check_edge_landing(hz: u32, roll: f32, pitch: f32, heading: f32, origin: [f32; 2]) {
    check_edge_landing_with_rotation(
        hz,
        roll,
        pitch,
        heading,
        origin,
        crate::legacy_physics::WheelRotation::Compression,
    );
}
fn check_edge_landing_with_rotation(
    hz: u32,
    roll: f32,
    pitch: f32,
    heading: f32,
    origin: [f32; 2],
    rotation: crate::legacy_physics::WheelRotation,
) {
    let definition = definition()
        .with_tick_hz(hz)
        .unwrap()
        .with_wheel_rotation(rotation);
    let mut simulation = Simulation::from_definition(&definition);
    let mut initial = before_contact(&definition, roll, pitch);
    initial.cars[0].body.xz = heading;
    initial.cars[0].body.x += origin[0];
    initial.cars[0].body.z += origin[1];
    simulation.restore(&initial);
    let mut stable = 0;
    for tick in 0..hz * 6 {
        let before = simulation.snapshot();
        simulation.step([Input::NEUTRAL]);
        let state = simulation.snapshot();
        let car = &state.cars[0];
        let previous = &before.cars[0];
        assert!(car.physics.scy.iter().all(|v| v.is_finite()));
        // Independent source wheel velocities can exceed a fixed threshold
        // while their rigid fit still moves smoothly. Check the actual motion,
        // allowing integrated input motion and a model diameter for projection.
        let distance = car
            .continuous_world_position()
            .into_iter()
            .zip(previous.continuous_world_position())
            .map(|(a, b)| (f64::from(a) - f64::from(b)).powi(2))
            .sum::<f64>()
            .sqrt();
        let speed = [previous, car]
            .into_iter()
            .flat_map(|car| {
                (0..4).map(move |k| {
                    [car.physics.scx[k], car.physics.scy[k], car.physics.scz[k]]
                        .into_iter()
                        .map(|v| f64::from(v).powi(2))
                        .sum::<f64>()
                        .sqrt()
                })
            })
            .fold(0.0_f64, f64::max);
        let budget = speed * f64::from(LEGACY_UPDATES_PER_SECOND) / f64::from(hz)
            + 2.0 * f64::from(car.body.max_radius);
        assert!(
            distance <= budget,
            "{hz} Hz {roll}/{pitch} moved {distance} > {budget} at tick {tick}"
        );
        let self_righted =
            previous.integration.capsized_time + LEGACY_UPDATES_PER_SECOND / hz as f32 >= 30.0
                && car.integration.capsized_time == 0.0
                && car.physics.capsized
                && car.physics.wtouch;
        for (a, b) in [
            (previous.physics.pxy, car.physics.pxy),
            (previous.physics.pzy, car.physics.pzy),
        ] {
            let change = (b - a + 180.0).rem_euclid(360.0) - 180.0;
            assert!(
                self_righted || change.abs() < 90.0,
                "{hz} Hz {roll}/{pitch} heading {heading} snapped at tick {tick}: {a} -> {b}"
            );
        }
        if stable_upright(car) {
            stable += 1;
        } else {
            stable = 0;
        }
        if stable >= hz / 2 {
            break;
        }
    }
    assert!(
        stable >= hz / 2,
        "{hz} Hz {roll}/{pitch} heading {heading} never left its edge"
    );
}

#[test]
fn exact_side_landings_recover_without_motion_snaps() {
    for hz in [20, 21, 60, 120, 240] {
        check_edge_landing(hz, 90.0, 0.0, 0.0, [0.0, 0.0]);
    }
}

#[test]
fn side_landing_recovery_handles_nearby_angles_and_headings() {
    for hz in [21, 120, 240] {
        for roll in [89.9, 90.0, 90.1, -89.9, -90.0, -90.1] {
            for heading in [0.0, 37.0, 45.0, 90.0, 137.0, 180.0] {
                for origin in [[0.0, 0.0], [250_000.0, 300_000.0]] {
                    check_edge_landing(hz, roll, 0.0, heading, origin);
                }
            }
        }
    }
}

#[test]
fn vertical_pitch_landings_recover_without_motion_snaps() {
    for hz in [21, 120, 240] {
        for pitch in [89.9, 90.0, 90.1, -89.9, -90.0, -90.1] {
            check_edge_landing(hz, 0.0, pitch, 0.0, [0.0, 0.0]);
        }
    }
}

#[test]
fn side_contact_uses_pair_compression_independently_of_the_common_anchor_offset() {
    for hz in [21, 120, 240] {
        for roll in [-90.0_f32, 90.0] {
            for height in [185.0, -2000.0] {
                let mut responses = Vec::new();
                for offset in [0, 44] {
                    let definition = definition().with_tick_hz(hz).unwrap();
                    let mut simulation = Simulation::from_definition(&definition);
                    let entity = simulation.entities[0];
                    {
                        let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
                        body.xy = roll;
                        body.y = height;
                        body.geometry.grat = offset;
                    }
                    {
                        let mut physics =
                            simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
                        physics.pxy = roll;
                        physics.mtouch = false;
                        physics.wtouch = false;
                    }
                    simulation.step([Input::NEUTRAL]);
                    let state = simulation.snapshot();
                    let car = &state.cars[0];
                    if height > 0.0 {
                        assert!(car.physics.wtouch);
                        let span = f64::from(
                            car.body.geometry.keyx[0].abs() + car.body.geometry.keyx[1].abs(),
                        );
                        let h = f64::from(LEGACY_UPDATES_PER_SECOND / hz as f32);
                        // Only the lower pair is projected. Common anchor
                        // translation cancels from its pair edge; no mass-offset
                        // torque appears in Java's compression controller.
                        let q = 7.0 * h / span - 12.25 * h * h * h / (span * span);
                        let turn = q.clamp(0.0, 1.0).sqrt().asin().to_degrees() * h;
                        let expected = f64::from(roll) - f64::from(roll.signum()) * turn;
                        assert!((f64::from(car.physics.pxy) - expected).abs() < 0.002);
                    } else {
                        assert_eq!(car.physics.pxy.to_bits(), roll.to_bits());
                        assert!(!car.physics.wtouch);
                    }
                    responses.push((car.physics.pxy, car.physics.scy));
                }
                assert_eq!(responses[0], responses[1]);
            }
        }
    }
}

#[test]
fn exact_side_landings_replay_through_ggrs() {
    for hz in [120, 240] {
        let definition = definition().with_tick_hz(hz).unwrap();
        let mut state = before_contact(&definition, 90.0, 0.0);
        state.frame = 0;
        let mut reference = Simulation::from_definition(&definition);
        reference.restore(&state);
        let mut predicted = Simulation::from_definition(&definition);
        predicted.restore(&state);
        let mut replay = crate::rollback::SyncTest::new(predicted).unwrap();
        for tick in 0..hz * 6 {
            reference.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(
                reference.snapshot(),
                replay.snapshot(),
                "{hz} Hz tick {tick}"
            );
        }
        assert!(replay.state.rollbacks > 0);
        assert!(replay.state.replayed_frames > 0);
    }
}

fn stable_upright(car: &CarSnapshot) -> bool {
    flat_angle(car.physics.pxy) < 10.0
        && flat_angle(car.physics.pzy) < 10.0
        && !car.physics.capsized
        && car.physics.wtouch
        && car.physics.scy.iter().all(|v| v.abs() < 7.0)
        && flat_ground_wheel_heights(car)
            .iter()
            .all(|height| (250.0 - height).abs() < 5.0)
}

#[test]
#[ignore = "paired six-second recovery observations around the exact vertical degeneracy"]
fn report_wheel_rotation_edge_recovery() {
    use crate::legacy_physics::WheelRotation;
    use std::fmt::Write as _;
    let mut csv = String::from(
        "rotation,hz,roll,pitch,heading,settled_seconds,final_roll,final_pitch,capsized,contact,accepted_recovery_buttons\n",
    );
    for rotation in [WheelRotation::Compression, WheelRotation::Motion] {
        for hz in [21, 120, 240] {
            for angle in [85.0, 89.0, 90.0, 91.0, 95.0] {
                for (roll, pitch) in [(angle, 0.0), (0.0, angle)] {
                    for heading in [0.0, 37.0, 90.0] {
                        let definition = definition()
                            .with_tick_hz(hz)
                            .unwrap()
                            .with_wheel_rotation(rotation);
                        let mut simulation = Simulation::from_definition(&definition);
                        let mut initial = before_contact(&definition, roll, pitch);
                        initial.cars[0].body.xz = heading;
                        simulation.restore(&initial);
                        let mut stable = 0;
                        let mut settled = None;
                        for tick in 1..=hz * 6 {
                            simulation.step([Input::NEUTRAL]);
                            let snapshot = simulation.snapshot();
                            if stable_upright(&snapshot.cars[0]) {
                                stable += 1;
                            } else {
                                stable = 0;
                            }
                            if stable >= hz / 2 {
                                settled = Some(f64::from(tick) / f64::from(hz));
                                break;
                            }
                        }
                        let snapshot = simulation.snapshot();
                        let car = &snapshot.cars[0];
                        let allowed = match crate::air_control::AerialControl::for_vehicle(
                            &car.physics,
                            car.body.y,
                        ) {
                            crate::air_control::AerialControl::Recovery { allowed } => allowed,
                            _ => 0,
                        };
                        writeln!(
                            csv,
                            "{rotation:?},{hz},{roll},{pitch},{heading},{},{},{},{},{},{allowed}",
                            settled.map_or_else(String::new, |s| s.to_string()),
                            car.physics.pxy,
                            car.physics.pzy,
                            car.physics.capsized,
                            car.physics.wtouch
                        )
                        .unwrap();
                    }
                }
            }
        }
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-wheel-edge-recovery.csv"),
        csv,
    )
    .unwrap();
}

#[test]
#[ignore = "known motion-model failure: exact side contact has no transverse turn; see wheel-rotation-qualification.md"]
fn motion_model_exact_side_landing_should_recover() {
    for hz in [21, 120, 240] {
        check_edge_landing_with_rotation(
            hz,
            90.0,
            0.0,
            0.0,
            [0.0; 2],
            crate::legacy_physics::WheelRotation::Motion,
        );
    }
}

#[test]
#[ignore = "known motion-model failure: exact nose contact has no transverse turn; see wheel-rotation-qualification.md"]
fn motion_model_exact_vertical_landing_should_recover() {
    for hz in [21, 120, 240] {
        check_edge_landing_with_rotation(
            hz,
            0.0,
            90.0,
            0.0,
            [0.0; 2],
            crate::legacy_physics::WheelRotation::Motion,
        );
    }
}
