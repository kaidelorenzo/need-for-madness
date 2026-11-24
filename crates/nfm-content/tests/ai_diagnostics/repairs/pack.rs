//! Repair decisions and execution in real mixed traffic, not a lap-time target.
use super::*;
use std::fmt::Write;

fn garden(
    hz: u32,
    seed: u64,
    subject: usize,
    power: f32,
    damage: i32,
) -> nfm_sim::rollback::RollbackState {
    garden_with_profile(hz, seed, subject, power, damage, Profile::advanced_racer())
}

fn garden_with_profile(
    hz: u32,
    seed: u64,
    subject: usize,
    power: f32,
    damage: i32,
    profile: Profile,
) -> nfm_sim::rollback::RollbackState {
    let def = garden_definition(hz, seed, subject, profile);
    garden_start(&def, subject, power, damage)
}

fn garden_start(
    def: &RaceDefinition,
    subject: usize,
    power: f32,
    damage: i32,
) -> nfm_sim::rollback::RollbackState {
    let mut start = Simulation::from_definition(def).snapshot();
    start.cars[subject].physics.power = power;
    start.cars[subject].physics.hitmag = def.cars()[subject].maximum_damage() * damage / 100;
    crate::traffic::restored(def, start)
}

fn garden_definition(hz: u32, seed: u64, subject: usize, profile: Profile) -> RaceDefinition {
    let mut profiles = vec![Profile::advanced_racer(); 6];
    profiles[subject - 1] = profile;
    let base = RaceOptions {
        stage: "17".into(),
        tick_hz: hz,
        bots: 6,
        laps: Some(15),
        seed,
        cars: CAR_NAMES[..7].iter().map(|s| (*s).to_owned()).collect(),
        ai: profiles.clone(),
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut track = base.track().clone();
    track.grid[0].x = 100_000;
    RaceDefinition::new(track, base.cars().to_vec(), seed)
        .unwrap()
        .with_bots(6)
        .unwrap()
        .with_ai_profiles(&profiles)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
}

#[path = "garden_rates.rs"]
mod garden_rates;
#[path = "garden_tuning.rs"]
mod garden_tuning;

#[test]
#[ignore = "mixed Garden repair episodes: strategic waiting, power preparation, run-up, flight and outcome"]
fn report_mixed_garden_repairs() {
    for hz in [21, 120] {
        for subject in [3, 4, 6] {
            for (power, damage) in [(40.0, 70), (98.0, 85)] {
                episode(hz, 0, subject, power, damage);
            }
        }
    }
}

fn episode(hz: u32, seed: u64, subject: usize, power: f32, damage: i32) {
    let mut sim = garden(hz, seed, subject, power, damage);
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
        "PACK_REPAIR hz={hz} seed={seed} subject={subject} model={} power={power} damage={damage} outcome={outcome} ticks={elapsed} requested={requested:?} committed={committed:?} phases={phases:?} below80={below80} progress=({}, {}) final_damage={} pos={:?}",
        CAR_NAMES[subject],
        c.progress.completed_laps,
        c.progress.next_checkpoint,
        c.physics.hitmag,
        c.world_pose().position
    );
    let prefix = format!("nfm-garden-repair-{hz}-{subject}-{damage}-seed{seed}");
    std::fs::write(std::env::temp_dir().join(format!("{prefix}.csv")), csv).unwrap();
    std::fs::write(
        std::env::temp_dir().join(format!("{prefix}-states.txt")),
        states,
    )
    .unwrap();
}

#[test]
#[ignore = "tick-local departure observations before the urgent rear-quarter collision"]
fn report_urgent_departure_traffic() {
    let mut sim = garden(120, 0, 6, 98.0, 85);
    let mut csv = String::from(
        "tick,id,x,y,z,yaw,vx,vz,speed,damage,radius,max_speed,target_x,target_z,input\n",
    );
    for tick in 0..=120 {
        let plans = sim.simulation().ai_plans();
        for car in sim
            .simulation()
            .ai_observations()
            .iter()
            .filter(|c| [4, 6].contains(&c.id.0))
        {
            let target = plans
                .iter()
                .find(|(id, _)| *id == car.id)
                .and_then(|(_, p)| *p)
                .map_or([0; 3], |p| p.movement.target);
            writeln!(
                csv,
                "{tick},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                car.id.0,
                car.position[0],
                car.position[1],
                car.position[2],
                car.pose.yaw,
                car.velocity[0],
                car.velocity[2],
                car.speed,
                car.damage,
                car.radius,
                car.max_speed(),
                target[0],
                target[2],
                sim.simulation().last_inputs()[usize::from(car.id.0)].bits()
            )
            .unwrap();
        }
        crate::traffic::advance(&mut sim);
    }
    let path = std::env::temp_dir().join("nfm-urgent-departure-traffic.csv");
    std::fs::write(&path, csv).unwrap();
    println!("DEPARTURE_TRAFFIC {}", path.display());
}

#[test]
#[ignore = "paired repair quality across five seeds, not a fixed-time acceptance target"]
fn report_mixed_garden_repair_seeds() {
    for seed in 0..5 {
        for hz in [21, 120] {
            for subject in [3, 4, 6] {
                for (power, damage) in [(40.0, 70), (98.0, 85)] {
                    episode(hz, seed, subject, power, damage);
                }
            }
        }
    }
}

#[test]
fn urgent_garden_departure_survives_traffic_and_reaches_repair() {
    for hz in [21, 120] {
        let mut sim = garden(hz, 0, 6, 98.0, 85);
        let mut saved = None;
        let mut repaired = false;
        for tick in 1..=hz * 75 {
            crate::traffic::advance(&mut sim);
            let state = sim.snapshot();
            assert!(
                state.cars[6].progress.eliminated_at.is_none(),
                "hz={hz} tick={tick}"
            );
            if tick == hz {
                saved = Some(state.clone());
            }
            if tick == hz * 2 {
                let checkpoint = saved.take().unwrap();
                let frame = i32::try_from(checkpoint.frame).unwrap();
                let cell = ggrs::GameStateCell::default();
                cell.save(frame, Some(checkpoint), None);
                sim.apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame }])
                    .unwrap();
                for _ in 0..hz {
                    crate::traffic::advance(&mut sim);
                }
                assert_eq!(sim.snapshot(), state, "departure replay at {hz} Hz");
            }
            if state.cars[6].progress.repair.repairs > 0 {
                repaired = true;
                break;
            }
        }
        assert!(repaired, "urgent repair must actually finish at {hz} Hz");
    }
}

#[test]
#[ignore = "repair alignment: default versus a diagnostic-only longer no-progress window"]
fn report_low_power_repair_alignment() {
    for no_progress_ms in [2000, 10000] {
        let mut profile = Profile::advanced_racer();
        for goal in &mut profile.goals {
            if let nfm_sim::ai::config::Goal::Repair(repair) = goal {
                repair.no_progress_ms = no_progress_ms;
            }
        }
        let mut sim = garden_with_profile(120, 0, 6, 40.0, 70, profile);
        let mut trace = String::new();
        let mut csv =
            String::from("tick,x,z,yaw,roll,pitch,vx,vz,speed,power,damage,support,goal,input\n");
        let mut last_goal = None;
        for tick in 1..=120 * 40 {
            crate::traffic::advance(&mut sim);
            let state = sim.snapshot();
            let car = &state.cars[6];
            let observed = &sim.simulation().ai_observations()[6];
            let ai = car.ai.as_ref().unwrap();
            if (800..=1500).contains(&tick) {
                writeln!(
                    csv,
                    "{tick},{},{},{},{},{},{},{},{},{},{},{},{:?},{}",
                    observed.position[0],
                    observed.position[2],
                    observed.pose.yaw,
                    observed.pose.roll,
                    observed.pose.pitch,
                    observed.velocity[0],
                    observed.velocity[2],
                    observed.speed,
                    observed.power,
                    car.physics.hitmag,
                    observed.contact.supported(),
                    ai.goal(),
                    sim.simulation().last_inputs()[6].bits()
                )
                .unwrap();
                if tick % 6 == 0 || ai.goal() != last_goal {
                    writeln!(trace, "tick={tick} {ai:?}").unwrap();
                }
            }
            if ai.goal() != last_goal
                || car.progress.repair.repairs > 0
                || car.progress.eliminated_at.is_some()
            {
                println!(
                    "ALIGNMENT window_ms={no_progress_ms} tick={tick} goal={:?} pos={:?} damage={} repaired={} wasted={}",
                    ai.goal(),
                    car.world_pose().position,
                    car.physics.hitmag,
                    car.progress.repair.repairs,
                    car.progress.eliminated_at.is_some()
                );
            }
            last_goal = ai.goal();
            if car.progress.repair.repairs > 0 || car.progress.eliminated_at.is_some() {
                break;
            }
        }
        let prefix = format!("nfm-repair-alignment-{no_progress_ms}");
        std::fs::write(std::env::temp_dir().join(format!("{prefix}.csv")), csv).unwrap();
        std::fs::write(
            std::env::temp_dir().join(format!("{prefix}-states.txt")),
            trace,
        )
        .unwrap();
    }
}

#[test]
fn a_low_power_pack_racer_repairs_before_being_wasted() {
    for hz in [21, 120] {
        let mut sim = garden(hz, 0, 6, 40.0, 70);
        let mut committed = false;
        let mut repaired = false;
        for tick in 1..=hz * 30 {
            crate::traffic::advance(&mut sim);
            let state = sim.snapshot();
            let car = &state.cars[6];
            assert!(
                car.progress.eliminated_at.is_none(),
                "wasted before reaching the Fixit at {hz} Hz tick={tick}"
            );
            if car.progress.repair.repairs > 0 {
                repaired = true;
                println!("GARDEN_REPAIRED hz={hz} tick={tick}");
                break;
            }
            let ai = car.ai.as_ref().unwrap();
            assert!(ai.repair_requested_at().is_some());
            committed |= matches!(ai.goal(), Some(GoalKind::Repair(_)));
        }
        assert!(committed && repaired, "reach the Fixit at {hz} Hz");
    }
}

#[test]
fn a_committed_low_power_repair_routes_around_obstacles_and_replays() {
    for hz in [21, 120] {
        // Isolate execution of a committed detour from the strategic decision
        // to wait for an opportunity. The ordinary mixed-pack report retains
        // the default racer urgency and observes its first-landing risk.
        let mut profile = Profile::advanced_racer();
        for goal in &mut profile.goals {
            if let nfm_sim::ai::config::Goal::Repair(repair) = goal {
                repair.strategy = nfm_sim::ai::config::ResourceStrategy::Survival;
                repair.urgent_damage_percent = repair.damage_percent;
            }
        }
        let mut sim = garden_with_profile(hz, 0, 6, 40.0, 70, profile);
        // Static routing is independent of pack contacts. Keep the same roster
        // and deterministic background decisions, but park the other cars away.
        let mut initial = sim.snapshot();
        for car in &mut initial.cars {
            if car.id.0 != 6 {
                car.body.x = 100_000.0 + f32::from(car.id.0) * 10_000.0;
            }
        }
        let cell = ggrs::GameStateCell::default();
        cell.save(0, Some(initial), None);
        sim.apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame: 0 }])
            .unwrap();
        let mut saved = None;
        let mut repaired = false;
        let mut replayed = false;
        for tick in 1..=hz * 40 {
            crate::traffic::advance(&mut sim);
            let state = sim.snapshot();
            assert!(
                state.cars[6].progress.eliminated_at.is_none(),
                "hz={hz} tick={tick}"
            );
            if tick == hz {
                saved = Some(state.clone());
            }
            if tick == hz * 2 {
                let checkpoint = saved.take().unwrap();
                let frame = i32::try_from(checkpoint.frame).unwrap();
                let cell = ggrs::GameStateCell::default();
                cell.save(frame, Some(checkpoint), None);
                sim.apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame }])
                    .unwrap();
                for _ in 0..hz {
                    crate::traffic::advance(&mut sim);
                }
                assert_eq!(sim.snapshot(), state, "detour replay at {hz} Hz");
                replayed = true;
            }
            if state.cars[6].progress.repair.repairs > 0 {
                repaired = true;
                break;
            }
        }
        assert!(
            repaired && replayed,
            "finish and replay the repair at {hz} Hz"
        );
    }
}

#[test]
#[ignore = "compare Garden racing-ramp controls and observe the next checkpoint"]
fn report_garden_racing_ramp() {
    for hz in [21, 120] {
        for predict_maneuvers in [false, true] {
            garden_racing_ramp(hz, predict_maneuvers);
        }
    }
}

fn racing_ramp_profile(predict_maneuvers: bool) -> Profile {
    let mut profile = Profile::advanced_racer();
    for goal in &mut profile.goals {
        if let nfm_sim::ai::config::Goal::Repair(repair) = goal {
            // Keep the initial repair detour from diverting this investigation.
            repair.opportunity_radius = 1;
        }
    }
    for controller in &mut profile.controllers {
        if let Controller::Stunts(stunts) = controller {
            stunts.predict_maneuvers = predict_maneuvers;
        }
    }

    profile
}

fn garden_racing_ramp(hz: u32, predict_maneuvers: bool) {
    const DRIVER: usize = 6;
    let mut sim = garden_with_profile(
        hz,
        0,
        DRIVER,
        40.0,
        70,
        racing_ramp_profile(predict_maneuvers),
    );
    let mut takeoff = None;
    let mut landing = None;
    let mut first_wall = None;
    let mut recorded = Vec::new();
    for tick in 1..=hz * 30 {
        crate::traffic::advance(&mut sim);
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[DRIVER];
        let supported = car.physics.wtouch || car.physics.mtouch;
        if takeoff.is_some() {
            recorded.push(sim.simulation().last_inputs()[DRIVER]);
            if supported {
                landing.get_or_insert((tick, car.world_pose().position, car.physics.hitmag));
            }
        } else if tick > hz * 2 && !supported {
            takeoff = Some(snapshot.clone());
        }
        if let Some(wall) = car.wall_contact() {
            first_wall.get_or_insert((tick, wall, car.physics.hitmag));
        }
        if car.progress.next_checkpoint > 0
            || car.progress.eliminated_at.is_some()
            || tick == hz * 30
        {
            let launch = takeoff.as_ref().map(|state| {
                let car = &state.cars[DRIVER];
                (state.frame, car.world_pose().position)
            });
            println!(
                "GARDEN_RAMP hz={hz} predictive={predict_maneuvers} launch={launch:?} landing={landing:?} wall={first_wall:?} end_tick={tick} checkpoint={} eliminated={}",
                car.progress.next_checkpoint,
                car.progress.eliminated_at.is_some(),
            );
            break;
        }
    }
    if predict_maneuvers {
        return;
    }

    let takeoff = takeoff.expect("first ramp takeoff");
    let launch_tick = takeoff.frame;
    let frame = i32::try_from(launch_tick).unwrap();
    let cell = ggrs::GameStateCell::default();
    cell.save(frame, Some(takeoff), None);
    sim.apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame }])
        .unwrap();
    let forecast = sim
        .simulation()
        .forecast(nfm_sim::race::PlayerId(6))
        .unwrap();
    for branch in ["recorded", "neutral", "release_final_boost"] {
        let mut motion = forecast.clone();
        let mut landed = false;
        for (offset, &input) in recorded.iter().enumerate() {
            let input = match branch {
                "neutral" => Input::NEUTRAL,
                // Keep the recorded roll and pitch corrections. Replace only
                // the combined pitch hold without roll input during recovery.
                "release_final_boost"
                    if input.bits() == Input::HANDBRAKE | Input::UP | Input::DOWN =>
                {
                    Input::from_bits(Input::HANDBRAKE).unwrap()
                }
                _ => input,
            };
            motion.step(input);
            let supported = motion.dynamics().wtouch || motion.dynamics().mtouch;
            let wall = motion.wall_contact();
            if (supported && !landed) || wall {
                let tick = launch_tick + u32::try_from(offset).unwrap() + 1;
                println!(
                    "GARDEN_RAMP_REPLAY hz={hz} branch={branch} tick={tick} pos={:?} damage={} wall={wall}",
                    motion.position(),
                    motion.dynamics().hitmag,
                );
            }
            if wall || (supported && branch != "recorded") {
                break;
            }
            landed |= supported;
        }
    }
}
