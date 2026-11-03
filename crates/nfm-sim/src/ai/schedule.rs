//! Stable phases for complete, synchronous planning checks; no wall-clock budgets.
use super::Context;

#[derive(Clone, Copy)]
pub(super) enum Check {
    Driving,
    Maneuver,
    Navigation,
}
impl Check {
    const fn index(self) -> u32 {
        match self {
            Self::Driving => 0,
            Self::Maneuver => 1,
            Self::Navigation => 2,
        }
    }
}
fn phase(period: u32, rank: u32, count: u32, check: Check) -> u32 {
    // Interleave decision types as well as cars. Offsetting by period/3 would
    // put different cars back on the same ticks for common roster sizes.
    (u64::from(rank * 3 + check.index()) * u64::from(period) / u64::from(count.max(1) * 3)) as u32
}
fn slot(ctx: &Context<'_>, period: u32, check: Check) -> u32 {
    // Keep eliminated bots in the roster so their loss cannot shift everyone
    // else's phase. Humans do not perform these planning checks.
    let mut bots = ctx.cars.iter().filter(|car| !car.human);
    // Preserve the leading bot's driving phase while spreading the others.
    let first = bots.clone().next().map_or(0, |car| u32::from(car.id.0));
    let count = bots.clone().count() as u32;
    let rank = bots.position(|car| car.id == ctx.me.id).unwrap_or(0) as u32;
    (first % period + phase(period, rank, count, check)) % period
}
pub(super) fn started(ctx: &Context<'_>, check: Check) {
    let kind = match check {
        Check::Driving => "driving",
        Check::Maneuver => "maneuver",
        Check::Navigation => "navigation",
    };
    tracing::trace!(target: "nfm_sim::ai::checks", tick = ctx.progress.elapsed_ticks,
        player = ctx.me.id.0, kind, "planning check");
}
pub(super) fn due(ctx: &Context<'_>, period: u32, check: Check) -> bool {
    ctx.progress.elapsed_ticks % period == slot(ctx, period, check)
}
/// The next phase is strictly in the future; a check never repeats this tick.
pub(super) fn next_in(ctx: &Context<'_>, period: u32, check: Check) -> u32 {
    let elapsed = ctx.progress.elapsed_ticks % period;
    (slot(ctx, period, check) + period - elapsed - 1) % period + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cars_and_decisions_fill_the_interval_instead_of_clustering_at_its_start() {
        let mut load = [0_u32; 18];
        for rank in 0..6 {
            assert_eq!(phase(18, rank, 6, Check::Driving), rank * 3);
            for check in [Check::Driving, Check::Maneuver, Check::Navigation] {
                load[phase(18, rank, 6, check) as usize] += 1;
            }
        }
        assert_eq!(load, [1; 18]);
    }

    #[test]
    fn phases_remain_balanced_for_small_periods_and_large_rosters() {
        for period in 1..=120 {
            for count in 1..=32 {
                let mut load = vec![0_u32; period as usize];
                for rank in 0..count {
                    for check in [Check::Driving, Check::Maneuver, Check::Navigation] {
                        load[phase(period, rank, count, check) as usize] += 1;
                    }
                }
                assert!(load.iter().max().unwrap() - load.iter().min().unwrap() <= 1);
            }
        }
    }
    #[test]
    fn roster_phases_ignore_humans_and_survive_eliminations() {
        use crate::{
            ai::perception::TrackIndex,
            car::CarDefinition,
            definition::RaceDefinition,
            input::Input,
            race::{Simulation, Track},
        };
        let def = RaceDefinition::new(Track::default(), vec![CarDefinition::tornado(); 8], 0)
            .unwrap()
            .with_bots(6)
            .unwrap();
        let mut sim = Simulation::from_definition(&def);
        sim.step([Input::NEUTRAL; 2]);
        let mut cars = sim.ai_observations().to_vec();
        let state = sim.snapshot();
        let index = TrackIndex::new(def.track());
        for eliminated in [false, true] {
            cars[2].active = !eliminated;
            for rank in 0..6 {
                let me = &cars[rank + 2];
                let mut progress = state.cars[rank + 2].progress.clone();
                for elapsed in 0..36 {
                    progress.elapsed_ticks = elapsed;
                    let ctx = Context {
                        prediction: None,
                        me,
                        cars: &cars,
                        progress: &progress,
                        track: def.track(),
                        index: &index,
                        race: &state.race,
                        hz: 120,
                    };
                    assert_eq!(slot(&ctx, 18, Check::Driving), (2 + rank as u32 * 3) % 18);
                    for check in [Check::Driving, Check::Maneuver, Check::Navigation] {
                        let next = next_in(&ctx, 18, check);
                        assert!((1..=18).contains(&next));
                        assert_eq!((elapsed + next) % 18, slot(&ctx, 18, check));
                        assert_eq!(due(&ctx, 18, check), elapsed % 18 == slot(&ctx, 18, check));
                    }
                }
            }
        }
    }
}
