//! The authored gravity map has a fractional flow, independently of contacts.
use super::*;
mod contact;
use crate::legacy_physics::{
    Integration, MotionStep, PhysicsRandom, Step, TORNADO, advance_motion, contact_trace,
};

fn airborne(velocity: [f32; 4]) -> CarSnapshot {
    let mut car = CarSnapshot::on_grid(
        &Track::default(),
        &CarDefinition::tornado(),
        PlayerId(0),
        PlayerCount::new(1).unwrap(),
    );
    car.body.y = -5000.0;
    car.physics.scy = velocity;
    car.physics.mtouch = false;
    car.physics.wtouch = false;
    car
}
fn step(car: &mut CarSnapshot, timing: Step) {
    advance_motion(
        &mut car.physics,
        &mut car.body,
        Input::NEUTRAL,
        TORNADO,
        &[],
        &mut PhysicsRandom::new(0),
        &mut MotionStep::new(timing, &mut Integration::default()),
    );
}

#[test]
fn fractional_gravity_flow_preserves_authored_samples() {
    for velocity in [-80.0, 0.0, 30.0] {
        for divisions in [2_u16, 4, 8, 16] {
            let mut native = airborne([velocity; 4]);
            let mut fine = native.clone();
            let timing = Step {
                scale: 1.0 / f32::from(divisions),
                ..Step::SOURCE
            }
            .with_experimental_scaling(true);
            for interval in 1..=16 {
                step(&mut native, Step::SOURCE);
                for _ in 0..divisions {
                    step(&mut fine, timing);
                }
                assert!(
                    (native.body.y - fine.body.y).abs() < 0.02,
                    "velocity={velocity}, subdivisions={divisions}, interval={interval}: native y={} fine y={}",
                    native.body.y,
                    fine.body.y
                );
                assert_eq!(native.physics.scy, fine.physics.scy);
                assert!(!fine.physics.wtouch);
            }
        }
    }
}

#[test]
fn production_gravity_steps_follow_the_authored_ballistic_curve() {
    for hz in [20, 21, 60, 120, 240] {
        let mut car = airborne([-12.0; 4]);
        let timing = Step::at(hz).with_experimental_scaling(true);
        for tick in 1..=hz / 2 {
            step(&mut car, timing);
            let time = f64::from(tick) * f64::from(timing.scale);
            let expected = -5000.0 - 12.0 * time + 7.0 * time * (time + 1.0) / 2.0;
            assert!(
                (f64::from(car.body.y) - expected).abs() < 0.02,
                "{hz} Hz tick {tick}: y={}, authored curve={expected}",
                car.body.y
            );
        }
    }
}

#[test]
fn rigid_prediction_does_not_turn_gravity_position_offset_into_velocity() {
    for hz in [20, 21, 120, 240] {
        let mut car = airborne([-60.0, -20.0, -60.0, -20.0]);
        car.physics.pxy = 20.0;
        car.body.xy = 20.0;
        let timing = Step::at(hz).with_experimental_scaling(true);
        let expected = -40.0 + 7.0 * timing.scale;
        let phases = contact_trace::capture(|| step(&mut car, timing));
        let free = phases.iter().find(|p| p.stage == "free").unwrap();
        let actual = free.velocity.iter().sum::<f32>() / 4.0;
        assert!(
            (actual - expected).abs() < 0.02,
            "{hz} Hz: stored vertical rate {actual}, expected {expected}"
        );
    }
}

#[test]
fn gravity_motion_rate_matches_measured_free_flight_derivative() {
    for hz in [20, 21, 59, 120, 240] {
        let timing = Step::at(hz).with_experimental_scaling(true);
        let mut car = airborne([-12.0; 4]);
        let mut positions = vec![car.body.y];
        let mut rates = vec![car.physics.scy[0]];
        for _ in 0..24 {
            step(&mut car, timing);
            positions.push(car.body.y);
            rates.push(car.physics.scy[0]);
        }
        let mut integration = Integration::default();
        let motion = MotionStep::new(timing, &mut integration);
        for tick in 1..24 {
            let derivative = (positions[tick + 1] - positions[tick - 1]) / (2.0 * timing.scale);
            let contact_rate = motion.gravity_motion_rate(rates[tick], 7.0);
            assert!(
                (derivative - contact_rate).abs() < 0.02,
                "{hz} Hz tick {tick}: measured derivative {derivative}, contact rate {contact_rate}"
            );
        }
    }
}
