//! Repair decisions and execution in real mixed traffic, not a lap-time target.
use super::*;
use std::fmt::Write;

fn garden(hz: u32, subject: usize, power: f32, damage: i32) -> nfm_sim::rollback::RollbackState {
    let base = RaceOptions {
        stage: "17".into(),
        tick_hz: hz,
        bots: 6,
        laps: Some(15),
        seed: 0,
        cars: CAR_NAMES[..7].iter().map(|s| (*s).to_owned()).collect(),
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
    let mut start = Simulation::from_definition(&def).snapshot();
    start.cars[subject].physics.power = power;
    start.cars[subject].physics.hitmag = def.cars()[subject].maximum_damage() * damage / 100;
    crate::traffic::restored(&def, start)
}

#[test]
#[ignore = "mixed Garden repair episodes: strategic waiting, power preparation, run-up, flight and outcome"]
fn report_mixed_garden_repairs() {
    for hz in [21, 120] {
        for subject in [3, 4, 6] {
            for (power, damage) in [(40.0, 70), (98.0, 85)] {
                episode(hz, subject, power, damage);
            }
        }
    }
}

fn episode(hz: u32, subject: usize, power: f32, damage: i32) {
    let mut sim = garden(hz, subject, power, damage);
    let mut csv = String::from(
        "tick,x,y,z,yaw,speed,power,damage,goal,objective,controller,input,checkpoint,lap,repairs\n",
    );
    let mut states = String::new();
    let mut previous = None;
    let mut requested = None;
    let mut committed = None;
    let mut phases = [0_u32; 5];
    let mut below80 = 0;
    let mut elapsed = 0;
    let mut outcome = "unresolved";
    for tick in 1..=hz * 75 {
        crate::traffic::advance(&mut sim);
        let snapshot = sim.snapshot();
        let c = &snapshot.cars[subject];
        let ai = c.ai.as_ref().unwrap();
        requested = requested.or(ai.repair_requested_at());
        let repairing = matches!(ai.goal(), Some(GoalKind::Repair(_)));
        let preparing = matches!(ai.objective(), Some(GoalKind::Repair(_))) && !repairing;
        let grounded = c.physics.wtouch || c.physics.mtouch;
        if repairing {
            committed.get_or_insert(tick);
        }
        let power_preparation = sim.simulation().ai_plans().iter().any(|(id, plan)| {
            usize::from(id.0) == subject && plan.is_some_and(|p| p.power_target.is_some())
        });
        // Racing, waiting, power preparation, grounded approach, airborne approach.
        phases[if preparing {
            if power_preparation { 2 } else { 1 }
        } else if repairing {
            if grounded { 3 } else { 4 }
        } else {
            0
        }] += 1;
        below80 += u32::from(c.physics.power < 98.0 * 0.8);
        writeln!(
            csv,
            "{tick},{},{},{},{},{},{},{},{:?},{:?},{:?},{},{},{},{}",
            c.body.x,
            c.body.y,
            c.body.z,
            c.body.xz,
            c.physics.speed,
            c.physics.power,
            c.physics.hitmag,
            ai.goal(),
            ai.objective(),
            ai.controller(),
            sim.simulation().last_inputs()[subject].bits(),
            c.progress.next_checkpoint,
            c.progress.completed_laps,
            c.progress.repair.repairs
        )
        .unwrap();
        let key = (
            ai.goal(),
            ai.objective(),
            ai.controller(),
            grounded,
            c.progress.next_checkpoint,
        );
        if previous != Some(key) || tick % hz == 0 {
            writeln!(
                states,
                "tick={tick} pos={:?} power={} damage={} {ai:?}",
                c.world_pose().position,
                c.physics.power,
                c.physics.hitmag
            )
            .unwrap();
        }
        previous = Some(key);
        elapsed = tick;
        if c.progress.repair.repairs > 0 {
            outcome = "repaired";
            break;
        }
        if c.progress.eliminated_at.is_some() {
            outcome = "wasted";
            break;
        }
    }
    let snapshot = sim.snapshot();
    let c = &snapshot.cars[subject];
    println!(
        "PACK_REPAIR hz={hz} subject={subject} model={} power={power} damage={damage} outcome={outcome} ticks={elapsed} requested={requested:?} committed={committed:?} phases={phases:?} below80={below80} progress=({}, {}) final_damage={} pos={:?}",
        CAR_NAMES[subject],
        c.progress.completed_laps,
        c.progress.next_checkpoint,
        c.physics.hitmag,
        c.world_pose().position
    );
    let prefix = format!("nfm-garden-repair-{hz}-{subject}-{damage}");
    std::fs::write(std::env::temp_dir().join(format!("{prefix}.csv")), csv).unwrap();
    std::fs::write(
        std::env::temp_dir().join(format!("{prefix}-states.txt")),
        states,
    )
    .unwrap();
}
