//! Repair capability and resource exposure, separate from lap-time targets.
use super::*;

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
        for model in ["2000tornados", "lescrab", "nimi"] {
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
