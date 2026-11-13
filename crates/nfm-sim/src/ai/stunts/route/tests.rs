//! Cheap proposals must still earn their acceptance through real contacts and gates.
use super::*;
use crate::{
    ai::{config::Profile, perception::TrackIndex},
    car::CarDefinition,
    definition::RaceDefinition,
    legacy_physics::Tracker,
    race::{Axis, Checkpoint, PlayerId, Simulation, Track},
};

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One synthetic contact/gate scenario and its exact command replay"
)]
fn proposals_are_validated_and_checked_commands_reproduce_the_gate_crossing() {
    for hz in [21, 120] {
        for wall in [false, true] {
            let def = RaceDefinition::new(
                Track {
                    trackers: if wall {
                        [-90, 90]
                            .map(|zy| Tracker {
                                source_object: None,
                                x: 0,
                                y: 0,
                                z: 1000,
                                radx: 20000,
                                rady: 10000,
                                radz: 50,
                                xy: 0,
                                zy,
                                skid: 0,
                                damage: 3,
                                notwall: false,
                            })
                            .to_vec()
                    } else {
                        vec![]
                    },
                    route: vec![],
                    checkpoints: vec![
                        Checkpoint {
                            x: 0,
                            y: 250,
                            z: 1500,
                            axis: Axis::Z,
                        },
                        Checkpoint {
                            x: 0,
                            y: 250,
                            z: 20000,
                            axis: Axis::Z,
                        },
                    ],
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
            let mut start = sim.snapshot();
            let car = &mut start.cars[0];
            car.body.x = 0.0;
            car.body.z = 0.0;
            car.body.xz = 0.0;
            car.body.y = -200.0;
            car.physics.speed = 100.0;
            car.physics.scx.fill(0.0);
            car.physics.scy.fill(0.0);
            car.physics.scz.fill(100.0);
            car.physics.wtouch = false;
            car.physics.mtouch = false;
            car.physics.gtouch = false;
            car.physics.trcnt = 0;
            car.progress.next_checkpoint = 0;
            sim.restore(&start);
            let forecast = sim.forecast(PlayerId(0)).unwrap();
            let index = TrackIndex::new(def.track());
            let me = sim.ai_observations()[0].with_motion(&forecast);
            let ctx = Context {
                planning_lead: 0,
                prediction: Some(forecast.source()),
                me: &me,
                cars: std::slice::from_ref(&me),
                progress: &start.cars[0].progress,
                race: &start.race,
                track: def.track(),
                index: &index,
                hz,
            };
            let profile = Profile::advanced_racer();
            let config = profile
                .controllers
                .iter()
                .find_map(|c| match c {
                    crate::ai::config::Controller::Stunts(s) => Some(s),
                    _ => None,
                })
                .unwrap();
            let racing = Racing::default();
            let driving = Driving::default();
            let result = follow(
                &ctx,
                config,
                Controllers {
                    racing: &racing,
                    driving: &driving,
                },
                &StuntMemory::default(),
                Prefix::new(&ctx, forecast.clone()),
                None,
                hz * 5,
            );
            if wall {
                assert!(
                    result.is_err(),
                    "{hz} Hz: an impassable wall cannot yield checked commands"
                );
                continue;
            }
            let candidate = result.expect("the open straight must collect its gate");
            let mut execution = Execution::new(candidate.commands).unwrap();
            let mut motion = forecast.clone();
            let mut progress = start.cars[0].progress.clone();
            while execution.view().inputs().len() > 0 {
                let observed = me.with_motion(&motion);
                let input = execution
                    .take(&Context {
                        prediction: Some(motion.source()),
                        me: &observed,
                        progress: &progress,
                        ..ctx
                    })
                    .expect("each checked command must match the exact simulated state");
                let frame = progress.elapsed_ticks;
                motion.step_race(input, &mut progress, frame);
                assert!(!motion.wall_contact());
                assert_eq!(motion.dynamics().hitmag, start.cars[0].physics.hitmag);
            }
            assert_ne!(progress.next_checkpoint, 0);
            assert!(motion.dynamics().mtouch && !motion.dynamics().capsized);
        }
    }
}
