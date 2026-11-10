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
#[allow(
    clippy::too_many_lines,
    reason = "One physical side-ray case compares live qualification and cheap proposals"
)]
fn cheap_proposals_leave_motion_qualification_to_the_caller() {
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
            planning_lead: 0,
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
        let mut memory = Proposal::new(&config, false);
        let qualified = memory.control(&ctx, &config, goal);
        assert!(
            memory.memory.predicted.is_none(),
            "feedback must not recursively run predictive steering"
        );
        for detour in [false, true] {
            let with_motion = Proposal::new(&config, detour).control(&ctx, &config, goal);
            let without_motion = Proposal::new(&config, detour).control(
                &Context {
                    prediction: None,
                    ..ctx
                },
                &config,
                goal,
            );
            assert_eq!(
                with_motion, without_motion,
                "proposals must use observations and geometry without requesting a physics forecast"
            );
        }
        let conservative = Proposal::new(&config, true).control(&ctx, &config, goal);
        let live = refine(
            &ctx,
            &config,
            &mut DrivingMemory::new(&config),
            goal,
            planning::Evaluation::Live,
        )
        .unwrap()
        .1;
        assert_eq!(
            qualified, live,
            "the validated direct proposal keeps the physically clear side approach"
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

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Compare immediate and deferred path changes at both simulation rates"
)]
fn advisory_points_keep_checked_steering_but_real_path_changes_replan() {
    use crate::ai::GoalKind;
    for hz in [21, 120] {
        let def = RaceDefinition::new(
            Track {
                trackers: vec![],
                ..Default::default()
            },
            vec![CarDefinition::tornado()],
            0,
        )
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        let mut sim = Simulation::from_definition(&def);
        sim.step([Input::NEUTRAL]);
        let mut state = sim.snapshot();
        state.cars[0].physics.mtouch = true;
        state.cars[0].physics.wtouch = true;
        sim.restore(&state);
        let forecast = sim.forecast(crate::race::PlayerId(0)).unwrap();
        let mut me = sim.ai_observations()[0].with_motion(&forecast);
        me.human = false;
        let index = TrackIndex::new(def.track());
        let mut progress = state.cars[0].progress.clone();
        progress.elapsed_ticks = 0;
        let ctx = Context {
            planning_lead: 0,
            prediction: Some(forecast.source()),
            me: &me,
            cars: std::slice::from_ref(&me),
            progress: &progress,
            track: def.track(),
            index: &index,
            race: &state.race,
            hz,
        };
        let config = Driving {
            prediction: Some(Lookahead::default()),
            policies: vec![],
            ..Default::default()
        };
        for (kind, segment_changed) in [
            (GoalKind::Race, false),
            (GoalKind::Race, true),
            (GoalKind::Power(0), true),
            (GoalKind::Repair(0), true),
        ] {
            let mut goal = DriveGoal {
                kind,
                approach: Some([0, 0, 0]),
                target: [0, 0, -10000],
                next: None,
                speed_limit: None,
            };
            let mut memory = DrivingMemory::new(&config);
            control(&ctx, &config, &mut memory, goal);
            assert!(
                memory.predicted.is_some(),
                "the initial phase must actually search"
            );
            let later = crate::race::Progress {
                elapsed_ticks: 1,
                ..progress.clone()
            };
            let next = Context {
                progress: &later,
                ..ctx
            };
            if segment_changed {
                goal.approach = Some([100, 0, 0]);
            }
            goal.target = [5000, 0, -10000];
            let actual = fast_control(&next, &config, &mut memory, goal);
            if kind == GoalKind::Race && !segment_changed {
                let continuing = memory
                    .predicted
                    .expect("keep the valid checked turn until its scheduled refresh");
                assert_eq!(
                    continuing.path,
                    Some(PathKey::Approach {
                        origin: [0, 0],
                        corner: [0, -10000]
                    })
                );
                assert!(actual.pressed(Input::UP));
            } else {
                assert!(
                    memory.predicted.is_none(),
                    "fast control must discard an obsolete turn"
                );
                control(&next, &config, &mut memory, goal);
                let predicted = memory
                    .predicted
                    .expect("the next slow plan checks the new path");
                assert_eq!(
                    predicted.path,
                    Some(PathKey::Approach {
                        origin: [100, 0],
                        corner: [5000, -10000]
                    })
                );
            }
        }
    }
}
