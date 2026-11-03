//! Fixed physical takeoffs; each policy starts with fresh AI, clocks and RNG.
use super::*;
use nfm_sim::{race::Snapshot, rollback::RollbackState};

fn run(hz: u32, start: Snapshot, profile: Profile, name: &str) {
    let definition = solo(17, hz, profile);
    let damage = start.cars[1].physics.hitmag;
    let frame = i32::try_from(start.frame).unwrap();
    let cell = ggrs::GameStateCell::default();
    cell.save(frame, Some(start), None);
    let mut sim = RollbackState::new(Simulation::from_definition(&definition));
    sim.apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame }])
        .unwrap();
    let mut award = false;
    let mut peak = [0.0_f32; 2];
    for tick in 0..hz * 8 {
        sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
            inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
        }])
        .unwrap();
        let state = sim.snapshot();
        let c = &state.cars[1];
        peak[0] = peak[0].max(c.physics.travxy.abs());
        peak[1] = peak[1].max(c.physics.travzy.abs());
        if tick % (hz / 5).max(1) == 0 && !award {
            println!(
                "PARTIAL_STEP,{hz},{name},{tick},pos=[{:.0},{:.0},{:.0}],angles=[{:.0},{:.0}],channels=[{:.1},{:.1},{:.1},{:.1}],support={},goal={:?},controller={:?}",
                c.body.x,
                c.body.y,
                c.body.z,
                c.physics.pxy,
                c.physics.pzy,
                c.physics.lcomp,
                c.physics.rcomp,
                c.physics.ucomp,
                c.physics.dcomp,
                c.physics.mtouch,
                c.ai.as_ref().unwrap().goal(),
                c.ai.as_ref().unwrap().controller()
            );
        }
        if c.physics.mtouch && c.physics.trcnt == 10 && !award {
            println!(
                "PARTIAL_RESULT,{hz},{name},time={:.3},power={:.2},protection={},damage={},rotation={peak:?},gate={},capsized={}",
                f64::from(tick) / f64::from(hz),
                c.physics.power,
                c.physics.xtpower,
                c.physics.hitmag - damage,
                c.progress.next_checkpoint,
                c.physics.capsized
            );
            award = true;
        }
    }
    println!(
        "PARTIAL_END,{hz},{name},awarded={award},gate={}",
        sim.snapshot().cars[1].progress.next_checkpoint
    );
}

#[test]
#[ignore = "repertoire comparisons from the same recorded physical takeoff"]
fn report_partial_jump_limits() {
    for hz in [21, 120] {
        let mut launch =
            Simulation::from_definition(&solo(17, hz, Profile::advanced_racer())).snapshot();
        let (source, gate, lap) = if hz == 21 {
            (
                include_str!("../../fixtures/tornado-stage17-partial-21.toml"),
                2,
                0,
            )
        } else {
            (
                include_str!("../../fixtures/tornado-stage17-partial-120.toml"),
                0,
                1,
            )
        };
        let recorded: vehicle_sample::VehicleSample = toml::from_str(source).unwrap();
        recorded.apply(&mut launch, 1);
        launch.cars[1].progress.next_checkpoint = gate;
        launch.cars[1].progress.completed_laps = lap;
        println!(
            "PARTIAL_CAPTURE,{hz},power={:.2}",
            launch.cars[1].physics.power
        );
        for name in [
            "default",
            "pitch_tabletops_only",
            "without_lateral_tabletops",
        ] {
            let mut profile = Profile::advanced_racer();
            for controller in &mut profile.controllers {
                if let Controller::Stunts(stunts) = controller {
                    if name == "pitch_tabletops_only" {
                        stunts.maneuvers.retain(|m| {
                            matches!(
                                m,
                                nfm_sim::ai::config::Maneuver::FrontTabletop
                                    | nfm_sim::ai::config::Maneuver::BackTabletop
                            )
                        });
                    } else if name == "without_lateral_tabletops" {
                        stunts.maneuvers.retain(|m| {
                            !matches!(
                                m,
                                nfm_sim::ai::config::Maneuver::TabletopLeft
                                    | nfm_sim::ai::config::Maneuver::TabletopRight
                            )
                        });
                    }
                }
            }
            run(hz, launch.clone(), profile, name);
        }
    }
}

#[test]
fn full_repertoire_nimi_keeps_the_first_checkpoint_after_its_run_up() {
    for hz in [21, 120] {
        let mut profile = Profile::advanced_racer();
        for controller in &mut profile.controllers {
            if let Controller::Stunts(stunts) = controller {
                use nfm_sim::ai::config::Maneuver::*;
                stunts.maneuvers = vec![
                    RollLeft,
                    RollRight,
                    BackFlip,
                    FrontFlip,
                    FrontTabletop,
                    BackTabletop,
                    TabletopLeft,
                    TabletopRight,
                ];
            }
        }
        let base = RaceOptions {
            stage: "7".into(),
            bots: 1,
            tick_hz: hz,
            cars: vec!["2000tornados".into(), "nimi".into()],
            ai: vec![profile.clone()],
            ..Default::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let mut track = base.track().clone();
        track.grid[0].x = 1_000_000;
        let def = RaceDefinition::new(track, base.cars().to_vec(), base.seed())
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[profile])
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&def);
        let mut replay =
            nfm_sim::rollback::SyncTest::new(Simulation::from_definition(&def)).unwrap();
        let gate = f64::from(def.track().checkpoints[0].z);
        let mut collected = false;
        for tick in 0..hz * 20 {
            let previous = sim.snapshot().cars[1].body.z;
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let c = &state.cars[1];
            if c.progress.next_checkpoint != 0 {
                collected = true;
                break;
            }
            assert!(
                f64::from(previous) >= gate || f64::from(c.body.z) < gate,
                "{hz} Hz tick={tick}: bypassed first gate at x={} y={} z={}",
                c.body.x,
                c.body.y,
                c.body.z
            );
        }
        assert!(
            collected,
            "{hz} Hz: full repertoire must preserve the first checkpoint"
        );
    }
}

#[test]
fn partial_jumps_reach_power_to_the_max_without_abandoning_the_checkpoint() {
    use nfm_sim::rollback::SyncTest;
    for (hz, source, gate, lap) in [
        (
            21,
            include_str!("../../fixtures/tornado-stage17-partial-21.toml"),
            2,
            0,
        ),
        (
            120,
            include_str!("../../fixtures/tornado-stage17-partial-120.toml"),
            0,
            1,
        ),
    ] {
        let recorded: vehicle_sample::VehicleSample = toml::from_str(source).unwrap();
        let def = solo(17, hz, Profile::advanced_racer());
        let mut state = Simulation::from_definition(&def).snapshot();
        recorded.apply(&mut state, 1);
        state.cars[1].progress.next_checkpoint = gate;
        state.cars[1].progress.completed_laps = lap;
        let damage = state.cars[1].physics.hitmag;
        let cell = ggrs::GameStateCell::default();
        cell.save(0, Some(state), None);
        let mut sim = RollbackState::new(Simulation::from_definition(&def));
        let mut replay = SyncTest::new(Simulation::from_definition(&def)).unwrap();
        for simulation in [&mut sim, &mut replay.state] {
            simulation
                .apply(vec![ggrs::GgrsRequest::LoadGameState {
                    cell: cell.clone(),
                    frame: 0,
                }])
                .unwrap();
        }
        let mut awarded = false;
        let mut collected = false;
        for _ in 0..hz * 8 {
            sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
            }])
            .unwrap();
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let car = &state.cars[1];
            if car.physics.mtouch && car.physics.trcnt == 10 && !awarded {
                assert!(!car.physics.capsized, "{hz} Hz: overturned landing");
                assert!(
                    car.physics.power >= 98.0 && car.physics.xtpower > 0,
                    "{hz} Hz {}: partial award {}, countdown {}",
                    recorded.provenance(),
                    car.physics.power,
                    car.physics.xtpower
                );
                awarded = true;
            }
            assert!(
                car.physics.hitmag - damage <= def.cars()[1].spec().maxmag * 2 / 100,
                "{hz} Hz: power cannot justify an unsafe landing"
            );
            collected |= car.progress.next_checkpoint != gate;
            if awarded && collected {
                break;
            }
        }
        assert!(
            awarded && collected,
            "{hz} Hz: must earn the countdown and collect the required checkpoint"
        );
    }
}
