//! Optional observations of current handling, not cross-rate acceptance targets.
//! Run `just physics-report`; compare a reported playtesting problem, not endpoint scores.
use super::timestep_tests::{input, simulation, wall_impacts};
use super::*;
const RATES: [u32; 8] = [21, 20, 30, 59, 60, 120, 144, 240];

fn print_car(scenario: &str, hz: u32, car: &CarSnapshot) {
    let values = [
        car.body.x,
        car.body.y,
        car.body.z,
        car.body.xz,
        car.body.xy,
        car.physics.speed,
        car.physics.power,
    ];
    assert!(
        values.into_iter().all(f32::is_finite),
        "{scenario} {hz} Hz invalid state"
    );
    println!(
        "{scenario},{hz},{},{},{},{},{},{},{}",
        values[0], values[1], values[2], values[3], values[4], values[5], values[6]
    );
}
#[test]
#[ignore = "handling observations; no cross-rate endpoint tolerance"]
fn report_driving_rates() {
    println!("scenario,hz,x,y,z,yaw,roll,speed,power");
    for hz in RATES {
        let mut sim = simulation(hz, 1);
        for frame in 0..hz * 10 {
            sim.step([input(if (5 * hz..7 * hz).contains(&frame) {
                9
            } else {
                1
            })]);
        }
        print_car("driving", hz, &sim.snapshot().cars[0]);
        let mut sim = simulation(hz, 1);
        for frame in 0..hz * 6 {
            let handbrake = if frame > hz * 2 { Input::HANDBRAKE } else { 0 };
            sim.step([input(Input::UP | Input::LEFT | handbrake)]);
        }
        print_car("handbrake", hz, &sim.snapshot().cars[0]);
    }
}
#[test]
#[ignore = "wall damage totals are observations, not a percentage target"]
fn report_wall_rates() {
    println!("scenario,hz,peak_damage,z");
    for (hz, damage, z) in wall_impacts() {
        assert!(z.is_finite());
        println!("wall,{hz},{damage},{z}");
    }
}
#[test]
#[ignore = "shared-launch flight observations; no pitch, time or range matching budget"]
fn report_trick_flight_rates() {
    use super::jump_tests::{flight, launch, stage_26};
    let definition =
        crate::definition::RaceDefinition::new(stage_26(), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(21)
            .unwrap();
    let launch = launch(&definition);
    println!("scenario,hz,landing_seconds,range_cm,pitch_at_one_second");
    for hz in RATES {
        let (time, range, pitch) = flight(&definition.clone().with_tick_hz(hz).unwrap(), &launch);
        assert!([time, range, pitch].into_iter().all(f32::is_finite));
        println!("trick_flight,{hz},{time},{range},{pitch}");
    }
}
#[test]
#[ignore = "free-flight endpoint observations; no cross-rate position budget"]
fn report_pitched_flight_rates() {
    println!("scenario,hz,x,y,z,yaw,roll,speed,power");
    for hz in RATES {
        let mut sim = simulation(hz, 1);
        let car = sim.entities[0];
        sim.world.get_mut::<VehicleBody>(car).unwrap().y = -12_000.0;
        {
            let mut physics = sim.world.get_mut::<VehiclePhysics>(car).unwrap();
            physics.pzy = -20.0;
            physics.scy = [-100.0; 4];
            physics.scz = [180.0; 4];
        }
        for _ in 0..hz {
            sim.step([Input::NEUTRAL]);
        }
        let car = &sim.snapshot().cars[0];
        assert_eq!(car.physics.loop_state, 0);
        print_car("pitched_flight", hz, car);
    }
}
