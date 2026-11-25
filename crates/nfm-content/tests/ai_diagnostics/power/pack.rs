//! First-lap power exposure and takeoff diagnostics in mixed traffic.
use super::*;

#[derive(Default)]
struct PackLap {
    finish: Option<(u32, &'static str)>,
    below80: u32,
    minimum_power: Option<f32>,
    low_since: Option<u32>,
    longest_low: (u32, u32),
    peak_damage: i32,
    checkpoints: usize,
}

impl PackLap {
    fn observe(&mut self, tick: u32, car: &CarSnapshot, gates: usize) {
        self.minimum_power = Some(
            self.minimum_power
                .map_or(car.physics.power, |power| power.min(car.physics.power)),
        );
        if car.physics.power < 0.8 * 98.0 {
            self.below80 += 1;
            let start = *self.low_since.get_or_insert(tick);
            if tick - start + 1 > self.longest_low.1 - self.longest_low.0 {
                self.longest_low = (start, tick + 1);
            }
        } else {
            self.low_since = None;
        }
        self.peak_damage = self.peak_damage.max(car.physics.hitmag);
        self.checkpoints =
            usize::from(car.progress.completed_laps) * gates + car.progress.next_checkpoint;
        if car.progress.completed_laps > 0 || car.progress.eliminated_at.is_some() {
            let outcome = if car.progress.completed_laps > 0 {
                "lap"
            } else {
                "eliminated"
            };
            self.finish = Some((tick, outcome));
        }
    }
}

#[test]
#[ignore = "first-lap power exposure, progress and damage in mixed traffic"]
fn report_pack_lap_power() {
    const HZ: u32 = 120;
    const LIMIT: u32 = HZ * 90;
    for stage in [1, 17, 7] {
        for seed in [0, 1, 2] {
            let definition = crate::definition(stage, HZ, seed, 6, true);
            let mut sim = Simulation::from_definition(&definition);
            let mut samples = std::array::from_fn::<_, 6, _>(|_| PackLap::default());
            for tick in 1..=LIMIT {
                sim.step([Input::NEUTRAL]);
                let snapshot = sim.snapshot();
                for (sample, car) in samples.iter_mut().zip(&snapshot.cars[1..]) {
                    if sample.finish.is_none() {
                        sample.observe(tick, car, definition.track().checkpoints.len());
                    }
                }
                if samples.iter().all(|sample| sample.finish.is_some()) {
                    break;
                }
            }
            for (sample, model) in samples.iter().zip(&CAR_NAMES[1..=6]) {
                let (start, end) = sample.longest_low;
                let (ticks, outcome) = sample.finish.unwrap_or((LIMIT, "timeout"));
                println!(
                    "PACK_LAP stage={stage} seed={seed} model={model} outcome={outcome} ticks={ticks} gates={} peak_damage={} minimum={:.1} below80_ticks={} longest_low={start}..{end}",
                    sample.checkpoints,
                    sample.peak_damage,
                    sample.minimum_power.unwrap(),
                    sample.below80,
                );
            }
        }
    }
}

#[test]
#[ignore = "run-up, flight and refill traces for the sustained pack power deficits"]
fn report_pack_power_opportunities() {
    const HZ: u32 = 120;
    for (stage, seed, subjects) in [
        (1, 0, &[2, 4][..]),
        (17, 0, &[3, 4][..]),
        (17, 1, &[3, 5][..]),
        (17, 2, &[1, 3][..]),
    ] {
        let definition = crate::definition(stage, HZ, seed, 6, true);
        let track = definition.track();
        let index = nfm_sim::ai::perception::TrackIndex::new(track);
        let view = index.view(track);
        let mut sim = Simulation::from_definition(&definition);
        let mut previous = sim.snapshot();
        for tick in 1..=HZ * 90 {
            sim.step([Input::NEUTRAL]);
            let snapshot = sim.snapshot();
            for &slot in subjects {
                let car = &snapshot.cars[slot];
                let before = &previous.cars[slot];
                if before.progress.completed_laps > 0 || before.progress.eliminated_at.is_some() {
                    continue;
                }
                let ai = car.ai.as_ref().unwrap();
                let old_ai = before.ai.as_ref().unwrap();
                let supported = car.physics.wtouch || car.physics.mtouch;
                let was_supported = before.physics.wtouch || before.physics.mtouch;
                let landed = supported && !was_supported;
                let launched = !supported && was_supported;
                let award = car.physics.power > before.physics.power;
                let damage = car.physics.hitmag > before.physics.hitmag;
                let wall = car.touching_wall();
                let peer_hit = car
                    .progress
                    .last_collision
                    .filter(|credit| Some(*credit) != before.progress.last_collision);
                let stunt = car.physics.stunt_progress();
                if tick % HZ != 0
                    && !award
                    && !launched
                    && !landed
                    && !damage
                    && ai.objective() == old_ai.objective()
                    && car.progress.next_checkpoint == before.progress.next_checkpoint
                {
                    continue;
                }
                let me = &sim.ai_observations()[slot];
                #[allow(
                    clippy::cast_precision_loss,
                    reason = "Authored track coordinates fit in f32"
                )]
                let gate = track
                    .next_checkpoint(&before.progress)
                    .map_or(me.position, |gate| {
                        nfm_sim::world::position([gate.x, gate.y, gate.z]).map(|axis| axis as f32)
                    });
                let ramps: Vec<_> = if supported && tick % HZ == 0 {
                    view.launches(me, 12_000.0, gate)
                        .into_iter()
                        .filter(|launch| {
                            view.project(launch.exit, me.pose.yaw, &before.progress)
                                .zip(me.route)
                                .is_some_and(|(exit, here)| {
                                    exit.distance > here.distance
                                        && exit.distance <= here.distance + here.distance_to_gate
                                })
                        })
                        .map(|launch| (launch.ramp, launch.landing.seconds))
                        .collect()
                } else {
                    Vec::new()
                };
                println!(
                    "PACK_JUMP stage={stage} seed={seed} model={} tick={tick} gate={} z={:.0} x={:.0} speed={:.0} power={:.1} reserve={} damage={} wall={wall} peer={peer_hit:?} goal={:?} move={:?} controller={:?} pending={} support={supported} takeoff={launched} landing={landed} award={award} ramps={ramps:?}",
                    CAR_NAMES[slot],
                    car.progress.next_checkpoint,
                    car.body.z,
                    car.body.x,
                    car.physics.speed,
                    car.physics.power,
                    car.physics.xtpower,
                    car.physics.hitmag,
                    ai.objective(),
                    ai.goal(),
                    ai.controller(),
                    stunt.pending,
                );
            }
            if subjects.iter().all(|&slot| {
                let progress = &snapshot.cars[slot].progress;
                progress.completed_laps > 0 || progress.eliminated_at.is_some()
            }) {
                break;
            }
            previous = snapshot;
        }
    }
}

#[test]
#[ignore = "neutral continuation from the first pack takeoff, without peer contact"]
fn report_pack_takeoff_coast() {
    const HZ: u32 = 120;
    for (stage, slot) in [(1, 2), (1, 4), (17, 3), (17, 4), (17, 6)] {
        let definition = crate::definition(stage, HZ, 0, 6, true);
        let mut sim = Simulation::from_definition(&definition);
        let model = CAR_NAMES[slot];
        for tick in 1..=HZ * 6 {
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            let car = &state.cars[slot];
            if car.physics.wtouch
                || car.physics.mtouch
                || !matches!(
                    car.ai.as_ref().unwrap().objective(),
                    Some(GoalKind::Power(_))
                )
            {
                continue;
            }
            let mut forecast = sim.forecast(car.id).unwrap();
            let mut support = None;
            let mut wall = None;
            for after in 1..=HZ * 4 {
                forecast.step(Input::NEUTRAL);
                if forecast.dynamics().wtouch || forecast.dynamics().mtouch {
                    support.get_or_insert((after, forecast.position()));
                }
                if forecast.wall_contact() {
                    wall = Some((after, forecast.position()));
                    break;
                }
            }
            println!(
                "PACK_COAST stage={stage} model={model} tick={tick} takeoff={:?} support={support:?} wall={wall:?}",
                car.world_pose().position,
            );
            break;
        }
    }
}

#[test]
fn stage_one_racer_clears_crest_traffic_and_refills_with_rollback() {
    use crate::traffic::{advance, restored};
    use nfm_sim::rollback::RollbackState;

    const CANYENARO: usize = 2;
    const HZ: u32 = 120;
    const RUN_UP_FRAME: u32 = 420;
    let definition = crate::definition(1, HZ, 0, 6, true);
    let mut sim = RollbackState::new(Simulation::from_definition(&definition));
    while sim.frame() < RUN_UP_FRAME {
        advance(&mut sim);
    }
    let run_up = sim.snapshot();
    let mut power = run_up.cars[CANYENARO].physics.power;
    let mut refilled = false;
    while sim.frame() < HZ * 7 {
        advance(&mut sim);
        let state = sim.snapshot();
        let car = &state.cars[CANYENARO];
        assert!(
            car.progress.last_collision.is_none(),
            "peer contact at {}",
            state.frame
        );
        assert!(!car.touching_wall(), "wall contact at {}", state.frame);
        assert_eq!(car.physics.hitmag, 0, "damage at {}", state.frame);
        refilled |= car.physics.power > power;
        power = car.physics.power;
    }
    assert!(refilled, "the clean approach should still earn stunt power");
    while sim.frame() < HZ * 12 && sim.snapshot().cars[CANYENARO].progress.next_checkpoint == 0 {
        advance(&mut sim);
    }
    let finish = sim.snapshot();
    assert!(finish.cars[CANYENARO].progress.next_checkpoint > 0);
    let mut replay = restored(&definition, run_up);
    while replay.frame() < finish.frame {
        advance(&mut replay);
    }
    assert_eq!(replay.snapshot(), finish);
}

#[test]
fn max_revenge_scores_without_hitting_the_garden_wall() {
    use crate::traffic::{advance, restored};
    use nfm_sim::rollback::RollbackState;

    const MAX_REVENGE: usize = 5;
    const HZ: u32 = 120;
    let definition = crate::definition(17, HZ, 1, 6, true);
    let mut sim = RollbackState::new(Simulation::from_definition(&definition));
    let takeoff = (0..HZ * 25)
        .find_map(|_| {
            advance(&mut sim);
            let state = sim.snapshot();
            let car = &state.cars[MAX_REVENGE];
            (car.progress.next_checkpoint == 2
                && (21_000.0..22_500.0).contains(&car.body.z)
                && !car.physics.wtouch
                && !car.physics.mtouch)
                .then_some(state)
        })
        .expect("take off from the third-leg ramp in the seed-1 pack");
    let damage = takeoff.cars[MAX_REVENGE].physics.hitmag;
    let reserve = takeoff.cars[MAX_REVENGE].physics.xtpower;
    let finish = (0..HZ * 4)
        .find_map(|_| {
            advance(&mut sim);
            let state = sim.snapshot();
            let car = &state.cars[MAX_REVENGE];
            assert!(
                !car.touching_wall(),
                "wall contact at frame {}",
                state.frame
            );
            assert_eq!(
                car.physics.hitmag, damage,
                "damage at frame {}",
                state.frame
            );
            if car.physics.xtpower > reserve {
                assert!(car.physics.wtouch || car.physics.mtouch);
                assert!(!car.physics.capsized);
                assert_eq!(car.physics.power, 98.0);
                Some(state)
            } else {
                None
            }
        })
        .expect("bank the recorded Garden jump");
    let mut replay = restored(&definition, takeoff);
    while replay.frame() < finish.frame {
        advance(&mut replay);
    }
    assert_eq!(replay.snapshot(), finish);
}
