//! Short real-track repair phases, including the actual controller inputs.
use super::*;
use crate::{ai::config::Profile, definition::RaceDefinition};
use std::{fmt::Write, fs};

fn garden(model: usize, power: f32) -> Simulation {
    let name = crate::catalog::CAR_NAMES[model];
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../assets/models/{name}.rad"));
    let car = Arc::new(
        CarDefinition::from_rad(
            &fs::read_to_string(path).unwrap(),
            crate::car::BUILTIN_SPECS[model],
        )
        .unwrap(),
    );
    let mut track = test_content::original_stage(include_str!("../../../../assets/stages/17.txt"));
    track.grid[0].x = 100_000;
    let definition = RaceDefinition::new(track, vec![CarDefinition::tornado(), car], 0)
        .unwrap()
        .with_tick_hz(120)
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[Profile::advanced_racer()])
        .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let mut initial = sim.snapshot();
    initial.cars[1].physics.power = power;
    initial.cars[1].physics.hitmag = definition.cars()[1].maximum_damage() * 85 / 100;
    sim.restore(&initial);
    sim
}

#[test]
fn urgent_feasible_repair_does_not_alternate_with_power_preparation() {
    let mut sim = garden(3, 40.0);
    let mut replay = crate::rollback::SyncTest::new(garden(3, 40.0)).unwrap();
    let mut entry = None;
    let mut committed_ticks = 0;
    for _ in 0..120 * 2 {
        sim.step([Input::NEUTRAL]);
        replay.step([Input::NEUTRAL]).unwrap();
        assert_eq!(sim.snapshot(), replay.snapshot());
        let task = sim.ai_plans()[0].1.unwrap();
        if entry.is_none() && matches!(task.movement.kind, crate::ai::GoalKind::Repair(_)) {
            entry = Some(task.movement.target);
        }
        if let Some(entry) = entry {
            assert!(
                matches!(task.movement.kind, crate::ai::GoalKind::Repair(_)),
                "an admitted urgent repair must not switch to optional power preparation: {task:?}"
            );
            assert_eq!(
                task.movement.target, entry,
                "the selected run-up stays anchored"
            );
            committed_ticks += 1;
        }
    }
    assert!(
        committed_ticks >= 120,
        "exercise a full second of committed approach"
    );
}

#[test]
fn urgent_repair_finishes_alignment_without_restarting_its_approach() {
    let mut sim = garden(3, 40.0);
    let mut entry = None;
    for _ in 0..120 * 12 {
        sim.step([Input::NEUTRAL]);
        let task = sim.ai_plans()[0].1.unwrap();
        if entry.is_none() && matches!(task.movement.kind, crate::ai::GoalKind::Repair(_)) {
            entry = Some(task.movement.target);
        }
        if let Some(entry) = entry {
            assert!(
                matches!(task.movement.kind, crate::ai::GoalKind::Repair(_)),
                "alignment must retain the admitted urgent repair: {task:?}"
            );
            if task.movement.target != entry {
                return;
            }
        }
    }
    panic!("the recorded car must finish alignment and enter its run-up");
}

// Counterfactual: preserve the recorded speed, power, damage and AI memory,
// but remove sideways drift at the selected run-up entry. This isolates flight
// execution from the driver's separate failure to line up with the ramp.
fn aligned_handoff(model: usize, power: f32) -> (Simulation, u32) {
    let mut sim = garden(model, power);
    let mut entry = None;
    for tick in 0..120 * 8 {
        sim.step([Input::NEUTRAL]);
        let task = sim.ai_plans()[0].1.unwrap();
        if !matches!(task.movement.kind, crate::ai::GoalKind::Repair(_)) {
            continue;
        }
        let original = *entry.get_or_insert(task.movement.target);
        if task.movement.target == original {
            continue;
        }
        let mut aligned = sim.snapshot();
        let c = &mut aligned.cars[1];
        c.body.x = original[0] as f32;
        c.body.xz = 0.0;
        c.body.wxz = 0.0;
        c.physics.scx.fill(0.0);
        c.physics.scz.fill(c.physics.speed);
        c.physics.cxz = 0.0;
        c.physics.mxz = 0.0;
        c.physics.fxz = 0.0;
        c.physics.txz = 0.0;
        sim.restore(&aligned);
        return (sim, tick);
    }
    panic!("recorded first run-up handoff was not reached");
}

fn finish_repair(sim: &mut Simulation) -> Option<u32> {
    for tick in 0..120 * 4 {
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let c = &snapshot.cars[1];
        if c.progress.repair.repairs > 0 && c.physics.hitmag == 0 {
            return Some(tick);
        }
    }
    None
}

#[test]
fn aligned_repair_handoffs_complete_their_admitted_flights() {
    for model in [3, 0] {
        for power in [40.0, 98.0] {
            let (mut sim, _) = aligned_handoff(model, power);
            assert!(
                finish_repair(&mut sim).is_some(),
                "car {model} power {power}: preserve the admitted execution window and hand off at the crest, even with final contact latched"
            );
        }
    }
}

#[test]
#[ignore = "isolate the launch/flight after correcting only run-up alignment"]
fn report_aligned_garden_repair_handoff() {
    for model in [3, 0] {
        for power in [40.0, 98.0] {
            let (mut sim, handoff) = aligned_handoff(model, power);
            let repair = finish_repair(&mut sim);
            println!(
                "ALIGNED_RESULT model={model} power={power} handoff={handoff} repair={repair:?}"
            );
        }
    }
}

#[test]
#[ignore = "trace controls and contact state during the aligned low-power flight"]
fn report_aligned_low_power_tornado_flight() {
    let (mut sim, handoff) = aligned_handoff(0, 40.0);
    let mut report =
        String::from("tick,x,y,z,pitch,power,input,loop,contact,mean_vy,goal,controller\n");
    for tick in 0..120 * 4 {
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let c = &snapshot.cars[1];
        let ai = c.ai.as_ref().unwrap();
        writeln!(
            report,
            "{},{},{},{},{},{},{},{},{},{},{:?},{:?}",
            handoff + tick,
            c.body.x,
            c.body.y,
            c.body.z,
            c.physics.pzy,
            c.physics.power,
            sim.world.resource::<Controls>().0[1].bits(),
            c.physics.loop_state,
            c.physics.wtouch,
            c.physics.scy.iter().sum::<f32>() / 4.0,
            ai.goal(),
            ai.controller()
        )
        .unwrap();
    }
    let path = std::env::temp_dir().join("nfm-repair-aligned-tornado.csv");
    fs::write(&path, report).unwrap();
    println!("{}", path.display());
}

#[test]
#[ignore = "trace the first repair approach per tick; bounded CSV and decision logs under /tmp"]
fn report_garden_repair_entry() {
    for model in [3, 0] {
        for power in [40.0, 98.0] {
            let mut sim = garden(model, power);
            let mut csv = String::from(
                "tick,x,z,y,yaw,speed,vx,vz,input,contact,wall,power,target_x,target_z,next_x,next_z\n",
            );
            let mut decisions = String::new();
            for tick in 0..120 * 8 {
                // The plan/controls produced by this update see this pre-step
                // state, not the post-physics position in the next snapshot.
                let before = sim.snapshot();
                sim.step([Input::NEUTRAL]);
                let plan = sim.ai_plans()[0].1;
                let c = &before.cars[1];
                let target = plan.map_or([0; 3], |p| p.movement.target);
                let next = plan.and_then(|p| p.movement.next).unwrap_or(target);
                writeln!(
                    csv,
                    "{tick},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                    c.body.x,
                    c.body.z,
                    c.body.y,
                    c.body.xz,
                    c.physics.speed,
                    c.physics.scx.iter().sum::<f32>() / 4.0,
                    c.physics.scz.iter().sum::<f32>() / 4.0,
                    sim.world.resource::<Controls>().0[1].bits(),
                    c.physics.wtouch,
                    c.touching_wall(),
                    c.physics.power,
                    target[0],
                    target[2],
                    next[0],
                    next[2]
                )
                .unwrap();
                if tick % 12 == 0 {
                    writeln!(decisions, "{tick} {plan:?} {:?}", sim.snapshot().cars[1].ai).unwrap();
                }
            }
            let stem = format!("nfm-repair-entry-{model}-{power}");
            fs::write(std::env::temp_dir().join(format!("{stem}.csv")), csv).unwrap();
            fs::write(std::env::temp_dir().join(format!("{stem}.log")), decisions).unwrap();
            println!("{stem}");
        }
    }
}
