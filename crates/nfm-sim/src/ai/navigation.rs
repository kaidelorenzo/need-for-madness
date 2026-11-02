//! Checkpoint-bounded route tracking with corner preview; no stage-specific shortcuts.
mod pursuit;
mod reacquire;
use super::{Context, DriveGoal, GoalKind, distance};
use crate::{
    race::{Progress, Track},
    world::WorldPose,
};

#[derive(Clone, Copy)]
pub(super) struct RoutePlan {
    pub goal: DriveGoal,
    pub corridor: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Navigation {
    pub route: usize,
    pub checkpoint: usize,
    pub lap: u8,
    pub initialized: bool,
}
impl Navigation {
    pub fn digest(&self, d: &mut crate::digest::Digest) {
        d.u64(self.route as u64);
        d.u64(self.checkpoint as u64);
        d.byte(self.lap);
        d.flag(self.initialized);
    }
    pub(super) fn target(
        &mut self,
        pose: WorldPose,
        progress: &Progress,
        track: &Track,
        radius: u16,
        corridor: u16,
    ) -> [i32; 2] {
        let route = track.racing_route();
        let cp = track
            .next_checkpoint(progress)
            .expect("validated checkpoint progress");
        let Some(gate) = route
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
                route.iter().rposition(|point| point.kind > 0)
            } else {
                route
                    .iter()
                    .enumerate()
                    .filter(|(_, point)| point.kind > 0)
                    .nth(progress.next_checkpoint - 1)
                    .map(|(index, _)| index)
            };
            self.route = previous.map_or(0, |index| (index + 1) % route.len());
            // Reacquire only within the current checkpoint leg. Finished gates
            // and decorative/off-route markers must never attract navigation.
            let mut index = self.route;
            let mut nearest = f64::INFINITY;
            for _ in 0..route.len() {
                let point = &route[index];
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
                index = (index + 1) % route.len();
            }
            self.checkpoint = progress.next_checkpoint;
            self.lap = progress.completed_laps;
            self.initialized = true;
        }
        self.route %= route.len();
        for _ in 0..route.len() {
            let point = &route[self.route];
            let target = crate::world::position(point.position);
            let previous = (1..=route.len())
                .map(|offset| (self.route + route.len() - offset) % route.len())
                .find(|&index| route[index].kind != -3)
                .unwrap_or(self.route);
            let previous = crate::world::position(route[previous].position);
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
            // route while in the corridor. After a wide corner we can also
            // reacquire its outgoing leg if already past the approach plane
            // and facing along that road, even after being knocked outside
            // the corridor. Gates are never skipped.
            let passed = length2 > 1.0
                && delta[0] * segment[0] + delta[1] * segment[1] >= 0.0
                && (cross * cross <= f64::from(corridor).powi(2) * length2
                    || (1..route.len())
                        .map(|offset| (self.route + offset) % route.len())
                        .find(|&index| route[index].kind != -3)
                        .is_some_and(|next| {
                            reacquire::outgoing(
                                pose,
                                target,
                                crate::world::position(route[next].position),
                            )
                        }));
            if self.route == gate
                || (point.kind != -3
                    && distance(pose.position, [target[0] as f32, target[2] as f32])
                        > f64::from(radius)
                    && !passed)
            {
                break;
            }
            self.route = (self.route + 1) % route.len();
        }
        let point = crate::world::position(route[self.route].position);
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
        let direct = [x, z];
        let ([mut x, mut z], mut next) = if self.initialized {
            pursuit::target(
                ctx.track,
                self.route,
                ctx.me.position,
                ctx.me.speed,
                config.lookahead_ms,
                config.corridor_width,
                [x, z],
            )
        } else {
            ([x, z], None)
        };
        // A lookahead target is a direct steering chord, not permission to
        // cut through a wall between route segments. Retain the authored
        // approach when that chord is blocked; obstacle planning still owns
        // detours around a blocked route itself.
        if [x, z] != direct
            && ctx
                .geometry()
                .wall_clearance(
                    ctx.me.position,
                    [x as f32, ctx.me.position[1], z as f32],
                    ctx.me.radius,
                )
                .is_some()
        {
            [x, z] = direct;
            next = pursuit::continuation(ctx.track, self.route);
        }
        let route = ctx.track.racing_route();
        let approach = self
            .initialized
            .then(|| {
                (1..=route.len())
                    .map(|offset| (self.route + route.len() - offset) % route.len())
                    .find(|&index| route[index].kind != -3)
                    .map(|index| crate::world::position(route[index].position))
            })
            .flatten();
        DriveGoal {
            approach,
            target: [x, ctx.me.position[1] as i32, z],
            next,
            speed_limit: None,
            kind: GoalKind::Race,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::RoutePoint;
    fn wide_corner(yaw: f32, z: f32, gate: bool) -> [i32; 2] {
        let track = Track {
            route: vec![
                RoutePoint {
                    position: [0, 250, 0],
                    kind: 1,
                },
                RoutePoint {
                    position: [0, 250, 10000],
                    kind: i8::from(gate),
                },
                RoutePoint {
                    position: [-10000, 250, 10000],
                    kind: 1,
                },
            ],
            ..Track::default()
        };
        let mut navigation = Navigation {
            route: 1,
            checkpoint: 1,
            initialized: true,
            ..Navigation::default()
        };
        navigation.target(
            WorldPose {
                position: [-3000., 0., z],
                yaw,
                pitch: 0.,
                roll: 0.,
            },
            &Progress {
                next_checkpoint: 1,
                ..Progress::default()
            },
            &track,
            700,
            2000,
        )
    }
    #[test]
    fn rejoins_the_outgoing_leg_after_a_wide_corner_but_cannot_skip_a_gate() {
        assert_eq!(wide_corner(90., -11000., false), [-10000, -10000]);
        assert_eq!(wide_corner(270., -11000., false), [0, -10000]);
        assert_eq!(wide_corner(90., -9000., false), [0, -10000]);
        assert_eq!(wide_corner(90., -11000., true), [0, -10000]);
        // A collision can throw us much wider than the authored corridor.
        // Continue along the outgoing leg instead of returning to the corner.
        assert_eq!(wide_corner(90., -15000., false), [-10000, -10000]);
        assert_eq!(wide_corner(90., -15000., true), [0, -10000]);
    }
}
