use super::{Context, DriveGoal, GoalKind, distance};
use crate::{
    race::{Progress, Track},
    world::WorldPose,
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
        pose: WorldPose,
        progress: &Progress,
        track: &Track,
        radius: u16,
    ) -> [i32; 2] {
        let cp = track
            .next_checkpoint(progress)
            .expect("validated checkpoint progress");
        let Some(gate) = track
            .route
            .iter()
            .enumerate()
            .filter(|(_, point)| point.kind > 0)
            .nth(progress.next_checkpoint)
            .map(|(index, _)| index)
        else {
            let point = crate::world::position([cp.x, cp.y, cp.z]);
            return [point[0], point[2]];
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
            if self.route == gate || {
                let target = crate::world::position(point.position);
                distance(pose.position, [target[0] as f32, target[2] as f32]) > f64::from(radius)
            } {
                break;
            }
            self.route = (self.route + 1) % track.route.len();
        }
        let point = &track.route[self.route];
        let point = crate::world::position(point.position);
        [point[0], point[2]]
    }

    pub fn goal(&mut self, ctx: &Context<'_>, config: &super::config::Racing) -> DriveGoal {
        let [x, z] = self.target(ctx.me.pose, ctx.progress, ctx.track, config.waypoint_radius);
        DriveGoal {
            target: [x, ctx.me.position[1] as i32, z],
            kind: GoalKind::Race,
        }
    }
}
