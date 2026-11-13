use super::*;
use crate::{
    ai::{DriveGoal, GoalKind, Observation, perception::TrackIndex},
    car::CarDefinition,
    definition::RaceDefinition,
    forecast::MotionSource,
    legacy_physics::Step,
    race::{Simulation, Snapshot, Track},
};

struct Fixture {
    definition: RaceDefinition,
    start: Snapshot,
    template: Observation,
    index: TrackIndex,
    hz: u32,
}
impl Fixture {
    fn new(hz: u32) -> Self {
        let definition = RaceDefinition::new(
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
        let mut sim = Simulation::from_definition(&definition);
        sim.step([Input::NEUTRAL]);
        let template = sim.ai_observations()[0].clone();
        let mut start = sim.snapshot();
        let car = &mut start.cars[0];
        car.body.x = 0.0;
        car.body.z = 0.0;
        car.body.y = 250.0 - car.body.geometry.grat as f32;
        car.physics.speed = 100.0;
        car.physics.scz.fill(100.0);
        car.physics.wtouch = true;
        car.physics.mtouch = true;
        let index = TrackIndex::new(definition.track());
        Self {
            definition,
            start,
            template,
            index,
            hz,
        }
    }
    fn forecast(&self) -> MotionForecast<'_> {
        let car = &self.start.cars[0];
        let source = MotionSource {
            body: &car.body,
            dynamics: &car.physics,
            integration: &car.integration,
            random: &self.start.random,
            timing: Step::at(self.hz)
                .with_experimental_scaling(true)
                .with_scheduled_roughness(true)
                .with_java_bug_fixes(true),
        };
        source.capture(self.definition.track(), self.definition.cars()[0].spec())
    }
    fn context<'a>(
        &'a self,
        forecast: &'a MotionForecast<'_>,
        car: &'a Observation,
    ) -> Context<'a> {
        Context {
            planning_lead: 0,
            prediction: Some(forecast.source()),
            me: car,
            cars: std::slice::from_ref(car),
            track: self.definition.track(),
            progress: &self.start.cars[0].progress,
            index: &self.index,
            hz: self.hz,
            race: &self.start.race,
        }
    }
}
fn plan(ctx: &Context<'_>, config: &Driving) -> Plan {
    Plan::new(
        ctx,
        config,
        DriveGoal {
            approach: None,
            target: [0, 0, -10000],
            next: None,
            speed_limit: None,
            kind: GoalKind::Race,
        },
    )
}
#[test]
fn forecast_continues_past_a_path_corner_instead_of_inventing_a_u_turn() {
    for hz in [21, 120] {
        let mut fixture = Fixture::new(hz);
        let mut track = fixture.definition.track().clone();
        track.trackers = [-600, 600]
            .into_iter()
            .flat_map(|x| {
                [-90, 90].map(move |xy| crate::legacy_physics::Tracker {
                    source_object: None,
                    x,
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
            })
            .collect();
        fixture.index = TrackIndex::new(&track);
        fixture.definition = RaceDefinition::new(track, fixture.definition.cars().to_vec(), 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut motion = fixture.forecast();
        let config = Driving::default();
        let mut crossed = false;
        for _ in 0..hz / 2 {
            let car = fixture.template.with_motion(&motion);
            let ctx = fixture.context(&motion, &car);
            let mut p = plan(&ctx, &config);
            p.origin = [0.0, 0.0];
            p.target = [0, -500];
            p.arrival = p.target;
            p.next = Some([0, -10000]);
            let end = endpoint(&ctx, &config, 1000, &p).unwrap();
            assert!(
                end[2] < -1500.0,
                "{hz} Hz: continue down the corridor {end:?}"
            );
            // Removing the outgoing leg changes later steering, even when
            // the first command still matches.
            if !crossed {
                let mut point = plan(&ctx, &config);
                point.target = p.target;
                point.arrival = p.arrival;
                assert_eq!(control(&car, &config, &point), control(&car, &config, &p));
                assert!(
                    endpoint(&ctx, &config, 1000, &point).is_none(),
                    "literal target must reproduce the spurious return collision"
                );
            }
            motion.step(control(&car, &config, &p));
            crossed |= motion.position()[2] < -500.0;
            assert!(!motion.wall_contact());
            assert_eq!(
                motion.dynamics().hitmag,
                fixture.start.cars[0].physics.hitmag
            );
        }
        assert!(crossed, "fixture must actually traverse the corner");
    }
}

fn finite_side_wall() -> Fixture {
    let mut fixture = Fixture::new(21);
    let mut track = fixture.definition.track().clone();
    track.trackers = vec![crate::legacy_physics::Tracker {
        source_object: None,
        x: 0,
        y: 0,
        z: -200,
        radx: 600,
        rady: 500,
        radz: 100,
        xy: 0,
        zy: -90,
        skid: 0,
        damage: 3,
        notwall: false,
    }];
    fixture.index = TrackIndex::new(&track);
    fixture.definition = RaceDefinition::new(track, fixture.definition.cars().to_vec(), 0)
        .unwrap()
        .with_tick_hz(21)
        .unwrap();
    fixture.template.radius = 50.0;
    let car = &mut fixture.start.cars[0];
    car.body.geometry.keyx = [-50, 50, -50, 50];
    car.body.geometry.keyz = [-150, -150, 150, 150];
    car.body.xz = -90.0;
    car.body.x = -800.0;
    car.body.z = -75.0;
    car.physics.pxy = 0.0;
    car.physics.pzy = 0.0;
    fixture
}

#[test]
fn a_chassis_comfort_sweep_must_not_invent_a_finite_face_contact() {
    let mut fixture = finite_side_wall();
    let before = fixture.forecast();
    let origin = before.position();
    let points = before.contact_points();
    drop(before);
    fixture.start.cars[0].body.x += 300.0;
    fixture.start.cars[0].body.z -= 5.0;
    let after = fixture.forecast();
    let car = fixture.template.with_motion(&after);
    let ctx = fixture.context(&after, &car);
    assert!(
        ctx.geometry()
            .wall_clearance(origin, after.position(), car.radius)
            .is_some(),
        "the enclosing radius clips the wall's end cap"
    );
    assert_eq!(
        safe_step(&ctx, &after, points, 0),
        Ok(after.contact_points()),
        "each anchor is either behind the one-sided face already or stays in front"
    );
}

#[test]
fn anchor_sweeps_still_reject_a_thin_wall_crossing_between_ticks() {
    let mut fixture = finite_side_wall();
    fixture.start.cars[0].body.x = 0.0;
    let before = fixture.forecast();
    let points = before.contact_points();
    drop(before);
    fixture.start.cars[0].body.z = -500.0;
    let after = fixture.forecast();
    let car = fixture.template.with_motion(&after);
    let ctx = fixture.context(&after, &car);
    assert!(
        !after.wall_contact(),
        "no solver step was run in this geometric fixture"
    );
    assert_eq!(
        safe_step(&ctx, &after, points, 0),
        Err("swept_wall"),
        "the final anchors are beyond the tracker, but their paths cross its finite face"
    );
}

#[test]
fn qualified_commands_correct_cross_track_motion_before_a_distant_destination() {
    let mut fixture = Fixture::new(120);
    fixture.start.cars[0].body.x = 500.0;
    fixture.start.cars[0].body.z = 2000.0;
    let motion = fixture.forecast();
    let car = fixture.template.with_motion(&motion);
    let ctx = fixture.context(&motion, &car);
    let driving = Driving::default();
    let p = Plan::new(
        &ctx,
        &driving,
        DriveGoal {
            approach: Some([0, 0, 0]),
            target: [0, 0, -100_000],
            next: None,
            speed_limit: None,
            kind: GoalKind::Power(0),
        },
    );
    let point_only =
        crate::ai::motion::drive(&car, p.target, p.speed, driving.steering_deadzone, false);
    assert_eq!(
        point_only.bits() & (Input::LEFT | Input::RIGHT),
        0,
        "the distant point hides a meaningful 5 m lateral displacement"
    );
    assert_ne!(
        control(&car, &driving, &p).bits() & (Input::LEFT | Input::RIGHT),
        0,
        "the checked control must rejoin its anchored path"
    );
}

#[test]
fn qualified_pursuit_reaches_the_launch_crest_before_turning_to_the_repair() {
    let fixture = Fixture::new(120);
    let motion = fixture.forecast();
    let car = fixture.template.with_motion(&motion);
    let ctx = fixture.context(&motion, &car);
    let driving = Driving::default();
    let p = Plan::new(
        &ctx,
        &driving,
        DriveGoal {
            approach: Some([0, 0, 0]),
            target: [0, 0, -100],
            next: Some([10000, 0, -100]),
            speed_limit: None,
            kind: GoalKind::Repair(0),
        },
    );
    assert_eq!(
        control(&car, &driving, &p).bits() & (Input::LEFT | Input::RIGHT),
        0,
        "reaching the crest takes priority over the right turn that follows it"
    );
    let mut past = car.clone();
    past.position[2] = -200.0;
    past.pose.position = past.position;
    assert_ne!(
        control(&past, &driving, &p).bits() & (Input::LEFT | Input::RIGHT),
        0,
        "after crossing the crest, pursue the outgoing segment"
    );
}

#[test]
fn clearance_proofs_respect_race_checkpoints_without_blocking_repair_detours() {
    for model in [
        crate::ai::config::GroundModel::Planar,
        crate::ai::config::GroundModel::Physics,
    ] {
        let mut fixture = Fixture::new(120);
        let track = Track {
            checkpoints: vec![crate::race::Checkpoint {
                x: 0,
                y: 250,
                z: 500,
                axis: crate::race::Axis::Z,
            }],
            trackers: vec![],
            route: vec![
                crate::stage::RoutePoint {
                    position: [0, 250, 0],
                    kind: 0,
                },
                crate::stage::RoutePoint {
                    position: [0, 250, 500],
                    kind: 1,
                },
            ],
            ..Track::default()
        };
        fixture.index = TrackIndex::new(&track);
        fixture.definition = RaceDefinition::new(track, fixture.definition.cars().to_vec(), 0)
            .unwrap()
            .with_tick_hz(120)
            .unwrap();
        let driving = Driving {
            prediction: Some(crate::ai::config::Lookahead {
                model,
                ..Default::default()
            }),
            ..Default::default()
        };
        for lateral in [0, 1000] {
            fixture.start.cars[0].body.x = lateral as f32;
            let motion = fixture.forecast();
            let car = fixture.template.with_motion(&motion);
            let ctx = fixture.context(&motion, &car);
            for kind in [GoalKind::Race, GoalKind::Repair(0)] {
                let p = Plan::new(
                    &ctx,
                    &driving,
                    DriveGoal {
                        approach: Some([lateral, 0, 0]),
                        target: [lateral, 0, -10000],
                        next: None,
                        speed_limit: None,
                        kind,
                    },
                );
                assert_eq!(
                    endpoint(&ctx, &driving, 1000, &p).is_some(),
                    kind != GoalKind::Race || lateral == 0,
                    "{model:?} {kind:?} lateral={lateral}: require collection only for racing intent"
                );
            }
        }
    }
}

#[test]
fn planar_and_full_forecasts_can_pass_the_back_side_of_a_finite_wall_end() {
    for model in [
        crate::ai::config::GroundModel::Planar,
        crate::ai::config::GroundModel::Physics,
    ] {
        let mut fixture = finite_side_wall();
        fixture.start.cars[0].physics.speed = 300.0;
        fixture.start.cars[0].physics.scx.fill(300.0);
        fixture.start.cars[0].physics.scz.fill(-5.0);
        let motion = fixture.forecast();
        let car = fixture.template.with_motion(&motion);
        let ctx = fixture.context(&motion, &car);
        let driving = Driving {
            prediction: Some(crate::ai::config::Lookahead {
                model,
                ..Default::default()
            }),
            ..Default::default()
        };
        let p = Plan::new(
            &ctx,
            &driving,
            DriveGoal {
                approach: Some([-800, 0, 75]),
                target: [5000, 0, 75],
                next: None,
                speed_limit: None,
                kind: GoalKind::Power(0),
            },
        );
        assert!(
            endpoint(&ctx, &driving, 200, &p).is_some(),
            "{model:?}: the enclosing circle is not an extra source collider"
        );
    }
}
