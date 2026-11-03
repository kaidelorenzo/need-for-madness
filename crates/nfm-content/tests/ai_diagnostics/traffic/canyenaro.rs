//! Reproduce the mixed-role final-gate approach before isolating its causes.
use super::*;

#[test]
#[ignore = "Canyenaro final-gate approach chronology and isolated continuation"]
fn report_final_gate_approach() {
    let hz = 120;
    let def = stage_one(hz)
        .with_ai_profiles(&nfm_content::ai::TrackAi::default().profiles(6))
        .unwrap();
    let mut sim = Simulation::from_definition(&def);
    let mut captured = None;
    for tick in 0..hz * 32 {
        sim.step([Input::NEUTRAL]);
        let state = sim.snapshot();
        let c = &state.cars[2];
        if captured.is_none()
            && c.progress.next_checkpoint == 1
            && c.body.z < 3000.0
            && c.body.x < -4550.0
        {
            captured = Some(state.clone());
            println!(
                "CANY_CAPTURE tick={} pos=[{:.0},{:.0}] yaw={:.1} speed={:.1}",
                state.frame, c.body.x, c.body.z, c.body.xz, c.physics.speed
            );
        }
        if c.progress.completed_laps > 0 {
            println!(
                "CANY_LAP tick={} seconds={:.3}",
                state.frame,
                f64::from(state.frame) / f64::from(hz)
            );
            break;
        }
        if tick % (hz / 2) == 0 && c.progress.next_checkpoint == 1 {
            println!(
                "CANY_TRACE tick={} lap={} pos=[{:.0},{:.0}] yaw={:.1} speed={:.1} velocity=[{:.0},{:.0}] power={:.1} damage={} wall={} goal={:?} attitude=[{:.1},{:.1}] contact=[{},{}] observed_yaw={:.1} plan={:?}",
                state.frame,
                c.progress.completed_laps,
                c.body.x,
                c.body.z,
                c.body.xz,
                c.physics.speed,
                c.physics.motion_velocity()[0],
                c.physics.motion_velocity()[2],
                c.physics.power,
                c.physics.hitmag,
                c.touching_wall(),
                c.ai.as_ref().unwrap().goal(),
                c.physics.pxy,
                c.physics.pzy,
                c.physics.wtouch,
                c.physics.mtouch,
                sim.ai_observations()[2].pose.yaw,
                sim.ai_plans().get(1)
            );
        }
    }
    let mut start = captured.expect("approaching final turn");
    isolate(&mut start, 2);
    let mut sim = restored(&def, start);
    for tick in 0..hz * 15 {
        advance(&mut sim);
        let state = sim.snapshot();
        let c = &state.cars[2];
        if tick % hz == 0 {
            println!(
                "CANY_ISOLATED tick={} lap={} gate={} pos=[{:.0},{:.0}] yaw={:.1} speed={:.1} goal={:?}",
                state.frame,
                c.progress.completed_laps,
                c.progress.next_checkpoint,
                c.body.x,
                c.body.z,
                c.body.xz,
                c.physics.speed,
                c.ai.as_ref().unwrap().goal()
            );
        }
        if c.progress.completed_laps > 0 {
            break;
        }
    }
}

#[test]
fn recorded_reverse_landing_rejoins_and_collects_the_final_gate() {
    use nfm_sim::rollback::SyncTest;
    let recorded: vehicle_sample::VehicleSample = toml::from_str(include_str!(
        "../../fixtures/canyenaro-stage1-reverse-landing.toml"
    ))
    .unwrap();
    for hz in [21, 120] {
        let def = stage_one(hz)
            .with_ai_profiles(&nfm_content::ai::TrackAi::default().profiles(6))
            .unwrap();
        let mut start = Simulation::from_definition(&def).snapshot();
        recorded.apply(&mut start, 2);
        start.cars[2].progress.next_checkpoint = 1;
        isolate(&mut start, 2);
        let mut sim = restored(&def, start.clone());
        let mut replay = SyncTest::new(Simulation::from_definition(&def)).unwrap();
        load(&mut replay.state, start);
        let mut collected = None;
        for tick in 1..=hz * 8 {
            advance(&mut sim);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            if state.cars[2].progress.completed_laps > 0 {
                collected = Some(tick);
                break;
            }
        }
        assert!(
            collected.is_some(),
            "{hz} Hz: reverse touchdown must continue through the final gate"
        );
        println!(
            "CANY_REJOIN hz={hz} seconds={:.3}",
            f64::from(collected.unwrap()) / f64::from(hz)
        );
    }
}
