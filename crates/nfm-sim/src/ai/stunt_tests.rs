//! Closed-loop power management and rollback regression at ordinary jump heights.
use crate::{
    definition::RaceDefinition,
    input::Input,
    race::{Simulation, Track},
    rollback::SyncTest,
};

#[test]
fn advanced_racer_manages_full_power_on_jumps_and_replays_exactly() {
    for hz in [20, 60, 120, 240] {
        let definition = RaceDefinition::new(
            Track {
                trackers: vec![],
                ..Track::default()
            },
            vec![crate::car::CarDefinition::tornado(); 2],
            0,
        )
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[crate::ai::config::Profile::advanced_racer()])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        for (reserve, upward_speed, should_trick) in
            [(10, 130.0, true), (200, 130.0, false), (10, 20.0, false)]
        {
            let mut simulation = Simulation::from_definition(&definition);
            let mut launch = simulation.snapshot();
            let car = &mut launch.cars[1];
            // Take off a few metres above flat ground. Full power must not have
            // to decay in midair before a bot notices its expiring reserve.
            car.body.y = -100.0;
            car.physics.speed = definition.cars()[1].spec().swits[2] as f32;
            car.physics.scz.fill(car.physics.speed);
            car.physics.scy.fill(-upward_speed);
            car.physics.power = 98.0;
            car.physics.xtpower = reserve;
            car.physics.mtouch = false;
            car.physics.wtouch = false;
            simulation.restore(&launch);
            let mut replay_simulation = Simulation::from_definition(&definition);
            replay_simulation.restore(&launch);
            let mut replay = SyncTest::new(replay_simulation).unwrap();
            let mut rotated = false;
            let mut landed = false;
            let mut renewed = false;
            let mut maximum_rotation = 0.0_f32;
            for _ in 0..hz * 5 {
                simulation.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                let state = simulation.snapshot();
                assert_eq!(state, replay.snapshot());
                assert_eq!(state.digest(), replay.snapshot().digest());
                let car = &state.cars[1];
                maximum_rotation = maximum_rotation
                    .max(car.physics.travxy.abs())
                    .max(car.physics.travzy.abs());
                rotated |= maximum_rotation > 135.0;
                landed |= car.physics.mtouch && !car.physics.capsized;
                renewed |= rotated && landed && car.physics.xtpower > reserve;
            }
            assert_eq!(
                rotated, should_trick,
                "{hz} Hz, reserve={reserve}, upward={upward_speed}, rotation={maximum_rotation}"
            );
            assert!(landed, "{hz} Hz: bot must land upright");
            if should_trick {
                assert!(
                    renewed,
                    "{hz} Hz: trick must replenish full-power protection"
                );
            }
            assert!(replay.state.rollbacks > 0);
        }
    }
}
