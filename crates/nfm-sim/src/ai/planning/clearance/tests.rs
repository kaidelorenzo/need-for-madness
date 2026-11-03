use super::*;
use crate::{
    ai::{DriveGoal, GoalKind, Observation, perception::TrackIndex},
    car::CarDefinition,
    definition::RaceDefinition,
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
fn compare(cache: &mut ClearanceCache, ctx: &Context<'_>, config: &Driving, plan: &Plan) {
    assert_eq!(
        endpoint(ctx, config, 1000, plan, Some(cache)),
        endpoint(ctx, config, 1000, plan, None)
    );
}
#[test]
fn rolling_clearance_is_exact_and_extends_only_the_new_tail() {
    for hz in [21, 120] {
        let fixture = Fixture::new(hz);
        let mut motion = fixture.forecast();
        let config = Driving::default();
        let mut cache = ClearanceCache::default();
        let frames = hz / 2;
        for tick in 0..frames {
            let car = fixture.template.with_motion(&motion);
            let ctx = fixture.context(&motion, &car);
            let mut plan = plan(&ctx, &config);
            // Moving an advisory point farther along the same line preserves
            // the exact controls, so it should not defeat the rolling proof.
            plan.target[1] -= i32::try_from(tick).unwrap() * 10;
            compare(&mut cache, &ctx, &config, &plan);
            motion.step(super::super::super::motion::drive(
                &car,
                plan.target,
                plan.speed,
                config.steering_deadzone,
                plan.handbrake,
            ));
        }
        let proof = cache.trace.as_ref().unwrap();
        assert_eq!(proof.samples.len(), hz as usize);
        assert_eq!(
            proof.simulated,
            (hz + frames - 1) as usize,
            "must reuse the prefix, not repeat a complete second every query"
        );
    }
}
#[test]
fn changed_controls_displacement_and_randomness_rebuild_the_proof() {
    let fixture = Fixture::new(120);
    let mut motion = fixture.forecast();
    let config = Driving::default();
    let mut cache = ClearanceCache::default();
    {
        let car = fixture.template.with_motion(&motion);
        let ctx = fixture.context(&motion, &car);
        let original = plan(&ctx, &config);
        compare(&mut cache, &ctx, &config, &original);
        let mut slower = plan(&ctx, &config);
        slower.speed = 120.0;
        let control = |p: &Plan| {
            super::super::super::motion::drive(
                &car,
                p.target,
                p.speed,
                config.steering_deadzone,
                p.handbrake,
            )
        };
        assert_eq!(control(&original), control(&slower));
        // The first input still matches, but later throttle inputs change.
        // Validating only the next command would reuse the wrong endpoint.
        compare(&mut cache, &ctx, &config, &slower);
    }
    for changed in 0..4 {
        let mut state = State::capture(motion.source());
        if changed == 2 {
            state.body.x += 1000.0;
        }
        if changed == 3 {
            state.random.random();
        }
        motion = state.source().capture(
            fixture.definition.track(),
            fixture.definition.cars()[0].spec(),
        );
        let car = fixture.template.with_motion(&motion);
        let ctx = fixture.context(&motion, &car);
        let mut plan = plan(&ctx, &config);
        if changed > 0 {
            plan.target = [8000, 0];
        }
        compare(&mut cache, &ctx, &config, &plan);
        assert_eq!(
            cache.trace.as_ref().unwrap().simulated,
            120,
            "changed={changed}: stale proof must not survive"
        );
    }
}

#[test]
fn a_failed_prefix_remains_a_failure_without_repeating_its_collision() {
    let mut fixture = Fixture::new(120);
    let mut track = fixture.definition.track().clone();
    track.trackers = [-90, 90]
        .map(|zy| crate::legacy_physics::Tracker {
            x: 0,
            y: 0,
            z: 600,
            radx: 5000,
            rady: 1000,
            radz: 40,
            xy: 0,
            zy,
            skid: 0,
            damage: 3,
            notwall: false,
        })
        .to_vec();
    fixture.index = TrackIndex::new(&track);
    fixture.definition = RaceDefinition::new(track, fixture.definition.cars().to_vec(), 0)
        .unwrap()
        .with_tick_hz(120)
        .unwrap();
    let mut motion = fixture.forecast();
    let config = Driving::default();
    let mut cache = ClearanceCache::default();
    let car = fixture.template.with_motion(&motion);
    let ctx = fixture.context(&motion, &car);
    let p = plan(&ctx, &config);
    assert!(endpoint(&ctx, &config, 1000, &p, Some(&mut cache)).is_none());
    let simulated = cache.trace.as_ref().unwrap().simulated;
    assert!(
        simulated > 1 && simulated < 120,
        "fixture collides partway through the horizon"
    );
    motion.step(super::super::super::motion::drive(
        &car,
        p.target,
        p.speed,
        config.steering_deadzone,
        p.handbrake,
    ));
    let car = fixture.template.with_motion(&motion);
    let ctx = fixture.context(&motion, &car);
    let p = plan(&ctx, &config);
    compare(&mut cache, &ctx, &config, &p);
    assert!(cache.trace.as_ref().unwrap().failed);
    assert_eq!(
        cache.trace.as_ref().unwrap().simulated,
        simulated,
        "the same future collision needs no second simulation"
    );
}
