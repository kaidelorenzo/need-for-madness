//! Narrow real-input repair timeline; full state stays in a temporary artifact.
use super::*;
use std::fmt::Write;

#[test]
#[ignore = "trace the low-power moving repair approach with the selected physics model"]
fn report_moving_low_power_repair() {
    let mut csv = String::from(
        "hz,tick,x,y,z,yaw,pitch,speed,power,damage,contact,goal,controller,input,repairs,flight\n",
    );
    let mut states = String::new();
    for hz in [21, 120] {
        let mut sim = scenario(hz, true);
        let mut saved = sim.snapshot();
        saved.cars[1].physics.power = 40.0;
        saved.cars[1].physics.speed = 160.0;
        saved.cars[1].physics.scz.fill(160.0);
        sim.restore(&saved);
        let mut previous = None;
        for tick in 1..=hz * 10 {
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            let c = &state.cars[1];
            let ai = c.ai.as_ref().unwrap();
            let input = sim.last_inputs()[1].bits();
            writeln!(
                csv,
                "{hz},{tick},{},{},{},{},{},{},{},{},{},{:?},{:?},{input},{},{}",
                c.body.x,
                c.body.y,
                c.body.z,
                c.body.xz,
                c.physics.pzy,
                c.physics.speed,
                c.physics.power,
                c.physics.hitmag,
                c.physics.wtouch,
                ai.goal(),
                ai.controller(),
                c.progress.repair.repairs,
                ai.planned_flight().is_some()
            )
            .unwrap();
            let key = (
                ai.goal(),
                ai.controller(),
                c.physics.wtouch,
                c.progress.repair.repairs,
            );
            if previous != Some(key) || tick.is_multiple_of(hz / 5) {
                writeln!(
                    states,
                    "hz={hz} tick={tick} pos=[{:.1},{:.1},{:.1}] input={input} {ai:?}",
                    c.body.x, c.body.y, c.body.z
                )
                .unwrap();
            }
            previous = Some(key);
        }
        let state = sim.snapshot();
        println!(
            "REPAIR hz={hz} repairs={} power={} pos=[{},{},{}]",
            state.cars[1].progress.repair.repairs,
            state.cars[1].physics.power,
            state.cars[1].body.x,
            state.cars[1].body.y,
            state.cars[1].body.z
        );
    }
    std::fs::write(std::env::temp_dir().join("nfm-moving-repair.csv"), csv).unwrap();
    std::fs::write(
        std::env::temp_dir().join("nfm-moving-repair-states.txt"),
        states,
    )
    .unwrap();
}

#[test]
fn a_nearby_repair_runway_is_claimed_before_its_distant_crest() {
    for hz in [21, 120] {
        let mut sim = scenario(hz, true);
        let mut start = sim.snapshot();
        start.cars[1].physics.power = 40.0;
        start.cars[1].physics.speed = 160.0;
        start.cars[1].physics.scz.fill(160.0);
        sim.restore(&start);
        sim.step([Input::NEUTRAL]);
        assert_eq!(
            sim.snapshot().cars[1].ai.as_ref().unwrap().goal(),
            Some(GoalKind::Repair(0)),
            "the launch entry is within the opportunity radius; waiting for its crest wastes the alignment distance at {hz} Hz"
        );
    }
}
