//! Full stage-26 jumps and isolated air controls from the same real launch.
use super::{test_content::original_stage, *};
use crate::{definition::RaceDefinition, legacy_physics::TORNADO};

mod large_falls;

pub(super) fn stage_26() -> Track {
    original_stage(include_str!("../../../../assets/stages/26.txt"))
}

fn approach(definition: &RaceDefinition) -> Simulation {
    let mut sim = Simulation::from_definition(definition);
    let entity = sim.entities[0];
    {
        let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = 0.0;
        body.z = 16_000.0;
    }
    {
        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.power = 98.0;
        physics.speed = TORNADO.swits[2] as f32;
        physics.scz = [physics.speed; 4];
        physics.mtouch = true;
        physics.wtouch = true;
    }
    sim
}

pub(super) fn launch(definition: &RaceDefinition) -> Snapshot {
    let mut sim = approach(definition);
    for _ in 0..definition.tick_hz() * 5 {
        sim.step([Input::from_bits(Input::UP).unwrap()]);
        let state = sim.snapshot();
        if state.cars[0].body.z > 25_000.0 && !state.cars[0].physics.wtouch {
            return state;
        }
    }
    panic!("Tornado Shark did not leave the first stage-26 ramp");
}

#[derive(Clone, Copy, Debug)]
enum TrickEntry {
    Takeoff,
    BeyondRamp,
}

#[derive(Debug)]
struct Jump {
    launch_vertical: f32,
    launch_forward: f32,
    landing_z: f32,
    landing_time: f32,
}

fn independent_jump(definition: &RaceDefinition, entry: TrickEntry) -> Jump {
    let mut sim = approach(definition);
    let hz = definition.tick_hz();
    let mut takeoff = None;
    let mut trick_engaged = false;
    for tick in 1..=hz * 8 {
        let previous = sim.snapshot();
        let car = &previous.cars[0];
        trick_engaged |= match entry {
            TrickEntry::Takeoff => car.body.z >= 22_000.0 && !car.physics.wtouch,
            TrickEntry::BeyondRamp => car.body.z >= 25_000.0,
        };
        let trick = if trick_engaged { Input::HANDBRAKE } else { 0 };
        sim.step([Input::from_bits(Input::UP | trick).unwrap()]);
        let state = sim.snapshot();
        let car = &state.cars[0];
        if takeoff.is_none() && car.body.z >= 25_000.0 {
            assert!(
                !car.physics.wtouch,
                "{hz} Hz takeoff still touching the ramp"
            );
            takeoff = Some((
                car.physics.scy.iter().sum::<f32>() / 4.0,
                car.physics.scz.iter().sum::<f32>() / 4.0,
            ));
        }
        if car.body.z > 30_000.0 && car.physics.wtouch {
            let (launch_vertical, launch_forward) = takeoff.unwrap();
            return Jump {
                launch_vertical,
                launch_forward,
                landing_z: car.body.z,
                landing_time: tick as f32 / hz as f32,
            };
        }
    }
    panic!("{hz} Hz jump did not land");
}

#[test]
fn stage_26_full_speed_trick_jumps_clear_the_ramp_and_land() {
    let definition = RaceDefinition::new(stage_26(), vec![CarDefinition::tornado()], 0).unwrap();
    for hz in [20, 21, 30, 59, 60, 120, 144, 240] {
        for entry in [TrickEntry::Takeoff, TrickEntry::BeyondRamp] {
            let actual = independent_jump(&definition.clone().with_tick_hz(hz).unwrap(), entry);
            assert!(
                actual.landing_z.is_finite() && actual.landing_z > 30_000.0,
                "{entry:?} {hz} Hz must clear the first ramp: {actual:?}"
            );
            // Completion is bounded by the eight-second simulation window.
            // Landing-time differences across rates are playtesting observations.
            assert!((0.0..8.0).contains(&actual.landing_time));
            assert!(actual.launch_vertical < 0.0);
            assert!(actual.launch_forward > 0.0);
        }
    }
}

pub(super) fn flight(definition: &RaceDefinition, launch: &Snapshot) -> (f32, f32, f32) {
    let mut sim = Simulation::from_definition(definition);
    sim.restore(launch);
    let hz = definition.tick_hz();
    let mut pitch_at_one_second = None;
    for tick in 1..=hz * 6 {
        sim.step([Input::from_bits(Input::UP | Input::HANDBRAKE).unwrap()]);
        let state = sim.snapshot();
        let car = &state.cars[0];
        if tick == hz {
            pitch_at_one_second = Some(car.physics.pzy);
        }
        if car.physics.wtouch {
            return (
                tick as f32 / hz as f32,
                car.body.z - launch.cars[0].body.z,
                pitch_at_one_second.expect("jump should last more than a second"),
            );
        }
    }
    panic!("{hz} Hz jump did not land");
}

#[test]
fn stage_26_trick_jump_replays_exactly_through_ggrs() {
    let stage = stage_26();
    for physics in [false, true] {
        for hz in [20, 120] {
            let definition = RaceDefinition::new(stage.clone(), vec![CarDefinition::tornado()], 0)
                .unwrap()
                .with_experimental_scaling(physics)
                .with_tick_hz(hz)
                .unwrap();
            let mut reference = approach(&definition);
            let mut replay = crate::rollback::SyncTest::new(approach(&definition)).unwrap();
            for _ in 0..hz * 6 {
                let trick = if reference.snapshot().cars[0].body.z >= 25_000.0 {
                    Input::HANDBRAKE
                } else {
                    0
                };
                let input = Input::from_bits(Input::UP | trick).unwrap();
                reference.step([input]);
                replay.step([input]).unwrap();
                assert_eq!(reference.snapshot(), replay.snapshot());
            }
            assert!(replay.state.rollbacks > 0);
            assert!(replay.state.replayed_frames > 0);
        }
    }
}

mod bounce;
mod contacts;
mod landing_response;
mod local;
mod qualification;
mod side_support;
mod transition;

mod ramp_entry;
mod ramp_side;

mod matrix_metrics {
    // Shared independent geometry for landing and supported-ramp regressions.
    use crate as nfm_sim;
    include!("../../tests/support/landing.rs");
}

mod motion_alarms {
    use crate as nfm_sim;
    include!("../../tests/support/motion.rs");
}

mod rotation_alarm;

mod missing_contact;

mod touchdown;

mod landing_compression;

#[test]
#[ignore = "survey real ramp landings while trick rotation remains active"]
#[allow(
    clippy::too_many_lines,
    reason = "Keep the input sweep and its observation together"
)]
fn report_spinning_touchdown() {
    let definition = RaceDefinition::new(stage_26(), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(120)
        .unwrap();
    let initial = launch(&definition);
    let mut landings = 0;
    let mut rotating_landings = 0;
    let mut actively_rotating = 0;
    let mut destroyed = 0;
    let mut finished = 0;
    let mut largest_rotation = 0.0_f32;
    for direction in [
        Input::LEFT,
        Input::RIGHT,
        Input::UP,
        Input::DOWN,
        Input::LEFT | Input::UP,
        Input::LEFT | Input::DOWN,
        Input::RIGHT | Input::UP,
        Input::RIGHT | Input::DOWN,
    ] {
        for duration in [30_u32, 60, 120, 240, 480] {
            for hold_on_landing in [false, true] {
                let mut sim = Simulation::from_definition(&definition);
                sim.restore(&initial);
                let mut touched = false;
                let mut contact = None;
                let mut rotation = 0.0_f32;
                let mut previous = None;
                let mut moving_wheels = 0;
                let mut partial = 0;
                let mut flight_rotation = 0.0_f32;
                let mut flight_previous = None;
                let mut last_spin = 0.0_f32;
                for tick in 0..1200 {
                    let trick = tick < duration && (hold_on_landing || !touched);
                    let bits = if trick {
                        Input::HANDBRAKE | direction
                    } else {
                        0
                    };
                    sim.step([Input::from_bits(bits).unwrap()]);
                    let state = sim.snapshot();
                    let car = &state.cars[0];
                    if !touched {
                        let angles = [car.physics.pxy, car.physics.pzy, car.body.xz];
                        if let Some(old) = flight_previous {
                            last_spin = angles
                                .into_iter()
                                .zip(old)
                                .map(|(a, b): (f32, f32)| {
                                    ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
                                })
                                .sum::<f32>();
                            flight_rotation += last_spin;
                        }
                        flight_previous = Some(angles);
                    }
                    if car.physics.wtouch && !touched {
                        landings += 1;
                        rotating_landings += u32::from(flight_rotation >= 180.0);
                        actively_rotating += u32::from(last_spin > 0.5);
                        largest_rotation = largest_rotation.max(flight_rotation);
                        touched = true;
                        contact = Some(tick);
                    }
                    if tick < 960 {
                        continue;
                    }
                    let angles = [car.physics.pxy, car.physics.pzy, car.body.xz];
                    if let Some(old) = previous {
                        rotation += angles
                            .into_iter()
                            .zip(old)
                            .map(|(a, b): (f32, f32)| {
                                ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
                            })
                            .sum::<f32>();
                    }
                    previous = Some(angles);
                    moving_wheels += u32::from(car.physics.scy.iter().any(|v| v.abs() > 3.0));
                    partial += u32::from(!car.physics.mtouch);
                }
                destroyed += u32::from(sim.snapshot().cars[0].physics.is_destroyed());
                finished += u32::from(sim.is_finished());
                if rotation > 60.0 && moving_wheels > 120 {
                    let state = sim.snapshot();
                    let car = &state.cars[0];
                    println!(
                        "SPIN_LANDING dir={direction} duration={duration} hold={hold_on_landing} contact={contact:?} rotation={rotation:.1} moving={moving_wheels} partial={partial} pos={:?} angles={:?} wheels={:?}",
                        [car.body.x, car.body.y, car.body.z],
                        [car.physics.pxy, car.physics.pzy, car.body.xz],
                        car.physics.scy
                    );
                }
            }
        }
    }
    println!(
        "SPIN_SUMMARY landings={landings} rotated_180={rotating_landings} active_at_touch={actively_rotating} max_degrees={largest_rotation:.1} destroyed={destroyed} finished={finished}"
    );
}
