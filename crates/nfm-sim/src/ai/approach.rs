//! A committed alignment/run-up sequence, reusable for ordinary ramp goals.
use super::{Context, DriveGoal, GoalKind, perception::Launch};
use crate::digest::Digest;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Approach {
    pub ramp: usize,
    origin: [i32; 3],
    entry: [i32; 3],
    exit: [i32; 3],
    lateral_clearance: [i32; 2],
    running: bool,
}
impl Approach {
    pub fn new(launch: Launch, origin: [f32; 3]) -> Self {
        Self {
            ramp: launch.ramp,
            origin: origin.map(|v| v as i32),
            entry: launch.entry.map(|v| v as i32),
            exit: launch.exit.map(|v| v as i32),
            lateral_clearance: [
                launch.lateral_clearance[0].ceil() as i32,
                launch.lateral_clearance[1].floor() as i32,
            ],
            running: false,
        }
    }
    /// Keep the physical corridor stable. Driving owns steering lookahead and
    /// slip compensation; a moving steering point is not a new route corner.
    pub fn goal(
        &self,
        me: &super::Observation,
        kind: GoalKind,
        onward: Option<[i32; 3]>,
    ) -> DriveGoal {
        DriveGoal {
            approach: Some(if self.running {
                self.entry
            } else {
                self.origin
            }),
            target: self.checkpoint(),
            next: if self.running {
                // The crest is a through-point, not a stopping corner. Without
                // an explicit destination, continue along the runway tangent;
                // departure hands control back to the current race route.
                Some(onward.unwrap_or_else(|| {
                    std::array::from_fn(|axis| {
                        self.exit[axis]
                            .saturating_add(self.exit[axis].saturating_sub(self.entry[axis]))
                    })
                }))
            } else {
                Some(self.exit)
            },
            speed_limit: self.alignment_limit(me),
            kind,
        }
    }
    fn alignment_limit(&self, me: &super::Observation) -> Option<u16> {
        if self.running {
            return None;
        }
        let direction = [self.exit[0] - self.entry[0], self.exit[2] - self.entry[2]];
        let yaw = libm::atan2(-f64::from(direction[0]), -f64::from(direction[1])).to_degrees();
        let angle = (yaw - f64::from(me.pose.yaw) + 180.0).rem_euclid(360.0) - 180.0;
        let seconds = super::motion::turn_seconds(me, angle.abs());
        let distance =
            (me.position[0] - self.entry[0] as f32).hypot(me.position[2] - self.entry[2] as f32);
        // Brake for the runway turn, then release this limit as soon as
        // the lane is captured. Below sqrt(3600/5), the source steering
        // denominator grows: creeping slower cannot tighten the turn.
        (seconds > f64::EPSILON)
            .then(|| {
                let limit = (f64::from(distance)
                    / (seconds * f64::from(crate::race::LEGACY_UPDATES_PER_SECOND)))
                .max(libm::sqrt(3600.0 / 5.0))
                .ceil() as i32;
                u16::try_from(limit).unwrap_or(u16::MAX)
            })
            .filter(|limit| f32::from(*limit) < me.max_speed())
    }
    /// Stable start of the usable runway, independent of its active steering target.
    pub fn entry(&self) -> [i32; 3] {
        self.entry
    }
    pub fn checkpoint(&self) -> [i32; 3] {
        if self.running { self.exit } else { self.entry }
    }
    pub fn is_running(&self) -> bool {
        self.running
    }
    /// Preserve a racing path that already traverses the usable launch lane.
    /// A resource opportunity need not install competing alignment waypoints.
    pub fn follows(&self, position: [f32; 3], goal: super::DriveGoal) -> bool {
        // A bare checkpoint target has no established approach corridor. Keep
        // the explicit run-up rather than inferring one from a steering chord.
        if goal.approach.is_none() {
            return false;
        }
        let direction = [self.exit[0] - self.entry[0], self.exit[2] - self.entry[2]];
        let length = libm::sqrtf((direction[0] as f32).powi(2) + (direction[1] as f32).powi(2));
        if length <= f32::EPSILON {
            return false;
        }
        let coordinates = |point: [f32; 3]| {
            let offset = [
                point[0] - self.entry[0] as f32,
                point[2] - self.entry[2] as f32,
            ];
            [
                (offset[0] * direction[0] as f32 + offset[1] * direction[1] as f32) / length,
                (offset[1] * direction[0] as f32 - offset[0] * direction[1] as f32) / length,
            ]
        };
        let within = |lateral: f32| {
            lateral >= self.lateral_clearance[0] as f32
                && lateral <= self.lateral_clearance[1] as f32
        };
        let current = coordinates(position);
        if current[0] >= length || (current[0] >= 0.0 && !within(current[1])) {
            return false;
        }
        let points = [
            current,
            coordinates(goal.target.map(|v| v as f32)),
            coordinates(goal.next.unwrap_or(goal.target).map(|v| v as f32)),
        ];
        // Reversing before the entry is not an existing forward run-up.
        if points
            .windows(2)
            .any(|segment| segment[0][0] < length && segment[1][0] < segment[0][0])
        {
            return false;
        }
        [0.0, length]
            .into_iter()
            .filter(|plane| *plane > current[0])
            .all(|plane| {
                points
                    .windows(2)
                    .find_map(|segment| {
                        let (a, b) = (segment[0], segment[1]);
                        if b[0] <= a[0] || plane < a[0] || plane > b[0] {
                            return None;
                        }
                        let fraction = (plane - a[0]) / (b[0] - a[0]);
                        Some(within(a[1] + fraction * (b[1] - a[1])))
                    })
                    .unwrap_or(false)
            })
    }
    /// Launch points are opportunities, not mandatory gates. Passing a captured
    /// runway's exit ends the attempt even if displacement prevented takeoff.
    /// Staging can still route back to the entry from beyond that plane.
    pub fn passed(&self, position: [f32; 3]) -> bool {
        self.running && self.past_exit(position)
    }
    fn past_exit(&self, position: [f32; 3]) -> bool {
        let direction = [0, 2].map(|axis| f64::from(self.exit[axis]) - f64::from(self.entry[axis]));
        let offset = [0, 2].map(|axis| f64::from(position[axis]) - f64::from(self.exit[axis]));
        direction[0] * direction[0] + direction[1] * direction[1] > 0.0
            && direction[0] * offset[0] + direction[1] * offset[1] >= 0.0
    }
    /// Reaching this ramp's crest hands control to the destination. An unrelated
    /// road bump must not do so; final wheel support can remain latched at exit.
    pub fn departed(&self, car: &super::Observation) -> bool {
        if !self.running {
            return false;
        }
        let direction = [0, 2].map(|axis| (self.exit[axis] - self.entry[axis]) as f32);
        let length = direction[0].hypot(direction[1]);
        if length <= f32::EPSILON {
            return false;
        }
        let offset = [
            car.position[0] - self.exit[0] as f32,
            car.position[2] - self.exit[2] as f32,
        ];
        let along = (offset[0] * direction[0] + offset[1] * direction[1]) / length;
        let lateral = (offset[1] * direction[0] - offset[0] * direction[1]) / length;
        // Launch.exit is authored as the crest plus two footprint radii.
        // Planning erodes the ramp by one footprint radius. Departure instead
        // needs overlap: a car straddling the edge can launch with only some
        // wheels supported. Undo the erosion, then expand by the footprint.
        let ramp_span = [
            self.lateral_clearance[0] as f32 - car.radius,
            self.lateral_clearance[1] as f32 + car.radius,
        ];
        along >= -2.0 * car.radius
            && lateral + car.radius >= ramp_span[0]
            && lateral - car.radius <= ramp_span[1]
            && car.position[1] + car.wheel_offset >= self.exit[1] as f32
    }
    pub fn advance(&mut self, ctx: &Context<'_>) -> bool {
        if self.running || self.past_exit(ctx.me.position) {
            return false;
        }
        let direction = [self.exit[0] - self.entry[0], self.exit[2] - self.entry[2]];
        let aligned =
            super::heading_error(ctx.me.pose, [self.exit[0], self.exit[2]]).unsigned_abs() < 35;
        let length = libm::sqrtf((direction[0] as f32).powi(2) + (direction[1] as f32).powi(2));
        let lateral = ((ctx.me.position[2] - self.entry[2] as f32) * direction[0] as f32
            - (ctx.me.position[0] - self.entry[0] as f32) * direction[1] as f32)
            / length.max(1.0);
        let entered = (ctx.me.position[0] - self.entry[0] as f32) * direction[0] as f32
            + (ctx.me.position[2] - self.entry[2] as f32) * direction[1] as f32
            >= 0.0;
        // Alignment means entering the usable launch lane, not touching a
        // point-sized marker. Already aligned drivers can keep accelerating.
        if (entered || aligned)
            && lateral >= self.lateral_clearance[0] as f32
            && lateral <= self.lateral_clearance[1] as f32
            && ctx
                .geometry()
                .wall_clearance(ctx.me.position, self.exit.map(|v| v as f32), ctx.me.radius)
                .is_none()
        {
            self.running = true;
            return true;
        }
        false
    }
    pub fn digest(&self, d: &mut Digest) {
        d.u64(self.ramp as u64);
        for point in [self.origin, self.entry, self.exit] {
            for coordinate in point {
                d.i32(coordinate);
            }
        }
        for bound in self.lateral_clearance {
            d.i32(bound);
        }
        d.flag(self.running);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_staging_route_may_start_beyond_the_crests_infinite_plane() {
        let mut approach = Approach {
            ramp: 0,
            origin: [2000, 0, 3000],
            entry: [0, 0, 1000],
            exit: [0, 600, 2000],
            lateral_clearance: [-200, 200],
            running: false,
        };
        assert!(approach.past_exit([2000.0, 0.0, 3000.0]));
        assert!(
            !approach.passed([2000.0, 0.0, 3000.0]),
            "routing back to the entry is not a missed takeoff"
        );
        approach.running = true;
        assert!(!approach.passed([0.0, 500.0, 1900.0]));
        assert!(approach.passed([0.0, 600.0, 2100.0]));
    }
    #[test]
    fn alignment_brakes_for_the_turn_and_releases_the_limit_on_the_runway() {
        let mut sim = crate::race::Simulation::default();
        sim.step([crate::input::Input::NEUTRAL; 2]);
        let mut me = sim.ai_observations()[0].clone();
        me.position = [1000.0, 44.0, 1000.0];
        me.pose.yaw = 90.0;
        me.speed = 200.0;
        me.velocity = [-200.0, 0.0, 0.0];
        let mut approach = Approach {
            ramp: 0,
            origin: [1000, 44, 1000],
            entry: [0, 44, 0],
            exit: [0, 600, -5000],
            lateral_clearance: [-500, 500],
            running: false,
        };
        let limit = approach
            .goal(&me, GoalKind::Repair(0), None)
            .speed_limit
            .unwrap();
        assert!(f32::from(limit) < me.speed && limit > 0);
        approach.running = true;
        assert_eq!(
            approach.goal(&me, GoalKind::Repair(0), None).speed_limit,
            None,
            "launch acceleration is unrestricted once the lane is captured"
        );
    }

    #[test]
    fn an_unrelated_hop_does_not_complete_a_selected_launch() {
        let mut sim = crate::race::Simulation::default();
        sim.step([crate::input::Input::NEUTRAL; 2]);
        let mut car = sim.ai_observations()[0].clone();
        car.radius = 100.0;
        let mut approach = Approach {
            ramp: 0,
            origin: [0; 3],
            entry: [0, 0, 1000],
            exit: [0, 600, 2000],
            lateral_clearance: [-200, 200],
            running: true,
        };
        for (position, expected) in [
            ([0., 80., 1500.], false),
            ([0., 44., 2100.], false),
            ([500., 650., 2100.], false),
            ([250., 650., 2100.], true),
            ([350., 650., 2100.], true), // Only part of the footprint is over the ramp.
            ([401., 650., 2100.], false),
            ([0., 650., 2100.], true),
        ] {
            car.position = position;
            assert_eq!(approach.departed(&car), expected, "{position:?}");
        }
        approach.running = false;
        assert!(!approach.departed(&car));
    }

    #[test]
    fn alignment_then_run_up_expose_fixed_corners_to_the_driver() {
        let mut approach = Approach {
            ramp: 0,
            origin: [0, 0, 1000],
            entry: [0, 0, 0],
            exit: [0, 1000, -5000],
            lateral_clearance: [-900, 900],
            running: false,
        };
        let mut sim = crate::race::Simulation::default();
        sim.step([crate::input::Input::NEUTRAL; 2]);
        let me = &sim.ai_observations()[0];
        for kind in [GoalKind::Repair(0), GoalKind::Power(0)] {
            let align = approach.goal(me, kind, Some([0, 2000, -9000]));
            assert_eq!(align.target, approach.entry);
            assert_eq!(align.next, Some(approach.exit));
            assert_eq!(align.approach, Some(approach.origin));
            assert_eq!(align.kind, kind);
            approach.running = true;
            let run = approach.goal(me, kind, Some([0, 2000, -9000]));
            assert_eq!(run.approach, Some(approach.entry));
            assert_eq!(run.target, approach.exit);
            assert_eq!(run.next, Some([0, 2000, -9000]));
            assert_eq!(run.kind, kind);
            approach.running = false;
        }
    }
    #[test]
    fn a_racing_path_must_cross_the_actual_usable_entry_and_crest() {
        for rotate in [false, true] {
            let orient = |[x, y, z]: [i32; 3]| if rotate { [z, y, -x] } else { [x, y, z] };
            let approach = Approach {
                ramp: 0,
                origin: orient([0, 0, 0]),
                entry: orient([0, 0, 1000]),
                exit: orient([0, 0, 2000]),
                lateral_clearance: [-200, 200],
                running: false,
            };
            for (position, target, next, expected) in [
                ([0, 0, 0], [0, 0, 800], Some([0, 0, 3000]), true),
                ([0, 0, 0], [0, 0, 800], None, false),
                ([0, 0, 0], [0, 0, -800], Some([0, 0, 3000]), false),
                ([0, 0, 0], [600, 0, 1500], Some([0, 0, 3000]), false),
                ([0, 0, 0], [0, 0, 1500], Some([900, 0, 3000]), false),
                ([50, 0, 1500], [0, 0, 3000], None, true),
                ([300, 0, 1500], [0, 0, 3000], None, false),
                ([0, 0, 2100], [0, 0, 3000], None, false),
                ([200, 0, 0], [200, 0, 3000], None, true),
            ] {
                let goal = super::super::DriveGoal {
                    kind: GoalKind::Race,
                    approach: Some(orient([0, 0, 0])),
                    target: orient(target),
                    next: next.map(orient),
                    speed_limit: None,
                };
                assert!(!approach.follows(
                    orient(position).map(|v| v as f32),
                    DriveGoal {
                        approach: None,
                        ..goal
                    }
                ));
                assert_eq!(
                    approach.follows(orient(position).map(|v| v as f32), goal),
                    expected,
                    "rotate={rotate} position={position:?} target={target:?} next={next:?}"
                );
            }
        }
    }
}
