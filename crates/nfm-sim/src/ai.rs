//! Small deterministic driving controller, independent of the legacy physics implementation.
//!
//! Behavioral reference, not a port: Java's [Control.preform] separates route aiming,
//! corner braking, and recovery. Stage-specific tactics and randomized personalities
//! are deliberately absent here. All memory is ordinary rollback state; no clocks or I/O.
//!
//! [Control.preform]: https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L291
#![allow(clippy::needless_pass_by_value)]
use crate::{
    components::{VehicleBody, VehiclePhysics},
    input::Input,
    legacy_physics::{Body, VehicleDynamics},
    race::{Controls, PlayerId, Progress, TickRate, Track},
};
use bevy_ecs::prelude::*;

/// Per-car controller memory. Stored and restored with every rollback snapshot.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct AiState {
    pub(crate) route: usize,
    pub(crate) checkpoint: usize,
    pub(crate) lap: u8,
    pub(crate) stalled: u32,
    pub(crate) reversing: u32,
}

pub(crate) fn decide(
    track: Res<Track>,
    rate: Res<TickRate>,
    mut controls: ResMut<Controls>,
    mut cars: Query<(
        &PlayerId,
        &VehicleBody,
        &VehiclePhysics,
        &Progress,
        &mut AiState,
    )>,
) {
    // Controllers read only their own car and immutable track data; iteration order
    // cannot affect decisions, and bots consume no physics random numbers.
    for (id, body, physics, progress, mut state) in &mut cars {
        controls.0[usize::from(id.0)] = state.input(body, physics, progress, &track, rate.0);
    }
}

impl AiState {
    fn target(&mut self, body: &Body, progress: &Progress, track: &Track) -> [i32; 2] {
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
            if self.route == gate || distance(body, [point.position[0], point.position[2]]) > 900.0
            {
                break;
            }
            self.route = (self.route + 1) % track.route.len();
        }
        let point = &track.route[self.route];
        [point.position[0], point.position[2]]
    }

    fn input(
        &mut self,
        body: &Body,
        physics: &VehicleDynamics,
        progress: &Progress,
        track: &Track,
        hz: u32,
    ) -> Input {
        if progress.finished_at.is_some()
            || progress.eliminated_at.is_some()
            || physics.is_destroyed()
        {
            return Input::NEUTRAL;
        }
        let target = self.target(body, progress, track);
        let error = heading_error(body, target);
        if physics.speed.abs() < 8.0 && physics.mtouch {
            self.stalled = self.stalled.saturating_add(1);
        } else {
            self.stalled = 0;
        }
        if self.stalled >= hz * 2 && self.reversing == 0 {
            self.reversing = hz;
            self.stalled = 0;
        }
        if self.reversing > 0 {
            self.reversing -= 1;
            self.stalled = 0;
            return controls(Input::DOWN, -error);
        }
        // Legacy speeds are per-reference-tick units, independent of configured Hz.
        let limit = if error.abs() > 35 || distance(body, target) < 1800.0 {
            70.0
        } else {
            180.0
        };
        let throttle = if physics.speed > limit {
            Input::DOWN
        } else {
            Input::UP
        };
        controls(throttle, error)
    }
}

fn controls(throttle: u8, error: i32) -> Input {
    let steering = if error > 5 {
        Input::LEFT
    } else if error < -5 {
        Input::RIGHT
    } else {
        0
    };
    Input::from_bits(throttle | steering).expect("known controls")
}
fn distance(body: &Body, target: [i32; 2]) -> f64 {
    let dx = f64::from(target[0]) - f64::from(body.x);
    let dz = f64::from(target[1]) - f64::from(body.z);
    libm::sqrt(dx * dx + dz * dz)
}
#[allow(clippy::cast_possible_truncation)] // atan2 is bounded to +/- pi.
fn heading_error(body: &Body, target: [i32; 2]) -> i32 {
    let dx = f64::from(target[0]) - f64::from(body.x);
    let dz = f64::from(target[1]) - f64::from(body.z);
    let desired = (libm::atan2(-dx, dz) / (std::f64::consts::PI / 180.0)) as i32;
    (desired - body.xz.rem_euclid(360) + 180).rem_euclid(360) - 180
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};
    #[test]
    fn stuck_recovery_duration_uses_simulation_seconds() {
        let car =
            &Simulation::from_definition(&RaceDefinition::practice(PlayerCount::new(1).unwrap()))
                .snapshot()
                .cars[0];
        for hz in [30, 60, 120, 240] {
            let mut physics = car.physics.clone();
            physics.mtouch = true;
            physics.speed = 0.0;
            let mut state = AiState::default();
            let track = Track::default();
            for _ in 0..hz * 2 - 1 {
                assert!(
                    state
                        .input(&car.body, &physics, &car.progress, &track, hz)
                        .pressed(Input::UP)
                );
            }
            for _ in 0..hz {
                assert!(
                    state
                        .input(&car.body, &physics, &car.progress, &track, hz)
                        .pressed(Input::DOWN)
                );
            }
            assert!(
                state
                    .input(&car.body, &physics, &car.progress, &track, hz)
                    .pressed(Input::UP)
            );
            let progress = Progress {
                finished_at: Some(100),
                ..car.progress.clone()
            };
            assert_eq!(
                state.input(&car.body, &physics, &progress, &track, hz),
                Input::NEUTRAL
            );
        }
    }
    #[test]
    fn rollback_restores_an_active_recovery() {
        use crate::rollback::SyncTest;
        let definition = RaceDefinition::practice(PlayerCount::new(2).unwrap())
            .with_bots(1)
            .unwrap();
        let mut expected = Simulation::from_definition(&definition);
        let mut state = expected.snapshot();
        state.cars[1].ai.as_mut().unwrap().reversing = 30;
        assert_ne!(state.digest(), expected.snapshot().digest());
        expected.restore(&state);
        let mut actual = Simulation::from_definition(&definition);
        actual.restore(&state);
        let mut replay = SyncTest::new(actual).unwrap();
        for _ in 0..90 {
            expected.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(expected.snapshot(), replay.snapshot());
        }
        assert!(replay.state.rollbacks > 0);
    }
    #[test]
    fn route_markers_cannot_skip_required_checkpoints() {
        use crate::stage::RoutePoint;
        let car = &Simulation::default().snapshot().cars[0];
        let track = Track {
            route: vec![
                RoutePoint {
                    position: [car.body.x, 0, car.body.z],
                    kind: 0,
                },
                RoutePoint {
                    position: [1000, 0, 1000],
                    kind: 1,
                },
                RoutePoint {
                    position: [2000, 0, 2000],
                    kind: 0,
                },
                RoutePoint {
                    position: [3000, 0, 3000],
                    kind: 2,
                },
            ],
            ..Track::default()
        };
        let mut state = AiState::default();
        assert_eq!(state.target(&car.body, &car.progress, &track), [1000, 1000]);
        let mut body = car.body.clone();
        body.x = 1000;
        body.z = 1000;
        assert_eq!(state.target(&body, &car.progress, &track), [1000, 1000]);
        let progress = Progress {
            next_checkpoint: 1,
            ..car.progress.clone()
        };
        assert_eq!(state.target(&body, &progress, &track), [2000, 2000]);
    }
}
