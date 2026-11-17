//! Repair capability and resource exposure, separate from lap-time targets.
use super::*;
#[path = "repairs/pack.rs"]
mod pack;

#[derive(Clone, Copy, Debug)]
struct Case {
    stage: u8,
    model: &'static str,
    power: f32,
    damage: i32,
}
fn scenario(case: Case) -> (RaceDefinition, nfm_sim::rollback::RollbackState) {
    scenario_at(case, 120)
}
fn scenario_at(case: Case, hz: u32) -> (RaceDefinition, nfm_sim::rollback::RollbackState) {
    let base = RaceOptions {
        stage: case.stage.to_string(),
        tick_hz: hz,
        bots: 1,
        laps: Some(15),
        cars: vec!["2000tornados".into(), case.model.into()],
        ai: vec![Profile::advanced_racer()],
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut track = base.track().clone();
    track.grid[0].x = 100_000;
    let def = RaceDefinition::new(track, base.cars().to_vec(), 0)
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[Profile::advanced_racer()])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
    let mut initial = Simulation::from_definition(&def).snapshot();
    initial.cars[1].physics.power = case.power;
    initial.cars[1].physics.hitmag = def.cars()[1].maximum_damage() * case.damage / 100;
    let sim = super::traffic::restored(&def, initial);
    (def, sim)
}

#[test]
#[ignore = "urgent repair capability on real tracks, with power exposure and phase transitions"]
fn report_urgent_repair_capability() {
    for stage in [3, 7, 17] {
        for model in ["2000tornados", "lescrab", "nimi", "leadoxide"] {
            for power in [40.0, 98.0] {
                measure(Case {
                    stage,
                    model,
                    power,
                    damage: 85,
                });
            }
        }
    }
}
fn measure(case: Case) {
    let (_, mut sim) = scenario(case);
    let mut low = [0_u32; 2];
    let mut phases = [0_u32; 5];
    let mut previous = usize::MAX;
    let mut first_goal = None;
    let mut request = None;
    let mut outcome = "unresolved";
    let mut elapsed = 0;
    for tick in 0..7200 {
        sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
            inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
        }])
        .unwrap();
        let state = sim.snapshot();
        let car = &state.cars[1];
        let ai = car.ai.as_ref().unwrap();
        request = request.or(ai.repair_requested_at());
        low[0] += u32::from(car.physics.power < 98.0 * 0.8);
        low[1] += u32::from(car.physics.power < 98.0 * 0.9);
        let repair = matches!(ai.goal(), Some(GoalKind::Repair(_)));
        if repair {
            first_goal.get_or_insert(tick);
        }
        let phase = if matches!(ai.objective(), Some(GoalKind::Repair(_))) && !repair {
            1 // power prerequisite / strategic waiting
        } else if repair {
            if car.physics.wtouch || car.physics.mtouch {
                2
            } else {
                3
            }
        } else if matches!(ai.controller(), Some(ControllerKind::Recovery)) {
            4
        } else {
            0
        };
        phases[phase] += 1;
        if phase != previous {
            println!(
                "REPAIR_PHASE case={case:?} tick={tick} phase={phase} pos={:?} speed={:.1} power={:.1} damage={} plan={:?}",
                car.body.world_pose().position,
                car.physics.speed,
                car.physics.power,
                car.physics.hitmag,
                sim.simulation().ai_plans()
            );
            previous = phase;
        }
        elapsed = tick + 1;
        if car.progress.repair.repairs > 0 {
            outcome = "repaired";
            break;
        }
        if !sim.simulation().ai_observations()[1].active {
            outcome = "wasted";
            break;
        }
    }
    println!(
        "REPAIR_METRIC case={case:?} outcome={outcome} elapsed={elapsed} requested={request:?} first_goal={first_goal:?} below80={} below90={} phases={phases:?}",
        low[0], low[1]
    );
}

#[test]
#[ignore = "short first repair-runup trace through the stage-7 ramp"]
fn report_stage_seven_repair_runup() {
    let (_, mut sim) = scenario(Case {
        stage: 7,
        model: "lescrab",
        power: 98.0,
        damage: 85,
    });
    for tick in 0..1250 {
        sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
            inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
        }])
        .unwrap();
        if tick >= 720 && tick % 12 == 0 {
            let state = sim.snapshot();
            let car = &state.cars[1];
            println!(
                "RUNUP tick={tick} pos={:?} yaw={:.1} velocity={:?} speed={:.1} memory={:?}",
                car.body.world_pose().position,
                car.body.world_pose().yaw,
                sim.simulation().ai_observations()[1].velocity,
                car.physics.speed,
                car.ai
            );
        }
    }
}

#[test]
fn urgent_repair_runups_align_before_the_ramp_and_finish_the_first_attempt() {
    for hz in [21, 120] {
        for case in [
            Case {
                stage: 7,
                model: "lescrab",
                power: 98.0,
                damage: 85,
            },
            Case {
                stage: 17,
                model: "nimi",
                power: 40.0,
                damage: 85,
            },
        ] {
            let (def, mut sim) = scenario_at(case, hz);
            let mut replay =
                nfm_sim::rollback::SyncTest::new(Simulation::from_definition(&def)).unwrap();
            replay.state = super::traffic::restored(&def, sim.snapshot());
            let mut committed = false;
            let mut repaired = false;
            for tick in 0..hz * 20 {
                super::traffic::advance(&mut sim);
                replay.step([Input::NEUTRAL]).unwrap();
                let state = sim.snapshot();
                assert_eq!(state, replay.snapshot(), "{case:?} tick={tick}");
                let car = &state.cars[1];
                if car.progress.repair.repairs > 0 {
                    assert_eq!(car.physics.hitmag, 0, "actual health restoration");
                    repaired = true;
                    break;
                }
                let seeking = matches!(car.ai.as_ref().unwrap().goal(), Some(GoalKind::Repair(_)));
                assert!(
                    !committed || seeking,
                    "{case:?}: abandoned the first repair before the award at {tick}"
                );
                committed |= seeking;
            }
            assert!(
                committed && repaired,
                "{case:?}: complete the selected repair through normal inputs"
            );
        }
    }
}

#[test]
#[ignore = "ground and flight traces for the repaired urgent launch cases"]
fn report_repair_launch_execution() {
    for case in [
        Case {
            stage: 17,
            model: "nimi",
            power: 40.0,
            damage: 85,
        },
        Case {
            stage: 3,
            model: "nimi",
            power: 40.0,
            damage: 85,
        },
        Case {
            stage: 7,
            model: "2000tornados",
            power: 98.0,
            damage: 85,
        },
    ] {
        let (_, mut sim) = scenario(case);
        for tick in 0..2400 {
            super::traffic::advance(&mut sim);
            if tick % 24 != 0 {
                continue;
            }
            let snapshot = sim.snapshot();
            let car = &snapshot.cars[1];
            println!(
                "REPAIR_DETAIL case={case:?} tick={tick} pos={:?} yaw={:.1} attitude={:?} velocity={:?} speed={:.1} power={:.1} hitmag={} air={:?} loop={} comp={:?} memory={:?}",
                car.world_pose().position,
                car.world_pose().yaw,
                sim.simulation().ai_observations()[1].attitude,
                sim.simulation().ai_observations()[1].velocity,
                car.physics.speed,
                car.physics.power,
                car.physics.hitmag,
                sim.simulation().ai_observations()[1].aerial_control,
                car.physics.loop_state,
                [
                    car.physics.ucomp,
                    car.physics.dcomp,
                    car.physics.lcomp,
                    car.physics.rcomp
                ],
                car.ai
            );
        }
    }
}

#[test]
#[ignore = "compare the ideal launch estimate with the executed low-power Garden takeoff"]
#[allow(
    clippy::cast_precision_loss,
    reason = "diagnostic uses the same continuous world coordinates as the solver"
)]
fn report_garden_launch_admission() {
    for hz in [21, 120] {
        let (def, mut sim) = scenario_at(
            Case {
                stage: 17,
                model: "nimi",
                power: 40.0,
                damage: 85,
            },
            hz,
        );
        let index = nfm_sim::ai::perception::TrackIndex::new(def.track());
        let ring = &def.track().repairs[0];
        let target = nfm_sim::world::position(ring.position).map(|v| v as f32);
        let input = Input::from_bits(Input::HANDBRAKE | Input::UP | Input::DOWN).unwrap();
        for tick in 0..hz * 8 {
            super::traffic::advance(&mut sim);
            let observed = &sim.simulation().ai_observations()[1];
            if tick == hz / 5 {
                let mut run_up = observed.clone();
                run_up.speed = run_up.powered_speed();
                for launch in index.view(def.track()).launches(&run_up, 20000.0, target) {
                    let mut airborne = run_up.clone();
                    airborne.aerial_control = nfm_sim::air_control::AerialControl::Ready;
                    airborne.position = launch.origin;
                    airborne.pose.position = launch.origin;
                    airborne.velocity = launch.velocity;
                    airborne.pose.yaw = (-launch.velocity[0])
                        .atan2(-launch.velocity[2])
                        .to_degrees();
                    airborne.attitude = [
                        0.0,
                        launch.velocity[1]
                            .atan2(launch.velocity[0].hypot(launch.velocity[2]))
                            .to_degrees(),
                    ];
                    if let Some(hit) = airborne.flight_approach(target, input, 6.0, 6.0)
                        && hit.distance < 600.0
                    {
                        println!(
                            "ADMISSION hz={hz} ramp={} ring={target:?} assumed_speed={} velocity={:?} origin={:?} hit={hit:?}",
                            launch.ramp, run_up.speed, launch.velocity, launch.origin
                        );
                    }
                }
            }
            if tick > hz * 6 && tick.is_multiple_of(hz / 5) {
                println!(
                    "EXECUTION hz={hz} tick={tick} pos={:?} velocity={:?} speed={} input={} hit={:?}",
                    observed.position,
                    observed.velocity,
                    observed.speed,
                    sim.simulation().last_inputs()[1].bits(),
                    observed.flight_approach(target, input, 6.0, 6.0)
                );
            }
        }
    }
}

#[test]
#[ignore = "ordinary power flight/award and objective observations on the affected racers"]
fn report_power_maintenance_decisions() {
    for case in [
        Case {
            stage: 1,
            model: "2000tornados",
            power: 98.0,
            damage: 0,
        },
        Case {
            stage: 17,
            model: "2000tornados",
            power: 98.0,
            damage: 0,
        },
        Case {
            stage: 17,
            model: "leadoxide",
            power: 98.0,
            damage: 0,
        },
        Case {
            stage: 3,
            model: "nimi",
            power: 40.0,
            damage: 85,
        },
    ] {
        let Case { stage, model, .. } = case;
        let (def, mut sim) = scenario(case);
        let index = nfm_sim::ai::perception::TrackIndex::new(def.track());
        let mut previous = sim.snapshot();
        let mut objective = None;
        for tick in 0..5400 {
            super::traffic::advance(&mut sim);
            let state = sim.snapshot();
            let car = &state.cars[1];
            let ai = car.ai.as_ref().unwrap();
            let award = car.physics.power > previous.cars[1].physics.power
                || car.physics.xtpower > previous.cars[1].physics.xtpower;
            if tick % 120 == 0 || award || objective != ai.objective() {
                let observation = &sim.simulation().ai_observations()[1];
                println!(
                    "POWER_POSE stage={stage} tick={tick} attitude={:?} rate={:?} control={:?} air={:?} clearance={:?} landing={:?}",
                    observation.attitude,
                    observation.angular_rate(),
                    observation.air_control,
                    observation.aerial_control,
                    index.view(def.track()).clearance(observation),
                    index.view(def.track()).landing(observation)
                );
                println!(
                    "POWER_DETAIL stage={stage} car={model} tick={tick} award={award} power={:.2} reserve={} ground={} pos={:?} stunt={:?} memory={:?}",
                    car.physics.power,
                    car.physics.xtpower,
                    car.physics.wtouch || car.physics.mtouch,
                    car.world_pose().position,
                    previous.cars[1].physics.stunt_progress(),
                    car.ai
                );
            }
            if objective != ai.objective()
                && let Some(GoalKind::Power(ramp)) = ai.objective()
            {
                println!(
                    "POWER_RAMP stage={stage} car={model} tick={tick} ramp={ramp} tracker={:?} wheelbase={:?}",
                    def.track().trackers.get(ramp),
                    def.cars()[1].geometry().keyz
                );
            }
            objective = ai.objective();
            previous = state;
        }
    }
}

#[test]
fn failed_launches_can_build_power_and_repair_and_replay_exactly() {
    for hz in [21, 120] {
        for case in [
            Case {
                stage: 3,
                model: "nimi",
                power: 40.0,
                damage: 85,
            },
            Case {
                stage: 7,
                model: "2000tornados",
                power: 98.0,
                damage: 85,
            },
        ] {
            let (def, mut sim) = scenario_at(case, hz);
            let mut replay =
                nfm_sim::rollback::SyncTest::new(Simulation::from_definition(&def)).unwrap();
            replay.state = super::traffic::restored(&def, sim.snapshot());
            let mut repaired = false;
            let mut awarded = false;
            let mut power = case.power;
            for tick in 0..hz * 60 {
                super::traffic::advance(&mut sim);
                replay.step([Input::NEUTRAL]).unwrap();
                let state = sim.snapshot();
                assert_eq!(state, replay.snapshot(), "{case:?} {hz} Hz tick={tick}");
                let car = &state.cars[1];
                awarded |= car.physics.power > power;
                power = car.physics.power;
                if car.progress.repair.repairs > 0 {
                    assert_eq!(car.physics.hitmag, 0);
                    repaired = true;
                    break;
                }
            }
            assert!(
                repaired,
                "{case:?} {hz} Hz: actual repair within the observation window"
            );
            if case.power < 98.0 && hz == 120 {
                assert!(awarded, "the low-power case earns its prerequisite");
            }
            assert!(replay.state.rollbacks > 0);
        }
    }
}

#[test]
fn a_short_power_launch_banks_a_real_full_power_award_and_replays() {
    let (def, mut sim) = scenario(Case {
        stage: 17,
        model: "leadoxide",
        power: 98.,
        damage: 0,
    });
    let mut replay = nfm_sim::rollback::SyncTest::new(Simulation::from_definition(&def)).unwrap();
    replay.state = super::traffic::restored(&def, sim.snapshot());
    let mut selected = false;
    let mut awarded = false;
    for tick in 0..5400 {
        let previous = sim.snapshot();
        super::traffic::advance(&mut sim);
        replay.step([Input::NEUTRAL]).unwrap();
        let state = sim.snapshot();
        assert_eq!(state, replay.snapshot(), "short launch tick={tick}");
        let car = &state.cars[1];
        selected |= car.ai.as_ref().unwrap().objective() == Some(GoalKind::Power(258));
        if selected && car.physics.xtpower > previous.cars[1].physics.xtpower {
            assert_eq!(car.physics.power, 98.);
            awarded = true;
            break;
        }
        if selected
            && car.ai.as_ref().unwrap().objective() != Some(GoalKind::Power(258))
            && (car.physics.wtouch || car.physics.mtouch)
            && !car.physics.stunt_progress().pending
        {
            break; // Judge this launch's award, not a later unrelated jump.
        }
    }
    assert!(
        selected && awarded,
        "the selected short ramp must produce an actual max-power landing award"
    );
    assert!(replay.state.rollbacks > 0);
}
