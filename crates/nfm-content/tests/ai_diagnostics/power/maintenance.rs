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
    laps: u8,
    damage: i32,
}
pub(super) fn definition(stage: u8, model: &str, hz: u32) -> RaceDefinition {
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
    RaceDefinition::new(track, base.cars().to_vec(), base.seed())
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[Profile::advanced_racer()])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
}
fn sample(stage: u8, model: &str, hz: u32) -> Sample {
    sample_until(stage, model, hz, 45, |_| false)
}
fn sample_until(
    stage: u8,
    model: &str,
    hz: u32,
    max_seconds: u32,
    finished: impl Fn(&CarSnapshot) -> bool,
) -> Sample {
    let def = definition(stage, model, hz);
    let mut sim = Simulation::from_definition(&def);
    let mut sample = Sample::default();
    for _ in 0..hz * max_seconds {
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
        if finished(car) {
            break;
        }
    }
    let snapshot = sim.snapshot();
    let car = &snapshot.cars[1];
    sample.checkpoints = usize::from(car.progress.completed_laps) * def.track().checkpoints.len()
        + car.progress.next_checkpoint;
    sample.laps = car.progress.completed_laps;
    sample.damage = car.physics.hitmag;
    sample
}

#[test]
#[ignore = "lap power exposure and progress; power alone does not establish good racing"]
fn report_on_route_lap_power() {
    // Keep power, pace, completion and damage together. Deliberate contact or
    // finishing sooner can be worth spending power; low exposure alone does
    // not prove good play. Controlled resource execution has separate tests.
    for (hz, stage, model) in [
        (21, 1, "2000tornados"),
        (21, 1, "leadoxide"),
        (21, 17, "2000tornados"),
        (21, 17, "leadoxide"),
        (120, 1, "2000tornados"),
        (120, 1, "leadoxide"),
        (120, 17, "2000tornados"),
        (120, 17, "leadoxide"),
    ] {
        let result = sample_until(stage, model, hz, 90, |car| car.progress.completed_laps > 0);
        println!(
            "LAP_POWER stage={stage} car={model} hz={hz} seconds={} mean_power={} below80_seconds={} below90_seconds={} protected_seconds={} checkpoints={} laps={} damage={}",
            f64::from(result.active) / f64::from(hz),
            result.power / f64::from(result.active.max(1)),
            f64::from(result.below80) / f64::from(hz),
            f64::from(result.below90) / f64::from(hz),
            f64::from(result.protected) / f64::from(hz),
            result.checkpoints,
            result.laps,
            result.damage
        );
    }
}

#[test]
fn a_banked_refill_releases_the_selected_runway_through_rollback() {
    let hz = 120;
    let def = definition(17, "leadoxide", hz);
    let captured: vehicle_sample::VehicleSample =
        toml::from_str(include_str!("../../fixtures/lead-garden-runup-21.toml")).unwrap();
    let mut initial = Simulation::from_definition(&def).snapshot();
    captured.apply(&mut initial, 1);
    let car = &mut initial.cars[1];
    car.progress.next_checkpoint = 3;
    // A real landing can still be settling while the next runway is selected.
    // Establish that overlap explicitly, independently of the preceding lap.
    car.physics.power = 85.0;
    car.physics.xtpower = 0;
    car.physics.trcnt = 1;
    // A long completed roll earns the source's extended protection award.
    // This leaves no immediate power task at the next planning update.
    car.physics.travxy = 4000.0;
    car.physics.hitmag = 0;
    let mut sim = crate::traffic::restored(&def, initial.clone());
    let mut replay = nfm_sim::rollback::SyncTest::new(Simulation::from_definition(&def)).unwrap();
    replay.state = crate::traffic::restored(&def, initial);
    let mut previous_reserve = 0;
    let mut reserved = false;
    let start = (0..hz * 3)
        .find_map(|_| {
            crate::traffic::advance(&mut sim);
            replay.step([Input::NEUTRAL]).unwrap();
            let snapshot = sim.snapshot();
            assert_eq!(snapshot, replay.snapshot());
            let car = &snapshot.cars[1];
            reserved |= car.physics.stunt_progress().pending
                && matches!(
                    car.ai.as_ref().unwrap().objective(),
                    Some(GoalKind::Power(_))
                );
            let banked = car.physics.xtpower > previous_reserve;
            previous_reserve = car.physics.xtpower;
            banked.then_some(snapshot)
        })
        .expect("bank the staged landing reward before reaching the next ramp");
    assert!(
        reserved,
        "reserve the next runway before banking the preceding award"
    );
    assert_eq!(start.cars[1].physics.power, 98.0);
    assert_eq!(start.cars[1].physics.xtpower, 200);
    let released = (0..hz).any(|tick| {
        crate::traffic::advance(&mut sim);
        replay.step([Input::NEUTRAL]).unwrap();
        let snapshot = sim.snapshot();
        assert_eq!(snapshot, replay.snapshot(), "release tick={tick}");
        let car = &snapshot.cars[1];
        assert_eq!(car.physics.hitmag, 0);
        car.ai.as_ref().unwrap().objective() == Some(GoalKind::Race)
    });
    assert!(
        released,
        "banking a sufficient award releases the selected runway"
    );
    // PowerMemory's component test verifies that release removes the reserved
    // jump from `attempted`; the recorded-run-up test verifies physical execution.
    assert!(replay.state.rollbacks > 0);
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

#[test]
#[ignore = "flight chronology: actual launches, controls, rotations and banked awards"]
fn report_power_flights() {
    for hz in [21, 120] {
        for stage in [1, 17] {
            for model in ["2000tornados", "leadoxide"] {
                let def = definition(stage, model, hz);
                let mut sim = Simulation::from_definition(&def);
                let mut flight = None;
                let mut max_rotation = [0.0_f32; 2];
                let mut peak = 0.0_f32;
                let mut controls = 0;
                let mut previous = sim.snapshot();
                for tick in 0..hz * 45 {
                    sim.step([Input::NEUTRAL]);
                    let snapshot = sim.snapshot();
                    let car = &snapshot.cars[1];
                    let grounded = car.physics.wtouch || car.physics.mtouch;
                    let award = car.physics.power > previous.cars[1].physics.power
                        || car.physics.xtpower > previous.cars[1].physics.xtpower;
                    if !grounded && flight.is_none() {
                        flight = Some((tick, car.physics.power, car.world_pose().position));
                        max_rotation = [0.0; 2];
                        peak = 0.0;
                        controls = 0;
                    }
                    if flight.is_some() {
                        let progress = car.physics.stunt_progress();
                        for (peak, angle) in max_rotation.iter_mut().zip(progress.rotation) {
                            *peak = peak.max(angle.abs());
                        }
                        peak = peak.max(car.world_pose().position[1]);
                        controls += u32::from(
                            car.ai.as_ref().unwrap().controller() == Some(ControllerKind::Stunts),
                        );
                    }
                    if award || (flight.is_some() && grounded && car.physics.trcnt == 10) {
                        println!(
                            "FLIGHT hz={hz} stage={stage} model={model} tick={tick} flight={flight:?} power={:.3} reserve={} award={award} rotations={max_rotation:?} peak={peak:.1} controlled={controls} pos={:?} damage={} stunt={:?} goal={:?}",
                            car.physics.power,
                            car.physics.xtpower,
                            car.world_pose().position,
                            car.physics.hitmag,
                            previous.cars[1].physics.stunt_progress(),
                            car.ai.as_ref().unwrap().objective()
                        );
                        flight = None;
                    }
                    if tick % hz == 0 && car.physics.power < 98.0 * 0.8 {
                        println!(
                            "LOW hz={hz} stage={stage} model={model} tick={tick} power={:.3} pos={:?} grounded={grounded} goal={:?}",
                            car.physics.power,
                            car.world_pose().position,
                            car.ai.as_ref().unwrap().objective()
                        );
                    }
                    previous = snapshot;
                }
            }
        }
    }
}

#[test]
fn an_earned_refill_is_landed_instead_of_starting_a_partial_navigation_roll() {
    for hz in [21, 120] {
        assert_second_leg_refill(hz);
    }
}

fn assert_second_leg_refill(hz: u32) {
    let def = definition(1, "leadoxide", hz);
    let mut sim = Simulation::from_definition(&def);
    let mut replay = nfm_sim::rollback::SyncTest::new(Simulation::from_definition(&def)).unwrap();
    let mut earned = None;
    let mut takeoff = None;
    // Find the actual earned reward on the return leg. Earlier physics changes
    // can legitimately move takeoff by a few ticks; a fixed timestamp does not
    // establish that this test has reached its banking decision.
    for _ in 0..hz * 20 {
        sim.step([Input::NEUTRAL]);
        replay.step([Input::NEUTRAL]).unwrap();
        let snapshot = sim.snapshot();
        assert_eq!(snapshot, replay.snapshot());
        let car = &snapshot.cars[1];
        if car.progress.completed_laps > 0 {
            break;
        }
        if car.progress.next_checkpoint == 1 && !car.physics.wtouch && !car.physics.mtouch {
            takeoff.get_or_insert(snapshot.frame);
            if car.physics.power + car.physics.stunt_progress().pending_power() > 98.0 {
                earned = Some(snapshot);
                break;
            }
        }
    }
    let earned = earned.expect("earn a max-power refill while airborne on the second leg");
    // Keep the original five-second landing budget from actual takeoff,
    // rather than granting another five seconds after earning the reward.
    let remaining = (hz * 5)
        .checked_sub(earned.frame - takeoff.unwrap())
        .expect("earn the refill within the original flight budget");
    let mut awarded = false;
    for tick in 0..remaining {
        sim.step([Input::NEUTRAL]);
        replay.step([Input::NEUTRAL]).unwrap();
        let snapshot = sim.snapshot();
        assert_eq!(snapshot, replay.snapshot(), "second jump tick={tick}");
        let car = &snapshot.cars[1];
        if car.physics.xtpower > earned.cars[1].physics.xtpower {
            assert_eq!(car.physics.power, 98.0);
            assert_eq!(car.physics.hitmag, earned.cars[1].physics.hitmag);
            assert!(!car.physics.capsized);
            awarded = true;
            break;
        }
        assert!(
            car.physics.stunt_progress().pending,
            "the earned stunt ended without banking; a later jump cannot satisfy this check"
        );
    }
    assert!(
        awarded,
        "bank the actual second-jump reward, not a later jump"
    );
    assert!(replay.state.rollbacks > 0);
}

#[test]
#[ignore = "Garden run-up: selected ramp, obstacle routing and physical lane crossing"]
fn report_garden_run_up() {
    let def = definition(17, "leadoxide", 21);
    let mut sim = Simulation::from_definition(&def);
    for tick in 0..630 {
        sim.step([Input::NEUTRAL]);
        if tick < 550 {
            continue;
        }
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[1];
        println!(
            "RUNUP21 tick={tick} pos={:?} yaw={} speed={} ai={:?}",
            car.world_pose().position,
            car.world_pose().yaw,
            car.physics.speed,
            car.ai
        );
    }
}

#[test]
fn recorded_garden_run_up_takes_the_ramp_and_banks_power_through_rollback() {
    let captured: vehicle_sample::VehicleSample =
        toml::from_str(include_str!("../../fixtures/lead-garden-runup-21.toml")).unwrap();
    let def = definition(17, "leadoxide", captured.hz);
    let sim = Simulation::from_definition(&def);
    let mut start = sim.snapshot();
    captured.apply(&mut start, 1);
    start.cars[1].progress.next_checkpoint = 3;
    let mut sim = crate::traffic::restored(&def, start.clone());
    let mut replay = nfm_sim::rollback::SyncTest::new(Simulation::from_definition(&def)).unwrap();
    replay.state = crate::traffic::restored(&def, start.clone());
    let mut took_off = false;
    let mut renewed = false;
    for tick in 0..captured.hz * 8 {
        crate::traffic::advance(&mut sim);
        replay.step([Input::NEUTRAL]).unwrap();
        let snapshot = sim.snapshot();
        assert_eq!(
            snapshot,
            replay.snapshot(),
            "{} tick={tick}",
            captured.provenance()
        );
        let car = &snapshot.cars[1];
        let position = car.world_pose().position;
        took_off |= position[0] > -18500.0
            && position[0] < -16000.0
            && !car.physics.wtouch
            && !car.physics.mtouch;
        if took_off && car.physics.xtpower > start.cars[1].physics.xtpower {
            assert_eq!(car.physics.power, 98.0);
            renewed = true;
            break;
        }
    }
    assert!(
        took_off && renewed,
        "take the selected short ramp and bank its real award: {:?}",
        sim.snapshot().cars[1]
    );
    assert!(replay.state.rollbacks > 0);
}

#[test]
#[ignore = "Garden damage attribution by motion phase; no handling or reward targets"]
fn report_garden_damage_phases() {
    for hz in [21, 120] {
        for model in ["2000tornados", "leadoxide"] {
            let def = definition(17, model, hz);
            let index = nfm_sim::ai::perception::TrackIndex::new(def.track());
            let mut sim = Simulation::from_definition(&def);
            let mut previous = sim.snapshot();
            let mut last_contact = 0;
            for tick in 0..hz * 45 {
                sim.step([Input::NEUTRAL]);
                let snapshot = sim.snapshot();
                let car = &snapshot.cars[1];
                let before = &previous.cars[1];
                let grounded = car.physics.wtouch || car.physics.mtouch;
                let was_grounded = before.physics.wtouch || before.physics.mtouch;
                let damage = car.physics.hitmag - before.physics.hitmag;
                if grounded {
                    last_contact = tick;
                }
                if damage > 0 {
                    let phase = match (was_grounded, grounded) {
                        (true, true) => "supported",
                        (true, false) => "takeoff",
                        (false, true) => "touchdown",
                        (false, false) => "unsupported",
                    };
                    // Cached AI observations still describe this tick's start.
                    // Read completed physics without advancing the forecast.
                    let forecast = sim.forecast(nfm_sim::race::PlayerId(1)).unwrap();
                    let physics = forecast.dynamics();
                    let position = forecast.position();
                    // Inspection window only; not a collision or AI safety margin.
                    let nearby: Vec<_> = def
                        .track()
                        .trackers
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| {
                            (f64::from(t.x) - f64::from(position[0])).abs()
                                < f64::from(t.radx) + 300.0
                                && (-f64::from(t.z) - f64::from(position[2])).abs()
                                    < f64::from(t.radz) + 300.0
                        })
                        .collect();
                    println!(
                        "DAMAGE_GEOMETRY hz={hz} model={model} tick={tick} below={:?} nearby={nearby:?}",
                        index.view(def.track()).surface_below(position)
                    );
                    println!(
                        "DAMAGE_PHASE hz={hz} model={model} tick={tick} delta={damage} total={} phase={phase} wall={} since_contact={} pos={:?} attitude={:?} rate={:?} velocity={:?} previous_attitude={:?} previous_controller={:?} previous_objective={:?} stunt={:?}",
                        car.physics.hitmag,
                        forecast.wall_contact(),
                        tick - last_contact,
                        car.world_pose().position,
                        [-physics.pxy, physics.pzy],
                        [physics.lcomp - physics.rcomp, physics.dcomp - physics.ucomp],
                        nfm_sim::world::velocity(physics.motion_velocity()),
                        [-before.physics.pxy, before.physics.pzy],
                        before.ai.as_ref().unwrap().controller(),
                        before.ai.as_ref().unwrap().objective(),
                        before.physics.stunt_progress()
                    );
                }
                previous = snapshot;
            }
        }
    }
}

#[test]
#[ignore = "power exposure by actual route leg; no wall-clock pace target"]
fn report_power_exposure_by_leg() {
    for (hz, model) in [
        (21, "2000tornados"),
        (21, "leadoxide"),
        (120, "2000tornados"),
        (120, "leadoxide"),
    ] {
        let def = definition(17, model, hz);
        let index = nfm_sim::ai::perception::TrackIndex::new(def.track());
        let view = index.view(def.track());
        let mut sim = Simulation::from_definition(&def);
        let mut previous = sim.snapshot();
        for tick in 0..hz * 45 {
            sim.step([Input::NEUTRAL]);
            let before = &previous.cars[1];
            let me = &sim.ai_observations()[1];
            if before.physics.power < 98.0 * 0.8 && tick % hz == 0 {
                let ahead: Vec<_> = view
                    .launches(me, 20000.0, me.position)
                    .into_iter()
                    .filter(|launch| {
                        view.project(launch.exit, me.pose.yaw, &before.progress)
                            .zip(me.route)
                            .is_some_and(|(exit, here)| {
                                exit.distance > here.distance
                                    && exit.distance <= here.distance + here.distance_to_gate
                            })
                    })
                    .map(|launch| launch.exit)
                    .collect();
                println!(
                    "LOW_LEG hz={hz} model={model} tick={tick} power={} lap={} gate={} pos={:?} ground={} goal={:?} geometric_ahead={ahead:?}",
                    before.physics.power,
                    before.progress.completed_laps,
                    before.progress.next_checkpoint,
                    before.world_pose().position,
                    before.physics.mtouch,
                    before.ai.as_ref().unwrap().objective()
                );
            }
            previous = sim.snapshot();
        }
    }
}

#[test]
#[ignore = "trace actual flight starts, pending refill and banked max-power awards"]
fn report_earned_refill_timeline() {
    use std::fmt::Write;
    for (hz, stage, model) in [
        (21, 1, "leadoxide"),
        (21, 17, "leadoxide"),
        (120, 17, "leadoxide"),
        (120, 17, "2000tornados"),
        (21, 17, "2000tornados"),
    ] {
        let def = definition(stage, model, hz);
        let mut sim = Simulation::from_definition(&def);
        let mut csv = String::from(
            "tick,x,y,z,pitch,roll,power,reserve,pending,grounded,trcnt,input,controller,damage,next_checkpoint,lap,goal,objective\n",
        );
        let mut states = String::new();
        let mut previous = (true, false, 0, None, None, None);
        for tick in 1..=hz * 45 {
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            let c = &state.cars[1];
            let p = &c.physics;
            let ai = c.ai.as_ref().unwrap();
            let pending = p.stunt_progress().pending_power();
            let grounded = p.wtouch || p.mtouch;
            let full = p.power + pending >= 98.0;
            writeln!(
                csv,
                "{tick},{},{},{},{},{},{},{},{pending},{grounded},{},{},{:?},{},{},{},{:?},{:?}",
                c.body.x,
                c.body.y,
                c.body.z,
                p.pzy,
                p.pxy,
                p.power,
                p.xtpower,
                p.trcnt,
                sim.last_inputs()[1].bits(),
                ai.controller(),
                p.hitmag,
                c.progress.next_checkpoint,
                c.progress.completed_laps,
                ai.goal(),
                ai.objective()
            )
            .unwrap();
            let now = (
                grounded,
                full,
                p.xtpower,
                ai.goal(),
                ai.objective(),
                ai.controller(),
            );
            if grounded != previous.0
                || full != previous.1
                || p.xtpower > previous.2
                || now.3 != previous.3
                || now.4 != previous.4
                || now.5 != previous.5
            {
                writeln!(
                    states,
                    "tick={tick} pos={:?} power={} pending={pending} reserve={} input={} {ai:?}",
                    c.world_pose().position,
                    p.power,
                    p.xtpower,
                    sim.last_inputs()[1].bits()
                )
                .unwrap();
            }
            previous = now;
        }
        std::fs::write(
            std::env::temp_dir().join(format!("nfm-earned-refill-{stage}-{model}-{hz}.csv")),
            csv,
        )
        .unwrap();
        std::fs::write(
            std::env::temp_dir().join(format!("nfm-earned-refill-{stage}-{model}-{hz}-states.txt")),
            states,
        )
        .unwrap();
    }
}
