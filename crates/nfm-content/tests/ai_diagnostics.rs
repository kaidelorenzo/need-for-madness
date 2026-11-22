//! Focused real-simulation contracts and optional measurements without pace targets.
//! Run named ignored reports individually; use `--exact --test-threads=1` for profiling.
#[path = "support/vehicle_sample.rs"]
mod vehicle_sample;
use nfm_content::RaceOptions;
use nfm_sim::{
    ai::{
        ControllerKind, GoalKind,
        config::{Controller, Profile},
    },
    catalog::CAR_NAMES,
    definition::RaceDefinition,
    input::Input,
    race::{CarSnapshot, Simulation},
    roster::PlayerCount,
};
#[path = "ai_diagnostics/power.rs"]
mod power;
#[path = "ai_diagnostics/repairs.rs"]
mod repairs;
// Tracing callsite/filter registration is process-global. A scoped subscriber
// alone does not isolate span capture from concurrently running simulations.
// Execute the same test in a fresh process, leaving ordinary tests concurrent.
fn run_tracing_capture_in_child() -> bool {
    const CHILD: &str = "NFM_TRACING_TEST_CHILD";
    let thread = std::thread::current();
    let name = thread.name().expect("named Rust test-harness thread");
    let started = format!("NFM tracing capture: {name}");
    if std::env::var(CHILD).is_ok_and(|child| child == name) {
        eprintln!("{started}");
        return false;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env(CHILD, name)
        .output()
        .unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stderr).contains(&started),
        "isolated tracing test {name}:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    true
}

const SECONDS: u32 = 90;
#[test]
#[ignore = "solo Lead Oxide navigation trace through the Garden's pillar sections"]
fn report_lead_oxide_pillars() {
    for hz in [21, 120] {
        let base = RaceOptions {
            stage: "17".into(),
            bots: 1,
            tick_hz: hz,
            cars: vec!["2000tornados".into(), "leadoxide".into()],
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
        for tick in 1..=hz * 90 {
            sim.step([Input::NEUTRAL]);
            if tick % hz != 0 {
                continue;
            }
            let state = sim.snapshot();
            let c = &state.cars[1];
            println!(
                "PILLAR,{hz},{},{},{},{:.0},{:.0},{:.0},{:.0},{:.1},{:.0},{},{},{:?},{:?}",
                tick / hz,
                c.progress.completed_laps,
                c.progress.next_checkpoint,
                c.body.x,
                c.body.y,
                c.body.z,
                c.body.xz,
                c.physics.speed,
                c.physics.power,
                c.physics.hitmag,
                c.touching_wall(),
                c.ai.as_ref().unwrap().goal(),
                c.ai.as_ref().unwrap().controller()
            );
        }
    }
}
#[test]
#[ignore = "displaced pillar approaches on both Garden obstacle straights"]
fn report_lead_oxide_pillar_approaches() {
    for hz in [120] {
        let mut profile = Profile::advanced_racer();
        profile
            .goals
            .retain(|g| matches!(g, nfm_sim::ai::config::Goal::Race(_)));
        let def = RaceOptions {
            stage: "17".into(),
            bots: 1,
            tick_hz: hz,
            cars: vec!["2000tornados".into(), "leadoxide".into()],
            ai: vec![profile],
            ..Default::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        for section in [0, 1] {
            for offset in [-400.0, -100.0, 0.0, 100.0, 400.0] {
                for speed in [0.0, 180.0] {
                    for turn in [-30.0, 0.0, 30.0] {
                        let mut sim = nfm_sim::rollback::RollbackState::new(
                            Simulation::from_definition(&def),
                        );
                        let mut start = sim.snapshot();
                        start.cars[0].body.x = 100_000.0;
                        let c = &mut start.cars[1];
                        c.progress.next_checkpoint = if section == 0 { 1 } else { 2 };
                        c.body.x = if section == 0 {
                            -9700.0
                        } else {
                            -25900.0 + offset
                        };
                        c.body.z = if section == 0 {
                            37239.0 + offset
                        } else {
                            16300.0
                        };
                        c.body.y = 250.0 - f32::from(i16::try_from(c.body.geometry.grat).unwrap());
                        c.body.xz = (if section == 0 { 90.0 } else { 180.0 }) + turn;
                        c.physics.speed = speed;
                        c.physics.scx.fill(if section == 0 { -speed } else { 0.0 });
                        c.physics.scz.fill(if section == 0 { 0.0 } else { -speed });
                        c.physics.power = 98.0;
                        c.physics.xtpower = 210;
                        c.physics.wtouch = true;
                        c.physics.mtouch = true;
                        c.physics.trcnt = 10;
                        let cell = ggrs::GameStateCell::default();
                        cell.save(0, Some(start), None);
                        sim.apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame: 0 }])
                            .unwrap();
                        let mut cleared = false;
                        let mut recovery = 0;
                        let mut contact = 0;
                        for _ in 0..hz * 8 {
                            sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                                inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
                            }])
                            .unwrap();
                            let state = sim.snapshot();
                            let c = &state.cars[1];
                            recovery += u32::from(
                                c.ai.as_ref().unwrap().controller()
                                    == Some(ControllerKind::Recovery),
                            );
                            contact += u32::from(c.touching_wall());
                            if (section == 0 && c.body.x < -12000.0)
                                || (section == 1 && c.body.z < 14500.0)
                            {
                                cleared = true;
                                break;
                            }
                        }
                        let state = sim.snapshot();
                        let c = &state.cars[1];
                        println!(
                            "APPROACH,{hz},{section},{offset},{speed},{turn},{cleared},{recovery},{contact},{:.0},{:.0},{:.0},{:.1},{}",
                            c.body.x, c.body.z, c.body.xz, c.physics.speed, c.physics.hitmag
                        );
                    }
                }
            }
        }
    }
}
#[derive(Default)]
struct Sample {
    first_lap: Option<f64>,
    active: u32,
    power: f64,
    speed: f64,
    low_power: u32,
    recovery: u32,
    stunts: u32,
    repair: u32,
    partial: u32,
}
impl Sample {
    fn observe(&mut self, car: &CarSnapshot, frame: u32, hz: u32) {
        if car.progress.completed_laps > 0 && self.first_lap.is_none() {
            self.first_lap = Some(f64::from(frame) / f64::from(hz));
        }
        if car.progress.eliminated_at.is_some() {
            return;
        }
        self.active += 1;
        self.power += f64::from(car.physics.power);
        self.speed += f64::from(car.physics.speed.abs());
        self.low_power += u32::from(car.physics.power < 60.0);
        self.partial += u32::from(car.physics.wtouch && !car.physics.mtouch);
        if let Some(ai) = &car.ai {
            self.recovery += u32::from(ai.controller() == Some(ControllerKind::Recovery));
            self.stunts += u32::from(ai.controller() == Some(ControllerKind::Stunts));
            self.repair += u32::from(matches!(ai.goal(), Some(GoalKind::Repair(_))));
        }
    }
}
fn definition(stage: u8, hz: u32, seed: u64, bots: u16, tricks: bool) -> RaceDefinition {
    let mut profile = Profile::advanced_racer();
    if !tricks {
        for controller in &mut profile.controllers {
            if let Controller::Stunts(stunts) = controller {
                // Disable new tricks, retaining the same airborne landing controller.
                stunts.power_below = 0;
                stunts.reserve_below_ms = 0;
            }
        }
    }
    let base = RaceOptions {
        stage: stage.to_string(),
        tick_hz: hz,
        seed,
        bots,
        laps: Some(15),
        cars: CAR_NAMES[..=usize::from(bots)]
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut track = base.track().clone();
    track.grid[0].x = 100_000; // Isolate bots from a stationary human on the grid.
    RaceDefinition::new(track, base.cars().to_vec(), seed)
        .unwrap()
        .with_bots(usize::from(bots))
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
}
fn report(stage: u8, hz: u32, seed: u64, bots: u16, tricks: bool) {
    let definition = definition(stage, hz, seed, bots, tricks);
    let mut simulation = Simulation::from_definition(&definition);
    let mut samples: Vec<_> = (0..bots).map(|_| Sample::default()).collect();
    for frame in 1..=hz * SECONDS {
        simulation.step([Input::NEUTRAL]);
        for (sample, car) in samples
            .iter_mut()
            .zip(simulation.snapshot().cars.iter().skip(1))
        {
            sample.observe(car, frame, hz);
        }
    }
    let final_snapshot = simulation.snapshot();
    if stage == 7 {
        for car in final_snapshot.cars.iter().skip(1) {
            println!(
                "BUMPER,{hz},{},{},{:.0},{:.0},{:.0},{:.0},{:?},{:?}",
                car.id.0,
                car.progress.next_checkpoint,
                car.body.x,
                car.body.z,
                car.body.xz,
                car.physics.speed,
                car.ai.as_ref().and_then(nfm_sim::ai::AiState::controller),
                car.ai.as_ref().and_then(nfm_sim::ai::AiState::goal)
            );
        }
    }
    let finishers = samples.iter().filter(|s| s.first_lap.is_some()).count();
    let bounded_mean = samples
        .iter()
        .map(|s| s.first_lap.unwrap_or(f64::from(SECONDS)))
        .sum::<f64>()
        / f64::from(bots);
    let active = f64::from(samples.iter().map(|s| s.active).sum::<u32>().max(1));
    let mean = |field: fn(&Sample) -> f64| samples.iter().map(field).sum::<f64>() / active;
    let laps: u32 = final_snapshot
        .cars
        .iter()
        .skip(1)
        .map(|c| u32::from(c.progress.completed_laps))
        .sum();
    let wasted = final_snapshot
        .cars
        .iter()
        .skip(1)
        .filter(|c| c.progress.eliminated_at.is_some())
        .count();
    println!(
        "AI,{stage},{hz},{seed},{bots},{tricks},{finishers},{bounded_mean:.3},{laps},{wasted},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3},{:.3}",
        mean(|s| s.speed),
        mean(|s| s.power),
        mean(|s| f64::from(s.low_power)),
        mean(|s| f64::from(s.recovery)),
        mean(|s| f64::from(s.stunts)),
        mean(|s| f64::from(s.repair)),
        mean(|s| f64::from(s.partial))
    );
}
#[test]
#[ignore = "90-second solo/pack AI research matrix; reports behavior, not expert pace qualification"]
fn report_racer_decisions() {
    println!(
        "kind,stage,hz,seed,bots,tricks,first_lap_cars,bounded_first_lap_seconds,laps,wasted,mean_abs_scalar_speed,mean_power,low_power_fraction,recovery_fraction,stunt_controller_fraction,repair_goal_fraction,partial_support_fraction"
    );
    for stage in [1, 3, 17, 26] {
        for hz in [21, 120] {
            for seed in 0..3 {
                for bots in [1, 6] {
                    for tricks in [true, false] {
                        report(stage, hz, seed, bots, tricks);
                    }
                }
            }
        }
    }
}

#[test]
#[ignore = "route progress trace for investigating moving cars that do not complete laps"]
fn report_route_stalls() {
    println!(
        "TRACE,stage,hz,seconds,checkpoint,x,y,z,yaw,pitch,roll,speed,power,controller,goal,memory"
    );
    for stage in [17, 26] {
        for hz in [21, 120] {
            let definition = definition(stage, hz, 0, 1, true);
            let mut simulation = Simulation::from_definition(&definition);
            for frame in 1..=hz * 120 {
                simulation.step([Input::NEUTRAL]);
                if frame % hz != 0 {
                    continue;
                }
                let state = simulation.snapshot();
                let c = &state.cars[1];
                let ai = c.ai.as_ref().unwrap();
                println!(
                    "TRACE,{stage},{hz},{},{},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:?},{:?},{ai:?}",
                    frame / hz,
                    c.progress.next_checkpoint,
                    c.body.x,
                    c.body.y,
                    c.body.z,
                    c.body.xz,
                    c.physics.pzy,
                    c.physics.pxy,
                    c.physics.speed,
                    c.physics.power,
                    ai.controller(),
                    ai.goal()
                );
            }
        }
    }
}

#[test]
#[ignore = "stage-7 compound bumper pack observation; no lap-time tuning target"]
fn report_bumper_rail_pack() {
    for hz in [21, 120] {
        report(7, hz, 0, 6, true);
    }
}

#[test]
#[ignore = "wall-time observations of bounded predictive steering; no cross-machine budget"]
fn report_predictive_steering_cost() {
    for stage in [1, 7, 26] {
        for predictive in [false, true] {
            let mut profile = Profile::advanced_racer();
            for controller in &mut profile.controllers {
                if let Controller::Drive(drive) = controller {
                    drive.prediction = predictive.then(nfm_sim::ai::config::Lookahead::default);
                }
            }
            let definition = RaceOptions {
                stage: stage.to_string(),
                bots: 6,
                tick_hz: 120,
                ai: vec![profile],
                ..Default::default()
            }
            .load(PlayerCount::new(1).unwrap())
            .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let mut times = Vec::new();
            for _ in 0..120 * 5 {
                let start = std::time::Instant::now();
                sim.step([Input::NEUTRAL]);
                times.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(f64::total_cmp);
            println!(
                "PREDICT_COST stage={stage} predictive={predictive} mean_ms={:.3} p99_ms={:.3} max_ms={:.3}",
                times.iter().sum::<f64>() / f64::from(u32::try_from(times.len()).unwrap()),
                times[times.len() * 99 / 100],
                times[times.len() - 1]
            );
        }
    }
}

#[test]
#[ignore = "damaged real-track repair approach trace"]
fn report_damaged_driver_repair_attempts() {
    for stage in [1, 3, 7] {
        for hz in [21, 120] {
            let mut sim = damaged_driver(stage, hz);
            for tick in 0..hz * 30 {
                sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                    inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
                }])
                .unwrap();
                if tick % (hz * 3) == 0 || tick == hz * 30 - 1 {
                    let state = sim.snapshot();
                    let car = &state.cars[1];
                    println!(
                        "REPAIR stage={stage} hz={hz} t={:.1} x={:.0} z={:.0} y={:.0} speed={:.0} power={:.0} damage={} repairs={} goal={:?} controller={:?} state={:?}",
                        f64::from(tick) / f64::from(hz),
                        car.body.x,
                        car.body.z,
                        car.body.y,
                        car.physics.speed,
                        car.physics.power,
                        car.physics.hitmag,
                        car.progress.repair.repairs,
                        car.ai.as_ref().and_then(nfm_sim::ai::AiState::goal),
                        car.ai.as_ref().and_then(nfm_sim::ai::AiState::controller),
                        car.ai
                    );
                }
            }
        }
    }
}

fn damaged_driver(stage: u8, hz: u32) -> nfm_sim::rollback::RollbackState {
    let definition = definition(stage, hz, 0, 1, true);
    damaged_race(&definition)
}

fn damaged_race(definition: &RaceDefinition) -> nfm_sim::rollback::RollbackState {
    let mut sim = nfm_sim::rollback::RollbackState::new(Simulation::from_definition(definition));
    let mut snapshot = sim.snapshot();
    snapshot.cars[0].body.x = 100_000.0;
    for (car, model) in snapshot.cars.iter_mut().zip(definition.cars()).skip(1) {
        car.physics.hitmag = model.spec().maxmag * 7 / 10;
        car.physics.power = 40.0;
    }
    let cell = ggrs::GameStateCell::default();
    cell.save(0, Some(snapshot), None);
    sim.apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame: 0 }])
        .unwrap();
    sim
}

#[test]
fn damaged_stage_one_driver_follows_its_run_up_through_the_repair_ring() {
    for hz in [21, 120] {
        let mut sim = damaged_driver(1, hz);
        for _ in 0..hz * 30 {
            sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
            }])
            .unwrap();
            if sim.snapshot().cars[1].progress.repair.repairs > 0 {
                break;
            }
        }
        let state = sim.snapshot();
        assert!(
            state.cars[1].progress.repair.repairs > 0,
            "real stage-1 repair at {hz} Hz"
        );
        assert_eq!(state.cars[1].physics.hitmag, 0);
    }
}

#[test]
fn urgently_damaged_stage_seven_driver_begins_a_repair_attempt() {
    for hz in [21, 120] {
        // Qualify emergency execution separately from the normal policy which
        // waits until a ring is convenient on the current checkpoint leg.
        let mut profile = Profile::advanced_racer();
        for goal in &mut profile.goals {
            if let nfm_sim::ai::config::Goal::Repair(repair) = goal {
                repair.urgent_damage_percent = 70;
            }
        }
        let definition = RaceOptions {
            stage: "7".into(),
            cars: vec!["2000tornados".into(); 2],
            bots: 1,
            ai: vec![profile],
            tick_hz: hz,
            ..RaceOptions::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let mut sim = damaged_race(&definition);
        let mut attempted = false;
        for _ in 0..hz * 10 {
            sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
            }])
            .unwrap();
            if matches!(
                // A preparatory power flight is owned by Repair even when its
                // movement follows the racing path. Test the survival intent.
                sim.snapshot().cars[1].ai.as_ref().unwrap().objective(),
                Some(GoalKind::Repair(_))
            ) {
                attempted = true;
                break;
            }
        }
        assert!(
            attempted,
            "the damaged Tornado Shark seeks a reachable repair at {hz} Hz"
        );
    }
}

#[test]
#[ignore = "wall-time observations of repair searches in a damaged six-car pack"]
fn report_damaged_pack_repair_cost() {
    let definition = RaceOptions {
        stage: "7".into(),
        cars: vec!["2000tornados".into(); 7],
        bots: 6,
        ai: vec![Profile::advanced_racer()],
        tick_hz: 120,
        ..RaceOptions::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut sim = damaged_race(&definition);
    let mut times = Vec::new();
    for _ in 0..600 {
        let start = std::time::Instant::now();
        sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
            inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
        }])
        .unwrap();
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "DAMAGED_PACK mean_ms={:.3} p99_ms={:.3} max_ms={:.3}",
        times.iter().sum::<f64>() / f64::from(u32::try_from(times.len()).unwrap()),
        times[times.len() * 99 / 100],
        times[times.len() - 1]
    );
}

#[test]
#[ignore = "capture the first physical navigation stall with its selected task"]
fn report_first_navigation_stall() {
    for hz in [21, 120] {
        let definition = definition(7, hz, 0, 6, true);
        let mut sim = Simulation::from_definition(&definition);
        let mut last = [[0.0_f32; 2]; 7];
        let mut still = [0_u32; 7];
        let mut gates = [usize::MAX; 7];
        let mut unchanged = [0_u32; 7];
        let mut reported = [false; 7];
        for frame in 0..hz * 60 {
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            for car in state.cars.iter().skip(1) {
                let id = usize::from(car.id.0);
                let pos = [car.body.x, car.body.z];
                let travel = (pos[0] - last[id][0]).hypot(pos[1] - last[id][1]);
                last[id] = pos;
                still[id] = if car.physics.wtouch && f64::from(travel) * f64::from(hz) < 100.0 {
                    still[id] + 1
                } else {
                    0
                };
                unchanged[id] = if gates[id] == car.progress.next_checkpoint {
                    unchanged[id] + 1
                } else {
                    gates[id] = car.progress.next_checkpoint;
                    0
                };
                if !reported[id]
                    && (still[id] >= hz * 2 || unchanged[id] >= hz * 12)
                    && car.progress.eliminated_at.is_none()
                {
                    reported[id] = true;
                    println!(
                        "STALL hz={hz} tick={frame} id={id} gate={} x={:.0} z={:.0} yaw={:.0} speed={:.0} power={:.0} task={:?} ai={:?}",
                        car.progress.next_checkpoint,
                        car.body.x,
                        car.body.z,
                        car.body.xz,
                        car.physics.speed,
                        car.physics.power,
                        sim.ai_plans()
                            .into_iter()
                            .find(|p| p.0 == car.id)
                            .unwrap()
                            .1,
                        car.ai
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "stage-1 resource commitments and checkpoint timing for the repeated-lap regression"]
fn report_stage_one_resource_plans() {
    let hz = 21;
    let definition = RaceOptions {
        bots: 1,
        laps: Some(4),
        tick_hz: hz,
        cars: vec!["2000tornados".into(), "drifter".into()],
        ai: vec![Profile::advanced_racer()],
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    println!("CHECKPOINTS {:?}", definition.track().checkpoints);
    for (index, point) in definition.track().racing_route().iter().enumerate() {
        println!("ROUTE {index} {:?} kind={}", point.position, point.kind);
    }
    let mut sim = Simulation::from_definition(&definition);
    for frame in 0..hz * 125 {
        sim.step([Input::NEUTRAL]);
        if frame % hz == 0 {
            let state = sim.snapshot();
            let c = &state.cars[1];
            let ai = c.ai.as_ref().unwrap();
            println!(
                "PLAN t={} {:?} velocity={:?}",
                frame / hz,
                sim.ai_plans(),
                c.physics.motion_velocity()
            );
            println!(
                "RESOURCE t={} lap={} gate={} x={:.0} z={:.0} speed={:.0} power={:.0} goal={:?} controller={:?}",
                frame / hz,
                c.progress.completed_laps,
                c.progress.next_checkpoint,
                c.body.x,
                c.body.z,
                c.physics.speed,
                c.physics.power,
                ai.goal(),
                ai.controller()
            );
        }
    }
}

#[test]
#[ignore = "first Stretch ramp slowdown and the ground rollout's predicted contact"]
fn report_stretch_ramp_safety_stop() {
    let hz = 120;
    let definition = RaceOptions {
        stage: "16".into(),
        cars: vec!["2000tornados".into(), "nimi".into()],
        bots: 1,
        tick_hz: hz,
        ai: vec![Profile::advanced_racer()],
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    for (i, t) in definition.track().trackers.iter().enumerate() {
        if (t.z - 186_830).abs() < 1800 && t.x.abs() < 5000 {
            println!("LOCAL_TRACKER {i} {t:?}");
        }
    }
    let mut sim = Simulation::from_definition(&definition);
    for tick in 0..hz * 90 {
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[1];
        if (184_000.0..187_000.0).contains(&car.body.z)
            && car.physics.speed < 100.0
            && car.physics.wtouch
        {
            println!(
                "RAMP_STOP t={} pos={:?} plan={:?} dynamics={:?}",
                tick / hz,
                [car.body.x, car.body.y, car.body.z],
                sim.ai_plans(),
                car.physics
            );
            let index = nfm_sim::ai::perception::TrackIndex::new(definition.track());
            let view = index.view(definition.track());
            let me = &sim.ai_observations()[1];
            let end = [0.0, me.position[1], -235_000.0];
            let hit = view.wall_clearance(me.position, end, me.radius);
            println!(
                "GEOMETRY pose={:?} radius={} velocity={:?} wall={hit:?}",
                me.pose, me.radius, me.velocity
            );
            if let Some(hit) = hit {
                println!(
                    "BLOCKER {:?} jump={:?} detour={:?}",
                    definition.track().trackers[hit.tracker],
                    view.ramp_jump(me, end, hit, me.radius),
                    view.ground_route(me.position, end, me.radius)
                );
            }
            for bits in [
                Input::UP,
                Input::UP | Input::LEFT,
                Input::UP | Input::RIGHT,
                Input::DOWN,
            ] {
                let mut forecast = sim.forecast(nfm_sim::race::PlayerId(1)).unwrap();
                for step in 0..hz / 2 {
                    forecast.step(Input::from_bits(bits).unwrap());
                    if forecast.wall_contact() || forecast.dynamics().hitmag > car.physics.hitmag {
                        println!(
                            "RAMP_CONTACT input={bits} step={step} pos={:?} wall={} damage={} touch={} speed={}",
                            forecast.position(),
                            forecast.wall_contact(),
                            forecast.dynamics().hitmag - car.physics.hitmag,
                            forecast.dynamics().wtouch,
                            forecast.dynamics().speed
                        );
                        break;
                    }
                }
            }
            return;
        }
    }
}

#[test]
#[ignore = "compare full Stretch progress with geometric obstacle refinement isolated"]
fn report_stretch_obstacle_refinement() {
    use nfm_sim::ai::config::DrivingPolicy;
    for obstacle_policy in [true, false] {
        for predictive in [false, true] {
            let mut profile = Profile::advanced_racer();
            for controller in &mut profile.controllers {
                if let Controller::Drive(drive) = controller {
                    drive.prediction = predictive.then(nfm_sim::ai::config::Lookahead::default);
                    if !obstacle_policy {
                        drive
                            .policies
                            .retain(|p| !matches!(p, DrivingPolicy::Obstacles(_)));
                    }
                }
            }
            let original = RaceOptions {
                stage: "16".into(),
                bots: 1,
                tick_hz: 120,
                cars: vec!["2000tornados".into(), "nimi".into()],
                ai: vec![profile.clone()],
                ..Default::default()
            }
            .load(PlayerCount::new(1).unwrap())
            .unwrap();
            let mut track = original.track().clone();
            track.grid[0].x = 100_000;
            let definition = RaceDefinition::new(track, original.cars().to_vec(), 0)
                .unwrap()
                .with_bots(1)
                .unwrap()
                .with_ai_profiles(&[profile])
                .unwrap()
                .with_tick_hz(120)
                .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            for tick in 0..120 * 90 {
                sim.step([Input::NEUTRAL]);
                if tick % (120 * 10) == 0 {
                    let snapshot = sim.snapshot();
                    let car = &snapshot.cars[1];
                    println!(
                        "ABLATE obstacles={obstacle_policy} prediction={predictive} t={} pos={:?} speed={} damage={} gate={}",
                        tick / 120,
                        car.continuous_world_position(),
                        car.physics.speed,
                        car.physics.hitmag,
                        car.progress.next_checkpoint
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "one-time navigation-map construction cost and feature counts; no portable time budget"]
fn report_navigation_map_construction() {
    let mut catalog = nfm_content::Catalog::embedded();
    for stage in [1, 7, 16, 26, 32] {
        let track = catalog.stage(&stage.to_string()).unwrap();
        let started = std::time::Instant::now();
        let index = nfm_sim::ai::perception::TrackIndex::new(&track);
        let elapsed = started.elapsed().as_secs_f64() * 1000.0;
        let map = index.view(&track).navigation();
        println!(
            "NAVIGATION_MAP stage={stage} build_ms={elapsed:.3} supports={} connections={} ramps={}",
            map.supports().len(),
            map.connections().len(),
            map.ramps().len()
        );
    }
}

#[path = "ai_diagnostics/traffic.rs"]
mod traffic;

#[path = "ai_diagnostics/checkpoints.rs"]
mod checkpoints;

#[path = "ai_diagnostics/performance.rs"]
mod performance;

#[path = "ai_diagnostics/clearance.rs"]
mod clearance;

#[path = "ai_diagnostics/lines.rs"]
mod lines;

#[test]
#[ignore = "trace starting decisions and inputs on Four Dimensional Vertigo"]
fn report_vertigo_opening_decisions() {
    let hz = 120;
    let definition = definition(26, hz, 0, 6, true);
    let mut sim = Simulation::from_definition(&definition);
    for frame in 1..=hz * 8 {
        sim.step([Input::NEUTRAL]);
        if frame % (hz / 4) != 0 {
            continue;
        }
        let state = sim.snapshot();
        let plans = sim.ai_plans();
        for (slot, car) in state.cars.iter().enumerate().skip(1) {
            println!(
                "VERTIGO frame={frame} slot={slot} x={:.0} z={:.0} speed={:.1} power={:.1} damage={} controller={:?} plan={:?} input={}",
                car.body.x,
                car.body.z,
                car.physics.speed,
                car.physics.power,
                car.physics.hitmag,
                car.ai.as_ref().and_then(nfm_sim::ai::AiState::controller),
                plans
                    .iter()
                    .find(|(id, _)| usize::from(id.0) == slot)
                    .map(|(_, p)| p),
                sim.last_inputs()[slot].bits()
            );
        }
    }
}

#[test]
#[allow(clippy::cast_precision_loss)] // Track coordinates are far inside the exact f32 range.
fn vertigo_opening_can_follow_the_qualified_ramp_approach() {
    let definition = definition(26, 120, 0, 6, true);
    let ramp_end = definition.track().trackers[6].z + definition.track().trackers[6].radz;
    let mut sim = Simulation::from_definition(&definition);
    for _ in 0..360 {
        sim.step([Input::NEUTRAL]);
    }
    let state = sim.snapshot();
    let car = &state.cars[2];
    assert!(
        car.body.z > ramp_end as f32,
        "the clear opening approach should reach and pass the first ramp: z={} ramp_end={ramp_end}",
        car.body.z
    );
    assert_eq!(
        car.physics.hitmag, 0,
        "the qualified approach avoids damage"
    );
}

#[test]
#[ignore = "contrast opening decisions with each independent driving policy removed"]
fn report_vertigo_policy_comparison() {
    use nfm_sim::ai::config::DrivingPolicy;
    for excluded in ["none", "traffic", "obstacles", "corners"] {
        let mut profile = Profile::advanced_racer();
        for controller in &mut profile.controllers {
            if let Controller::Drive(driving) = controller {
                driving.policies.retain(|policy| {
                    !matches!(
                        (excluded, policy),
                        ("traffic", DrivingPolicy::Traffic(_))
                            | ("obstacles", DrivingPolicy::Obstacles(_))
                            | ("corners", DrivingPolicy::Corners(_))
                    )
                });
            }
        }
        let definition = definition(26, 120, 0, 6, true)
            .with_ai_profiles(&[profile])
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut brakes = [0_u32; 6];
        let mut min_speed = [f32::INFINITY; 6];
        for frame in 0..360 {
            sim.step([Input::NEUTRAL]);
            if (60..240).contains(&frame) {
                let snap = sim.snapshot();
                for slot in 1..=6 {
                    if sim.last_inputs()[slot].bits() & Input::DOWN != 0 {
                        brakes[slot - 1] += 1;
                    }
                    min_speed[slot - 1] = min_speed[slot - 1].min(snap.cars[slot].physics.speed);
                }
            }
        }
        let end = sim.snapshot();
        let progress: Vec<_> = end
            .cars
            .iter()
            .skip(1)
            .map(|car| (car.body.z, car.physics.hitmag))
            .collect();
        println!(
            "VERTIGO_POLICY excluded={excluded} brakes={brakes:?} min_speed={min_speed:?} end_z_damage={progress:?}"
        );
    }
}

#[test]
#[ignore = "trace obstacle speed limits during the stage 26 start"]
fn report_vertigo_obstacle_limits() {
    use tracing_subscriber::{filter::Targets, prelude::*};
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .without_time()
            .with_ansi(false)
            .with_filter(Targets::new().with_target("nfm_sim::ai::search", tracing::Level::TRACE)),
    );
    let definition = definition(26, 120, 0, 6, true);
    for (i, tracker) in definition.track().trackers.iter().enumerate().take(20) {
        println!("VERTIGO_TRACKER index={i} {tracker:?}");
    }
    let mut sim = Simulation::from_definition(&definition);
    tracing::subscriber::with_default(subscriber, || {
        for _ in 0..240 {
            sim.step([Input::NEUTRAL]);
        }
    });
}

#[test]
#[ignore = "observe sustained near-ground rotation after real AI-driven jumps"]
fn report_real_track_landing_oscillation() {
    for stage in [1, 7, 17, 26] {
        let def = RaceOptions {
            stage: stage.to_string(),
            tick_hz: 120,
            bots: 1,
            cars: vec!["2000tornados".into(), "2000tornados".into()],
            ai: vec![Profile::advanced_racer()],
            ..Default::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let mut sim = Simulation::from_definition(&def);
        let mut previous = None;
        let mut rotation = 0.0_f32;
        let mut near_ground_ticks = 0_u32;
        let mut airborne = 0_u32;
        for tick in 0..120 * 30 {
            sim.step([Input::from_bits(Input::UP).unwrap()]);
            let state = sim.snapshot();
            let car = &state.cars[1];
            if stage == 26 && tick == 270 {
                for (hz, history) in [(21, true), (120, true), (120, false)] {
                    let mut flat = def.track().clone();
                    flat.trackers.clear();
                    let isolated = RaceDefinition::new(flat, def.cars().to_vec(), def.seed())
                        .unwrap()
                        .with_tick_hz(hz)
                        .unwrap()
                        .with_contact_history(history);
                    let mut start = state.clone();
                    start.cars[0].body.x = 100_000.0;
                    for car in &mut start.cars {
                        car.ai = None;
                    }
                    let mut continuation = traffic::restored(&isolated, start);
                    for frame in 0..hz * 3 {
                        continuation
                            .apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                                inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed); 2],
                            }])
                            .unwrap();
                        if frame % (hz / 2) == 0 {
                            let next = continuation.snapshot();
                            let c = &next.cars[1];
                            println!(
                                "TRACK_CONTINUE hz={hz} history={history} frame={frame} y={} angles={:?} support=({},{}) wheel_y={:?}",
                                c.body.y,
                                [c.physics.pxy, c.physics.pzy],
                                c.physics.wtouch,
                                c.physics.mtouch,
                                c.physics.scy
                            );
                        }
                    }
                }
            }
            airborne += u32::from(!car.physics.wtouch);
            let angle = [car.physics.pxy, car.physics.pzy];
            if car.body.y >= 0.0 && car.body.y <= 350.0 && car.progress.eliminated_at.is_none() {
                near_ground_ticks += 1;
                if let Some(old) = previous {
                    rotation += angle
                        .into_iter()
                        .zip(old)
                        .map(|(a, b): (f32, f32)| ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs())
                        .sum::<f32>();
                }
            } else {
                near_ground_ticks = 0;
                rotation = 0.0;
            }
            if near_ground_ticks == 120 * 3 && rotation > 90.0 {
                println!(
                    "TRACK_OSCILLATION stage={stage} tick={tick} duration_ticks={near_ground_ticks} rotation={rotation:.1} airborne_ticks={airborne} position={:?} angles={angle:?} wheel_y={:?}",
                    [car.body.x, car.body.y, car.body.z],
                    car.physics.scy
                );
            }
            previous = Some(angle);
        }
        println!("TRACK_SWEEP stage={stage} airborne_ticks={airborne}");
    }
}

#[test]
#[ignore = "search real racing starts for sustained near-ground rocking"]
fn report_persistent_landing_oscillation() {
    let mut found = 0;
    for stage in [1, 7, 17, 26] {
        for seed in 0..12 {
            let def = RaceOptions {
                stage: stage.to_string(),
                tick_hz: 120,
                seed,
                bots: 1,
                cars: vec!["2000tornados".into(), "2000tornados".into()],
                ai: vec![Profile::advanced_racer()],
                ..Default::default()
            }
            .load(PlayerCount::new(1).unwrap())
            .unwrap();
            let mut sim = Simulation::from_definition(&def);
            let mut previous = None;
            let mut near_ground = 0;
            let mut settled = 0;
            let mut rotation = 0.0_f32;
            let mut saw_air = false;
            for tick in 0..120 * 30 {
                sim.step([Input::from_bits(Input::UP).unwrap()]);
                let state = sim.snapshot();
                let car = &state.cars[1];
                saw_air |= !car.physics.wtouch;
                let angle = [car.physics.pxy, car.physics.pzy];
                settled = if car.physics.mtouch
                    && car.physics.scy.iter().all(|v| v.abs() < 1.0)
                    && angle
                        .iter()
                        .all(|a| a.rem_euclid(180.0).min((-a).rem_euclid(180.0)) < 1.0)
                {
                    settled + 1
                } else {
                    0
                };
                if settled >= 12 {
                    near_ground = 0;
                    rotation = 0.0;
                }
                if saw_air
                    && car.body.y >= 0.0
                    && car.body.y <= 350.0
                    && car.progress.eliminated_at.is_none()
                {
                    near_ground += 1;
                    if let Some(old) = previous {
                        rotation += angle
                            .into_iter()
                            .zip(old)
                            .map(|(a, b): (f32, f32)| {
                                ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
                            })
                            .sum::<f32>();
                    }
                } else {
                    near_ground = 0;
                    rotation = 0.0;
                }
                if near_ground >= 600 && rotation > 180.0 {
                    println!(
                        "PERSISTENT_LANDING stage={stage} seed={seed} tick={tick} near_ground={near_ground} rotation={rotation:.1} position={:?} angles={angle:?} wheel_y={:?}",
                        [car.body.x, car.body.y, car.body.z],
                        car.physics.scy
                    );
                    found += 1;
                    break;
                }
                previous = Some(angle);
            }
        }
    }
    println!("PERSISTENT_LANDING cases={found}");
}
