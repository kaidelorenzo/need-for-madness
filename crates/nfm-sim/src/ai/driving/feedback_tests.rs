use super::*;
use crate::{
    ai::{
        config::{DrivingPolicy, Lookahead, Obstacles},
        perception::TrackIndex,
    },
    car::CarDefinition,
    definition::RaceDefinition,
    forecast::MotionSource,
    legacy_physics::Tracker,
    race::{Simulation, Track},
};

#[test]
fn hypothetical_feedback_keeps_motion_qualification_without_recursive_search() {
    for hz in [21, 120] {
        let definition = definition(hz);
        let mut sim = Simulation::from_definition(&definition);
        sim.step([Input::NEUTRAL; 2]);
        let template = sim.ai_observations()[0].clone();
        let mut start = sim.snapshot();
        start.cars[1].body.x = 100_000.0;
        let car = &mut start.cars[0];
        car.body.x = 0.0;
        car.body.z = 0.0;
        car.body.y = 250.0 - car.body.geometry.grat as f32;
        car.physics.speed = 100.0;
        car.physics.scx.fill(80.0);
        car.physics.scz.fill(100.0);
        car.physics.scy.fill(0.0);
        car.physics.wtouch = true;
        car.physics.mtouch = true;
        car.physics.trcnt = 10;
        sim.restore(&start);
        let car = &start.cars[0];
        let source = MotionSource {
            body: &car.body,
            dynamics: &car.physics,
            integration: &car.integration,
            random: &start.random,
            timing: sim.motion_timing(),
        };
        let mut forecast = source.capture(definition.track(), definition.cars()[0].spec());
        let me = template.with_motion(&forecast);
        let index = TrackIndex::new(definition.track());
        let ctx = Context {
            prediction: Some(source),
            me: &me,
            cars: std::slice::from_ref(&me),
            progress: &car.progress,
            track: definition.track(),
            hz,
            index: &index,
            race: &start.race,
        };
        let config = Driving {
            prediction: Some(Lookahead::default()),
            policies: vec![DrivingPolicy::Obstacles(Obstacles::default())],
            ..Default::default()
        };
        let goal = DriveGoal {
            target: [0, 0, -10000],
            approach: None,
            next: None,
            speed_limit: None,
            kind: super::super::GoalKind::Race,
        };
        let mut memory = Feedback::new(&config);
        let qualified = memory.control(&ctx, &config, goal);
        assert!(
            memory.memory.predicted.is_none(),
            "feedback must not recursively run predictive steering"
        );
        let conservative = Feedback::new(&config).control(
            &Context {
                prediction: None,
                ..ctx
            },
            &config,
            goal,
        );
        assert!(
            qualified.pressed(Input::UP),
            "{hz} Hz: actual motion clears the inflated side ray"
        );
        assert!(
            conservative.pressed(Input::DOWN),
            "fixture must expose the lost motion qualification"
        );
        for tick in 0..hz {
            forecast.step(qualified);
            sim.step([qualified, Input::NEUTRAL]);
            let actual = sim.snapshot();
            assert!(!forecast.wall_contact());
            assert_eq!(forecast.dynamics().hitmag, car.physics.hitmag);
            // Other vehicles advance the shared RNG, including visual
            // rocking. Compare the actual clearance trajectory here.
            assert_eq!(
                [forecast.body().x, forecast.body().y, forecast.body().z],
                [
                    actual.cars[0].body.x,
                    actual.cars[0].body.y,
                    actual.cars[0].body.z
                ],
                "{hz} Hz tick={tick}"
            );
            assert!(!actual.cars[0].touching_wall());
            assert_eq!(actual.cars[0].physics.hitmag, car.physics.hitmag);
        }
    }
}

fn definition(hz: u32) -> RaceDefinition {
    RaceDefinition::new(
        Track {
            trackers: [-90, 90]
                .map(|xy| Tracker {
                    x: 500,
                    y: 0,
                    z: 0,
                    radx: 50,
                    rady: 1000,
                    radz: 20000,
                    xy,
                    zy: 0,
                    skid: 0,
                    damage: 3,
                    notwall: false,
                })
                .to_vec(),
            ..Default::default()
        },
        vec![CarDefinition::tornado(); 2],
        0,
    )
    .unwrap()
    .with_tick_hz(hz)
    .unwrap()
}
