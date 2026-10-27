//! Kinematic invariants: orientation cannot manufacture translation.
use super::*;
use crate::definition::RaceDefinition;

fn free_fall(hz: u32, experimental: bool, pitch: f32, roll: f32) -> Simulation {
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap())
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(experimental);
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
fn source_reconstruction_reproduces_translation_without_horizontal_velocity() {
    for hz in [20, 21, 120, 240] {
        let mut sim = free_fall(hz, false, 30.0, 0.0);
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
            let mut sim = free_fall(hz, true, pitch, roll);
            let dt = LEGACY_UPDATES_PER_SECOND / hz as f32;
            let mut expected_y = -10_000.0_f64;
            for _ in 0..hz / 2 {
                sim.step([Input::NEUTRAL]);
                let snapshot = sim.snapshot();
                let car = &snapshot.cars[0];
                assert!(!car.physics.wtouch && !car.physics.mtouch);
                expected_y += f64::from(car.physics.scy[0]) * f64::from(dt);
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
