use super::{Context, DriveGoal, GoalKind, distance};
use crate::{
    legacy_physics::Body,
    race::{Progress, Track},
};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Navigation {
    pub route: usize,
    pub checkpoint: usize,
    pub lap: u8,
}
impl Navigation {
    pub(super) fn target(
        &mut self,
        body: &Body,
        progress: &Progress,
        track: &Track,
        radius: u16,
    ) -> [i32; 2] {
        let cp = &track.checkpoints[progress.next_checkpoint];
        let Some(gate) = track
            .route
            .iter()
            .enumerate()
            .filter(|(_, point)| point.kind > 0)
            .nth(progress.next_checkpoint)
            .map(|(index, _)| index)
        else {
            return [cp.x, cp.z];
        };
        if self.checkpoint != progress.next_checkpoint || self.lap != progress.completed_laps {
            self.route = if progress.next_checkpoint == 0 {
                track.route.iter().rposition(|point| point.kind > 0)
            } else {
                track
                    .route
                    .iter()
                    .enumerate()
                    .filter(|(_, point)| point.kind > 0)
                    .nth(progress.next_checkpoint - 1)
                    .map(|(index, _)| index)
            }
            .map_or(0, |index| (index + 1) % track.route.len());
            self.checkpoint = progress.next_checkpoint;
            self.lap = progress.completed_laps;
        }
        self.route %= track.route.len();
        // Intermediate route markers guide ramps/corners. Never skip the required
        // gate: the race rules, rather than proximity, advance checkpoint progress.
        for _ in 0..track.route.len() {
            let point = &track.route[self.route];
            if self.route == gate
                || distance(body, [point.position[0], point.position[2]]) > f64::from(radius)
            {
                break;
            }
            self.route = (self.route + 1) % track.route.len();
        }
        let point = &track.route[self.route];
        [point.position[0], point.position[2]]
    }

    pub fn goal(&mut self, ctx: &Context<'_>, config: &super::config::Racing) -> DriveGoal {
        let [x, z] = self.target(ctx.body, ctx.progress, ctx.track, config.waypoint_radius);
        DriveGoal {
            target: [x, ctx.body.y, z],
            kind: GoalKind::Race,
        }
    }
}
