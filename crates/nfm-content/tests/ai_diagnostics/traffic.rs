//! Paired pack/isolation observations retain roster slots, grid pose and AI state.
use super::*;
use nfm_sim::{race::Snapshot, rollback::RollbackState};

// These reports deliberately prescribe role slots, independently of automatic setup.
fn mixed_profiles() -> Vec<nfm_sim::ai::config::Profile> {
    nfm_content::ai::TrackAi::default()
        .role_mix(6)
        .into_iter()
        .map(nfm_content::ai::Role::profile)
        .collect()
}

fn stage_one(hz: u32) -> RaceDefinition {
    let base = RaceOptions {
        stage: "1".into(),
        tick_hz: hz,
        bots: 6,
        seed: 0,
        cars: CAR_NAMES[..7]
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut track = base.track().clone();
    track.grid[0].x = 100_000;
    RaceDefinition::new(track, base.cars().to_vec(), 0)
        .unwrap()
        .with_bots(6)
        .unwrap()
        .with_ai_profiles(&[Profile::advanced_racer()])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
}

pub(super) fn restored(definition: &RaceDefinition, snapshot: Snapshot) -> RollbackState {
    let mut sim = RollbackState::new(Simulation::from_definition(definition));
    load(&mut sim, snapshot);
    sim
}

fn load(sim: &mut RollbackState, snapshot: Snapshot) {
    let frame = i32::try_from(snapshot.frame).unwrap();
    let cell = ggrs::GameStateCell::default();
    cell.save(frame, Some(snapshot), None);
    sim.apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame }])
        .unwrap();
}

/// Keep the roster and the selected car's complete state. Other racers remain
/// active far away: no elimination/winner is manufactured to isolate contacts.
/// Their later RNG consumption and strategic observations can still diverge.
fn isolate(snapshot: &mut Snapshot, player: usize) {
    for car in &mut snapshot.cars {
        if usize::from(car.id.0) != player {
            car.body.x = 1_000_000.0 + f32::from(car.id.0) * 10_000.0;
        }
    }
}

#[test]
#[ignore = "paired same-grid pack/isolation measurements, not a pace acceptance budget"]
fn compare_pack_with_isolated_grid_slots() {
    println!(
        "TRAFFIC,hz,isolated,tick,id,lap,checkpoint,x,z,yaw,speed,power,damage,controller,goal"
    );
    for hz in [21, 120] {
        let definition = stage_one(hz);
        let initial = Simulation::from_definition(&definition).snapshot();
        for isolated in 0..=6 {
            let mut start = initial.clone();
            if isolated != 0 {
                isolate(&mut start, isolated);
            }
            let mut sim = restored(&definition, start);
            let mut first_lap = [None; 7];
            let mut first_gate = [None; 7];
            for tick in 1..=hz * 35 {
                advance(&mut sim);
                let state = sim.snapshot();
                for car in state
                    .cars
                    .iter()
                    .skip(1)
                    .filter(|c| isolated == 0 || usize::from(c.id.0) == isolated)
                {
                    let id = usize::from(car.id.0);
                    if car.progress.next_checkpoint > 0 {
                        first_gate[id].get_or_insert(tick);
                    }
                    if car.progress.completed_laps > 0 {
                        first_lap[id].get_or_insert(tick);
                    }
                    if tick % hz == 0 {
                        let ai = car.ai.as_ref().unwrap();
                        println!(
                            "TRAFFIC,{hz},{isolated},{tick},{id},{},{},{:.0},{:.0},{:.0},{:.0},{:.0},{},{:?},{:?}",
                            car.progress.completed_laps,
                            car.progress.next_checkpoint,
                            car.body.x,
                            car.body.z,
                            car.body.xz,
                            car.physics.speed,
                            car.physics.power,
                            car.physics.hitmag,
                            ai.controller(),
                            ai.goal()
                        );
                    }
                }
            }
            let final_state = sim.snapshot();
            for (id, lap) in first_lap
                .iter()
                .enumerate()
                .skip(1)
                .filter(|(id, _)| isolated == 0 || *id == isolated)
            {
                println!(
                    "TRAFFIC_SUMMARY,{hz},{isolated},{id},lap={:?},first_gate={:?},eliminated={:?}",
                    lap.map(|tick| f64::from(tick) / f64::from(hz)),
                    first_gate[id].map(|tick| f64::from(tick) / f64::from(hz)),
                    final_state.cars[id]
                        .progress
                        .eliminated_at
                        .map(|tick| f64::from(tick) / f64::from(hz))
                );
            }
        }
    }
}

#[test]
#[ignore = "restore a displaced pack survivor to separate traffic from retained steering state"]
fn report_displaced_racer_branches() {
    let hz = 21;
    let definition = stage_one(hz);
    let initial = Simulation::from_definition(&definition).snapshot();
    let mut pack = restored(&definition, initial.clone());
    for _ in 0..hz * 6 {
        advance(&mut pack);
    }
    let displaced = pack.snapshot();
    println!("DISPLACED_MEMORY,{hz},{:?}", displaced.cars[4].ai);
    for clear_memory in [false, true] {
        let mut start = displaced.clone();
        isolate(&mut start, 4);
        if clear_memory {
            start.cars[4].ai = initial.cars[4].ai.clone();
        }
        let mut sim = restored(&definition, start);
        for tick in 1..=hz * 12 {
            advance(&mut sim);
            if tick % hz == 0 {
                let state = sim.snapshot();
                let car = &state.cars[4];
                println!(
                    "BRANCH,{hz},{clear_memory},{tick},{},{:.0},{:.0},{:.0},{:.0},{:?}",
                    car.progress.next_checkpoint,
                    car.body.x,
                    car.body.z,
                    car.body.xz,
                    car.physics.speed,
                    car.ai
                );
            }
        }
    }
}

#[test]
fn displaced_pack_survivor_reacquires_checkpoint_after_traffic_clears() {
    // Retain live pack history, then apply a reproducible knock.
    // Exact pack trajectories evolve as navigation improves.
    check_displaced_survivor(21);
}
pub(super) fn advance(sim: &mut RollbackState) {
    sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
        inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
    }])
    .unwrap();
}
fn check_displaced_survivor(hz: u32) {
    let definition = stage_one(hz);
    let mut sim = RollbackState::new(Simulation::from_definition(&definition));
    // Retain the live route memory, chassis motion, RNG and absolute clocks.
    // Safer pack driving need not cause a collision before our explicit knock.
    for _ in 0..hz * 6 {
        advance(&mut sim);
    }
    let mut displaced = sim.snapshot();
    // The improved driver now collects gate 0 before this old six-second
    // observation point. Reproduce a missed-gate knock explicitly instead of
    // requiring it to keep making that mistake to initialize this test.
    let gate = &definition.track().checkpoints[0];
    let car = &mut displaced.cars[4];
    car.progress.next_checkpoint = 0;
    car.body.x = f32::from(i16::try_from(gate.x).unwrap()) + 1800.0;
    car.body.z = f32::from(i16::try_from(gate.z).unwrap()) + 2000.0;
    car.body.y = 250.0 - f32::from(i16::try_from(car.body.geometry.grat).unwrap());
    car.body.xz = 0.0;
    car.physics.speed = 180.0;
    car.physics.scx.fill(40.0);
    car.physics.scz.fill(180.0);
    car.physics.scy.fill(0.0);
    car.physics.mtouch = true;
    car.physics.wtouch = true;
    car.physics.hitmag = car.physics.hitmag.max(100);
    car.progress.last_collision = Some(nfm_sim::race::CollisionCredit {
        player: nfm_sim::race::PlayerId(3),
        frame: displaced.frame,
    });
    let progress = car.progress.clone();
    assert!(progress.eliminated_at.is_none());
    assert_eq!(progress.next_checkpoint, 0);
    assert!(displaced.cars[4].physics.hitmag > 0);
    assert!(progress.last_collision.is_some());
    isolate(&mut displaced, 4);
    load(&mut sim, displaced.clone());
    // A changed scenario starts new rollback history. Reusing a live GGRS
    // session would correctly restore the original pre-intervention traffic.
    let mut replay = restored(&definition, displaced);
    let cell = ggrs::GameStateCell::default();
    let mut collected_at = None;
    for tick in 1..=hz * 8 {
        if (tick - 1) % 4 == 0 {
            replay
                .apply(vec![ggrs::GgrsRequest::SaveGameState {
                    cell: cell.clone(),
                    frame: i32::try_from(replay.frame()).unwrap(),
                }])
                .unwrap();
        }
        advance(&mut sim);
        advance(&mut replay);
        if tick % 4 == 0 {
            let frame = i32::try_from(replay.frame() - 4).unwrap();
            replay
                .apply(vec![ggrs::GgrsRequest::LoadGameState {
                    cell: cell.clone(),
                    frame,
                }])
                .unwrap();
            for _ in 0..4 {
                advance(&mut replay);
            }
        }
        let state = sim.snapshot();
        assert!(
            state == replay.snapshot(),
            "{hz} Hz tick {tick}: full rollback state differs"
        );
        let car = &state.cars[4];
        assert!(car.progress.eliminated_at.is_none());
        if car.progress.next_checkpoint != progress.next_checkpoint {
            collected_at = Some(tick);
            break;
        }
    }
    assert!(
        collected_at.is_some(),
        "{hz} Hz: route recovery stalled after traffic cleared"
    );
    println!(
        "CLEARED_TRAFFIC,{hz},{:.3}",
        f64::from(collected_at.unwrap()) / f64::from(hz)
    );
}

#[path = "traffic/nimi.rs"]
mod nimi;

#[test]
#[ignore = "same-grid racing threat versus unrestricted aggression; report, not a pace target"]
fn report_racing_threat_pack() {
    use nfm_sim::ai::config::{Goal, ResourceStrategy, TargetGroup, TargetRule};
    let hz = 120;
    let base = stage_one(hz);
    for unrestricted in [true, false] {
        let mut profiles = mixed_profiles();
        if unrestricted {
            for profile in &mut profiles {
                if profile
                    .goals
                    .iter()
                    .any(|goal| matches!(goal, Goal::Combat(_)))
                {
                    for goal in &mut profile.goals {
                        match goal {
                            Goal::Combat(combat) => {
                                combat.target = TargetRule::Opportunity;
                                combat.target_group = TargetGroup::PreferHumans;
                                combat.min_power = 55;
                                combat.max_damage = 85;
                            }
                            Goal::Power(power) => power.strategy = ResourceStrategy::Survival,
                            Goal::Repair(repair) => repair.strategy = ResourceStrategy::Survival,
                            _ => {}
                        }
                    }
                }
            }
        }
        let def = base.clone().with_ai_profiles(&profiles).unwrap();
        let mut sim = Simulation::from_definition(&def);
        let mut attacking = [0_u32; 6];
        for _ in 0..hz * 30 {
            sim.step([Input::NEUTRAL]);
            for (ticks, car) in attacking.iter_mut().zip(sim.snapshot().cars.iter().skip(1)) {
                *ticks += u32::from(matches!(
                    car.ai.as_ref().unwrap().goal(),
                    Some(GoalKind::Combat(_) | GoalKind::Ambush(_))
                ));
            }
        }
        let state = sim.snapshot();
        for (slot, (car, ticks)) in state.cars.iter().skip(1).zip(attacking).enumerate() {
            println!(
                "TACTICAL_PACK unrestricted={unrestricted} slot={slot} model={} laps={} gate={} attacking_seconds={:.2} damage={} power={:.1} pos=[{:.0},{:.0}] speed={:.1} goal={:?} controller={:?}",
                CAR_NAMES[slot + 1],
                car.progress.completed_laps,
                car.progress.next_checkpoint,
                f64::from(ticks) / f64::from(hz),
                car.physics.hitmag,
                car.physics.power,
                car.body.x,
                car.body.z,
                car.physics.speed,
                car.ai.as_ref().unwrap().goal(),
                car.ai.as_ref().unwrap().controller()
            );
        }
    }
}

#[path = "traffic/canyenaro.rs"]
mod canyenaro;

#[test]
#[ignore = "compare the same Vertigo roster with and without traffic policy"]
fn report_vertigo_traffic() {
    for use_traffic in [true, false] {
        let mut profile = Profile::default();
        if !use_traffic {
            for controller in &mut profile.controllers {
                if let Controller::Drive(drive) = controller {
                    drive
                        .policies
                        .retain(|p| !matches!(p, nfm_sim::ai::config::DrivingPolicy::Traffic(_)));
                }
            }
        }
        let def = RaceOptions {
            stage: "26".into(),
            bots: 6,
            seed: 0,
            tick_hz: 120,
            cars: [
                "2000tornados",
                "masheen",
                "nimi",
                "formula7",
                "king",
                "radicalone",
                "drmonster",
            ]
            .map(str::to_owned)
            .to_vec(),
            ai: vec![profile],
            ..Default::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let mut sim = Simulation::from_definition(&def);
        let mut recent = [None; 7];
        for tick in 1..=120 * 55 {
            sim.step([Input::NEUTRAL]);
            if tick <= 120 * 5 {
                let state = sim.snapshot();
                for (i, car) in state.cars.iter().enumerate().skip(1) {
                    if let Some(credit) = car.progress.last_collision
                        && recent[i] != Some(credit.player)
                    {
                        let cars = sim.ai_observations();
                        let mover = &cars[i];
                        let other = &cars[usize::from(credit.player.0)];
                        println!(
                            "VERTIGO_CONTACT traffic={use_traffic} tick={tick} car={i} other={} positions={:?}/{:?} velocities={:?}/{:?} speeds={:.1}/{:.1} inputs={}/{} damage={}",
                            credit.player.0,
                            mover.position,
                            other.position,
                            mover.velocity,
                            other.velocity,
                            mover.speed,
                            other.speed,
                            sim.last_inputs()[i].bits(),
                            sim.last_inputs()[usize::from(credit.player.0)].bits(),
                            car.physics.hitmag
                        );
                        recent[i] = Some(credit.player);
                    }
                }
            }
            if [120 * 5, 120 * 55].contains(&tick) {
                let state = sim.snapshot();
                let plans = sim.ai_plans();
                for (i, car) in state.cars.iter().enumerate().skip(1) {
                    let plan = plans
                        .iter()
                        .copied()
                        .find(|(id, _)| *id == car.id)
                        .and_then(|(_, plan)| plan);
                    println!(
                        "{use_traffic} {tick} {i} {} {:.0} {:.0} {:.0} {} {:?} {:?} {}",
                        car.progress.next_checkpoint,
                        car.body.x,
                        car.body.z,
                        car.physics.speed,
                        car.physics.hitmag,
                        car.progress.last_collision,
                        plan.map(|p| p.movement.target),
                        sim.last_inputs()[i].bits()
                    );
                }
            }
        }
    }
}
