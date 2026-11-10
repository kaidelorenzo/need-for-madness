//! Spend repair time only when it fits the racing situation. No physics bonuses.
use super::super::Context;
use crate::ai::config::ResourceStrategy;

pub(in crate::ai) fn worthwhile(
    ctx: &Context<'_>,
    entry: [i32; 3],
    strategy: ResourceStrategy,
) -> bool {
    if strategy == ResourceStrategy::Survival {
        return true;
    }
    let Some(route) = ctx.me.route else {
        return true;
    };
    let view = ctx.geometry();
    let entry = entry.map(|v| v as f32);
    let Some(projected) = view.project(entry, ctx.me.pose.yaw, ctx.progress) else {
        return true;
    };
    let direct = super::distance(ctx.me.position, [entry[0], entry[2]]) as f32;
    // Distance which would also advance the racing route is not a repair detour.
    // Lateral displacement is paid on entry and on returning to the route.
    let forward = (projected.distance - route.distance).max(0.0);
    let extra = (direct - forward).max(0.0) + projected.lateral_offset.abs();
    let speed = ctx.me.powered_speed().max(1.0) * crate::race::LEGACY_UPDATES_PER_SECOND;
    let delay = extra / speed;
    let Some(remaining) = view.remaining_race_distance(ctx.progress, route) else {
        return true;
    };
    let my_finish = (remaining + route.lateral_offset.abs()) / speed;
    // Compare projected arrivals when anyone reaches the final lap; a lapped
    // racer does not get extra time just because its own final lap is distant.
    // Earlier repairs can repay their cost over subsequent laps.
    let rival = ctx
        .cars
        .iter()
        .filter(|car| car.id != ctx.me.id && car.active)
        .filter_map(|car| {
            let rival_route = car.route?;
            let gap = rival_route.distance - route.distance;
            Some(
                ((remaining - gap).max(0.0) + rival_route.lateral_offset.abs())
                    / (car.powered_speed().max(1.0) * crate::race::LEGACY_UPDATES_PER_SECOND),
            )
        })
        .min_by(f32::total_cmp);
    affordable(
        my_finish,
        delay,
        rival,
        ctx.laps_remaining() == 1
            || ctx.cars.iter().any(|car| {
                car.active
                    && car.progress / ctx.track.checkpoints.len()
                        >= usize::from(ctx.track.laps.saturating_sub(1))
            }),
        extra <= ctx.me.radius,
    )
}
fn affordable(
    my_finish: f32,
    delay: f32,
    rival: Option<f32>,
    race_finishing: bool,
    on_line: bool,
) -> bool {
    delay < my_finish
        && (!race_finishing || on_line || rival.is_none_or(|finish| my_finish + delay <= finish))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repair_delay_must_fit_the_racing_opportunity() {
        assert!(
            !affordable(2.0, 4.0, None, true, false),
            "finish is closer than the detour"
        );
        assert!(
            affordable(8.0, 2.0, Some(20.0), true, false),
            "comfortable lead can pay for repair"
        );
        assert!(
            !affordable(8.0, 2.0, Some(9.0), true, false),
            "repair throws away a close lead"
        );
        assert!(
            !affordable(12.0, 2.0, Some(9.0), true, false),
            "late trailing racer cannot afford the detour"
        );
        assert!(
            affordable(12.0, 0.0, Some(9.0), true, true),
            "on-line repair costs no race opportunity"
        );
        assert!(
            affordable(80.0, 2.0, Some(79.0), false, false),
            "earlier laps leave time to benefit"
        );
    }
    #[test]
    fn a_lapped_racer_considers_the_leaders_remaining_time() {
        for rival_lap in [1, 2] {
            let mut sim = crate::race::Simulation::default();
            let mut start = sim.snapshot();
            start.cars[0].progress.completed_laps = 1;
            start.cars[1].progress.completed_laps = rival_lap;
            sim.restore(&start);
            sim.step([crate::input::Input::NEUTRAL; 2]);
            let snapshot = sim.snapshot();
            let track = crate::race::Track::default();
            let index = crate::ai::perception::TrackIndex::new(&track);
            let ctx = Context {
                planning_lead: 0,
                prediction: None,
                progress: &snapshot.cars[0].progress,
                track: &track,
                cars: sim.ai_observations(),
                me: &sim.ai_observations()[0],
                hz: 120,
                index: &index,
                race: &snapshot.race,
            };
            assert_eq!(
                worthwhile(&ctx, [4000, 250, -6000], ResourceStrategy::RacePosition),
                rival_lap == 1
            );
            assert!(worthwhile(
                &ctx,
                [4000, 250, -6000],
                ResourceStrategy::Survival
            ));
        }
    }
}
