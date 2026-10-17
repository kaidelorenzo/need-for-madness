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
fn unsupported_wheels_do_not_project_the_chassis_rotation() {
    let mut body = body();
    body.y = -12_000.0;
    let mut dynamics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
    dynamics.scy = [-80.0, 80.0, -80.0, 80.0];
    let mut integration = Integration::default();
    let mut random = PhysicsRandom::default();
    let mut step = legacy_physics::MotionStep::new(Step::at(0, 120), &mut integration);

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
