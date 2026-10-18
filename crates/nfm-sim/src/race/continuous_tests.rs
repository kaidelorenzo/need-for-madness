#![allow(clippy::float_cmp)]

use crate::{
    definition::RaceDefinition,
    input::Input,
    legacy_physics::{
        self, Body, Geometry, Integration, PhysicsRandom, Step, TORNADO, VehicleDynamics,
    },
};

fn simulation(hz: u32) -> super::Simulation {
    super::Simulation::from_definition(
        &RaceDefinition::new(
            super::Track {
                trackers: vec![],
                ..super::Track::default()
            },
            vec![crate::car::CarDefinition::tornado()],
            0,
        )
        .unwrap()
        .with_tick_hz(hz)
        .unwrap(),
    )
}

fn body() -> Body {
    Body {
        x: -300.25,
        y: 206.0,
        z: 0.0,
        xz: 0.0,
        xy: 0.0,
        zy: 0.0,
        wxz: 0.0,
        geometry: Geometry {
            keyx: [-65, 65, -65, 65],
            keyz: [55, 55, -147, -147],
            grat: 44,
        },
        polygons: vec![].into(),
        max_radius: 220,
    }
}

fn rigid_contact_heights(car: &super::CarSnapshot) -> [f32; 4] {
    let body = &car.body;
    let mut x: [f32; 4] = std::array::from_fn(|wheel| body.geometry.keyx[wheel] as f32 + body.x);
    let mut y = [body.geometry.grat as f32 + body.y; 4];
    let mut z: [f32; 4] = std::array::from_fn(|wheel| body.geometry.keyz[wheel] as f32 + body.z);
    let (roll, pitch) = (body.xy, body.zy);
    for wheel in 0..4 {
        let local_x = x[wheel] - body.x;
        let local_y = y[wheel] - body.y;
        x[wheel] =
            body.x + local_x * legacy_physics::cos(roll) - local_y * legacy_physics::sin(roll);
        y[wheel] =
            body.y + local_x * legacy_physics::sin(roll) + local_y * legacy_physics::cos(roll);
        let local_y = y[wheel] - body.y;
        let local_z = z[wheel] - body.z;
        y[wheel] =
            body.y + local_y * legacy_physics::cos(pitch) - local_z * legacy_physics::sin(pitch);
        z[wheel] =
            body.z + local_y * legacy_physics::sin(pitch) + local_z * legacy_physics::cos(pitch);
    }
    y
}

fn airborne_maneuver(hz: u32, bits: u8) -> ([f32; 3], [f32; 2]) {
    let mut sim = simulation(hz);
    let car = sim.entities[0];
    sim.world
        .get_mut::<crate::components::VehicleBody>(car)
        .unwrap()
        .y = -12_000.0;
    sim.world
        .get_mut::<crate::components::VehiclePhysics>(car)
        .unwrap()
        .scy = [-20.0; 4];
    for tick in 0..hz {
        // `handb` starts the airborne stunt latch. Like the original control,
        // it is a one-shot press: the maneuver continues after release.
        let input = if tick == 0 {
            bits | Input::HANDBRAKE
        } else {
            bits
        };
        sim.step([Input::from_bits(input).unwrap()]);
    }
    let car = &sim.snapshot().cars[0];
    (
        [car.body.x, car.body.y, car.body.z],
        [car.physics.pxy, car.physics.pzy],
    )
}

#[test]
fn continuous_pose_has_no_hidden_fractional_remainder() {
    let mut body = body();
    let mut dynamics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
    let mut integration = Integration::default();
    let mut random = PhysicsRandom::default();
    let mut step = legacy_physics::MotionStep::new(Step { scale: 0.25 }, &mut integration);

    legacy_physics::advance_motion(
        &mut dynamics,
        &mut body,
        Input::from_bits(Input::UP | Input::HANDBRAKE).unwrap(),
        TORNADO,
        &[],
        &[],
        &mut random,
        &mut step,
    );

    assert_ne!(body.x.fract(), 0.0);
    assert!(body.x.is_finite() && body.y.is_finite() && body.z.is_finite());
    assert_eq!(integration.previous_heading, 0.0);
}

#[test]
fn continuous_trigonometry_interpolates_between_source_degrees() {
    assert!(crate::legacy_physics::sin(0.5) > 0.0);
    assert!(crate::legacy_physics::sin(0.5) < crate::legacy_physics::sin(1.0));
}

#[test]
fn handbrake_turning_emits_skid_events_at_arbitrary_rates() {
    for hz in [20, 30, 120] {
        let mut sim = simulation(hz);
        for frame in 0..hz * 8 {
            let handbrake = if frame >= hz * 3 { Input::HANDBRAKE } else { 0 };
            sim.step([Input::from_bits(Input::UP | Input::LEFT | handbrake).unwrap()]);
        }
        let car = &sim.snapshot().cars[0];
        assert!(
            car.physics.skid_events > 0,
            "{hz} Hz handbrake turn produced no skid event (speed {}, skid {}, dcnt {})",
            car.physics.speed,
            car.physics.skid,
            car.physics.dcnt,
        );
    }
}

#[test]
fn unsupported_wheels_do_not_project_the_chassis_rotation() {
    let mut body = body();
    body.y = -12_000.0;
    let mut dynamics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
    dynamics.scy = [-80.0, 80.0, -80.0, 80.0];
    let mut integration = Integration::default();
    let mut random = PhysicsRandom::default();
    let mut step = legacy_physics::MotionStep::new(Step::at(120), &mut integration);

    legacy_physics::advance_motion(
        &mut dynamics,
        &mut body,
        Input::NEUTRAL,
        TORNADO,
        &[],
        &[],
        &mut random,
        &mut step,
    );

    assert_eq!([dynamics.pxy, dynamics.pzy], [0.0, 0.0]);
}

#[test]
fn source_rate_rear_landing_preserves_java_gravity_order() {
    let mut body = body();
    body.y = 40.0;
    let mut dynamics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
    dynamics.pzy = 45.0;
    dynamics.scy = [80.0; 4];
    let mut integration = Integration::default();
    let mut random = PhysicsRandom::default();
    let mut step = legacy_physics::MotionStep::new(Step::LEGACY, &mut integration);

    legacy_physics::advance_motion(
        &mut dynamics,
        &mut body,
        Input::from_bits(Input::UP).unwrap(),
        TORNADO,
        &[],
        &[],
        &mut random,
        &mut step,
    );

    // First row of the Java rear_landing fixture. Continuous pose values are
    // allowed to retain their sub-unit remainder, unlike Java's integer body.
    for (actual, expected) in [body.x, body.y, body.z, body.xz, body.xy, body.zy]
        .into_iter()
        .zip([-300.0, 146.0, 23.0, 0.0, 0.0, 16.0])
    {
        assert!((actual - expected).abs() < 1.0, "{actual} != {expected}");
    }
    assert!((dynamics.pzy - 29.0).abs() < 1.0);
    assert!(dynamics.wtouch);
}

#[test]
fn rear_first_landings_settle_upright_at_arbitrary_rates() {
    for hz in [20, 30, 59, 120, 144, 240] {
        let mut sim = simulation(hz);
        let car = sim.entities[0];
        sim.world
            .get_mut::<crate::components::VehicleBody>(car)
            .unwrap()
            .y = -1000.0;
        let mut physics = sim
            .world
            .get_mut::<crate::components::VehiclePhysics>(car)
            .unwrap();
        physics.pzy = 45.0;
        physics.scy = [80.0; 4];

        let mut deepest_center = f32::NEG_INFINITY;
        let mut deepest_wheel = f32::NEG_INFINITY;
        let mut deepest_state = None;
        for frame in 0..hz * 4 {
            sim.step([Input::NEUTRAL]);
            let snapshot = sim.snapshot();
            let car = &snapshot.cars[0];
            deepest_center = deepest_center.max(car.body.y);
            if car.physics.wtouch {
                let heights = rigid_contact_heights(car);
                let deepest = heights.into_iter().fold(f32::NEG_INFINITY, f32::max);
                if deepest > deepest_wheel {
                    deepest_wheel = deepest;
                    deepest_state = Some((
                        frame,
                        car.body.y,
                        car.body.xy,
                        car.body.zy,
                        car.physics.pxy,
                        car.physics.pzy,
                        car.physics.mtouch,
                        heights,
                    ));
                }
            }
        }

        let landed = &sim.snapshot().cars[0];
        let pitch = landed
            .physics
            .pzy
            .rem_euclid(360.0)
            .min((360.0 - landed.physics.pzy.rem_euclid(360.0)).abs());
        assert!(landed.physics.mtouch, "{hz} Hz car did not settle");
        assert!(pitch < 10.0, "{hz} Hz car settled at {pitch} degrees");
        assert!(
            deepest_center < 250.0,
            "{hz} Hz chassis center crossed the ground: {deepest_center}"
        );
        assert!(
            deepest_wheel <= 256.0,
            "{hz} Hz rigid wheel crossed the contact skin: {deepest_wheel}, {deepest_state:?}"
        );
    }
}

#[test]
fn airborne_directional_controls_keep_their_translation_at_high_rates() {
    for bits in [
        Input::LEFT,
        Input::RIGHT,
        Input::UP,
        Input::DOWN,
        Input::UP | Input::DOWN,
    ] {
        let mut reference = None;
        for hz in [20, 30, 120] {
            let (position, attitude) = airborne_maneuver(hz, bits);
            let (neutral_position, _) = airborne_maneuver(hz, 0);
            let control_translation: [f32; 3] =
                std::array::from_fn(|axis| position[axis] - neutral_position[axis]);
            if hz == 30 {
                reference = Some((control_translation, attitude));
            } else if let Some((reference_position, reference_angles)) = reference {
                let translation_error = control_translation
                    .into_iter()
                    .zip(reference_position)
                    .map(|(actual, expected)| (actual - expected).abs())
                    .fold(0.0_f32, f32::max);
                // Controls are rates and gravity is integrated over elapsed
                // time, so the same one-second airborne maneuver should stay
                // close at every supported fixed rate.
                assert!(
                    translation_error < 10.0,
                    "{hz} Hz {bits}: {translation_error}"
                );
                assert!((attitude[0] - reference_angles[0]).abs() < 30.0);
                assert!((attitude[1] - reference_angles[1]).abs() < 30.0);
            }
        }
    }
}
