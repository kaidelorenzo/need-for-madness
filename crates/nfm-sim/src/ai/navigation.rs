//! Checkpoint-bounded route tracking with corner preview; no stage-specific shortcuts.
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
    pub initialized: bool,
}
impl Navigation {
    pub(super) fn target(
        &mut self,
        pose: WorldPose,
        progress: &Progress,
        track: &Track,
        radius: u16,
        corridor: u16,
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
        if !self.initialized
            || self.checkpoint != progress.next_checkpoint
            || self.lap != progress.completed_laps
        {
            let previous = if progress.next_checkpoint == 0 {
                track.route.iter().rposition(|point| point.kind > 0)
            } else {
                track
                    .route
                    .iter()
                    .enumerate()
                    .filter(|(_, point)| point.kind > 0)
                    .nth(progress.next_checkpoint - 1)
                    .map(|(index, _)| index)
            };
            self.route = previous.map_or(0, |index| (index + 1) % track.route.len());
            // Reacquire only within the current checkpoint leg. Finished gates
            // and decorative/off-route markers must never attract navigation.
            let mut index = self.route;
            let mut nearest = f64::INFINITY;
            for _ in 0..track.route.len() {
                let point = &track.route[index];
                if point.kind != -3 {
                    let target = crate::world::position(point.position);
                    let d = distance(pose.position, [target[0] as f32, target[2] as f32]);
                    if d < nearest {
                        self.route = index;
                        nearest = d;
                    }
                }
                if index == gate {
                    break;
                }
                index = (index + 1) % track.route.len();
            }
            self.checkpoint = progress.next_checkpoint;
            self.lap = progress.completed_laps;
            self.initialized = true;
        }
        self.route %= track.route.len();
        for _ in 0..track.route.len() {
            let point = &track.route[self.route];
            let target = crate::world::position(point.position);
            let previous = crate::world::position(
                track.route[(self.route + track.route.len() - 1) % track.route.len()].position,
            );
            let segment = [
                f64::from(target[0] - previous[0]),
                f64::from(target[2] - previous[2]),
            ];
            let delta = [
                f64::from(pose.position[0]) - f64::from(target[0]),
                f64::from(pose.position[2]) - f64::from(target[2]),
            ];
            let length2 = segment[0] * segment[0] + segment[1] * segment[1];
            let cross = delta[0] * segment[1] - delta[1] * segment[0];
            // A jump can carry us over a marker without ever entering its
            // proximity radius. Crossing its approach plane still advances the
            // route, provided we remain in the corridor. Gates are never skipped.
            let passed = length2 > 1.0
                && delta[0] * segment[0] + delta[1] * segment[1] >= 0.0
                && cross * cross <= f64::from(corridor).powi(2) * length2;
            if self.route == gate
                || (point.kind != -3
                    && distance(pose.position, [target[0] as f32, target[2] as f32])
                        > f64::from(radius)
                    && !passed)
            {
                break;
            }
            self.route = (self.route + 1) % track.route.len();
        }
        let point = crate::world::position(track.route[self.route].position);
        [point[0], point[2]]
    }
    pub fn goal(&mut self, ctx: &Context<'_>, config: &super::config::Racing) -> DriveGoal {
        let [x, z] = self.target(
            ctx.me.pose,
            ctx.progress,
            ctx.track,
            config.waypoint_radius,
            config.corridor_width,
        );
        let next = if self.initialized {
            (1..ctx.track.route.len())
                .map(|offset| (self.route + offset) % ctx.track.route.len())
                .find(|&index| ctx.track.route[index].kind != -3)
                .map(|index| crate::world::position(ctx.track.route[index].position))
        } else {
            None
        };
        DriveGoal {
            target: [x, ctx.me.position[1] as i32, z],
            next,
            speed_limit: None,
            kind: GoalKind::Race,
        }
    }
}
