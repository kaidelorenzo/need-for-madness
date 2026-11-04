//! Turn, takeoff and repair observations on the Garden's real geometry.
use super::*;

#[test]
#[ignore = "trace reported Garden turns, grid conflicts and landing damage"]
fn report_garden_navigation_quality() {
    for (model, bots) in [
        ("lescrab", 1),
        ("2000tornados", 1),
        ("leadoxide", 1),
        ("lescrab", 6),
    ] {
        let cars = if bots == 1 {
            vec!["2000tornados".into(), model.into()]
        } else {
            CAR_NAMES[..7].iter().map(|s| (*s).to_owned()).collect()
        };
        let base = RaceOptions {
            stage: "17".into(),
            tick_hz: 120,
            bots,
            seed: 0,
            laps: Some(15),
            cars,
            ai: vec![Profile::advanced_racer()],
            ..Default::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let mut track = base.track().clone();
        track.grid[0].x = 100_000;
        let def = RaceDefinition::new(track, base.cars().to_vec(), 0)
            .unwrap()
            .with_bots(usize::from(bots))
            .unwrap()
            .with_ai_profiles(&[Profile::advanced_racer()])
            .unwrap()
            .with_tick_hz(120)
            .unwrap();
        let mut sim = Simulation::from_definition(&def);
        let slot = if bots == 1 { 1 } else { 3 };
        let mut last = sim.snapshot();
        println!(
            "GARDEN_START model={model} bots={bots} grid={:?}",
            def.track().grid
        );
        for tick in 1..=120 * 70 {
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            let car = &state.cars[slot];
            let previous = &last.cars[slot];
            let me = &sim.ai_observations()[slot];
            let grounded = car.physics.wtouch || car.physics.mtouch;
            let before_grounded = previous.physics.wtouch || previous.physics.mtouch;
            let event = if grounded && !before_grounded {
                "landing"
            } else if !grounded && before_grounded {
                "takeoff"
            } else if car.progress.next_checkpoint != previous.progress.next_checkpoint {
                "gate"
            } else if car.progress.repair.repairs != previous.progress.repair.repairs {
                "repair"
            } else {
                "sample"
            };
            if tick <= 240 && tick % 12 == 0 || event != "sample" || tick % 240 == 0 {
                println!(
                    "GARDEN model={model} bots={bots} tick={tick} event={event} gate={} lap={} pos={:?} yaw={:.1} speed={:.1} power={:.1} damage={} ground={grounded} plan={:?}",
                    car.progress.next_checkpoint,
                    car.progress.completed_laps,
                    car.body.world_pose().position,
                    car.body.world_pose().yaw,
                    car.physics.speed,
                    car.physics.power,
                    me.damage,
                    sim.ai_plans()
                        .iter()
                        .find(|(id, _)| usize::from(id.0) == slot)
                        .map(|(_, p)| p)
                );
            }
            if !me.active {
                break;
            }
            last = state;
        }
    }
}

#[test]
fn garden_racers_leave_mixed_and_identical_grids_without_wasting_each_other() {
    for cars in [CAR_NAMES[..7].to_vec(), vec!["2000tornados"; 7]] {
        for hz in [21, 120] {
            let base = RaceOptions {
                stage: "17".into(),
                tick_hz: hz,
                bots: 6,
                seed: 0,
                cars: cars.iter().map(|s| (*s).to_owned()).collect(),
                ai: vec![Profile::advanced_racer()],
                ..Default::default()
            }
            .load(PlayerCount::new(1).unwrap())
            .unwrap();
            let mut track = base.track().clone();
            track.grid[0].x = 100_000;
            let def = RaceDefinition::new(track, base.cars().to_vec(), 0)
                .unwrap()
                .with_bots(6)
                .unwrap()
                .with_ai_profiles(&[Profile::advanced_racer()])
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            let mut sim = Simulation::from_definition(&def);
            for tick in 0..hz * 2 {
                sim.step([Input::NEUTRAL]);
                assert!(
                    sim.ai_observations().iter().skip(1).all(|car| car.active),
                    "{hz} Hz tick {tick}: grid traffic wasted a racer"
                );
            }
            assert!(
                sim.ai_observations()
                    .iter()
                    .skip(1)
                    .all(|car| car.damage < 50),
                "{hz} Hz: a routine start must preserve racers' health: {:?}",
                sim.ai_observations()
                    .iter()
                    .skip(1)
                    .map(|car| (car.id, car.damage))
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
#[ignore = "follow damaged Garden racers through actual repair capture"]
fn report_garden_repair_efficiency() {
    for model in ["lescrab", "2000tornados"] {
        for power in [40.0, 98.0] {
            let base = RaceOptions {
                stage: "17".into(),
                tick_hz: 120,
                bots: 1,
                cars: vec!["2000tornados".into(), model.into()],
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
                .with_tick_hz(120)
                .unwrap();
            let sim = Simulation::from_definition(&def);
            let mut start = sim.snapshot();
            start.cars[1].physics.hitmag = def.cars()[1].maximum_damage() * 85 / 100;
            start.cars[1].physics.power = power;
            let mut sim = super::traffic::restored(&def, start);
            for tick in 0..120 * 60 {
                sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                    inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
                }])
                .unwrap();
                let car = &sim.simulation().ai_observations()[1];
                let state = sim.snapshot();
                let repaired =
                    state.cars[1].progress.repair.repairs > 0 && state.cars[1].physics.hitmag == 0;
                if tick % 240 == 0 || repaired || !car.active {
                    println!(
                        "GARDEN_REPAIR car={model} start_power={power} tick={tick} power={} damage={} repairs={} pos={:?} plan={:?}",
                        car.power,
                        state.cars[1].physics.hitmag * 100 / def.cars()[1].maximum_damage(),
                        state.cars[1].progress.repair.repairs,
                        car.position,
                        sim.simulation().ai_plans()[0]
                    );
                }
                if repaired || !car.active {
                    break;
                }
            }
        }
    }
}

#[test]
fn garden_final_bend_collects_the_gate_without_an_extra_circle() {
    let hz = 120;
    for model in ["lescrab", "2000tornados", "leadoxide"] {
        let base = RaceOptions {
            stage: "17".into(),
            tick_hz: hz,
            bots: 1,
            cars: vec!["2000tornados".into(), model.into()],
            ai: vec![Profile::advanced_racer()],
            ..Default::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let mut start = Simulation::from_definition(&base).snapshot();
        start.cars[0].body.x = 100_000.0;
        let car = &mut start.cars[1];
        car.body.x = -5000.0;
        car.body.z = -10150.0;
        car.body.y = 250.0 - f32::from(i16::try_from(car.body.geometry.grat).unwrap());
        car.body.xz = -90.0;
        car.body.wxz = 0.0;
        car.physics.speed = 250.0;
        car.physics.scx.fill(250.0);
        car.physics.scz.fill(0.0);
        car.physics.power = 98.0;
        car.physics.xtpower = 210;
        car.physics.wtouch = true;
        car.physics.mtouch = true;
        car.physics.trcnt = 10;
        car.progress.next_checkpoint = 3;
        let mut sim = super::traffic::restored(&base, start);
        let mut turn = 0.0;
        let mut last_yaw = -90.0;
        let mut collected = false;
        for tick in 0..hz * 8 {
            sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
            }])
            .unwrap();
            let state = sim.snapshot();
            let car = &state.cars[1];
            turn += (car.body.xz - last_yaw).abs();
            last_yaw = car.body.xz;
            if car.progress.next_checkpoint == 0 {
                assert!(
                    turn < 180.0,
                    "{model} {hz} Hz: a quarter-turn must not need another circle: {turn} degrees in {tick} ticks"
                );
                collected = true;
                break;
            }
        }
        assert!(
            collected,
            "{model} {hz} Hz missed the unobstructed final checkpoint; heading travel={turn}"
        );
    }
}

#[test]
fn damaged_racers_complete_the_garden_central_ramp_repair() {
    for model in ["lescrab", "2000tornados"] {
        let def = RaceOptions {
            stage: "17".into(),
            tick_hz: 120,
            bots: 1,
            cars: vec!["2000tornados".into(), model.into()],
            ai: vec![Profile::advanced_racer()],
            ..Default::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let mut start = Simulation::from_definition(&def).snapshot();
        start.cars[0].body.x = 100_000.0;
        let car = &mut start.cars[1];
        car.body.x = -12950.0;
        car.body.z = 18000.0;
        car.body.y = 250.0 - f32::from(i16::try_from(car.body.geometry.grat).unwrap());
        car.body.xz = 180.0;
        car.physics.speed = 250.0;
        car.physics.scz.fill(-250.0);
        car.physics.cxz = 180.0;
        car.physics.mxz = 180.0;
        car.physics.fxz = 180.0;
        car.physics.txz = 180.0;
        car.physics.power = 98.0;
        car.physics.xtpower = 210;
        car.physics.hitmag = def.cars()[1].maximum_damage() * 85 / 100;
        car.physics.wtouch = true;
        car.physics.mtouch = true;
        car.physics.trcnt = 10;
        let mut sim = super::traffic::restored(&def, start);
        let mut repaired = false;
        for _ in 0..120 * 8 {
            sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
            }])
            .unwrap();
            let state = sim.snapshot();
            let car = &state.cars[1];
            if car.progress.repair.repairs > 0 && car.physics.hitmag == 0 {
                repaired = true;
                break;
            }
        }
        assert!(
            repaired,
            "{model} must actually repair, not merely select a ring"
        );
    }
}

#[test]
fn garden_repair_chooses_the_near_run_up_instead_of_circling_the_ring() {
    let mut profile = Profile::advanced_racer();
    for goal in &mut profile.goals {
        if let nfm_sim::ai::config::Goal::Repair(repair) = goal {
            repair.max_distance = 30_000; // Include both sides so ranking, not range, chooses the near run-up.
        }
    }
    let def = RaceOptions {
        stage: "17".into(),
        tick_hz: 120,
        bots: 1,
        cars: vec!["2000tornados".into(), "2000tornados".into()],
        ai: vec![profile],
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut start = Simulation::from_definition(&def).snapshot();
    start.cars[0].body.x = 100_000.0;
    start.cars[1].physics.hitmag = def.cars()[1].maximum_damage() * 85 / 100;
    start.cars[1].physics.power = 98.0;
    let mut sim = super::traffic::restored(&def, start);
    let mut selected = false;
    for _ in 0..120 {
        super::traffic::advance(&mut sim);
        if let Some((_, Some(plan))) = sim.simulation().ai_plans().first()
            && matches!(plan.objective, nfm_sim::ai::GoalKind::Repair(_))
        {
            assert!(
                plan.movement.target[2] > -14000,
                "both ramps can reach the ring; approach the nearby entrance rather than driving around it: {:?}",
                plan.movement
            );
            selected = true;
            break;
        }
    }
    assert!(selected, "urgent damage must select a feasible repair");
}

#[test]
fn damaged_low_power_crab_navigates_to_the_garden_repair_and_replays() {
    assert_repair_and_replay("lescrab", 40.0);
}

#[test]
fn damaged_low_power_tornado_navigates_to_the_garden_repair_and_replays() {
    assert_repair_and_replay("2000tornados", 40.0);
}

#[test]
fn damaged_high_power_crab_navigates_to_the_garden_repair_and_replays() {
    assert_repair_and_replay("lescrab", 98.0);
}

#[test]
fn damaged_high_power_tornado_navigates_to_the_garden_repair_and_replays() {
    assert_repair_and_replay("2000tornados", 98.0);
}

fn assert_repair_and_replay(model: &str, power: f32) {
    let base = RaceOptions {
        stage: "17".into(),
        tick_hz: 120,
        bots: 1,
        cars: vec!["2000tornados".into(), model.into()],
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
        .with_tick_hz(120)
        .unwrap();
    let mut start = Simulation::from_definition(&def).snapshot();
    start.cars[1].physics.hitmag = def.cars()[1].maximum_damage() * 85 / 100;
    start.cars[1].physics.power = power;
    let mut sim = super::traffic::restored(&def, start.clone());
    let mut replay = nfm_sim::rollback::SyncTest::new(Simulation::from_definition(&def)).unwrap();
    let cell = ggrs::GameStateCell::default();
    cell.save(0, Some(start), None);
    replay
        .state
        .apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame: 0 }])
        .unwrap();
    let mut repaired = false;
    // Same minute-long window as the recorded failing report; require the real
    // rule to restore health, not a selected goal or predicted intersection.
    for _ in 0..120 * 60 {
        super::traffic::advance(&mut sim);
        replay.step([Input::NEUTRAL]).unwrap();
        let state = sim.snapshot();
        assert!(
            state == replay.snapshot(),
            "run-up execution must survive rollback"
        );
        let car = &state.cars[1];
        if car.progress.repair.repairs > 0 && car.physics.hitmag == 0 {
            repaired = true;
            break;
        }
    }
    assert!(
        repaired,
        "the recorded damaged {model} must navigate into a real repair"
    );
    assert!(replay.state.rollbacks > 0);
}
