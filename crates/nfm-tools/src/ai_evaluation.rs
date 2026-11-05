//! Reproducible real-simulation evaluations; quality observations are not golden trajectories.
use crate::Result;
use nfm_sim::{
    ai::{ControllerKind, GoalKind},
    input::Input,
    legacy_physics::WheelRotation,
    race::{CarSnapshot, Simulation},
    roster::PlayerCount,
};
use serde::{Deserialize, Serialize};
use std::{path::Path, time::Instant};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Suite {
    seconds: u16,
    seeds: Vec<u64>,
    tick_rates: Vec<u32>,
    #[serde(default)]
    wheel_rotations: Option<Vec<WheelRotation>>,
    #[serde(default)]
    verify_replay: bool,
    cases: Vec<Case>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    race: nfm_content::RaceOptions,
}
#[derive(Serialize)]
struct Report {
    verify_replay: bool,
    runs: Vec<Run>,
}
#[derive(Serialize)]
struct Run {
    case: String,
    seed: u64,
    tick_hz: u32,
    wheel_rotation: WheelRotation,
    content_fingerprint: [u8; 32],
    duration_seconds: u16,
    evaluation_wall_seconds: f64,
    final_checksum: String,
    cars: Vec<CarResult>,
}
#[derive(Default, Debug, PartialEq, Serialize)]
struct CarResult {
    player: u8,
    model: String,
    first_lap_seconds: Option<f64>,
    completed_laps: u8,
    next_checkpoint: usize,
    wasted: bool,
    mean_power: f64,
    mean_damage_percent: f64,
    power_below_80_percent_seconds: f64,
    power_below_90_percent_seconds: f64,
    power_below_80_percent_fraction: f64,
    power_below_90_percent_fraction: f64,
    repair_requests: u32,
    repair_decision_to_completion_seconds: Vec<f64>,
    unresolved_repair_seconds: Option<f64>,
    repair_waiting_seconds: f64,
    repair_preparation_seconds: f64,
    stationary_seconds: f64,
    recovery_seconds: f64,
    power_goal_seconds: f64,
    repair_goal_seconds: f64,
    repairs: u32,
    active_seconds: f64,
    travelled_metres: f64,
}
#[derive(Default)]
struct Accumulator {
    result: CarResult,
    active: u32,
    last: [f32; 2],
    repair_timing: RepairTiming,
}
#[derive(Default)]
struct RepairTiming {
    requests: u32,
    completed_delays: Vec<f64>,
    pending: Option<u32>,
    observed: Option<u32>,
    repairs: u32,
}
impl RepairTiming {
    fn observe(&mut self, request: Option<u32>, repairs: u32, at: u32, hz: u32) {
        if request.is_some() && request != self.observed {
            self.requests += 1;
            self.pending = request;
        }
        if repairs > self.repairs
            && let Some(start) = self.pending.take()
        {
            self.completed_delays
                .push(f64::from(at.saturating_sub(start)) / f64::from(hz));
        }
        self.observed = request;
        self.repairs = repairs;
    }
    fn unresolved(&self, at: u32, hz: u32) -> Option<f64> {
        self.pending
            .map(|start| f64::from(at.saturating_sub(start)) / f64::from(hz))
    }
}
impl Accumulator {
    fn observe(
        &mut self,
        car: &CarSnapshot,
        maximum_damage: i32,
        frame: u32,
        hz: u32,
        plan: Option<nfm_sim::ai::TaskPlan>,
    ) {
        let dt = 1.0 / f64::from(hz);
        let request = car
            .ai
            .as_ref()
            .and_then(nfm_sim::ai::AiState::repair_requested_at);
        let repaired = car.progress.repair.repairs > self.repair_timing.repairs;
        self.repair_timing.observe(
            request,
            car.progress.repair.repairs,
            car.progress.elapsed_ticks,
            hz,
        );
        let result = &mut self.result;
        if car.progress.completed_laps > 0 && result.first_lap_seconds.is_none() {
            result.first_lap_seconds = Some(f64::from(frame) / f64::from(hz));
        }
        let distance = f64::from((car.body.x - self.last[0]).hypot(car.body.z - self.last[1]));
        self.last = [car.body.x, car.body.z];
        if car.progress.eliminated_at.is_some() || car.progress.finished_at.is_some() {
            return;
        }
        self.active += 1;
        result.mean_power += f64::from(car.physics.power);
        result.mean_damage_percent +=
            100.0 * f64::from(car.physics.hitmag) / f64::from(maximum_damage);
        result.travelled_metres += distance / 100.0;
        // Physics maximum is 98, so these are percentages, not raw power values.
        result.power_below_80_percent_seconds += if car.physics.power < 98.0 * 0.8 {
            dt
        } else {
            0.0
        };
        result.power_below_90_percent_seconds += if car.physics.power < 98.0 * 0.9 {
            dt
        } else {
            0.0
        };
        // Actual displacement, not a speed setting that stays high against a wall.
        result.stationary_seconds += if car.physics.wtouch && distance / dt < 100.0 {
            dt
        } else {
            0.0
        };
        if let Some(brain) = &car.ai {
            if request.is_some() && !repaired {
                let preparing = plan.is_some_and(|p| {
                    matches!(p.objective, GoalKind::Repair(_)) && p.power_target.is_some()
                });
                if preparing {
                    result.repair_preparation_seconds += dt;
                } else if !matches!(brain.goal(), Some(GoalKind::Repair(_))) {
                    result.repair_waiting_seconds += dt;
                }
            }
            if brain.controller() == Some(ControllerKind::Recovery) {
                result.recovery_seconds += dt;
            }
            match brain.goal() {
                Some(GoalKind::Power(_)) => result.power_goal_seconds += dt,
                Some(GoalKind::Repair(_)) => result.repair_goal_seconds += dt,
                _ => {}
            }
        }
    }
    fn finish(mut self, car: &CarSnapshot, hz: u32) -> CarResult {
        self.result.mean_power /= f64::from(self.active.max(1));
        self.result.mean_damage_percent /= f64::from(self.active.max(1));
        self.result.active_seconds = f64::from(self.active) / f64::from(hz);
        self.result.power_below_80_percent_fraction = self.result.power_below_80_percent_seconds
            / self.result.active_seconds.max(f64::EPSILON);
        self.result.power_below_90_percent_fraction = self.result.power_below_90_percent_seconds
            / self.result.active_seconds.max(f64::EPSILON);
        self.result.unresolved_repair_seconds = self
            .repair_timing
            .unresolved(car.progress.elapsed_ticks, hz);
        self.result.repair_requests = self.repair_timing.requests;
        self.result.repair_decision_to_completion_seconds = self.repair_timing.completed_delays;
        self.result.completed_laps = car.progress.completed_laps;
        self.result.next_checkpoint = car.progress.next_checkpoint;
        self.result.wasted = car.progress.eliminated_at.is_some();
        self.result.repairs = car.progress.repair.repairs;
        self.result
    }
}
#[allow(
    clippy::cast_possible_truncation,
    reason = "The validated spawn grid has integral coordinates/headings"
)]
fn launch_options(
    case: &Case,
    seed: u64,
    hz: u32,
    rotation: WheelRotation,
) -> Result<nfm_content::RaceOptions> {
    let mut options = case.race.clone();
    options.seed = seed;
    options.tick_hz = hz;
    options.wheel_rotation = rotation;
    let definition = options.load(PlayerCount::new(1)?)?;
    if definition.bot_count() == 0 {
        return Err(format!("{}: evaluation needs at least one AI", case.name).into());
    }
    // Rebuild an ordinary launch configuration with the stationary human away
    // from the racing grid. Do not expose the solver's private restore API.
    let grid = Simulation::from_definition(&definition).snapshot();
    options.grid = grid
        .cars
        .iter()
        .map(|c| nfm_sim::stage::GridPosition {
            x: c.body.x as i32,
            z: c.body.z as i32,
            yaw: c.body.xz as i32,
        })
        .collect();
    options.grid[0].x = 100_000;
    Ok(options)
}
fn evaluate(
    case: &Case,
    seed: u64,
    hz: u32,
    rotation: WheelRotation,
    suite: &Suite,
) -> Result<Run> {
    let options = launch_options(case, seed, hz, rotation)?;
    let definition = options.load(PlayerCount::new(1)?)?;
    let mut sim = Simulation::from_definition(&definition);
    let initial = sim.snapshot();
    let mut replay = if suite.verify_replay {
        Some(nfm_sim::rollback::SyncTest::new(
            Simulation::from_definition(&definition),
        )?)
    } else {
        None
    };
    let mut accumulators: Vec<_> = initial
        .cars
        .iter()
        .skip(1)
        .map(|car| Accumulator {
            result: CarResult {
                player: car.id.0,
                model: options
                    .cars
                    .get(usize::from(car.id.0))
                    .or_else(|| options.cars.first())
                    .cloned()
                    .unwrap_or_default(),
                ..Default::default()
            },
            last: [car.body.x, car.body.z],
            ..Default::default()
        })
        .collect();
    let start = Instant::now();
    for frame in 1..=u32::from(suite.seconds) * hz {
        sim.step([Input::NEUTRAL]);
        let state = sim.snapshot();
        if let Some(replay) = &mut replay {
            replay.step([Input::NEUTRAL])?;
            if state != replay.snapshot() {
                return Err(format!(
                    "{} seed={seed} hz={hz} frame={frame}: replay mismatch",
                    case.name
                )
                .into());
            }
        }
        let plans = sim.ai_plans();
        for (accumulator, car) in accumulators.iter_mut().zip(state.cars.iter().skip(1)) {
            accumulator.observe(
                car,
                definition.cars()[usize::from(car.id.0)].maximum_damage(),
                frame,
                hz,
                plans.iter().find(|(id, _)| *id == car.id).and_then(|p| p.1),
            );
        }
    }
    let evaluation_wall_seconds = start.elapsed().as_secs_f64();
    let state = sim.snapshot();
    let cars = accumulators
        .into_iter()
        .zip(state.cars.iter().skip(1))
        .map(|(stat, car)| stat.finish(car, hz))
        .collect();
    Ok(Run {
        case: case.name.clone(),
        seed,
        tick_hz: hz,
        wheel_rotation: rotation,
        content_fingerprint: definition.fingerprint(),
        duration_seconds: suite.seconds,
        evaluation_wall_seconds,
        final_checksum: format!("{:016x}", state.digest()),
        cars,
    })
}
fn validate(suite: &Suite) -> Result<()> {
    if !(1..=600).contains(&suite.seconds)
        || suite.seeds.is_empty()
        || suite.tick_rates.is_empty()
        || suite.wheel_rotations.as_ref().is_some_and(Vec::is_empty)
        || suite.cases.is_empty()
        || suite.tick_rates.iter().any(|hz| !(20..=240).contains(hz))
    {
        return Err(
            "AI evaluation needs cases, seeds, valid tick rates, nonempty rotation selections and 1–600 seconds per run".into(),
        );
    }
    Ok(())
}
pub(super) fn run(path: &Path) -> Result<()> {
    let suite: Suite = toml::from_str(&std::fs::read_to_string(path)?)?;
    validate(&suite)?;
    let mut report = Report {
        verify_replay: suite.verify_replay,
        runs: Vec::new(),
    };
    for case in &suite.cases {
        for &seed in &suite.seeds {
            for &hz in &suite.tick_rates {
                for &rotation in suite
                    .wheel_rotations
                    .as_deref()
                    .unwrap_or(std::slice::from_ref(&case.race.wheel_rotation))
                {
                    let run = evaluate(case, seed, hz, rotation, &suite)?;
                    eprintln!(
                        "{} seed={seed} hz={hz} rotation={rotation:?}: {}/{} completed a lap, {} wasted",
                        case.name,
                        run.cars
                            .iter()
                            .filter(|c| c.first_lap_seconds.is_some())
                            .count(),
                        run.cars.len(),
                        run.cars.iter().filter(|c| c.wasted).count()
                    );
                    report.runs.push(run);
                }
            }
        }
    }
    println!("{}", toml::to_string(&report)?);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn power_thresholds_are_percentages_of_98_and_stop_at_elimination() {
        let definition =
            nfm_sim::definition::RaceDefinition::practice(PlayerCount::new(1).unwrap());
        let mut car = Simulation::from_definition(&definition)
            .snapshot()
            .cars
            .remove(0);
        let mut accumulator = Accumulator::default();
        for (frame, fraction) in [0.79, 0.85, 0.95].into_iter().enumerate() {
            car.physics.power = 98.0 * fraction;
            accumulator.observe(
                &car,
                definition.cars()[0].maximum_damage(),
                u32::try_from(frame + 1).unwrap(),
                20,
                None,
            );
        }
        car.progress.eliminated_at = Some(4);
        car.physics.power = 0.0;
        accumulator.observe(&car, definition.cars()[0].maximum_damage(), 4, 20, None);
        let result = accumulator.finish(&car, 20);
        assert!((result.active_seconds - 0.15).abs() < 1e-9);
        assert!((result.power_below_80_percent_seconds - 0.05).abs() < 1e-9);
        assert!((result.power_below_90_percent_seconds - 0.10).abs() < 1e-9);
        assert!((result.power_below_80_percent_fraction - 1.0 / 3.0).abs() < 1e-9);
    }
    #[test]
    fn repair_latency_includes_waiting_and_keeps_unfinished_requests_visible() {
        let mut timing = RepairTiming::default();
        timing.observe(Some(100), 0, 101, 20);
        timing.observe(Some(100), 0, 110, 20);
        timing.observe(Some(100), 1, 120, 20);
        assert_eq!(timing.requests, 1);
        assert_eq!(timing.completed_delays, vec![1.0]);
        assert!(timing.unresolved(121, 20).is_none());
        timing.observe(None, 1, 121, 20);
        timing.observe(Some(140), 1, 141, 20);
        assert_eq!(timing.requests, 2);
        assert_eq!(timing.unresolved(200, 20), Some(3.0));
        assert_eq!(
            timing.completed_delays.len(),
            1,
            "unfinished repairs are not reported as successes"
        );
    }
    #[test]
    fn real_evaluation_replays_and_reports_identical_simulation_results() {
        let suite: Suite = toml::from_str(
            r#"
seconds=1
seeds=[4]
tick_rates=[120]
verify_replay=true
[[cases]]
name="smoke"
[cases.race]
stage="practice"
bots=1
ai=[{preset="racer"}]
"#,
        )
        .unwrap();
        validate(&suite).unwrap();
        let mut fingerprints = Vec::new();
        for rotation in [
            WheelRotation::Compression,
            WheelRotation::CompressionWithStretch,
        ] {
            let first = evaluate(&suite.cases[0], 4, 120, rotation, &suite).unwrap();
            let second = evaluate(&suite.cases[0], 4, 120, rotation, &suite).unwrap();
            assert_eq!(first.wheel_rotation, rotation);
            assert_eq!(first.final_checksum, second.final_checksum);
            assert_eq!(first.content_fingerprint, second.content_fingerprint);
            assert_eq!(first.cars.len(), 1);
            assert!((first.cars[0].active_seconds - 1.0).abs() < f64::EPSILON);
            assert_eq!(first.cars, second.cars);
            assert!(toml::to_string(&first).is_ok());
            fingerprints.push(first.content_fingerprint);
        }
        assert_ne!(fingerprints[0], fingerprints[1]);
    }
}
