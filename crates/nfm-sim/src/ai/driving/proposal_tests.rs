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
                    source_object: None,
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
fn fast_steering_reacts_to_current_guidance_without_waiting_for_another_route_plan() {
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
        // A moving car makes the mirrored targets require opposite corrections.
        me.speed = 250.0;
        let yaw = me.pose.yaw.to_radians();
        me.velocity = [-250.0 * libm::sinf(yaw), 0.0, -250.0 * libm::cosf(yaw)];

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
        let yaw = me.pose.yaw.to_radians();
        let forward = [-libm::sinf(yaw), -libm::cosf(yaw)];
        let right = [libm::cosf(yaw), -libm::sinf(yaw)];
        let target = |side: f32| {
            [
                (me.position[0] + forward[0] * 10000.0 + right[0] * 5000.0 * side) as i32,
                0,
                (me.position[2] + forward[1] * 10000.0 + right[1] * 5000.0 * side) as i32,
            ]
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
                target: target(-1.0),
                next: None,
                speed_limit: None,
            };
            let mut memory = DrivingMemory::new(&config);
            let mut initial = Input::NEUTRAL;
            let predictions = crate::ai::steering_trace::capture(|| {
                initial = control(&ctx, &config, &mut memory, goal);
            });
            assert!(!predictions.is_empty(), "exercise current-state prediction");
            let previous = memory.clone();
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
            goal.target = target(1.0);
            let actual = fast_control(&next, &config, &mut memory, goal);
            let fresh = fast_control(&next, &config, &mut DrivingMemory::new(&config), goal);
            assert_eq!(
                actual, fresh,
                "old steering must not override current feedback"
            );
            assert_ne!(actual, initial, "exercise a real steering correction");
            check_program_application(&next, &config, previous, &memory, goal, actual);
        }
    }
}

/// A forecast may propose steering, but cannot rewind it from another pose.
fn check_program_application(
    ctx: &Context<'_>,
    config: &Driving,
    mut previous: DrivingMemory,
    proposed: &DrivingMemory,
    goal: DriveGoal,
    expected: Input,
) {
    let before = previous.predicted;
    assert!(before.is_some() && proposed.predicted.is_some());
    previous.install_plan(ctx, proposed, false);
    assert_eq!(
        previous.predicted, before,
        "mismatched motion must preserve the live program"
    );
    previous.install_plan(ctx, proposed, true);
    assert_eq!(
        fast_control(ctx, config, &mut previous, goal),
        expected,
        "a matching proposal starts with its first unconsumed command"
    );
}
