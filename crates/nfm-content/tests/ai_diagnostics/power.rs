//! Opportunity and landing-award traces; sparse geometry is not a failed stunt.
use super::*;
#[path = "power/execution.rs"]
mod execution;
#[path = "power/maintenance.rs"]
mod maintenance;
#[path = "power/pack.rs"]
mod pack;
#[path = "power/partial.rs"]
mod partial;
#[path = "power/walls.rs"]
mod walls;

/// Explicit full-physics oracle; default expert drivers use live heuristics.
fn oracle_profile() -> Profile {
    let mut profile = Profile::advanced_racer();
    for controller in &mut profile.controllers {
        if let Controller::Stunts(stunts) = controller {
            stunts.predict_maneuvers = true;
        }
    }
    profile
}

fn partial_sample(hz: u32) -> (vehicle_sample::VehicleSample, usize, u8) {
    let (source, gate, lap) = match hz {
        21 => (
            include_str!("../fixtures/tornado-stage17-partial-21.toml"),
            2,
            0,
        ),
        120 => (
            include_str!("../fixtures/tornado-stage17-partial-120.toml"),
            0,
            1,
        ),
        _ => panic!("no recorded partial takeoff for {hz} Hz"),
    };
    (toml::from_str(source).unwrap(), gate, lap)
}

fn solo(stage: u8, hz: u32, profile: Profile) -> RaceDefinition {
    let base = RaceOptions {
        stage: stage.to_string(),
        tick_hz: hz,
        bots: 1,
        laps: Some(15),
        cars: vec!["2000tornados".into(); 2],
        ai: vec![profile.clone()],
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut track = base.track().clone();
    track.grid[0].x = 100_000;
    RaceDefinition::new(track, base.cars().to_vec(), base.seed())
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
}

#[test]
#[ignore = "jump opportunities and actual landing awards; no power target on jump-free road"]
fn report_tornado_jump_rewards() {
    for hz in [21, 120] {
        let def = solo(17, hz, Profile::advanced_racer());
        let index = nfm_sim::ai::perception::TrackIndex::new(def.track());
        let view = index.view(def.track());
        let mut sim = Simulation::from_definition(&def);
        let mut flight: Option<(u32, f32, f32, f32, f32, u32)> = None;
        let mut no_launch = 0;
        let mut low_samples = 0;
        println!(
            "FLIGHT,hz,start,end,power_before,power_after,height,roll,pitch,stunt_ticks,damage,gate,position"
        );
        for tick in 0..hz * 60 {
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            let c = &state.cars[1];
            let grounded = c.physics.wtouch || c.physics.mtouch;
            if tick % hz == 0 && grounded && c.physics.power < 98.0 * 0.9 {
                low_samples += 1;
                let observations = sim.ai_observations();
                let me = &observations[1];
                let on_leg = view
                    .launches(me, 12000.0, me.position)
                    .into_iter()
                    .filter(|launch| {
                        view.project(launch.exit, me.pose.yaw, &c.progress)
                            .zip(me.route)
                            .is_some_and(|(exit, here)| {
                                exit.distance > here.distance
                                    && exit.distance <= here.distance + here.distance_to_gate
                            })
                    })
                    .count();
                no_launch += usize::from(on_leg == 0);
                println!(
                    "OPPORTUNITY,{hz},{:.1},power={:.1},geometric_on_leg={on_leg},goal={:?}",
                    f64::from(tick) / f64::from(hz),
                    c.physics.power,
                    c.ai.as_ref().unwrap().objective()
                );
            }
            if !grounded && flight.is_none() {
                flight = Some((tick, c.physics.power, 0.0, 0.0, 0.0, 0));
            }
            if let Some((start, power, height, roll, pitch, stunts)) = &mut flight {
                *height = height.max(250.0 - c.body.y);
                *roll = roll.max(c.physics.travxy.abs());
                *pitch = pitch.max(c.physics.travzy.abs());
                *stunts +=
                    u32::from(c.ai.as_ref().unwrap().controller() == Some(ControllerKind::Stunts));
                if grounded && c.physics.trcnt == 10 {
                    println!(
                        "FLIGHT,{hz},{:.3},{:.3},{power:.2},{:.2},{height:.0},{roll:.0},{pitch:.0},{stunts},{},{},[{:.0},{:.0}]",
                        f64::from(*start) / f64::from(hz),
                        f64::from(tick) / f64::from(hz),
                        c.physics.power,
                        c.physics.hitmag,
                        c.progress.next_checkpoint,
                        c.body.x,
                        c.body.z
                    );
                    flight = None;
                }
            }
        }
        println!(
            "OPPORTUNITY_SUMMARY,{hz},low_ground_samples={low_samples},without_geometric_launch={no_launch}"
        );
    }
}

#[test]
#[ignore = "same recorded takeoff with different ordinary stunt repertoires"]
fn report_recorded_tornado_stunt_options() {
    use nfm_sim::ai::config::Maneuver::*;
    let recorded: vehicle_sample::VehicleSample =
        toml::from_str(include_str!("../fixtures/tornado-stage17-takeoff.toml")).unwrap();
    for (name, maneuvers) in [
        ("old_racer", vec![RollLeft, RollRight, BackFlip]),
        ("pitch", vec![FrontFlip, BackFlip]),
        ("tabletop", vec![FrontTabletop, BackTabletop]),
        (
            "all",
            vec![
                RollLeft,
                RollRight,
                BackFlip,
                FrontFlip,
                TabletopLeft,
                TabletopRight,
                FrontTabletop,
                BackTabletop,
            ],
        ),
    ] {
        let mut profile = Profile::advanced_racer();
        for controller in &mut profile.controllers {
            if let Controller::Stunts(stunts) = controller {
                stunts.maneuvers = maneuvers.clone();
            }
        }
        let def = solo(17, recorded.hz, profile);
        let sim = Simulation::from_definition(&def);
        let mut state = sim.snapshot();
        recorded.apply(&mut state, 1);
        state.cars[1].progress.completed_laps = 1;
        state.cars[1].progress.next_checkpoint = 0;
        let cell = ggrs::GameStateCell::default();
        cell.save(0, Some(state), None);
        let mut sim = nfm_sim::rollback::RollbackState::new(sim);
        sim.apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame: 0 }])
            .unwrap();
        let before = sim.snapshot().cars[1].physics.power;
        let mut settled = false;
        for tick in 0..recorded.hz * 6 {
            sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
            }])
            .unwrap();
            let state = sim.snapshot();
            let c = &state.cars[1];
            if c.physics.mtouch && c.physics.trcnt == 10 && !settled {
                println!(
                    "PROBE,{name},time={:.3},power={before:.2}->{:.2},roll={:.1},pitch={:.1},damage={},capsized={},gate={},position=[{:.0},{:.0}]",
                    f64::from(tick) / f64::from(recorded.hz),
                    c.physics.power,
                    c.physics.travxy,
                    c.physics.travzy,
                    c.physics.hitmag,
                    c.physics.capsized,
                    c.progress.next_checkpoint,
                    c.body.x,
                    c.body.z
                );
                settled = true;
            }
        }
        println!("PROBE_END,{name},settled={settled}");
    }
}

#[test]
fn tornado_replenishes_a_recorded_partial_reward_jump_and_keeps_the_checkpoint() {
    use nfm_sim::rollback::{RollbackState, SyncTest};
    let recorded: vehicle_sample::VehicleSample =
        toml::from_str(include_str!("../fixtures/tornado-stage17-takeoff.toml")).unwrap();
    for hz in [21, 120] {
        let def = solo(17, hz, Profile::advanced_racer());
        let mut state = Simulation::from_definition(&def).snapshot();
        recorded.apply(&mut state, 1);
        state.cars[1].progress.completed_laps = 1;
        state.cars[1].progress.next_checkpoint = 0;
        let damage = state.cars[1].physics.hitmag;
        let cell = ggrs::GameStateCell::default();
        cell.save(0, Some(state), None);
        let mut sim = RollbackState::new(Simulation::from_definition(&def));
        let mut replay = SyncTest::new(Simulation::from_definition(&def)).unwrap();
        sim.apply(vec![ggrs::GgrsRequest::LoadGameState {
            cell: cell.clone(),
            frame: 0,
        }])
        .unwrap();
        replay
            .state
            .apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame: 0 }])
            .unwrap();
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
            let c = &state.cars[1];
            if c.physics.mtouch && c.physics.trcnt == 10 {
                assert!(!c.physics.capsized);
                awarded |= c.physics.power >= 98.0 && c.physics.xtpower > 0;
            }
            collected |= c.progress.next_checkpoint != 0;
            assert!(
                c.physics.hitmag - damage <= def.cars()[1].spec().maxmag * 2 / 100,
                "{hz} Hz: power cannot justify an unsafe landing"
            );
            if awarded && collected {
                break;
            }
        }
        assert!(
            awarded,
            "{hz} Hz: the ordinary safe stunt should restore full power"
        );
        assert!(
            collected,
            "{hz} Hz: the resource jump must retain its next checkpoint"
        );
    }
}
