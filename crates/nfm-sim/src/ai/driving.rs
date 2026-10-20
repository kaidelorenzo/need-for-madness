//! Goal-independent control synthesis. Planners refine one intent before input arbitration.
use super::{Context, DriveGoal, config::Driving, heading_error, input, planning};
use crate::input::Input;

pub(super) fn control(ctx: &Context<'_>, config: &Driving, goal: DriveGoal) -> Input {
    if !ctx.grounded() {
        return Input::NEUTRAL;
    }
    let mut plan = planning::Plan::new(ctx, config, goal);
    for policy in &config.policies {
        planning::apply(ctx, config, goal, policy, &mut plan);
    }
    let error = heading_error(ctx.me.pose, plan.target);
    let steering = if error > i32::from(config.steering_deadzone) {
        Input::LEFT
    } else if error < -i32::from(config.steering_deadzone) {
        Input::RIGHT
    } else {
        0
    };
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
            position: [0.; 3],
            velocity: [0., 0., -250.],
            pose: WorldPose {
                position: [0.; 3],
                yaw: 0.,
                pitch: 0.,
                roll: 0.,
            },
            grounded: true,
            speed: 250.,
            max_speed: 250.,
            braking: 8.,
            radius: 65.,
            power: 98.,
            power_reserve_seconds: 0.0,
            attitude: [0.; 2],
            angular_rate: [0.; 2],
            clearance: 0.,
            active: true,
            damage: 0,
            progress: 0,
            checkpoint_distance: 0.,
        }
    }
    fn run(me: &Observation, track: &Track, goal: DriveGoal) -> Input {
        let simulation = Simulation::new(Track::default());
        let state = simulation.snapshot();
        let profile = Profile::advanced_racer();
        let Controller::Drive(driving) = profile.controllers.last().unwrap() else {
            panic!("driver");
        };
        control(
            &Context {
                progress: &state.cars[0].progress,
                track,
                hz: 120,
                cars: std::slice::from_ref(me),
                me,
            },
            driving,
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
    fn blocked_lookahead_brakes_for_distance_instead_of_stopping_immediately() {
        let mut me = observation();
        let goal = race_goal();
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
                    xy: 90,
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
        let approaching = run(&me, &corridor, goal);
        assert!(
            approaching.pressed(Input::UP),
            "distant corridor wall: {approaching:?}"
        );
        me.position[2] = -4500.;
        me.pose.position = me.position;
        let imminent = run(&me, &corridor, goal);
        assert!(
            imminent.pressed(Input::DOWN),
            "must still brake for an imminent wall: {imminent:?}"
        );
    }
}
