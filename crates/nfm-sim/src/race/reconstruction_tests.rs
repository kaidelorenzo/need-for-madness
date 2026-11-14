//! Kinematic invariants: orientation cannot manufacture translation.
use super::*;
use crate::definition::RaceDefinition;

fn free_fall(hz: u32, experimental: bool, fixes: bool, pitch: f32, roll: f32) -> Simulation {
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap())
        .with_tick_hz(hz)
        .unwrap()
        // These saved strain/minimum-turn and native-alarm controls measure
        // the compression baseline, independently of the playtest default.
        .with_wheel_rotation(crate::legacy_physics::WheelRotation::Compression)
        .with_experimental_scaling(experimental)
        .with_java_bug_fixes(fixes);
    let mut sim = Simulation::from_definition(&definition);
    let entity = sim.entities[0];
    {
        let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = 0.0;
        body.z = 0.0;
        body.y = -10_000.0;
        body.zy = pitch;
        body.xy = roll;
    }
    {
        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.pzy = pitch;
        physics.pxy = roll;
        physics.mtouch = false;
        physics.wtouch = false;
    }
    sim
}

#[test]
fn landing_reconstruction_preserves_the_projected_centroid_and_rebuilds_fresh_probes() {
    use crate::legacy_physics::contact_trace;
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        // Compound tilt produces single-corner contact; pure roll produces
        // a two-corner contact. Neutral input isolates passive reconstruction.
        for pitch in [0.0, 20.0] {
            let mut sim = free_fall(hz, true, true, pitch, 30.0);
            let entity = sim.entities[0];
            let entry = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
            let points = entry
                .iter()
                .find(|p| p.stage == "probe_start")
                .unwrap()
                .points;
            let lowest = points[1].into_iter().fold(f32::NEG_INFINITY, f32::max);
            sim.world.get_mut::<VehicleBody>(entity).unwrap().y += 250.0 - lowest;
            // Cancel half-step gravity in this fixture so free probe descent
            // is precisely 20*h cm, rather than comparing different arrivals.
            let h = LEGACY_UPDATES_PER_SECOND / hz as f32;
            sim.world.get_mut::<VehiclePhysics>(entity).unwrap().scy = [20.0 - 3.5 * h; 4];
            let trace = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
            let projected = trace.iter().find(|p| p.stage == "pose").unwrap();
            let rebuilt = trace.iter().find(|p| p.stage == "reconstructed").unwrap();
            let floor_contacts = projected.points[1]
                .iter()
                .filter(|y| y.to_bits() == 250.0_f32.to_bits())
                .count();
            assert_eq!(floor_contacts, if pitch == 0.0 { 2 } else { 1 });
            for axis in 0..3 {
                let centroid =
                    |values: [f32; 4]| values.into_iter().map(f64::from).sum::<f64>() / 4.0;
                // Centimetres: tolerance covers f32 rotation/reconstruction,
                // not a permitted extra motion or contact response.
                assert!(
                    (centroid(projected.points[axis]) - centroid(rebuilt.points[axis])).abs()
                        < 0.002,
                    "{hz} Hz pitch={pitch} axis={axis}: centroid moved during rebuilding"
                );
            }
            assert_eq!(
                projected.velocity.map(f32::to_bits),
                rebuilt.velocity.map(f32::to_bits)
            );
            assert_eq!(
                projected.pose.map(f32::to_bits),
                rebuilt.pose.map(f32::to_bits)
            );

            let next = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
            let start = next.iter().find(|p| p.stage == "probe_start").unwrap();
            let floor_offset = |points: [[f32; 4]; 3]| {
                points[1].into_iter().fold(f32::NEG_INFINITY, f32::max) - 250.0
            };
            println!(
                "RECONSTRUCTION hz={hz} pitch={pitch} contacts={floor_contacts} projected_floor_offset_cm={:.6} rebuilt_floor_offset_cm={:.6} roll_before={:.6} roll_after={:.6} pitch_after={:.6}",
                floor_offset(projected.points),
                floor_offset(rebuilt.points),
                trace
                    .iter()
                    .find(|p| p.stage == "probe_start")
                    .unwrap()
                    .pose[0],
                rebuilt.pose[0],
                rebuilt.pose[1],
            );
            for axis in 0..3 {
                for k in 0..4 {
                    assert!(
                        (start.points[axis][k] - rebuilt.points[axis][k]).abs() < 0.002,
                        "{hz} Hz pitch={pitch}: next probes retained deformation or reapplied motion"
                    );
                }
            }
        }
    }
}

#[test]
fn source_reconstruction_reproduces_translation_without_horizontal_velocity() {
    for hz in [20, 21, 120, 240] {
        let mut sim = free_fall(hz, false, false, 30.0, 0.0);
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[0];
        assert!(car.physics.scz.iter().all(|v| v.abs() < 1e-6));
        assert!(
            car.body.z.abs() > 5.0,
            "{hz} Hz fixture must reproduce unforced source translation"
        );
    }
}

#[test]
fn experimental_free_fall_follows_velocity_independently_of_body_orientation() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        for (pitch, roll) in [(30.0, 0.0), (-30.0, 0.0), (60.0, 45.0), (135.0, 180.0)] {
            let mut sim = free_fall(hz, true, true, pitch, roll);
            let dt = LEGACY_UPDATES_PER_SECOND / hz as f32;
            for tick in 1..=hz / 2 {
                sim.step([Input::NEUTRAL]);
                let snapshot = sim.snapshot();
                let car = &snapshot.cars[0];
                assert!(!car.physics.wtouch && !car.physics.mtouch);
                // Fresh-grid cars start at zero physical velocity.
                // Orientation must not add translation to the ballistic curve.
                let time = f64::from(tick) * f64::from(dt);
                let expected_y = -10_000.0 + 7.0 * time * time / 2.0;
                assert!(
                    car.body.x.abs() < 0.05 && car.body.z.abs() < 0.05,
                    "{hz} Hz {pitch}/{roll}: no input/velocity but moved x={} z={}",
                    car.body.x,
                    car.body.z
                );
                assert!(
                    (f64::from(car.body.y) - expected_y).abs() < 0.1,
                    "{hz} Hz {pitch}/{roll}: y={} versus integrated gravity {expected_y}",
                    car.body.y
                );
            }
        }
    }
}

#[test]
fn unequal_free_wheel_velocities_do_not_overrotate_the_chassis_in_one_step() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        for roll in [20.0, 40.0, 60.0, 85.0] {
            let mut sim = free_fall(hz, true, true, 0.0, roll);
            let entity = sim.entities[0];
            sim.world.get_mut::<VehiclePhysics>(entity).unwrap().scy = [143.0, -75.0, 143.0, -75.0];
            let before = sim.snapshot();
            sim.step([Input::NEUTRAL]);
            let after = sim.snapshot();
            let change = after.cars[0].physics.pxy - before.cars[0].physics.pxy;
            // The observed compression must rotate toward flat without
            // crossing it during this short step. The old roll*dt bound was
            // specific to extrapolating the chord over an authored update;
            // it could demand the weak response despite actual compression.
            assert!(
                change < 0.0 && change.abs() <= roll + 0.001,
                "{hz} Hz roll={roll}: uncommanded free-flight change {change}"
            );
            assert!(!after.cars[0].physics.wtouch);
        }
    }
}

#[test]
fn initial_overlap_contributes_to_compression_without_changing_normal_restitution() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        for roll in [-70.0, -40.0, -20.0, 20.0, 40.0, 70.0] {
            let mut impacts = Vec::new();
            let h = LEGACY_UPDATES_PER_SECOND / hz as f32;
            for overlap in [3.0, 10.0] {
                let mut sim = free_fall(hz, true, true, 0.0, roll);
                let entity = sim.entities[0];
                {
                    let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
                    let lowest = body
                        .geometry
                        .keyx
                        .into_iter()
                        .map(|x| {
                            x as f32 * crate::legacy_physics::sin(roll)
                                + body.geometry.grat as f32 * crate::legacy_physics::cos(roll)
                        })
                        .fold(f32::NEG_INFINITY, f32::max);
                    body.y = 250.0 - lowest + overlap;
                }
                let phases =
                    crate::legacy_physics::contact_trace::capture(|| sim.step([Input::NEUTRAL]));
                let state = sim.snapshot();
                assert!(state.cars[0].physics.wtouch);
                // Independent pair geometry: equal free velocities leave its
                // edge unchanged. Isolate initial overlap from the measured
                // motion-induced squared shortening. Actual f32 probe depths
                // preserve the solver's projection/roundoff boundary.
                let geometry = state.cars[0].body.geometry;
                let span = f64::from(geometry.keyx[0].abs() + geometry.keyx[1].abs());
                let start = phases.iter().find(|p| p.stage == "probe_start").unwrap();
                let dx = f64::from(start.points[0][1] - start.points[0][0]);
                let dy = f64::from(start.points[1][1] - start.points[1][0]).abs();
                let deepest = start.points[1]
                    .into_iter()
                    .fold(f32::NEG_INFINITY, f32::max);
                let overlap = f64::from(deepest - 250.0);
                let geometric_y = dy - overlap;
                let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
                let projected_y =
                    f64::from(projected.points[1][1]) - f64::from(projected.points[1][0]);
                let qg = 1.0 - (dx * dx + geometric_y * geometric_y) / (span * span);
                let qp = 1.0 - (dx * dx + projected_y * projected_y) / (span * span);
                let response = |q: f64| q.clamp(0.0, 1.0).sqrt().asin();
                let turn = (response(qg + (qp - qg) / f64::from(h))).to_degrees() * f64::from(h);
                let expected = f64::from(roll) - f64::from(roll.signum()) * turn;
                assert!(
                    (f64::from(state.cars[0].physics.pxy) - expected).abs() < 0.002,
                    "{hz} Hz roll={roll} overlap={overlap}: expected geometric compression {expected}, got {}",
                    state.cars[0].physics.pxy
                );
                impacts.push(state.cars[0].physics.clone());
            }
            // Restitution acts on arriving velocity, not geometric overlap.
            assert_eq!(
                impacts[0].scy.map(f32::to_bits),
                impacts[1].scy.map(f32::to_bits)
            );
        }
    }
}

#[test]
fn approaching_ground_impacts_retain_source_contact_and_restitution_rules() {
    for hz in [20, 21, 60, 120, 240] {
        for roll in [0.0, 30.0, 60.0, 90.0] {
            for speed in [0.0, 80.0, 400.0] {
                // Includes the original five-unit speculative contact reach,
                // actual overlap, and fast impacts. Origin reconstruction and
                // visual following are separate from this one-step response. The
                // fixed angular fallback deliberately uses elapsed time.
                for overlap in [-2.5, 0.0, 10.0] {
                    let responses: Vec<_> = [false, true]
                        .into_iter()
                        .map(|experimental| {
                            let mut sim = free_fall(hz, experimental, true, 0.0, roll);
                            let entity = sim.entities[0];
                            {
                                let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
                                let lowest = body
                                    .geometry
                                    .keyx
                                    .into_iter()
                                    .map(|x| {
                                        x as f32 * crate::legacy_physics::sin(roll)
                                            + body.geometry.grat as f32
                                                * crate::legacy_physics::cos(roll)
                                    })
                                    .fold(f32::NEG_INFINITY, f32::max);
                                body.y = 250.0 - lowest + overlap;
                            }
                            sim.world.get_mut::<VehiclePhysics>(entity).unwrap().scy = [speed; 4];
                            sim.step([Input::NEUTRAL]);
                            sim.snapshot().cars[0].physics.clone()
                        })
                        .collect();
                    let source = &responses[0];
                    let experimental = &responses[1];
                    assert_eq!(
                        source.scy.map(f32::to_bits),
                        experimental.scy.map(f32::to_bits)
                    );
                    assert_eq!(source.wtouch, experimental.wtouch);
                    assert_eq!(source.mtouch, experimental.mtouch);
                }
            }
        }
    }
}

/// Start each sample at the same geometry and wheel velocities, far from any
/// surface. This separates the compression map's timestep dependence from
/// collision grouping, subsequent contacts and visual interpolation.
#[test]
#[ignore = "isolated source compression response observations, not trajectory targets"]
fn report_free_fall_pair_rotation() {
    for difference in [5.0, 50.0, 218.0] {
        for roll in [20.0, 45.0, 85.0] {
            for hz in [20, 21, 60, 120, 240] {
                let mut sim = free_fall(hz, true, true, 0.0, roll);
                let entity = sim.entities[0];
                sim.world.get_mut::<VehiclePhysics>(entity).unwrap().scy =
                    [143.0, 143.0 - difference, 143.0, 143.0 - difference];
                sim.step([Input::NEUTRAL]);
                let state = sim.snapshot();
                let car = &state.cars[0];
                assert!(!car.physics.wtouch);
                let angle = car.physics.pxy - roll;
                println!(
                    "FREE_PAIR velocity_difference={difference} roll={roll} hz={hz} angle_degrees={angle:.3} instantaneous_degrees_per_second={:.3}",
                    angle * hz as f32
                );
            }
        }
    }
}

#[test]
fn free_compression_follows_the_short_tick_strain_clock() {
    for difference in [5.0_f32, 40.0, 135.0] {
        for roll in [20.0, 45.0, 85.0] {
            for hz in [20, 21, 59, 60, 120, 144, 240] {
                let mut sim = free_fall(hz, true, true, 0.0, roll);
                let entity = sim.entities[0];
                sim.world.get_mut::<VehiclePhysics>(entity).unwrap().scy =
                    [143.0, 143.0 - difference, 143.0, 143.0 - difference];
                let geometry = sim.world.get::<VehicleBody>(entity).unwrap().geometry;
                sim.step([Input::NEUTRAL]);
                let state = sim.snapshot();
                let car = &state.cars[0];
                assert!(!car.physics.wtouch);
                let rate = f64::from(roll - car.physics.pxy) * f64::from(hz);
                assert_free_compression_rate(rate, roll, f64::from(difference), geometry, hz);
            }
        }
    }
}

#[test]
fn free_probe_motion_preserves_authored_rates_and_integrates_their_travel() {
    use crate::legacy_physics::contact_trace;
    for hz in [20, 21, 60, 120, 240] {
        let mut sim = free_fall(hz, true, true, 0.0, 40.0);
        let entity = sim.entities[0];
        let initial_rates = [143.0, -75.0, 143.0, -75.0];
        sim.world.get_mut::<VehiclePhysics>(entity).unwrap().scy = initial_rates;
        let h = LEGACY_UPDATES_PER_SECOND / hz as f32;
        let trace = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
        let entry = trace.iter().find(|p| p.stage == "entry").unwrap();
        let free = trace.iter().find(|p| p.stage == "free").unwrap();
        let kicked = initial_rates.map(|v| v + 7.0 * h);
        assert_eq!(
            free.velocity.map(f32::to_bits),
            kicked.map(f32::to_bits),
            "{hz} Hz: geometric prediction replaced the source response channels"
        );
        for (k, rate) in kicked.into_iter().enumerate() {
            let expected_y = entry.points[1][k] + rate * h - 7.0 * h * h / 2.0;
            // Independent point construction can differ by a few f32 ULPs at
            // this 10,000 cm world coordinate; this is not a motion tolerance.
            assert!((free.points[1][k] - expected_y).abs() < 0.004);
            for axis in [0, 2] {
                assert!((free.points[axis][k] - entry.points[axis][k]).abs() < 0.004);
            }
        }
    }
}

#[test]
fn partial_floor_contact_uses_measured_squared_shortening() {
    let roll = 30.0_f32;
    let descent = 20.0_f32;
    for hz in [20, 21, 60, 120, 240] {
        let mut sim = free_fall(hz, true, true, 0.0, roll);
        let entity = sim.entities[0];
        let h = LEGACY_UPDATES_PER_SECOND / hz as f32;
        let span;
        {
            let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
            let lowest = body
                .geometry
                .keyx
                .into_iter()
                .map(|x| {
                    x as f32 * crate::legacy_physics::sin(roll)
                        + body.geometry.grat as f32 * crate::legacy_physics::cos(roll)
                })
                .fold(f32::NEG_INFINITY, f32::max);
            body.y = 250.0 - lowest;
            span = f64::from(body.geometry.keyx[0].abs() + body.geometry.keyx[1].abs());
        }
        // Fixture only: compensate half-step gravity so actual probe travel is
        // precisely descent*h at every rate. This isolates the contact clock,
        // rather than comparing different gravity trajectories or impact phases.
        sim.world.get_mut::<VehiclePhysics>(entity).unwrap().scy = [descent - 3.5 * h; 4];
        sim.step([Input::NEUTRAL]);
        let state = sim.snapshot();
        let car = &state.cars[0];
        assert!(car.physics.wtouch && !car.physics.mtouch);
        let difference = f64::from(descent);
        let reference_ratio_squared = 1.0
            + (difference * difference * f64::from(h)
                - 2.0 * span * f64::from(roll).to_radians().sin() * difference)
                / (span * span);
        let expected = reference_ratio_squared.sqrt().acos().to_degrees();
        let actual = f64::from(roll - car.physics.pxy) / f64::from(h);
        // Deterministic degree-table interpolation and f32 world-coordinate
        // arithmetic differ from this independent full-precision calculation.
        assert!(
            (actual - expected).abs() < 0.03,
            "{hz} Hz: contact rate {actual} versus authored chord response {expected}"
        );
    }
}

#[test]
fn an_outgoing_rebound_is_not_pinned_inside_the_speculative_ground_reach() {
    for surface in [250, -200] {
        let mut track = Track::default();
        track.trackers.clear();
        if surface != 250 {
            track.trackers.push(crate::legacy_physics::Tracker {
                source_object: None,
                x: 0,
                y: surface,
                z: 0,
                radx: 1000,
                rady: 100,
                radz: 1000,
                xy: 0,
                zy: 0,
                skid: 0,
                damage: 0,
                notwall: false,
            });
        }
        for hz in [20, 21, 59, 60, 120, 144, 240] {
            let definition =
                RaceDefinition::new(track.clone(), vec![crate::car::CarDefinition::tornado()], 0)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap()
                    .with_experimental_scaling(true);
            let mut sim = Simulation::from_definition(&definition);
            let entity = sim.entities[0];
            {
                let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
                body.x = 0.0;
                body.z = 0.0;
                body.y = surface as f32 - body.geometry.grat as f32;
            }
            {
                let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                physics.scy = [-20.0; 4];
                physics.mtouch = false;
                physics.wtouch = false;
            }
            let before = sim.snapshot();
            sim.step([Input::NEUTRAL]);
            let after = sim.snapshot();
            let car = &after.cars[0];
            assert!(
                car.body.y < before.cars[0].body.y,
                "{hz} Hz surface={surface} pinned an outgoing rebound"
            );
            assert!(
                !car.physics.wtouch && !car.physics.mtouch,
                "{hz} Hz surface={surface} recaptured an outgoing rebound"
            );
            let expected = -20.0 + 7.0 * LEGACY_UPDATES_PER_SECOND / hz as f32;
            assert!(
                car.physics
                    .scy
                    .into_iter()
                    .all(|v| (v - expected).abs() < 0.0001)
            );
        }
    }
}

fn assert_free_compression_rate(
    rate: f64,
    roll: f32,
    difference: f64,
    geometry: crate::legacy_physics::Geometry,
    hz: u32,
) {
    let rest = f64::from(geometry.keyx[0].abs() + geometry.keyx[1].abs());
    let closing = difference / rest;
    let shortening = 2.0 * libm::sin(f64::from(roll).to_radians()) * closing
        - closing * closing * f64::from(LEGACY_UPDATES_PER_SECOND / hz as f32);
    let authored_angle = libm::asin(libm::sqrt(shortening.clamp(0.0, 1.0)))
        .to_degrees()
        .max(1.0);
    let expected = authored_angle * f64::from(LEGACY_UPDATES_PER_SECOND);
    // Independent rigid-edge/source-response calculation. Tolerance covers
    // table-interpolated f32 trigonometry and observing fractional pose changes.
    let resolution = expected * 0.001;
    assert!(
        (rate - expected).abs() < resolution,
        "{hz} Hz roll={roll} dv={difference}: {rate} versus authored rate {expected}"
    );
}

#[test]
fn the_first_airborne_step_after_a_side_impact_obeys_the_response_clock() {
    for hz in [60, 120, 144, 240] {
        let mut sim = free_fall(hz, true, true, 0.0, 90.0);
        let entity = sim.entities[0];
        sim.world.get_mut::<VehicleBody>(entity).unwrap().y = -800.0;
        sim.world.get_mut::<VehiclePhysics>(entity).unwrap().scy = [80.0; 4];
        let mut first = None;
        for _ in 0..hz {
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            if state.cars[0].physics.wtouch {
                first = Some(state);
                break;
            }
        }
        let first = first.expect("drop must hit the floor");
        let before = &first.cars[0];
        assert!(!before.physics.mtouch);
        assert!(before.physics.scy[0] > 0.0 && before.physics.scy[1] < 0.0);
        sim.step([Input::NEUTRAL]);
        let state = sim.snapshot();
        let after = &state.cars[0];
        assert!(
            !after.physics.wtouch,
            "fixture must isolate an actual free-motion step"
        );
        let rate = f64::from(before.physics.pxy - after.physics.pxy) * f64::from(hz);
        let difference = f64::from(before.physics.scy[0] - before.physics.scy[1]);
        assert_free_compression_rate(
            rate,
            before.physics.pxy,
            difference,
            before.body.geometry,
            hz,
        );
    }
}
