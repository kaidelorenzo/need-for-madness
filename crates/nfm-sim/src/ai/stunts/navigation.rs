//! Mad.drive's left/right trick inputs translate the chassis as well as rolling it.
//! Predict that authored displacement to choose a useful complete roll, not a yaw teleport.
//! Source: <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L409>
use super::super::{
    Context, DriveGoal, GoalKind,
    config::{Maneuver, Stunts},
    perception::Landing,
};
pub(super) fn maneuver(
    ctx: &Context<'_>,
    config: &Stunts,
    goal: Option<DriveGoal>,
    landing: Landing,
) -> Option<Maneuver> {
    let goal = goal?;
    let target = if goal.kind == GoalKind::Race {
        ctx.geometry()
            .project(landing.surface.position, ctx.me.pose.yaw, ctx.progress)?
            .center
    } else {
        goal.target.map(|v| v as f32)
    };
    let yaw = ctx.me.pose.yaw.to_radians();
    let error = (landing.surface.position[0] - target[0]) * libm::cosf(yaw)
        - (landing.surface.position[2] - target[2]) * libm::sinf(yaw);
    // The chassis radius provides a useful dead band, independent of tick rate.
    if error.abs() < 2.0 * ctx.me.radius {
        return None;
    }
    let shift = ctx.me.handling.airc as f32
        * crate::race::LEGACY_UPDATES_PER_SECOND
        * f32::from(config.maneuver_ms)
        / 1000.0;
    config
        .maneuvers
        .iter()
        .copied()
        .filter_map(|maneuver| {
            let direction = match maneuver {
                Maneuver::RollLeft => -1.0,
                Maneuver::RollRight => 1.0,
                _ => return None,
            };
            let after = (error + direction * shift).abs();
            (after < error.abs()).then_some((maneuver, after))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(maneuver, _)| maneuver)
}
