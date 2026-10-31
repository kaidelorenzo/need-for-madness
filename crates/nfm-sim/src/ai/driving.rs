//! Goal-independent control synthesis. Planners refine one intent before input arbitration.
use super::{Context, DriveGoal, config::Driving, heading_error, input, planning};
use crate::input::Input;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DrivingMemory(Vec<planning::PolicyMemory>);
impl DrivingMemory {
    pub fn new(config: &Driving) -> Self {
        Self(
            config
                .policies
                .iter()
                .map(planning::PolicyMemory::new)
                .collect(),
        )
    }
    pub fn compatible(&self, config: &Driving) -> bool {
        self.0.len() == config.policies.len()
            && self.0.iter().zip(&config.policies).all(|(memory, policy)| {
                std::mem::discriminant(memory)
                    == std::mem::discriminant(&planning::PolicyMemory::new(policy))
            })
    }
    pub fn digest(&self, d: &mut crate::digest::Digest) {
        d.u64(self.0.len() as u64);
        for memory in &self.0 {
            match memory {
                planning::PolicyMemory::Stateless => d.byte(0),
                planning::PolicyMemory::Obstacles { blocked, waypoint } => {
                    d.byte(1);
                    d.flag(*blocked);
                    d.flag(waypoint.is_some());
                    if let Some(point) = waypoint {
                        d.i32(point[0]);
                        d.i32(point[1]);
                    }
                }
            }
        }
    }
}
pub(super) fn control(
    ctx: &Context<'_>,
    config: &Driving,
    memory: &mut DrivingMemory,
    goal: DriveGoal,
) -> Input {
    if !ctx.grounded() {
        return Input::NEUTRAL;
    }
    let mut plan = planning::Plan::new(ctx, config, goal);
    for (policy, state) in config.policies.iter().zip(&mut memory.0) {
        planning::apply(ctx, config, goal, policy, state, &mut plan);
    }
    let error = heading_error(ctx.me.pose, plan.target);
    let steering = if error > i32::from(config.steering_deadzone) {
        Input::LEFT
    } else if error < -i32::from(config.steering_deadzone) {
        Input::RIGHT
    } else {
        0
    };
    // Explicit stop goals hold position once braking completes.
    if goal.speed_limit == Some(0) && ctx.me.speed.abs() <= 3.0 {
        return input(Input::HANDBRAKE);
    }
    let throttle = if ctx.me.speed > plan.speed + 3.0 {
        Input::DOWN
    } else {
        // Maintain drive at the limit rather than alternating acceleration and
        // coasting. Vehicle physics supplies the power-dependent top speed.
        Input::UP
    };
    input(throttle | steering | if plan.handbrake { Input::HANDBRAKE } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ai::{
            GoalKind, Observation,
            config::{Controller, Profile},
        },
        legacy_physics::Tracker,
        race::{PlayerId, Simulation, Track},
        world::WorldPose,
    };

    fn observation() -> Observation {
        Observation {
            id: PlayerId(1),
            human: false,
            position: [0.; 3],
            velocity: [0., 0., -250.],
            pose: WorldPose {
                position: [0.; 3],
                yaw: 0.,
                pitch: 0.,
                roll: 0.,
            },
            contact: super::super::perception::Contact {
                wheel_support: true,
                ..Default::default()
            },
            speed: 250.,
            handling: crate::legacy_physics::CarSpec {
                swits: [50, 150, 250],
                handb: 16,
                ..crate::legacy_physics::TORNADO
            },
            wheel_offset: 44.0,
            route: None,
            radius: 65.,
            power: 98.,
            power_reserve_seconds: 0.0,
            attitude: [0.; 2],
            angular_rate: [0.; 2],
            active: true,
            damage: 0,
            progress: 0,
            checkpoint_distance: 0.,
        }
    }
    fn run(me: &Observation, track: &Track, goal: DriveGoal) -> Input {
        run_with_cars(me, std::slice::from_ref(me), track, goal)
    }
    fn run_with_cars(
        me: &Observation,
        cars: &[Observation],
        track: &Track,
        goal: DriveGoal,
    ) -> Input {
        run_with_profile(me, cars, track, goal, &Profile::advanced_racer())
    }
    fn run_with_profile(
        me: &Observation,
        cars: &[Observation],
        track: &Track,
        goal: DriveGoal,
        profile: &Profile,
    ) -> Input {
        let simulation = Simulation::new(Track::default());
        let state = simulation.snapshot();
        let Controller::Drive(driving) = profile.controllers.last().unwrap() else {
            panic!("driver");
        };
        let index = super::super::perception::TrackIndex::new(track);
        control(
            &Context {
                progress: &state.cars[0].progress,
                track,
                hz: 120,
                index: &index,
                race: &state.race,
                cars,
                me,
            },
            driving,
            &mut DrivingMemory::new(driving),
            goal,
        )
    }
    fn race_goal() -> DriveGoal {
        DriveGoal {
            target: [0, 0, -10_000],
            next: None,
            speed_limit: None,
            kind: GoalKind::Race,
        }
    }
    #[test]
    fn detour_corners_reserve_the_waypoint_capture_tolerance() {
        // A point fits through this 500 cm opening with the preferred 245 cm
        // clearance on each side. The 65 cm capture disc does not.
        let mut me = observation();
        me.position = [117.0, 44.0, -4708.0];
        me.pose.position = me.position;
        me.pose.yaw = 180.0;
        me.velocity = [0.0, 0.0, 40.0];
        me.speed = 40.0;
        let track = Track {
            trackers: [-500, 500]
                .map(|x| Tracker {
                    x,
                    y: 130,
                    z: 4125,
                    radx: 250,
                    rady: 130,
                    radz: 200,
                    xy: 0,
                    zy: -90,
                    skid: 0,
                    damage: 3,
                    notwall: false,
                })
                .to_vec(),
            ..Track::default()
        };
        for (hz, speed) in [(21, 500.0), (120, 40.0)] {
            me.speed = speed;
            me.velocity[2] = speed;
            let simulation = Simulation::new(Track::default());
            let state = simulation.snapshot();
            let index = super::super::perception::TrackIndex::new(&track);
            let ctx = Context {
                progress: &state.cars[0].progress,
                track: &track,
                hz,
                index: &index,
                race: &state.race,
                cars: std::slice::from_ref(&me),
                me: &me,
            };
            let config = crate::ai::config::Obstacles::default();
            let goal = DriveGoal {
                target: [0, 44, -600],
                ..race_goal()
            };
            let mut plan = planning::Plan::new(&ctx, &Driving::default(), goal);
            let policy = crate::ai::config::DrivingPolicy::Obstacles(config);
            let mut memory = planning::PolicyMemory::new(&policy);
            planning::apply(
                &ctx,
                &Driving::default(),
                goal,
                &policy,
                &mut memory,
                &mut plan,
            );
            assert!(
                plan.target[0].abs() > 750,
                "must route around the narrow opening: {:?}",
                plan.target
            );
            assert!(
                ctx.geometry()
                    .wall_clearance(
                        me.position,
                        [plan.target[0] as f32, 44.0, plan.target[1] as f32],
                        245.0
                    )
                    .is_none()
            );
        }
    }
    #[test]
    fn advanced_driver_keeps_throttle_and_uses_ordinary_steering_through_turns() {
        let me = observation();
        let track = Track {
            trackers: vec![],
            ..Track::default()
        };
        let goal = race_goal();
        let straight = run(&me, &track, goal);
        assert!(straight.pressed(Input::UP));
        assert!(!straight.pressed(Input::DOWN | Input::HANDBRAKE));
        for target in [
            [-10_000, 0, -10_000],
            [-10_000, 0, 0],
            [-10_000, 0, 10_000],
            [10_000, 0, 0],
        ] {
            let corner = run(&me, &track, DriveGoal { target, ..goal });
            assert!(corner.pressed(Input::UP));
            assert!(corner.pressed(if target[0] < 0 {
                Input::LEFT
            } else {
                Input::RIGHT
            }));
            assert!(!corner.pressed(Input::DOWN | Input::HANDBRAKE));
        }
    }
    #[test]
    fn stopped_driver_keeps_its_line_into_grid_traffic() {
        let mut me = observation();
        me.position = [0.0, 0.0, 760.0];
        me.pose.position = me.position;
        me.velocity = [0.0; 3];
        me.speed = 0.0;
        let mut other = observation();
        other.id = PlayerId(2);
        other.position = [350.0, 0.0, 380.0];
        other.pose.position = other.position;
        other.velocity = [0.0; 3];
        other.speed = 0.0;
        let cars = [me, other];
        let track = Track {
            trackers: vec![],
            ..Track::default()
        };

        let input = run_with_cars(&cars[0], &cars, &track, race_goal());

        assert!(input.pressed(Input::UP));
        assert!(!input.pressed(Input::LEFT | Input::RIGHT | Input::DOWN | Input::HANDBRAKE));
    }
    #[test]
    fn traffic_dodges_only_oncoming_conflicts_without_lifting() {
        let me = observation();
        let track = Track {
            trackers: vec![],
            ..Track::default()
        };
        let baseline = run(&me, &track, race_goal());
        for velocity in [
            [0., 0., 0.],
            [0., 0., -100.],
            [0., 0., -300.],
            [250., 0., 0.],
        ] {
            let mut other = observation();
            other.id = PlayerId(2);
            other.position = [0., 0., -1000.];
            other.velocity = velocity;
            assert_eq!(
                run_with_cars(&me, &[me.clone(), other.clone()], &track, race_goal()),
                baseline
            );
        }
        let mut other = observation();
        other.id = PlayerId(2);
        other.position = [0., 0., -1000.];
        other.velocity = [0., 0., 250.];
        let dodge = run_with_cars(&me, &[me.clone(), other.clone()], &track, race_goal());
        assert!(dodge.pressed(Input::UP));
        assert!(dodge.pressed(Input::RIGHT));
        assert!(!dodge.pressed(Input::LEFT | Input::DOWN | Input::HANDBRAKE));
        // The opposing driver also chooses its own right, which is the other
        // side of the road in world coordinates.
        other.pose.yaw = 180.;
        let reciprocal = run_with_cars(
            &other,
            &[me.clone(), other.clone()],
            &track,
            DriveGoal {
                target: [0, 0, 10_000],
                ..race_goal()
            },
        );
        assert!(reciprocal.pressed(Input::RIGHT));
        assert!(reciprocal.pressed(Input::UP));
        let attack = DriveGoal {
            kind: GoalKind::Combat(other.id),
            ..race_goal()
        };
        assert_eq!(
            run_with_cars(&me, &[me.clone(), other.clone()], &track, attack),
            baseline
        );
        for position in [
            [2000., 0., -1000.],
            [0., 1000., -1000.],
            [0., 0., -100_000.],
        ] {
            other.position = position;
            assert_eq!(
                run_with_cars(&me, &[me.clone(), other.clone()], &track, race_goal()),
                baseline
            );
        }
    }
    #[test]
    fn blocked_lookahead_brakes_for_distance_instead_of_stopping_immediately() {
        let mut me = observation();
        let goal = race_goal();
        let mut profile = Profile::advanced_racer();
        let Controller::Drive(driving) = profile.controllers.last_mut().unwrap() else {
            panic!("driver");
        };
        driving
            .policies
            .push(crate::ai::config::DrivingPolicy::Obstacles(
                crate::ai::config::Obstacles::default(),
            ));
        let avoid = |me: &Observation, track: &Track| {
            run_with_profile(me, std::slice::from_ref(me), track, goal, &profile)
        };
        // Every probe is blocked by this corridor, but its end is still farther
        // away than our stopping distance. Do not stop on seeing a distant wall.
        let corridor = Track {
            trackers: vec![
                Tracker {
                    x: 0,
                    y: 0,
                    z: 5000,
                    radx: 10_000,
                    rady: 1000,
                    radz: 100,
                    xy: 0,
                    zy: 90,
                    skid: 0,
                    damage: 3,
                    notwall: false,
                },
                Tracker {
                    x: -700,
                    y: 0,
                    z: 0,
                    radx: 100,
                    rady: 1000,
                    radz: 10_000,
                    xy: -90,
                    zy: 0,
                    skid: 0,
                    damage: 3,
                    notwall: false,
                },
                Tracker {
                    x: 700,
                    y: 0,
                    z: 0,
                    radx: 100,
                    rady: 1000,
                    radz: 10_000,
                    xy: 90,
                    zy: 0,
                    skid: 0,
                    damage: 3,
                    notwall: false,
                },
            ],
            ..Track::default()
        };
        let approaching = avoid(&me, &corridor);
        assert!(
            approaching.pressed(Input::UP),
            "distant corridor wall: {approaching:?}"
        );
        me.position[2] = -4500.;
        me.pose.position = me.position;
        let imminent = avoid(&me, &corridor);
        assert!(
            imminent.pressed(Input::DOWN),
            "must still brake for an imminent wall: {imminent:?}"
        );
    }
}
