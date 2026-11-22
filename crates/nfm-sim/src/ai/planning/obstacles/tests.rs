//! Small custom collision tracks isolate feasibility from full-race decisions.
use super::*;
use crate::{
    ai::{DriveGoal, GoalKind, config::Driving, perception::TrackIndex},
    car::CarDefinition,
    definition::RaceDefinition,
    forecast::MotionSource,
    input::Input,
    legacy_physics::Tracker,
    race::{Simulation, Track},
};

fn track(ramp: bool, tall_wall: bool) -> Track {
    let mut trackers = vec![Tracker {
        source_object: None,
        x: 0,
        y: if tall_wall { -1000 } else { 100 },
        z: 1100,
        radx: 1000,
        rady: if tall_wall { 1500 } else { 150 },
        radz: 40,
        xy: 0,
        zy: 90,
        skid: 0,
        damage: 3,
        notwall: false,
    }];
    if ramp {
        trackers.insert(
            0,
            Tracker {
                source_object: None,
                x: 0,
                y: -327,
                z: 1000,
                radx: 1000,
                rady: 1500,
                radz: 1000,
                xy: 0,
                zy: -30,
                skid: 0,
                damage: 1,
                notwall: false,
            },
        );
    }
    Track {
        trackers,
        ..Track::default()
    }
}

fn approaching(
    hz: u32,
    ramp: bool,
    tall: bool,
) -> (RaceDefinition, Simulation, crate::ai::Observation) {
    let definition = RaceDefinition::new(track(ramp, tall), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    sim.step([Input::NEUTRAL]);
    let template = sim.ai_observations()[0].clone();
    let mut start = sim.snapshot();
    start.cars[0].body.x = 0.0;
    start.cars[0].body.z = -400.0;
    start.cars[0].physics.speed = 150.0;
    start.cars[0].physics.scz.fill(150.0);
    sim.restore(&start);
    (definition, sim, template)
}

#[test]
fn an_angled_front_corner_can_be_blocked_while_the_centerline_is_clear() {
    let (definition, sim, mut me) = approaching(120, false, true);
    let snapshot = sim.snapshot();
    let car = &snapshot.cars[0];
    let source = MotionSource {
        body: &car.body,
        dynamics: &car.physics,
        integration: &car.integration,
        random: &snapshot.random,
        timing: sim.motion_timing(),
    };
    me = me.with_motion(&source.capture(definition.track(), definition.cars()[0].spec()));
    me.pose.yaw = 30.0;
    let mut track = definition.track().clone();
    let yaw = me.pose.yaw.to_radians();
    let x = car
        .body
        .geometry
        .keyx
        .into_iter()
        .zip(car.body.geometry.keyz)
        .map(|(x, z)| x as f32 * libm::cosf(yaw) - z as f32 * libm::sinf(yaw))
        .min_by(f32::total_cmp)
        .unwrap();
    track.trackers[0].x = (me.position[0] + x) as i32;
    track.trackers[0].radx = 10;
    let index = TrackIndex::new(&track);
    let ctx = Context {
        planning_lead: 0,
        prediction: Some(source),
        me: &me,
        cars: &[],
        track: &track,
        progress: &car.progress,
        index: &index,
        hz: 120,
        race: &snapshot.race,
    };
    let end = [me.position[0], me.position[1], -5000.0];
    assert!(
        ctx.geometry()
            .wall_clearance(me.position, end, me.radius)
            .is_none(),
        "the former center/width query misses this front-corner obstruction"
    );
    assert_eq!(footprint_hit(&ctx, end, 0.0).unwrap().tracker, 0);
}

#[test]
fn a_pinched_start_can_use_physical_clearance_when_preferred_space_has_no_exit() {
    for hz in [21, 120] {
        let trackers = [-300, 300]
            .into_iter()
            .flat_map(|x| {
                [(90, 0), (-90, 0), (0, 90), (0, -90)].map(move |(xy, zy)| Tracker {
                    source_object: None,
                    x,
                    y: 0,
                    z: 0,
                    radx: 100,
                    rady: 1000,
                    radz: 100,
                    xy,
                    zy,
                    skid: 0,
                    damage: 3,
                    notwall: false,
                })
            })
            .collect();
        let definition = RaceDefinition::new(
            Track {
                trackers,
                ..Track::default()
            },
            vec![CarDefinition::tornado()],
            0,
        )
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        sim.step([Input::NEUTRAL]);
        let template = sim.ai_observations()[0].clone();
        let mut state = sim.snapshot();
        let car = &mut state.cars[0];
        car.body.x = 0.0;
        car.body.z = 0.0;
        car.body.y = 250.0 - car.body.geometry.grat as f32;
        car.body.xz = 0.0;
        car.physics.speed = 100.0;
        car.physics.scz.fill(100.0);
        car.physics.wtouch = true;
        car.physics.mtouch = true;
        let source = MotionSource {
            body: &car.body,
            dynamics: &car.physics,
            integration: &car.integration,
            random: &state.random,
            timing: sim.motion_timing(),
        };
        let mut motion = source.capture(definition.track(), definition.cars()[0].spec());
        let me = template.with_motion(&motion);
        let index = TrackIndex::new(definition.track());
        let ctx = Context {
            planning_lead: 0,
            prediction: Some(source),
            me: &me,
            cars: std::slice::from_ref(&me),
            track: definition.track(),
            progress: &car.progress,
            index: &index,
            hz,
            race: &state.race,
        };
        let driving = Driving::default();
        let end = [0.0, me.position[1], -5000.0];
        let preferred = Obstacles::default().clearance;
        assert!(
            ctx.geometry()
                .ground_route(
                    me.position,
                    end,
                    me.radius + f32::from(preferred) + waypoint_capture(&ctx) as f32
                )
                .is_err()
        );
        let mut plan = straight_approach(&ctx, &driving);
        plan.target = [0, -5000];
        plan.arrival = plan.target;
        let mut waypoint = None;
        assert_eq!(
            plan_detour(&ctx, end, preferred, &mut waypoint, &mut plan),
            Some(me.radius)
        );
        assert_eq!(waypoint.unwrap().clearance, 0);
        for _ in 0..hz {
            motion.step(Input::from_bits(Input::UP).unwrap());
            assert!(!motion.wall_contact());
            assert_eq!(motion.dynamics().hitmag, car.physics.hitmag);
        }
        assert!(motion.position()[2] < -1000.0);
    }
}

#[test]
#[allow(clippy::too_many_lines)] // Keep both rates and all three physical counterexamples together.
fn a_rising_drive_can_clear_a_low_wall_but_not_a_real_barrier() {
    for hz in [21, 120] {
        for (ramp, tall, clear) in [
            (true, false, true),
            (true, true, false),
            (false, false, false),
        ] {
            let (definition, mut sim, template) = approaching(hz, ramp, tall);
            let state = sim.snapshot();
            let car = &state.cars[0];
            let source = MotionSource {
                body: &car.body,
                dynamics: &car.physics,
                integration: &car.integration,
                random: &state.random,
                timing: sim.motion_timing(),
            };
            let me = template
                .with_motion(&source.capture(definition.track(), definition.cars()[0].spec()));
            let index = TrackIndex::new(definition.track());
            let ctx = Context {
                planning_lead: 0,
                prediction: Some(source),
                me: &me,
                cars: std::slice::from_ref(&me),
                track: definition.track(),
                index: &index,
                progress: &car.progress,
                race: &state.race,
                hz,
            };
            let driving = Driving::default();
            let mut plan = straight_approach(&ctx, &driving);
            let obstacle = Obstacles::default();
            let hit = ctx
                .geometry()
                .wall_clearance(me.position, [0.0, me.position[1], -6000.0], me.radius)
                .expect("the flat probe sees a barrier in every scenario");
            assert_eq!(
                super::super::clearance_endpoint(&ctx, &driving, obstacle.horizon_ms, &plan)
                    .is_some(),
                clear,
                "ramp={ramp} tall={tall} hz={hz}"
            );
            assert_eq!(
                clears_obstructions(
                    &ctx,
                    &driving,
                    &obstacle,
                    &mut plan,
                    [Some(hit), None],
                    me.radius + f32::from(obstacle.clearance),
                ),
                clear
            );
            let predictive = Driving {
                prediction: Some(crate::ai::config::Lookahead::default()),
                ..driving.clone()
            };
            assert_eq!(
                requalify(
                    &ctx,
                    &predictive,
                    &obstacle,
                    &plan,
                    Input::from_bits(Input::UP).unwrap(),
                )
                .is_some(),
                clear,
                "rechecking the actual first input must still reject the barrier: ramp={ramp} tall={tall} hz={hz}"
            );
            let mut blocked = false;
            let mut waypoint = None;
            apply(
                &ctx,
                &driving,
                &obstacle,
                &mut blocked,
                &mut waypoint,
                super::super::Evaluation::Live,
                &mut plan,
            );
            if clear {
                assert_eq!(plan.target, [0, -6000]);
                assert!(waypoint.is_none());
                for _ in 0..hz {
                    let forecast = sim.forecast(crate::race::PlayerId(0)).unwrap();
                    let current = me.with_motion(&forecast);
                    sim.step([super::super::super::motion::drive(
                        &current,
                        plan.target,
                        plan.speed,
                        driving.steering_deadzone,
                        plan.handbrake,
                    )]);
                    assert!(!sim.snapshot().cars[0].touching_wall());
                    assert_eq!(sim.snapshot().cars[0].physics.hitmag, car.physics.hitmag);
                }
                assert!(sim.snapshot().cars[0].body.z > 1100.0);
            } else {
                assert!(plan.target != [0, -6000] || plan.speed < 150.0);
            }
        }
    }
}

#[test]
fn a_safe_forecast_endpoint_must_still_clear_the_reported_obstacle() {
    let track = track(false, true);
    let index = TrackIndex::new(&track);
    let end = [0.0, 44.0, -6000.0];
    let hit = index
        .view(&track)
        .wall_clearance([0.0, 44.0, 0.0], end, 65.0)
        .unwrap();
    assert!(
        hit.blocks_from(index.view(&track), [0.0, 44.0, -500.0], end, 65.0),
        "a safe prefix before the wall is insufficient"
    );
    assert!(
        !hit.blocks_from(index.view(&track), [0.0, 44.0, -2000.0], end, 65.0),
        "after passing the wall the car can rejoin its intended line"
    );
}

#[test]
fn fast_obstacle_feedback_brakes_without_replacing_the_planned_corridor() {
    for hz in [21, 120] {
        let (definition, sim, template) = approaching(hz, false, true);
        let state = sim.snapshot();
        let car = &state.cars[0];
        let source = MotionSource {
            body: &car.body,
            dynamics: &car.physics,
            integration: &car.integration,
            random: &state.random,
            timing: sim.motion_timing(),
        };
        let me =
            template.with_motion(&source.capture(definition.track(), definition.cars()[0].spec()));
        let index = TrackIndex::new(definition.track());
        let ctx = Context {
            planning_lead: 0,
            prediction: Some(source),
            me: &me,
            cars: std::slice::from_ref(&me),
            track: definition.track(),
            index: &index,
            progress: &car.progress,
            race: &state.race,
            hz,
        };
        let driving = Driving::default();
        let mut plan = straight_approach(&ctx, &driving);
        let intended = (plan.origin, plan.target, plan.arrival, plan.next);
        let mut waypoint = None;
        let mut blocked = false;
        apply(
            &ctx,
            &driving,
            &Obstacles::default(),
            &mut blocked,
            &mut waypoint,
            super::super::Evaluation::Follow,
            &mut plan,
        );
        assert_eq!(
            (plan.origin, plan.target, plan.arrival, plan.next),
            intended,
            "an unqualified side ray must not steer out of the planned corridor"
        );
        assert!(
            waypoint.is_none(),
            "new detours belong to the planning loop"
        );
        assert!(
            plan.speed < me.speed,
            "live safety still brakes for the barrier"
        );
    }
}

fn straight_approach(ctx: &Context<'_>, driving: &Driving) -> Plan {
    Plan::new(
        ctx,
        driving,
        DriveGoal {
            approach: None,
            target: [0, 0, -6000],
            next: None,
            speed_limit: None,
            kind: GoalKind::Race,
        },
    )
}
