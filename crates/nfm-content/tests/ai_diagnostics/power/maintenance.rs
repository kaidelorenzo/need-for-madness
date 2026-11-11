//! Power maintenance through ordinary race inputs, including jump-free controls.
use super::*;

#[derive(Debug, Default)]
struct Sample {
    active: u32,
    power: f64,
    below80: u32,
    below90: u32,
    protected: u32,
    checkpoints: usize,
    damage: i32,
}
fn sample(stage: u8, model: &str, hz: u32) -> Sample {
    let base = RaceOptions {
        stage: stage.to_string(),
        tick_hz: hz,
        bots: 1,
        laps: Some(15),
        cars: vec!["2000tornados".into(), model.into()],
        ai: vec![Profile::advanced_racer()],
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut track = base.track().clone();
    track.grid[0].x = 100_000;
    let def = RaceDefinition::new(track, base.cars().to_vec(), base.seed())
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[Profile::advanced_racer()])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
    let mut sim = Simulation::from_definition(&def);
    let mut sample = Sample::default();
    for _ in 0..hz * 45 {
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[1];
        if car.progress.eliminated_at.is_some() {
            break;
        }
        sample.active += 1;
        sample.power += f64::from(car.physics.power);
        sample.below80 += u32::from(car.physics.power < 98.0 * 0.8);
        sample.below90 += u32::from(car.physics.power < 98.0 * 0.9);
        sample.protected += u32::from(car.physics.xtpower > 0);
    }
    let snapshot = sim.snapshot();
    let car = &snapshot.cars[1];
    sample.checkpoints = usize::from(car.progress.completed_laps) * def.track().checkpoints.len()
        + car.progress.next_checkpoint;
    sample.damage = car.physics.hitmag;
    sample
}

#[test]
fn usable_on_route_jumps_keep_the_normal_racing_cases_above_eighty_percent() {
    // These short, fixed scenarios contain usable jumps. This is not a
    // universal promise for arbitrary tracks, traffic, damage or starting power.
    // The simulation's jump-free control tests the intentional exception.
    for stage in [1, 17] {
        for model in ["2000tornados", "leadoxide"] {
            let result = sample(stage, model, 120);
            assert_eq!(result.active, 120 * 45, "stage={stage} {model}: {result:?}");
            assert_eq!(result.below80, 0, "stage={stage} {model}: {result:?}");
            assert!(
                result.checkpoints >= 4,
                "maintenance must preserve progress: {result:?}"
            );
        }
    }
}

#[test]
#[ignore = "power maintenance at both rates; jump-free gaps are a legitimate exception"]
fn report_power_maintenance() {
    println!(
        "POWER,stage,car,hz,active_seconds,mean_power,below80,below90,protected,checkpoints,damage"
    );
    for hz in [21, 120] {
        for stage in [1, 17] {
            for model in ["2000tornados", "leadoxide"] {
                let s = sample(stage, model, hz);
                let n = f64::from(s.active.max(1));
                println!(
                    "POWER,{stage},{model},{hz},{:.2},{:.2},{:.3},{:.3},{:.3},{},{}",
                    n / f64::from(hz),
                    s.power / n,
                    f64::from(s.below80) / n,
                    f64::from(s.below90) / n,
                    f64::from(s.protected) / n,
                    s.checkpoints,
                    s.damage
                );
            }
        }
    }
}
