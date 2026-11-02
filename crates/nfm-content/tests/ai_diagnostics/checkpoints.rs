//! Pending-gate plane crossings are observations, never substitutes for race rules.
use super::*;
use nfm_sim::race::Axis;

#[test]
#[ignore = "solo checkpoint approach discovery across cars, stages and tick rates"]
fn report_solo_checkpoint_crossings() {
    for stage in [1, 3, 7, 26] {
        for hz in [21, 120] {
            for model in ["2000tornados", "nimi", "formula7", "leadoxide"] {
                report(stage, hz, model);
            }
        }
    }
}

fn report(stage: u8, hz: u32, model: &str) {
    let definition = solo_definition(stage, hz, model);
    let mut sim = Simulation::from_definition(&definition);
    let mut plane_crossings = 0;
    let mut gates = 0;
    for tick in 1..=hz * 35 {
        let before = sim.snapshot();
        sim.step([Input::NEUTRAL]);
        let after = sim.snapshot();
        let (a, b) = (&before.cars[1], &after.cars[1]);
        let collected = a.progress.next_checkpoint != b.progress.next_checkpoint
            || a.progress.completed_laps != b.progress.completed_laps;
        gates += usize::from(collected);
        let gate = &definition.track().checkpoints[a.progress.next_checkpoint];
        let coordinate = |car: &CarSnapshot| match gate.axis {
            Axis::X => f64::from(car.body.x) - f64::from(gate.x),
            Axis::Z => f64::from(car.body.z) - f64::from(gate.z),
        };
        let (from, to) = (coordinate(a), coordinate(b));
        if !collected && ((from < 0.0 && to >= 0.0) || (from > 0.0 && to <= 0.0)) {
            plane_crossings += 1;
            println!(
                "GATE_PLANE,{stage},{hz},{model},{tick},{:.3},{},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:?},{:?}",
                f64::from(tick) / f64::from(hz),
                a.progress.next_checkpoint,
                a.body.x,
                a.body.y,
                a.body.z,
                a.body.xz,
                a.physics.speed,
                a.physics.power,
                a.physics.scx.into_iter().map(f64::from).sum::<f64>() / 4.0,
                a.physics.scz.into_iter().map(f64::from).sum::<f64>() / 4.0,
                b.ai.as_ref().unwrap().controller(),
                b.ai.as_ref().unwrap().goal()
            );
        }
        if b.progress.completed_laps > 0 || b.progress.eliminated_at.is_some() {
            break;
        }
    }
    let result = sim.snapshot();
    println!(
        "GATE_SUMMARY,{stage},{hz},{model},gates={gates},uncollected_plane_crossings={plane_crossings},lap={},checkpoint={}",
        result.cars[1].progress.completed_laps, result.cars[1].progress.next_checkpoint
    );
}

fn solo_definition(stage: u8, hz: u32, model: &str) -> RaceDefinition {
    let base = RaceOptions {
        stage: stage.to_string(),
        tick_hz: hz,
        bots: 1,
        cars: vec!["2000tornados".into(), model.into()],
        ai: vec![Profile::advanced_racer()],
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut track = base.track().clone();
    track.grid[0].x = 1_000_000;
    RaceDefinition::new(track, base.cars().to_vec(), base.seed())
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[Profile::advanced_racer()])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
}

#[test]
#[ignore = "first Stage 7 gate approach with actual goal, route and controller memory"]
fn report_stage_seven_first_gate() {
    for hz in [21, 120] {
        for model in ["2000tornados", "formula7", "nimi", "leadoxide"] {
            let definition = solo_definition(7, hz, model);
            let mut sim = Simulation::from_definition(&definition);
            for tick in 1..=hz * 14 {
                sim.step([Input::NEUTRAL]);
                let state = sim.snapshot();
                let car = &state.cars[1];
                if tick % (hz / 5).max(1) == 0 && tick >= hz * 3 {
                    println!(
                        "GATE_APPROACH,{hz},{model},{tick},{:.3},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{},{:?},{:?}",
                        f64::from(tick) / f64::from(hz),
                        car.body.x,
                        car.body.y,
                        car.body.z,
                        car.body.xz,
                        car.physics.speed,
                        car.physics.power,
                        car.progress.next_checkpoint,
                        sim.ai_plans()[0].1,
                        car.ai
                    );
                }
                if car.progress.next_checkpoint != 0 {
                    break;
                }
            }
        }
    }
}
