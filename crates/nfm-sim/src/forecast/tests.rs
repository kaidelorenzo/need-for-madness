use super::*;
use crate::{
    car::CarDefinition,
    definition::RaceDefinition,
    race::{PlayerId, Simulation},
};

#[test]
fn forecasts_match_actual_vehicle_ticks_including_contacts_and_stunts() {
    for hz in [21, 120, 240] {
        for experimental in [false, true] {
            for airborne in [false, true] {
                let track = Track {
                    laps: 15,
                    trackers: vec![
                        crate::legacy_physics::Tracker {
                            source_object: None,
                            x: 0,
                            y: 250,
                            z: 1000,
                            radx: 6000,
                            rady: 200,
                            radz: 1200,
                            xy: 0,
                            zy: 0,
                            skid: 2,
                            damage: 1,
                            notwall: false,
                        },
                        crate::legacy_physics::Tracker {
                            source_object: None,
                            x: 0,
                            y: -327,
                            z: 3000,
                            radx: 1000,
                            rady: 1000,
                            radz: 1000,
                            xy: 0,
                            zy: -30,
                            skid: 0,
                            damage: 1,
                            notwall: false,
                        },
                        crate::legacy_physics::Tracker {
                            source_object: None,
                            x: 0,
                            y: 0,
                            z: 6000,
                            radx: 4000,
                            rady: 1000,
                            radz: 100,
                            xy: 0,
                            zy: 90,
                            skid: 0,
                            damage: 3,
                            notwall: false,
                        },
                    ],
                    ..Track::default()
                };
                let definition = RaceDefinition::new(track, vec![CarDefinition::tornado()], 7)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap()
                    .with_experimental_scaling(experimental);
                let mut sim = Simulation::from_definition(&definition);
                let mut initial = sim.snapshot();
                initial.cars[0].physics.speed = 180.0;
                initial.cars[0].physics.scz.fill(180.0);
                if airborne {
                    initial.cars[0].body.y = -1200.0;
                    initial.cars[0].physics.mtouch = false;
                    initial.cars[0].physics.wtouch = false;
                }
                sim.restore(&initial);
                let mut source = Simulation::from_definition(&definition);
                source.restore(&initial);
                let mut prediction = source.forecast(PlayerId(0)).unwrap();
                for tick in 0..hz * 2 {
                    let control = Input::from_bits(if airborne {
                        Input::HANDBRAKE | if tick < hz / 3 { Input::DOWN } else { 0 }
                    } else {
                        Input::UP | if tick < hz / 3 { Input::LEFT } else { 0 }
                    })
                    .unwrap();
                    prediction.step(control);
                    sim.step([control]);
                    let actual = sim.snapshot();
                    assert_eq!(prediction.body, actual.cars[0].body, "{hz} Hz tick={tick}");
                    assert_eq!(prediction.dynamics, actual.cars[0].physics);
                    assert_eq!(prediction.integration, actual.cars[0].integration);
                    assert_eq!(prediction.random, actual.random);
                }
            }
        }
    }
}
#[test]
fn branching_never_changes_the_live_vehicle_or_random_stream() {
    let sim = Simulation::default();
    let before = sim.snapshot();
    let mut left = sim.forecast(PlayerId(0)).unwrap();
    let mut right = left.clone();
    for _ in 0..120 {
        left.step(Input::from_bits(Input::UP | Input::LEFT).unwrap());
        right.step(Input::from_bits(Input::UP | Input::RIGHT).unwrap());
    }
    assert_ne!(left.body.xz, right.body.xz);
    assert_eq!(sim.snapshot(), before);
    assert!(sim.forecast(PlayerId(255)).is_none());
}

#[test]
fn balanced_lift_buys_actual_airtime_without_changing_the_live_car() {
    for hz in [21, 120] {
        let definition = RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut launch = sim.snapshot();
        launch.cars[0].body.y = -800.0;
        launch.cars[0].physics.mtouch = false;
        launch.cars[0].physics.wtouch = false;
        launch.cars[0].physics.power = 20.0;
        sim.restore(&launch);
        let mut contacts = Vec::new();
        for lift in [false, true] {
            let mut forecast = sim.forecast(PlayerId(0)).unwrap();
            for tick in 0..hz * 3 {
                let buttons = Input::HANDBRAKE
                    | if lift && tick < hz.div_ceil(4) {
                        Input::UP | Input::DOWN
                    } else {
                        0
                    };
                forecast.step(Input::from_bits(buttons).unwrap());
                if forecast.dynamics().wtouch {
                    contacts.push(tick);
                    break;
                }
            }
        }
        assert_eq!(contacts.len(), 2);
        assert!(
            contacts[1] > contacts[0],
            "{hz} Hz neutral/lift contact ticks: {contacts:?}"
        );
        assert_eq!(sim.snapshot(), launch);
    }
}

#[test]
fn race_forecasts_share_live_checkpoint_lap_and_award_order() {
    for hz in [21, 120] {
        let mut track = Track {
            laps: 20,
            ..Default::default()
        };
        track.checkpoints.truncate(1);
        track.checkpoints[0].z = 1500;
        track.checkpoints[0].x = 0;
        let definition = RaceDefinition::new(track, vec![CarDefinition::tornado()], 7)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut initial = sim.snapshot();
        initial.cars[0].body.x = 0.0;
        initial.cars[0].body.z = 0.0;
        initial.cars[0].body.y = -300.0;
        initial.cars[0].physics.speed = 150.0;
        initial.cars[0].physics.scz.fill(150.0);
        sim.restore(&initial);
        let mut source = Simulation::from_definition(&definition);
        source.restore(&initial);
        let mut forecast = source.forecast(PlayerId(0)).unwrap();
        let mut progress = initial.cars[0].progress.clone();
        for _ in 0..hz * 3 {
            let control = Input::from_bits(Input::UP).unwrap();
            forecast.step_race(control, &mut progress, sim.frame());
            sim.step([control]);
            let actual = sim.snapshot();
            assert_eq!(
                progress,
                actual.cars[0].progress,
                "{hz} Hz frame {}",
                sim.frame()
            );
            assert_eq!(forecast.dynamics, actual.cars[0].physics);
            assert_eq!(forecast.integration, actual.cars[0].integration);
        }
        assert!(
            progress.completed_laps > 0,
            "fixture must actually collect the gate"
        );
    }
}
