//! Optional simulation report, not a claim of cross-rate parity.
//! Run with `cargo test -p nfm-sim report_ramp_rates -- --ignored --nocapture`.
use super::*;

const RATES: [u32; 5] = [20, 30, 60, 120, 240];

struct Scenario {
    name: String,
    definition: RaceDefinition,
    start_z: f32,
    speed: f32,
    reserve: i32,
    exit_z: f32,
    throttle: bool,
}

fn scenarios() -> Vec<Scenario> {
    let stage = RaceDefinition::new(stage_26(), vec![CarDefinition::tornado()], 0).unwrap();
    let mut scenarios = Vec::new();
    for reserve in [0, 200] {
        // Shift the approach relative to the collision sampling intervals.
        for phase in [0, 70, 140] {
            scenarios.push(Scenario {
                name: format!("stage26-reserve{reserve}-phase{phase}"),
                definition: stage.clone(),
                start_z: 16_000.0 + phase as f32,
                speed: 282.0,
                reserve,
                exit_z: 25_000.0,
                throttle: true,
            });
        }
    }
    for angle in [15, 30, 45] {
        let track = Track {
            trackers: vec![crate::legacy_physics::Tracker {
                source_object: None,
                x: 0,
                y: -200,
                z: 8_000,
                radx: 1_000,
                rady: 2_000,
                radz: 1_500,
                xy: 0,
                zy: -angle,
                skid: 0,
                damage: 0,
                notwall: false,
            }],
            ..Track::default()
        };
        scenarios.push(Scenario {
            name: format!("incline{angle}"),
            definition: RaceDefinition::new(track, vec![CarDefinition::tornado()], 0).unwrap(),
            start_z: 6_000.0,
            speed: 200.0,
            reserve: 200,
            exit_z: 9_600.0,
            throttle: false,
        });
    }
    scenarios
}

#[derive(Clone, Copy)]
enum Clock {
    Reference,
    Fixed(u32),
}
impl Clock {
    fn hz(self) -> f32 {
        match self {
            Self::Reference => LEGACY_UPDATES_PER_SECOND,
            Self::Fixed(hz) => hz as f32,
        }
    }
}

struct Takeoff {
    forward: f32,
    upward: f32,
    pitch: f32,
    speed: f32,
}
struct Measurement {
    takeoff: Takeoff,
    travel: f32,
    landing_seconds: f32,
    resets: u32,
    partial_seconds: f32,
}
impl Measurement {
    fn errors(&self, reference: &Self) -> [f32; 3] {
        [
            (self.takeoff.forward, reference.takeoff.forward),
            (self.takeoff.upward, reference.takeoff.upward),
            (self.travel, reference.travel),
        ]
        .map(|(actual, reference)| (actual - reference).abs() / reference.abs() * 100.0)
    }
}

fn measure(scenario: &Scenario, clock: Clock) -> Measurement {
    let definition = match clock {
        Clock::Reference => scenario.definition.clone(),
        Clock::Fixed(hz) => scenario.definition.clone().with_tick_hz(hz).unwrap(),
    };
    let mut simulation = approach(&definition);
    let entity = simulation.entities[0];
    simulation.world.get_mut::<VehicleBody>(entity).unwrap().z = scenario.start_z;
    {
        let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.speed = scenario.speed;
        physics.scz = [scenario.speed; 4];
        physics.xtpower = scenario.reserve;
    }
    let mut resets = 0;
    let mut partial_ticks = 0;
    let mut takeoff = None;
    for tick in 0_u32.. {
        let before = simulation.snapshot();
        let before = &before.cars[0];
        if takeoff.is_none() {
            resets += u32::from(before.physics.mtouch && before.physics.skid == 2);
            partial_ticks += u32::from(before.physics.wtouch && !before.physics.mtouch);
        }
        let input = if scenario.throttle {
            Input::UP
                | if before.body.z >= scenario.exit_z {
                    Input::HANDBRAKE
                } else {
                    0
                }
        } else {
            0
        };
        let inputs = [Input::from_bits(input).unwrap()];
        match clock {
            Clock::Reference => simulation.step_legacy_reference(inputs),
            Clock::Fixed(_) => simulation.step(inputs),
        }
        let state = simulation.snapshot();
        let car = &state.cars[0];
        assert!(
            [
                car.body.x,
                car.body.y,
                car.body.z,
                car.physics.pzy,
                car.physics.speed
            ]
            .into_iter()
            .chain(car.physics.scx)
            .chain(car.physics.scy)
            .chain(car.physics.scz)
            .all(f32::is_finite),
            "{} at {} Hz produced non-finite state",
            scenario.name,
            clock.hz()
        );
        if takeoff.is_none() && car.body.z >= scenario.exit_z && !car.physics.wtouch {
            takeoff = Some(Takeoff {
                forward: car.physics.scz.iter().sum::<f32>() / 4.0,
                upward: -car.physics.scy.iter().sum::<f32>() / 4.0,
                pitch: car.physics.pzy,
                speed: car.physics.speed,
            });
        }
        let seconds = (tick + 1) as f32 / clock.hz();
        if car.body.z > scenario.exit_z + 500.0
            && car.physics.wtouch
            && let Some(takeoff) = takeoff
        {
            return Measurement {
                takeoff,
                travel: car.body.z - scenario.start_z,
                landing_seconds: seconds,
                resets,
                partial_seconds: partial_ticks as f32 / clock.hz(),
            };
        }
        assert!(
            seconds <= 12.0,
            "{} did not take off and land at {} Hz",
            scenario.name,
            clock.hz()
        );
    }
    unreachable!("unbounded simulation loop")
}

#[test]
#[ignore = "diagnostic report; prints differences without asserting physics parity"]
fn report_ramp_rates() {
    let mut total_errors = [[0.0; 3]; RATES.len()];
    let scenarios = scenarios();
    println!(
        "scenario,clock,forward,upward,pitch,speed,travel,landing_seconds,resets,partial_seconds"
    );
    for scenario in &scenarios {
        let reference = measure(scenario, Clock::Reference);
        print_measurement(&scenario.name, "reference", &reference);
        for (index, hz) in RATES.into_iter().enumerate() {
            let actual = measure(scenario, Clock::Fixed(hz));
            print_measurement(&scenario.name, &hz.to_string(), &actual);
            for (sum, error) in total_errors[index]
                .iter_mut()
                .zip(actual.errors(&reference))
            {
                *sum += error;
            }
        }
    }
    println!("hz,mean_forward_error_percent,mean_upward_error_percent,mean_travel_error_percent");
    for (hz, sums) in RATES.into_iter().zip(total_errors) {
        let [forward, upward, travel] = sums.map(|sum| sum / scenarios.len() as f32);
        println!("{hz},{forward:.3},{upward:.3},{travel:.3}");
    }
}

fn print_measurement(name: &str, clock: &str, measured: &Measurement) {
    let Takeoff {
        forward,
        upward,
        pitch,
        speed,
    } = measured.takeoff;
    println!(
        "{name},{clock},{forward:.6},{upward:.6},{pitch:.6},{speed:.6},{:.6},{:.6},{},{:.6}",
        measured.travel, measured.landing_seconds, measured.resets, measured.partial_seconds
    );
}
