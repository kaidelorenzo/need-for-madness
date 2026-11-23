//! Forecast gate collection through production rules, separate from route hints.
use super::Context;
use crate::{
    forecast::MotionForecast,
    legacy_physics::{Body, VehicleDynamics},
    race::{Axis, Checkpoint},
};

#[derive(Clone)]
pub(super) struct Passage<'a> {
    gate: &'a Checkpoint,
    previous: f64,
    normal: [f64; 2],
    collected: bool,
}
impl<'a> Passage<'a> {
    pub fn new(gate: &'a Checkpoint, body: &Body) -> Self {
        let normal = match gate.axis {
            Axis::X => [1.0, 0.0],
            Axis::Z => [0.0, 1.0],
        };
        Self::along(gate, body, normal)
    }
    fn along(gate: &'a Checkpoint, body: &Body, normal: [f64; 2]) -> Self {
        Self {
            gate,
            previous: coordinate(gate, body, normal),
            normal,
            collected: false,
        }
    }
    pub fn on_track(ctx: &Context<'_>, gate: &'a Checkpoint, body: &Body) -> Self {
        ctx.geometry()
            .checkpoint_approach(ctx.progress)
            .map_or_else(
                || Self::new(gate, body),
                |direction| {
                    Self::along(
                        gate,
                        body,
                        [f64::from(direction[0]), -f64::from(direction[2])],
                    )
                },
            )
    }
    /// A plane crossing is relevant only on the final approach to this gate.
    /// Other parts of a circuit can cross its infinite plane legitimately.
    pub fn misses(&mut self, ctx: &Context<'_>, forecast: &MotionForecast<'_>) -> bool {
        self.misses_at(
            ctx,
            forecast.body(),
            forecast.dynamics(),
            forecast.position(),
        )
    }
    pub fn misses_at(
        &mut self,
        ctx: &Context<'_>,
        body: &Body,
        dynamics: &VehicleDynamics,
        position: [f32; 3],
    ) -> bool {
        self.uncollected_crossing(body, dynamics) && final_approach(ctx, position, self.gate)
    }
    pub fn collected(&self) -> bool {
        self.collected
    }
    pub fn uncollected_crossing(&mut self, body: &Body, dynamics: &VehicleDynamics) -> bool {
        self.collected |= crate::rules::crossed_checkpoint(body, dynamics, self.gate);
        let next = coordinate(self.gate, body, self.normal);
        let crossed = (self.previous < 0.0 && next >= 0.0) || (self.previous > 0.0 && next <= 0.0);
        self.previous = next;
        crossed && !self.collected
    }
}
fn coordinate(gate: &Checkpoint, body: &Body, normal: [f64; 2]) -> f64 {
    (f64::from(body.x) - f64::from(gate.x)) * normal[0]
        + (f64::from(body.z) - f64::from(gate.z)) * normal[1]
}

fn final_approach(ctx: &Context<'_>, position: [f32; 3], gate: &Checkpoint) -> bool {
    let Some(route) = ctx
        .geometry()
        .project(position, ctx.me.pose.yaw, ctx.progress)
    else {
        return false;
    };
    let Some(marker) = route.marker else {
        return true;
    };
    let end = super::navigation::segment_end(ctx.track, marker);
    let point = ctx.track.racing_route()[end].position;
    point[0] == gate.x && point[2] == gate.z
}

/// A ground lane may shift laterally on the final approach only if it
/// still reaches the required opening. Vertical clearance belongs to flight.
pub(super) fn ground_lane_is_preserved(ctx: &Context<'_>, target: [i32; 2]) -> bool {
    let Some(gate) = ctx.track.next_checkpoint(ctx.progress) else {
        return true;
    };
    let start = [ctx.me.position[0], ctx.me.position[2]];
    let end = target.map(|v| v as f32);
    let (axis, plane) = match gate.axis {
        Axis::X => (0, gate.x as f32),
        Axis::Z => (1, -gate.z as f32),
    };
    let along = end[axis] - start[axis];
    if along == 0.0 {
        return true;
    }
    let t = (plane - start[axis]) / along;
    if !(0.0..=1.0).contains(&t) || !final_approach(ctx, ctx.me.position, gate) {
        return true;
    }
    let point: [f32; 2] = std::array::from_fn(|i| start[i] + (end[i] - start[i]) * t);
    crate::rules::checkpoint_opening_contains([point[0], gate.y as f32 - 350.0, -point[1]], gate)
}

/// A short translation correction must not carry the car outside a required
/// gate's actual opening. Other circuit legs may cross its plane legitimately.
pub(super) fn flight_is_preserved(
    ctx: &Context<'_>,
    goal: super::GoalKind,
    input: crate::input::Input,
    hold: f32,
    horizon: f32,
) -> bool {
    if !matches!(goal, super::GoalKind::Race | super::GoalKind::Power(_)) {
        return true;
    }
    let path = super::perception::Trajectory::new(
        ctx.me.position,
        ctx.me.velocity,
        super::perception::translation(ctx.me, input),
        hold,
    );
    let Some(gate) = ctx.track.next_checkpoint(ctx.progress) else {
        return true;
    };
    let point = [gate.x as f32, 0.0, -gate.z as f32];
    // Collection uses the checkpoint's actual axis-aligned plane. The route's
    // incoming direction can be diagonal and is only guidance.
    let normal = match gate.axis {
        Axis::X => [1.0, 0.0, 0.0],
        Axis::Z => [0.0, 0.0, 1.0],
    };
    for position in path.crossings(point, normal, horizon).into_iter().flatten() {
        if !ctx.track.racing_route().is_empty() && !final_approach(ctx, position, gate) {
            continue;
        }
        // Once collected, a later return across the same plane is irrelevant.
        return crate::rules::checkpoint_opening_contains(
            [position[0], 250.0 - position[1], -position[2]],
            gate,
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ai::perception::TrackIndex,
        input::Input,
        race::{Progress, Simulation, Track},
        stage::RoutePoint,
    };

    fn place(body: &mut Body, axis: Axis, along: f32, lateral: f32, height: f32) {
        body.y = height;
        match axis {
            Axis::X => {
                body.x = along;
                body.z = lateral;
            }
            Axis::Z => {
                body.z = along;
                body.x = lateral;
            }
        }
    }
    #[test]
    fn brief_airborne_corrections_preserve_the_required_gate_opening() {
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let state = sim.snapshot();
        let mut me = sim.ai_observations()[0].clone();
        me.position = [600.0, 700.0, 0.0];
        me.velocity = [0.0, 0.0, -100.0];
        me.attitude = [0.0; 2];
        me.pose.yaw = 0.0;
        me.handling.airc = 80;
        let track = Track {
            checkpoints: vec![Checkpoint {
                x: 0,
                y: 250,
                z: 500,
                axis: Axis::Z,
            }],
            trackers: vec![],
            ..Track::default()
        };
        let index = TrackIndex::new(&track);
        let progress = Progress::default();
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            me: &me,
            cars: &[],
            track: &track,
            index: &index,
            progress: &progress,
            race: &state.race,
            hz: 120,
        };
        let preserved = |kind, buttons, hold| {
            flight_is_preserved(
                &ctx,
                kind,
                super::super::input(Input::HANDBRAKE | buttons),
                hold,
                1.0,
            )
        };
        assert!(preserved(super::super::GoalKind::Race, 0, 0.0));
        assert!(
            !preserved(super::super::GoalKind::Race, Input::UP | Input::DOWN, 0.3),
            "lift can overfly a gate"
        );
        assert!(
            preserved(super::super::GoalKind::Race, Input::UP | Input::DOWN, 0.02),
            "a brief hold can still fit"
        );
        assert!(
            !preserved(super::super::GoalKind::Race, Input::RIGHT, 0.5),
            "lateral translation can miss a gate"
        );
        assert!(
            preserved(super::super::GoalKind::Race, Input::LEFT, 0.5),
            "a correction into the opening remains available"
        );
        assert!(
            preserved(
                super::super::GoalKind::Repair(0),
                Input::UP | Input::DOWN,
                0.3
            ),
            "a repair interception has its own target"
        );
        let mut high = me.clone();
        high.position[1] = 1000.0;
        let mut diagonal = track.clone();
        diagonal.route = vec![
            RoutePoint {
                position: [-1000, 250, 0],
                kind: 0,
            },
            RoutePoint {
                position: [0, 250, 500],
                kind: 1,
            },
        ];
        let diagonal_index = TrackIndex::new(&diagonal);
        let diagonal_ctx = Context {
            me: &high,
            track: &diagonal,
            index: &diagonal_index,
            ..ctx
        };
        assert!(
            !flight_is_preserved(
                &diagonal_ctx,
                super::super::GoalKind::Race,
                Input::NEUTRAL,
                0.0,
                1.0,
            ),
            "an angled route cannot replace the actual checkpoint crossing plane"
        );
    }

    #[test]
    fn passage_uses_the_real_opening_and_height_in_both_directions() {
        let state = Simulation::default().snapshot();
        for axis in [Axis::X, Axis::Z] {
            let gate = Checkpoint {
                x: 0,
                y: 250,
                z: 0,
                axis,
            };
            for direction in [-1.0, 1.0] {
                for (lateral, height, missed) in [
                    (0.0, 206.0, false),
                    (1000.0, 206.0, true),
                    (0.0, -1000.0, true),
                ] {
                    let mut body = state.cars[0].body.clone();
                    place(&mut body, axis, -direction * 1000.0, lateral, height);
                    let mut passage = Passage::new(&gate, &body);
                    place(&mut body, axis, 0.0, lateral, height);
                    assert_eq!(
                        passage.uncollected_crossing(&body, &state.cars[0].physics),
                        missed
                    );
                }
            }
        }
    }
    #[test]
    fn source_collection_before_the_plane_remains_collected() {
        let state = Simulation::default().snapshot();
        let gate = Checkpoint {
            x: 0,
            y: 250,
            z: 0,
            axis: Axis::Z,
        };
        let mut body = state.cars[0].body.clone();
        place(&mut body, Axis::Z, -1000.0, 0.0, 206.0);
        let mut passage = Passage::new(&gate, &body);
        place(&mut body, Axis::Z, -10.0, 0.0, 206.0);
        assert!(!passage.uncollected_crossing(&body, &state.cars[0].physics));
        place(&mut body, Axis::Z, 100.0, 1000.0, 206.0);
        assert!(!passage.uncollected_crossing(&body, &state.cars[0].physics));
    }
    #[test]
    fn crossing_the_gate_plane_on_an_earlier_leg_is_not_a_gate_approach() {
        let track = Track {
            checkpoints: vec![
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: 0,
                    axis: Axis::Z,
                },
                Checkpoint {
                    x: -5000,
                    y: 250,
                    z: 0,
                    axis: Axis::X,
                },
            ],
            route: [
                (0, 0, 1),
                (0, 10000, 0),
                (-10000, 10000, 0),
                (-10000, 0, 0),
                (-5000, 0, 2),
            ]
            .into_iter()
            .map(|(x, z, kind)| RoutePoint {
                position: [x, 250, z],
                kind,
            })
            .collect(),
            trackers: vec![],
            ..Default::default()
        };
        let index = TrackIndex::new(&track);
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let state = sim.snapshot();
        let progress = Progress {
            next_checkpoint: 1,
            ..Default::default()
        };
        for (position, expected) in [
            ([-5000.0, 44.0, -10000.0], false),
            ([-6000.0, 44.0, 0.0], true),
        ] {
            let mut me = sim.ai_observations()[0].clone();
            me.position = position;
            let ctx = Context {
                planning_lead: 0,
                prediction: None,
                me: &me,
                cars: std::slice::from_ref(&me),
                track: &track,
                index: &index,
                progress: &progress,
                race: &state.race,
                hz: 120,
            };
            assert_eq!(
                final_approach(&ctx, position, &track.checkpoints[1]),
                expected
            );
            if expected {
                // Travel can cross the gate's thin axis before reaching it.
                let mut parallel = track.checkpoints[1].clone();
                parallel.axis = Axis::Z;
                let mut body = state.cars[0].body.clone();
                body.x = -6000.0;
                body.y = 206.0;
                body.z = 1000.0;
                let mut passage = Passage::on_track(&ctx, &parallel, &body);
                body.z = -1000.0;
                assert!(!passage.uncollected_crossing(&body, &state.cars[0].physics));
                body.x = -4900.0;
                assert!(passage.uncollected_crossing(&body, &state.cars[0].physics));
            }
        }
    }
}
