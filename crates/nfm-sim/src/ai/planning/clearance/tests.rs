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
