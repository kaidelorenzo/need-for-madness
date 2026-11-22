//! Ordered, bounded refinements of driving intent. No planner writes vehicle state.
pub(super) mod clearance;
mod corners;
#[cfg(test)]
pub(super) use clearance::endpoint as clearance_endpoint;
pub(super) mod investment;
pub(super) mod obstacles;
mod stability;
mod traffic;
use super::{
    Context, DriveGoal, GoalKind,
    config::{Driving, DrivingPolicy},
    distance, heading_error,
};

/// Live driving qualifies obstacle probes; proposals defer physics validation
/// to their enclosing route.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::ai) enum Evaluation {
    Live,
    Direct,
    Follow,
    /// The exact current motion already has a terrain proof.
    FollowQualified,
    Detour,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RouteSegment {
    pub origin: [i32; 2],
    pub corners: [[i32; 2]; 2],
    /// Extra preferred space used by this route, beyond the actual car footprint.
    pub clearance: u16,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PolicyMemory {
    Stateless,
    Obstacles {
        blocked: bool,
        waypoint: Option<RouteSegment>,
    },
}
impl PolicyMemory {
    pub fn new(policy: &DrivingPolicy) -> Self {
        match policy {
            DrivingPolicy::Obstacles(_) => Self::Obstacles {
                blocked: false,
                waypoint: None,
            },
            _ => Self::Stateless,
        }
    }
}

/// Identity of moving traffic guidance, separate from static obstacle corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TrafficManeuver {
    Parallel,
    Avoid(crate::race::PlayerId),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct TrafficGuidance {
    pub maneuver: TrafficManeuver,
    /// Preserve the underlying static route while traffic changes its aim.
    pub obstacle_corner: Option<[i32; 2]>,
}
#[derive(Debug)]
pub(super) struct Plan {
    /// Retain intent when certifying commands: racing may follow onward route
    /// corners, while a resource approach must reach its launch/destination.
    pub kind: GoalKind,
    pub target: [i32; 2],
    pub origin: [f32; 2],
    pub next: Option<[i32; 2]>,
    /// Local path corner. Traffic detours change this as well as the steering
    /// target so predictive control follows the same path; slip correction does not.
    /// Only race checkpoints require collection; guidance corners can be replanned.
    pub arrival: [i32; 2],
    pub speed: f32,
    pub handbrake: bool,
    /// Optional fully checked prefix for a contact-dependent approach.
    pub checked: Option<super::execution::Execution>,
    pub traffic: Option<TrafficGuidance>,
    /// Resource trajectories share the configured traffic policy with steering.
    pub traffic_screen: Option<super::config::Traffic>,
}
impl Plan {
    pub fn new(ctx: &Context<'_>, config: &Driving, goal: DriveGoal) -> Self {
        let target = [goal.target[0], goal.target[2]];
        let sharp =
            heading_error(ctx.me.pose, target).unsigned_abs() > u32::from(config.corner_angle);
        let repair = matches!(goal.kind, GoalKind::Repair(_))
            && distance(ctx.me.position, target.map(|v| v as f32))
                < f64::from(config.slow_distance);
        let origin = goal
            .approach
            .map_or([ctx.me.position[0], ctx.me.position[2]], |p| {
                [p[0] as f32, p[2] as f32]
            });
        Self {
            kind: goal.kind,
            origin,
            target,
            next: goal.next.map(|p| [p[0], p[2]]),
            arrival: target,
            speed: f32::from(if sharp || repair {
                config.corner_speed
            } else {
                config.cruise_speed
            })
            .min(ctx.me.max_speed())
            .min(goal.speed_limit.map_or(f32::INFINITY, f32::from)),
            handbrake: false,
            checked: None,
            traffic: None,
            traffic_screen: None,
        }
    }
    pub fn limit(&mut self, speed: f32) {
        self.speed = self.speed.min(speed.max(0.0));
    }
}
/// Resource alignment points are advisory corners, not collection gates.
/// Follow their anchored incoming/outgoing path, keeping cross-track correction
/// local instead of aiming only at the far crest of a narrow run-up.
pub(super) fn preview_run_up(ctx: &Context<'_>, goal: DriveGoal, plan: &mut Plan) {
    if matches!(goal.kind, GoalKind::Power(_) | GoalKind::Repair(_))
        && let Some(next) = plan.next
    {
        corners::follow(ctx, plan, next, ctx.me.radius);
    }
}

pub(super) fn apply(
    ctx: &Context<'_>,
    driving: &Driving,
    goal: DriveGoal,
    policy: &DrivingPolicy,
    memory: &mut PolicyMemory,
    evaluation: Evaluation,
    plan: &mut Plan,
) {
    match policy {
        DrivingPolicy::Corners(config) => corners::apply(ctx, driving, goal, config, plan),
        DrivingPolicy::Traffic(config) => traffic::apply(ctx, goal, config, plan),
        DrivingPolicy::Obstacles(config) if evaluation != Evaluation::Direct => {
            let PolicyMemory::Obstacles { blocked, waypoint } = memory else {
                unreachable!("validated policy layout");
            };
            obstacles::apply(ctx, driving, config, blocked, waypoint, evaluation, plan);
        }
        DrivingPolicy::Obstacles(_) => {}
        DrivingPolicy::Stability(config) => stability::apply(ctx, config, plan),
    }
}
fn direction(position: [f32; 3], target: [i32; 2]) -> ([f64; 2], f64) {
    let delta = [
        f64::from(target[0]) - f64::from(position[0]),
        f64::from(target[1]) - f64::from(position[2]),
    ];
    let length = libm::sqrt(delta[0] * delta[0] + delta[1] * delta[1]);
    if length < 1.0 {
        ([0.0, -1.0], length)
    } else {
        ([delta[0] / length, delta[1] / length], length)
    }
}
fn aim(position: [f32; 3], direction: [f64; 2], length: f64) -> [i32; 2] {
    [
        (f64::from(position[0]) + direction[0] * length) as i32,
        (f64::from(position[2]) + direction[1] * length) as i32,
    ]
}
